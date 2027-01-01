interface RequestDetails {
  kind?: string;
  detail?: { type: string };
  mcp?: unknown;
}

export const riskLevels = ["elevated", "review", "unknown"] as const;

export function classifyRisk(request: RequestDetails): {
  risk: (typeof riskLevels)[number];
  reason: string;
} | null {
  if (request.kind === "question") return null;
  if (request.kind === "mode") {
    return { risk: "elevated", reason: "Changes the agent's operating mode." };
  }
  if (request.kind === "plan") {
    return { risk: "review", reason: "Review the proposed plan and its scope." };
  }
  if (request.kind === "tool") {
    if (request.mcp) {
      return { risk: "unknown", reason: "External tool effects depend on its implementation." };
    }
    switch (request.detail?.type) {
      case "shell":
        return { risk: "elevated", reason: "Executes a shell command." };
      case "write":
      case "edit":
        return { risk: "elevated", reason: "Modifies files." };
      case "read":
      case "search":
        return { risk: "review", reason: "Check what data the operation can access." };
    }
  }
  return { risk: "unknown", reason: "Request details do not establish its effects." };
}
