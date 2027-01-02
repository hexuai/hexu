import { defineRpc } from "@getpaseo/plugin";
import { defineAgentTool, type PluginServerContext } from "@getpaseo/plugin/server";
import { mkdirSync } from "node:fs";
import { z } from "zod";
import { Experiments } from "./server/experiments";

const configuration = z.object({
  goal: z.string().trim().min(1).max(500),
  command: z.string().trim().min(1).max(2000),
  extraction: z.enum(["regex", "json"]),
  selector: z.string().min(1).max(200),
  direction: z.enum(["minimize", "maximize"]),
  budget: z.number().int().min(1).max(200),
}).strict();
const candidate = z.object({
  commit: z.string().regex(/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/),
  hypothesis: z.string().trim().min(1).max(1000),
}).strict();
const offset = z.object({ offset: z.number().int().nonnegative() }).strict();
const workspace = z.object({ workspaceId: z.string().min(1) });
const entry = z.object({
  iteration: z.number(), commit: z.string(), metric: z.number().nullable(), delta: z.number().nullable(),
  decision: z.enum(["keep", "revert", "error"]), stdout_tail: z.string(), stderr_tail: z.string(),
  duration_ms: z.number(), hypothesis: z.string(),
  timestamp_ms: z.number().optional(),
  secondary_metrics: z.record(z.string(), z.number()).optional(),
  run_id: z.number().optional(),
});
const runPoint = z.object({
  iteration: z.number(), metric: z.number().nullable(), delta: z.number().nullable(),
  decision: z.enum(["keep", "revert", "error"]), duration_ms: z.number(),
  timestamp_ms: z.number().optional(), commit: z.string(), hypothesis: z.string(),
  secondary_metrics: z.record(z.string(), z.number()).optional(),
});
const runSummary = z.object({
  run_id: z.number(), goal: z.string(), direction: z.enum(["minimize", "maximize"]),
  started_at_ms: z.number().nullable(), baseline_metric: z.number().nullable(),
  best_metric: z.number().nullable(), iterations: z.number(), points: z.array(runPoint),
});
const status = z.object({
  configuration: configuration.nullable(), active: z.boolean(), busy: z.boolean(),
  baseline: entry.nullable(), best: entry.nullable(), iterations: z.number(), total: z.number(),
  entries: z.array(entry),
  all_points: z.array(runPoint).optional(),
  runs: z.array(runSummary).optional(),
});
const read = defineRpc({ name: "autoresearch.status", permissions: "workspace.read", input: workspace, output: status });
const ledger = defineRpc({ name: "autoresearch.ledger", permissions: "workspace.read", input: workspace.extend(offset.shape), output: status });
const configure = defineRpc({
  name: "autoresearch.configure", permissions: "workspace.write",
  input: workspace.extend({ configuration }), output: status,
});
const start = defineRpc({ name: "autoresearch.start", permissions: "workspace.write", input: workspace, output: entry });
const record = defineRpc({
  name: "autoresearch.record", permissions: "workspace.write", input: workspace.extend(candidate.shape), output: entry,
});
const stop = defineRpc({ name: "autoresearch.stop", permissions: "workspace.write", input: workspace, output: status });

type Api = PluginServerContext["paseo"];
async function directory(api: Api, id: string | null | undefined) {
  if (!id) throw new Error("Select a workspace.");
  const workspace = await api.workspaces.ref(id).refresh();
  if (!workspace || workspace.archivingAt || !workspace.workspaceDirectory) throw new Error("Workspace unavailable.");
  return workspace.workspaceDirectory;
}

export default function contribute(server: PluginServerContext) {
  mkdirSync(server.dataDir, { recursive: true, mode: 0o700 });
  const experiments = new Experiments(server.dataDir);
  server.handle(read, async ({ workspaceId }, { paseo }) => {
    await directory(paseo, workspaceId);
    return experiments.read(workspaceId);
  });
  server.handle(ledger, async ({ workspaceId, offset }, { paseo }) => {
    await directory(paseo, workspaceId);
    return experiments.read(workspaceId, offset);
  });
  server.handle(configure, async ({ workspaceId, configuration }, { paseo, account, origin }) => {
    if (account.id !== "owner" || account.service || origin.agentId || origin.scheduleId || origin.transport === "plugin") {
      throw new Error("Configure the benchmark from the owner interface.");
    }
    await directory(paseo, workspaceId);
    experiments.configure(workspaceId, configuration);
    return experiments.read(workspaceId);
  });
  server.handle(start, async ({ workspaceId }, { paseo }) =>
    experiments.run(workspaceId, await directory(paseo, workspaceId)));
  server.handle(record, async ({ workspaceId, ...input }, { paseo }) =>
    experiments.run(workspaceId, await directory(paseo, workspaceId), input));
  server.handle(stop, async ({ workspaceId }, { paseo }) => {
    await directory(paseo, workspaceId);
    experiments.stop(workspaceId);
    return experiments.read(workspaceId);
  });

  function tool<T extends z.ZodType>(name: string, description: string, input: T,
    run: (id: string, cwd: string, input: z.output<T>) => unknown) {
    return defineAgentTool({
      name: "autoresearch_" + name, description, input,
      async execute(value, { agent, paseo }) {
        try {
          const id = agent.workspaceId;
          const cwd = await directory(paseo, id);
          if (!id) throw new Error("Select a workspace.");
          const result = { result: await run(id, cwd, value) };
          return { text: JSON.stringify(result), structuredContent: result };
        } catch (error) {
          return { text: error instanceof Error ? error.message : "Experiment unavailable.", isError: true };
        }
      },
    });
  }
  const tools = [
    tool("start", "Benchmark HEAD with the configured command.", z.object({}), (id, cwd) => experiments.run(id, cwd)),
    tool("record", "Benchmark a committed child of the best commit. Continue from the reported best.", candidate,
      (id, cwd, input) => experiments.run(id, cwd, input)),
    tool("status", "Read the experiment goal, budget and best commit.", z.object({}), (id) => experiments.read(id)),
    tool("ledger", "Read 20 experiment entries from an offset.", offset,
      (id, _cwd, { offset }) => experiments.read(id, offset)),
    tool("stop", "Stop accepting experiment candidates.", z.object({}), (id) => {
      experiments.stop(id);
      return experiments.read(id);
    }),
  ];
  const remove = server.addHook("agent.open.before", async ({ request }) => {
    if (!request.workspaceId || request.purpose !== "interactive" || !request.capabilities.tools) return;
    const available = tools.filter((tool) => !request.capabilities.disabledTools.includes(tool.name)
      && !request.tools.some((existing) => existing.name === tool.name));
    return { ...request, tools: [...request.tools, ...available] };
  });

  return remove;
}
