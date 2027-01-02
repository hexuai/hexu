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
