import { randomBytes, randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const app = join(homedir(), ".local/share/mcp-on-demand");
const state = join(homedir(), ".local/state/mcp-on-demand");
const config = join(homedir(), ".config/mcp-on-demand");
const units = join(homedir(), ".config/systemd/user");
const unit = "mcp-on-demand.service";
const unitSource = readFileSync(join(import.meta.dir, unit), "utf8");
const unitPath = join(units, unit);
if (existsSync(unitPath) && readFileSync(unitPath, "utf8") !== unitSource) {
  throw new Error("Refusing to overwrite a different unit at " + unitPath);
}

const build = await Bun.build({
  entrypoints: [join(import.meta.dir, "proxy.ts")],
  target: "node",
  format: "esm",
});
if (!build.success)
  throw new AggregateError(build.logs, "Build failed. Check the installed Paseo dependencies.");

for (const dir of [config, app, join(state, "work"), units]) {
  mkdirSync(dir, { recursive: true, mode: 0o700 });
}
const keys = join(config, "keys.json");
if (!existsSync(keys)) {
  const key = () => randomBytes(32).toString("hex");
  writeFileSync(keys, JSON.stringify({ blender: key(), solidcraft: key() }), { mode: 0o600, flag: "wx" });
}
function install(file: string, data: string) {
  const temp = file + "." + randomUUID();
  writeFileSync(temp, data, { mode: 0o600, flag: "wx" });
  renameSync(temp, file);
}
install(join(app, "proxy.mjs"), await build.outputs[0].text());
for (const file of ["README.md", "switch.ts", "proxy.ts", unit]) {
  install(join(app, file), readFileSync(join(import.meta.dir, file), "utf8"));
}
if (!existsSync(unitPath)) install(unitPath, unitSource);
console.log("Installed the proxy and user unit. See", join(app, "README.md"), "for activation.");
