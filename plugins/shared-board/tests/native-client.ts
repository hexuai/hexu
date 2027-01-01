// Run with Bun and the path to a compiled client library.
import assert from "node:assert/strict";
import { CString, dlopen, ptr } from "bun:ffi";

const { symbols } = dlopen(process.argv[2]!, {
  paseo_plugin_eval: { args: ["ptr","ptr","ptr"], returns: "i32" },
  paseo_plugin_free: { args: ["ptr"], returns: "void" },
});
function frame(input: object = {}) {
  const data = Buffer.from(JSON.stringify({ workspaceId: "w", ...input }) + "\0");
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
const first = frame();
const warning = /EXPERIMENTAL & POTENTIALLY DANGEROUS/;
assert.match(JSON.stringify(first),warning);
const host = press(first,"Host a shared board");
assert.match(JSON.stringify(host),warning);
assert.match(JSON.stringify(host),/I accept the risks/);
const join = press(press(host,"Cancel"),"Join by Tailcat ID");
assert.match(JSON.stringify(join),warning);
assert.match(JSON.stringify(join),/Paste Tailcat ID/);
console.log("Compiled panel renders both consent flows");
