import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";
import { classifyRisk, riskLevels } from "./server/risk";
import { registerAdvisories } from "./server/advisories";

const list = defineRpc({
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

export default function contribute(server: PluginServerContext) {
  server.handle(list, async ({ agentId }, context) => {
    const snapshot = await context.paseo.agents.ref(agentId).refresh();
    const pending = snapshot?.agent.pendingPermissions;
    return {
      available: Array.isArray(pending),
      annotations: (pending ?? []).flatMap((request) => {
        const annotation = classifyRisk(request);
        return annotation ? [{ requestId: request.id, ...annotation }] : [];
      }),
    };
  });
  return registerAdvisories(server);
}
