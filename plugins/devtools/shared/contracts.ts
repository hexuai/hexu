import { defineRpc, defineSettings } from "@getpaseo/plugin";
import { z } from "zod";

const executable = z.string().trim().min(1).max(4096);
const timeout = z.number().int().min(100).max(25_000);

export function adapterArgs(value: string): string[] {
  return z.array(z.string().max(4096)).max(64).parse(JSON.parse(value));
}

export const customArgs = z.string().max(8192).refine((value) => {
  try { adapterArgs(value); return true; }
  catch { return false; }
}, "Enter a JSON array of adapter arguments.");

export const settings = defineSettings({
  id: "devtools",
  scope: "host",
  version: 1,
  schema: z.object({
    dapEnabled: z.boolean().default(false),
    kernelEnabled: z.boolean().default(false),
    lldbPath: executable.default("lldb-dap"),
    debugpyPath: executable.default("debugpy-adapter"),
    dlvPath: executable.default("dlv"),
    customAdapter: z.string().trim().max(4096).default(""),
    customArgs: customArgs.default("[]"),
    pythonPath: executable.default("python3"),
    bunPath: executable.default("bun"),
    dapTimeout: timeout.default(8000),
    kernelTimeout: timeout.default(5000),
  }),
});

export type Settings = z.output<typeof settings.schema>;

const kind = z.enum(["dap", "kernel"]);
export const list = defineRpc({
  name: "devtools.list",
  permissions: ["daemon.manage"],
  input: z.object({}),
  output: z.object({
    workers: z.array(z.object({
      id: z.string(), owner: z.string(), kind, label: z.string(), state: z.string(),
    })),
    activity: z.array(z.object({
      id: z.string(), label: z.string(), outcome: z.string(), at: z.number(),
    })),
  }),
});

export const stop = defineRpc({
  name: "devtools.stop",
  permissions: ["daemon.manage"],
  input: z.object({ id: z.string().uuid() }),
  output: z.object({ stopped: z.boolean() }),
});
