import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import {
  VISUAL_ASK_SUMMARY_DESCRIPTION,
  listPendingVisualAsk,
  managerSummary,
  replyVisualAsk,
  visualAskToolInputSchema,
  watchVisualAsk,
} from "./shared/contracts";
import { VisualAskBroker } from "./server/broker";

const ANSI_OSC_RE = /(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c\n]*(?:\x07|\x1b\\|\x9c)?/g;
const ANSI_CSI_RE = /(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]/g;
const ANSI_ESC_RE = /\x1b[ -/]*[0-~]/g;
const INLINE_CONTROL_RE = /[\x00-\x1f\x7f]+/g;

function sanitizeIdentifier(raw: string, maxLen = 64): string {
  const cleaned = raw
    .replace(ANSI_OSC_RE, "")
    .replace(ANSI_CSI_RE, "")
    .replace(ANSI_ESC_RE, "")
    .replace(INLINE_CONTROL_RE, " ")
    .replace(/\s+/g, " ")
    .trim();
  const redacted = cleaned
    .replace(/([a-z][a-z0-9+.-]*:\/\/)[^/\s@]+@/gi, "$1")
    .replace(/-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?(?:-----END [^-]*PRIVATE KEY-----|$)/gi, "[redacted]")
    .replace(/\bBearer\s+[A-Za-z0-9._~+/=-]+/gi, "Bearer [redacted]")
    .replace(
      /\b(?:sk-ant-[A-Za-z0-9_-]{8,}|sk-[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9_]{16,}|github_pat_[A-Za-z0-9_]{16,}|glpat-[A-Za-z0-9_-]{12,}|xox[baprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16})\b/g,
      "[redacted]",
    )
    .replace(/\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*/g, "[redacted]")
    .replace(
      /\b([\w.-]*(?:password|passwd|token|secret|api[_-]?key|access[_-]?key|private[_-]?key|authorization|cookie|credentials?|prompt))["']?\s*[:=]\s*(?:"(?:[^"\\]|\\.)*"|'[^']*'|[^&\s,;]+)/gi,
      "$1=[redacted]",
    )
    .replace(/\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g, "[email redacted]");
  return redacted.length > maxLen ? `${redacted.slice(0, Math.max(0, maxLen - 3))}...` : redacted;
}

export default function contribute(server: PluginServerContext) {
  const broker = new VisualAskBroker();

  server.handle(watchVisualAsk, async (_input, { push, signal }) => {
    const unsubscribe = broker.subscribe({ push, signal });
    return () => {
      unsubscribe();
    };
  });

  server.handle(replyVisualAsk, async (input) => {
    return broker.reply(input);
  });

  server.handle(listPendingVisualAsk, async () => {
    return { pending: broker.listPending() };
  });

  server.handle(managerSummary, () => {
    const subscriberCount = broker.subscriberCount();
    const pending = broker.listPending();
    const byKind: Record<string, number> = {};
    let oldestPendingAt: string | null = null;
    let oldestPendingMs = Number.POSITIVE_INFINITY;

    for (const entry of pending) {
      byKind[entry.kind] = (byKind[entry.kind] ?? 0) + 1;
      const ms = Date.parse(entry.createdAt);
      if (Number.isFinite(ms) && ms < oldestPendingMs) {
        oldestPendingMs = ms;
        oldestPendingAt = new Date(ms).toISOString();
      }
    }

    return {
      version: 1 as const,
      id: "visual-ask" as const,
      description: VISUAL_ASK_SUMMARY_DESCRIPTION,
      status: "ok" as const,
      dataAt: new Date().toISOString(),
      summary: {
        subscriberCount,
        uiConnected: subscriberCount > 0,
        pendingCount: pending.length,
        byKind,
        oldestPendingAt,
        pending: pending.slice(0, 16).map((entry) => ({
          requestId: sanitizeIdentifier(entry.requestId),
          kind: entry.kind,
          agentId: entry.agentId ? sanitizeIdentifier(entry.agentId) : null,
          createdAt: entry.createdAt,
        })),
      },
    };
  });

  const removeOpenHook = server.addHook("agent.open.before", async ({ request }) => {
    if (request.purpose !== "interactive" || !request.capabilities.tools) return;
    if (request.tools.some((tool) => tool.name === "visual_ask")) return;

    const visualAskTool = defineAgentTool({
      name: "visual_ask",
      title: "Visual Ask",
      description:
        "Show a native visual widget in hexu and wait for the user's structured reply. Kinds: annotator (circle/arrow/box/pin on a screenshot), nudger (layout, spacing tokens), tradeoff (2D pad), ab_picker (swipe diff, side-by-side, variants), sketchpad (drag nodes, wires, sticky notes, cross-outs), priority_board (drag-to-sort columns), motion_curve (cubic-bezier easing, duration).",
      input: visualAskToolInputSchema,
      async execute(args, context) {
        const outcome = await broker.ask(args, {
          agentId: request.agentId,
          signal: context.signal,
        });
        return {
          text: JSON.stringify(outcome, null, 2),
          structuredContent: outcome,
          ...(outcome.ok ? {} : { isError: outcome.status === "invalid" || outcome.status === "unavailable" }),
        };
      },
    });

    return {
      ...request,
      tools: [...request.tools, visualAskTool],
    };
  });

  return () => {
    removeOpenHook();
    broker.clear();
  };
}
