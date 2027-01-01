import { afterEach, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dir, "../..");
const homes: string[] = [];
function fixture() {
  const home = mkdtempSync(join(tmpdir(), "hexu-api-"));
  homes.push(home);
  return (...args: string[]) => {
    const result = Bun.spawnSync({
      cmd: [process.execPath, join(root, "bin/hexu"), ...args],
      env: { HOME: home, PATH: home, HEXU_HOST: "mausbot://local" },
      stdin: "ignore", stdout: "pipe", stderr: "pipe",
    });
    return { code: result.exitCode, out: result.stdout.toString(), err: result.stderr.toString() };
  };
}
afterEach(() => {
  for (const home of homes.splice(0)) rmSync(home, { recursive: true, force: true });
});

test("all shipped Hexu skills use real offline schema commands", () => {
  const run = fixture();
  const schema = JSON.parse(run("schema").out);
  expect(schema.clispec).toBe("0.3");
  expect(run("--help").out).toContain("schema");
  const paths = [...new Bun.Glob("native/tpui/skills/hexu-*/SKILL.md").scanSync(root)];
  expect(paths.length).toBe(4);
  for (const path of paths) {
    const command = readFileSync(join(root, path), "utf8").match(/hexu -o json ([a-z]+ [a-z]+)/)?.[1];
    expect(schema.commands.find((c: { name: string }) => c.name === command)?.effects).toBe("read_only");
  }
  expect(existsSync(join(homes[0], ".hexu"))).toBe(false);
});

test("a local reader refuses unavailable operations and never falls through to Paseo", () => {
  const run = fixture();
  for (const endpoint of ["ghostex://local", "mausbot://local"]) {
    const result = run("--json", "manager", "status", "--host", endpoint);
    expect(result.code).toBe(10);
    expect(result.out).toBe("");
    expect(JSON.parse(result.err).error.kind).toBe("unsupported");
  }
  const unavailable = run("agent", "list");
  expect(unavailable.code).toBe(5);
  expect(existsSync(join(homes[0], ".openmausbot/messages.db"))).toBe(false);
});

test("invalid commands, host secrets and limits fail before dispatch", () => {
  const run = fixture();
  for (const args of [["agent", "start"], ["agent", "list", "--host", "ws://user:password@host"],
    ["agent", "list", "--limit", "0"], ["manager", "status", "--cursor", "1"],
    ["plugin", "list", "--fields", "clientBundle"], ["agent", "list", "--host", "mausbot://remote"]]) {
    const result = run(...args);
    expect(result.code).toBe(2);
    expect(result.out).toBe("");
    expect(JSON.parse(result.err).error.kind).toBe("usage");
    expect(result.err).not.toContain("password");
  }
  expect(run("-o", "text", "--bad").err).toContain("--help");
});

test("SQLite lists only text threads, supports pagination and never returns messages", () => {
  const run = fixture();
  const dir = join(homes[0], ".openmausbot");
  mkdirSync(dir);
  const db = new Database(join(dir, "messages.db"));
  db.exec("CREATE TABLE messages(thread_id,at,kind,role,text)");
  db.exec("INSERT INTO messages VALUES ('old',1,'text','user','secret'), ('new',2,'text','bot','answer'), ('skip',3,'activity','bot','activity')");
  db.close();
  const first = run("-o", "json", "agent", "list", "--limit", "1", "--fields", "id");
  expect(first.err).toBe("");
  expect(JSON.parse(first.out)).toEqual({ items: [{ id: "mausbot:new" }], truncated: true, next_cursor: "1" });
  const second = run("agent", "list", "--cursor", "1");
  expect(JSON.parse(second.out)).toEqual({ items: [{ id: "mausbot:old", name: "Thread old" }], truncated: false, next_cursor: null });
});

test.skipIf(process.platform === "win32")("Ghostex filters non-agents and strips terminal controls in text", () => {
  const run = fixture();
  const data = { sessions: [{}, { agentName: "agent", globalRef: "one", title: "Title\x1b[2J" }] };
  writeFileSync(join(homes[0], "ghostex"), "#!/bin/sh\n[ \"$*\" = 'sessions --json' ] || exit 1\necho '" +
    JSON.stringify(data) + "'\n", { mode: 0o700 });
  const result = run("agent", "list", "--host", "ghostex://local", "-o", "text");
  expect(result.out).toContain("ghostex:one");
  expect(result.out).not.toContain("\x1b");
});
