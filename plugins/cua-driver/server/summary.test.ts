import { afterEach, describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { managerSummary } from "../shared/contracts";

const dirs: string[] = [];

afterEach(() => {
  while (dirs.length > 0) rmSync(dirs.pop()!, { recursive: true, force: true });
});

describe("cua-driver manager.summary contract", () => {
  test("declares managerSummary in manifest and serves sanitized read-only summary", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "cua-driver",
      description: expect.any(String),
    });

    const dataDir = mkdtempSync(path.join(tmpdir(), "cua-summary-test-"));
    dirs.push(dataDir);
    const handlers = new Map<string, (input: unknown, ctx: unknown) => Promise<unknown>>();
    const dispose = contribute({
      host: { id: "host", label: "Host" },
      dataDir,
      paseo: { workspaces: { ref: () => ({ refresh: async () => null }) } },
      handle(contract: { name: string }, handler: (input: unknown, ctx: unknown) => Promise<unknown>) {
        handlers.set(contract.name, handler);
      },
      addHook: () => () => {},
    } as unknown as PluginServerContext);

    try {
      const handler = handlers.get(managerSummary.name)!;
      expect(handler).toBeDefined();
      const raw = await handler({}, {
        paseo: { workspaces: { ref: () => ({ refresh: async () => null }) } },
      });
      const parsed = managerSummary.output.parse(raw);
      expect(parsed.id).toBe("cua-driver");
      expect(parsed.version).toBe(1);
      expect(parsed.status).toBe("ok");
      expect(parsed.dataAt).toBeTruthy();
      expect(parsed.summary).toMatchObject({
        liveDriverChecked: true,
        defaultTarget: "off",
        usingCustomBinary: false,
        usingCustomSocket: false,
        takeoverPaused: false,
      });
      expect(parsed.summary).not.toHaveProperty("customBinaryPath");
      expect(parsed.summary).not.toHaveProperty("customSocketPath");
      expect(parsed.summary).not.toHaveProperty("socketPath");
    } finally {
      dispose();
    }
  });
});
