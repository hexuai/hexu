import type { SavedLog } from "../shared/contracts";
import { wasListed } from "./sessions";
import { limits, SortieError, plainText, describe, run } from "./command";

export { limits, stopping, stopCommands, plainText, errorSummary } from "./command";
export {
  runningSession,
  loadSessions,
  githubRepository,
  sessionsInWorkspace,
  scopeSessions,
} from "./sessions";
export { loadProfiles, openSortieTerminal } from "./terminal";

const maxLogLines = 200;
const maxLogLength = 16_000;
let activeLogs = 0;

async function readLog(id: string): Promise<SavedLog> {
  // Sortie can still read the saved log of a session that was removed after it was listed.
  if (!wasListed(id))
    throw new SortieError(
      "This session is not in the list on this host. Refresh sessions and try again."
    );
  if (activeLogs >= 2)
    throw new SortieError(
      "Other saved logs are still loading. Try again in a moment."
    );
  activeLogs += 1;
  try {
    // One line more than is shown tells whether earlier lines exist.
    const { stdout } = await run(
      ["logs", "--saved", "--follow=false", `--tail=${maxLogLines + 1}`, id],
      limits.logMs,
      "The saved log could not be read."
    );
    const saved = stdout.replace(/\r?\n$/, "").split("\n");
    let truncated = saved.length > maxLogLines;
    let text = plainText(saved.slice(-maxLogLines).join("\n")).trimEnd();
    if (text.length > maxLogLength) {
      truncated = true;
      text = plainText(text.slice(-maxLogLength));
      const lineEnd = text.indexOf("\n");
      if (lineEnd !== -1) text = text.slice(lineEnd + 1);
    }
    return {
      text,
      lines: text ? text.split("\n").length : 0,
      truncated,
      loadedAt: new Date().toISOString(),
    };
  } catch (error) {
    if (error instanceof SortieError && /no saved log for/.test(error.details))
      throw new SortieError("Sortie has no saved log for this session.");
    throw error;
  } finally {
    activeLogs -= 1;
  }
}

export async function loadSavedLog({ id }: { id: string }) {
  try {
    return { log: await readLog(id), error: null };
  } catch (error) {
    return { log: null, error: describe(error) };
  }
}
