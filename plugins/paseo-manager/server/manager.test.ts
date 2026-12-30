import { afterEach, describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PaseoApi } from "@getpaseo/client";
import type { PluginSessionOpenRequest } from "@getpaseo/plugin/server";
import {
  buildManagerStatus,
  ensureManagerAgent,
  MAX_ACTION_QUEUE,
  searchAgentsAction,
  setPluginEnabledAction,
  UiBridge,
  type UiBridgeEvent,
} from "./actions";
import {
  buildManagerAgentTools,
  buildManagerSystemPrompt,
  isManagerAgent,
} from "./agent-tools";
import { buildContextSnapshot } from "./context";
import { searchSettingsGuide, SETTINGS_GUIDE_CATALOG } from "./settings-guide";
import {
  listSortieProfiles,
  listSortieSessions,
  runSortieAction,
  type CommandRunner,
} from "./sortie-bridge";
import { ManagerStore, normalizeMemoryKey } from "./store";

const tempDirs: string[] = [];

function makeTempDir(prefix = "paseo-manager-test-"): string {
  const dir = mkdtempSync(path.join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop()!, { recursive: true, force: true });
  }
});

function createFakePaseo(overrides: {
  plugins?: Record<string, Record<string, unknown>>;
  pluginsEnabled?: boolean;
  agents?: Array<Record<string, unknown>>;
  workspaces?: Array<Record<string, unknown>>;
  projects?: Array<Record<string, unknown>>;
  terminals?: Array<Record<string, unknown>>;
  schedules?: Array<Record<string, unknown>>;
  providers?: Array<{ provider: string; available: boolean; error?: string | null }>;
} = {}) {
  const patchedConfigs: Array<Record<string, unknown>> = [];
  const createdAgents: Array<Record<string, unknown>> = [];
  const createdTerminals: Array<{ workspaceId: string; options: Record<string, unknown> }> = [];
  let configState: Record<string, unknown> = {
    pluginsEnabled: overrides.pluginsEnabled ?? true,
    plugins: overrides.plugins ?? {
      sortie: { source: "directory", path: "/tmp/plugins/sortie", enabled: true },
      "paseo-yolo": { source: "directory", path: "/tmp/plugins/paseo-yolo", enabled: false },
      "paseo-manager": { source: "directory", path: "/tmp/plugins/paseo-manager", enabled: true },
      "core-auth": { source: "directory", path: "/tmp/plugins/core-auth", enabled: true, required: true },
    },
  };
  const agentMap = new Map<string, Record<string, unknown>>();
  for (const a of overrides.agents ?? []) {
    agentMap.set(String(a.id), a);
  }
  const workspaceMap = new Map<string, Record<string, unknown>>();
  for (const w of overrides.workspaces ?? []) {
    workspaceMap.set(String(w.id), w);
  }

  let nextAgentNum = 1;

  const createAgentIn = async (opts: Record<string, unknown>, wsId?: string) => {
    const id = `agent-mgr-${nextAgentNum++}`;
    const cfg = (opts.config as Record<string, unknown>) ?? {};
    const snap = {
      id,
      workspaceId: wsId ?? null,
      provider: String(cfg.provider ?? "claude").split("/")[0],
      model: String(cfg.provider ?? "").includes("/") ? String(cfg.provider).split("/")[1] : null,
      status: "idle",
      title: opts.title ?? null,
      cwd: opts.cwd ?? "/tmp",
    };
    agentMap.set(id, snap);
    createdAgents.push({ opts, workspaceId: wsId ?? null, id });
    return {
      id,
      refresh: async () => agentMap.get(id) ?? null,
    };
  };

  const paseo = {
    workspaces: {
      list: async () => ({
        entries: [...workspaceMap.values()],
        pageInfo: { hasMore: false },
      }),
      ref: (id: string) => ({
        refresh: async () => workspaceMap.get(id) ?? null,
        agents: {
          create: (opts: Record<string, unknown>) => createAgentIn(opts, id),
        },
        terminals: {
          create: async (options: Record<string, unknown>) => {
            createdTerminals.push({ workspaceId: id, options });
            return { id: `term-${createdTerminals.length}` };
          },
        },
      }),
    },
    projects: {
      list: async () => ({
        entries: overrides.projects ?? [],
      }),
    },
    agents: {
      list: async () => ({
        entries: [...agentMap.values()],
        pageInfo: { hasMore: false },
      }),
      ref: (id: string) => ({
        refresh: async () => agentMap.get(id) ?? null,
      }),
      create: (opts: Record<string, unknown>) => createAgentIn(opts),
    },
    terminals: {
      list: async () => ({
        terminals: overrides.terminals ?? [],
      }),
    },
    schedules: {
      list: async () => overrides.schedules ?? [],
    },
    providers: {
      listAvailable: async () => ({
        providers: overrides.providers ?? [
          { provider: "codex", available: true, error: null },
          { provider: "claude", available: true, error: null },
        ],
      }),
    },
    config: {
      get: async () => ({ requestId: "req-1", config: configState }),
      patch: async (patch: Record<string, unknown>) => {
        patchedConfigs.push(patch);
        configState = {
          ...configState,
          ...patch,
          plugins: patch.plugins
            ? { ...(configState.plugins as Record<string, unknown>), ...(patch.plugins as Record<string, unknown>) }
            : configState.plugins,
        };
        return { requestId: "req-2", config: configState };
      },
    },
  } as unknown as PaseoApi;

  return { paseo, patchedConfigs, createdAgents, createdTerminals, getConfig: () => configState };
}

describe("ManagerStore persistence and memory", () => {
  test("persists state and memories atomically with 0600 permissions and survives reloads", async () => {
    const dir = makeTempDir();
    const store1 = new ManagerStore(dir);

    const updated = await store1.updateState((draft) => {
      draft.agentId = "agent-123";
      draft.workspaceId = "ws-456";
      draft.pinned = false;
      draft.provider = "claude";
    });
    expect(updated.agentId).toBe("agent-123");
    expect(updated.pinned).toBe(false);

    const remembered = await store1.remember({
      key: "Sortie Default Backend",
      value: "Use grok backend with shell profile for Rust cargo tests",
      category: "sortie",
      tags: ["Sortie", "Cargo", "VM"],
      source: "user",
    });
    expect(remembered.entry.key).toBe("sortie_default_backend");
    expect(remembered.entry.tags).toEqual(["sortie", "cargo", "vm"]);
    expect(remembered.totalCount).toBe(1);
    expect(remembered.evictedKeys).toEqual([]);

    if (process.platform !== "win32") {
      expect(statSync(path.join(dir, "state.json")).mode & 0o777).toBe(0o600);
      expect(statSync(path.join(dir, "memory.json")).mode & 0o777).toBe(0o600);
    }

    // Reload from disk with a fresh store instance.
    const store2 = new ManagerStore(dir);
    const reloadedState = await store2.loadState();
    expect(reloadedState.agentId).toBe("agent-123");
    expect(reloadedState.workspaceId).toBe("ws-456");
    expect(reloadedState.pinned).toBe(false);

    const listed = await store2.listMemories();
    expect(listed.totalCount).toBe(1);
    expect(listed.entries[0].key).toBe("sortie_default_backend");
  });

  test("scores memory recall by exact key, query tokens, category, and tags and supports forget", async () => {
    const dir = makeTempDir();
    const store = new ManagerStore(dir);

    await store.remember(
      {
        key: "theme_pref",
        value: "Prefer Liquid Glass dark theme on desktop",
        category: "preference",
        tags: ["ui", "theme"],
      },
      () => "2026-01-01T00:00:01.000Z",
    );
    await store.remember(
      {
        key: "sortie_cargo_workflow",
        value: "Always run cargo test --locked on a Sortie VM and remove VM after",
        category: "sortie",
        tags: ["sortie", "rust", "cargo"],
      },
      () => "2026-01-01T00:00:02.000Z",
    );
    await store.remember(
      {
        key: "bun_over_npm",
        value: "Use bun instead of npm outside paseo submodule",
        category: "workflow",
        tags: ["bun", "tooling"],
      },
      () => "2026-01-01T00:00:03.000Z",
    );

    const recallSortie = await store.recall({ query: "cargo sortie vm", limit: 5 });
    expect(recallSortie.matches.length).toBe(1);
    expect(recallSortie.matches[0].entry.key).toBe("sortie_cargo_workflow");

    const recallTag = await store.recall({ tags: ["theme"] });
    expect(recallTag.matches.map((m) => m.entry.key)).toEqual(["theme_pref"]);

    const recallCategory = await store.recall({ category: "workflow" });
    expect(recallCategory.matches.map((m) => m.entry.key)).toEqual(["bun_over_npm"]);

    const forgot = await store.forget("Theme Pref");
    expect(forgot.removed).toBe(true);
    expect(forgot.key).toBe(normalizeMemoryKey("Theme Pref"));
    expect(forgot.totalCount).toBe(2);

    const summary = await store.buildMemorySummary(5);
    expect(summary.length).toBe(2);
    expect(summary[0]).toContain("bun_over_npm");
  });

  test("enforces bounded memory capacity by evicting oldest updated entries", async () => {
    const dir = makeTempDir();
    const store = new ManagerStore(dir, { maxMemories: 3 });

    await store.remember({ key: "k1", value: "v1" }, () => "2026-01-01T00:00:01.000Z");
    await store.remember({ key: "k2", value: "v2" }, () => "2026-01-01T00:00:02.000Z");
    await store.remember({ key: "k3", value: "v3" }, () => "2026-01-01T00:00:03.000Z");
    // Refresh k1 so k2 becomes the oldest.
    await store.remember({ key: "k1", value: "v1-updated" }, () => "2026-01-01T00:00:04.000Z");
    const fourth = await store.remember({ key: "k4", value: "v4" }, () => "2026-01-01T00:00:05.000Z");

    expect(fourth.totalCount).toBe(3);
    expect(fourth.evictedKeys).toEqual(["k2"]);
    const keys = (await store.listMemories()).entries.map((e) => e.key);
    expect(keys).toEqual(["k4", "k1", "k3"]);
    const raw = JSON.parse(readFileSync(path.join(dir, "memory.json"), "utf8"));
    expect(raw.entries.length).toBe(3);
  });
});

describe("Manager agent persistence and UI bridge", () => {
  test("creates and reuses a single persistent Manager agent across ensure_agent calls", async () => {
    const dir = makeTempDir();
    const store = new ManagerStore(dir);
    const bridge = new UiBridge();
    const fake = createFakePaseo({
      workspaces: [{ id: "ws-1", name: "main", workspaceDirectory: "/repo/main", projectKind: "git" }],
    });

    const first = await ensureManagerAgent(fake.paseo, store, bridge, {});
    expect(first.created).toBe(true);
    expect(first.agentId).toBe("agent-mgr-1");
    expect(first.workspaceId).toBe("ws-1");
    expect(first.provider).toBe("claude");
    expect(first.pinned).toBe(true);

    const second = await ensureManagerAgent(fake.paseo, store, bridge, {});
    expect(second.created).toBe(false);
    expect(second.agentId).toBe("agent-mgr-1");
    expect(fake.createdAgents.length).toBe(1);

    const status = await buildManagerStatus(store, bridge);
    expect(status.agentId).toBe("agent-mgr-1");
    expect(status.pinned).toBe(true);
  });

  test("tracks live UI state, delivers actions to subscribers, and bounds action queue", async () => {
    const bridge = new UiBridge();
    const events: UiBridgeEvent[] = [];
    const controller = new AbortController();

    const unsub = bridge.subscribe({
      push: async (ev) => {
        events.push(ev);
      },
      signal: controller.signal,
    });

    const update = bridge.updateUiState({
      activeView: "settings",
      selectedWorkspaceId: "ws-1",
      selectedAgentId: "agent-1",
      openTabs: ["agent-1", "agent-2"],
      splitPaneCount: 2,
      theme: "liquid-glass",
      density: "compact",
      terminalFont: "JetBrains Mono",
      explorerOpen: true,
      explorerTab: "sortie",
      sidebarOpen: true,
      focusMode: false,
      yoloMode: false,
      vibeMode: false,
      settingsLevel: "standard",
      managerPinned: true,
      daemonUrl: "ws://127.0.0.1:6767/ws",
    });
    expect(update.ok).toBe(true);
    expect(bridge.getUiState()?.explorerTab).toBe("sortie");

    const queued = await bridge.enqueueAction("open_settings", { section: "plugins" });
    expect(queued.queued).toBe(true);
    expect(queued.deliveredToSubscribers).toBe(1);
    expect(events.length).toBe(1);
    expect(events[0].type).toBe("action");

    const polled = bridge.pollActions();
    expect(polled.length).toBe(1);
    expect(bridge.pollActions({ ackIds: [queued.action.id] })).toEqual([]);

    unsub();
    for (let i = 0; i < MAX_ACTION_QUEUE + 10; i += 1) {
      await bridge.enqueueAction("show_toast", { message: `msg-${i}` });
    }
    expect(bridge.pendingCount()).toBe(MAX_ACTION_QUEUE);
  });
});

describe("Context snapshot, settings guide, plugin toggling, and Sortie guardrails", () => {
  test("aggregates workspaces, projects, agents, subagents, plugins, Sortie, UI state, and memories", async () => {
    const dir = makeTempDir();
    const store = new ManagerStore(dir);
    const bridge = new UiBridge();
    await store.remember({ key: "pref_shell", value: "Prefer zsh in terminals", category: "preference" });
    bridge.updateUiState({
      activeView: "conversation",
      selectedWorkspaceId: "ws-1",
      selectedAgentId: "a-1",
      openTabs: ["a-1"],
      splitPaneCount: 1,
      theme: "paseo-dark",
      density: "compact",
      terminalFont: "",
      explorerOpen: true,
      explorerTab: "sortie",
      sidebarOpen: true,
      focusMode: false,
      yoloMode: false,
      vibeMode: false,
      settingsLevel: "standard",
      managerPinned: true,
      daemonUrl: "ws://127.0.0.1:6767/ws",
    });

    const fake = createFakePaseo({
      projects: [{ id: "p-1", displayName: "turbopaseo", rootPath: "/repo", kind: "git" }],
      workspaces: [{ id: "ws-1", name: "feat", projectId: "p-1", projectDisplayName: "turbopaseo", branch: "main", kind: "worktree", workspaceDirectory: "/repo/wt" }],
      agents: [
        { id: "a-1", workspaceId: "ws-1", parentAgentId: null, title: "Lead", provider: "claude", status: "running", requiresAttention: false },
        { id: "a-2", workspaceId: "ws-1", parentAgentId: "a-1", title: "Worker", provider: "codex", status: "idle", requiresAttention: true, attentionReason: "finished" },
      ],
      terminals: [{ id: "t-1", workspaceId: "ws-1", title: "shell", isScript: false }],
      schedules: [{ id: "s-1", name: "nightly", paused: false }],
    });

    const runner: CommandRunner = async (_cmd, args) => {
      if (args.includes("ls")) {
        return {
          stdout: JSON.stringify({
            items: [
              {
                id: "20261230-095800",
                name: "rust-ci",
                machine: "running",
                backend: "grok",
                profile: "shell",
                repo: "maci0/turbopaseo",
                branch: "main",
                created: "2026-12-30T01:58:00Z",
              },
            ],
          }),
          stderr: "",
        };
      }
      return { stdout: "", stderr: "" };
    };

    const snap = await buildContextSnapshot(
      {
        paseo: fake.paseo,
        host: { id: "host-1", label: "devbox" },
        store,
        bridge,
      },
      { sortieRunner: runner },
    );

    const summary = snap.summary as Record<string, number>;
    expect(summary.projectCount).toBe(1);
    expect(summary.workspaceCount).toBe(1);
    expect(summary.agentCount).toBe(2);
    expect(summary.subagentCount).toBe(1);
    expect(summary.runningAgentCount).toBe(1);
    expect(summary.attentionAgentCount).toBe(1);
    expect(summary.terminalCount).toBe(1);
    expect(summary.scheduleCount).toBe(1);
    expect(summary.sortieSessionCount).toBe(1);
    expect((snap.uiState as Record<string, unknown>).explorerTab).toBe("sortie");
    expect((snap.memories as Array<Record<string, unknown>>).length).toBe(1);
  });

  test("searches settings guide accurately", () => {
    expect(SETTINGS_GUIDE_CATALOG.length).toBeGreaterThan(10);
    const sortieRes = searchSettingsGuide({ query: "sortie vm cargo" });
    expect(sortieRes.entries[0]?.id).toBe("sortie-vms");

    const themeRes = searchSettingsGuide({ query: "liquid glass theme" });
    expect(themeRes.entries[0]?.settingsSection).toBe("appearance");

    const pinRes = searchSettingsGuide({ query: "managerPinned sidebar" });
    expect(pinRes.entries[0]?.settingsSection).toBe("sidebar");
    expect(pinRes.entries[0]?.pingTarget).toBe("settings.manager_pinned");

    const termFontRes = searchSettingsGuide({ query: "terminal font size" });
    expect(termFontRes.entries[0]?.id).toBe("terminal-font-size");
    expect(termFontRes.entries[0]?.pingTarget).toBe("settings.terminal_font_size");

    const titlebarRes = searchSettingsGuide({ query: "window titlebar" });
    expect(titlebarRes.entries[0]?.id).toBe("window-titlebar");
    expect(titlebarRes.entries[0]?.pingTarget).toBe("settings.window_titlebar");
  });

  test("searches past chats by title/workspace/recency and opens top match", async () => {
    const bridge = new UiBridge();
    const now = Date.parse("2026-12-30T10:00:00.000Z");
    const fake = createFakePaseo({
      workspaces: [
        { id: "ws-1", name: "turbopaseo", projectDisplayName: "TurboPaseo", branch: "main" },
        { id: "ws-2", name: "infra", projectDisplayName: "Infra", branch: "deploy" },
      ],
      agents: [
        {
          id: "a-old",
          workspaceId: "ws-2",
          title: "Database vacuum notes",
          provider: "claude",
          status: "idle",
          cwd: "/repo/infra",
          lastActivityAt: "2026-12-10T10:00:00.000Z",
        },
        {
          id: "a-sortie",
          workspaceId: "ws-1",
          title: "Sortie cargo test runner debugging",
          provider: "codex",
          status: "idle",
          cwd: "/repo/tp",
          lastActivityAt: "2026-12-29T08:00:00.000Z",
        },
      ],
    });

    const found = await searchAgentsAction(
      fake.paseo,
      bridge,
      { query: "sortie cargo", daysAgo: 7, openTopMatch: true },
      () => now,
    );
    expect(found.totalScanned).toBe(2);
    expect(found.matches.length).toBe(1);
    expect(found.matches[0].agentId).toBe("a-sortie");
    expect(found.openedAgentId).toBe("a-sortie");
    const queued = bridge.pollActions();
    expect(queued.some((a) => a.kind === "select_agent" && a.payload.agentId === "a-sortie" && a.payload.ping === true)).toBe(true);
  });

  test("enables and disables plugins safely with guardrails for paseo-manager and required plugins", async () => {
    const bridge = new UiBridge();
    const fake = createFakePaseo();

    const enabledYolo = await setPluginEnabledAction(fake.paseo, bridge, {
      pluginId: "paseo-yolo",
      enabled: true,
      navigateAndPing: true,
    });
    expect(enabledYolo.ok).toBe(true);
    expect(enabledYolo.previousEnabled).toBe(false);
    const actions = bridge.pollActions();
    expect(actions.some((a) => a.kind === "set_plugin_enabled")).toBe(true);
    expect(
      actions.some(
        (a) =>
          a.kind === "open_settings" &&
          a.payload.section === "plugins" &&
          a.payload.target === "settings.plugin.paseo-yolo",
      ),
    ).toBe(true);

    // Self-disable requires confirmation.
    const selfBlocked = await setPluginEnabledAction(fake.paseo, bridge, {
      pluginId: "paseo-manager",
      enabled: false,
    });
    expect(selfBlocked.ok).toBe(false);
    expect(selfBlocked.requiresConfirmation).toBe(true);

    // Required plugin disable requires confirmation.
    const reqBlocked = await setPluginEnabledAction(fake.paseo, bridge, {
      pluginId: "core-auth",
      enabled: false,
    });
    expect(reqBlocked.ok).toBe(false);
    expect(reqBlocked.requiresConfirmation).toBe(true);

    const reqAllowed = await setPluginEnabledAction(fake.paseo, bridge, {
      pluginId: "core-auth",
      enabled: false,
      confirm: true,
    });
    expect(reqAllowed.ok).toBe(true);
  });

  test("validates Sortie sessions, profiles, and destructive action confirmations", async () => {
    const runner: CommandRunner = async (_cmd, args) => {
      if (args.includes("profiles")) {
        return { stdout: JSON.stringify({ items: [{ name: "shell" }, { name: "gpu" }] }), stderr: "" };
      }
      return {
        stdout: JSON.stringify({
          items: [
            {
              id: "20261230-095800",
              name: "bench-vm",
              machine: "running",
              backend: "grok",
              profile: "shell",
              repo: "maci0/turbopaseo",
              branch: "main",
              created: "2026-12-30T01:58:00Z",
            },
          ],
        }),
        stderr: "",
      };
    };

    const sessions = await listSortieSessions({ runner });
    expect(sessions.available).toBe(true);
    expect(sessions.sessions.length).toBe(1);

    const profiles = await listSortieProfiles({ runner });
    expect(profiles.profiles).toEqual(["shell", "gpu"]);

    const launched: Array<Record<string, unknown>> = [];
    const launchRes = await runSortieAction(
      {
        action: "launch",
        workspaceId: "ws-1",
        sessionId: "",
        profile: "shell",
        backend: "grok",
        confirm: false,
        confirmation: "",
      },
      {
        createTerminal: async (opts) => {
          launched.push(opts);
        },
      },
    );
    expect(launchRes.ok).toBe(true);
    expect(launched.length).toBe(1);

    // Release without confirmation is blocked.
    const blocked = await runSortieAction(
      {
        action: "release",
        workspaceId: "ws-1",
        sessionId: "20261230-095800",
        profile: "shell",
        backend: "grok",
        confirm: false,
        confirmation: "",
      },
      {
        createTerminal: async (opts) => {
          launched.push(opts);
        },
        knownSessions: sessions.sessions,
      },
    );
    expect(blocked.ok).toBe(false);
    expect(blocked.requiresConfirmation).toBe(true);
    expect(launched.length).toBe(1);

    // Release with explicit confirmation succeeds.
    const confirmed = await runSortieAction(
      {
        action: "release",
        workspaceId: "ws-1",
        sessionId: "20261230-095800",
        profile: "shell",
        backend: "grok",
        confirm: true,
        confirmation: "bench-vm",
      },
      {
        createTerminal: async (opts) => {
          launched.push(opts);
        },
        knownSessions: sessions.sessions,
      },
    );
    expect(confirmed.ok).toBe(true);
    expect(launched.length).toBe(2);
  });

  test("identifies Manager agent and builds tools and system prompt with memories", () => {
    const dir = makeTempDir();
    const store = new ManagerStore(dir);
    const bridge = new UiBridge();

    const req = {
      agentId: "agent-mgr-1",
      labels: { role: "paseo-manager" },
      metadata: {},
    } as unknown as PluginSessionOpenRequest;
    expect(isManagerAgent(req, null)).toBe(true);
    expect(isManagerAgent({ agentId: "other", labels: {}, metadata: {} }, "other")).toBe(true);
    expect(isManagerAgent({ agentId: "other", labels: {}, metadata: {} }, "agent-mgr-1")).toBe(false);

    const prompt = buildManagerSystemPrompt(["- (sortie) default_vm: Use grok shell"]);
    expect(prompt).toContain("Paseo Manager");
    expect(prompt).toContain("default_vm");

    const tools = buildManagerAgentTools({
      host: { id: "h1", label: "local" },
      store,
      bridge,
    });
    const names = tools.map((t) => t.name);
    expect(names).toContain("manager_context_snapshot");
    expect(names).toContain("manager_settings_guide");
    expect(names).toContain("manager_memory_remember");
    expect(names).toContain("manager_memory_recall");
    expect(names).toContain("manager_plugins_set_enabled");
    expect(names).toContain("manager_ui_action");
    expect(names).toContain("manager_sortie_action");
  });

  test("registers all RPCs, subscription, and agent.open.before hook via index.server.ts", async () => {
    const { default: contribute } = await import("../index.server");
    const dir = makeTempDir();
    const fake = createFakePaseo({
      workspaces: [{ id: "ws-1", name: "main", workspaceDirectory: "/repo", projectKind: "git" }],
    });

    const handlers = new Map<string, (input: unknown, ctx: unknown) => Promise<unknown> | unknown>();
    let openHook: ((payload: { request: PluginSessionOpenRequest }, ctx: unknown) => Promise<unknown>) | null = null;

    const mockServer = {
      dataDir: dir,
      host: { id: "host-e2e", label: "local" },
      paseo: fake.paseo,
      handle(contract: { name: string }, handler: (input: unknown, ctx: unknown) => unknown) {
        handlers.set(contract.name, handler);
      },
      addHook(name: string, handler: (payload: { request: PluginSessionOpenRequest }, ctx: unknown) => Promise<unknown>) {
        if (name === "agent.open.before") openHook = handler;
        return () => {
          if (name === "agent.open.before") openHook = null;
        };
      },
    };

    const cleanup = contribute(mockServer as never);
    expect(handlers.has("manager.status")).toBe(true);
    expect(handlers.has("manager.ensure_agent")).toBe(true);
    expect(handlers.has("manager.set_pinned")).toBe(true);
    expect(handlers.has("manager.set_name")).toBe(true);
    expect(handlers.has("manager.memory.remember")).toBe(true);
    expect(handlers.has("manager.memory.recall")).toBe(true);
    expect(handlers.has("manager.memory.list")).toBe(true);
    expect(handlers.has("manager.memory.forget")).toBe(true);
    expect(handlers.has("manager.ui_state.update")).toBe(true);
    expect(handlers.has("manager.ui.action")).toBe(true);
    expect(handlers.has("manager.ui.actions.poll")).toBe(true);
    expect(handlers.has("manager.ui.actions.watch")).toBe(true);
    expect(handlers.has("manager.context.snapshot")).toBe(true);
    expect(handlers.has("manager.settings.guide")).toBe(true);
    expect(handlers.has("manager.plugins.set_enabled")).toBe(true);
    expect(handlers.has("manager.sortie.sessions")).toBe(true);
    expect(handlers.has("manager.sortie.profiles")).toBe(true);
    expect(handlers.has("manager.sortie.action")).toBe(true);
    expect(openHook).not.toBeNull();

    const ensured = (await handlers.get("manager.ensure_agent")!({}, { paseo: fake.paseo })) as {
      agentId: string;
      created: boolean;
    };
    expect(ensured.created).toBe(true);

    await handlers.get("manager.memory.remember")!(
      { key: "favorite_theme", value: "Afterburner", category: "preference", tags: ["theme"] },
      { paseo: fake.paseo },
    );

    const openReq = {
      agentId: ensured.agentId,
      workspaceId: "ws-1",
      provider: "claude",
      cwd: "/repo",
      reason: "create",
      purpose: "interactive",
      title: "Manager",
      background: false,
      labels: { role: "paseo-manager" },
      metadata: {},
      capabilities: {
        tools: true,
        disabledTools: [],
        appendSystemPrompt: true,
        mcpServers: true,
      },
      appendSystemPrompt: [],
      tools: [],
      env: {},
      mcpServers: {},
    } as unknown as PluginSessionOpenRequest;

    const patched = (await openHook!({ request: openReq }, { paseo: fake.paseo })) as PluginSessionOpenRequest;
    expect(patched.tools.length).toBeGreaterThanOrEqual(11);
    expect(patched.tools.some((t) => t.name === "manager_set_name")).toBe(true);
    expect(patched.appendSystemPrompt?.join("\n")).toContain("favorite_theme");

    // Rename Manager via RPC: persists across reloads, queues UI action, updates system prompt,
    // and falls back cleanly to "Manager" when cleared.
    const renamed = (await handlers.get("manager.set_name")!(
      { name: "  Jarvis  " },
      { paseo: fake.paseo },
    )) as { name: string; status: { name: string } };
    expect(renamed.name).toBe("Jarvis");
    expect(renamed.status.name).toBe("Jarvis");

    const polledAfterRename = (await handlers.get("manager.ui.actions.poll")!(
      {},
      { paseo: fake.paseo },
    )) as { actions: Array<{ kind: string; payload: { name?: string } }> };
    expect(
      polledAfterRename.actions.some(
        (a) => a.kind === "set_manager_name" && a.payload.name === "Jarvis",
      ),
    ).toBe(true);

    const patchedJarvis = (await openHook!(
      { request: openReq },
      { paseo: fake.paseo },
    )) as PluginSessionOpenRequest;
    expect(patchedJarvis.appendSystemPrompt?.join("\n")).toContain("You are Jarvis");

    const reloadedStore = new ManagerStore(dir);
    expect((await reloadedStore.loadState()).name).toBe("Jarvis");

    const reset = (await handlers.get("manager.set_name")!(
      { name: "   " },
      { paseo: fake.paseo },
    )) as { name: string; status: { name: string } };
    expect(reset.name).toBe("Manager");
    expect(reset.status.name).toBe("Manager");

    // Non-manager agents are left untouched.
    const otherReq = { ...openReq, agentId: "other-agent", labels: {}, metadata: {} };
    const untouched = await openHook!({ request: otherReq }, { paseo: fake.paseo });
    expect(untouched).toBeUndefined();

    await cleanup();
    expect(openHook).toBeNull();
  });
});
