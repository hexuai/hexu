import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

export const FORGE_SUMMARY_DESCRIPTION =
  "Configured Forge GitHub/GitLab projects, auth readiness, and local review progress.";

export const managerSummary = defineRpc({
  name: "manager.summary",
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal("forge"),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
