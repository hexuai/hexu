import { type ChildProcess, spawn } from "node:child_process";

export const INITIAL_RESTART_MS = 5_000;
export const MAX_RESTART_MS = 60_000;
export const HEALTHY_START_MS = 5_000;
const STOP_MS = 10_000;
/** Characters held while the writer is down or slow. Later events are dropped and counted. */
const MAX_WAITING = 64 * 1024 * 1024;

export interface WriterProcessOptions {
  initialRestartMs?: number;
  maxRestartMs?: number;
  healthyStartMs?: number;
  stopMs?: number;
  spawnProcess?: typeof spawn;
}

export function computeRestartBackoffMs(
  consecutiveFailures: number,
  initialMs = INITIAL_RESTART_MS,
  maxMs = MAX_RESTART_MS,
): number {
  const attempt = Math.max(1, Math.floor(consecutiveFailures));
  return Math.min(maxMs, initialMs * 2 ** (attempt - 1));
}

export function isMissingBinaryError(error: unknown): boolean {
  if (!error || typeof error !== "object") return false;
  const code = (error as NodeJS.ErrnoException).code;
  if (code === "ENOENT") return true;
  const message = (error as { message?: unknown }).message;
  return typeof message === "string" && /\bENOENT\b|Executable not found/i.test(message);
}

/** Keeps one writer running and hands it lines in order. */
export class WriterProcess {
  private child: ChildProcess | null = null;
  private waiting: string[] = [];
  private waitingSize = 0;
  private isBlocked = false;
  private isStopped = false;
  private isPermanentlyDisabled = false;
  private restart: ReturnType<typeof setTimeout> | null = null;
  private healthyTimer: ReturnType<typeof setTimeout> | null = null;
  private consecutiveFailures = 0;
  private dropped = 0;
  private totalWritten = 0;
  private totalDropped = 0;
  private readonly initialRestartMs: number;
  private readonly maxRestartMs: number;
  private readonly healthyStartMs: number;
  private readonly stopMs: number;
  private readonly spawnProcess: typeof spawn;

  constructor(
    private readonly program: string,
    private readonly cwd: string,
    private readonly droppedLine: (count: number) => string,
    options: WriterProcessOptions = {},
  ) {
    this.initialRestartMs = options.initialRestartMs ?? INITIAL_RESTART_MS;
    this.maxRestartMs = options.maxRestartMs ?? MAX_RESTART_MS;
    this.healthyStartMs = options.healthyStartMs ?? HEALTHY_START_MS;
    this.stopMs = options.stopMs ?? STOP_MS;
    this.spawnProcess = options.spawnProcess ?? spawn;
    this.start();
  }

  get hasPendingRestart(): boolean {
    return this.restart !== null;
  }

  get disabled(): boolean {
    return this.isPermanentlyDisabled;
  }

  get failureCount(): number {
    return this.consecutiveFailures;
  }

  stats(): {
    running: boolean;
    disabled: boolean;
    stopped: boolean;
    blocked: boolean;
    hasPendingRestart: boolean;
    consecutiveFailures: number;
    queuedLineCount: number;
    queuedBytes: number;
    pendingDroppedCount: number;
    totalWrittenLines: number;
    totalDroppedLines: number;
  } {
    const running =
      this.child !== null && this.child.exitCode === null && this.child.signalCode === null;
    return {
      running,
      disabled: this.isPermanentlyDisabled,
      stopped: this.isStopped,
      blocked: this.isBlocked,
      hasPendingRestart: this.restart !== null,
      consecutiveFailures: this.consecutiveFailures,
      queuedLineCount: this.waiting.length,
      queuedBytes: this.waitingSize,
      pendingDroppedCount: this.dropped,
      totalWrittenLines: this.totalWritten,
      totalDroppedLines: this.totalDropped,
    };
  }

  write(line: string): void {
    if (this.isStopped || this.isPermanentlyDisabled) return;
    if (this.waitingSize + line.length > MAX_WAITING) {
      this.dropped += 1;
      this.totalDropped += 1;
      return;
    }
    this.totalWritten += 1;
    this.waiting.push(line);
    this.waitingSize += line.length;
    this.send();
  }

  /** Lets the writer finish its file. */
  async stop(): Promise<void> {
    if (this.isStopped) return;
    this.isBlocked = false;
    this.send(true);
    this.isStopped = true;
    this.clearTimers();
    const child = this.child;
    if (!child || child.exitCode !== null || child.signalCode !== null) return;
    await new Promise<void>((resolve) => {
      const timer = setTimeout(() => child.kill(), this.stopMs);
      timer.unref?.();
      child.once("close", () => {
        clearTimeout(timer);
        resolve();
      });
      child.stdin?.end();
    });
  }

  dispose(): Promise<void> {
    return this.stop();
  }

  private clearTimers(): void {
    if (this.restart) {
      clearTimeout(this.restart);
      this.restart = null;
    }
    if (this.healthyTimer) {
      clearTimeout(this.healthyTimer);
      this.healthyTimer = null;
    }
  }

  private handleFailure(reason: string, missingBinary: boolean): void {
    if (this.isStopped || this.isPermanentlyDisabled) return;
    if (missingBinary) {
      this.isPermanentlyDisabled = true;
      this.waiting = [];
      this.waitingSize = 0;
      this.dropped = 0;
      this.clearTimers();
      console.error(`Parquet writer binary missing (${this.program}: ${reason}). Automatic restarts disabled.`);
      return;
    }
    this.consecutiveFailures += 1;
    const delayMs = computeRestartBackoffMs(this.consecutiveFailures, this.initialRestartMs, this.maxRestartMs);
    console.error(`Parquet writer stopped (${reason}). It starts again in ${delayMs / 1000} s.`);
    this.restart = setTimeout(() => {
      this.restart = null;
      this.start();
    }, delayMs);
    this.restart.unref?.();
  }

  private start(): void {
    if (this.isStopped || this.isPermanentlyDisabled) return;
    this.restart = null;
    let child: ChildProcess;
    try {
      child = this.spawnProcess(this.program, [], { cwd: this.cwd, stdio: ["pipe", "ignore", "pipe"] });
    } catch (error) {
      this.handleFailure(error instanceof Error ? error.message : String(error), isMissingBinaryError(error));
      return;
    }
    this.child = child;
    this.isBlocked = false;
    let isOver = false;
    const armHealthyReset = () => {
      if (isOver || this.isStopped || this.consecutiveFailures === 0 || this.healthyTimer) return;
      this.healthyTimer = setTimeout(() => {
        this.healthyTimer = null;
        if (!isOver && this.child === child) this.consecutiveFailures = 0;
      }, this.healthyStartMs);
      this.healthyTimer.unref?.();
    };
    const over = (reason: string, missingBinary = false) => {
      if (isOver) return;
      isOver = true;
      if (this.healthyTimer) {
        clearTimeout(this.healthyTimer);
        this.healthyTimer = null;
      }
      if (this.child === child) this.child = null;
      this.handleFailure(reason, missingBinary);
    };
    child.once("spawn", armHealthyReset);
    if (typeof child.pid === "number") armHealthyReset();
    child.once("error", (error) => over(error.message, isMissingBinaryError(error)));
    child.once("close", (code, signal) => over(`exit ${code ?? signal}`, false));
    child.stdin?.on("error", () => {});
    child.stdin?.on("drain", () => {
      this.isBlocked = false;
      this.send();
    });
    child.stderr?.setEncoding("utf8").on("data", (text: string) => console.error(`Parquet writer: ${text.trim()}`));
    this.send();
  }

  private send(all = false): void {
    if (!this.child || (this.isBlocked && !all)) return;
    let sent = 0;
    while (sent < this.waiting.length && (all || !this.isBlocked)) {
      const line = this.waiting[sent++]!;
      this.waitingSize -= line.length;
      this.isBlocked = !this.child.stdin!.write(line);
    }
    this.waiting.splice(0, sent);
    if (this.dropped > 0 && this.waiting.length === 0) {
      const line = this.droppedLine(this.dropped);
      this.dropped = 0;
      this.waiting.push(line);
      this.waitingSize += line.length;
      if (all) this.send(true);
    }
  }
}
