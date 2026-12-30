import { homedir } from "node:os";
import { execCommand } from "@getpaseo/plugin/server";
import type { Failure, SavedLog, Session, Snapshot } from "../shared/contracts";
import { launchBackends } from "../shared/contracts";
import type { RpcInput } from "@getpaseo/plugin";
import type { startTerminal } from "../shared/contracts";

// The two ID forms that Sortie accepts: YYYYMMDD-HHMMSS and the older MMDD-HHMMSS.
const sessionId = /^(?:[0-9]{4})?[0-9]{4}-[0-9]{6}$/;
const machineStates = [
  "running",
  "stopped",
  "refused",
  "finished",
  "failed",
  "unknown",
];
const maxLogLines = 200;
const maxLogLength = 16_000;
const maxDetailsLength = 2_000;
const maxOutputBytes = 4 * 1024 * 1024;

/** Paseo ends a plugin RPC after 30 s. Sortie allows one machine probe 60 s. */
export const limits = { listMs: 90_000, listWaitMs: 20_000, logMs: 25_000 };

class SortieError extends Error {
  constructor(
    summary: string,
    readonly details = ""
  ) {
    super(summary);
  }
}

export const stopping = new AbortController();
const currentSessions = new Map<string, Session>();
const listedIds = new Set<string>();
const MAX_LISTED_IDS = 500;
const activeSessionActions = new Set<string>();
const terminalRequestCache = new Map<
  string,
  { expiresAt: number; promise: Promise<{ title: string; error: Failure | null }> }
>();
const REQUEST_CACHE_TTL_MS = 5 * 60_000;
const MAX_REQUEST_CACHE = 200;
let activeLogs = 0;
let lastJob = 0;
let refresh: {
  job: number;
  done: boolean;
  result: Promise<{ snapshot: Snapshot | null; error: Failure | null }>;
} | null = null;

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

function field(value: unknown, maxLength = 240) {
  if (typeof value !== "string") return "";
  const text = plainText(value).replace(/\s+/g, " ").trim();
  const characters = Array.from(text);
  return characters.length > maxLength
    ? `${characters.slice(0, maxLength).join("")}…`
    : text;
}

function hideHome(value: string) {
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

/** Whether the last list had this session, with a running machine. */
export function runningSession(id: string) {
  return currentSessions.get(id)?.machine === "running";
}

function describe(error: unknown): Failure {
  if (error instanceof SortieError)
    return { summary: error.message, details: error.details };
  console.error("Unexpected Sortie plugin failure", error);
  return { summary: "The Sortie plugin failed on this host.", details: "" };
}

async function run(args: string[], timeout: number, failed: string) {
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

function machineState(value: unknown) {
  const state = field(value, 40);
  if (!state) return "unknown";
  return machineStates.includes(state) ? state : `unrecognized (${state})`;
}

async function readSnapshot(): Promise<Snapshot> {
  const { stdout, stderr } = await run(
    ["-o", "json", "ls"],
    limits.listMs,
    "Sortie could not list sessions."
  );
  let items: unknown;
  try {
    items = JSON.parse(stdout)?.items;
  } catch {
    // Reported below.
  }
  if (!Array.isArray(items))
    throw new SortieError(
      "Sortie returned a session list that this plugin cannot read. Check the Sortie version on this host."
    );

  const machineErrors = new Map<string, string>();
  const warnings: string[] = [];
  for (const line of stderr.split("\n")) {
    const text = field(hideHome(line), 400).replace(/^warning: /, "");
    if (!text) continue;
    const probe = /^([0-9-]+): machine status unknown: (.*)$/.exec(text);
    if (probe) machineErrors.set(probe[1], probe[2]);
    else warnings.push(text);
  }

  const sessions: Session[] = [];
  const seen = new Set<string>();
  for (const item of items) {
    const id = item?.id;
    if (typeof id !== "string" || !sessionId.test(id) || seen.has(id)) continue;
    seen.add(id);
    rememberListedId(id);
    sessions.push({
      id,
      name: field(item.name),
      machine: machineState(item.machine),
      machineError: machineErrors.get(id) ?? "",
      backend: field(item.backend),
      profile: field(item.profile),
      repo: field(item.repo),
      branch: field(item.branch),
      created: field(item.created),
    });
  }
  currentSessions.clear();
  for (const session of sessions) currentSessions.set(session.id, session);
  const skipped = items.length - sessions.length;
  if (skipped)
    warnings.push(`Skipped ${skipped} invalid or duplicate session records.`);
  return {
    sessions,
    updatedAt: new Date().toISOString(),
    warning: warnings.slice(0, 5).join("\n"),
  };
}

function startRefresh() {
  const started = {
    job: ++lastJob,
    done: false,
    result: readSnapshot()
      .then(
        (snapshot) => ({ snapshot, error: null }),
        (error) => ({ snapshot: null, error: describe(error) })
      )
      .finally(() => {
        started.done = true;
      }),
  };
  return started;
}

export async function loadSessions({ job }: { job: number }) {
  if (!refresh || (refresh.done && refresh.job !== job))
    refresh = startRefresh();
  const current = refresh;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const result = await Promise.race([
    current.result,
    new Promise<null>((resolve) => {
      timer = setTimeout(() => resolve(null), limits.listWaitMs);
    }),
  ]);
  clearTimeout(timer);
  return result
    ? { job: current.job, pending: false, ...result }
    : { job: current.job, pending: true, snapshot: null, error: null };
}

/** Sortie reports GitHub repositories as owner/name. */
export function githubRepository(remote: string) {
  const match = /^(?:https?:\/\/(?:[^/@\s]+@)?github\.com\/|(?:ssh:\/\/)?git@github\.com[:/])([a-z0-9_.-]+\/[a-z0-9_.-]+)\/?$/i.exec(remote.trim());
  return match?.[1].replace(/\.git$/i, "").toLowerCase() ?? "";
}

export function sessionsInWorkspace(sessions: Session[], repo: string, branch: string) {
  return repo && branch
    ? sessions.filter((session) => session.repo.toLowerCase() === repo && session.branch === branch)
    : [];
}

export async function scopeSessions(
  snapshot: Snapshot,
  workspace: { workspaceDirectory: string; projectKind: string | null; branch?: string | null }
): Promise<Snapshot> {
  let repo = "";
  if (workspace.projectKind === "git" && workspace.branch) {
    try {
      const { stdout } = await execCommand("git", ["remote", "get-url", "origin"], {
        cwd: workspace.workspaceDirectory,
        timeout: 2_000,
        maxBuffer: 4096,
        signal: stopping.signal,
      });
      repo = githubRepository(stdout);
    } catch {
      // The checkout can be gone or have no origin.
    }
  }
  const hint = repo ? "" : "A GitHub origin and checked-out branch are needed to match sessions.";
  return {
    ...snapshot,
    sessions: sessionsInWorkspace(snapshot.sessions, repo, workspace.branch ?? ""),
    warning: [snapshot.warning, hint].filter(Boolean).join("\n"),
  };
}

async function readLog(id: string): Promise<SavedLog> {
  // Sortie can still read the saved log of a session that was removed after it was listed.
  if (!sessionId.test(id) || !listedIds.has(id))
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

export async function loadProfiles() {
  try {
    const { stdout } = await run(
      ["-o", "json", "profiles"],
      limits.logMs,
      "Sortie could not load launch profiles."
    );
    const items: unknown = JSON.parse(stdout)?.items;
    if (!Array.isArray(items))
      throw new SortieError("Sortie returned an unsupported profile list.");
    const profiles = items
      .map((item) => item?.name)
      .filter(
        (name): name is string =>
          typeof name === "string" && /^[a-z][a-z0-9-]{0,40}$/.test(name)
      );
    return { profiles, error: null };
  } catch (error) {
    return { profiles: [], error: describe(error) };
  }
}

const sessionCommands = {
  attach: { title: "Attach", args: ["attach"] },
  follow: {
    title: "Follow logs",
    args: ["logs", "--follow=true", "--tail=100"],
  },
  stop: { title: "Stop workload", args: ["stop"] },
  resume: { title: "Resume machine", args: ["resume"] },
  release: { title: "Release machine", args: ["rm"] },
} as const;

function rememberListedId(id: string) {
  if (listedIds.has(id)) {
    listedIds.delete(id);
  }
  listedIds.add(id);
  while (listedIds.size > MAX_LISTED_IDS) {
    const oldest = listedIds.values().next().value;
    if (oldest === undefined) break;
    listedIds.delete(oldest);
  }
}

export async function openSortieTerminal(
  input: RpcInput<typeof startTerminal>,
  create: (options: {
    name: string;
    command: string;
    args: string[];
  }) => Promise<unknown>
) {
  const key = input.requestId?.trim();
  if (key) {
    const now = Date.now();
    const cached = terminalRequestCache.get(key);
    if (cached && cached.expiresAt > now) {
      return cached.promise;
    }
    if (terminalRequestCache.size >= MAX_REQUEST_CACHE) {
      for (const [entryKey, entry] of terminalRequestCache) {
        if (entry.expiresAt <= now || terminalRequestCache.size >= MAX_REQUEST_CACHE) {
          terminalRequestCache.delete(entryKey);
        }
      }
    }
  }

  const run = async (): Promise<{ title: string; error: Failure | null }> => {
    let lockKey: string | null = null;
    try {
      let args: string[];
      let title: string;
      if (input.action === "launch") {
        if (!launchBackends.some((backend) => backend === input.backend))
          throw new SortieError("Choose an available backend.");
        if (!/^[a-z][a-z0-9-]{0,40}$/.test(input.profile))
          throw new SortieError("Choose a built-in Sortie launch profile.");
        args = ["run", "--detach", `--backend=${input.backend}`, input.profile];
        title = `Sortie launch · ${input.profile}`;
      } else {
        const session = currentSessions.get(input.sessionId);
        if (!sessionId.test(input.sessionId) || !session)
          throw new SortieError(
            "This session is no longer listed. Refresh sessions and try again."
          );
        if (
          input.action === "release" &&
          input.confirmation !== (session.name || session.id)
        )
          throw new SortieError(
            "Enter the session name or ID exactly to confirm release."
          );
        if (
          input.action === "resume" &&
          !["grok", "runpod"].includes(session.backend)
        )
          throw new SortieError(
            "This backend does not support resuming machines."
          );
        if (input.action === "stop" || input.action === "resume" || input.action === "release") {
          lockKey = `${input.action}:${session.id}`;
          if (activeSessionActions.has(lockKey)) {
            throw new SortieError(
              `A ${input.action} request for this session is already in progress.`
            );
          }
          activeSessionActions.add(lockKey);
        }
        const command = sessionCommands[input.action];
        args = [...command.args, session.id];
        title = `Sortie · ${command.title} · ${session.name || session.id}`;
      }
      try {
        await create({ name: title, command: "sortie", args });
      } catch (error) {
        if (error instanceof SortieError) throw error;
        if (error instanceof Error && error.message === "Launch requires a Git workspace.") {
          throw new SortieError(error.message);
        }
        throw new SortieError(
          "Paseo could not start the terminal. Check the workspace and the daemon’s Sortie installation."
        );
      }
      return { title, error: null };
    } catch (error) {
      return { title: "", error: describe(error) };
    } finally {
      if (lockKey) activeSessionActions.delete(lockKey);
    }
  };

  const promise = run();
  if (key) {
    terminalRequestCache.set(key, {
      expiresAt: Date.now() + REQUEST_CACHE_TTL_MS,
      promise,
    });
    void promise.then((res) => {
      if (res.error) terminalRequestCache.delete(key);
    });
  }
  return promise;
}
