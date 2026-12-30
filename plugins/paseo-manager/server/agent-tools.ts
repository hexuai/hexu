import {
  defineAgentTool,
  type AgentToolDefinition,
  type PluginServerHost,
  type PluginSessionOpenRequest,
} from "@getpaseo/plugin/server";
import { z } from "zod";
import {
  DEFAULT_MANAGER_NAME,
  MANAGER_PLUGIN_ID,
  memoryCategorySchema,
  sortieActionKindSchema,
  uiActionKindSchema,
} from "../shared/contracts";
import {
  buildManagerStatus,
  searchAgentsAction,
  setManagerNameAction,
  setPluginEnabledAction,
  type UiBridge,
} from "./actions";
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
    "- Inspect live context with manager_context_snapshot (workspaces, projects, agents, subagents, terminals, schedules, plugins, Sortie sessions, host resources, and live TPUI state).",
    "- Look up where any TurboPaseo, Paseo, or Sortie setting, config key, CLI command, or shortcut lives with manager_settings_guide (each entry includes a pingTarget ID when available).",
    "- Find and jump to past or active chats/agents by title, workspace, or recency with manager_agents_search (set openTopMatch: true to open and highlight it immediately).",
    "- Rename yourself whenever the user asks (e.g. 'Call yourself Jarvis') using manager_set_name, which persists across restarts and updates the sidebar, side-tab rail, and voice prompt.",
    "- Control TPUI directly with manager_ui_action: open Settings sections and fire a live RTS/radar ping on a specific control (open_settings with { section, target, label }), ping any target (ping_target), pin/unpin workspaces (pin_workspace with { workspaceId or query, pinned }), collapse/expand sidebar sections (set_sidebar_section with { section: 'monitoring'|'tools'|'inbox'|'working'|'tasks'|'setup'|'maintenance'|'plugins', collapsed/expanded }), open Command Center, switch views/workspaces/agents/Explorer tabs, change theme/titlebar/terminal font size, toggle Focus/Zen/YOLO/Vibe/Sidebar/Explorer/split panes, open Feature Tour, or pin/unpin/rename Manager.",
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
        "Get a unified snapshot of workspaces, projects, agents, subagents, terminals, schedules, installed plugins, Sortie sessions, host health, live TPUI state, and saved memories.",
      input: z.object({
        includeSortie: z.boolean().optional(),
        includeSchedules: z.boolean().optional(),
        includeTerminals: z.boolean().optional(),
        includeProcesses: z.boolean().optional(),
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
        "Dispatch a live UI action to TPUI: open_settings ({ section?, target?, label? }), ping_target ({ target, label? }), pin_workspace ({ workspaceId?, query?, pinned? }), set_sidebar_section ({ section, expanded?, collapsed? }), open_command_center ({ query?, scope? }), open_view ({ view }), select_workspace ({ workspaceId }), select_agent ({ agentId, ping? }), open_explorer_tab ({ tab }), set_theme ({ theme }), set_titlebar_style ({ style }), set_terminal_font_size ({ size }), set_terminal_font ({ font }), toggle_focus_mode, toggle_zen_mode, toggle_yolo_mode, toggle_vibe_mode, toggle_sidebar, toggle_explorer, split_pane, close_split, open_feature_tour, open_setup_wizard, set_plugin_enabled, set_manager_pinned, show_toast. Performed actions emit a subtle viewport-only radar ping where the user could do the same action.",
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
