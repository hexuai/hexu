// Run with bun. The test home supplies a fake uvx and no real client credentials.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";

const home = mkdtempSync(join(tmpdir(), "hexu-mcp-"));
const env = { HOME: home, PATH: process.env.PATH };
const app = join(home, ".local/share/mcp-on-demand");
const state = join(home, ".local/state/mcp-on-demand");
const keyFile = join(home, ".config/mcp-on-demand/keys.json");
function run(file: string, ...args: string[]) {
  execFileSync(process.execPath, [file, ...args], { env, cwd: home, stdio: "pipe" });
}
function write(name: string, value: string, mode = 0o600) {
  const file = join(home, name);
  mkdirSync(join(file, ".."), { recursive: true });
  writeFileSync(file, value, { mode });
  return file;
}

function checkSettings() {
  const claude = write(
    ".claude.json",
    JSON.stringify(
      {
        mcpServers: {
          blender: { type: "stdio", command: "uvx", args: ["blender-mcp"], env: {} },
          solidcraft: { type: "stdio", command: "/usr/bin/solidcraft-cli", args: ["mcp"], env: {} },
          keep: { command: "keep" },
        },
      },
      null,
      2,
    ),
  );
  const codex = write(
    ".codex/config.toml",
    '# keep\n[mcp_servers.blender]\ncommand = "uvx"\nargs = ["blender-mcp"]\n\n[mcp_servers.solidcraft]\ncommand = "/usr/bin/solidcraft-cli"\nargs = ["mcp"]\n',
  );
  const opencode = write(
    ".config/opencode/opencode.jsonc",
    JSON.stringify(
      {
        mcp: {
          solidcraft: { command: ["/usr/bin/solidcraft-cli", "mcp"], enabled: true, type: "local" },
        },
      },
      null,
      2,
    ) + "\n// keep\n",
  );
  const before = [claude, codex, opencode].map((p) => readFileSync(p, "utf8"));
  const change = (mode: string) => run(join(app, "switch.ts"), mode);
  writeFileSync(opencode, before[2].replace('"enabled": true', '"enabled": false'));
  assert.throws(() => change("install"));
  assert.equal(readFileSync(claude, "utf8"), before[0]);
  assert.equal(readFileSync(codex, "utf8"), before[1]);
  writeFileSync(opencode, before[2]);
  change("install");
  change("check");
  assert.equal(
    JSON.parse(readFileSync(claude, "utf8")).mcpServers.blender.url,
    "http://127.0.0.1:31947/blender",
  );
  change("restore");
  assert.deepEqual(
    [claude, codex, opencode].map((p) => readFileSync(p, "utf8")),
    before,
  );
}

async function checkProxy() {
  const info = { name: "test", version: "1" };
  const tool = { name: "test", inputSchema: { type: "object" } };
  const page = { tools: [tool, { ...tool, name: "app", _meta: { ui: { visibility: ["app"] } } }] };
  const catalog = { info, capabilities: { tools: {} }, lists: { "tools/list": page } };
  writeFileSync(
    join(state, "catalog.json"),
    JSON.stringify({ version: 1, blender: catalog, solidcraft: catalog }),
  );
  write(
    ".local/bin/uvx",
    `#!/usr/bin/env bun
import {appendFileSync} from "node:fs";
import {createInterface} from "node:readline";
appendFileSync("events","start\\n");
for await (const line of createInterface({input:process.stdin})) {
  const {id,method,params}=JSON.parse(line);
  if (id===undefined) continue;
  const result=method==="initialize"
    ? {protocolVersion:params.protocolVersion,serverInfo:{name:"test",version:"1"},capabilities:{tools:{}}}
    : {content:[{type:"text",text:params.arguments.value}]};
  console.log(JSON.stringify({jsonrpc:"2.0",id,result}));
}
appendFileSync("events","close\\n");
`,
    0o700,
  );
  const events = join(state, "work/events");
  const keys = JSON.parse(readFileSync(keyFile, "utf8"));
  const proxy = spawn("/usr/bin/node", [join(app, "proxy.mjs"), "serve", "0"], {
    env,
    stdio: ["ignore", "pipe", "inherit"],
  });
  const exited = once(proxy, "exit");
  const timer = setTimeout(() => proxy.kill("SIGKILL"), 15000);
  try {
    const lines = createInterface({ input: proxy.stdout });
    const ready = await lines[Symbol.asyncIterator]().next();
    assert.ok(ready.value?.startsWith("Local MCP proxy ready on "));
    const url = new URL("http://127.0.0.1:" + ready.value.split(" ").at(-1) + "/blender");
    const headers = { "X-Local-MCP-Key": keys.blender };
    assert.equal((await fetch(url)).status, 403);
    assert.equal((await fetch(url, { headers: { ...headers, Origin: "https://example.org" } })).status, 403);
    async function connect(apps: boolean) {
      const http = new StreamableHTTPClientTransport(url, { requestInit: { headers } });
      const client = new Client(info, {
        capabilities: apps ? { extensions: { "io.modelcontextprotocol/ui": {} } } : {},
      });
      await client.connect(http);
      await client.ping();
      assert.equal((await client.listTools()).tools.length, apps ? 2 : 1);
      return { client, http };
    }
    const [one, two] = await Promise.all([connect(false), connect(true)]);
    assert.ok(!existsSync(events), "Discovery started a backend");
    const sid = one.http.sessionId!;
    assert.equal(
      (
        await fetch(new URL("/solidcraft", url), {
          headers: { "X-Local-MCP-Key": keys.solidcraft, "Mcp-Session-Id": sid },
        })
      ).status,
      404,
    );
    async function call(client: Client, value: string) {
      const response = await client.callTool({ name: "test", arguments: { value } });
      assert.deepEqual(response.content, [{ type: "text", text: value }]);
    }
    await Promise.all([call(one.client, "a"), call(one.client, "b")]);
    assert.equal(readFileSync(events, "utf8"), "start\n");
    await call(two.client, "c");
    assert.equal(readFileSync(events, "utf8"), "start\nstart\n");
    for (const { client, http } of [one, two]) {
      await http.terminateSession();
      await client.close();
    }
    assert.equal((await fetch(url, { headers: { ...headers, "Mcp-Session-Id": sid } })).status, 404);
  } finally {
    proxy.kill("SIGTERM");
    await exited;
    clearTimeout(timer);
  }
  assert.equal(readFileSync(events, "utf8"), "start\nstart\nclose\nclose\n");
}
try {
  const setup = join(import.meta.dir, "setup.ts");
  run(setup);
  const keys = readFileSync(keyFile);
  assert.equal(statSync(keyFile).mode & 0o777, 0o600);
  run(setup);
  assert.ok(readFileSync(keyFile).equals(keys));
  checkSettings();
  await checkProxy();
  console.log("MCP setup, rollback, access control, discovery, session isolation and cleanup passed");
} finally {
  rmSync(home, { recursive: true, force: true });
}
