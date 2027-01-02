import { defineRpc, defineSubscription } from "@getpaseo/plugin";
import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { Service } from "./server/service";
import { Store } from "./server/store";
import { buildAgentFreezeSummary } from "./server/summary";
import { managerSummary } from "./shared/contracts";

const id = z.string().regex(/^[a-zA-Z0-9_-]{1,128}$/);
const one = z.object({ agentId: id }).strict();
const none = z.object({}).strict();
const freeze = one.extend({
  mode: z.enum(["auto", "suspend", "checkpoint"]).default("auto"),
  trim: z.boolean().optional(),
  kind: z
    .enum([
      "memory",
      "criu-image",
      "durable-session",
      "microvm-snapshot",
      "microvm-guest-criu",
      "microvm-durable-session",
    ])
    .optional(),
});
const remove = one.extend({ confirm: z.literal(true) });
const output = z.record(z.string(), z.unknown());
const watch = defineSubscription({ name: "agent_freeze.watch", input: one, event: output });

export default function contribute(server: PluginServerContext) {
  const service = new Service(new Store(server.dataDir));
  server.handle(defineRpc({ name: "agent_freeze.dashboard", input: none, output }), async (_, ctx) => ({
    ...(await service.dashboard(ctx.paseo)),
  }));
  server.handle(managerSummary, () =>
    buildAgentFreezeSummary(server.dataDir, {
      watcherCount: service.subscriberCount,
      probeCapabilities: () => service.capabilities(),
    }),
  );
  server.handle(watch, ({ agentId }, ctx) => {
    let revision = 0;
    const update = () => {
      const current = ++revision;
      void service
        .dashboard(ctx.paseo, agentId)
        .then((data) => {
          if (!ctx.signal.aborted && revision === current) ctx.push({ ...data });
        })
        .catch(() => {
          if (!ctx.signal.aborted && revision === current) ctx.push({ memory: null });
        });
    };
    update();
    return service.subscribe(update);
  });

  type Api = PluginServerContext["paseo"];
  function action<S extends z.ZodType>(
    name: string,
    description: string,
    input: S,
    run: (api: Api, args: z.output<S>, caller?: string) => Promise<object>
  ) {
    server.handle(defineRpc({ name, input, output }), async (args, ctx) => ({ ...(await run(ctx.paseo, args)) }));
    return (caller: string) =>
      defineAgentTool({
        name,
        description: "Experimental. " + description,
        input,
        async execute(args, context) {
          try {
            const result = { ...(await run(context.paseo, args, caller)) };
            return { text: JSON.stringify(result), structuredContent: result };
          } catch (error) {
            return { text: String(error), isError: true };
          }
        },
      });
  }
  const tools = [
    action("agent_freeze_capabilities", "Probe freeze engines.", one.partial(), (api, a) =>
      service.capabilities(a.agentId, api)
    ),
    action(
      "agent_freeze",
      "Pause another agent. Auto keeps RAM. Disk session ends commands. Trim Windows RAM.",
      freeze,
      (api, a, caller) => service.freeze(api, a.agentId, a.mode, a.trim, a.kind, caller)
    ),
    action("agent_resume", "Thaw or restore.", one, (api, a) => service.resume(api, a.agentId)),
    action("agent_freeze_list", "List freezes and sizes.", none, () => service.list()),
    action("agent_checkpoint_delete", "Permanently delete checkpoint. Confirm first.", remove, (_, a) =>
      service.delete(a.agentId)
    ),
  ];
  return server.addHook("agent.open.before", async ({ request }) => {
    if (request.purpose !== "interactive" || !request.capabilities.tools) return;
    const existing = new Set(request.tools.map((t) => t.name));
    return {
      ...request,
      tools: [...request.tools, ...tools.map((make) => make(request.agentId)).filter((t) => !existing.has(t.name))],
    };
  });
}
