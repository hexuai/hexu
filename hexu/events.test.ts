import { afterEach, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { EventEmitter } from "node:events";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import type { AddressInfo, Server, Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { help, parse, schema } from "./cli.ts";
import {
  eventCategoryOf,
  formatEventLine,
  matchesEventFilter,
  normalizeSessionEvent,
  streamEvents,
} from "./events.ts";
import { WS_OPCODE, WsFrameParser } from "./ws-client.ts";

const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const tempDirs: string[] = [];
const openServers: Server[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "hexu-events-test-"));
  tempDirs.push(dir);
  return dir;
}

afterEach(async () => {
  while (openServers.length > 0) {
    const srv = openServers.pop()!;
    await new Promise<void>((resolve) => srv.close(() => resolve()));
  }
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop()!, { recursive: true, force: true });
  }
});

function encodeServerText(obj: unknown): Buffer {
  const payload = Buffer.from(JSON.stringify(obj), "utf8");
  const len = payload.byteLength;
  const headerLen = len < 126 ? 2 : 4;
  const out = Buffer.allocUnsafe(headerLen + len);
  out[0] = 0x80 | WS_OPCODE.Text;
  if (len < 126) {
    out[1] = len;
  } else {
    out[1] = 126;
    out.writeUInt16BE(len, 2);
  }
  payload.copy(out, headerLen);
  return out;
}

async function startMockEventsDaemon(
  onReady: (ctx: {
    hello: Record<string, unknown>;
    subscriptions: Array<Record<string, unknown>>;
    emitSession: (msg: Record<string, unknown>) => void;
    close: () => void;
  }) => void,
): Promise<{ url: string; server: Server }> {
  const server = createServer((socket: Socket) => {
    let handshakeDone = false;
    let buf = Buffer.alloc(0);
    const parser = new WsFrameParser();
    let hello: Record<string, unknown> = {};
    const subscriptions: Array<Record<string, unknown>> = [];
    let readyFired = false;

    const emitSession = (message: Record<string, unknown>) => {
      if (!socket.destroyed) socket.write(encodeServerText({ type: "session", message }));
    };

    const handleFrames = (chunk: Buffer) => {
      for (const frame of parser.push(chunk)) {
        if (frame.opcode === WS_OPCODE.Close) {
          socket.end();
          continue;
        }
        if (frame.opcode !== WS_OPCODE.Text) continue;
        const msg = JSON.parse(frame.payload.toString("utf8")) as Record<string, unknown>;
        if (msg.type === "hello") {
          hello = msg;
          emitSession({
            type: "status",
            payload: { status: "server_info", serverId: "srv_ev_mock", version: "0.23.0" },
          });
          continue;
        }
        if (msg.type === "session" && msg.message && typeof msg.message === "object") {
          const inner = msg.message as Record<string, unknown>;
          subscriptions.push(inner);
          if (inner.type === "fetch_agents_request") {
            emitSession({
              type: "fetch_agents_response",
              payload: {
                requestId: inner.requestId,
                agents: [{ id: "ag_alpha_111", workspaceId: "ws_1" }],
              },
            });
          } else if (inner.type === "subscribe_terminals_request") {
            // Send bootstrap snapshot carrying requestId (should be suppressed by hexu events)
            emitSession({
              type: "terminals_changed",
              payload: { requestId: inner.requestId, terminals: [] },
            });
          }
          if (!readyFired && subscriptions.length >= 4) {
            readyFired = true;
            onReady({
              hello,
              subscriptions,
              emitSession,
              close: () => socket.end(),
            });
          }
        }
      }
    };

    socket.on("data", (chunk: Buffer) => {
      if (!handshakeDone) {
        buf = Buffer.concat([buf, chunk]);
        const end = buf.indexOf("\r\n\r\n");
        if (end < 0) return;
        const headers = buf.subarray(0, end).toString("utf8");
        const rest = buf.subarray(end + 4);
        const key = (/sec-websocket-key:\s*([^\r\n]+)/i.exec(headers)?.[1] ?? "").trim();
        const accept = createHash("sha1").update(key + WS_GUID).digest("base64");
        socket.write(
          [
            "HTTP/1.1 101 Switching Protocols",
            "Upgrade: websocket",
            "Connection: Upgrade",
            `Sec-WebSocket-Accept: ${accept}`,
            "",
            "",
          ].join("\r\n"),
        );
        handshakeDone = true;
        if (rest.length > 0) handleFrames(rest);
        return;
      }
      handleFrames(chunk);
    });
  });

  openServers.push(server);
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address() as AddressInfo;
  return { url: `ws://127.0.0.1:${addr.port}/ws`, server };
}

describe("hexu events normalization, filtering, and CLI", () => {
  test("categorizes, normalizes, filters, and formats events cleanly", () => {
    expect(eventCategoryOf("agent_update")).toBe("agent");
    expect(eventCategoryOf("terminals_changed")).toBe("terminal");
    expect(eventCategoryOf("workspace_update")).toBe("workspace");
    expect(eventCategoryOf("status.daemon_config_changed")).toBe("daemon");
    expect(eventCategoryOf("plugin.notification")).toBe("plugin");

    const map = new Map<string, string>([["ag_1234", "ws_99"]]);

    // Internal RPC replies are skipped
    expect(normalizeSessionEvent({ type: "fetch_agents_response", payload: {} })).toBeNull();
    expect(
      normalizeSessionEvent(
        { type: "terminals_changed", payload: { requestId: "boot-1", terminals: [] } },
        { bootstrapTerminalRequestId: "boot-1" },
      ),
    ).toBeNull();

    // Agent event inherits workspace from agentWorkspaceMap
    const agentEv = normalizeSessionEvent(
      {
        type: "agent_attention_required",
        payload: { agentId: "ag_1234", reason: "finished", title: "Build" },
      },
      { nowIso: "2026-12-30T02:00:00.000Z", agentWorkspaceMap: map },
    )!;
    expect(agentEv.category).toBe("agent");
    expect(agentEv.agent_id).toBe("ag_1234");
    expect(agentEv.workspace_id).toBe("ws_99");

    expect(matchesEventFilter(agentEv, { type: "agent" })).toBe(true);
    expect(matchesEventFilter(agentEv, { type: "agent_*" })).toBe(true);
    expect(matchesEventFilter(agentEv, { type: "terminal" })).toBe(false);
    expect(matchesEventFilter(agentEv, { agent: "ag_12" })).toBe(true);
    expect(matchesEventFilter(agentEv, { workspace: "ws_99" })).toBe(true);
    expect(matchesEventFilter(agentEv, { workspace: "ws_other" })).toBe(false);

    const textLine = formatEventLine(agentEv, "text");
    expect(textLine).toContain("2026-12-30T02:00:00.000Z [agent] agent_attention_required");
    expect(textLine).toContain("agent=ag_1234");
    expect(textLine).toContain("workspace=ws_99");

    const jsonLine = formatEventLine(agentEv, "json");
    expect(JSON.parse(jsonLine)).toMatchObject({
      type: "agent_attention_required",
      agent_id: "ag_1234",
      workspace_id: "ws_99",
    });
  });

  test("CLI parsing and schema expose hexu events options", () => {
    const inv = parse(["events", "--type", "agent,terminal", "--agent", "ag_1", "--workspace", "ws_2", "--json"]);
    expect(inv.command).toBe("events");
    expect(inv.args.type).toBe("agent,terminal");
    expect(inv.args.agent).toBe("ag_1");
    expect(inv.args.workspace).toBe("ws_2");

    const evSchema = schema(["events"]) as { commands: Array<{ name: string; effects: string }> };
    expect(evSchema.commands).toHaveLength(1);
    expect(evSchema.commands[0].name).toBe("events");
    expect(evSchema.commands[0].effects).toBe("read_only");
    expect(help(["events"], "/tmp")).toContain("USAGE");
  });
});

describe("hexu events live streaming", () => {
  test("streams filtered NDJSON events read-only and closes cleanly on AbortSignal", async () => {
    let seenHello: Record<string, unknown> = {};
    const { url } = await startMockEventsDaemon(({ hello, emitSession }) => {
      seenHello = hello;
      // 1. Agent event belonging to ws_1 (resolved from bootstrap fetch_agents_response)
      emitSession({
        type: "agent_attention_required",
        payload: { agentId: "ag_alpha_111", reason: "finished", title: "Done" },
      });
      // 2. Unrelated workspace terminal event (filtered out by --workspace ws_1)
      emitSession({
        type: "terminal_attention_required",
        payload: { terminalId: "trm_other", workspaceId: "ws_2", reason: "finished", title: "Other" },
      });
      // 3. Matching workspace terminal event
      emitSession({
        type: "terminal_attention_required",
        payload: { terminalId: "trm_1", workspaceId: "ws_1", reason: "needs_input", title: "Prompt" },
      });
    });

    const home = makeTempDir();
    const lines: string[] = [];
    const ac = new AbortController();
    const fakeStdout = Object.assign(new EventEmitter(), {
      write(chunk: string) {
        lines.push(chunk.trim());
        if (lines.length >= 2) ac.abort();
        return true;
      },
    });

    await streamEvents({
      home,
      host: url,
      workspace: "ws_1",
      format: "json",
      stdout: fakeStdout as unknown as NodeJS.WritableStream,
      signal: ac.signal,
    });

    expect(seenHello.sessionPermissions).toEqual(["workspace.read", "daemon.read"]);
    expect(lines).toHaveLength(2);
    const first = JSON.parse(lines[0]);
    const second = JSON.parse(lines[1]);
    expect(first.type).toBe("agent_attention_required");
    expect(first.workspace_id).toBe("ws_1");
    expect(second.type).toBe("terminal_attention_required");
    expect(second.terminal_id).toBe("trm_1");
  });

  test("shuts down cleanly when stdout closes or emits EPIPE", async () => {
    const { url } = await startMockEventsDaemon(({ emitSession }) => {
      emitSession({
        type: "status",
        payload: { status: "daemon_config_changed" },
      });
    });

    const home = makeTempDir();
    const lines: string[] = [];
    const fakeStdout = Object.assign(new EventEmitter(), {
      write(chunk: string) {
        lines.push(chunk.trim());
        setTimeout(() => {
          const err = Object.assign(new Error("broken pipe"), { code: "EPIPE" });
          this.emit("error", err);
        }, 10);
        return true;
      },
    });

    await streamEvents({
      home,
      host: url,
      type: "daemon",
      format: "text",
      stdout: fakeStdout as unknown as NodeJS.WritableStream,
    });

    expect(lines).toHaveLength(1);
    expect(lines[0]).toContain("[daemon] status.daemon_config_changed");
  });
});
