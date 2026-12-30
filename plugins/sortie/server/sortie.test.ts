import { libvirtSpecs } from "./libvirt";
import { afterAll, beforeEach, expect, test } from "bun:test";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import { githubRepository, limits, loadSavedLog, loadSessions, openSortieTerminal, plainText, sessionsInWorkspace } from "./sortie";

const bin = mkdtempSync(path.join(tmpdir(), "sortie-plugin-"));
const originalPath = process.env.PATH;
const defaults = { ...limits };
const id = "20260101-123456";

/** Installs a fake Sortie that runs `body` with its arguments in `args`. */
function fake(body: string) {
  const file = path.join(bin, "sortie");
  writeFileSync(
    file,
    `#!${process.execPath}\nconst args = process.argv.slice(2);\n${body}\n`
  );
  chmodSync(file, 0o755);
}
function fakeList(items: unknown, stderr = "") {
  fake(
    `process.stderr.write(${JSON.stringify(stderr)});
     process.stdout.write(${JSON.stringify(JSON.stringify({ items }))});`
  );
}
async function list() {
  const reply = await loadSessions({ job: 0 });
  expect(reply.pending).toBe(false);
  return reply;
}
async function logOf(output: string) {
  fakeList([{ id }]);
  await list();
  fake(`process.stdout.write(${JSON.stringify(output)});`);
  return loadSavedLog({ id });
}

beforeEach(() => {
  Object.assign(limits, defaults);
  process.env.PATH = `${bin}:${originalPath}`;
});
afterAll(() => {
  process.env.PATH = originalPath;
  rmSync(bin, { recursive: true });
});

test("removes terminal sequences without hiding later lines", () => {
  expect(plainText("\x1b[31mred\x1b[0m \x1b]8;;http://x\x07link\x1b]8;;\x07")).toBe("red link");
  expect(plainText("a\x1b]0;never closed\nb\x1bPq#1\x1b\\c\x9b2Jd")).toBe("a\nbcd");
  expect(plainText("x\u202ey\u200bz\u200f\u2066\ufeff\x00\x08")).toBe("xyz");
  expect(plainText("10%\r20%\r\ndone\ud800")).toBe("10%\n20%\ndone\ufffd");
  expect(plainText("tab\tkept, 👩‍💻 kept")).toBe("tab\tkept, 👩‍💻 kept");
});

test("lists current and legacy IDs and skips bad records", async () => {
  fakeList([
    { id, name: "Build\nworker\x1b[2J", machine: "running", backend: "ssh" },
    { id: "0101-123456", name: "x".repeat(300), machine: "hibernating" },
    { id, name: "duplicate" },
    { id: "--help" },
    { id: "../../etc" },
    null,
    { id: "20260102-123456", name: 7, machine: null },
  ]);
  const { snapshot, error } = await list();
  expect(error).toBeNull();
  expect(snapshot!.sessions.map((s) => [s.id, s.machine])).toEqual([
    [id, "running"],
    ["0101-123456", "unrecognized (hibernating)"],
    ["20260102-123456", "unknown"],
  ]);
  expect(snapshot!.sessions[0].name).toBe("Build worker");
  expect(snapshot!.sessions[1].name).toHaveLength(241);
  expect(snapshot!.warning).toBe("Skipped 4 invalid or duplicate session records.");
});

test("gives a probe warning to its session and shows the others", async () => {
  fakeList(
    [{ id, machine: "unknown" }],
    `warning: ${id}: machine status unknown: login expired\nwarning: cannot read ${homedir()}/state\n`
  );
  const { snapshot } = await list();
  expect(snapshot!.sessions[0].machineError).toBe("login expired");
  expect(snapshot!.warning).toBe("cannot read ~/state");
});

test("matches a workspace by its GitHub repository and exact branch", async () => {
  expect(githubRepository("git@github.com:Owner/Project.git")).toBe("owner/project");
  expect(githubRepository("https://github.com/owner/project/")).toBe("owner/project");
  expect(githubRepository("ssh://git@github.com/owner/project.git")).toBe("owner/project");
  expect(githubRepository("https://github.com.example/owner/project")).toBe("");
  expect(githubRepository("/tmp/github.com/owner/project")).toBe("");
  fakeList([
    { id, repo: "OWNER/Project", branch: "feat/ui" },
    { id: "20260102-123456", repo: "owner/project", branch: "feat/UI" },
    { id: "20260103-123456", repo: "other/project", branch: "feat/ui" },
  ]);
  const { snapshot } = await list();
  expect(sessionsInWorkspace(snapshot!.sessions, "owner/project", "feat/ui").map((s) => s.id)).toEqual([id]);
  expect(sessionsInWorkspace(snapshot!.sessions, "", "feat/ui")).toEqual([]);
  expect(sessionsInWorkspace(snapshot!.sessions, "owner/project", "")).toEqual([]);
});

test("reports a missing CLI", async () => {
  process.env.PATH = path.join(bin, "missing");
  expect((await list()).error!.summary).toContain("Sortie was not found");
});

test("reports the exit code and the sanitized JSON error", async () => {
  const message = `bad \x1b[31mstate in ${homedir()}/x`;
  fake(
    `process.stderr.write("progress\\n" + ${JSON.stringify(
      JSON.stringify({ error: { kind: "error", message } })
    )} + "\\n"); process.exit(3);`
  );
  expect((await list()).error).toEqual({
    summary: "Sortie could not list sessions.",
    details: "Exit code 3\nbad state in ~/x",
  });
});

test("reports malformed, unsupported and oversized lists", async () => {
  for (const output of ["{", "[]", "null", '{"items":{}}']) {
    fake(`process.stdout.write(${JSON.stringify(output)});`);
    expect((await list()).error!.summary).toContain("cannot read");
  }
  fake(`process.stdout.write("x".repeat(5 * 1024 * 1024));`);
  expect((await list()).error!.summary).toContain("more data");
});

test("ends a hanging command", async () => {
  limits.listMs = 200;
  fake("setTimeout(() => {}, 10_000);");
  expect((await list()).error!.summary).toContain("did not finish");
});

test("shares one slow refresh and hands its result to each waiting client", async () => {
  limits.listWaitMs = 20;
  const count = path.join(bin, "count");
  writeFileSync(count, "");
  const gate = path.join(bin, "gate");
  rmSync(gate, { force: true });
  fake(
    `const fs = require("node:fs");
     fs.appendFileSync(${JSON.stringify(count)}, "x");
     const timer = setInterval(() => {
       if (!fs.existsSync(${JSON.stringify(gate)})) return;
       clearInterval(timer);
       process.stdout.write('{"items":[]}');
     }, 5);`
  );
  const first = await loadSessions({ job: 0 });
  const second = await loadSessions({ job: 0 });
  expect(first.pending && second.pending).toBe(true);
  expect(second.job).toBe(first.job);
  writeFileSync(gate, "");
  limits.listWaitMs = 10_000;
  const [one, two] = [
    await loadSessions({ job: first.job }),
    await loadSessions({ job: first.job }),
  ];
  expect(one.snapshot!.sessions).toEqual([]);
  expect(two.snapshot).toEqual(one.snapshot);
  expect(await Bun.file(count).text()).toBe("x");
  expect((await loadSessions({ job: 0 })).job).toBe(first.job + 1);
});

test("runs only the two read-only commands", async () => {
  const calls = path.join(bin, "calls");
  writeFileSync(calls, "");
  fake(
    `require("node:fs").appendFileSync(${JSON.stringify(calls)}, JSON.stringify(args) + "\\n");
     process.stdout.write('{"items":[{"id":"${id}"}]}');`
  );
  await list();
  await loadSavedLog({ id });
  await loadSavedLog({ id: "20260909-123456" });
  await loadSavedLog({ id: "--help" });
  expect((await Bun.file(calls).text()).trim().split("\n").map((l) => JSON.parse(l))).toEqual([
    ["-o", "json", "ls"],
    ["logs", "--saved", "--follow=false", "--tail=201", id],
  ]);
});

test("refuses a log for a session that was never listed", async () => {
  const { log, error } = await loadSavedLog({ id: "20260909-123456" });
  expect(log).toBeNull();
  expect(error!.summary).toContain("Refresh sessions");
});

test("tells whether earlier log lines exist", async () => {
  const lines = (n: number) => Array.from({ length: n }, (_, i) => `line ${i}\n`).join("");
  expect((await logOf(lines(200))).log).toMatchObject({ lines: 200, truncated: false });
  const longer = (await logOf(lines(201))).log!;
  expect(longer).toMatchObject({ lines: 200, truncated: true });
  expect(longer.text.startsWith("line 1\n")).toBe(true);
});

test("cuts a long log at a line start", async () => {
  const { log } = await logOf(`${"a".repeat(300)}\n`.repeat(100));
  expect(log!.truncated).toBe(true);
  expect(log!.text.length).toBeLessThanOrEqual(16_000);
  expect(log!.text.split("\n").every((line) => line.length === 300)).toBe(true);
});

test("separates an empty log, a missing log and a failed read", async () => {
  expect((await logOf("")).log).toMatchObject({ text: "", lines: 0, truncated: false });
  fake(`console.error("sortie: no saved log for ${id}; use sortie logs ${id}"); process.exit(1);`);
  expect((await loadSavedLog({ id })).error).toEqual({
    summary: "Sortie has no saved log for this session.",
    details: "",
  });
  fake(`console.error("sortie: permission denied"); process.exit(1);`);
  expect((await loadSavedLog({ id })).error).toEqual({
    summary: "The saved log could not be read.",
    details: "Exit code 1\nsortie: permission denied",
  });
});

test("opens explicit Sortie session commands in a workspace terminal", async () => {
  fakeList([{ id, name: "Worker", backend: "grok", machine: "running" }]);
  await list();
  const input = {
    workspaceId: "workspace",
    sessionId: id,
    profile: "",
    backend: "",
    confirmation: "",
  };
  const calls: { command: string; args: string[] }[] = [];
  const create = async (options: { command: string; args: string[] }) => {
    calls.push(options);
  };
  for (const action of ["attach", "shell", "sync", "follow", "stop", "resume"] as const) {
    expect(
      (await openSortieTerminal({ ...input, action }, create)).error
    ).toBeNull();
  }
  expect(
    (await openSortieTerminal({ ...input, action: "release" }, create)).error
  ).not.toBeNull();
  expect(
    (
      await openSortieTerminal(
        { ...input, action: "release", confirmation: "Worker" },
        create
      )
    ).error
  ).toBeNull();
  expect(calls.map(({ command, args }) => [command, ...args])).toEqual([
    ["sortie", "attach", id],
    ["sortie", "ssh", id],
    ["sortie", "sync", id, ".", "~/sortie-sync"],
    ["sortie", "logs", "--follow=true", "--tail=100", id],
    ["sortie", "stop", id],
    ["sortie", "resume", id],
    ["sortie", "rm", id],
  ]);
  fakeList([]);
  await list();
  expect(
    (await openSortieTerminal({ ...input, action: "stop" }, create)).error
  ).not.toBeNull();
  expect(calls).toHaveLength(7);
});

test("passes only a built-in profile name and supported backend to a detached launch", async () => {
  const input = {
    action: "launch" as const,
    workspaceId: "workspace",
    sessionId: "",
    profile: "shell",
    backend: "ssh",
    confirmation: "",
  };
  const calls: string[][] = [];
  const create = async (options: { args: string[] }) => {
    calls.push(options.args);
  };
  expect(
    (await openSortieTerminal({ ...input, profile: "./launch" }, create)).error
  ).not.toBeNull();
  expect(
    (
      await openSortieTerminal(
        { ...input, backend: "ssh --host=other" },
        create
      )
    ).error
  ).not.toBeNull();
  expect((await openSortieTerminal(input, create)).error).toBeNull();
  expect(calls).toEqual([["run", "--detach", "--backend=ssh", "shell"]]);
});

test("deduplicates retried launch requests by requestId and preserves Git workspace errors", async () => {
  let createCalls = 0;
  const input = {
    action: "launch" as const,
    workspaceId: "workspace",
    sessionId: "",
    profile: "shell",
    backend: "ssh",
    confirmation: "",
    requestId: "req-dedup-1",
  };
  const create = async () => {
    createCalls += 1;
  };
  const [first, second] = await Promise.all([
    openSortieTerminal(input, create),
    openSortieTerminal(input, create),
  ]);
  expect(first.error).toBeNull();
  expect(second.error).toBeNull();
  expect(createCalls).toBe(1);

  const nonGit = await openSortieTerminal(
    { ...input, requestId: "req-nongit-1" },
    async () => {
      throw new Error("Launch requires a Git workspace.");
    }
  );
  expect(nonGit.error?.summary).toBe("Launch requires a Git workspace.");
});

test("reads hardware from saved libvirt samples without inferring machine status", () => {
  const raw = "x86_64\n100\n8\n1000\n16777216 512\n20 30\ndisk 42 33554432\nnic eth0 00:11:22:33:44:55\ninet 192.168.1.4/24";
  expect(libvirtSpecs(raw)).toBe("Libvirt (saved) · 8 vCPU · 16.0 GiB RAM · 32.0 GiB disk · eth0 · 192.168.1.4/24");
  expect(libvirtSpecs("broken")).toBe("");
});

test("lists libvirt machines alongside cloud sessions", async () => {
  fakeList([
    { id, machine: "running", backend: "libvirt", vcpus: 4, memory_mib: 8192, disk_gib: 32, ip: "10.0.0.1" },
    { id: "0101-123456", machine: "running", backend: "grok" },
  ]);
  const { snapshot } = await list();
  expect(snapshot!.sessions[0].specs).toBe("4 vCPU · 8192 MiB RAM · 32 GiB disk · 10.0.0.1");
  expect(snapshot!.sessions[1].backend).toBe("grok");
});
