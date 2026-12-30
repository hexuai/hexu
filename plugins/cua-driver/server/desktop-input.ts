import type { ChildProcess } from "node:child_process";
import { spawnProcess, terminateProcess } from "@getpaseo/plugin/server";
import type { InputEvent } from "../shared/contracts";

/**
 * Version 3.3 of the VNC protocol and a shared session. In this version the server picks the
 * security type, so a desktop without a password needs no answer to be read.
 */
export const HELLO = Buffer.from("RFB 003.003\n\x01", "latin1");

/** `PointerEvent` (5) and `KeyEvent` (4) messages of the VNC protocol. */
export function encodeInput(events: InputEvent[]): Buffer {
  const bytes: number[] = [];
  for (const event of events) {
    if (event.type === "pointer") {
      bytes.push(5, event.buttons, event.x >> 8, event.x & 255, event.y >> 8, event.y & 255);
    } else {
      const key = event.keysym;
      bytes.push(4, event.down ? 1 : 0, 0, 0);
      bytes.push((key >>> 24) & 255, (key >>> 16) & 255, (key >>> 8) & 255, key & 255);
    }
  }
  return Buffer.from(bytes);
}

interface Channel {
  child: ChildProcess;
  ended: string | null;
}

export interface DesktopInputDependencies {
  spawn?: typeof spawnProcess;
  terminate?: typeof terminateProcess;
  /** How long a new connection has to fail before it counts as good. */
  settleMs?: number;
}

/**
 * Sends the user's mouse and keyboard to the VNC server in a desktop container. One connection stays
 * open for each container, as a held button is released when it closes.
 */
export class DesktopInput {
  private readonly channels = new Map<string, Channel>();
  private readonly spawn: typeof spawnProcess;
  private readonly terminate: typeof terminateProcess;
  private readonly settleMs: number;

  constructor(deps: DesktopInputDependencies = {}) {
    this.spawn = deps.spawn ?? spawnProcess;
    this.terminate = deps.terminate ?? terminateProcess;
    this.settleMs = deps.settleMs ?? 250;
  }

  isOpen(containerName: string): boolean {
    return this.channels.get(containerName)?.ended === null;
  }

  async open(runtime: string, containerName: string): Promise<string | null> {
    if (this.isOpen(containerName)) return null;
    const child = this.spawn(
      runtime,
      ["exec", "-i", containerName, "sh", "-c", 'exec nc 127.0.0.1 "${VNC_PORT:-5901}"'],
      { stdio: ["pipe", "ignore", "pipe"] },
    );
    const channel: Channel = { child, ended: null };
    this.channels.set(containerName, channel);
    let errors = "";
    child.stderr?.on("data", (chunk: Buffer | string) => {
      errors = (errors + String(chunk)).slice(-400);
    });
    const end = (reason: string) => {
      channel.ended ??= reason;
      if (this.channels.get(containerName) === channel) this.channels.delete(containerName);
    };
    child.once("error", (error: Error) => end(error.message));
    child.once("exit", () => end(errors.trim() || "The desktop closed the connection."));
    child.stdin?.on("error", (error: Error) => end(error.message));
    child.stdin?.write(HELLO);
    await new Promise((resolve) => setTimeout(resolve, this.settleMs));
    return channel.ended;
  }

  /** Returns an error, or null. The container needs an open connection. */
  send(containerName: string, events: InputEvent[]): string | null {
    const channel = this.channels.get(containerName);
    if (!channel || channel.ended !== null) {
      return channel?.ended ?? "There is no connection to the desktop.";
    }
    channel.child.stdin?.write(encodeInput(events));
    return null;
  }

  /** Closes all connections, or that of one container. */
  close(containerName?: string): void {
    for (const [name, channel] of [...this.channels]) {
      if (containerName !== undefined && name !== containerName) continue;
      this.channels.delete(name);
      channel.ended ??= "The connection was closed.";
      channel.child.stdin?.end();
      void this.terminate(channel.child, "SIGTERM").catch(() => {});
    }
  }
}
