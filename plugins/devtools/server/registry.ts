import { randomUUID } from "node:crypto";

export type Kind = "dap" | "kernel";

export interface Entry<T> {
  id: string;
  owner: string;
  kind: Kind;
  label: string;
  worker: T;
  state(): string;
  stop(): Promise<void>;
}

export class Registry {
  private entries = new Map<string, Entry<unknown>>();
  private stopping = new Map<string, Promise<boolean>>();
  private closed = false;
  private activity: Array<{ id: string; label: string; outcome: string; at: number }> = [];

  add<T>(entry: Omit<Entry<T>, "id">) {
    if (this.closed) throw new Error("DevTools is stopping.");
    const registered = { ...entry, id: randomUUID() };
    this.entries.set(registered.id, registered);
    return registered;
  }

  list() { return [...this.entries.values()]; }

  record(label: string, outcome: string) {
    this.activity.unshift({ id: randomUUID(), label, outcome, at: Date.now() });
    if (this.activity.length > 30) this.activity.pop();
  }

  snapshot() {
    return {
      workers: this.list().map(({ id, owner, kind, label, state }) => ({
        id, owner, kind, label, state: this.stopping.has(id) ? "stopping" : state(),
      })),
      activity: this.activity,
    };
  }

  stop(id: string): Promise<boolean> {
    const pending = this.stopping.get(id);
    if (pending) return pending;
    const entry = this.entries.get(id);
    if (!entry) return Promise.resolve(false);
    const stopped = entry.stop().then(() => true).finally(() => {
      this.entries.delete(id);
      this.stopping.delete(id);
    });
    this.stopping.set(id, stopped);
    return stopped;
  }

  async stopWhere(match: (entry: Entry<unknown>) => boolean) {
    await Promise.allSettled(this.list().filter(match).map(({ id }) => this.stop(id)));
  }

  async shutdown() {
    this.closed = true;
    await this.stopWhere(() => true);
  }
}
