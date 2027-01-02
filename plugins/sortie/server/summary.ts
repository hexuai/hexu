import { SORTIE_SUMMARY_DESCRIPTION, type Failure, type Snapshot } from "../shared/contracts";

export const MAX_SORTIE_SUMMARY_BYTES = 8192;

const MAX_TALLY_ENTRIES = 12;
const MAX_PREVIEW_SESSIONS = 10;
const SESSION_ID_RE = /^(?:[0-9]{4})?[0-9]{4}-[0-9]{6}$/;
const SKIPPED_WARNING_RE = /^Skipped (\d+) invalid or duplicate session records\.$/;

const ALLOWED_MACHINE_STATES = new Set([
  "running",
  "stopped",
  "refused",
  "finished",
  "failed",
  "unknown",
]);

const ANSI_OSC_RE = /(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c\n]*(?:\x07|\x1b\\|\x9c)?/g;
const ANSI_CSI_RE = /(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]/g;
const ANSI_ESC_RE = /\x1b[ -/]*[0-~]/g;
const CONTROL_AND_BIDI_RE =
  /[\x00-\x1f\x7f-\x9f\u061c\u200b\u200e\u200f\u2028-\u202e\u2060-\u2069\ufeff]+/g;

export interface SortieLoadResult {
  pending: boolean;
  snapshot: Snapshot | null;
  error: Failure | null;
}

export interface SortieSummaryPayload {
  version: 1;
  id: "sortie";
  description: string;
  status: "ok" | "unavailable";
  dataAt: string | null;
  summary?: Record<string, unknown>;
  warnings?: string[];
  reason?: string;
}

/**
 * Strictly scrubs untrusted metadata strings plugin-locally so direct non-Manager
 * RPC callers never receive tokens, credentials, private paths, or raw commands.
 */
export function scrubSummaryText(raw: string, maxLen = 80): string {
  const cleaned = raw
    .replace(ANSI_OSC_RE, "")
    .replace(ANSI_CSI_RE, "")
    .replace(ANSI_ESC_RE, "")
    .replace(CONTROL_AND_BIDI_RE, " ")
    .replace(/\s+/g, " ")
    .trim();

  if (!cleaned) return "";

  const redacted = cleaned
    .replace(
      /-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?(?:-----END [^-]*PRIVATE KEY-----|$)/gi,
      "[redacted]",
    )
    .replace(/([a-z][a-z0-9+.-]*:\/\/)[^/\s@]+@/gi, "$1[redacted]@")
    .replace(/([?&](?:token|key|api[_-]?key|secret|password|passwd|auth|access[_-]?token)=)[^&#\s]+/gi, "$1[redacted]")
    .replace(/\b(?:Bearer|Basic)\s+[A-Za-z0-9._~+/=-]+/gi, "[redacted]")
    .replace(
      /\b(?:sk-ant-[A-Za-z0-9_-]{8,}|sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9_]{12,}|github_pat_[A-Za-z0-9_]{12,}|glpat-[A-Za-z0-9_-]{8,}|xox[baprs]-[A-Za-z0-9-]{8,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{20,})\b/g,
      "[redacted]",
    )
    .replace(/\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*/g, "[redacted]")
    .replace(
      /\b([\w.-]*(?:password|passwd|token|secret|api[_-]?key|access[_-]?key|private[_-]?key|authorization|cookie|credentials?|prompt|command|cmd))["']?\s*[:=]\s*(?:"(?:[^"\\]|\\.)*"|'[^']*'|[^&\s,;]+)/gi,
      "$1=[redacted]",
    )
    .replace(/\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g, "[redacted]")
    .replace(/\$\([^)]*\)/g, "[redacted]")
    .replace(/`[^`]*`/g, "[redacted]")
    .replace(
      /(?:^|(?<=[\s"'=:(]))\/(?:home|Users|root|etc|var|tmp|private|mnt|run|opt|srv|Volumes|proc|sys)(?:\/[^\s"'<>|;:,)]*)+/g,
      "[path]",
    )
    .replace(/(?:^|(?<=[\s"'=:(]))~(?:\/[^\s"'<>|;:,)]+)+/g, "[path]")
    .replace(/\b[A-Za-z]:\\(?:[^\s"'<>|;:,)]+\\?)+/g, "[path]")
    .replace(/\b(?:curl|wget|bash|sh|zsh|powershell|pwsh|cmd\.exe)\b\s+.*/gi, "[redacted]");

  if (redacted.length <= maxLen) return redacted;
  return maxLen <= 3 ? redacted.slice(0, maxLen) : `${redacted.slice(0, maxLen - 3)}...`;
}

function normalizeIsoTimestamp(value: string | null | undefined): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed) return null;
  const ms = Date.parse(trimmed);
  return Number.isFinite(ms) ? new Date(ms).toISOString() : null;
}

function safeUnavailableReason(errorSummary: string | null | undefined, pending: boolean): string {
  if (typeof errorSummary === "string" && errorSummary.length > 0) {
    if (/was not found/i.test(errorSummary)) {
      return "Sortie CLI was not found on this host.";
    }
    if (/not allowed to run/i.test(errorSummary)) {
      return "Permission denied running Sortie CLI.";
    }
    if (/more data than the plugin/i.test(errorSummary)) {
      return "Sortie CLI output exceeded plugin size limits.";
    }
    if (/did not finish within/i.test(errorSummary)) {
      return "Sortie CLI timed out while listing sessions.";
    }
    if (/cannot read/i.test(errorSummary)) {
      return "Sortie CLI returned an unreadable session list.";
    }
    if (/could not list sessions/i.test(errorSummary)) {
      return "Sortie CLI failed to list sessions.";
    }
    return "Sortie session summary unavailable.";
  }
  return pending ? "Sortie session refresh is still running." : "No Sortie snapshot available.";
}

function safeSnapshotWarnings(rawWarning: string): { warningCount: number; warnings: string[] } {
  const lines = rawWarning
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  if (lines.length === 0) return { warningCount: 0, warnings: [] };

  const warnings: string[] = [];
  let cliWarningCount = 0;

  for (const line of lines) {
    const skipped = SKIPPED_WARNING_RE.exec(line);
    if (skipped) {
      warnings.push(`Skipped ${skipped[1]} invalid or duplicate session records.`);
    } else {
      cliWarningCount += 1;
    }
  }

  if (cliWarningCount > 0) {
    warnings.push(
      `Sortie CLI reported ${cliWarningCount} warning(s) while listing sessions.`,
    );
  }

  return {
    warningCount: lines.length,
    warnings: warnings.slice(0, 3),
  };
}

function safeMachineState(value: string): string {
  const normalized = value.trim().toLowerCase();
  if (!normalized) return "unknown";
  return ALLOWED_MACHINE_STATES.has(normalized) ? normalized : "unrecognized";
}

function tally(values: readonly string[]): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const raw of values) {
    const key = scrubSummaryText(raw, 40) || "unknown";
    counts[key] = (counts[key] ?? 0) + 1;
  }
  return Object.fromEntries(
    Object.entries(counts)
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, MAX_TALLY_ENTRIES),
  );
}

export function buildSortieUnavailableSummary(reason = "Sortie session summary unavailable."): SortieSummaryPayload {
  return {
    version: 1,
    id: "sortie",
    description: SORTIE_SUMMARY_DESCRIPTION,
    status: "unavailable",
    dataAt: null,
    reason,
  };
}

export function buildSortieSummary(result: SortieLoadResult): SortieSummaryPayload {
  if (result.error) {
    return {
      version: 1,
      id: "sortie",
      description: SORTIE_SUMMARY_DESCRIPTION,
      status: "unavailable",
      dataAt: normalizeIsoTimestamp(result.snapshot?.updatedAt),
      reason: safeUnavailableReason(result.error.summary, result.pending),
    };
  }

  if (!result.snapshot) {
    return {
      version: 1,
      id: "sortie",
      description: SORTIE_SUMMARY_DESCRIPTION,
      status: "unavailable",
      dataAt: null,
      reason: safeUnavailableReason(null, result.pending),
    };
  }

  const sessions = result.snapshot.sessions;
  const { warningCount, warnings } = safeSnapshotWarnings(result.snapshot.warning);
  const machines = tally(sessions.map((s) => safeMachineState(s.machine)));
  const backends = tally(sessions.map((s) => s.backend));
  const profiles = tally(sessions.map((s) => s.profile));

  const previewSessions = sessions.slice(0, MAX_PREVIEW_SESSIONS).map((s) => ({
    id: SESSION_ID_RE.test(s.id) ? s.id : "",
    name: scrubSummaryText(s.name, 64),
    machine: safeMachineState(s.machine),
    backend: scrubSummaryText(s.backend, 40) || "unknown",
    profile: scrubSummaryText(s.profile, 40) || "unknown",
    branch: scrubSummaryText(s.branch, 64),
    created: normalizeIsoTimestamp(s.created) ?? "",
  }));

  const buildPayload = (
    includedSessions: typeof previewSessions,
  ): SortieSummaryPayload => ({
    version: 1,
    id: "sortie",
    description: SORTIE_SUMMARY_DESCRIPTION,
    status: "ok",
    dataAt: normalizeIsoTimestamp(result.snapshot!.updatedAt),
    summary: {
      available: true,
      sessionCount: sessions.length,
      pending: result.pending,
      machines,
      backends,
      profiles,
      warningCount,
      sessions: includedSessions,
    },
    ...(warnings.length > 0 ? { warnings } : {}),
  });

  let payload = buildPayload(previewSessions);
  for (let count = previewSessions.length - 1; count >= 0; count -= 1) {
    if (Buffer.byteLength(JSON.stringify(payload), "utf8") < MAX_SORTIE_SUMMARY_BYTES) {
      return payload;
    }
    payload = buildPayload(previewSessions.slice(0, count));
  }

  return payload;
}
