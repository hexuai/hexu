// Runtime telemetry, health probing, service inspection, and text formatting for `hexu status`.
// Kept self-contained and Porffor-compatible for both native compilation and `bun test hexu/`.
import { STANDARD_PASEO_NOTICE } from "../native/hexu-ui/standard-paseo.ts";
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { Daemon, InForce, Reply } from "./daemon.ts";
import { limitsText } from "./daemon.ts";
import { processExecutable } from "./diagnostics.ts";

/** Linux kernel USER_HZ used by /proc/<pid>/stat tick fields on supported targets. */
export const LINUX_CLK_TCK = 100;
/** Default HTTP health check timeout in milliseconds so `hexu status` never hangs. */
export const DEFAULT_HEALTH_TIMEOUT_MS = 250;

export type DaemonHealthState = "healthy" | "unresponsive" | "not_ready" | "stopped";

export interface ProcessMetrics {
  uptimeSeconds: number | null;
  startedAt: string | null;
  rssBytes: number | null;
  swapBytes: number | null;
  cpuSeconds: number | null;
  threads: number | null;
  openFds: number | null;
  executable?: string | null;
}

export interface HealthProbeResult {
  status: DaemonHealthState;
  latencyMs: number | null;
  error: string | null;
}

export interface ServiceStatus {
  manager: string;
  unit: string;
  enabled: string | null;
  active: string | null;
}

export interface DaemonStatusDetail extends Daemon {
  status: DaemonHealthState;
  version: string | null;
  executable: string | null;
  worker_pid: number | null;
  uptime_seconds: number | null;
  started_at: string | null;
  rss_bytes: number | null;
  swap_bytes: number | null;
  cpu_seconds: number | null;
  threads: number | null;
  open_fds: number | null;
  health_latency_ms: number | null;
  health_error: string | null;
  server_id: string | null;
  hostname: string | null;
  connected: string | null;
  relay_state: string | null;
  providers_available: number | null;
  providers_total: number | null;
}

export interface StatusReport {
  hexu_version: string;
  tag: string | null;
  version: string | null;
  path: string | null;
  link: string;
  link_target: string | null;
  hexu_ui: string | null;
  hexu_ui_tag?: string | null;
  home: string;
  configured_endpoint: string;
  service: ServiceStatus | null;
  daemon: DaemonStatusDetail | null;
}

export interface LinuxProcStat {
  comm: string;
  state: string;
  utimeTicks: number;
  stimeTicks: number;
  threads: number;
  startTimeTicks: number;
}

export interface LinuxProcStatus {
  rssBytes: number | null;
  swapBytes: number | null;
  threads: number | null;
}

function pad2(n: number): string {
  return n < 10 ? `0${n}` : String(n);
}

/** Formats an uptime duration in seconds into a compact human string (e.g. `3h 42m 10s`). */
export function formatUptime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "0s";
  const whole = Math.floor(seconds);
  const days = Math.floor(whole / 86_400);
  const hours = Math.floor((whole % 86_400) / 3_600);
  const minutes = Math.floor((whole % 3_600) / 60);
  const secs = whole % 60;
  if (days > 0) return `${days}d ${hours}h ${minutes}m`;
  if (hours > 0) return `${hours}h ${minutes}m ${secs}s`;
  if (minutes > 0) return `${minutes}m ${secs}s`;
  return `${secs}s`;
}

/** Formats an ISO timestamp or epoch milliseconds in local `YYYY-MM-DD HH:MM:SS` form. */
export function formatLocalTimestamp(isoOrMs: string | number): string | null {
  const ms = typeof isoOrMs === "number" ? isoOrMs : Date.parse(isoOrMs);
  if (!Number.isFinite(ms)) return null;
  const date = new Date(ms);
  return (
    `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())} ` +
    `${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}`
  );
}

/** Formats a byte count into a human-readable binary unit (`0 B`, `512 KB`, `14.4 MB`, `1.2 GB`). */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const kib = 1024;
  const mib = kib * 1024;
  const gib = mib * 1024;
  if (bytes >= gib) return `${(bytes / gib).toFixed(1)} GB`;
  if (bytes >= mib) {
    const val = bytes / mib;
    return val >= 100 ? `${Math.round(val)} MB` : `${val.toFixed(1)} MB`;
  }
  if (bytes >= kib) return `${Math.round(bytes / kib)} KB`;
  return `${Math.round(bytes)} B`;
}

/** Formats cumulative CPU time in seconds (e.g. `15.5s`, `4m 12s`, `1h 2m 3s`). */
export function formatCpuSeconds(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0.0s";
  if (seconds < 60) return `${seconds.toFixed(1)}s`;
  const whole = Math.floor(seconds);
  const hours = Math.floor(whole / 3_600);
  const minutes = Math.floor((whole % 3_600) / 60);
  const secs = whole % 60;
  if (hours > 0) return `${hours}h ${minutes}m ${secs}s`;
  return `${minutes}m ${secs}s`;
}

function roundTwoDecimals(value: number): number {
  return Math.round(value * 100) / 100;
}

/** Parses `/proc/<pid>/stat`, safely handling spaces and parentheses inside `(comm)`. */
export function parseLinuxProcStat(text: string): LinuxProcStat | null {
  const open = text.indexOf("(");
  const close = text.lastIndexOf(")");
  if (open < 0 || close <= open) return null;
  const comm = text.slice(open + 1, close);
  const rest = text.slice(close + 1).trim().split(/\s+/);
  // Field 3 is rest[0]; field 14 utime=rest[11], 15 stime=rest[12], 20 threads=rest[17], 22 starttime=rest[19].
  if (rest.length < 20) return null;
  const state = rest[0];
  const utimeTicks = Number(rest[11]);
  const stimeTicks = Number(rest[12]);
  const threads = Number(rest[17]);
  const startTimeTicks = Number(rest[19]);
  if (
    !Number.isFinite(utimeTicks) ||
    !Number.isFinite(stimeTicks) ||
    !Number.isFinite(threads) ||
    !Number.isFinite(startTimeTicks) ||
    utimeTicks < 0 ||
    stimeTicks < 0 ||
    threads < 0 ||
    startTimeTicks < 0
  ) {
    return null;
  }
  return { comm, state, utimeTicks, stimeTicks, threads, startTimeTicks };
}

/** Parses memory and thread fields from `/proc/<pid>/status`. */
export function parseLinuxProcStatus(text: string): LinuxProcStatus {
  const rssMatch = /^VmRSS:\s+(\d+)\s+kB$/m.exec(text);
  const swapMatch = /^VmSwap:\s+(\d+)\s+kB$/m.exec(text);
  const threadsMatch = /^Threads:\s+(\d+)$/m.exec(text);
  return {
    rssBytes: rssMatch ? Number(rssMatch[1]) * 1024 : null,
    swapBytes: swapMatch ? Number(swapMatch[1]) * 1024 : null,
    threads: threadsMatch ? Number(threadsMatch[1]) : null,
  };
}

/** Parses system uptime in seconds from `/proc/uptime`. */
export function parseLinuxUptime(text: string): number | null {
  const first = text.trim().split(/\s+/)[0];
  const value = Number(first);
  return Number.isFinite(value) && value >= 0 ? value : null;
}

/** Parses boot epoch seconds (`btime`) from `/proc/stat`. */
export function parseLinuxBootTime(text: string): number | null {
  const match = /^btime\s+(\d+)$/m.exec(text);
  if (!match) return null;
  const value = Number(match[1]);
  return Number.isFinite(value) && value > 0 ? value : null;
}

/** Computes process uptime and ISO start timestamp from Linux `/proc` values. */
export function computeLinuxTiming(
  startTimeTicks: number,
  systemUptimeSeconds: number | null,
  bootTimeSeconds: number | null,
  nowMs: number,
  clkTck = LINUX_CLK_TCK,
): { uptimeSeconds: number | null; startedAt: string | null } {
  if (!Number.isFinite(startTimeTicks) || startTimeTicks < 0 || clkTck <= 0) {
    return { uptimeSeconds: null, startedAt: null };
  }
  const startOffsetSec = startTimeTicks / clkTck;
  let uptimeSeconds: number | null = null;
  if (systemUptimeSeconds !== null) {
    uptimeSeconds = Math.max(0, Math.floor(systemUptimeSeconds - startOffsetSec));
  } else if (bootTimeSeconds !== null) {
    uptimeSeconds = Math.max(0, Math.floor(nowMs / 1000 - (bootTimeSeconds + startOffsetSec)));
  }
  let startedAt: string | null = null;
  if (bootTimeSeconds !== null) {
    startedAt = new Date(Math.round((bootTimeSeconds + startOffsetSec) * 1000)).toISOString();
  } else if (uptimeSeconds !== null) {
    startedAt = new Date(nowMs - uptimeSeconds * 1000).toISOString();
  }
  return { uptimeSeconds, startedAt };
}

/** Parses `ps` elapsed or CPU time (`mm:ss`, `hh:mm:ss`, `dd-hh:mm:ss`, with optional `.ff`). */
export function parsePsDurationSeconds(text: string): number | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  let days = 0;
  let rest = trimmed;
  const dash = trimmed.indexOf("-");
  if (dash >= 0) {
    days = Number(trimmed.slice(0, dash));
    if (!Number.isFinite(days) || days < 0) return null;
    rest = trimmed.slice(dash + 1);
  }
  const parts = rest.split(":");
  if (parts.length < 2 || parts.length > 3) return null;
  const hours = parts.length === 3 ? Number(parts[0]) : 0;
  const minutes = Number(parts[parts.length - 2]);
  const seconds = Number(parts[parts.length - 1]);
  if (
    !Number.isFinite(hours) ||
    !Number.isFinite(minutes) ||
    !Number.isFinite(seconds) ||
    hours < 0 ||
    minutes < 0 ||
    seconds < 0
  ) {
    return null;
  }
  return days * 86_400 + hours * 3_600 + minutes * 60 + seconds;
}

const MONTHS: Record<string, number> = {
  Jan: 0,
  Feb: 1,
  Mar: 2,
  Apr: 3,
  May: 4,
  Jun: 5,
  Jul: 6,
  Aug: 7,
  Sep: 8,
  Oct: 9,
  Nov: 10,
  Dec: 11,
};

/** Parses `ps -o lstart=` output (e.g. `Tue Dec 29 09:45:50 2026`) into ISO-8601 UTC. */
export function parsePsLstart(text: string): string | null {
  const match = /^[A-Za-z]{3}\s+([A-Za-z]{3})\s+(\d{1,2})\s+(\d{2}):(\d{2}):(\d{2})\s+(\d{4})$/.exec(text.trim());
  if (!match) return null;
  const month = MONTHS[match[1]];
  if (month === undefined) return null;
  const day = Number(match[2]);
  const hour = Number(match[3]);
  const minute = Number(match[4]);
  const second = Number(match[5]);
  const year = Number(match[6]);
  const date = new Date(year, month, day, hour, minute, second);
  if (!Number.isFinite(date.getTime())) return null;
  return date.toISOString();
}

/** Parses one line of macOS `ps -p <pid> -o etime=,rss=,time=,lstart=`. */
export function parseMacOsPsOutput(text: string): ProcessMetrics | null {
  const line = text.trim();
  if (!line) return null;
  const match = /^(\S+)\s+(\d+)\s+(\S+)\s+(.+)$/.exec(line);
  if (!match) return null;
  const elapsed = parsePsDurationSeconds(match[1]);
  const rssKib = Number(match[2]);
  const cpu = parsePsDurationSeconds(match[3]);
  const startedAt = parsePsLstart(match[4]);
  return {
    uptimeSeconds: elapsed === null ? null : Math.max(0, Math.floor(elapsed)),
    startedAt,
    rssBytes: Number.isFinite(rssKib) && rssKib >= 0 ? rssKib * 1024 : null,
    swapBytes: null,
    cpuSeconds: cpu === null ? null : roundTwoDecimals(cpu),
    threads: null,
    openFds: null,
  };
}

/** Parses pipe-delimited Windows PowerShell process telemetry line (`isoStart|rss|cpuSec|threads|path`). */
export function parseWindowsProcessOutput(text: string, nowMs = Date.now()): ProcessMetrics | null {
  const line = text.trim();
  if (!line) return null;
  const parts = line.split("|");
  if (parts.length < 4) return null;
  const startMs = Date.parse(parts[0].trim());
  const startedAt = Number.isFinite(startMs) ? new Date(startMs).toISOString() : null;
  const uptimeSeconds = Number.isFinite(startMs) ? Math.max(0, Math.floor((nowMs - startMs) / 1000)) : null;
  const rss = parts[1].trim() === "" ? NaN : Number(parts[1].trim());
  const cpu = parts[2].trim() === "" ? NaN : Number(parts[2].trim());
  const threads = parts[3].trim() === "" ? NaN : Number(parts[3].trim());
  const executable = parts.length >= 5 && parts[4].trim().length > 0 ? parts.slice(4).join("|").trim() : null;
  return {
    uptimeSeconds,
    startedAt,
    rssBytes: Number.isFinite(rss) && rss >= 0 ? Math.round(rss) : null,
    swapBytes: null,
    cpuSeconds: Number.isFinite(cpu) && cpu >= 0 ? roundTwoDecimals(cpu) : null,
    threads: Number.isFinite(threads) && threads >= 0 ? Math.round(threads) : null,
    openFds: null,
    executable,
  };
}

function readOptionalText(path: string): string | null {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return null;
  }
}

function countOpenFdsLinux(pid: number): number | null {
  try {
    return readdirSync(`/proc/${pid}/fd`).length;
  } catch {
    return null;
  }
}

/** Reads process metrics on Linux via `/proc/<pid>`. */
export function readLinuxProcessMetrics(pid: number, nowMs = Date.now()): ProcessMetrics | null {
  const statRaw = readOptionalText(`/proc/${pid}/stat`);
  const statusRaw = readOptionalText(`/proc/${pid}/status`);
  if (statRaw === null && statusRaw === null) return null;
  const stat = statRaw === null ? null : parseLinuxProcStat(statRaw);
  const status = statusRaw === null ? { rssBytes: null, swapBytes: null, threads: null } : parseLinuxProcStatus(statusRaw);
  const uptimeRaw = readOptionalText("/proc/uptime");
  const procStatRaw = readOptionalText("/proc/stat");
  const sysUptime = uptimeRaw === null ? null : parseLinuxUptime(uptimeRaw);
  const bootTime = procStatRaw === null ? null : parseLinuxBootTime(procStatRaw);
  const timing =
    stat === null
      ? { uptimeSeconds: null, startedAt: null }
      : computeLinuxTiming(stat.startTimeTicks, sysUptime, bootTime, nowMs, LINUX_CLK_TCK);
  const cpuSeconds =
    stat === null ? null : roundTwoDecimals((stat.utimeTicks + stat.stimeTicks) / LINUX_CLK_TCK);
  const threads = status.threads ?? (stat ? stat.threads : null);
  return {
    uptimeSeconds: timing.uptimeSeconds,
    startedAt: timing.startedAt,
    rssBytes: status.rssBytes,
    swapBytes: status.swapBytes,
    cpuSeconds,
    threads,
    openFds: countOpenFdsLinux(pid),
  };
}

/** Reads process metrics on macOS via `ps`. */
export function readMacOsProcessMetrics(pid: number): ProcessMetrics | null {
  const run = spawnSync("ps", ["-p", String(pid), "-o", "etime=,rss=,time=,lstart="], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, LC_ALL: "C" },
  });
  if (run.status !== 0 || !run.stdout) return null;
  return parseMacOsPsOutput(run.stdout);
}

/** Best-effort Windows process inspection via PowerShell. */
export function readWindowsProcessMetrics(pid: number, nowMs = Date.now()): ProcessMetrics | null {
  const script =
    `$p = Get-Process -Id ${Math.floor(pid)} -ErrorAction SilentlyContinue; ` +
    `if ($p) { $st = try { $p.StartTime.ToUniversalTime().ToString('o') } catch { '' }; ` +
    `$cpu = try { [math]::Round($p.TotalProcessorTime.TotalSeconds, 2) } catch { '' }; ` +
    `$exe = try { $p.Path } catch { '' }; ` +
    `"{0}|{1}|{2}|{3}|{4}" -f $st, $p.WorkingSet64, $cpu, $p.Threads.Count, $exe }`;
  const run = spawnSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", script], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
  if (run.status !== 0 || !run.stdout) return null;
  return parseWindowsProcessOutput(run.stdout, nowMs);
}

/** Reads live process telemetry for `pid` on the current platform. */
export function readProcessMetrics(pid: number, nowMs = Date.now()): ProcessMetrics | null {
  if (!Number.isSafeInteger(pid) || pid <= 0) return null;
  if (process.platform === "linux") return readLinuxProcessMetrics(pid, nowMs);
  if (process.platform === "darwin") return readMacOsProcessMetrics(pid);
  if (process.platform === "win32") return readWindowsProcessMetrics(pid, nowMs);
  return null;
}

function addNullable(a: number | null, b: number | null): number | null {
  if (a === null) return b;
  if (b === null) return a;
  return a + b;
}

/** Builds the local `/api/health` URL from a daemon listen address, or `null` if non-TCP. */
export function healthUrlForListen(listen: string | null): string | null {
  if (!listen) return null;
  const trimmed = listen.trim();
  if (!trimmed || trimmed.startsWith("/") || trimmed.startsWith("unix:")) return null;
  if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
    try {
      const url = new URL("/api/health", trimmed);
      return url.port === "0" || url.username || url.password ? null : url.toString();
    } catch {
      return null;
    }
  }
  const port = Number(trimmed.slice(trimmed.lastIndexOf(":") + 1));
  if (!(port > 0 && port <= 65535)) return null;
  const ipv6 = /^\[([^\]]+)\]:(\d+)$/.exec(trimmed);
  if (ipv6) {
    const host = ipv6[1] === "::" ? "::1" : ipv6[1];
    return `http://[${host}]:${ipv6[2]}/api/health`;
  }
  const hostPort = /^([^:\s@/?#\\]+):(\d+)$/.exec(trimmed);
  if (!hostPort) return null;
  const host = hostPort[1] === "0.0.0.0" ? "127.0.0.1" : hostPort[1];
  return `http://${host}:${hostPort[2]}/api/health`;
}

/**
 * Probes the local daemon's lightweight `/api/health` endpoint with a short timeout.
 * Strictly read-only; never throws or hangs.
 */
export async function probeDaemonHealth(
  listen: string | null,
  connectedDaemon?: string,
  timeoutMs = DEFAULT_HEALTH_TIMEOUT_MS,
  fetchFn: typeof fetch = fetch,
): Promise<HealthProbeResult> {
  if (listen === null) {
    return { status: "not_ready", latencyMs: null, error: null };
  }
  const url = healthUrlForListen(listen);
  if (url === null) {
    if (connectedDaemon === "reachable") return { status: "healthy", latencyMs: null, error: null };
    if (connectedDaemon === "unreachable") return { status: "unresponsive", latencyMs: null, error: "unreachable" };
    return { status: "not_ready", latencyMs: null, error: null };
  }
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  const start = Date.now();
  try {
    const response = await fetchFn(url, {
      method: "GET",
      headers: { accept: "application/json", "user-agent": "hexu" },
      signal: controller.signal,
    });
    const latencyMs = Math.max(0, Date.now() - start);
    if (!response.ok) {
      return { status: "unresponsive", latencyMs, error: `HTTP ${response.status}` };
    }
    const body = await response.text();
    try {
      const parsed = JSON.parse(body) as { status?: unknown; ok?: unknown };
      if (parsed?.status === "ok" || parsed?.ok === true) {
        return { status: "healthy", latencyMs, error: null };
      }
      return { status: "unresponsive", latencyMs, error: "unexpected health payload" };
    } catch {
      return { status: "unresponsive", latencyMs, error: "invalid health JSON" };
    }
  } catch (error) {
    if (url.startsWith("https://") && connectedDaemon === "reachable") {
      return { status: "healthy", latencyMs: null, error: null };
    }
    if (controller.signal.aborted || (error as { name?: string })?.name === "AbortError" || (error as { name?: string })?.name === "TimeoutError") {
      return { status: "unresponsive", latencyMs: null, error: "timeout" };
    }
    const code = (error as { cause?: { code?: string }; code?: string })?.cause?.code ?? (error as { code?: string })?.code;
    const message = code ?? ((error instanceof Error && error.message) ? error.message : "connection failed");
    return { status: "unresponsive", latencyMs: null, error: message };
  } finally {
    clearTimeout(timer);
  }
}

/** Reads the semantic version from `<releaseDir>/package.json` if present. */
export function readReleaseVersion(releaseDir: string | null): string | null {
  if (!releaseDir) return null;
  try {
    const parsed = JSON.parse(readFileSync(join(releaseDir, "package.json"), "utf8")) as { version?: unknown };
    return typeof parsed?.version === "string" && parsed.version.trim().length > 0 ? parsed.version.trim() : null;
  } catch {
    return null;
  }
}

export const HEXU_UNIT = "hexu.service";
/** The unit of upstream Paseo. It is reported only while there is no `hexu.service`. */
export const PASEO_UNIT = "paseo.service";
const LAUNCH_AGENT = "ai.hexu.service.plist";

/** Detects a configured user service (systemd unit on Linux or LaunchAgent on macOS), read-only. */
export function detectServiceStatus(opts?: {
  platform?: NodeJS.Platform;
  homeDir?: string;
  xdgConfigHome?: string;
  systemdRunning?: boolean;
  runCommand?: (cmd: string, args: string[]) => { status: number | null; stdout: string };
}): ServiceStatus | null {
  const platform = opts?.platform ?? process.platform;
  const home = opts?.homeDir ?? homedir();
  const configHome = opts?.xdgConfigHome || process.env.XDG_CONFIG_HOME || join(home, ".config");
  const runCmd =
    opts?.runCommand ??
    ((cmd: string, args: string[]) => {
      const res = spawnSync(cmd, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 1500 });
      return { status: res.status, stdout: res.stdout ?? "" };
    });

  if (platform === "linux") {
    const dirs = [join(configHome, "systemd", "user"), "/etc/systemd/user", "/usr/lib/systemd/user", "/lib/systemd/user"];
    const unit = [HEXU_UNIT, PASEO_UNIT].find((name) => dirs.some((dir) => existsSync(join(dir, name))));
    if (!unit) return null;
    const hasSystemd = opts?.systemdRunning ?? existsSync("/run/systemd/system");
    if (!hasSystemd) {
      return { manager: "systemd", unit, enabled: null, active: null };
    }
    const firstWord = (text: string): string | null => {
      const line = text.trim().split("\n")[0]?.trim() ?? "";
      return /^[a-z0-9-]+$/i.test(line) ? line : null;
    };
    const enabledRes = runCmd("systemctl", ["--user", "is-enabled", unit]);
    const activeRes = runCmd("systemctl", ["--user", "is-active", unit]);
    const enabled = firstWord(enabledRes.stdout);
    const active = firstWord(activeRes.stdout);
    return { manager: "systemd", unit, enabled, active };
  }

  if (platform === "darwin") {
    const dir = join(home, "Library", "LaunchAgents");
    if (!existsSync(dir)) return null;
    try {
      const names = readdirSync(dir);
      const match = names.find((name) => name === LAUNCH_AGENT)
        ?? names.find((name) => name.toLowerCase().includes("paseo") && name.endsWith(".plist"));
      if (!match) return null;
      return { manager: "launchd", unit: match, enabled: "configured", active: null };
    } catch {
      return null;
    }
  }

  return null;
}

export interface BuildDaemonStatusOptions {
  nowMs?: number;
  releaseVersion?: string | null;
  inspectProcess?: (pid: number, nowMs: number) => ProcessMetrics | null;
  resolveExecutable?: (pid: number) => string | null;
  probeHealth?: (listen: string | null, connectedDaemon?: string) => Promise<HealthProbeResult>;
}

/** Enriches a base `Daemon` status with process metrics, health probe, and runtime metadata. */
export async function buildDaemonStatusDetail(
  daemon: Daemon,
  reply: Reply | null,
  opts?: BuildDaemonStatusOptions,
): Promise<DaemonStatusDetail> {
  if (!daemon.running || daemon.pid === null) {
    return {
      ...daemon,
      status: "stopped",
      version: null,
      executable: null,
      worker_pid: null,
      uptime_seconds: null,
      started_at: null,
      rss_bytes: null,
      swap_bytes: null,
      cpu_seconds: null,
      threads: null,
      open_fds: null,
      health_latency_ms: null,
      health_error: null,
      server_id: null,
      hostname: null,
      connected: null,
      relay_state: null,
      providers_available: null,
      providers_total: null,
    };
  }

  const nowMs = opts?.nowMs ?? Date.now();
  const inspect = opts?.inspectProcess ?? readProcessMetrics;
  const resolveExe = opts?.resolveExecutable ?? processExecutable;
  const probe = opts?.probeHealth ?? ((listen, connected) => probeDaemonHealth(listen, connected));

  const workerPid =
    typeof reply?.workerPid === "number" && Number.isSafeInteger(reply.workerPid) && reply.workerPid > 0
      ? reply.workerPid
      : null;

  const mainMetrics = inspect(daemon.pid, nowMs);
  const workerMetrics = workerPid !== null && workerPid !== daemon.pid ? inspect(workerPid, nowMs) : null;

  let startedAt = mainMetrics?.startedAt ?? null;
  let uptimeSeconds = mainMetrics?.uptimeSeconds ?? null;
  if ((startedAt === null || uptimeSeconds === null) && typeof reply?.startedAt === "string") {
    const parsedMs = Date.parse(reply.startedAt);
    if (Number.isFinite(parsedMs)) {
      startedAt ??= new Date(parsedMs).toISOString();
      uptimeSeconds ??= Math.max(0, Math.floor((nowMs - parsedMs) / 1000));
    }
  }

  const rssBytes = addNullable(mainMetrics?.rssBytes ?? null, workerMetrics?.rssBytes ?? null);
  const swapBytes = addNullable(mainMetrics?.swapBytes ?? null, workerMetrics?.swapBytes ?? null);
  const cpuRaw = addNullable(mainMetrics?.cpuSeconds ?? null, workerMetrics?.cpuSeconds ?? null);
  const cpuSeconds = cpuRaw === null ? null : roundTwoDecimals(cpuRaw);
  const threads = addNullable(mainMetrics?.threads ?? null, workerMetrics?.threads ?? null);
  const openFds = addNullable(mainMetrics?.openFds ?? null, workerMetrics?.openFds ?? null);
  const executable = resolveExe(daemon.pid) ?? mainMetrics?.executable ?? (workerPid ? resolveExe(workerPid) : null) ?? null;

  const health = await probe(daemon.listen, reply?.connectedDaemon);

  const providers = Array.isArray(reply?.providers) ? reply.providers : null;
  const providersTotal = providers ? providers.length : null;
  const providersAvailable = providers ? providers.filter((p) => p?.available === true).length : null;
  const relayState = reply?.relay?.enabled && typeof reply.relay.state === "string" ? reply.relay.state : null;
  const version =
    typeof reply?.daemonVersion === "string" && reply.daemonVersion.trim().length > 0
      ? reply.daemonVersion.trim()
      : (opts?.releaseVersion ?? null);

  return {
    ...daemon,
    status: health.status,
    version,
    executable,
    worker_pid: workerPid,
    uptime_seconds: uptimeSeconds,
    started_at: startedAt,
    rss_bytes: rssBytes,
    swap_bytes: swapBytes,
    cpu_seconds: cpuSeconds,
    threads,
    open_fds: openFds,
    health_latency_ms: health.latencyMs,
    health_error: health.error,
    server_id: typeof reply?.serverId === "string" ? reply.serverId : null,
    hostname: typeof reply?.hostname === "string" ? reply.hostname : null,
    connected: typeof reply?.connectedDaemon === "string" ? reply.connectedDaemon : null,
    relay_state: relayState,
    providers_available: providersAvailable,
    providers_total: providersTotal,
  };
}

function formatLimitsSummary(limits: InForce): string {
  return limitsText(limits);
}

/** The running daemon can differ from the installed release. */
function isStandardPaseo(executable: string | null): boolean {
  if (!executable) return false;
  const path = executable.replace(/\\/g, "/").toLowerCase();
  return !path.includes("/hexu/") && /(^|\/)(node|nodejs|paseo)(\.exe)?$/.test(path);
}

export function standardPaseoWarning(executable: string | null): string[] {
  return isStandardPaseo(executable) ? [`Warning: ${STANDARD_PASEO_NOTICE}`] : [];
}

export function installationMismatch(prefix: string, executable: string | null, desktopManaged: boolean): string {
  const running = executable ? `The daemon runs ${executable}.` : "The running executable is unknown.";
  const installed = `This hexu uses prefix ${prefix} and loads releases from ${join(prefix, "opt", "hexu")}.`;
  const owner = desktopManaged ? "the desktop app that manages it" : "its current launcher or service";
  return `The daemon belongs to another installation. ${running} ${installed} To restart when work can pause, stop the daemon with ${owner}, then run hexu start for the same home. A reload only replaces the worker.`;
}

/** Formats human-readable `hexu status` output for interactive terminals. */
export function formatStatusText(
  report: StatusReport,
  opts: { prefix: string; uiDisplay?: string | null; unmanagedExecutable?: string | null; homeLink?: string | null },
): string {
  const lines: string[] = [
    `hexu: ${report.hexu_version}`,
    report.path === null
      ? `hexud: not installed in ${opts.prefix}`
      : `hexud: ${report.tag ?? "unknown"}${report.version && !(report.tag ?? "").includes(report.version) ? ` (${report.version})` : ""} in ${report.path}`,
    `link: ${report.link} -> ${report.link_target ?? "missing"}`,
  ];
  const shownUi = opts.uiDisplay ?? report.hexu_ui;
  if (shownUi !== null) {
    lines.push(`hexu-ui: ${report.hexu_ui_tag ? report.hexu_ui_tag + " in " : ""}${shownUi}`);
  }
  lines.push(`home: ${report.home}${opts.homeLink ? ` (linked as ${opts.homeLink})` : ""}`);

  const d = report.daemon;
  if (d !== null) {
    if (!d.running || d.pid === null) {
      lines.push(`daemon: stopped (configured endpoint ${report.configured_endpoint})`);
    } else {
      let stateLabel: string;
      if (d.status === "healthy") {
        stateLabel = d.health_latency_ms !== null ? `running (healthy, ${d.health_latency_ms}ms)` : "running (healthy)";
      } else if (d.status === "unresponsive") {
        stateLabel = d.health_error ? `running (unresponsive: ${d.health_error})` : "running (unresponsive)";
      } else {
        stateLabel = "running (not ready)";
      }
      const pidPart =
        d.worker_pid !== null && d.worker_pid !== d.pid ? `PID ${d.pid} (worker ${d.worker_pid})` : `PID ${d.pid}`;
      const listenPart = d.listen === null ? "not ready" : `listening on ${d.listen}`;
      lines.push(`daemon: ${stateLabel}, ${pidPart}, ${listenPart}`);

      if (d.version !== null || d.server_id !== null || d.hostname !== null) {
        const meta = [d.server_id, d.hostname].filter((x): x is string => x !== null && x.length > 0);
        const ver = d.version ?? "unknown";
        lines.push(meta.length > 0 ? `version: ${ver} (${meta.join(", ")})` : `version: ${ver}`);
      }

      if (d.uptime_seconds !== null) {
        const since = d.started_at ? formatLocalTimestamp(d.started_at) : null;
        lines.push(
          since !== null
            ? `uptime: ${formatUptime(d.uptime_seconds)} (since ${since})`
            : `uptime: ${formatUptime(d.uptime_seconds)}`,
        );
      } else if (d.started_at !== null) {
        const since = formatLocalTimestamp(d.started_at) ?? d.started_at;
        lines.push(`started: ${since}`);
      }

      const resParts: string[] = [];
      if (d.rss_bytes !== null) resParts.push(`RSS ${formatBytes(d.rss_bytes)}`);
      if (d.swap_bytes !== null && d.swap_bytes > 0) resParts.push(`swap ${formatBytes(d.swap_bytes)}`);
      if (d.cpu_seconds !== null) resParts.push(`CPU ${formatCpuSeconds(d.cpu_seconds)}`);
      if (d.threads !== null) resParts.push(`${d.threads} ${d.threads === 1 ? "thread" : "threads"}`);
      if (d.open_fds !== null) resParts.push(`${d.open_fds} FDs`);
      if (resParts.length > 0) lines.push(`resources: ${resParts.join(", ")}`);

      if (d.executable !== null) lines.push(`executable: ${d.executable}`);

      const runtimeParts: string[] = [];
      if (d.providers_total !== null && d.providers_available !== null) {
        runtimeParts.push(`${d.providers_available}/${d.providers_total} providers available`);
      }
      if (d.relay_state !== null) runtimeParts.push(`relay ${d.relay_state}`);
      if (runtimeParts.length > 0) lines.push(`runtime: ${runtimeParts.join(", ")}`);

      if (d.limits !== null) lines.push(`limits: ${formatLimitsSummary(d.limits)}`);
      lines.push(...standardPaseoWarning(d.executable));
    }
  } else {
    lines.push(`endpoint: ${report.configured_endpoint}`);
    lines.push(...standardPaseoWarning(opts.unmanagedExecutable ?? null));
  }

  if (report.service !== null) {
    const details = [report.service.manager, report.service.enabled, report.service.active].filter(
      (x): x is string => x !== null && x.length > 0,
    );
    lines.push(`service: ${report.service.unit} (${details.join(", ")})`);
  }

  return lines.join("\n");
}
