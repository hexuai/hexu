import { describe, expect, test } from "bun:test";
import { VisualAskBroker } from "./broker";
import type { VisualAskWatchEvent } from "../shared/contracts";

function makeSub() {
  const controller = new AbortController();
  const events: VisualAskWatchEvent[] = [];
  const sub = {
    signal: controller.signal,
    push: (event: VisualAskWatchEvent) => {
      events.push(event);
    },
  };
  return { controller, events, sub };
}

describe("VisualAskBroker", () => {
  test("delivers prompt and resolves round-trip response for all 7 kinds", async () => {
    const broker = new VisualAskBroker({ defaultTimeoutMs: 5_000 });
    const { events, sub } = makeSub();
    const unsub = broker.subscribe(sub);

    const kinds = [
      "annotator",
      "nudger",
      "tradeoff",
      "ab_picker",
      "sketchpad",
      "priority_board",
      "motion_curve",
    ] as const;

    for (const kind of kinds) {
      const pending = broker.ask(
        { kind, prompt: `Test prompt for ${kind}`, params: { sample: true } },
        { agentId: "agent-1" },
      );
      const list = broker.listPending();
      expect(list.length).toBe(1);
      const reqId = list[0]!.requestId;
      expect(list[0]!.kind).toBe(kind);

      const replyRes = broker.reply({
        requestId: reqId,
        status: "submitted",
        response: { kind, picked: true },
      });
      expect(replyRes.accepted).toBe(true);

      // Duplicate reply is rejected cleanly
      const dupRes = broker.reply({
        requestId: reqId,
        status: "submitted",
        response: { duplicate: true },
      });
      expect(dupRes.accepted).toBe(false);

      const outcome = await pending;
      expect(outcome.ok).toBe(true);
      expect(outcome.status).toBe("submitted");
      expect(outcome.kind).toBe(kind);
      expect(outcome.response).toEqual({ kind, picked: true });
    }

    expect(events.some((e) => e.type === "snapshot")).toBe(true);
    expect(events.filter((e) => e.type === "prompt").length).toBe(7);
    expect(events.filter((e) => e.type === "resolved").length).toBe(7);
    unsub();
  });

  test("rejects invalid input without mutating pending queue", async () => {
    const broker = new VisualAskBroker();
    const { sub } = makeSub();
    broker.subscribe(sub);

    const outcome = await broker.ask({ kind: "unknown_widget", prompt: "" });
    expect(outcome.ok).toBe(false);
    expect(outcome.status).toBe("invalid");
    expect(broker.listPending().length).toBe(0);
  });

  test("returns unavailable when no TPUI window is subscribed", async () => {
    const broker = new VisualAskBroker();
    const outcome = await broker.ask({ kind: "tradeoff", prompt: "Balance speed vs accuracy" });
    expect(outcome.ok).toBe(false);
    expect(outcome.status).toBe("unavailable");
  });

  test("handles user cancellation and broadcasts resolved event", async () => {
    const broker = new VisualAskBroker();
    const { events, sub } = makeSub();
    broker.subscribe(sub);

    const pending = broker.ask({ kind: "priority_board", prompt: "Prioritize tasks" });
    const reqId = broker.listPending()[0]!.requestId;
    expect(broker.reply({ requestId: reqId, status: "cancelled", reason: "Not now" }).accepted).toBe(true);

    const outcome = await pending;
    expect(outcome.ok).toBe(false);
    expect(outcome.status).toBe("cancelled");
    expect(outcome.message).toBe("Not now");
    expect(events.at(-1)).toEqual({ type: "resolved", requestId: reqId, status: "cancelled" });
  });

  test("times out cleanly and removes pending request", async () => {
    const broker = new VisualAskBroker({ defaultTimeoutMs: 30 });
    const { sub } = makeSub();
    broker.subscribe(sub);

    const outcome = await broker.ask({ kind: "motion_curve", prompt: "Tune easing" }, { timeoutMs: 30 });
    expect(outcome.ok).toBe(false);
    expect(outcome.status).toBe("timeout");
    expect(broker.listPending().length).toBe(0);
  });

  test("resolves pending requests as disconnected when last UI disconnects", async () => {
    const broker = new VisualAskBroker();
    const { controller, sub } = makeSub();
    broker.subscribe(sub);

    const pending = broker.ask({ kind: "sketchpad", prompt: "Sketch data flow" });
    expect(broker.listPending().length).toBe(1);
    controller.abort();

    const outcome = await pending;
    expect(outcome.ok).toBe(false);
    expect(outcome.status).toBe("disconnected");
    expect(broker.listPending().length).toBe(0);
  });
});
