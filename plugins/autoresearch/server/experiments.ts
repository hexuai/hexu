import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

const exec = promisify(execFile);
const tail = (text: string) => text.slice(-2000);
const MAX_SECONDARY_METRICS = 12;

export interface Configuration {
  goal: string;
  command: string;
  extraction: "regex" | "json";
  selector: string;
  direction: "minimize" | "maximize";
  budget: number;
}

export interface Entry {
  iteration: number;
  commit: string;
  metric: number | null;
  delta: number | null;
  decision: "keep" | "revert" | "error";
  stdout_tail: string;
  stderr_tail: string;
  duration_ms: number;
  hypothesis: string;
  timestamp_ms?: number;
  secondary_metrics?: Record<string, number>;
  run_id?: number;
}

export interface RunPoint {
  iteration: number;
  metric: number | null;
  delta: number | null;
  decision: "keep" | "revert" | "error";
  duration_ms: number;
  timestamp_ms?: number;
  commit: string;
  hypothesis: string;
  secondary_metrics?: Record<string, number>;
}

export interface RunSummary {
  run_id: number;
  goal: string;
  direction: "minimize" | "maximize";
  started_at_ms: number | null;
  baseline_metric: number | null;
  best_metric: number | null;
  iterations: number;
  points: RunPoint[];
}

type Event = { kind: "configure"; configuration: Configuration; timestamp_ms?: number }
  | { kind: "start" | "stop"; timestamp_ms?: number }
  | { kind: "entry"; entry: Entry };

export function extract(output: string, config: Configuration): number {
  let value: unknown;
  if (config.extraction === "json") {
    const json = JSON.parse(output);
    if (json && typeof json === "object" && Object.hasOwn(json, config.selector)) {
      value = json[config.selector];
    }
  } else {
    const match = new RegExp(config.selector, "m").exec(output);
    if (match?.[1]?.trim()) value = Number(match[1]);
  }
  if (typeof value !== "number" || !Number.isFinite(value)) throw new Error("Expected a finite metric.");
  return value;
}

export function extractSecondaryMetrics(output: string, config: Configuration): Record<string, number> | undefined {
  if (config.extraction !== "json") return undefined;
  try {
    const json = JSON.parse(output);
    if (!json || typeof json !== "object" || Array.isArray(json)) return undefined;
    const secondary: Record<string, number> = {};
    let count = 0;
    for (const [key, val] of Object.entries(json as Record<string, unknown>)) {
      if (key === config.selector) continue;
      if (typeof val === "number" && Number.isFinite(val)) {
        secondary[key.slice(0, 64)] = val;
        count++;
        if (count >= MAX_SECONDARY_METRICS) break;
      }
    }
    return count > 0 ? secondary : undefined;
  } catch {
    return undefined;
  }
}

const git = async (cwd: string, ...args: string[]) =>
  (await exec("git", args, { cwd, encoding: "utf8", timeout: 30_000 })).stdout.trim();

async function measure(cwd: string, entry: Entry, config: Configuration, best: number | null) {
  const started = Date.now();
  let directory = "";
  let checkout = "";
  try {
    directory = mkdtempSync(join(tmpdir(), "hexu-experiment-"));
    checkout = join(directory, "checkout");
    await git(cwd, "worktree", "add", "--detach", checkout, entry.commit);
    const result = await exec(config.command, [], {
      cwd: checkout, shell: true, encoding: "utf8", timeout: 300_000, maxBuffer: 1024 * 1024,
    });
    entry.stdout_tail = tail(result.stdout);
    entry.stderr_tail = tail(result.stderr);
    const metric = extract(result.stdout, config);
    const secondary = extractSecondaryMetrics(result.stdout, config);
    const delta = best === null ? null : metric - best;
    if (delta !== null && !Number.isFinite(delta)) throw new Error("Metric delta is out of range.");
    entry.metric = metric;
    entry.delta = delta;
    if (secondary) entry.secondary_metrics = secondary;
    entry.decision = best === null || (config.direction === "minimize" ? metric < best : metric > best)
      ? "keep" : "revert";
  } catch (failure) {
    const error = failure as Error & { stdout?: string; stderr?: string; killed?: boolean };
    entry.stdout_tail = tail(error.stdout ?? entry.stdout_tail);
    const message = error.killed ? "Command timed out." : error.stdout !== undefined
      ? "Command failed." : error.message;
    entry.stderr_tail = tail([error.stderr ?? entry.stderr_tail, message].filter(Boolean).join("\n"));
  } finally {
    if (directory) {
      try {
        if (existsSync(checkout)) await git(cwd, "worktree", "remove", "--force", checkout);
        rmSync(directory, { recursive: true, force: true });
      } catch {
        entry.metric = null;
        entry.delta = null;
        entry.decision = "error";
        entry.stderr_tail = tail(entry.stderr_tail + "\nCould not remove benchmark worktree: " + checkout);
      }
    }
    entry.duration_ms = Date.now() - started;
    entry.timestamp_ms = Date.now();
  }
  return entry;
}

function toRunPoint(entry: Entry): RunPoint {
  const pt: RunPoint = {
    iteration: entry.iteration,
    metric: entry.metric,
    delta: entry.delta,
    decision: entry.decision,
    duration_ms: entry.duration_ms,
    commit: entry.commit,
    hypothesis: entry.hypothesis,
  };
  if (entry.timestamp_ms !== undefined) pt.timestamp_ms = entry.timestamp_ms;
  if (entry.secondary_metrics) pt.secondary_metrics = entry.secondary_metrics;
  return pt;
}

export class Experiments {
  private busy = new Set<string>();

  constructor(private directory: string) {}

  private file(id: string) {
    return join(this.directory, createHash("sha256").update(id).digest("hex") + ".jsonl");
  }

  private append(id: string, event: Event) {
    appendFileSync(this.file(id), JSON.stringify(event) + "\n", { mode: 0o600 });
  }

  read(id: string, offset?: number) {
    let configuration: Configuration | null = null;
    let running = false;
    let entries: Entry[] = [];
    const runs: RunSummary[] = [];
    let currentRun: RunSummary | null = null;
    let nextRunId = 1;

    const finalizeRun = () => {
      if (currentRun && currentRun.points.length > 0) {
        runs.push(currentRun);
      }
      currentRun = null;
    };

    const file = this.file(id);
    if (existsSync(file)) {
      for (const line of readFileSync(file, "utf8").split("\n")) {
        if (!line) continue;
        const event = JSON.parse(line) as Event;
        switch (event.kind) {
          case "configure":
            finalizeRun();
            configuration = event.configuration;
            running = false;
            entries = [];
            break;
          case "start":
            finalizeRun();
            running = true;
            entries = [];
            currentRun = {
              run_id: nextRunId++,
              goal: configuration?.goal ?? "Experiment",
              direction: configuration?.direction ?? "minimize",
              started_at_ms: event.timestamp_ms ?? null,
              baseline_metric: null,
              best_metric: null,
              iterations: 0,
              points: [],
            };
            break;
          case "stop":
            running = false;
            break;
          case "entry": {
            const e = event.entry;
            entries.push(e);
            if (!currentRun) {
              currentRun = {
                run_id: e.run_id ?? nextRunId++,
                goal: configuration?.goal ?? "Experiment",
                direction: configuration?.direction ?? "minimize",
                started_at_ms: e.timestamp_ms ?? null,
                baseline_metric: null,
                best_metric: null,
                iterations: 0,
                points: [],
              };
            }
            if (currentRun.points.length === 0) {
              currentRun.baseline_metric = e.metric;
              if (currentRun.started_at_ms === null && e.timestamp_ms !== undefined) {
                currentRun.started_at_ms = e.timestamp_ms;
              }
            }
            if (e.decision === "keep" && e.metric !== null) {
              currentRun.best_metric = e.metric;
            }
            currentRun.points.push(toRunPoint(e));
            currentRun.iterations = Math.max(0, currentRun.points.length - 1);
            break;
          }
        }
      }
    }
    finalizeRun();

    const baseline = entries[0] ?? null;
    const kept = entries.filter((entry) => entry.decision === "keep");
    const best = kept[kept.length - 1] ?? null;
    const iterations = Math.max(0, entries.length - 1);
    const active = running && !!configuration && !!best && iterations < configuration.budget;
    return {
      configuration, active, baseline, best, iterations, total: entries.length, busy: this.busy.has(id),
      entries: offset === undefined ? entries.slice(-20) : entries.slice(offset, offset + 20),
      all_points: entries.map(toRunPoint),
      runs: runs.slice(-8),
    };
  }

  configure(id: string, configuration: Configuration) {
    const state = this.read(id);
    if (state.active || state.busy) throw new Error("Stop the current run before configuring another.");
    if (configuration.extraction === "regex") new RegExp(configuration.selector, "m");
    this.append(id, { kind: "configure", configuration, timestamp_ms: Date.now() });
  }

  stop(id: string) {
    if (this.busy.has(id)) throw new Error("Wait for the benchmark to finish before stopping.");
    if (this.read(id).active) this.append(id, { kind: "stop", timestamp_ms: Date.now() });
  }

  async run(id: string, cwd: string, candidate?: { commit: string; hypothesis: string }) {
    const state = this.read(id);
    if (!state.configuration) throw new Error("Configure the benchmark in Autoresearch first.");
    if (state.busy) throw new Error("A benchmark is already running.");
    if (candidate ? !state.active : state.active) {
      throw new Error(candidate ? "No active experiment run." : "Stop the current run before starting another.");
    }
    this.busy.add(id);
    try {
      const commit = await git(cwd, "rev-parse", "--verify", (candidate?.commit ?? "HEAD") + "^{commit}");
      const runId = candidate ? Math.max(1, state.runs.length) : state.runs.length + 1;
      if (candidate) {
        const parents = await git(cwd, "show", "-s", "--format=%P", commit);
        if (parents !== state.best?.commit) throw new Error("The candidate needs one parent, the best commit.");
      } else {
        this.append(id, { kind: "start", timestamp_ms: Date.now() });
      }
      const entry = await measure(cwd, {
        iteration: candidate ? state.iterations + 1 : 0,
        commit, metric: null, delta: null, decision: "error", stdout_tail: "", stderr_tail: "",
        duration_ms: 0, hypothesis: candidate?.hypothesis ?? "Baseline",
        run_id: runId,
      }, state.configuration, candidate ? state.best?.metric ?? null : null);
      this.append(id, { kind: "entry", entry });
      return entry;
    } finally {
      this.busy.delete(id);
    }
  }
}
