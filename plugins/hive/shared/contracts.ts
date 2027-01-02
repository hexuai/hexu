import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

export const HIVE_PLUGIN_ID = "hive" as const;
export const LEGACY_SPYDR_ID = "spydr" as const;
export const MANAGER_PLUGIN_IDS = ["manager", "paseo-manager"] as const;
export const MANAGER_SPYDR_LIST_RPC_NAME = "manager.hive.list" as const;

export const HIVE_SUMMARY_DESCRIPTION =
  "Read-only Hive run counts, freshness, and workspace-scoped status.";

export const DEFAULT_STALE_AFTER_MS = 60_000;
export const MIN_STALE_AFTER_MS = 1_000;
export const MAX_STALE_AFTER_MS = 86_400_000;
export const DEFAULT_RPC_TIMEOUT_MS = 2_500;
export const MAX_RUN_LIMIT = 50;
export const DEFAULT_RUN_LIMIT = 20;

export const spydrRoleSchema = z.enum([
  "decomposer",
  "worker",
  "synthesizer",
  "reviewer",
  "aggregator",
]);
export type SpydrRole = z.infer<typeof spydrRoleSchema>;

export const spydrMergeSchema = z.enum(["best", "reconcile"]);
export type SpydrMerge = z.infer<typeof spydrMergeSchema>;

export const spydrPresetSchema = z.enum([
  "quality",
  "value",
  "auto_mix",
  "independent_review",
  "single_model",
]);
export type SpydrPreset = z.infer<typeof spydrPresetSchema>;

export const spydrModelChoiceSchema = z.object({
  provider: z.string().default(""),
  model: z.string().nullable().default(null),
});
export type SpydrModelChoice = z.infer<typeof spydrModelChoiceSchema>;

export const spydrRoleModelsSchema = z
  .object({
    decomposer: spydrModelChoiceSchema.nullable().optional(),
    worker: spydrModelChoiceSchema.nullable().optional(),
    synthesizer: spydrModelChoiceSchema.nullable().optional(),
    reviewer: spydrModelChoiceSchema.nullable().optional(),
    aggregator: spydrModelChoiceSchema.nullable().optional(),
  })
  .default({});
export type SpydrRoleModels = z.infer<typeof spydrRoleModelsSchema>;

export const spydrSettingsSchema = z.object({
  minSubtasks: z.number().int().min(2).max(32).default(2),
  maxSubtasks: z.number().int().min(2).max(32).default(4),
  maxDepth: z.number().int().min(0).max(20).nullable().default(3),
  workers: z.number().int().min(1).max(8).default(1),
  merge: spydrMergeSchema.default("best"),
  reviewRetries: z.number().int().min(0).max(20).default(2),
  approveRoot: z.boolean().default(true),
  concurrency: z.number().int().min(1).max(32).default(4),
  timeoutMinutes: z.number().int().min(1).max(1440).default(60),
  agentRetries: z.number().int().min(0).max(20).default(2),
  maxTasks: z.number().int().min(5).max(500).nullable().default(40),
  keepChats: z.boolean().default(false),
  model: spydrModelChoiceSchema.default({ provider: "", model: null }),
  roleModels: spydrRoleModelsSchema,
});
export type SpydrSettings = z.infer<typeof spydrSettingsSchema>;

export const spydrCallSummarySchema = z.object({
  taskId: z.number().int().min(1),
  role: spydrRoleSchema,
  seat: z.number().int().min(0).default(0),
  agentId: z.string(),
  progress: z.string().default(""),
  queued: z.boolean().default(false),
  asksUser: z.boolean().default(false),
  since: z.number().int().nullable().default(null),
});
export type SpydrCallSummary = z.infer<typeof spydrCallSummarySchema>;

export const spydrTaskSummarySchema = z.object({
  id: z.number().int().min(1),
  parentId: z.number().int().min(1).nullable().default(null),
  title: z.string(),
  status: z.string(),
  paused: z.boolean().default(false),
  childIds: z.array(z.number().int().min(1)).default([]),
  error: z.string().nullable().default(null),
  failedChat: z.string().nullable().default(null),
  hasResult: z.boolean().default(false),
  resultPreview: z.string().nullable().default(null),
  rejects: z.number().int().min(0).default(0),
  began: z.number().int().nullable().default(null),
  ended: z.number().int().nullable().default(null),
  activeCalls: z.array(spydrCallSummarySchema).default([]),
});
export type SpydrTaskSummary = z.infer<typeof spydrTaskSummarySchema>;

export const spydrRunCountsSchema = z.object({
  needsYou: z.number().int().min(0).default(0),
  atWork: z.number().int().min(0).default(0),
  failed: z.number().int().min(0).default(0),
  waiting: z.number().int().min(0).default(0),
  done: z.number().int().min(0).default(0),
});
export type SpydrRunCounts = z.infer<typeof spydrRunCountsSchema>;

export const spydrRunSummarySchema = z.object({
  id: z.number().int().min(1),
  title: z.string(),
  description: z.string().default(""),
  workspaceId: z.string().nullable().default(null),
  workspaceName: z.string().nullable().optional().default(null),
  cwd: z.string().nullable().default(null),
  status: z.string(),
  paused: z.boolean().default(false),
  taskCount: z.number().int().min(1).default(1),
  counts: spydrRunCountsSchema.default({
    needsYou: 0,
    atWork: 0,
    failed: 0,
    waiting: 0,
    done: 0,
  }),
  error: z.string().nullable().default(null),
  failedChat: z.string().nullable().default(null),
  hasResult: z.boolean().default(false),
  resultPreview: z.string().nullable().default(null),
  began: z.number().int().nullable().default(null),
  ended: z.number().int().nullable().default(null),
  activeCallCount: z.number().int().min(0).default(0),
  queuedCallCount: z.number().int().min(0).default(0),
  tasks: z.array(spydrTaskSummarySchema).default([]),
});
export type SpydrRunSummary = z.infer<typeof spydrRunSummarySchema>;

export const spydrDraftSchema = z.object({
  title: z.string().default(""),
  description: z.string().default(""),
  workspaceId: z.string().nullable().default(null),
  depth: z.union([z.number().int().min(0).max(20), z.literal("unlimited")]).nullable().default(null),
  forceSplit: z.boolean().default(false),
});
export type SpydrDraft = z.infer<typeof spydrDraftSchema>;

export const spydrStatusFilterSchema = z.enum([
  "all",
  "active",
  "awaiting_approval",
  "paused",
  "failed",
  "closed",
]);
export type SpydrStatusFilter = z.infer<typeof spydrStatusFilterSchema>;

export const spydrSummarySchema = z.object({
  totalRuns: z.number().int().min(0),
  activeRuns: z.number().int().min(0),
  awaitingApprovalCount: z.number().int().min(0),
  pausedRuns: z.number().int().min(0),
  failedRuns: z.number().int().min(0),
  closedRuns: z.number().int().min(0),
  activeCallCount: z.number().int().min(0),
  queuedCallCount: z.number().int().min(0),
  totalTasks: z.number().int().min(0),
});
export type SpydrSummary = z.infer<typeof spydrSummarySchema>;

export const workspaceCandidateSchema = z.object({
  id: z.string(),
  name: z.string(),
  projectDisplayName: z.string().nullable(),
  branch: z.string().nullable(),
  workspaceDirectory: z.string(),
  displayLabel: z.string(),
});
export type WorkspaceCandidate = z.infer<typeof workspaceCandidateSchema>;

/** Accepts Manager's `directory` wire field as well as `workspaceDirectory`. */
export const managerWorkspaceCandidateSchema = z
  .object({
    id: z.string(),
    name: z.string(),
    projectDisplayName: z.string().nullable(),
    branch: z.string().nullable(),
    directory: z.string().optional(),
    workspaceDirectory: z.string().optional(),
    displayLabel: z.string(),
  })
  .refine(
    (ws) => typeof ws.directory === "string" || typeof ws.workspaceDirectory === "string",
    "Expected directory or workspaceDirectory",
  )
  .transform(({ directory, workspaceDirectory, ...rest }) => ({
    ...rest,
    workspaceDirectory: workspaceDirectory ?? directory ?? "",
  }));

export const agentTargetSummarySchema = z.object({
  agentId: z.string(),
  title: z.string().nullable(),
  workspaceId: z.string().nullable(),
  workspaceName: z.string().nullable(),
  parentAgentId: z.string().nullable(),
  status: z.string(),
  provider: z.string(),
});
export type AgentTargetSummary = z.infer<typeof agentTargetSummarySchema>;

/** Wire schema matching Manager's existing `spydrList` (`manager.hive.list`) response. */
export const managerSpydrListOutputSchema = z.object({
  ok: z.boolean(),
  uiConnected: z.boolean(),
  enabled: z.boolean(),
  elsewhere: z.boolean(),
  screen: z.enum(["run", "new", "settings"]).nullable(),
  activeRunId: z.number().int().min(1).nullable(),
  selectedTaskId: z.number().int().min(1).nullable(),
  workspace: managerWorkspaceCandidateSchema.nullable().default(null),
  ambiguousWorkspaces: z.array(managerWorkspaceCandidateSchema).default([]),
  summary: spydrSummarySchema,
  settings: spydrSettingsSchema.nullable().default(null),
  draft: spydrDraftSchema.nullable().default(null),
  runs: z.array(spydrRunSummarySchema).default([]),
  fallbackAgents: z.array(agentTargetSummarySchema).default([]),
  message: z.string().default(""),
  // Optional forward-compatible freshness fields if emitted by newer Manager builds.
  updatedAt: z.union([z.string(), z.number()]).nullable().optional(),
  snapshotAt: z.union([z.string(), z.number()]).nullable().optional(),
  observedAt: z.union([z.string(), z.number()]).nullable().optional(),
  stale: z.boolean().optional(),
});
export type ManagerSpydrListOutput = z.infer<typeof managerSpydrListOutputSchema>;

export const hiveFreshnessSchema = z.enum(["fresh", "stale", "unavailable"]);
export type HiveFreshness = z.infer<typeof hiveFreshnessSchema>;

export const hiveAvailabilitySchema = z.enum([
  "available",
  "stale",
  "disabled",
  "elsewhere",
  "unavailable",
]);
export type HiveAvailability = z.infer<typeof hiveAvailabilitySchema>;

export const hiveProjectionSourceSchema = z.enum(["manager_spydr_list", "unavailable"]);
export type HiveProjectionSource = z.infer<typeof hiveProjectionSourceSchema>;

export const hiveCompatibilitySchema = z.object({
  legacyId: z.literal(LEGACY_SPYDR_ID),
  legacyView: z.literal(LEGACY_SPYDR_ID),
  managerRpc: z.literal(MANAGER_SPYDR_LIST_RPC_NAME),
  managerPluginId: z.string().nullable(),
});
export type HiveCompatibility = z.infer<typeof hiveCompatibilitySchema>;

export const hiveProjectionScopeSchema = z.object({
  hostId: z.string(),
  workspaceId: z.string().nullable(),
  workspaceName: z.string().nullable(),
  callerWorkspaceCount: z.number().int().min(0),
  omittedOutOfScopeRunCount: z.number().int().min(0),
  omittedOutOfScopeFallbackAgentCount: z.number().int().min(0),
});
export type HiveProjectionScope = z.infer<typeof hiveProjectionScopeSchema>;

export const hiveDeduplicationStatsSchema = z.object({
  duplicateRunsRemoved: z.number().int().min(0),
  duplicateTasksRemoved: z.number().int().min(0),
  duplicateCallsRemoved: z.number().int().min(0),
  duplicateFallbackAgentsRemoved: z.number().int().min(0),
});
export type HiveDeduplicationStats = z.infer<typeof hiveDeduplicationStatsSchema>;

export const hiveProjectedRunSchema = spydrRunSummarySchema.extend({
  stale: z.boolean(),
  staleReasons: z.array(z.string()).default([]),
  staleAgentIds: z.array(z.string()).default([]),
});
export type HiveProjectedRun = z.infer<typeof hiveProjectedRunSchema>;
export type SpydrProjectedRun = HiveProjectedRun;

export const hiveRunsListInputSchema = z
  .object({
    status: spydrStatusFilterSchema.default("all"),
    workspace: z.string().min(1).max(300).optional(),
    workspaceId: z.string().min(1).max(200).optional(),
    hostId: z.string().min(1).max(200).optional(),
    query: z.string().max(300).optional(),
    includeTasks: z.boolean().default(true),
    limit: z.number().int().min(1).max(MAX_RUN_LIMIT).default(DEFAULT_RUN_LIMIT),
    staleAfterMs: z.number().int().min(MIN_STALE_AFTER_MS).max(MAX_STALE_AFTER_MS).optional(),
    allowStale: z.boolean().default(true),
  })
  .strict()
  .prefault({});
export type HiveRunsListInput = z.input<typeof hiveRunsListInputSchema>;
export type SpydrRunsListInput = HiveRunsListInput;

export const hiveRunsListOutputSchema = z.object({
  ok: z.boolean(),
  readOnly: z.literal(true),
  schedulerAuthority: z.literal(false),
  availability: hiveAvailabilitySchema,
  freshness: hiveFreshnessSchema,
  stale: z.boolean(),
  staleAgeMs: z.number().int().min(0).nullable(),
  staleReasons: z.array(z.string()).default([]),
  observedAt: z.string(),
  snapshotAt: z.string().nullable(),
  source: hiveProjectionSourceSchema,
  reason: z.string().nullable(),
  compatibility: hiveCompatibilitySchema,
  scope: hiveProjectionScopeSchema,
  deduplication: hiveDeduplicationStatsSchema,
  // Manager spydrList-compatible projection fields
  uiConnected: z.boolean(),
  enabled: z.boolean(),
  elsewhere: z.boolean(),
  screen: z.enum(["run", "new", "settings"]).nullable(),
  activeRunId: z.number().int().min(1).nullable(),
  selectedTaskId: z.number().int().min(1).nullable(),
  workspace: workspaceCandidateSchema.nullable(),
  ambiguousWorkspaces: z.array(workspaceCandidateSchema).default([]),
  summary: spydrSummarySchema,
  settings: spydrSettingsSchema.nullable(),
  draft: spydrDraftSchema.nullable(),
  runs: z.array(hiveProjectedRunSchema),
  fallbackAgents: z.array(agentTargetSummarySchema).default([]),
  warnings: z.array(z.string()).default([]),
  message: z.string(),
});
export type HiveRunsListOutput = z.infer<typeof hiveRunsListOutputSchema>;
export type SpydrRunsListOutput = HiveRunsListOutput;

export const hiveRunsGetInputSchema = z
  .object({
    runId: z.number().int().min(1).optional(),
    spydrRunId: z.number().int().min(1).optional(),
    query: z.string().max(300).optional(),
    workspace: z.string().min(1).max(300).optional(),
    workspaceId: z.string().min(1).max(200).optional(),
    hostId: z.string().min(1).max(200).optional(),
    includeTasks: z.boolean().default(true),
    staleAfterMs: z.number().int().min(MIN_STALE_AFTER_MS).max(MAX_STALE_AFTER_MS).optional(),
    allowStale: z.boolean().default(true),
  })
  .strict();
export type HiveRunsGetInput = z.input<typeof hiveRunsGetInputSchema>;
export type SpydrRunsGetInput = HiveRunsGetInput;

export const hiveRunsGetOutputSchema = z.object({
  ok: z.boolean(),
  readOnly: z.literal(true),
  schedulerAuthority: z.literal(false),
  availability: hiveAvailabilitySchema,
  freshness: hiveFreshnessSchema,
  stale: z.boolean(),
  staleAgeMs: z.number().int().min(0).nullable(),
  staleReasons: z.array(z.string()).default([]),
  observedAt: z.string(),
  snapshotAt: z.string().nullable(),
  source: hiveProjectionSourceSchema,
  reason: z.string().nullable(),
  compatibility: hiveCompatibilitySchema,
  scope: hiveProjectionScopeSchema,
  deduplication: hiveDeduplicationStatsSchema,
  uiConnected: z.boolean(),
  enabled: z.boolean(),
  elsewhere: z.boolean(),
  workspace: workspaceCandidateSchema.nullable(),
  ambiguousWorkspaces: z.array(workspaceCandidateSchema).default([]),
  run: hiveProjectedRunSchema.nullable(),
  ambiguousRuns: z.array(hiveProjectedRunSchema).default([]),
  warnings: z.array(z.string()).default([]),
  message: z.string(),
});
export type HiveRunsGetOutput = z.infer<typeof hiveRunsGetOutputSchema>;
export type SpydrRunsGetOutput = HiveRunsGetOutput;

export const hiveRunsList = defineRpc({
  name: "hive.runs.list",
  permissions: ["daemon.manage"],
  input: hiveRunsListInputSchema,
  output: hiveRunsListOutputSchema,
});

export const hiveRunsGet = defineRpc({
  name: "hive.runs.get",
  permissions: ["daemon.manage"],
  input: hiveRunsGetInputSchema,
  output: hiveRunsGetOutputSchema,
});

/** Legacy `spydr` RPC aliases preserving backward compatibility. */
export const spydrRunsList = defineRpc({
  name: "spydr.runs.list",
  permissions: ["daemon.manage"],
  input: hiveRunsListInputSchema,
  output: hiveRunsListOutputSchema,
});

export const spydrRunsGet = defineRpc({
  name: "spydr.runs.get",
  permissions: ["daemon.manage"],
  input: hiveRunsGetInputSchema,
  output: hiveRunsGetOutputSchema,
});

export const managerSummary = defineRpc({
  name: "manager.summary",
  permissions: ["daemon.manage"],
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal(HIVE_PLUGIN_ID),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
