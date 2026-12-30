import { createHash } from "node:crypto";
import type { McpStdioServerConfig } from "@getpaseo/protocol/agent-types";
import type {
  CuaConfig,
  PreviewResult,
  PrivateDesktopIsolation,
  PrivateDesktopStatus,
  WorkspaceShareMode,
} from "../shared/contracts";
import {
  defaultExecRunner,
  readPngDimensions,
  type ExecRunner,
} from "./driver";

export type ContainerRuntime = "podman" | "docker";

export interface PrivateDesktopScope {
  workspaceId?: string | null;
  agentId?: string | null;
  workspaceCwd?: string | null;
}

export interface PrivateDesktopDependencies {
  platform?: NodeJS.Platform;
  exec?: ExecRunner;
  now?: () => number;
}

export function containerNameFor(
  isolation: PrivateDesktopIsolation,
  workspaceId?: string | null,
  agentId?: string | null,
): string {
  if (isolation === "per-agent" && agentId) {
    const hash = createHash("sha256").update(agentId).digest("hex").slice(0, 12);
    return `paseo-cua-agent-${hash}`;
  }
  if (workspaceId) {
    const hash = createHash("sha256").update(workspaceId).digest("hex").slice(0, 12);
    return `paseo-cua-ws-${hash}`;
  }
  return "paseo-cua-shared";
}

export function buildContainerRunArgs(input: {
  containerName: string;
  image: string;
  isolation: PrivateDesktopIsolation;
  workspaceShare: WorkspaceShareMode;
  workspaceCwd?: string | null;
  workspaceId?: string | null;
  agentId?: string | null;
}): string[] {
  const args = [
    "run",
    "-d",
    "--name",
    input.containerName,
    "--label",
    "paseo.cua=1",
    "--label",
    `paseo.cua.isolation=${input.isolation}`,
    "--label",
    `paseo.cua.image=${input.image}`,
    "--label",
    `paseo.cua.workspace-share=${input.workspaceShare}`,
  ];
  if (input.workspaceId) {
    args.push("--label", `paseo.cua.workspace=${input.workspaceId}`);
  }
  if (input.agentId && input.isolation === "per-agent") {
    args.push("--label", `paseo.cua.agent=${input.agentId}`);
  }
  if (input.workspaceShare !== "off" && input.workspaceCwd?.trim()) {
    args.push("--label", `paseo.cua.workspace-cwd=${input.workspaceCwd.trim()}`);
  }
  args.push("--shm-size=2g", "-e", "CUA_DRIVER_EMBEDDED=1");
  if (input.workspaceShare !== "off" && input.workspaceCwd?.trim()) {
    const mode = input.workspaceShare === "rw" ? "rw" : "ro";
    args.push("-v", `${input.workspaceCwd.trim()}:/workspace:${mode}`);
  }
  args.push(input.image);
  return args;
}

export function buildContainerStartArgs(containerName: string): string[] {
  return ["start", containerName];
}

export function buildContainerStopArgs(containerName: string): string[] {
  return ["stop", "-t", "5", containerName];
}

export function buildContainerRemoveArgs(containerName: string): string[] {
  return ["rm", "-f", containerName];
}

export function buildContainerInspectArgs(containerName: string): string[] {
  return ["inspect", "--format", "{{.State.Status}}", containerName];
}

export function buildContainerMcpServer(
  runtime: ContainerRuntime,
  containerName: string,
): McpStdioServerConfig {
  return {
    type: "stdio",
    command: runtime,
    args: ["exec", "-i", containerName, "cua-driver", "mcp"],
  };
}

export function runtimeInstallHint(platform: NodeJS.Platform = process.platform): string {
  if (platform === "darwin") {
    return "Install Podman (`brew install podman && podman machine init && podman machine start`) or Docker Desktop.";
  }
  if (platform === "win32") {
    return "Install Podman Desktop (`winget install -e --id RedHat.Podman-Desktop`) or Docker Desktop.";
  }
  return "Install Podman or Docker Engine from your system packages and start the service.";
}

export class PrivateDesktopManager {
  private readonly platform: NodeJS.Platform;
  private readonly exec: ExecRunner;
  private readonly now: () => number;
  private readonly containerQueues = new Map<string, Promise<unknown>>();

  constructor(deps: PrivateDesktopDependencies = {}) {
    this.platform = deps.platform ?? process.platform;
    this.exec = deps.exec ?? defaultExecRunner;
    this.now = deps.now ?? Date.now;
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
        return { runtime: candidate, available: true, ready: true, error: null };
      }
      // Fallback: plain `info` works across Podman & Docker versions where template fields differ.
      const fallbackInfo = await this.exec(candidate, ["info"], { timeout: 8_000 });
      if (fallbackInfo.exitCode === 0) {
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
          ? "Start the Podman machine (`podman machine start`) and check again."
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
        setupHint: `Pull the desktop image first: \`${detected.runtime} pull ${config.privateDesktopImage}\`.`,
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
        return { ok: true, message: "Private desktop is already running." };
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
                "Private desktop settings changed (image or workspace sharing). Reset the desktop to recreate it with the updated settings.",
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
        return { ok: true, message: `Started private desktop (${status.containerName}).` };
      }

      const runArgs = buildContainerRunArgs({
        containerName: status.containerName,
        image: config.privateDesktopImage,
        isolation: config.privateDesktopIsolation,
        workspaceShare: config.privateDesktopShareWorkspace,
        workspaceCwd: scope.workspaceCwd,
        workspaceId: scope.workspaceId,
        agentId: scope.agentId,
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
      return { ok: true, message: `Created and started private desktop (${status.containerName}).` };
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

  async revokeAllSessions(
    config: CuaConfig,
    scope: PrivateDesktopScope = {},
  ): Promise<{ ok: boolean; error: string | null }> {
    const containerName = containerNameFor(
      config.privateDesktopIsolation,
      scope.workspaceId,
      scope.agentId,
    );
    return this.withContainerLock(containerName, async () => {
      const status = await this.inspect(config, scope);
      if (status.state !== "running" || !status.runtime) {
        return { ok: true, error: null };
      }
      try {
        const res = await this.exec(
          status.runtime,
          ["exec", status.containerName, "cua-driver", "revoke", "--all"],
          { timeout: 5_000 },
        );
        if (res.exitCode !== 0) {
          return {
            ok: false,
            error:
              res.stderr.trim() ||
              res.stdout.trim() ||
              `Failed to revoke private desktop sessions in ${status.containerName}.`,
          };
        }
        return { ok: true, error: null };
      } catch (error) {
        return {
          ok: false,
          error: error instanceof Error ? error.message : String(error),
        };
      }
    });
  }

  async capturePreview(
    config: CuaConfig,
    scope: PrivateDesktopScope = {},
    maxDimension = 1280,
  ): Promise<PreviewResult> {
    const status = await this.inspect(config, scope);
    if (!status.runtime || status.state !== "running") {
      return {
        ok: false,
        target: "private-desktop",
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error: "Private desktop is not running. Start it to capture a preview.",
      };
    }
    const payload = JSON.stringify({ max_image_dimension: maxDimension });
    const captureCmd = [
      "exec",
      status.containerName,
      "sh",
      "-c",
      'out=/tmp/cua-preview-$$.png; trap "rm -f $out" EXIT; cua-driver call get_desktop_state "$1" --screenshot-out-file "$out" >/dev/null && base64 "$out" | tr -d "\\n"',
      "_",
      payload,
    ];
    const res = await this.exec(status.runtime, captureCmd, { timeout: 20_000 });
    if (res.exitCode !== 0 || !res.stdout.trim()) {
      return {
        ok: false,
        target: "private-desktop",
        mime: null,
        base64: null,
        width: null,
        height: null,
        capturedAt: null,
        error:
          res.stderr.trim() ||
          "Could not capture private desktop screenshot.",
      };
    }
    const base64 = res.stdout.trim();
    const bytes = Buffer.from(base64, "base64");
    const dims = readPngDimensions(bytes);
    return {
      ok: true,
      target: "private-desktop",
      mime: "image/png",
      base64,
      width: dims?.width ?? null,
      height: dims?.height ?? null,
      capturedAt: new Date(this.now()).toISOString(),
      error: null,
    };
  }
}
