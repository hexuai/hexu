import { randomUUID } from "node:crypto";
import type { ChildProcess } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, readFile, unlink } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import { spawnProcess, terminateProcess } from "@getpaseo/plugin/server";
import type { CuaConfig, DoctorProbe, LocalDriverStatus, PreviewResult } from "../shared/contracts";
import {
  type CommandOutput,
  type ExecRunner,
  type DriverDependencies,
  defaultIsExecutable,
  defaultExecRunner,
  discoverCuaDriver,
} from "./driver-binary";
import {
  type CuaManifest,
  parseManifestOutput,
  parseDoctorOutput,
  parsePermissionsOutput,
  readPngDimensions,
} from "./driver-output";
import { effectiveSocketPath, buildServeArgs } from "./driver-args";

export {
  type CommandOutput,
  type ExecRunner,
  type DriverDependencies,
  type DiscoveredBinary,
  defaultIsExecutable,
  defaultExecRunner,
  discoverCuaDriver,
} from "./driver-binary";
export {
  type CuaManifest,
  extractJsonObject,
  parseManifestOutput,
  parseDoctorOutput,
  parsePermissionsOutput,
  readPngDimensions,
} from "./driver-output";
export {
  managedSocketPath,
  effectiveSocketPath,
  buildServeArgs,
  buildLocalMcpServer,
} from "./driver-args";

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
          "cua-driver binary not found. The setup list has the command that installs it.",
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
        await waitForChildExit(child, 500);
      }

      if (child && child.exitCode === null && child.signalCode === null) {
        try {
          await this.terminate(child, "SIGTERM");
        } catch (err) {
          stopError = err instanceof Error ? err.message : String(err);
        }
        await waitForChildExit(child, 2_000);
      }

      if (child && child.exitCode === null && child.signalCode === null) {
        try {
          await this.terminate(child, "SIGKILL");
        } catch (err) {
          stopError = err instanceof Error ? err.message : String(err);
        }
        await waitForChildExit(child, 1_000);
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
      const child = this.managedChild;
      if (child && child.exitCode === null && child.signalCode === null) {
        await this.terminate(child, "SIGTERM").catch(() => {});
        await waitForChildExit(child, 1_000);
        if (child.exitCode === null && child.signalCode === null) {
          await this.terminate(child, "SIGKILL").catch(() => {});
          await waitForChildExit(child, 500);
        }
      }
      this.managedChild = null;
      this.managedSocket = null;
    });
  }
}

async function waitForChildExit(child: ChildProcess, timeoutMs: number): Promise<boolean> {
  if (child.exitCode !== null || child.signalCode !== null) return true;
  if (timeoutMs <= 0) return false;
  return new Promise<boolean>((resolve) => {
    let settled = false;
    const finish = (exited: boolean) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      clearInterval(poller);
      if (typeof child.removeListener === "function") {
        child.removeListener("exit", onExit);
        child.removeListener("close", onExit);
      }
      resolve(exited);
    };
    const onExit = () => finish(true);
    if (typeof child.once === "function") {
      child.once("exit", onExit);
      child.once("close", onExit);
    }
    const poller = setInterval(() => {
      if (child.exitCode !== null || child.signalCode !== null) {
        finish(true);
      }
    }, 25);
    const timer = setTimeout(() => {
      finish(child.exitCode !== null || child.signalCode !== null);
    }, timeoutMs);
  });
}
