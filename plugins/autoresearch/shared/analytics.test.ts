import { expect, test } from "bun:test";
import type { Configuration, Entry, RunPoint, RunSummary } from "../server/experiments";
import {
  buildDeclarativeSpecs,
  computeBestFrontier,
  computeEma,
  computeHistogram,
  computeParetoIndices,
  computeSummary,
  computeWaterfall,
  exportCsv,
  exportJsonl,
  formatImprovementBadge,
} from "./analytics";
import {
  renderHistogramSvg,
  renderLinePlotSvg,
  renderMultiRunSvg,
  renderParetoScatterSvg,
  renderWaterfallSvg,
} from "./svg";

const cfg: Configuration = {
  goal: "Reduce validation loss",
  command: "python eval.py",
  extraction: "json",
  selector: "val_loss",
  direction: "minimize",
  budget: 12,
};

const points: RunPoint[] = [
  { iteration: 0, metric: 2.48, delta: null, decision: "keep", duration_ms: 12100, timestamp_ms: 1000, commit: "9a2f1c0000000000000000000000000000000000", hypothesis: "Baseline", secondary_metrics: { memory_mb: 820 } },
  { iteration: 1, metric: 2.29, delta: -0.19, decision: "keep", duration_ms: 13000, timestamp_ms: 15000, commit: "1b2c3d0000000000000000000000000000000000", hypothesis: "Linear warmup", secondary_metrics: { memory_mb: 830 } },
  { iteration: 2, metric: 2.34, delta: 0.05, decision: "revert", duration_ms: 15800, timestamp_ms: 32000, commit: "2c3d4e0000000000000000000000000000000000", hypothesis: "High LR", secondary_metrics: { memory_mb: 910 } },
  { iteration: 3, metric: null, delta: null, decision: "error", duration_ms: 4200, timestamp_ms: 38000, commit: "3d4e5f0000000000000000000000000000000000", hypothesis: "OOM batch size" },
  { iteration: 4, metric: 1.92, delta: -0.37, decision: "keep", duration_ms: 14200, timestamp_ms: 54000, commit: "4e5f600000000000000000000000000000000000", hypothesis: "Cosine decay + RMSNorm", secondary_metrics: { memory_mb: 790 } },
  { iteration: 5, metric: 1.70, delta: -0.22, decision: "keep", duration_ms: 16400, timestamp_ms: 72000, commit: "5f60710000000000000000000000000000000000", hypothesis: "SwiGLU + RoPE", secondary_metrics: { memory_mb: 805 } },
];

test("computes hero KPI summary, speedup factor, keep rate, and secondary metrics", () => {
  const baseline = { ...points[0], stdout_tail: "", stderr_tail: "" } as Entry;
  const best = { ...points[5], stdout_tail: "", stderr_tail: "" } as Entry;
  const summary = computeSummary(points, baseline, best, cfg, 5);

  expect(summary.baseline).toBe(2.48);
  expect(summary.best).toBe(1.70);
  expect(summary.improvementPct).toBeCloseTo(-31.45, 1);
  expect(summary.speedupFactor).toBeCloseTo(2.48 / 1.70, 3);
  expect(summary.keptCount).toBe(3);
  expect(summary.revertedCount).toBe(1);
  expect(summary.errorCount).toBe(1);
  expect(summary.keepRatePct).toBeCloseTo(60, 1);
  expect(summary.secondaryMetricKeys).toEqual(["memory_mb"]);

  const badge = formatImprovementBadge(summary, "minimize");
  expect(badge.tone).toBe("success");
  expect(badge.text).toContain("31.5%");
  expect(badge.text).toContain("1.46x");
});

test("computes EMA, best-so-far frontier, waterfall, Pareto frontier, and exact quantiles", () => {
  const ema = computeEma([{ x: 0, y: 10 }, { x: 1, y: 8 }, { x: 2, y: 6 }], 0.5);
  expect(ema.map((p) => p.y)).toEqual([10, 9, 7.5]);

  const front = computeBestFrontier([{ x: 0, y: 10 }, { x: 1, y: 12 }, { x: 2, y: 7 }], "minimize");
  expect(front[0]).toEqual({ x: 0, y: 10 });
  expect(front[front.length - 1]).toEqual({ x: 2, y: 7 });

  const wf = computeWaterfall(points, "minimize");
  expect(wf.length).toBe(4);
  expect(wf[0].iteration).toBe(1);
  expect(wf[0].pctDelta).toBeLessThan(0);

  const pareto = computeParetoIndices([
    { x: 12, y: 2.48 },
    { x: 13, y: 2.29 },
    { x: 16, y: 2.34 }, // dominated
    { x: 14, y: 1.92 },
  ], "minimize", "minimize");
  expect(pareto).toEqual([0, 1, 3]);

  const hist = computeHistogram([10, 20, 30, 40, 50, 60, 70, 80, 90, 100], 5);
  expect(hist.stats?.p50).toBeCloseTo(55, 5);
  expect(hist.stats?.p95).toBeCloseTo(95.5, 5);
  expect(hist.stats?.p99).toBeCloseTo(99.1, 5);
});

test("builds declarative hexu.ui.elements@1 specs, valid SVGs, and CSV/JSONL exports", () => {
  const baseline = { ...points[0], stdout_tail: "", stderr_tail: "" } as Entry;
  const best = { ...points[5], stdout_tail: "", stderr_tail: "" } as Entry;
  const runs: RunSummary[] = [{
    run_id: 1,
    goal: cfg.goal,
    direction: cfg.direction,
    started_at_ms: 1000,
    baseline_metric: 2.48,
    best_metric: 1.70,
    iterations: 5,
    points,
  }];
  const specs = buildDeclarativeSpecs({
    points, runs, baseline, best, config: cfg, iterations: 5,
    xAxis: "elapsed", logScale: true, emaAlpha: 0.3, showFrontier: true,
    paretoXKey: "memory_mb", selectedIteration: 5,
  });
  expect(specs.metricGrid.kind).toBe("metric_grid");
  expect(specs.linePlot.kind).toBe("line_plot");
  expect(specs.linePlot.scaleY).toBe("log10");
  expect(specs.waterfallChart.kind).toBe("bar_chart");
  expect(specs.paretoScatter.kind).toBe("scatter_plot");
  expect(specs.durationHistogram.kind).toBe("histogram");
  expect(specs.multiRunOverlay.kind).toBe("line_plot");

  for (const svg of [
    renderLinePlotSvg({ points, direction: "minimize", baseline: 2.48, xAxis: "iteration", logScale: true, emaAlpha: 0.3, showFrontier: true }),
    renderWaterfallSvg({ points, direction: "minimize" }),
    renderParetoScatterSvg({ points, direction: "minimize", xKey: "duration_s" }),
    renderHistogramSvg({ values: points.map((p) => p.duration_ms), unit: "ms" }),
    renderMultiRunSvg({ runs, logScale: false }),
  ]) {
    expect(svg.startsWith("<svg ")).toBe(true);
    expect(svg.endsWith("</svg>")).toBe(true);
  }

  const csv = exportCsv(points);
  expect(csv.split("\n")[0]).toContain("iteration,decision,metric");
  const jsonl = exportJsonl(points).trim().split("\n");
  expect(jsonl).toHaveLength(points.length);
  expect(JSON.parse(jsonl[0]).iteration).toBe(0);
});
