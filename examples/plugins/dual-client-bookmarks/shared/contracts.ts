import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

const bookmark = z.object({ id: z.string(), title: z.string(), url: z.string() });
const output = z.object({ bookmarks: z.array(bookmark) });

export interface Bookmark { id: string; title: string; url: string }
export interface BookmarkList { bookmarks: Bookmark[] }

export const list = defineRpc({ name: "bookmarks.list", input: z.object({}), output });
export const add = defineRpc({
  name: "bookmarks.add",
  input: z.object({ title: z.string().trim().min(1).max(80), url: z.string().trim().min(1).max(512) }),
  output,
});
export const remove = defineRpc({
  name: "bookmarks.remove", input: z.object({ id: z.string().uuid() }), output,
});
