export const operations = {
  "agent list": { description: "List agent sessions", fields: ["id", "name"] },
  "workspace list": { description: "List workspaces", fields: ["id", "name"] },
  "plugin list": { description: "List configured plugins and their activation state", fields: ["id", "name", "enabled", "status"] },
  "manager status": { description: "Read the Manager binding and memory count" },
} as const;
export type Operation = keyof typeof operations;
export type Page = { limit: number; cursor?: string };
export type Row = { id: string; name: string; enabled?: boolean; status?: string };
export type Status = { name: string; pinned: boolean; memoryCount: number; agentId: string | null };
export type Result = Status | { items: Row[]; next_cursor: string | null };
export const errors = {
  usage: { exit_code: 2, retryable: false },
  unavailable: { exit_code: 5, retryable: true },
  unsupported: { exit_code: 10, retryable: false },
};
export class Failure extends Error {
  constructor(readonly kind: keyof typeof errors, message: string) { super(message); }
}

export function slicePage(items: Row[], page: Page): Result {
  const offset = Number(page.cursor ?? 0);
  if (!Number.isSafeInteger(offset) || offset < 0 || String(offset) !== (page.cursor ?? "0"))
    throw new Failure("usage", "Use the next_cursor returned by this host.");
  const end = offset + page.limit;
  return { items: items.slice(offset, end), next_cursor: end < items.length ? String(end) : null };
}

export async function query(host: string, operation: Operation, page: Page): Promise<Result> {
  if (host === "ghostex://local" || host === "mausbot://local") {
    if (operation !== "agent list") throw new Failure("unsupported", "This reader supports only agent list.");
    const { listLocal } = await import("./local.ts");
    return listLocal(host, page);
  }
  if (!/^wss?:\/\//.test(host) || !URL.canParse(host))
    throw new Failure("usage", "Pass a Paseo WebSocket URL, ghostex://local or mausbot://local.");
  const url = new URL(host);
  if (url.username || url.password || url.search || url.hash || !["/", "/ws"].includes(url.pathname))
    throw new Failure("usage", "Use an endpoint without credentials, query parameters or a custom path.");
  url.pathname = "/ws";
  const { readPaseo } = await import("./paseo.ts");
  return readPaseo(url.href, operation, page);
}
