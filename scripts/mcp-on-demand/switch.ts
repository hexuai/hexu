import { homedir } from "node:os";
import { readFileSync, writeFileSync, lstatSync, mkdirSync, renameSync, unlinkSync } from "node:fs";
import { randomUUID } from "node:crypto";
import { isDeepStrictEqual } from "node:util";

const home = homedir();
const state = home + "/.local/state/mcp-on-demand";
const keys = JSON.parse(readFileSync(home + "/.config/mcp-on-demand/keys.json", "utf8"));
const targets = {
  claude: home + "/.claude.json",
  codex: home + "/.codex/config.toml",
  opencode: home + "/.config/opencode/opencode.jsonc",
};
const mode = process.argv[2];
if (!["install", "restore", "check"].includes(mode)) throw new Error("Use install, restore or check");
const names = ["blender", "solidcraft"] as const;
const originals = {
  blender: { command: "uvx", args: ["blender-mcp"] },
  solidcraft: { command: "/usr/bin/solidcraft-cli", args: ["mcp"] },
};
const baseUrl = "http://127.0.0.1:31947/";
function remote(name: (typeof names)[number]) {
  if (!/^[a-f0-9]{64}$/.test(keys[name])) throw new Error("Invalid proxy key");
  return { url: baseUrl + name, headers: { "X-Local-MCP-Key": keys[name] } };
}
function toml(name: (typeof names)[number], enabled: boolean) {
  const data = remote(name);
  return (
    "[mcp_servers." +
    name +
    "]\n" +
    (enabled
      ? 'url = "' + data.url + '"\nhttp_headers = { "X-Local-MCP-Key" = "' + keys[name] + '" }'
      : 'command = "' + originals[name].command + '"\nargs = ' + JSON.stringify(originals[name].args))
  );
}
const privateWrite = (path: string, s: string) => writeFileSync(path, s, { mode: 0o600, flag: "wx" });
const plans = Object.entries(targets)
  .map(([kind, path]) => {
    if (!lstatSync(path).isFile()) throw new Error("Expected a file: " + path);
    const original = readFileSync(path, "utf8");
    const parse = (s: string): any =>
      kind === "codex" ? Bun.TOML.parse(s) : kind === "opencode" ? Bun.JSONC.parse(s) : JSON.parse(s);
    const expected = parse(original);
    let result = original;
    for (const n of names) {
      if (kind === "opencode" && n === "blender") continue;
      const incoming = mode !== "restore";
      const json = (x: object) => '"' + n + '": ' + JSON.stringify(x, null, 2).replaceAll("\n", "\n    ");
      function entry(enabled: boolean) {
        if (kind === "claude")
          return json(enabled ? { type: "http", ...remote(n) } : { type: "stdio", ...originals[n], env: {} });
        if (kind === "opencode")
          return json(
            enabled
              ? { type: "remote", ...remote(n), oauth: false }
              : { command: [originals[n].command, ...originals[n].args], enabled: true, type: "local" },
          );
        return toml(n, enabled);
      }
      const from = entry(!incoming),
        to = entry(incoming);
      const config = expected[kind === "codex" ? "mcp_servers" : kind === "claude" ? "mcpServers" : "mcp"];
      const decode = (s: string) =>
        kind === "codex" ? parse(s).mcp_servers[n] : JSON.parse("{" + s + "}")[n];
      if (isDeepStrictEqual(config[n], decode(to))) continue;
      if (
        mode === "check" ||
        !isDeepStrictEqual(config[n], decode(from)) ||
        result.split(from).length !== 2
      ) {
        throw new Error("Unexpected " + kind + " " + n + " settings, no changes written");
      }
      result = result.replace(from, () => to);
      config[n] = decode(to);
    }
    if (!isDeepStrictEqual(parse(result), expected)) throw new Error("Unexpected changes in " + kind);
    console.log(kind, original === result ? "verified" : "only requested MCP entries differ");
    return { kind, path, original, result };
  })
  .filter((p) => p.original !== p.result);
function replace(path: string, original: string, result: string) {
  const temp = path + "." + randomUUID();
  privateWrite(temp, result);
  if (readFileSync(path, "utf8") !== original) {
    unlinkSync(temp);
    throw new Error("File changed while preparing update: " + path);
  }
  renameSync(temp, path);
}
if ((mode === "install" || mode === "restore") && plans.length) {
  const backup = state + "/backup-" + Date.now();
  mkdirSync(backup, { mode: 0o700 });
  for (const plan of plans) privateWrite(backup + "/" + plan.kind, plan.original);
  console.log("Private backups in", backup);
  const changed: typeof plans = [];
  try {
    for (const p of plans) {
      replace(p.path, p.original, p.result);
      changed.push(p);
    }
  } catch (e) {
    for (const p of changed.reverse()) replace(p.path, p.result, p.original);
    throw e;
  }
}
