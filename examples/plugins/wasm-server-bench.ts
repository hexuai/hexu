// Linux, Node 22. Run after building both guests and the server library.
import { createRequire } from "node:module";
import { mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const root = path.resolve(process.env.HEXU_PASEO_DIR ?? "../hexu-paseo");
const entry = path.join(root, "packages/server/dist/server/server/plugins/runtime.js");
const { PluginRuntime } = await import(pathToFileURL(entry).href);
const logger = createRequire(entry)("pino")({ level: "silent" });
const agent = {
  id: "bench", provider: "local", cwd: "/tmp", workspaceId: "test",
  title: "Benchmark", parentAgentId: null, background: false, metadata: {},
};

async function measure(samples: number, run: () => Promise<void>) {
  const times: number[] = [];
  for (let i = 0; i < samples; i++) {
    const start = performance.now();
    await run();
    times.push((performance.now() - start) * 1000);
  }
  times.sort((a, b) => a - b);
  const percentile = (p: number) => Number(times[Math.ceil(p * samples) - 1].toFixed(2));
  return { samples, p50_us: percentile(0.5), p95_us: percentile(0.95) };
}

async function childRssKiB() {
  const children = await readFile(`/proc/self/task/${process.pid}/children`, "utf8");
  const workers = [];
  for (const pid of children.trim().split(/\s+/)) {
    const cmd = await readFile(`/proc/${pid}/cmdline`, "utf8").catch(() => "");
    if (cmd.includes("wasm-server-process.js")) workers.push(pid);
  }
  if (workers.length !== 1) throw Error("Expected one live WASM process");
  const status = await readFile(`/proc/${workers[0]}/status`, "utf8");
  const match = status.match(/^VmRSS:\s+(\d+) kB/m);
  if (!match) throw Error("No child RSS reading");
  return Number(match[1]);
}

for (const language of ["rust", "c"]) {
  const id = "wasm-server-" + language;
  const directory = path.join(import.meta.dirname, id);
  const bytes = (await stat(path.join(directory, "server.wasm"))).size;
  const dataDirectory = await mkdtemp(path.join(tmpdir(), "hexu-bench-"));
  const runtime = new PluginRuntime(logger, "0.23.2", { dataDirectory });
  try {
    const cold = [];
    for (let i = 0; i < 11; i++) {
      const start = performance.now();
      await runtime.startPlugin(id, directory);
      cold.push(performance.now() - start);
      if (i < 10) await runtime.stopPluginById(id);
    }
    const { tools } = await runtime.sessionAttachments.open({
      ...agent, agentId: agent.id, purpose: "interactive", reason: "create", labels: {},
      capabilities: { tools: true, disabledTools: [], appendSystemPrompt: true, mcpServers: true },
      tools: [], env: {}, mcpServers: {},
    });
    runtime.sessionAttachments.launched(agent.id);
    const instance = tools[0].pluginInstanceId;
    let expected = 0;
    async function call(op: "read" | "add") {
      const input = op === "read" ? {} : { by: 1 };
      const result = await runtime.callTool(id, instance, agent, language + "_tally_" + op, input);
      if (op === "add") expected++;
      if (result.isError || JSON.parse(result.text).count !== expected) throw Error(result.text);
    }
    await measure(200, () => call("read"));
    const read = await measure(2000, () => call("read"));
    const add = await measure(200, () => call("add"));
    const rssKiB = await childRssKiB();
    const coldMs = Number(cold.sort((a, b) => a - b)[5].toFixed(2));
    console.log(JSON.stringify({ language, bytes, coldMs, read, add, rssKiB }));
  } finally {
    await runtime.stopAll();
    await rm(dataDirectory, { recursive: true, force: true });
  }
}
