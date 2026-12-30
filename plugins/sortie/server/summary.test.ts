import { afterAll, beforeEach, describe, expect, test } from "bun:test";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { managerSummary } from "../shared/contracts";

const bin = mkdtempSync(path.join(tmpdir(), "sortie-summary-"));
const originalPath = process.env.PATH;

function fakeSortie(body: string) {
  const file = path.join(bin, "sortie");
  writeFileSync(file, `#!${process.execPath}\n${body}\n`);
  chmodSync(file, 0o755);
}

beforeEach(() => {
  process.env.PATH = bin;
});

afterAll(() => {
  process.env.PATH = originalPath;
  rmSync(bin, { recursive: true, force: true });
});

function setupHandler() {
  const handlers = new Map<string, (input: unknown, ctx: unknown) => Promise<unknown>>();
  const dispose = contribute({
    host: { id: "host", label: "Host" },
    dataDir: bin,
    paseo: {},
    handle(contract: { name: string }, handler: (input: unknown, ctx: unknown) => Promise<unknown>) {
      handlers.set(contract.name, handler);
    },
    addHook: () => () => {},
  } as unknown as PluginServerContext);
  return { handler: handlers.get(managerSummary.name)!, dispose };
}

describe("sortie manager.summary contract", () => {
  test("declares managerSummary in manifest and serves counts when sortie responds", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "sortie",
      description: expect.any(String),
    });

    fakeSortie(
      `process.stdout.write(JSON.stringify({ items: [{ id: "20261230-123456", name: "ci", machine: "running", backend: "ssh", profile: "shell", branch: "main", created: "2026-12-30T12:00:00Z" }] }));`,
    );
    const { handler, dispose } = setupHandler();
    try {
      const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
      expect(parsed.id).toBe("sortie");
      expect(parsed.version).toBe(1);
      expect(parsed.status).toBe("ok");
      expect(parsed.dataAt).toBeTruthy();
      expect(parsed.summary).toMatchObject({
        available: true,
        sessionCount: 1,
        machines: { running: 1 },
        backends: { ssh: 1 },
        profiles: { shell: 1 },
      });
    } finally {
      dispose();
    }
  });

  test("returns unavailable when sortie CLI is missing", async () => {
    rmSync(path.join(bin, "sortie"), { force: true });
    const { handler, dispose } = setupHandler();
    try {
      const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
      expect(parsed.id).toBe("sortie");
      expect(parsed.status).toBe("unavailable");
      expect(parsed.reason).toBeTruthy();
    } finally {
      dispose();
    }
  });
});
