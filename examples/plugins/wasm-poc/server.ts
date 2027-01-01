import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";

const run = promisify(execFile);

// Start a fresh, killable instance for each RPC. Only the host reads the local bundle.
export async function handle(method: string, input?: unknown) {
  const request = JSON.stringify({ method, input });
  if (Buffer.byteLength(request) > 16384) throw Error("Request too large");
  const { stdout } = await run(process.execPath, [
    "--wasm-max-mem-pages=64", "--wasm-max-table-size=4096",
    fileURLToPath(new URL("invoke.ts", import.meta.url)), request,
  ], { cwd: new URL(".", import.meta.url), timeout: 2000, killSignal: "SIGKILL", maxBuffer: 16384 });
  const reply = JSON.parse(stdout);
  if (reply.error) throw Error(reply.error);
  if (method === "hexu.manifest") {
    const { methods, tools } = reply.output ?? {};
    if (!Array.isArray(methods) || !Array.isArray(tools)) throw Error("Invalid discovery result");
    return { methods, tools };
  }
  const count = reply.output?.count;
  if (!Number.isInteger(count) || count < 0 || count > 0xffffffff) throw Error("Invalid counter result");
  return { count };
}

if (import.meta.main) {
  const [count, by] = process.argv.slice(2).map(Number);
  console.log(JSON.stringify(await handle("counter.add", { count, by })));
}
