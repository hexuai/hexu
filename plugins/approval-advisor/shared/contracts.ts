import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";
import { riskLevels } from "./risk";

export const APPROVAL_ADVISOR_SUMMARY_DESCRIPTION =
  "Pending agent approval counts grouped by advisory risk level.";

export const listApprovals = defineRpc({
  name: "approval-advisor.list",
  permissions: "workspace.read",
  input: z.object({ agentId: z.string().min(1) }).strict(),
  output: z.object({
    available: z.boolean(),
    annotations: z.array(z.object({
      requestId: z.string(),
      risk: z.enum(riskLevels),
      reason: z.string(),
    })),
  }),
});

export const managerSummary = defineRpc({
  name: "manager.summary",
  permissions: ["workspace.read", "daemon.manage"],
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal("approval-advisor"),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
