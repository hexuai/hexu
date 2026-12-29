// The settings of `tp config`: limits on what the daemon and everything it starts may use.
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { cpus, homedir, totalmem } from "node:os";
import { dirname, join } from "node:path";
import { fail } from "./errors.ts";

export const CONFIG = join(
  process.env.XDG_CONFIG_HOME || join(homedir(), ".config"),
  "turbopaseo",
  "config.json",
);
const MIN_MEMORY = 256 * 1024 ** 2;

type Setting = { default: string; help: string; check: (value: string) => boolean };

const isPercent = (value: string) => /^([1-9]\d?|100)%$/.test(value);
const isSize = (value: string) => /^\d+(\.\d+)?[KMGT]$/.test(value) || isPercent(value);

export const DAEMON_SETTINGS = {
  ugit: {
    name: "ugit",
    default: "auto",
    description: "run ugit instead of git: true, false, or auto to use the daemon default",
    path: "daemon.git.useUgit",
  },
  "worktrees-root": {
    name: "worktrees-root",
    default: "auto",
    description: "directory for Paseo-managed worktrees, or auto for worktrees under the Paseo home",
    path: "worktrees.root",
  },
};

/** The folders that the daemon can have a filesystem of its own for, by setting. */
export const MOUNTS: Record<string, string> = {
  "tmp-mount": "/tmp",
  "var-tmp-mount": "/var/tmp",
  "cache-mount": join(homedir(), ".cache"),
};

const mount = (folder: string): Setting => ({
  default: "none",
  help: `the daemon's ${folder} on Linux: tmpfs, an absolute path to a writable directory, or none`,
  check: (value) => value === "none" || value === "tmpfs" || value.startsWith("/"),
});

export const SETTINGS: Record<string, Setting> = {
  memory: {
    default: "80%",
    help: "the total for the daemon and all it starts: 16G, 512M, 80% of the installed memory, or none; at least 256M",
    check: (value) => value === "none" || (isSize(value) && bytes(value) >= MIN_MEMORY),
  },
  swap: {
    default: "none",
    help: "swap on top of the memory: a size like memory, 0, or none for no limit",
    check: (value) => value === "none" || value === "0" || isSize(value),
  },
  cpu: {
    default: "95%",
    help: "the total for the daemon and all it starts: 95% of all processor cores, 8 or 2.5 cores, or none",
    check: (value) => value === "none" || isPercent(value) || (/^\d+(\.\d+)?$/.test(value) && Number(value) >= 0.1),
  },
  tasks: {
    default: "none",
    help: "processes and threads: 4096, or none",
    check: (value) => value === "none" || (/^\d+$/.test(value) && Number(value) >= 100),
  },
  sandbox: {
    default: "auto",
    help: "what sets the limits: auto, systemd, cgroup, ulimit (memory of each process only), or none",
    check: (value) => ["auto", "systemd", "cgroup", "ulimit", "none"].includes(value),
  },
  "tmp-mount": mount("/tmp"),
  "var-tmp-mount": mount("/var/tmp"),
  "cache-mount": mount("~/.cache"),
};

export type Config = Record<string, string>;

export function savedConfig(): Config {
  if (!existsSync(CONFIG)) return {};
  const bad = (what: string): never => fail("parse", `${CONFIG}: ${what}`, "correct the file, or delete it for the defaults");
  let saved: unknown;
  try {
    saved = JSON.parse(readFileSync(CONFIG, "utf8"));
  } catch {
    bad("not valid JSON");
  }
  if (typeof saved !== "object" || saved === null || Array.isArray(saved)) bad("not an object");
  const config: Config = {};
  for (const [name, value] of Object.entries(saved as object)) {
    if (SETTINGS[name] === undefined) bad(`unknown setting ${name}`);
    if (typeof value !== "string" || !SETTINGS[name].check(value)) bad(`bad ${name}. ${name} is ${SETTINGS[name].help}`);
    config[name] = value;
  }
  return config;
}

export type SettingRow = { name: string; value: string; default: string; description: string };

export function settingRow(name: string, config: Config): SettingRow {
  const setting = SETTINGS[name];
  return { name, value: config[name] ?? setting.default, default: setting.default, description: setting.help };
}

/** Saves a setting, or drops it without a value. Returns whether the value differs from before. */
export function saveSetting(name: string, value: string | undefined): boolean {
  const config = savedConfig();
  const before = config[name];
  if (value === undefined) delete config[name];
  else {
    const clean = /^[\d.]+[kmgt]$/.test(value) ? value.toUpperCase() : value;
    if (!SETTINGS[name].check(clean)) fail("usage", `bad value "${value}"`, `${name} is ${SETTINGS[name].help}`);
    config[name] = clean;
  }
  if (config[name] === before) return false;
  mkdirSync(dirname(CONFIG), { recursive: true });
  const draft = `${CONFIG}.${process.pid}`;
  writeFileSync(draft, `${JSON.stringify(config, null, 2)}\n`);
  renameSync(draft, CONFIG);
  return true;
}

/** Size in bytes. Percentages use installed memory. */
export function bytes(size: string): number {
  if (size.endsWith("%")) {
    return Math.floor((totalmem() * parseInt(size, 10)) / 100);
  }
  const unit = "KMGT".indexOf(size.slice(-1));
  return Math.floor(parseFloat(size) * 1024 ** (unit + 1));
}

/** Processor cores. Percentages use all cores of the computer. */
export function cores(count: string): number {
  return count.endsWith("%") ? (cpus().length * parseInt(count, 10)) / 100 : Number(count);
}

export function read(path: string): string | undefined {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return undefined;
  }
}
