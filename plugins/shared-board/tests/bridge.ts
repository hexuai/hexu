// Run with Bun and HEXU_SHARED_BOARD_BIN set to the transport helper.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Bridge } from "../server/bridge";

const dir = mkdtempSync(join(tmpdir(), "board-bridge-"));
const bridge = new Bridge(dir);
const id = "b".repeat(24);
const place = { workspace: "w", project: "" };
const inspect = { action: "inspect", id };
const owner = (action: string, fields: object = {}) => bridge.call({ ...place, id, action, ...fields });
try {
  writeFileSync(join(dir, "boards-v1.json"), JSON.stringify({
    [id]: { id, owner: "w", scope: "workspace", mode: "host", policy: "block", subscriptions: {}, bans: {} },
  }));
  await assert.rejects(bridge.agent(inspect, place, "a"), /unavailable/);
  await assert.rejects(bridge.agent(inspect, place, ""), /unavailable/);
  await assert.rejects(bridge.agent({ action: "lockdown", id }, place, "a"), /unavailable/);
  await owner("agents", { agentAccess: "read-only" });
  const spoof = { ...inspect, Agent: "", Action: "view", enabled: true };
  assert.deepEqual(await bridge.agent(spoof, place, "a"), {
    agentAccess: "read-only", id, mode: "host", policy: "block", scope: "workspace", status: "paused", subscribed: false,
  });
  await assert.rejects(bridge.agent({ action: "post", id, text: "hello" }, place, "a"), /read-only/);
  await owner("agents", { agentAccess: "read-write" });
  assert.ok(!("tailcatId" in await bridge.agent(inspect, place, "a")));
  console.log("Bridge enforces agent scope, action, role and invite defaults");
} finally {
  bridge.close();
  rmSync(dir, { recursive: true, force: true });
}

// A stale helper response must never expose the invite or queue a cancelled notice.
class Delayed extends Bridge {
  protected async request() {
    return { tailcatId: "private", agentAccess: "read-write", valid: true };
  }
}
const delayed = new Delayed(dir);
const notice = { agent: "a", board: id, noticeID: "old" };
let delivered = false;
try {
  assert.ok(!("tailcatId" in await delayed.agent(inspect, place, "a")));
  const pending = delayed.notify(notice, place, async () => { delivered = true; });
  await delayed.call({ action: "lockdown", id });
  await pending;
  assert.equal(delivered, false);
  console.log("Stale invite and lockdown notification suppressed");
} finally {
  delayed.close();
}
