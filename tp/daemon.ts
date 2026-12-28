// Starts the Paseo daemon with limits on what it and everything it starts may use.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmdirSync, writeFileSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { dirname, join } from "node:path";

const CONFIG = join(
  process.env.XDG_CONFIG_HOME || join(homedir(), ".config"),
  "turbopaseo",
  "config.json",
);
const CGROUPS = "/sys/fs/cgroup";
const MIN_MEMORY = 256 * 1024 ** 2;

export function fail(message: string): never {
  console.error(`tp: ${message}`);
  process.exit(1);
}

type Setting = { default: string; help: string; check: (value: string) => boolean };

const isSize = (value: string) => /^\d+(\.\d+)?[KMGT]$/.test(value) || /^([1-9]\d?|100)%$/.test(value);

const SETTINGS: Record<string, Setting> = {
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
    default: "none",
    help: "processor cores: 8, 2.5, or none",
    check: (value) => value === "none" || (/^\d+(\.\d+)?$/.test(value) && Number(value) >= 0.1),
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
};

type Config = Record<string, string>;

function savedConfig(): Config {
  if (!existsSync(CONFIG)) return {};
  let saved: unknown;
  try {
    saved = JSON.parse(readFileSync(CONFIG, "utf8"));
  } catch {
    fail(`${CONFIG} is not valid JSON`);
  }
  if (typeof saved !== "object" || saved === null || Array.isArray(saved)) fail(`${CONFIG} is not an object`);
  const config: Config = {};
  for (const [name, value] of Object.entries(saved)) {
    if (SETTINGS[name] === undefined) fail(`${CONFIG}: unknown setting ${name}`);
    if (typeof value !== "string" || !SETTINGS[name].check(value)) fail(`${CONFIG}: bad ${name}. ${name} is ${SETTINGS[name].help}`);
    config[name] = value;
  }
  return config;
}

/** `tp config`, `tp config <name>` and `tp config <name> <value>`. */
export function configure(name: string | undefined, value: string | undefined): void {
  const saved = savedConfig();
  if (name === undefined) {
    for (const [key, setting] of Object.entries(SETTINGS)) {
      const shown = saved[key] ?? `${setting.default} (default)`;
      console.log(`${key.padEnd(8)} ${shown.padEnd(15)} ${setting.help}`);
    }
    console.log(`\nChange one: tp config memory 16G. Go back: tp config memory default. Saved in ${CONFIG}`);
    return;
  }
  const setting = SETTINGS[name];
  if (setting === undefined) fail(`unknown setting ${name}; there are ${Object.keys(SETTINGS).join(", ")}`);
  if (value === undefined) {
    console.log(saved[name] ?? setting.default);
    return;
  }
  if (value === "default") delete saved[name];
  else {
    const clean = /^[\d.]+[kmgt]$/.test(value) ? value.toUpperCase() : value;
    if (!setting.check(clean)) fail(`bad value ${value}. ${name} is ${setting.help}`);
    saved[name] = clean;
  }
  mkdirSync(dirname(CONFIG), { recursive: true });
  writeFileSync(CONFIG, `${JSON.stringify(saved, null, 2)}\n`);
  console.log(`${name}: ${saved[name] ?? setting.default}; a running daemon keeps its limits until: tp restart`);
}

/** A size in bytes. A percentage is of the installed memory. */
function bytes(size: string): number {
  if (size.endsWith("%")) {
    const total = /^MemTotal:\s+(\d+) kB/m.exec(read("/proc/meminfo") ?? "")?.[1];
    if (total === undefined) fail("cannot read the installed memory; set tp config memory to a size like 16G");
    return Math.floor((Number(total) * 1024 * parseInt(size, 10)) / 100);
  }
  const unit = "KMGT".indexOf(size.slice(-1));
  return Math.floor(parseFloat(size) * 1024 ** (unit + 1));
}

function read(path: string): string | undefined {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return undefined;
  }
}

type Limits = { memory?: number; swap?: number; cpu?: number; tasks?: number };

function limitsOf(config: Config): Limits {
  const value = (name: string) => {
    const text = config[name] ?? SETTINGS[name].default;
    return text === "none" ? undefined : text;
  };
  const [memory, swap, cpu, tasks] = ["memory", "swap", "cpu", "tasks"].map(value);
  return {
    memory: memory === undefined ? undefined : bytes(memory),
    swap: swap === undefined ? undefined : swap === "0" ? 0 : bytes(swap),
    cpu: cpu === undefined ? undefined : Number(cpu),
    tasks: tasks === undefined ? undefined : Number(tasks),
  };
}

/** A command that runs the arguments after it within the limits. */
type Sandbox = { name: string; command: string[] };

/**
 * A transient scope, which takes the environment of this shell without copying it into properties
 * that others can read. Undefined where systemd cannot limit memory for this user.
 */
function systemdScope(limits: Limits): Sandbox | undefined {
  if (!existsSync("/run/systemd/system")) return undefined;
  const version = Number(/^systemd (\d+)/.exec(spawnSync("systemd-run", ["--version"], { encoding: "utf8" }).stdout ?? "")?.[1]);
  const properties = [
    limits.memory !== undefined && `MemoryMax=${limits.memory}`,
    limits.swap !== undefined && `MemorySwapMax=${limits.swap}`,
    limits.cpu !== undefined && `CPUQuota=${Math.round(limits.cpu * 100)}%`,
    limits.tasks !== undefined && `TasksMax=${limits.tasks}`,
    // One agent that runs out of memory must not stop the daemon and the others.
    version >= 253 && "OOMPolicy=continue",
  ].filter((property) => property !== false);
  const user = process.getuid?.() === 0 ? [] : ["--user"];
  const command = ["systemd-run", ...user, "--scope", "--quiet", "--collect", "--description=Paseo daemon started by tp"];
  for (const property of properties) command.push("-p", property);
  command.push("--");
  // Older systems accept the limit and ignore it.
  const probe = `cat "${CGROUPS}$(sed -n 's/^0:://p' /proc/self/cgroup)/memory.max"`;
  const result = spawnSync(command[0], [...command.slice(1), "sh", "-c", probe], { encoding: "utf8" });
  if (result.status !== 0 || !/^(\d+|max)$/.test((result.stdout ?? "").trim())) return undefined;
  return { name: "systemd", command };
}

const GROUP = "turbopaseo-";

/** A cgroup v2 folder of its own, where this user may make one: as root without systemd. */
function cgroup(limits: Limits): Sandbox | undefined {
  if (!existsSync(join(CGROUPS, "cgroup.controllers"))) return undefined;
  removeEmptyGroups();
  const group = join(CGROUPS, `${GROUP}${process.pid}`);
  const set = (file: string, value: string) => writeFileSync(join(group, file), value);
  try {
    try {
      writeFileSync(join(CGROUPS, "cgroup.subtree_control"), "+memory +cpu +pids");
    } catch {
      // Refused in a container, where they may be on already. Setting a limit fails if not.
    }
    mkdirSync(group);
    set("memory.max", String(limits.memory ?? "max"));
    if (limits.swap !== undefined) set("memory.swap.max", String(limits.swap));
    if (limits.cpu !== undefined) set("cpu.max", `${Math.round(limits.cpu * 100_000)} 100000`);
    if (limits.tasks !== undefined) set("pids.max", String(limits.tasks));
  } catch {
    removeEmptyGroups();
    return undefined;
  }
  const script = 'echo $$ > "$0" && exec "$@"';
  return { name: "cgroup", command: ["sh", "-c", script, join(group, "cgroup.procs")] };
}

function removeEmptyGroups(): void {
  for (const name of existsSync(CGROUPS) ? readdirSync(CGROUPS) : []) {
    if (!name.startsWith(GROUP)) continue;
    try {
      rmdirSync(join(CGROUPS, name));
    } catch {
      // Its daemon still runs.
    }
  }
}

function ulimit(limits: Limits): Sandbox {
  const kib = limits.memory === undefined ? "unlimited" : String(Math.floor(limits.memory / 1024));
  return { name: "ulimit", command: ["sh", "-c", 'ulimit -d "$0" && exec "$@"', kib] };
}

function sandboxFor(config: Config): Sandbox {
  const wanted = config.sandbox ?? SETTINGS.sandbox.default;
  const unlimited = { name: "none", command: [] };
  if (wanted === "none") return unlimited;
  if (process.platform !== "linux") {
    if (wanted !== "auto") fail(`sandbox ${wanted} needs Linux; run: tp config sandbox default`);
    console.error("tp: limits need Linux, so the daemon starts without them");
    return unlimited;
  }
  const limits = limitsOf(config);
  if (wanted === "auto") return systemdScope(limits) ?? cgroup(limits) ?? ulimit(limits);
  const found = wanted === "systemd" ? systemdScope(limits) : wanted === "cgroup" ? cgroup(limits) : ulimit(limits);
  return found ?? fail(`sandbox ${wanted} does not work here; run: tp config sandbox auto`);
}

function gib(size: number): string {
  if (size === 0) return "0";
  return size >= 1024 ** 3 ? `${(size / 1024 ** 3).toFixed(1)}G` : `${Math.round(size / 1024 ** 2)}M`;
}

/** The limits in force on a process, whatever started it. */
function limitsInForce(pid: number): string {
  const path = /^0::(.*)$/m.exec(read(`/proc/${pid}/cgroup`) ?? "")?.[1];
  const value = (file: string) => (path === undefined ? undefined : read(join(CGROUPS, path, file))?.trim());
  const size = (text: string | undefined) => (text === undefined || text === "max" ? undefined : Number(text));
  const parts: string[] = [];
  const memory = size(value("memory.max"));
  if (memory !== undefined) parts.push(`memory ${gib(Number(value("memory.current")))} of ${gib(memory)}`);
  const swap = size(value("memory.swap.max"));
  if (swap !== undefined) parts.push(`swap ${gib(swap)}`);
  const [quota, period] = (value("cpu.max") ?? "max").split(" ");
  if (quota !== "max") parts.push(`${Number(quota) / Number(period)} cores`);
  const tasks = size(value("pids.max"));
  if (tasks !== undefined) parts.push(`${tasks} tasks`);
  const total = parts.length > 0 ? `${parts.join(", ")} (${path?.split("/").pop() || "/"})` : undefined;
  const data = /^Max data size\s+(\d+)/m.exec(read(`/proc/${pid}/limits`) ?? "")?.[1];
  const each = data === undefined ? undefined : `memory ${gib(Number(data))} for each process`;
  return [each, total].filter((part) => part !== undefined).join("; ") || "none";
}

type Daemon = { pid: number | null; listen?: string | null };

function paseo(prefix: string[], binary: string, args: string[]): Daemon {
  const [command, ...rest] = [...prefix, binary, "daemon", ...args, "--json"];
  const result = spawnSync(command, rest, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  if (result.status !== 0) fail(`paseo daemon ${args[0]} failed${result.stdout ? `: ${result.stdout.trim()}` : ""}`);
  return JSON.parse(result.stdout) as Daemon;
}

/** Prints whether the daemon runs, and its limits. */
export function showDaemon(binary: string, home: string[]): boolean {
  const daemon = paseo([], binary, ["status", ...home]);
  if (daemon.pid === null) {
    console.log("daemon: not running; start it with: tp start");
    return false;
  }
  console.log(`daemon: PID ${daemon.pid}, ${daemon.listen ? `listening on ${daemon.listen}` : "not ready"}`);
  if (process.platform === "linux") console.log(`limits: ${limitsInForce(daemon.pid)}`);
  return true;
}

export function start(binary: string, home: string[]): void {
  if (paseo([], binary, ["status", ...home]).pid !== null) console.log("already running, with the limits it started with");
  else {
    const sandbox = sandboxFor(savedConfig());
    if (sandbox.name === "ulimit") {
    console.error("tp: ulimit sets only the memory of each process, not a total, and ignores swap, cpu and tasks");
    }
    paseo(sandbox.command, binary, ["start", ...home]);
    if (sandbox.command.includes("--user") && !existsSync(`/var/lib/systemd/linger/${userInfo().username}`)) {
      console.log("it stops when you log out; to keep it running: loginctl enable-linger");
    }
  }
  showDaemon(binary, home);
}

export function stop(binary: string, home: string[]): void {
  const { pid } = paseo([], binary, ["stop", ...home]);
  if (process.platform === "linux") removeEmptyGroups();
  console.log(pid === null ? "daemon: not running" : `daemon: stopped PID ${pid}`);
}

/** Whether this command runs in a terminal or agent of the daemon. */
function runsInside(daemon: Daemon): boolean {
  // Terminals are not children of the daemon, but know its address.
  const terminal = /^http:\/\/[^/]*:(\d+)\//.exec(process.env.PASEO_TERMINAL_ACTIVITY_URL ?? "")?.[1];
  if (terminal !== undefined && daemon.listen?.endsWith(`:${terminal}`)) return true;
  for (let pid = process.pid; pid > 1; ) {
    if (pid === daemon.pid) return true;
    pid = Number(/^PPid:\s+(\d+)/m.exec(read(`/proc/${pid}/status`) ?? "")?.[1] ?? 0);
  }
  return false;
}

export function restart(binary: string, home: string[]): void {
  const daemon = paseo([], binary, ["status", ...home]);
  if (daemon.pid !== null && runsInside(daemon)) fail("restarting the daemon would stop this command too; run it outside Paseo");
  // Fails on unusable settings while the old daemon still runs.
  if (process.platform === "linux") sandboxFor(savedConfig());
  stop(binary, home);
  start(binary, home);
}
