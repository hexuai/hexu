import { existsSync } from "node:fs";

type Env = Record<string, string | undefined>;

// MSYS normally converts paths for native programs, but HOME and provider overrides can remain POSIX paths.
export function windowsAgentEnv(source: Env, exists = existsSync): Env {
  const env = { ...source };
  const keys = Object.keys(env);
  const key = (name: string) => keys.find((k) => k.toUpperCase() === name) ?? name;
  const get = (name: string) => env[key(name)] ?? "";
  const path = get("PATH");
  const parts = path.includes(";") || /^[A-Za-z]:[\\/]/.test(path) ? path.split(";") : path.split(":");
  const native = (s: string) => /^[A-Za-z]:[\\/]/.test(s) || s.startsWith("\\\\");
  function drive(value: string) {
    if (/^\/[a-z](\/|$)/i.test(value)) return value[1].toUpperCase() + ":\\" + value.slice(3).replace(/\//g, "\\");
    return value;
  }
  const root = parts.map((s) => drive(s).replace(/^"|"$/g, "").replace(/\//g, "\\"))
    .find((s) => native(s) && /\\usr\\bin\\?$/i.test(s))?.replace(/\\usr\\bin\\?$/i, "");
  function convert(value: string) {
    if (root && /^\/(home|usr|opt|mingw64|ucrt64|clang64)(\/|$)/.test(value)) return root + value.replace(/\//g, "\\");
    return drive(value);
  }

  const dirs = parts.filter(Boolean).map(convert);
  const add = (value: string) => {
    const dir = convert(value).replace(/\//g, "\\");
    if (native(dir) && !dir.includes(";") && !dirs.some((s) => s.toLowerCase() === dir.toLowerCase()) && exists(dir)) {
      dirs.push(dir);
    }
  };
  const home = convert(get("HOME"));
  const profile = get("USERPROFILE");
  if (native(home)) env[key("HOME")] = home;
  for (const base of [home, profile]) {
    if (!native(base)) continue;
    add(base + "\\.local\\bin");
    add(base + "\\bin");
    add(base + "\\.npm-global");
    add(base + "\\.bun\\bin");
    add(base + "\\.cargo\\bin");
    add(base + "\\scoop\\shims");
  }
  if (get("APPDATA")) add(get("APPDATA") + "\\npm");
  if (get("NPM_CONFIG_PREFIX")) add(get("NPM_CONFIG_PREFIX"));
  env[key("PATH")] = dirs.join(";");

  for (const [name, folder] of [["CODEX_HOME", ".codex"], ["CLAUDE_CONFIG_DIR", ".claude"]]) {
    const explicit = get(name);
    if (explicit) {
      env[key(name)] = convert(explicit);
    } else if (native(home) && home.toLowerCase() !== profile.toLowerCase() && exists(home + "\\" + folder)
      && (get("MSYSTEM") || !native(profile) || !exists(profile + "\\" + folder))) {
      env[key(name)] = home + "\\" + folder;
    }
  }
  for (const name of ["MICROAGENT_CONFIG", "MICROAGENT_SESSION_DIR"]) {
    const explicit = get(name);
    if (explicit) env[key(name)] = convert(explicit);
  }
  return env;
}
