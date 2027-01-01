import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { join } from "node:path";
import { Database } from "bun:sqlite";
import { slicePage, type Page, type Row } from "./core.ts";

export function listLocal(host: "ghostex://local" | "mausbot://local", page: Page) {
  if (host === "ghostex://local") {
    const data = execFileSync("ghostex", ["sessions", "--json"], {
      encoding: "utf8", timeout: 12000, stdio: ["ignore", "pipe", "pipe"],
    });
    const rows: Row[] = [];
    for (const session of JSON.parse(data).sessions) {
      if (typeof session.agentName !== "string") continue;
      const id = session.globalRef;
      if (typeof id !== "string" || !id || id.startsWith("-")) throw Error("Invalid session");
      rows.push({ id: "ghostex:" + id, name: typeof session.title === "string" ? session.title : id });
    }
    return slicePage(rows, page);
  }
  const db = new Database(join(homedir(), ".openmausbot/messages.db"), { readonly: true });
  try {
    const rows = db.query<{ id: string }, []>(`
      SELECT thread_id AS id FROM messages
      WHERE kind='text' AND role IN ('bot','user') AND text IS NOT NULL
      GROUP BY thread_id ORDER BY max(at) DESC, thread_id`).all();
    return slicePage(rows.map(({ id }) => ({ id: "mausbot:" + id, name: "Thread " + id })), page);
  } finally {
    db.close();
  }
}
