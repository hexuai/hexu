import type { ChildProcess } from "node:child_process";
import { spawnProcess, terminateProcess } from "@getpaseo/plugin/server";
import type { ImagePull } from "../shared/contracts";

/** Counts the layers in the output of `docker pull` or `podman pull` without a terminal. */
export class PullProgress {
  private readonly layers = new Map<string, boolean>();
  line = "";

  read(line: string): void {
    const text = line.trim();
    if (!text) return;
    this.line = text.slice(0, 200);
    const docker = /^([0-9a-f]{12}): (.+)$/.exec(text);
    if (docker) {
      const done = docker[2] === "Pull complete" || docker[2] === "Already exists";
      this.layers.set(docker[1], done || this.layers.get(docker[1]) === true);
      return;
    }
    const podman = /^Copying blob (?:sha256:)?([0-9a-f]{12})/.exec(text);
    if (podman) this.layers.set(podman[1], / (?:done|skipped)/.test(text));
  }

  get total(): number {
    return this.layers.size;
  }

  get done(): number {
    return [...this.layers.values()].filter(Boolean).length;
  }
}

/** Downloads one image at a time and keeps the last failure of each. */
export class ImagePuller {
  private child: ChildProcess | null = null;
  private image: string | null = null;
  private progress = new PullProgress();
  private error: string | null = null;
  private notified = 0;

  constructor(
    private readonly changed: () => void,
    private readonly spawn: typeof spawnProcess = spawnProcess,
    private readonly terminate: typeof terminateProcess = terminateProcess,
  ) {}

  status(image: string): ImagePull | null {
    if (this.image !== image || (!this.child && this.error === null)) return null;
    return {
      active: this.child !== null,
      done: this.progress.done,
      total: this.progress.total,
      line: this.progress.line,
      error: this.error,
    };
  }

  start(runtime: string, image: string): { ok: boolean; message: string | null } {
    if (this.child) {
      return this.image === image
        ? { ok: true, message: null }
        : { ok: false, message: `${this.image} is still downloading.` };
    }
    this.image = image;
    this.progress = new PullProgress();
    this.error = null;
    const child = this.spawn(runtime, ["pull", image], { stdio: ["ignore", "pipe", "pipe"] });
    this.child = child;
    let failure = "";
    const reader = (keep: boolean) => {
      let rest = "";
      return (chunk: Buffer | string) => {
        const lines = (rest + String(chunk)).split(/[\r\n]/);
        rest = lines.pop() ?? "";
        for (const line of lines) {
          this.progress.read(line);
          if (keep && line.trim()) failure = line.trim().slice(0, 400);
        }
        if (Date.now() - this.notified >= 500) {
          this.notified = Date.now();
          this.changed();
        }
      };
    };
    child.stdout?.on("data", reader(false));
    child.stderr?.on("data", reader(true));
    const end = (error: string | null) => {
      if (this.child !== child) return;
      this.child = null;
      this.error = error;
      this.changed();
    };
    child.once("error", (error: Error) => end(error.message));
    // `close` comes after the last output, `exit` may not.
    child.once("close", (code: number | null) => {
      end(code === 0 ? null : failure || `The download ended with code ${code ?? "unknown"}.`);
    });
    return { ok: true, message: null };
  }

  async dispose(): Promise<void> {
    const child = this.child;
    this.child = null;
    if (child) await this.terminate(child, "SIGTERM").catch(() => {});
  }
}
