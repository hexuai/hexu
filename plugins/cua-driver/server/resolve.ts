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
      reason: "You have control. The agent waits until you hand it back.",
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
        "Nothing is ready. Start its own desktop or enable local control.",
    };
  }

  if (requested === "this-computer") {
    if (!state.config.localControlEnabled) {
      return {
        ...base,
        effective: "unavailable",
        ready: false,
        reason: "Local control is off. Turn on Enable local control below.",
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
        "Its own desktop is not running. Start it below.",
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
      `Computer use: **This computer** (${modeNote}) through the \`cua\` MCP server.`,
      "You share the user's real screen and apps: avoid disturbing unrelated windows, inspect state before clicking, and stop immediately if the user takes control.",
    ].join(" ");
  }

  if (resolution.ready && resolution.effective === "private-desktop") {
    const shareNote =
      privateDesktop.workspaceShare === "rw"
        ? "Workspace folder: read-write at /workspace."
        : privateDesktop.workspaceShare === "ro"
          ? "Workspace folder: read-only at /workspace."
          : "No host folders are mounted.";
    return [
      `Computer use: **Its own desktop** (isolated ${privateDesktop.isolation} Linux container \`${privateDesktop.containerName}\`) through the \`cua\` MCP server.`,
      `${shareNote} Your actions do not touch the user's screen.`,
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
    return `Computer use is pinned to **${label}**, now unavailable: ${reason} Do not assume computer-use tools are active; tell the user how to enable or start it in the Computer Use panel.`;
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

export function allowsSessionOpenCua(request: PluginSessionOpenRequest): boolean {
  return request.purpose === "interactive"
    && request.capabilities.mcpServers
    && request.metadata?.["cua-driver.enabled"] !== false;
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
  if (!allowsSessionOpenCua(request)) return undefined;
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
    hints.push("You have control. Hand it back to let the agent go on.");
  }
  if (!local.available && !local.usingCustomSocket) {
    hints.push("Install Cua Driver to use this computer.");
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
