import type { PluginServerHost } from "@getpaseo/plugin/server";
import {
  DEFAULT_RPC_TIMEOUT_MS,
  DEFAULT_RUN_LIMIT,
  DEFAULT_STALE_AFTER_MS,
  LEGACY_SPYDR_ID,
  MANAGER_PLUGIN_IDS,
  MANAGER_SPYDR_LIST_RPC_NAME,
  MAX_RUN_LIMIT,
  MAX_STALE_AFTER_MS,
  MIN_STALE_AFTER_MS,
  managerSpydrListOutputSchema,
  type AgentTargetSummary,
  type HiveAvailability,
  type HiveCompatibility,
  type HiveDeduplicationStats,
  type HiveFreshness,
  type HiveProjectedRun,
  type HiveProjectionScope,
  type HiveRunsGetInput,
  type HiveRunsGetOutput,
  type HiveRunsListInput,
  type HiveRunsListOutput,
  type ManagerSpydrListOutput,
  type SpydrCallSummary,
  type SpydrRunCounts,
  type SpydrRunSummary,
  type SpydrStatusFilter,
  type SpydrSummary,
  type SpydrTaskSummary,
  type WorkspaceCandidate,
} from "../shared/contracts";
import { redactText } from "./redact";

const MAX_WORKSPACE_PAGES = 20;
const WORKSPACE_PAGE_LIMIT = 100;
const MAX_AGENT_SCAN = 200;
const LEGACY_TITLE_PREFIXES = ["hive ", "spydr "] as const;
const ACTIVE_TASK_STATUSES = new Set([
  "working",
  "decomposing",
  "reviewing",
  "synthesizing",
  "aggregating",
]);

export type PluginRpcCaller = (
  pluginId: string,
  method: string,
  input: Record<string, unknown>,
  signal: AbortSignal,
) => Promise<unknown>;

export interface HiveProjectionDeps {
  paseo: unknown;
  host: PluginServerHost;
  rpcCaller?: PluginRpcCaller;
  managerPluginIds?: readonly string[];
  timeoutMs?: number;
  staleAfterMs?: number;
  signal?: AbortSignal;
  now?: () => Date;
}

interface LiveAgentInfo {
  id: string;
  title: string | null;
  workspaceId: string | null;
  parentAgentId: string | null;
  status: string;
  provider: string;
  archived: boolean;
  isHiveOrSpydr: boolean;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function nonEmptyString(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function emptySpydrSummary(): SpydrSummary {
  return {
    totalRuns: 0,
    activeRuns: 0,
    awaitingApprovalCount: 0,
    pausedRuns: 0,
    failedRuns: 0,
    closedRuns: 0,
    activeCallCount: 0,
    queuedCallCount: 0,
    totalTasks: 0,
  };
}

export function emptyDeduplicationStats(): HiveDeduplicationStats {
  return {
    duplicateRunsRemoved: 0,
    duplicateTasksRemoved: 0,
    duplicateCallsRemoved: 0,
    duplicateFallbackAgentsRemoved: 0,
  };
}

function isRunActive(run: Pick<SpydrRunSummary, "status" | "paused">): boolean {
  if (run.paused) return false;
  return (
    run.status !== "closed" &&
    run.status !== "failed" &&
    run.status !== "awaiting_approval"
  );
}

export function summarizeRuns(runs: readonly SpydrRunSummary[]): SpydrSummary {
  let activeRuns = 0;
  let awaitingApprovalCount = 0;
  let pausedRuns = 0;
  let failedRuns = 0;
  let closedRuns = 0;
  let activeCallCount = 0;
  let queuedCallCount = 0;
  let totalTasks = 0;

  for (const run of runs) {
    totalTasks += run.taskCount;
    activeCallCount += run.activeCallCount;
    queuedCallCount += run.queuedCallCount;
    if (run.status === "awaiting_approval") awaitingApprovalCount += 1;
    else if (run.status === "failed") failedRuns += 1;
    else if (run.status === "closed") closedRuns += 1;
    else if (run.paused) pausedRuns += 1;
    else activeRuns += 1;
  }

  return {
    totalRuns: runs.length,
    activeRuns,
    awaitingApprovalCount,
    pausedRuns,
    failedRuns,
    closedRuns,
    activeCallCount,
    queuedCallCount,
    totalTasks,
  };
}

function clampStaleAfterMs(value: number | undefined): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return DEFAULT_STALE_AFTER_MS;
  return Math.max(MIN_STALE_AFTER_MS, Math.min(MAX_STALE_AFTER_MS, Math.floor(value)));
}

function clampTimeoutMs(value: number | undefined): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return DEFAULT_RPC_TIMEOUT_MS;
  return Math.max(200, Math.min(10_000, Math.floor(value)));
}

function parseTimestampMs(raw: unknown): number | null {
  if (typeof raw === "number" && Number.isFinite(raw) && raw > 0) {
    // Treat Unix seconds (< 1e12) vs milliseconds deterministically.
    return raw < 1_000_000_000_000 ? Math.floor(raw * 1000) : Math.floor(raw);
  }
  if (typeof raw === "string") {
    const trimmed = raw.trim();
    if (!trimmed) return null;
    if (/^\d+$/.test(trimmed)) {
      return parseTimestampMs(Number(trimmed));
    }
    const parsed = Date.parse(trimmed);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
}

class RpcTimeoutError extends Error {
  constructor(timeoutMs: number) {
    super(`Manager spydrList RPC timed out after ${timeoutMs}ms.`);
    this.name = "RpcTimeoutError";
  }
}

class RpcCancelledError extends Error {
  constructor() {
    super("Hive projection cancelled.");
    this.name = "RpcCancelledError";
  }
}

function isAccessDeniedError(error: unknown): boolean {
  const rec = asRecord(error);
  if (rec?.code === "access_denied") return true;
  if (!(error instanceof Error)) return false;
  if (error.name === "PluginAccessDeniedError") return true;
  return /\b(?:not authorized|access[_ ]denied|permission denied|forbidden|daemon\.manage)\b/i.test(
    error.message,
  );
}

function isTransportOrScopeClosedError(error: unknown): boolean {
  const rec = asRecord(error);
  if (rec?.code === "DAEMON_CONNECTION_LOST") return true;
  if (!(error instanceof Error)) return false;
  return /\b(?:transport not connected|call scope ended|paseo api is disposed)\b/i.test(
    error.message,
  );
}

/**
 * Resolves the caller-scoped inter-plugin RPC invoker.
 *
 * Matches real `DaemonClient.invokePluginRpc(pluginId, method, input) -> Promise<output>`
 * exposed on caller-scoped `CallerPaseoApi` (exact 3 args, no AbortSignal 4th arg, unwrapped
 * `payload.output`). Never falls back to an ambient/service-account `server.paseo` client.
 */
function resolveRpcCaller(paseo: unknown, explicit?: PluginRpcCaller): PluginRpcCaller | null {
  if (explicit) return explicit;
  if (!paseo || typeof paseo !== "object") return null;
  const candidate = (paseo as { invokePluginRpc?: unknown }).invokePluginRpc;
  if (typeof candidate === "function") {
    return (pluginId, method, input) =>
      (candidate as (pluginId: string, method: string, input: unknown) => Promise<unknown>).call(
        paseo,
        pluginId,
        method,
        input,
      );
  }
  return null;
}

async function withTimeout<T>(
  timeoutMs: number,
  parentSignal: AbortSignal | undefined,
  run: (signal: AbortSignal) => Promise<T>,
): Promise<T> {
  if (parentSignal?.aborted) {
    throw new RpcCancelledError();
  }
  const controller = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let onParentAbort: (() => void) | undefined;
  try {
    return await new Promise<T>((resolve, reject) => {
      let settled = false;
      const done = (fn: () => void) => {
        if (settled) return;
        settled = true;
        if (timer) clearTimeout(timer);
        fn();
      };
      onParentAbort = () => {
        const err = new RpcCancelledError();
        controller.abort(parentSignal?.reason ?? err);
        done(() => reject(err));
      };
      if (parentSignal) {
        if (parentSignal.aborted) {
          onParentAbort();
          return;
        }
        parentSignal.addEventListener("abort", onParentAbort, { once: true });
      }
      timer = setTimeout(() => {
        const err = new RpcTimeoutError(timeoutMs);
        controller.abort(err);
        done(() => reject(err));
      }, timeoutMs);
      Promise.resolve()
        .then(() => run(controller.signal))
        .then(
          (value) => done(() => resolve(value)),
          (error) => done(() => reject(error)),
        );
    });
  } finally {
    if (timer) clearTimeout(timer);
    if (parentSignal && onParentAbort) parentSignal.removeEventListener("abort", onParentAbort);
  }
}

function toWorkspaceCandidate(raw: unknown): WorkspaceCandidate | null {
  const rec = asRecord(raw);
  if (!rec) return null;
  const inner = asRecord(rec.workspace) ?? rec;
  const id = nonEmptyString(inner.id);
  if (!id) return null;
  const name = nonEmptyString(inner.name) ?? id;
  const projectDisplayName = nonEmptyString(inner.projectDisplayName);
  const branch = nonEmptyString(inner.branch);
  const workspaceDirectory =
    nonEmptyString(inner.workspaceDirectory) ??
    nonEmptyString(inner.directory) ??
    nonEmptyString(inner.cwd) ??
    "";
  const displayLabel =
    projectDisplayName && projectDisplayName !== name
      ? `${projectDisplayName} / ${name}`
      : name;
  return {
    id,
    name,
    projectDisplayName,
    branch,
    workspaceDirectory,
    displayLabel,
  };
}

async function listCallerWorkspaces(paseo: unknown): Promise<
  | { ok: true; workspaces: WorkspaceCandidate[]; truncated: boolean }
  | { ok: false; reason: string }
> {
  const workspacesApi = asRecord(asRecord(paseo)?.workspaces);
  const listFn = workspacesApi?.list;
  if (typeof listFn !== "function") {
    return { ok: false, reason: "Daemon workspace list API is unavailable." };
  }

  const byId = new Map<string, WorkspaceCandidate>();
  const seenCursors = new Set<string>();
  let cursor: string | undefined;
  let truncated = false;

  try {
    for (let page = 0; page < MAX_WORKSPACE_PAGES; page += 1) {
      const response = await (
        listFn as (opts?: { page?: { limit?: number; cursor?: string } }) => Promise<unknown>
      ).call(workspacesApi, {
        page: cursor ? { limit: WORKSPACE_PAGE_LIMIT, cursor } : { limit: WORKSPACE_PAGE_LIMIT },
      });
      const rec = asRecord(response);
      const entries = Array.isArray(rec?.entries) ? rec.entries : [];
      for (const entry of entries) {
        const candidate = toWorkspaceCandidate(entry);
        if (candidate && !byId.has(candidate.id)) {
          byId.set(candidate.id, candidate);
        }
      }
      const pageInfo = asRecord(rec?.pageInfo);
      const hasMore = pageInfo?.hasMore === true;
      const nextCursor = nonEmptyString(pageInfo?.nextCursor);
      if (!hasMore || !nextCursor) {
        truncated = false;
        break;
      }
      if (seenCursors.has(nextCursor) || page + 1 >= MAX_WORKSPACE_PAGES) {
        truncated = true;
        break;
      }
      seenCursors.add(nextCursor);
      cursor = nextCursor;
    }
    return { ok: true, workspaces: [...byId.values()], truncated };
  } catch (error) {
    const detail = error instanceof Error ? redactText(error.message, 180) : "";
    return {
      ok: false,
      reason: detail || "Unable to list caller-scoped workspaces.",
    };
  }
}

function resolveWorkspaceScope(
  workspaces: readonly WorkspaceCandidate[],
  input: { workspaceId?: string; workspace?: string },
):
  | { status: "none" }
  | { status: "resolved"; workspace: WorkspaceCandidate }
  | { status: "ambiguous"; query: string; candidates: WorkspaceCandidate[] }
  | { status: "not_found"; query: string } {
  const explicitId = nonEmptyString(input.workspaceId);
  if (explicitId) {
    const exact = workspaces.find((ws) => ws.id === explicitId);
    if (exact) return { status: "resolved", workspace: exact };
    return { status: "not_found", query: explicitId };
  }

  const query = nonEmptyString(input.workspace);
  if (!query) return { status: "none" };
  const qLower = query.toLowerCase();

  const exactId = workspaces.find((ws) => ws.id === query);
  if (exactId) return { status: "resolved", workspace: exactId };

  const exactMatches = workspaces.filter(
    (ws) =>
      ws.name.toLowerCase() === qLower ||
      ws.displayLabel.toLowerCase() === qLower ||
      ws.workspaceDirectory.toLowerCase() === qLower,
  );
  if (exactMatches.length === 1) return { status: "resolved", workspace: exactMatches[0] };
  if (exactMatches.length > 1) {
    return { status: "ambiguous", query, candidates: exactMatches };
  }

  const partialMatches = workspaces.filter(
    (ws) =>
      ws.name.toLowerCase().includes(qLower) ||
      ws.displayLabel.toLowerCase().includes(qLower) ||
      (ws.branch ?? "").toLowerCase().includes(qLower) ||
      ws.workspaceDirectory.toLowerCase().includes(qLower),
  );
  if (partialMatches.length === 1) return { status: "resolved", workspace: partialMatches[0] };
  if (partialMatches.length > 1) {
    return { status: "ambiguous", query, candidates: partialMatches };
  }

  return { status: "not_found", query };
}

function extractParentAgentId(raw: Record<string, unknown>): string | null {
  const labels = asRecord(raw.labels);
  const fromCanonicalLabel = nonEmptyString(labels?.["paseo.parent-agent-id"]);
  if (fromCanonicalLabel) return fromCanonicalLabel;
  const direct = nonEmptyString(raw.parentAgentId);
  if (direct) return direct;
  const parent = asRecord(raw.parent);
  const parentId = nonEmptyString(parent?.agentId) ?? nonEmptyString(parent?.id);
  if (parentId) return parentId;
  return nonEmptyString(labels?.["paseo.parentAgentId"]) ?? nonEmptyString(labels?.parentAgentId);
}

function isLegacyOrHiveAgent(raw: Record<string, unknown>, title: string | null): boolean {
  if (title) {
    const lower = title.toLowerCase();
    for (const prefix of LEGACY_TITLE_PREFIXES) {
      if (lower.startsWith(prefix)) return true;
    }
  }
  const data = asRecord(raw.pluginData) ?? asRecord(raw.data);
  if (data && ("hive" in data || "spydr" in data || "hive.runId" in data || "spydr.runId" in data)) {
    return true;
  }
  const labels = asRecord(raw.labels);
  if (labels && ("hive.runId" in labels || "spydr.runId" in labels)) {
    return true;
  }
  return false;
}

async function listCallerAgents(paseo: unknown): Promise<{
  available: boolean;
  complete: boolean;
  byId: Map<string, LiveAgentInfo>;
}> {
  const agentsApi = asRecord(asRecord(paseo)?.agents);
  const listFn = agentsApi?.list;
  if (typeof listFn !== "function") {
    return { available: false, complete: false, byId: new Map() };
  }
  try {
    const response = await (
      listFn as (opts?: { page?: { limit?: number } }) => Promise<unknown>
    ).call(agentsApi, { page: { limit: MAX_AGENT_SCAN } });
    const rec = asRecord(response);
    const entries = Array.isArray(rec?.entries) ? rec.entries : [];
    const pageInfo = asRecord(rec?.pageInfo);
    const complete = pageInfo?.hasMore !== true;
    const byId = new Map<string, LiveAgentInfo>();

    for (const entry of entries) {
      const entryRec = asRecord(entry);
      if (!entryRec) continue;
      const agent = asRecord(entryRec.agent) ?? entryRec;
      const id = nonEmptyString(agent.id);
      if (!id || byId.has(id)) continue;
      const title = nonEmptyString(agent.title);
      const workspaceId = nonEmptyString(agent.workspaceId);
      const archived = Boolean(nonEmptyString(agent.archivedAt));
      byId.set(id, {
        id,
        title,
        workspaceId,
        parentAgentId: extractParentAgentId(agent),
        status: nonEmptyString(agent.status) ?? "unknown",
        provider: nonEmptyString(agent.provider) ?? "",
        archived,
        isHiveOrSpydr: isLegacyOrHiveAgent(agent, title),
      });
    }
    return { available: true, complete, byId };
  } catch {
    return { available: false, complete: false, byId: new Map() };
  }
}

function shouldPreferCall(candidate: SpydrCallSummary, existing: SpydrCallSummary): boolean {
  if (!candidate.queued && existing.queued) return true;
  if (candidate.queued && !existing.queued) return false;
  return (candidate.since ?? -1) > (existing.since ?? -1);
}

function shouldPreferTask(candidate: SpydrTaskSummary, existing: SpydrTaskSummary): boolean {
  const candidateTime = candidate.ended ?? candidate.began ?? -1;
  const existingTime = existing.ended ?? existing.began ?? -1;
  if (candidateTime !== existingTime) return candidateTime > existingTime;
  if (candidate.activeCalls.length !== existing.activeCalls.length) {
    return candidate.activeCalls.length > existing.activeCalls.length;
  }
  if (candidate.hasResult !== existing.hasResult) return candidate.hasResult;
  return false;
}

function shouldPreferRun(candidate: SpydrRunSummary, existing: SpydrRunSummary): boolean {
  const candidateTime = candidate.ended ?? candidate.began ?? -1;
  const existingTime = existing.ended ?? existing.began ?? -1;
  if (candidateTime !== existingTime) return candidateTime > existingTime;
  if (candidate.tasks.length !== existing.tasks.length) {
    return candidate.tasks.length > existing.tasks.length;
  }
  if (candidate.taskCount !== existing.taskCount) {
    return candidate.taskCount > existing.taskCount;
  }
  if (candidate.activeCallCount !== existing.activeCallCount) {
    return candidate.activeCallCount > existing.activeCallCount;
  }
  return false;
}

function computeRunCountsFromTasks(tasks: readonly SpydrTaskSummary[]): SpydrRunCounts {
  let needsYou = 0;
  let atWork = 0;
  let failed = 0;
  let waiting = 0;
  let done = 0;
  for (const task of tasks) {
    if (task.status === "awaiting_approval") {
      needsYou += 1;
    } else if (task.status === "failed") {
      failed += 1;
    } else if (task.status === "closed") {
      done += 1;
    } else if (
      !task.paused &&
      (task.activeCalls.some((call) => !call.queued) || ACTIVE_TASK_STATUSES.has(task.status))
    ) {
      atWork += 1;
    } else {
      waiting += 1;
    }
  }
  return { needsYou, atWork, failed, waiting, done };
}

function normalizeAndDeduplicateRuns(
  rawRuns: readonly SpydrRunSummary[],
  stats: HiveDeduplicationStats,
): SpydrRunSummary[] {
  const runOrder: number[] = [];
  const runMap = new Map<number, SpydrRunSummary>();

  for (const run of rawRuns) {
    const existing = runMap.get(run.id);
    if (!existing) {
      runOrder.push(run.id);
      runMap.set(run.id, run);
    } else {
      stats.duplicateRunsRemoved += 1;
      if (shouldPreferRun(run, existing)) {
        runMap.set(run.id, run);
      }
    }
  }

  const out: SpydrRunSummary[] = [];
  for (const runId of runOrder) {
    const run = runMap.get(runId)!;
    const taskOrder: number[] = [];
    const taskMap = new Map<number, SpydrTaskSummary>();

    for (const task of run.tasks) {
      const existing = taskMap.get(task.id);
      if (!existing) {
        taskOrder.push(task.id);
        taskMap.set(task.id, task);
      } else {
        stats.duplicateTasksRemoved += 1;
        if (shouldPreferTask(task, existing)) {
          taskMap.set(task.id, task);
        }
      }
    }

    const dedupTasks: SpydrTaskSummary[] = [];
    let activeCallCount = 0;
    let queuedCallCount = 0;

    for (const taskId of taskOrder) {
      const task = taskMap.get(taskId)!;
      const seenChildIds = new Set<number>();
      const childIds: number[] = [];
      for (const cid of task.childIds) {
        if (!seenChildIds.has(cid)) {
          seenChildIds.add(cid);
          childIds.push(cid);
        }
      }

      const callOrder: string[] = [];
      const callMap = new Map<string, SpydrCallSummary>();
      for (const call of task.activeCalls) {
        const cleanAgentId = call.agentId.trim();
        const key = cleanAgentId
          ? `agent:${cleanAgentId}`
          : `slot:${call.taskId}:${call.role}:${call.seat}`;
        const existing = callMap.get(key);
        if (!existing) {
          callOrder.push(key);
          callMap.set(key, call);
        } else {
          stats.duplicateCallsRemoved += 1;
          if (shouldPreferCall(call, existing)) {
            callMap.set(key, call);
          }
        }
      }

      const activeCalls = callOrder.map((key) => callMap.get(key)!);
      for (const call of activeCalls) {
        if (call.queued) queuedCallCount += 1;
        else activeCallCount += 1;
      }

      dedupTasks.push({
        ...task,
        childIds,
        activeCalls,
      });
    }

    const hasTasks = dedupTasks.length > 0;
    out.push({
      ...run,
      tasks: dedupTasks,
      taskCount: hasTasks ? dedupTasks.length : run.taskCount,
      counts: hasTasks ? computeRunCountsFromTasks(dedupTasks) : run.counts,
      activeCallCount: hasTasks ? activeCallCount : run.activeCallCount,
      queuedCallCount: hasTasks ? queuedCallCount : run.queuedCallCount,
    });
  }

  return out;
}

function collectRunAgentIds(runs: readonly SpydrRunSummary[]): Set<string> {
  const ids = new Set<string>();
  for (const run of runs) {
    if (run.failedChat) ids.add(run.failedChat);
    for (const task of run.tasks) {
      if (task.failedChat) ids.add(task.failedChat);
      for (const call of task.activeCalls) {
        const clean = call.agentId.trim();
        if (clean) ids.add(clean);
      }
    }
  }
  return ids;
}

function deduplicateFallbackAgents(
  candidates: readonly AgentTargetSummary[],
  runAgentIds: ReadonlySet<string>,
  stats: HiveDeduplicationStats,
): AgentTargetSummary[] {
  const seen = new Set<string>();
  const out: AgentTargetSummary[] = [];
  for (const agent of candidates) {
    const id = agent.agentId.trim();
    if (!id) continue;
    if (seen.has(id) || runAgentIds.has(id)) {
      stats.duplicateFallbackAgentsRemoved += 1;
      continue;
    }
    seen.add(id);
    out.push({ ...agent, agentId: id });
  }
  return out;
}

async function invokeManagerSpydrList(
  rpcCaller: PluginRpcCaller,
  managerPluginIds: readonly string[],
  input: Record<string, unknown>,
  timeoutMs: number,
  parentSignal: AbortSignal | undefined,
): Promise<
  | { ok: true; pluginId: string; data: ManagerSpydrListOutput }
  | { ok: false; pluginId: string | null; reason: string }
> {
  let lastReason = "Manager spydrList RPC is unavailable.";
  let lastPluginId: string | null = null;

  for (const pluginId of managerPluginIds) {
    if (parentSignal?.aborted) {
      return { ok: false, pluginId: lastPluginId, reason: "Hive projection cancelled." };
    }
    lastPluginId = pluginId;
    try {
      const raw = await withTimeout(timeoutMs, parentSignal, (signal) =>
        rpcCaller(pluginId, MANAGER_SPYDR_LIST_RPC_NAME, input, signal),
      );
      const parsed = managerSpydrListOutputSchema.safeParse(raw);
      if (parsed.success) {
        return { ok: true, pluginId, data: parsed.data };
      }
      // The target Manager plugin answered with an invalid payload; fail closed without masking via fallback IDs.
      return {
        ok: false,
        pluginId,
        reason: `Manager plugin "${pluginId}" returned a malformed ${MANAGER_SPYDR_LIST_RPC_NAME} payload.`,
      };
    } catch (error) {
      if (parentSignal?.aborted || error instanceof RpcCancelledError) {
        return { ok: false, pluginId, reason: "Hive projection cancelled." };
      }
      const msg = error instanceof Error ? redactText(error.message, 180) : "";
      lastReason = msg || `Manager plugin "${pluginId}" RPC ${MANAGER_SPYDR_LIST_RPC_NAME} failed.`;
      // Fail closed immediately on timeouts, authorization denials (daemon.manage), or closed caller sessions.
      if (
        error instanceof RpcTimeoutError ||
        isAccessDeniedError(error) ||
        isTransportOrScopeClosedError(error)
      ) {
        return { ok: false, pluginId, reason: lastReason };
      }
    }
  }

  return { ok: false, pluginId: lastPluginId, reason: lastReason };
}

function matchesStatusFilter(run: SpydrRunSummary, filter: SpydrStatusFilter): boolean {
  switch (filter) {
    case "all":
      return true;
    case "active":
      return isRunActive(run);
    case "awaiting_approval":
      return run.status === "awaiting_approval";
    case "paused":
      return run.paused && run.status !== "closed" && run.status !== "failed";
    case "failed":
      return run.status === "failed";
    case "closed":
      return run.status === "closed";
  }
}

function runMatchesQuery(run: SpydrRunSummary, qLower: string): boolean {
  if (!qLower) return true;
  if (String(run.id) === qLower) return true;
  if (run.title.toLowerCase().includes(qLower)) return true;
  if (run.description.toLowerCase().includes(qLower)) return true;
  if ((run.workspaceName ?? "").toLowerCase().includes(qLower)) return true;
  return run.tasks.some((t) => t.title.toLowerCase().includes(qLower) || String(t.id) === qLower);
}

function buildCompatibility(managerPluginId: string | null): HiveCompatibility {
  return {
    legacyId: LEGACY_SPYDR_ID,
    legacyView: LEGACY_SPYDR_ID,
    managerRpc: MANAGER_SPYDR_LIST_RPC_NAME,
    managerPluginId,
  };
}

function makeUnavailableListOutput(params: {
  nowIso: string;
  hostId: string;
  managerPluginId: string | null;
  reason: string;
  message?: string;
  callerWorkspaceCount?: number;
  workspace?: WorkspaceCandidate | null;
  ambiguousWorkspaces?: WorkspaceCandidate[];
  fallbackAgents?: AgentTargetSummary[];
  omittedOutOfScopeFallbackAgentCount?: number;
  deduplication?: HiveDeduplicationStats;
  warnings?: string[];
}): HiveRunsListOutput {
  const scope: HiveProjectionScope = {
    hostId: params.hostId,
    workspaceId: params.workspace?.id ?? null,
    workspaceName: params.workspace?.displayLabel ?? null,
    callerWorkspaceCount: params.callerWorkspaceCount ?? 0,
    omittedOutOfScopeRunCount: 0,
    omittedOutOfScopeFallbackAgentCount: params.omittedOutOfScopeFallbackAgentCount ?? 0,
  };
  return {
    ok: false,
    readOnly: true,
    schedulerAuthority: false,
    availability: "unavailable",
    freshness: "unavailable",
    stale: false,
    staleAgeMs: null,
    staleReasons: [],
    observedAt: params.nowIso,
    snapshotAt: null,
    source: "unavailable",
    reason: params.reason,
    compatibility: buildCompatibility(params.managerPluginId),
    scope,
    deduplication: params.deduplication ?? emptyDeduplicationStats(),
    uiConnected: false,
    enabled: false,
    elsewhere: false,
    screen: null,
    activeRunId: null,
    selectedTaskId: null,
    workspace: params.workspace ?? null,
    ambiguousWorkspaces: params.ambiguousWorkspaces ?? [],
    summary: emptySpydrSummary(),
    settings: null,
    draft: null,
    runs: [],
    fallbackAgents: params.fallbackAgents ?? [],
    warnings: params.warnings ?? [],
    message: params.message ?? params.reason,
  };
}

export async function projectHiveRunsList(
  deps: HiveProjectionDeps,
  rawInput: HiveRunsListInput = {},
): Promise<HiveRunsListOutput> {
  const now = deps.now ? deps.now() : new Date();
  const nowMs = now.getTime();
  const nowIso = now.toISOString();
  const hostId = deps.host.id;
  const managerPluginIds = deps.managerPluginIds ?? MANAGER_PLUGIN_IDS;
  const timeoutMs = clampTimeoutMs(deps.timeoutMs);
  const staleAfterMs = clampStaleAfterMs(rawInput.staleAfterMs ?? deps.staleAfterMs);
  const allowStale = rawInput.allowStale !== false;
  const statusFilter: SpydrStatusFilter = rawInput.status ?? "all";
  const includeTasks = rawInput.includeTasks !== false;
  const limit = Math.max(1, Math.min(MAX_RUN_LIMIT, rawInput.limit ?? DEFAULT_RUN_LIMIT));
  const warnings: string[] = [];

  if (deps.signal?.aborted) {
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: null,
      reason: "Hive projection cancelled.",
    });
  }

  // 1. Host scope check (fail closed on mismatch).
  const requestedHostId = nonEmptyString(rawInput.hostId);
  if (requestedHostId && requestedHostId !== hostId) {
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: null,
      reason: `Requested host "${redactText(requestedHostId, 64)}" does not match this daemon host.`,
    });
  }

  // 2. Caller-scoped workspaces (mandatory for defense-in-depth workspace allowlist).
  const wsListRes = await listCallerWorkspaces(deps.paseo);
  if (!wsListRes.ok) {
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: null,
      reason: wsListRes.reason,
    });
  }
  const callerWorkspaces = wsListRes.workspaces;
  if (wsListRes.truncated) {
    warnings.push("Caller workspace listing reached the pagination limit; unlisted workspaces are excluded.");
  }
  const visibleWorkspaceIds = new Set(callerWorkspaces.map((ws) => ws.id));
  const workspaceNames = new Map(callerWorkspaces.map((ws) => [ws.id, ws.displayLabel]));

  // 3. Resolve requested workspace scope strictly against caller-visible workspaces.
  const wsScope = resolveWorkspaceScope(callerWorkspaces, {
    workspaceId: rawInput.workspaceId,
    workspace: rawInput.workspace,
  });
  if (wsScope.status === "ambiguous") {
    const labels = wsScope.candidates.map((c) => `${c.displayLabel} (${c.id})`).join(", ");
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: null,
      callerWorkspaceCount: callerWorkspaces.length,
      ambiguousWorkspaces: wsScope.candidates,
      reason: `Workspace "${redactText(wsScope.query, 80)}" matched multiple visible workspaces.`,
      message: `Workspace "${redactText(wsScope.query, 80)}" matched multiple visible workspaces: ${labels}. Specify workspaceId.`,
      warnings,
    });
  }
  if (wsScope.status === "not_found") {
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: null,
      callerWorkspaceCount: callerWorkspaces.length,
      reason: `No visible workspace matched "${redactText(wsScope.query, 80)}".`,
      warnings,
    });
  }
  const resolvedWs = wsScope.status === "resolved" ? wsScope.workspace : null;

  // 4. Observe caller-scoped live agents for cross-check staleness and fallback observation.
  const liveAgentsPromise = listCallerAgents(deps.paseo);

  // 5. Call existing Manager spydrList (`manager.hive.list`) RPC via caller-scoped SDK RPC.
  const rpcCaller = resolveRpcCaller(deps.paseo, deps.rpcCaller);
  if (!rpcCaller) {
    const liveAgents = await liveAgentsPromise;
    const dedup = emptyDeduplicationStats();
    let omittedFallback = 0;
    const observedFallback: AgentTargetSummary[] = [];
    for (const agent of liveAgents.byId.values()) {
      if (agent.archived || !agent.isHiveOrSpydr) continue;
      const inScope = resolvedWs
        ? agent.workspaceId === resolvedWs.id
        : agent.workspaceId !== null && visibleWorkspaceIds.has(agent.workspaceId);
      if (!inScope) {
        omittedFallback += 1;
        continue;
      }
      observedFallback.push({
        agentId: agent.id,
        title: agent.title,
        workspaceId: agent.workspaceId,
        workspaceName: agent.workspaceId ? (workspaceNames.get(agent.workspaceId) ?? null) : null,
        parentAgentId: agent.parentAgentId,
        status: agent.status,
        provider: agent.provider,
      });
    }
    const dedupFallback = deduplicateFallbackAgents(observedFallback, new Set(), dedup);
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: null,
      callerWorkspaceCount: callerWorkspaces.length,
      workspace: resolvedWs,
      fallbackAgents: dedupFallback,
      omittedOutOfScopeFallbackAgentCount: omittedFallback,
      deduplication: dedup,
      reason:
        "Plugin-to-plugin RPC (invokePluginRpc) is unavailable on this daemon; Manager spydrList cannot be queried.",
      warnings,
    });
  }

  const managerInput: Record<string, unknown> = {
    status: "all",
    includeTasks: true,
    limit: MAX_RUN_LIMIT,
    ...(resolvedWs ? { workspaceId: resolvedWs.id } : {}),
  };

  const [rpcRes, liveAgents] = await Promise.all([
    invokeManagerSpydrList(rpcCaller, managerPluginIds, managerInput, timeoutMs, deps.signal),
    liveAgentsPromise,
  ]);

  if (!rpcRes.ok) {
    const dedup = emptyDeduplicationStats();
    let omittedFallback = 0;
    const observedFallback: AgentTargetSummary[] = [];
    for (const agent of liveAgents.byId.values()) {
      if (agent.archived || !agent.isHiveOrSpydr) continue;
      const inScope = resolvedWs
        ? agent.workspaceId === resolvedWs.id
        : agent.workspaceId !== null && visibleWorkspaceIds.has(agent.workspaceId);
      if (!inScope) {
        omittedFallback += 1;
        continue;
      }
      observedFallback.push({
        agentId: agent.id,
        title: agent.title,
        workspaceId: agent.workspaceId,
        workspaceName: agent.workspaceId ? (workspaceNames.get(agent.workspaceId) ?? null) : null,
        parentAgentId: agent.parentAgentId,
        status: agent.status,
        provider: agent.provider,
      });
    }
    const dedupFallback = deduplicateFallbackAgents(observedFallback, new Set(), dedup);
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: rpcRes.pluginId,
      callerWorkspaceCount: callerWorkspaces.length,
      workspace: resolvedWs,
      fallbackAgents: dedupFallback,
      omittedOutOfScopeFallbackAgentCount: omittedFallback,
      deduplication: dedup,
      reason: rpcRes.reason,
      warnings,
    });
  }

  const upstream = rpcRes.data;
  if (!upstream.ok) {
    return makeUnavailableListOutput({
      nowIso,
      hostId,
      managerPluginId: rpcRes.pluginId,
      callerWorkspaceCount: callerWorkspaces.length,
      workspace: resolvedWs,
      ambiguousWorkspaces: upstream.ambiguousWorkspaces,
      reason: redactText(upstream.message, 200) || "Manager spydrList returned an error.",
      warnings,
    });
  }

  // 6. Deduplicate runs, tasks, and calls deterministically before scoping and summarization.
  const dedupStats = emptyDeduplicationStats();
  const dedupRuns = normalizeAndDeduplicateRuns(upstream.runs, dedupStats);

  // 7. Enforce strict caller workspace allowlist on runs (defense in depth).
  let omittedOutOfScopeRunCount = 0;
  const scopedBaseRuns: SpydrRunSummary[] = [];
  for (const run of dedupRuns) {
    const inScope = resolvedWs
      ? run.workspaceId === resolvedWs.id
      : run.workspaceId !== null && visibleWorkspaceIds.has(run.workspaceId);
    if (!inScope) {
      omittedOutOfScopeRunCount += 1;
      continue;
    }
    scopedBaseRuns.push({
      ...run,
      workspaceName:
        run.workspaceId && workspaceNames.has(run.workspaceId)
          ? (workspaceNames.get(run.workspaceId) ?? null)
          : (run.workspaceName ?? null),
    });
  }

  // 8. Scope & deduplicate fallback agents (upstream + caller-observed live Hive/Spydr agents).
  const runAgentIds = collectRunAgentIds(scopedBaseRuns);
  const rawFallbackPool: AgentTargetSummary[] = [...upstream.fallbackAgents];
  for (const agent of liveAgents.byId.values()) {
    if (agent.archived || !agent.isHiveOrSpydr) continue;
    rawFallbackPool.push({
      agentId: agent.id,
      title: agent.title,
      workspaceId: agent.workspaceId,
      workspaceName: agent.workspaceId ? (workspaceNames.get(agent.workspaceId) ?? null) : null,
      parentAgentId: agent.parentAgentId,
      status: agent.status,
      provider: agent.provider,
    });
  }

  let omittedOutOfScopeFallbackAgentCount = 0;
  const inScopeFallbackPool: AgentTargetSummary[] = [];
  for (const agent of rawFallbackPool) {
    const inScope = resolvedWs
      ? agent.workspaceId === resolvedWs.id
      : agent.workspaceId !== null && visibleWorkspaceIds.has(agent.workspaceId);
    if (!inScope) {
      omittedOutOfScopeFallbackAgentCount += 1;
      continue;
    }
    inScopeFallbackPool.push({
      ...agent,
      workspaceName:
        agent.workspaceId && workspaceNames.has(agent.workspaceId)
          ? (workspaceNames.get(agent.workspaceId) ?? null)
          : (agent.workspaceName ?? null),
    });
  }
  const fallbackAgents = deduplicateFallbackAgents(inScopeFallbackPool, runAgentIds, dedupStats);

  // 9. Staleness evaluation (timestamp age, explicit upstream flag, live agent cross-check, state consistency).
  const snapshotMs = parseTimestampMs(
    upstream.snapshotAt ?? upstream.updatedAt ?? upstream.observedAt,
  );
  const snapshotAt = snapshotMs !== null ? new Date(snapshotMs).toISOString() : null;
  const staleAgeMs = snapshotMs !== null ? Math.max(0, Math.floor(nowMs - snapshotMs)) : null;

  const globalStaleReasons: string[] = [];
  if (upstream.stale === true) {
    globalStaleReasons.push("Upstream Manager Hive snapshot is marked stale.");
  }
  if (staleAgeMs !== null && staleAgeMs > staleAfterMs) {
    globalStaleReasons.push(
      `Hive snapshot age (${staleAgeMs}ms) exceeds staleness threshold (${staleAfterMs}ms).`,
    );
  }
  const globalStale = globalStaleReasons.length > 0;

  const staleReasonSet = new Set<string>(globalStaleReasons);
  const projectedScopedRuns: HiveProjectedRun[] = scopedBaseRuns.map((run) => {
    const runReasons = [...globalStaleReasons];
    const staleAgentIds: string[] = [];

    if (liveAgents.available && liveAgents.complete) {
      const seenStaleAgents = new Set<string>();
      for (const task of run.tasks) {
        for (const call of task.activeCalls) {
          if (call.queued) continue;
          const id = call.agentId.trim();
          if (!id || seenStaleAgents.has(id)) continue;
          const live = liveAgents.byId.get(id);
          if (!live || live.archived || live.status === "closed") {
            seenStaleAgents.add(id);
            staleAgentIds.push(id);
          }
        }
      }
      if (staleAgentIds.length > 0) {
        const reason = `Run #${run.id} references ${staleAgentIds.length} closed, archived, or missing active agent(s).`;
        runReasons.push(reason);
        staleReasonSet.add(reason);
      }
    }

    if (run.status !== "closed" && run.status !== "failed" && run.ended !== null) {
      const reason = `Run #${run.id} has non-terminal status "${run.status}" with an ended timestamp.`;
      runReasons.push(reason);
      staleReasonSet.add(reason);
    }
    if (run.status === "closed" && run.activeCallCount > 0) {
      const reason = `Closed run #${run.id} still reports ${run.activeCallCount} active call(s).`;
      runReasons.push(reason);
      staleReasonSet.add(reason);
    }

    return {
      ...run,
      stale: runReasons.length > 0,
      staleReasons: runReasons,
      staleAgentIds,
    };
  });

  const staleReasons = [...staleReasonSet];
  const anyStale = upstream.uiConnected && (globalStale || projectedScopedRuns.some((r) => r.stale));

  // 10. Scope activeRunId, selectedTaskId, and draft to caller-visible runs/workspaces.
  const scopedRunIds = new Set(projectedScopedRuns.map((r) => r.id));
  const scopedTaskIds = new Set<number>();
  for (const run of projectedScopedRuns) {
    for (const task of run.tasks) scopedTaskIds.add(task.id);
  }
  const activeRunId =
    upstream.activeRunId !== null && scopedRunIds.has(upstream.activeRunId)
      ? upstream.activeRunId
      : null;
  const selectedTaskId =
    upstream.selectedTaskId !== null && scopedTaskIds.has(upstream.selectedTaskId)
      ? upstream.selectedTaskId
      : null;
  const draft =
    upstream.draft &&
    (resolvedWs
      ? upstream.draft.workspaceId === resolvedWs.id
      : upstream.draft.workspaceId !== null &&
        visibleWorkspaceIds.has(upstream.draft.workspaceId))
      ? upstream.draft
      : null;

  // 11. Recompute summary strictly from deduplicated, in-scope runs.
  const summary = summarizeRuns(projectedScopedRuns);

  const scope: HiveProjectionScope = {
    hostId,
    workspaceId: resolvedWs?.id ?? null,
    workspaceName: resolvedWs?.displayLabel ?? null,
    callerWorkspaceCount: callerWorkspaces.length,
    omittedOutOfScopeRunCount,
    omittedOutOfScopeFallbackAgentCount,
  };

  let freshness: HiveFreshness;
  let availability: HiveAvailability;
  if (!upstream.uiConnected) {
    freshness = "unavailable";
    availability = "unavailable";
  } else if (!upstream.enabled) {
    freshness = anyStale ? "stale" : "fresh";
    availability = "disabled";
  } else if (anyStale) {
    freshness = "stale";
    availability = "stale";
  } else if (upstream.elsewhere) {
    freshness = "fresh";
    availability = "elsewhere";
  } else {
    freshness = "fresh";
    availability = "available";
  }

  if (anyStale) {
    warnings.push(staleReasons[0] ?? "Hive projection is stale.");
  }
  if (upstream.elsewhere) {
    warnings.push("Another hexu window currently owns Hive execution for this daemon.");
  }
  if (dedupStats.duplicateRunsRemoved > 0) {
    warnings.push(`Deduplicated ${dedupStats.duplicateRunsRemoved} duplicate Hive run(s).`);
  }

  // 12. Handle unavailable live snapshot (`uiConnected: false`) or strict stale refusal (`allowStale: false`).
  if (!upstream.uiConnected) {
    const reason =
      fallbackAgents.length > 0
        ? `No live Hive UI snapshot is connected, though ${fallbackAgents.length} scoped fallback agent(s) were observed.`
        : "No live Hive UI snapshot is connected to Manager yet.";
    return {
      ok: true,
      readOnly: true,
      schedulerAuthority: false,
      availability: "unavailable",
      freshness: "unavailable",
      stale: false,
      staleAgeMs: null,
      staleReasons: [],
      observedAt: nowIso,
      snapshotAt: null,
      source: "manager_spydr_list",
      reason,
      compatibility: buildCompatibility(rpcRes.pluginId),
      scope,
      deduplication: dedupStats,
      uiConnected: false,
      enabled: upstream.enabled,
      elsewhere: upstream.elsewhere,
      screen: upstream.screen,
      activeRunId: null,
      selectedTaskId: null,
      workspace: resolvedWs,
      ambiguousWorkspaces: [],
      summary: emptySpydrSummary(),
      settings: upstream.settings,
      draft: null,
      runs: [],
      fallbackAgents,
      warnings,
      message: reason,
    };
  }

  if (anyStale && !allowStale) {
    const reason = staleReasons[0] ?? "Hive snapshot is stale and allowStale is false.";
    return {
      ok: false,
      readOnly: true,
      schedulerAuthority: false,
      availability: "stale",
      freshness: "stale",
      stale: true,
      staleAgeMs,
      staleReasons,
      observedAt: nowIso,
      snapshotAt,
      source: "manager_spydr_list",
      reason,
      compatibility: buildCompatibility(rpcRes.pluginId),
      scope,
      deduplication: dedupStats,
      uiConnected: upstream.uiConnected,
      enabled: upstream.enabled,
      elsewhere: upstream.elsewhere,
      screen: upstream.screen,
      activeRunId,
      selectedTaskId,
      workspace: resolvedWs,
      ambiguousWorkspaces: [],
      summary,
      settings: upstream.settings,
      draft,
      runs: [],
      fallbackAgents,
      warnings,
      message: reason,
    };
  }

  // 13. Apply status, query, limit, and includeTasks projection filters.
  const qLower = rawInput.query?.trim().toLowerCase() ?? "";
  const filteredRuns = projectedScopedRuns
    .filter((run) => matchesStatusFilter(run, statusFilter) && runMatchesQuery(run, qLower))
    .slice(0, limit)
    .map((run) => (includeTasks ? run : { ...run, tasks: [] }));

  const scopeSuffix = resolvedWs ? ` in workspace "${resolvedWs.displayLabel}"` : "";
  let message: string;
  if (!upstream.enabled) {
    message = "Hive is disabled in hexu settings.";
  } else if (filteredRuns.length === 0) {
    message = `No Hive runs matched${scopeSuffix} (${summary.totalRuns} total in-scope run${summary.totalRuns === 1 ? "" : "s"}).`;
  } else {
    const staleTag = anyStale ? " [stale]" : "";
    message = `Projected ${filteredRuns.length} read-only Hive run${filteredRuns.length === 1 ? "" : "s"}${scopeSuffix}${staleTag} (${summary.activeRuns} active, ${summary.awaitingApprovalCount} awaiting approval, ${summary.pausedRuns} paused, ${summary.failedRuns} failed, ${summary.closedRuns} closed).`;
  }

  return {
    ok: true,
    readOnly: true,
    schedulerAuthority: false,
    availability,
    freshness,
    stale: anyStale,
    staleAgeMs,
    staleReasons,
    observedAt: nowIso,
    snapshotAt,
    source: "manager_spydr_list",
    reason: availability === "disabled" ? "Hive is disabled in settings." : anyStale ? (staleReasons[0] ?? "Hive snapshot is stale.") : null,
    compatibility: buildCompatibility(rpcRes.pluginId),
    scope,
    deduplication: dedupStats,
    uiConnected: upstream.uiConnected,
    enabled: upstream.enabled,
    elsewhere: upstream.elsewhere,
    screen: upstream.screen,
    activeRunId,
    selectedTaskId,
    workspace: resolvedWs,
    ambiguousWorkspaces: [],
    summary,
    settings: upstream.settings,
    draft,
    runs: filteredRuns,
    fallbackAgents,
    warnings,
    message,
  };
}

export async function projectHiveRunGet(
  deps: HiveProjectionDeps,
  rawInput: HiveRunsGetInput,
): Promise<HiveRunsGetOutput> {
  if (
    typeof rawInput.runId === "number" &&
    typeof rawInput.spydrRunId === "number" &&
    rawInput.runId !== rawInput.spydrRunId
  ) {
    const nowIso = (deps.now ? deps.now() : new Date()).toISOString();
    const reason = `Conflicting runId (${rawInput.runId}) and legacy spydrRunId (${rawInput.spydrRunId}).`;
    return {
      ok: false,
      readOnly: true,
      schedulerAuthority: false,
      availability: "unavailable",
      freshness: "unavailable",
      stale: false,
      staleAgeMs: null,
      staleReasons: [],
      observedAt: nowIso,
      snapshotAt: null,
      source: "unavailable",
      reason,
      compatibility: buildCompatibility(null),
      scope: {
        hostId: deps.host.id,
        workspaceId: null,
        workspaceName: null,
        callerWorkspaceCount: 0,
        omittedOutOfScopeRunCount: 0,
        omittedOutOfScopeFallbackAgentCount: 0,
      },
      deduplication: emptyDeduplicationStats(),
      uiConnected: false,
      enabled: false,
      elsewhere: false,
      workspace: null,
      ambiguousWorkspaces: [],
      run: null,
      ambiguousRuns: [],
      warnings: [],
      message: reason,
    };
  }

  const targetRunId = rawInput.runId ?? rawInput.spydrRunId;
  const listRes = await projectHiveRunsList(deps, {
    status: "all",
    workspace: rawInput.workspace,
    workspaceId: rawInput.workspaceId,
    hostId: rawInput.hostId,
    includeTasks: true,
    limit: MAX_RUN_LIMIT,
    staleAfterMs: rawInput.staleAfterMs,
    allowStale: rawInput.allowStale,
  });

  const baseEnvelope = {
    readOnly: true as const,
    schedulerAuthority: false as const,
    availability: listRes.availability,
    freshness: listRes.freshness,
    stale: listRes.stale,
    staleAgeMs: listRes.staleAgeMs,
    staleReasons: listRes.staleReasons,
    observedAt: listRes.observedAt,
    snapshotAt: listRes.snapshotAt,
    source: listRes.source,
    compatibility: listRes.compatibility,
    scope: listRes.scope,
    deduplication: listRes.deduplication,
    uiConnected: listRes.uiConnected,
    enabled: listRes.enabled,
    elsewhere: listRes.elsewhere,
    workspace: listRes.workspace,
    ambiguousWorkspaces: listRes.ambiguousWorkspaces,
    warnings: listRes.warnings,
  };

  if (!listRes.ok || !listRes.uiConnected) {
    return {
      ...baseEnvelope,
      ok: false,
      reason: listRes.reason ?? listRes.message,
      run: null,
      ambiguousRuns: [],
      message: listRes.message,
    };
  }

  const includeTasks = rawInput.includeTasks !== false;
  const formatRun = (run: HiveProjectedRun): HiveProjectedRun =>
    includeTasks ? run : { ...run, tasks: [] };

  if (typeof targetRunId === "number") {
    const found = listRes.runs.find((r) => r.id === targetRunId);
    if (!found) {
      const reason = `No in-scope Hive run found with ID #${targetRunId}.`;
      return {
        ...baseEnvelope,
        ok: false,
        reason,
        run: null,
        ambiguousRuns: [],
        message: reason,
      };
    }
    return {
      ...baseEnvelope,
      ok: true,
      reason: listRes.reason,
      run: formatRun(found),
      ambiguousRuns: [],
      message: `Projected read-only Hive run #${found.id} (${found.status}).`,
    };
  }

  const query = nonEmptyString(rawInput.query);
  if (query) {
    const qLower = query.toLowerCase();
    const numericId = /^\d+$/.test(query) ? Number(query) : null;
    if (numericId !== null) {
      const byNum = listRes.runs.find((r) => r.id === numericId);
      if (byNum) {
        return {
          ...baseEnvelope,
          ok: true,
          reason: listRes.reason,
          run: formatRun(byNum),
          ambiguousRuns: [],
          message: `Projected read-only Hive run #${byNum.id} (${byNum.status}).`,
        };
      }
    }

    const exact = listRes.runs.filter((r) => r.title.toLowerCase() === qLower);
    if (exact.length === 1) {
      return {
        ...baseEnvelope,
        ok: true,
        reason: listRes.reason,
        run: formatRun(exact[0]),
        ambiguousRuns: [],
        message: `Projected read-only Hive run #${exact[0].id} (${exact[0].status}).`,
      };
    }
    if (exact.length > 1) {
      const reason = `Multiple in-scope Hive runs matched "${redactText(query, 80)}". Specify runId.`;
      return {
        ...baseEnvelope,
        ok: false,
        reason,
        run: null,
        ambiguousRuns: exact.map(formatRun),
        message: reason,
      };
    }

    const partial = listRes.runs.filter((r) => runMatchesQuery(r, qLower));
    if (partial.length === 1) {
      return {
        ...baseEnvelope,
        ok: true,
        reason: listRes.reason,
        run: formatRun(partial[0]),
        ambiguousRuns: [],
        message: `Projected read-only Hive run #${partial[0].id} (${partial[0].status}).`,
      };
    }
    if (partial.length > 1) {
      const reason = `Multiple in-scope Hive runs matched "${redactText(query, 80)}". Specify runId.`;
      return {
        ...baseEnvelope,
        ok: false,
        reason,
        run: null,
        ambiguousRuns: partial.map(formatRun),
        message: reason,
      };
    }

    const reason = `No in-scope Hive run matched "${redactText(query, 80)}".`;
    return {
      ...baseEnvelope,
      ok: false,
      reason,
      run: null,
      ambiguousRuns: [],
      message: reason,
    };
  }

  // Fallback to in-scope activeRunId if neither runId/spydrRunId nor query was supplied.
  if (listRes.activeRunId !== null) {
    const active = listRes.runs.find((r) => r.id === listRes.activeRunId);
    if (active) {
      return {
        ...baseEnvelope,
        ok: true,
        reason: listRes.reason,
        run: formatRun(active),
        ambiguousRuns: [],
        message: `Projected active read-only Hive run #${active.id} (${active.status}).`,
      };
    }
  }

  const reason = "Specify runId (or legacy spydrRunId) or query; no active in-scope Hive run is selected.";
  return {
    ...baseEnvelope,
    ok: false,
    reason,
    run: null,
    ambiguousRuns: [],
    message: reason,
  };
}
