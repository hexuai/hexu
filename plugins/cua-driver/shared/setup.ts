// What computer use needs on a host, and the command that supplies it. `hexu doctor` imports this file
// as well, so it must stay free of imports.

/** Full name, because Podman looks up short names only where it is configured to. */
export const DESKTOP_IMAGE = "docker.io/trycua/xfce-cua:latest";

export type PrerequisiteTarget = "this-computer" | "private-desktop";

export interface Prerequisite {
  id: "driver" | "display" | "permissions" | "runtime" | "image";
  target: PrerequisiteTarget;
  label: string;
  /** `blocked`: cannot be checked or fixed before an earlier prerequisite of the same target. */
  state: "ok" | "warning" | "missing" | "blocked";
  detail: string;
  /** Shell command that fixes it on the daemon host. */
  command: string | null;
  /** Control action of the plugin that fixes it. */
  action: "pull_image" | null;
}

export interface SetupFacts {
  platform: string;
  /** The first of `packageManagers` that the host has. */
  packageManager: string | null;
  driverVersion: string | null;
  driverInstalled: boolean;
  displayServer: string | null;
  /** macOS only; null when not checked. */
  permissions: { accessibility: string; screenRecording: string } | null;
  runtime: "podman" | "docker" | null;
  runtimeReady: boolean;
  runtimeError: string | null;
  image: string;
  imageReady: boolean;
}

export const packageManagers = ["pacman", "apt-get", "dnf", "zypper", "apk"];

export function driverInstallCommand(platform: string): string {
  return platform === "win32"
    ? "irm https://cua.ai/driver/install.ps1 | iex"
    : '/bin/bash -c "$(curl -fsSL https://cua.ai/driver/install.sh)"';
}

function runtimeInstallCommand(platform: string, packageManager: string | null): string | null {
  if (platform === "darwin") return "brew install podman && podman machine init && podman machine start";
  if (platform === "win32") return "winget install -e --id RedHat.Podman-Desktop";
  switch (packageManager) {
    case "pacman":
      return "sudo pacman -S podman";
    case "apt-get":
      return "sudo apt-get install -y podman";
    case "dnf":
      return "sudo dnf install -y podman";
    case "zypper":
      return "sudo zypper install -y podman";
    case "apk":
      return "sudo apk add podman";
    default:
      return null;
  }
}

function runtimeStart(facts: SetupFacts): { detail: string; command: string | null } {
  const { platform, runtime } = facts;
  if (runtime === "podman") {
    if (platform === "linux") {
      return { detail: "Podman is installed but reports an error.", command: "podman info" };
    }
    return { detail: "Podman is installed but its machine is stopped.", command: "podman machine start" };
  }
  if (platform === "linux") {
    if (/permission denied/i.test(facts.runtimeError ?? "")) {
      return {
        detail: "Docker refuses this user. After the command, log out and in again and restart the daemon. Members of the docker group have root access to this host.",
        command: "sudo usermod -aG docker \"$USER\"",
      };
    }
    return { detail: "Docker is installed but not running.", command: "sudo systemctl enable --now docker" };
  }
  if (platform === "darwin") {
    return { detail: "Docker is installed but not running.", command: "open -a Docker" };
  }
  return { detail: "Docker is installed but not running. Start Docker Desktop.", command: null };
}

export function prerequisites(facts: SetupFacts): Prerequisite[] {
  const list: Prerequisite[] = [];
  list.push({
    id: "driver",
    target: "this-computer",
    label: "Cua Driver",
    state: facts.driverInstalled ? "ok" : "missing",
    detail: facts.driverInstalled
      ? facts.driverVersion
        ? `Version ${facts.driverVersion}`
        : "Installed"
      : "Controls the mouse, keyboard and screen of this computer.",
    command: facts.driverInstalled ? null : driverInstallCommand(facts.platform),
    action: null,
  });

  if (facts.platform === "darwin") {
    const missing = [
      facts.permissions?.accessibility === "granted" ? null : "Accessibility",
      facts.permissions?.screenRecording === "granted" ? null : "Screen Recording",
    ].filter((name) => name !== null);
    const known = facts.driverInstalled && facts.permissions !== null;
    list.push({
      id: "permissions",
      target: "this-computer",
      label: "macOS permissions",
      state: !known ? "blocked" : missing.length ? "missing" : "ok",
      detail: !known
        ? "Checked once Cua Driver is installed."
        : missing.length
          ? `Grant ${missing.join(" and ")} in System Settings, Privacy & Security.`
          : "Accessibility and Screen Recording granted",
      command: known && missing.length ? "cua-driver permissions grant" : null,
      action: null,
    });
  } else if (facts.platform === "win32") {
    list.push({
      id: "permissions",
      target: "this-computer",
      label: "Screen and input access",
      state: "ok",
      detail: "Windows asks for no extra permission.",
      command: null,
      action: null,
    });
  } else {
    list.push({
      id: "display",
      target: "this-computer",
      label: "Graphical session",
      state: facts.displayServer ? "ok" : "missing",
      detail: facts.displayServer ?? "The daemon sees no X11 or Wayland session. Its own desktop works without one.",
      command: null,
      action: null,
    });
  }

  const start = facts.runtime && !facts.runtimeReady ? runtimeStart(facts) : null;
  list.push({
    id: "runtime",
    target: "private-desktop",
    label: "Podman or Docker",
    state: facts.runtime === null ? "missing" : facts.runtimeReady ? "ok" : "warning",
    detail: start
      ? start.detail
      : facts.runtime === null
        ? "Runs the desktop in a container. Install either one."
        : facts.runtime === "podman"
          ? "Podman is running"
          : "Docker is running",
    command: start
      ? start.command
      : facts.runtime === null
        ? runtimeInstallCommand(facts.platform, facts.packageManager)
        : null,
    action: null,
  });
  const pull = facts.runtimeReady && !facts.imageReady;
  list.push({
    id: "image",
    target: "private-desktop",
    label: "Desktop image",
    state: !facts.runtimeReady ? "blocked" : facts.imageReady ? "ok" : "missing",
    detail: !facts.runtimeReady
      ? "Checked once Podman or Docker is running."
      : facts.imageReady
        ? facts.image
        : `${facts.image} is not downloaded yet.${facts.image === DESKTOP_IMAGE ? " About 500 MB." : ""}`,
    command: pull ? `${facts.runtime} pull ${facts.image}` : null,
    action: pull ? "pull_image" : null,
  });
  return list;
}
