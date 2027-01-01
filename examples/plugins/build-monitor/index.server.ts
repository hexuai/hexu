import { defineRpc } from "@getpaseo/plugin";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { z } from "zod";

const build = z.object({
  id: z.string(),
  name: z.string(),
  state: z.enum(["running", "passed", "failed"]),
  log: z.array(z.string()),
});
const feed = z.object({ builds: z.array(build) });
const status = defineRpc({ name: "builds.status", input: z.object({}), output: feed });
const refresh = defineRpc({ name: "builds.refresh", input: z.object({}), output: feed });
const retry = defineRpc({ name: "builds.retry", input: z.object({ id: z.string().min(1).max(32) }), output: feed });

export default function contribute(server: PluginServerContext) {
  let attempt = 1;
  let startedAt: number | null = null;

  const snapshot = (): z.infer<typeof feed> => {
    const current = { id: "tests-" + attempt, name: "Unit tests · attempt " + attempt };
    const elapsed = startedAt === null ? null : Date.now() - startedAt;
    let tests: z.infer<typeof build>;
    if (elapsed === null) {
      tests = { ...current, state: "failed", log: ["Checkout complete", "Test service unavailable", "Exit code 1"] };
    } else if (elapsed < 6000) {
      const log = elapsed < 2000 ? ["Checkout complete"] : ["Checkout complete", "Running unit tests"];
      tests = { ...current, state: "running", log };
    } else {
      tests = { ...current, state: "passed", log: ["Checkout complete", "Running unit tests", "18 tests passed"] };
    }
    return { builds: [tests, { id: "lint-1", name: "Lint", state: "passed", log: ["No diagnostics"] }] };
  };
  server.handle(status, snapshot);
  server.handle(refresh, snapshot);
  server.handle(retry, ({ id }) => {
    const job = snapshot().builds.find((entry) => entry.id === id);
    if (job?.state !== "failed") throw new Error("Only the current failed build can be retried.");
    attempt += 1;
    startedAt = Date.now();
    return snapshot();
  });
  return () => {};
}
