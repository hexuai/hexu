import type { Readable, Writable } from "node:stream";
import { spawnProcess, terminateProcess } from "@getpaseo/plugin/server";

export function startProcess(command: string[], cwd: string, extraPipe = false) {
  const child = spawnProcess(command[0], command.slice(1), {
    cwd,
    detached: process.platform !== "win32",
    stdio: extraPipe ? ["pipe", "pipe", "pipe", "pipe"] : "pipe",
    windowsHide: true,
  });
  const exited = new Promise<Error>((resolve) => {
    child.once("error", resolve);
    child.once("exit", (code, signal) => {
      resolve(new Error(`${command[0]} exited (${signal ?? code})`));
    });
  });
  const stdin = child.stdin as Writable;
  const stdout = child.stdout as Readable;
  const stderr = child.stderr as Readable;
  const extra = extraPipe ? child.stdio[3] as Readable : undefined;
  stdin.on("error", () => {});
  stderr.resume();

  function signal(value: NodeJS.Signals) {
    if (!child.pid) return;
    try {
      process.kill(-child.pid, value);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ESRCH") throw error;
    }
  }

  let stopping: Promise<void> | undefined;
  return {
    stdin, stdout, extra,
    exited,
    stop() {
      return stopping ??= (async () => {
        if (process.platform === "win32") {
          await terminateProcess(child, "SIGTERM");
        } else if (child.pid) {
          signal("SIGTERM");
          // Give descendants the same grace period even if the group leader exits first.
          await new Promise((resolve) => setTimeout(resolve, 250));
          signal("SIGKILL");
        }
        await exited;
        stdin.destroy();
        stdout.destroy();
        stderr.destroy();
        extra?.destroy();
      })();
    },
  };
}

export type WorkerProcess = ReturnType<typeof startProcess>;

export function deadline<T>(work: Promise<T>, ms: number, label: string, signal?: AbortSignal) {
  let timer: ReturnType<typeof setTimeout>;
  let abort: () => void;
  return new Promise<T>((resolve, reject) => {
    abort = () => reject(new Error(`${label} canceled.`));
    timer = setTimeout(() => reject(new Error(`${label} timed out after ${ms} ms.`)), ms);
    signal?.addEventListener("abort", abort, { once: true });
    if (signal?.aborted) abort();
    work.then(resolve, reject);
  }).finally(() => {
    clearTimeout(timer);
    signal?.removeEventListener("abort", abort);
  });
}
