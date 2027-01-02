import { defineRpc } from "@getpaseo/plugin";
import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { SmartCommit } from "./smart-commit";

const workspace = z.object({ workspaceId: z.string().min(1) });
const selection = z.object({
  revision: z.string().regex(/^[a-f0-9]{64}$/),
  group: z.string().min(1).max(48),
  message: z.string().trim().min(1).max(120).optional(),
}).strict();
const planRpc = defineRpc({
  name: "forge.smart_commit.plan", permissions: "workspace.read", input: workspace,
  output: z.object({
    revision: z.string(),
    groups: z.array(z.object({ id: z.string(), message: z.string(), paths: z.array(z.string()) })),
  }),
});
const applyRpc = defineRpc({
  name: "forge.smart_commit.apply", permissions: "workspace.write", input: workspace.extend(selection.shape),
  output: z.object({ commit: z.string() }),
});

type Api = PluginServerContext["paseo"];
async function cwd(api: Api, id: string | null | undefined) {
  if (!id) throw new Error("Select a workspace.");
  const workspace = await api.workspaces.ref(id).refresh();
  if (!workspace || workspace.archivingAt || !workspace.workspaceDirectory) throw new Error("Workspace unavailable.");
  return workspace.workspaceDirectory;
}

export function registerSmartCommit(server: PluginServerContext) {
  const smart = new SmartCommit();
  const plan = async (directory: string) => {
    const { revision, groups } = await smart.plan(directory);
    return { revision, groups };
  };
  const apply = (directory: string, input: z.infer<typeof selection>) =>
    smart.apply(directory, input.revision, input.group, input.message);
  server.handle(planRpc, async ({ workspaceId }, { paseo }) => plan(await cwd(paseo, workspaceId)));
  server.handle(applyRpc, async ({ workspaceId, ...input }, { paseo }) =>
    apply(await cwd(paseo, workspaceId), input));

  const tools = [
    defineAgentTool({
      name: "forge_smart_commit_plan",
      description: "Propose local commits from workspace changes.",
      input: z.object({}),
      async execute(_input, { agent, paseo }) {
        try {
          const result = await plan(await cwd(paseo, agent.workspaceId));
          return { text: JSON.stringify(result), structuredContent: result };
        } catch (error) {
          return { text: error instanceof Error ? error.message : "Plan unavailable.", isError: true };
        }
      },
    }),
    defineAgentTool({
      name: "forge_smart_commit_apply",
      description: "Commit one reviewed group from a fresh plan.",
      input: selection,
      async execute(input, { agent, paseo }) {
        try {
          const result = await apply(await cwd(paseo, agent.workspaceId), input);
          return { text: JSON.stringify(result), structuredContent: result };
        } catch (error) {
          return { text: error instanceof Error ? error.message : "Commit failed.", isError: true };
        }
      },
    }),
  ];
  const remove = server.addHook("agent.open.before", async ({ request }) => {
    if (request.purpose !== "interactive" || !request.workspaceId || !request.capabilities.tools) return;
    const available = tools.filter((tool) => !request.capabilities.disabledTools.includes(tool.name)
      && !request.tools.some((existing) => existing.name === tool.name));
    return { ...request, tools: [...request.tools, ...available] };
  });
  return remove;
}
