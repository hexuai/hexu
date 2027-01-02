import { randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { buildParquetSummary, type ParquetBackendSource } from "./server/summary.js";
import { WriterProcess } from "./server/writer-process.js";
import { managerSummary } from "./shared/contracts.js";

type Paseo = PluginServerContext["paseo"];
type SessionEvent = Parameters<Paseo["observeEvents"]>[0][number];

/** Hooks that only report. The others can hold up or change what they are asked about. */
const HOOKS = [
  "workspace.create.after",
  "workspace.archive.after",
  "worktree.create.after",
  "agent.create.after",
  "agent.close.after",
  "agent.archive.after",
  "agent.turn.before",
  "agent.turn.after",
  "agent.permission.after",
  "access.admit.after",
  "access.session.close.after",
  "access.account.change.after",
  "access.invitation.change.after",
  "access.policy.change.after",
  "access.denied.after",
] as const;

/** Left out: `clipboard.sync.update`, because a clipboard often holds passwords. */
const SESSION_EVENTS: readonly SessionEvent[] = [
  "project.update",
  "providers_snapshot_update",
  "agent_attention_required",
  "agent_permission_request",
  "agent_permission_resolved",
  "checkout_status_update",
  "script_status_update",
  "workspace_setup_progress",
  "agent.provider_subagents.update",
  "agent.background_work.update",
  "terminal_attention_required",
  "plugin.notification",
  "status.server_info",
  "status.daemon_config_changed",
  "status.plugin_catalog_changed",
  "status.plugin_settings_changed",
  "status.usage_report_changed",
  "activity_log",
  "hub.execution.agent.update",
  "hub.execution.agent.stream",
];

/** Settings can hold API keys, so only the fact that they changed is recorded. */
const WITHOUT_PAYLOAD = new Set<SessionEvent>(["status.daemon_config_changed", "status.plugin_settings_changed"]);

type Fields = { agentId?: unknown; workspaceId?: unknown; turnId?: unknown };

/** The IDs an event names, wherever this kind of event has them. */
export function idsOf(event: unknown): { agentId: string; workspaceId: string; turnId: string } {
  const at = (value: unknown, key: string): any =>
    typeof value === "object" && value !== null ? Reflect.get(value, key) : undefined;
  const payload = at(event, "payload") ?? event;
  const inner = at(payload, "event");
  const agent = at(payload, "agent");
  const workspace = at(payload, "workspace");
  const first = (...values: unknown[]) => values.find((value): value is string => typeof value === "string") ?? "";
  return {
    agentId: first(at(payload, "agentId"), at(agent, "id")),
    workspaceId: first(at(payload, "workspaceId"), at(agent, "workspaceId"), at(workspace, "id")),
    turnId: first(at(payload, "turnId"), at(inner, "turnId"), at(at(payload, "entry"), "turnId")),
  };
}

export default async function contribute(server: PluginServerContext) {
  const defaultBin = join(homedir(), ".local", "bin", "hexu-parquet");
  const legacyBin = join(homedir(), ".local", "bin", "paseo-parquet");
  let backendSource: ParquetBackendSource;
  let program: string;
  if (process.env.HEXU_PARQUET_WRITER) {
    backendSource = "env_hexu";
    program = process.env.HEXU_PARQUET_WRITER;
  } else if (process.env.PASEO_PARQUET_WRITER) {
    backendSource = "env_paseo";
    program = process.env.PASEO_PARQUET_WRITER;
  } else if (existsSync(defaultBin)) {
    backendSource = "default_hexu";
    program = defaultBin;
  } else if (existsSync(legacyBin)) {
    backendSource = "legacy_paseo";
    program = legacyBin;
  } else {
    backendSource = "missing";
    program = defaultBin;
  }
  const line = (source: string, kind: string, event: unknown, ids: Fields = {}) =>
    `${JSON.stringify({
      eventId: randomUUID(),
      observedAt: Date.now(),
      hostId: server.host.id,
      source,
      kind,
      ...idsOf(event),
      ...ids,
      payload: JSON.stringify(event) ?? "null",
    })}\n`;
  const writer = new WriterProcess(program, server.dataDir, (count) => line("recorder", "dropped", { count }));
  const timelines = new Map<string, () => void>();
  let recorderGapCount = 0;
  const record = (source: string, kind: string, event: unknown, ids?: Fields) =>
    writer.write(line(source, kind, event, ids));
  const failed = (source: string) => (error: unknown) => {
    recorderGapCount += 1;
    const message = error instanceof Error ? error.message : String(error);
    console.error(`Recording of ${source} failed: ${message}`);
    record("recorder", "gap", { source, error: message });
  };

  server.handle(managerSummary, () =>
    buildParquetSummary(server.dataDir, {
      programPath: program,
      backendSource,
      writerStats: writer.stats(),
      hookCount: HOOKS.length,
      sessionEventCount: SESSION_EVENTS.length,
      followedAgentTimelineCount: timelines.size,
      recorderGapCount,
    }),
  );

  const removeHooks = HOOKS.map((name) =>
    server.addHook(name, async (event: unknown) => {
      record("hook", name, event);
    }),
  );

  for (const name of SESSION_EVENTS) {
    // One subscription for each, so that a daemon that lacks one still sends the others.
    const observation = server.paseo.observeEvents([name], { notifications: false });
    observation.ready.catch(failed(name));
    observation.subscribe({
      snapshot: () => {},
      update: (message) => record("session", name, WITHOUT_PAYLOAD.has(name) ? { type: message.type } : message),
      error: failed(name),
    });
  }

  const follow = (agentId: string, isNew: boolean) => {
    if (timelines.has(agentId)) return;
    const timeline = server.paseo.agents.ref(agentId).timeline;
    const release = timeline.subscribe((event) => {
      record("timeline", event.event.type, event);
      // The subscription is over. The next update of the agent starts another.
      if (event.event.type === "error") timelines.delete(agentId);
    });
    timelines.set(agentId, release);
    release.ready.then(
      async () => {
        if (!isNew) return;
        // The first message can come before the subscription.
        const page = await timeline.refetch({ direction: "tail" });
        for (const entry of page.entries) record("history", entry.item.type, { epoch: page.epoch, entry }, { agentId });
      },
      (error) => {
        timelines.delete(agentId);
        failed(`timeline ${agentId}`)(error);
      },
    ).catch(failed(`history ${agentId}`));
  };
  const unfollow = (agentId: string) => {
    timelines.get(agentId)?.();
    timelines.delete(agentId);
  };

  const agents = await server.paseo.agents.list({ subscribe: {}, includeBackground: true });
  agents.subscription.ready.catch(failed("agents"));
  agents.subscription.subscribe({
    snapshot: (snapshot) => {
      for (const entry of snapshot.entries) follow(entry.agent.id, false);
    },
    update: (message) => {
      record("agents", message.type, message);
      if (message.type !== "agent_update") return;
      if (message.payload.kind === "remove") unfollow(message.payload.agentId);
      else if (message.payload.agent.archivedAt) unfollow(message.payload.agent.id);
      else follow(message.payload.agent.id, true);
    },
    error: failed("agents"),
  });
  for (let cursor = agents.pageInfo.nextCursor; cursor; ) {
    const page = await server.paseo.agents.list({ includeBackground: true, page: { limit: 200, cursor } });
    for (const entry of page.entries) follow(entry.agent.id, false);
    cursor = page.pageInfo.nextCursor;
  }
  const workspaces = await server.paseo.workspaces.list({ subscribe: {} });
  workspaces.subscription.ready.catch(failed("workspaces"));
  workspaces.subscription.subscribe({
    snapshot: () => {},
    update: (message) => record("workspaces", message.type, message),
    error: failed("workspaces"),
  });

  // The daemon ends the subscriptions of `server.paseo` with the plugin.
  return async () => {
    for (const remove of removeHooks) remove();
    for (const release of timelines.values()) release();
    await writer.stop();
  };
}
