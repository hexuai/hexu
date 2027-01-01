// Exercise the packaged executable with a private IPC peer, without a running daemon.
import { spawn } from "node:child_process";
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import assert from "node:assert/strict";
import { once } from "node:events";

const root = resolve(process.argv[2]);
const bin = join(root, "plugin-runtime/prebuilt");
const server = readdirSync(bin).find(f => /\.plugin(\.exe)?$/.test(f));
const dataDir = mkdtempSync(join(tmpdir(), "board-ipc-"));
const id = "f".repeat(24);
writeFileSync(join(dataDir, "boards-v1.json"), JSON.stringify({
  [id]: { id, owner: "w", scope: "workspace", mode: "host", subscriptions: {}, bans: {}, policy: "block" },
}));
const child = spawn(join(bin, server), [], {
  stdio: ["ignore", "inherit", "inherit", "ipc"],
  env: { ...process.env, HOME: dataDir, USERPROFILE: dataDir, PASEO_HOME: dataDir, HEXU_HOME: dataDir },
});
const send = msg => child.send(JSON.stringify(msg));
const session = message => send({ type: "paseo_frame", isBinary: false, data: JSON.stringify({ type: "session", message }) });
const timeout = setTimeout(() => child.kill(), 25000);
let passed = false;
const agent = { id: "a", workspaceId: "w", parentAgentId: null, provider: "test", cwd: dataDir, title: null, background: false, metadata: {} };
child.on("message", raw => {
  const m = JSON.parse(raw);
  if (m.type === "paseo_frame") {
    const f = JSON.parse(m.data);
    if (f.type === "hello") {
      session({ type: "status", payload: { status: "server_info", serverId: "test", hostname: "test", version: "0.23.2", features: { workspaceMultiplicity: true } } });
    } else if (f.message?.type === "fetch_workspaces_request") {
      session({ type: "fetch_workspaces_response", payload: {
        requestId: f.message.requestId, pageInfo: { nextCursor: null, prevCursor: null, hasMore: false }, entries: [{
          id: "w", name: "test", projectId: null, projectKind: null, projectDisplayName: null,
          projectRootPath: null, workspaceKind: "directory", status: "done", activityAt: null,
          gitRuntime: {}, githubRuntime: {},
        }],
      } });
    }
  } else if (m.type === "ready") {
    send({ type: "invoke", method: "board.control", input: { action: "list", workspace: "w" },
      requestId: "1", origin: { transport: "local_ipc" },
      account: { id: "owner", label: "owner", metadata: {}, service: false, permissions: ["daemon.manage"] } });
  } else if (m.type === "result" && m.requestId === "1") {
    assert.equal(m.output.boards[0].id, id);
    assert.equal(m.output.boards[0].status, "paused");
    assert.match(m.output.safety, /UNTRUSTED/);
    send({ type: "hook", name: "agent.open.before", requestId: "2", input: {
      agentId: agent.id, workspaceId: agent.workspaceId, provider: agent.provider, cwd: dataDir,
      title: null, background: false, metadata: {}, reason: "create", purpose: "interactive", labels: {},
      capabilities: { tools: true, disabledTools: [], appendSystemPrompt: true, mcpServers: true },
      env: {}, tools: [], mcpServers: {},
    } });
  } else if (m.type === "result" && m.requestId === "2") {
    assert.match(JSON.stringify(m.output), /shared_board/);
    send({ type: "tool.call", requestId: "3", name: "shared_board", agent, input: { action: "list" } });
  } else if (m.type === "result" && m.requestId === "3") {
    assert.deepEqual(m.output.structuredContent.boards, []);
    assert.match(m.output.text, /UNTRUSTED/);
    send({ type: "invoke", method: "board.control", input: { action: "agents", agentAccess: "read-only", workspace: "w", id },
      requestId: "4", origin: { transport: "local_ipc" },
      account: { id: "owner", label: "owner", metadata: {}, service: false, permissions: ["daemon.manage"] } });
  } else if (m.type === "result" && m.requestId === "4") {
    send({ type: "invoke", method: "board.control", input: { action: "invite", enabled: true, workspace: "w", id },
      requestId: "delegate", origin: { transport: "local_ipc" },
      account: { id: "manager", label: "manager", metadata: {}, service: false, permissions: ["daemon.manage"] } });
  } else if (m.type === "error" && m.requestId === "delegate") {
    assert.match(JSON.stringify(m.error), /Only the host owner/);
    send({ type: "tool.call", requestId: "5", name: "shared_board", agent, input: { action: "inspect", id } });
  } else if (m.type === "result" && m.requestId === "5") {
    assert.equal(m.output.structuredContent.agentAccess, "read-only");
    assert.doesNotMatch(JSON.stringify(m.output), /tailcatId|inviteAllowed|audit|review|guard/);
    send({ type: "tool.call", requestId: "6", name: "shared_board", agent, input: { action: "post", id, text: "hello" } });
  } else if (m.type === "result" && m.requestId === "6") {
    assert.equal(m.output.isError, true);
    assert.match(m.output.text, /read-only/);
    passed = true;
    send({ type: "shutdown" });
  } else if (m.type === "fatal" || m.type === "error") {
    console.error(m.error);
    child.kill();
  }
});
send({ type: "initialize", pluginId: "shared-board", bundle: "", appVersion: "0.23.2",
  pluginDirectory: join(root, "plugins/shared-board"), dataDir, host: { id: "test", label: "test" } });
await once(child,"exit");
clearTimeout(timeout);
rmSync(dataDir, { recursive: true, force: true });
assert.ok(passed, "Native board RPC failed");
console.log("Native board RPC, agent tool and helper passed");
