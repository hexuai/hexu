import type { PaseoApi } from "./context";
import type { z } from "zod";
import type { pluginActions, SurfaceResult } from "../shared/surface";
import type { UiBridge } from "./actions";
import { redactUntrustedText, sanitizeUntrustedValue } from "./plugin-summaries";

const MAX_BYTES = 32 * 1024;
const OUTPUT_LIMITS = { maxDepth: 8, maxStringLen: 4000, maxArrayLen: 100, maxObjectKeys: 100 };

/** Cleans the text but keeps every field, since the fields of a schema are names, not values. */
function cleanDescription(value: unknown, depth = 0): unknown {
  if (typeof value === "string") return redactUntrustedText(value, 1000);
  if (typeof value !== "object" || value === null) return value;
  if (depth >= 16) return "[truncated]";
  if (Array.isArray(value)) return value.map((item) => cleanDescription(item, depth + 1));
  return Object.fromEntries(
    Object.entries(value).map(([key, item]) => [key, cleanDescription(item, depth + 1)]),
  );
}

/** Forwards to TPUI, which asks the plugin itself what an action does and whether it changes something. */
export async function runPluginActions(
  _paseo: PaseoApi,
  bridge: UiBridge,
  input: z.infer<typeof pluginActions.input>,
): Promise<SurfaceResult> {
  if (input.action !== "list" && (!input.pluginId || !input.actionId))
    return { ok: false, message: "Specify pluginId and actionId from list." };
  if (input.action !== "run" && input.input !== undefined)
    return { ok: false, message: "Supply input only with run." };
  const result = await bridge.request("plugins", input);
  const message = redactUntrustedText(result.message, 1000);
  if (!result.data) return { ...result, message };
  // Dry runs and confirmation prompts echo input values, unlike schemas.
  const cleaned = input.action === "run"
    ? sanitizeUntrustedValue(result.data, OUTPUT_LIMITS)
    : cleanDescription(result.data);
  const data = { ...(cleaned as Record<string, unknown>), untrusted: true };
  const bytes = new TextEncoder().encode(JSON.stringify(data)).length;
  if (bytes <= MAX_BYTES) return { ...result, message, data };
  const { pluginId, actionId } = input;
  if (input.action === "run") {
    const truncated = { pluginId, actionId, bytes, truncated: true, untrusted: true };
    if (result.ok && result.dryRun === undefined)
      return { ...result, message: "The action ran. Its output is too large to show.", data: truncated };
    return { ...result, message, data: truncated };
  }
  return { ok: false, message: "The answer is too large. Narrow it with pluginId or query." };
}
