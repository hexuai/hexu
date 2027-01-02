import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

export const PARQUET_SUMMARY_DESCRIPTION =
  "Parquet recorder writer availability, buffer/queue stats, active subscriptions, and local Parquet file counts.";

export const managerSummary = defineRpc({
  name: "manager.summary",
  permissions: ["daemon.manage"],
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal("parquet"),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
