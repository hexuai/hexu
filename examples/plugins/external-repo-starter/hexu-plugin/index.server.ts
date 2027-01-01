import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";

const execute = promisify(execFile);
const input = z.object({}).strict();
const output = z.object({ available: z.boolean(), version: z.string().nullable() });
const status = defineRpc({ name: "tool.status", input, output });
const refresh = defineRpc({ name: "tool.refresh", input, output });

export default function contribute(server: PluginServerContext) {
  let cached: z.infer<typeof output> | undefined;
  let probe: Promise<z.infer<typeof output>> | undefined;
  const inspect = () => {
    if (probe) return probe;
    probe = execute("git", ["--version"], { timeout: 3000, maxBuffer: 1024 }).then(
      ({ stdout }) => {
        const version = /^git version ([0-9][0-9A-Za-z.()-]*)/.exec(stdout)?.[1] ?? null;
        return { available: version !== null, version };
      },
      () => ({ available: false, version: null }),
    ).then((result) => {
      cached = result;
      probe = undefined;
      return result;
    });
    return probe;
  };
  server.handle(status, () => cached ?? inspect());
  server.handle(refresh, inspect);
  return () => {};
}
