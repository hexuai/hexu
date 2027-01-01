import { afterEach, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { managerDataDir, prepareManagerStorage } from "./storage";
import { ManagerStore } from "./store";

const roots: string[] = [];
function fixture() {
  const root = mkdtempSync(path.join(tmpdir(), "hexu-manager-"));
  roots.push(root);
  const legacy = path.join(root, "plugin-data", "paseo-manager");
  mkdirSync(legacy, { recursive: true });
  return { home: path.join(root, ".hexu"), legacy };
}
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

test("imports private state and memory once, preserving the agent workspace and originals", async () => {
  const { home, legacy } = fixture();
  const old = new ManagerStore(legacy);
  await old.updateState((state) => { state.name = "One"; state.agentId = "agent-1"; state.pinned = false; });
  await old.memory.remember({ key: "language", value: "French" });
  mkdirSync(old.agentDirectory);
  writeFileSync(path.join(legacy, "unrelated"), "leave here");

  const { dataDir, agentDirectory } = await prepareManagerStorage("host", legacy, home);
  expect(agentDirectory).toBe(old.agentDirectory);
  expect(readdirSync(dataDir).sort()).toEqual(["memory.json", "state.json"]);
  if (process.platform !== "win32") {
    expect(statSync(dataDir).mode & 0o777).toBe(0o700);
    for (const file of ["state.json", "memory.json"]) {
      expect(statSync(path.join(dataDir, file)).mode & 0o777).toBe(0o600);
    }
  }
  const store = new ManagerStore(dataDir, { agentDirectory });
  expect(await store.loadState()).toMatchObject({ name: "One", agentId: "agent-1", pinned: false });
  expect((await store.loadMemories())[0].value).toBe("French");
  await store.updateState((state) => { state.name = "Two"; });
  await store.memory.forget("language");
  const again = await prepareManagerStorage("host", legacy, home);
  const restarted = new ManagerStore(again.dataDir);
  expect((await restarted.loadState()).name).toBe("Two");
  expect(await restarted.memoryCount()).toBe(0);
  const original = new ManagerStore(legacy);
  expect((await original.loadState()).name).toBe("One");
  expect(await original.memoryCount()).toBe(1);
});

test("fresh hosts and workspaces are isolated even for user-supplied IDs", async () => {
  const { home, legacy } = fixture();
  expect(() => managerDataDir("", home)).toThrow("server ID");
  expect(() => managerDataDir("id", "relative")).toThrow("absolute");
  const a = await prepareManagerStorage("../A", legacy, home);
  const b = await prepareManagerStorage("../a", legacy, home);
  expect(a.dataDir).not.toBe(b.dataDir);
  expect(path.dirname(a.dataDir)).toBe(path.join(home, "manager", "paseo"));
  expect(a.agentDirectory).toBe(path.join(a.dataDir, "workspace"));
  await new ManagerStore(a.dataDir).updateState((s) => { s.name = "Private"; });
  expect((await new ManagerStore(b.dataDir).loadState()).name).toBe("Manager");
  expect(readdirSync(legacy)).toEqual([]);
});

test("a failed import leaves no partial store and preserves newer versions", async () => {
  const { home, legacy } = fixture();
  const future = '{"version":99}';
  const source = path.join(legacy, "state.json");
  const bad = path.join(legacy, "memory.json");
  writeFileSync(source, future);
  if (process.platform === "win32") mkdirSync(bad);
  else symlinkSync(source, bad);
  await expect(prepareManagerStorage("id", legacy, home)).rejects.toThrow("regular file");
  expect(existsSync(managerDataDir("id", home))).toBe(false);
  rmSync(bad, { recursive: true });
  const { dataDir } = await prepareManagerStorage("id", legacy, home);
  await expect(new ManagerStore(dataDir).loadState()).rejects.toThrow("Unsupported store version");
  expect(readFileSync(source, "utf8")).toBe(future);
  expect(readFileSync(path.join(dataDir, "state.json"), "utf8")).toBe(future);
});

test("Manager leaves the shared Hexu home, settings and Paseo link alone", async () => {
  const { home, legacy } = fixture();
  mkdirSync(home, { mode: 0o750 });
  const settings = path.join(home, "settings.json");
  writeFileSync(settings, "untouched");
  const link = path.join(home, "paseo");
  if (process.platform !== "win32") symlinkSync(path.dirname(path.dirname(legacy)), link);
  const mode = statSync(home).mode;
  const { dataDir } = await prepareManagerStorage("host", legacy, home);
  await new ManagerStore(dataDir).updateState(s => { s.name = "Example"; });
  expect(statSync(home).mode).toBe(mode);
  expect(readFileSync(settings, "utf8")).toBe("untouched");
  if (process.platform !== "win32") expect(statSync(link).ino).toBe(statSync(path.dirname(path.dirname(legacy))).ino);
});

test.skipIf(process.platform === "win32")("rejects a Manager subtree redirected into another component", async () => {
  const { home, legacy } = fixture();
  const sibling = path.join(home, "other");
  mkdirSync(sibling, { recursive: true });
  symlinkSync(sibling, path.join(home, "manager"));
  await expect(prepareManagerStorage("host", legacy, home)).rejects.toThrow("regular directory");
  expect(readdirSync(sibling)).toEqual([]);
});
