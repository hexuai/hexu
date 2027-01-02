import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { AgentToolContext, AgentToolDefinition, PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { settings, type Settings } from "../shared/contracts";

const adapter = join(import.meta.dir, "fake-adapter.ts");
let dir: string;
let trace: string;
let values: Settings;
let dispose: Awaited<ReturnType<typeof contribute>>;
type Handler = (...args: any[]) => any;
let hooks: Map<string, Handler>;
let rpc: Map<string, Handler>;
let settingsChanged: Handler;
let scopeNumber = 0;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "devtools-test-"));
  trace = join(dir, "dap.log");
  values = settings.schema.parse({});
  hooks = new Map();
  rpc = new Map();
  dispose = contribute({
    registerSettings: () => ({
      read: async () => ({ status: "ready", values }),
      subscribe(fn: Handler) { settingsChanged = fn; return () => {}; },
    }),
    addHook(name: string, handler: Handler) {
      hooks.set(name, handler);
      return () => hooks.delete(name);
    },
    handle(contract: { name: string }, handler: Handler) { rpc.set(contract.name, handler); },
  } as unknown as PluginServerContext);
});

afterEach(async () => {
  await dispose();
  rmSync(dir, { force: true, recursive: true });
});

async function open() {
  const id = "session-" + ++scopeNumber;
  const agent = { id, cwd: dir } as AgentToolContext["agent"];
  const { tools } = await hooks.get("agent.open.before")!({
    request: { agentId: id, cwd: dir, purpose: "interactive", capabilities: { tools: true }, tools: [] },
  }) as { tools: AgentToolDefinition[] };
  return {
    agent,
    async raw(name: string, args = {}, signal = new AbortController().signal) {
      const tool = tools.find((item) => item.name === name)!;
      return tool.execute(tool.input.parse(args), { agent, signal } as AgentToolContext);
    },
    async call(name: string, args = {}) {
      const reply = await this.raw(name, args);
      expect(reply.isError, reply.text).toBeUndefined();
      return JSON.parse(reply.text!);
    },
  };
}

const snapshot = () => rpc.get("devtools.list")!({});
const close = (agent: object) => hooks.get("agent.close.after")!({ agent });

test("all execution tools are off by default", async () => {
  const session = await open();
  expect(values.dapEnabled).toBe(false);
  expect(values.kernelEnabled).toBe(false);
  const debug = await session.raw("dap_launch", { adapter: "lldb-dap", program: "sample" });
  const evalCell = await session.raw("kernel_eval", { code: "1 + 2" });
  expect(debug).toEqual({ text: expect.stringContaining("turn on DAP Debugger"), isError: true });
  expect(evalCell).toEqual({ text: expect.stringContaining("turn on Persistent Eval Kernel"), isError: true });
  expect(snapshot().workers).toEqual([]);
});

function enableDebug() {
  Object.assign(values, {
    dapEnabled: true,
    customAdapter: process.execPath,
    customArgs: JSON.stringify([adapter, trace]),
  });
}

test("launches, configures, inspects, steps, continues and disconnects via stdio", async () => {
  enableDebug();
  const agent = await open();
  const other = await open();
  const { sessionId } = await agent.call("dap_launch", {
    adapter: "custom", program: "sample", breakpoints: [{ path: "src", breakpoints: [{ line: 10 }] }],
  });
  expect(await other.call("dap_sessions")).toEqual([]);
  expect((await other.raw("dap_disconnect", { sessionId })).isError).toBe(true);
  expect(await agent.call("dap_breakpoint", {
    sessionId, path: "src", breakpoints: [{ line: 11, condition: "n > 0" }],
  })).toEqual({ breakpoints: [{ line: 11, condition: "n > 0", verified: true }] });
  expect(await agent.call("dap_stack", { sessionId, threadId: 7 })).toMatchObject({
    stackFrames: [{ id: 21, name: "entrée" }],
  });
  expect(await agent.call("dap_variables", { sessionId, target: { kind: "scopes", frameId: 21 } }))
    .toEqual({ scopes: [{ name: "Locals", variablesReference: 24 }] });
  expect(await agent.call("dap_variables", { sessionId, target: { kind: "variables", variablesReference: 24 } }))
    .toMatchObject({ variables: [{ name: "counter", value: "41" }] });
  expect(await agent.call("dap_evaluate", { sessionId, frameId: 21, expression: "counter + 1" }))
    .toMatchObject({ result: "42", frameId: 21 });
  expect(await agent.call("dap_step", { sessionId, mode: "over" })).toEqual({ threadId: 7 });
  expect(await agent.call("dap_continue", { sessionId })).toEqual({ allThreadsContinued: true });
  expect(await agent.call("dap_disconnect", { sessionId })).toEqual({ stopped: true });
  expect(await agent.call("dap_sessions")).toEqual([]);
  expect(readFileSync(trace, "utf8").trim().split("\n")).toEqual([
    "initialize", "launch", "setBreakpoints", "configurationDone", "setBreakpoints",
    "stackTrace", "scopes", "variables", "evaluate", "next", "continue", "disconnect", "SIGTERM",
  ]);
});

test.each([
  ["python", "counter = 40\nprint('hello')\nimport sys\nprint('warn', file=sys.stderr)", "import __main__\n__main__.counter + 2", "'counter' in globals()", "False"],
  ["js", "let counter = 40; console.log('hello'); console.error('warn');", "Promise.resolve(counter + 2)", "typeof counter", "'undefined'"],
])("%s retains state, captures output and resets", async (language, first, second, absent, absentValue) => {
  values.kernelEnabled = true;
  values.bunPath = process.execPath;
  const session = await open();
  const other = await open();
  expect(await session.call("kernel_eval", { language, code: first }))
    .toMatchObject({ stdout: "hello\n", stderr: "warn\n", error: null });
  expect(await session.call("kernel_eval", { language, code: second })).toMatchObject({ result: "42" });
  expect(await other.call("kernel_status")).toEqual([]);
  expect(await session.call("kernel_eval", { language, reset: true, code: absent }))
    .toMatchObject({ result: absentValue });
  const id = snapshot().workers[0].id;
  expect(await rpc.get("devtools.stop")!({ id })).toEqual({ stopped: true });
  expect(await session.call("kernel_status")).toEqual([]);
  await session.call("kernel_eval", { language, code: first });
  expect(await session.call("kernel_reset", { language })).toEqual({ stopped: 1 });
  expect(snapshot().workers).toEqual([]);
});

test("a timeout stops the worker and the next cell starts fresh", async () => {
  values.kernelEnabled = true;
  const session = await open();
  await session.call("kernel_eval", { code: "counter = 1" });
  const reply = await session.raw("kernel_eval", { code: "while True: pass", timeoutMs: 100 });
  expect(reply).toEqual({ text: expect.stringContaining("timed out"), isError: true });
  expect(await session.call("kernel_eval", { code: "'counter' in globals()" })).toMatchObject({ result: "False" });
});

test("session close reaps its active workers, disconnects the adapter and refuses stale tools", async () => {
  enableDebug();
  values.kernelEnabled = true;
  const first = await open();
  const second = await open();
  await first.call("dap_launch", { adapter: "custom", program: "sample" });
  const { result: pid } = await first.call("kernel_eval", { code: "import os\nos.getpid()" });
  await second.call("kernel_eval", { code: "1" });
  await close(first.agent);
  expect(() => process.kill(Number(pid), 0)).toThrow();
  expect(readFileSync(trace, "utf8")).toEndWith("disconnect\nSIGTERM\n");
  expect(snapshot().workers.map((worker: { owner: string }) => worker.owner)).toEqual([second.agent.id]);
  expect(await first.raw("kernel_eval", { code: "0" })).toMatchObject({ text: expect.stringContaining("session has closed"), isError: true });
});

test("disable and plugin shutdown reap workers", async () => {
  values.kernelEnabled = true;
  enableDebug();
  const session = await open();
  const { result: pid } = await session.call("kernel_eval", { code: "import os\nos.getpid()" });
  await session.call("dap_launch", { adapter: "custom", program: "sample" });
  values.kernelEnabled = false;
  await settingsChanged({ status: "ready", values });
  expect(() => process.kill(Number(pid), 0)).toThrow();
  expect(snapshot().workers).toHaveLength(1);
  await dispose();
  expect(snapshot().workers).toEqual([]);
  expect(readFileSync(trace, "utf8")).toEndWith("disconnect\nSIGTERM\n");
});

test("native writes cannot corrupt the kernel response channel", async () => {
  values.kernelEnabled = true;
  const session = await open();
  expect(await session.call("kernel_eval", {
    code: "import os\nos.write(1, b'raw stdout\\n')\nprint('captured')\n23",
  })).toMatchObject({ result: "23", stdout: "captured\n" });
});

test("closing a session cancels an in-flight evaluation", async () => {
  values.kernelEnabled = true;
  const session = await open();
  const { result: pid } = await session.call("kernel_eval", { code: "import os\nos.getpid()" });
  const pending = session.raw("kernel_eval", { code: "while True: pass" });
  await Bun.sleep(25);
  await close(session.agent);
  expect(await pending).toMatchObject({ text: expect.stringContaining("Kernel stopped"), isError: true });
  expect(() => process.kill(Number(pid), 0)).toThrow();
});
