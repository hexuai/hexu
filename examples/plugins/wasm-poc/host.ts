import { readFileSync } from "node:fs";

const manifest = JSON.parse(readFileSync(new URL("hexu-plugin.json", import.meta.url), "utf8"));

// Keep the export lookup and memory checks identical for UI and tool calls.
export function instantiate(bytes: Uint8Array) {
  if (manifest.wasm.abi !== 1 || bytes.byteLength > 512 * 1024) throw Error("Unsupported module");
  const module = new WebAssembly.Module(bytes);
  if (WebAssembly.Module.imports(module).length) throw Error("Imports are forbidden");
  const { memory, hexu_input_v1: input, hexu_eval_v1: evaluate } = new WebAssembly.Instance(module).exports;
  if (!(memory instanceof WebAssembly.Memory) || typeof input !== "function" || typeof evaluate !== "function") {
    throw Error("Missing ABI v1 exports");
  }

  return (request: object) => {
    const data = new TextEncoder().encode(JSON.stringify(request));
    if (data.length > 16384) throw Error("Request too large");
    const ptr = input() >>> 0;
    new Uint8Array(memory.buffer, ptr, data.length).set(data);
    const result = BigInt.asUintN(64, evaluate(data.length));
    const length = Number(result & 0xffffffffn);
    if (!length || length > 16384) throw Error("Invalid response size");
    // A call can grow memory and detach the previous buffer.
    const reply = new Uint8Array(memory.buffer, Number(result >> 32n), length);
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(reply));
  };
}

export function loadCounter() {
  return instantiate(readFileSync(new URL(manifest.wasm.module, import.meta.url)));
}
