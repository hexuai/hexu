import { defineRpc, defineSettings } from "@getpaseo/plugin";
import { z } from "zod";

export const preferences = defineSettings({
  id: "focus-timer",
  scope: "host",
  version: 1,
  schema: z.object({
    focusMinutes: z.number().int().min(1).max(120).default(25),
    breakMinutes: z.number().int().min(1).max(60).default(5),
  }),
});

const phase = z.enum(["focus", "break"]);
const output = z.object({
  phase: phase.nullable(),
  state: z.enum(["idle", "running", "finished"]),
  remainingSeconds: z.number().int().min(0),
});
export const status = defineRpc({ name: "timer.status", input: z.object({}), output });
export const start = defineRpc({ name: "timer.start", input: z.object({ phase: phase.default("focus") }), output });
export const stop = defineRpc({ name: "timer.stop", input: z.object({}), output });
