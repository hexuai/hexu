import { homedir } from "node:os";
import { execCommand } from "@getpaseo/plugin/server";
import type { Failure } from "../shared/contracts";

const maxDetailsLength = 2_000;
const maxOutputBytes = 4 * 1024 * 1024;

/** Paseo ends a plugin RPC after 30 s. Sortie allows one machine probe 60 s. */
export const limits = { listMs: 90_000, listWaitMs: 20_000, logMs: 25_000 };

export class SortieError extends Error {
  constructor(
    summary: string,
    readonly details = ""
  ) {
    super(summary);
  }
}

export const stopping = new AbortController();

/** Ends running Sortie processes when the plugin stops. */
export function stopCommands() {
  stopping.abort();
}

/** Removes terminal sequences, control characters, and invisible or direction-changing marks. */
export function plainText(value: string) {
  return (
    value
      // String sequences end at the line break at the latest, so an open one cannot hide later lines.
      .replace(/(?:\x1b[\]PX^_]|[\x90\x98\x9d-\x9f])[^\x07\x1b\x9c\n]*(?:\x07|\x1b\\|\x9c)?/g, "")
      .replace(/(?:\x1b\[|\x9b)[0-?]*[ -/]*[@-~]/g, "")
      .replace(/\x1b[ -/]*[0-~]/g, "")
      .replace(/\r\n?/g, "\n")
      .replace(
        /[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200b\u200e\u200f\u2028-\u202e\u2060-\u2069\ufeff]/g,
        ""
      )
      .replace(/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g, "\ufffd")
  );
}

export function field(value: unknown, maxLength = 240) {
  if (typeof value !== "string") return "";
  const text = plainText(value).replace(/\s+/g, " ").trim();
  const characters = Array.from(text);
  return characters.length > maxLength
    ? `${characters.slice(0, maxLength).join("")}…`
    : text;
}

export function hideHome(value: string) {
  const home = homedir();
  return home.length > 1 ? value.replaceAll(home, "~") : value;
}

/** The message of Sortie's JSON error line, or everything it wrote to stderr. */
function errorText(stderr: string) {
  for (const line of stderr.trim().split("\n").reverse()) {
    if (!line.startsWith("{")) continue;
    try {
      const message = JSON.parse(line)?.error?.message;
      if (typeof message === "string") return message;
    } catch {
      // Not the error line.
    }
  }
  return stderr;
}

/** What Sortie wrote to stderr, safe to show. */
export function errorSummary(stderr: string) {
  return hideHome(plainText(errorText(stderr)).trim()).slice(-maxDetailsLength);
}

export function describe(error: unknown): Failure {
  if (error instanceof SortieError)
    return { summary: error.message, details: error.details };
  console.error("Unexpected Sortie plugin failure", error);
  return { summary: "The Sortie plugin failed on this host.", details: "" };
}

export async function run(args: string[], timeout: number, failed: string) {
  try {
    return await execCommand("sortie", args, {
      timeout,
      maxBuffer: maxOutputBytes,
      signal: stopping.signal,
    });
  } catch (error) {
    const failure = error as {
      code?: string | number;
      killed?: boolean;
      signal?: string;
      stderr?: string;
    };
    if (failure.code === "ENOENT")
      throw new SortieError(
        "Sortie was not found. Install it on this host and make it available on the daemon’s PATH."
      );
    if (failure.code === "EACCES")
      throw new SortieError("The Paseo daemon is not allowed to run Sortie.");
    if (failure.code === "ERR_CHILD_PROCESS_STDIO_MAXBUFFER")
      throw new SortieError(
        "Sortie returned more data than the plugin can display."
      );
    if (failure.killed)
      throw new SortieError(
        `Sortie did not finish within ${Math.ceil(timeout / 1000)} seconds.`
      );
    const status =
      typeof failure.code === "number"
        ? `Exit code ${failure.code}`
        : failure.signal
        ? `Ended by ${failure.signal}`
        : "";
    const message = errorSummary(failure.stderr ?? "");
    throw new SortieError(failed, [status, message].filter(Boolean).join("\n"));
  }
}
