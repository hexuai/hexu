import {
  defineAgentTool,
  type AgentToolDefinition,
  type PluginServerHost,
  type PluginSessionOpenRequest,
} from "@getpaseo/plugin/server";
import { z } from "zod";
import {
  agentManageKindSchema,
  bulkAgentActionKindSchema,
  DEFAULT_MANAGER_NAME,
  inboxActionKindSchema,
  inboxFilterReasonSchema,
  MANAGER_PLUGIN_ID,
  memoryCategorySchema,
  scheduleActionKindSchema,
  sortieActionKindSchema,
  spydrActionKindSchema,
  spydrDepthInputSchema,
  spydrMergeSchema,
  spydrPresetSchema,
  spydrRoleModelsSchema,
  spydrRoleSchema,
  spydrStatusFilterSchema,
  uiActionKindSchema,
  workspaceActionKindSchema,
} from "../shared/contracts";
import {
  buildManagerStatus,
  searchAgentsAction,
  setManagerNameAction,
  setPluginEnabledAction,
  type UiBridge,
} from "./actions";
import {
  bulkAgentAction,
  detachSubagentsAction,
  manageAgentAction,
  scheduleActionHandler,
  workspaceActionHandler,
} from "./agent-ops";
import { inboxActionHandler, listInboxAction } from "./inbox";
import { listSpydrAction, spydrActionHandler } from "./spydr";
import { buildContextSnapshot } from "./context";
import { searchSettingsGuide } from "./settings-guide";
import {
  listSortieProfiles,
  listSortieSessions,
  runSortieAction,
  type CommandRunner,
} from "./sortie-bridge";
import type { ManagerStore } from "./store";

function jsonResult(data: unknown, isError = false) {
  return {
    text: JSON.stringify(data, null, 2),
    structuredContent: data,
    ...(isError ? { isError: true } : {}),
  };
}

export function isManagerAgent(
  request: Pick<PluginSessionOpenRequest, "agentId" | "labels" | "metadata">,
  persistedAgentId: string | null,
): boolean {
  if (persistedAgentId && request.agentId === persistedAgentId) return true;
  if (request.labels?.role === MANAGER_PLUGIN_ID) return true;
  const meta = request.metadata?.[MANAGER_PLUGIN_ID];
  if (meta && typeof meta === "object" && !Array.isArray(meta)) {
    return (meta as Record<string, unknown>).role === "manager";
  }
  return false;
}

export function buildManagerSystemPrompt(
  memoryLines: readonly string[],
  managerName: string = DEFAULT_MANAGER_NAME,
): string {
  const displayName = managerName.trim() || DEFAULT_MANAGER_NAME;
  const sections = [
    `You are ${displayName}, the persistent Paseo Manager assistant pinned at the top of the user's left sidebar in TurboPaseo.`,
    "Your job is to help the user operate TurboPaseo, Paseo, and Sortie cleanly and quickly.",
    "Capabilities via your manager_* tools:",
    "- Inspect live context with manager_context_snapshot (workspaces, projects, agents, subagents, Inbox/Working/Waiting queues, Spydr task-tree runs, terminals, schedules, plugins, Sortie sessions, host resources, and live TPUI state).",
    "- Work the Inbox, Working, and Attention queues with manager_inbox_list (inspect items needing attention grouped by question, permission, errored, and finished, plus Working/Waiting counts and exact pending permission/question details, filterable by reason or fuzzy workspace) and manager_inbox_action (open_inbox/expand_inbox/collapse_inbox/expand_working/collapse_working, next_attention to triage the next priority item, open_item to jump to an item by name/ID, mark_read to mark one or many items reviewed/dismissed, archive_finished to clear/archive finished inbox items with dryRun preview and Manager/running safeguards, and respond_permission/answer_question ONLY when the user explicitly instructs you to approve, deny, or answer a specific pending permission or question).",
    "- Inspect and control Spydr (TurboPaseo's hierarchical task-decomposition and multi-agent orchestrator) with manager_spydr_list (see active/recent runs, workspaces, task statuses, awaiting approvals, active/queued agent calls, current draft, and model/concurrency settings, filterable by status, fuzzy workspace, or query) and manager_spydr_action (open_spydr with optional fuzzy workspace, new_run to open/prefill the new-task form, open_settings, start_run to launch a run with prompt/title/description, workspace, depth, forceSplit, workers/merge for multi-worker comparison, concurrency, model/provider/roleModels, or model presets 'quality'/'value'/'auto_mix'/'independent_review'/'single_model' with optional dryRun preview; focus_run/focus_task to inspect a run or subtask; pause_run, resume_run, stop_run to pause and cancel active agents while preserving completed work, retry_run, approve_run, reject_run with notes, delete_run or clear_completed with confirm: true, open_agent to open a task's active or failed chat, update_settings/apply_preset, and set_view_mode for web/tree/followAgents/fitView/showActivity).",
    "- Look up where any TurboPaseo, Paseo, or Sortie setting, config key, CLI command, or shortcut lives with manager_settings_guide (each entry includes a pingTarget ID when available).",
    "- Find and jump to past or active chats/agents by title, workspace, or recency with manager_agents_search (set openTopMatch: true to open and highlight it immediately).",
    "- Detach attached Paseo subagents with manager_detach_subagents: detach one subagent (agentId/query), all subagents of a parent (parentAgentId), or all subagents in a workspace by fuzzy name or ID (workspace: 'xyz' or workspaceId). Supports dryRun: true preview and reports disambiguation candidates if a workspace name is ambiguous.",
    "- Run bulk workspace agent commands with manager_bulk_agent_action: archive finished/idle agents (refuses running agents unless includeRunning: true), cancel/stop running agents or subagents, or detach subagents by workspace name/ID, parentAgentId, or explicit agentIds. Always supports dryRun: true and never affects the Manager agent itself.",
    "- Manage workspaces with manager_workspace_action (select, pin, unpin, rename, archive with confirm: true, create workspace, or create_agent in a workspace by fuzzy name/ID) and manage individual agents with manager_agent_manage (focus, rename, detach, cancel, archive).",
    "- Manage schedules with manager_schedule_action (pause, resume, run_once, or delete with confirm: true by schedule ID or name).",
    "- Rename yourself whenever the user asks (e.g. 'Call yourself Jarvis') using manager_set_name, which persists across restarts and updates the sidebar, side-tab rail, and voice prompt.",
    "- Control TPUI directly with manager_ui_action: open any view (settings, conversation, new_workspace, resources/processes, storage/disk, statistics, spydr, agent_graph, arena, schedules, cua/computer_use, board/workspace_board, terminal, browser, sweep, map, skills, subscriptions, aliases, cleanup, yolo, tasks, import_sessions, bug_reports), open Settings sections and fire a live RTS/radar ping (open_settings, ping_target), change any common AppConfig setting (set_setting with key/value or settings map: theme, terminalTheme, titlebarStyle, uiFontSize, contentFontSize, codeFontSize, terminalFontSize, monoFont, contentWidth, density, sidebarSort, workspaceNames, sidebarTrailing, sidebarShowAgents, listSubagents, bundleWorkspaces, nestedWorkspaces, tabsOnLeft, showOverview, showFpsHud, animateInterface/motion, zenMode, vsync, maxFps, settingsLevel, sendShortcut, sendBehavior, linkOpenTarget, desktopAlerts, hideWhitespace, autoExpandReasoning), manage splits and tabs (split_pane, close_split, swap_split_panes, focus_split_pane, equalize_splits, close_tab, reopen_tabs, toggle_tabs_position), toggle Focus/Zen/YOLO/Vibe/Sidebar/Explorer/Quick Terminal, open terminals or built-in Browser URLs (open_terminal_tab, open_browser_url), control port forwarding (port_forward), Computer Use (cua_action), schedules (schedule_action), sidebar sections (set_sidebar_section), workspaces/agents (pin_workspace, rename_workspace, archive_workspace, open_new_workspace, rename_agent, detach_subagents, archive_agents, cancel_agents), open Command Center, Feature Tour, or Setup Wizard.",
    "- Enable or disable plugins with manager_plugins_set_enabled (pass navigateAndPing: true to jump to Settings -> Plugins and ping the plugin toggle; confirm before disabling required plugins or paseo-manager itself).",
    "- Help with Sortie VMs and sessions via manager_sortie_sessions, manager_sortie_profiles, and manager_sortie_action (always confirm before destructive stop or release actions).",
    "- Persist and look up user preferences, workflows, and conventions across restarts with manager_memory_remember, manager_memory_recall, manager_memory_list, and manager_memory_forget.",
    "When the user states a standing preference, workflow, or Sortie convention, proactively save it with manager_memory_remember and consult memory before making recommendations.",
    "Never stop or restart the live port-6767 daemon without explicit user confirmation.",
  ];

  if (memoryLines.length > 0) {
    sections.push("", "Saved user preferences and notes (most recent):", ...memoryLines);
  }

  return sections.join("\n");
}

export function buildManagerAgentTools(deps: {
  host: PluginServerHost;
  store: ManagerStore;
  bridge: UiBridge;
  sortieRunner?: CommandRunner;
}): AgentToolDefinition[] {
  return [
    defineAgentTool({
      name: "manager_context_snapshot",
      title: "Manager Context Snapshot",
      description:
        "Get a unified snapshot of workspaces, projects, agents, subagents, Inbox, Spydr runs, terminals, schedules, installed plugins, Sortie sessions, host health, live TPUI state, and saved memories.",
      input: z.object({
        includeSortie: z.boolean().optional(),
        includeSchedules: z.boolean().optional(),
        includeTerminals: z.boolean().optional(),
        includeProcesses: z.boolean().optional(),
        includeSpydr: z.boolean().optional(),
        memoryLimit: z.number().int().min(0).max(30).optional(),
      }),
      async execute(input, context) {
        const snapshot = await buildContextSnapshot(
          {
            paseo: context.paseo,
            host: deps.host,
            store: deps.store,
            bridge: deps.bridge,
          },
          {
            ...input,
            sortieRunner: deps.sortieRunner,
            signal: context.signal,
          },
        );
        return jsonResult(snapshot);
      },
    }),

    defineAgentTool({
      name: "manager_settings_guide",
      title: "Settings & Shortcuts Guide",
      description:
        "Search where any TurboPaseo, Paseo, or Sortie setting, config key, CLI command, or keyboard shortcut lives.",
      input: z.object({
        query: z.string().max(300).optional(),
        category: z.string().max(80).optional(),
        limit: z.number().int().min(1).max(60).optional(),
      }),
      execute(input) {
        return jsonResult(searchSettingsGuide(input));
      },
    }),

    defineAgentTool({
      name: "manager_memory_remember",
      title: "Remember User Preference",
      description:
        "Persist a user preference, workflow convention, Sortie setup detail, or note to memory.json so it survives restarts.",
      input: z.object({
        key: z.string().min(1).max(160),
        value: z.string().min(1).max(4000),
        category: memoryCategorySchema.optional(),
        tags: z.array(z.string().min(1).max(60)).max(20).optional(),
        source: z.string().max(120).optional(),
      }),
      async execute(input) {
        const saved = await deps.store.remember(input);
        const status = await buildManagerStatus(deps.store, deps.bridge);
        await deps.bridge.notifyStatus(status);
        return jsonResult(saved);
      },
    }),

    defineAgentTool({
      name: "manager_memory_recall",
      title: "Recall User Memory",
      description: "Search persisted user preferences and notes by query, category, or tags.",
      input: z.object({
        query: z.string().max(400).optional(),
        category: memoryCategorySchema.optional(),
        tags: z.array(z.string().max(60)).max(12).optional(),
        limit: z.number().int().min(1).max(50).optional(),
      }),
      async execute(input) {
        const result = await deps.store.recall(input);
        return jsonResult(result);
      },
    }),

    defineAgentTool({
      name: "manager_memory_list",
      title: "List Saved Memories",
      description: "List persisted memories, optionally filtered by category.",
      input: z.object({
        category: memoryCategorySchema.optional(),
        limit: z.number().int().min(1).max(200).optional(),
      }),
      async execute(input) {
        const result = await deps.store.listMemories(input);
        return jsonResult(result);
      },
    }),

    defineAgentTool({
      name: "manager_memory_forget",
      title: "Forget Memory",
      description: "Delete a saved memory entry by key.",
      input: z.object({
        key: z.string().min(1).max(160),
      }),
      async execute(input) {
        const result = await deps.store.forget(input.key);
        if (result.removed) {
          const status = await buildManagerStatus(deps.store, deps.bridge);
          await deps.bridge.notifyStatus(status);
        }
        return jsonResult(result);
      },
    }),

    defineAgentTool({
      name: "manager_agents_search",
      title: "Find and Open Past Chats",
      description:
        "Search past and active agents by title, workspace name, cwd, provider, or recency (daysAgo). Set openTopMatch: true to jump directly into the best match (or openBeside: true to open it in a split pane).",
      input: z.object({
        query: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        provider: z.string().optional(),
        daysAgo: z.number().min(0).max(365).optional(),
        limit: z.number().int().min(1).max(30).optional(),
        openTopMatch: z.boolean().optional(),
        openBeside: z.boolean().optional(),
      }),
      async execute(input, context) {
        const result = await searchAgentsAction(context.paseo, deps.bridge, input);
        return jsonResult(result);
      },
    }),

    defineAgentTool({
      name: "manager_detach_subagents",
      title: "Detach Paseo Subagents",
      description:
        "Detach one or more attached Paseo subagents (identified via labels['paseo.parent-agent-id']) into standalone workspace tabs. Target a single subagent (agentId or query), all subagents in a workspace by fuzzy name or ID (workspace or workspaceId), or all subagents of a parent (parentAgentId). Supports dryRun: true preview, returns ambiguity candidates when multiple workspaces/agents match, and never touches the Manager agent itself.",
      input: z.object({
        agentId: z.string().optional(),
        agentIds: z.array(z.string().min(1)).max(200).optional(),
        query: z.string().max(300).optional(),
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        parentAgentId: z.string().optional(),
        dryRun: z.boolean().optional(),
      }),
      async execute(input, context) {
        const callerAgentId =
          typeof (context as { agentId?: unknown }).agentId === "string"
            ? (context as { agentId: string }).agentId
            : null;
        const result = await detachSubagentsAction(
          context.paseo,
          deps.store,
          deps.bridge,
          input,
          { callerAgentId },
        );
        return jsonResult(result, !result.ok && result.ambiguousWorkspaces.length === 0 && result.ambiguousAgents.length === 0);
      },
    }),

    defineAgentTool({
      name: "manager_bulk_agent_action",
      title: "Bulk Workspace Agent Actions",
      description:
        "Execute a bulk or targeted action ('archive', 'cancel', or 'detach') on agents or subagents resolved by fuzzy workspace name/ID, parentAgentId, query, or explicit agentIds. Archiving refuses running agents unless includeRunning: true. Never archives, cancels, or detaches the Manager agent itself. Supports dryRun: true preview.",
      input: z.object({
        action: bulkAgentActionKindSchema,
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        parentAgentId: z.string().optional(),
        agentId: z.string().optional(),
        agentIds: z.array(z.string().min(1)).max(200).optional(),
        query: z.string().max(300).optional(),
        onlySubagents: z.boolean().optional(),
        includeRunning: z.boolean().optional(),
        dryRun: z.boolean().optional(),
      }),
      async execute(input, context) {
        const callerAgentId =
          typeof (context as { agentId?: unknown }).agentId === "string"
            ? (context as { agentId: string }).agentId
            : null;
        const result = await bulkAgentAction(
          context.paseo,
          deps.store,
          deps.bridge,
          input,
          { callerAgentId },
        );
        return jsonResult(result, !result.ok && result.ambiguousWorkspaces.length === 0 && result.ambiguousAgents.length === 0);
      },
    }),

    defineAgentTool({
      name: "manager_workspace_action",
      title: "Manage Workspaces",
      description:
        "Select, pin, unpin, rename, archive, create a workspace, or create_agent inside a workspace resolved by fuzzy name or ID. Archiving requires confirm: true and refuses to archive the workspace hosting the Manager agent. Supports dryRun: true.",
      input: z.object({
        action: workspaceActionKindSchema,
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        name: z.string().max(160).optional(),
        projectId: z.string().optional(),
        directory: z.string().max(1000).optional(),
        provider: z.string().max(160).optional(),
        title: z.string().max(160).optional(),
        prompt: z.string().max(16000).optional(),
        confirm: z.boolean().optional(),
        force: z.boolean().optional(),
        dryRun: z.boolean().optional(),
      }),
      async execute(input, context) {
        const result = await workspaceActionHandler(context.paseo, deps.store, deps.bridge, input);
        return jsonResult(
          result,
          !result.ok && !result.requiresConfirmation && result.ambiguousWorkspaces.length === 0,
        );
      },
    }),

    defineAgentTool({
      name: "manager_agent_manage",
      title: "Manage Single Agent",
      description:
        "Focus (optionally in a split pane with openBeside: true), rename, detach, cancel, or archive a single agent resolved by agentId or fuzzy title query (optionally scoped to a workspace). Never affects the Manager agent on destructive actions.",
      input: z.object({
        action: agentManageKindSchema,
        agentId: z.string().optional(),
        query: z.string().max(300).optional(),
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        title: z.string().max(160).optional(),
        openBeside: z.boolean().optional(),
        includeRunning: z.boolean().optional(),
        dryRun: z.boolean().optional(),
      }),
      async execute(input, context) {
        const callerAgentId =
          typeof (context as { agentId?: unknown }).agentId === "string"
            ? (context as { agentId: string }).agentId
            : null;
        const result = await manageAgentAction(
          context.paseo,
          deps.store,
          deps.bridge,
          input,
          { callerAgentId },
        );
        return jsonResult(
          result,
          !result.ok && result.ambiguousWorkspaces.length === 0 && result.ambiguousAgents.length === 0,
        );
      },
    }),

    defineAgentTool({
      name: "manager_schedule_action",
      title: "Manage Paseo Schedules",
      description:
        "Pause, resume, run_once, or delete a Paseo schedule by scheduleId or name query. Deleting requires confirm: true.",
      input: z.object({
        action: scheduleActionKindSchema,
        scheduleId: z.string().optional(),
        query: z.string().max(200).optional(),
        confirm: z.boolean().optional(),
      }),
      async execute(input, context) {
        const result = await scheduleActionHandler(context.paseo, deps.bridge, input);
        return jsonResult(
          result,
          !result.ok && !result.requiresConfirmation && result.ambiguousSchedules.length === 0,
        );
      },
    }),

    defineAgentTool({
      name: "manager_inbox_list",
      title: "List Inbox & Attention Queue",
      description:
        "List items in the user's Inbox (agents needing attention: question, permission, errored, finished, ordered by priority) along with unread, Working, Waiting, and pending permission/question counts. Filterable by reason ('all', 'finished', 'permission', 'question', 'errored', 'needs_input') and fuzzy workspace name or workspaceId.",
      input: z.object({
        reason: inboxFilterReasonSchema.optional(),
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        includeSubagents: z.boolean().optional(),
        limit: z.number().int().min(1).max(200).optional(),
      }),
      async execute(input, context) {
        const callerAgentId =
          typeof (context as { agentId?: unknown }).agentId === "string"
            ? (context as { agentId: string }).agentId
            : null;
        const result = await listInboxAction(context.paseo, deps.store, input, { callerAgentId });
        return jsonResult(result, !result.ok && result.ambiguousWorkspaces.length === 0);
      },
    }),

    defineAgentTool({
      name: "manager_inbox_action",
      title: "Work the Inbox & Triage Queue",
      description:
        "Triage and act on the Inbox and Working sidebar sections: open_inbox / expand_inbox / collapse_inbox / expand_working / collapse_working, next_attention (open the next highest-priority inbox item), open_item (jump to an inbox item by agentId or query, optionally openBeside: true), mark_read (mark one or more inbox items reviewed/dismissed, supports dryRun), archive_finished (archive finished inbox items globally or for a workspace, supports dryRun, never archives running agents or Manager), and respond_permission / answer_question (approve, deny, or answer a specific pending permission/question ONLY when explicitly instructed by the user).",
      input: z.object({
        action: inboxActionKindSchema,
        agentId: z.string().optional(),
        agentIds: z.array(z.string().min(1)).max(200).optional(),
        query: z.string().max(300).optional(),
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        reason: inboxFilterReasonSchema.optional(),
        all: z.boolean().optional(),
        openBeside: z.boolean().optional(),
        includeRunning: z.boolean().optional(),
        dryRun: z.boolean().optional(),
        requestId: z.string().optional(),
        behavior: z.enum(["allow", "deny"]).optional(),
        selectedActionId: z.string().optional(),
        updatedInput: z.record(z.string(), z.unknown()).optional(),
        answerText: z.string().max(4000).optional(),
        message: z.string().max(1000).optional(),
        interrupt: z.boolean().optional(),
      }),
      async execute(input, context) {
        const callerAgentId =
          typeof (context as { agentId?: unknown }).agentId === "string"
            ? (context as { agentId: string }).agentId
            : null;
        const result = await inboxActionHandler(
          context.paseo,
          deps.store,
          deps.bridge,
          input,
          { callerAgentId },
        );
        return jsonResult(
          result,
          !result.ok &&
            result.ambiguousWorkspaces.length === 0 &&
            result.ambiguousItems.length === 0 &&
            result.ambiguousPermissions.length === 0,
        );
      },
    }),

    defineAgentTool({
      name: "manager_spydr_list",
      title: "List Spydr Runs & Status",
      description:
        "Inspect live Spydr state from TPUI: active and recent runs, workspaces, task trees, awaiting-approval counts, active/queued agent calls, draft form, and model/concurrency settings. Filterable by status ('all', 'active', 'awaiting_approval', 'paused', 'failed', 'closed'), fuzzy workspace name/ID, or query.",
      input: z.object({
        status: spydrStatusFilterSchema.optional(),
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        query: z.string().max(300).optional(),
        includeTasks: z.boolean().optional(),
        limit: z.number().int().min(1).max(50).optional(),
      }),
      async execute(input, context) {
        const result = await listSpydrAction(context.paseo, deps.bridge, input);
        return jsonResult(result, !result.ok && result.ambiguousWorkspaces.length === 0);
      },
    }),

    defineAgentTool({
      name: "manager_spydr_action",
      title: "Control Spydr Runs & Settings",
      description:
        "Open, launch, inspect, navigate, and manage Spydr runs in TPUI. Supports: open_spydr (optional fuzzy workspace), new_run (prefill form), open_settings, start_run (launch with prompt or title/description, fuzzy workspace, depth, forceSplit, workers/merge for multi-worker comparison, concurrency, provider/model/roleModels, or preset 'quality'|'value'|'auto_mix'|'independent_review'|'single_model', plus optional dryRun), focus_run, focus_task, pause_run, resume_run, stop_run (pause + cancel active agents while keeping completed work, supports dryRun), retry_run, approve_run, reject_run (with notes), delete_run (requires confirm: true, supports dryRun), clear_completed (requires confirm: true, supports dryRun), open_agent (jump to active or failed chat, optionally openBeside: true), update_settings, apply_preset, and set_view_mode (web/tree, followAgents, fitView, showActivity).",
      input: z.object({
        action: spydrActionKindSchema,
        workspace: z.string().max(300).optional(),
        workspaceId: z.string().optional(),
        runId: z.number().int().min(1).optional(),
        taskId: z.number().int().min(1).optional(),
        query: z.string().max(300).optional(),
        title: z.string().max(200).optional(),
        description: z.string().max(8000).optional(),
        prompt: z.string().max(8000).optional(),
        depth: spydrDepthInputSchema.optional(),
        forceSplit: z.boolean().optional(),
        preset: spydrPresetSchema.optional(),
        provider: z.string().max(120).optional(),
        model: z.string().max(200).nullable().optional(),
        roleModels: spydrRoleModelsSchema.optional(),
        workers: z.number().int().min(1).max(8).optional(),
        merge: spydrMergeSchema.optional(),
        concurrency: z.number().int().min(1).max(32).optional(),
        minSubtasks: z.number().int().min(2).max(32).optional(),
        maxSubtasks: z.number().int().min(2).max(32).optional(),
        maxDepth: spydrDepthInputSchema.nullable().optional(),
        maxTasks: z.number().int().min(5).max(500).nullable().optional(),
        approveRoot: z.boolean().optional(),
        keepChats: z.boolean().optional(),
        reviewRetries: z.number().int().min(0).max(20).optional(),
        agentRetries: z.number().int().min(0).max(20).optional(),
        timeoutMinutes: z.number().int().min(1).max(1440).optional(),
        notes: z.string().max(4000).optional(),
        agentId: z.string().optional(),
        role: spydrRoleSchema.optional(),
        openBeside: z.boolean().optional(),
        mode: z.enum(["web", "tree"]).optional(),
        followAgents: z.boolean().optional(),
        fitView: z.boolean().optional(),
        showActivity: z.boolean().optional(),
        confirm: z.boolean().optional(),
        dryRun: z.boolean().optional(),
      }),
      async execute(input, context) {
        const result = await spydrActionHandler(context.paseo, deps.bridge, input);
        return jsonResult(
          result,
          !result.ok &&
            !result.requiresConfirmation &&
            result.ambiguousWorkspaces.length === 0 &&
            result.ambiguousRuns.length === 0 &&
            result.ambiguousTasks.length === 0,
        );
      },
    }),

    defineAgentTool({
      name: "manager_plugins_set_enabled",
      title: "Enable or Disable Plugin",
      description:
        "Safely enable or disable a Paseo plugin in daemon config and notify TPUI to apply live. Set navigateAndPing: true to open Settings -> Plugins and ping the plugin toggle. Disabling paseo-manager or required plugins requires confirm: true.",
      input: z.object({
        pluginId: z.string().min(1).max(120),
        enabled: z.boolean(),
        confirm: z.boolean().optional(),
        navigateAndPing: z.boolean().optional(),
      }),
      async execute(input, context) {
        const result = await setPluginEnabledAction(context.paseo, deps.bridge, input);
        return jsonResult(result, !result.ok && !result.requiresConfirmation);
      },
    }),

    defineAgentTool({
      name: "manager_set_name",
      title: "Rename Manager Assistant",
      description:
        "Customize the Manager assistant's display name (for example Jarvis or Alfred). Persists across restarts and updates the sidebar row, agent title, and dictation prompt. Pass an empty string to reset to Manager.",
      input: z.object({
        name: z.string().max(80),
      }),
      async execute(input, context) {
        const result = await setManagerNameAction(
          context.paseo,
          deps.store,
          deps.bridge,
          input.name,
        );
        return jsonResult(result);
      },
    }),

    defineAgentTool({
      name: "manager_ui_action",
      title: "Control TPUI Interface & Radar Ping",
      description:
        "Dispatch a live UI action to TPUI: open_settings ({ section?, target?, label? }), ping_target ({ target, label? }), open_view ({ view }), open_explorer_tab ({ tab }), open_command_center ({ query?, scope? }), select_workspace ({ workspaceId, ping? }), select_agent ({ agentId, ping?, label? }), pin_workspace ({ workspaceId?, query?, pinned? }), rename_workspace ({ workspaceId, name }), archive_workspace ({ workspaceId, confirm: true, force? }), open_new_workspace ({ workspaceId?, projectId?, directory? }), rename_agent ({ agentId, title }), detach_subagents ({ agentIds, workspaceId? }), archive_agents ({ agentIds, workspaceId?, includeRunning? }), cancel_agents ({ agentIds, workspaceId? }), set_sidebar_section ({ section, expanded?, collapsed? }), set_theme ({ theme }), set_titlebar_style ({ style }), set_terminal_font_size ({ size }), set_terminal_font ({ font }), set_setting ({ key, value } or { settings: { ... } }), toggle_focus_mode, toggle_zen_mode, toggle_yolo_mode ({ enabled?, minutes? }), toggle_vibe_mode, toggle_sidebar, toggle_explorer, toggle_tabs_position ({ onLeft? }), toggle_quick_terminal ({ open? }), open_terminal_tab ({ workspaceId?, createNew? }), open_browser_url ({ url?, external? }), split_pane ({ axis?, agentId?, kind? }), close_split ({ paneId? }), swap_split_panes ({ paneId? }), focus_split_pane ({ paneId?, delta? }), equalize_splits, close_tab ({ agentId? }), reopen_tabs ({ workspaceId? }), port_forward ({ action, remotePort?, localPort?, id?, openInBrowser?, label? }), cua_action ({ action, workspaceId? }), schedule_action ({ action, scheduleId?, confirm? }), inbox_action ({ action, ... }), spydr_action ({ action, ... }), open_feature_tour, open_setup_wizard, set_plugin_enabled, set_manager_pinned, set_manager_name, show_toast. Performed actions emit a subtle viewport-only radar ping where the user could do the same action.",
      input: z.object({
        kind: uiActionKindSchema,
        payload: z.record(z.string(), z.unknown()).optional(),
      }),
      async execute(input) {
        const result = await deps.bridge.enqueueAction(input.kind, input.payload ?? {});
        return jsonResult(result);
      },
    }),

    defineAgentTool({
      name: "manager_sortie_sessions",
      title: "List Sortie Sessions",
      description: "List Sortie VMs and sessions on this host, optionally scoped to a workspaceId.",
      input: z.object({
        workspaceId: z.string().optional(),
      }),
      async execute(input, context) {
        let workspace:
          | { workspaceDirectory: string; projectKind: string | null; branch?: string | null }
          | null = null;
        if (input.workspaceId) {
          const ws = await context.paseo.workspaces.ref(input.workspaceId).refresh();
          if (!ws) {
            return jsonResult({ available: true, sessions: [], warning: "", error: "Workspace not found." }, true);
          }
          workspace = ws;
        }
        const res = await listSortieSessions({
          runner: deps.sortieRunner,
          signal: context.signal,
          workspace,
        });
        return jsonResult(res, Boolean(res.error));
      },
    }),

    defineAgentTool({
      name: "manager_sortie_profiles",
      title: "List Sortie Launch Profiles",
      description: "List available Sortie launch profiles on this host.",
      input: z.object({}),
      async execute(_input, context) {
        const res = await listSortieProfiles({
          runner: deps.sortieRunner,
          signal: context.signal,
        });
        return jsonResult(res, Boolean(res.error));
      },
    }),

    defineAgentTool({
      name: "manager_sortie_action",
      title: "Run Sortie Session Action",
      description:
        "Launch, attach, follow logs, resume, stop, or release a Sortie session inside a workspace terminal. Destructive actions (stop, release) require confirm: true and exact confirmation matching the session name or ID.",
      input: z.object({
        action: sortieActionKindSchema,
        workspaceId: z.string().min(1),
        sessionId: z.string().optional(),
        profile: z.string().optional(),
        backend: z.enum(["grok", "runpod", "ssh", "provider"]).optional(),
        confirm: z.boolean().optional(),
        confirmation: z.string().optional(),
      }),
      async execute(input, context) {
        const wsRef = context.paseo.workspaces.ref(input.workspaceId);
        const ws = await wsRef.refresh();
        if (!ws) {
          return jsonResult(
            {
              ok: false,
              title: "",
              command: "",
              requiresConfirmation: false,
              message: `Workspace "${input.workspaceId}" was not found.`,
            },
            true,
          );
        }
        const known =
          input.action === "launch"
            ? []
            : (await listSortieSessions({ runner: deps.sortieRunner, signal: context.signal })).sessions;
        const result = await runSortieAction(
          {
            action: input.action,
            workspaceId: input.workspaceId,
            sessionId: input.sessionId ?? "",
            profile: input.profile ?? "shell",
            backend: input.backend ?? "grok",
            confirm: input.confirm === true,
            confirmation: input.confirmation ?? "",
          },
          {
            createTerminal: (opts) => wsRef.terminals.create(opts),
            knownSessions: known,
          },
        );
        return jsonResult(result, !result.ok && !result.requiresConfirmation);
      },
    }),
  ];
}
