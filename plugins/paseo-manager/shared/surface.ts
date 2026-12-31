import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

const id = z.string().trim().min(1).max(300);
const port = z.number().int().min(1).max(65535);
const index = z.number().int().min(0).max(Number.MAX_SAFE_INTEGER);
const prompt = z.string().trim().min(1).max(16000);
export const guardFields = { dryRun: z.boolean().optional(), confirm: z.boolean().optional() };
const scope = { workspaceId: id.optional(), workspace: id.optional(), ...guardFields };
const agent = { agentId: id.optional(), agent: id.optional() };
const data = z.record(z.string(), z.unknown());
export const surfaceResult = z.object({
  ok: z.boolean(),
  message: z.string(),
  dryRun: z.boolean().optional(),
  requiresConfirmation: z.boolean().optional(),
  data: data.optional(),
});
export type SurfaceResult = z.infer<typeof surfaceResult>;

export const uiReply = defineRpc({
  name: "manager.ui.reply",
  input: z.object({ id, result: surfaceResult }),
  output: z.object({ accepted: z.boolean() }),
});
export const pluginActions = defineRpc({
  name: "manager.plugins.actions",
  input: z.object({
    ...guardFields,
    action: z.enum(["list", "describe", "run"]),
    pluginId: id.optional(),
    actionId: id.optional(),
    query: id.optional(),
    input: data.optional(),
  }),
  output: surfaceResult,
});
export const terminalAction = defineRpc({
  name: "manager.terminals.action",
  input: z.object({
    ...scope,
    action: z.enum([
      "list",
      "open",
      "focus",
      "create",
      "close",
      "quick",
      "send",
      "run",
      "capture",
      "list_ports",
      "open_port",
      "forward",
      "reverse",
      "stop_forward",
    ]),
    terminalId: id.optional(),
    name: id.optional(),
    input: z.string().min(1).max(16000).optional(),
    command: prompt.optional(),
    lines: z.number().int().min(1).max(500).optional(),
    open: z.boolean().optional(),
    remotePort: port.optional(),
    localPort: port.optional(),
    forwardId: index.optional(),
    label: id.optional(),
    openInBrowser: z.boolean().optional(),
  }),
  output: surfaceResult,
});
export const layoutAction = defineRpc({
  name: "manager.layout.action",
  input: z.object({
    ...scope,
    action: z.enum([
      "list",
      "split_right",
      "split_down",
      "maximize",
      "swap",
      "unsplit",
      "focus_pane",
      "equalize",
      "create_tab",
      "switch_tab",
      "close_tab",
      "rename_tab",
      "group",
      "ungroup",
      "rename_group",
      "toggle_tabs",
      "order_pinned_workspaces",
      "order_tabs",
      "order_groups",
      "set_group_color",
      "set_group_collapsed",
      "resize_split",
    ]),
    agentId: id.optional(),
    agentIds: z.array(id).min(1).max(100).optional(),
    groupId: id.optional(),
    name: id.optional(),
    paneId: index.optional(),
    targetPaneId: index.optional(),
    content: z.enum(["agent", "terminal", "browser", "cua"]).optional(),
    vertical: z.boolean().optional(),
    id: id.optional().describe("Pinned workspace to move relative to an anchor."),
    order: z.array(id).optional().describe("Ordered IDs. Omitted entries retain their relative order."),
    moveBefore: id.optional().describe("Anchor ID. Move id, agentId or groupId before this entry."),
    moveAfter: id.optional().describe("Anchor ID. Move id, agentId or groupId after this entry."),
    sortBy: z.enum(["name", "activity", "lastActivity", "status"]).optional().describe("Sort once using current values."),
    direction: z.enum(["asc", "desc"]).optional().describe("Defaults to descending for activity and ascending otherwise."),
    color: z.enum(["blue", "green", "amber", "purple", "rose", "cyan", "orange", "slate"]).optional(),
    collapsed: z.boolean().optional(),
    ratio: z.number().optional().describe("Fraction for paneId within its parent split, or the first side of the root split. Clamped to 0.15 through 0.85."),
  }),
  output: surfaceResult,
});
export const browserAction = defineRpc({
  name: "manager.browser.action",
  input: z.object({
    ...scope,
    action: z.enum(["list", "open", "focus", "reload", "navigate", "back", "forward", "close"]),
    browserId: id.optional(),
    url: z.string().max(4096).optional(),
  }),
  output: surfaceResult,
});
export const subscriptionsAction = defineRpc({
  name: "manager.subscriptions.action",
  input: z.object({
    ...guardFields,
    ...agent,
    action: z.enum(["list", "usage", "routing", "open", "switch"]),
    accountId: id.optional(),
  }),
  output: surfaceResult,
});
export const microvmAction = defineRpc({
  name: "manager.microvm.action",
  input: z.strictObject({
    ...scope,
    action: z.enum([
      "inspect", "install", "recheck", "configure", "image_pull", "image_build", "image_reset",
      "list", "create", "start", "suspend", "resume", "destroy",
      "run_task", "task_status", "task_output", "cancel_task",
    ]),
    taskId: z.uuid().optional(),
    prompt: z.string().min(1).refine((text) => new TextEncoder().encode(text).length <= 16000
      && !text.startsWith("-") && !text.includes("\0") && text.trim().length > 0).optional(),
    persistent: z.boolean().optional(),
    network: z.enum(["allow", "offline"]).optional(),
    mount: z.enum(["read-only", "read-write"]).optional(),
    settings: z.strictObject({
      enabled: z.boolean().optional(),
      guestCommand: z.array(z.string().refine((arg) => !arg.includes("\0")
        && new TextEncoder().encode(arg).length <= 1024)).min(1).max(32).optional(),
      persistent: z.boolean().optional(),
      image: z.string().min(1).max(1024).regex(/^(?!-)[^\s\x00-\x1f\x7f]+$/).optional(),
      network: z.enum(["allow", "offline"]).optional(),
      mount: z.enum(["read-only", "read-write"]).optional(),
      cpus: z.number().int().min(1).max(16).optional(),
      memoryMiB: z.number().int().min(512).max(32768).optional(),
      diskGiB: z.number().int().min(1).max(128).optional(),
    }).optional(),
  }),
  output: surfaceResult,
});
export const resourceAction = defineRpc({
  name: "manager.resources.action",
  input: z.object({
    ...guardFields,
    action: z.enum([
      "summary", "inspect", "refresh", "history", "set_auto_optimize", "set_agent_priority",
      "qos_log", "qos_restore",
      "set_cpu_limit", "set_disk_limit", "compact_database", "clean_scratch", "stop_process",
    ]),
    section: z.enum([
      "overview", "processes", "agents", "workspaces", "folders",
      "filesystems", "kernel", "worktrees", "units", "scratch",
      "agent_data", "suggestions", "ports", "port_forwards", "gpus", "cgroups",
    ]).optional(),
    sortBy: z.enum([
      "cpu", "memory", "gpu", "disk", "network", "agent", "workspace", "name",
    ]).optional(),
    sortOrder: z.enum(["asc", "desc"]).optional(),
    query: z.string().trim().min(1).max(200).optional(),
    workspaceId: id.optional(),
    offset: index.optional(),
    cursor: z.string().regex(/^[0-9]{1,12}$/).optional(),
    since: z.number().int().nonnegative().optional(),
    windowSec: z.number().int().min(1).max(900).optional(),
    outcome: z.enum(["throttled", "restored", "skipped", "refused", "error", "policy_changed"]).optional(),
    limit: z.number().int().min(1).max(50).optional(),
    enabled: z.boolean().optional(),
    agentId: id.optional(),
    priority: z.enum(["high", "normal", "low", "background"]).optional(),
    percent: z.number().int().min(1).max(100).nullable().optional(),
    diskMode: z.enum(["off", "auto", "gentle", "heavy", "strict"]).optional(),
    mode: z.enum(["checkpoint", "vacuum"]).optional(),
    path: z.string().min(1).max(4096).optional(),
    born: index.optional(),
    pid: z.number().int().min(2).max(4294967295).optional(),
    started: z.string().regex(/^[1-9][0-9]{0,19}$/).optional(),
  }).strict(),
  output: surfaceResult,
});
export const systemAction = defineRpc({
  name: "manager.system.action",
  input: z.object({
    ...guardFields,
    action: z.enum(["diagnostics", "plugins", "skills", "hosts", "switch_host", "tp_status", "tp_doctor", "tp_update_check", "tp_migrate_preview"]),
    query: id.optional(),
    hostId: id.optional(),
  }),
  output: surfaceResult,
});
const choice = z.object({ provider: id, model: id.optional() });
export const viewsAction = defineRpc({
  name: "manager.views.action",
  input: z.object({
    ...scope,
    action: z.enum([
      "sweep",
      "sweep_list",
      "auto_optimize",
      "hive_timeline",
      "sortie_open",
      "sortie_stats",
      "timeline_inspect",
      "timeline_open",
      "timeline_jump",
      "review_open",
      "review_turn",
      "review_stage",
      "review_send",
      "stroll",
      "graph_classic",
      "vibe_options",
      "vibe_next_question",
      "arena_options",
      "usage_summary",
      "profiles",
      "profile_select",
      "focus_sets",
      "focus_set",
      "memory_compress",
      "dictation_start",
      "dictation_stop",
      "keep",
      "snooze",
      "open_workspace",
      "archive",
      "arena",
      "arena_inspect",
      "arena_launch",
      "explorer",
      "open_file",
      "board_read",
      "board_post",
      "vibe",
      "minimize_vibe",
      "zen",
      "bug_triage",
      "bug_triage_start",
      "bug_triage_follow",
      "cases",
    ]),
    tab: z
      .enum([
        "files",
        "git",
        "processes",
        "resources",
        "memory",
        "board",
        "tasks",
        "sortie",
        "changes",
        "disk",
        "subagents",
        "cua",
      ])
      .optional(),
    path: z.string().trim().min(1).max(4096).optional(),
    line: z.number().int().min(1).max(2147483647).optional(),
    text: prompt.optional(),
    parentId: index.optional(),
    agentId: id.optional(),
    promptRowId: z.string().regex(/^[0-9]{1,20}$/).optional(),
    spanRowId: z.string().regex(/^[0-9]{1,20}$/).optional(),
    offset: index.optional(),
    focusSet: id.nullable().optional(),
    profileId: id.optional(),
    days: z.number().int().min(1).max(30).optional(),
    side: z.enum(["old", "new"]).optional(),
    dimension: z.enum(["2d", "3d"]).optional(),
    replay: z.boolean().optional(),
    musicStyle: z.enum(["Orbit", "Focus", "Drive", "Reggae", "Jazz", "Chiptune", "Marimba", "Erhu", "Classic", "Random"]).optional(),
    syncResources: z.boolean().optional(),
    potato: z.boolean().optional(),
    scene: z.enum(["gladiators", "pirates", "samurai", "space", "western"]).optional(),
    sound: z.boolean().optional(),
    showDuel: z.boolean().optional(),
    sessionIds: z.array(z.string().regex(/^(?:[0-9]{4})?[0-9]{4}-[0-9]{6}$/)).min(1).max(12).optional(),
    enabled: z.boolean().optional(),
    caseId: id.optional(),
    prompt: prompt.optional(),
    choices: z.array(choice).length(3).optional(),
  }),
  output: surfaceResult,
});
export const statisticsGroupBy = z.enum(["project", "model", "effort", "agent", "provider", "day"]);
export const statisticsRange = z.enum(["24h", "7d", "30d", "90d", "all"]);
const statisticsTime = z.union([
  z.string().trim().min(1).max(64),
  z.number().finite().nonnegative(),
]);
const unavailableOrNumber = z.union([z.number(), z.literal("unavailable")]);
const unavailableOrString = z.union([z.string(), z.literal("unavailable")]);
const statisticsTokensSchema = z.object({
  input: unavailableOrNumber,
  output: unavailableOrNumber,
  reasoning: unavailableOrNumber,
  cacheRead: unavailableOrNumber,
  cacheWrite: unavailableOrNumber,
  cacheWriteHour: unavailableOrNumber,
  cache: unavailableOrNumber,
  total: unavailableOrNumber,
});
const statisticsCodeSchema = z.object({
  linesAdded: unavailableOrNumber,
  linesRemoved: unavailableOrNumber,
  edits: unavailableOrNumber,
});
const statisticsCostSchema = z.object({
  estimatedUsd: unavailableOrNumber,
  reportedUsd: unavailableOrNumber,
  savedUsd: unavailableOrNumber,
  unpricedRequests: unavailableOrNumber,
});
const statisticsGroupRowSchema = z.object({
  key: z.string(),
  label: z.string().nullable(),
  agentId: z.string().nullable().optional(),
  tokens: statisticsTokensSchema,
  cost: statisticsCostSchema,
  requests: unavailableOrNumber,
  searches: unavailableOrNumber,
  code: statisticsCodeSchema,
  sessions: unavailableOrNumber,
  latestRecordedAt: unavailableOrString.nullable(),
});
const statisticsTableStatus = z.enum(["ok", "unavailable"]);
export const statisticsResult = z.object({
  ok: z.boolean(),
  status: z.enum(["ok", "unavailable"]),
  reason: z.string().nullable(),
  dbPath: z.string().nullable(),
  groupBy: statisticsGroupBy,
  filters: z.object({
    project: z.string().nullable(),
    model: z.string().nullable(),
    provider: z.string().nullable(),
    effort: z.string().nullable(),
    agent: z.string().nullable(),
  }),
  timestamps: z.object({
    queriedAt: z.string(),
    dbModifiedAt: unavailableOrString.nullable(),
    earliestRecordedAt: unavailableOrString.nullable(),
    latestRecordedAt: unavailableOrString.nullable(),
    latestDbRecordedAt: unavailableOrString.nullable(),
    window: z.object({
      range: statisticsRange,
      since: z.string().nullable(),
      until: z.string().nullable(),
      slotSeconds: z.number().int(),
      timezone: z.literal("UTC"),
    }),
  }),
  tables: z.object({
    usage: statisticsTableStatus,
    contexts: statisticsTableStatus,
    agents: statisticsTableStatus,
    projects: statisticsTableStatus,
  }),
  priceTable: z.object({
    status: statisticsTableStatus,
    source: z.string().nullable(),
    date: z.string().nullable(),
    reason: z.string().nullable(),
  }),
  totals: z.union([
    z.literal("unavailable"),
    z.object({
      tokens: statisticsTokensSchema,
      cost: statisticsCostSchema,
      requests: unavailableOrNumber,
      searches: unavailableOrNumber,
      code: statisticsCodeSchema,
      sessions: unavailableOrNumber,
    }),
  ]),
  groups: z.array(statisticsGroupRowSchema),
  total: z.number().int().min(0),
  limit: z.number().int().min(1),
  offset: z.number().int().min(0),
  hasMore: z.boolean(),
});
export type StatisticsResult = z.infer<typeof statisticsResult>;

export const statisticsQuery = defineRpc({
  name: "manager.statistics.query",
  input: z.strictObject({
    range: statisticsRange.optional(),
    since: statisticsTime.optional(),
    until: statisticsTime.optional(),
    groupBy: statisticsGroupBy.optional(),
    project: z.string().trim().min(1).max(400).optional(),
    model: z.string().trim().min(1).max(200).optional(),
    provider: z.string().trim().min(1).max(120).optional(),
    effort: z.string().trim().min(1).max(120).optional(),
    agent: z.string().trim().min(1).max(200).optional(),
    limit: z.number().int().min(1).max(100).optional(),
    offset: index.optional(),
  }),
  output: statisticsResult,
});

export const scheduleInput = z.object({
  ...scope,
  ...agent,
  action: z.enum(["list", "create", "update", "pause", "resume", "run_once", "delete"]),
  scheduleId: id.optional(),
  query: id.optional(),
  prompt: prompt.optional(),
  name: id.nullable().optional(),
  cron: id.optional(),
  timezone: id.optional(),
  provider: id.optional(),
  maxRuns: z.number().int().min(1).nullable().optional(),
  expiresAt: id.nullable().optional(),
  archiveOnFinish: z.boolean().optional(),
  isolation: z.enum(["local", "worktree"]).optional(),
  runOnCreate: z.boolean().optional(),
});
