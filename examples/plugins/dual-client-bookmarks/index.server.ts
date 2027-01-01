import { randomUUID } from "node:crypto";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { add, list, remove, type Bookmark } from "./shared/contracts";

export default function contribute(server: PluginServerContext) {
  let bookmarks: Bookmark[] = [];
  server.handle(list, () => ({ bookmarks }));
  server.handle(add, ({ title, url }) => {
    let parsed: URL;
    try { parsed = new URL(url); }
    catch { throw new Error("Enter an absolute HTTP or HTTPS URL."); }
    if ((parsed.protocol !== "http:" && parsed.protocol !== "https:") || parsed.username || parsed.password) {
      throw new Error("Use an HTTP or HTTPS URL without credentials.");
    }
    if (bookmarks.length >= 50) throw new Error("This example supports 50 bookmarks.");
    if (bookmarks.some((bookmark) => bookmark.url === parsed.href)) throw new Error("This URL is already bookmarked.");
    bookmarks = [...bookmarks, { id: randomUUID(), title, url: parsed.href }];
    return { bookmarks };
  });
  server.handle(remove, ({ id }) => {
    bookmarks = bookmarks.filter((bookmark) => bookmark.id !== id);
    return { bookmarks };
  });
  return () => {};
}
