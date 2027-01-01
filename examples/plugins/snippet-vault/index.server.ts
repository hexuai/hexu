import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";

const name = z.string().regex(/^[a-z][a-z0-9-]{0,39}$/);
const metadata = z.object({ name, characters: z.number().int() });
const list = defineRpc({
  name: "snippets.list", input: z.object({}), output: z.object({ snippets: z.array(metadata) }),
});
const save = defineRpc({
  name: "snippets.save", input: z.object({ name, text: z.string().trim().min(1).max(2000) }), output: metadata,
});
const get = defineRpc({
  name: "snippets.get", input: z.object({ name }), output: z.object({ text: z.string() }),
});

export default function contribute(server: PluginServerContext) {
  const snippets = new Map<string, string>();
  server.handle(list, () => ({
    snippets: [...snippets].map(([key, text]) => ({ name: key, characters: text.length })),
  }));
  server.handle(save, ({ name, text }) => {
    if (!snippets.has(name) && snippets.size >= 50) throw new Error("This vault already has 50 snippets.");
    snippets.set(name, text);
    return { name, characters: text.length };
  });
  server.handle(get, ({ name }) => {
    const text = snippets.get(name);
    if (text === undefined) throw new Error("Snippet not found.");
    return { text };
  });
  return () => {};
}
