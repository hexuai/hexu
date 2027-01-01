import { afterEach, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Forge, diffLines, repositories, revisionKey } from "./forge";
import { Store } from "./store";

const revision = { head: "a".repeat(40), base: "b".repeat(40), start: "c".repeat(40), open: true };
const patch = "@@ -9,3 +10,3 @@\n context\n-before\n+after\n final\n\\ No newline at end of file";
const file = { path: "src/new.ts", oldPath: "src/old.ts", patch };
const directories: string[] = [];

afterEach(() => {
  for (const directory of directories.splice(0)) rmSync(directory, { recursive: true, force: true });
});

function mock(provider: "github" | "gitlab", responses: Response[]) {
  const calls: { url: string; options: RequestInit; body: unknown }[] = [];
  const api = new Forge(provider, provider === "github" ? "org/repo" : "org/team/repo", "mock-secret", async (url, options) => {
    calls.push({ url, options, body: options.body ? JSON.parse(String(options.body)) : null });
    const result = responses.shift();
    if (!result) throw new Error("Unexpected forge call");
    return result;
  });
  return { api, calls };
}

test("configured project paths cannot change forge origin or escape its API route", () => {
  expect(repositories("a/b, a/b, a/../b, a/b?q=1, a/b/c", "github")).toEqual(["a/b"]);
  expect(repositories("a/b/c, a/./b, a/%2F, //example.com", "gitlab")).toEqual(["a/b/c"]);
});

test("diff anchors distinguish context, deleted and added lines across hunks", () => {
  const lines = diffLines(patch + "\n@@ -0,0 +50,1 @@\n+next");
  expect(lines.map(({ old, new: right }) => [old, right])).toEqual([
    [null, null], [9, 10], [10, null], [null, 11], [11, 12],
    [null, null], [null, null], [null, 50],
  ]);
});

test("GitHub inbox filters and reports the next page", async () => {
  const { api, calls } = mock("github", [Response.json([
    { number: 12, title: "Build cache", user: { login: "dev" }, html_url: "https://github.com/org/repo/pull/12" },
    { number: 13, title: "Docs", user: { login: "other" }, html_url: "https://github.com/org/repo/pull/13" },
  ], { headers: { Link: '<https://api.github.com/example?page=3>; rel="next"' } })]);
  expect(await api.inbox("open", 2, "CACHE")).toMatchObject({ changes: [{ number: 12 }], more: true });
  expect(new URL(calls[0].url).searchParams.get("state")).toBe("open");
  expect(new URL(calls[0].url).searchParams.get("page")).toBe("2");
  expect(calls[0].options.headers).toMatchObject({ Authorization: "Bearer mock-secret" });
  expect(calls[0].options.redirect).toBe("error");
});

test("GitLab encodes nested projects and uses merge request IID", async () => {
  const { api, calls } = mock("gitlab", [Response.json([
    { id: 100, iid: 2, title: "Build", author: { username: "dev" }, web_url: "https://gitlab.com/org/team/repo/-/merge_requests/2" },
  ], { headers: { "X-Next-Page": "2" } })]);
  expect(await api.inbox("open", 1, "dev")).toMatchObject({ changes: [{ number: 2 }], more: true });
  expect(calls[0].url).toContain("/projects/org%2Fteam%2Frepo/merge_requests?state=opened");
  expect(calls[0].options.headers).toMatchObject({ "PRIVATE-TOKEN": "mock-secret" });
});

test("GitHub maps renamed files, pins inline comments and submits a review", async () => {
  const { api, calls } = mock("github", [
    Response.json({ head: { sha: revision.head }, base: { sha: revision.base }, state: "open" }),
    Response.json([{ filename: file.path, previous_filename: file.oldPath, patch }]),
    Response.json({}), Response.json({}),
  ]);
  const current = await api.revision(7);
  const { files } = await api.files(7, 1);
  expect(files).toEqual([file]);
  await api.comment(7, current, files[0], diffLines(patch)[2], "Check the deletion");
  await api.submit(7, current, "request_changes", "Update this");
  expect(calls[2].url).toEndWith("/7/comments");
  expect(calls[2].body).toEqual({ body: "Check the deletion", path: file.path, line: 10, side: "LEFT", commit_id: revision.head });
  expect(calls[3].url).toEndWith("/7/reviews");
  expect(calls[3].body).toEqual({ body: "Update this", event: "REQUEST_CHANGES", commit_id: revision.head });
});

test("GitLab sends rename-aware line positions and revision-pinned approval", async () => {
  const { api, calls } = mock("gitlab", [
    Response.json({ diff_refs: { head_sha: revision.head, base_sha: revision.base, start_sha: revision.start }, state: "opened" }),
    Response.json([{ new_path: file.path, old_path: file.oldPath, diff: patch }]),
    Response.json({}), Response.json({}), Response.json({}),
  ]);
  const current = await api.revision(3);
  const { files } = await api.files(3, 1);
  expect(current).toEqual(revision);
  expect(files).toEqual([file]);
  await api.comment(3, current, files[0], diffLines(patch)[1], "Check context");
  await api.submit(3, current, "approve", "");
  await api.submit(3, current, "comment", "Summary");
  expect(calls[2].url).toEndWith("/3/discussions");
  expect(calls[2].body).toEqual({
    body: "Check context",
    position: {
      position_type: "text", base_sha: revision.base, start_sha: revision.start, head_sha: revision.head,
      old_path: file.oldPath, new_path: file.path, old_line: 9, new_line: 10,
    },
  });
  expect(calls[3].url).toEndWith("/3/approve");
  expect(calls[3].body).toEqual({ sha: revision.head });
  expect(calls[4].url).toEndWith("/3/notes");
});

test("forge errors suppress response bodies and transport diagnostics", async () => {
  const { api } = mock("github", [new Response("mock-secret", { status: 403 })]);
  await expect(api.inbox("open", 1, "")).rejects.toThrow(/^Forge request failed \(HTTP 403\)\.$/);
  await expect(api.inbox("open", 1, "")).rejects.toThrow(/^Could not reach forge\./);
});

test("viewed progress is private and revision-scoped while session links survive reload", () => {
  const directory = mkdtempSync(join(tmpdir(), "forge-test-"));
  directories.push(directory);
  const store = new Store(directory);
  const key = "github/org/repo/7";
  const sha = revisionKey(revision);
  const { api } = mock("github", [Response.json([])]);
  const session = "hexu://agent/example";
  store.update(key, { ...store.read(key, sha), viewed: [file.path], session });
  expect(new Store(directory).read(key, sha)).toEqual({ revision: sha, viewed: [file.path], session });
  expect(store.read(key, revisionKey({ ...revision, head: "d".repeat(40) })).viewed).toEqual([]);
  expect(store.read("gitlab/org/repo/7", sha).session).toBeNull();
  const [saved] = readdirSync(directory);
  const path = join(directory, saved);
  expect(statSync(path).mode & 0o777).toBe(0o600);
  return api.inbox("open", 1, "").then(() => {
    expect(readFileSync(path, "utf8")).not.toContain("mock-secret");
  });
});
