import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

const failure = z.object({ summary: z.string(), details: z.string() });

const session = z.object({
  id: z.string(),
  name: z.string(),
  machine: z.string(),
  machineError: z.string(),
  specs: z.string().optional(),
  backend: z.string(),
  profile: z.string(),
  repo: z.string(),
  branch: z.string(),
  created: z.string(),
});

const snapshot = z.object({
  sessions: z.array(session),
  updatedAt: z.string(),
  warning: z.string(),
});

const savedLog = z.object({
  text: z.string(),
  lines: z.number(),
  truncated: z.boolean(),
  loadedAt: z.string(),
});

const workspaceChoice = z.object({
  id: z.string(),
  name: z.string(),
  project: z.string(),
  branch: z.string(),
  git: z.boolean(),
});

/** The load of one machine. Sizes are in bytes, and traffic is in bytes per second. */
const machineLoad = z.object({
  id: z.string(),
  cpu: z.number(),
  memoryUsed: z.number(),
  memoryTotal: z.number(),
  diskUsed: z.number(),
  diskTotal: z.number(),
  received: z.number(),
  sent: z.number(),
});

/** Oldest first, and null where no machine had a reading. */
const series = z.array(z.number().nullable());

const load = z.object({
  history: z.array(z.object({ id: z.string(), cpu: series, memory: series })).optional(),
  machines: z.array(machineLoad),
  /** Percentages, except the network, which is in bytes per second. */
  series: z.object({ cpu: series, memory: series, disk: series, network: series }),
});

export type MachineLoad = z.infer<typeof machineLoad>;
export type Load = z.infer<typeof load>;
export type WorkspaceChoice = z.infer<typeof workspaceChoice>;
export type Failure = z.infer<typeof failure>;
export type Session = z.infer<typeof session>;
export type Snapshot = z.infer<typeof snapshot>;
export type SavedLog = z.infer<typeof savedLog>;

/**
 * Sortie can need longer than one plugin RPC may take. Send job 0 to refresh. While the answer is
 * pending, send its job number to keep waiting for the same refresh.
 */
export const listSessions = defineRpc({
  name: "sessions.list",
  input: z.object({ job: z.number(), workspaceId: z.string().optional() }),
  output: z.object({
    job: z.number(),
    pending: z.boolean(),
    snapshot: snapshot.nullable(),
    workspace: workspaceChoice.optional(),
    error: failure.nullable(),
  }),
});

export const readSavedLog = defineRpc({
  name: "sessions.saved-log",
  input: z.object({ id: z.string() }),
  output: z.object({ log: savedLog.nullable(), error: failure.nullable() }),
});

/** Machines that one request can measure, one page of the list. */
export const maxMachines = 12;

export const machinesLoad = defineRpc({
  name: "sessions.load",
  input: z.object({ ids: z.array(z.string()) }),
  output: load.extend({
    errors: z.array(z.object({ id: z.string(), message: z.string() })),
  }),
});

/** The link signs in to Sortie Manager. Ask again while the answer is pending. */
export const sortieManager = defineRpc({
  name: "manager.open",
  input: z.object({}),
  output: z.object({ pending: z.boolean(), url: z.string(), error: failure.nullable() }),
});

export const workspaceChoices = defineRpc({
  name: "terminals.workspaces",
  input: z.object({ query: z.string() }),
  output: z.object({ workspaces: z.array(workspaceChoice), more: z.boolean() }),
});

export const launchProfiles = defineRpc({
  name: "terminals.profiles",
  input: z.object({}),
  output: z.object({
    profiles: z.array(z.string()),
    error: failure.nullable(),
  }),
});

export const terminalActions = [
  "attach",
  "shell",
  "sync",
  "follow",
  "launch",
  "stop",
  "resume",
  "release",
] as const;
export const launchBackends = ["grok", "runpod", "ssh", "provider"] as const;
export type TerminalAction = (typeof terminalActions)[number];

export const startTerminal = defineRpc({
  name: "terminals.start",
  input: z.object({
    workspaceId: z.string(),
    action: z.enum(terminalActions),
    sessionId: z.string(),
    profile: z.string(),
    backend: z.string(),
    confirmation: z.string(),
    requestId: z.string().optional(),
  }),
  output: z.object({ title: z.string(), error: failure.nullable() }),
});

export const SORTIE_SUMMARY_DESCRIPTION =
  "Sortie VM session counts by machine, backend, and profile.";

export const managerSummary = defineRpc({
  name: "manager.summary",
  permissions: ["daemon.manage"],
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal("sortie"),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
