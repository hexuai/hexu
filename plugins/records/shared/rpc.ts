import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";

export const workspaces = defineRpc({
  name: "records.workspaces",
  input: z.object({ query: z.string().trim().max(120).optional() }),
  output: z.object({ workspaces: z.array(z.object({ id: z.string(), name: z.string() })) }),
});
