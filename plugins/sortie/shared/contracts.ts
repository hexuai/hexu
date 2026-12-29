import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

const failure = z.object({ summary: z.string(), details: z.string() });

const session = z.object({
  id: z.string(),
  name: z.string(),
  machine: z.string(),
  machineError: z.string(),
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
  input: z.object({ job: z.number() }),
  output: z.object({
    job: z.number(),
    pending: z.boolean(),
    snapshot: snapshot.nullable(),
    error: failure.nullable(),
  }),
});

export const readSavedLog = defineRpc({
  name: "sessions.saved-log",
  input: z.object({ id: z.string() }),
  output: z.object({ log: savedLog.nullable(), error: failure.nullable() }),
});
