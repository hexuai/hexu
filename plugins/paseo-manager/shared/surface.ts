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
    action: z.enum(["inspect", "configure", "suspend", "resume", "destroy"]),
    settings: z.strictObject({
      enabled: z.boolean().optional(),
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
      "summary", "inspect", "refresh", "set_auto_optimize", "set_agent_priority",
      "set_cpu_limit", "set_disk_limit", "compact_database", "clean_scratch", "stop_process",
    ]),
    offset: index.optional(),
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
  input: z.object({ action: z.enum(["diagnostics", "plugins", "skills"]), query: id.optional() }),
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
      "spydr_timeline",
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
    enabled: z.boolean().optional(),
    caseId: id.optional(),
    prompt: prompt.optional(),
    choices: z.array(choice).length(3).optional(),
  }),
  output: surfaceResult,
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
