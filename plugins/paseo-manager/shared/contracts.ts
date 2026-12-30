import { defineRpc, defineSubscription } from "@getpaseo/plugin";
import { z } from "zod";

export const MANAGER_PLUGIN_ID = "paseo-manager";
export const DEFAULT_MANAGER_NAME = "Manager";
export const MAX_MANAGER_NAME_LENGTH = 40;

export const memoryCategorySchema = z.enum([
  "preference",
  "workflow",
  "sortie",
  "project",
  "setting",
  "note",
]);
export type MemoryCategory = z.infer<typeof memoryCategorySchema>;

export const memoryEntrySchema = z.object({
  key: z.string(),
  value: z.string(),
  category: memoryCategorySchema,
  tags: z.array(z.string()),
  source: z.string().optional(),
  createdAt: z.string(),
  updatedAt: z.string(),
});
export type MemoryEntry = z.infer<typeof memoryEntrySchema>;

export const memoryMatchSchema = z.object({
  entry: memoryEntrySchema,
  score: z.number(),
});
export type MemoryMatch = z.infer<typeof memoryMatchSchema>;

export const uiStateSnapshotSchema = z.object({
  activeView: z.string().default("conversation"),
  selectedWorkspaceId: z.string().nullable().default(null),
  selectedAgentId: z.string().nullable().default(null),
  openTabs: z.array(z.string()).default([]),
  splitPaneCount: z.number().int().min(0).default(0),
  theme: z.string().default("paseo-dark"),
  density: z.string().default("compact"),
  terminalFont: z.string().default(""),
  explorerOpen: z.boolean().default(false),
  explorerTab: z.string().default("files"),
  sidebarOpen: z.boolean().default(true),
  focusMode: z.boolean().default(false),
  yoloMode: z.boolean().default(false),
  vibeMode: z.boolean().default(false),
  settingsLevel: z.string().default("standard"),
  managerPinned: z.boolean().default(true),
  managerName: z.string().default(DEFAULT_MANAGER_NAME),
  daemonUrl: z.string().default(""),
  updatedAt: z.string().optional(),
});
export type UiStateSnapshot = z.infer<typeof uiStateSnapshotSchema>;

export const uiActionKindSchema = z.enum([
  "open_settings",
  "open_view",
  "open_command_center",
  "select_workspace",
  "select_agent",
  "open_explorer_tab",
  "ping_target",
  "pin_workspace",
  "set_sidebar_section",
  "set_theme",
  "set_titlebar_style",
  "set_terminal_font_size",
  "set_terminal_font",
  "toggle_focus_mode",
  "toggle_zen_mode",
  "toggle_yolo_mode",
  "toggle_vibe_mode",
  "toggle_sidebar",
  "toggle_explorer",
  "split_pane",
  "close_split",
  "open_feature_tour",
  "open_setup_wizard",
  "set_plugin_enabled",
  "set_manager_pinned",
  "set_manager_name",
  "show_toast",
]);
export type UiActionKind = z.infer<typeof uiActionKindSchema>;

export const uiActionSchema = z.object({
  id: z.string(),
  kind: uiActionKindSchema,
  payload: z.record(z.string(), z.unknown()).default({}),
  createdAt: z.string(),
});
export type UiAction = z.infer<typeof uiActionSchema>;

export const managerStatusSchema = z.object({
  name: z.string().default(DEFAULT_MANAGER_NAME),
  agentId: z.string().nullable(),
  workspaceId: z.string().nullable(),
  pinned: z.boolean(),
  provider: z.string().nullable(),
  model: z.string().nullable(),
  memoryCount: z.number().int().min(0),
  memoryRevision: z.number().int().min(0).default(0),
  uiStateUpdatedAt: z.string().nullable(),
  pendingActionsCount: z.number().int().min(0),
});
export type ManagerStatus = z.infer<typeof managerStatusSchema>;

export const getStatus = defineRpc({
  name: "manager.status",
  input: z.object({}).default({}),
  output: managerStatusSchema,
});

export const ensureAgent = defineRpc({
  name: "manager.ensure_agent",
  input: z
    .object({
      provider: z.string().optional(),
      model: z.string().optional(),
      cwd: z.string().optional(),
      workspaceId: z.string().optional(),
      forceNew: z.boolean().optional(),
    })
    .default({}),
  output: z.object({
    name: z.string().default(DEFAULT_MANAGER_NAME),
    agentId: z.string(),
    workspaceId: z.string().nullable(),
    created: z.boolean(),
    provider: z.string(),
    model: z.string().nullable(),
    pinned: z.boolean(),
  }),
});

export const setPinned = defineRpc({
  name: "manager.set_pinned",
  input: z.object({
    pinned: z.boolean(),
  }),
  output: z.object({
    pinned: z.boolean(),
    agentId: z.string().nullable(),
  }),
});

export const setName = defineRpc({
  name: "manager.set_name",
  input: z.object({
    name: z.string().max(80),
  }),
  output: z.object({
    name: z.string(),
    agentId: z.string().nullable(),
    status: managerStatusSchema,
  }),
});

export const memoryRemember = defineRpc({
  name: "manager.memory.remember",
  input: z.object({
    key: z.string().min(1).max(160),
    value: z.string().min(1).max(4000),
    category: memoryCategorySchema.default("preference"),
    tags: z.array(z.string().min(1).max(60)).max(20).default([]),
    source: z.string().max(120).optional(),
  }),
  output: z.object({
    entry: memoryEntrySchema,
    totalCount: z.number().int().min(0),
    evictedKeys: z.array(z.string()),
  }),
});

export const memoryRecall = defineRpc({
  name: "manager.memory.recall",
  input: z
    .object({
      query: z.string().max(400).optional(),
      category: memoryCategorySchema.optional(),
      tags: z.array(z.string().max(60)).max(12).optional(),
      limit: z.number().int().min(1).max(50).default(10),
    })
    .default({}),
  output: z.object({
    matches: z.array(memoryMatchSchema),
    totalCount: z.number().int().min(0),
  }),
});

export const memoryList = defineRpc({
  name: "manager.memory.list",
  input: z
    .object({
      category: memoryCategorySchema.optional(),
      limit: z.number().int().min(1).max(200).default(50),
    })
    .default({}),
  output: z.object({
    entries: z.array(memoryEntrySchema),
    totalCount: z.number().int().min(0),
  }),
});

export const memoryForget = defineRpc({
  name: "manager.memory.forget",
  input: z.object({
    key: z.string().min(1).max(160),
  }),
  output: z.object({
    removed: z.boolean(),
    key: z.string(),
    totalCount: z.number().int().min(0),
  }),
});

export const updateUiState = defineRpc({
  name: "manager.ui_state.update",
  input: uiStateSnapshotSchema,
  output: z.object({
    ok: z.boolean(),
    updatedAt: z.string(),
  }),
});

export const queueUiAction = defineRpc({
  name: "manager.ui.action",
  input: z.object({
    kind: uiActionKindSchema,
    payload: z.record(z.string(), z.unknown()).default({}),
  }),
  output: z.object({
    queued: z.boolean(),
    deliveredToSubscribers: z.number().int().min(0),
    action: uiActionSchema,
  }),
});

export const pollUiActions = defineRpc({
  name: "manager.ui.actions.poll",
  input: z
    .object({
      afterId: z.string().optional(),
      ackIds: z.array(z.string()).optional(),
    })
    .default({}),
  output: z.object({
    actions: z.array(uiActionSchema),
    status: managerStatusSchema,
  }),
});

export const watchUiActions = defineSubscription({
  name: "manager.ui.actions.watch",
  input: z.object({}).default({}),
  event: z.discriminatedUnion("type", [
    z.object({
      type: z.literal("status"),
      status: managerStatusSchema,
    }),
    z.object({
      type: z.literal("action"),
      action: uiActionSchema,
    }),
  ]),
});

export const contextSnapshot = defineRpc({
  name: "manager.context.snapshot",
  input: z
    .object({
      includeSortie: z.boolean().default(true),
      includeSchedules: z.boolean().default(true),
      includeTerminals: z.boolean().default(true),
      includeProcesses: z.boolean().default(true),
      memoryLimit: z.number().int().min(0).max(30).default(12),
    })
    .default({}),
  output: z.record(z.string(), z.unknown()),
});

export const settingsGuideEntrySchema = z.object({
  id: z.string(),
  title: z.string(),
  category: z.string(),
  settingsSection: z.string().nullable(),
  pingTarget: z.string().nullable().default(null),
  configPath: z.string().nullable(),
  configKey: z.string().nullable(),
  cli: z.string().nullable(),
  shortcut: z.string().nullable(),
  summary: z.string(),
  tags: z.array(z.string()),
});
export type SettingsGuideEntry = z.infer<typeof settingsGuideEntrySchema>;

export const settingsGuide = defineRpc({
  name: "manager.settings.guide",
  input: z
    .object({
      query: z.string().max(300).optional(),
      category: z.string().max(80).optional(),
      limit: z.number().int().min(1).max(60).default(15),
    })
    .default({}),
  output: z.object({
    entries: z.array(settingsGuideEntrySchema),
    totalCatalogSize: z.number().int().min(0),
  }),
});

export const setPluginEnabled = defineRpc({
  name: "manager.plugins.set_enabled",
  input: z.object({
    pluginId: z.string().min(1).max(120),
    enabled: z.boolean(),
    confirm: z.boolean().default(false),
    navigateAndPing: z.boolean().default(false),
  }),
  output: z.object({
    ok: z.boolean(),
    pluginId: z.string(),
    enabled: z.boolean(),
    previousEnabled: z.boolean().nullable(),
    requiresConfirmation: z.boolean().default(false),
    message: z.string(),
  }),
});

export const agentSearchMatchSchema = z.object({
  agentId: z.string(),
  title: z.string().nullable(),
  workspaceId: z.string().nullable(),
  workspaceName: z.string().nullable(),
  provider: z.string(),
  model: z.string().nullable(),
  status: z.string(),
  cwd: z.string(),
  lastActivityAt: z.string().nullable(),
  score: z.number(),
});
export type AgentSearchMatch = z.infer<typeof agentSearchMatchSchema>;

export const agentsSearch = defineRpc({
  name: "manager.agents.search",
  input: z
    .object({
      query: z.string().max(300).default(""),
      workspaceId: z.string().optional(),
      provider: z.string().optional(),
      daysAgo: z.number().min(0).max(365).optional(),
      limit: z.number().int().min(1).max(30).default(10),
      openTopMatch: z.boolean().default(false),
      openBeside: z.boolean().default(false),
    })
    .default({}),
  output: z.object({
    matches: z.array(agentSearchMatchSchema),
    totalScanned: z.number().int().min(0),
    openedAgentId: z.string().nullable(),
  }),
});

export const sortieSessionSchema = z.object({
  id: z.string(),
  name: z.string(),
  machine: z.string(),
  machineError: z.string(),
  backend: z.string(),
  profile: z.string(),
  repo: z.string(),
  branch: z.string(),
  created: z.string(),
});
export type SortieSession = z.infer<typeof sortieSessionSchema>;

export const sortieSessions = defineRpc({
  name: "manager.sortie.sessions",
  input: z
    .object({
      workspaceId: z.string().optional(),
    })
    .default({}),
  output: z.object({
    available: z.boolean(),
    sessions: z.array(sortieSessionSchema),
    warning: z.string(),
    error: z.string().nullable(),
    updatedAt: z.string(),
  }),
});

export const sortieProfiles = defineRpc({
  name: "manager.sortie.profiles",
  input: z.object({}).default({}),
  output: z.object({
    available: z.boolean(),
    profiles: z.array(z.string()),
    error: z.string().nullable(),
  }),
});

export const sortieActionKindSchema = z.enum([
  "launch",
  "attach",
  "follow",
  "stop",
  "resume",
  "release",
]);
export type SortieActionKind = z.infer<typeof sortieActionKindSchema>;

export const sortieAction = defineRpc({
  name: "manager.sortie.action",
  input: z.object({
    action: sortieActionKindSchema,
    workspaceId: z.string().min(1),
    sessionId: z.string().default(""),
    profile: z.string().default("shell"),
    backend: z.enum(["grok", "runpod", "ssh", "provider"]).default("grok"),
    confirm: z.boolean().default(false),
    confirmation: z.string().default(""),
  }),
  output: z.object({
    ok: z.boolean(),
    title: z.string(),
    command: z.string(),
    requiresConfirmation: z.boolean().default(false),
    message: z.string(),
  }),
});
