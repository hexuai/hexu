import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import {
  listPendingVisualAsk,
  replyVisualAsk,
  visualAskToolInputSchema,
  watchVisualAsk,
} from "./shared/contracts";
import { VisualAskBroker } from "./server/broker";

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

  const removeOpenHook = server.addHook("agent.open.before", async ({ request }) => {
    if (request.purpose !== "interactive" || !request.capabilities.tools) return;
    if (request.tools.some((tool) => tool.name === "visual_ask")) return;

    const visualAskTool = defineAgentTool({
      name: "visual_ask",
      title: "Visual Ask",
      description:
        "Present an interactive native visual widget in hexu and wait for the user's structured visual response. Supported kinds: annotator (circle/arrow/box/pin on a screenshot), nudger (layout & spacing tokens), tradeoff (2D coordinate pad), ab_picker (swipe diff / side-by-side / variants), sketchpad (drag nodes & wires with sticky notes/cross-outs), priority_board (drag-to-sort columns), motion_curve (cubic-bezier easing & duration).",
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
