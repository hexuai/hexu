// Records a private test daemon with fake agents and checks the Parquet files with DuckDB.
//
//   tsx tests/daemon.mts <paseo checkout> <writer> <output folder>
//
// `paseo checkout` needs its dependencies installed and its packages built. `uvx` fetches DuckDB.
// The output folder gets the Parquet files.
import { copyFile, mkdir, mkdtemp, readdir } from "node:fs/promises";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const [checkout, writer, output] = process.argv.slice(2);
if (!checkout || !writer || !output) throw new Error("usage: daemon.mts <paseo checkout> <writer> <output folder>");
process.env.PASEO_PARQUET_WRITER = path.resolve(writer);
const load = (file: string) => import(pathToFileURL(path.join(path.resolve(checkout), "packages/server/src/server", file)).href);
const { createTestPaseoDaemon } = await load("test-utils/paseo-daemon.ts");
const { createTestAgentClients } = await load("test-utils/fake-agent-client.ts");
const { DaemonClient } = await load("test-utils/daemon-client.ts");

const daemon = await createTestPaseoDaemon({ agentClients: createTestAgentClients() });
const client = new DaemonClient({ url: `ws://127.0.0.1:${daemon.port}/ws`, appVersion: "0.23.2" });
const cwd = await mkdtemp(path.join(tmpdir(), "parquet-project-"));
let data = "";
try {
  await client.connect();
  const before = await client.createAgent({ provider: "codex", cwd, title: "Before the plugin" });
  await client.patchDaemonConfig({ pluginsEnabled: true });
  const plugin = await client.installDirectoryPlugin(path.resolve(import.meta.dirname, ".."));
  assert.equal(plugin.status, "running", JSON.stringify(plugin));
  const after = await client.createAgent({ provider: "codex", cwd, title: "After the plugin", initialPrompt: "first prompt ünïcode" });
  await client.waitForFinish(after.id, 20_000);
  await client.sendMessage(before.id, "second prompt");
  await client.waitForFinish(before.id, 20_000);
  await client.archiveAgent(after.id);
  await sleep(1_000);
  data = path.join(daemon.config.paseoHome, "plugin-data", "paseo-parquet");
  // Ends the plugin, which finishes its file.
  await client.disablePlugin("paseo-parquet");
  await mkdir(output, { recursive: true });
  const files = (await readdir(data)).filter((name) => name.endsWith(".parquet"));
  assert.ok(files.length > 0, `no file in ${data}`);
  for (const name of files) await copyFile(path.join(data, name), path.join(output, name));

  const query = (sql: string): Record<string, any>[] =>
    JSON.parse(
      execFileSync("uvx", ["duckdb-cli@2.0.1", "-no-agent", "-json", "-c", sql.replace("EVENTS", "read_parquet(getenv('EVENTS'))")], {
        encoding: "utf8",
        env: { ...process.env, EVENTS: path.join(path.resolve(output), "*.parquet") },
        timeout: 60_000,
      }),
    );
  const events = query("select * from EVENTS").map((event) => ({ ...event, payload: JSON.parse(event.payload) }));
  assert.equal(new Set(events.map((event) => event.event_id)).size, events.length, "event IDs repeat");
  const has = (source: string, kind: string, agentId: string, text = "") =>
    assert.ok(
      events.some(
        (event) =>
          event.source === source && event.kind === kind && event.agent_id === agentId && JSON.stringify(event.payload).includes(text),
      ),
      `no ${source} ${kind} ${text} for "${agentId}"`,
    );
  has("history", "user_message", after.id, "first prompt ünïcode");
  has("timeline", "timeline", before.id, "second prompt");
  for (const id of [before.id, after.id]) {
    has("hook", "agent.turn.before", id);
    has("hook", "agent.turn.after", id);
    has("timeline", "turn_completed", id);
    has("timeline", "timeline", id, "assistant_message");
    has("agents", "agent_update", id);
    has("session", "agent_attention_required", id);
  }
  has("hook", "agent.create.after", after.id);
  has("hook", "agent.archive.after", after.id);
  has("workspaces", "workspace_update", "");
  const config = events.filter((event) => event.kind === "status.daemon_config_changed");
  assert.ok(config.length > 0, "no settings change");
  for (const event of config) assert.deepEqual(Object.keys(event.payload), ["type"], "settings were recorded");
  assert.deepEqual(events.filter((event) => event.source === "recorder"), [], "the recorder reported a gap");
  console.log(`ok: ${events.length} events in ${files.length} file(s)`);
} finally {
  await client.close();
  await daemon.close();
}
process.exit(0);
