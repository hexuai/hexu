// Run with Bun and the path to a compiled client library.
import assert from "node:assert/strict";
import { CString, dlopen, ptr } from "bun:ffi";

const { symbols } = dlopen(process.argv[2]!, {
  paseo_plugin_eval: { args: ["ptr","ptr","ptr"], returns: "i32" },
  paseo_plugin_free: { args: ["ptr"], returns: "void" },
});
function frame(input: object = {}) {
  const data = Buffer.from(JSON.stringify({ workspaceId: "w", openScreen: "shared-board", ...input }) + "\0");
  const output = new BigUint64Array(1);
  const size = new BigUint64Array(1);
  assert.equal(symbols.paseo_plugin_eval(ptr(data),ptr(output),ptr(size)), 0);
  const address = Number(output[0]) as ReturnType<typeof ptr>;
  const json = new CString(address,0,Number(size[0])).toString();
  symbols.paseo_plugin_free(address);
  return JSON.parse(json);
}

function press(screen: unknown, label: string) {
  let id = "";
  JSON.stringify(screen, (_key,value) => {
    if (value?.actionId && JSON.stringify(value).includes(label)) id = value.actionId;
    return value;
  });
  assert.ok(id, "Missing control: " + label);
  return frame({ event: { kind: "press", id } });
}

function answer(screen: any, action: string, output: object) {
  for (let i = 0; i < 5; i++) {
    const effect = screen.effects?.find((e: any) => e.kind === "rpc" && e.input.action === action);
    if (effect) {
      frame({ answers: [{ call: effect.call, output }] });
      return frame();
    }
    screen = frame();
  }
  throw Error("Missing " + action + " request");
}
const board = { id: "f".repeat(24), scope: "workspace", mode: "host", status: "hosting", policy: "block", subscribed: false };
const first = answer(frame(), "list", { boards: [board] });
const warning = /EXPERIMENTAL & POTENTIALLY DANGEROUS/;
assert.match(JSON.stringify(first), warning);
const host = press(first, "Host a shared board");
assert.match(JSON.stringify(host), warning);
assert.match(JSON.stringify(host), /I accept the risks/);
const join = press(press(host, "Cancel"), "Join by Tailcat ID");
assert.match(JSON.stringify(join), warning);
assert.match(JSON.stringify(join), /Paste Tailcat ID/);
console.log("Compiled panel renders both consent flows");
const selected = press(press(join, "Cancel"), board.id.slice(0, 8));
const details = answer(selected, "view", { ...board,
  guard: { admission: "approval", locked: false, frozen: false, maxPeers: 8, ttl: "2h",
    agentAccess: "off", shareInvite: false, redactHome: true, roles: {} },
  peers: [], lobby: ["a".repeat(64) + " guest"], connectedRoles: {}, messages: [],
});
for (const label of ["Emergency Lockdown", "Lock new joins", "Freeze guest posts", "Approve (Read-Only)",
  "Approve (Read-Write)", "Reject & Ban", "ID hidden"]) {
  assert.ok(JSON.stringify(details).includes(label), "Missing " + label);
}
const settings = press(details, "Change settings");
assert.match(JSON.stringify(settings), /Open \(higher risk\)/);
assert.match(JSON.stringify(settings), /Preapprove read-only/);
assert.doesNotMatch(JSON.stringify(settings), /Reveal Tailcat ID/);
console.log("Compiled panel exposes lobby and safety settings");
