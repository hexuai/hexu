// Lightweight, zero-dependency, Porffor-compatible RFC 6455 WebSocket and Paseo session client.
// Supports Unix domain sockets / Windows named pipes (daemon ownerEndpoint), TCP ws://, and TLS wss://.
import { createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { connect as netConnect } from "node:net";
import type { Socket } from "node:net";
import { hostname, uptime } from "node:os";
import { join } from "node:path";
import { connect as tlsConnect } from "node:tls";
import type { TLSSocket } from "node:tls";
import { daemonConfig } from "./diagnostics.ts";
import { fail } from "./errors.ts";

const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const LEGACY_LOCAL_CREDENTIAL_PATTERN = /^[A-Za-z0-9_-]{43}$/;
const BOOT_TOLERANCE_MS = 5_000;
const DEFAULT_CONNECT_TIMEOUT_MS = 10_000;
const DEFAULT_REQUEST_TIMEOUT_MS = 15_000;

export const WS_OPCODE = {
  Continuation: 0x0,
  Text: 0x1,
  Binary: 0x2,
  Close: 0x8,
  Ping: 0x9,
  Pong: 0xa,
} as const;

export interface ParsedWsEndpoint {
  kind: "unix" | "tcp" | "tls";
  socketPath?: string;
  host: string;
  port: number;
  path: string;
  display: string;
  password?: string;
  isLocal: boolean;
}

export interface DaemonPidInfo {
  pid: number;
  startedAt: string;
  listen: string | null;
  ownerEndpoint?: string;
  serverId?: string | null;
  bootId?: string;
}

export interface ResolvedDaemonTarget {
  endpoint: ParsedWsEndpoint;
  home: string;
  password?: string;
  legacyLocalCredential?: string;
  isRemote: boolean;
}

function isPidAlive(pid: number): boolean {
  if (!Number.isSafeInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as { code?: string })?.code === "EPERM";
  }
}

function currentBootId(): string | null {
  if (process.platform !== "linux") return null;
  try {
    return readFileSync("/proc/sys/kernel/random/boot_id", "utf8").trim() || null;
  } catch {
    return null;
  }
}

function isCurrentBoot(startedAt: string, bootId?: string): boolean {
  const localBoot = currentBootId();
  if (bootId && localBoot) return bootId === localBoot;
  const ms = Date.parse(startedAt);
  if (!Number.isFinite(ms)) return true;
  return ms >= Date.now() - uptime() * 1000 - BOOT_TOLERANCE_MS;
}

/** Reads and validates `<home>/paseo.pid`, completing ownerEndpoint from worker-owner-endpoint.json if needed. */
export function readLocalDaemonPidInfo(home: string): DaemonPidInfo | null {
  let raw: string;
  try {
    raw = readFileSync(join(home, "paseo.pid"), "utf8");
  } catch {
    return null;
  }
  let parsed: Record<string, unknown>;
  try {
    const obj = JSON.parse(raw);
    if (!obj || typeof obj !== "object" || Array.isArray(obj)) return null;
    parsed = obj as Record<string, unknown>;
  } catch {
    return null;
  }
  const pid = parsed.pid;
  const startedAt = parsed.startedAt;
  if (typeof pid !== "number" || !Number.isSafeInteger(pid) || pid <= 0) return null;
  if (typeof startedAt !== "string") return null;
  const bootId = typeof parsed.bootId === "string" ? parsed.bootId : undefined;
  if (!isCurrentBoot(startedAt, bootId) || !isPidAlive(pid)) return null;

  let ownerEndpoint = typeof parsed.ownerEndpoint === "string" && parsed.ownerEndpoint.length > 0
    ? parsed.ownerEndpoint
    : undefined;
  const listen = typeof parsed.listen === "string" && parsed.listen.length > 0 ? parsed.listen : null;
  const serverId = typeof parsed.serverId === "string" ? parsed.serverId : null;

  if (!ownerEndpoint && listen && serverId) {
    try {
      const workerRaw = readFileSync(join(home, "worker-owner-endpoint.json"), "utf8");
      const worker = JSON.parse(workerRaw) as Record<string, unknown>;
      if (
        typeof worker.pid === "number" &&
        worker.supervisorPid === pid &&
        worker.serverId === serverId &&
        typeof worker.ownerEndpoint === "string" &&
        typeof worker.startedAt === "string" &&
        isCurrentBoot(worker.startedAt, typeof worker.bootId === "string" ? worker.bootId : undefined) &&
        isPidAlive(worker.pid)
      ) {
        ownerEndpoint = worker.ownerEndpoint;
      }
    } catch {
      // Optional worker owner endpoint file absent or unreadable.
    }
  }

  return { pid, startedAt, listen, ownerEndpoint, serverId, bootId };
}

function readLegacyLocalCredential(home: string): string | undefined {
  try {
    const token = readFileSync(join(home, "local-credential"), "utf8").trim();
    return LEGACY_LOCAL_CREDENTIAL_PATTERN.test(token) ? token : undefined;
  } catch {
    return undefined;
  }
}

function isLoopbackHost(host: string): boolean {
  const lower = host.toLowerCase().replace(/^\[|\]$/g, "");
  return lower === "localhost" || lower === "127.0.0.1" || lower === "::1" || lower === "0.0.0.0" || lower === "::";
}

/** Parses a Paseo daemon target string (`unix://`, `/path.sock`, `ws://`, `wss://`, `host:port`, etc.). */
export function parseWsEndpoint(raw: string): ParsedWsEndpoint {
  const trimmed = raw.trim();
  if (!trimmed) fail("usage", "empty daemon host endpoint");

  if (trimmed.startsWith("unix://")) {
    const socketPath = trimmed.slice("unix://".length);
    if (!socketPath) fail("usage", `invalid unix socket endpoint: ${raw}`);
    return {
      kind: "unix",
      socketPath,
      host: "localhost",
      port: 0,
      path: "/ws",
      display: trimmed,
      isLocal: true,
    };
  }
  if (trimmed.startsWith("pipe://")) {
    const socketPath = trimmed.slice("pipe://".length);
    if (!socketPath) fail("usage", `invalid named pipe endpoint: ${raw}`);
    return {
      kind: "unix",
      socketPath,
      host: "localhost",
      port: 0,
      path: "/ws",
      display: trimmed,
      isLocal: true,
    };
  }
  if (trimmed.startsWith("/") || trimmed.startsWith("\\\\.\\pipe\\")) {
    return {
      kind: "unix",
      socketPath: trimmed,
      host: "localhost",
      port: 0,
      path: "/ws",
      display: trimmed,
      isLocal: true,
    };
  }

  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(trimmed) && !/^(wss?|https?|tcp):\/\//.test(trimmed)) {
    fail("usage", "unsupported daemon URL scheme", "use ws://, wss://, host:port or a socket path");
  }
  let normalized = trimmed;
  if (/^\d+$/.test(normalized)) {
    normalized = `ws://127.0.0.1:${normalized}/ws`;
  } else if (normalized.startsWith("tcp://")) {
    normalized = `ws://${normalized.slice("tcp://".length)}`;
  } else if (normalized.startsWith("http://")) {
    normalized = `ws://${normalized.slice("http://".length)}`;
  } else if (normalized.startsWith("https://")) {
    normalized = `wss://${normalized.slice("https://".length)}`;
  } else if (!normalized.startsWith("ws://") && !normalized.startsWith("wss://")) {
    normalized = `ws://${normalized}`;
  }

  let parsed: URL;
  try {
    parsed = new URL(normalized);
  } catch {
    fail("usage", "invalid daemon endpoint");
  }
  if (parsed.hash) fail("usage", "daemon endpoints cannot contain a URL fragment");
  const isTls = parsed.protocol === "wss:";
  let host = parsed.hostname;
  if (host === "0.0.0.0") host = "127.0.0.1";
  if (host === "[::]" || host === "::") host = "::1";
  const cleanHost = host.replace(/^\[|\]$/g, "");
  const port = parsed.port ? Number(parsed.port) : isTls ? 443 : 80;
  if (!Number.isSafeInteger(port) || port <= 0 || port > 65535) {
    fail("usage", "daemon port must be between 1 and 65535");
  }
  const basePath = !parsed.pathname || parsed.pathname === "/" ? "/ws" : parsed.pathname;
  const fullPath = `${basePath}${parsed.search}`;
  let password: string | undefined;
  try {
    password = parsed.password ? decodeURIComponent(parsed.password) : undefined;
  } catch {
    fail("usage", "invalid password encoding in daemon endpoint");
  }
  const formattedHost = cleanHost.includes(":") ? `[${cleanHost}]` : cleanHost;
  return {
    kind: isTls ? "tls" : "tcp",
    host: cleanHost,
    port,
    path: fullPath,
    display: `${isTls ? "wss" : "ws"}://${formattedHost}:${port}${basePath}`,
    ...(password ? { password } : {}),
    isLocal: isLoopbackHost(cleanHost),
  };
}

/** Resolves the target daemon endpoint from `--host` / `PASEO_HOST` or local `--home` / `PASEO_HOME`. */
export function resolveDaemonTarget(home: string, explicitHost?: string): ResolvedDaemonTarget {
  const hostOpt = explicitHost?.trim() || process.env.PASEO_HOST?.trim() || "";
  const envPassword = process.env.PASEO_PASSWORD && process.env.PASEO_PASSWORD.length > 0
    ? process.env.PASEO_PASSWORD
    : undefined;

  if (hostOpt) {
    const endpoint = parseWsEndpoint(hostOpt);
    return {
      endpoint,
      home,
      password: endpoint.password ?? envPassword,
      isRemote: !endpoint.isLocal,
    };
  }

  const pidInfo = readLocalDaemonPidInfo(home);
  if (pidInfo?.ownerEndpoint) {
    return {
      endpoint: parseWsEndpoint(pidInfo.ownerEndpoint),
      home,
      isRemote: false,
    };
  }

  if (pidInfo?.listen) {
    const endpoint = parseWsEndpoint(pidInfo.listen);
    const password = endpoint.password ?? envPassword;
    return {
      endpoint,
      home,
      password,
      legacyLocalCredential: password ? undefined : readLegacyLocalCredential(home),
      isRemote: false,
    };
  }

  const cfg = daemonConfig(home);
  if (cfg.configError) fail("parse", cfg.configError);
  const endpoint = parseWsEndpoint(cfg.endpoint);
  const password = endpoint.password ?? envPassword;
  return {
    endpoint,
    home,
    password,
    legacyLocalCredential: password ? undefined : readLegacyLocalCredential(home),
    isRemote: false,
  };
}

/** Encodes a masked client-to-server RFC 6455 WebSocket frame. */
export function encodeClientFrame(opcode: number, payload: Uint8Array): Buffer {
  const len = payload.byteLength;
  let headerLen = 2;
  if (len >= 126 && len < 65536) headerLen = 4;
  else if (len >= 65536) headerLen = 10;

  const out = Buffer.allocUnsafe(headerLen + 4 + len);
  out[0] = 0x80 | (opcode & 0x0f);
  if (len < 126) {
    out[1] = 0x80 | len;
  } else if (len < 65536) {
    out[1] = 0x80 | 126;
    out.writeUInt16BE(len, 2);
  } else {
    out[1] = 0x80 | 127;
    const high = Math.floor(len / 0x100000000);
    const low = len >>> 0;
    out.writeUInt32BE(high, 2);
    out.writeUInt32BE(low, 6);
  }

  const mask = randomBytes(4);
  out[headerLen] = mask[0];
  out[headerLen + 1] = mask[1];
  out[headerLen + 2] = mask[2];
  out[headerLen + 3] = mask[3];

  const dataOffset = headerLen + 4;
  for (let i = 0; i < len; i++) {
    out[dataOffset + i] = payload[i] ^ mask[i & 3];
  }
  return out;
}

export interface DecodedWsFrame {
  fin: boolean;
  opcode: number;
  payload: Buffer;
}

/** Stateful RFC 6455 frame parser handling partial reads, masking, and fragmented messages. */
export class WsFrameParser {
  private buffer: Buffer = Buffer.alloc(0);
  private fragOpcode: number | null = null;
  private fragChunks: Buffer[] = [];

  push(chunk: Buffer): DecodedWsFrame[] {
    this.buffer = this.buffer.length === 0 ? chunk : Buffer.concat([this.buffer, chunk]);
    const frames: DecodedWsFrame[] = [];

    while (this.buffer.length >= 2) {
      const b0 = this.buffer[0];
      const b1 = this.buffer[1];
      const fin = (b0 & 0x80) !== 0;
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let payloadLen = b1 & 0x7f;
      let offset = 2;

      if (payloadLen === 126) {
        if (this.buffer.length < offset + 2) break;
        payloadLen = this.buffer.readUInt16BE(offset);
        offset += 2;
      } else if (payloadLen === 127) {
        if (this.buffer.length < offset + 8) break;
        const high = this.buffer.readUInt32BE(offset);
        const low = this.buffer.readUInt32BE(offset + 4);
        payloadLen = high * 0x100000000 + low;
        offset += 8;
      }

      let maskKey: Buffer | null = null;
      if (masked) {
        if (this.buffer.length < offset + 4) break;
        maskKey = this.buffer.subarray(offset, offset + 4);
        offset += 4;
      }

      if (this.buffer.length < offset + payloadLen) break;

      const rawPayload = this.buffer.subarray(offset, offset + payloadLen);
      this.buffer = this.buffer.subarray(offset + payloadLen);

      let payload: Buffer;
      if (maskKey) {
        payload = Buffer.allocUnsafe(payloadLen);
        for (let i = 0; i < payloadLen; i++) {
          payload[i] = rawPayload[i] ^ maskKey[i & 3];
        }
      } else {
        payload = Buffer.from(rawPayload);
      }

      // Control frames (opcode >= 0x8) are delivered immediately even inside fragmented sequences.
      if (opcode >= 0x8) {
        frames.push({ fin: true, opcode, payload });
        continue;
      }

      if (opcode !== WS_OPCODE.Continuation) {
        if (fin) {
          frames.push({ fin: true, opcode, payload });
        } else {
          this.fragOpcode = opcode;
          this.fragChunks = [payload];
        }
      } else {
        if (this.fragOpcode === null) continue;
        this.fragChunks.push(payload);
        if (fin) {
          const combined = Buffer.concat(this.fragChunks);
          const doneOpcode = this.fragOpcode;
          this.fragOpcode = null;
          this.fragChunks = [];
          frames.push({ fin: true, opcode: doneOpcode, payload: combined });
        }
      }
    }

    return frames;
  }
}

export interface RawWebSocket {
  sendText(text: string): void;
  sendBinary(data: Uint8Array): void;
  sendPing(payload?: Uint8Array): void;
  close(code?: number, reason?: string): void;
  onText(listener: (text: string) => void): () => void;
  onBinary(listener: (data: Uint8Array) => void): () => void;
  onPong(listener: () => void): () => void;
  onClose(listener: (code: number, reason: string) => void): () => void;
  onError(listener: (error: Error) => void): () => void;
  readonly isOpen: boolean;
}

/** Opens a raw RFC 6455 WebSocket connection over Unix socket, TCP, or TLS. */
export function connectRawWebSocket(
  endpoint: ParsedWsEndpoint,
  timeoutMs = DEFAULT_CONNECT_TIMEOUT_MS,
): Promise<RawWebSocket> {
  return new Promise<RawWebSocket>((resolve, reject) => {
    const key = randomBytes(16).toString("base64");
    const expectedAccept = createHash("sha1").update(key + WS_GUID).digest("base64");
    const textListeners = new Set<(text: string) => void>();
    const binaryListeners = new Set<(data: Uint8Array) => void>();
    const pongListeners = new Set<() => void>();
    const closeListeners = new Set<(code: number, reason: string) => void>();
    const errorListeners = new Set<(error: Error) => void>();

    let handshakeDone = false;
    let open = false;
    let closed = false;
    let closeSent = false;
    let settled = false;
    let handshakeBuf: Buffer = Buffer.alloc(0);
    const parser = new WsFrameParser();

    let socket: Socket | TLSSocket;
    try {
      if (endpoint.kind === "unix") {
        socket = netConnect(endpoint.socketPath!);
      } else if (endpoint.kind === "tls") {
        socket = tlsConnect({ host: endpoint.host, port: endpoint.port, servername: endpoint.host });
      } else {
        socket = netConnect({ host: endpoint.host, port: endpoint.port });
      }
    } catch (error) {
      reject(error instanceof Error ? error : new Error(String(error)));
      return;
    }

    const timer = setTimeout(() => {
      if (!settled) {
        settled = true;
        socket.destroy();
        reject(new Error(`WebSocket connect timed out after ${timeoutMs}ms (${endpoint.display})`));
      }
    }, timeoutMs);

    const emitClose = (code: number, reason: string) => {
      if (closed) return;
      closed = true;
      open = false;
      clearTimeout(timer);
      for (const listener of closeListeners) listener(code, reason);
    };

    const failHandshake = (err: Error) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.destroy();
      reject(err);
    };

    const writeRaw = (buf: Buffer) => {
      if (!open || closed || socket.destroyed) return;
      try {
        socket.write(buf);
      } catch (err) {
        const error = err instanceof Error ? err : new Error(String(err));
        for (const listener of errorListeners) listener(error);
      }
    };

    const sendCloseFrame = (code = 1000, reason = "") => {
      if (closeSent || !open || socket.destroyed) return;
      closeSent = true;
      const reasonBuf = Buffer.from(reason.slice(0, 100), "utf8");
      const payload = Buffer.allocUnsafe(2 + reasonBuf.length);
      payload.writeUInt16BE(code, 0);
      reasonBuf.copy(payload, 2);
      writeRaw(encodeClientFrame(WS_OPCODE.Close, payload));
    };

    const handleFrames = (frames: DecodedWsFrame[]) => {
      for (const frame of frames) {
        if (frame.opcode === WS_OPCODE.Text) {
          const text = frame.payload.toString("utf8");
          for (const listener of textListeners) listener(text);
        } else if (frame.opcode === WS_OPCODE.Binary) {
          const bytes = new Uint8Array(frame.payload.buffer, frame.payload.byteOffset, frame.payload.byteLength);
          for (const listener of binaryListeners) listener(bytes);
        } else if (frame.opcode === WS_OPCODE.Ping) {
          writeRaw(encodeClientFrame(WS_OPCODE.Pong, frame.payload));
        } else if (frame.opcode === WS_OPCODE.Pong) {
          for (const listener of pongListeners) listener();
        } else if (frame.opcode === WS_OPCODE.Close) {
          const code = frame.payload.length >= 2 ? frame.payload.readUInt16BE(0) : 1005;
          const reason = frame.payload.length > 2 ? frame.payload.subarray(2).toString("utf8") : "";
          sendCloseFrame(1000);
          socket.end();
          emitClose(code, reason);
          return;
        }
      }
    };

    const ws: RawWebSocket = {
      get isOpen() {
        return open && !closed;
      },
      sendText(text: string) {
        writeRaw(encodeClientFrame(WS_OPCODE.Text, Buffer.from(text, "utf8")));
      },
      sendBinary(data: Uint8Array) {
        writeRaw(encodeClientFrame(WS_OPCODE.Binary, data));
      },
      sendPing(payload?: Uint8Array) {
        writeRaw(encodeClientFrame(WS_OPCODE.Ping, payload ?? Buffer.alloc(0)));
      },
      close(code = 1000, reason = "") {
        if (closed) return;
        sendCloseFrame(code, reason);
        try {
          socket.end();
        } catch {
          // Ignore already closed socket.
        }
        try {
          socket.destroy();
        } catch {
          // Ignore destroy error.
        }
        emitClose(code, reason);
      },
      onText(listener) {
        textListeners.add(listener);
        return () => textListeners.delete(listener);
      },
      onBinary(listener) {
        binaryListeners.add(listener);
        return () => binaryListeners.delete(listener);
      },
      onPong(listener) {
        pongListeners.add(listener);
        return () => pongListeners.delete(listener);
      },
      onClose(listener) {
        closeListeners.add(listener);
        return () => closeListeners.delete(listener);
      },
      onError(listener) {
        errorListeners.add(listener);
        return () => errorListeners.delete(listener);
      },
    };

    const onConnected = () => {
      const hostHeader =
        endpoint.kind === "unix"
          ? "localhost"
          : `${endpoint.host.includes(":") ? `[${endpoint.host}]` : endpoint.host}:${endpoint.port}`;
      const req = [
        `GET ${endpoint.path} HTTP/1.1`,
        `Host: ${hostHeader}`,
        "Upgrade: websocket",
        "Connection: Upgrade",
        `Sec-WebSocket-Key: ${key}`,
        "Sec-WebSocket-Version: 13",
        "User-Agent: hexu",
        "",
        "",
      ].join("\r\n");
      socket.write(req);
    };

    if (endpoint.kind === "tls") {
      socket.once("secureConnect", onConnected);
    } else {
      socket.once("connect", onConnected);
    }

    socket.on("data", (rawChunk: Buffer | string) => {
      const chunk = typeof rawChunk === "string" ? Buffer.from(rawChunk, "utf8") : rawChunk;
      if (!handshakeDone) {
        handshakeBuf = handshakeBuf.length === 0 ? chunk : Buffer.concat([handshakeBuf, chunk]);
        const headerEnd = handshakeBuf.indexOf("\r\n\r\n");
        if (headerEnd < 0) {
          if (handshakeBuf.length > 32768) {
            failHandshake(new Error("WebSocket handshake headers too large"));
          }
          return;
        }
        const headerText = handshakeBuf.subarray(0, headerEnd).toString("utf8");
        const remainder = handshakeBuf.subarray(headerEnd + 4);
        handshakeBuf = Buffer.alloc(0);

        const lines = headerText.split("\r\n");
        const statusLine = lines[0] ?? "";
        const statusMatch = /^HTTP\/1\.[01]\s+(\d{3})/.exec(statusLine);
        const statusCode = statusMatch ? Number(statusMatch[1]) : 0;
        if (statusCode !== 101) {
          failHandshake(new Error(`WebSocket upgrade failed: ${statusLine || "invalid response"}`));
          return;
        }
        let acceptHeader = "";
        for (let i = 1; i < lines.length; i++) {
          const colon = lines[i].indexOf(":");
          if (colon < 0) continue;
          const name = lines[i].slice(0, colon).trim().toLowerCase();
          if (name === "sec-websocket-accept") {
            acceptHeader = lines[i].slice(colon + 1).trim();
          }
        }
        if (acceptHeader !== expectedAccept) {
          failHandshake(new Error("WebSocket handshake failed: invalid Sec-WebSocket-Accept"));
          return;
        }

        handshakeDone = true;
        open = true;
        if (!settled) {
          settled = true;
          clearTimeout(timer);
          resolve(ws);
        }
        if (remainder.length > 0) {
          handleFrames(parser.push(remainder));
        }
        return;
      }

      handleFrames(parser.push(chunk));
    });

    socket.on("error", (err: Error) => {
      if (!settled) {
        failHandshake(err);
        return;
      }
      for (const listener of errorListeners) listener(err);
    });

    socket.on("close", () => {
      if (!settled) {
        failHandshake(new Error(`WebSocket closed during handshake (${endpoint.display})`));
        return;
      }
      emitClose(1006, "");
    });
  });
}

export interface SessionMessage {
  type: string;
  payload?: Record<string, unknown>;
}

export interface ConnectSessionOptions {
  home: string;
  host?: string;
  readOnly?: boolean;
  connectTimeoutMs?: number;
  clientId?: string;
}

export interface ServerInfo {
  serverId?: string;
  hostname?: string | null;
  version?: string | null;
  protocolVersion?: number;
}

/** High-level Paseo WebSocket session wrapper over RawWebSocket. */
export class PaseoWsSession {
  readonly target: ResolvedDaemonTarget;
  readonly serverInfo: ServerInfo;
  private readonly ws: RawWebSocket;
  private readonly sessionListeners = new Set<(msg: SessionMessage) => void>();
  private readonly binaryListeners = new Set<(data: Uint8Array) => void>();
  private readonly closeListeners = new Set<(code: number, reason: string) => void>();
  private nextReq = 1;

  private constructor(ws: RawWebSocket, target: ResolvedDaemonTarget, serverInfo: ServerInfo) {
    this.ws = ws;
    this.target = target;
    this.serverInfo = serverInfo;

    ws.onText((text) => {
      let parsed: Record<string, unknown>;
      try {
        const obj = JSON.parse(text);
        if (!obj || typeof obj !== "object" || Array.isArray(obj)) return;
        parsed = obj as Record<string, unknown>;
      } catch {
        return;
      }
      if (parsed.type === "session" && parsed.message && typeof parsed.message === "object") {
        const msg = parsed.message as SessionMessage;
        if (typeof msg.type === "string") {
          for (const listener of this.sessionListeners) listener(msg);
        }
      }
    });

    ws.onBinary((data) => {
      for (const listener of this.binaryListeners) listener(data);
    });

    ws.onClose((code, reason) => {
      for (const listener of this.closeListeners) listener(code, reason);
    });
  }

  static async connect(options: ConnectSessionOptions): Promise<PaseoWsSession> {
    const target = resolveDaemonTarget(options.home, options.host);
    const timeoutMs = options.connectTimeoutMs ?? DEFAULT_CONNECT_TIMEOUT_MS;
    let ws: RawWebSocket;
    try {
      ws = await connectRawWebSocket(target.endpoint, timeoutMs);
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      fail(
        "unavailable",
        `cannot connect to Paseo daemon at ${target.endpoint.display}: ${detail}`,
        options.host ? "check --host and that the remote daemon is reachable" : "start the daemon with: hexu start",
      );
    }

    const clientId = options.clientId ?? `hexu-cli-${randomBytes(6).toString("hex")}`;
    const hostName = hostname().replace(/\.local$/i, "").trim().slice(0, 128);
    const hello: Record<string, unknown> = {
      type: "hello",
      clientId,
      clientType: "cli",
      protocolVersion: 1,
      clientInfo: {
        appKind: "cli",
        platform: process.platform === "darwin" ? "macos" : process.platform === "win32" ? "windows" : "linux",
        ...(hostName ? { name: hostName } : {}),
      },
      capabilities: {
        explicitEventSubscriptions: true,
        helloRejection: true,
        projectlessWorkspaces: true,
      },
    };
    if (options.readOnly) {
      hello.sessionPermissions = ["workspace.read", "daemon.read"];
    }
    if (target.password) {
      hello.auth = { kind: "password", password: target.password };
    } else if (target.legacyLocalCredential) {
      hello.auth = { kind: "localCredential", token: target.legacyLocalCredential };
    }

    const serverInfo = await new Promise<ServerInfo>((resolve, reject) => {
      let done = false;
      const timer = setTimeout(() => {
        if (done) return;
        done = true;
        cleanup();
        ws.close(1000);
        reject(new Error(`daemon handshake timed out (${target.endpoint.display})`));
      }, timeoutMs);

      const offText = ws.onText((text) => {
        let parsed: Record<string, unknown>;
        try {
          parsed = JSON.parse(text) as Record<string, unknown>;
        } catch {
          return;
        }
        if (parsed.type === "hello.rejected") {
          if (done) return;
          done = true;
          cleanup();
          ws.close(1000);
          const reason = typeof parsed.reason === "string" ? parsed.reason : "rejected";
          const detail = typeof parsed.message === "string" ? parsed.message : reason;
          reject(new Error(`daemon rejected connection (${reason}): ${detail}`));
          return;
        }
        if (parsed.type === "hello.challenge") {
          if (done) return;
          done = true;
          cleanup();
          ws.close(1000);
          reject(new Error("daemon requires paired device key authentication; set PASEO_PASSWORD or connect via local owner socket"));
          return;
        }
        if (parsed.type === "session" && parsed.message && typeof parsed.message === "object") {
          const msg = parsed.message as { type?: string; payload?: Record<string, unknown> };
          if (msg.type === "status" && msg.payload?.status === "server_info") {
            if (done) return;
            done = true;
            cleanup();
            resolve({
              serverId: typeof msg.payload.serverId === "string" ? msg.payload.serverId : undefined,
              hostname: typeof msg.payload.hostname === "string" ? msg.payload.hostname : null,
              version: typeof msg.payload.version === "string" ? msg.payload.version : null,
              protocolVersion: typeof msg.payload.protocolVersion === "number" ? msg.payload.protocolVersion : undefined,
            });
          }
        }
      });

      const offClose = ws.onClose((code, reason) => {
        if (done) return;
        done = true;
        cleanup();
        reject(new Error(`daemon closed connection during handshake (code ${code}${reason ? `: ${reason}` : ""})`));
      });

      const offError = ws.onError((err) => {
        if (done) return;
        done = true;
        cleanup();
        reject(err);
      });

      const cleanup = () => {
        clearTimeout(timer);
        offText();
        offClose();
        offError();
      };

      ws.sendText(JSON.stringify(hello));
    }).catch((err) => {
      ws.close(1000);
      const detail = err instanceof Error ? err.message : String(err);
      fail("daemon", detail);
    });

    return new PaseoWsSession(ws, target, serverInfo);
  }

  get isOpen(): boolean {
    return this.ws.isOpen;
  }

  nextRequestId(prefix = "hexu"): string {
    return `${prefix}-${Date.now()}-${this.nextReq++}`;
  }

  send(message: Record<string, unknown>): void {
    this.ws.sendText(JSON.stringify({ type: "session", message }));
  }

  sendBinary(data: Uint8Array): void {
    this.ws.sendBinary(data);
  }

  /** Waits for a WebSocket ping/pong round-trip to guarantee prior messages were received by the daemon. */
  flush(timeoutMs = 3_000): Promise<void> {
    return new Promise<void>((resolve) => {
      if (!this.ws.isOpen) {
        resolve();
        return;
      }
      let settled = false;
      const finish = () => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        offPong();
        offClose();
        resolve();
      };
      const timer = setTimeout(finish, timeoutMs);
      const offPong = this.ws.onPong(finish);
      const offClose = this.ws.onClose(finish);
      this.ws.sendPing();
    });
  }

  request(
    type: string,
    body: Record<string, unknown>,
    expectedResponseType: string,
    timeoutMs = DEFAULT_REQUEST_TIMEOUT_MS,
  ): Promise<Record<string, unknown>> {
    const requestId = this.nextRequestId();
    return new Promise<Record<string, unknown>>((resolve, reject) => {
      let done = false;
      const timer = setTimeout(() => {
        if (done) return;
        done = true;
        cleanup();
        reject(new Error(`daemon request ${type} timed out after ${timeoutMs}ms`));
      }, timeoutMs);

      const offMsg = this.onSessionMessage((msg) => {
        const payload = msg.payload ?? {};
        if (payload.requestId !== requestId) return;
        if (msg.type === expectedResponseType) {
          if (done) return;
          done = true;
          cleanup();
          resolve(payload);
        } else if (msg.type === "rpc_error") {
          if (done) return;
          done = true;
          cleanup();
          const errText = typeof payload.error === "string" ? payload.error : `RPC error for ${type}`;
          reject(new Error(errText));
        }
      });

      const offClose = this.onClose((code, reason) => {
        if (done) return;
        done = true;
        cleanup();
        reject(new Error(`daemon connection closed while awaiting ${type} (code ${code}${reason ? `: ${reason}` : ""})`));
      });

      const cleanup = () => {
        clearTimeout(timer);
        offMsg();
        offClose();
      };

      this.send({ type, requestId, ...body });
    });
  }

  onSessionMessage(listener: (msg: SessionMessage) => void): () => void {
    this.sessionListeners.add(listener);
    return () => this.sessionListeners.delete(listener);
  }

  onBinaryFrame(listener: (data: Uint8Array) => void): () => void {
    this.binaryListeners.add(listener);
    return () => this.binaryListeners.delete(listener);
  }

  onClose(listener: (code: number, reason: string) => void): () => void {
    this.closeListeners.add(listener);
    return () => this.closeListeners.delete(listener);
  }

  close(code = 1000, reason = ""): void {
    this.ws.close(code, reason);
  }
}
