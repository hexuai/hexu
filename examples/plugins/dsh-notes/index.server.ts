// Stands in for the host half of DSH: the route and the settings that lib/client.js asks for.
import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";

const settings = z.object({ value: z.object({ limit: z.number() }), revision: z.number() });
const route = defineRpc({
  name: "dsh.fetch",
  input: z.object({ url: z.string(), method: z.string(), body: z.string().nullable() }),
  output: z.object({ status: z.number(), json: z.unknown() }),
});
const readSettings = defineRpc({ name: "dsh.settings.read", input: z.object({ id: z.literal("dsh-notes") }), output: settings });
const mutateSettings = defineRpc({
  name: "dsh.settings.mutate",
  input: z.object({
    id: z.literal("dsh-notes"),
    ops: z.array(z.object({ op: z.literal("set"), path: z.tuple([z.literal("limit")]), value: z.number().int().min(1).max(1000) })),
  }),
  output: settings,
});
const note = z.object({ text: z.string().min(1).max(1000) });

export default function contribute(server: PluginServerContext) {
  // The notes and the setting last until the daemon stops.
  let notes: string[] = [];
  let limit = 10;
  let revision = 1;
  const current = () => ({ value: { limit }, revision });
  server.handle(route, async ({ url, method, body }) => {
    if (url !== "/notes") return { status: 404, json: null };
    if (method === "DELETE") notes = [];
    if (method === "POST") {
      const parsed = note.safeParse(JSON.parse(body ?? "null"));
      if (!parsed.success) return { status: 400, json: null };
      notes = [...notes, parsed.data.text].slice(-limit);
    }
    return { status: 200, json: { notes } };
  });
  server.handle(readSettings, async () => current());
  server.handle(mutateSettings, async ({ ops }) => {
    for (const op of ops) limit = op.value;
    revision += 1;
    return current();
  });
  return () => {};
}
