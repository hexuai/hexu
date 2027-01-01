// Run with node scripts/porffor-plugin-examples-check.ts <prepared Porffor checkout>.
// Compiles the examples for each SDK and uses them the same way, against their own server code.
import assert from "node:assert/strict";
import { execFile, execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";

const compiler = process.argv[2];
assert.ok(compiler, "Pass the prepared Porffor checkout");
const root = resolve(import.meta.dirname, "..");
const modules = join(root, "paseo/node_modules");
const work = mkdtempSync(join(tmpdir(), "porffor-plugin-examples-"));
const env = {
  ...process.env,
  PORF_ENTRY: resolve(compiler, "runtime/index.js"),
  NODE_PATH: [modules, process.env.NODE_PATH].filter(Boolean).join(delimiter),
  PATH: [join(modules, ".bin"), process.env.PATH].join(delimiter),
};
const run = promisify(execFile);

// Reads one input per line and writes the size of each output before it.
writeFileSync(join(work, "host.c"), `
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char** argv) {
  void* library = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
  if (!library) return 2;
  int (*eval)(const char*, char**, size_t*) = dlsym(library, "paseo_plugin_eval");
  char* line = 0;
  size_t room = 0;
  while (getline(&line, &room, stdin) > 0) {
    char* out;
    size_t size;
    line[strcspn(line, "\\n")] = 0;
    if (eval(line, &out, &size)) return 3;
    printf("%zu\\n", size);
    fwrite(out, 1, size, stdout);
    fflush(stdout);
  }
  return 0;
}
`);
execFileSync(process.env.CC ?? "cc", [join(work, "host.c"), "-ldl", "-o", join(work, "host")]);
writeFileSync(join(work, "sdk.mjs"), "export const defineRpc = (definition) => definition;\n");

type Handler = { input: { parse(value: unknown): unknown }; output: { parse(value: unknown): unknown }; run(input: unknown): Promise<unknown> };
async function server(dir: string, name: string) {
  const file = join(work, `${name}.server.mjs`);
  await run("esbuild", [join(dir, "index.server.ts"), "--bundle", "--platform=node", "--format=esm",
    `--alias:@getpaseo/plugin=${join(work, "sdk.mjs")}`, `--outfile=${file}`], { env });
  const handlers = new Map<string, Handler>();
  (await import(pathToFileURL(file).href)).default({
    handle: (rpc: any, handle: any) => handlers.set(rpc.name, { input: rpc.input, output: rpc.output, run: (input) => handle(input, {}) }),
  });
  return async (method: string, input: unknown) => {
    const handler = handlers.get(method);
    assert.ok(handler, `${name} asks for ${method}, which its server lacks`);
    return handler.output.parse(await handler.run(handler.input.parse(input)));
  };
}

function start(library: string) {
  const child = spawn(join(work, "host"), [library], { stdio: ["pipe", "pipe", "inherit"], timeout: 60_000 });
  let buffer = Buffer.alloc(0);
  let wake = () => {};
  let ended = false;
  child.stdout.on("data", (chunk) => { buffer = Buffer.concat([buffer, chunk]); wake(); });
  child.on("exit", () => { ended = true; wake(); });
  return {
    stop: () => child.stdin.end(),
    async draw(input: object): Promise<any> {
      child.stdin.write(JSON.stringify({ agents: {}, workspaces: {}, settings: {}, answers: [], ...input }) + "\n");
      for (;;) {
        const at = buffer.indexOf(10);
        const end = at + 1 + Number(buffer.subarray(0, at));
        if (at >= 0 && buffer.length >= end) {
          const output = buffer.subarray(at + 1, end).toString();
          buffer = buffer.subarray(end);
          return JSON.parse(output);
        }
        assert.ok(!ended, "the plugin ended its process");
        await new Promise<void>((done) => { wake = done; });
      }
    },
  };
}

function find(tree: unknown, test: (node: any) => boolean): any {
  if (typeof tree !== "object" || tree === null) return undefined;
  if (!Array.isArray(tree) && test(tree)) return tree;
  for (const child of Object.values(tree)) {
    const found = find(child, test);
    if (found) return found;
  }
  return undefined;
}

async function use(name: string, entry: string) {
  const dir = join(root, "examples/plugins", name);
  const library = join(work, `${name}.so`);
  const [answer] = await Promise.all([
    server(dir, name),
    run(process.env.NODE ?? "node", [resolve(import.meta.dirname, "build-porffor-plugin-so.mjs"), join(dir, entry), library], { env, timeout: 120_000 }),
  ]);
  const plugin = start(library);
  let out: any;
  let result: any;
  /** Draws, and answers what the plugin asks its server until it asks for nothing. */
  async function step(event?: object, openScreen = "notes") {
    out = await plugin.draw({ event, openScreen });
    for (let round = 0; ; round++) {
      assert.ok(round < 10, "the plugin keeps asking");
      result = out.effects.find((effect: any) => effect.kind === "answer") ?? result;
      const answers = [];
      for (const { kind, call, method, input } of out.effects) {
        if (kind === "rpc") answers.push(await answer(method, input).then((output) => ({ call, output }), (error) => ({ call, error: String(error) })));
      }
      if (answers.length === 0) return;
      out = await plugin.draw({ answers, openScreen });
    }
  }
  const page = () => out.screens.find((screen: any) => screen.id === "notes");
  const shows = (text: string) => find(page().tree, (node) => node.kind === "text" && node.text === text) !== undefined;
  const press = async (label: string) => {
    const button = find(page().tree, (node) => node.actionId && JSON.stringify(node).includes(`"${label}"`));
    assert.ok(button && !button.disabled, `${name} has a button ${label}`);
    await step({ kind: "press", id: button.actionId, gen: out.gen });
  };
  const act = async (id: string, input: object) => {
    result = undefined;
    await step({ kind: "describe", check: id, call: 2 });
    assert.equal(result?.output.actions.find((a: any) => a.id === id)?.checkedCall, 2);
    result = undefined;
    await step({ kind: "act", id, input, call: 1, checkedCall: 2 });
    assert.equal(result?.error, undefined);
    return result.output;
  };

  await step();
  assert.match(page().title, /Notes$/);
  assert.match(JSON.stringify(out.composerItems), /Notes/);
  const field = find(page().tree, (node) => node.kind === "input");
  await step({ kind: "input", id: field.inputId, value: "Buy milk", gen: out.gen });
  await press("Add");
  assert.ok(shows("Buy milk"), "the page shows the added note");

  await step({ kind: "describe", call: 1 });
  const effects = Object.fromEntries(result.output.actions.map((action: any) => [action.id, action.effect]));
  assert.equal(effects["notes.list"], "read");
  assert.equal(effects["notes.add"], "change");
  assert.equal(effects["notes.clear"], "change");
  assert.deepEqual(await act("notes.add", { text: "Call Ada" }), { notes: ["Buy milk", "Call Ada"] });
  assert.deepEqual(await act("notes.list", {}), { notes: ["Buy milk", "Call Ada"] });
  await press("Clear");
  assert.ok(!shows("Buy milk"), "the page is empty again");
  assert.deepEqual(await act("notes.list", {}), { notes: [] });

  if (name === "dsh-notes") {
    const id = "dsh-notes#settings";
    await step(undefined, id);
    const settings = () => out.screens.find((screen: any) => screen.id === id);
    const more = find(settings().tree, (node) => node.actionId);
    await step({ kind: "press", id: more.actionId, gen: out.gen }, id);
    assert.match(JSON.stringify(settings().tree), /Keep at most 20 notes/);
    assert.deepEqual(await act("settings.dsh-notes.read", {}), { limit: 20 });
  }
  plugin.stop();
  console.log(`ok: ${name}`);
}

try {
  await Promise.all([
    use("tpui-notes", "index.tpui.tsx"),
    use("paseo-notes", "index.client.tsx"),
    use("dsh-notes", "lib/client.js"),
  ]);
} finally {
  rmSync(work, { recursive: true, force: true });
}
