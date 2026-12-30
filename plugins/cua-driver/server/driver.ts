import { createHash, randomUUID } from "node:crypto";
import type { ChildProcess } from "node:child_process";
import { accessSync, constants as fsConstants, existsSync, statSync } from "node:fs";
import { mkdir, readFile, unlink } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import { execCommand, spawnProcess, terminateProcess } from "@getpaseo/plugin/server";
import type { McpStdioServerConfig } from "@getpaseo/protocol/agent-types";
import { z } from "zod";
import type {
  CuaConfig,
  DoctorProbe,
  LocalDriverStatus,
  PermissionGrant,
  PermissionStatus,
  PreviewResult,
} from "../shared/contracts";

export interface CommandOutput {
  stdout: string;
  stderr: string;
  exitCode: number;
}

export type ExecRunner = (
  command: string,
  args: string[],
  options?: { timeout?: number; env?: NodeJS.ProcessEnv },
) => Promise<CommandOutput>;

export interface DriverDependencies {
  platform?: NodeJS.Platform;
  env?: NodeJS.ProcessEnv;
  homeDir?: string;
  tempDir?: string;
  isExecutable?: (filePath: string) => boolean;
  exec?: ExecRunner;
  spawn?: typeof spawnProcess;
  terminate?: typeof terminateProcess;
  now?: () => number;
}

export interface DiscoveredBinary {
  path: string;
  source:
    | "custom"
    | "env"
    | "path"
    | "local-bin"
    | "cua-home"
    | "app-bundle"
    | "windows-localappdata"
    | "npm";
}

export interface CuaManifest {
  binaryPath: string | null;
  binaryVersion: string | null;
  features: Record<string, boolean>;
  mcpInvocation: {
    command: string;
    args: string[];
  } | null;
  subcommandFlags: Record<string, Set<string>>;
}

const manifestSchema = z.object({
  binary_path: z.string().optional(),
  binary_version: z.string().optional(),
  features: z.record(z.string(), z.boolean()).optional(),
  mcp_invocation: z
    .object({
      command: z.string(),
      args: z.array(z.string()).default([]),
    })
    .optional(),
  subcommands: z
    .array(
      z.object({
        name: z.string(),
        args: z
          .array(
            z.object({
              name: z.string(),
            }),
          )
          .optional(),
      }),
    )
    .optional(),
});

const doctorSchema = z.object({
  ok: z.boolean(),
  build: z
    .object({
      version: z.string().optional(),
    })
    .optional(),
  probes: z
    .array(
      z.object({
        label: z.string(),
        status: z.enum(["ok", "warn", "error"]),
        message: z.string(),
        detail: z.string().optional(),
      }),
    )
    .default([]),
});

export function defaultIsExecutable(filePath: string, platform = process.platform): boolean {
  try {
    const info = statSync(filePath);
    if (!info.isFile()) return false;
    if (platform === "win32") return true;
    accessSync(filePath, fsConstants.X_OK);
    return true;
  } catch {
    return false;
  }
}

export async function defaultExecRunner(
  command: string,
  args: string[],
  options?: { timeout?: number; env?: NodeJS.ProcessEnv },
): Promise<CommandOutput> {
  try {
    const { stdout, stderr } = await execCommand(command, args, {
      timeout: options?.timeout ?? 15_000,
      maxBuffer: 8 * 1024 * 1024,
      env: options?.env,
      shell: false,
    });
    return { stdout, stderr, exitCode: 0 };
  } catch (error) {
    const err = error as NodeJS.ErrnoException & {
      stdout?: string | Buffer;
      stderr?: string | Buffer;
      code?: number | string;
    };
    const stdout = typeof err.stdout === "string" ? err.stdout : err.stdout?.toString("utf8") ?? "";
    const stderr =
      typeof err.stderr === "string"
        ? err.stderr
        : err.stderr?.toString("utf8") ?? err.message ?? "";
    const exitCode = typeof err.code === "number" ? err.code : 1;
    return { stdout, stderr, exitCode };
  }
}

/**
 * `cua-driver` can print a telemetry notice line before its JSON payload.
 * Extract the outermost JSON object from stdout safely.
 */
export function extractJsonObject(raw: string): unknown {
  const trimmed = raw.trim();
  if (!trimmed) throw new Error("Empty JSON output");
  try {
    return JSON.parse(trimmed);
  } catch {
    // Fall through to scanning for a top-level JSON object after preamble text.
  }
  const start = trimmed.indexOf("{");
  const end = trimmed.lastIndexOf("}");
  if (start === -1 || end === -1 || end <= start) {
    throw new Error("Output does not contain a JSON object");
  }
  return JSON.parse(trimmed.slice(start, end + 1));
}

export function discoverCuaDriver(
  config: Pick<CuaConfig, "customBinaryPath">,
  deps: Pick<DriverDependencies, "platform" | "env" | "homeDir" | "isExecutable"> = {},
): DiscoveredBinary | null {
  const platform = deps.platform ?? process.platform;
  const env = deps.env ?? process.env;
  const home = deps.homeDir ?? homedir();
  const isExec = deps.isExecutable ?? ((p: string) => defaultIsExecutable(p, platform));
  const exe = platform === "win32" ? "cua-driver.exe" : "cua-driver";
  const pathSep = platform === "win32" ? ";" : ":";
  const joinPath = platform === "win32" ? path.win32.join : path.posix.join;

  const candidates: Array<DiscoveredBinary> = [];
  if (config.customBinaryPath?.trim()) {
    candidates.push({ path: config.customBinaryPath.trim(), source: "custom" });
  }
  if (env.CUA_DRIVER_PATH?.trim()) {
    candidates.push({ path: env.CUA_DRIVER_PATH.trim(), source: "env" });
  }
  const envPath = env.PATH ?? env.Path ?? "";
  for (const segment of envPath.split(pathSep)) {
    const dir = segment.trim();
    if (!dir) continue;
    candidates.push({ path: joinPath(dir, exe), source: "path" });
  }
  candidates.push(
    { path: joinPath(home, ".local", "bin", exe), source: "local-bin" },
    { path: joinPath(home, ".cua-driver", "packages", "current", exe), source: "cua-home" },
  );
  if (platform === "darwin") {
    candidates.push({
      path: "/Applications/CuaDriver.app/Contents/MacOS/cua-driver",
      source: "app-bundle",
    });
  }
  if (platform === "win32") {
    const localAppData =
      env.LOCALAPPDATA ?? joinPath(home, "AppData", "Local");
    candidates.push({
      path: joinPath(localAppData, "Programs", "CuaDriver", "cua-driver.exe"),
      source: "windows-localappdata",
    });
  }
  const npmBin = joinPath(process.cwd(), "node_modules", ".bin", exe);
  candidates.push({ path: npmBin, source: "npm" });

  const seen = new Set<string>();
  for (const candidate of candidates) {
    if (seen.has(candidate.path)) continue;
    seen.add(candidate.path);
    if (isExec(candidate.path)) return candidate;
  }
  return null;
}

export function parseManifestOutput(stdout: string): CuaManifest {
  const parsed = manifestSchema.parse(extractJsonObject(stdout));
  const subcommandFlags: Record<string, Set<string>> = {};
  for (const sub of parsed.subcommands ?? []) {
    subcommandFlags[sub.name] = new Set((sub.args ?? []).map((a) => a.name));
  }
  return {
    binaryPath: parsed.binary_path ?? null,
    binaryVersion: parsed.binary_version ?? null,
    features: parsed.features ?? {},
    mcpInvocation: parsed.mcp_invocation
      ? {
          command: parsed.mcp_invocation.command,
          args: [...parsed.mcp_invocation.args],
        }
      : null,
    subcommandFlags,
  };
}

export function parseDoctorOutput(stdout: string): {
  ok: boolean;
  version: string | null;
  probes: DoctorProbe[];
} {
  const parsed = doctorSchema.parse(extractJsonObject(stdout));
  return {
    ok: parsed.ok,
    version: parsed.build?.version ?? null,
    probes: parsed.probes,
  };
}

function normalizeGrant(value: unknown): PermissionGrant {
  if (value === true || value === "granted" || value === "ok" || value === "allowed") {
    return "granted";
  }
  if (value === false || value === "denied" || value === "missing" || value === "not_granted") {
    return "denied";
  }
  if (value === "not-required" || value === "not_applicable") {
    return "not-required";
  }
  return "unknown";
}

export function parsePermissionsOutput(
  stdout: string | null,
  probes: readonly DoctorProbe[],
  platform: NodeJS.Platform = process.platform,
): PermissionStatus {
  const displayProbe = probes.find((p) =>
    p.label.toLowerCase().includes("display server"),
  );
  const displayServer = displayProbe?.message ?? null;

  if (platform === "darwin") {
    let accessibility: PermissionGrant = "unknown";
    let screenRecording: PermissionGrant = "unknown";
    if (stdout) {
      try {
        const raw = extractJsonObject(stdout) as Record<string, unknown>;
        const acc =
          raw.accessibility ??
          (raw.permissions as Record<string, unknown> | undefined)?.accessibility;
        const scr =
          raw.screen_recording ??
          raw.screenRecording ??
          (raw.permissions as Record<string, unknown> | undefined)?.screen_recording ??
          (raw.permissions as Record<string, unknown> | undefined)?.screenRecording;
        accessibility = normalizeGrant(
          typeof acc === "object" && acc !== null && "granted" in acc
            ? (acc as { granted: unknown }).granted
            : acc,
        );
        screenRecording = normalizeGrant(
          typeof scr === "object" && scr !== null && "granted" in scr
            ? (scr as { granted: unknown }).granted
            : scr,
        );
      } catch {
        // Keep unknown when output is unparseable.
      }
    }
    const granted = accessibility === "granted" && screenRecording === "granted";
    return {
      platform: "macos",
      accessibility,
      screenRecording,
      displayServer,
      summary: granted
        ? "Accessibility and Screen Recording granted"
        : `Accessibility: ${accessibility}, Screen Recording: ${screenRecording}`,
      actionHint: granted
        ? null
        : "Run `cua-driver permissions grant` or enable Accessibility and Screen Recording in System Settings.",
    };
  }

  if (platform === "win32") {
    return {
      platform: "windows",
      accessibility: "not-required",
      screenRecording: "not-required",
      displayServer: displayServer ?? "Windows Desktop",
      summary: "No extra OS permission prompt required on Windows",
      actionHint: null,
    };
  }

  const x11Probe = probes.find((p) => p.label.toLowerCase().includes("x11"));
  const atspiProbe = probes.find((p) => p.label.toLowerCase().includes("at-spi"));
  const isWayland = (displayServer ?? "").toLowerCase().includes("wayland");
  const isKde = (process.env.XDG_CURRENT_DESKTOP ?? "").toLowerCase().includes("kde");
  const summaryParts = [
    displayServer ? `Display: ${displayServer}` : "Linux desktop",
    atspiProbe ? `AT-SPI: ${atspiProbe.status}` : null,
    x11Probe && x11Probe.status !== "ok" ? `X11: ${x11Probe.status}` : null,
  ].filter(Boolean);
  let actionHint: string | null = null;
  if (isWayland && isKde) {
    actionHint =
      "On KDE Plasma Wayland, run `cua-driver kwin-capture on` for exact window capture.";
  } else if (x11Probe && x11Probe.status !== "ok" && isWayland) {
    actionHint =
      "Running under Wayland without full X11 access. Use Private Desktop for isolated Linux control or check `cua-driver doctor`.";
  }

  return {
    platform: "linux",
    accessibility: "not-required",
    screenRecording: "not-required",
    displayServer,
    summary: summaryParts.join(" · "),
    actionHint,
  };
}

export function managedSocketPath(
  dataDir: string,
  platform: NodeJS.Platform = process.platform,
  tempDir: string = tmpdir(),
): string {
  const hash = createHash("sha256").update(dataDir).digest("hex").slice(0, 12);
  if (platform === "win32") {
    return `\\\\.\\pipe\\paseo-cua-${hash}`;
  }
  const direct = path.join(dataDir, "cua-driver.sock");
  // Unix domain socket paths are capped around 104 bytes on macOS and 108 on Linux.
  if (Buffer.byteLength(direct) <= 96) {
    return direct;
  }
  return path.join(tempDir, `paseo-cua-${hash}.sock`);
}

export function effectiveSocketPath(
  config: Pick<CuaConfig, "customSocketPath">,
  dataDir: string,
  platform: NodeJS.Platform = process.platform,
  tempDir: string = tmpdir(),
): { socketPath: string; usingCustomSocket: boolean } {
  const custom = config.customSocketPath?.trim();
  if (custom) {
    return { socketPath: custom, usingCustomSocket: true };
  }
  return {
    socketPath: managedSocketPath(dataDir, platform, tempDir),
    usingCustomSocket: false,
  };
}

export function buildServeArgs(
  config: CuaConfig,
  socketPath: string,
  pidFile: string,
  manifest: CuaManifest | null,
): string[] {
  const args = [
    "serve",
    "--embedded",
    "--socket",
    socketPath,
    "--pid-file",
    pidFile,
    "--permission-mode",
    config.permissionMode,
  ];
  if (config.permissionMode === "unrestricted") {
    args.push("--dangerously-bypass-approvals");
  }
  const serveFlags = manifest?.subcommandFlags.serve;
  if (!config.cursorOverlay && (!serveFlags || serveFlags.has("--no-overlay") || serveFlags.size > 0)) {
    args.push("--no-overlay");
  }
  if (config.cursorOverlay) {
    if (config.cursorTheme) {
      args.push("--cursor-theme", config.cursorTheme);
    }
    if (config.cursorReducedMotion) {
      args.push("--cursor-reduced-motion", config.cursorReducedMotion);
    }
  }
  return args;
}

export function buildLocalMcpServer(
  config: CuaConfig,
  binaryPath: string,
  socketPath: string,
  manifest: CuaManifest | null,
): McpStdioServerConfig {
  const baseCommand = manifest?.mcpInvocation?.command || binaryPath;
  const baseArgs = manifest?.mcpInvocation?.args?.length
    ? [...manifest.mcpInvocation.args]
    : ["mcp"];
  const args = [...baseArgs];
  if (!args.includes("--embedded")) {
    args.push("--embedded");
  }
  if (!args.includes("--socket")) {
    args.push("--socket", socketPath);
  }
  if (config.cursorOverlay) {
    if (config.cursorTheme && !args.includes("--cursor-theme")) {
      args.push("--cursor-theme", config.cursorTheme);
    }
    if (config.cursorReducedMotion && !args.includes("--cursor-reduced-motion")) {
      args.push("--cursor-reduced-motion", config.cursorReducedMotion);
    }
  }
  return {
    type: "stdio",
    command: baseCommand,
    args,
  };
}

export function readPngDimensions(buffer: Buffer): { width: number; height: number } | null {
  // PNG signature (8 bytes) + IHDR length (4) + "IHDR" (4) + width (4 BE) + height (4 BE)
  if (buffer.length < 24) return null;
  if (
    buffer[0] !== 0x89 ||
    buffer[1] !== 0x50 ||
    buffer[2] !== 0x4e ||
    buffer[3] !== 0x47
  ) {
    return null;
  }
  const width = buffer.readUInt32BE(16);
  const height = buffer.readUInt32BE(20);
  if (width === 0 || height === 0) return null;
  return { width, height };
}

export class CuaDriverManager {
  private readonly platform: NodeJS.Platform;
  private readonly env: NodeJS.ProcessEnv;
  private readonly homeDir: string;
  private readonly tempDir: string;
  private readonly isExecutable: (filePath: string) => boolean;
  private readonly exec: ExecRunner;
  private readonly spawn: typeof spawnProcess;
  private readonly terminate: typeof terminateProcess;
  private readonly now: () => number;

  private managedChild: ChildProcess | null = null;
  private managedSocket: string | null = null;
  private lifecycleQueue: Promise<unknown> = Promise.resolve();

  private orderedLifecycle<T>(run: () => Promise<T>): Promise<T> {
    const next = this.lifecycleQueue.then(run, run);
    this.lifecycleQueue = next.then(
      () => undefined,
      () => undefined,
    );
    return next;
  }
  private cachedManifest: { binaryPath: string; manifest: CuaManifest } | null = null;
  private cachedDiagnostics: {
    key: string;
    checkedAt: number;
    status: LocalDriverStatus;
  } | null = null;
  private inflight: Promise<LocalDriverStatus> | null = null;
  private readonly cacheTtlMs = 30_000;

  constructor(
    private readonly dataDir: string,
    deps: DriverDependencies = {},
  ) {
    this.platform = deps.platform ?? process.platform;
    this.env = deps.env ?? process.env;
    this.homeDir = deps.homeDir ?? homedir();
    this.tempDir = deps.tempDir ?? tmpdir();
    this.isExecutable =
      deps.isExecutable ?? ((p: string) => defaultIsExecutable(p, this.platform));
    this.exec = deps.exec ?? defaultExecRunner;
    this.spawn = deps.spawn ?? spawnProcess;
    this.terminate = deps.terminate ?? terminateProcess;
    this.now = deps.now ?? Date.now;
  }

  getManifest(): CuaManifest | null {
    return this.cachedManifest?.manifest ?? null;
  }

  invalidateCache() {
    this.cachedDiagnostics = null;
  }

  async inspect(config: CuaConfig, forceRefresh = false): Promise<LocalDriverStatus> {
    const { socketPath, usingCustomSocket } = effectiveSocketPath(
      config,
      this.dataDir,
      this.platform,
      this.tempDir,
    );
    const cacheKey = `${config.customBinaryPath ?? ""}|${socketPath}`;
    if (
      !forceRefresh &&
      this.cachedDiagnostics &&
      this.cachedDiagnostics.key === cacheKey &&
      this.now() - this.cachedDiagnostics.checkedAt < this.cacheTtlMs
    ) {
      const running = this.isManagedAlive(socketPath) || this.cachedDiagnostics.status.running;
      return {
        ...this.cachedDiagnostics.status,
        running,
        managedPid: this.isManagedAlive(socketPath) ? this.managedChild?.pid ?? null : null,
      };
    }
    if (this.inflight && !forceRefresh) {
      return this.inflight;
    }
    const run = this.probe(config, socketPath, usingCustomSocket, cacheKey);
    this.inflight = run;
    try {
      return await run;
    } finally {
      if (this.inflight === run) this.inflight = null;
    }
  }

  private isManagedAlive(socketPath: string): boolean {
    return (
      this.managedChild !== null &&
      this.managedChild.exitCode === null &&
      this.managedChild.signalCode === null &&
      this.managedSocket === socketPath
    );
  }

  private async probe(
    config: CuaConfig,
    socketPath: string,
    usingCustomSocket: boolean,
    cacheKey: string,
  ): Promise<LocalDriverStatus> {
    const checkedAt = this.now();
    const discovered = discoverCuaDriver(config, {
      platform: this.platform,
      env: this.env,
      homeDir: this.homeDir,
      isExecutable: this.isExecutable,
    });

    if (!discovered) {
      const status: LocalDriverStatus = {
        available: false,
        binaryPath: null,
        binarySource: null,
        version: null,
        features: {},
        socketPath,
        usingCustomSocket,
        running: false,
        managedPid: null,
        doctorOk: null,
        probes: [],
        permissions: parsePermissionsOutput(null, [], this.platform),
        lastCheckedAt: new Date(checkedAt).toISOString(),
        error:
          "cua-driver binary not found. Install @trycua/cua-driver or set a custom binary path.",
      };
      this.cachedDiagnostics = { key: cacheKey, checkedAt, status };
      return status;
    }

    let manifest: CuaManifest | null =
      this.cachedManifest?.binaryPath === discovered.path
        ? this.cachedManifest.manifest
        : null;
    if (!manifest) {
      const res = await this.exec(discovered.path, ["manifest", "--pretty"], {
        timeout: 10_000,
        env: this.env,
      });
      if (res.exitCode === 0 && res.stdout.trim()) {
        try {
          manifest = parseManifestOutput(res.stdout);
          this.cachedManifest = { binaryPath: discovered.path, manifest };
        } catch {
          manifest = null;
        }
      }
    }

    const [doctorRes, statusRes, permissionsRes] = await Promise.all([
      this.exec(discovered.path, ["doctor", "--json"], {
        timeout: 15_000,
        env: this.env,
      }),
      this.exec(discovered.path, ["status", "--socket", socketPath], {
        timeout: 5_000,
        env: this.env,
      }),
      this.platform === "darwin"
        ? this.exec(discovered.path, ["permissions", "status", "--json"], {
            timeout: 10_000,
            env: this.env,
          })
        : Promise.resolve<CommandOutput | null>(null),
    ]);

    let doctorOk: boolean | null = null;
    let doctorVersion: string | null = null;
    let probes: DoctorProbe[] = [];
    let error: string | null = null;
    if (doctorRes.stdout.trim()) {
      try {
        const parsed = parseDoctorOutput(doctorRes.stdout);
        doctorOk = parsed.ok;
        doctorVersion = parsed.version;
        probes = parsed.probes;
      } catch (err) {
        error = err instanceof Error ? err.message : "Could not parse cua-driver doctor output";
      }
    } else if (doctorRes.exitCode !== 0 && doctorRes.stderr.trim()) {
      error = doctorRes.stderr.trim().slice(0, 400);
    }

    const permissions = parsePermissionsOutput(
      permissionsRes?.stdout ?? null,
      probes,
      this.platform,
    );

    const alive = this.isManagedAlive(socketPath);
    const statusReportsRunning =
      statusRes.exitCode === 0 &&
      !/not running/i.test(`${statusRes.stdout}\n${statusRes.stderr}`);
    const running = alive || statusReportsRunning;

    const status: LocalDriverStatus = {
      available: true,
      binaryPath: manifest?.binaryPath ?? discovered.path,
      binarySource: discovered.source,
      version: manifest?.binaryVersion ?? doctorVersion,
      features: manifest?.features ?? {},
      socketPath,
      usingCustomSocket,
      running,
      managedPid: alive ? this.managedChild?.pid ?? null : null,
      doctorOk,
      probes,
      permissions,
      lastCheckedAt: new Date(checkedAt).toISOString(),
      error,
    };
    this.cachedDiagnostics = { key: cacheKey, checkedAt, status };
    return status;
  }

  async startLocal(
    configOrGetter: CuaConfig | (() => Promise<CuaConfig>),
  ): Promise<{ ok: boolean; message: string | null }> {
    return this.orderedLifecycle(async () => {
      const config =
        typeof configOrGetter === "function"
          ? await configOrGetter()
          : configOrGetter;
      if (!config.localControlEnabled) {
        return {
          ok: false,
          message: "Enable local control before starting the local cua-driver daemon.",
        };
      }
      const { socketPath, usingCustomSocket } = effectiveSocketPath(
        config,
        this.dataDir,
        this.platform,
        this.tempDir,
      );
      if (usingCustomSocket) {
        const status = await this.inspect(config, true);
        return status.running
          ? { ok: true, message: `Connected to custom socket ${socketPath}.` }
          : {
              ok: false,
              message: `Custom socket ${socketPath} is externally managed and not responding.`,
            };
      }

      const current = await this.inspect(config, false);
      if (!current.available || !current.binaryPath) {
        return {
          ok: false,
          message: "cua-driver binary not found on this host.",
        };
      }
      if (this.isManagedAlive(socketPath) || current.running) {
        return { ok: true, message: "Local cua-driver daemon is already running." };
      }

      await mkdir(this.dataDir, { recursive: true, mode: 0o700 });
      const pidFile = path.join(this.dataDir, "cua-driver.pid");
      const args = buildServeArgs(config, socketPath, pidFile, this.getManifest());
      const child = this.spawn(current.binaryPath, args, {
        stdio: "ignore",
        env: { ...this.env, CUA_DRIVER_EMBEDDED: "1" },
      });
      this.managedChild = child;
      this.managedSocket = socketPath;
      child.once("exit", () => {
        if (this.managedChild === child) {
          this.managedChild = null;
          this.managedSocket = null;
          this.invalidateCache();
        }
      });

      // Wait briefly for the daemon socket or immediate startup failure.
      let ready = this.platform === "win32";
      for (let attempt = 0; attempt < 25; attempt++) {
        if (child.exitCode !== null || child.signalCode !== null) {
          this.invalidateCache();
          return {
            ok: false,
            message: `cua-driver exited during startup (code ${child.exitCode ?? "signal"}).`,
          };
        }
        if (this.platform !== "win32" && existsSync(socketPath)) {
          ready = true;
          break;
        }
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      if (!ready) {
        await this.terminate(child, "SIGTERM").catch(() => {});
        if (this.managedChild === child) {
          this.managedChild = null;
          this.managedSocket = null;
        }
        this.invalidateCache();
        return {
          ok: false,
          message: "Timed out waiting for local cua-driver socket to become ready.",
        };
      }
      this.invalidateCache();
      return { ok: true, message: "Local cua-driver daemon started." };
    });
  }

  async stopLocal(config: CuaConfig): Promise<{ ok: boolean; message: string | null }> {
    return this.orderedLifecycle(async () => {
      const { socketPath, usingCustomSocket } = effectiveSocketPath(
        config,
        this.dataDir,
        this.platform,
        this.tempDir,
      );
      if (usingCustomSocket) {
        return {
          ok: false,
          message: "Cannot stop an externally managed custom socket daemon.",
        };
      }
      const discovered = discoverCuaDriver(config, {
        platform: this.platform,
        env: this.env,
        homeDir: this.homeDir,
        isExecutable: this.isExecutable,
      });
      const child = this.managedChild;
      const pid = child?.pid;
      let stopError: string | null = null;

      if (discovered) {
        const stopArgs = ["stop", "--socket", socketPath];
        if (pid) stopArgs.push("--expected-pid", String(pid));
        const res = await this.exec(discovered.path, stopArgs, {
          timeout: 5_000,
          env: this.env,
        }).catch((err: unknown) => ({
          stdout: "",
          stderr: err instanceof Error ? err.message : String(err),
          exitCode: 1,
        }));
        if (res.exitCode !== 0 && !/not running|no such file|enoent/i.test(res.stderr)) {
          stopError = res.stderr.trim() || res.stdout.trim() || `stop exited with code ${res.exitCode}`;
        }
      }

      if (child && child.exitCode === null && child.signalCode === null) {
        try {
          await this.terminate(child, "SIGTERM");
        } catch (err) {
          stopError = err instanceof Error ? err.message : String(err);
        }
      }

      const stillAlive = Boolean(child && child.exitCode === null && child.signalCode === null);
      if (!stillAlive) {
        this.managedChild = null;
        this.managedSocket = null;
      }
      this.invalidateCache();

      if (stillAlive) {
        return {
          ok: false,
          message: stopError ?? "Local cua-driver process is still running after stop.",
        };
      }
      if (stopError) {
        const post = await this.inspect(config, true);
        if (post.running) {
          return {
            ok: false,
            message: `Failed to stop local cua-driver daemon: ${stopError}`,
          };
        }
      }
      return { ok: true, message: "Local cua-driver daemon stopped." };
    });
  }

  async revokeAllSessions(
    config: CuaConfig,
  ): Promise<{ ok: boolean; error: string | null }> {
    const discovered = discoverCuaDriver(config, {
      platform: this.platform,
      env: this.env,
      homeDir: this.homeDir,
      isExecutable: this.isExecutable,
    });
    const status = await this.inspect(config, true);
    if (!status.running) {
      return { ok: true, error: null };
    }
    if (!discovered) {
      return {
        ok: false,
        error: "cua-driver binary not found to revoke live local sessions.",
      };
    }
    const { socketPath } = effectiveSocketPath(
      config,
      this.dataDir,
      this.platform,
      this.tempDir,
    );
    try {
      const res = await this.exec(
        discovered.path,
        ["revoke", "--all", "--socket", socketPath],
        {
          timeout: 5_000,
          env: this.env,
        },
      );
      if (res.exitCode !== 0) {
        return {
          ok: false,
          error:
            res.stderr.trim() ||
            res.stdout.trim() ||
            `cua-driver revoke exited with code ${res.exitCode}`,
        };
      }
      return { ok: true, error: null };
    } catch (error) {
      return {
        ok: false,
        error: error instanceof Error ? error.message : String(error),
      };
    }
  }

  async captureLocalPreview(
    config: CuaConfig,
    maxDimension = 1280,
  ): Promise<PreviewResult> {
    if (!config.localControlEnabled) {
      return {
        ok: false,
        target: "this-computer",
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error: "Local control is disabled. Enable local control to capture a local preview.",
      };
    }
    const status = await this.inspect(config, false);
    if (!status.available || !status.binaryPath) {
      return {
        ok: false,
        target: "this-computer",
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error: "cua-driver binary is not installed.",
      };
    }
    if (!status.running) {
      return {
        ok: false,
        target: "this-computer",
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error: "Local cua-driver daemon is not running. Start the driver first.",
      };
    }
    await mkdir(this.dataDir, { recursive: true, mode: 0o700 });
    const outFile = path.join(this.dataDir, `preview-${randomUUID()}.png`);
    try {
      const payload = JSON.stringify({ max_image_dimension: maxDimension });
      const res = await this.exec(
        status.binaryPath,
        [
          "call",
          "get_desktop_state",
          payload,
          "--socket",
          status.socketPath,
          "--screenshot-out-file",
          outFile,
        ],
        { timeout: 15_000, env: this.env },
      );
      if (res.exitCode !== 0) {
        return {
          ok: false,
          target: "this-computer",
          mime: null,
          base64: null,
          width: null,
          height: null,
          capturedAt: null,
          error:
            res.stderr.trim() ||
            res.stdout.trim() ||
            `cua-driver preview exited with code ${res.exitCode}`,
        };
      }
      const bytes = await readFile(outFile);
      const dims = readPngDimensions(bytes);
      return {
        ok: true,
        target: "this-computer",
        mime: "image/png",
        base64: bytes.toString("base64"),
        width: dims?.width ?? null,
        height: dims?.height ?? null,
        capturedAt: new Date(this.now()).toISOString(),
        error: null,
      };
    } catch (error) {
      return {
        ok: false,
        target: "this-computer",
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error: error instanceof Error ? error.message : "Failed to capture local preview",
      };
    } finally {
      await unlink(outFile).catch(() => {});
    }
  }

  async dispose(): Promise<void> {
    return this.orderedLifecycle(async () => {
      if (this.managedChild && this.managedChild.exitCode === null) {
        await this.terminate(this.managedChild, "SIGTERM").catch(() => {});
      }
      this.managedChild = null;
      this.managedSocket = null;
    });
  }
}
