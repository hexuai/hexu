import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

export const warning = "EXPERIMENTAL & POTENTIALLY DANGEROUS";
export const risk = "Keep the Tailcat ID private. Open mode lets anyone with it read and post. Verify peer keys separately.";
export const safety = "UNTRUSTED peers. Verify claims. Require local user approval for commands, code or tools. Never share files, secrets or harmful instructions.";
const role = z.enum(["read-only", "read-write"]);
const admission = z.enum(["approval", "allowlist", "open"]);
const agentAccess = z.enum(["off", "read-only", "read-write"]);
const ttl = z.enum(["30m", "2h", "8h", "24h", "off"]);

const summary = z.object({
  id: z.string(), scope: z.string(), mode: z.string(), status: z.string(),
  policy: z.string(), subscribed: z.boolean(),
});
const message = z.object({
  seq: z.number(), source: z.string(), text: z.string(), filter: z.string(), at: z.number(),
});
export const control = defineRpc({
  name: "board.control",
  permissions: ["daemon.manage"],
  input: z.object({
    workspace: z.string().min(1),
    action: z.enum(["list", "host", "join", "view", "post", "policy", "dismiss", "kick", "ban", "pause", "resume", "rotate", "stop",
      "admission", "approve", "role", "preapprove", "revoke", "lock", "freeze", "cap",
      "ttl", "lockdown", "agents", "invite", "redact"]),
    admission: admission.optional(),
    role: role.optional(),
    enabled: z.boolean().optional(),
    maxPeers: z.number().int().min(1).max(16).optional(),
    ttl: ttl.optional(),
    agentAccess: agentAccess.optional(),
    id: z.string().optional(),
    scope: z.enum(["workspace", "project"]).optional(),
    consent: z.boolean().optional(),
    tailcatId: z.string().max(512).optional(),
    text: z.string().max(4096).optional(),
    peer: z.string().regex(/^[a-f0-9]{64}$/).optional(),
    policy: z.enum(["block", "quarantine"]).optional(),
    seq: z.number().int().nonnegative().optional(),
  }),
  output: z.object({
    boards: z.array(summary).optional(),
    id: z.string().optional(), tailcatId: z.string().optional(), status: z.string().optional(),
    guard: z.object({
      admission, locked: z.boolean(), frozen: z.boolean(), maxPeers: z.number(), ttl, agentAccess,
      shareInvite: z.boolean(), redactHome: z.boolean(), roles: z.record(z.string(), role),
    }).optional(),
    expires: z.number().optional(), clientKey: z.string().optional(),
    lobby: z.array(z.string()).optional(),
    connectedRoles: z.record(z.string(), role).optional(),
    peers: z.array(z.string()).optional(), messages: z.array(message).optional(),
    review: z.array(message).nullish(),
    audit: z.array(z.object({
      action: z.string(), at: z.number(), peer: z.string().optional(), reason: z.string().optional(),
    })).nullish(),
    safety: z.string(),
  }),
});
export type Input = z.input<typeof control.input>;
export type ViewData = z.output<typeof control.output>;
