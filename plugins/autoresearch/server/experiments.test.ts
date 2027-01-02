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
    expect(restarted.all_points).toHaveLength(4);
    expect(restarted.runs).toHaveLength(1);
    expect(restarted.runs[0].baseline_metric).toBe(10);
    expect(restarted.runs[0].best_metric).toBe(8);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("captures secondary JSON metrics, wall-clock timestamps, and multi-run history", async () => {
  const root = mkdtempSync(join(tmpdir(), "autoresearch-multi-"));
  const cwd = join(root, "workspace");
  const data = join(root, "data");
  mkdirSync(cwd);
  mkdirSync(data);
  const git = (...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
  const save = (payload: Record<string, number>) => {
    writeFileSync(join(cwd, "metric.json"), JSON.stringify(payload));
    git("add", "metric.json");
    git("commit", "-qm", JSON.stringify(payload));
    return git("rev-parse", "HEAD");
  };
  try {
    git("init", "-q");
    git("config", "user.email", "test@example.com");
    git("config", "user.name", "Test");
    save({ val_loss: 2.5, memory_mb: 820, throughput: 410 });
    const experiments = new Experiments(data);
    experiments.configure("ws", {
      goal: "Lower val_loss",
      command: "cat metric.json",
      extraction: "json",
      selector: "val_loss",
      direction: "minimize",
      budget: 5,
    });
    const base1 = await experiments.run("ws", cwd);
    expect(base1.timestamp_ms).toBeGreaterThan(0);
    expect(base1.secondary_metrics).toEqual({ memory_mb: 820, throughput: 410 });
    const c1 = save({ val_loss: 2.1, memory_mb: 790, throughput: 460 });
    await experiments.run("ws", cwd, { commit: c1, hypothesis: "Fuse layer norm" });
    experiments.stop("ws");

    // Start a second run to verify multi-run overlay tracking
    await experiments.run("ws", cwd);
    const snap = experiments.read("ws");
    expect(snap.runs).toHaveLength(2);
    expect(snap.runs[0].points).toHaveLength(2);
    expect(snap.runs[1].points).toHaveLength(1);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
