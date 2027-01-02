interface ToolCall {
  callId: string;
  name: string;
  status: string;
  detail: { type: string };
}

function canonical(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)
      .map(([key, value]) => [key, canonical(value)]));
  }
  return value;
}

function signature(call: ToolCall) {
  const detail = call.detail as Record<string, unknown>;
  let args: unknown;
  switch (detail.type) {
    case "shell": args = [detail.command, detail.cwd]; break;
    case "read": args = [detail.filePath, detail.offset, detail.limit]; break;
    case "edit": args = [detail.filePath, detail.oldString, detail.newString, detail.unifiedDiff]; break;
    case "write": args = [detail.filePath, detail.content]; break;
    case "search": args = [detail.query, detail.toolName, detail.filePaths, detail.mode]; break;
    case "fetch": args = [detail.url, detail.prompt]; break;
    case "unknown": args = detail.input; break;
    default: return null;
  }
  if (args == null || (Array.isArray(args) && !args.some((arg) => arg != null))) return null;
  const key = JSON.stringify([call.name, detail.type, canonical(args)]);
  return key.length <= 16_384 ? key : null;
}

export class LoopGuard {
  private calls: string[] = [];
  private readonly seen = new Set<string>();
  private warned = false;

  observe(call: ToolCall, threshold: number): string | null {
    if (call.status === "running" || this.seen.has(call.callId)) return null;
    this.seen.add(call.callId);
    if (this.seen.size > 256) {
      const oldest = this.seen.values().next().value;
      if (oldest !== undefined) this.seen.delete(oldest);
    }
    const detail = call.detail as Record<string, unknown>;
    const failedShell = call.status === "completed" && detail.type === "shell"
      && typeof detail.exitCode === "number" && detail.exitCode !== 0;
    const key = call.status === "failed" || failedShell ? signature(call) : null;
    if (!key) {
      this.calls = [];
      this.warned = false;
      return null;
    }
    const prior = this.calls[this.calls.length - 2];
    if (prior !== undefined && prior !== key) this.warned = false;
    this.calls.push(key);
    if (this.calls.length > threshold) this.calls.shift();
    const chain = this.calls;
    if (chain.length !== threshold || this.warned) return null;
    if (!chain.every((key, index) => key === chain[index % 2])) {
      this.warned = false;
      return null;
    }
    this.warned = true;
    return chain[0] === chain[1]
      ? `The same tool call failed ${threshold} times. Inspect the error and change the inputs before retrying.`
      : `Two tool calls alternated across ${threshold} failures. Check their shared assumptions and try a different approach.`;
  }
}

const verification = /(?:^|[\s;&|])(?:test|tests|check|lint|typecheck|pytest|vitest|jest|ctest|cargo\s+test|go\s+test|git\s+diff\s+--check|tsc)(?=$|[\s;&|])/i;
const editing = /(?:^|\s)(?:apply_patch|write_file|edit_file)(?=$|[\s;&|])/i;

export function reviewTurn(calls: ToolCall[]): string | null {
  let edited = false;
  let check = "";
  const conflicts = new Set<string>();
  for (const call of calls) {
    const detail = call.detail as Record<string, unknown>;
    const command = detail.type === "shell" && typeof detail.command === "string" ? detail.command : "";
    if (call.status === "completed" && (detail.type === "edit" || detail.type === "write" || editing.test(command))) {
      const text = detail.type === "write" ? detail.content : detail.newString;
      if (typeof text === "string" && typeof detail.filePath === "string") {
        if (/^<{7} .+$/m.test(text) && /^={7}$/m.test(text) && /^>{7} .+$/m.test(text)) conflicts.add(detail.filePath);
        else if (detail.type === "write" || (typeof detail.oldString === "string" && /^<{7} /m.test(detail.oldString))) {
          conflicts.delete(detail.filePath);
        }
      }
      edited = true;
      check = "";
    }
    if (verification.test(command) && (call.status === "completed" || call.status === "failed")) {
      check = call.status === "failed" || (typeof detail.exitCode === "number" && detail.exitCode !== 0)
        ? "failed" : "passed";
    }
  }
  if (conflicts.size) return "An edit contains conflict markers. Check the resulting file before committing.";
  if (check === "failed") return "The last verification command failed. Review its output before relying on the result.";
  if (edited && !check) return "No verification command was observed after the last edit. Run a focused check.";
  return null;
}
