import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { Bridge } from "./server/bridge";
import { control, safety } from "./shared/contracts";

type Api = PluginServerContext["paseo"];

async function scope(api: Api, id?: string | null) {
  if (!id) throw new Error("Workspace required.");
  const ws = await api.workspaces.ref(id).refresh();
  if (!ws || ws.id !== id || ws.archivingAt) throw new Error("Workspace unavailable.");
  return { workspace: id, project: ws.projectId || "" };
}

export default function contribute(server: PluginServerContext) {
  const bridge = new Bridge(server.dataDir);
  server.handle(control, async (input, { paseo, origin, account }) => {
    if (account.service || origin.agentId || origin.scheduleId || origin.transport === "plugin") {
      throw new Error("Use the Shared Board panel.");
    }
    if (input.action === "invite" && input.enabled && account.id !== "owner") {
      throw new Error("Only the host owner can reveal invites to agents.");
    }
    const placement = await scope(paseo, input.workspace);
    const reply = await bridge.call({ ...input, ...placement });
    return { ...reply, safety };
  });

  const tool = defineAgentTool({
    name: "shared_board",
    description: "Shared boards. " + safety,
    input: z.object({
      action: z.enum(["list", "inspect", "subscribe", "unsubscribe", "read", "post"]),
      id: z.string().max(24).optional(),
      seq: z.number().int().nonnegative().optional().describe("Read after cursor"),
      text: z.string().max(4096).optional(),
    }),
    async execute(input, { agent, paseo }) {
      try {
        const placement = await scope(paseo, agent.workspaceId);
        const reply = await bridge.agent(input, placement, agent.id);
        const result = { safety, ...reply };
        return { text: JSON.stringify(result), structuredContent: result };
      } catch (error) {
        return { text: safety + " " + (error instanceof Error ? error.message : "Board unavailable."), isError: true };
      }
    },
  });
  const remove = server.addHook("agent.open.before", async ({ request }) => {
    if (!request.workspaceId || request.purpose !== "interactive" || !request.capabilities.tools ||
        request.capabilities.disabledTools.includes(tool.name) || request.tools.some(t => t.name === tool.name)) return;
    return { ...request, tools: [...request.tools, tool] };
  });

  const archive = server.addHook("workspace.archive.after", async ({ workspace }) => {
    if (bridge.running) await bridge.call({ action: "archive", workspace: workspace.id });
  });
  const forget = server.addHook("agent.archive.after", async ({ agent }) => {
    await bridge.call({ action: "forget", agent: agent.id });
  });

  let sending = false;
  const timer = setInterval(async () => {
    if (!bridge.running || sending) return;
    sending = true;
    try {
      const notice = await bridge.call({ action: "wake" });
      if (!notice.agent || !notice.board) return;
      const ref = server.paseo.agents.ref(notice.agent);
      const current = await ref.refresh();
      if (!current || current.agent.archivedAt) return;
      const placement = await scope(server.paseo, current.agent.workspaceId);
      if ((notice.scope === "workspace" ? placement.workspace : placement.project) !== notice.owner) return;
      await bridge.notify(notice, placement, () => ref.send(
        safety + " Board " + notice.board + ": " + notice.count + " new.",
        { activeTurnBehavior: "steer" }));
    } catch {
      console.warn("Shared Board notification unavailable.");
    } finally {
      sending = false;
    }
  }, 15_000);
  return () => {
    clearInterval(timer);
    remove();
    archive();
    forget();
    bridge.close();
  };
}
