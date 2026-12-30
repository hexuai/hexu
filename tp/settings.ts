// The settings of `tp config`: limits on what the daemon and everything it starts may use.
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { cpus, homedir, totalmem } from "node:os";
import { dirname, join } from "node:path";
import { fail } from "./errors.ts";
import { replaceFile } from "./files.ts";

export const CONFIG = join(
  process.env.XDG_CONFIG_HOME || join(homedir(), ".config"),
  "turbopaseo",
  "config.json",
);
const MIN_MEMORY = 256 * 1024 ** 2;
const MIN_WORKSPACE_MEMORY = 16 * 1024 ** 2;
const MIN_WORKSPACE_TASKS = 16;

type Setting = { default: string; help: string; check: (value: string) => boolean };

const isPercent = (value: string) => /^([1-9]\d?|100)%$/.test(value);
const isSize = (value: string) =>
  isPercent(value) || (/^\d+(\.\d+)?[KMGT]$/.test(value) && Number.isSafeInteger(bytes(value)));
const isCpu = (value: string) =>
  isPercent(value) || (/^\d+(\.\d+)?$/.test(value) && Number(value) >= 0.1 && Number.isSafeInteger(Math.round(Number(value) * 100_000)));
const isTasks = (value: string, minimum: number) =>
  /^\d+$/.test(value) && Number.isSafeInteger(Number(value)) && Number(value) >= minimum;

export const WORKSPACE_SANDBOX_MODES = ["none", "auto", "cgroup", "systemd", "job", "process-group"] as const;

export const DAEMON_SETTINGS = {
  ugit: {
    name: "ugit",
    default: "auto",
    description: "run experimental ugit instead of git: true, false, or auto to use the daemon default (Git)",
    path: "daemon.git.useUgit",
  },
  "worktrees-root": {
    name: "worktrees-root",
    default: "auto",
    description: "directory for Paseo-managed worktrees, or auto for worktrees under the Paseo home",
    path: "worktrees.root",
  },
  "workspace-sandbox": {
    name: "workspace-sandbox",
    default: "none",
    description: "per-workspace containment: none, auto, cgroup, systemd, job (Windows), or process-group (macOS/POSIX)",
    path: "daemon.workspaceSandbox.mode",
  },
  "workspace-memory": {
    name: "workspace-memory",
    default: "none",
    description: "memory cap per workspace: 4G, 512M, 25% of installed memory, or none; at least 16M",
    path: "daemon.workspaceSandbox.memory",
  },
  "workspace-swap": {
    name: "workspace-swap",
    default: "none",
    description: "swap cap per workspace: a size like workspace-memory, 0, or none",
    path: "daemon.workspaceSandbox.swap",
  },
  "workspace-cpu": {
    name: "workspace-cpu",
    default: "none",
    description: "CPU cap per workspace: 1% to 100% of all cores, at least 0.1 cores, or none",
    path: "daemon.workspaceSandbox.cpu",
  },
  "workspace-tasks": {
    name: "workspace-tasks",
    default: "none",
    description: "processes and threads per workspace: 16 to 4294967295 or none",
    path: "daemon.workspaceSandbox.tasks",
  },
};

export type DaemonSettingName = keyof typeof DAEMON_SETTINGS;

/** Validates and normalizes a daemon setting value, or fails with a usage error. */
export function normalizeDaemonSetting(name: DaemonSettingName, raw: string): string {
  const trimmed = raw.trim();
  if (name === "ugit") {
    if (!["auto", "true", "false"].includes(trimmed)) fail("usage", "ugit expects true, false, or auto");
    return trimmed;
  }
  if (name === "worktrees-root") {
    if (!trimmed || trimmed.includes("\0")) fail("usage", "worktrees-root expects a directory path or auto");
    return trimmed;
  }
  if (name === "workspace-sandbox") {
    if (!(WORKSPACE_SANDBOX_MODES as readonly string[]).includes(trimmed)) {
      fail("usage", `bad value "${raw}"`, `workspace-sandbox is ${DAEMON_SETTINGS[name].description}`);
    }
    return trimmed;
  }
  if (name === "workspace-memory") {
    const clean = /^[\d.]+[kmgt]$/.test(trimmed) ? trimmed.toUpperCase() : trimmed;
    if (clean !== "none" && (!isSize(clean) || bytes(clean) < MIN_WORKSPACE_MEMORY)) {
      fail("usage", `bad value "${raw}"`, `workspace-memory is ${DAEMON_SETTINGS[name].description}`);
    }
    return clean;
  }
  if (name === "workspace-swap") {
    const clean = /^[\d.]+[kmgt]$/.test(trimmed) ? trimmed.toUpperCase() : trimmed;
    if (clean !== "none" && clean !== "0" && !isSize(clean)) {
      fail("usage", `bad value "${raw}"`, `workspace-swap is ${DAEMON_SETTINGS[name].description}`);
    }
    return clean;
  }
  if (name === "workspace-cpu") {
    if (trimmed !== "none" && !isCpu(trimmed)) {
      fail("usage", `bad value "${raw}"`, `workspace-cpu is ${DAEMON_SETTINGS[name].description}`);
    }
    return trimmed;
  }
  // workspace-tasks
  if (trimmed !== "none" && (!isTasks(trimmed, MIN_WORKSPACE_TASKS) || Number(trimmed) > 0xffff_ffff)) {
    fail("usage", `bad value "${raw}"`, `workspace-tasks is ${DAEMON_SETTINGS[name].description}`);
  }
  return trimmed === "none" ? trimmed : String(Number(trimmed));
}

/** The folders that the daemon can have a filesystem of its own for, by setting. */
export const MOUNTS: Record<string, string> = {
  "tmp-mount": "/tmp",
  "var-tmp-mount": "/var/tmp",
  "cache-mount": join(homedir(), ".cache"),
  "scratch-mount": join(homedir(), ".scratch"),
  "npm-mount": join(homedir(), ".npm"),
};

const mount = (folder: string): Setting => ({
  default: "none",
  help: `the daemon's ${folder} on Linux: tmpfs, an absolute path to a writable directory, or none`,
  check: (value) => value === "none" || value === "tmpfs" || (value.startsWith("/") && !value.includes("\0")),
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
    help: "CPU cap for the daemon and its children: 1% to 100% of all cores, at least 0.1 cores, or none",
    check: (value) => value === "none" || isCpu(value),
  },
  tasks: {
    default: "none",
    help: "processes and threads: an integer of at least 100 or none",
    check: (value) => value === "none" || isTasks(value, 100),
  },
  sandbox: {
    default: "auto",
    help: "what sets the limits: auto, systemd, cgroup, ulimit (memory of each process only), or none",
    check: (value) => ["auto", "systemd", "cgroup", "ulimit", "none"].includes(value),
  },
  "tmp-mount": mount("/tmp"),
  "var-tmp-mount": mount("/var/tmp"),
  "cache-mount": mount("~/.cache"),
  "scratch-mount": mount("~/.scratch"),
  "npm-mount": mount("~/.npm"),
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
    if (!Object.hasOwn(SETTINGS, name)) bad(`unknown setting ${name}`);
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
    const trimmed = Object.hasOwn(MOUNTS, name) ? value : value.trim();
    const clean = /^[\d.]+[kmgt]$/.test(trimmed) ? trimmed.toUpperCase() : trimmed;
    if (!SETTINGS[name].check(clean)) fail("usage", `bad value "${value}"`, `${name} is ${SETTINGS[name].help}`);
    config[name] = clean;
  }
  if (config[name] === before) return false;
  mkdirSync(dirname(CONFIG), { recursive: true, mode: 0o700 });
  replaceFile(CONFIG, `${JSON.stringify(config, null, 2)}\n`, 0o600);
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
