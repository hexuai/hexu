import type { PluginSessionOpenRequest } from "@getpaseo/plugin/server";
import type { McpStdioServerConfig } from "@getpaseo/protocol/agent-types";
import type {
  LocalDriverStatus,
  PrivateDesktopStatus,
  TargetResolution,
  TargetScope,
} from "../shared/contracts";
import { buildLocalMcpServer, type CuaManifest } from "./driver";
import { buildContainerMcpServer } from "./private-desktop";
import type { PersistedCuaState } from "./store";

export interface ResolveInput {
  state: PersistedCuaState;
  agentId?: string | null;
  workspaceId?: string | null;
  local: LocalDriverStatus;
  privateDesktop: PrivateDesktopStatus;
}

export function resolveTarget(input: ResolveInput): TargetResolution {
  const { state, agentId, workspaceId, local, privateDesktop } = input;
  const agentOverride = agentId ? state.agentTargets[agentId] ?? null : null;
  const workspaceDefault = workspaceId ? state.workspaceTargets[workspaceId] ?? null : null;
  const globalDefault = state.config.defaultTarget;

  let requested = globalDefault;
  let source: TargetScope = "global";
  if (workspaceDefault !== null) {
    requested = workspaceDefault;
    source = "workspace";
  }
  if (agentOverride !== null) {
    requested = agentOverride;
    source = "agent";
  }

  const base = {
    requested,
    source,
    agentOverride,
    workspaceDefault,
    globalDefault,
  };

  if (requested === "off") {
    return {
      ...base,
      effective: "off",
      ready: true,
      reason: null,
    };
  }

  if (state.takeover.paused) {
    return {
      ...base,
      effective: "unavailable",
      ready: false,
      reason: "User has taken control (CUA input is paused).",
    };
  }

  const localAvailable =
    state.config.localControlEnabled &&
    (local.available || local.usingCustomSocket);
  const privateReady = privateDesktop.state === "running" && privateDesktop.runtime !== null;

  if (requested === "auto") {
    if (privateReady) {
      return {
        ...base,
        effective: "private-desktop",
        ready: true,
        reason: null,
      };
    }
    if (localAvailable) {
      return {
        ...base,
        effective: "this-computer",
        ready: true,
        reason: null,
      };
    }
    return {
      ...base,
      effective: "unavailable",
      ready: false,
      reason:
        "No computer target is ready. Start Private Desktop or enable local control in the CUA panel.",
    };
  }

  if (requested === "this-computer") {
    if (!state.config.localControlEnabled) {
      return {
        ...base,
        effective: "unavailable",
        ready: false,
        reason: "Local control is disabled. Turn on Enable local control in the CUA panel.",
      };
    }
    if (!local.available && !local.usingCustomSocket) {
      return {
        ...base,
        effective: "unavailable",
        ready: false,
        reason:
          local.error ??
          "cua-driver binary not found on this host.",
      };
    }
    if (local.usingCustomSocket && !local.running) {
      return {
        ...base,
        effective: "unavailable",
        ready: false,
        reason: `Custom cua-driver socket ${local.socketPath} is not reachable.`,
      };
    }
    return {
      ...base,
      effective: "this-computer",
      ready: true,
      reason: null,
    };
  }

  // requested === "private-desktop"
  if (!privateReady) {
    return {
      ...base,
      effective: "unavailable",
      ready: false,
      reason:
        privateDesktop.error ??
        privateDesktop.setupHint ??
        "Private desktop is not running. Start it in the CUA panel.",
    };
  }
  return {
    ...base,
    effective: "private-desktop",
    ready: true,
    reason: null,
  };
}

export function buildGuidancePrompt(input: {
  resolution: TargetResolution;
  local: LocalDriverStatus;
  privateDesktop: PrivateDesktopStatus;
}): string | null {
  const { resolution, local, privateDesktop } = input;
  if (resolution.requested === "off") return null;

  if (resolution.ready && resolution.effective === "this-computer") {
    const modeNote = local.usingCustomSocket
      ? `via custom socket ${local.socketPath}`
      : "on the user's local desktop";
    return [
      `Computer use (CUA) is enabled for **This computer** (${modeNote}) through the \`cua\` MCP server.`,
      "You are sharing the user's real screen and apps: avoid disturbing unrelated windows, inspect state before clicking, and stop immediately if the user takes control.",
    ].join(" ");
  }

  if (resolution.ready && resolution.effective === "private-desktop") {
    const shareNote =
      privateDesktop.workspaceShare === "rw"
        ? "The workspace folder is mounted read-write at /workspace."
        : privateDesktop.workspaceShare === "ro"
          ? "The workspace folder is mounted read-only at /workspace."
          : "No host workspace folders are mounted.";
    return [
      `Computer use (CUA) is enabled for **Its own desktop** (isolated ${privateDesktop.isolation} Linux desktop container \`${privateDesktop.containerName}\`) through the \`cua\` MCP server.`,
      `${shareNote} Your desktop actions do not touch the user's own screen.`,
    ].join(" ");
  }

  // Pinned target unavailable or paused: warn explicitly without silently falling back.
  if (
    resolution.requested === "this-computer" ||
    resolution.requested === "private-desktop"
  ) {
    const label =
      resolution.requested === "this-computer"
        ? "This computer"
        : "Its own desktop";
    const reason = resolution.reason ?? "The configured target is not ready.";
    return `Computer use (CUA) is pinned to **${label}**, which is currently unavailable: ${reason} Do not assume computer-use tools are active; tell the user how to enable or start it in the CUA panel.`;
  }

  return null;
}

export function buildMcpServerForResolution(input: {
  state: PersistedCuaState;
  resolution: TargetResolution;
  local: LocalDriverStatus;
  manifest: CuaManifest | null;
  privateDesktop: PrivateDesktopStatus;
}): McpStdioServerConfig | null {
  const { state, resolution, local, manifest, privateDesktop } = input;
  if (!resolution.ready || state.takeover.paused) return null;

  if (resolution.effective === "this-computer") {
    const binary = local.binaryPath ?? manifest?.mcpInvocation?.command;
    if (!binary) return null;
    return buildLocalMcpServer(state.config, binary, local.socketPath, manifest);
  }

  if (resolution.effective === "private-desktop" && privateDesktop.runtime) {
    return buildContainerMcpServer(
      privateDesktop.runtime,
      privateDesktop.containerName,
    );
  }

  return null;
}

export function applySessionOpenCua(input: {
  request: PluginSessionOpenRequest;
  state: PersistedCuaState;
  resolution: TargetResolution;
  local: LocalDriverStatus;
  manifest: CuaManifest | null;
  privateDesktop: PrivateDesktopStatus;
}): PluginSessionOpenRequest | undefined {
  const { request, state, resolution, local, manifest, privateDesktop } = input;
  if (request.purpose !== "interactive") return undefined;
  if (!request.capabilities.mcpServers) return undefined;
  if (resolution.requested === "off") return undefined;

  const mcpServer = buildMcpServerForResolution({
    state,
    resolution,
    local,
    manifest,
    privateDesktop,
  });
  const guidance = request.capabilities.appendSystemPrompt
    ? buildGuidancePrompt({ resolution, local, privateDesktop })
    : null;

  if (!mcpServer && !guidance) return undefined;

  return {
    ...request,
    mcpServers: mcpServer
      ? { ...request.mcpServers, cua: mcpServer }
      : request.mcpServers,
    appendSystemPrompt: guidance
      ? [...(request.appendSystemPrompt ?? []), guidance]
      : request.appendSystemPrompt,
  };
}

export function buildStatusHints(input: {
  state: PersistedCuaState;
  resolution: TargetResolution;
  local: LocalDriverStatus;
  privateDesktop: PrivateDesktopStatus;
}): string[] {
  const hints: string[] = [];
  const { state, resolution, local, privateDesktop } = input;

  if (state.takeover.paused) {
    hints.push("Control is paused. Click Hand back to allow agent screen actions again.");
  }
  if (!local.available && !local.usingCustomSocket) {
    hints.push("Install cua-driver (`npm i -g @trycua/cua-driver` or place `cua-driver` in `~/.local/bin`).");
  } else if (local.permissions.actionHint) {
    hints.push(local.permissions.actionHint);
  }
  if (privateDesktop.setupHint && privateDesktop.state !== "running") {
    hints.push(privateDesktop.setupHint);
  }
  if (!resolution.ready && resolution.reason && !hints.includes(resolution.reason)) {
    hints.push(resolution.reason);
  }
  return hints;
}
