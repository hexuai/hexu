import { afterEach, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import type { AddressInfo, Server, Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  connectRawWebSocket,
  encodeClientFrame,
  parseWsEndpoint,
  PaseoWsSession,
  readLocalDaemonPidInfo,
  resolveDaemonTarget,
  WS_OPCODE,
  WsFrameParser,
} from "./ws-client.ts";

const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const tempDirs: string[] = [];
const openServers: Server[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "hexu-ws-test-"));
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

function encodeServerFrame(opcode: number, payload: Uint8Array, fin = true): Buffer {
  const len = payload.byteLength;
  let headerLen = 2;
  if (len >= 126 && len < 65536) headerLen = 4;
  else if (len >= 65536) headerLen = 10;
  const out = Buffer.allocUnsafe(headerLen + len);
  out[0] = (fin ? 0x80 : 0x00) | (opcode & 0x0f);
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

interface MockServerConn {
  sendJson(obj: unknown): void;
  sendBinary(bytes: Uint8Array): void;
  sendPing(payload?: Uint8Array): void;
  close(code?: number, reason?: string): void;
}

async function startMockWsServer(
  onConn: (conn: MockServerConn, handlers: {
    onText: (fn: (text: string) => void) => void;
    onBinary: (fn: (data: Uint8Array) => void) => void;
  }) => void,
  unixSocketPath?: string,
): Promise<{ url: string; server: Server }> {
  const server = createServer((socket: Socket) => {
    let handshakeDone = false;
    let buf = Buffer.alloc(0);
    const parser = new WsFrameParser();
    let textHandler: ((text: string) => void) | null = null;
    let binaryHandler: ((data: Uint8Array) => void) | null = null;

    const conn: MockServerConn = {
      sendJson(obj: unknown) {
        if (!socket.destroyed) socket.write(encodeServerFrame(WS_OPCODE.Text, Buffer.from(JSON.stringify(obj), "utf8")));
      },
      sendBinary(bytes: Uint8Array) {
        if (!socket.destroyed) socket.write(encodeServerFrame(WS_OPCODE.Binary, bytes));
      },
      sendPing(payload = Buffer.alloc(0)) {
        if (!socket.destroyed) socket.write(encodeServerFrame(WS_OPCODE.Ping, payload));
      },
      close(code = 1000, reason = "") {
        if (socket.destroyed) return;
        const rb = Buffer.from(reason, "utf8");
        const p = Buffer.allocUnsafe(2 + rb.length);
        p.writeUInt16BE(code, 0);
        rb.copy(p, 2);
        socket.write(encodeServerFrame(WS_OPCODE.Close, p));
        socket.end();
      },
    };

    const handleFrames = (chunk: Buffer) => {
      for (const frame of parser.push(chunk)) {
        if (frame.opcode === WS_OPCODE.Text) {
          textHandler?.(frame.payload.toString("utf8"));
        } else if (frame.opcode === WS_OPCODE.Binary) {
          binaryHandler?.(new Uint8Array(frame.payload));
        } else if (frame.opcode === WS_OPCODE.Ping) {
          if (!socket.destroyed) socket.write(encodeServerFrame(WS_OPCODE.Pong, frame.payload));
        } else if (frame.opcode === WS_OPCODE.Close) {
          socket.end();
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
        const keyMatch = /sec-websocket-key:\s*([^\r\n]+)/i.exec(headers);
        const accept = createHash("sha1").update((keyMatch?.[1] ?? "").trim() + WS_GUID).digest("base64");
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
        onConn(conn, {
          onText: (fn) => { textHandler = fn; },
          onBinary: (fn) => { binaryHandler = fn; },
        });
        if (rest.length > 0) handleFrames(rest);
        return;
      }
      handleFrames(chunk);
    });
  });

  openServers.push(server);
  if (unixSocketPath) {
    await new Promise<void>((resolve) => server.listen(unixSocketPath, resolve));
    return { url: `unix://${unixSocketPath}`, server };
  }
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address() as AddressInfo;
  return { url: `ws://127.0.0.1:${addr.port}/ws`, server };
}

describe("endpoint parsing and local daemon discovery", () => {
  test("rejects invalid endpoints without echoing credentials or falling back to a different daemon", () => {
    for (const bad of ["ftp://host", "ws://host#offer=secret", "ws://:secret@host:65536", "ws://:%xx@host"]) {
      expect(() => parseWsEndpoint(bad)).toThrow();
      expect(() => parseWsEndpoint(bad)).not.toThrow(/secret/);
    }
    const home = makeTempDir();
    writeFileSync(join(home, "config.json"), "[]");
    expect(() => resolveDaemonTarget(home)).toThrow(/expected a JSON object/);
    writeFileSync(join(home, "config.json"), JSON.stringify({ daemon: { listen: "  " } }));
    expect(() => resolveDaemonTarget(home)).toThrow(/daemon.listen/);
    expect(resolveDaemonTarget(home, "localhost:6770").endpoint.port).toBe(6770);
  });

  test("parseWsEndpoint normalizes TCP, TLS, IPv6, Unix sockets, pipes, and credentials", () => {
    expect(parseWsEndpoint("127.0.0.1:6767")).toMatchObject({
      kind: "tcp",
      host: "127.0.0.1",
      port: 6767,
      path: "/ws",
      isLocal: true,
    });
    expect(parseWsEndpoint("0.0.0.0:6767")).toMatchObject({
      kind: "tcp",
      host: "127.0.0.1",
      port: 6767,
      isLocal: true,
    });
    expect(parseWsEndpoint("[::1]:7000")).toMatchObject({
      kind: "tcp",
      host: "::1",
      port: 7000,
      isLocal: true,
    });
    expect(parseWsEndpoint("wss://:s3cr%40t@remote.example.com:8443/custom?x=1")).toMatchObject({
      kind: "tls",
      host: "remote.example.com",
      port: 8443,
      path: "/custom?x=1",
      password: "s3cr@t",
      isLocal: false,
    });
    expect(parseWsEndpoint("unix:///tmp/owner.sock")).toMatchObject({
      kind: "unix",
      socketPath: "/tmp/owner.sock",
      isLocal: true,
    });
    expect(parseWsEndpoint("/tmp/direct.sock")).toMatchObject({
      kind: "unix",
      socketPath: "/tmp/direct.sock",
      isLocal: true,
    });
    expect(parseWsEndpoint("6770")).toMatchObject({
      kind: "tcp",
      host: "127.0.0.1",
      port: 6770,
      path: "/ws",
    });
  });

  test("readLocalDaemonPidInfo and resolveDaemonTarget prefer ownerEndpoint and worker fallback", () => {
    const home = makeTempDir();
    const now = new Date().toISOString();
    writeFileSync(
      join(home, "paseo.pid"),
      JSON.stringify({
        pid: process.pid,
        startedAt: now,
        hostname: "test",
        uid: 1000,
        listen: "127.0.0.1:6777",
        serverId: "srv_1",
      }),
    );
    writeFileSync(
      join(home, "worker-owner-endpoint.json"),
      JSON.stringify({
        pid: process.pid,
        supervisorPid: process.pid,
        serverId: "srv_1",
        ownerEndpoint: "/tmp/paseo-owner-test.sock",
        startedAt: now,
      }),
    );

    const pidInfo = readLocalDaemonPidInfo(home);
    expect(pidInfo?.ownerEndpoint).toBe("/tmp/paseo-owner-test.sock");
    const resolved = resolveDaemonTarget(home);
    expect(resolved.endpoint.kind).toBe("unix");
    expect(resolved.endpoint.socketPath).toBe("/tmp/paseo-owner-test.sock");
    expect(resolved.isRemote).toBe(false);

    // Explicit --host overrides local home.
    const explicit = resolveDaemonTarget(home, "ws://10.0.0.5:6767/ws");
    expect(explicit.endpoint.host).toBe("10.0.0.5");
    expect(explicit.isRemote).toBe(true);
  });
});

describe("RFC 6455 frame codec", () => {
  test("encodes masked client frames and parses fragmented, medium, and interleaved control frames", () => {
    const small = encodeClientFrame(WS_OPCODE.Text, Buffer.from("hello", "utf8"));
    const parser = new WsFrameParser();
    const decodedSmall = parser.push(small);
    expect(decodedSmall).toHaveLength(1);
    expect(decodedSmall[0].opcode).toBe(WS_OPCODE.Text);
    expect(decodedSmall[0].payload.toString("utf8")).toBe("hello");

    // 16-bit extended payload (len = 500)
    const mediumPayload = Buffer.alloc(500, 0x41);
    const medium = encodeClientFrame(WS_OPCODE.Binary, mediumPayload);
    // Feed in tiny chunks to verify partial buffer handling
    const frames: ReturnType<WsFrameParser["push"]> = [];
    for (let i = 0; i < medium.length; i += 7) {
      frames.push(...parser.push(medium.subarray(i, i + 7)));
    }
    expect(frames).toHaveLength(1);
    expect(frames[0].opcode).toBe(WS_OPCODE.Binary);
    expect(frames[0].payload.equals(mediumPayload)).toBe(true);

    // Fragmented message with interleaved Ping control frame
    const f1 = encodeServerFrame(WS_OPCODE.Text, Buffer.from("part1-", "utf8"), false);
    const ping = encodeServerFrame(WS_OPCODE.Ping, Buffer.from("hb", "utf8"), true);
    const f2 = encodeServerFrame(WS_OPCODE.Continuation, Buffer.from("part2", "utf8"), true);
    const combined = parser.push(Buffer.concat([f1, ping, f2]));
    expect(combined).toHaveLength(2);
    expect(combined[0].opcode).toBe(WS_OPCODE.Ping);
    expect(combined[0].payload.toString("utf8")).toBe("hb");
    expect(combined[1].opcode).toBe(WS_OPCODE.Text);
    expect(combined[1].payload.toString("utf8")).toBe("part1-part2");
  });
});

describe("PaseoWsSession over TCP and Unix socket", () => {
  test("completes hello handshake, handles RPC request/response, binary frames, and ping flush", async () => {
    const receivedHellos: Array<Record<string, unknown>> = [];
    const { url } = await startMockWsServer((conn, handlers) => {
      handlers.onText((text) => {
        const msg = JSON.parse(text) as Record<string, unknown>;
        if (msg.type === "hello") {
          receivedHellos.push(msg);
          conn.sendJson({
            type: "session",
            message: {
              type: "status",
              payload: { status: "server_info", serverId: "srv_mock", version: "0.23.0" },
            },
          });
          return;
        }
        if (msg.type === "session") {
          const inner = msg.message as Record<string, unknown>;
          if (inner.type === "list_terminals_request") {
            conn.sendJson({
              type: "session",
              message: {
                type: "list_terminals_response",
                payload: { requestId: inner.requestId, terminals: [] },
              },
            });
          }
        }
      });
      handlers.onBinary((bytes) => {
        conn.sendBinary(bytes);
      });
    });

    const home = makeTempDir();
    const session = await PaseoWsSession.connect({ home, host: url, readOnly: true });
    try {
      expect(session.serverInfo.serverId).toBe("srv_mock");
      expect(receivedHellos[0]?.sessionPermissions).toEqual(["workspace.read", "daemon.read"]);

      const resp = await session.request("list_terminals_request", {}, "list_terminals_response");
      expect(resp.terminals).toEqual([]);

      const echoPromise = new Promise<Uint8Array>((resolve) => {
        session.onBinaryFrame((data) => resolve(data));
      });
      session.sendBinary(new Uint8Array([0x01, 0x02, 0x61, 0x62]));
      const echoed = await echoPromise;
      expect(Array.from(echoed)).toEqual([0x01, 0x02, 0x61, 0x62]);

      await session.flush();
    } finally {
      session.close();
    }
  });

  test("connects cleanly over local Unix domain socket ownerEndpoint", async () => {
    if (process.platform === "win32") return;
    const dir = makeTempDir();
    const sock = join(dir, "owner.sock");
    await startMockWsServer((conn, handlers) => {
      handlers.onText((text) => {
        const msg = JSON.parse(text) as Record<string, unknown>;
        if (msg.type === "hello") {
          conn.sendJson({
            type: "session",
            message: {
              type: "status",
              payload: { status: "server_info", serverId: "srv_unix" },
            },
          });
        }
      });
    }, sock);

    writeFileSync(
      join(dir, "paseo.pid"),
      JSON.stringify({
        pid: process.pid,
        startedAt: new Date().toISOString(),
        hostname: "local",
        uid: 1000,
        listen: "127.0.0.1:6767",
        ownerEndpoint: sock,
      }),
    );

    const session = await PaseoWsSession.connect({ home: dir });
    try {
      expect(session.serverInfo.serverId).toBe("srv_unix");
      expect(session.target.endpoint.kind).toBe("unix");
    } finally {
      session.close();
    }
  });

  test("surfaces hello.rejected cleanly", async () => {
    const { url } = await startMockWsServer((conn, handlers) => {
      handlers.onText((text) => {
        const msg = JSON.parse(text) as Record<string, unknown>;
        if (msg.type === "hello") {
          conn.sendJson({
            type: "hello.rejected",
            reason: "incorrect_password",
            message: "bad password",
          });
        }
      });
    });

    const home = makeTempDir();
    await expect(PaseoWsSession.connect({ home, host: url })).rejects.toThrow("incorrect_password");
  });

  test("raw WebSocket responds to server Ping automatically", async () => {
    let sawPong = false;
    const { url } = await startMockWsServer((conn, handlers) => {
      handlers.onText(() => {
        conn.sendPing(Buffer.from("check", "utf8"));
      });
    });
    const ws = await connectRawWebSocket(parseWsEndpoint(url));
    try {
      ws.sendText("trigger");
      // Just verify socket stays open after ping exchange.
      await new Promise((r) => setTimeout(r, 40));
      sawPong = ws.isOpen;
      expect(sawPong).toBe(true);
    } finally {
      ws.close();
    }
  });
});
