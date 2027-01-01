import { type Failure, launchBackends, type startTerminal } from "../shared/contracts";
import type { RpcInput } from "@getpaseo/plugin";
import { currentSession } from "./sessions";
import { limits, SortieError, describe, run } from "./command";

const profileName = /^[a-z][a-z0-9-]{0,40}$/;
const activeSessionActions = new Set<string>();
const terminalRequestCache = new Map<
  string,
  { expiresAt: number; promise: Promise<{ title: string; error: Failure | null }> }
>();
const REQUEST_CACHE_TTL_MS = 5 * 60_000;
const MAX_REQUEST_CACHE = 200;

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
          typeof name === "string" && profileName.test(name)
      );
    return { profiles, error: null };
  } catch (error) {
    return { profiles: [], error: describe(error) };
  }
}

const sessionCommands = {
  attach: { title: "Attach", args: ["attach"] },
  shell: { title: "Shell", args: ["ssh"] },
  sync: { title: "Sync", args: ["sync"] },
  follow: {
    title: "Follow logs",
    args: ["logs", "--follow=true", "--tail=100"],
  },
  stop: { title: "Stop workload", args: ["stop"] },
  resume: { title: "Resume machine", args: ["resume"] },
  release: { title: "Release machine", args: ["rm"] },
} as const;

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
        if (!profileName.test(input.profile))
          throw new SortieError("Choose a built-in Sortie launch profile.");
        args = ["run", "--detach", `--backend=${input.backend}`, input.profile];
        title = `Sortie launch · ${input.profile}`;
      } else {
        const session = currentSession(input.sessionId);
        if (!session)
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
        if (input.action === "sync") args.push(".", "~/sortie-sync");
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
          "The daemon could not start the terminal. Check the workspace and the host’s Sortie installation."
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
