import type { PluginServerContext } from "@getpaseo/plugin/server";
import { addNote, clearNotes, listNotes } from "./shared/contracts";

export default function contribute(server: PluginServerContext) {
  // The notes last until the daemon stops.
  let notes: string[] = [];
  server.handle(listNotes, async () => ({ notes }));
  server.handle(addNote, async ({ text }) => ({ notes: (notes = [...notes, text]) }));
  server.handle(clearNotes, async () => ({ notes: (notes = []) }));
  return () => {};
}
