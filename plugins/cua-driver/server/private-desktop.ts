import { existsSync } from "node:fs";
import type { CuaConfig, PreviewResult, PrivateDesktopStatus } from "../shared/contracts";
import { defaultExecRunner, readPngDimensions, type ExecRunner } from "./driver";
import {
  type ContainerRuntime,
  DRIVER_PATTERN,
  START_DRIVER_SCRIPT,
  CAPTURE_SCRIPT,
  containerNameFor,
  buildContainerRunArgs,
  buildContainerStartArgs,
  buildContainerStopArgs,
  buildContainerRemoveArgs,
  buildContainerInspectArgs,
  runtimeInstallHint,
} from "./container";

export {
  type ContainerRuntime,
  START_DRIVER_SCRIPT,
  CAPTURE_SCRIPT,
  containerNameFor,
  buildContainerRunArgs,
  buildContainerStartArgs,
  buildContainerStopArgs,
  buildContainerRemoveArgs,
  buildContainerInspectArgs,
  buildContainerMcpServer,
  runtimeInstallHint,
} from "./container";

export interface PrivateDesktopScope {
  workspaceId?: string | null;
  agentId?: string | null;
  workspaceCwd?: string | null;
}

export interface PrivateDesktopDependencies {
  platform?: NodeJS.Platform;
  exec?: ExecRunner;
  now?: () => number;
  shmDir?: string | null;
}

export class PrivateDesktopManager {
  private readonly platform: NodeJS.Platform;
  private readonly exec: ExecRunner;
  private readonly now: () => number;
  private readonly shmDir: string | null;
  private readonly containerQueues = new Map<string, Promise<unknown>>();
  private cachedRuntime: {
    preference: CuaConfig["privateDesktopRuntime"];
    runtime: ContainerRuntime;
    checkedAt: number;
  } | null = null;
  private readonly runtimeCacheTtlMs = 30_000;

  constructor(deps: PrivateDesktopDependencies = {}) {
    this.platform = deps.platform ?? process.platform;
    this.exec = deps.exec ?? defaultExecRunner;
    this.now = deps.now ?? Date.now;
    this.shmDir = deps.shmDir ?? null;
  }

  invalidateRuntimeCache(): void {
    this.cachedRuntime = null;
  }

  private withContainerLock<T>(containerName: string, run: () => Promise<T>): Promise<T> {
    const previous = this.containerQueues.get(containerName) ?? Promise.resolve();
    const next = previous.then(run, run);
    const settled = next.then(
      () => undefined,
      () => undefined,
    );
    this.containerQueues.set(containerName, settled);
    void settled.then(() => {
      if (this.containerQueues.get(containerName) === settled) {
        this.containerQueues.delete(containerName);
      }
    });
    return next;
  }

  private candidateRuntimes(preference: CuaConfig["privateDesktopRuntime"]): ContainerRuntime[] {
    if (preference === "podman") return ["podman"];
    if (preference === "docker") return ["docker"];
    return ["podman", "docker"];
  }

  private async detectRuntime(preference: CuaConfig["privateDesktopRuntime"]): Promise<{
    runtime: ContainerRuntime | null;
    available: boolean;
    ready: boolean;
    error: string | null;
  }> {
    if (
      this.cachedRuntime &&
      this.cachedRuntime.preference === preference &&
      this.now() - this.cachedRuntime.checkedAt < this.runtimeCacheTtlMs
    ) {
      return {
        runtime: this.cachedRuntime.runtime,
        available: true,
        ready: true,
        error: null,
      };
    }
    let installedButStopped: { runtime: ContainerRuntime; error: string } | null = null;
    for (const candidate of this.candidateRuntimes(preference)) {
      const versionRes = await this.exec(candidate, ["--version"], { timeout: 5_000 });
      if (versionRes.exitCode !== 0) {
        continue;
      }
      const infoRes = await this.exec(candidate, ["info", "--format", "{{.Host.Os}}"], {
        timeout: 8_000,
      });
      if (infoRes.exitCode === 0) {
        this.cachedRuntime = { preference, runtime: candidate, checkedAt: this.now() };
        return { runtime: candidate, available: true, ready: true, error: null };
      }
      // Fallback: plain `info` works across Podman & Docker versions where template fields differ.
      const fallbackInfo = await this.exec(candidate, ["info"], { timeout: 8_000 });
      if (fallbackInfo.exitCode === 0) {
        this.cachedRuntime = { preference, runtime: candidate, checkedAt: this.now() };
        return { runtime: candidate, available: true, ready: true, error: null };
      }
      if (!installedButStopped) {
        installedButStopped = {
          runtime: candidate,
          error:
            fallbackInfo.stderr.trim() ||
            infoRes.stderr.trim() ||
            `${candidate} is installed but not running.`,
        };
      }
    }
    this.cachedRuntime = null;
    if (installedButStopped) {
      return {
        runtime: installedButStopped.runtime,
        available: true,
        ready: false,
        error: installedButStopped.error,
      };
    }
    return {
      runtime: null,
      available: false,
      ready: false,
      error: null,
    };
  }

  async inspect(
    config: CuaConfig,
    scope: PrivateDesktopScope = {},
  ): Promise<PrivateDesktopStatus> {
    const containerName = containerNameFor(
      config.privateDesktopIsolation,
      scope.workspaceId,
      scope.agentId,
    );
    const detected = await this.detectRuntime(config.privateDesktopRuntime);

    if (!detected.available || !detected.runtime) {
      return {
        runtime: null,
        runtimeAvailable: false,
        runtimeReady: false,
        image: config.privateDesktopImage,
        imageReady: false,
        containerName,
        state: "not-installed",
        isolation: config.privateDesktopIsolation,
        workspaceShare: config.privateDesktopShareWorkspace,
        error: null,
        setupHint: runtimeInstallHint(this.platform),
      };
    }

    if (!detected.ready) {
      const hint =
        detected.runtime === "podman" && this.platform !== "linux"
          ? "Start the Podman machine and check again."
          : `Start ${detected.runtime} and check again.`;
      return {
        runtime: detected.runtime,
        runtimeAvailable: true,
        runtimeReady: false,
        image: config.privateDesktopImage,
        imageReady: false,
        containerName,
        state: "runtime-stopped",
        isolation: config.privateDesktopIsolation,
        workspaceShare: config.privateDesktopShareWorkspace,
        error: detected.error,
        setupHint: hint,
      };
    }

    const [imageRes, containerRes] = await Promise.all([
      this.exec(detected.runtime, ["image", "inspect", config.privateDesktopImage], {
        timeout: 8_000,
      }),
      this.exec(detected.runtime, buildContainerInspectArgs(containerName), {
        timeout: 8_000,
      }),
    ]);

    const imageReady = imageRes.exitCode === 0;
    const rawState = containerRes.exitCode === 0 ? containerRes.stdout.trim().toLowerCase() : "";

    if (rawState === "running") {
      return {
        runtime: detected.runtime,
        runtimeAvailable: true,
        runtimeReady: true,
        image: config.privateDesktopImage,
        imageReady: true,
        containerName,
        state: "running",
        isolation: config.privateDesktopIsolation,
        workspaceShare: config.privateDesktopShareWorkspace,
        error: null,
        setupHint: null,
      };
    }

    if (!imageReady) {
      return {
        runtime: detected.runtime,
        runtimeAvailable: true,
        runtimeReady: true,
        image: config.privateDesktopImage,
        imageReady: false,
        containerName,
        state: "image-missing",
        isolation: config.privateDesktopIsolation,
        workspaceShare: config.privateDesktopShareWorkspace,
        error: null,
        setupHint: "Download the desktop image first.",
      };
    }

    if (rawState === "exited" || rawState === "created" || rawState === "stopped" || rawState === "") {
      return {
        runtime: detected.runtime,
        runtimeAvailable: true,
        runtimeReady: true,
        image: config.privateDesktopImage,
        imageReady: true,
        containerName,
        state: "stopped",
        isolation: config.privateDesktopIsolation,
        workspaceShare: config.privateDesktopShareWorkspace,
        error: null,
        setupHint: "Press Start desktop to launch the private Linux desktop container.",
      };
    }

    return {
      runtime: detected.runtime,
      runtimeAvailable: true,
      runtimeReady: true,
      image: config.privateDesktopImage,
      imageReady: true,
      containerName,
      state: "error",
      isolation: config.privateDesktopIsolation,
      workspaceShare: config.privateDesktopShareWorkspace,
      error: `Container ${containerName} is in state "${rawState}".`,
      setupHint: "Try Reset desktop to recreate a clean container.",
    };
  }

  async start(
    config: CuaConfig,
    scope: PrivateDesktopScope = {},
  ): Promise<{ ok: boolean; message: string | null }> {
    const containerName = containerNameFor(
      config.privateDesktopIsolation,
      scope.workspaceId,
      scope.agentId,
    );
    return this.withContainerLock(containerName, async () => {
      const status = await this.inspect(config, scope);
      if (status.state === "running") {
        const error = status.runtime && (await this.ensureDriver(status.runtime, status.containerName));
        return error
          ? { ok: false, message: error }
          : { ok: true, message: "Its own desktop is already running." };
      }
      if (!status.runtime || !status.runtimeReady) {
        return {
          ok: false,
          message: status.setupHint ?? "No container runtime is running.",
        };
      }
      if (!status.imageReady) {
        return {
          ok: false,
          message:
            status.setupHint ??
            `Desktop image ${config.privateDesktopImage} is not pulled yet.`,
        };
      }

      const inspectRes = await this.exec(
        status.runtime,
        buildContainerInspectArgs(status.containerName),
        { timeout: 8_000 },
      );
      if (inspectRes.exitCode === 0) {
        const labelRes = await this.exec(
          status.runtime,
          [
            "inspect",
            "--format",
            "{{index .Config.Labels \"paseo.cua.image\"}}|{{index .Config.Labels \"paseo.cua.workspace-share\"}}|{{index .Config.Labels \"paseo.cua.workspace-cwd\"}}",
            status.containerName,
          ],
          { timeout: 8_000 },
        );
        if (labelRes.exitCode === 0 && labelRes.stdout.includes("|")) {
          const [recordedImage, recordedShare, recordedCwd] = labelRes.stdout
            .trim()
            .split("|");
          const expectedCwd =
            config.privateDesktopShareWorkspace !== "off"
              ? (scope.workspaceCwd?.trim() ?? "")
              : "";
          const imageMismatch =
            Boolean(recordedImage) && recordedImage !== config.privateDesktopImage;
          const shareMismatch =
            Boolean(recordedShare) &&
            recordedShare !== config.privateDesktopShareWorkspace;
          const cwdMismatch =
            Boolean(recordedShare) &&
            config.privateDesktopShareWorkspace !== "off" &&
            (recordedCwd ?? "") !== expectedCwd;
          if (imageMismatch || shareMismatch || cwdMismatch) {
            return {
              ok: false,
              message:
                "The desktop settings changed (image or workspace folder). Reset the desktop to recreate it with the updated settings.",
            };
          }
        }
        const startRes = await this.exec(
          status.runtime,
          buildContainerStartArgs(status.containerName),
          { timeout: 25_000 },
        );
        if (startRes.exitCode !== 0) {
          return {
            ok: false,
            message:
              startRes.stderr.trim() ||
              `Failed to start container ${status.containerName}.`,
          };
        }
        const error = await this.ensureDriver(status.runtime, status.containerName);
        return error ? { ok: false, message: error } : { ok: true, message: "Its own desktop is running." };
      }

      const runArgs = buildContainerRunArgs({
        containerName: status.containerName,
        image: config.privateDesktopImage,
        isolation: config.privateDesktopIsolation,
        workspaceShare: config.privateDesktopShareWorkspace,
        workspaceCwd: scope.workspaceCwd,
        workspaceId: scope.workspaceId,
        agentId: scope.agentId,
        shmDir: this.shmDir,
        driDevice: this.platform === "linux" && Boolean(this.shmDir) && existsSync("/dev/dri"),
      });
      const runRes = await this.exec(status.runtime, runArgs, { timeout: 30_000 });
      if (runRes.exitCode !== 0) {
        return {
          ok: false,
          message:
            runRes.stderr.trim() ||
            `Failed to create container ${status.containerName}.`,
        };
      }
      const error = await this.ensureDriver(status.runtime, status.containerName);
      return error ? { ok: false, message: error } : { ok: true, message: "Its own desktop is running." };
    });
  }

  async stop(
    config: CuaConfig,
    scope: PrivateDesktopScope = {},
  ): Promise<{ ok: boolean; message: string | null }> {
    const containerName = containerNameFor(
      config.privateDesktopIsolation,
      scope.workspaceId,
      scope.agentId,
    );
    return this.withContainerLock(containerName, async () => {
      const status = await this.inspect(config, scope);
      if (!status.runtime || !status.runtimeReady) {
        return { ok: false, message: status.setupHint ?? "No container runtime is running." };
      }
      if (status.state !== "running") {
        return { ok: true, message: "Private desktop is already stopped." };
      }
      const res = await this.exec(status.runtime, buildContainerStopArgs(status.containerName), {
        timeout: 20_000,
      });
      if (res.exitCode !== 0) {
        return {
          ok: false,
          message: res.stderr.trim() || `Failed to stop container ${status.containerName}.`,
        };
      }
      return { ok: true, message: `Stopped private desktop (${status.containerName}).` };
    });
  }

  async reset(
    config: CuaConfig,
    scope: PrivateDesktopScope = {},
  ): Promise<{ ok: boolean; message: string | null }> {
    const containerName = containerNameFor(
      config.privateDesktopIsolation,
      scope.workspaceId,
      scope.agentId,
    );
    return this.withContainerLock(containerName, async () => {
      const status = await this.inspect(config, scope);
      if (!status.runtime || !status.runtimeReady) {
        return { ok: false, message: status.setupHint ?? "No container runtime is running." };
      }
      const rmRes = await this.exec(
        status.runtime,
        buildContainerRemoveArgs(status.containerName),
        { timeout: 20_000 },
      );
      if (rmRes.exitCode !== 0 && !/no such container/i.test(rmRes.stderr)) {
        return {
          ok: false,
          message: rmRes.stderr.trim() || `Failed to remove container ${status.containerName}.`,
        };
      }
      return {
        ok: true,
        message: `Reset private desktop (${status.containerName}). Start it again for a clean container.`,
      };
    });
  }

  /** Starts cua-driver in a running desktop, unless it runs. Agents reach the desktop through it. */
  async ensureDriver(
    runtime: ContainerRuntime,
    containerName: string,
    timeout = 45_000,
  ): Promise<string | null> {
    const res = await this.exec(runtime, ["exec", containerName, "sh", "-c", START_DRIVER_SCRIPT], {
      timeout,
    });
    if (res.exitCode === 0) return null;
    return res.stderr.trim() || "cua-driver did not start in the desktop.";
  }

  /**
   * Stops or continues cua-driver in every desktop. A call that an agent makes meanwhile waits, and
   * finishes once the driver goes on. Returns what could not be reached.
   */
  async setPaused(paused: boolean): Promise<string[]> {
    const failures: string[] = [];
    for (const runtime of ["podman", "docker"] as const) {
      const list = await this.exec(
        runtime,
        ["ps", "--filter", "label=paseo.cua=1", "--format", "{{.Names}}"],
        { timeout: 8_000 },
      );
      if (list.exitCode !== 0) continue;
      const names = list.stdout.split("\n").map((name) => name.trim()).filter(Boolean);
      await Promise.all(
        names.map(async (name) => {
          const res = await this.exec(
            runtime,
            ["exec", name, "pkill", paused ? "-STOP" : "-CONT", "-f", DRIVER_PATTERN],
            { timeout: 8_000 },
          );
          // 1: no driver runs, so no agent can act either.
          if (res.exitCode > 1) failures.push(`${name}: ${res.stderr.trim() || "pkill failed"}`);
        }),
      );
    }
    return failures;
  }

  async capturePreview(
    config: CuaConfig,
    scope: PrivateDesktopScope = {},
    maxDimension?: number,
  ): Promise<PreviewResult> {
    const failed = (error: string): PreviewResult => ({
      ok: false,
      target: "private-desktop",
      mime: null,
      base64: null,
      width: null,
      height: null,
      capturedAt: null,
      error,
    });
    const status = await this.inspect(config, scope);
    if (!status.runtime || status.state !== "running") {
      return failed("Its own desktop is not running. Start it to see its screen.");
    }
    return this.capture(status.runtime, status.containerName, maxDimension);
  }

  /** Takes a picture of a running desktop. */
  async capture(
    runtime: ContainerRuntime,
    containerName: string,
    maxDimension?: number,
  ): Promise<PreviewResult> {
    const res = await this.exec(
      runtime,
      ["exec", containerName, "sh", "-c", CAPTURE_SCRIPT, "_", String(maxDimension ?? 0)],
      { timeout: 20_000 },
    );
    const base64 = res.stdout.trim();
    if (res.exitCode !== 0 || !base64) {
      return {
        ok: false,
        target: "private-desktop",
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error: res.stderr.trim() || "Could not take a picture of the desktop.",
      };
    }
    const jpeg = base64.startsWith("/9j/");
    const dims = jpeg ? null : readPngDimensions(Buffer.from(base64.slice(0, 64), "base64"));
    return {
      ok: true,
      target: "private-desktop",
      mime: jpeg ? "image/jpeg" : "image/png",
      base64,
      width: dims?.width ?? null,
      height: dims?.height ?? null,
      capturedAt: new Date(this.now()).toISOString(),
      error: null,
    };
  }
}
