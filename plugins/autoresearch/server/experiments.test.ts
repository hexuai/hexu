import { expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Experiments, extract, type Configuration } from "./experiments";

const config: Configuration = {
  goal: "Reduce latency",
  command: "cat metric",
  extraction: "regex",
  selector: "latency=(\\S+)",
  direction: "minimize",
  budget: 3,
};

test("requires a finite metric from a capture or a numeric JSON property", () => {
  expect(extract("latency=-1.5e2", config)).toBe(-150);
  const json = { ...config, extraction: "json" as const, selector: "metric" };
  expect(extract('{"metric":0}', json)).toBe(0);
  expect(() => extract('{"metric":"0"}', json)).toThrow();
  expect(() => extract("latency=Infinity", config)).toThrow();
  expect(() => extract("latency=   ", config)).toThrow();
});

test("records baseline, improvement, regression and error without changing the workspace", async () => {
  const root = mkdtempSync(join(tmpdir(), "autoresearch-test-"));
  const cwd = join(root, "workspace");
  const data = join(root, "data");
  mkdirSync(cwd);
  mkdirSync(data);
  const git = (...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
  const save = (value: string) => {
    writeFileSync(join(cwd, "metric"), value);
    git("add", "metric");
    git("commit", "-qm", value);
    return git("rev-parse", "HEAD");
  };
  try {
    git("init", "-q");
    git("config", "user.email", "test@example.com");
    git("config", "user.name", "Test");
    save("latency=10");
    const experiments = new Experiments(data);
    experiments.configure("workspace", config);
    expect(await experiments.run("workspace", cwd)).toMatchObject({ iteration: 0, metric: 10, decision: "keep" });
    const best = save("latency=8");
    const pending = experiments.run("workspace", cwd, { commit: best, hypothesis: "Reduce allocations" });
    await expect(experiments.run("workspace", cwd, { commit: best, hypothesis: "Duplicate" })).rejects.toThrow("already running");
    expect(await pending).toMatchObject({ iteration: 1, metric: 8, delta: -2, decision: "keep" });
    const worse = save("latency=9");
    expect(await experiments.run("workspace", cwd, { commit: worse, hypothesis: "Reuse buffer" })).toMatchObject({
      iteration: 2, metric: 9, delta: 1, decision: "revert",
    });
    expect(git("rev-parse", "HEAD")).toBe(worse);
    await expect(experiments.run("workspace", cwd, { commit: best, hypothesis: "Invalid parent" })).rejects.toThrow("one parent");
    git("switch", "-q", "--detach", best);
    const broken = save("no metric");
    writeFileSync(join(cwd, "metric"), "local edit");
    expect(await experiments.run("workspace", cwd, { commit: broken, hypothesis: "Broken benchmark" })).toMatchObject({
      iteration: 3, metric: null, decision: "error", stdout_tail: "no metric",
    });
    expect(readFileSync(join(cwd, "metric"), "utf8")).toBe("local edit");
    expect(git("worktree", "list", "--porcelain").split("worktree ")).toHaveLength(2);
    expect(readdirSync(data)).toHaveLength(1);
    const restarted = new Experiments(data).read("workspace", 0);
    expect(restarted).toMatchObject({ active: false, total: 4, best: { commit: best } });
    expect(restarted.entries.map((entry) => entry.decision)).toEqual(["keep", "keep", "revert", "error"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
