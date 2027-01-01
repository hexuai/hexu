import { type ChildProcess, spawn } from "node:child_process";

const RESTART_MS = 5_000;
const STOP_MS = 10_000;
/** Characters held while the writer is down or slow. Later events are dropped and counted. */
const MAX_WAITING = 64 * 1024 * 1024;

/** Keeps one writer running and hands it lines in order. */
export class WriterProcess {
  private child: ChildProcess | null = null;
  private waiting: string[] = [];
  private waitingSize = 0;
  private isBlocked = false;
  private isStopped = false;
  private restart: ReturnType<typeof setTimeout> | null = null;
  private dropped = 0;

  constructor(
    private readonly program: string,
    private readonly cwd: string,
    private readonly droppedLine: (count: number) => string,
  ) {
    this.start();
  }

  write(line: string): void {
    if (this.isStopped) return;
    if (this.waitingSize + line.length > MAX_WAITING) {
      this.dropped += 1;
      return;
    }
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
    if (this.restart) clearTimeout(this.restart);
    const child = this.child;
    if (!child || child.exitCode !== null) return;
    await new Promise<void>((resolve) => {
      const timer = setTimeout(() => child.kill(), STOP_MS);
      child.once("close", () => {
        clearTimeout(timer);
        resolve();
      });
      child.stdin!.end();
    });
  }

  private start(): void {
    const child = spawn(this.program, [], { cwd: this.cwd, stdio: ["pipe", "ignore", "pipe"] });
    this.child = child;
    this.isBlocked = false;
    let isOver = false;
    const over = (reason: string) => {
      if (isOver) return;
      isOver = true;
      this.child = null;
      if (this.isStopped) return;
      console.error(`Parquet writer stopped (${reason}). It starts again in ${RESTART_MS / 1000} s.`);
      this.restart = setTimeout(() => this.start(), RESTART_MS);
    };
    child.once("error", (error) => over(error.message));
    child.once("close", (code, signal) => over(`exit ${code ?? signal}`));
    child.stdin!.on("error", () => {});
    child.stdin!.on("drain", () => {
      this.isBlocked = false;
      this.send();
    });
    child.stderr!.setEncoding("utf8").on("data", (text: string) => console.error(`Parquet writer: ${text.trim()}`));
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
