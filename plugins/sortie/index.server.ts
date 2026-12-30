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
    const result = await loadSessions({ job: 0 });
    if (result.error) {
      return {
        version: 1 as const,
        id: "sortie" as const,
        description: "Sortie VM session counts by machine, backend, and profile.",
        status: "unavailable" as const,
        dataAt: result.snapshot?.updatedAt ?? null,
        reason: result.error.summary.slice(0, 200),
      };
    }
    if (!result.snapshot) {
      return {
        version: 1 as const,
        id: "sortie" as const,
        description: "Sortie VM session counts by machine, backend, and profile.",
        status: "unavailable" as const,
        dataAt: null,
        reason: result.pending ? "Sortie session refresh is still running." : "No Sortie snapshot available.",
      };
    }
    const tally = (values: string[]) => {
      const counts: Record<string, number> = {};
      for (const raw of values) {
        const key = raw || "unknown";
        counts[key] = (counts[key] ?? 0) + 1;
      }
      return counts;
    };
    const sessions = result.snapshot.sessions;
    return {
      version: 1 as const,
      id: "sortie" as const,
      description: "Sortie VM session counts by machine, backend, and profile.",
      status: "ok" as const,
      dataAt: result.snapshot.updatedAt,
      summary: {
        available: true,
        sessionCount: sessions.length,
        pending: result.pending,
        machines: tally(sessions.map((s) => s.machine)),
        backends: tally(sessions.map((s) => s.backend)),
        profiles: tally(sessions.map((s) => s.profile)),
        warningCount: result.snapshot.warning ? result.snapshot.warning.split("\n").filter(Boolean).length : 0,
        sessions: sessions.slice(0, 10).map((s) => ({
          id: s.id,
          name: s.name,
          machine: s.machine,
          backend: s.backend,
          profile: s.profile,
          branch: s.branch,
          created: s.created,
        })),
      },
      ...(result.snapshot.warning ? { warnings: [result.snapshot.warning] } : {}),
    };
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
