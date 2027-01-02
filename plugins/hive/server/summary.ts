import {
  HIVE_PLUGIN_ID,
  HIVE_SUMMARY_DESCRIPTION,
  type HiveRunsListOutput,
} from "../shared/contracts";
import { projectHiveRunsList, type HiveProjectionDeps } from "./projection";
import { redactText } from "./redact";

const MAX_SUMMARY_RUN_PREVIEWS = 10;
const MAX_SUMMARY_WARNINGS = 5;

export interface HiveManagerSummaryPayload {
  version: 1;
  id: typeof HIVE_PLUGIN_ID;
  description: string;
  status: "ok" | "unavailable";
  dataAt: string | null;
  summary?: Record<string, unknown>;
  warnings?: string[];
  reason?: string;
}

export function formatHiveManagerSummary(projection: HiveRunsListOutput): HiveManagerSummaryPayload {
  if (!projection.ok || !projection.uiConnected || projection.availability === "unavailable") {
    return {
      version: 1,
      id: HIVE_PLUGIN_ID,
      description: HIVE_SUMMARY_DESCRIPTION,
      status: "unavailable",
      dataAt: null,
      reason: redactText(
        projection.reason || projection.message || "Hive projection is unavailable.",
        220,
      ),
    };
  }

  if (projection.availability === "disabled" || !projection.enabled) {
    return {
      version: 1,
      id: HIVE_PLUGIN_ID,
      description: HIVE_SUMMARY_DESCRIPTION,
      status: "unavailable",
      dataAt: null,
      reason: "Hive is disabled in settings.",
    };
  }

  const warnings: string[] = [];
  for (const raw of projection.warnings) {
    const clean = redactText(raw, 180);
    if (clean && !warnings.includes(clean)) {
      warnings.push(clean);
      if (warnings.length >= MAX_SUMMARY_WARNINGS) break;
    }
  }

  // Strictly allowlisted non-secret fields: omit titles, descriptions, prompts, paths, and raw error bodies.
  const runs = projection.runs.slice(0, MAX_SUMMARY_RUN_PREVIEWS).map((run) => ({
    id: run.id,
    workspaceId: run.workspaceId ? redactText(run.workspaceId, 64) : null,
    status: redactText(run.status, 32),
    paused: run.paused,
    stale: run.stale,
    taskCount: run.taskCount,
    activeCallCount: run.activeCallCount,
    queuedCallCount: run.queuedCallCount,
  }));

  return {
    version: 1,
    id: HIVE_PLUGIN_ID,
    description: HIVE_SUMMARY_DESCRIPTION,
    status: "ok",
    dataAt: projection.snapshotAt ?? projection.observedAt,
    summary: {
      readOnly: true,
      schedulerAuthority: false,
      availability: projection.availability,
      freshness: projection.freshness,
      stale: projection.stale,
      staleAgeMs: projection.staleAgeMs,
      uiConnected: projection.uiConnected,
      enabled: projection.enabled,
      elsewhere: projection.elsewhere,
      compatibility: {
        legacyId: projection.compatibility.legacyId,
        managerRpc: projection.compatibility.managerRpc,
      },
      scope: {
        hostId: redactText(projection.scope.hostId, 64),
        callerWorkspaceCount: projection.scope.callerWorkspaceCount,
        omittedOutOfScopeRunCount: projection.scope.omittedOutOfScopeRunCount,
      },
      deduplication: projection.deduplication,
      counts: projection.summary,
      fallbackAgentCount: projection.fallbackAgents.length,
      runs,
    },
    ...(warnings.length > 0 ? { warnings } : {}),
  };
}

export async function buildHiveManagerSummary(
  deps: HiveProjectionDeps,
): Promise<HiveManagerSummaryPayload> {
  const projection = await projectHiveRunsList(deps, {
    status: "all",
    includeTasks: true,
    allowStale: true,
  });
  return formatHiveManagerSummary(projection);
}
