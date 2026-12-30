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

/** Command line of the driver daemon, but not of the `cua-driver mcp` process of an agent. */
const DRIVER_PATTERN = "cua-driver.* serve$";

/**
 * Waits for the X server, then starts the driver as the desktop's user. It must not end in "serve",
 * or `DRIVER_PATTERN` finds the script itself.
 */
export const START_DRIVER_SCRIPT = `
display=\${DISPLAY:-:1}; display=\${display#*:}
n=0
until [ -S "/tmp/.X11-unix/X\${display%.*}" ]; do
  n=$((n + 1)); [ $n -gt 60 ] && { echo "The desktop did not come up." >&2; exit 1; }
  sleep 0.5
done
pgrep -f '${DRIVER_PATTERN}' >/dev/null && exit 0
as=
[ "$(id -u)" = 0 ] && id cua >/dev/null 2>&1 && as="setpriv --reuid=cua --regid=cua --init-groups"
setsid $as cua-driver serve >/dev/null 2>&1 </dev/null &
n=0
until cua-driver status >/dev/null 2>&1; do
  n=$((n + 1)); [ $n -gt 40 ] && { echo "cua-driver did not start in the desktop." >&2; exit 1; }
  sleep 0.25
done
exit 0`;

/**
 * Prints a picture of the screen in base64, at most \`$1\` pixels long, or in full size for 0. ffmpeg
 * works while the driver is stopped, so it goes first.
 */
export const CAPTURE_SCRIPT = `
if command -v ffmpeg >/dev/null; then
  scale=null
  [ "$1" -gt 0 ] && scale="scale='if(gt(iw,ih),min($1,iw),-2)':'if(gt(iw,ih),-2,min($1,ih))'"
  ffmpeg -loglevel error -probesize 32 -f x11grab -framerate 60 -i "\${DISPLAY:-:1}" -frames:v 1 \\
    -vf "$scale" -f image2pipe -c:v mjpeg -q:v 3 - | base64 | tr -d '\\n'
else
  out=/tmp/cua-preview-$$.png; trap 'rm -f "$out"' EXIT
  cua-driver call get_desktop_state '{}' --screenshot-out-file "$out" >/dev/null && base64 "$out" | tr -d '\\n'
fi`;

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
  // The image sets no locale, and without one a shell drops all but ASCII.
  args.push("--shm-size=2g", "-e", "LANG=C.UTF-8");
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
    return "Install Podman or Docker Desktop and start it.";
  }
  if (platform === "win32") {
    return "Install Podman Desktop or Docker Desktop and start it.";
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
