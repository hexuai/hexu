import type { RunPoint, RunSummary } from "../server/experiments";
import {
  computeBestFrontier,
  computeEma,
  computeHistogram,
  computeParetoIndices,
  computeWaterfall,
  elapsedSeconds,
  formatNumber,
  type Direction,
  type XAxisMode,
} from "./analytics";

export interface SvgTheme {
  bg: string;
  plotBg: string;
  grid: string;
  border: string;
  text: string;
  muted: string;
  accent: string;
  success: string;
  warning: string;
  danger: string;
}

export const DARK_SVG_THEME: SvgTheme = {
  bg: "#131720",
  plotBg: "#0d1118",
  grid: "#232b3a",
  border: "#2d3748",
  text: "#e6edf3",
  muted: "#8b98a9",
  accent: "#38bdf8",
  success: "#22c55e",
  warning: "#f59e0b",
  danger: "#f87171",
};

const SERIES_COLORS = [
  "#38bdf8",
  "#e69f00",
  "#22c55e",
  "#cc79a7",
  "#f0e442",
  "#d55e00",
];

function escXml(s: string): string {
  return s
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function linearTicks(lo: number, hi: number, count = 5): { min: number; max: number; ticks: number[] } {
  if (!Number.isFinite(lo) || !Number.isFinite(hi)) return { min: 0, max: 1, ticks: [0, 0.5, 1] };
  if (Math.abs(hi - lo) <= 1e-12) {
    const pad = Math.abs(lo) > 1e-9 ? Math.abs(lo) * 0.1 : 1;
    lo -= pad;
    hi += pad;
  }
  const step = niceStep((hi - lo) / Math.max(1, count - 1));
  const min = Math.floor(lo / step) * step;
  const max = Math.ceil(hi / step) * step;
  const ticks: number[] = [];
  for (let v = min; v <= max + step * 0.001; v += step) {
    ticks.push(Math.abs(v) < step * 1e-9 ? 0 : v);
    if (ticks.length > 12) break;
  }
  return { min, max, ticks };
}

function niceStep(raw: number): number {
  if (!Number.isFinite(raw) || raw <= 0) return 1;
  const exp = Math.floor(Math.log10(raw));
  const f = raw / Math.pow(10, exp);
  const nice = f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10;
  return nice * Math.pow(10, exp);
}

function logTicks(values: number[]): { min: number; max: number; ticks: number[]; log: true } | null {
  const pos = values.filter((v) => Number.isFinite(v) && v > 0);
  if (pos.length === 0) return null;
  let loExp = Math.floor(Math.log10(Math.min(...pos)));
  let hiExp = Math.ceil(Math.log10(Math.max(...pos)));
  if (loExp === hiExp) {
    loExp -= 1;
    hiExp += 1;
  }
  const ticks: number[] = [];
  for (let e = loExp; e <= hiExp; e++) {
    ticks.push(Math.pow(10, e));
  }
  return { min: Math.pow(10, loExp), max: Math.pow(10, hiExp), ticks, log: true };
}

export function renderLinePlotSvg(opts: {
  points: RunPoint[];
  direction: Direction;
  baseline: number | null;
  xAxis: XAxisMode;
  logScale: boolean;
  emaAlpha: number;
  showFrontier: boolean;
  title?: string;
  yLabel?: string;
  width?: number;
  height?: number;
  theme?: SvgTheme;
}): string {
  const t = opts.theme ?? DARK_SVG_THEME;
  const w = opts.width ?? 760;
  const h = opts.height ?? 290;
  const padL = 62;
  const padR = 22;
  const padT = 36;
  const padB = 42;
  const pw = w - padL - padR;
  const ph = h - padT - padB;

  const elapsed = elapsedSeconds(opts.points);
  const xyAll = opts.points.map((pt, i) => ({
    pt,
    x: opts.xAxis === "elapsed" ? elapsed[i] : pt.iteration,
    y: pt.metric,
  }));
  const valid = xyAll.filter((p) => p.y !== null && Number.isFinite(p.y)) as Array<{ pt: RunPoint; x: number; y: number }>;

  if (valid.length === 0) {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`
      + `<rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/>`
      + `<text x="${w / 2}" y="${h / 2}" text-anchor="middle" fill="${t.muted}" font-family="system-ui,sans-serif" font-size="13">No finite measurements to plot</text>`
      + `</svg>`;
  }

  const xs = xyAll.map((p) => p.x);
  const ys = valid.map((p) => p.y);
  if (opts.baseline !== null) ys.push(opts.baseline);

  const xScale = linearTicks(Math.min(...xs), Math.max(...xs), 6);
  const logY = opts.logScale ? logTicks(ys) : null;
  const yScale = logY ?? { ...linearTicks(Math.min(...ys), Math.max(...ys), 5), log: false as const };

  const toX = (x: number) => padL + ((x - xScale.min) / Math.max(1e-12, xScale.max - xScale.min)) * pw;
  const toY = (y: number): number | null => {
    if (yScale.log) {
      if (y <= 0) return null;
      const n = (Math.log10(y) - Math.log10(yScale.min)) / Math.max(1e-12, Math.log10(yScale.max) - Math.log10(yScale.min));
      return padT + ph - n * ph;
    }
    const n = (y - yScale.min) / Math.max(1e-12, yScale.max - yScale.min);
    return padT + ph - n * ph;
  };

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/>`,
    `<rect x="${padL}" y="${padT}" width="${pw}" height="${ph}" rx="4" fill="${t.plotBg}"/>`,
  ];

  if (opts.title) {
    parts.push(`<text x="${padL}" y="22" fill="${t.text}" font-family="system-ui,sans-serif" font-size="13" font-weight="600">${escXml(opts.title)}</text>`);
  }

  for (const tv of yScale.ticks) {
    const sy = toY(tv);
    if (sy === null) continue;
    parts.push(`<line x1="${padL}" y1="${sy.toFixed(1)}" x2="${padL + pw}" y2="${sy.toFixed(1)}" stroke="${t.grid}" stroke-width="1"/>`);
    parts.push(`<text x="${padL - 8}" y="${(sy + 3.5).toFixed(1)}" text-anchor="end" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">${escXml(formatNumber(tv))}</text>`);
  }
  for (const tv of xScale.ticks) {
    const sx = toX(tv);
    parts.push(`<line x1="${sx.toFixed(1)}" y1="${padT}" x2="${sx.toFixed(1)}" y2="${padT + ph}" stroke="${t.grid}" stroke-width="1"/>`);
    parts.push(`<text x="${sx.toFixed(1)}" y="${padT + ph + 16}" text-anchor="middle" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">${escXml(formatNumber(tv))}</text>`);
  }

  // Baseline reference line
  if (opts.baseline !== null) {
    const by = toY(opts.baseline);
    if (by !== null) {
      parts.push(`<line x1="${padL}" y1="${by.toFixed(1)}" x2="${padL + pw}" y2="${by.toFixed(1)}" stroke="${t.muted}" stroke-width="1.25" stroke-dasharray="5 4"/>`);
      parts.push(`<text x="${padL + pw - 6}" y="${(by - 5).toFixed(1)}" text-anchor="end" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">Baseline ${escXml(formatNumber(opts.baseline))}</text>`);
    }
  }

  // Main series polyline
  const linePts = valid
    .map((p) => ({ x: toX(p.x), y: toY(p.y) }))
    .filter((p): p is { x: number; y: number } => p.y !== null);
  const emaOn = opts.emaAlpha > 0 && opts.emaAlpha < 1 && linePts.length >= 2;
  if (linePts.length >= 2) {
    const d = linePts.map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
    parts.push(`<path d="${d}" fill="none" stroke="${t.accent}" stroke-width="${emaOn ? 1.4 : 2.1}" opacity="${emaOn ? 0.4 : 1}"/>`);
  }

  // EMA smoothed curve
  if (emaOn) {
    const ema = computeEma(valid.map((p) => ({ x: p.x, y: p.y })), opts.emaAlpha)
      .map((p) => ({ x: toX(p.x), y: toY(p.y) }))
      .filter((p): p is { x: number; y: number } => p.y !== null);
    if (ema.length >= 2) {
      const d = ema.map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
      parts.push(`<path d="${d}" fill="none" stroke="${t.accent}" stroke-width="2.4"/>`);
    }
  }

  // Best-so-far frontier step curve
  if (opts.showFrontier) {
    const front = computeBestFrontier(valid.map((p) => ({ x: p.x, y: p.y })), opts.direction)
      .map((p) => ({ x: toX(p.x), y: toY(p.y) }))
      .filter((p): p is { x: number; y: number } => p.y !== null);
    if (front.length >= 2) {
      const d = front.map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
      parts.push(`<path d="${d}" fill="none" stroke="${t.success}" stroke-width="1.8" stroke-dasharray="5 3"/>`);
    }
  }

  // Discrete status markers (kept filled, reverted hollow, error cross)
  let lastY = opts.baseline ?? valid[0].y;
  for (const item of xyAll) {
    const sx = toX(item.x);
    if (item.pt.decision === "error" || item.y === null) {
      const sy = toY(lastY) ?? padT + ph * 0.5;
      parts.push(`<g stroke="${t.danger}" stroke-width="2"><line x1="${(sx - 4.5).toFixed(1)}" y1="${(sy - 4.5).toFixed(1)}" x2="${(sx + 4.5).toFixed(1)}" y2="${(sy + 4.5).toFixed(1)}"/><line x1="${(sx + 4.5).toFixed(1)}" y1="${(sy - 4.5).toFixed(1)}" x2="${(sx - 4.5).toFixed(1)}" y2="${(sy + 4.5).toFixed(1)}"/></g>`);
    } else {
      lastY = item.y;
      const sy = toY(item.y);
      if (sy === null) continue;
      if (item.pt.decision === "keep") {
        parts.push(`<circle cx="${sx.toFixed(1)}" cy="${sy.toFixed(1)}" r="4.5" fill="${t.success}" stroke="${t.bg}" stroke-width="1.5"/>`);
      } else {
        parts.push(`<circle cx="${sx.toFixed(1)}" cy="${sy.toFixed(1)}" r="4.2" fill="${t.plotBg}" stroke="${t.muted}" stroke-width="1.8"/>`);
      }
    }
  }

  parts.push(`<text x="${padL + pw / 2}" y="${h - 8}" text-anchor="middle" fill="${t.muted}" font-family="system-ui,sans-serif" font-size="11">${opts.xAxis === "elapsed" ? "Elapsed Wall-Clock Time (s)" : "Iteration"}</text>`);
  if (opts.yLabel) {
    parts.push(`<text x="${padL + 6}" y="${padT + 13}" fill="${t.muted}" font-family="system-ui,sans-serif" font-size="10">${escXml(opts.yLabel)}</text>`);
  }
  parts.push("</svg>");
  return parts.join("");
}

export function renderWaterfallSvg(opts: {
  points: RunPoint[];
  direction: Direction;
  width?: number;
  height?: number;
  theme?: SvgTheme;
}): string {
  const t = opts.theme ?? DARK_SVG_THEME;
  const w = opts.width ?? 760;
  const h = opts.height ?? 250;
  const padL = 56;
  const padR = 20;
  const padT = 32;
  const padB = 36;
  const pw = w - padL - padR;
  const ph = h - padT - padB;
  const bars = computeWaterfall(opts.points, opts.direction);

  if (bars.length === 0) {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/><text x="${w / 2}" y="${h / 2}" text-anchor="middle" fill="${t.muted}" font-family="system-ui,sans-serif" font-size="13">Run candidates to view delta waterfall</text></svg>`;
  }

  const lo = Math.min(0, ...bars.map((b) => b.pctDelta));
  const hi = Math.max(0, ...bars.map((b) => b.pctDelta));
  const yScale = linearTicks(lo, hi, 5);
  const toY = (v: number) => padT + ph - ((v - yScale.min) / Math.max(1e-12, yScale.max - yScale.min)) * ph;
  const zeroY = toY(0);
  const slotW = pw / bars.length;
  const barW = Math.max(6, Math.min(44, slotW * 0.65));

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/>`,
    `<rect x="${padL}" y="${padT}" width="${pw}" height="${ph}" rx="4" fill="${t.plotBg}"/>`,
    `<text x="${padL}" y="20" fill="${t.text}" font-family="system-ui,sans-serif" font-size="13" font-weight="600">Per-Iteration Delta Waterfall (%)</text>`,
  ];
  for (const tv of yScale.ticks) {
    const sy = toY(tv);
    parts.push(`<line x1="${padL}" y1="${sy.toFixed(1)}" x2="${padL + pw}" y2="${sy.toFixed(1)}" stroke="${t.grid}"/>`);
    parts.push(`<text x="${padL - 8}" y="${(sy + 3.5).toFixed(1)}" text-anchor="end" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">${tv.toFixed(0)}%</text>`);
  }
  parts.push(`<line x1="${padL}" y1="${zeroY.toFixed(1)}" x2="${padL + pw}" y2="${zeroY.toFixed(1)}" stroke="${t.border}" stroke-width="1.5"/>`);

  bars.forEach((b, i) => {
    const cx = padL + (i + 0.5) * slotW;
    const vy = toY(b.pctDelta);
    const top = Math.min(zeroY, vy);
    const bh = Math.max(2, Math.abs(vy - zeroY));
    const good = opts.direction === "minimize" ? b.pctDelta < 0 : b.pctDelta > 0;
    const col = Math.abs(b.pctDelta) < 0.01 ? t.muted : good ? t.success : t.danger;
    parts.push(`<rect x="${(cx - barW / 2).toFixed(1)}" y="${top.toFixed(1)}" width="${barW.toFixed(1)}" height="${bh.toFixed(1)}" rx="3" fill="${col}"/>`);
    parts.push(`<text x="${cx.toFixed(1)}" y="${padT + ph + 16}" text-anchor="middle" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">${escXml(b.label)}</text>`);
  });

  parts.push("</svg>");
  return parts.join("");
}

export function renderParetoScatterSvg(opts: {
  points: RunPoint[];
  direction: Direction;
  xKey: string;
  width?: number;
  height?: number;
  theme?: SvgTheme;
}): string {
  const t = opts.theme ?? DARK_SVG_THEME;
  const w = opts.width ?? 760;
  const h = opts.height ?? 260;
  const padL = 62;
  const padR = 22;
  const padT = 34;
  const padB = 40;
  const pw = w - padL - padR;
  const ph = h - padT - padB;

  const items = opts.points
    .filter((p) => p.metric !== null)
    .map((p) => ({
      pt: p,
      x: opts.xKey === "duration_s" ? p.duration_ms / 1000 : p.secondary_metrics?.[opts.xKey],
      y: p.metric!,
    }))
    .filter((p): p is { pt: RunPoint; x: number; y: number } => typeof p.x === "number" && Number.isFinite(p.x));

  if (items.length === 0) {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/><text x="${w / 2}" y="${h / 2}" text-anchor="middle" fill="${t.muted}" font-family="system-ui,sans-serif" font-size="13">No tradeoff points available</text></svg>`;
  }

  const xScale = linearTicks(Math.min(...items.map((i) => i.x)), Math.max(...items.map((i) => i.x)), 5);
  const yScale = linearTicks(Math.min(...items.map((i) => i.y)), Math.max(...items.map((i) => i.y)), 5);
  const toX = (x: number) => padL + ((x - xScale.min) / Math.max(1e-12, xScale.max - xScale.min)) * pw;
  const toY = (y: number) => padT + ph - ((y - yScale.min) / Math.max(1e-12, yScale.max - yScale.min)) * ph;

  const pareto = new Set(computeParetoIndices(items.map((i) => ({ x: i.x, y: i.y })), "minimize", opts.direction));
  const paretoPts = Array.from(pareto).map((idx) => items[idx]).sort((a, b) => a.x - b.x);

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/>`,
    `<rect x="${padL}" y="${padT}" width="${pw}" height="${ph}" rx="4" fill="${t.plotBg}"/>`,
    `<text x="${padL}" y="21" fill="${t.text}" font-family="system-ui,sans-serif" font-size="13" font-weight="600">Pareto Tradeoff (${escXml(opts.xKey === "duration_s" ? "Eval Duration s" : opts.xKey)} vs Metric)</text>`,
  ];
  for (const tv of yScale.ticks) {
    const sy = toY(tv);
    parts.push(`<line x1="${padL}" y1="${sy.toFixed(1)}" x2="${padL + pw}" y2="${sy.toFixed(1)}" stroke="${t.grid}"/>`);
    parts.push(`<text x="${padL - 8}" y="${(sy + 3.5).toFixed(1)}" text-anchor="end" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">${escXml(formatNumber(tv))}</text>`);
  }
  for (const tv of xScale.ticks) {
    const sx = toX(tv);
    parts.push(`<line x1="${sx.toFixed(1)}" y1="${padT}" x2="${sx.toFixed(1)}" y2="${padT + ph}" stroke="${t.grid}"/>`);
    parts.push(`<text x="${sx.toFixed(1)}" y="${padT + ph + 16}" text-anchor="middle" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">${escXml(formatNumber(tv))}</text>`);
  }
  if (paretoPts.length >= 2) {
    const d = paretoPts.map((p, i) => `${i === 0 ? "M" : "L"}${toX(p.x).toFixed(1)},${toY(p.y).toFixed(1)}`).join(" ");
    parts.push(`<path d="${d}" fill="none" stroke="${t.success}" stroke-width="2"/>`);
  }
  items.forEach((it, idx) => {
    const sx = toX(it.x);
    const sy = toY(it.y);
    if (pareto.has(idx)) {
      parts.push(`<circle cx="${sx.toFixed(1)}" cy="${sy.toFixed(1)}" r="8" fill="${t.success}" opacity="0.22"/>`);
    }
    const fill = it.pt.decision === "keep" ? t.success : t.plotBg;
    const stroke = it.pt.decision === "keep" ? t.bg : t.muted;
    parts.push(`<circle cx="${sx.toFixed(1)}" cy="${sy.toFixed(1)}" r="4.8" fill="${fill}" stroke="${stroke}" stroke-width="1.6"/>`);
  });
  parts.push("</svg>");
  return parts.join("");
}

export function renderHistogramSvg(opts: {
  values: number[];
  unit?: string;
  title?: string;
  width?: number;
  height?: number;
  theme?: SvgTheme;
}): string {
  const t = opts.theme ?? DARK_SVG_THEME;
  const w = opts.width ?? 760;
  const h = opts.height ?? 240;
  const padL = 52;
  const padR = 20;
  const padT = 34;
  const padB = 38;
  const pw = w - padL - padR;
  const ph = h - padT - padB;
  const hist = computeHistogram(opts.values);

  if (!hist.stats || hist.bins.length === 0) {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/><text x="${w / 2}" y="${h / 2}" text-anchor="middle" fill="${t.muted}" font-family="system-ui,sans-serif" font-size="13">No timing samples yet</text></svg>`;
  }

  const xMin = hist.bins[0].start;
  const xMax = hist.bins[hist.bins.length - 1].end;
  const toX = (v: number) => padL + ((v - xMin) / Math.max(1e-12, xMax - xMin)) * pw;
  const toY = (c: number) => padT + ph - (c / Math.max(1, hist.maxCount)) * ph;

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/>`,
    `<rect x="${padL}" y="${padT}" width="${pw}" height="${ph}" rx="4" fill="${t.plotBg}"/>`,
    `<text x="${padL}" y="21" fill="${t.text}" font-family="system-ui,sans-serif" font-size="13" font-weight="600">${escXml(opts.title ?? "Distribution")}</text>`,
  ];
  for (const b of hist.bins) {
    const x0 = toX(b.start) + 1;
    const x1 = toX(b.end) - 1;
    const y = toY(b.count);
    parts.push(`<rect x="${x0.toFixed(1)}" y="${y.toFixed(1)}" width="${Math.max(2, x1 - x0).toFixed(1)}" height="${(padT + ph - y).toFixed(1)}" rx="2" fill="${t.accent}" opacity="0.8"/>`);
  }
  const unit = opts.unit ? " " + opts.unit : "";
  const markers: Array<[string, number, string, number]> = [
    ["p50", hist.stats.p50, t.success, 14],
    ["p95", hist.stats.p95, t.warning, 30],
    ["p99", hist.stats.p99, t.danger, 46],
  ];
  for (const [name, val, col, dy] of markers) {
    const mx = toX(val);
    parts.push(`<line x1="${mx.toFixed(1)}" y1="${padT}" x2="${mx.toFixed(1)}" y2="${padT + ph}" stroke="${col}" stroke-width="1.4" stroke-dasharray="4 3"/>`);
    parts.push(`<text x="${(mx + 4).toFixed(1)}" y="${padT + dy}" fill="${col}" font-family="ui-monospace,monospace" font-size="10">${name} ${escXml(formatNumber(val))}${escXml(unit)}</text>`);
  }
  parts.push("</svg>");
  return parts.join("");
}

export function renderMultiRunSvg(opts: {
  runs: RunSummary[];
  logScale: boolean;
  width?: number;
  height?: number;
  theme?: SvgTheme;
}): string {
  const t = opts.theme ?? DARK_SVG_THEME;
  const w = opts.width ?? 760;
  const h = opts.height ?? 270;
  const padL = 62;
  const padR = 22;
  const padT = 36;
  const padB = 40;
  const pw = w - padL - padR;
  const ph = h - padT - padB;

  const nonEmpty = opts.runs.filter((r) => r.points.some((p) => p.metric !== null));
  if (nonEmpty.length === 0) {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/><text x="${w / 2}" y="${h / 2}" text-anchor="middle" fill="${t.muted}" font-family="system-ui,sans-serif" font-size="13">No recorded runs to overlay</text></svg>`;
  }

  const allXs = nonEmpty.flatMap((r) => r.points.map((p) => p.iteration));
  const allYs = nonEmpty.flatMap((r) => r.points.filter((p) => p.metric !== null).map((p) => p.metric!));
  const xScale = linearTicks(Math.min(...allXs), Math.max(...allXs), 6);
  const logY = opts.logScale ? logTicks(allYs) : null;
  const yScale = logY ?? { ...linearTicks(Math.min(...allYs), Math.max(...allYs), 5), log: false as const };
  const toX = (x: number) => padL + ((x - xScale.min) / Math.max(1e-12, xScale.max - xScale.min)) * pw;
  const toY = (y: number): number | null => {
    if (yScale.log) {
      if (y <= 0) return null;
      const n = (Math.log10(y) - Math.log10(yScale.min)) / Math.max(1e-12, Math.log10(yScale.max) - Math.log10(yScale.min));
      return padT + ph - n * ph;
    }
    const n = (y - yScale.min) / Math.max(1e-12, yScale.max - yScale.min);
    return padT + ph - n * ph;
  };

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" rx="10" fill="${t.bg}" stroke="${t.border}"/>`,
    `<rect x="${padL}" y="${padT}" width="${pw}" height="${ph}" rx="4" fill="${t.plotBg}"/>`,
    `<text x="${padL}" y="22" fill="${t.text}" font-family="system-ui,sans-serif" font-size="13" font-weight="600">Multi-Run Overlay (${nonEmpty.length} runs)</text>`,
  ];
  for (const tv of yScale.ticks) {
    const sy = toY(tv);
    if (sy === null) continue;
    parts.push(`<line x1="${padL}" y1="${sy.toFixed(1)}" x2="${padL + pw}" y2="${sy.toFixed(1)}" stroke="${t.grid}"/>`);
    parts.push(`<text x="${padL - 8}" y="${(sy + 3.5).toFixed(1)}" text-anchor="end" fill="${t.muted}" font-family="ui-monospace,monospace" font-size="10">${escXml(formatNumber(tv))}</text>`);
  }
  nonEmpty.forEach((run, idx) => {
    const col = SERIES_COLORS[idx % SERIES_COLORS.length];
    const pts = run.points
      .filter((p) => p.metric !== null)
      .map((p) => ({ x: toX(p.iteration), y: toY(p.metric!) }))
      .filter((p): p is { x: number; y: number } => p.y !== null);
    if (pts.length >= 2) {
      const d = pts.map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
      parts.push(`<path d="${d}" fill="none" stroke="${col}" stroke-width="2"/>`);
    }
    const lx = padL + pw - idx * 88 - 8;
    parts.push(`<text x="${lx}" y="22" text-anchor="end" fill="${col}" font-family="ui-monospace,monospace" font-size="10">Run #${run.run_id}</text>`);
  });
  parts.push("</svg>");
  return parts.join("");
}
