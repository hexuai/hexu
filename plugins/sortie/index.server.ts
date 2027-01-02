import type { PluginServerContext } from "@getpaseo/plugin/server";
import {
  launchProfiles,
  listSessions,
  machinesLoad,
  managerSummary,
  readSavedLog,
  sortieManager,
  startTerminal,
  workspaceChoices,
} from "./shared/contracts";
import { readLoad } from "./server/load";
import { openManager } from "./server/manager";
import {
  loadProfiles,
  loadSavedLog,
  loadSessions,
  scopeSessions,
  openSortieTerminal,
  stopCommands,
} from "./server/sortie";
import { buildSortieSummary, buildSortieUnavailableSummary } from "./server/summary";

function workspaceChoice(entry: {
  id: string;
  name: string;
  projectDisplayName: string | null;
  branch?: string | null;
  projectKind: string | null;
}) {
  return {
    id: entry.id,
    name: entry.name,
    project: entry.projectDisplayName ?? "",
    branch: entry.branch ?? "",
    git: entry.projectKind === "git",
  };
}

export default function contribute(server: PluginServerContext) {
  server.handle(listSessions, async (input, { paseo }) => {
    const { workspaceId } = input;
    if (!workspaceId) return loadSessions(input);
    const workspace = await paseo.workspaces.ref(workspaceId).refresh();
    if (!workspace) throw new Error("This workspace is unavailable.");
    const result = await loadSessions(input);
    return {
      ...result,
      workspace: workspaceChoice(workspace),
      snapshot: result.snapshot ? await scopeSessions(result.snapshot, workspace) : null,
    };
  });
  server.handle(readSavedLog, loadSavedLog);
  server.handle(machinesLoad, readLoad);
  server.handle(sortieManager, openManager);
  server.handle(launchProfiles, loadProfiles);
  server.handle(managerSummary, async () => {
    try {
      const result = await loadSessions({ job: 0 });
      return buildSortieSummary(result);
    } catch {
      return buildSortieUnavailableSummary();
    }
  });
  server.handle(workspaceChoices, async ({ query }, { paseo }) => {
    const result = await paseo.workspaces.list({
      filter: { query: query.trim().slice(0, 120) },
      page: { limit: 12 },
    });
    return {
      workspaces: result.entries.map(workspaceChoice),
      more: result.pageInfo.hasMore,
    };
  });
  server.handle(startTerminal, (input, { paseo }) =>
    openSortieTerminal(input, async (options) => {
      const workspace = paseo.workspaces.ref(input.workspaceId);
      if (
        input.action === "launch" &&
        (await workspace.refresh())?.projectKind !== "git"
      ) {
        throw new Error("Launch requires a Git workspace.");
      }
      return workspace.terminals.create(options);
    })
  );
  return stopCommands;
}
