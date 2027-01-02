import { createServer, type AddressInfo, type Socket } from "node:net";
import type { Readable, Writable } from "node:stream";
import { deadline, startProcess, type WorkerProcess } from "./processes";

type Fields = Record<string, unknown>;
const maxBody = 4 * 1024 * 1024;
const maxHeader = 8192;

export function encodeFrame(message: Fields) {
  const body = Buffer.from(JSON.stringify(message));
  return Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`), body]);
}

export class Decoder {
  private pending = Buffer.alloc(0);
  private length: number | undefined;

  push(chunk: Buffer, receive: (message: Fields) => void) {
    this.pending = Buffer.concat([this.pending, chunk]);
    while (this.pending.length) {
      if (this.length === undefined) {
        const end = this.pending.indexOf("\r\n\r\n");
        if (end < 0 && this.pending.length <= maxHeader) return;
        if (end < 0 || end > maxHeader) throw new Error("DAP header exceeds the size limit.");
        const headers = this.pending.subarray(0, end).toString("ascii").split("\r\n");
        const lengths = headers.filter((line) => /^content-length\s*:/i.test(line));
        const match = lengths[0]?.match(/^Content-Length:[ \t]*(\d+)[ \t]*$/i);
        const length = Number(match?.[1]);
        if (lengths.length !== 1 || !Number.isSafeInteger(length) || length < 1 || length > maxBody) {
          throw new Error("Invalid DAP Content-Length.");
        }
        this.pending = this.pending.subarray(end + 4);
        this.length = length;
      }
      if (this.pending.length < this.length) return;
      const message = JSON.parse(this.pending.subarray(0, this.length).toString("utf8"));
      this.pending = this.pending.subarray(this.length);
      this.length = undefined;
      if (!message || typeof message !== "object" || Array.isArray(message)) {
        throw new Error("Invalid DAP message.");
      }
      receive(message);
    }
  }
}

export class Debugger {
  private seq = 0;
  private pending = new Map<number, { resolve(body: Fields): void; reject(error: Error): void }>();
  private closed: Error | undefined;
  private ready: Promise<void>;
  private markReady!: () => void;
  private stopping: Promise<void> | undefined;
  private input?: Writable;
  private socket?: Socket;
  private worker?: WorkerProcess;
  private cancelConnect?: () => void;
  events: Fields[] = [];
  threadId?: number;
  state = "launching";

  constructor(private timeout: number) {
    this.ready = new Promise((resolve) => { this.markReady = resolve; });
  }

  async connect(command: string[], cwd: string, delve: boolean, signal?: AbortSignal) {
    if (!delve) {
      const worker = this.spawn(command, cwd);
      this.bind(worker.stdout, worker.stdin);
      return;
    }
    const listener = createServer({ pauseOnConnect: true });
    const connection = new Promise<Socket>((resolve, reject) => {
      listener.once("error", reject);
      listener.once("connection", (socket) => {
        this.socket = socket;
        listener.close();
        resolve(socket);
      });
      this.cancelConnect = () => reject(new Error("Debugger disconnected."));
      listener.listen(0, "127.0.0.1", () => {
        if (this.stopping || signal?.aborted) return this.cancelConnect?.();
        const port = (listener.address() as AddressInfo).port;
        try {
          const worker = this.spawn([...command, "dap", `--client-addr=127.0.0.1:${port}`], cwd);
          worker.stdout.resume();
          void worker.exited.then(reject);
        } catch (error) {
          reject(error);
        }
      });
    });
    try {
      const socket = await deadline(connection, this.timeout, "Delve connection", signal);
      this.bind(socket, socket);
      socket.resume();
    } finally {
      this.cancelConnect = undefined;
      listener.close();
    }
  }

  private spawn(command: string[], cwd: string) {
    const worker = this.worker = startProcess(command, cwd);
    void worker.exited.then((error) => this.fail(error));
    return worker;
  }

  private bind(output: Readable, input: Writable) {
    this.input = input;
    const decoder = new Decoder();
    output.on("data", (chunk: Buffer) => {
      try { decoder.push(chunk, (message) => this.receive(message)); }
      catch (error) { this.fail(error instanceof Error ? error : new Error(String(error))); }
    });
    output.on("error", (error) => this.fail(error));
    output.on("end", () => this.fail(new Error("DAP stream closed.")));
    input.on("error", (error) => this.fail(error));
  }

  private fail(error: Error) {
    this.closed ??= error;
    for (const request of this.pending.values()) request.reject(this.closed);
    this.pending.clear();
  }

  private receive(message: Fields) {
    const body = (message.body ?? {}) as Fields;
    if (message.type === "response") {
      const request = this.pending.get(Number(message.request_seq));
      if (message.success === true) request?.resolve(body);
      else request?.reject(new Error(String(message.message ?? "DAP request failed.")));
    } else if (message.type === "event") {
      if (message.event === "initialized") this.markReady();
      if (message.event === "stopped") {
        this.state = "stopped";
        this.threadId = typeof body.threadId === "number" ? body.threadId : undefined;
      }
      if (message.event === "continued") this.state = "running";
      if (message.event === "terminated" || message.event === "exited") this.state = "terminated";
      if (message.event !== "output") {
        this.events.push({ event: message.event, ...(message.event === "stopped" ? {
          reason: body.reason, threadId: body.threadId,
        } : {}) });
        if (this.events.length > 12) this.events.shift();
      }
    } else if (message.type === "request") {
      this.input?.write(encodeFrame({
        seq: ++this.seq, type: "response", request_seq: message.seq,
        command: message.command, success: false, message: "Client request is unsupported.",
      }));
    }
  }

  async request(command: string, args: Fields, signal?: AbortSignal, timeout = this.timeout) {
    if (!this.input || this.closed) throw this.closed ?? new Error("DAP transport is unavailable.");
    signal?.throwIfAborted();
    const seq = ++this.seq;
    const response = new Promise<Fields>((resolve, reject) => {
      this.pending.set(seq, { resolve, reject });
      this.input!.write(encodeFrame({ seq, type: "request", command, arguments: args }),
        (error) => { if (error) reject(error); });
    });
    try {
      return await deadline(response, timeout, `DAP ${command}`, signal);
    } finally {
      this.pending.delete(seq);
    }
  }

  async launch(adapter: string, args: Fields, breakpoints: Fields[], signal?: AbortSignal) {
    const capabilities = await this.request("initialize", {
      adapterID: adapter, clientID: "hexu", pathFormat: "path",
      linesStartAt1: true, columnsStartAt1: true, supportsRunInTerminalRequest: false,
    }, signal);
    const launch = this.request("launch", args, signal);
    const configure = async () => {
      await deadline(this.ready, this.timeout, "DAP initialized event", signal);
      for (const source of breakpoints) await this.request("setBreakpoints", source, signal);
      if (capabilities.supportsConfigurationDoneRequest === true) {
        await this.request("configurationDone", {}, signal);
      }
    };
    await Promise.all([launch, configure()]);
    if (this.state === "launching") this.state = "running";
  }

  async thread(explicit: number | undefined, signal?: AbortSignal) {
    if (explicit !== undefined) return explicit;
    if (this.threadId !== undefined) return this.threadId;
    const { threads } = await this.request("threads", {}, signal);
    const id = (threads as Array<{ id: number }> | undefined)?.[0]?.id;
    if (id === undefined) throw new Error("The adapter reported no threads.");
    return id;
  }

  get exited() { return this.worker?.exited; }

  stop() {
    return this.stopping ??= (async () => {
      this.cancelConnect?.();
      try {
        await this.request("disconnect", { terminateDebuggee: true }, undefined, 500);
      } catch {
        // A broken or unresponsive adapter still needs to be reaped.
      } finally {
        this.fail(new Error("Debugger disconnected."));
        this.socket?.destroy();
        await this.worker?.stop();
      }
    })();
  }
}
