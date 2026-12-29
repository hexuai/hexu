// Starts Paseo with resource limits for the daemon and its descendants.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, realpathSync, rmdirSync, writeFileSync } from "node:fs";
import { userInfo } from "node:os";
import { join } from "node:path";
import { note, warn } from "./cli.ts";
import { fail } from "./errors.ts";
import { bytes, cores, MOUNTS, read, savedConfig, SETTINGS } from "./settings.ts";
import type { Config } from "./settings.ts";
import { windowsAgentEnv } from "./windows-agents.ts";

const CGROUPS = "/sys/fs/cgroup";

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
    cpu: cpu === undefined ? undefined : cores(cpu),
    tasks: tasks === undefined ? undefined : Number(tasks),
  };
}

/** Some systems let a user limit memory but not CPU, which must not cost the other limits. */
function warnWithoutCpu(): void {
  warn("this system does not let you limit cpu, so the daemon starts without that limit");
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
  // Older systems accept the limits and ignore them.
  const probe = `cd "${CGROUPS}$(sed -n 's/^0:://p' /proc/self/cgroup)" && cat memory.max && { cat cpu.max 2>/dev/null || echo max; }`;
  const result = spawnSync(command[0], [...command.slice(1), "sh", "-c", probe], { encoding: "utf8" });
  const [memory, cpu] = (result.stdout ?? "").trim().split("\n");
  if (result.status !== 0 || !/^(\d+|max)$/.test(memory)) return undefined;
  if (limits.cpu !== undefined && cpu.startsWith("max")) warnWithoutCpu();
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
    if (limits.tasks !== undefined) set("pids.max", String(limits.tasks));
    try {
      if (limits.cpu !== undefined) set("cpu.max", `${Math.round(limits.cpu * 100_000)} 100000`);
    } catch {
      warnWithoutCpu();
    }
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

function resourceSandbox(config: Config): Sandbox {
  const wanted = config.sandbox ?? SETTINGS.sandbox.default;
  const unlimited = { name: "none", command: [] };
  if (wanted === "none") return unlimited;
  if (process.platform !== "linux") {
    if (wanted !== "auto") fail("unsupported", `sandbox ${wanted} needs Linux`, "run: tp config unset sandbox");
    warn("limits need Linux, so the daemon starts without them");
    return unlimited;
  }
  const limits = limitsOf(config);
  if (wanted === "auto") return systemdScope(limits) ?? cgroup(limits) ?? ulimit(limits);
  const found = wanted === "systemd" ? systemdScope(limits) : wanted === "cgroup" ? cgroup(limits) : ulimit(limits);
  return found ?? fail("unsupported", `sandbox ${wanted} does not work here`, "run: tp config unset sandbox");
}

function isIn(folder: string, path: string): boolean {
  return path === folder || path.startsWith(`${folder}/`);
}

/** Runs a command with other filesystems at the folders of `MOUNTS` that are set. */
function ownMounts(config: Config, home: string): string[] {
  const mounts = Object.entries(MOUNTS).flatMap(([name, folder]) => {
    const source = config[name] ?? SETTINGS[name].default;
    if (source === "none") return [];
    // Bubblewrap does not follow a link to an absolute path.
    return [{ name, source, folder, target: existsSync(folder) ? realpathSync(folder) : folder }];
  });
  if (mounts.length === 0) return [];
  if (process.platform !== "linux") fail("unsupported", `${mounts[0].name} needs Linux`);

  // Paseo publishes its owner socket here so clients outside the mount namespace can reach it.
  const runtime = process.env.XDG_RUNTIME_DIR ?? "";
  let runtimePath = "";
  try {
    if (runtime.startsWith("/")) runtimePath = realpathSync(runtime);
  } catch {
    // The path is checked below.
  }
  const isShort = Buffer.byteLength(join(runtime, "paseo", "owner-0000000000000000.sock")) <= 103;
  for (const { name, folder, target } of mounts) {
    const isHidden = (path: string) => isIn(folder, path) || isIn(target, path);
    if (isHidden(home)) fail("unsupported", `${name} needs a Paseo home outside ${folder}`);
    if (!runtimePath || !isShort || isHidden(runtime) || isHidden(runtimePath)) {
      fail("unsupported", `${name} needs a short XDG_RUNTIME_DIR outside ${folder} for Paseo IPC`);
    }
  }

  const command = ["bwrap", "--dev-bind", "/", "/"];
  for (const { name, source, target } of mounts) {
    const mode = name === "cache-mount" ? "0700" : "01777";
    command.push(...(source === "tmpfs" ? ["--perms", mode, "--tmpfs", target] : ["--bind", source, target]));
    const variables = { "tmp-mount": ["TMPDIR", "TMP", "TEMP"], "cache-mount": ["XDG_CACHE_HOME"] }[name] ?? [];
    for (const variable of variables) command.push("--setenv", variable, MOUNTS[name]);
  }
  command.push("--");
  const probe = spawnSync(command[0], [...command.slice(1), "sh", "-c",
    'for folder in "$XDG_RUNTIME_DIR" "$@"; do test -d "$folder" && test -w "$folder" && test -x "$folder" || exit 1; done',
    "sh", ...mounts.map(({ target }) => target)], { encoding: "utf8" });
  if (probe.status !== 0) {
    const detail = probe.error?.message ?? (probe.stderr ?? "").trim();
    const wanted = mounts.map(({ source, folder }) => `${source} at ${folder}`).join(", ");
    fail("unsupported", `cannot mount ${wanted}${detail ? `: ${detail}` : ""}`,
      "check Bubblewrap, user namespaces and directory permissions; or run: " +
        mounts.map(({ name }) => `tp config unset ${name}`).join(" or "));
  }
  return command;
}

function sandboxFor(config: Config, home: string[]): Sandbox {
  const mounts = ownMounts(config, home[1]);
  const sandbox = resourceSandbox(config);
  return { name: sandbox.name, command: [...sandbox.command, ...mounts] };
}

function gib(size: number): string {
  if (size === 0) return "0";
  return size >= 1024 ** 3 ? `${(size / 1024 ** 3).toFixed(1)}G` : `${Math.round(size / 1024 ** 2)}M`;
}

type InForce = {
  group: string | null;
  memory_bytes: number | null;
  memory_used_bytes: number | null;
  swap_bytes: number | null;
  cpu_cores: number | null;
  tasks: number | null;
  process_memory_bytes: number | null;
};

/** Effective process limits regardless of launcher. */
function limitsInForce(pid: number): InForce {
  const path = /^0::(.*)$/m.exec(read(`/proc/${pid}/cgroup`) ?? "")?.[1];
  const value = (file: string) => (path === undefined ? undefined : read(join(CGROUPS, path, file))?.trim());
  const size = (text: string | undefined) => (text === undefined || text === "max" ? null : Number(text));
  const [quota, period] = (value("cpu.max") ?? "max").split(" ");
  return {
    group: path?.split("/").pop() || path || null,
    memory_bytes: size(value("memory.max")),
    memory_used_bytes: size(value("memory.current")),
    swap_bytes: size(value("memory.swap.max")),
    cpu_cores: quota === "max" ? null : Number(quota) / Number(period),
    tasks: size(value("pids.max")),
    process_memory_bytes: size(/^Max data size\s+(\d+)/m.exec(read(`/proc/${pid}/limits`) ?? "")?.[1]),
  };
}

function limitsText(limits: InForce): string {
  const parts: string[] = [];
  if (limits.memory_bytes !== null) parts.push(`memory ${gib(limits.memory_used_bytes ?? 0)} of ${gib(limits.memory_bytes)}`);
  if (limits.swap_bytes !== null) parts.push(`swap ${gib(limits.swap_bytes)}`);
  if (limits.cpu_cores !== null) parts.push(`${limits.cpu_cores} cores`);
  if (limits.tasks !== null) parts.push(`${limits.tasks} tasks`);
  const total = parts.length > 0 ? [`${parts.join(", ")} (${limits.group})`] : [];
  if (limits.process_memory_bytes !== null) total.unshift(`memory ${gib(limits.process_memory_bytes)} for each process`);
  return total.join("; ") || "none";
}

export type Reply = { pid: number | null; listen?: string | null; workerPid?: number; desktopManaged?: boolean; connectedDaemon?: string };

function paseo(prefix: string[], binary: string, args: string[]): Reply {
  const [command, ...rest] = [...prefix, binary, "daemon", ...args, "--json"];
  const env = process.platform === "win32" && args[0] === "start" ? windowsAgentEnv(process.env) : undefined;
  const run = spawnSync(command, rest, { env, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  const output = (run.stdout ?? "").trim();
  if (run.status !== 0) fail("daemon", `paseo daemon ${args[0]} failed${output ? `: ${output}` : ""}`, "see: paseo daemon status");
  try {
    return JSON.parse(output) as Reply;
  } catch {
    fail("daemon", `paseo daemon ${args[0]} did not answer with JSON`);
  }
}

export type Daemon = { running: boolean; pid: number | null; listen: string | null; limits: InForce | null };

function daemonFromReply({ pid, listen }: Reply): Daemon {
  if (pid === null) return { running: false, pid: null, listen: null, limits: null };
  return { running: true, pid, listen: listen ?? null, limits: process.platform === "linux" ? limitsInForce(pid) : null };
}

export function observeDaemon(binary: string, home: string[]) {
  const reply = paseo([], binary, ["status", ...home]);
  return { daemon: daemonFromReply(reply), worker: reply.workerPid ?? null, desktop: reply.desktopManaged === true, connection: reply.connectedDaemon };
}

export function daemonStatus(binary: string, home: string[]): Daemon {
  return observeDaemon(binary, home).daemon;
}

export function daemonText({ pid, listen, limits }: Daemon): string {
  if (pid === null) return "daemon: not running";
  const line = `daemon: PID ${pid}, ${listen === null ? "not ready" : `listening on ${listen}`}`;
  return limits === null ? line : `${line}\nlimits: ${limitsText(limits)}`;
}

/** Starts the daemon unless it runs. Returns whether it did and its status. */
export function start(binary: string, home: string[]): { changed: boolean; daemon: Daemon } {
  const current = paseo([], binary, ["status", ...home]);
  if (current.pid !== null) return { changed: false, daemon: daemonFromReply(current) };
  const reply = launch(binary, home, sandboxFor(savedConfig(), home));
  return { changed: true, daemon: daemonFromReply(reply) };
}

function launch(binary: string, home: string[], sandbox: Sandbox): Reply {
  if (sandbox.name === "ulimit") {
    warn("ulimit sets only the memory of each process, not a total, and ignores swap, cpu and tasks");
  }
  note("starting the daemon");
  const reply = paseo(sandbox.command, binary, ["start", ...home]);
  if (sandbox.command.includes("--user") && !existsSync(`/var/lib/systemd/linger/${userInfo().username}`)) {
    note("it stops when you log out; to keep it running: loginctl enable-linger");
  }
  return reply;
}

/** Stops the daemon if it runs. Returns whether it did and its status. */
export function stop(binary: string, home: string[], check: (target: Reply) => void): { changed: boolean; daemon: Daemon } {
  const stopped: Daemon = { running: false, pid: null, listen: null, limits: null };
  const target = paseo([], binary, ["status", ...home]);
  check(target);
  if (target.pid === null) return { changed: false, daemon: stopped };
  note("stopping the daemon");
  paseo([], binary, ["stop", ...home]);
  if (process.platform === "linux") removeEmptyGroups();
  return { changed: true, daemon: stopped };
}

export function restart(binary: string, home: string[], check: (target: Reply) => void): Daemon {
  const target = paseo([], binary, ["status", ...home]);
  check(target);
  const { pid } = target;
  for (let parent = process.pid; pid !== null && parent > 1; ) {
    if (parent === pid) {
      fail("conflict", "restarting the daemon would stop this command too", "run it outside the agent");
    }
    parent = Number(/^PPid:\s+(\d+)/m.exec(read(`/proc/${parent}/status`) ?? "")?.[1] ?? 0);
  }
  const sandbox = sandboxFor(savedConfig(), home);
  if (pid !== null) {
    note("saving daemon state and leaving terminals running");
    paseo([], binary, ["stop", "--keep-terminals", "--timeout", "120", ...home]);
  }
  const replacement = launch(binary, home, sandbox);
  if (replacement.pid === null || replacement.pid === pid || !replacement.listen) {
    fail("daemon", "replacement daemon readiness was not confirmed", "check: tp status");
  }
  return daemonFromReply(replacement);
}
