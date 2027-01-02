import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { UiBridge } from "../../manager/server/actions";
import type { PaseoApi as ManagerPaseoApi } from "../../manager/server/context";
import { runPluginSummariesAction } from "../../manager/server/plugin-summaries";
import { listSpydrAction } from "../../manager/server/spydr";
import { spydrList as managerSpydrListRpc } from "../../manager/shared/contracts";
import contribute, { type HiveContributeOptions } from "../index.server";
import {
  HIVE_PLUGIN_ID,
  LEGACY_SPYDR_ID,
  MANAGER_SPYDR_LIST_RPC_NAME,
  hiveRunsGet,
  hiveRunsList,
  managerSummary,
  spydrRunsGet,
  spydrRunsList,
  type ManagerSpydrListOutput,
  type SpydrRunSummary,
} from "../shared/contracts";

type RegisteredHandler = (input: unknown, ctx: { paseo: unknown }) => unknown | Promise<unknown>;

function setupHivePlugin(options: HiveContributeOptions = {}, hostId = "host-local") {
  const handlers = new Map<string, RegisteredHandler>();
  const serverPaseoTrap = new Proxy(
    {},
    {
      get(_target, prop) {
        throw new Error(`server.paseo.${String(prop)} must never be called inside RPC handlers`);
      },
    },
  );
  const dispose = contribute(
    {
      host: { id: hostId, label: "Local Host" },
      dataDir: "/tmp/hive-test-unused",
      paseo: serverPaseoTrap,
      handle(contract: { name: string }, handler: RegisteredHandler) {
        handlers.set(contract.name, handler);
      },
    } as unknown as PluginServerContext,
    options,
  );
  return {
    handlers,
    hiveList: handlers.get(hiveRunsList.name)!,
    hiveGet: handlers.get(hiveRunsGet.name)!,
    spydrList: handlers.get(spydrRunsList.name)!,
    spydrGet: handlers.get(spydrRunsGet.name)!,
    summary: handlers.get(managerSummary.name)!,
    dispose,
  };
}

function sampleRun(overrides: Partial<SpydrRunSummary> = {}): SpydrRunSummary {
  return {
    id: 1,
    title: "Refactor auth pipeline",
    description: "Split token verification and refresh paths.",
    workspaceId: "ws-alpha",
    workspaceName: null,
    cwd: "/repo/alpha",
    status: "working",
    paused: false,
    taskCount: 2,
    counts: { needsYou: 0, atWork: 1, failed: 0, waiting: 0, done: 1 },
    error: null,
    failedChat: null,
    hasResult: false,
    resultPreview: null,
    began: 1700000000,
    ended: null,
    activeCallCount: 1,
    queuedCallCount: 0,
    tasks: [
      {
        id: 1,
        parentId: null,
        title: "Refactor auth pipeline",
        status: "closed",
        paused: false,
        childIds: [2],
        error: null,
        failedChat: null,
        hasResult: true,
        resultPreview: "Done",
        rejects: 0,
        began: 1700000000,
        ended: 1700000050,
        activeCalls: [],
      },
      {
        id: 2,
        parentId: 1,
        title: "Refresh rotation",
        status: "working",
        paused: false,
        childIds: [],
        error: null,
        failedChat: null,
        hasResult: false,
        resultPreview: null,
        rejects: 0,
        began: 1700000020,
        ended: null,
        activeCalls: [
          {
            taskId: 2,
            role: "worker",
            seat: 0,
            agentId: "agent-spydr-worker-2",
            progress: "Working",
            queued: false,
            asksUser: false,
            since: 1700000020,
          },
        ],
      },
    ],
    ...overrides,
  };
}

function sampleManagerResponse(
  overrides: Partial<ManagerSpydrListOutput> = {},
): ManagerSpydrListOutput {
  return {
    ok: true,
    uiConnected: true,
    enabled: true,
    elsewhere: false,
    screen: "run",
    activeRunId: 1,
    selectedTaskId: 2,
    workspace: null,
    ambiguousWorkspaces: [],
    summary: {
      totalRuns: 1,
      activeRuns: 1,
      awaitingApprovalCount: 0,
      pausedRuns: 0,
      failedRuns: 0,
      closedRuns: 0,
      activeCallCount: 1,
      queuedCallCount: 0,
      totalTasks: 2,
    },
    settings: null,
    draft: {
      title: "",
      description: "",
      workspaceId: "ws-alpha",
      depth: null,
      forceSplit: false,
    },
    runs: [sampleRun()],
    fallbackAgents: [],
    message: "Found 1 Hive run.",
    updatedAt: "2027-01-02T11:00:00.000Z",
    ...overrides,
  };
}

function createCallerPaseo(options: {
  workspaces?: Array<Record<string, unknown>>;
  workspacePages?: Array<{ entries: Array<Record<string, unknown>>; nextCursor?: string | null }>;
  workspacesThrow?: Error;
  agents?: Array<Record<string, unknown>>;
  agentsHasMore?: boolean;
  invokePluginRpc?: (pluginId: string, method: string, input: unknown) => Promise<unknown>;
} = {}) {
  const defaultWorkspaces = options.workspaces ?? [
    {
      id: "ws-alpha",
      name: "alpha",
      projectDisplayName: "Alpha",
      branch: "main",
      workspaceDirectory: "/repo/alpha",
    },
  ];
  const defaultAgents = options.agents ?? [
    {
      id: "agent-spydr-worker-2",
      title: "hive worker 2",
      workspaceId: "ws-alpha",
      status: "running",
      provider: "codex",
    },
  ];

  const api: Record<string, unknown> = {
    workspaces: {
      list: async (opts?: { page?: { cursor?: string } }) => {
        if (options.workspacesThrow) throw options.workspacesThrow;
        if (options.workspacePages) {
          const cursor = opts?.page?.cursor;
          const idx = cursor ? Number(cursor) : 0;
          const page = options.workspacePages[idx] ?? { entries: [], nextCursor: null };
          return {
            entries: page.entries,
            pageInfo: {
              hasMore: Boolean(page.nextCursor),
              nextCursor: page.nextCursor ?? null,
            },
          };
        }
        return {
          entries: defaultWorkspaces,
          pageInfo: { hasMore: false, nextCursor: null },
        };
      },
    },
    agents: {
      list: async () => ({
        entries: defaultAgents,
        pageInfo: { hasMore: options.agentsHasMore === true, nextCursor: null },
      }),
    },
  };

  if (options.invokePluginRpc) {
    api.invokePluginRpc = options.invokePluginRpc;
  }
  return api;
}

describe("hive read-only daemon plugin manifest and contracts", () => {
  test("declares read-only manifest, matching managerSummary, legacy spydr aliases, and zero mutations", () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as {
      id: string;
      managerSummary?: { id: string; description: string };
      managerActions?: Record<
        string,
        { effect?: string; hidden?: boolean; rpc?: boolean; input?: { additionalProperties?: boolean } }
      >;
    };

    expect(manifest.id).toBe(HIVE_PLUGIN_ID);
    expect(manifest).not.toHaveProperty("permissions");
    expect(manifest.managerSummary?.id).toBe(HIVE_PLUGIN_ID);
    expect(manifest.managerActions?.["hive.runs.list"]?.effect).toBe("read");
    expect(manifest.managerActions?.["hive.runs.list"]?.rpc).toBe(true);
    expect(manifest.managerActions?.["hive.runs.list"]?.input?.additionalProperties).toBe(false);
    expect(manifest.managerActions?.["hive.runs.get"]?.effect).toBe("read");
    expect(manifest.managerActions?.["hive.runs.get"]?.rpc).toBe(true);
    expect(manifest.managerActions?.["hive.runs.get"]?.input?.additionalProperties).toBe(false);
    expect(manifest.managerActions?.["spydr.runs.list"]?.hidden).toBe(true);
    expect(manifest.managerActions?.["spydr.runs.get"]?.hidden).toBe(true);

    for (const action of Object.values(manifest.managerActions ?? {})) {
      expect(action.effect).not.toBe("change");
    }

    expect(hiveRunsList.permissions).toEqual(["daemon.manage"]);
    expect(hiveRunsGet.permissions).toEqual(["daemon.manage"]);
    expect(spydrRunsList.permissions).toEqual(["daemon.manage"]);
    expect(spydrRunsGet.permissions).toEqual(["daemon.manage"]);
    expect(managerSummary.permissions).toEqual(["daemon.manage"]);

    const { handlers, dispose } = setupHivePlugin();
    try {
      expect([...handlers.keys()].sort()).toEqual([
        "hive.runs.get",
        "hive.runs.list",
        "manager.summary",
        "spydr.runs.get",
        "spydr.runs.list",
      ]);
    } finally {
      dispose();
    }
  });
});

describe("unavailable handling", () => {
  test("fails closed when invokePluginRpc is absent (stock Paseo) and never fabricates ok summary", async () => {
    const now = () => new Date("2027-01-02T11:00:10.000Z");
    const { hiveList, hiveGet, summary, dispose } = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        agents: [
          {
            id: "agent-hive-1",
            title: "hive worker 1",
            workspaceId: "ws-alpha",
            status: "running",
            provider: "codex",
          },
          {
            id: "agent-spydr-legacy-2",
            title: "spydr reviewer 2",
            workspaceId: "ws-alpha",
            status: "running",
            provider: "claude",
          },
          {
            id: "agent-other-ws",
            title: "hive worker other",
            workspaceId: "ws-secret",
            status: "running",
            provider: "codex",
          },
        ],
      });

      const listed = hiveRunsList.output.parse(await hiveList({}, { paseo }));
      expect(listed.ok).toBe(false);
      expect(listed.readOnly).toBe(true);
      expect(listed.schedulerAuthority).toBe(false);
      expect(listed.availability).toBe("unavailable");
      expect(listed.freshness).toBe("unavailable");
      expect(listed.source).toBe("unavailable");
      expect(listed.runs).toEqual([]);
      expect(listed.fallbackAgents.map((a) => a.agentId).sort()).toEqual([
        "agent-hive-1",
        "agent-spydr-legacy-2",
      ]);
      expect(listed.scope.omittedOutOfScopeFallbackAgentCount).toBe(1);

      const fetched = hiveRunsGet.output.parse(await hiveGet({ runId: 1 }, { paseo }));
      expect(fetched.ok).toBe(false);
      expect(fetched.run).toBeNull();
      expect(fetched.availability).toBe("unavailable");

      const sum = managerSummary.output.parse(await summary({}, { paseo }));
      expect(sum.status).toBe("unavailable");
      expect(sum.dataAt).toBeNull();
      expect(sum.summary).toBeUndefined();
      expect(sum.reason).toContain("invokePluginRpc");
    } finally {
      dispose();
    }
  });

  test("falls back from canonical manager to legacy paseo-manager plugin ID", async () => {
    const calls: Array<{ pluginId: string; method: string }> = [];
    const now = () => new Date("2027-01-02T11:00:10.000Z");
    const { hiveList, dispose } = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        invokePluginRpc: async (pluginId, method) => {
          calls.push({ pluginId, method });
          if (pluginId === "manager") {
            throw new Error("Plugin manager is not installed.");
          }
          return sampleManagerResponse();
        },
      });

      const res = hiveRunsList.output.parse(await hiveList({}, { paseo }));
      expect(res.ok).toBe(true);
      expect(res.availability).toBe("available");
      expect(res.freshness).toBe("fresh");
      expect(res.compatibility).toEqual({
        legacyId: LEGACY_SPYDR_ID,
        legacyView: LEGACY_SPYDR_ID,
        managerRpc: MANAGER_SPYDR_LIST_RPC_NAME,
        managerPluginId: "paseo-manager",
      });
      expect(calls).toEqual([
        { pluginId: "manager", method: "manager.hive.list" },
        { pluginId: "paseo-manager", method: "manager.hive.list" },
      ]);
    } finally {
      dispose();
    }
  });

  test("fails closed on Manager timeout, malformed payload, uiConnected: false, disabled, and missing workspaces API", async () => {
    const now = () => new Date("2027-01-02T11:00:10.000Z");

    // 1. Timeout
    const timed = setupHivePlugin({ now, timeoutMs: 200, managerPluginIds: ["manager"] });
    try {
      const slowPaseo = createCallerPaseo({
        invokePluginRpc: () => new Promise(() => {}),
      });
      const res = hiveRunsList.output.parse(await timed.hiveList({}, { paseo: slowPaseo }));
      expect(res.ok).toBe(false);
      expect(res.availability).toBe("unavailable");
      expect(res.reason).toContain("timed out");
    } finally {
      timed.dispose();
    }

    // 2. Malformed payload
    const malformed = setupHivePlugin({ now, managerPluginIds: ["manager"] });
    try {
      const badPaseo = createCallerPaseo({
        invokePluginRpc: async () => ({ garbage: true }),
      });
      const res = hiveRunsList.output.parse(await malformed.hiveList({}, { paseo: badPaseo }));
      expect(res.ok).toBe(false);
      expect(res.availability).toBe("unavailable");
      expect(res.reason).toContain("malformed");
    } finally {
      malformed.dispose();
    }

    // 3. uiConnected: false
    const disconnected = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        invokePluginRpc: async () =>
          sampleManagerResponse({
            uiConnected: false,
            runs: [],
            fallbackAgents: [
              {
                agentId: "agent-hive-fallback",
                title: "hive worker fallback",
                workspaceId: "ws-alpha",
                workspaceName: "Alpha",
                parentAgentId: null,
                status: "running",
                provider: "codex",
              },
            ],
          }),
      });
      const res = hiveRunsList.output.parse(await disconnected.hiveList({}, { paseo }));
      expect(res.ok).toBe(true);
      expect(res.uiConnected).toBe(false);
      expect(res.availability).toBe("unavailable");
      expect(res.freshness).toBe("unavailable");
      expect(res.runs).toEqual([]);
      expect(res.fallbackAgents.map((a) => a.agentId)).toContain("agent-hive-fallback");

      const sum = managerSummary.output.parse(await disconnected.summary({}, { paseo }));
      expect(sum.status).toBe("unavailable");
      expect(sum.dataAt).toBeNull();
    } finally {
      disconnected.dispose();
    }

    // 4. Disabled in settings
    const disabled = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        invokePluginRpc: async () => sampleManagerResponse({ enabled: false }),
      });
      const res = hiveRunsList.output.parse(await disabled.hiveList({}, { paseo }));
      expect(res.availability).toBe("disabled");
      const sum = managerSummary.output.parse(await disabled.summary({}, { paseo }));
      expect(sum.status).toBe("unavailable");
      expect(sum.reason).toContain("disabled");
    } finally {
      disabled.dispose();
    }

    // 5. Workspaces list fails -> fails closed (never returns unscoped runs)
    const noWs = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        workspacesThrow: new Error("permission denied token=CANARY_WS_SECRET"),
        invokePluginRpc: async () => sampleManagerResponse(),
      });
      const res = hiveRunsList.output.parse(await noWs.hiveList({}, { paseo }));
      expect(res.ok).toBe(false);
      expect(res.availability).toBe("unavailable");
      expect(res.runs).toEqual([]);
      expect(res.reason).not.toContain("CANARY_WS_SECRET");
    } finally {
      noWs.dispose();
    }
  });
});

describe("stale detection", () => {
  test("marks snapshot stale when updatedAt exceeds staleAfterMs and enforces allowStale: false", async () => {
    const now = () => new Date("2027-01-02T11:05:00.000Z"); // 5 minutes after updatedAt
    const { hiveList, hiveGet, summary, dispose } = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        invokePluginRpc: async () =>
          sampleManagerResponse({ updatedAt: "2027-01-02T11:00:00.000Z" }),
      });

      const res = hiveRunsList.output.parse(
        await hiveList({ staleAfterMs: 60_000 }, { paseo }),
      );
      expect(res.ok).toBe(true);
      expect(res.availability).toBe("stale");
      expect(res.freshness).toBe("stale");
      expect(res.stale).toBe(true);
      expect(res.staleAgeMs).toBe(300_000);
      expect(res.snapshotAt).toBe("2027-01-02T11:00:00.000Z");
      expect(res.runs[0]?.stale).toBe(true);
      expect(res.staleReasons.length).toBeGreaterThan(0);

      // Strict allowStale: false refuses stale projection fail-closed.
      const strict = hiveRunsList.output.parse(
        await hiveList({ staleAfterMs: 60_000, allowStale: false }, { paseo }),
      );
      expect(strict.ok).toBe(false);
      expect(strict.stale).toBe(true);
      expect(strict.runs).toEqual([]);

      const strictGet = hiveRunsGet.output.parse(
        await hiveGet({ runId: 1, staleAfterMs: 60_000, allowStale: false }, { paseo }),
      );
      expect(strictGet.ok).toBe(false);
      expect(strictGet.run).toBeNull();

      // manager.summary keeps status: "ok" with stale diagnostics and warning.
      const sum = managerSummary.output.parse(await summary({}, { paseo }));
      expect(sum.status).toBe("ok");
      expect(sum.dataAt).toBe("2027-01-02T11:00:00.000Z");
      expect(sum.summary?.stale).toBe(true);
      expect(sum.summary?.freshness).toBe("stale");
      expect(sum.warnings?.length).toBeGreaterThan(0);
    } finally {
      dispose();
    }
  });

  test("detects stale runs via live agent cross-check and inconsistent state, without false positives on queued or truncated lists", async () => {
    const now = () => new Date("2027-01-02T11:00:05.000Z"); // fresh timestamp
    const { hiveList, dispose } = setupHivePlugin({ now });
    try {
      // Active call points to an archived agent in a complete agent list -> stale!
      const archivedPaseo = createCallerPaseo({
        agents: [
          {
            id: "agent-spydr-worker-2",
            title: "hive worker 2",
            workspaceId: "ws-alpha",
            status: "closed",
            archivedAt: "2027-01-02T11:00:01.000Z",
            provider: "codex",
          },
        ],
        invokePluginRpc: async () => sampleManagerResponse(),
      });
      const staleRes = hiveRunsList.output.parse(await hiveList({}, { paseo: archivedPaseo }));
      expect(staleRes.freshness).toBe("stale");
      expect(staleRes.stale).toBe(true);
      expect(staleRes.runs[0]?.stale).toBe(true);
      expect(staleRes.runs[0]?.staleAgentIds).toEqual(["agent-spydr-worker-2"]);

      // Truncated agent list (hasMore: true) must NOT falsely flag missing agent as stale.
      const truncatedPaseo = createCallerPaseo({
        agents: [],
        agentsHasMore: true,
        invokePluginRpc: async () => sampleManagerResponse(),
      });
      const freshRes = hiveRunsList.output.parse(await hiveList({}, { paseo: truncatedPaseo }));
      expect(freshRes.freshness).toBe("fresh");
      expect(freshRes.stale).toBe(false);

      // Inconsistent run: closed run still reporting active calls -> stale!
      const inconsistentPaseo = createCallerPaseo({
        invokePluginRpc: async () =>
          sampleManagerResponse({
            runs: [sampleRun({ status: "closed", ended: 1700000100 })],
          }),
      });
      const inconsistentRes = hiveRunsList.output.parse(
        await hiveList({}, { paseo: inconsistentPaseo }),
      );
      expect(inconsistentRes.stale).toBe(true);
      expect(inconsistentRes.runs[0]?.stale).toBe(true);

      // Inconsistent run: non-terminal status with ended timestamp -> stale!
      const endedActivePaseo = createCallerPaseo({
        invokePluginRpc: async () =>
          sampleManagerResponse({
            runs: [sampleRun({ status: "working", ended: 1700000100, tasks: [] })],
          }),
      });
      const endedActiveRes = hiveRunsList.output.parse(
        await hiveList({}, { paseo: endedActivePaseo }),
      );
      expect(endedActiveRes.stale).toBe(true);

      // Explicit upstream stale flag marks projection stale even with fresh timestamp.
      const flaggedPaseo = createCallerPaseo({
        invokePluginRpc: async () => sampleManagerResponse({ stale: true }),
      });
      const flaggedRes = hiveRunsList.output.parse(await hiveList({}, { paseo: flaggedPaseo }));
      expect(flaggedRes.freshness).toBe("stale");
      expect(flaggedRes.stale).toBe(true);
    } finally {
      dispose();
    }
  });
});

describe("query, status filters, includeTasks, and unload cancellation", () => {
  test("supports status/query/limit/includeTasks filters, activeRunId fallback in get, and fails closed after dispose", async () => {
    const now = () => new Date("2027-01-02T11:00:05.000Z");
    const { hiveList, hiveGet, dispose } = setupHivePlugin({ now });
    const paseo = createCallerPaseo({
      invokePluginRpc: async () =>
        sampleManagerResponse({
          activeRunId: 1,
          runs: [
            sampleRun({ id: 1, title: "Auth pipeline", status: "working" }),
            sampleRun({
              id: 2,
              title: "Auth review",
              status: "awaiting_approval",
              tasks: [],
            }),
            sampleRun({
              id: 3,
              title: "Docs cleanup",
              status: "closed",
              ended: 1700000200,
              activeCallCount: 0,
              tasks: [],
            }),
          ],
        }),
    });

    const awaiting = hiveRunsList.output.parse(
      await hiveList({ status: "awaiting_approval", includeTasks: false }, { paseo }),
    );
    expect(awaiting.runs.map((r) => r.id)).toEqual([2]);
    expect(awaiting.summary.totalRuns).toBe(3);

    const noTasks = hiveRunsList.output.parse(
      await hiveList({ includeTasks: false, limit: 1 }, { paseo }),
    );
    expect(noTasks.runs).toHaveLength(1);
    expect(noTasks.runs[0]?.tasks).toEqual([]);

    // Default hive.runs.get resolves in-scope activeRunId
    const active = hiveRunsGet.output.parse(await hiveGet({}, { paseo }));
    expect(active.ok).toBe(true);
    expect(active.run?.id).toBe(1);

    // Ambiguous query fails closed with ambiguousRuns
    const ambiguous = hiveRunsGet.output.parse(await hiveGet({ query: "Auth" }, { paseo }));
    expect(ambiguous.ok).toBe(false);
    expect(ambiguous.run).toBeNull();
    expect(ambiguous.ambiguousRuns.map((r) => r.id)).toEqual([1, 2]);

    // After plugin unload (dispose), calls cancel cleanly without invoking upstream
    dispose();
    const afterDispose = hiveRunsList.output.parse(await hiveList({}, { paseo }));
    expect(afterDispose.ok).toBe(false);
    expect(afterDispose.availability).toBe("unavailable");
  });
});

describe("workspace and host scoping", () => {
  test("enforces caller workspace allowlist, scrubs out-of-scope activeRunId/selectedTaskId/draft/fallbackAgents, and recomputes summary", async () => {
    const now = () => new Date("2027-01-02T11:00:05.000Z");
    const { hiveList, hiveGet, dispose } = setupHivePlugin({ now }, "host-east");
    try {
      const alphaRun = sampleRun({ id: 1, workspaceId: "ws-alpha", title: "Alpha run" });
      const betaRun = sampleRun({
        id: 2,
        workspaceId: "ws-beta",
        title: "Secret Beta run",
        status: "awaiting_approval",
        tasks: [
          {
            id: 20,
            parentId: null,
            title: "Beta task",
            status: "awaiting_approval",
            paused: false,
            childIds: [],
            error: null,
            failedChat: null,
            hasResult: true,
            resultPreview: "Secret",
            rejects: 0,
            began: 1700000000,
            ended: null,
            activeCalls: [],
          },
        ],
      });
      const unscopedRun = sampleRun({ id: 3, workspaceId: null, title: "Unscoped run" });

      const paseo = createCallerPaseo({
        workspaces: [
          {
            id: "ws-alpha",
            name: "alpha",
            projectDisplayName: "Alpha",
            branch: "main",
            workspaceDirectory: "/repo/alpha",
          },
        ],
        invokePluginRpc: async () =>
          sampleManagerResponse({
            activeRunId: 2, // belongs to ws-beta!
            selectedTaskId: 20, // belongs to ws-beta!
            draft: {
              title: "Beta draft",
              description: "Private",
              workspaceId: "ws-beta",
              depth: null,
              forceSplit: false,
            },
            summary: {
              totalRuns: 3,
              activeRuns: 2,
              awaitingApprovalCount: 1,
              pausedRuns: 0,
              failedRuns: 0,
              closedRuns: 0,
              activeCallCount: 2,
              queuedCallCount: 0,
              totalTasks: 5,
            },
            runs: [alphaRun, betaRun, unscopedRun],
            fallbackAgents: [
              {
                agentId: "agent-beta-fb",
                title: "hive beta",
                workspaceId: "ws-beta",
                workspaceName: "Beta",
                parentAgentId: null,
                status: "running",
                provider: "codex",
              },
            ],
          }),
      });

      const res = hiveRunsList.output.parse(await hiveList({}, { paseo }));
      expect(res.ok).toBe(true);
      expect(res.runs.map((r) => r.id)).toEqual([1]);
      expect(res.scope.hostId).toBe("host-east");
      expect(res.scope.omittedOutOfScopeRunCount).toBe(2);
      expect(res.scope.omittedOutOfScopeFallbackAgentCount).toBe(1);
      expect(res.activeRunId).toBeNull();
      expect(res.selectedTaskId).toBeNull();
      expect(res.draft).toBeNull();
      expect(res.fallbackAgents).toEqual([]);
      expect(res.summary.totalRuns).toBe(1);
      expect(res.summary.awaitingApprovalCount).toBe(0);

      // Direct run get on out-of-scope runId #2 must fail closed.
      const deniedGet = hiveRunsGet.output.parse(await hiveGet({ runId: 2 }, { paseo }));
      expect(deniedGet.ok).toBe(false);
      expect(deniedGet.run).toBeNull();

      // Requesting unauthorized workspaceId fails closed.
      const deniedWs = hiveRunsList.output.parse(
        await hiveList({ workspaceId: "ws-beta" }, { paseo }),
      );
      expect(deniedWs.ok).toBe(false);
      expect(deniedWs.runs).toEqual([]);

      // Mismatched hostId fails closed.
      const deniedHost = hiveRunsList.output.parse(
        await hiveList({ hostId: "host-west" }, { paseo }),
      );
      expect(deniedHost.ok).toBe(false);
      expect(deniedHost.runs).toEqual([]);
    } finally {
      dispose();
    }
  });

  test("handles ambiguous fuzzy workspace filter and paginated caller workspaces with overlapping pages", async () => {
    const now = () => new Date("2027-01-02T11:00:05.000Z");
    const { hiveList, dispose } = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        workspacePages: [
          {
            entries: [
              { id: "ws-app-1", name: "app-web", projectDisplayName: "App", branch: "main", workspaceDirectory: "/repo/app-web" },
            ],
            nextCursor: "1",
          },
          {
            entries: [
              // Duplicate ws-app-1 from cursor overlap
              { id: "ws-app-1", name: "app-web", projectDisplayName: "App", branch: "main", workspaceDirectory: "/repo/app-web" },
              { id: "ws-app-2", name: "app-api", projectDisplayName: "App", branch: "main", workspaceDirectory: "/repo/app-api" },
            ],
            nextCursor: null,
          },
        ],
        invokePluginRpc: async () =>
          sampleManagerResponse({
            runs: [
              sampleRun({ id: 1, workspaceId: "ws-app-1" }),
              sampleRun({ id: 2, workspaceId: "ws-app-2" }),
            ],
          }),
      });

      const all = hiveRunsList.output.parse(await hiveList({}, { paseo }));
      expect(all.ok).toBe(true);
      expect(all.scope.callerWorkspaceCount).toBe(2);
      expect(all.runs.map((r) => r.id)).toEqual([1, 2]);

      const ambiguous = hiveRunsList.output.parse(await hiveList({ workspace: "app" }, { paseo }));
      expect(ambiguous.ok).toBe(false);
      expect(ambiguous.ambiguousWorkspaces.map((w) => w.id).sort()).toEqual([
        "ws-app-1",
        "ws-app-2",
      ]);
      expect(ambiguous.runs).toEqual([]);
    } finally {
      dispose();
    }
  });
});

describe("deduplication and legacy spydr compatibility", () => {
  test("deduplicates duplicate runs, tasks, childIds, calls, and fallbackAgents without inflating counts", async () => {
    const now = () => new Date("2027-01-02T11:00:05.000Z");
    const { hiveList, spydrList, spydrGet, dispose } = setupHivePlugin({ now });
    try {
      const olderCopy = sampleRun({
        id: 1,
        began: 1700000000,
        ended: null,
        taskCount: 1,
        tasks: [
          {
            id: 1,
            parentId: null,
            title: "Older copy",
            status: "working",
            paused: false,
            childIds: [],
            error: null,
            failedChat: null,
            hasResult: false,
            resultPreview: null,
            rejects: 0,
            began: 1700000000,
            ended: null,
            activeCalls: [],
          },
        ],
      });

      const richerCopy = sampleRun({
        id: 1,
        began: 1700000050,
        ended: null,
        taskCount: 99, // inflated upstream count
        activeCallCount: 99,
        queuedCallCount: 99,
        tasks: [
          {
            id: 1,
            parentId: null,
            title: "Root task",
            status: "closed",
            paused: false,
            childIds: [2, 2, 2],
            error: null,
            failedChat: null,
            hasResult: true,
            resultPreview: "Done",
            rejects: 0,
            began: 1700000050,
            ended: 1700000060,
            activeCalls: [],
          },
          // Duplicate task ID #2 (queued vs active call + duplicate call agentId)
          {
            id: 2,
            parentId: 1,
            title: "Worker task old",
            status: "working",
            paused: false,
            childIds: [],
            error: null,
            failedChat: null,
            hasResult: false,
            resultPreview: null,
            rejects: 0,
            began: 1700000055,
            ended: null,
            activeCalls: [],
          },
          {
            id: 2,
            parentId: 1,
            title: "Worker task latest",
            status: "working",
            paused: false,
            childIds: [],
            error: null,
            failedChat: null,
            hasResult: false,
            resultPreview: null,
            rejects: 0,
            began: 1700000060,
            ended: null,
            activeCalls: [
              {
                taskId: 2,
                role: "worker",
                seat: 0,
                agentId: "agent-spydr-worker-2",
                progress: "Queued",
                queued: true,
                asksUser: false,
                since: 1700000058,
              },
              {
                taskId: 2,
                role: "worker",
                seat: 0,
                agentId: "agent-spydr-worker-2",
                progress: "At work",
                queued: false,
                asksUser: false,
                since: 1700000060,
              },
            ],
          },
        ],
      });

      const paseo = createCallerPaseo({
        agents: [
          {
            id: "agent-spydr-worker-2",
            title: "spydr worker 2",
            workspaceId: "ws-alpha",
            status: "running",
            provider: "codex",
          },
          {
            id: "agent-orphan-spydr",
            title: "spydr orphan",
            workspaceId: "ws-alpha",
            status: "running",
            provider: "codex",
          },
        ],
        invokePluginRpc: async () =>
          sampleManagerResponse({
            runs: [olderCopy, richerCopy],
            fallbackAgents: [
              // Already represented in run #1 activeCalls -> must be deduplicated out
              {
                agentId: "agent-spydr-worker-2",
                title: "spydr worker 2",
                workspaceId: "ws-alpha",
                workspaceName: "Alpha",
                parentAgentId: null,
                status: "running",
                provider: "codex",
              },
              // Duplicated twice in upstream + once in live agents -> only 1 kept
              {
                agentId: "agent-orphan-spydr",
                title: "spydr orphan",
                workspaceId: "ws-alpha",
                workspaceName: "Alpha",
                parentAgentId: null,
                status: "running",
                provider: "codex",
              },
              {
                agentId: "agent-orphan-spydr",
                title: "spydr orphan",
                workspaceId: "ws-alpha",
                workspaceName: "Alpha",
                parentAgentId: null,
                status: "running",
                provider: "codex",
              },
            ],
          }),
      });

      const res = hiveRunsList.output.parse(await hiveList({}, { paseo }));
      expect(res.ok).toBe(true);
      expect(res.runs).toHaveLength(1);
      expect(res.runs[0]?.tasks).toHaveLength(2);
      expect(res.runs[0]?.tasks[0]?.childIds).toEqual([2]);
      expect(res.runs[0]?.tasks[1]?.title).toBe("Worker task latest");
      expect(res.runs[0]?.tasks[1]?.activeCalls).toHaveLength(1);
      expect(res.runs[0]?.tasks[1]?.activeCalls[0]?.queued).toBe(false);
      expect(res.runs[0]?.taskCount).toBe(2);
      expect(res.runs[0]?.activeCallCount).toBe(1);
      expect(res.runs[0]?.queuedCallCount).toBe(0);
      expect(res.summary.totalRuns).toBe(1);
      expect(res.summary.totalTasks).toBe(2);
      expect(res.summary.activeCallCount).toBe(1);
      expect(res.summary.queuedCallCount).toBe(0);
      expect(res.fallbackAgents.map((a) => a.agentId)).toEqual(["agent-orphan-spydr"]);
      expect(res.deduplication).toEqual({
        duplicateRunsRemoved: 1,
        duplicateTasksRemoved: 1,
        duplicateCallsRemoved: 1,
        duplicateFallbackAgentsRemoved: 4,
      });

      // Legacy spydr.runs.list & spydr.runs.get parity
      const legacyList = spydrRunsList.output.parse(await spydrList({}, { paseo }));
      expect(legacyList.runs).toEqual(res.runs);
      expect(legacyList.compatibility.legacyId).toBe("spydr");

      const legacyGet = spydrRunsGet.output.parse(
        await spydrGet({ spydrRunId: 1 }, { paseo }),
      );
      expect(legacyGet.ok).toBe(true);
      expect(legacyGet.run?.id).toBe(1);

      // Conflicting runId vs spydrRunId fails closed
      const conflict = spydrRunsGet.output.parse(
        await spydrGet({ runId: 1, spydrRunId: 2 }, { paseo }),
      );
      expect(conflict.ok).toBe(false);
      expect(conflict.run).toBeNull();
    } finally {
      dispose();
    }
  });

  test("redacts canary secrets and omits raw titles, descriptions, paths, and errors from manager.summary", async () => {
    const now = () => new Date("2027-01-02T11:00:05.000Z");
    const { summary, dispose } = setupHivePlugin({ now });
    try {
      const secretTitle = "CANARY_TITLE_sk-ant-SECRET1234567890";
      const secretDesc = "prompt=CANARY_PROMPT_BODY user@example.com";
      const secretCwd = "/home/private/CANARY_LOCAL_PATH";
      const secretErr = "Bearer CANARY_BEARER_TOKEN_XYZ";

      const paseo = createCallerPaseo({
        invokePluginRpc: async () =>
          sampleManagerResponse({
            runs: [
              sampleRun({
                title: secretTitle,
                description: secretDesc,
                cwd: secretCwd,
                error: secretErr,
                resultPreview: "CANARY_RESULT_PREVIEW",
              }),
            ],
          }),
      });

      const res = managerSummary.output.parse(await summary({}, { paseo }));
      expect(res.status).toBe("ok");
      const serialized = JSON.stringify(res);
      expect(serialized).not.toContain("CANARY_TITLE");
      expect(serialized).not.toContain("CANARY_PROMPT_BODY");
      expect(serialized).not.toContain("user@example.com");
      expect(serialized).not.toContain("CANARY_LOCAL_PATH");
      expect(serialized).not.toContain("CANARY_BEARER_TOKEN_XYZ");
      expect(serialized).not.toContain("CANARY_RESULT_PREVIEW");
      expect(res.summary?.readOnly).toBe(true);
      expect(res.summary?.schedulerAuthority).toBe(false);
    } finally {
      dispose();
    }
  });
});

describe("real Manager spydrList wire-shape integration", () => {
  test("projects workspace-filtered runs, Manager updatedAt freshness, and canonical paseo.parent-agent-id labels over real listSpydrAction output", async () => {
    const bridge = new UiBridge();
    bridge.updateUiState(
      {
        activeView: "hive",
        selectedWorkspaceId: "ws-docs",
        selectedAgentId: null,
        openTabs: [],
        splitPaneCount: 0,
        theme: "paseo-dark",
        density: "compact",
        terminalFont: "",
        explorerOpen: false,
        explorerTab: "files",
        sidebarOpen: true,
        focusMode: false,
        yoloMode: false,
        vibeMode: false,
        settingsLevel: "standard",
        managerPinned: true,
        managerName: "Manager",
        updatedAt: "2027-01-02T11:00:00.000Z",
        hive: {
          enabled: true,
          elsewhere: false,
          screen: "run",
          activeRunId: 10,
          selectedTaskId: 10,
          awaitingApprovalCount: 1,
          activeCallCount: 1,
          queuedCallCount: 0,
          totalRunCount: 2,
          totalTaskCount: 3,
          draft: {
            title: "",
            description: "",
            workspaceId: "ws-docs",
            depth: null,
            forceSplit: false,
          },
          runs: [
            sampleRun({
              id: 1,
              title: "Alpha pipeline",
              workspaceId: "ws-alpha",
              cwd: "/repo/alpha",
            }),
            sampleRun({
              id: 10,
              title: "Docs release checklist",
              workspaceId: "ws-docs",
              cwd: "/repo/docs-site",
              status: "awaiting_approval",
              activeCallCount: 0,
              tasks: [
                {
                  id: 10,
                  parentId: null,
                  title: "Docs release checklist",
                  status: "awaiting_approval",
                  paused: false,
                  childIds: [],
                  error: null,
                  failedChat: null,
                  hasResult: true,
                  resultPreview: "Ready",
                  rejects: 0,
                  began: 1700000100,
                  ended: null,
                  activeCalls: [],
                },
              ],
            }),
          ],
        },
      },
      () => "2027-01-02T11:00:00.000Z",
    );

    const workspaces = [
      {
        id: "ws-alpha",
        name: "alpha",
        projectDisplayName: "Alpha",
        branch: "main",
        workspaceDirectory: "/repo/alpha",
      },
      {
        id: "ws-docs",
        name: "docs-site",
        projectDisplayName: "Docs",
        branch: "docs/hive",
        workspaceDirectory: "/repo/docs-site",
      },
    ];
    const agents = [
      {
        id: "agent-spydr-worker-2",
        title: "hive worker 2",
        workspaceId: "ws-alpha",
        status: "running",
        provider: "codex",
      },
      {
        id: "agent-hive-child",
        title: "hive child worker",
        workspaceId: "ws-docs",
        labels: { "paseo.parent-agent-id": "agent-parent-42" },
        status: "running",
        provider: "claude",
      },
    ];

    const basePaseo = createCallerPaseo({ workspaces, agents });
    const paseo = createCallerPaseo({
      workspaces,
      agents,
      invokePluginRpc: async (pluginId, method, input) => {
        expect(pluginId).toBe("manager");
        expect(method).toBe(MANAGER_SPYDR_LIST_RPC_NAME);
        const parsedInput = managerSpydrListRpc.input.parse(input);
        const rawOut = await listSpydrAction(
          basePaseo as unknown as ManagerPaseoApi,
          bridge,
          parsedInput,
        );
        return managerSpydrListRpc.output.parse(rawOut);
      },
    });

    // Fresh read filtered by workspace (Manager returns `workspace.directory`, not `workspaceDirectory`).
    const freshPlugin = setupHivePlugin({ now: () => new Date("2027-01-02T11:00:20.000Z") });
    try {
      const filtered = hiveRunsList.output.parse(
        await freshPlugin.hiveList({ workspace: "docs" }, { paseo }),
      );
      expect(filtered.ok).toBe(true);
      expect(filtered.freshness).toBe("fresh");
      expect(filtered.snapshotAt).toBe("2027-01-02T11:00:00.000Z");
      expect(filtered.staleAgeMs).toBe(20_000);
      expect(filtered.workspace).toEqual({
        id: "ws-docs",
        name: "docs-site",
        projectDisplayName: "Docs",
        branch: "docs/hive",
        workspaceDirectory: "/repo/docs-site",
        displayLabel: "Docs / docs-site",
      });
      expect(filtered.runs.map((r) => r.id)).toEqual([10]);
      expect(filtered.fallbackAgents).toEqual([
        expect.objectContaining({
          agentId: "agent-hive-child",
          parentAgentId: "agent-parent-42",
        }),
      ]);

      const fetched = hiveRunsGet.output.parse(
        await freshPlugin.hiveGet({ runId: 10, workspaceId: "ws-docs" }, { paseo }),
      );
      expect(fetched.ok).toBe(true);
      expect(fetched.run?.id).toBe(10);
      expect(fetched.workspace?.workspaceDirectory).toBe("/repo/docs-site");
    } finally {
      freshPlugin.dispose();
    }

    // Stale read driven by real Manager updatedAt timestamp.
    const stalePlugin = setupHivePlugin({ now: () => new Date("2027-01-02T11:05:00.000Z") });
    try {
      const staleList = hiveRunsList.output.parse(
        await stalePlugin.hiveList({ workspaceId: "ws-docs", staleAfterMs: 60_000 }, { paseo }),
      );
      expect(staleList.ok).toBe(true);
      expect(staleList.stale).toBe(true);
      expect(staleList.freshness).toBe("stale");
      expect(staleList.staleAgeMs).toBe(300_000);

      const strict = hiveRunsList.output.parse(
        await stalePlugin.hiveList(
          { workspaceId: "ws-docs", staleAfterMs: 60_000, allowStale: false },
          { paseo },
        ),
      );
      expect(strict.ok).toBe(false);
      expect(strict.runs).toEqual([]);

      const sum = managerSummary.output.parse(await stalePlugin.summary({}, { paseo }));
      expect(sum.status).toBe("ok");
      expect(sum.dataAt).toBe("2027-01-02T11:00:00.000Z");
      expect(sum.summary?.stale).toBe(true);

      // Manager's plugin-summaries aggregator discovers hive's real manifest and calls manager.summary
      // directly over caller-scoped paseo.invokePluginRpc (no explicit rpcCaller override).
      const hivePluginDir = path.resolve(import.meta.dir, "..");
      const summaryCalls: Array<{ pluginId: string; method: string; argCount: number }> = [];
      const summaryPaseo = {
        ...basePaseo,
        config: {
          get: async () => ({
            config: {
              pluginsEnabled: true,
              plugins: { hive: { enabled: true, path: hivePluginDir } },
            },
          }),
        },
        async invokePluginRpc(pluginId: string, method: string, input: unknown) {
          summaryCalls.push({ pluginId, method, argCount: arguments.length });
          expect(pluginId).toBe("hive");
          expect(method).toBe("manager.summary");
          return stalePlugin.summary(input, { paseo });
        },
      } as unknown as ManagerPaseoApi;
      const aggregated = await runPluginSummariesAction(
        { action: "read", pluginId: "hive" },
        {
          paseo: summaryPaseo,
          now: () => new Date("2027-01-02T11:05:00.000Z"),
        },
      );
      expect(aggregated.ok).toBe(true);
      expect(aggregated.availableCount).toBe(1);
      expect(aggregated.summaries?.[0]?.id).toBe("hive");
      expect(aggregated.summaries?.[0]?.status).toBe("ok");
      expect(aggregated.summaries?.[0]?.dataAt).toBe("2027-01-02T11:00:00.000Z");
      expect(summaryCalls).toEqual([{ pluginId: "hive", method: "manager.summary", argCount: 3 }]);
    } finally {
      stalePlugin.dispose();
    }
  });

  test("matches real DaemonClient.invokePluginRpc 3-arg signature, this-binding, error propagation, and immediate dispose cancellation", async () => {
    const now = () => new Date("2027-01-02T11:00:10.000Z");

    // 1. Prototype method verifying exact 3-arg DaemonClient.invokePluginRpc(pluginId, method, input),
    //    `this` preservation, unwrapped output, and nested `{ agent }` directory entry shape.
    class FakeDaemonClientApi {
      readonly marker = "caller-scoped-daemon-client";
      readonly calls: Array<{ args: unknown[] }> = [];
      readonly workspaces = {
        list: async () => ({
          entries: [
            {
              id: "ws-alpha",
              name: "alpha",
              projectDisplayName: "Alpha",
              branch: "main",
              workspaceDirectory: "/repo/alpha",
            },
          ],
          pageInfo: { hasMore: false, nextCursor: null, prevCursor: null },
        }),
      };
      readonly agents = {
        list: async () => ({
          entries: [
            {
              agent: {
                id: "agent-spydr-worker-2",
                title: "hive worker 2",
                workspaceId: "ws-alpha",
                status: "running",
                provider: "codex",
                labels: { "paseo.parent-agent-id": "agent-parent-1" },
              },
              project: null,
            },
          ],
          pageInfo: { hasMore: false, nextCursor: null, prevCursor: null },
        }),
      };

      async invokePluginRpc(pluginId: string, method: string, input: unknown): Promise<unknown> {
        expect(this.marker).toBe("caller-scoped-daemon-client");
        this.calls.push({ args: Array.from(arguments) });
        if (pluginId === "manager") {
          throw new Error("Plugin is not available: manager");
        }
        expect(pluginId).toBe("paseo-manager");
        expect(method).toBe(MANAGER_SPYDR_LIST_RPC_NAME);
        expect(input).toEqual({ status: "all", includeTasks: true, limit: 50 });
        return sampleManagerResponse();
      }
    }

    const clientApi = new FakeDaemonClientApi();
    const plugin = setupHivePlugin({ now });
    try {
      const res = hiveRunsList.output.parse(await plugin.hiveList({}, { paseo: clientApi }));
      expect(res.ok).toBe(true);
      expect(res.availability).toBe("available");
      expect(res.compatibility.managerPluginId).toBe("paseo-manager");
      expect(clientApi.calls).toHaveLength(2);
      for (const call of clientApi.calls) {
        // Must never forward AbortSignal as a 4th argument to DaemonClient.invokePluginRpc.
        expect(call.args).toHaveLength(3);
      }
    } finally {
      plugin.dispose();
    }

    // 2. Real PluginAccessDeniedError (missing daemon.manage) fails closed immediately on "manager"
    //    without falling back to "paseo-manager" or masking the denial.
    const deniedCalls: string[] = [];
    const deniedPlugin = setupHivePlugin({ now });
    try {
      const deniedPaseo = createCallerPaseo({
        invokePluginRpc: async (pluginId) => {
          deniedCalls.push(pluginId);
          const err = new Error(
            `Session is not authorized for plugin RPC ${pluginId}.${MANAGER_SPYDR_LIST_RPC_NAME}`,
          ) as Error & { code?: string };
          err.name = "PluginAccessDeniedError";
          err.code = "access_denied";
          throw err;
        },
      });
      const denied = hiveRunsList.output.parse(await deniedPlugin.hiveList({}, { paseo: deniedPaseo }));
      expect(denied.ok).toBe(false);
      expect(denied.availability).toBe("unavailable");
      expect(denied.compatibility.managerPluginId).toBe("manager");
      expect(denied.reason).toContain("not authorized");
      expect(deniedCalls).toEqual(["manager"]);

      const deniedSummary = managerSummary.output.parse(
        await deniedPlugin.summary({}, { paseo: deniedPaseo }),
      );
      expect(deniedSummary.status).toBe("unavailable");
      expect(deniedSummary.dataAt).toBeNull();
    } finally {
      deniedPlugin.dispose();
    }

    // 3. Default managerPluginIds: malformed payload and timeout on "manager" fail closed
    //    immediately without masking behind a "paseo-manager" probe.
    const malformedCalls: string[] = [];
    const malformedDefault = setupHivePlugin({ now });
    try {
      const paseo = createCallerPaseo({
        invokePluginRpc: async (pluginId) => {
          malformedCalls.push(pluginId);
          if (pluginId === "manager") return { invalid: true };
          throw new Error("Plugin is not available: paseo-manager");
        },
      });
      const res = hiveRunsList.output.parse(await malformedDefault.hiveList({}, { paseo }));
      expect(res.ok).toBe(false);
      expect(res.compatibility.managerPluginId).toBe("manager");
      expect(res.reason).toContain("malformed");
      expect(malformedCalls).toEqual(["manager"]);
    } finally {
      malformedDefault.dispose();
    }

    const timeoutCalls: string[] = [];
    const timeoutDefault = setupHivePlugin({ now, timeoutMs: 200 });
    try {
      const paseo = createCallerPaseo({
        invokePluginRpc: async (pluginId) => {
          timeoutCalls.push(pluginId);
          if (pluginId === "manager") return new Promise(() => {});
          throw new Error("Plugin is not available: paseo-manager");
        },
      });
      const res = hiveRunsList.output.parse(await timeoutDefault.hiveList({}, { paseo }));
      expect(res.ok).toBe(false);
      expect(res.compatibility.managerPluginId).toBe("manager");
      expect(res.reason).toContain("timed out");
      expect(timeoutCalls).toEqual(["manager"]);
    } finally {
      timeoutDefault.dispose();
    }

    // 4. Plugin dispose cancels an in-flight DaemonClient.invokePluginRpc call promptly
    //    without waiting for timeoutMs (even though DaemonClient.invokePluginRpc takes no AbortSignal).
    const cancelling = setupHivePlugin({ now, timeoutMs: 5_000 });
    let invokeStarted!: () => void;
    const startedPromise = new Promise<void>((resolve) => {
      invokeStarted = resolve;
    });
    const hangingPaseo = createCallerPaseo({
      invokePluginRpc: () => {
        invokeStarted();
        return new Promise(() => {});
      },
    });
    const startedAt = Date.now();
    const pending = cancelling.hiveList({}, { paseo: hangingPaseo });
    await startedPromise;
    cancelling.dispose();
    const cancelled = hiveRunsList.output.parse(await pending);
    expect(cancelled.ok).toBe(false);
    expect(cancelled.availability).toBe("unavailable");
    expect(cancelled.reason).toContain("cancelled");
    expect(Date.now() - startedAt).toBeLessThan(1_500);
  });
});
