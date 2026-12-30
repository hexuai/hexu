import type { PluginServerContext } from "@getpaseo/plugin/server";
import {
  agentManage,
  agentsBulkAction,
  agentsDetach,
  agentsSearch,
  contextSnapshot,
  ensureAgent,
  getStatus,
  inboxAction,
  inboxList,
  memoryForget,
  memoryList,
  memoryRecall,
  memoryRemember,
  pollUiActions,
  queueUiAction,
  scheduleAction,
  setName,
  setPinned,
  setPluginEnabled,
  settingsGuide,
  sortieAction,
  sortieProfiles,
  sortieSessions,
  spydrAction,
  spydrList,
  updateUiState,
  watchUiActions,
  workspaceAction,
} from "./shared/contracts";
import {
  buildManagerStatus,
  ensureManagerAgent,
  searchAgentsAction,
  setManagerNameAction,
  setPluginEnabledAction,
  UiBridge,
} from "./server/actions";
import {
  bulkAgentAction,
  detachSubagentsAction,
  manageAgentAction,
  scheduleActionHandler,
  workspaceActionHandler,
} from "./server/agent-ops";
import { inboxActionHandler, listInboxAction } from "./server/inbox";
import { listSpydrAction, spydrActionHandler } from "./server/spydr";
import {
  buildManagerAgentTools,
  buildManagerSystemPrompt,
  isManagerAgent,
} from "./server/agent-tools";
import { buildContextSnapshot } from "./server/context";
import { searchSettingsGuide } from "./server/settings-guide";
import {
  listSortieProfiles,
  listSortieSessions,
  runSortieAction,
} from "./server/sortie-bridge";
import { ManagerStore } from "./server/store";

export default function contribute(server: PluginServerContext) {
  const store = new ManagerStore(server.dataDir);
  const bridge = new UiBridge();
  const stopping = new AbortController();

  server.handle(getStatus, async () => {
    return buildManagerStatus(store, bridge);
  });

  server.handle(ensureAgent, async (input, { paseo }) => {
    return ensureManagerAgent(paseo, store, bridge, input);
  });

  server.handle(setPinned, async ({ pinned }) => {
    const updated = await store.updateState((draft) => {
      draft.pinned = pinned;
    });
    const status = await buildManagerStatus(store, bridge);
    await bridge.notifyStatus(status);
    return {
      pinned: updated.pinned,
      agentId: updated.agentId,
    };
  });

  server.handle(setName, async ({ name }, { paseo }) => {
    return setManagerNameAction(paseo, store, bridge, name);
  });

  server.handle(memoryRemember, async (input) => {
    const saved = await store.remember(input);
    const status = await buildManagerStatus(store, bridge);
    await bridge.notifyStatus(status);
    return saved;
  });

  server.handle(memoryRecall, async (input) => {
    return store.recall(input);
  });

  server.handle(memoryList, async (input) => {
    return store.listMemories(input);
  });

  server.handle(memoryForget, async ({ key }) => {
    const res = await store.forget(key);
    if (res.removed) {
      const status = await buildManagerStatus(store, bridge);
      await bridge.notifyStatus(status);
    }
    return res;
  });

  server.handle(updateUiState, async (input) => {
    return bridge.updateUiState(input);
  });

  server.handle(queueUiAction, async (input) => {
    return bridge.enqueueAction(input.kind, input.payload);
  });

  server.handle(pollUiActions, async (input) => {
    const actions = bridge.pollActions(input);
    const status = await buildManagerStatus(store, bridge);
    return { actions, status };
  });

  server.handle(watchUiActions, async (_input, { push, signal }) => {
    const unsubscribe = bridge.subscribe({ push, signal });
    const initialStatus = await buildManagerStatus(store, bridge);
    if (!signal.aborted) {
      await push({ type: "status", status: initialStatus });
    }
    return () => {
      unsubscribe();
    };
  });

  server.handle(contextSnapshot, async (input, { paseo }) => {
    return buildContextSnapshot(
      {
        paseo,
        host: server.host,
        store,
        bridge,
      },
      {
        ...input,
        signal: stopping.signal,
      },
    );
  });

  server.handle(settingsGuide, async (input) => {
    return searchSettingsGuide(input);
  });

  server.handle(setPluginEnabled, async (input, { paseo }) => {
    return setPluginEnabledAction(paseo, bridge, input);
  });

  server.handle(agentsSearch, async (input, { paseo }) => {
    return searchAgentsAction(paseo, bridge, input);
  });

  server.handle(agentsDetach, async (input, { paseo }) => {
    return detachSubagentsAction(paseo, store, bridge, input);
  });

  server.handle(agentsBulkAction, async (input, { paseo }) => {
    return bulkAgentAction(paseo, store, bridge, input);
  });

  server.handle(workspaceAction, async (input, { paseo }) => {
    return workspaceActionHandler(paseo, store, bridge, input);
  });

  server.handle(agentManage, async (input, { paseo }) => {
    return manageAgentAction(paseo, store, bridge, input);
  });

  server.handle(scheduleAction, async (input, { paseo }) => {
    return scheduleActionHandler(paseo, bridge, input);
  });

  server.handle(inboxList, async (input, { paseo }) => {
    return listInboxAction(paseo, store, input);
  });

  server.handle(inboxAction, async (input, { paseo }) => {
    return inboxActionHandler(paseo, store, bridge, input);
  });

  server.handle(spydrList, async (input, { paseo }) => {
    return listSpydrAction(paseo, bridge, input);
  });

  server.handle(spydrAction, async (input, { paseo }) => {
    return spydrActionHandler(paseo, bridge, input);
  });

  server.handle(sortieSessions, async (input, { paseo }) => {
    let workspace:
      | { workspaceDirectory: string; projectKind: string | null; branch?: string | null }
      | null = null;
    if (input.workspaceId) {
      const ws = await paseo.workspaces.ref(input.workspaceId).refresh();
      if (!ws) {
        return {
          available: true,
          sessions: [],
          warning: "",
          error: `Workspace "${input.workspaceId}" is unavailable.`,
          updatedAt: new Date().toISOString(),
        };
      }
      workspace = ws;
    }
    return listSortieSessions({
      signal: stopping.signal,
      workspace,
    });
  });

  server.handle(sortieProfiles, async () => {
    return listSortieProfiles({ signal: stopping.signal });
  });

  server.handle(sortieAction, async (input, { paseo }) => {
    const wsRef = paseo.workspaces.ref(input.workspaceId);
    const ws = await wsRef.refresh();
    if (!ws) {
      return {
        ok: false,
        title: "",
        command: "",
        requiresConfirmation: false,
        message: `Workspace "${input.workspaceId}" is unavailable.`,
      };
    }
    const known =
      input.action === "launch"
        ? []
        : (await listSortieSessions({ signal: stopping.signal })).sessions;
    return runSortieAction(input, {
      createTerminal: (opts) => wsRef.terminals.create(opts),
      knownSessions: known,
    });
  });

  const removeOpenHook = server.addHook("agent.open.before", async ({ request }) => {
    if (request.purpose !== "interactive") return;
    const state = await store.loadState();
    if (!isManagerAgent(request, state.agentId)) return;

    const memoryLines = await store.buildMemorySummary(12);
    const prompt = buildManagerSystemPrompt(memoryLines, state.name);
    const existingPrompts = Array.isArray(request.appendSystemPrompt)
      ? [...request.appendSystemPrompt]
      : [];
    if (request.capabilities.appendSystemPrompt) {
      existingPrompts.push(prompt);
    }

    let nextTools = request.tools;
    if (request.capabilities.tools) {
      const managerTools = buildManagerAgentTools({
        host: server.host,
        store,
        bridge,
      });
      const existingNames = new Set(request.tools.map((t) => t.name));
      nextTools = [
        ...request.tools,
        ...managerTools.filter((tool) => !existingNames.has(tool.name)),
      ];
    }

    return {
      ...request,
      appendSystemPrompt: existingPrompts,
      tools: nextTools,
    };
  });

  return () => {
    stopping.abort();
    removeOpenHook();
    bridge.clear();
  };
}
