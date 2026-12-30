import { createHash } from "node:crypto";
import type { McpStdioServerConfig } from "@getpaseo/protocol/agent-types";
import type { PrivateDesktopIsolation, WorkspaceShareMode } from "../shared/contracts";

export type ContainerRuntime = "podman" | "docker";

/** Command line of the driver daemon, but not of the `cua-driver mcp` process of an agent. */
export const DRIVER_PATTERN = "cua-driver.* serve$";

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
if [ "$(id -u)" = 0 ] && id cua >/dev/null 2>&1; then
  as="setpriv --reuid=cua --regid=cua --init-groups"
  export HOME=/home/cua
  mkdir -p /home/cua/.cua-driver /home/cua/.cache/cua-driver
  rm -f /home/cua/.cache/cua-driver/cua-driver.sock
  chown -R cua:cua /home/cua/.cua-driver /home/cua/.cache/cua-driver
else
  rm -f "\${HOME:-/home/cua}/.cache/cua-driver/cua-driver.sock"
fi
$as cua-driver telemetry disable >/dev/null 2>&1 || true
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
  shmDir?: string | null;
  driDevice?: boolean;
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
  if (input.shmDir?.trim()) {
    args.push("-v", `${input.shmDir.trim()}:/run/paseo-cua-shm:rw`);
  }
  if (input.driDevice) {
    args.push("--device", "/dev/dri");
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
