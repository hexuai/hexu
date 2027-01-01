import { randomUUID } from "node:crypto";
import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";

const workspace = z.object({ workspaceId: z.string().min(1).max(128) });
const target = workspace.extend({ id: z.string().uuid() });
const item = z.object({ id: z.string(), text: z.string(), done: z.boolean() });
const output = z.object({ items: z.array(item) });
const list = defineRpc({ name: "checklist.list", input: workspace, output });
const add = defineRpc({
  name: "checklist.add", input: workspace.extend({ text: z.string().trim().min(1).max(160) }), output,
});
const toggle = defineRpc({ name: "checklist.toggle", input: target, output });
const remove = defineRpc({ name: "checklist.delete", input: target, output });

export default function contribute(server: PluginServerContext) {
  const workspaces = new Map<string, z.infer<typeof item>[]>();
  const read = (workspaceId: string) => workspaces.get(workspaceId) ?? [];
  const save = (workspaceId: string, items: z.infer<typeof item>[]) => {
    if (items.length) workspaces.set(workspaceId, items);
    else workspaces.delete(workspaceId);
    return { items };
  };

  server.handle(list, ({ workspaceId }) => ({ items: read(workspaceId) }));
  server.handle(add, ({ workspaceId, text }) => {
    const items = read(workspaceId);
    if (items.length >= 50) throw new Error("This checklist already has 50 items.");
    if (items.length === 0 && workspaces.size >= 100) throw new Error("This example supports 100 checklists.");
    return save(workspaceId, [...items, { id: randomUUID(), text, done: false }]);
  });
  server.handle(toggle, ({ workspaceId, id }) => {
    const items = read(workspaceId);
    if (!items.some((entry) => entry.id === id)) throw new Error("Item not found in this workspace.");
    return save(workspaceId, items.map((entry) => entry.id === id ? { ...entry, done: !entry.done } : entry));
  });
  server.handle(remove, ({ workspaceId, id }) =>
    save(workspaceId, read(workspaceId).filter((entry) => entry.id !== id)));
  return () => {};
}
