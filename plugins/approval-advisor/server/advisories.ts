import { randomUUID } from "node:crypto";
import { defineRpc, defineSettings } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { LoopGuard, reviewTurn } from "./turn-review";

const preferences = defineSettings({
  id: "approval-advisor",
  scope: "host",
  version: 1,
  schema: z.object({
    loopThreshold: z.number().int().min(3).max(12).default(4),
    postTurnCritique: z.boolean().default(false),
  }),
});

const advisories = defineRpc({
  name: "approval-advisor.advisories",
  permissions: "workspace.read",
  input: z.object({ agentId: z.string().min(1) }).strict(),
  output: z.object({ notes: z.array(z.object({ id: z.string(), title: z.string(), text: z.string() })) }),
});
const note = z.object({ title: z.string(), text: z.string() });

export function registerAdvisories(server: PluginServerContext) {
  const settings = server.registerSettings(preferences);
  let threshold = 4;
  let critiqueEnabled = false;
  const update = (config: Awaited<ReturnType<typeof settings.read>>) => {
    threshold = config.status === "ready" ? config.values.loopThreshold : 4;
    critiqueEnabled = config.status === "ready" && config.values.postTurnCritique;
  };
  const unsubscribe = settings.subscribe(update);
  void settings.read().then(update).catch(() => {});
  type Timeline = ReturnType<PluginServerContext["paseo"]["agents"]["ref"]>["timeline"];
  const watched = new Map<string, { release: () => void; turnId: string | null }>();

  const release = (agentId: string) => {
    const watch = watched.get(agentId);
    watched.delete(agentId);
    watch?.release();
  };

  const publish = async (agentId: string, timeline: Timeline, kind: string, title: string, text: string) => {
    try {
      await timeline.append({ type: "plugin", id: randomUUID(), kind, version: 1, data: { title, text } });
    } catch {
      // Notification can still be delivered when timeline writes are unavailable.
    }
    await server.notifications.send({ title, body: text, open: { type: "agent", agentId } }).catch(() => {});
  };

  server.handle(advisories, async ({ agentId }, { paseo }) => {
    const page = await paseo.agents.ref(agentId).timeline.refetch({ direction: "tail", limit: 100 });
    return { notes: page.entries.flatMap(({ item }) => {
      if (item.type !== "plugin" || item.pluginId !== "approval-advisor") return [];
      const result = note.safeParse(item.data);
      return result.success ? [{ id: item.id, ...result.data }] : [];
    }).reverse() };
  });

  const remove = [
    server.addHook("agent.turn.before", async ({ agent, turnId }) => {
      release(agent.id);
      try {
        const timeline = server.paseo.agents.ref(agent.id).timeline;
        let guard = new LoopGuard();
        const subscription = timeline.subscribe(({ event }) => {
          try {
            if (event.type === "replacement" || event.type === "rewind" || event.type === "subscription_restored") {
              guard = new LoopGuard();
              return;
            }
            if (event.type !== "timeline" || event.item.type !== "tool_call") return;
            if (turnId && event.turnId && event.turnId !== turnId) return;
            const warning = guard.observe(event.item, threshold);
            if (warning) void publish(agent.id, timeline, "loop_warning", "Repeated tool failures", warning).catch(() => {});
          } catch {
            // Agent execution continues if the advisory cannot inspect this event.
          }
        });
        watched.set(agent.id, { release: subscription, turnId });
        subscription.ready.catch(() => {
          if (watched.get(agent.id)?.release === subscription) release(agent.id);
        });
      } catch {
        // Settings or subscription failure cannot interrupt an agent.
      }
    }),
    server.addHook("agent.turn.after", async ({ agent, turnId, outcome }) => {
      if (watched.get(agent.id)?.turnId === turnId) release(agent.id);
      if (!critiqueEnabled || !turnId || outcome.kind !== "completed") return;
      try {
        const timeline = server.paseo.agents.ref(agent.id).timeline;
        const page = await timeline.refetch({ direction: "tail", limit: 1, wholeTurns: true });
        const calls = page.entries.flatMap(({ item, turnId: entryTurn }) =>
          entryTurn === turnId && item.type === "tool_call" ? [item] : []);
        const critique = reviewTurn(calls);
        if (critique) await publish(agent.id, timeline, "post_turn_critique", "Post-turn critique", critique);
      } catch {
        // Critique is optional and fails open.
      }
    }),
    server.addHook("agent.close.after", async ({ agent }) => { release(agent.id); }),
    server.addHook("agent.archive.after", async ({ agent }) => { release(agent.id); }),
  ];
  return async () => {
    await unsubscribe();
    for (const dispose of remove) dispose();
    for (const id of watched.keys()) release(id);
  };
}
