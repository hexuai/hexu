import { describe, expect, spyOn, test } from "bun:test";
import type { ChildProcess } from "node:child_process";
import { EventEmitter } from "node:events";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  computeRestartBackoffMs,
  INITIAL_RESTART_MS,
  MAX_RESTART_MS,
  WriterProcess,
} from "../server/writer-process";

class FakeChild extends EventEmitter {
  pid?: number;
  exitCode: number | null = null;
  signalCode: NodeJS.Signals | null = null;
  stdin = Object.assign(new EventEmitter(), {
    write: () => true,
    end: () => {
      this.exitCode = 0;
      queueMicrotask(() => this.emit("close", 0, null));
    },
  });
  stderr = Object.assign(new EventEmitter(), {
    setEncoding() {
      return this;
    },
  });
  kill() {
    this.signalCode = "SIGTERM";
    queueMicrotask(() => this.emit("close", null, "SIGTERM"));
    return true;
  }
}

describe("parquet WriterProcess backoff & idle hygiene", () => {
  test("computes bounded exponential backoff 5s -> 10s -> 20s -> 40s -> 60s cap", () => {
    expect(INITIAL_RESTART_MS).toBe(5_000);
    expect(MAX_RESTART_MS).toBe(60_000);
    expect([1, 2, 3, 4, 5, 6, 7].map((n) => computeRestartBackoffMs(n))).toEqual([
      5_000,
      10_000,
      20_000,
      40_000,
      60_000,
      60_000,
      60_000,
    ]);
  });

  test("stops permanently at 0.000 Hz when writer binary is missing (real ENOENT)", async () => {
    const dir = mkdtempSync(join(tmpdir(), "parquet-missing-"));
    const missingBin = join(dir, "definitely-does-not-exist-hexu-parquet");
    const errSpy = spyOn(console, "error").mockImplementation(() => {});
    const writer = new WriterProcess(missingBin, dir, (count) => `dropped:${count}\n`, {
      initialRestartMs: 10,
      maxRestartMs: 40,
    });
    try {
      // Allow the async ENOENT spawn error to fire.
      await new Promise((resolve) => setTimeout(resolve, 40));
      expect(writer.disabled).toBe(true);
      expect(writer.hasPendingRestart).toBe(false);
      expect(writer.failureCount).toBe(0);
      writer.write('{"kind":"ignored"}\n');
      expect(writer.hasPendingRestart).toBe(false);
    } finally {
      await writer.dispose();
      errSpy.mockRestore();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("applies exponential backoff with unref'd timers and resets immediately on healthy start", async () => {
    const errSpy = spyOn(console, "error").mockImplementation(() => {});
    const children: FakeChild[] = [];
    const scheduledDelays: Array<{ ms: number; unrefCalled: boolean }> = [];
    const origSetTimeout = globalThis.setTimeout;
    const setTimeoutSpy = spyOn(globalThis, "setTimeout").mockImplementation(((fn: any, ms?: number, ...args: any[]) => {
      const handle = origSetTimeout(fn, ms, ...args);
      const record = { ms: ms ?? 0, unrefCalled: false };
      if (ms !== undefined && ms >= 5) {
        scheduledDelays.push(record);
        if (handle && typeof handle === "object" && "unref" in handle && typeof handle.unref === "function") {
          const origUnref = handle.unref.bind(handle);
          handle.unref = () => {
            record.unrefCalled = true;
            return origUnref();
          };
        }
      }
      return handle;
    }) as typeof setTimeout);

    const spawnMock = (() => {
      const child = new FakeChild();
      children.push(child);
      return child as unknown as ChildProcess;
    }) as unknown as typeof import("node:child_process").spawn;

    const writer = new WriterProcess("/fake/hexu-parquet", "/tmp", (n) => `dropped:${n}\n`, {
      initialRestartMs: 10,
      maxRestartMs: 60,
      healthyStartMs: 25,
      spawnProcess: spawnMock,
    });

    try {
      // Normal first start arms 0 timers.
      expect(children.length).toBe(1);
      expect(scheduledDelays.length).toBe(0);

      // Crash #1 -> 10 ms backoff (unref'd).
      children[0]!.exitCode = 1;
      children[0]!.emit("close", 1, null);
      expect(writer.failureCount).toBe(1);
      expect(writer.hasPendingRestart).toBe(true);
      expect(scheduledDelays.at(-1)).toEqual({ ms: 10, unrefCalled: true });

      // Wait for restart #1, then crash immediately -> 20 ms backoff.
      await new Promise((resolve) => origSetTimeout(resolve, 20));
      expect(children.length).toBe(2);
      children[1]!.exitCode = 1;
      children[1]!.emit("close", 1, null);
      expect(writer.failureCount).toBe(2);
      expect(scheduledDelays.at(-1)).toEqual({ ms: 20, unrefCalled: true });

      // Wait for restart #2, then crash immediately -> 40 ms backoff.
      await new Promise((resolve) => origSetTimeout(resolve, 35));
      expect(children.length).toBe(3);
      children[2]!.exitCode = 1;
      children[2]!.emit("close", 1, null);
      expect(writer.failureCount).toBe(3);
      expect(scheduledDelays.at(-1)).toEqual({ ms: 40, unrefCalled: true });

      // Wait for restart #3, then crash immediately -> capped at 60 ms.
      await new Promise((resolve) => origSetTimeout(resolve, 55));
      expect(children.length).toBe(4);
      children[3]!.exitCode = 1;
      children[3]!.emit("close", 1, null);
      expect(writer.failureCount).toBe(4);
      expect(scheduledDelays.at(-1)).toEqual({ ms: 60, unrefCalled: true });

      // Wait for restart #4, emit healthy spawn, and stay alive past healthyStartMs -> resets failureCount to 0.
      await new Promise((resolve) => origSetTimeout(resolve, 75));
      expect(children.length).toBe(5);
      children[4]!.pid = 4242;
      children[4]!.emit("spawn");
      await new Promise((resolve) => origSetTimeout(resolve, 40));
      expect(writer.failureCount).toBe(0);

      // Next crash after healthy run restarts back at initialRestartMs (10 ms), not 60 ms!
      children[4]!.exitCode = 1;
      children[4]!.emit("close", 1, null);
      expect(writer.failureCount).toBe(1);
      expect(scheduledDelays.at(-1)).toEqual({ ms: 10, unrefCalled: true });

      // dispose() cancels the pending restart timer permanently (0.000 Hz).
      await writer.dispose();
      expect(writer.hasPendingRestart).toBe(false);
      const countAtDispose = children.length;
      await new Promise((resolve) => origSetTimeout(resolve, 30));
      expect(children.length).toBe(countAtDispose);
    } finally {
      await writer.dispose();
      setTimeoutSpy.mockRestore();
      errSpy.mockRestore();
    }
  });
});
