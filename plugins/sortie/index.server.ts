import type { PluginServerContext } from "@getpaseo/plugin/server";
import { listSessions, readSavedLog } from "./shared/contracts";
import { loadSavedLog, loadSessions, stopCommands } from "./server/sortie";

export default function contribute(server: PluginServerContext) {
  server.handle(listSessions, loadSessions);
  server.handle(readSavedLog, loadSavedLog);
  return stopCommands;
}
