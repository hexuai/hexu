import { defineAgentTool, type AgentToolContext, type PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { adapterArgs, list, settings, stop, type Settings } from "./shared/contracts";
import { requireEnabled } from "./server/access";
import { Debugger } from "./server/dap";
import { Kernel, type Language } from "./server/kernel";
import { Registry, type Entry, type Kind } from "./server/registry";

const path = z.string().min(1).max(4096);
const integer = z.number().int().nonnegative();
const sessionId = z.string().uuid();
const language = z.enum(["python", "js"]);
const empty = z.object({});
const session = z.object({ sessionId });
const thread = session.extend({ threadId: integer.optional() });
const source = z.object({
  path,
  breakpoints: z.array(z.object({
    line: integer.min(1),
    condition: z.string().max(4096).optional(),
    hitCondition: z.string().max(4096).optional(),
  })).max(100),
});
const toDapSource = ({ path, breakpoints }: z.infer<typeof source>) => ({ source: { path }, breakpoints });
const failure = (error: unknown) => error instanceof Error ? error.message : String(error);

export default function contribute(server: PluginServerContext) {
  const config = server.registerSettings(settings);
  const registry = new Registry();
  const sessions = new Map<string, symbol>();

  function observe(id: string, exited: Promise<Error> | undefined) {
    if (exited) void exited.then(() => registry.stop(id)).catch(console.error);
  }

  function owned<T>(owner: string, kind: Kind, id?: string) {
    return registry.list().filter((entry) =>
      entry.owner === owner && entry.kind === kind && (id === undefined || entry.id === id)
    ) as Entry<T>[];
  }

  const open = server.addHook("agent.open.before", async ({ request }) => {
    if (!request.capabilities.tools || request.purpose === "history") return;
    const owner = request.agentId;
    const generation = Symbol(owner);
    const previous = sessions.has(owner);
    sessions.set(owner, generation);
    if (previous) await registry.stopWhere((entry) => entry.owner === owner);

    function tool<Input extends z.ZodType>(
      name: string, description: string, input: Input,
      run: (input: z.output<Input>, values: Settings, context: AgentToolContext) => Promise<unknown> | unknown,
    ) {
      const kind = name.startsWith("dap_") ? "dap" : "kernel";
      return defineAgentTool({
        name, description, input,
        async execute(args, context) {
          try {
            const current = await config.read();
            const values = current.status === "ready" ? current.values : undefined;
            requireEnabled(kind, values);
            if (context.agent.id !== owner || sessions.get(owner) !== generation) {
              throw new Error("This agent session has closed.");
            }
            context.signal.throwIfAborted();
            const result = await run(args, values!, context);
            const failed = !!(result && typeof result === "object" && "error" in result && result.error);
            registry.record(name, failed ? "Failed" : "Completed");
            return { text: JSON.stringify(result), ...(failed ? { isError: true } : {}) };
          } catch (error) {
            registry.record(name, "Failed");
            return { text: failure(error), isError: true };
          }
        },
      });
    }

    function debug(id: string) {
      const entry = owned<Debugger>(owner, "dap", id)[0];
      if (!entry) throw new Error("Debug session not found.");
      return entry.worker;
    }

    function existingKernel(runtime: Language) {
      return owned<Kernel>(owner, "kernel").find((entry) => entry.label === runtime);
    }

    const tools = [
      tool("dap_launch", "Launch a local debug target. Use launchArgs for adapter-specific options.", z.object({
        adapter: z.enum(["lldb-dap", "debugpy", "dlv", "custom"]),
        program: path,
        args: z.array(z.string().max(4096)).max(128).optional(),
        launchArgs: z.record(z.string(), z.json()).optional(),
        breakpoints: z.array(source).max(32).optional(),
      }), async (input, values, { agent, signal }) => {
        const commands = {
          "lldb-dap": [values.lldbPath],
          debugpy: [values.debugpyPath],
          dlv: [values.dlvPath],
          custom: [values.customAdapter, ...adapterArgs(values.customArgs)],
        };
        const command = commands[input.adapter];
        if (!command[0]) throw new Error("Set Custom adapter in DevTools first.");
        if (owned(owner, "dap").length >= 8) throw new Error("Disconnect a debug session before launching another.");
        const adapter = new Debugger(values.dapTimeout);
        const entry = registry.add({
          owner, kind: "dap", label: input.adapter, worker: adapter,
          stop: () => adapter.stop(), state: () => adapter.state,
        });
        const starting = AbortSignal.any([signal, AbortSignal.timeout(values.dapTimeout)]);
        try {
          await adapter.connect(command, agent.cwd, input.adapter === "dlv", starting);
          observe(entry.id, adapter.exited);
          await adapter.launch(input.adapter, {
            cwd: agent.cwd,
            ...(input.adapter === "dlv" ? { mode: "debug" } : {}),
            ...input.launchArgs,
            program: input.program, args: input.args ?? [],
          }, (input.breakpoints ?? []).map(toDapSource), starting);
          return { sessionId: entry.id, state: adapter.state, events: adapter.events };
        } catch (error) {
          await registry.stop(entry.id);
          throw error;
        }
      }),
      tool("dap_breakpoint", "Replace breakpoints for one source file. Pass an empty array to clear them.",
        session.merge(source), (input, _, { signal }) =>
          debug(input.sessionId).request("setBreakpoints", toDapSource(input), signal)),
      tool("dap_continue", "Resume a stopped thread.", thread, async (input, _, { signal }) => {
        const adapter = debug(input.sessionId);
        return adapter.request("continue", { threadId: await adapter.thread(input.threadId, signal) }, signal);
      }),
      tool("dap_step", "Step a stopped thread.", thread.extend({ mode: z.enum(["in", "over", "out"]) }),
        async (input, _, { signal }) => {
          const adapter = debug(input.sessionId);
          const command = { in: "stepIn", over: "next", out: "stepOut" }[input.mode];
          return adapter.request(command, { threadId: await adapter.thread(input.threadId, signal) }, signal);
        }),
      tool("dap_stack", "Read stack frames for a stopped thread.",
        thread.extend({ startFrame: integer.optional(), levels: integer.min(1).max(100).optional() }),
        async ({ sessionId, threadId, startFrame, levels }, _, { signal }) => {
          const adapter = debug(sessionId);
          return adapter.request("stackTrace", {
            threadId: await adapter.thread(threadId, signal), startFrame: startFrame ?? 0, levels: levels ?? 20,
          }, signal);
        }),
      tool("dap_variables", "Read frame scopes or expand a variables reference.",
        session.extend({
          target: z.discriminatedUnion("kind", [
            z.object({ kind: z.literal("scopes"), frameId: integer }),
            z.object({ kind: z.literal("variables"), variablesReference: integer.min(1), start: integer.optional(), count: integer.min(1).max(200).optional() }),
          ]),
        }), ({ sessionId, target }, _, { signal }) =>
          target.kind === "scopes"
            ? debug(sessionId).request("scopes", { frameId: target.frameId }, signal)
            : debug(sessionId).request("variables", {
                variablesReference: target.variablesReference, start: target.start, count: target.count ?? 100,
              }, signal)),
      tool("dap_evaluate", "Evaluate an expression in the debug target.", session.extend({
        expression: z.string().min(1).max(65_536),
        frameId: integer.optional(),
      }), ({ sessionId, expression, frameId }, _, { signal }) =>
        debug(sessionId).request("evaluate", { expression, frameId, context: "repl" }, signal)),
      tool("dap_disconnect", "Disconnect and terminate a debug session.", session, async ({ sessionId }) => {
        debug(sessionId);
        return { stopped: await registry.stop(sessionId) };
      }),
      tool("dap_sessions", "List this agent session's debug adapters and recent events.", empty, () =>
        owned<Debugger>(owner, "dap").map(({ id, label, worker }) => ({
          sessionId: id, adapter: label, state: worker.state, threadId: worker.threadId, events: worker.events,
        }))),
      tool("kernel_eval", "Run a cell in a persistent local Python or Bun kernel. Runs with host access.", z.object({
        language: language.default("python"),
        code: z.string().max(262_144),
        reset: z.boolean().optional(),
        timeoutMs: integer.min(100).max(25_000).optional(),
      }), async (input, values, { agent, signal }) => {
        let entry = existingKernel(input.language);
        if (entry && input.reset) {
          await registry.stop(entry.id);
          if (sessions.get(owner) !== generation) throw new Error("This agent session has closed.");
          signal.throwIfAborted();
          const current = await config.read();
          requireEnabled("kernel", current.status === "ready" ? current.values : undefined);
          if (sessions.get(owner) !== generation) throw new Error("This agent session has closed.");
          signal.throwIfAborted();
          entry = existingKernel(input.language);
        }
        if (!entry) {
          const executable = input.language === "python" ? values.pythonPath : values.bunPath;
          const kernel = new Kernel(input.language, executable, agent.cwd);
          entry = registry.add({
            owner, kind: "kernel", label: input.language, worker: kernel,
            stop: () => kernel.stop(), state: () => kernel.busy ? "evaluating" : "ready",
          });
          observe(entry.id, kernel.exited);
        }
        return entry.worker.eval(input.code, Math.min(input.timeoutMs ?? values.kernelTimeout, values.kernelTimeout), signal);
      }),
      tool("kernel_reset", "Discard one kernel or all kernels in this agent session.",
        z.object({ language: language.optional() }), async ({ language }) => {
          const kernels = owned<Kernel>(owner, "kernel").filter((item) => !language || item.label === language);
          await Promise.all(kernels.map(({ id }) => registry.stop(id)));
          return { stopped: kernels.length };
        }),
      tool("kernel_status", "List this agent session's persistent kernels.", empty, () =>
        owned<Kernel>(owner, "kernel").map(({ label, state }) => ({ language: label, state: state() }))),
    ];

    return { ...request, tools: [...request.tools, ...tools] };
  });

  function close(owner: string) {
    sessions.delete(owner);
    return registry.stopWhere((entry) => entry.owner === owner);
  }
  const afterClose = server.addHook("agent.close.after", ({ agent }) => close(agent.id));
  const afterArchive = server.addHook("agent.archive.after", ({ agent }) => close(agent.id));
  const chosen = config.subscribe((state) => registry.stopWhere(({ kind }) =>
    state.status !== "ready" || !(kind === "dap" ? state.values.dapEnabled : state.values.kernelEnabled)));

  server.handle(list, () => registry.snapshot());
  server.handle(stop, async ({ id }) => {
    const entry = registry.list().find((item) => item.id === id);
    const stopped = await registry.stop(id);
    if (stopped && entry) registry.record(entry.kind === "dap" ? "dap_disconnect" : "kernel_reset", "Completed");
    return { stopped };
  });

  return async () => {
    sessions.clear();
    await Promise.all([registry.shutdown(), open(), afterClose(), afterArchive(), chosen()]);
  };
}
