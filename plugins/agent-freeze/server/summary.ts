import { lstatSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { AGENT_FREEZE_SUMMARY_DESCRIPTION } from "../shared/contracts";
import type { Capabilities, Driver, Kind } from "../shared/types";
import { helperPath, hostDriver } from "./drivers";

const MAX_MANIFEST_BYTES = 1024 * 1024;
const MAX_CHECKPOINT_SCAN = 500;
const CAPABILITY_PROBE_TIMEOUT_MS = 800;

const ALLOWED_DRIVERS = new Set<Driver>([
  "linux-cgroup",
  "linux-criu",
  "windows-win32",
  "macos-posix",
  "microvm",
  "wsl2-criu",
]);

const ALLOWED_KINDS = new Set<Kind>([
  "memory",
  "criu-image",
  "durable-session",
  "microvm-durable-session",
  "microvm-guest-criu",
  "microvm-snapshot",
]);

export interface AgentFreezeSummaryOptions {
  watcherCount: number;
  probeCapabilities?: () => Promise<Capabilities>;
  probeTimeoutMs?: number;
  platform?: string;
  env?: NodeJS.ProcessEnv;
  now?: Date;
}

export interface AgentFreezeSummaryPayload {
  version: 1;
  id: "agent-freeze";
  description: string;
  status: "ok" | "unavailable";
  dataAt: string | null;
  summary?: Record<string, unknown>;
  warnings?: string[];
  reason?: string;
}

function asPlainObject(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function isEnoent(error: unknown): boolean {
  return Boolean(error && typeof error === "object" && (error as NodeJS.ErrnoException).code === "ENOENT");
}

function detectHelper(
  platform: string,
  env: NodeJS.ProcessEnv,
): { available: boolean; source: "env" | "path_or_cargo" | "missing" } {
  try {
    helperPath(platform, env);
    return {
      available: true,
      source: env.HEXU_FREEZE_HELPER ? "env" : "path_or_cargo",
    };
  } catch {
    return { available: false, source: "missing" };
  }
}

async function boundedProbe(
  probe: () => Promise<Capabilities>,
  timeoutMs: number,
): Promise<Capabilities | null> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await new Promise<Capabilities | null>((resolve) => {
      let settled = false;
      const done = (value: Capabilities | null) => {
        if (settled) return;
        settled = true;
        if (timer !== undefined) {
          clearTimeout(timer);
          timer = undefined;
        }
        resolve(value);
      };
      timer = setTimeout(() => done(null), timeoutMs);
      timer.unref?.();
      Promise.resolve()
        .then(() => probe())
        .then(
          (caps) => done(caps),
          () => done(null),
        );
    });
  } finally {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  }
}

function countConfiguredGuests(dataDir: string): { count: number; unreadable: boolean } {
  const file = join(dataDir, "guests.json");
  let stat;
  try {
    stat = lstatSync(file);
  } catch (error) {
    if (isEnoent(error)) return { count: 0, unreadable: false };
    return { count: 0, unreadable: true };
  }
  if (!stat.isFile() || stat.size > MAX_MANIFEST_BYTES) {
    return { count: 0, unreadable: true };
  }
  try {
    const parsed = asPlainObject(JSON.parse(readFileSync(file, "utf8")));
    if (!parsed) return { count: 0, unreadable: true };
    return { count: Object.keys(parsed).length, unreadable: false };
  } catch {
    return { count: 0, unreadable: true };
  }
}

function scanCheckpoints(dataDir: string):
  | {
      ok: true;
      totalCount: number;
      unreadableCount: number;
      totalBytes: number;
      latestRecordAt: string | null;
      byStatus: Record<"preparing" | "frozen" | "checkpointed" | "stale" | "restoring", number>;
      byMode: Record<"suspend" | "checkpoint", number>;
      byKind: Record<string, number>;
      byDriver: Record<string, number>;
      guestBackedCount: number;
      machineBackedCount: number;
      scanTruncated: boolean;
    }
  | { ok: false; reason: string } {
  const root = join(dataDir, "checkpoints");
  let entries: string[];
  try {
    const rootStat = lstatSync(root);
    if (!rootStat.isDirectory()) {
      return { ok: false, reason: "Unable to read local Agent Freeze checkpoint storage." };
    }
    entries = readdirSync(root).filter((name) => !name.startsWith("."));
  } catch (error) {
    if (isEnoent(error)) {
      try {
        const dataStat = lstatSync(dataDir);
        if (!dataStat.isDirectory()) {
          return { ok: false, reason: "Unable to read local Agent Freeze checkpoint storage." };
        }
      } catch (dataErr) {
        if (!isEnoent(dataErr)) {
          return { ok: false, reason: "Unable to read local Agent Freeze checkpoint storage." };
        }
      }
      return {
        ok: true,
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
      };
    }
    return { ok: false, reason: "Unable to read local Agent Freeze checkpoint storage." };
  }

  const scanTruncated = entries.length > MAX_CHECKPOINT_SCAN;
  const scanned = entries.slice(0, MAX_CHECKPOINT_SCAN);

  const byStatus = { preparing: 0, frozen: 0, checkpointed: 0, stale: 0, restoring: 0 };
  const byMode = { suspend: 0, checkpoint: 0 };
  const byKind: Record<string, number> = {};
  const byDriver: Record<string, number> = {};

  let totalCount = 0;
  let unreadableCount = 0;
  let totalBytes = 0;
  let latestMs = -1;
  let guestBackedCount = 0;
  let machineBackedCount = 0;

  for (const id of scanned) {
    const dirPath = join(root, id);
    const manifestPath = join(dirPath, "manifest.json");
    try {
      const dirStat = lstatSync(dirPath);
      if (!dirStat.isDirectory()) {
        unreadableCount += 1;
        continue;
      }
      const fileStat = lstatSync(manifestPath);
      if (!fileStat.isFile() || fileStat.size > MAX_MANIFEST_BYTES) {
        unreadableCount += 1;
        continue;
      }
      const raw = asPlainObject(JSON.parse(readFileSync(manifestPath, "utf8")));
      if (!raw || (raw.version !== 1 && raw.version !== 2) || raw.agentId !== id) {
        unreadableCount += 1;
        continue;
      }

      totalCount += 1;
      if (typeof raw.size === "number" && Number.isFinite(raw.size) && raw.size >= 0) {
        totalBytes += Math.floor(raw.size);
      }

      const status = typeof raw.status === "string" ? raw.status : "";
      if (status in byStatus) {
        byStatus[status as keyof typeof byStatus] += 1;
      }

      const mode = typeof raw.mode === "string" ? raw.mode : "";
      if (mode === "suspend" || mode === "checkpoint") {
        byMode[mode] += 1;
      }

      const kind = typeof raw.kind === "string" ? raw.kind : "";
      if (ALLOWED_KINDS.has(kind as Kind)) {
        byKind[kind] = (byKind[kind] ?? 0) + 1;
      }

      const driver = typeof raw.driver === "string" ? raw.driver : "";
      if (ALLOWED_DRIVERS.has(driver as Driver)) {
        byDriver[driver] = (byDriver[driver] ?? 0) + 1;
      }

      if (typeof raw.timestamp === "string") {
        const ms = Date.parse(raw.timestamp);
        if (Number.isFinite(ms) && ms > latestMs) latestMs = ms;
      }

      if (raw.guest !== undefined && raw.guest !== null) guestBackedCount += 1;
      if (raw.machine !== undefined && raw.machine !== null) machineBackedCount += 1;
    } catch {
      unreadableCount += 1;
    }
  }

  return {
    ok: true,
    totalCount,
    unreadableCount,
    totalBytes,
    latestRecordAt: latestMs >= 0 ? new Date(latestMs).toISOString() : null,
    byStatus,
    byMode,
    byKind,
    byDriver,
    guestBackedCount,
    machineBackedCount,
    scanTruncated,
  };
}

export async function buildAgentFreezeSummary(
  dataDir: string,
  options: AgentFreezeSummaryOptions,
): Promise<AgentFreezeSummaryPayload> {
  const checkpoints = scanCheckpoints(dataDir);
  if (!checkpoints.ok) {
    return {
      version: 1,
      id: "agent-freeze",
      description: AGENT_FREEZE_SUMMARY_DESCRIPTION,
      status: "unavailable",
      dataAt: null,
      reason: checkpoints.reason,
    };
  }

  const platform = options.platform ?? process.platform;
  const env = options.env ?? process.env;
  const host = hostDriver(platform);
  const helper = detectHelper(platform, env);
  const guests = countConfiguredGuests(dataDir);

  let liveProbeChecked = false;
  let memoryDriver: Driver | null = null;
  let diskCapability: "process-image" | "session-durable" | "unavailable" = helper.available
    ? "session-durable"
    : "unavailable";
  let criuAvailable = false;
  let cgroupFreezeAvailable = false;

  if (helper.available && options.probeCapabilities) {
    const caps = await boundedProbe(
      options.probeCapabilities,
      options.probeTimeoutMs ?? CAPABILITY_PROBE_TIMEOUT_MS,
    );
    if (caps) {
      liveProbeChecked = true;
      memoryDriver = caps.memory && ALLOWED_DRIVERS.has(caps.memory) ? caps.memory : null;
      diskCapability = caps.disk === "process-image" ? "process-image" : "session-durable";
      criuAvailable = caps.disk === "process-image";
      cgroupFreezeAvailable =
        platform === "linux" &&
        typeof caps.freezer === "string" &&
        caps.freezer.startsWith("Writable cgroup v2 detected");
    }
  } else if (helper.available) {
    memoryDriver = host;
  }

  const warnings: string[] = [];
  if (!helper.available) {
    warnings.push("Agent Freeze helper binary is not installed or configured.");
  }
  if (checkpoints.unreadableCount > 0) {
    warnings.push(`${checkpoints.unreadableCount} checkpoint manifest(s) could not be read.`);
  }
  if (guests.unreadable) {
    warnings.push("Configured guest mapping file could not be read.");
  }
  if (checkpoints.scanTruncated) {
    warnings.push(`Checkpoint summary reached the ${MAX_CHECKPOINT_SCAN}-entry scan cap.`);
  }

  return {
    version: 1,
    id: "agent-freeze",
    description: AGENT_FREEZE_SUMMARY_DESCRIPTION,
    status: "ok",
    dataAt: (options.now ?? new Date()).toISOString(),
    summary: {
      capabilities: {
        platform,
        hostDriver: host,
        helperAvailable: helper.available,
        helperSource: helper.source,
        liveProbeChecked,
        memoryCapable: memoryDriver !== null,
        memoryDriver,
        diskCapability,
        criuAvailable,
        cgroupFreezeAvailable,
      },
      watcherCount: options.watcherCount,
      configuredGuestCount: guests.count,
      checkpoints: {
        totalCount: checkpoints.totalCount,
        unreadableCount: checkpoints.unreadableCount,
        totalBytes: checkpoints.totalBytes,
        latestRecordAt: checkpoints.latestRecordAt,
        byStatus: checkpoints.byStatus,
        byMode: checkpoints.byMode,
        byKind: checkpoints.byKind,
        byDriver: checkpoints.byDriver,
        guestBackedCount: checkpoints.guestBackedCount,
        machineBackedCount: checkpoints.machineBackedCount,
        scanTruncated: checkpoints.scanTruncated,
      },
    },
    ...(warnings.length > 0 ? { warnings } : {}),
  };
}
