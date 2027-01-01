// Starts Paseo with resource limits for the daemon and its descendants.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, realpathSync, rmdirSync, writeFileSync } from "node:fs";
import { userInfo } from "node:os";
import { join } from "node:path";
import { note, warn } from "./cli.ts";
import { fail } from "./errors.ts";
import { daemonConfig, processExecutable } from "./diagnostics.ts";
import { bytes, cores, MOUNTS, read, savedConfig, SETTINGS } from "./settings.ts";
import type { Config } from "./settings.ts";
import { windowsAgentEnv } from "./windows-agents.ts";

const CGROUPS = "/sys/fs/cgroup";

const DELEGATED_TRAMPOLINE = [
  'cg="/sys/fs/cgroup$(sed -n \'s/^0:://p\' /proc/self/cgroup)"',
  'mkdir -p "$cg/daemon" "$cg/workspaces"',
  'printf "0\\n" > "$cg/daemon/cgroup.procs"',
  'for c in memory cpu io pids; do',
  '  grep -qw "$c" "$cg/cgroup.controllers" 2>/dev/null && printf "+%s\\n" "$c" > "$cg/cgroup.subtree_control" 2>/dev/null || true',
  '  grep -qw "$c" "$cg/workspaces/cgroup.controllers" 2>/dev/null && printf "+%s\\n" "$c" > "$cg/workspaces/cgroup.subtree_control" 2>/dev/null || true',
  'done',
  'printf "200\\n" > "$cg/daemon/cpu.weight" 2>/dev/null || true',
  'export PASEO_DAEMON_CGROUP_ROOT="$cg"',
  'export PASEO_WORKSPACE_CGROUP_ROOT="$cg/workspaces"',
  'exec "$@"',
].join("\n");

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
type Sandbox = { name: string; delegated: boolean; command: string[] };

/**
 * Transient systemd scope inheriting shell env without exposing it in readable unit properties;
 * undefined if systemd cannot enforce user memory limits.
 * Attempts Delegate=yes with a daemon/ + workspaces/ hierarchy (satisfying cgroup v2's
 * no-internal-processes rule) so per-workspace child cgroups live under the global ceiling.
 */
function systemdScope(limits: Limits, requireDelegated = false): Sandbox | undefined {
  if (!existsSync("/run/systemd/system")) return undefined;
  const version = Number(/^systemd (\d+)/.exec(spawnSync("systemd-run", ["--version"], { encoding: "utf8" }).stdout ?? "")?.[1]);
  const baseProperties = [
    limits.memory !== undefined && `MemoryMax=${limits.memory}`,
    limits.swap !== undefined && `MemorySwapMax=${limits.swap}`,
    limits.cpu !== undefined && `CPUQuota=${Math.round(limits.cpu * 100)}%`,
    limits.tasks !== undefined && `TasksMax=${limits.tasks}`,
    // One agent that runs out of memory must not stop the daemon and the others.
    version >= 253 && "OOMPolicy=continue",
    // Detached agent processes and terminal workers must survive if systemd stops the scope.
    "KillMode=process",
  ].filter((property) => property !== false) as string[];
  const user = process.getuid?.() === 0 ? [] : ["--user"];
  const buildCommand = (properties: string[]) => {
    const command = ["systemd-run", ...user, "--scope", "--quiet", "--collect", "--description=Paseo daemon started by hexu"];
    for (const property of properties) command.push("-p", property);
    command.push("--");
    return command;
  };

  // Prefer a delegated scope with separate daemon/ and workspaces/ leaf subtrees.
  const delegatedBase = buildCommand([...baseProperties, "Delegate=yes"]);
  const delegatedCommand = [...delegatedBase, "/bin/sh", "-c", DELEGATED_TRAMPOLINE, "hexu-cgroup-init"];
  const delegatedProbe = spawnSync(
    delegatedCommand[0],
    [
      ...delegatedCommand.slice(1),
      "/bin/sh",
      "-c",
      'mem=$(cat "$PASEO_DAEMON_CGROUP_ROOT/memory.max") && cpu=$(cat "$PASEO_DAEMON_CGROUP_ROOT/cpu.max" 2>/dev/null || echo max) && test -d "$PASEO_WORKSPACE_CGROUP_ROOT" && test -w "$PASEO_WORKSPACE_CGROUP_ROOT" && { rmdir "$PASEO_WORKSPACE_CGROUP_ROOT" 2>/dev/null || true; } && printf "%s\\n%s\\n" "$mem" "$cpu"',
    ],
    { encoding: "utf8" },
  );
  const [delegatedMemory, delegatedCpu = "max"] = (delegatedProbe.stdout ?? "").trim().split("\n");
  if (delegatedProbe.status === 0 && /^(\d+|max)$/.test(delegatedMemory)) {
    if (limits.cpu !== undefined && delegatedCpu.startsWith("max")) warnWithoutCpu();
    return { name: "systemd", delegated: true, command: delegatedCommand };
  }
  if (requireDelegated) return undefined;

  // Fallback: non-delegated scope when Delegate=yes is unavailable and not explicitly required.
  const command = buildCommand(baseProperties);
  // Older systems accept the limits and ignore them.
  const probe = `cd "${CGROUPS}$(sed -n 's/^0:://p' /proc/self/cgroup)" && cat memory.max && { cat cpu.max 2>/dev/null || echo max; }`;
  const result = spawnSync(command[0], [...command.slice(1), "sh", "-c", probe], { encoding: "utf8" });
  const [memory, cpu] = (result.stdout ?? "").trim().split("\n");
  if (result.status !== 0 || !/^(\d+|max)$/.test(memory)) return undefined;
  if (limits.cpu !== undefined && cpu.startsWith("max")) warnWithoutCpu();
  return { name: "systemd", delegated: false, command };
}

const GROUP = "hexu-";

/** A cgroup v2 folder of its own, where this user may make one: as root without systemd. */
function cgroup(limits: Limits): Sandbox | undefined {
  if (!existsSync(join(CGROUPS, "cgroup.controllers"))) return undefined;
  removeEmptyGroups();
  const group = join(CGROUPS, `${GROUP}${process.pid}`);
  const daemonDir = join(group, "daemon");
  const workspacesDir = join(group, "workspaces");
  const set = (dir: string, file: string, value: string) => writeFileSync(join(dir, file), value);
  try {
    try {
      writeFileSync(join(CGROUPS, "cgroup.subtree_control"), "+memory +cpu +pids");
    } catch {
      // Refused in a container, where they may be on already. Setting a limit fails if not.
    }
    try {
      writeFileSync(join(CGROUPS, "cgroup.subtree_control"), "+io");
    } catch {
      // Storage control is optional and must not prevent other limits.
    }
    mkdirSync(group);
    set(group, "memory.max", String(limits.memory ?? "max"));
    if (limits.swap !== undefined) set(group, "memory.swap.max", String(limits.swap));
    if (limits.tasks !== undefined) set(group, "pids.max", String(limits.tasks));
    try {
      if (limits.cpu !== undefined) set(group, "cpu.max", `${Math.round(limits.cpu * 100_000)} 100000`);
    } catch {
      warnWithoutCpu();
    }
    mkdirSync(daemonDir);
    mkdirSync(workspacesDir);
    const available = (read(join(group, "cgroup.controllers")) ?? "").trim().split(/\s+/).filter(Boolean);
    for (const controller of ["memory", "cpu", "io", "pids"]) {
      if (!available.includes(controller)) continue;
      try {
        set(group, "cgroup.subtree_control", `+${controller}`);
        set(workspacesDir, "cgroup.subtree_control", `+${controller}`);
      } catch {
        // Ignore controller unavailable in container.
      }
    }
    try {
      set(daemonDir, "cpu.weight", "200");
    } catch {
      // Best-effort daemon weight.
    }
  } catch {
    removeEmptyGroups();
    return undefined;
  }
  const script =
    'printf "0\\n" > "$1/daemon/cgroup.procs" && export PASEO_DAEMON_CGROUP_ROOT="$1" PASEO_WORKSPACE_CGROUP_ROOT="$1/workspaces" && shift && exec "$@"';
  return { name: "cgroup", delegated: true, command: ["/bin/sh", "-c", script, "hexu-cgroup-init", group] };
}

function tryRmdir(path: string): void {
  try {
    rmdirSync(path);
  } catch {
    // Still populated or already gone.
  }
}

function removeEmptyGroups(): void {
  for (const name of existsSync(CGROUPS) ? readdirSync(CGROUPS) : []) {
    if (!name.startsWith(GROUP)) continue;
    const group = join(CGROUPS, name);
    const workspacesDir = join(group, "workspaces");
    if (existsSync(workspacesDir)) {
      for (const child of readdirSync(workspacesDir)) {
        if (child.startsWith("ws_")) tryRmdir(join(workspacesDir, child));
      }
      tryRmdir(workspacesDir);
    }
    tryRmdir(join(group, "daemon"));
    tryRmdir(group);
  }
}

function ulimit(limits: Limits): Sandbox {
  const kib = limits.memory === undefined ? "unlimited" : String(Math.floor(limits.memory / 1024));
  return { name: "ulimit", delegated: false, command: ["sh", "-c", 'ulimit -d "$0" && exec "$@"', kib] };
}

function resourceSandbox(config: Config, workspaceSandboxMode?: string): Sandbox {
  const wanted = config.sandbox ?? SETTINGS.sandbox.default;
  const requireDelegated = workspaceSandboxMode === "cgroup";
  const unlimited: Sandbox = { name: "none", delegated: false, command: [] };

  if (workspaceSandboxMode === "cgroup" && process.platform !== "linux") {
    fail("unsupported", "workspace-sandbox=cgroup needs Linux", "run: hexu config set workspace-sandbox auto");
  }
  if (workspaceSandboxMode === "systemd" && process.platform !== "linux") {
    fail("unsupported", "workspace-sandbox=systemd needs Linux", "run: hexu config set workspace-sandbox auto");
  }
  if (workspaceSandboxMode === "job" && process.platform !== "win32") {
    fail("unsupported", "workspace-sandbox=job needs Windows", "run: hexu config set workspace-sandbox auto");
  }
  if (workspaceSandboxMode === "process-group" && process.platform === "win32") {
    fail("unsupported", "workspace-sandbox=process-group needs Linux or macOS", "run: hexu config set workspace-sandbox auto");
  }

  if (wanted === "none") {
    if (requireDelegated && !process.env.PASEO_WORKSPACE_CGROUP_ROOT) {
      fail("unsupported", "sandbox=none does not delegate a workspace cgroup", "set sandbox to auto, systemd, or cgroup");
    }
    return unlimited;
  }
  if (process.platform !== "linux") {
    if (wanted !== "auto") fail("unsupported", `sandbox ${wanted} needs Linux`, "run: hexu config unset sandbox");
    warn("limits need Linux, so the daemon starts without them");
    return unlimited;
  }
  const limits = limitsOf(config);
  if (wanted === "auto") {
    const found = systemdScope(limits, requireDelegated) ?? cgroup(limits);
    if (found) return found;
    if (requireDelegated) {
      fail(
        "unsupported",
        "workspace-sandbox=cgroup requires cgroup v2 delegation, which is unavailable here",
        "use hexu config set workspace-sandbox auto for automatic fallback",
      );
    }
    return ulimit(limits);
  }
  const found =
    wanted === "systemd"
      ? systemdScope(limits, requireDelegated)
      : wanted === "cgroup"
        ? cgroup(limits)
        : ulimit(limits);
  if (!found) fail("unsupported", `sandbox ${wanted} does not work here`, "run: hexu config unset sandbox");
  if (requireDelegated && !found.delegated) {
    fail(
      "unsupported",
      `workspace-sandbox=cgroup requires cgroup v2 delegation, which sandbox=${wanted} cannot provide`,
      "run: hexu config set sandbox auto (or systemd/cgroup)",
    );
  }
  return found;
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
    if (isHidden(home) || (existsSync(home) && isHidden(realpathSync(home)))) fail("unsupported", `${name} needs a Paseo home outside ${folder}`);
    if (!runtimePath || !isShort || isHidden(runtime) || isHidden(runtimePath)) {
      fail("unsupported", `${name} needs a short XDG_RUNTIME_DIR outside ${folder} for Paseo IPC`);
    }
  }

  const command = ["bwrap", "--dev-bind", "/", "/"];
  for (const { name, source, target } of mounts) {
    const mode = name === "tmp-mount" || name === "var-tmp-mount" ? "01777" : "0700";
    command.push(...(source === "tmpfs" ? ["--perms", mode, "--tmpfs", target] : ["--bind", source, target]));
    const variables = {
      "tmp-mount": ["TMPDIR", "TMP", "TEMP"],
      "cache-mount": ["XDG_CACHE_HOME"],
      "npm-mount": ["npm_config_cache"],
    }[name] ?? [];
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
        mounts.map(({ name }) => `hexu config unset ${name}`).join(" or "));
  }
  return command;
}

function sandboxFor(config: Config, home: string[]): Sandbox {
  const { configError, workspaceSandbox } = daemonConfig(home[1]);
  if (configError) fail("parse", configError);
  const mounts = ownMounts(config, home[1]);
  const sandbox = resourceSandbox(config, workspaceSandbox?.mode);
  return { name: sandbox.name, delegated: sandbox.delegated, command: [...sandbox.command, ...mounts] };
}

function gib(size: number): string {
  if (size === 0) return "0";
  return size >= 1024 ** 3 ? `${(size / 1024 ** 3).toFixed(1)}G` : `${Math.round(size / 1024 ** 2)}M`;
}

export type InForce = {
  group: string | null;
  memory_bytes: number | null;
  memory_used_bytes: number | null;
  swap_bytes: number | null;
  cpu_cores: number | null;
  tasks: number | null;
  process_memory_bytes: number | null;
  workspaces_active: number | null;
  workspaces_memory_bytes: number | null;
};

/** Effective process limits regardless of launcher. */
function limitsInForce(pid: number): InForce {
  const rawPath = /^0::(.*)$/m.exec(read(`/proc/${pid}/cgroup`) ?? "")?.[1];
  let path = rawPath;
  let workspacesDir: string | undefined;
  if (rawPath !== undefined && rawPath.endsWith("/daemon")) {
    const parentRel = rawPath.slice(0, -"/daemon".length);
    const candidateWorkspaces = join(CGROUPS, parentRel, "workspaces");
    if (existsSync(candidateWorkspaces)) {
      path = parentRel;
      workspacesDir = candidateWorkspaces;
    }
  }
  const value = (file: string) => (path === undefined ? undefined : read(join(CGROUPS, path, file))?.trim());
  const size = (text: string | undefined) => (text === undefined || text === "max" ? null : Number(text));
  const [quota, period] = (value("cpu.max") ?? "max").split(" ");
  let workspaces_active: number | null = null;
  let workspaces_memory_bytes: number | null = null;
  if (workspacesDir !== undefined) {
    try {
      const children = readdirSync(workspacesDir).filter((name) => name.startsWith("ws_"));
      workspaces_active = children.length;
      if (children.length > 0) {
        let totalMem = 0;
        for (const child of children) {
          const cur = size(read(join(workspacesDir, child, "memory.current"))?.trim());
          if (cur !== null) totalMem += cur;
        }
        workspaces_memory_bytes = totalMem;
      }
    } catch {
      // Ignore unreadable workspaces subtree.
    }
  }
  return {
    group: path?.split("/").pop() || path || null,
    memory_bytes: size(value("memory.max")),
    memory_used_bytes: size(value("memory.current")),
    swap_bytes: size(value("memory.swap.max")),
    cpu_cores: quota === "max" ? null : Number(quota) / Number(period),
    tasks: size(value("pids.max")),
    process_memory_bytes: size(/^Max data size\s+(\d+)/m.exec(read(`/proc/${pid}/limits`) ?? "")?.[1]),
    workspaces_active,
    workspaces_memory_bytes,
  };
}

export function limitsText(limits: InForce): string {
  const parts: string[] = [];
  if (limits.memory_bytes !== null) parts.push(`memory ${gib(limits.memory_used_bytes ?? 0)} of ${gib(limits.memory_bytes)}`);
  else if (limits.memory_used_bytes !== null) parts.push(`memory ${gib(limits.memory_used_bytes)} (unlimited)`);
  if (limits.swap_bytes !== null) parts.push(`swap ${gib(limits.swap_bytes)}`);
  if (limits.cpu_cores !== null) parts.push(`${limits.cpu_cores} cores`);
  if (limits.tasks !== null) parts.push(`${limits.tasks} tasks`);
  if (limits.workspaces_active !== null && limits.workspaces_active > 0) {
    const label = limits.workspaces_active === 1 ? "workspace" : "workspaces";
    const mem = limits.workspaces_memory_bytes !== null ? ` (${gib(limits.workspaces_memory_bytes)})` : "";
    parts.push(`${limits.workspaces_active} ${label}${mem}`);
  }
  const total = parts.length > 0 ? [`${parts.join(", ")} (${limits.group})`] : [];
  if (limits.process_memory_bytes !== null) total.unshift(`memory ${gib(limits.process_memory_bytes)} for each process`);
  return total.join("; ") || "none";
}

export type Reply = {
  pid: number | null;
  listen?: string | null;
  startedAt?: string | null;
  workerPid?: number;
  previousWorkerPid?: number;
  daemonVersion?: string;
  serverId?: string;
  hostname?: string | null;
  configuredListen?: string;
  localDaemon?: string;
  desktopManaged?: boolean;
  connectedDaemon?: string;
  providers?: Array<{ provider?: string; available?: boolean; error?: string | null }>;
  relay?: { enabled?: boolean; state?: string; connectedClientCount?: number } | null;
};

function runPaseo(prefix: string[], binary: string, args: string[]) {
  const [command, ...rest] = [...prefix, binary, "daemon", ...args, "--json"];
  const env = process.platform === "win32" && args[0] === "start" ? windowsAgentEnv(process.env) : undefined;
  return spawnSync(command, rest, { env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
}

function paseo(prefix: string[], binary: string, args: string[]): Reply {
  const [command, ...rest] = [...prefix, binary, "daemon", ...args, "--json"];
  const env = process.platform === "win32" && args[0] === "start" ? windowsAgentEnv(process.env) : undefined;
  const run = spawnSync(command, rest, { env, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  const output = (run.stdout ?? "").trim();
  if (run.status !== 0) fail("daemon", `hexud daemon ${args[0]} failed${output ? `: ${output}` : ""}`, "see: hexud daemon status");
  try {
    return JSON.parse(output) as Reply;
  } catch {
    fail("daemon", `hexud daemon ${args[0]} did not answer with JSON`);
  }
}

/** Whether a `daemon stop --keep-agents` failure indicates an older daemon or CLI. */
export function isKeepAgentsUnsupported(detail: string): boolean {
  return (
    detail.includes("AGENTS_KEEP_UNSUPPORTED") ||
    detail.includes("unknown option '--keep-agents'") ||
    detail.includes("unknown option --keep-agents")
  );
}

export type Daemon = { running: boolean; pid: number | null; listen: string | null; limits: InForce | null };

function daemonFromReply({ pid, listen }: Reply): Daemon {
  if (pid === null) return { running: false, pid: null, listen: null, limits: null };
  return { running: true, pid, listen: listen ?? null, limits: process.platform === "linux" ? limitsInForce(pid) : null };
}

export function observeDaemon(binary: string, home: string[]) {
  const reply = paseo([], binary, ["status", ...home]);
  return { daemon: daemonFromReply(reply), reply, worker: reply.workerPid ?? null, desktop: reply.desktopManaged === true, connection: reply.connectedDaemon };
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

/**
 * Hot-reloads the daemon worker inside the running supervisor into the active release while
 * leaving active agent processes, terminals, and the supervisor running.
 */
export function reload(
  binary: string,
  home: string[],
  check: (target: Reply) => void,
): { daemon: Daemon; previous_worker_pid: number | null; worker_pid: number | null } {
  const target = paseo([], binary, ["status", ...home]);
  check(target);
  if (target.pid === null) {
    fail("not_found", "daemon is not running", "start it with: hexu start");
  }
  note("hot-reloading daemon worker without interrupting active agents or terminals");
  const reply = paseo([], binary, ["restart", "--timeout", "120", ...home]);
  const observed = observeDaemon(binary, home);
  if (!observed.daemon.running || !observed.daemon.listen) {
    fail("daemon", "reloaded daemon worker readiness was not confirmed", "check: hexu status");
  }
  return {
    daemon: observed.daemon,
    previous_worker_pid: reply.previousWorkerPid ?? target.workerPid ?? null,
    worker_pid: reply.workerPid ?? observed.worker,
  };
}

export interface RestartOptions {
  previousBinary?: string;
}

export function restart(
  binary: string,
  home: string[],
  check: (target: Reply) => void,
  options: RestartOptions = {},
): Daemon {
  const target = paseo([], binary, ["status", ...home]);
  check(target);
  const { pid } = target;
  for (let parent = process.pid; pid !== null && parent > 1; ) {
    if (parent === pid) {
      fail("conflict", "restarting the daemon would stop this command too", "run it outside the agent");
    }
    parent = Number(/^PPid:\s+(\d+)/m.exec(read(`/proc/${parent}/status`) ?? "")?.[1] ?? 0);
  }
  const detectedExe = pid !== null ? processExecutable(pid) : null;
  const previousBinary =
    options.previousBinary && existsSync(options.previousBinary)
      ? options.previousBinary
      : detectedExe && existsSync(detectedExe)
        ? detectedExe
        : undefined;
  const sandbox = sandboxFor(savedConfig(), home);
  let stoppedOld = false;
  try {
    if (pid !== null) {
      if (process.platform !== "win32") {
        note("saving daemon state and leaving active agents and terminals running");
        const keepBoth = runPaseo([], binary, ["stop", "--keep-terminals", "--keep-agents", "--timeout", "120", ...home]);
        if (keepBoth.status !== 0) {
          const detail = `${keepBoth.stderr ?? ""}\n${keepBoth.stdout ?? ""}`.trim();
          if (isKeepAgentsUnsupported(detail)) {
            warn("running daemon predates agent survival across supervisor restart; keeping terminals only");
            paseo([], binary, ["stop", "--keep-terminals", "--timeout", "120", ...home]);
          } else {
            if (keepBoth.stderr) process.stderr.write(keepBoth.stderr);
            fail("daemon", `hexud daemon stop failed${detail ? `: ${detail}` : ""}`, "see: hexud daemon status");
          }
        }
      } else {
        note("saving daemon state and leaving terminals running");
        paseo([], binary, ["stop", "--keep-terminals", "--timeout", "120", ...home]);
      }
      stoppedOld = true;
    }

    const startAndVerify = (bin: string): Daemon => {
      const replacement = launch(bin, home, sandbox);
      if (replacement.pid === null || replacement.pid === pid || !replacement.listen) {
        fail("daemon", "replacement daemon readiness was not confirmed", "check: hexu status");
      }
      return daemonFromReply(replacement);
    };

    try {
      return startAndVerify(binary);
    } catch (launchError) {
      if (stoppedOld && previousBinary !== undefined && previousBinary !== binary) {
        warn("replacement daemon failed to start; restoring the previous daemon binary");
        const launchDetail = launchError instanceof Error ? launchError.message : String(launchError);
        let recovered: Reply;
        try {
          recovered = launch(previousBinary, home, sandbox);
          if (recovered.pid === null || !recovered.listen) {
            fail("daemon", "previous daemon readiness was not confirmed");
          }
        } catch (recoveryError) {
          const recoveryDetail = recoveryError instanceof Error ? recoveryError.message : String(recoveryError);
          fail(
            "daemon",
            `replacement daemon failed (${launchDetail}) and restoring previous daemon also failed (${recoveryDetail})`,
            "start manually with: hexu start",
          );
        }
        fail(
          "daemon",
          `replacement daemon failed (${launchDetail}); restored previous daemon PID ${recovered.pid}`,
          "check: hexu status and hexu logs",
        );
      }
      throw launchError;
    }
  } finally {
    if (process.platform === "linux") removeEmptyGroups();
  }
}
