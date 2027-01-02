import type { Settings } from "../shared/contracts";
import type { Kind } from "./registry";

export function requireEnabled(kind: Kind, settings?: Settings) {
  const enabled = kind === "dap" ? settings?.dapEnabled : settings?.kernelEnabled;
  if (!enabled) {
    const name = kind === "dap" ? "DAP Debugger" : "Persistent Eval Kernel";
    throw new Error(`${name} is off. Open DevTools and turn on ${name} to use this tool.`);
  }
}
