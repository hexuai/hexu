import { expect, spyOn, test } from "bun:test";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { managerCopy, managerDrift } from "./sync-manager";

test("the Manager copy has no links or pictures of this repository, and every difference is found", () => {
  const copy = managerCopy();
  expect([...copy.keys()].some((name) => name.startsWith("assets/"))).toBe(false);
  expect(copy.get("README.md")).not.toContain("](../../");
  expect(copy.get("README.md")).not.toContain("](assets/");
  expect(JSON.parse(copy.get("paseo-plugin.json")!)).not.toHaveProperty("media");

  const target = mkdtempSync(join(tmpdir(), "manager-copy-"));
  try {
    for (const [name, text] of copy) {
      mkdirSync(dirname(join(target, name)), { recursive: true });
      writeFileSync(join(target, name), text);
    }
    expect(managerDrift(target, copy)).toEqual([]);
    writeFileSync(join(target, "shared/surface.ts"), "changed");
    writeFileSync(join(target, "extra.ts"), "");
    rmSync(join(target, "index.server.ts"));
    expect(managerDrift(target, copy)).toEqual([
      "differs: shared/surface.ts", "missing in hexu-ui: index.server.ts", "only in hexu-ui: extra.ts",
    ]);
  } finally {
    rmSync(target, { recursive: true, force: true });
  }
});

test("each bundled plugin has a headless data contract or an explicit exemption", async () => {
  const { BUILTIN_PLUGIN_SUMMARIES } = await import("../plugins/manager/server/plugin-summaries");
  const root = join(import.meta.dir, "../plugins");
  // Summary adapters are exercised through the Manager tool in plugin-summaries.test.ts.
  const covered = new Set(BUILTIN_PLUGIN_SUMMARIES.map(({ id }) => id));
  covered.add("shared-board"); // Native desktop helper, no daemon callbacks.
  covered.add("manager"); // manager.test.ts executes manager_context_snapshot without a window.
  covered.add("parquet"); // Write-only event export, no desktop data surface.
  const reads = [
    ["approval-advisor", "approval-advisor.list", { agentId: "test" }, { available: true, annotations: [] }],
    ["forge", "forge.projects", {}, { projects: expect.any(Array) }],
    ["visual-ask", "visual_ask.list", {}, { pending: [] }],
    ["agent-freeze", "agent_freeze.dashboard", {}, { active: [], records: [], memory: null }],
  ] as const;
  const { Service } = await import("../plugins/agent-freeze/server/service");
  const probe = spyOn(Service.prototype, "capabilities").mockResolvedValue({
    memory: null, disk: "session-durable", freezer: "Unavailable", criu: "Unavailable", diagnostic: "fixture",
  });
  const paseo = {
    agents: { ref: () => ({ refresh: async () => ({ agent: { pendingPermissions: [] } }) }) },
    workspaces: { ref: () => ({ refresh: async () => ({ id: "ws" }) }) },
  };
  const dir = mkdtempSync(join(tmpdir(), "headless-plugins-"));
  try {
    for (const [plugin, rpc, input, expected] of reads) {
      const handlers = new Map<string, (input: unknown, ctx: unknown) => unknown>();
      const { default: contribute } = await import(join(root, plugin, "index.server.ts"));
      const dispose = contribute({
        dataDir: dir, paseo, addHook: () => () => {},
        handle({ name }: { name: string }, handler: (input: unknown, ctx: unknown) => unknown) {
          handlers.set(name, handler);
          return () => {};
        },
      });
      try {
        expect(handlers.has(rpc), rpc).toBe(true);
        expect(await handlers.get(rpc)!(input, { paseo }), rpc).toMatchObject(expected);
        covered.add(plugin);
      } finally {
        dispose?.();
      }
    }
  } finally {
    probe.mockRestore();
    rmSync(dir, { recursive: true, force: true });
  }
  const plugins = readdirSync(root, { withFileTypes: true })
    .filter((entry) => entry.isDirectory() || entry.isSymbolicLink())
    .map((entry) => entry.name);
  // Independently distributed plugins can supply their own summary contract.
  for (const id of plugins.filter((name) => !covered.has(name))) {
    const manifest = JSON.parse(readFileSync(join(root, id, "paseo-plugin.json"), "utf8"));
    expect(manifest.managerSummary?.id, id + " needs headless read coverage").toBe(id);
    const dir = mkdtempSync(join(tmpdir(), "plugin-summary-"));
    try {
      const { default: contribute } = await import(join(root, id, "index.server.ts"));
      const methods = new Set<string>();
      const dispose = contribute({
        host: { id: "test", label: "Test" }, dataDir: dir, paseo, addHook: () => () => {},
        handle({ name }: { name: string }) { methods.add(name); return () => {}; },
      });
      try {
        expect(methods.has("manager.summary"), id).toBe(true);
      } finally {
        dispose?.();
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }
});
