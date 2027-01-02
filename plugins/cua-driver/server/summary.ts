import {
  CUA_SUMMARY_DESCRIPTION,
  type CuaStatus,
  type CuaTarget,
  type EffectiveTarget,
  type PrivateDesktopIsolation,
  type PrivateDesktopState,
  type TailRemoteMode,
  type TargetScope,
  type WorkspaceShareMode,
} from "../shared/contracts";

export const MAX_CUA_SUMMARY_BYTES = 8192;

const ALLOWED_TARGETS = new Set<CuaTarget>([
  "off",
  "auto",
  "this-computer",
  "private-desktop",
]);
const ALLOWED_EFFECTIVE_TARGETS = new Set<EffectiveTarget>([
  "off",
  "this-computer",
  "private-desktop",
  "unavailable",
]);
const ALLOWED_TARGET_SOURCES = new Set<TargetScope>(["agent", "workspace", "global"]);
const ALLOWED_RUNTIMES = new Set<"podman" | "docker">(["podman", "docker"]);
const ALLOWED_DESKTOP_STATES = new Set<PrivateDesktopState>([
  "not-installed",
  "runtime-stopped",
  "image-missing",
  "stopped",
  "running",
  "error",
]);
const ALLOWED_ISOLATIONS = new Set<PrivateDesktopIsolation>(["shared", "per-agent"]);
const ALLOWED_WORKSPACE_SHARES = new Set<WorkspaceShareMode>(["off", "ro", "rw"]);
const ALLOWED_TAILREMOTE_MODES = new Set<TailRemoteMode>(["tailscale", "direct"]);
const ALLOWED_PREREQ_IDS = new Set(["driver", "display", "permissions", "runtime", "image"]);
const ALLOWED_PREREQ_TARGETS = new Set(["this-computer", "private-desktop"]);
const ALLOWED_PREREQ_STATES = new Set(["warning", "missing", "blocked"]);

const SAFE_EXACT_TARGET_REASONS = new Set([
  "You have control. The agent waits until you hand it back.",
  "Nothing is ready. Start its own desktop or enable local control.",
  "Local control is off. Turn on Enable local control below.",
  "cua-driver binary not found on this host.",
  "Its own desktop is not running. Start it below.",
  "Start the Podman machine and check again.",
  "Start podman and check again.",
  "Start docker and check again.",
  "Download the desktop image first.",
  "Press Start desktop to launch the private Linux desktop container.",
]);

const ANSI_OSC_RE = /(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c\n]*(?:\x07|\x1b\\|\x9c)?/g;
const ANSI_CSI_RE = /(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]/g;
const ANSI_ESC_RE = /\x1b[ -/]*[0-~]/g;
const CONTROL_AND_BIDI_RE =
  /[\x00-\x1f\x7f-\x9f\u061c\u200b\u200e\u200f\u2028-\u202e\u2060-\u2069\ufeff]+/g;

const SECRET_OR_UNSAFE_ACTOR_RE =
  /(?:-----BEGIN|\b(?:Bearer|Basic)\s|\bsk-ant-|\bsk-[A-Za-z0-9_-]{8,}|\bgh[pousr]_|\bgithub_pat_|\bglpat-|\bxox[baprs]-|\bAKIA[0-9A-Z]{16}|\bAIza[0-9A-Za-z_-]{16,}|\beyJ[A-Za-z0-9_-]{6,}\.|:\/\/|@|[\\/~]|[;|&$`()<>{}:=?"']|\b(?:password|passwd|token|secret|api[_-]?key|authorization|cookie|credential|prompt|command|cmd|curl|wget|bash|sh|zsh|powershell)\b)/i;

const SAFE_ACTOR_LABEL_RE = /^[A-Za-z0-9][A-Za-z0-9 _.-]{0,47}$/;

export interface CuaSummaryPayload {
  version: 1;
  id: "cua-driver";
  description: string;
  status: "ok" | "unavailable";
  dataAt: string | null;
  summary?: Record<string, unknown>;
  warnings?: string[];
  reason?: string;
}

function normalizeIsoTimestamp(value: string | null | undefined): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed) return null;
  const ms = Date.parse(trimmed);
  return Number.isFinite(ms) ? new Date(ms).toISOString() : null;
}

/**
 * Maps resolution reasons to static safe messages so raw CLI stderr, custom socket
 * paths, container names, or setup commands never leak via manager.summary.
 */
export function safeTargetReason(status: CuaStatus): string | null {
  const raw = status.resolution.reason;
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;

  if (SAFE_EXACT_TARGET_REASONS.has(trimmed)) {
    return trimmed;
  }
  if (/^cua-driver binary not found/i.test(trimmed)) {
    return "cua-driver binary not found on this host.";
  }
  if (/^Custom cua-driver socket .* is not reachable\.$/i.test(trimmed)) {
    return "Custom cua-driver socket is not reachable.";
  }
  if (status.resolution.requested === "this-computer") {
    return "Local cua-driver is unavailable.";
  }
  if (status.resolution.requested === "private-desktop") {
    return "Private desktop is unavailable.";
  }
  return "Configured Computer Use target is unavailable.";
}

/**
 * Permits only short, benign display labels/account IDs and redacts any value
 * carrying credentials, API keys, emails, paths, commands, or prompt text.
 */
export function sanitizeTakeoverActor(raw: string | null | undefined): string | null {
  if (typeof raw !== "string") return null;
  const cleaned = raw
    .replace(ANSI_OSC_RE, "")
    .replace(ANSI_CSI_RE, "")
    .replace(ANSI_ESC_RE, "")
    .replace(CONTROL_AND_BIDI_RE, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!cleaned) return null;
  if (SECRET_OR_UNSAFE_ACTOR_RE.test(cleaned)) return "[redacted]";
  if (!SAFE_ACTOR_LABEL_RE.test(cleaned)) return "[redacted]";
  if (cleaned.split(" ").length > 3) return "[redacted]";
  return cleaned;
}

export function buildCuaUnavailableSummary(): CuaSummaryPayload {
  return {
    version: 1,
    id: "cua-driver",
    description: CUA_SUMMARY_DESCRIPTION,
    status: "unavailable",
    dataAt: null,
    reason: "Computer Use status unavailable.",
  };
}

export function buildCuaSummary(status: CuaStatus): CuaSummaryPayload {
  const defaultTarget = ALLOWED_TARGETS.has(status.config.defaultTarget)
    ? status.config.defaultTarget
    : "off";
  const effectiveTarget = ALLOWED_EFFECTIVE_TARGETS.has(status.resolution.effective)
    ? status.resolution.effective
    : "unavailable";
  const targetSource = ALLOWED_TARGET_SOURCES.has(status.resolution.source)
    ? status.resolution.source
    : "global";
  const privateDesktopRuntime =
    status.privateDesktop.runtime && ALLOWED_RUNTIMES.has(status.privateDesktop.runtime)
      ? status.privateDesktop.runtime
      : null;
  const privateDesktopState = ALLOWED_DESKTOP_STATES.has(status.privateDesktop.state)
    ? status.privateDesktop.state
    : "error";
  const privateDesktopIsolation = ALLOWED_ISOLATIONS.has(status.privateDesktop.isolation)
    ? status.privateDesktop.isolation
    : "shared";
  const privateDesktopWorkspaceShare = ALLOWED_WORKSPACE_SHARES.has(
    status.privateDesktop.workspaceShare,
  )
    ? status.privateDesktop.workspaceShare
    : "off";
  const tailremoteMode =
    status.tailremote?.mode && ALLOWED_TAILREMOTE_MODES.has(status.tailremote.mode)
      ? status.tailremote.mode
      : null;

  const prerequisitesMissing = (status.prerequisites ?? [])
    .filter(
      (p) =>
        p.state !== "ok" &&
        ALLOWED_PREREQ_IDS.has(p.id) &&
        ALLOWED_PREREQ_TARGETS.has(p.target) &&
        ALLOWED_PREREQ_STATES.has(p.state),
    )
    .slice(0, 10)
    .map((p) => ({
      id: p.id,
      target: p.target,
      state: p.state,
    }));

  const takeoverPaused = status.takeover.paused === true;

  const buildPayload = (
    prereqs: typeof prerequisitesMissing,
  ): CuaSummaryPayload => ({
    version: 1,
    id: "cua-driver",
    description: CUA_SUMMARY_DESCRIPTION,
    status: "ok",
    dataAt: normalizeIsoTimestamp(status.updatedAt) ?? new Date().toISOString(),
    summary: {
      liveDriverChecked: true,
      defaultTarget,
      effectiveTarget,
      targetSource,
      targetReady: status.resolution.ready === true,
      targetReason: safeTargetReason(status),
      localControlEnabled: status.config.localControlEnabled === true,
      localAvailable: status.local.available === true,
      localRunning: status.local.running === true,
      localDoctorOk: typeof status.local.doctorOk === "boolean" ? status.local.doctorOk : null,
      usingCustomBinary:
        typeof status.config.customBinaryPath === "string" &&
        status.config.customBinaryPath.trim().length > 0,
      usingCustomSocket: status.local.usingCustomSocket === true,
      privateDesktopRuntime,
      privateDesktopRuntimeReady: status.privateDesktop.runtimeReady === true,
      privateDesktopImageReady: status.privateDesktop.imageReady === true,
      privateDesktopState,
      privateDesktopIsolation,
      privateDesktopWorkspaceShare,
      takeoverPaused,
      takeoverPausedAt: takeoverPaused ? normalizeIsoTimestamp(status.takeover.pausedAt) : null,
      takeoverPausedBy: takeoverPaused ? sanitizeTakeoverActor(status.takeover.pausedBy) : null,
      tailremoteSupported: status.tailremote?.supported === true,
      tailremoteInstalled: status.tailremote?.installed === true,
      tailremoteRunning: status.tailremote?.running === true,
      tailremoteMode,
      hintCount: Array.isArray(status.hints) ? status.hints.length : 0,
      prerequisitesMissing: prereqs,
    },
  });

  let payload = buildPayload(prerequisitesMissing);
  for (let count = prerequisitesMissing.length - 1; count >= 0; count -= 1) {
    if (Buffer.byteLength(JSON.stringify(payload), "utf8") < MAX_CUA_SUMMARY_BYTES) {
      return payload;
    }
    payload = buildPayload(prerequisitesMissing.slice(0, count));
  }

  return payload;
}
