import { afterEach, describe, expect, spyOn, test } from "bun:test";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { managerSummary } from "../shared/contracts";

const tempDirs: string[] = [];
const savedEnv = {
  HEXU_PARQUET_WRITER: process.env.HEXU_PARQUET_WRITER,
  PASEO_PARQUET_WRITER: process.env.PASEO_PARQUET_WRITER,
};

function restoreEnv() {
  for (const [key, value] of Object.entries(savedEnv)) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
}

function makeTempDir(prefix = "parquet-summary-test-"): string {
  const dir = mkdtempSync(path.join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

function makeFakePaseo(agents: Array<{ id: string }> = []) {
  return {
    observeEvents: () => ({
      ready: Promise.resolve(),
      subscribe: () => () => {},
    }),
    agents: {
      list: async () => ({
        entries: agents.map((agent) => ({ agent })),
        pageInfo: { nextCursor: null },
        subscription: {
          ready: Promise.resolve(),
          subscribe: (observer: { snapshot?: (s: { entries: Array<{ agent: { id: string } }> }) => void }) => {
            observer.snapshot?.({ entries: agents.map((agent) => ({ agent })) });
            return () => {};
          },
        },
      }),
      ref: () => ({
        timeline: {
          subscribe: () => Object.assign(() => {}, { ready: Promise.resolve() }),
          refetch: async () => ({ epoch: 1, entries: [] }),
        },
      }),
    },
    workspaces: {
      list: async () => ({
        entries: [],
        pageInfo: { nextCursor: null },
        subscription: {
          ready: Promise.resolve(),
          subscribe: () => () => {},
        },
      }),
    },
  };
}

async function setupParquet(dataDir: string, agents: Array<{ id: string }> = []) {
  const handlers = new Map<string, (input: unknown, ctx: unknown) => unknown | Promise<unknown>>();
  const hooks = new Map<string, (event: unknown) => Promise<void>>();
  const dispose = await contribute({
    host: { id: "host-1", label: "Host" },
    dataDir,
    paseo: makeFakePaseo(agents),
    handle(contract: { name: string }, handler: (input: unknown, ctx: unknown) => unknown | Promise<unknown>) {
      handlers.set(contract.name, handler);
    },
    addHook(name: string, fn: (event: unknown) => Promise<void>) {
      hooks.set(name, fn);
      return () => {};
    },
  } as unknown as PluginServerContext);
  return {
    handler: handlers.get(managerSummary.name)!,
    hooks,
    dispose,
  };
}

afterEach(() => {
  restoreEnv();
  while (tempDirs.length > 0) rmSync(tempDirs.pop()!, { recursive: true, force: true });
});

describe("parquet manager.summary contract", () => {
  test("declares managerSummary in manifest, preserves permissions, and serves headless zero-UI empty state", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { id: string; managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "parquet",
      description: expect.any(String),
    });
    expect(managerSummary.permissions).toEqual(["daemon.manage"]);

    const dataDir = makeTempDir();
    const missingBin = path.join(dataDir, "CANARY_MISSING_BIN_SECRET");
    process.env.HEXU_PARQUET_WRITER = missingBin;
    delete process.env.PASEO_PARQUET_WRITER;

    const errSpy = spyOn(console, "error").mockImplementation(() => {});
    const intervalSpy = spyOn(globalThis, "setInterval");
    const { handler, dispose } = await setupParquet(dataDir);
    try {
      // Allow ENOENT spawn error to permanently disable the writer at 0.000 Hz.
      await new Promise((resolve) => setTimeout(resolve, 40));
      expect(handler).toBeDefined();
      const raw = await handler({}, { paseo: {} });
      const parsed = managerSummary.output.parse(raw);
      expect(parsed.version).toBe(1);
      expect(parsed.id).toBe("parquet");
      expect(parsed.status).toBe("ok");
      expect(parsed.dataAt).toBeTruthy();
      expect(parsed.summary).toMatchObject({
        backend: {
          source: "env_hexu",
          binaryAvailable: false,
          writerRunning: false,
          writerDisabled: true,
          writerStopped: false,
          hasPendingRestart: false,
          consecutiveFailures: 0,
        },
        buffer: {
          queuedLineCount: 0,
          queuedBytes: 0,
          pendingDroppedCount: 0,
          totalWrittenLines: 0,
          totalDroppedLines: 0,
        },
        subscriptions: {
          hookCount: 15,
          sessionEventCount: 20,
          followedAgentTimelineCount: 0,
          recorderGapCount: 0,
        },
        storage: {
          parquetFileCount: 0,
          parquetTotalBytes: 0,
          newestParquetAt: null,
          tempFilePresent: false,
          sqliteQueuePresent: false,
          sqliteQueueBytes: 0,
          scanTruncated: false,
        },
      });
      expect(parsed.warnings).toEqual([
        "Parquet writer binary is unavailable; event recording is disabled.",
      ]);
      const serialized = JSON.stringify(parsed);
      expect(Buffer.byteLength(serialized, "utf8")).toBeLessThan(8192);
      expect(serialized).not.toContain("CANARY_MISSING_BIN_SECRET");
      expect(intervalSpy).not.toHaveBeenCalled();
    } finally {
      await dispose();
      intervalSpy.mockRestore();
      errSpy.mockRestore();
    }
  });

  test("serves populated writer/storage stats and redacts canary secrets in paths, files, queries, and recorded events", async () => {
    const dirCanary = "CANARY_PARQUET_DIR_SECRET";
    const binCanary = "CANARY_WRITER_PATH_SECRET";
    const parquetFileCanary = "CANARY_FILE_NAME_SECRET";
    const parquetBodyCanary = "Bearer CANARY_PARQUET_BODY_TOKEN sk-FIXTURE8122A";
    const sqliteQueryCanary = "SELECT * FROM pending -- token=CANARY_SQLITE_SECRET";
    const eventSecretCanary = "https://user:CANARY_EVENT_PASS@internal.example/api";

    const dataDir = makeTempDir(`${dirCanary}-`);
    const fakeWriter = path.join(dataDir, `${binCanary}-writer.mjs`);
    writeFileSync(
      fakeWriter,
      `#!${process.execPath}\nprocess.stdin.resume();\nprocess.stdin.on("end", () => process.exit(0));\n`,
      "utf8",
    );
    chmodSync(fakeWriter, 0o755);

    writeFileSync(path.join(dataDir, `events-v2-1700000000000-${parquetFileCanary}.parquet`), parquetBodyCanary);
    writeFileSync(path.join(dataDir, "events-v2-1700000001000-second.parquet"), "PAR1payload");
    writeFileSync(path.join(dataDir, "pending.parquet.tmp"), "temp-data");
    writeFileSync(path.join(dataDir, "queue-v2.sqlite"), sqliteQueryCanary);
    writeFileSync(path.join(dataDir, "queue-v2.sqlite-wal"), "wal-data");

    process.env.HEXU_PARQUET_WRITER = fakeWriter;
    delete process.env.PASEO_PARQUET_WRITER;

    const { handler, hooks, dispose } = await setupParquet(dataDir, [{ id: "ag-1" }, { id: "ag-2" }]);
    try {
      await hooks.get("agent.turn.after")!({
        agentId: "ag-1",
        prompt: "CANARY_PROMPT_BODY",
        auth: eventSecretCanary,
      });

      const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
      expect(parsed.status).toBe("ok");
      expect(parsed.warnings).toBeUndefined();
      expect(parsed.summary).toMatchObject({
        backend: {
          source: "env_hexu",
          binaryAvailable: true,
          writerRunning: true,
          writerDisabled: false,
          writerStopped: false,
          hasPendingRestart: false,
          consecutiveFailures: 0,
        },
        buffer: {
          totalWrittenLines: 1,
          totalDroppedLines: 0,
        },
        subscriptions: {
          hookCount: 15,
          sessionEventCount: 20,
          followedAgentTimelineCount: 2,
          recorderGapCount: 0,
        },
        storage: {
          parquetFileCount: 2,
          parquetTotalBytes:
            Buffer.byteLength(parquetBodyCanary, "utf8") + Buffer.byteLength("PAR1payload", "utf8"),
          tempFilePresent: true,
          sqliteQueuePresent: true,
          sqliteQueueBytes:
            Buffer.byteLength(sqliteQueryCanary, "utf8") + Buffer.byteLength("wal-data", "utf8"),
          scanTruncated: false,
        },
      });
      expect((parsed.summary?.storage as Record<string, unknown>)?.newestParquetAt).toBeTruthy();

      const serialized = JSON.stringify(parsed);
      expect(Buffer.byteLength(serialized, "utf8")).toBeLessThan(8192);
      for (const secret of [
        dirCanary,
        binCanary,
        parquetFileCanary,
        parquetBodyCanary,
        "CANARY_PARQUET_BODY_TOKEN",
        "CANARYKEY1234567890",
        sqliteQueryCanary,
        "CANARY_SQLITE_SECRET",
        eventSecretCanary,
        "CANARY_EVENT_PASS",
        "CANARY_PROMPT_BODY",
      ]) {
        expect(serialized).not.toContain(secret);
      }
    } finally {
      await dispose();
    }
  });

  test("returns clean redacted unavailable status when dataDir is inaccessible", async () => {
    const parent = makeTempDir();
    const notADir = path.join(parent, "CANARY_BAD_PARQUET_PATH");
    writeFileSync(notADir, "not a directory");
    process.env.HEXU_PARQUET_WRITER = path.join(parent, "missing-writer");
    delete process.env.PASEO_PARQUET_WRITER;

    const errSpy = spyOn(console, "error").mockImplementation(() => {});
    const { handler, dispose } = await setupParquet(notADir);
    try {
      const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
      expect(parsed.status).toBe("unavailable");
      expect(parsed.dataAt).toBeNull();
      expect(parsed.summary).toBeUndefined();
      expect(parsed.reason).toBeTruthy();
      expect(JSON.stringify(parsed)).not.toContain("CANARY_BAD_PARQUET_PATH");
    } finally {
      await dispose();
      errSpy.mockRestore();
    }
  });
});
