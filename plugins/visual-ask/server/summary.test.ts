import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import {
  managerSummary,
  replyVisualAsk,
  watchVisualAsk,
  type VisualAskWatchEvent,
} from "../shared/contracts";

type RegisteredHandler = (input: unknown, ctx: unknown) => unknown | Promise<unknown>;
type OpenHook = (payload: {
  request: {
    agentId: string;
    purpose: string;
    capabilities: { tools: boolean };
    tools: Array<{ name: string; execute: (args: unknown, ctx: { signal?: AbortSignal }) => Promise<unknown> }>;
  };
}) => Promise<{ tools: Array<{ name: string; execute: (args: unknown, ctx: { signal?: AbortSignal }) => Promise<unknown> }> } | void>;

function setupVisualAsk() {
  const handlers = new Map<string, RegisteredHandler>();
  let openHook: OpenHook | undefined;
  const dispose = contribute({
    host: { id: "host-1", label: "Host" },
    dataDir: "/tmp",
    paseo: {},
    handle(contract: { name: string }, handler: RegisteredHandler) {
      handlers.set(contract.name, handler);
    },
    addHook(name: string, fn: OpenHook) {
      if (name === "agent.open.before") openHook = fn;
      return () => {};
    },
  } as unknown as PluginServerContext);
  return {
    summaryHandler: handlers.get(managerSummary.name)!,
    watchHandler: handlers.get(watchVisualAsk.name)!,
    replyHandler: handlers.get(replyVisualAsk.name)!,
    openHook: openHook!,
    dispose,
  };
}

describe("visual-ask manager.summary contract", () => {
  test("declares managerSummary in manifest and serves headless zero-UI empty snapshot", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { id: string; managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "visual-ask",
      description: expect.any(String),
    });

    const { summaryHandler, dispose } = setupVisualAsk();
    try {
      expect(summaryHandler).toBeDefined();
      const raw = await summaryHandler({}, { paseo: {} });
      const parsed = managerSummary.output.parse(raw);
      expect(parsed.id).toBe("visual-ask");
      expect(parsed.version).toBe(1);
      expect(parsed.status).toBe("ok");
      expect(parsed.dataAt).toBeTruthy();
      expect(parsed.summary).toEqual({
        subscriberCount: 0,
        uiConnected: false,
        pendingCount: 0,
        byKind: {},
        oldestPendingAt: null,
        pending: [],
      });
    } finally {
      dispose();
    }
  });

  test("serves populated pending queue counts and redacts all canary secrets in prompts, titles, params, and IDs", async () => {
    const { summaryHandler, watchHandler, replyHandler, openHook, dispose } = setupVisualAsk();
    const controller = new AbortController();
    const events: VisualAskWatchEvent[] = [];

    const titleCanary = "CANARY_SECRET_TITLE_Bearer_xyz";
    const promptCanary = "Inspect token=CANARY_PROMPT_SECRET_12345 and sk-FIXTURE256A2";
    const paramCanary = "CANARY_PARAM_API_KEY_ghp_FIXTURE409";
    const agentSecretCanary = "sk-FIXTUREAA9F5";

    try {
      const cleanupWatch = await watchHandler(
        {},
        {
          paseo: {},
          signal: controller.signal,
          push: async (event: VisualAskWatchEvent) => {
            events.push(event);
          },
        },
      );

      const hooked1 = await openHook({
        request: {
          agentId: "agent-safe-1",
          purpose: "interactive",
          capabilities: { tools: true },
          tools: [],
        },
      });
      const hooked2 = await openHook({
        request: {
          agentId: `agent-${agentSecretCanary}`,
          purpose: "interactive",
          capabilities: { tools: true },
          tools: [],
        },
      });
      const tool1 = hooked1!.tools.find((t) => t.name === "visual_ask")!;
      const tool2 = hooked2!.tools.find((t) => t.name === "visual_ask")!;

      const ask1 = tool1.execute(
        {
          kind: "annotator",
          title: titleCanary,
          prompt: promptCanary,
          params: { apiKey: paramCanary, screenshotUrl: "https://user:CANARYPASS@internal/img.png" },
          timeoutMs: 10_000,
        },
        {},
      );
      const ask2 = tool2.execute(
        {
          kind: "tradeoff",
          title: "Another CANARY_TITLE_2",
          prompt: "Secret prompt CANARY_EMAIL alice@secret.example",
          params: { bearer: "Bearer CANARY_BEARER_TOKEN" },
          timeoutMs: 10_000,
        },
        {},
      );

      const parsed = managerSummary.output.parse(await summaryHandler({}, { paseo: {} }));
      expect(parsed.status).toBe("ok");
      expect(parsed.summary).toMatchObject({
        subscriberCount: 1,
        uiConnected: true,
        pendingCount: 2,
        byKind: {
          annotator: 1,
          tradeoff: 1,
        },
      });
      expect(parsed.summary?.oldestPendingAt).toBeTruthy();

      const pendingRows = parsed.summary?.pending as Array<Record<string, unknown>>;
      expect(pendingRows).toHaveLength(2);
      expect(pendingRows[0]).toMatchObject({
        kind: "annotator",
        agentId: "agent-safe-1",
      });
      expect(pendingRows[0]).not.toHaveProperty("prompt");
      expect(pendingRows[0]).not.toHaveProperty("params");
      expect(pendingRows[0]).not.toHaveProperty("title");

      const serialized = JSON.stringify(parsed);
      for (const secret of [
        titleCanary,
        promptCanary,
        "CANARY_PROMPT_SECRET_12345",
        "CANARYKEY987654321",
        paramCanary,
        "CANARYPASS",
        "CANARY_TITLE_2",
        "alice@secret.example",
        "CANARY_BEARER_TOKEN",
        agentSecretCanary,
      ]) {
        expect(serialized).not.toContain(secret);
      }

      // Resolve both pending prompts and verify summary returns to clean empty queue
      for (const row of pendingRows) {
        await replyHandler(
          { requestId: String(row.requestId), status: "cancelled", reason: "Done" },
          { paseo: {} },
        );
      }
      await Promise.all([ask1, ask2]);

      if (typeof cleanupWatch === "function") cleanupWatch();
      const after = managerSummary.output.parse(await summaryHandler({}, { paseo: {} }));
      expect(after.summary).toEqual({
        subscriberCount: 0,
        uiConnected: false,
        pendingCount: 0,
        byKind: {},
        oldestPendingAt: null,
        pending: [],
      });
    } finally {
      controller.abort();
      dispose();
    }
  });
});
