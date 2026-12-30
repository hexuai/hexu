import { libvirtSpecs, savedMachines } from "./libvirt";
import { execCommand } from "@getpaseo/plugin/server";
import type { Failure, Session, Snapshot } from "../shared/contracts";
import { limits, SortieError, stopping, field, hideHome, describe, run } from "./command";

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
const currentSessions = new Map<string, Session>();
const listedIds = new Set<string>();
const MAX_LISTED_IDS = 500;
let lastJob = 0;
let refresh: {
  job: number;
  done: boolean;
  result: Promise<{ snapshot: Snapshot | null; error: Failure | null }>;
} | null = null;

export function currentSession(id: string) {
  return sessionId.test(id) ? currentSessions.get(id) : undefined;
}

export function wasListed(id: string) {
  return sessionId.test(id) && listedIds.has(id);
}

/** Whether the last list had this session, with a running machine. */
export function runningSession(id: string) {
  return currentSessions.get(id)?.machine === "running";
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
  const saved = await savedMachines();
  const seen = new Set<string>();
  for (const item of items) {
    const id = item?.id;
    if (typeof id !== "string" || !sessionId.test(id) || seen.has(id)) continue;
    seen.add(id);
    rememberListedId(id);
    const size = (value: unknown, unit: string) =>
      typeof value === "number" && Number.isFinite(value) && value > 0 ? value + " " + unit : "";
    const specs = libvirtSpecs(saved[id]) || [
      size(item.vcpus, "vCPU"),
      size(item.memory_mib, "MiB RAM"),
      size(item.disk_gib, "GiB disk"),
      field(item.ip || item.host, 120),
      field(item.network, 60),
    ].filter(Boolean).join(" · ");
    sessions.push({
      ...(specs ? { specs } : {}),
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
