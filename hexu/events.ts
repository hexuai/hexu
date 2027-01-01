// Read-only live event streaming (`hexu events`) from a Paseo daemon WebSocket.
// Porffor-compatible TypeScript with zero external dependencies.
import { outputFormat } from "./cli.ts";
import { PaseoWsSession } from "./ws-client.ts";
import type { SessionMessage } from "./ws-client.ts";

export type EventCategory = "agent" | "terminal" | "workspace" | "daemon" | "plugin" | "other";

export interface DaemonEventRecord {
  ts: string;
  type: string;
  category: EventCategory;
  agent_id: string | null;
  workspace_id: string | null;
  terminal_id: string | null;
  summary: string;
  payload: Record<string, unknown>;
}

export interface EventFilter {
  type?: string;
  agent?: string;
  workspace?: string;
}

export interface StreamEventsOptions extends EventFilter {
  home: string;
  host?: string;
  /** Output format override; defaults to `outputFormat()`. */
  format?: "text" | "json";
  /** Optional stdout sink for unit tests. */
  stdout?: NodeJS.WritableStream;
  /** Optional abort signal for programmatic/test cancellation. */
  signal?: AbortSignal;
}

export const SESSION_EVENT_SUBSCRIPTIONS: string[] = [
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
  "activity_log",
];

// Setup/RPC response message types that are not live events.
const NON_EVENT_RESPONSE_TYPES = new Set([
  "session.events.set_subscription.response",
  "fetch_agents_response",
  "fetch_workspaces_response",
  "list_terminals_response",
  "subscribe_terminal_response",
  "rpc_error",
]);

function readString(obj: Record<string, unknown> | undefined, key: string): string | null {
  if (!obj) return null;
  const val = obj[key];
  return typeof val === "string" && val.length > 0 ? val : null;
}

function readNestedObject(obj: Record<string, unknown> | undefined, key: string): Record<string, unknown> | undefined {
  if (!obj) return undefined;
  const val = obj[key];
  return val && typeof val === "object" && !Array.isArray(val) ? (val as Record<string, unknown>) : undefined;
}

export function eventCategoryOf(type: string): EventCategory {
  if (type.startsWith("agent") || type.includes(".agent.")) return "agent";
  if (type.startsWith("terminal") || type === "terminals_changed") return "terminal";
  if (
    type.startsWith("workspace") ||
    type === "project.update" ||
    type === "checkout_status_update" ||
    type === "script_status_update"
  ) {
    return "workspace";
  }
  if (type.startsWith("plugin.")) return "plugin";
  if (
    type.startsWith("status") ||
    type === "providers_snapshot_update" ||
    type === "activity_log" ||
    type.startsWith("daemon.")
  ) {
    return "daemon";
  }
  return "other";
}

function extractEventType(msg: SessionMessage): string {
  if (msg.type === "status") {
    const status = readString(msg.payload, "status");
    return status ? `status.${status}` : "status";
  }
  return msg.type;
}

function buildEventSummary(
  type: string,
  payload: Record<string, unknown>,
  ids: { agentId: string | null; workspaceId: string | null; terminalId: string | null },
): string {
  const parts: string[] = [];
  if (ids.agentId) parts.push(`agent=${ids.agentId}`);
  if (ids.workspaceId) parts.push(`workspace=${ids.workspaceId}`);
  if (ids.terminalId) parts.push(`terminal=${ids.terminalId}`);

  const kind = readString(payload, "kind");
  if (kind) parts.push(`kind=${kind}`);

  const agent = readNestedObject(payload, "agent");
  const agentStatus = readString(agent, "status") ?? readString(payload, "status");
  if (agentStatus && !type.endsWith(`.${agentStatus}`)) parts.push(`status=${agentStatus}`);

  const reason = readString(payload, "reason");
  if (reason) parts.push(`reason=${reason}`);

  const title = readString(payload, "title") ?? readString(agent, "title");
  if (title) parts.push(`title=${JSON.stringify(title)}`);

  if (type === "terminals_changed" && Array.isArray(payload.terminals)) {
    parts.push(`count=${payload.terminals.length}`);
  }

  const pluginId = readString(payload, "pluginId");
  if (pluginId) parts.push(`plugin=${pluginId}`);

  const message = readString(payload, "message") ?? readString(payload, "body");
  if (message) {
    const clipped = message.length > 120 ? `${message.slice(0, 117)}...` : message;
    parts.push(`message=${JSON.stringify(clipped)}`);
  }

  const error = readString(payload, "error");
  if (error) parts.push(`error=${JSON.stringify(error)}`);

  return parts.join(" ");
}

/** Normalizes a raw Paseo session message into a DaemonEventRecord, or null if it is an internal RPC reply. */
export function normalizeSessionEvent(
  msg: SessionMessage,
  opts?: {
    nowIso?: string;
    agentWorkspaceMap?: Map<string, string>;
    bootstrapTerminalRequestId?: string;
  },
): DaemonEventRecord | null {
  if (NON_EVENT_RESPONSE_TYPES.has(msg.type)) return null;
  const payload = msg.payload ?? {};

  // Ignore the initial bootstrap snapshot from subscribe_terminals_request.
  if (
    msg.type === "terminals_changed" &&
    opts?.bootstrapTerminalRequestId &&
    payload.requestId === opts.bootstrapTerminalRequestId
  ) {
    return null;
  }

  const type = extractEventType(msg);
  const category = eventCategoryOf(type);
  const agentObj = readNestedObject(payload, "agent");
  const wsObj = readNestedObject(payload, "workspace");
  const termObj = readNestedObject(payload, "terminal");

  const agentId =
    readString(payload, "agentId") ??
    readString(agentObj, "id") ??
    null;

  let workspaceId =
    readString(payload, "workspaceId") ??
    readString(agentObj, "workspaceId") ??
    readString(wsObj, "id") ??
    readString(termObj, "workspaceId") ??
    null;

  if (agentId && workspaceId && opts?.agentWorkspaceMap) {
    opts.agentWorkspaceMap.set(agentId, workspaceId);
  } else if (agentId && !workspaceId && opts?.agentWorkspaceMap) {
    workspaceId = opts.agentWorkspaceMap.get(agentId) ?? null;
  }

  const terminalId =
    readString(payload, "terminalId") ??
    readString(termObj, "id") ??
    null;

  const summary = buildEventSummary(type, payload, { agentId, workspaceId, terminalId });

  return {
    ts: opts?.nowIso ?? new Date().toISOString(),
    type,
    category,
    agent_id: agentId,
    workspace_id: workspaceId,
    terminal_id: terminalId,
    summary,
    payload,
  };
}

function matchGlobOrPrefix(pattern: string, value: string): boolean {
  const p = pattern.toLowerCase();
  const v = value.toLowerCase();
  if (p === "*" || p === v) return true;
  if (p.includes("*")) {
    const escaped = p.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*");
    return new RegExp(`^${escaped}$`).test(v);
  }
  return v === p || v.startsWith(`${p}.`) || v.startsWith(`${p}_`);
}

function matchIdFilter(filterValue: string, candidate: string | null): boolean {
  if (!candidate) return false;
  const f = filterValue.trim().toLowerCase();
  const c = candidate.toLowerCase();
  return c === f || c.startsWith(f);
}

/** Tests whether a normalized event matches `--type`, `--agent`, and `--workspace` filters. */
export function matchesEventFilter(event: DaemonEventRecord, filter: EventFilter): boolean {
  if (filter.type && filter.type.trim().length > 0) {
    const patterns = filter.type
      .split(",")
      .map((part) => part.trim())
      .filter((part) => part.length > 0);
    if (patterns.length > 0) {
      const matched = patterns.some(
        (pattern) =>
          pattern.toLowerCase() === event.category ||
          matchGlobOrPrefix(pattern, event.type),
      );
      if (!matched) return false;
    }
  }

  if (filter.agent && filter.agent.trim().length > 0) {
    if (!matchIdFilter(filter.agent, event.agent_id)) return false;
  }

  if (filter.workspace && filter.workspace.trim().length > 0) {
    if (matchIdFilter(filter.workspace, event.workspace_id)) {
      return true;
    }
    // For terminals_changed without a top-level workspaceId, check contained terminals.
    if (event.type === "terminals_changed" && Array.isArray(event.payload.terminals)) {
      const anyMatch = event.payload.terminals.some((entry) => {
        if (!entry || typeof entry !== "object") return false;
        const wsId = readString(entry as Record<string, unknown>, "workspaceId");
        return matchIdFilter(filter.workspace!, wsId);
      });
      if (anyMatch) return true;
    }
    return false;
  }

  return true;
}

/** Formats an event as a clean timestamped text line or NDJSON line. */
export function formatEventLine(event: DaemonEventRecord, format: "text" | "json"): string {
  if (format === "json") {
    return JSON.stringify(event);
  }
  const suffix = event.summary ? ` ${event.summary}` : "";
  return `${event.ts} [${event.category}] ${event.type}${suffix}`;
}

/**
 * Streams live Paseo daemon, agent, workspace, and terminal events read-only until interrupted
 * by SIGINT, SIGTERM, stdout close/EPIPE, AbortSignal, or daemon disconnect.
 */
export async function streamEvents(options: StreamEventsOptions): Promise<void> {
  const format = options.format ?? outputFormat();
  const stdout = options.stdout ?? process.stdout;
  const session = await PaseoWsSession.connect({
    home: options.home,
    host: options.host,
    readOnly: true,
  });

  const agentWorkspaceMap = new Map<string, string>();
  const subTerminalsReqId = session.nextRequestId("ev-terms");
  const fetchAgentsReqId = session.nextRequestId("ev-agents");
  const fetchWorkspacesReqId = session.nextRequestId("ev-workspaces");
  const setEventsReqId = session.nextRequestId("ev-sub");

  return await new Promise<void>((resolveStream) => {
    let finished = false;

    const finish = () => {
      if (finished) return;
      finished = true;
      cleanup();
      session.close(1000, "client shutdown");
      resolveStream();
    };

    const writeLine = (line: string) => {
      if (finished) return;
      try {
        const ok = stdout.write(`${line}\n`);
        void ok;
      } catch {
        finish();
      }
    };

    const offMsg = session.onSessionMessage((msg) => {
      // Seed agent -> workspace map from initial agent directory response so --workspace filters agent events too.
      if (msg.type === "fetch_agents_response" && msg.payload?.requestId === fetchAgentsReqId) {
        const agents = msg.payload?.agents;
        if (Array.isArray(agents)) {
          for (const item of agents) {
            if (!item || typeof item !== "object") continue;
            const rec = item as Record<string, unknown>;
            const id = readString(rec, "id");
            const wsId = readString(rec, "workspaceId");
            if (id && wsId) agentWorkspaceMap.set(id, wsId);
          }
        }
        return;
      }

      const event = normalizeSessionEvent(msg, {
        agentWorkspaceMap,
        bootstrapTerminalRequestId: subTerminalsReqId,
      });
      if (!event) return;
      if (!matchesEventFilter(event, options)) return;
      writeLine(formatEventLine(event, format));
    });

    const offClose = session.onClose(() => finish());
    const onSignal = () => finish();
    const onStdoutClose = () => finish();
    const onStdoutError = (err: Error & { code?: string }) => {
      if (err?.code === "EPIPE" || err?.code === "ERR_STREAM_DESTROYED") {
        finish();
      } else {
        finish();
      }
    };
    const onAbort = () => finish();

    process.on("SIGINT", onSignal);
    process.on("SIGTERM", onSignal);
    stdout.on("close", onStdoutClose);
    stdout.on("error", onStdoutError);
    options.signal?.addEventListener("abort", onAbort, { once: true });

    const cleanup = () => {
      offMsg();
      offClose();
      process.off("SIGINT", onSignal);
      process.off("SIGTERM", onSignal);
      stdout.off("close", onStdoutClose);
      stdout.off("error", onStdoutError);
      options.signal?.removeEventListener("abort", onAbort);
    };

    if (options.signal?.aborted) {
      finish();
      return;
    }

    // Subscribe read-only to all daemon, agent, workspace, and terminal event streams.
    session.send({
      type: "session.events.set_subscription.request",
      requestId: setEventsReqId,
      events: SESSION_EVENT_SUBSCRIPTIONS,
      notifications: false,
    });
    session.send({
      type: "fetch_agents_request",
      requestId: fetchAgentsReqId,
      includeBackground: true,
      page: { limit: 200 },
      subscribe: {},
    });
    session.send({
      type: "fetch_workspaces_request",
      requestId: fetchWorkspacesReqId,
      includeBackground: true,
      page: { limit: 200 },
      subscribe: {},
    });
    session.send({
      type: "subscribe_terminals_request",
      requestId: subTerminalsReqId,
      ...(options.workspace ? { workspaceId: options.workspace } : {}),
    });
  });
}
