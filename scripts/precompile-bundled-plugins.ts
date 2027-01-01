// Run after staging so the hash covers exactly the files tp installs.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const builder = fileURLToPath(new URL("./build-porffor-plugin-so.mjs", import.meta.url));
const entries = ["index.tpui.tsx", "index.tpui.ts", "index.client.tsx", "index.client.ts", "index.client.jsx", "index.client.js"];

// Match plugin_aot::find_client_entry, including DSH's package export.
function clientEntry(dir: string): string | undefined {
  const primary = entries.map(name => join(dir, name)).find(path => statSync(path, { throwIfNoEntry: false })?.isFile());
  if (primary) return primary;
  const file = join(dir, "package.json");
  if (!existsSync(file)) return;
  const pkg = JSON.parse(readFileSync(file, "utf8"));
  if (!pkg.dsh?.client || typeof pkg.dsh.client !== "object" || Array.isArray(pkg.dsh.client)) return;
  const client = pkg.exports?.["./client"];
  const name = typeof client === "string" ? client : client?.default;
  if (typeof name !== "string" || name.startsWith("/") || /[\\:]/.test(name) || name.split("/").includes("..") ||
      !statSync(join(dir, name), { throwIfNoEntry: false })?.isFile()) {
    throw new Error(`Missing or invalid DSH client export in ${file}`);
  }
  return join(dir, name);
}

function sha256(path: string) {
  return createHash("sha256").update(readFileSync(path)).digest();
}

// Match manager::plugin_digest. Each UTF-8 path ends in NUL and precedes a fixed-size digest.
export function sourceHash(root: string): string {
  const hash = createHash("sha256");
  function visit(prefix: string) {
    const files = readdirSync(join(root, prefix), { withFileTypes: true });
    files.sort((a, b) => Buffer.compare(Buffer.from(a.name), Buffer.from(b.name)));
    for (const file of files) {
      const path = prefix + file.name;
      if (path === ".turbopaseo-bundled") continue;
      if (file.isDirectory()) {
        hash.update(`D:${path}\0`);
        visit(path + "/");
      } else if (file.isFile()) hash.update(`F:${path}\0`).update(sha256(join(root, path)));
      else throw new Error(`Unsupported plugin file: ${path}`);
    }
  }
  visit("");
  return hash.digest("hex");
}

function compile(entry: string, output: string) {
  execFileSync("node", [builder, entry, output, "--portable"], {
    stdio: "inherit",
    env: { ...process.env, PORFFOR_BUNDLE_ONLY: "0" },
  });
}

export function precompileBundledPlugins(release: string, build = compile) {
  if (process.platform !== "linux" || process.arch !== "x64") {
    throw new Error("The portable TPUI plugin builder requires Linux x64");
  }
  const plugins = join(release, "plugins");
  const out = join(release, "aot-plugins");
  mkdirSync(out, { recursive: true });
  for (const name of readdirSync(plugins).sort()) {
    const dir = join(plugins, name);
    const id = name.replace(/^\./, "");
    const entry = clientEntry(dir);
    if (!entry) continue;
    const key = `${id}.v2-linux-x86_64-${sourceHash(dir)}.so`;
    const library = join(out, key);
    build(entry, library);
    writeFileSync(library + ".sha256", sha256(library).toString("hex") + "\n");
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (!process.argv[2]) throw new Error("usage: precompile-bundled-plugins.ts <staged-release>");
  precompileBundledPlugins(resolve(process.argv[2]));
}
