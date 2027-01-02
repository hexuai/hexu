import { expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SmartCommit } from "./smart-commit";

test("commits a selected group and preserves unrelated index and working tree changes", async () => {
  const root = mkdtempSync(join(tmpdir(), "smart-commit-test-"));
  const git = (...args: string[]) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trimEnd();
  const write = (path: string, value: string) => writeFileSync(join(root, path), value + "\n");
  try {
    git("init", "-q");
    git("config", "user.email", "test@example.com");
    git("config", "user.name", "Test");
    for (const dir of ["plugins/a", "plugins/b"]) mkdirSync(join(root, dir), { recursive: true });
    write("plugins/a/code.ts", "base");
    write("plugins/b/code.ts", "base");
    git("add", ".");
    git("commit", "-qm", "chore: create fixture");
    write("plugins/a/code.ts", "working code");
    write("plugins/a/new test.ts", "test code");
    write("plugins/b/code.ts", "staged code");
    git("add", "plugins/b/code.ts");
    write("plugins/b/code.ts", "working b");
    const staged = git("diff", "--cached", "--binary");
    const unstaged = git("diff", "--", "plugins/b");
    const smart = new SmartCommit();
    const plan = await smart.plan(root);
    expect(plan.groups.find((group) => group.id === "a")?.paths).toEqual(["plugins/a/code.ts", "plugins/a/new test.ts"]);
    write("plugins/a/new test.ts", "edited test");
    await expect(smart.apply(root, plan.revision, "a")).rejects.toThrow("Workspace changed");
    const fresh = await smart.plan(root);
    await expect(smart.apply(root, fresh.revision, "a", "unstructured")).rejects.toThrow("Conventional Commit");
    const result = await smart.apply(root, fresh.revision, "a", "fix(a): handle invalid input");
    expect(result.commit).toBe(git("rev-parse", "HEAD"));
    expect(git("show", "--format=", "--name-only", "HEAD")).toBe("plugins/a/code.ts\nplugins/a/new test.ts");
    expect(git("diff", "--cached", "--binary")).toBe(staged);
    expect(git("diff", "--", "plugins/b")).toBe(unstaged);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
