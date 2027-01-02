const ANSI_OSC_RE =
  /(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c\n]*(?:\x07|\x1b\\|\x9c)?/g;
const ANSI_CSI_RE = /(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]/g;
const ANSI_ESC_RE = /\x1b[ -/]*[0-~]/g;
const INLINE_CONTROL_RE = /[\x00-\x1f\x7f]+/g;

export function redactText(raw: string, maxLen = 200): string {
  const cleaned = raw
    .replace(ANSI_OSC_RE, "")
    .replace(ANSI_CSI_RE, "")
    .replace(ANSI_ESC_RE, "")
    .replace(INLINE_CONTROL_RE, " ")
    .replace(/\s+/g, " ")
    .trim();
  const redacted = cleaned
    .replace(/([a-z][a-z0-9+.-]*:\/\/)[^/\s@]+@/gi, "$1")
    .replace(
      /-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?(?:-----END [^-]*PRIVATE KEY-----|$)/gi,
      "[redacted]",
    )
    .replace(/\bBearer\s+[A-Za-z0-9._~+/=-]+/gi, "Bearer [redacted]")
    .replace(
      /\b(?:sk-ant-[A-Za-z0-9_-]{8,}|sk-[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9_]{16,}|github_pat_[A-Za-z0-9_]{16,}|glpat-[A-Za-z0-9_-]{12,}|xox[baprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16})\b/g,
      "[redacted]",
    )
    .replace(/\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*/g, "[redacted]")
    .replace(
      /\b([\w.-]*(?:password|passwd|token|secret|api[_-]?key|access[_-]?key|private[_-]?key|authorization|cookie|credentials?|prompt))["']?\s*[:=]\s*(?:"(?:[^"\\]|\\.)*"|'[^']*'|[^&\s,;]+)/gi,
      "$1=[redacted]",
    )
    .replace(/\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g, "[email redacted]");
  if (maxLen <= 0) return "";
  return redacted.length > maxLen
    ? `${redacted.slice(0, Math.max(0, maxLen - 3))}...`
    : redacted;
}
