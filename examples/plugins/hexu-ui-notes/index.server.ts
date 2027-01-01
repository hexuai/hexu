import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";

const output = z.object({ notes: z.array(z.string()) });
const list = defineRpc({ name: "notes.list", input: z.object({}), output });
const add = defineRpc({ name: "notes.add", input: z.object({ text: z.string().min(1).max(1000) }), output });
const clear = defineRpc({ name: "notes.clear", input: z.object({}), output });

export default function contribute(server: PluginServerContext) {
  // The notes last until the daemon stops.
  let notes: string[] = [];
  server.handle(list, async () => ({ notes }));
  server.handle(add, async ({ text }) => ({ notes: (notes = [...notes, text]) }));
  server.handle(clear, async () => ({ notes: (notes = []) }));
  return () => {};
}
