import { afterEach, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { EventEmitter } from "node:events";
import { mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import type { AddressInfo, Server, Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { help, parse, schema } from "./cli.ts";
import {
  buildWrappedCommand,
  classifyOrphanTerminal,
  decodeTerminalBinaryFrame,
  encodeTerminalBinaryFrame,
  expandKeyTokens,
  formatTermListText,
  loadTermMetaStore,
  renderTerminalSnapshot,
  resolveTerminalTarget,
  saveTermMetaStore,
  splitDetachByte,
  termAttach,
  termCapture,
  TERMINAL_STREAM_OPCODE,
  termKill,
  termList,
  termRun,
  termSend,
  termStorePath,
  termWait,
} from "./term.ts";
import type { DaemonTerminalInfo, TermMetaEntry } from "./term.ts";
import { WS_OPCODE, WsFrameParser } from "./ws-client.ts";

const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const tempDirs: string[] = [];
const openServers: Server[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "hexu-term-test-"));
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

function encodeServerFrame(opcode: number, payload: Uint8Array): Buffer {
  const len = payload.byteLength;
  const headerLen = len < 126 ? 2 : len < 65536 ? 4 : 10;
  const out = Buffer.allocUnsafe(headerLen + len);
  out[0] = 0x80 | (opcode & 0x0f);
  if (len < 126) {
    out[1] = len;
  } else if (len < 65536) {
    out[1] = 126;
    out.writeUInt16BE(len, 2);
  } else {
    out[1] = 127;
    out.writeUInt32BE(Math.floor(len / 0x100000000), 2);
    out.writeUInt32BE(len >>> 0, 6);
  }
  Buffer.from(payload.buffer, payload.byteOffset, payload.byteLength).copy(out, headerLen);
  return out;
}

interface MockDaemonState {
  terminals: DaemonTerminalInfo[];
  workspaces: Array<{ id: string }>;
  capturedLines: Record<string, string[]>;
  receivedInputs: Array<{ terminalId: string; data: string }>;
  receivedBinaryInputs: Array<{ slot: number; opcode: number; payload: Buffer }>;
  killedIds: string[];
  createCalls: Array<Record<string, unknown>>;
  captureCalls: Array<Record<string, unknown>>;
  onSubscribe?: (terminalId: string, slot: number, conn: MockConn, connectCount: number) => void;
}

interface MockConn {
  sendSession(msg: Record<string, unknown>): void;
  sendBinary(bytes: Uint8Array): void;
  drop(): void;
}

async function startMockTermDaemon(state: MockDaemonState): Promise<{ url: string; server: Server }> {
  let connectCount = 0;
  let nextId = 1;
  const server = createServer((socket: Socket) => {
    let handshakeDone = false;
    let buf = Buffer.alloc(0);
    const parser = new WsFrameParser();
    const myConnectNum = ++connectCount;

    const conn: MockConn = {
      sendSession(message) {
        if (!socket.destroyed) {
          socket.write(encodeServerFrame(WS_OPCODE.Text, Buffer.from(JSON.stringify({ type: "session", message }), "utf8")));
        }
      },
      sendBinary(bytes) {
        if (!socket.destroyed) socket.write(encodeServerFrame(WS_OPCODE.Binary, bytes));
      },
      drop() {
        socket.destroy();
      },
    };

    const handleFrames = (chunk: Buffer) => {
      for (const frame of parser.push(chunk)) {
        if (frame.opcode === WS_OPCODE.Ping) {
          if (!socket.destroyed) socket.write(encodeServerFrame(WS_OPCODE.Pong, frame.payload));
          continue;
        }
        if (frame.opcode === WS_OPCODE.Close) {
          socket.end();
          continue;
        }
        if (frame.opcode === WS_OPCODE.Binary) {
          const decoded = decodeTerminalBinaryFrame(new Uint8Array(frame.payload));
          if (decoded) {
            state.receivedBinaryInputs.push({
              slot: decoded.slot,
              opcode: decoded.opcode,
              payload: Buffer.from(decoded.payload),
            });
          }
          continue;
        }
        if (frame.opcode !== WS_OPCODE.Text) continue;
        const msg = JSON.parse(frame.payload.toString("utf8")) as Record<string, unknown>;
        if (msg.type === "hello") {
          conn.sendSession({
            type: "status",
            payload: { status: "server_info", serverId: "srv_term_mock", version: "0.23.0" },
          });
          continue;
        }
        if (msg.type !== "session" || !msg.message || typeof msg.message !== "object") continue;
        const inner = msg.message as Record<string, unknown>;
        const reqId = typeof inner.requestId === "string" ? inner.requestId : "";

        switch (inner.type) {
          case "list_terminals_request": {
            const wsFilter = typeof inner.workspaceId === "string" ? inner.workspaceId : undefined;
            const list = wsFilter
              ? state.terminals.filter((t) => t.workspaceId === wsFilter)
              : state.terminals;
            conn.sendSession({
              type: "list_terminals_response",
              payload: { requestId: reqId, terminals: list },
            });
            break;
          }
          case "fetch_workspaces_request": {
            conn.sendSession({
              type: "fetch_workspaces_response",
              payload: { requestId: reqId, workspaces: state.workspaces },
            });
            break;
          }
          case "open_project_request": {
            conn.sendSession({
              type: "open_project_response",
              payload: {
                requestId: reqId,
                workspace: { id: "ws_auto", workspaceDirectory: inner.cwd },
                error: null,
              },
            });
            break;
          }
          case "create_terminal_request": {
            state.createCalls.push(inner);
            const id = `trm_mock_${nextId++}`;
            const created: DaemonTerminalInfo = {
              id,
              name: typeof inner.name === "string" ? inner.name : `shell-${id}`,
              cwd: String(inner.cwd ?? "/tmp"),
              workspaceId: typeof inner.workspaceId === "string" ? inner.workspaceId : "ws_auto",
              createdAt: new Date().toISOString(),
              activity: { state: "working", changedAt: Date.now() },
            };
            state.terminals.push(created);
            conn.sendSession({
              type: "create_terminal_response",
              payload: { requestId: reqId, terminal: created, error: null },
            });
            break;
          }
          case "capture_terminal_request": {
            state.captureCalls.push(inner);
            const tid = String(inner.terminalId);
            const rawLines = state.capturedLines[tid] ?? [];
            const strip = inner.stripAnsi !== false;
            const processed = strip
              ? rawLines.map((l) => l.replace(/\x1b\[[0-9;]*m/g, ""))
              : rawLines;
            const start = typeof inner.start === "number" ? inner.start : 0;
            const sliced = start < 0 ? processed.slice(start) : processed.slice(start);
            conn.sendSession({
              type: "capture_terminal_response",
              payload: {
                requestId: reqId,
                terminalId: tid,
                lines: sliced,
                totalLines: processed.length,
              },
            });
            break;
          }
          case "terminal_input": {
            const m = inner.message as { type?: string; data?: string };
            if (m?.type === "input" && typeof m.data === "string") {
              state.receivedInputs.push({ terminalId: String(inner.terminalId), data: m.data });
            }
            break;
          }
          case "kill_terminal_request": {
            const tid = String(inner.terminalId);
            state.killedIds.push(tid);
            state.terminals = state.terminals.filter((t) => t.id !== tid);
            conn.sendSession({
              type: "kill_terminal_response",
              payload: { requestId: reqId, terminalId: tid, success: true },
            });
            break;
          }
          case "subscribe_terminal_request": {
            const tid = String(inner.terminalId);
            const slot = 3;
            conn.sendSession({
              type: "subscribe_terminal_response",
              payload: { requestId: reqId, terminalId: tid, slot, error: null },
            });
            state.onSubscribe?.(tid, slot, conn, myConnectNum);
            break;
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

describe("hexu term pure helpers", () => {
  test("resolveTerminalTarget matches exact ID, trm_ prefix, exact label, partial label, and flags ambiguity", () => {
    const items = [
      { id: "trm_alpha111", label: "build-web", name: "shell-1" },
      { id: "trm_alpha222", label: "build-api", name: "shell-2" },
      { id: "trm_beta999", label: "dev", name: "shell-3" },
    ];
    expect(resolveTerminalTarget("trm_beta999", items).match?.id).toBe("trm_beta999");
    expect(resolveTerminalTarget("beta", items).match?.id).toBe("trm_beta999");
    expect(resolveTerminalTarget("build-api", items).match?.id).toBe("trm_alpha222");
    expect(resolveTerminalTarget("web", items).match?.id).toBe("trm_alpha111");
    expect(resolveTerminalTarget("alpha", items).ambiguous).toHaveLength(2);
    expect(resolveTerminalTarget("build", items).ambiguous).toHaveLength(2);
    expect(resolveTerminalTarget("missing", items).match).toBeNull();
  });

  test("expandKeyTokens expands key tokens and respects literal mode", () => {
    expect(expandKeyTokens(["ls -la", "Enter"])).toBe("ls -la\r");
    expect(expandKeyTokens(["C-c"])).toBe("\x03");
    expect(expandKeyTokens(["echo", "hi", "Enter"])).toBe("echo hi\r");
    expect(expandKeyTokens(["Enter", "C-c"], true)).toBe("Enter C-c");
  });

  test("buildWrappedCommand wraps POSIX commands and single shell expressions cleanly", () => {
    expect(buildWrappedCommand([], "/tmp/x.exit", "linux")).toEqual({});
    expect(buildWrappedCommand(["echo", "hi"], null, "linux")).toEqual({ command: "echo", args: ["hi"] });
    const argvWrapped = buildWrappedCommand(["cargo", "test", "--release"], "/tmp/a.exit", "linux");
    expect(argvWrapped.command).toBe("/bin/sh");
    expect(argvWrapped.args?.[0]).toBe("-c");
    expect(argvWrapped.args?.slice(3)).toEqual(["/tmp/a.exit", "cargo", "test", "--release"]);

    const shellWrapped = buildWrappedCommand(["echo hi && exit 7"], "/tmp/b.exit", "linux");
    expect(shellWrapped.command).toBe("/bin/sh");
    expect(shellWrapped.args?.[3]).toBe("/tmp/b.exit");
    expect(shellWrapped.args?.[4]).toBe("echo hi && exit 7");
  });

  test("splitDetachByte and binary frame codec round-trip cleanly", () => {
    const plain = splitDetachByte(Buffer.from("hello"));
    expect(plain.detached).toBe(false);
    expect(Buffer.from(plain.before).toString("utf8")).toBe("hello");

    const withDetach = splitDetachByte(Buffer.from([0x61, 0x62, 0x1d, 0x63]));
    expect(withDetach.detached).toBe(true);
    expect(Buffer.from(withDetach.before).toString("utf8")).toBe("ab");

    const frame = encodeTerminalBinaryFrame(TERMINAL_STREAM_OPCODE.Output, 5, "ok");
    const decoded = decodeTerminalBinaryFrame(frame);
    expect(decoded?.opcode).toBe(TERMINAL_STREAM_OPCODE.Output);
    expect(decoded?.slot).toBe(5);
    expect(Buffer.from(decoded!.payload).toString("utf8")).toBe("ok");

    const snap = renderTerminalSnapshot(
      Buffer.from(
        JSON.stringify({
          scrollback: [[{ char: "a" }, { char: " " }]],
          grid: [[{ char: "b" }, { char: "c" }], [{ char: " " }]],
        }),
      ),
    );
    expect(snap).toBe("a\r\nbc\r\n");
  });

  test("classifyOrphanTerminal detects dead_client, detached, missing_workspace, daemon_orphaned and protects scripts/live clients", () => {
    const baseMeta = (overrides: Partial<TermMetaEntry>): TermMetaEntry => ({
      id: "trm_1",
      label: "dev",
      workspaceId: "ws_1",
      cwd: "/tmp",
      command: null,
      exitFile: null,
      status: "running",
      exitCode: null,
      createdAt: new Date().toISOString(),
      finishedAt: null,
      attachedPid: null,
      attachedAt: null,
      detachedAt: null,
      createdByHexu: true,
      ...overrides,
    });

    // Scripts are never reaped
    expect(
      classifyOrphanTerminal({ id: "trm_s", name: "dev-srv", cwd: "/tmp", isScript: true, orphaned: true }, undefined, null),
    ).toBeNull();

    // Live attached client is protected
    expect(
      classifyOrphanTerminal(
        { id: "trm_live", name: "dev", cwd: "/tmp", workspaceId: "ws_1" },
        baseMeta({ attachedPid: 12345 }),
        new Set(["ws_1"]),
        (pid) => pid === 12345,
      ),
    ).toBeNull();

    // Dead attached client -> dead_client
    expect(
      classifyOrphanTerminal(
        { id: "trm_dead", name: "dev", cwd: "/tmp", workspaceId: "ws_1" },
        baseMeta({ attachedPid: 99999 }),
        new Set(["ws_1"]),
        () => false,
      ),
    ).toBe("dead_client");

    // Explicitly detached -> detached
    expect(
      classifyOrphanTerminal(
        { id: "trm_det", name: "dev", cwd: "/tmp", workspaceId: "ws_1" },
        baseMeta({ detachedAt: new Date().toISOString() }),
        new Set(["ws_1"]),
      ),
    ).toBe("detached");

    // Missing workspace -> missing_workspace
    expect(
      classifyOrphanTerminal(
        { id: "trm_ws", name: "dev", cwd: "/tmp", workspaceId: "ws_gone" },
        undefined,
        new Set(["ws_1"]),
      ),
    ).toBe("missing_workspace");

    // Daemon reported subscriberCount === 0 -> daemon_orphaned
    expect(
      classifyOrphanTerminal(
        { id: "trm_unsub", name: "dev", cwd: "/tmp", subscriberCount: 0 },
        undefined,
        null,
      ),
    ).toBe("daemon_orphaned");
  });

  test("metadata store writes mode 0600 and preserves newer store versions untouched", () => {
    const home = makeTempDir();
    saveTermMetaStore(home, {
      version: 1,
      terminals: {
        trm_1: {
          id: "trm_1",
          label: "build",
          workspaceId: "ws_1",
          cwd: "/tmp",
          command: "echo hi",
          exitFile: null,
          status: "running",
          exitCode: null,
          createdAt: "2026-12-30T00:00:00.000Z",
          finishedAt: null,
          attachedPid: null,
          attachedAt: null,
          detachedAt: null,
          createdByHexu: true,
        },
      },
    });
    if (process.platform !== "win32") {
      expect(statSync(termStorePath(home)).mode & 0o777).toBe(0o600);
    }
    expect(loadTermMetaStore(home).terminals.trm_1?.label).toBe("build");

    // Newer version must not be overwritten
    writeFileSync(termStorePath(home), JSON.stringify({ version: 99, terminals: { future: { id: "future" } } }));
    const loaded = loadTermMetaStore(home);
    expect(loaded.version).toBe(99);
    saveTermMetaStore(home, loaded);
    expect(loadTermMetaStore(home).version).toBe(99);
  });

  test("CLI parsing and schema expose all hexu term commands cleanly", () => {
    const listInv = parse(["term", "list", "--workspace", "ws_1", "--json"]);
    expect(listInv.command).toBe("term list");
    expect(listInv.args.workspace).toBe("ws_1");

    // Child flags after command name or `--` must not be parsed as hexu flags
    const runInv = parse(["term", "run", "--label", "ci", "--cwd", "/app", "--", "cargo", "test", "--release", "--json"]);
    expect(runInv.command).toBe("term run");
    expect(runInv.args.label).toBe("ci");
    expect(runInv.args.cwd).toBe("/app");
    expect(runInv.words).toEqual(["cargo", "test", "--release", "--json"]);

    const runNoDashInv = parse(["term", "run", "--label", "quick", "echo", "-n", "hello"]);
    expect(runNoDashInv.command).toBe("term run");
    expect(runNoDashInv.args.label).toBe("quick");
    expect(runNoDashInv.words).toEqual(["echo", "-n", "hello"]);

    const waitInv = parse(["term", "wait", "ci", "--timeout", "12.5"]);
    expect(waitInv.command).toBe("term wait");
    expect(waitInv.args.target).toBe("ci");
    expect(waitInv.args.timeout).toBe("12.5");
    expect(() => parse(["term", "wait", "ci", "--timeout", "0"])).toThrow();
    expect(() => parse(["term", "wait", "ci", "--timeout", "abc"])).toThrow();

    const capInv = parse(["term", "capture", "ci", "--lines", "40", "--raw"]);
    expect(capInv.command).toBe("term capture");
    expect(capInv.args.lines).toBe("40");
    expect(capInv.args.raw).toBe("true");

    const sendInv = parse(["term", "send", "ci", "ls -la", "Enter", "--literal"]);
    expect(sendInv.command).toBe("term send");
    expect(sendInv.args.target).toBe("ci");
    expect(sendInv.words).toEqual(["ls -la", "Enter"]);
    expect(sendInv.args.literal).toBe("true");

    const attachInv = parse(["term", "attach", "ci"]);
    expect(attachInv.command).toBe("term attach");
    expect(attachInv.args.target).toBe("ci");

    const killOrphansInv = parse(["term", "kill", "--orphans", "--dry-run"]);
    expect(killOrphansInv.command).toBe("term kill");
    expect(killOrphansInv.args.orphans).toBe("true");
    expect(killOrphansInv.args["dry-run"]).toBe("true");

    const termSchema = schema(["term"]) as { commands: Array<{ name: string }> };
    const names = termSchema.commands.map((c) => c.name);
    expect(names).toEqual([
      "term list",
      "term run",
      "term wait",
      "term capture",
      "term send",
      "term attach",
      "term kill",
    ]);
    expect(help(["term"], "/tmp")).toContain("hexu term attach");
    expect(formatTermListText([])).toBe("no active terminals");
  });
});

describe("hexu term end-to-end against mock Paseo daemon", () => {
  test("run, list, capture, send, wait (live + fast-exited + timeout), and kill", async () => {
    const home = makeTempDir();
    const state: MockDaemonState = {
      terminals: [],
      workspaces: [{ id: "ws_auto" }],
      capturedLines: {},
      receivedInputs: [],
      receivedBinaryInputs: [],
      killedIds: [],
      createCalls: [],
      captureCalls: [],
    };
    const { url } = await startMockTermDaemon(state);

    // 1. Run a labeled command
    const ran = await termRun({
      home,
      host: url,
      label: "build-job",
      cwd: home,
      command: ["echo", "hello"],
    });
    expect(ran.id).toBe("trm_mock_1");
    expect(ran.label).toBe("build-job");
    expect(ran.workspace_id).toBe("ws_auto");
    expect(state.createCalls).toHaveLength(1);
    expect(state.createCalls[0].name).toBe("build-job");

    // 2. List terminals shows merged label and command
    const listed = await termList({ home, host: url });
    expect(listed.items).toHaveLength(1);
    expect(listed.items[0]).toMatchObject({
      id: "trm_mock_1",
      label: "build-job",
      status: "running",
      command: "echo hello",
    });

    // 3. Capture strips ANSI by default and preserves ANSI with --raw + --lines
    state.capturedLines["trm_mock_1"] = ["\x1b[32mline1\x1b[0m", "\x1b[31mline2\x1b[0m", "line3"];
    const cleanCap = await termCapture({ home, host: url, target: "build-job", lines: 2 });
    expect(cleanCap.lines).toEqual(["line2", "line3"]);
    expect(cleanCap.raw).toBe(false);

    const rawCap = await termCapture({ home, host: url, target: "build-job", lines: 2, raw: true });
    expect(rawCap.lines).toEqual(["\x1b[31mline2\x1b[0m", "line3"]);
    expect(rawCap.raw).toBe(true);

    // 4. Send expands key tokens
    const sent = await termSend({ home, host: url, target: "build-job", text: ["ls", "Enter"] });
    expect(sent.id).toBe("trm_mock_1");
    expect(state.receivedInputs).toEqual([{ terminalId: "trm_mock_1", data: "ls\r" }]);

    // 5. Wait receives live exit and reads wrapper exit code file
    const storedBeforeWait = loadTermMetaStore(home).terminals["trm_mock_1"];
    expect(storedBeforeWait?.exitFile).toBeTruthy();
    state.onSubscribe = (tid, _slot, conn) => {
      setTimeout(() => {
        writeFileSync(storedBeforeWait!.exitFile!, "42\n");
        state.terminals = state.terminals.filter((t) => t.id !== tid);
        conn.sendSession({ type: "terminal_stream_exit", payload: { terminalId: tid } });
      }, 25);
    };
    const waited = await termWait({ home, host: url, target: "build-job", timeoutSec: 5 });
    expect(waited.exit_code).toBe(42);
    expect(waited.status).toBe("exited");

    // 6. Waiting again on already-finished command immediately returns stored exit code 42
    const waitedAgain = await termWait({ home, host: url, target: "build-job" });
    expect(waitedAgain.exit_code).toBe(42);

    // 7. Timeout error when terminal does not finish in time
    const slow = await termRun({ home, host: url, label: "slow-job", cwd: home, command: ["sleep", "10"] });
    state.onSubscribe = () => {
      // Never exit
    };
    await expect(termWait({ home, host: url, target: slow.id, timeoutSec: 0.08 })).rejects.toThrow("timed out");

    // 8. Single kill removes terminal
    const killed = await termKill({ home, host: url, target: "slow-job" });
    expect(killed).toEqual({ id: slow.id, label: "slow-job", killed: true });
    expect(state.killedIds).toContain(slow.id);
  });

  test("term kill --orphans lists with --dry-run and reaps only orphaned detached terminals", async () => {
    const home = makeTempDir();
    const state: MockDaemonState = {
      terminals: [
        { id: "trm_dead", name: "dead-attach", cwd: "/tmp", workspaceId: "ws_live" },
        { id: "trm_detached", name: "detached-dev", cwd: "/tmp", workspaceId: "ws_live" },
        { id: "trm_missing_ws", name: "stale-ws", cwd: "/tmp", workspaceId: "ws_deleted" },
        { id: "trm_daemon_orph", name: "unattached", cwd: "/tmp", workspaceId: "ws_live", subscriberCount: 0 },
        { id: "trm_active", name: "live-attach", cwd: "/tmp", workspaceId: "ws_live" },
        { id: "trm_script", name: "dev-server", cwd: "/tmp", workspaceId: "ws_live", isScript: true, orphaned: true },
      ],
      workspaces: [{ id: "ws_live" }],
      capturedLines: {},
      receivedInputs: [],
      receivedBinaryInputs: [],
      killedIds: [],
      createCalls: [],
      captureCalls: [],
    };
    saveTermMetaStore(home, {
      version: 1,
      terminals: {
        trm_dead: {
          id: "trm_dead",
          label: "dead-attach",
          workspaceId: "ws_live",
          cwd: "/tmp",
          command: null,
          exitFile: null,
          status: "running",
          exitCode: null,
          createdAt: "2026-12-30T00:00:00.000Z",
          finishedAt: null,
          attachedPid: 999_999_999,
          attachedAt: "2026-12-30T00:00:00.000Z",
          detachedAt: null,
          createdByHexu: true,
        },
        trm_detached: {
          id: "trm_detached",
          label: "detached-dev",
          workspaceId: "ws_live",
          cwd: "/tmp",
          command: null,
          exitFile: null,
          status: "running",
          exitCode: null,
          createdAt: "2026-12-30T00:00:00.000Z",
          finishedAt: null,
          attachedPid: null,
          attachedAt: null,
          detachedAt: "2026-12-30T00:01:00.000Z",
          createdByHexu: true,
        },
        trm_active: {
          id: "trm_active",
          label: "live-attach",
          workspaceId: "ws_live",
          cwd: "/tmp",
          command: null,
          exitFile: null,
          status: "running",
          exitCode: null,
          createdAt: "2026-12-30T00:00:00.000Z",
          finishedAt: null,
          attachedPid: process.pid,
          attachedAt: "2026-12-30T00:00:00.000Z",
          detachedAt: null,
          createdByHexu: true,
        },
      },
    });

    const { url } = await startMockTermDaemon(state);

    // Dry run lists all 4 orphans without killing any
    const preview = await termKill({ home, host: url, orphans: true, dryRun: true });
    expect("orphans" in preview && preview.dry_run).toBe(true);
    if ("items" in preview) {
      expect(preview.killed_count).toBe(0);
      expect(preview.items.map((i) => `${i.id}:${i.reason}`)).toEqual([
        "trm_dead:dead_client",
        "trm_detached:detached",
        "trm_missing_ws:missing_workspace",
        "trm_daemon_orph:daemon_orphaned",
      ]);
    }
    expect(state.killedIds).toEqual([]);

    // Actual reap kills the 4 orphans and preserves trm_active and trm_script
    const reaped = await termKill({ home, host: url, orphans: true });
    if ("items" in reaped) {
      expect(reaped.killed_count).toBe(4);
    }
    expect(state.killedIds.sort()).toEqual(["trm_daemon_orph", "trm_dead", "trm_detached", "trm_missing_ws"]);
    expect(state.terminals.map((t) => t.id).sort()).toEqual(["trm_active", "trm_script"]);
  });

  test("term attach streams output, forwards input and resize, detaches cleanly on Ctrl-], and reconnects on drop", async () => {
    const home = makeTempDir();
    const state: MockDaemonState = {
      terminals: [{ id: "trm_et", name: "persistent-shell", cwd: "/tmp", workspaceId: "ws_1" }],
      workspaces: [{ id: "ws_1" }],
      capturedLines: {},
      receivedInputs: [],
      receivedBinaryInputs: [],
      killedIds: [],
      createCalls: [],
      captureCalls: [],
      onSubscribe: (_tid, slot, conn, connectNum) => {
        if (connectNum === 1) {
          conn.sendBinary(encodeTerminalBinaryFrame(TERMINAL_STREAM_OPCODE.Restore, slot, "welcome\r\n"));
          // Simulate transient daemon disconnect / restart right after initial output
          setTimeout(() => conn.drop(), 30);
        } else {
          conn.sendBinary(encodeTerminalBinaryFrame(TERMINAL_STREAM_OPCODE.Output, slot, "reconnected!\r\n"));
        }
      },
    };
    const { url } = await startMockTermDaemon(state);

    const fakeStdin = Object.assign(new EventEmitter(), {
      isTTY: true,
      rawModes: [] as boolean[],
      setRawMode(mode: boolean) {
        this.rawModes.push(mode);
      },
      resume() {},
      pause() {},
    });
    const written: string[] = [];
    const fakeStdout = Object.assign(new EventEmitter(), {
      isTTY: true,
      columns: 100,
      rows: 30,
      write(chunk: Buffer | string) {
        written.push(typeof chunk === "string" ? chunk : chunk.toString("utf8"));
        return true;
      },
    });

    const attachPromise = termAttach({
      home,
      host: url,
      target: "persistent-shell",
      stdin: fakeStdin as unknown as NodeJS.ReadableStream,
      stdout: fakeStdout as unknown as NodeJS.WritableStream,
      reconnectMaxMs: 5_000,
    });

    // Wait for reconnect + output, then send resize, input, and Ctrl-] detach
    await new Promise((r) => setTimeout(r, 450));
    fakeStdout.columns = 120;
    fakeStdout.rows = 40;
    fakeStdout.emit("resize");
    fakeStdin.emit("data", Buffer.from("echo ok\r"));
    await new Promise((r) => setTimeout(r, 30));
    fakeStdin.emit("data", Buffer.from([0x1d])); // Ctrl-]

    const res = await attachPromise;
    expect(res.id).toBe("trm_et");
    expect(res.detached).toBe(true);
    expect(res.reconnects).toBeGreaterThanOrEqual(1);
    expect(written.join("")).toContain("welcome");
    expect(written.join("")).toContain("reconnected!");
    // Raw mode enabled then restored
    expect(fakeStdin.rawModes).toEqual([true, false]);
    // Binary input and resize frames forwarded
    expect(
      state.receivedBinaryInputs.some(
        (f) => f.opcode === TERMINAL_STREAM_OPCODE.Input && f.payload.toString("utf8") === "echo ok\r",
      ),
    ).toBe(true);
    expect(
      state.receivedBinaryInputs.some(
        (f) => f.opcode === TERMINAL_STREAM_OPCODE.Resize && f.payload.toString("utf8").includes('"cols":120'),
      ),
    ).toBe(true);
    // Store marked detached and cleared attachedPid
    const meta = loadTermMetaStore(home).terminals["trm_et"];
    expect(meta?.attachedPid).toBeNull();
    expect(meta?.detachedAt).toBeTruthy();
  });
});
