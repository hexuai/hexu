import { homedir } from "node:os";
import path from "node:path";
import { execCommand } from "@getpaseo/plugin/server";
import type { TailRemoteMode, TailRemoteStatus } from "../shared/contracts";
import { defaultIsExecutable } from "./driver-binary";

export const TAILREMOTE_RELEASES_URL = "https://github.com/LewisOrton/tailremote/releases";
export const TAILREMOTE_SYSTEMD_UNIT = "tailremote-host.service";

const DEFAULT_CACHE_TTL_MS = 5_000;
const DEFAULT_STATUS_TIMEOUT_MS = 2_500;
const DEFAULT_LIFECYCLE_TIMEOUT_MS = 5_000;

export interface TailRemoteExecResult {
  stdout: string;
  stderr: string;
  exitCode: number;
  timedOut?: boolean;
}

export type TailRemoteExecRunner = (
  command: string,
  args: string[],
  options?: { timeout?: number; env?: NodeJS.ProcessEnv },
) => Promise<TailRemoteExecResult>;

export interface TailRemoteDependencies {
  platform?: NodeJS.Platform;
  arch?: string;
  env?: NodeJS.ProcessEnv;
  homeDir?: string;
  isExecutable?: (filePath: string) => boolean;
  exec?: TailRemoteExecRunner;
  now?: () => number;
  cacheTtlMs?: number;
  statusTimeoutMs?: number;
  lifecycleTimeoutMs?: number;
  log?: (message: string) => void;
}

export interface TailRemoteSupport {
  supported: boolean;
  unsupportedReason: string | null;
}

export interface ParsedTailRemoteStatus {
  running: boolean;
  mode: TailRemoteMode | null;
  url: string | null;
  error: string | null;
  invalidUrl?: boolean;
}

export interface TailRemoteActionResult {
  ok: boolean;
  message: string | null;
  status: TailRemoteStatus;
}

export async function defaultTailRemoteExec(
  command: string,
  args: string[],
  options?: { timeout?: number; env?: NodeJS.ProcessEnv },
): Promise<TailRemoteExecResult> {
  try {
    const { stdout, stderr } = await execCommand(command, args, {
      timeout: options?.timeout ?? DEFAULT_STATUS_TIMEOUT_MS,
      maxBuffer: 1024 * 1024,
      env: options?.env,
      shell: false,
    });
    return { stdout, stderr, exitCode: 0, timedOut: false };
  } catch (error) {
    const err = error as NodeJS.ErrnoException & {
      stdout?: string | Buffer;
      stderr?: string | Buffer;
      code?: number | string;
      killed?: boolean;
      signal?: string | null;
    };
    const stdout = typeof err.stdout === "string" ? err.stdout : err.stdout?.toString("utf8") ?? "";
    const stderr =
      typeof err.stderr === "string"
        ? err.stderr
        : err.stderr?.toString("utf8") ?? err.message ?? "";
    const timedOut =
      err.code === "ETIMEDOUT" ||
      (err.killed === true && (err.signal === "SIGTERM" || err.signal === "SIGKILL"));
    const exitCode = typeof err.code === "number" ? err.code : 1;
    return { stdout, stderr, exitCode, timedOut };
  }
}

export function redactSensitiveText(text: string): string {
  return text
    .replace(/([?&]token=)[^&\s"'<>#]+/gi, "$1[REDACTED]")
    .replace(/(?<![?&])\b((?:access\s+|auth\s+)?token\s*[:=]\s*)([^\s"'<>]+)/gi, "$1[REDACTED]")
    .replace(/(\bBearer\s+)([^\s"'<>]+)/gi, "$1[REDACTED]");
}

export function validateTailRemoteUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || /[\u0000-\u001f\u007f\s]/.test(trimmed)) return null;
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
  if (!parsed.hostname) return null;
  return trimmed;
}

export function checkTailRemoteSupport(
  platform: NodeJS.Platform = process.platform,
  arch: string = process.arch,
  env: NodeJS.ProcessEnv = process.env,
): TailRemoteSupport {
  if (platform === "darwin") {
    if (arch === "arm64") {
      return { supported: true, unsupportedReason: null };
    }
    return {
      supported: false,
      unsupportedReason:
        "TailRemote on macOS requires Apple Silicon (arm64); using Paseo VNC stream instead.",
    };
  }

  if (platform === "win32") {
    if (arch === "x64") {
      return { supported: true, unsupportedReason: null };
    }
    return {
      supported: false,
      unsupportedReason:
        "TailRemote on Windows requires x64; using Paseo VNC stream instead.",
    };
  }

  if (platform === "linux") {
    if (arch !== "x64" && arch !== "arm64") {
      return {
        supported: false,
        unsupportedReason:
          "TailRemote on Linux requires x64 or arm64; using Paseo VNC stream instead.",
      };
    }
    const waylandDisplay = env.WAYLAND_DISPLAY?.trim() ?? "";
    const sessionType = env.XDG_SESSION_TYPE?.trim().toLowerCase() ?? "";
    if (waylandDisplay.length > 0 || sessionType === "wayland") {
      return { supported: true, unsupportedReason: null };
    }
    return {
      supported: false,
      unsupportedReason:
        "TailRemote on Linux requires a Wayland session; using Paseo VNC stream instead.",
    };
  }

  return {
    supported: false,
    unsupportedReason: `TailRemote is not supported on ${platform} (${arch}); using Paseo VNC stream instead.`,
  };
}

function safeIsExecutable(
  isExecutable: (filePath: string) => boolean,
  candidate: string,
): boolean {
  try {
    return isExecutable(candidate);
  } catch {
    return false;
  }
}

export function discoverTailRemoteBinary(
  deps: Pick<TailRemoteDependencies, "platform" | "env" | "homeDir" | "isExecutable"> = {},
): string | null {
  const platform = deps.platform ?? process.platform;
  const env = deps.env ?? process.env;
  const home = deps.homeDir ?? homedir();
  const isExec = deps.isExecutable ?? ((p: string) => defaultIsExecutable(p, platform));
  const pathSep = platform === "win32" ? ";" : ":";
  const joinPath = platform === "win32" ? path.win32.join : path.posix.join;

  const candidates: string[] = [];

  if (env.TAILREMOTE_PATH?.trim()) {
    candidates.push(env.TAILREMOTE_PATH.trim());
  }

  const envPath = env.PATH ?? env.Path ?? "";
  const exeNames =
    platform === "win32" ? ["tailremote.exe", "TailRemote.exe"] : ["tailremote"];
  for (const segment of envPath.split(pathSep)) {
    const dir = segment.trim();
    if (!dir) continue;
    for (const exe of exeNames) {
      candidates.push(joinPath(dir, exe));
    }
  }

  if (platform === "darwin") {
    candidates.push(
      "/Applications/TailRemote.app/Contents/MacOS/tailremote",
      "/Applications/TailRemote.app/Contents/MacOS/TailRemote",
      joinPath(home, "Applications", "TailRemote.app", "Contents", "MacOS", "tailremote"),
      joinPath(home, "Applications", "TailRemote.app", "Contents", "MacOS", "TailRemote"),
      "/opt/homebrew/bin/tailremote",
      "/usr/local/bin/tailremote",
      joinPath(home, ".local", "bin", "tailremote"),
    );
  } else if (platform === "win32") {
    const localAppData = env.LOCALAPPDATA?.trim() || joinPath(home, "AppData", "Local");
    const programFiles = env.ProgramFiles?.trim() || "C:\\Program Files";
    candidates.push(
      joinPath(localAppData, "TailRemote", "TailRemote.exe"),
      joinPath(localAppData, "TailRemote", "tailremote.exe"),
      joinPath(localAppData, "Programs", "TailRemote", "TailRemote.exe"),
      joinPath(localAppData, "Programs", "TailRemote", "tailremote.exe"),
      joinPath(programFiles, "TailRemote", "TailRemote.exe"),
      joinPath(programFiles, "TailRemote", "tailremote.exe"),
    );
  } else {
    candidates.push(
      joinPath(home, ".local", "bin", "tailremote"),
      "/usr/local/bin/tailremote",
      "/usr/bin/tailremote",
    );
  }

  const seen = new Set<string>();
  for (const candidate of candidates) {
    if (!candidate || seen.has(candidate)) continue;
    seen.add(candidate);
    if (safeIsExecutable(isExec, candidate)) {
      return candidate;
    }
  }
  return null;
}

function findSystemctl(
  env: NodeJS.ProcessEnv,
  isExecutable: (filePath: string) => boolean,
): string | null {
  const candidates: string[] = [];
  const envPath = env.PATH ?? "";
  for (const segment of envPath.split(":")) {
    const dir = segment.trim();
    if (dir) candidates.push(path.posix.join(dir, "systemctl"));
  }
  candidates.push("/usr/bin/systemctl", "/bin/systemctl");

  const seen = new Set<string>();
  for (const candidate of candidates) {
    if (seen.has(candidate)) continue;
    seen.add(candidate);
    if (safeIsExecutable(isExecutable, candidate)) return candidate;
  }
  return null;
}

function firstMeaningfulLine(text: string): string | null {
  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed) return trimmed.slice(0, 240);
  }
  return null;
}

function extractUrlToken(value: string): string | null {
  const trimmed = value.trim();
  if (!trimmed || /^(none|n\/a|-|null|unavailable|not available)$/i.test(trimmed)) {
    return null;
  }
  const firstToken = trimmed.split(/\s+/)[0] ?? "";
  const unwrapped = firstToken
    .replace(/^[<("'`]+/, "")
    .replace(/[>)"'`,;]+$/, "");
  return unwrapped || null;
}

function isDirectHostname(hostname: string): boolean {
  const lower = hostname.toLowerCase();
  return (
    lower === "localhost" ||
    lower.endsWith(".local") ||
    lower.includes(":") ||
    /^\d{1,3}(\.\d{1,3}){3}$/.test(lower)
  );
}

function inferModeFromUrl(rawUrl: string): TailRemoteMode | null {
  try {
    const parsed = new URL(rawUrl);
    if (parsed.hostname.toLowerCase().endsWith(".ts.net")) {
      return "tailscale";
    }
    if (
      parsed.protocol === "http:" ||
      parsed.searchParams.has("token") ||
      isDirectHostname(parsed.hostname)
    ) {
      return "direct";
    }
    return null;
  } catch {
    return null;
  }
}

function parseRunningValue(value: string): boolean | null {
  const lower = value.trim().toLowerCase();
  if (!lower) return null;
  if (
    /\b(not running|stopped|inactive|dead|offline|down|exited|disabled|not started|failed)\b/.test(
      lower,
    ) ||
    lower === "false" ||
    lower === "no" ||
    lower === "0"
  ) {
    return false;
  }
  if (
    /\b(running|ready|active|online|listening|started|healthy|up)\b/.test(lower) ||
    lower === "true" ||
    lower === "yes" ||
    lower === "1"
  ) {
    return true;
  }
  return null;
}

function parseModeValue(key: string, value: string): TailRemoteMode | null {
  const lower = value.trim().toLowerCase();
  if (!lower) return null;
  if (key === "direct") {
    if (/\b(enabled|true|yes|on|active)\b/.test(lower)) return "direct";
    return null;
  }
  if (key === "tailscale") {
    if (/\b(enabled|true|yes|on|active|connected)\b/.test(lower)) return "tailscale";
    return null;
  }
  if (lower.includes("tailscale") || lower.includes("ts.net")) return "tailscale";
  if (/\b(direct|lan|local|vpn)\b/.test(lower)) return "direct";
  return null;
}

const URL_KEYS = new Set([
  "url",
  "viewer url",
  "web url",
  "access url",
  "connect url",
  "tailscale url",
  "direct url",
  "lan url",
  "address",
  "endpoint",
]);

const STATUS_KEYS = new Set([
  "running",
  "status",
  "state",
  "service",
  "host status",
  "service status",
]);

const EXPLICIT_MODE_KEYS = new Set([
  "mode",
  "transport",
  "network",
  "connection",
  "access mode",
]);

const FLAG_MODE_KEYS = new Set(["direct", "tailscale"]);

const KNOWN_METADATA_KEYS = new Set([
  "version",
  "host",
  "displays",
  "display",
  "sessions",
  "peers",
  "permissions",
  "encoder",
  "capture",
  "codecs",
  "port",
  "pid",
]);

export function parseTailRemoteStatusOutput(
  result: TailRemoteExecResult,
): ParsedTailRemoteStatus {
  if (result.timedOut) {
    return {
      running: false,
      mode: null,
      url: null,
      error: "Timed out probing tailremote status.",
    };
  }

  let runningState: boolean | null = null;
  let explicitMode: TailRemoteMode | null = null;
  let flagMode: TailRemoteMode | null = null;
  let primaryUrl: string | null = null;
  let tailscaleUrl: string | null = null;
  let directUrl: string | null = null;
  let secondaryUrl: string | null = null;
  let invalidUrl = false;
  let recognizedKeyCount = 0;

  for (const line of result.stdout.split(/\r?\n/)) {
    const match = /^\s*([A-Za-z][A-Za-z0-9 _-]{0,40}?)\s*:\s*(.+?)\s*$/.exec(line);
    if (!match) continue;
    const key = match[1].trim().toLowerCase().replace(/[\s_-]+/g, " ");
    const value = match[2].trim();

    if (STATUS_KEYS.has(key)) {
      recognizedKeyCount += 1;
      const parsed = parseRunningValue(value);
      if (parsed !== null) {
        runningState = parsed;
      }
      continue;
    }

    if (EXPLICIT_MODE_KEYS.has(key)) {
      recognizedKeyCount += 1;
      const parsed = parseModeValue(key, value);
      if (parsed !== null) {
        explicitMode = parsed;
      }
      continue;
    }

    if (FLAG_MODE_KEYS.has(key)) {
      recognizedKeyCount += 1;
      const parsed = parseModeValue(key, value);
      if (parsed !== null && (key !== "direct" || flagMode === null)) {
        flagMode = parsed;
      }
      continue;
    }

    if (URL_KEYS.has(key)) {
      recognizedKeyCount += 1;
      const token = extractUrlToken(value);
      if (token) {
        const validated = validateTailRemoteUrl(token);
        if (validated) {
          if (key === "url" || key === "viewer url" || key === "web url" || key === "access url") {
            primaryUrl ??= validated;
          } else if (key === "tailscale url") {
            tailscaleUrl ??= validated;
          } else if (key === "direct url" || key === "lan url") {
            directUrl ??= validated;
          } else {
            secondaryUrl ??= validated;
          }
        } else {
          invalidUrl = true;
        }
      }
      continue;
    }

    if (KNOWN_METADATA_KEYS.has(key)) {
      recognizedKeyCount += 1;
    }
  }

  const combinedText = `${result.stdout}\n${result.stderr}`;
  const stoppedHint =
    /\b(not running|is stopped|stopped|inactive|dead|no running|not started|service is not active)\b/i.test(
      combinedText,
    );

  if (result.exitCode !== 0) {
    if (runningState === false || stoppedHint) {
      return { running: false, mode: null, url: null, error: null };
    }
    const detail =
      firstMeaningfulLine(result.stderr) ??
      firstMeaningfulLine(result.stdout) ??
      `tailremote status exited with code ${result.exitCode}.`;
    return {
      running: false,
      mode: null,
      url: null,
      error: redactSensitiveText(detail),
    };
  }

  const candidateUrl =
    primaryUrl ??
    (explicitMode === "direct"
      ? directUrl ?? tailscaleUrl
      : tailscaleUrl ?? directUrl) ??
    secondaryUrl;

  if (runningState === null && candidateUrl === null && recognizedKeyCount === 0) {
    if (invalidUrl) {
      return {
        running: false,
        mode: null,
        url: null,
        error: "TailRemote status returned an unsupported viewer URL.",
        invalidUrl: true,
      };
    }
    return {
      running: false,
      mode: null,
      url: null,
      error: result.stdout.trim()
        ? "Could not parse tailremote status output."
        : "tailremote status returned empty output.",
    };
  }

  const running = runningState !== null ? runningState : candidateUrl !== null;
  if (!running) {
    return { running: false, mode: null, url: null, error: null };
  }

  const mode = explicitMode ?? (candidateUrl ? inferModeFromUrl(candidateUrl) : null) ?? flagMode;
  const error =
    candidateUrl === null && invalidUrl
      ? "TailRemote status returned an unsupported viewer URL."
      : null;

  return {
    running: true,
    mode,
    url: candidateUrl,
    error,
    invalidUrl,
  };
}

export class TailRemoteManager {
  private readonly platform: NodeJS.Platform;
  private readonly arch: string;
  private readonly env: NodeJS.ProcessEnv;
  private readonly homeDir: string;
  private readonly isExecutable: (filePath: string) => boolean;
  private readonly exec: TailRemoteExecRunner;
  private readonly now: () => number;
  private readonly cacheTtlMs: number;
  private readonly statusTimeoutMs: number;
  private readonly lifecycleTimeoutMs: number;
  private readonly log: (message: string) => void;

  private cached: { checkedAt: number; status: TailRemoteStatus } | null = null;
  private inflight: Promise<TailRemoteStatus> | null = null;
  private lifecycleQueue: Promise<unknown> = Promise.resolve();

  constructor(deps: TailRemoteDependencies = {}) {
    this.platform = deps.platform ?? process.platform;
    this.arch = deps.arch ?? process.arch;
    this.env = deps.env ?? process.env;
    this.homeDir = deps.homeDir ?? homedir();
    this.isExecutable =
      deps.isExecutable ?? ((p: string) => defaultIsExecutable(p, this.platform));
    this.exec = deps.exec ?? defaultTailRemoteExec;
    this.now = deps.now ?? Date.now;
    this.cacheTtlMs = deps.cacheTtlMs ?? DEFAULT_CACHE_TTL_MS;
    this.statusTimeoutMs = deps.statusTimeoutMs ?? DEFAULT_STATUS_TIMEOUT_MS;
    this.lifecycleTimeoutMs = deps.lifecycleTimeoutMs ?? DEFAULT_LIFECYCLE_TIMEOUT_MS;
    this.log = deps.log ?? ((msg: string) => console.warn(msg));
  }

  invalidateCache(): void {
    this.cached = null;
  }

  private logRedacted(message: string): void {
    this.log(redactSensitiveText(message));
  }

  private orderedLifecycle<T>(run: () => Promise<T>): Promise<T> {
    const next = this.lifecycleQueue.then(run, run);
    this.lifecycleQueue = next.then(
      () => undefined,
      () => undefined,
    );
    return next;
  }

  async inspect(forceRefresh = false): Promise<TailRemoteStatus> {
    if (
      !forceRefresh &&
      this.cached &&
      this.now() - this.cached.checkedAt < this.cacheTtlMs
    ) {
      return this.cached.status;
    }
    if (!forceRefresh && this.inflight) {
      return this.inflight;
    }
    const run = this.probe();
    this.inflight = run;
    try {
      return await run;
    } finally {
      if (this.inflight === run) {
        this.inflight = null;
      }
    }
  }

  private async probe(): Promise<TailRemoteStatus> {
    const checkedAt = this.now();
    try {
      const support = checkTailRemoteSupport(this.platform, this.arch, this.env);
      const binaryPath = discoverTailRemoteBinary({
        platform: this.platform,
        env: this.env,
        homeDir: this.homeDir,
        isExecutable: this.isExecutable,
      });

      if (!support.supported) {
        const status: TailRemoteStatus = {
          supported: false,
          unsupportedReason: support.unsupportedReason,
          installed: binaryPath !== null,
          running: false,
          mode: null,
          url: null,
          binaryPath,
          error: null,
        };
        this.cached = { checkedAt, status };
        return status;
      }

      if (!binaryPath) {
        const status: TailRemoteStatus = {
          supported: true,
          unsupportedReason: null,
          installed: false,
          running: false,
          mode: null,
          url: null,
          binaryPath: null,
          error: null,
        };
        this.cached = { checkedAt, status };
        return status;
      }

      const execResult = await this.exec(binaryPath, ["status"], {
        timeout: this.statusTimeoutMs,
        env: this.env,
      });
      const parsed = parseTailRemoteStatusOutput(execResult);

      if (parsed.error) {
        this.logRedacted(
          `TailRemote status probe warning: ${parsed.error}` +
            (execResult.stderr.trim() ? ` (${firstMeaningfulLine(execResult.stderr) ?? ""})` : ""),
        );
      } else if (parsed.invalidUrl) {
        this.logRedacted("TailRemote status output included a rejected viewer URL.");
      }

      const status: TailRemoteStatus = {
        supported: true,
        unsupportedReason: null,
        installed: true,
        running: parsed.running,
        mode: parsed.mode,
        url: parsed.url,
        binaryPath,
        error: parsed.error,
      };
      this.cached = { checkedAt, status };
      return status;
    } catch (error) {
      const detail = redactSensitiveText(
        error instanceof Error ? error.message : String(error),
      );
      this.logRedacted(`TailRemote probe failed: ${detail}`);
      const status: TailRemoteStatus = {
        supported: false,
        unsupportedReason: null,
        installed: false,
        running: false,
        mode: null,
        url: null,
        binaryPath: null,
        error: detail,
      };
      this.cached = { checkedAt, status };
      return status;
    }
  }

  private async runLifecycleCommand(
    action: "start" | "stop",
    binaryPath: string,
  ): Promise<TailRemoteExecResult> {
    if (this.platform === "linux") {
      const systemctl = findSystemctl(this.env, this.isExecutable);
      if (systemctl) {
        const systemdResult = await this.exec(
          systemctl,
          ["--user", action, TAILREMOTE_SYSTEMD_UNIT],
          { timeout: this.lifecycleTimeoutMs, env: this.env },
        );
        if (systemdResult.exitCode === 0 && !systemdResult.timedOut) {
          return systemdResult;
        }
        const fallbackResult = await this.exec(binaryPath, [action], {
          timeout: this.lifecycleTimeoutMs,
          env: this.env,
        });
        if (fallbackResult.exitCode === 0 && !fallbackResult.timedOut) {
          return fallbackResult;
        }
        return fallbackResult.stderr || fallbackResult.stdout ? fallbackResult : systemdResult;
      }
    }

    return this.exec(binaryPath, [action], {
      timeout: this.lifecycleTimeoutMs,
      env: this.env,
    });
  }

  async start(): Promise<TailRemoteActionResult> {
    return this.orderedLifecycle(async () => {
      const support = checkTailRemoteSupport(this.platform, this.arch, this.env);
      const binaryPath = discoverTailRemoteBinary({
        platform: this.platform,
        env: this.env,
        homeDir: this.homeDir,
        isExecutable: this.isExecutable,
      });

      if (!support.supported) {
        this.invalidateCache();
        const status = await this.inspect(true);
        return {
          ok: false,
          message: support.unsupportedReason,
          status,
        };
      }

      if (!binaryPath) {
        this.invalidateCache();
        const status = await this.inspect(true);
        return {
          ok: false,
          message: `TailRemote is not installed. Install it from ${TAILREMOTE_RELEASES_URL} to enable WebRTC desktop streaming.`,
          status,
        };
      }

      const cmdResult = await this.runLifecycleCommand("start", binaryPath);
      this.invalidateCache();
      const status = await this.inspect(true);

      if (status.running || (cmdResult.exitCode === 0 && !cmdResult.timedOut)) {
        return {
          ok: true,
          message: status.running
            ? "TailRemote started."
            : "TailRemote start command completed.",
          status,
        };
      }

      const rawDetail = cmdResult.timedOut
        ? "Timed out starting TailRemote."
        : firstMeaningfulLine(cmdResult.stderr) ??
          firstMeaningfulLine(cmdResult.stdout) ??
          `Failed to start TailRemote (exit code ${cmdResult.exitCode}).`;
      const message = redactSensitiveText(rawDetail);
      this.logRedacted(`TailRemote start failed: ${message}`);
      return { ok: false, message, status };
    });
  }

  async stop(): Promise<TailRemoteActionResult> {
    return this.orderedLifecycle(async () => {
      const support = checkTailRemoteSupport(this.platform, this.arch, this.env);
      const binaryPath = discoverTailRemoteBinary({
        platform: this.platform,
        env: this.env,
        homeDir: this.homeDir,
        isExecutable: this.isExecutable,
      });

      if (!support.supported) {
        this.invalidateCache();
        const status = await this.inspect(true);
        return {
          ok: false,
          message: support.unsupportedReason,
          status,
        };
      }

      if (!binaryPath) {
        this.invalidateCache();
        const status = await this.inspect(true);
        return {
          ok: false,
          message: "TailRemote is not installed.",
          status,
        };
      }

      const cmdResult = await this.runLifecycleCommand("stop", binaryPath);
      this.invalidateCache();
      const status = await this.inspect(true);

      const confirmedStopped = !status.running && status.error === null;
      if (confirmedStopped || (cmdResult.exitCode === 0 && !cmdResult.timedOut)) {
        return {
          ok: true,
          message: "TailRemote stopped.",
          status,
        };
      }

      const rawDetail = cmdResult.timedOut
        ? "Timed out stopping TailRemote."
        : firstMeaningfulLine(cmdResult.stderr) ??
          firstMeaningfulLine(cmdResult.stdout) ??
          `Failed to stop TailRemote (exit code ${cmdResult.exitCode}).`;
      const message = redactSensitiveText(rawDetail);
      this.logRedacted(`TailRemote stop failed: ${message}`);
      return { ok: false, message, status };
    });
  }
}
