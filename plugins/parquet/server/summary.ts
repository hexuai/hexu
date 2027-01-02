import { existsSync, lstatSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { PARQUET_SUMMARY_DESCRIPTION } from "../shared/contracts.js";

const MAX_DIR_ENTRIES = 2000;

export type ParquetBackendSource = "env_hexu" | "env_paseo" | "default_hexu" | "legacy_paseo" | "missing";

export interface ParquetWriterStats {
  running: boolean;
  disabled: boolean;
  stopped: boolean;
  blocked: boolean;
  hasPendingRestart: boolean;
  consecutiveFailures: number;
  queuedLineCount: number;
  queuedBytes: number;
  pendingDroppedCount: number;
  totalWrittenLines: number;
  totalDroppedLines: number;
}

export interface ParquetRuntimeState {
  programPath: string;
  backendSource: ParquetBackendSource;
  writerStats: ParquetWriterStats;
  hookCount: number;
  sessionEventCount: number;
  followedAgentTimelineCount: number;
  recorderGapCount: number;
}

export interface ParquetSummaryPayload {
  version: 1;
  id: "parquet";
  description: string;
  status: "ok" | "unavailable";
  dataAt: string | null;
  summary?: Record<string, unknown>;
  warnings?: string[];
  reason?: string;
}

function isEnoent(error: unknown): boolean {
  return Boolean(error && typeof error === "object" && (error as NodeJS.ErrnoException).code === "ENOENT");
}

function scanStorageDir(dataDir: string):
  | {
      ok: true;
      parquetFileCount: number;
      parquetTotalBytes: number;
      newestParquetAt: string | null;
      tempFilePresent: boolean;
      sqliteQueuePresent: boolean;
      sqliteQueueBytes: number;
      scanTruncated: boolean;
    }
  | { ok: false; reason: string } {
  let entries: string[];
  try {
    const dirStat = lstatSync(dataDir);
    if (!dirStat.isDirectory()) {
      return { ok: false, reason: "Unable to read local Parquet recorder storage." };
    }
    entries = readdirSync(dataDir);
  } catch (error) {
    if (isEnoent(error)) {
      return {
        ok: true,
        parquetFileCount: 0,
        parquetTotalBytes: 0,
        newestParquetAt: null,
        tempFilePresent: false,
        sqliteQueuePresent: false,
        sqliteQueueBytes: 0,
        scanTruncated: false,
      };
    }
    return { ok: false, reason: "Unable to read local Parquet recorder storage." };
  }

  const scanTruncated = entries.length > MAX_DIR_ENTRIES;
  const limited = entries.slice(0, MAX_DIR_ENTRIES);

  let parquetFileCount = 0;
  let parquetTotalBytes = 0;
  let newestParquetMs = -1;
  let tempFilePresent = false;
  let sqliteQueuePresent = false;
  let sqliteQueueBytes = 0;

  for (const name of limited) {
    const isParquet = name.endsWith(".parquet");
    const isTemp = name === "pending.parquet.tmp";
    const isQueue = name === "queue-v2.sqlite" || name === "queue-v2.sqlite-wal";
    if (!isParquet && !isTemp && !isQueue) continue;

    let stat;
    try {
      stat = lstatSync(join(dataDir, name));
    } catch {
      continue;
    }
    if (!stat.isFile()) continue;

    if (isParquet) {
      parquetFileCount += 1;
      parquetTotalBytes += stat.size;
      if (Number.isFinite(stat.mtimeMs) && stat.mtimeMs > newestParquetMs) {
        newestParquetMs = stat.mtimeMs;
      }
    } else if (isTemp) {
      tempFilePresent = true;
    } else if (isQueue) {
      if (name === "queue-v2.sqlite") sqliteQueuePresent = true;
      sqliteQueueBytes += stat.size;
    }
  }

  return {
    ok: true,
    parquetFileCount,
    parquetTotalBytes,
    newestParquetAt: newestParquetMs >= 0 ? new Date(newestParquetMs).toISOString() : null,
    tempFilePresent,
    sqliteQueuePresent,
    sqliteQueueBytes,
    scanTruncated,
  };
}

export function buildParquetSummary(
  dataDir: string,
  runtime: ParquetRuntimeState,
  now: Date = new Date(),
): ParquetSummaryPayload {
  const storage = scanStorageDir(dataDir);
  if (!storage.ok) {
    return {
      version: 1,
      id: "parquet",
      description: PARQUET_SUMMARY_DESCRIPTION,
      status: "unavailable",
      dataAt: null,
      reason: storage.reason,
    };
  }

  let binaryAvailable = false;
  try {
    binaryAvailable = Boolean(runtime.programPath) && existsSync(runtime.programPath);
  } catch {
    binaryAvailable = false;
  }

  const warnings: string[] = [];
  if (runtime.writerStats.disabled || !binaryAvailable) {
    warnings.push("Parquet writer binary is unavailable; event recording is disabled.");
  }
  if (runtime.writerStats.totalDroppedLines > 0) {
    warnings.push("One or more events were dropped while the writer buffer was full.");
  }
  if (runtime.recorderGapCount > 0) {
    warnings.push("One or more recorder subscription gaps were observed.");
  }
  if (storage.scanTruncated) {
    warnings.push(`Local Parquet storage scan reached the ${MAX_DIR_ENTRIES}-entry cap.`);
  }

  return {
    version: 1,
    id: "parquet",
    description: PARQUET_SUMMARY_DESCRIPTION,
    status: "ok",
    dataAt: now.toISOString(),
    summary: {
      backend: {
        source: runtime.backendSource,
        binaryAvailable,
        writerRunning: runtime.writerStats.running,
        writerDisabled: runtime.writerStats.disabled,
        writerStopped: runtime.writerStats.stopped,
        writerBlocked: runtime.writerStats.blocked,
        hasPendingRestart: runtime.writerStats.hasPendingRestart,
        consecutiveFailures: runtime.writerStats.consecutiveFailures,
      },
      buffer: {
        queuedLineCount: runtime.writerStats.queuedLineCount,
        queuedBytes: runtime.writerStats.queuedBytes,
        pendingDroppedCount: runtime.writerStats.pendingDroppedCount,
        totalWrittenLines: runtime.writerStats.totalWrittenLines,
        totalDroppedLines: runtime.writerStats.totalDroppedLines,
      },
      subscriptions: {
        hookCount: runtime.hookCount,
        sessionEventCount: runtime.sessionEventCount,
        followedAgentTimelineCount: runtime.followedAgentTimelineCount,
        recorderGapCount: runtime.recorderGapCount,
      },
      storage: {
        parquetFileCount: storage.parquetFileCount,
        parquetTotalBytes: storage.parquetTotalBytes,
        newestParquetAt: storage.newestParquetAt,
        tempFilePresent: storage.tempFilePresent,
        sqliteQueuePresent: storage.sqliteQueuePresent,
        sqliteQueueBytes: storage.sqliteQueueBytes,
        scanTruncated: storage.scanTruncated,
      },
    },
    ...(warnings.length > 0 ? { warnings } : {}),
  };
}
