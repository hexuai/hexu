import type { Configuration, Entry, RunPoint, RunSummary } from "../server/experiments";

export type Direction = "minimize" | "maximize";
export type XAxisMode = "iteration" | "elapsed";
export type AnalyticsTab = "curve" | "waterfall" | "pareto" | "distribution" | "runs";

export interface DashboardSummary {
  baseline: number | null;
  best: number | null;
  deltaRaw: number | null;
  improvementPct: number | null;
  speedupFactor: number | null;
  keepRatePct: number | null;
  keptCount: number;
  revertedCount: number;
  errorCount: number;
  candidateCount: number;
  iterations: number;
  budget: number;
  bestCommit: string | null;
  bestCommitShort: string | null;
  sparklineValues: number[];
  medianDurationMs: number | null;
  p95DurationMs: number | null;
  secondaryMetricKeys: string[];
}

export interface XYPoint {
  x: number;
  y: number;
}

export interface HistogramBin {
  start: number;
  end: number;
  count: number;
}

export interface DistributionStats {
  count: number;
  min: number;
  max: number;
  mean: number;
  stddev: number;
  p50: number;
  p95: number;
  p99: number;
}

export interface HistogramData {
  bins: HistogramBin[];
  stats: DistributionStats | null;
  maxCount: number;
}

export interface WaterfallBar {
  iteration: number;
  label: string;
  rawDelta: number;
  pctDelta: number;
  decision: "keep" | "revert" | "error";
  hypothesis: string;
  commit: string;
}

export function formatNumber(val: number | null | undefined, digits = 3): string {
  if (val == null || !Number.isFinite(val)) return "Pending";
  const abs = Math.abs(val);
  if (abs === 0) return "0";
  if (abs >= 1e6) return (val / 1e6).toFixed(2) + "M";
  if (abs >= 1e4) return (val / 1e3).toFixed(1) + "k";
  if (abs < 1e-3) return val.toExponential(2);
  if (abs >= 100) return trimZeros(val.toFixed(1));
  if (abs >= 10) return trimZeros(val.toFixed(2));
  return trimZeros(val.toFixed(digits));
}

export function formatDuration(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return "-";
  if (ms < 1000) return Math.round(ms) + " ms";
  if (ms < 60_000) return (ms / 1000).toFixed(1) + " s";
  return (ms / 60_000).toFixed(1) + " m";
}

function trimZeros(text: string): string {
  if (!text.includes(".")) return text;
  let out = text;
  while (out.endsWith("0")) out = out.slice(0, -1);
  if (out.endsWith(".")) out = out.slice(0, -1);
  return out === "-0" ? "0" : out;
}

export function exactQuantile(sorted: number[], q: number): number | null {
  if (sorted.length === 0 || !Number.isFinite(q)) return null;
  const clamped = Math.max(0, Math.min(1, q));
  if (sorted.length === 1) return sorted[0];
  const pos = clamped * (sorted.length - 1);
  const lo = Math.floor(pos);
  const hi = Math.ceil(pos);
  const frac = pos - lo;
  return sorted[lo] + frac * (sorted[hi] - sorted[lo]);
}

export function computeHistogram(values: number[], requestedBins?: number): HistogramData {
  const sorted = values.filter((v) => Number.isFinite(v)).sort((a, b) => a - b);
  if (sorted.length === 0) return { bins: [], stats: null, maxCount: 0 };
  const n = sorted.length;
  const min = sorted[0];
  const max = sorted[n - 1];
  const mean = sorted.reduce((acc, v) => acc + v, 0) / n;
  const variance = sorted.reduce((acc, v) => acc + (v - mean) * (v - mean), 0) / n;
  const stats: DistributionStats = {
    count: n,
    min,
    max,
    mean,
    stddev: Math.sqrt(variance),
    p50: exactQuantile(sorted, 0.5) ?? min,
    p95: exactQuantile(sorted, 0.95) ?? max,
    p99: exactQuantile(sorted, 0.99) ?? max,
  };
  const span = max - min;
  if (span <= 1e-12) {
    const pad = Math.abs(min) > 1e-9 ? Math.abs(min) * 0.05 : 0.5;
    return {
      bins: [{ start: min - pad, end: max + pad, count: n }],
      stats,
      maxCount: n,
    };
  }
  const binCount = requestedBins
    ? Math.max(1, Math.min(64, Math.floor(requestedBins)))
    : Math.max(4, Math.min(20, Math.ceil(Math.log2(n)) + 1));
  const width = span / binCount;
  const bins: HistogramBin[] = Array.from({ length: binCount }, (_, i) => ({
    start: min + i * width,
    end: i + 1 === binCount ? max : min + (i + 1) * width,
    count: 0,
  }));
  for (const v of sorted) {
    const idx = Math.min(binCount - 1, Math.floor((v - min) / width));
    bins[idx].count += 1;
  }
  const maxCount = bins.reduce((m, b) => Math.max(m, b.count), 0);
  return { bins, stats, maxCount };
}

export function computeEma(points: XYPoint[], alpha: number): XYPoint[] {
  if (points.length === 0 || !Number.isFinite(alpha) || alpha <= 0 || alpha >= 1) {
    return points.slice();
  }
  const out: XYPoint[] = [{ x: points[0].x, y: points[0].y }];
  let acc = points[0].y;
  for (let i = 1; i < points.length; i++) {
    acc = alpha * points[i].y + (1 - alpha) * acc;
    out.push({ x: points[i].x, y: acc });
  }
  return out;
}

export function computeBestFrontier(points: XYPoint[], direction: Direction): XYPoint[] {
  const valid = points.filter((p) => Number.isFinite(p.x) && Number.isFinite(p.y)).sort((a, b) => a.x - b.x);
  if (valid.length === 0) return [];
  const out: XYPoint[] = [{ x: valid[0].x, y: valid[0].y }];
  let best = valid[0].y;
  for (let i = 1; i < valid.length; i++) {
    const pt = valid[i];
    const better = direction === "minimize" ? pt.y < best : pt.y > best;
    if (better) {
      out.push({ x: pt.x, y: best });
      best = pt.y;
      out.push({ x: pt.x, y: best });
    } else {
      out.push({ x: pt.x, y: best });
    }
  }
  return out;
}

export function computeParetoIndices(points: XYPoint[], xDir: Direction, yDir: Direction): number[] {
  const indexed = points
    .map((p, i) => ({ i, x: p.x, y: p.y }))
    .filter((p) => Number.isFinite(p.x) && Number.isFinite(p.y));
  indexed.sort((a, b) => {
    const cx = xDir === "minimize" ? a.x - b.x : b.x - a.x;
    if (cx !== 0) return cx;
    return yDir === "minimize" ? a.y - b.y : b.y - a.y;
  });
  const frontier: Array<{ i: number; x: number }> = [];
  let bestY = yDir === "minimize" ? Infinity : -Infinity;
  for (const pt of indexed) {
    const betterY = yDir === "minimize" ? pt.y < bestY : pt.y > bestY;
    if (betterY) {
      bestY = pt.y;
      frontier.push({ i: pt.i, x: pt.x });
    }
  }
  frontier.sort((a, b) => a.x - b.x);
  return frontier.map((f) => f.i);
}

export function elapsedSeconds(points: RunPoint[]): number[] {
  if (points.length === 0) return [];
  const hasTs = points.every((p) => typeof p.timestamp_ms === "number" && Number.isFinite(p.timestamp_ms));
  if (hasTs) {
    const t0 = points[0].timestamp_ms!;
    return points.map((p) => Math.max(0, (p.timestamp_ms! - t0) / 1000));
  }
  let acc = 0;
  return points.map((p, i) => {
    if (i > 0) acc += Math.max(0, p.duration_ms) / 1000;
    return acc;
  });
}

export function computeWaterfall(points: RunPoint[], direction: Direction): WaterfallBar[] {
  const bars: WaterfallBar[] = [];
  let runningBest: number | null = null;
  for (const pt of points) {
    if (pt.metric === null || !Number.isFinite(pt.metric)) continue;
    if (runningBest === null) {
      runningBest = pt.metric;
      continue;
    }
    const rawDelta = pt.delta !== null && Number.isFinite(pt.delta) ? pt.delta : pt.metric - runningBest;
    const denom = Math.abs(runningBest) > 1e-12 ? Math.abs(runningBest) : 1;
    const pctDelta = (rawDelta / denom) * 100;
    bars.push({
      iteration: pt.iteration,
      label: "#" + pt.iteration,
      rawDelta,
      pctDelta,
      decision: pt.decision,
      hypothesis: pt.hypothesis,
      commit: pt.commit,
    });
    const improved = direction === "minimize" ? pt.metric < runningBest : pt.metric > runningBest;
    if (pt.decision === "keep" && improved) {
      runningBest = pt.metric;
    }
  }
  return bars;
}

export function computeSummary(
  points: RunPoint[],
  baseline: Entry | null,
  best: Entry | null,
  config: Configuration | null,
  iterations: number,
): DashboardSummary {
  const direction: Direction = config?.direction ?? "minimize";
  const baseVal = baseline?.metric ?? points[0]?.metric ?? null;
  const bestVal = best?.metric ?? null;

  let deltaRaw: number | null = null;
  let improvementPct: number | null = null;
  let speedupFactor: number | null = null;

  if (baseVal !== null && bestVal !== null && Number.isFinite(baseVal) && Number.isFinite(bestVal)) {
    deltaRaw = bestVal - baseVal;
    if (Math.abs(baseVal) > 1e-12) {
      improvementPct = ((bestVal - baseVal) / Math.abs(baseVal)) * 100;
    }
    if (baseVal > 0 && bestVal > 0) {
      speedupFactor = direction === "minimize" ? baseVal / bestVal : bestVal / baseVal;
    }
  }

  const candidates = points.filter((p) => p.iteration > 0);
  const keptCount = candidates.filter((p) => p.decision === "keep").length;
  const revertedCount = candidates.filter((p) => p.decision === "revert").length;
  const errorCount = candidates.filter((p) => p.decision === "error").length;
  const keepRatePct = candidates.length > 0 ? (keptCount / candidates.length) * 100 : null;

  const durations = points.map((p) => p.duration_ms).filter((d) => Number.isFinite(d) && d >= 0).sort((a, b) => a - b);
  const secondarySet = new Set<string>();
  for (const pt of points) {
    if (pt.secondary_metrics) {
      for (const k of Object.keys(pt.secondary_metrics)) secondarySet.add(k);
    }
  }

  return {
    baseline: baseVal,
    best: bestVal,
    deltaRaw,
    improvementPct,
    speedupFactor,
    keepRatePct,
    keptCount,
    revertedCount,
    errorCount,
    candidateCount: candidates.length,
    iterations,
    budget: config?.budget ?? 0,
    bestCommit: best?.commit ?? null,
    bestCommitShort: best?.commit ? best.commit.slice(0, 8) : null,
    sparklineValues: points.filter((p) => p.metric !== null && Number.isFinite(p.metric)).map((p) => p.metric!),
    medianDurationMs: exactQuantile(durations, 0.5),
    p95DurationMs: exactQuantile(durations, 0.95),
    secondaryMetricKeys: Array.from(secondarySet),
  };
}

export function formatImprovementBadge(summary: DashboardSummary, direction: Direction): {
  text: string;
  tone: "success" | "danger" | "neutral";
} {
  if (summary.improvementPct === null) return { text: "No delta", tone: "neutral" };
  const improved = direction === "minimize" ? summary.improvementPct < 0 : summary.improvementPct > 0;
  const arrow = summary.improvementPct < 0 ? "↓ " : summary.improvementPct > 0 ? "↑ " : "";
  const pct = Math.abs(summary.improvementPct).toFixed(1) + "%";
  const mult = summary.speedupFactor && summary.speedupFactor > 1.01
    ? " (" + summary.speedupFactor.toFixed(2) + "x)"
    : "";
  return {
    text: arrow + pct + mult,
    tone: Math.abs(summary.improvementPct) < 0.05 ? "neutral" : improved ? "success" : "danger",
  };
}

/** Builds declarative `hexu.ui.elements@1` specs for native 120fps GPU rendering in `hexu-ui`. */
export function buildDeclarativeSpecs(opts: {
  points: RunPoint[];
  runs: RunSummary[];
  baseline: Entry | null;
  best: Entry | null;
  config: Configuration | null;
  iterations: number;
  xAxis: XAxisMode;
  logScale: boolean;
  emaAlpha: number;
  showFrontier: boolean;
  paretoXKey: string;
  selectedIteration: number | null;
}) {
  const { points, runs, baseline, best, config, iterations, xAxis, logScale, emaAlpha, showFrontier, paretoXKey } = opts;
  const direction: Direction = config?.direction ?? "minimize";
  const summary = computeSummary(points, baseline, best, config, iterations);
  const badge = formatImprovementBadge(summary, direction);
  const elapsed = elapsedSeconds(points);

  const metricGrid = {
    kind: "metric_grid",
    id: "ar_hero_kpis",
    columns: 6,
    cards: [
      {
        id: "ar_baseline",
        label: "Baseline",
        value: formatNumber(summary.baseline),
        delta: "iter #0",
        deltaTone: "neutral",
        caption: baseline?.commit ? baseline.commit.slice(0, 8) : "Not run",
      },
      {
        id: "ar_best",
        label: "Best Achieved",
        value: formatNumber(summary.best),
        delta: badge.text,
        deltaTone: badge.tone,
        caption: summary.speedupFactor && summary.speedupFactor > 1.01
          ? summary.speedupFactor.toFixed(2) + "x " + (direction === "minimize" ? "reduction" : "gain")
          : direction === "minimize" ? "Lower is better" : "Higher is better",
        sparkline: summary.sparklineValues.length >= 2
          ? { values: summary.sparklineValues, baseline: summary.baseline, tone: badge.tone === "danger" ? "danger" : "success" }
          : undefined,
      },
      {
        id: "ar_keep_rate",
        label: "Keep Rate",
        value: summary.keepRatePct === null ? "-" : summary.keepRatePct.toFixed(0) + "%",
        delta: `${summary.keptCount} / ${summary.candidateCount} kept`,
        deltaTone: summary.keptCount > 0 ? "accent" : "neutral",
        caption: `${summary.revertedCount} reverted, ${summary.errorCount} error`,
      },
      {
        id: "ar_iters",
        label: "Iterations",
        value: `${summary.iterations} / ${summary.budget}`,
        delta: summary.medianDurationMs != null ? "p50 " + formatDuration(summary.medianDurationMs) : "",
        deltaTone: "info",
        caption: summary.p95DurationMs != null ? "p95 " + formatDuration(summary.p95DurationMs) : "Eval timing",
      },
      {
        id: "ar_commit",
        label: "Best Commit",
        value: summary.bestCommitShort ?? "-",
        delta: direction,
        deltaTone: "neutral",
        caption: best?.hypothesis ? best.hypothesis.slice(0, 42) : "Awaiting run",
      },
    ],
  };

  let runningBest = summary.baseline;
  const curvePoints = points.map((pt, idx) => {
    const x = xAxis === "elapsed" ? Number(elapsed[idx].toFixed(2)) : pt.iteration;
    const y = pt.metric ?? (runningBest ?? 0);
    const deltaPct = pt.delta !== null && runningBest && Math.abs(runningBest) > 1e-12
      ? Number(((pt.delta / Math.abs(runningBest)) * 100).toFixed(2))
      : undefined;
    if (pt.decision === "keep" && pt.metric !== null) runningBest = pt.metric;
    return {
      x,
      y,
      label: `#${pt.iteration} (${pt.commit.slice(0, 7)})`,
      annotation: pt.hypothesis,
      status: pt.decision === "keep" ? "kept" : pt.decision === "revert" ? "reverted" : "error",
      deltaPct,
    };
  });

  const linePlot = {
    kind: "line_plot",
    id: "ar_primary_curve",
    title: config?.goal ? `Optimization Trajectory: ${config.goal}` : "Optimization Trajectory",
    subtitle: xAxis === "elapsed" ? "Elapsed wall-clock seconds" : "Iteration index",
    xLabel: xAxis === "elapsed" ? "Elapsed (s)" : "Iteration",
    yLabel: config?.selector || "Metric",
    scaleY: logScale ? "log10" : "linear",
    showLogToggle: true,
    emaAlpha,
    showEmaControl: true,
    showBestFrontier: showFrontier,
    direction,
    baseline: summary.baseline,
    baselineLabel: "Baseline",
    height: 270,
    allowZoom: true,
    series: [
      {
        id: "active_run",
        label: "Metric",
        showMarkers: true,
        points: curvePoints,
      },
    ],
  };

  const wfBars = computeWaterfall(points, direction);
  const waterfallChart = {
    kind: "bar_chart",
    id: "ar_waterfall",
    title: "Per-Iteration Improvement Waterfall",
    subtitle: "Percent delta vs preceding best",
    xLabel: "Iteration",
    yLabel: "Delta (%)",
    yUnit: "%",
    mode: "waterfall",
    direction,
    height: 240,
    bars: wfBars.map((b) => ({
      id: String(b.iteration),
      label: b.label,
      value: Number(b.pctDelta.toFixed(2)),
      deltaLabel: (b.pctDelta > 0 ? "+" : "") + b.pctDelta.toFixed(1) + "%",
      annotation: `${b.hypothesis} (${b.commit.slice(0, 7)})`,
    })),
  };

  const scatterKept: Array<Record<string, unknown>> = [];
  const scatterReverted: Array<Record<string, unknown>> = [];
  for (const pt of points) {
    if (pt.metric === null) continue;
    const xVal = paretoXKey === "duration_s"
      ? pt.duration_ms / 1000
      : pt.secondary_metrics?.[paretoXKey];
    if (xVal === undefined || !Number.isFinite(xVal)) continue;
    const item = {
      x: Number(xVal.toFixed(4)),
      y: pt.metric,
      label: `#${pt.iteration} (${pt.commit.slice(0, 7)})`,
      annotation: pt.hypothesis,
      status: pt.decision === "keep" ? "kept" : "reverted",
    };
    if (pt.decision === "keep") scatterKept.push(item);
    else scatterReverted.push(item);
  }
  const paretoScatter = {
    kind: "scatter_plot",
    id: "ar_pareto",
    title: `Pareto Tradeoff: ${paretoXKey === "duration_s" ? "Eval Duration (s)" : paretoXKey} vs Metric`,
    subtitle: "Non-dominated candidates highlighted on the frontier",
    xLabel: paretoXKey === "duration_s" ? "Eval Duration (s)" : paretoXKey,
    yLabel: config?.selector || "Metric",
    xUnit: paretoXKey === "duration_s" ? "s" : "",
    showPareto: true,
    xDirection: "minimize",
    yDirection: direction,
    height: 250,
    groups: [
      { id: "kept", label: "Kept", marker: "circle", points: scatterKept },
      ...(scatterReverted.length > 0 ? [{ id: "reverted", label: "Reverted", marker: "hollow_circle", points: scatterReverted }] : []),
    ],
  };

  const durationHistogram = {
    kind: "histogram",
    id: "ar_duration_hist",
    title: "Benchmark Duration Distribution",
    subtitle: "Wall-clock evaluation timing with p50, p95, p99 markers",
    xLabel: "Duration (ms)",
    yLabel: "Count",
    unit: "ms",
    values: points.map((p) => p.duration_ms).filter((d) => Number.isFinite(d) && d >= 0),
    showQuantiles: true,
    showStats: true,
    height: 230,
  };

  const multiRunOverlay = {
    kind: "line_plot",
    id: "ar_multi_run",
    title: "Multi-Run Comparison Overlay",
    subtitle: `${runs.length} recorded run${runs.length === 1 ? "" : "s"} in this workspace`,
    xLabel: "Iteration",
    yLabel: config?.selector || "Metric",
    scaleY: logScale ? "log10" : "linear",
    showLogToggle: true,
    showEmaControl: true,
    showBestFrontier: false,
    direction,
    height: 260,
    series: runs.map((r) => ({
      id: `run_${r.run_id}`,
      label: `Run #${r.run_id}${r.best_metric != null ? ` (best ${formatNumber(r.best_metric)})` : ""}`,
      showMarkers: r.points.length <= 40,
      points: r.points
        .filter((pt) => pt.metric !== null)
        .map((pt) => ({
          x: pt.iteration,
          y: pt.metric!,
          label: `Run #${r.run_id} #${pt.iteration}`,
          annotation: pt.hypothesis,
          status: pt.decision === "keep" ? "kept" : pt.decision === "revert" ? "reverted" : "error",
        })),
    })),
  };

  const diffStrip = summary.baseline !== null && summary.best !== null
    ? {
        kind: "diff_strip",
        label: "Best vs Baseline",
        before: formatNumber(summary.baseline),
        after: formatNumber(summary.best),
        delta: badge.text,
        tone: badge.tone,
      }
    : null;

  return {
    summary,
    metricGrid,
    linePlot,
    waterfallChart,
    paretoScatter,
    durationHistogram,
    multiRunOverlay,
    diffStrip,
  };
}

export function exportCsv(entries: RunPoint[]): string {
  const esc = (v: unknown) => {
    const s = v == null ? "" : String(v);
    return /[",\n\r]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
  };
  const header = ["iteration", "decision", "metric", "delta", "duration_ms", "timestamp_ms", "commit", "hypothesis"].join(",");
  const rows = entries.map((e) =>
    [e.iteration, e.decision, e.metric ?? "", e.delta ?? "", e.duration_ms, e.timestamp_ms ?? "", e.commit, e.hypothesis]
      .map(esc)
      .join(","),
  );
  return [header, ...rows].join("\n") + "\n";
}

export function exportJsonl(entries: RunPoint[]): string {
  return entries.map((e) => JSON.stringify(e)).join("\n") + (entries.length ? "\n" : "");
}
