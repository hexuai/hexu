import { randomUUID } from "node:crypto";
import {
  visualAskToolInputSchema,
  type VisualAskKind,
  type VisualAskPendingRequest,
  type VisualAskReplyInput,
  type VisualAskToolInput,
  type VisualAskWatchEvent,
} from "../shared/contracts";

export interface VisualAskSubscriber {
  push: (event: VisualAskWatchEvent) => void | Promise<void>;
  signal: AbortSignal;
}

export interface VisualAskOutcome {
  ok: boolean;
  requestId: string;
  kind: VisualAskKind;
  status: "submitted" | "cancelled" | "timeout" | "unavailable" | "disconnected" | "invalid";
  response?: unknown;
  message?: string;
}

interface PendingEntry {
  request: VisualAskPendingRequest;
  finish: (outcome: VisualAskOutcome) => void;
}

const DEFAULT_TITLES: Record<VisualAskKind, string> = {
  annotator: "Annotate Screenshot",
  nudger: "Adjust Layout & Spacing",
  tradeoff: "Choose Tradeoff Balance",
  ab_picker: "Compare Variants",
  sketchpad: "Sketch Flow & Architecture",
  priority_board: "Sort Priorities",
  motion_curve: "Tune Motion Curve",
};

const DEFAULT_TIMEOUT_MS = 300_000;
const MAX_PENDING_REQUESTS = 16;

export function defaultTitleForKind(kind: VisualAskKind): string {
  return DEFAULT_TITLES[kind];
}

export class VisualAskBroker {
  private subscribers = new Set<VisualAskSubscriber>();
  private pending = new Map<string, PendingEntry>();
  private readonly defaultTimeoutMs: number;

  constructor(opts?: { defaultTimeoutMs?: number }) {
    this.defaultTimeoutMs = opts?.defaultTimeoutMs ?? DEFAULT_TIMEOUT_MS;
  }

  subscriberCount(): number {
    return this.liveSubscribers().length;
  }

  listPending(): VisualAskPendingRequest[] {
    return [...this.pending.values()].map((entry) => entry.request);
  }

  subscribe(subscriber: VisualAskSubscriber): () => void {
    this.subscribers.add(subscriber);
    const onAbort = () => this.unsubscribe(subscriber);
    subscriber.signal.addEventListener("abort", onAbort, { once: true });
    void this.safePush(subscriber, {
      type: "snapshot",
      pending: this.listPending(),
    });
    return () => {
      subscriber.signal.removeEventListener("abort", onAbort);
      this.unsubscribe(subscriber);
    };
  }

  private unsubscribe(subscriber: VisualAskSubscriber) {
    if (!this.subscribers.delete(subscriber)) return;
    if (this.liveSubscribers().length === 0 && this.pending.size > 0) {
      for (const entry of [...this.pending.values()]) {
        entry.finish({
          ok: false,
          requestId: entry.request.requestId,
          kind: entry.request.kind,
          status: "disconnected",
          message: "All connected TPUI windows closed before Visual Ask completed.",
        });
      }
    }
  }

  ask(
    rawInput: unknown,
    opts?: { agentId?: string; signal?: AbortSignal; timeoutMs?: number },
  ): Promise<VisualAskOutcome> {
    const parsed = visualAskToolInputSchema.safeParse(rawInput);
    if (!parsed.success) {
      return Promise.resolve({
        ok: false,
        requestId: "",
        kind: "annotator",
        status: "invalid",
        message: parsed.error.issues.map((i) => `${i.path.join(".") || "input"}: ${i.message}`).join("; "),
      });
    }
    const input: VisualAskToolInput = parsed.data;
    const live = this.liveSubscribers();
    if (live.length === 0) {
      return Promise.resolve({
        ok: false,
        requestId: "",
        kind: input.kind,
        status: "unavailable",
        message: "No TPUI window is connected with Visual Ask support.",
      });
    }
    if (this.pending.size >= MAX_PENDING_REQUESTS) {
      return Promise.resolve({
        ok: false,
        requestId: "",
        kind: input.kind,
        status: "unavailable",
        message: "Too many pending Visual Ask prompts. Wait for an active prompt to complete.",
      });
    }

    const requestId = randomUUID();
    const request: VisualAskPendingRequest = {
      requestId,
      kind: input.kind,
      title: input.title ?? defaultTitleForKind(input.kind),
      prompt: input.prompt,
      params: input.params ?? {},
      ...(opts?.agentId ? { agentId: opts.agentId } : {}),
      createdAt: new Date().toISOString(),
    };

    const timeoutMs = opts?.timeoutMs ?? input.timeoutMs ?? this.defaultTimeoutMs;

    return new Promise((resolve) => {
      const onTimeout = () => {
        finish({
          ok: false,
          requestId,
          kind: request.kind,
          status: "timeout",
          message: `Visual Ask timed out after ${Math.round(timeoutMs / 1000)}s.`,
        });
      };
      const onAbort = () => {
        finish({
          ok: false,
          requestId,
          kind: request.kind,
          status: "cancelled",
          message: "Visual Ask request was aborted.",
        });
      };

      const timer = setTimeout(onTimeout, timeoutMs);
      const finish = (outcome: VisualAskOutcome) => {
        if (!this.pending.delete(requestId)) return;
        clearTimeout(timer);
        opts?.signal?.removeEventListener("abort", onAbort);
        const resolvedStatus =
          outcome.status === "submitted" ||
          outcome.status === "cancelled" ||
          outcome.status === "timeout" ||
          outcome.status === "disconnected"
            ? outcome.status
            : "cancelled";
        this.broadcast({ type: "resolved", requestId, status: resolvedStatus });
        resolve(outcome);
      };

      this.pending.set(requestId, { request, finish });
      if (opts?.signal) {
        if (opts.signal.aborted) {
          onAbort();
          return;
        }
        opts.signal.addEventListener("abort", onAbort, { once: true });
      }
      this.broadcast({ type: "prompt", request });
    });
  }

  reply(input: VisualAskReplyInput): { accepted: boolean; message?: string } {
    const entry = this.pending.get(input.requestId);
    if (!entry) {
      return { accepted: false, message: "No matching pending Visual Ask request." };
    }
    if (input.status === "submitted") {
      entry.finish({
        ok: true,
        requestId: input.requestId,
        kind: entry.request.kind,
        status: "submitted",
        response: input.response ?? {},
      });
      return { accepted: true };
    }
    entry.finish({
      ok: false,
      requestId: input.requestId,
      kind: entry.request.kind,
      status: "cancelled",
      message: input.reason?.trim() || "Cancelled by user.",
    });
    return { accepted: true };
  }

  clear() {
    for (const entry of [...this.pending.values()]) {
      entry.finish({
        ok: false,
        requestId: entry.request.requestId,
        kind: entry.request.kind,
        status: "disconnected",
        message: "Visual Ask plugin stopped.",
      });
    }
    this.subscribers.clear();
  }

  private liveSubscribers(): VisualAskSubscriber[] {
    return [...this.subscribers].filter((sub) => !sub.signal.aborted);
  }

  private broadcast(event: VisualAskWatchEvent) {
    for (const sub of this.liveSubscribers()) {
      void this.safePush(sub, event);
    }
  }

  private async safePush(sub: VisualAskSubscriber, event: VisualAskWatchEvent) {
    if (sub.signal.aborted) return;
    try {
      await sub.push(event);
    } catch {
      this.unsubscribe(sub);
    }
  }
}
