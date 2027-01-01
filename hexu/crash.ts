import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { isAbsolute, join } from "node:path";
import { replaceFile } from "./files.ts";

const MODULES = new Set([
  "cli", "computer-use", "crash", "daemon", "diagnostics", "errors", "events",
  "files", "index", "migrate", "plugins", "settings", "ssh", "status", "term",
  "updates", "version", "ws-client",
]);
const ERROR_NAMES = new Set([
  "Error", "TypeError", "RangeError", "ReferenceError", "SyntaxError",
  "AggregateError", "URIError", "EvalError",
]);
const MOST_FRAMES = 12;
const MOST_STACK = 8192;

function crashDir(): string | undefined {
  if (process.env.NODE_ENV === "test") return;
  const xdg = process.env.XDG_STATE_HOME ?? "";
  const local = process.env.LOCALAPPDATA ?? "";
  const home = homedir();
  const state = isAbsolute(xdg) ? xdg
    : process.platform === "win32" && isAbsolute(local) ? local
    : isAbsolute(home) ? join(home, ".local", "state")
    : undefined;
  return state && join(state, "hexu-ui", "crashes", "hexu");
}

type Failure = "exception" | "rejection";

function writeCrash(error: unknown, version: string, failure: Failure, command: string): void {
  try {
    const dir = crashDir();
    if (!dir) return;

    // Free-form messages and stack text can contain secrets. Keep only standard
    // error names, the parsed command name, and positions in known source files.
    const name = error instanceof Error && ERROR_NAMES.has(error.name) ? error.name : "";
    const frames: string[] = [];
    const stack = error instanceof Error && typeof error.stack === "string" ? error.stack : "";
    for (const line of stack.slice(0, MOST_STACK).split("\n")) {
      const frame = line.trim().replace(/\\/g, "/");
      if (!frame.startsWith("at ")) continue;
      const match = frame.match(
        /(?:^at (?:.* \()?|\/)((?:src\/)?hexu\/([a-z-]+)\.ts:[0-9]{1,8}:[0-9]{1,8})\)?$/,
      );
      if (!match || !MODULES.has(match[2])) continue;
      frames.push(match[1]);
      if (frames.length === MOST_FRAMES) break;
    }
    const failureText = failure === "exception" ? "Uncaught exception" : "Unhandled rejection";
    const at = command ? ` in hexu ${command}` : "";
    const message = name ? `${failureText} (${name})` : failureText;
    const log = {
      kind: "cli",
      message: message + at,
      location: frames[0] ?? "",
      frames,
      version: /^(?:hexu-v)?[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9]+)?$/.test(version) ? version.slice(0, 48) : "",
      system: `${process.platform} ${process.arch}`,
      uptime: Math.floor(process.uptime()),
      ended: true,
      times: [Math.floor(Date.now() / 1000)],
      count: 1,
    };
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    replaceFile(join(dir, `${randomUUID()}.json`), JSON.stringify(log), 0o600);
  } catch {
    // A failure to record the crash must still let the CLI report the original error.
  }
}

export function watchCrashes(version: string, report: (error: unknown) => never, command: () => string) {
  const record = (error: unknown, failure: Failure = "exception") => writeCrash(error, version, failure, command());
  process.on("uncaughtException", (error) => {
    record(error);
    report(error);
  });
  process.on("unhandledRejection", (error) => {
    record(error, "rejection");
    report(error);
  });
  return record;
}
