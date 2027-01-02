import { afterEach, describe, expect, spyOn, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { Store, type Saved } from "./store";
import { buildAgentFreezeSummary } from "./summary";
import { managerSummary } from "../shared/contracts";

const tempDirs: string[] = [];
const savedEnv = {
  HEXU_FREEZE_HELPER: process.env.HEXU_FREEZE_HELPER,
};

function restoreEnv() {
  if (savedEnv.HEXU_FREEZE_HELPER === undefined) delete process.env.HEXU_FREEZE_HELPER;
  else process.env.HEXU_FREEZE_HELPER = savedEnv.HEXU_FREEZE_HELPER;
}

function makeTempDir(prefix = "agent-freeze-summary-test-"): string {
  const dir = mkdtempSync(path.join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

function setupAgentFreeze(dataDir: string) {
  const handlers = new Map<string, (input: unknown, ctx: unknown) => unknown | Promise<unknown>>();
  const dispose = contribute({
    host: { id: "host-1", label: "Host" },
    dataDir,
    paseo: {},
    handle(contract: { name: string }, handler: (input: unknown, ctx: unknown) => unknown | Promise<unknown>) {
      handlers.set(contract.name, handler);
    },
    addHook: () => () => {},
  } as unknown as PluginServerContext);
  return {
    handler: handlers.get(managerSummary.name)!,
    dispose,
  };
}

afterEach(() => {
  restoreEnv();
  while (tempDirs.length > 0) rmSync(tempDirs.pop()!, { recursive: true, force: true });
});

describe("agent-freeze manager.summary contract", () => {
  test("declares managerSummary in manifest and serves headless zero-UI empty state", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { id: string; managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "agent-freeze",
      description: expect.any(String),
    });

    const dataDir = makeTempDir();
    const missingHelper = path.join(dataDir, "CANARY_HELPER_SECRET_BIN");
    process.env.HEXU_FREEZE_HELPER = missingHelper;

    const intervalSpy = spyOn(globalThis, "setInterval");
    const { handler, dispose } = setupAgentFreeze(dataDir);
    try {
      expect(handler).toBeDefined();
      const raw = await handler({}, { paseo: {} });
      const parsed = managerSummary.output.parse(raw);
      expect(parsed.version).toBe(1);
      expect(parsed.id).toBe("agent-freeze");
      expect(parsed.status).toBe("ok");
      expect(parsed.dataAt).toBeTruthy();
      expect(parsed.summary).toMatchObject({
        capabilities: {
          platform: process.platform,
          helperAvailable: false,
          helperSource: "missing",
          liveProbeChecked: false,
          memoryCapable: false,
          memoryDriver: null,
          diskCapability: "unavailable",
          criuAvailable: false,
          cgroupFreezeAvailable: false,
        },
        watcherCount: 0,
        configuredGuestCount: 0,
        checkpoints: {
          totalCount: 0,
          unreadableCount: 0,
          totalBytes: 0,
          latestRecordAt: null,
          byStatus: { preparing: 0, frozen: 0, checkpointed: 0, stale: 0, restoring: 0 },
          byMode: { suspend: 0, checkpoint: 0 },
          byKind: {},
          byDriver: {},
          guestBackedCount: 0,
          machineBackedCount: 0,
          scanTruncated: false,
        },
      });
      expect(parsed.warnings).toEqual([
        "Agent Freeze helper binary is not installed or configured.",
      ]);
      const serialized = JSON.stringify(parsed);
      expect(Buffer.byteLength(serialized, "utf8")).toBeLessThan(8192);
      expect(serialized).not.toContain("CANARY_HELPER_SECRET_BIN");
      expect(intervalSpy).not.toHaveBeenCalled();
    } finally {
      if (typeof dispose === "function") dispose();
      intervalSpy.mockRestore();
    }
  });

  test("serves populated checkpoint counts and redacts memory dumps, env secrets, tokens, private paths, and raw errors", async () => {
    const dirCanary = "CANARY_FREEZE_DIR_SECRET";
    const envSecretCanary = "sk-FIXTURE7BBF7";
    const bearerCanary = "Bearer CANARY_FREEZE_BEARER_TOKEN";
    const urlCredCanary = "https://user:CANARY_URL_PASS@internal.example/agent";
    const cwdCanary = "/home/alice/CANARY_PRIVATE_WORKSPACE_PATH";
    const sessionCanary = "ghp_FIXTURE42F";
    const dumpCanary = "CANARY_RAW_MEMORY_DUMP_BYTES_SECRET";
    const reasonCanary = "CANARY_RAW_ERROR_REASON_token=secret123";
    const guestCanary = "CANARY_GUEST_DISTRO_SECRET";
    const machineOwnerCanary = "CANARY_MACHINE_OWNER_SECRET";

    const dataDir = makeTempDir(`${dirCanary}-`);
    const fakeHelper = path.join(dataDir, "CANARY_HELPER_PATH_bin");
    writeFileSync(fakeHelper, "");
    process.env.HEXU_FREEZE_HELPER = fakeHelper;

    const store = new Store(dataDir);
    const ckpt1Path = store.prepare("agent-one", false);
    const ckpt2Path = store.prepare("agent-two", false);

    const rec1: Saved = {
      version: 1,
      agentId: "agent-one",
      workspaceId: "ws-secret-1",
      rootPid: 12345,
      treePids: [12345, 12346],
      size: 4096,
      timestamp: "2026-12-30T10:00:00.000Z",
      mode: "checkpoint",
      driver: "linux-criu",
      engine: "criu-image",
      kind: "criu-image",
      status: "checkpointed",
      reason: reasonCanary,
      boot: "CANARY_BOOT_UUID",
      checkpointPath: ckpt1Path,
      session: {
        provider: "claude",
        sessionId: sessionCanary,
        nativeHandle: urlCredCanary,
        cwd: cwdCanary,
        model: "opus",
        effort: "high",
        env: {
          API_KEY: envSecretCanary,
          AUTHORIZATION: bearerCanary,
        },
      },
      guest: { distro: guestCanary, directory: "/mnt/CANARY_GUEST_DIR" },
    };
    const rec2: Saved = {
      version: 2,
      agentId: "agent-two",
      workspaceId: "ws-secret-2",
      rootPid: null,
      treePids: [],
      size: 8192,
      timestamp: "2026-12-30T11:00:00.000Z",
      mode: "suspend",
      driver: "microvm",
      engine: "machine pause",
      kind: "microvm-snapshot",
      status: "frozen",
      boot: "CANARY_BOOT_UUID_2",
      checkpointPath: ckpt2Path,
      machine: {
        name: "hexu-private-vm",
        owner: machineOwnerCanary,
        socket: "/run/CANARY_SOCKET_SECRET.sock",
        overlay: "/var/CANARY_OVERLAY_SECRET",
        branchable: true,
      },
    };
    store.write(rec1);
    store.write(rec2);
    writeFileSync(path.join(ckpt1Path, "pages-1.img"), dumpCanary);

    // Corrupt checkpoint manifest should increment unreadableCount without leaking content.
    const corruptDir = path.join(store.root, "agent-corrupt");
    mkdirSync(corruptDir, { recursive: true });
    writeFileSync(path.join(corruptDir, "manifest.json"), "{corrupt CANARY_CORRUPT_MANIFEST");

    writeFileSync(
      path.join(dataDir, "guests.json"),
      JSON.stringify({ "agent-one": { distro: guestCanary, directory: "/mnt/CANARY_GUEST_DIR" } }),
    );

    const raw = await buildAgentFreezeSummary(dataDir, {
      watcherCount: 0,
      platform: "linux",
      env: { HEXU_FREEZE_HELPER: fakeHelper },
      probeCapabilities: async () => ({
        memory: "linux-cgroup",
        disk: "process-image",
        freezer: "Writable cgroup v2 detected. Requires an exclusive leaf.",
        criu: "Namespace probe passed. " + envSecretCanary,
        diagnostic: "Diagnostic with " + bearerCanary,
      }),
    });
    const parsed = managerSummary.output.parse(raw);

    expect(parsed.status).toBe("ok");
    expect(parsed.summary).toEqual({
      capabilities: {
        platform: "linux",
        hostDriver: "linux-cgroup",
        helperAvailable: true,
        helperSource: "env",
        liveProbeChecked: true,
        memoryCapable: true,
        memoryDriver: "linux-cgroup",
        diskCapability: "process-image",
        criuAvailable: true,
        cgroupFreezeAvailable: true,
      },
      watcherCount: 0,
      configuredGuestCount: 1,
      checkpoints: {
        totalCount: 2,
        unreadableCount: 1,
        totalBytes: 12288,
        latestRecordAt: "2026-12-30T11:00:00.000Z",
        byStatus: { preparing: 0, frozen: 1, checkpointed: 1, stale: 0, restoring: 0 },
        byMode: { suspend: 1, checkpoint: 1 },
        byKind: { "criu-image": 1, "microvm-snapshot": 1 },
        byDriver: { "linux-criu": 1, microvm: 1 },
        guestBackedCount: 1,
        machineBackedCount: 1,
        scanTruncated: false,
      },
    });
    expect(parsed.warnings).toEqual(["1 checkpoint manifest(s) could not be read."]);

    const serialized = JSON.stringify(parsed);
    expect(Buffer.byteLength(serialized, "utf8")).toBeLessThan(8192);
    for (const secret of [
      dirCanary,
      "CANARY_HELPER_PATH_bin",
      envSecretCanary,
      bearerCanary,
      "CANARY_FREEZE_BEARER_TOKEN",
      urlCredCanary,
      "CANARY_URL_PASS",
      cwdCanary,
      sessionCanary,
      dumpCanary,
      reasonCanary,
      guestCanary,
      "CANARY_GUEST_DIR",
      machineOwnerCanary,
      "CANARY_SOCKET_SECRET",
      "CANARY_OVERLAY_SECRET",
      "CANARY_BOOT_UUID",
      "CANARY_CORRUPT_MANIFEST",
      "agent-one",
      "agent-two",
      "ws-secret-1",
    ]) {
      expect(serialized).not.toContain(secret);
    }
  });

  test("returns clean redacted unavailable status when checkpoint storage is inaccessible", async () => {
    const dataDir = makeTempDir();
    const { handler, dispose } = setupAgentFreeze(dataDir);
    try {
      // Replace checkpoints directory with a regular file containing a secret in its content.
      const checkpointsPath = path.join(dataDir, "checkpoints");
      rmSync(checkpointsPath, { recursive: true, force: true });
      writeFileSync(checkpointsPath, "CANARY_BLOCKED_CHECKPOINTS_SECRET");

      const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
      expect(parsed.status).toBe("unavailable");
      expect(parsed.dataAt).toBeNull();
      expect(parsed.summary).toBeUndefined();
      expect(parsed.reason).toBeTruthy();
      expect(JSON.stringify(parsed)).not.toContain("CANARY_BLOCKED_CHECKPOINTS_SECRET");
      expect(JSON.stringify(parsed)).not.toContain(dataDir);
    } finally {
      if (typeof dispose === "function") dispose();
    }

    const parent = makeTempDir();
    const notADir = path.join(parent, "CANARY_BAD_FREEZE_PATH");
    writeFileSync(notADir, "not a directory");
    const parsedBad = managerSummary.output.parse(
      await buildAgentFreezeSummary(notADir, { watcherCount: 0 }),
    );
    expect(parsedBad.status).toBe("unavailable");
    expect(parsedBad.dataAt).toBeNull();
    expect(parsedBad.summary).toBeUndefined();
    expect(JSON.stringify(parsedBad)).not.toContain("CANARY_BAD_FREEZE_PATH");
  });
});
