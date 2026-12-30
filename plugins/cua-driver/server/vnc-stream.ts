import type { ChildProcess } from "node:child_process";
import { spawnProcess, terminateProcess } from "@getpaseo/plugin/server";
import type { DesktopStreamMode } from "./stream-contracts";

const MAX_CHUNK_BYTES = 512 * 1024;
const HIGH_WATER_INFLIGHT = 4;
const LOW_WATER_INFLIGHT = 1;

const textDecoder = new TextDecoder();

/**
 * Decodes a `desktop_wire` binary payload: `[streamIdLen: u8][streamId: utf8][rfbBytes...]`.
 */
export function decodeWirePacket(
  packet: Uint8Array,
): { streamId: string; payload: Uint8Array } | null {
  if (packet.byteLength < 2) return null;
  const idLen = packet[0]!;
  if (idLen === 0 || idLen > 64 || 1 + idLen > packet.byteLength) return null;
  const streamId = textDecoder.decode(packet.subarray(1, 1 + idLen));
  const payload = packet.subarray(1 + idLen);
  return { streamId, payload };
}

type PreviewPhase = "version" | "security" | "client_init" | "msg_type" | "msg_header" | "msg_body";

/**
 * Validates client-to-server RFB bytes for read-only `"preview"` streams.
 * Allows handshake plus display-control messages (SetPixelFormat, SetEncodings,
 * FramebufferUpdateRequest, EnableContinuousUpdates, Fence) and rejects all input messages
 * (KeyEvent, PointerEvent, ClientCutText, QEMU extensions, unknown types).
 */
export class PreviewRfbFilter {
  private phase: PreviewPhase = "version";
  private needed = 12;
  private buf = new Uint8Array(12);
  private filled = 0;
  private currentMsg = 0;
  private versionIs33 = false;

  /**
   * Validates `bytes` without mutating state on failure (transactional copy on reject).
   * Returns `null` if allowed, or an error string if disallowed.
   */
  validate(bytes: Uint8Array): string | null {
    const savedPhase = this.phase;
    const savedNeeded = this.needed;
    const savedFilled = this.filled;
    const savedMsg = this.currentMsg;
    const saved33 = this.versionIs33;
    const savedBuf = new Uint8Array(this.buf);

    const err = this.consume(bytes);
    if (err !== null) {
      this.phase = savedPhase;
      this.needed = savedNeeded;
      this.filled = savedFilled;
      this.currentMsg = savedMsg;
      this.versionIs33 = saved33;
      this.buf = savedBuf;
    }
    return err;
  }

  private consume(bytes: Uint8Array): string | null {
    let i = 0;
    while (i < bytes.byteLength) {
      if (this.phase === "version") {
        const take = Math.min(this.needed - this.filled, bytes.byteLength - i);
        this.buf.set(bytes.subarray(i, i + take), this.filled);
        this.filled += take;
        i += take;
        if (this.filled === 12) {
          const ver = textDecoder.decode(this.buf.subarray(0, 12));
          if (!ver.startsWith("RFB ") || !ver.endsWith("\n")) {
            return "Invalid RFB version header.";
          }
          this.versionIs33 = ver === "RFB 003.003\n";
          this.phase = this.versionIs33 ? "client_init" : "security";
          this.filled = 0;
          this.needed = 1;
        }
      } else if (this.phase === "security") {
        const sec = bytes[i++]!;
        if (sec !== 1) return "Preview stream only supports SecurityType None.";
        this.phase = "client_init";
      } else if (this.phase === "client_init") {
        i += 1; // shared flag
        this.phase = "msg_type";
      } else if (this.phase === "msg_type") {
        const msg = bytes[i++]!;
        this.currentMsg = msg;
        if (msg === 0) {
          // SetPixelFormat: 19 remaining bytes
          this.phase = "msg_body";
          this.needed = 19;
          this.filled = 0;
        } else if (msg === 2) {
          // SetEncodings: 3-byte header ([pad, count_hi, count_lo]) then count * 4
          this.phase = "msg_header";
          this.needed = 3;
          this.filled = 0;
        } else if (msg === 3 || msg === 150) {
          // FramebufferUpdateRequest (3) or EnableContinuousUpdates (150): 9 remaining bytes
          this.phase = "msg_body";
          this.needed = 9;
          this.filled = 0;
        } else if (msg === 248) {
          // Fence: 8-byte header ([pad, pad, pad, f0, f1, f2, f3, len]) then len bytes
          this.phase = "msg_header";
          this.needed = 8;
          this.filled = 0;
        } else {
          return "Preview stream does not accept desktop input.";
        }
      } else if (this.phase === "msg_header") {
        const take = Math.min(this.needed - this.filled, bytes.byteLength - i);
        this.buf.set(bytes.subarray(i, i + take), this.filled);
        this.filled += take;
        i += take;
        if (this.filled === this.needed) {
          let bodyLen = 0;
          if (this.currentMsg === 2) {
            const count = (this.buf[1]! << 8) | this.buf[2]!;
            bodyLen = count * 4;
          } else if (this.currentMsg === 248) {
            bodyLen = this.buf[7]!;
          }
          if (bodyLen === 0) {
            this.phase = "msg_type";
            this.filled = 0;
            this.needed = 0;
          } else {
            this.phase = "msg_body";
            this.needed = bodyLen;
            this.filled = 0;
          }
        }
      } else {
        // msg_body
        const take = Math.min(this.needed - this.filled, bytes.byteLength - i);
        this.filled += take;
        i += take;
        if (this.filled === this.needed) {
          this.phase = "msg_type";
          this.filled = 0;
          this.needed = 0;
        }
      }
    }
    return null;
  }
}

export type StreamPush = (
  event:
    | Uint8Array
    | { type: "ready"; containerName: string }
    | { type: "error"; message: string },
) => Promise<void>;

interface VncSession {
  streamId: string;
  containerName: string;
  mode: DesktopStreamMode;
  writeBytes: (bytes: Uint8Array) => void;
  ended: string | null;
  filter: PreviewRfbFilter | null;
  close: () => void;
}

export interface VncStreamDependencies {
  spawn?: typeof spawnProcess;
  terminate?: typeof terminateProcess;
}

/**
 * Manages live raw-RFB VNC tunnels into private desktop containers over the container runtime's
 * local stdio/Unix-socket exec channel (no host or bridge TCP networking required).
 */
export class VncStreamManager {
  private readonly sessions = new Map<string, VncSession>();
  private readonly spawn: typeof spawnProcess;
  private readonly terminate: typeof terminateProcess;

  constructor(deps: VncStreamDependencies = {}) {
    this.spawn = deps.spawn ?? spawnProcess;
    this.terminate = deps.terminate ?? terminateProcess;
  }

  has(streamId: string): boolean {
    const session = this.sessions.get(streamId);
    return session !== undefined && session.ended === null;
  }

  /**
   * Opens a VNC tunnel for `streamId` and streams server-to-client bytes to `push` until
   * `signal` aborts or the child exits.
   */
  open(params: {
    streamId: string;
    runtime: string;
    containerName: string;
    mode: DesktopStreamMode;
    push: StreamPush;
    signal: AbortSignal;
    onClosed?: (reason?: string) => void;
  }): () => void {
    // Replace any stale session with the same streamId.
    this.close(params.streamId);

    const child = this.spawn(
      params.runtime,
      ["exec", "-i", params.containerName, "sh", "-c", 'exec nc 127.0.0.1 "${VNC_PORT:-5901}"'],
      { stdio: ["pipe", "pipe", "pipe"] },
    );

    let errors = "";
    let inFlight = 0;
    let paused = false;
    let finished = false;

    const cleanup = (reason?: string) => {
      if (finished) return;
      finished = true;
      session.ended ??= reason ?? "The desktop stream closed.";
      if (this.sessions.get(params.streamId) === session) {
        this.sessions.delete(params.streamId);
      }
      child.stdout?.removeAllListeners();
      child.stderr?.removeAllListeners();
      child.stdin?.end();
      void this.terminate(child, "SIGTERM").catch(() => {});
      params.onClosed?.(reason);
    };

    const session: VncSession = {
      streamId: params.streamId,
      containerName: params.containerName,
      mode: params.mode,
      writeBytes: (bytes) => {
        child.stdin?.write(bytes);
      },
      ended: null,
      filter: params.mode === "preview" ? new PreviewRfbFilter() : null,
      close: () => cleanup("The desktop stream was closed."),
    };
    this.sessions.set(params.streamId, session);

    const pushSlice = (slice: Uint8Array) => {
      if (finished || params.signal.aborted) return;
      inFlight += 1;
      if (!paused && inFlight >= HIGH_WATER_INFLIGHT) {
        paused = true;
        child.stdout?.pause();
      }
      void params.push(slice).then(
        () => {
          inFlight -= 1;
          if (paused && !finished && !params.signal.aborted && inFlight <= LOW_WATER_INFLIGHT) {
            paused = false;
            child.stdout?.resume();
          }
        },
        () => {
          inFlight -= 1;
          cleanup("The client stopped reading the desktop stream.");
        },
      );
    };

    const onChunk = (chunk: Buffer) => {
      if (finished || params.signal.aborted || chunk.byteLength === 0) return;
      const bytes = new Uint8Array(chunk.buffer, chunk.byteOffset, chunk.byteLength);
      if (bytes.byteLength <= MAX_CHUNK_BYTES) {
        pushSlice(bytes);
        return;
      }
      for (let off = 0; off < bytes.byteLength; off += MAX_CHUNK_BYTES) {
        pushSlice(bytes.subarray(off, Math.min(off + MAX_CHUNK_BYTES, bytes.byteLength)));
      }
    };

    const fail = (reason: string) => {
      if (finished) return;
      if (!params.signal.aborted) {
        void params.push({ type: "error", message: reason }).catch(() => {});
      }
      cleanup(reason);
    };

    child.stderr?.on("data", (chunk: Buffer | string) => {
      errors = (errors + String(chunk)).slice(-400);
    });
    child.stdout?.on("data", onChunk);
    child.once("error", (err: Error) => fail(err.message));
    child.once("exit", () => fail(errors.trim() || "The desktop closed the VNC connection."));
    child.stdin?.on("error", (err: Error) => fail(err.message));

    const onAbort = () => cleanup();
    if (params.signal.aborted) {
      cleanup();
    } else {
      params.signal.addEventListener("abort", onAbort, { once: true });
      void params
        .push({ type: "ready", containerName: params.containerName })
        .catch(() => cleanup());
    }

    return () => {
      params.signal.removeEventListener("abort", onAbort);
      cleanup();
    };
  }

  /**
   * Writes raw RFB client bytes to `streamId`.
   * Enforces read-only validation for preview streams and `isControlAllowed` for control streams.
   */
  write(
    streamId: string,
    rfbBytes: Uint8Array,
    isControlAllowed: () => boolean,
  ): string | null {
    const session = this.sessions.get(streamId);
    if (!session || session.ended !== null) {
      return session?.ended ?? "There is no active desktop stream.";
    }
    if (session.mode === "control") {
      if (!isControlAllowed()) {
        return "Take control before you use the agent's desktop.";
      }
    } else if (session.filter !== null) {
      const err = session.filter.validate(rfbBytes);
      if (err !== null) return err;
    }
    if (rfbBytes.byteLength > 0) {
      session.writeBytes(rfbBytes);
    }
    return null;
  }

  close(streamId: string): void {
    this.sessions.get(streamId)?.close();
  }

  closeByContainer(containerName: string): void {
    for (const session of [...this.sessions.values()]) {
      if (session.containerName === containerName) session.close();
    }
  }

  closeControlStreams(): void {
    for (const session of [...this.sessions.values()]) {
      if (session.mode === "control") session.close();
    }
  }

  closeAll(): void {
    for (const session of [...this.sessions.values()]) {
      session.close();
    }
  }
}
