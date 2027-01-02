import type { PluginServerContext } from "@getpaseo/plugin/server";
import { classifyRisk } from "./server/risk";
import {
  APPROVAL_ADVISOR_SUMMARY_DESCRIPTION,
  listApprovals,
  managerSummary,
} from "./shared/contracts";

const ANSI_OSC_RE = /(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c\n]*(?:\x07|\x1b\\|\x9c)?/g;
const ANSI_CSI_RE = /(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]/g;
const ANSI_ESC_RE = /\x1b[ -/]*[0-~]/g;
const INLINE_CONTROL_RE = /[\x00-\x1f\x7f]+/g;

const MAX_SCAN_AGENTS = 200;
const MAX_REFRESH_FALLBACKS = 10;
const MAX_SUMMARY_AGENTS = 10;
const MAX_ANNOTATIONS_PER_AGENT = 5;

function redactText(raw: string, maxLen = 200): string {
  const cleaned = raw
    .replace(ANSI_OSC_RE, "")
    .replace(ANSI_CSI_RE, "")
    .replace(ANSI_ESC_RE, "")
    .replace(INLINE_CONTROL_RE, " ")
    .replace(/\s+/g, " ")
    .trim();
  const redacted = cleaned
    .replace(/([a-z][a-z0-9+.-]*:\/\/)[^/\s@]+@/gi, "$1")
    .replace(/-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?(?:-----END [^-]*PRIVATE KEY-----|$)/gi, "[redacted]")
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
  return redacted.length > maxLen ? `${redacted.slice(0, Math.max(0, maxLen - 3))}...` : redacted;
}

interface PendingPermissionLike {
  id?: unknown;
  kind?: string;
  detail?: { type: string };
  mcp?: unknown;
}

interface AgentRecordLike {
  id?: unknown;
  attentionReason?: unknown;
  pendingPermissions?: unknown;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function extractAgentRecord(entry: unknown): AgentRecordLike | null {
  const record = asRecord(entry);
  if (!record) return null;
  const nested = asRecord(record.agent);
  return (nested ?? record) as AgentRecordLike;
}

export default function contribute(server: PluginServerContext) {
  const disposeList = server.handle(listApprovals, async ({ agentId }, context) => {
    const snapshot = await context.paseo.agents.ref(agentId).refresh();
    const pending = snapshot?.agent.pendingPermissions;
    return {
      available: Array.isArray(pending),
      annotations: (pending ?? []).flatMap((request) => {
        const annotation = classifyRisk(request);
        return annotation ? [{ requestId: request.id, ...annotation }] : [];
      }),
    };
  });

  const disposeSummary = server.handle(managerSummary, async (_input, context) => {
    const agentsApi = context?.paseo?.agents;
    if (typeof agentsApi?.list !== "function") {
      return {
        version: 1 as const,
        id: "approval-advisor" as const,
        description: APPROVAL_ADVISOR_SUMMARY_DESCRIPTION,
        status: "unavailable" as const,
        dataAt: null,
        reason: "Daemon agent list API is unavailable.",
      };
    }

    try {
      const listed = await agentsApi.list({ page: { limit: MAX_SCAN_AGENTS } });
      const entries = Array.isArray(listed?.entries) ? listed.entries : [];
      const byRisk = { elevated: 0, review: 0, unknown: 0 };
      let pendingApprovalCount = 0;
      let pendingQuestionCount = 0;
      let fallbackRefreshes = 0;
      let skippedFallbackCount = 0;

      const agentSummaries: Array<{
        agentId: string;
        pendingCount: number;
        byRisk: { elevated: number; review: number; unknown: number };
        annotations: Array<{ requestId: string; risk: "elevated" | "review" | "unknown"; reason: string }>;
      }> = [];

      for (const entry of entries) {
        const agent = extractAgentRecord(entry);
        if (!agent) continue;

        let pending: unknown[] | null = Array.isArray(agent.pendingPermissions)
          ? agent.pendingPermissions
          : null;

        if (
          pending === null &&
          agent.attentionReason === "permission" &&
          typeof agent.id === "string" &&
          agent.id.length > 0 &&
          typeof agentsApi.ref === "function"
        ) {
          if (fallbackRefreshes < MAX_REFRESH_FALLBACKS) {
            fallbackRefreshes += 1;
            const refreshed = await agentsApi.ref(agent.id).refresh();
            if (Array.isArray(refreshed?.agent?.pendingPermissions)) {
              pending = refreshed.agent.pendingPermissions;
            }
          } else {
            skippedFallbackCount += 1;
          }
        }

        if (!pending || pending.length === 0) continue;

        const agentRisk = { elevated: 0, review: 0, unknown: 0 };
        const annotations: Array<{
          requestId: string;
          risk: "elevated" | "review" | "unknown";
          reason: string;
        }> = [];
        let agentPendingApprovals = 0;

        for (const rawRequest of pending) {
          const request = (asRecord(rawRequest) ?? {}) as PendingPermissionLike;
          const annotation = classifyRisk(request);
          if (!annotation) {
            pendingQuestionCount += 1;
            continue;
          }
          pendingApprovalCount += 1;
          agentPendingApprovals += 1;
          byRisk[annotation.risk] += 1;
          agentRisk[annotation.risk] += 1;
          if (annotations.length < MAX_ANNOTATIONS_PER_AGENT) {
            annotations.push({
              requestId: typeof request.id === "string" ? redactText(request.id, 64) : "",
              risk: annotation.risk,
              reason: annotation.reason,
            });
          }
        }

        if (agentPendingApprovals > 0) {
          agentSummaries.push({
            agentId: typeof agent.id === "string" ? redactText(agent.id, 64) : "",
            pendingCount: agentPendingApprovals,
            byRisk: agentRisk,
            annotations,
          });
        }
      }

      agentSummaries.sort(
        (a, b) =>
          b.byRisk.elevated - a.byRisk.elevated ||
          b.pendingCount - a.pendingCount ||
          a.agentId.localeCompare(b.agentId),
      );

      const warnings: string[] = [];
      if (listed?.pageInfo?.hasMore) {
        warnings.push(`More than ${MAX_SCAN_AGENTS} agents exist; only the first page was scanned.`);
      }
      if (skippedFallbackCount > 0) {
        warnings.push(`${skippedFallbackCount} agent(s) exceeded the fallback refresh limit.`);
      }

      return {
        version: 1 as const,
        id: "approval-advisor" as const,
        description: APPROVAL_ADVISOR_SUMMARY_DESCRIPTION,
        status: "ok" as const,
        dataAt: new Date().toISOString(),
        summary: {
          scannedAgentCount: entries.length,
          agentsWithPendingApprovals: agentSummaries.length,
          pendingApprovalCount,
          pendingQuestionCount,
          byRisk,
          agents: agentSummaries.slice(0, MAX_SUMMARY_AGENTS),
        },
        ...(warnings.length > 0 ? { warnings } : {}),
      };
    } catch (error) {
      const reason =
        error instanceof Error
          ? redactText(error.message, 200) || "Unable to read pending approvals."
          : "Unable to read pending approvals.";
      return {
        version: 1 as const,
        id: "approval-advisor" as const,
        description: APPROVAL_ADVISOR_SUMMARY_DESCRIPTION,
        status: "unavailable" as const,
        dataAt: null,
        reason,
      };
    }
  });

  return () => {
    if (typeof disposeList === "function") (disposeList as () => void)();
    if (typeof disposeSummary === "function") (disposeSummary as () => void)();
  };
}
