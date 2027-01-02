import { deadline, startProcess } from "./processes";
import { javascriptWorker, pythonWorker } from "./workers";

export type Language = "python" | "js";
export interface CellResult {
  result: string | null;
  error: string | null;
  stdout: string;
  stderr: string;
  truncated: boolean;
}

export class Kernel {
  private worker;
  private buffer = "";
  private receive?: (result: CellResult) => void;
  private reject?: (error: Error) => void;
  private closed?: Error;

  constructor(language: Language, executable: string, cwd: string) {
    const command = language === "python"
      ? [executable, "-u", "-c", pythonWorker]
      : [executable, "-e", javascriptWorker];
    this.worker = startProcess(command, cwd, true);
    this.worker.stdout.resume();
    const wire = this.worker.extra!;
    wire.setEncoding("utf8").on("data", (chunk: string) => {
      this.buffer += chunk;
      if (this.buffer.length > 512 * 1024) {
        this.fail(new Error("Kernel response exceeds the size limit."));
        return;
      }
      const end = this.buffer.indexOf("\n");
      if (end < 0) return;
      const line = this.buffer.slice(0, end);
      this.buffer = this.buffer.slice(end + 1);
      try {
        const value = JSON.parse(line) as CellResult;
        if (!value || typeof value.stdout !== "string" || typeof value.stderr !== "string") {
          throw new Error("Invalid response");
        }
        this.receive?.(value);
      } catch {
        this.fail(new Error("Invalid kernel response."));
      }
    });
    wire.on("error", (error) => this.fail(error));
    wire.on("end", () => this.fail(new Error("Kernel stream closed.")));
    void this.exited.then((error) => this.fail(error));
  }

  private fail(error: Error) {
    this.closed ??= error;
    this.reject?.(this.closed);
  }

  get exited() { return this.worker.exited; }
  get busy() { return this.receive !== undefined; }

  async eval(code: string, timeout: number, signal?: AbortSignal) {
    if (this.closed) throw this.closed;
    if (this.busy) throw new Error("This kernel is already evaluating a cell.");
    signal?.throwIfAborted();
    const reply = new Promise<CellResult>((resolve, reject) => {
      this.receive = resolve;
      this.reject = reject;
      this.worker.stdin.write(JSON.stringify({ code }) + "\n", (error) => {
        if (error) reject(error);
      });
    });
    try {
      return await deadline(reply, timeout, "Kernel evaluation", signal);
    } catch (error) {
      await this.stop();
      throw error;
    } finally {
      this.receive = undefined;
      this.reject = undefined;
    }
  }

  stop() {
    this.fail(new Error("Kernel stopped."));
    return this.worker.stop();
  }
}
