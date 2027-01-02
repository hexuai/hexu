import { defineRpc, defineSubscription } from "@getpaseo/plugin";
import { z } from "zod";

export const VISUAL_ASK_PLUGIN_ID = "visual-ask";

export const visualAskKindSchema = z.enum([
  "annotator",
  "nudger",
  "tradeoff",
  "ab_picker",
  "sketchpad",
  "priority_board",
  "motion_curve",
]);
export type VisualAskKind = z.infer<typeof visualAskKindSchema>;

export const visualAskToolInputSchema = z.object({
  kind: visualAskKindSchema,
  title: z.string().trim().min(1).max(160).optional(),
  prompt: z.string().trim().min(1).max(2000),
  params: z.record(z.string(), z.unknown()).default({}),
  timeoutMs: z.number().int().min(5_000).max(900_000).optional(),
});
export type VisualAskToolInput = z.infer<typeof visualAskToolInputSchema>;

export const visualAskPendingRequestSchema = z.object({
  requestId: z.string().min(1),
  kind: visualAskKindSchema,
  title: z.string(),
  prompt: z.string(),
  params: z.record(z.string(), z.unknown()).default({}),
  agentId: z.string().optional(),
  createdAt: z.string(),
});
export type VisualAskPendingRequest = z.infer<typeof visualAskPendingRequestSchema>;

export const visualAskReplyStatusSchema = z.enum(["submitted", "cancelled"]);
export type VisualAskReplyStatus = z.infer<typeof visualAskReplyStatusSchema>;

export const visualAskReplyInputSchema = z.object({
  requestId: z.string().min(1),
  status: visualAskReplyStatusSchema,
  response: z.unknown().optional(),
  reason: z.string().max(400).optional(),
});
export type VisualAskReplyInput = z.infer<typeof visualAskReplyInputSchema>;

export const visualAskWatchEventSchema = z.discriminatedUnion("type", [
  z.object({
    type: z.literal("snapshot"),
    pending: z.array(visualAskPendingRequestSchema),
  }),
  z.object({
    type: z.literal("prompt"),
    request: visualAskPendingRequestSchema,
  }),
  z.object({
    type: z.literal("resolved"),
    requestId: z.string().min(1),
    status: z.enum(["submitted", "cancelled", "timeout", "disconnected"]),
  }),
]);
export type VisualAskWatchEvent = z.infer<typeof visualAskWatchEventSchema>;

export const watchVisualAsk = defineSubscription({
  name: "visual_ask.watch",
  input: z.object({}).default({}),
  event: visualAskWatchEventSchema,
});

export const replyVisualAsk = defineRpc({
  name: "visual_ask.reply",
  input: visualAskReplyInputSchema,
  output: z.object({
    accepted: z.boolean(),
    message: z.string().optional(),
  }),
});

export const listPendingVisualAsk = defineRpc({
  name: "visual_ask.list",
  input: z.object({}).default({}),
  output: z.object({
    pending: z.array(visualAskPendingRequestSchema),
  }),
});

export const VISUAL_ASK_SUMMARY_DESCRIPTION =
  "Visual Ask connected UI subscribers and pending visual prompt queue counts.";

export const managerSummary = defineRpc({
  name: "manager.summary",
  input: z.object({}).default({}),
  output: z.object({
    version: z.literal(1),
    id: z.literal("visual-ask"),
    description: z.string(),
    status: z.enum(["ok", "unavailable"]),
    dataAt: z.string().nullable(),
    summary: z.record(z.string(), z.unknown()).optional(),
    warnings: z.array(z.string()).optional(),
    reason: z.string().optional(),
  }),
});
