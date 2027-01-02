import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

export const AGENT_FREEZE_SUMMARY_DESCRIPTION =
  "Agent Freeze backend capabilities, watcher count, and saved freeze/checkpoint counts and storage totals.";

export const managerSummary = defineRpc({
  name: "manager.summary",
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal("agent-freeze"),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
