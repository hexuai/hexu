import { DaemonClient } from "../../paseo/packages/client/dist/daemon-client.js";
import { slicePage, type Operation, type Page, type Result } from "./core.ts";

export async function readPaseo(url: string, operation: Operation, page: Page): Promise<Result> {
  const client = new DaemonClient({
    url, clientType: "cli", clientId: "hexu-" + crypto.randomUUID(),
    connectTimeoutMs: 5000, reconnect: { enabled: false },
  });
  async function read(): Promise<Result> {
    await client.connect();
    switch (operation) {
      case "agent list": {
        const { entries, pageInfo } = await client.fetchAgents({ page, sort: [{ key: "created_at", direction: "desc" }] });
        return { items: entries.map(({ agent }) => ({ id: agent.id, name: agent.title ?? agent.id })),
          next_cursor: pageInfo.nextCursor ?? null };
      }
      case "workspace list": {
        const { entries, pageInfo } = await client.fetchWorkspaces({ page });
        return { items: entries.map(({ id, name }) => ({ id, name: name ?? id })), next_cursor: pageInfo.nextCursor ?? null };
      }
      case "plugin list":
        return slicePage((await client.listPlugins()).map(({ id, name, enabled, status }) =>
          ({ id, name: name ?? id, enabled, status })), page);
      case "manager status": {
        const status = await client.invokePluginRpc("paseo-manager", "manager.status", {}) as Record<string, unknown>;
        const { name, pinned, memoryCount, agentId } = status;
        if (typeof name !== "string" || typeof pinned !== "boolean" || typeof memoryCount !== "number"
          || !(typeof agentId === "string" || agentId == null)) throw Error("Invalid Manager status");
        return { name, pinned, memoryCount, agentId: agentId ?? null };
      }
    }
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([read(), new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(Error("Request timed out")), 15000);
    })]);
  } finally {
    clearTimeout(timer);
    await client.close();
  }
}
