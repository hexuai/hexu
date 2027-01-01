import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { instantiate, loadCounter } from "./host.ts";
import { handle } from "./server.ts";

for (const folder of ["wasm-poc", "wasm-ui-rust", "wasm-ui-c"]) {
  test(`${folder} renders, handles a press once and retains state`, () => {
    const draw = loadCounter(folder);
    const first = draw({});
    const [text, button] = first.screens[0].tree.children;
    assert.equal(text.text, "Count: 0");
    const event = { kind: "press", id: button.actionId, gen: first.gen };
    const next = draw({ event });
    assert.equal(next.screens[0].tree.children[0].text, "Count: 1");
    assert.deepEqual(draw({ event }), next);
    assert.deepEqual(draw({}), next);
    assert.equal(loadCounter(folder)({}).gen, 0);
    assert.throws(() => draw({ data: "x".repeat(16384) }), /too large/);
    if (folder !== "wasm-poc") {
      assert.throws(() => loadCounter(folder, "server"), /Invalid Wasm entry/);
    }
  });
}

test("discovery exposes the package action without changing the screen", async () => {
  const manifest = JSON.parse(readFileSync(new URL("paseo-plugin.json", import.meta.url), "utf8"));
  const action = manifest.managerActions["counter.add"];
  assert.equal(action.rpc, true);
  const expected = {
    methods: ["counter.add"],
    tools: [{
      name: "counter_add",
      description: "Add counts.",
      method: "counter.add",
      inputSchema: action.input,
    }],
  };
  const evaluate = loadCounter();
  const screen = evaluate({ event: { kind: "press", id: "increment", gen: 0 } });
  assert.deepEqual(evaluate({ method: "hexu.manifest" }), { output: expected });
  assert.deepEqual(evaluate({}), screen);

  const discovery = await handle("hexu.manifest");
  assert.deepEqual(discovery, expected);
  assert.deepEqual(await handle(discovery.tools[0].method, { count: 39, by: 3 }), { count: 42 });
});

test("the tool validates the method, integer inputs and overflow", async () => {
  await assert.rejects(handle("counter.clear", {}), /Unknown method/);
  await assert.rejects(handle("counter.add", { count: 1, by: -1 }), /unsigned/);
  await assert.rejects(handle("counter.add", { count: 1, by: 2, extra: true }), /unsigned/);
  await assert.rejects(handle("counter.add", { count: 0xffffffff, by: 1 }), /overflow/);
});

test("an import is refused before instantiation", () => {
  // (module (import "env" "read" (func)))
  const bytes = Buffer.from("0061736d01000000010401600000020c0103656e7604726561640000", "hex");
  assert.throws(() => instantiate(bytes), /Imports are forbidden/);
});
