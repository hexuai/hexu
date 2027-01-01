import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { dirname, isAbsolute, join } from "node:path";

type Reply = {
  agent?: string;
  noticeID?: string;
  valid?: boolean;
  tailcatId?: string;
  inviteAllowed?: boolean;
  agentAccess?: string;
  owner?: string;
  scope?: string;
  board?: string;
  count?: number;
  error?: string;
};

type Pending = {
  resolve: (reply: Reply) => void;
  reject: (err: Error) => void;
  timer: ReturnType<typeof setTimeout>;
};

export class Bridge {
  private child?: ChildProcessWithoutNullStreams;
  private queue: Pending[] = [];
  private buffer = "";
  private closed = false;
  private checking?: { board: string; cancelled: boolean };

  constructor(private readonly dir: string) {}

  private start() {
    const program = process.env.HEXU_SHARED_BOARD_BIN ||
      join(dirname(process.execPath), process.platform === "win32" ? "hexu-shared-board.exe" : "hexu-shared-board");
    if (!isAbsolute(program)) throw new Error("Shared Board requires an absolute helper path.");
    const child = spawn(program, [this.dir], {
      cwd: this.dir,
      windowsHide: true,
      env: { SystemRoot: process.env.SystemRoot, HOME: this.dir, USERPROFILE: this.dir },
    });
    this.child = child;
    const failed = () => {
      if (this.child !== child) return;
      this.child = undefined;
      this.buffer = "";
      child.kill();
      for (const pending of this.queue.splice(0)) {
        clearTimeout(pending.timer);
        pending.reject(new Error("Shared Board unavailable. Check the bundled helper and plugin storage."));
      }
    };
    child.once("error", failed);
    child.once("close", failed);
    child.stdin.on("error", failed);
    child.stdout.on("error", failed);
    child.stderr.resume();
    child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
      if (child !== this.child) return;
      this.buffer += chunk;
      if (this.buffer.length > 2_000_000) return failed();
      for (;;) {
        const end = this.buffer.indexOf("\n");
        if (end < 0) return;
        let reply: Reply;
        try {
          reply = JSON.parse(this.buffer.slice(0, end));
        } catch {
          return failed();
        }
        this.buffer = this.buffer.slice(end + 1);
        const pending = this.queue.shift();
        if (!pending) return failed();
        clearTimeout(pending.timer);
        if (reply.error) pending.reject(new Error(reply.error));
        else pending.resolve(reply);
      }
    });
    return child;
  }

  async agent(input: { action: string; id?: string; seq?: number; text?: string },
              placement: { workspace: string; project: string }, agent: string) {
    const { action, id, seq, text } = input;
    if (!agent || !["list", "inspect", "subscribe", "unsubscribe", "read", "post"].includes(action)) {
      throw new Error("Agent action unavailable.");
    }
    const reply = await this.call({ action, id, seq, text, ...placement, agent });
    const { inviteAllowed, tailcatId, ...safe } = reply;
    if (action === "inspect" && inviteAllowed === true && tailcatId &&
        (reply.agentAccess === "read-only" || reply.agentAccess === "read-write")) {
      return { ...safe, tailcatId };
    }
    return safe;
  }

  async notify(notice: Reply, placement: { workspace: string; project: string }, send: () => Promise<unknown>) {
    if (!notice.board || !notice.agent || !notice.noticeID) return;
    const check = { board: notice.board, cancelled: false };
    this.checking = check;
    try {
      const reply = await this.call({ action: "checkNotice", ...placement, id: notice.board,
        subscriber: notice.agent, noticeID: notice.noticeID });
      if (reply.valid && !check.cancelled && !this.closed) await send();
    } finally {
      this.checking = undefined;
    }
  }

  async call(request: { action: string; id?: string; [key: string]: unknown }): Promise<Reply> {
    if (this.checking && (request.action === "archive" || request.action === "forget" ||
        (this.checking.board === request.id &&
          ["pause", "rotate", "resume", "stop", "lockdown", "agents", "unsubscribe"].includes(request.action)))) {
      this.checking.cancelled = true;
    }
    return this.request(request);
  }

  protected async request(request: object): Promise<Reply> {
    if (this.closed || this.queue.length >= 32) throw new Error("Shared Board busy or closed.");
    const child = this.child || this.start();
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => child.kill(), 10_000);
      this.queue.push({ resolve, reject, timer });
      child.stdin.write(JSON.stringify(request) + "\n");
    });
  }

  get running() { return !!this.child; }

  close() {
    this.closed = true;
    this.child?.stdin.end();
    this.child?.kill();
  }
}
