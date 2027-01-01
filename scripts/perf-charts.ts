#!/usr/bin/env bun
// Generates the SVG performance charts and differential CPU flamegraphs from the measurements in
// docs/performance/benchmarks/ into docs/images/charts/.
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dir, "..");
const DOCS = path.join(ROOT, "docs");
const BENCHMARKS = path.join(DOCS, "performance", "benchmarks");
const IMAGES = path.join(DOCS, "images", "charts");

function esc(s: string): string {
  return s
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function fmtIns(v: number): string {
  if (v >= 1e9) return `${(v / 1e9).toFixed(2)}G`;
  if (v >= 1e6) return `${(v / 1e6).toFixed(v >= 1e8 ? 0 : 1)}M`;
  if (v >= 1e3) return `${(v / 1e3).toFixed(v >= 1e5 ? 0 : 1)}K`;
  return `${Math.round(v)}`;
}

function fmtN(n: number): string {
  if (n >= 1e6) return `${n / 1e6}M`;
  if (n >= 1e3) return `${n / 1e3}K`;
  return String(n);
}

const PALETTE = {
  bg: "#0d1117",
  panel: "#151b23",
  border: "#2a3441",
  grid: "#212936",
  text: "#e6edf3",
  muted: "#8b949e",
  dim: "#656d76",
  before: "#f85149",
  beforeSoft: "rgba(248, 81, 73, 0.22)",
  after: "#3fb950",
  afterSoft: "rgba(63, 185, 80, 0.22)",
  accent: "#58a6ff",
  amber: "#d29922",
  purple: "#a371f7",
  cyan: "#39c5cf",
};

function svgWrap(w: number, h: number, title: string, body: string): string {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img" aria-label="${esc(title)}">
  <style>
    text { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; fill: ${PALETTE.text}; }
    .mono { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
    .title { font-size: 17px; font-weight: 700; }
    .subtitle { font-size: 12px; fill: ${PALETTE.muted}; }
    .sec { font-size: 13px; font-weight: 600; }
    .lbl { font-size: 11px; fill: ${PALETTE.text}; }
    .muted { font-size: 10.5px; fill: ${PALETTE.muted}; }
    .tick { font-size: 10px; fill: ${PALETTE.muted}; }
    .val { font-size: 10.5px; font-weight: 600; }
    .badge { font-size: 10px; font-weight: 700; }
    .foot { font-size: 10px; fill: ${PALETTE.dim}; }
  </style>
  <rect x="0.5" y="0.5" width="${w - 1}" height="${h - 1}" rx="10" fill="${PALETTE.bg}" stroke="${PALETTE.border}"/>
${body}
</svg>
`;
}

// ---------------------------------------------------------------------------
// 1. hexu-ui whole-frame latency & instructions (retained GPU panels, pane.rs)
// ---------------------------------------------------------------------------
function generateFrametimeChart(): void {
  const W = 1120;
  const H = 450;
  // Exact midpoints + observed ranges from docs/performance/performance.md (two paired 10s runs per part,
  // 320 agents, 24 working, 300 conversation rows, split diff, 2419x1623 @ 60 fps, Ryzen 9 9950X + RX 7900)
  const rows = [
    {
      name: "Only spinners move",
      p50B: [1.72, 1.90],
      p50A: [0.71, 0.73],
      p95B: [2.53, 2.56],
      p95A: [1.12, 1.16],
      insB: 6.15,
      insA: 1.50,
    },
    {
      name: "Pointer over conversation",
      p50B: [1.66, 1.68],
      p50A: [0.56, 0.76],
      p95B: [1.98, 2.49],
      p95A: [1.11, 1.31],
      insB: 6.24,
      insA: 2.25,
    },
    {
      name: "Scrolling",
      p50B: [1.15, 2.06],
      p50A: [0.62, 1.44],
      p95B: [1.93, 2.93],
      p95A: [1.11, 2.23],
      insB: 6.50,
      insA: 2.89,
    },
    {
      name: "Pointer over sidebar",
      p50B: [1.47, 1.51],
      p50A: [0.55, 0.87],
      p95B: [1.91, 2.42],
      p95A: [1.07, 1.41],
      insB: 6.48,
      insA: 2.67,
    },
    {
      name: "Typing in composer",
      p50B: [1.66, 1.67],
      p50A: [0.47, 0.80],
      p95B: [2.04, 2.68],
      p95A: [0.72, 1.58],
      insB: 6.45,
      insA: 1.96,
    },
  ];
  const mid = (r: number[]) => (r[0] + r[1]) / 2;

  let out = "";
  out += `  <text x="24" y="34" class="title">hexu-ui Whole-Frame Cost: Retained GPU Panels (pane.rs)</text>\n`;
  out += `  <text x="24" y="54" class="subtitle">Layout + tessellation + upload + submit on UI thread · 320 agents, 300 rows, split diff · 2419×1623 @ 60 fps · Ryzen 9 9950X / RX 7900</text>\n`;

  // Legend
  out += `  <rect x="750" y="22" width="11" height="11" rx="2" fill="${PALETTE.before}"/>\n`;
  out += `  <text x="767" y="32" class="muted">Before (full repaint)</text>\n`;
  out += `  <rect x="895" y="22" width="11" height="11" rx="2" fill="${PALETTE.after}"/>\n`;
  out += `  <text x="912" y="32" class="muted">After (retained GPU)</text>\n`;
  out += `  <line x1="1038" y1="27" x2="1056" y2="27" stroke="${PALETTE.amber}" stroke-width="2" stroke-dasharray="4 3"/>\n`;
  out += `  <text x="1062" y="32" class="muted">1 ms</text>\n`;

  // Left panel: Whole-frame p50 & p95 latency
  const lx = 24, ly = 72, lw = 560, lh = 338;
  out += `  <rect x="${lx}" y="${ly}" width="${lw}" height="${lh}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${lx + 16}" y="${ly + 24}" class="sec">Whole-Frame Time (ms, lower is better): Solid: p50, Faint: p95, Whiskers: 2-run range</text>\n`;

  const plotX = lx + 178, plotW = 352, maxMs = 3.2;
  const xMs = (v: number) => plotX + (v / maxMs) * plotW;

  for (const t of [0, 0.5, 1, 1.5, 2, 2.5, 3]) {
    const gx = xMs(t);
    const isBudget = t === 1;
    out += `  <line x1="${gx.toFixed(1)}" y1="${ly + 40}" x2="${gx.toFixed(1)}" y2="${ly + lh - 34}" stroke="${isBudget ? PALETTE.amber : PALETTE.grid}" stroke-width="${isBudget ? 1.5 : 1}" ${isBudget ? 'stroke-dasharray="5 4"' : ""}/>\n`;
    out += `  <text x="${gx.toFixed(1)}" y="${ly + lh - 16}" text-anchor="middle" class="tick mono" ${isBudget ? `style="fill:${PALETTE.amber};font-weight:700"` : ""}>${t.toFixed(1)}</text>\n`;
  }
  out += `  <text x="${xMs(1) + 4}" y="${ly + 52}" class="tick" style="fill:${PALETTE.amber}">1.0 ms budget</text>\n`;

  rows.forEach((r, i) => {
    const cy = ly + 74 + i * 52;
    out += `  <text x="${plotX - 10}" y="${cy + 15}" text-anchor="end" class="lbl">${esc(r.name)}</text>\n`;

    // Before: p95 ghost + p50 solid + p50 whisker
    const b95 = xMs(mid(r.p95B)), b50 = xMs(mid(r.p50B));
    out += `  <rect x="${plotX}" y="${cy}" width="${(b95 - plotX).toFixed(1)}" height="12" rx="2" fill="${PALETTE.beforeSoft}"/>\n`;
    out += `  <rect x="${plotX}" y="${cy}" width="${(b50 - plotX).toFixed(1)}" height="12" rx="2" fill="${PALETTE.before}"/>\n`;
    out += `  <line x1="${xMs(r.p50B[0]).toFixed(1)}" y1="${cy + 6}" x2="${xMs(r.p50B[1]).toFixed(1)}" y2="${cy + 6}" stroke="#ffffff" stroke-width="1.5"/>\n`;
    out += `  <text x="${(b95 + 5).toFixed(1)}" y="${cy + 10}" class="tick mono">${mid(r.p50B).toFixed(2)} / ${mid(r.p95B).toFixed(2)}</text>\n`;

    // After: p95 ghost + p50 solid + p50 whisker
    const a95 = xMs(mid(r.p95A)), a50 = xMs(mid(r.p50A));
    const ay = cy + 16;
    out += `  <rect x="${plotX}" y="${ay}" width="${(a95 - plotX).toFixed(1)}" height="12" rx="2" fill="${PALETTE.afterSoft}"/>\n`;
    out += `  <rect x="${plotX}" y="${ay}" width="${(a50 - plotX).toFixed(1)}" height="12" rx="2" fill="${PALETTE.after}"/>\n`;
    out += `  <line x1="${xMs(r.p50A[0]).toFixed(1)}" y1="${ay + 6}" x2="${xMs(r.p50A[1]).toFixed(1)}" y2="${ay + 6}" stroke="#ffffff" stroke-width="1.5"/>\n`;
    out += `  <text x="${(a95 + 5).toFixed(1)}" y="${ay + 10}" class="tick mono" style="fill:${PALETTE.after}">${mid(r.p50A).toFixed(2)} / ${mid(r.p95A).toFixed(2)}</text>\n`;
  });

  // Right panel: Retired instructions at p50 (load-independent hardware counter)
  const rx = 602, ry = 72, rw = 494, rh = 338;
  out += `  <rect x="${rx}" y="${ry}" width="${rw}" height="${rh}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${rx + 16}" y="${ry + 24}" class="sec">Retired UI-Thread Instructions at p50 (M, load-independent)</text>\n`;

  const rPlotX = rx + 26, rPlotW = 365, maxIns = 7.5;
  const xIns = (v: number) => rPlotX + (v / maxIns) * rPlotW;

  for (const t of [0, 1, 2, 3, 4, 5, 6, 7]) {
    const gx = xIns(t);
    out += `  <line x1="${gx.toFixed(1)}" y1="${ry + 40}" x2="${gx.toFixed(1)}" y2="${ry + rh - 34}" stroke="${PALETTE.grid}" stroke-width="1"/>\n`;
    out += `  <text x="${gx.toFixed(1)}" y="${ry + rh - 16}" text-anchor="middle" class="tick mono">${t}M</text>\n`;
  }

  rows.forEach((r, i) => {
    const cy = ry + 74 + i * 52;
    const bw = xIns(r.insB) - rPlotX;
    const aw = xIns(r.insA) - rPlotX;
    const ratio = r.insB / r.insA;
    out += `  <rect x="${rPlotX}" y="${cy}" width="${bw.toFixed(1)}" height="12" rx="2" fill="${PALETTE.before}"/>\n`;
    out += `  <text x="${(rPlotX + bw + 6).toFixed(1)}" y="${cy + 10}" class="tick mono">${r.insB.toFixed(2)}M</text>\n`;
    out += `  <rect x="${rPlotX}" y="${cy + 16}" width="${aw.toFixed(1)}" height="12" rx="2" fill="${PALETTE.after}"/>\n`;
    out += `  <text x="${(rPlotX + aw + 6).toFixed(1)}" y="${cy + 26}" class="tick mono" style="fill:${PALETTE.after}">${r.insA.toFixed(2)}M</text>\n`;
    // Reduction badge on the right
    out += `  <rect x="${rx + rw - 72}" y="${cy + 4}" width="58" height="20" rx="4" fill="rgba(63,185,80,0.16)" stroke="rgba(63,185,80,0.45)"/>\n`;
    out += `  <text x="${rx + rw - 43}" y="${cy + 18}" text-anchor="middle" class="badge mono" style="fill:${PALETTE.after}">${ratio.toFixed(1)}× less</text>\n`;
  });

  out += `  <text x="24" y="${H - 14}" class="foot">Source: docs/performance/performance.md (after 64fff24). Idle draw calls dropped from 313 to ~70; RSS +1.6 MB (198.6 → 200.2 MB), GPU reserved unchanged at 267.6 MB.</text>\n`;
  fs.writeFileSync(path.join(IMAGES, "perf-hexu-ui-frametime.svg"), svgWrap(W, H, "hexu-ui Whole-Frame Cost", out));
}

// ---------------------------------------------------------------------------
// 2. hexu-ui 12-decade log-log scaling curves (from docs/performance/benchmarks/hexu-ui-perf.json)
// ---------------------------------------------------------------------------
interface PerfPoint {
  n: number;
  instructions: number;
  instructions_range?: [number, number];
  allocs: number;
  alloc_bytes: number;
}
interface PerfJson {
  runs: Array<{ label: string; cases: Record<string, PerfPoint[]> }>;
}

function generateScalingChart(): void {
  const data: PerfJson = JSON.parse(fs.readFileSync(path.join(BENCHMARKS, "hexu-ui-perf.json"), "utf8"));
  const before = data.runs.find((r) => r.label === "Before")!.cases;
  const after = data.runs.find((r) => r.label === "After")!.cases;

  const panels = [
    { key: "update.agent", title: "update.agent", tag: "O(N) → O(log N) · 125× @ 10K" },
    { key: "update.workspace", title: "update.workspace", tag: "O(N) → O(log N) · 99× @ 10K" },
    { key: "palette.idle", title: "palette.idle", tag: "O(N) → O(1) · 25.8× @ 10K" },
    { key: "frame.board", title: "frame.board (Kanban)", tag: "O(N) → O(log N) · 7.3× @ 10K" },
    { key: "history.load", title: "history.load (per row)", tag: "O(N²) → O(N) · 6.4× @ 10K" },
    { key: "frame.sidebar", title: "frame.sidebar", tag: "O(N) → O(1) · 5.2× @ 10K" },
  ];

  const W = 1120;
  const H = 620;
  let out = "";
  out += `  <text x="24" y="34" class="title">hexu-ui Algorithmic Scaling Across 5 Decades (N = 1 → 100,000)</text>\n`;
  out += `  <text x="24" y="54" class="subtitle">Log-log retired user-space instructions/op (perf_event instructions:u) · Before (8dd4e99) vs After (b4a6358) · Missing Before@100K points exceeded 8 s forecast</text>\n`;

  out += `  <circle cx="845" cy="27" r="4" fill="${PALETTE.before}"/>\n`;
  out += `  <text x="855" y="31" class="muted">Before (8dd4e99)</text>\n`;
  out += `  <circle cx="972" cy="27" r="4" fill="${PALETTE.after}"/>\n`;
  out += `  <text x="982" y="31" class="muted">After (b4a6358)</text>\n`;

  const cols = 3, padX = 18, padY = 18, startX = 24, startY = 72;
  const cardW = (W - 48 - padX * (cols - 1)) / cols;
  const cardH = 248;

  panels.forEach((p, idx) => {
    const col = idx % cols;
    const row = Math.floor(idx / cols);
    const x = startX + col * (cardW + padX);
    const y = startY + row * (cardH + padY);
    const ptsB = (before[p.key] ?? []).filter((d) => d.n >= 1 && d.instructions > 0);
    const ptsA = (after[p.key] ?? []).filter((d) => d.n >= 1 && d.instructions > 0);

    const allN = [...ptsB, ...ptsA].map((d) => d.n);
    const allY = [...ptsB, ...ptsA].map((d) => d.instructions);
    const minExpX = Math.floor(Math.log10(Math.min(...allN)));
    const maxExpX = Math.ceil(Math.log10(Math.max(...allN)));
    const minExpY = Math.floor(Math.log10(Math.min(...allY)));
    const maxExpY = Math.ceil(Math.log10(Math.max(...allY)));

    out += `  <rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${cardW.toFixed(1)}" height="${cardH}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
    out += `  <text x="${(x + 14).toFixed(1)}" y="${(y + 22).toFixed(1)}" class="sec mono">${esc(p.title)}</text>\n`;
    out += `  <text x="${(x + 14).toFixed(1)}" y="${(y + 38).toFixed(1)}" class="badge" style="fill:${PALETTE.after}">${esc(p.tag)}</text>\n`;

    const px = x + 52, py = y + 52, pw = cardW - 68, ph = cardH - 86;
    const mapX = (n: number) => px + ((Math.log10(n) - minExpX) / (maxExpX - minExpX)) * pw;
    const mapY = (v: number) => py + ph - ((Math.log10(v) - minExpY) / (maxExpY - minExpY)) * ph;

    // Gridlines
    for (let e = minExpY; e <= maxExpY; e++) {
      const gy = mapY(10 ** e);
      out += `  <line x1="${px.toFixed(1)}" y1="${gy.toFixed(1)}" x2="${(px + pw).toFixed(1)}" y2="${gy.toFixed(1)}" stroke="${PALETTE.grid}" stroke-width="1"/>\n`;
      out += `  <text x="${(px - 6).toFixed(1)}" y="${(gy + 3.5).toFixed(1)}" text-anchor="end" class="tick mono">${fmtIns(10 ** e)}</text>\n`;
    }
    for (let e = minExpX; e <= maxExpX; e++) {
      const gx = mapX(10 ** e);
      out += `  <line x1="${gx.toFixed(1)}" y1="${py.toFixed(1)}" x2="${gx.toFixed(1)}" y2="${(py + ph).toFixed(1)}" stroke="${PALETTE.grid}" stroke-width="1"/>\n`;
      out += `  <text x="${gx.toFixed(1)}" y="${(py + ph + 15).toFixed(1)}" text-anchor="middle" class="tick mono">${fmtN(10 ** e)}</text>\n`;
    }

    const drawSeries = (pts: PerfPoint[], color: string) => {
      if (pts.length === 0) return;
      const d = pts
        .map((pt, i) => `${i === 0 ? "M" : "L"}${mapX(pt.n).toFixed(1)},${mapY(pt.instructions).toFixed(1)}`)
        .join(" ");
      out += `  <path d="${d}" fill="none" stroke="${color}" stroke-width="2.2"/>\n`;
      for (const pt of pts) {
        out += `  <circle cx="${mapX(pt.n).toFixed(1)}" cy="${mapY(pt.instructions).toFixed(1)}" r="3.2" fill="${color}"/>\n`;
      }
    };
    drawSeries(ptsB, PALETTE.before);
    drawSeries(ptsA, PALETTE.after);

    // Annotate largest shared point
    const lastB = ptsB[ptsB.length - 1];
    const lastA = ptsA[ptsA.length - 1];
    if (lastB) {
      out += `  <text x="${(mapX(lastB.n) - 4).toFixed(1)}" y="${(mapY(lastB.instructions) - 7).toFixed(1)}" text-anchor="end" class="tick mono" style="fill:${PALETTE.before}">${fmtIns(lastB.instructions)}</text>\n`;
    }
    if (lastA) {
      out += `  <text x="${(mapX(lastA.n) - 4).toFixed(1)}" y="${(mapY(lastA.instructions) + 13).toFixed(1)}" text-anchor="end" class="tick mono" style="fill:${PALETTE.after}">${fmtIns(lastA.instructions)}</text>\n`;
    }
  });

  out += `  <text x="24" y="${H - 14}" class="foot">Source: docs/performance/benchmarks/hexu-ui-perf.json (Ryzen 9 9950X, Linux 7.4.0-6-cachyos, bench-fast --features bench). Interactive 22-workload report: docs/performance/benchmarks/hexu-ui-perf.html.</text>\n`;
  fs.writeFileSync(path.join(IMAGES, "perf-hexu-ui-scaling.svg"), svgWrap(W, H, "hexu-ui Algorithmic Scaling", out));
}

// ---------------------------------------------------------------------------
// 3. hexu-ui + Web + Skills Optimization Speedup Summary (log scale)
// ---------------------------------------------------------------------------
function generateHexuUiSpeedupsChart(): void {
  const W = 1120;
  const H = 500;
  const items = [
    { name: "Skills warm rescan (inotify cache)", metric: "63.15 ms → 0.029 ms", speedup: 2155, color: PALETTE.cyan },
    { name: "Empty split picker (10K agents)", metric: "1,160.3M → 3.05M ins", speedup: 381, color: PALETTE.after },
    { name: "update.agent (10K agents)", metric: "179.1M → 1.43M ins", speedup: 125.1, color: PALETTE.after },
    { name: "update.workspace (10K agents)", metric: "131.3M → 1.33M ins", speedup: 99.1, color: PALETTE.after },
    { name: "palette.idle (10K agents)", metric: "46.7M → 1.81M ins", speedup: 25.8, color: PALETTE.after },
    { name: "Find in conversation (10K rows)", metric: "226.1M → 10.6M ins", speedup: 21.3, color: PALETTE.accent },
    { name: "Web deriveStreamTurnTiming (10K carried)", metric: "26.89 → 1.97 µs CPU", speedup: 13.7, color: PALETTE.purple },
    { name: "Mention '@' picker (10K agents)", metric: "37.4M → 4.77M ins", speedup: 7.8, color: PALETTE.after },
    { name: "frame.board Kanban (10K agents)", metric: "16.9M → 2.30M ins", speedup: 7.3, color: PALETTE.after },
    { name: "history.load per row (10K rows)", metric: "52.4K → 8.23K ins", speedup: 6.4, color: PALETTE.after },
    { name: "Streamed prose Markdown (100 KB)", metric: "12.6M → 2.04M ins", speedup: 6.2, color: PALETTE.accent },
    { name: "frame.sidebar (10K agents)", metric: "6.82M → 1.32M ins", speedup: 5.2, color: PALETTE.after },
  ];

  let out = "";
  out += `  <text x="24" y="34" class="title">Measured Speedups Across Desktop UI, Pickers, Search, Streaming &amp; Skills</text>\n`;
  out += `  <text x="24" y="54" class="subtitle">Log10 speedup factor (higher is better) · Hardware-counter instructions:u unless noted (CPU/wall time) · All verified against parity digests</text>\n`;

  const bx = 24, by = 72, bw = W - 48, bh = H - 104;
  out += `  <rect x="${bx}" y="${by}" width="${bw}" height="${bh}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;

  const plotX = 330, plotW = 540;
  const maxLog = Math.log10(3000);
  const xLog = (v: number) => plotX + (Math.log10(v) / maxLog) * plotW;

  for (const t of [1, 3, 10, 30, 100, 300, 1000, 3000]) {
    const gx = xLog(t);
    out += `  <line x1="${gx.toFixed(1)}" y1="${by + 16}" x2="${gx.toFixed(1)}" y2="${by + bh - 30}" stroke="${PALETTE.grid}" stroke-width="1"/>\n`;
    out += `  <text x="${gx.toFixed(1)}" y="${by + bh - 12}" text-anchor="middle" class="tick mono">${t}×</text>\n`;
  }

  items.forEach((it, i) => {
    const y = by + 28 + i * 30;
    const w = xLog(it.speedup) - plotX;
    out += `  <text x="${plotX - 12}" y="${y + 13}" text-anchor="end" class="lbl">${esc(it.name)}</text>\n`;
    out += `  <rect x="${plotX}" y="${y + 1}" width="${w.toFixed(1)}" height="16" rx="3" fill="${it.color}"/>\n`;
    out += `  <text x="${(plotX + w + 8).toFixed(1)}" y="${y + 13}" class="val mono" style="fill:${it.color}">${it.speedup >= 100 ? Math.round(it.speedup) : it.speedup.toFixed(1)}×</text>\n`;
    out += `  <text x="${W - 38}" y="${y + 13}" text-anchor="end" class="tick mono">${esc(it.metric)}</text>\n`;
  });

  out += `  <text x="24" y="${H - 12}" class="foot">Sources: docs/performance/benchmarks/hexu-ui-perf.json, docs/performance/benchmarks/hexu-ui-pickers.json, docs/performance/performance.md, and skills.rs warm-rescan verification (158 skills / 38 duplicates).</text>\n`;
  fs.writeFileSync(path.join(IMAGES, "perf-hexu-ui-speedups.svg"), svgWrap(W, H, "hexu-ui Measured Speedups", out));
}

// ---------------------------------------------------------------------------
// 4. Native Porffor Runtime vs Node.js & Runtime Subsystem Wins
// ---------------------------------------------------------------------------
function generateRuntimeComparisonChart(): void {
  const W = 1120;
  const H = 470;
  const vsNode = [
    { label: "Git checkoutDiff (warm p50)", detail: "46.2 vs 490.4 ms", factor: 10.61 },
    { label: "CLI --version (p50)", detail: "9.2 vs 93.1 ms", factor: 10.15 },
    { label: "CLI --help (p50)", detail: "12.3 vs 101.3 ms", factor: 8.26 },
    { label: "HTTP Brotli 2.52 MB (serial)", detail: "1.60 vs 10.25 ms (31× less CPU)", factor: 6.99 },
    { label: "Daemon cold start (CPU)", detail: "1.06 vs 7.32 s", factor: 6.91 },
    { label: "CLI ls --json (p50)", detail: "24.6 vs 169.4 ms", factor: 6.90 },
    { label: "Daemon cold start (wall)", detail: "1.24 vs 5.83 s", factor: 4.71 },
    { label: "Daemon idle RSS (smaller)", detail: "144.9 vs 474.0 MB", factor: 3.27 },
    { label: "WS getDaemonStatus (c=16)", detail: "2,105 vs 787 rps", factor: 2.67 },
  ];

  const subsystems = [
    { label: "Buffer.equals / compare", detail: "3,818 → 5 ins", factor: 763.6, color: PALETTE.cyan },
    { label: "localeCompare (ASCII sort)", detail: "708.7K → 32.2K ins", factor: 22.0, color: PALETTE.cyan },
    { label: "PTY echo latency (median)", detail: "6.33 → 0.36 ms", factor: 17.6, color: PALETTE.after },
    { label: "UTF-8 file → string", detail: "1,183 → 120 ins/item", factor: 9.9, color: PALETTE.cyan },
    { label: "crypto.randomUUID (pooled)", detail: "19.6K → 2.5K ins", factor: 7.9, color: PALETTE.cyan },
    { label: "Terminal worker load (2K lines)", detail: "298.6M → 75.0M ins", factor: 4.0, color: PALETTE.accent },
    { label: "PTY 1 MB burst (elapsed)", detail: "415.8 → 115.4 ms", factor: 3.6, color: PALETTE.after },
    { label: "xterm SerializeAddon (5K rows)", detail: "612.4 → 179.9 ms", factor: 3.4, color: PALETTE.purple },
    { label: "node:sqlite stmt cache (.run)", detail: "25.2 → 10.9 ms", factor: 2.3, color: PALETTE.amber },
  ];

  let out = "";
  out += `  <text x="24" y="34" class="title">Native Porffor Daemon vs Node.js &amp; Runtime Subsystem Gains</text>\n`;
  out += `  <text x="24" y="54" class="subtitle">Left: Quiet-host alternating 3-way comparison (v0.22.4-8 vs Node v24.22.3) · Right: Porffor patches 24–26, PTY pipe, SQLite cache &amp; native xterm</text>\n`;

  // Left card (linear 0..12x)
  const lx = 24, ly = 72, lw = 528, lh = 358;
  out += `  <rect x="${lx}" y="${ly}" width="${lw}" height="${lh}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${lx + 16}" y="${ly + 24}" class="sec">Porffor Native vs Node.js (× faster or × smaller RSS)</text>\n`;
  const lpx = lx + 195, lpw = 225, lmax = 12;
  const xL = (v: number) => lpx + (v / lmax) * lpw;
  for (const t of [1, 3, 6, 9, 12]) {
    const gx = xL(t);
    out += `  <line x1="${gx.toFixed(1)}" y1="${ly + 38}" x2="${gx.toFixed(1)}" y2="${ly + lh - 30}" stroke="${t === 1 ? PALETTE.muted : PALETTE.grid}" ${t === 1 ? 'stroke-dasharray="3 3"' : ""}/>\n`;
    out += `  <text x="${gx.toFixed(1)}" y="${ly + lh - 12}" text-anchor="middle" class="tick mono">${t}×</text>\n`;
  }
  vsNode.forEach((it, i) => {
    const y = ly + 48 + i * 31;
    const w = xL(it.factor) - lpx;
    out += `  <text x="${lpx - 8}" y="${y + 12}" text-anchor="end" class="lbl">${esc(it.label)}</text>\n`;
    out += `  <rect x="${lpx}" y="${y + 1}" width="${w.toFixed(1)}" height="14" rx="3" fill="${PALETTE.accent}"/>\n`;
    out += `  <text x="${(lpx + w + 6).toFixed(1)}" y="${y + 12}" class="val mono" style="fill:${PALETTE.accent}">${it.factor.toFixed(1)}×</text>\n`;
    out += `  <text x="${lx + lw - 10}" y="${y + 24}" text-anchor="end" class="muted mono">${esc(it.detail)}</text>\n`;
  });

  // Right card (log 1..1000x)
  const rx = 568, ry = 72, rw = 528, rh = 358;
  out += `  <rect x="${rx}" y="${ry}" width="${rw}" height="${rh}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${rx + 16}" y="${ry + 24}" class="sec">Runtime &amp; Compiler Patch Speedups (log10 scale)</text>\n`;
  const rpx = rx + 205, rpw = 245, rmax = Math.log10(1000);
  const xR = (v: number) => rpx + (Math.log10(v) / rmax) * rpw;
  for (const t of [1, 3, 10, 30, 100, 300, 1000]) {
    const gx = xR(t);
    out += `  <line x1="${gx.toFixed(1)}" y1="${ry + 38}" x2="${gx.toFixed(1)}" y2="${ry + rh - 30}" stroke="${PALETTE.grid}"/>\n`;
    out += `  <text x="${gx.toFixed(1)}" y="${ry + rh - 12}" text-anchor="middle" class="tick mono">${t}×</text>\n`;
  }
  subsystems.forEach((it, i) => {
    const y = ry + 48 + i * 31;
    const w = xR(it.factor) - rpx;
    out += `  <text x="${rpx - 8}" y="${y + 12}" text-anchor="end" class="lbl">${esc(it.label)}</text>\n`;
    out += `  <rect x="${rpx}" y="${y + 1}" width="${w.toFixed(1)}" height="14" rx="3" fill="${it.color}"/>\n`;
    out += `  <text x="${(rpx + w + 6).toFixed(1)}" y="${y + 12}" class="val mono" style="fill:${it.color}">${it.factor >= 100 ? Math.round(it.factor) : it.factor.toFixed(1)}×</text>\n`;
    out += `  <text x="${rx + rw - 10}" y="${y + 24}" text-anchor="end" class="muted mono">${esc(it.detail)}</text>\n`;
  });

  out += `  <text x="24" y="${H - 14}" class="foot">Sources: docs/performance/performance.md, docs/performance/benchmarks/porffor-primitive-sweep.json, docs/performance/benchmarks/porffor-pty-bench.json. Binary .rela.dyn relocations dropped 99.96% (3.53 MB → 1.34 KB).</text>\n`;
  fs.writeFileSync(path.join(IMAGES, "perf-runtime-comparison.svg"), svgWrap(W, H, "Porffor Native vs Node.js", out));
}

// ---------------------------------------------------------------------------
// 5 & 6. Real Differential CPU Flamegraphs (SVG rendered directly from JSON)
// ---------------------------------------------------------------------------
interface FlameNode {
  n: number;
  kids: Record<string, FlameNode>;
}

function diffColor(beforeVal: number, afterVal: number): string {
  if (beforeVal === 0 && afterVal > 0) return "#d64545";
  const delta = (afterVal - beforeVal) / Math.max(beforeVal, 1); // -1 = fully eliminated, +1 = doubled
  const clamped = Math.max(-1, Math.min(1, delta));
  if (clamped <= 0) {
    // Cool blue/teal for reductions
    const t = -clamped;
    const r = Math.round(58 - 30 * t);
    const g = Math.round(115 + 65 * t);
    const b = Math.round(160 + 80 * t);
    return `rgb(${r},${g},${b})`;
  } else {
    // Warm orange/red for regressions
    const t = clamped;
    const r = Math.round(190 + 58 * t);
    const g = Math.round(120 - 55 * t);
    const b = Math.round(70 - 30 * t);
    return `rgb(${r},${g},${b})`;
  }
}

function shortSym(name: string): string {
  return name
    .replaceAll("alloc::string::String", "String")
    .replaceAll("alloc::vec::Vec", "Vec")
    .replaceAll("core::option::Option", "Option")
    .replaceAll("std::collections::hash::map::HashMap", "HashMap")
    .replaceAll("hashbrown::map::HashMap", "HashMap")
    .replaceAll(", std::hash::random::RandomState", "")
    .replaceAll(", alloc::alloc::Global", "");
}

function renderDiffFlamePanel(
  beforeRoot: FlameNode,
  afterRoot: FlameNode,
  x: number,
  y: number,
  w: number,
  maxDepth: number,
  rowH: number,
  title: string,
  subtitle: string,
): string {
  const total = beforeRoot.n || 1;
  const h = 58 + (maxDepth + 1) * rowH + 16;
  let out = "";
  out += `  <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${x + 14}" y="${y + 22}" class="sec">${esc(title)}</text>\n`;
  out += `  <text x="${x + 14}" y="${y + 38}" class="muted">${esc(subtitle)}</text>\n`;

  const baseY = y + h - 12 - rowH;
  const innerX = x + 12;
  const innerW = w - 24;

  // Root bar
  const rootColor = diffColor(beforeRoot.n, afterRoot.n);
  out += `  <rect x="${innerX}" y="${baseY}" width="${innerW}" height="${rowH - 1}" rx="2" fill="${rootColor}" stroke="${PALETTE.bg}" stroke-width="0.6"/>\n`;
  out += `  <text x="${innerX + 5}" y="${baseY + rowH - 5}" class="tick mono" style="fill:#ffffff;font-weight:600">all (${beforeRoot.n.toLocaleString()} → ${afterRoot.n.toLocaleString()} samples, ${(((afterRoot.n - beforeRoot.n) / total) * 100).toFixed(1)}%)</text>\n`;

  function walk(bNode: FlameNode, aNode: FlameNode | undefined, depth: number, leftX: number, spanW: number): void {
    if (depth > maxDepth || spanW < 2.2) return;
    const entries = Object.entries(bNode.kids).sort((a, b) => b[1].n - a[1].n);
    let cursor = leftX;
    const ry = baseY - depth * rowH;
    for (const [name, childB] of entries) {
      const cw = (childB.n / total) * innerW;
      if (cw < 1.6) {
        cursor += cw;
        continue;
      }
      const childA = aNode?.kids?.[name];
      const aVal = childA?.n ?? 0;
      const fill = diffColor(childB.n, aVal);
      out += `  <rect x="${cursor.toFixed(1)}" y="${ry}" width="${Math.max(1, cw - 0.6).toFixed(1)}" height="${rowH - 1}" rx="1.5" fill="${fill}" stroke="${PALETTE.bg}" stroke-width="0.5"/>\n`;
      const clean = shortSym(name);
      const maxChars = Math.floor((cw - 6) / 6.0);
      if (maxChars >= 5) {
        const label = clean.length > maxChars ? `${clean.slice(0, maxChars - 1)}…` : clean;
        out += `  <text x="${(cursor + 3).toFixed(1)}" y="${ry + rowH - 4.5}" class="tick mono" style="fill:#f8fafc">${esc(label)}</text>\n`;
      }
      walk(childB, childA, depth + 1, cursor, cw);
      cursor += cw;
    }
  }

  walk(beforeRoot, afterRoot, 1, innerX, innerW);
  return out;
}

function generateFlamegraphs(): void {
  // 5. hexu-ui differential flamegraphs (3 key workloads stacked)
  const W = 1120;
  const rowH = 17;
  const depth = 5;
  const panelH = 58 + (depth + 1) * rowH + 16;
  const H = 96 + 3 * panelH + 2 * 14 + 24;

  const specs = [
    {
      file: "hexu-ui-palette-flamegraph.json",
      title: "palette.idle @ 10,000 agents: Differential CPU Flamegraph",
      sub: "558 → 13 samples (-97.7% retired user instructions) · Width = Before share · Blue = eliminated, Red = hotter",
    },
    {
      file: "hexu-ui-frame-board-flamegraph.json",
      title: "frame.board (Kanban) @ 10,000 agents: Differential CPU Flamegraph",
      sub: "799 → 21 samples (-97.4% retired user instructions) · O(N) full-lane scan replaced by O(log N) binary-search culling",
    },
    {
      file: "hexu-ui-update-workspace-flamegraph.json",
      title: "update.workspace @ 10,000 agents: Differential CPU Flamegraph",
      sub: "579 → 30 samples (-94.8% retired user instructions) · Incremental attention & sidebar indices replace full-list rebuild",
    },
  ];

  let out = "";
  out += `  <text x="24" y="34" class="title">hexu-ui Differential CPU Flamegraphs (perf_event instructions:u)</text>\n`;
  out += `  <text x="24" y="54" class="subtitle">Same input and operation count before vs after · Blue frames show eliminated instructions · Interactive HTML versions linked in docs/performance/performance-hexu-ui.md</text>\n`;
  // Color scale legend
  out += `  <rect x="860" y="21" width="14" height="12" rx="2" fill="rgb(28,180,240)"/>\n`;
  out += `  <text x="879" y="31" class="muted">-100% (cut)</text>\n`;
  out += `  <rect x="960" y="21" width="14" height="12" rx="2" fill="rgb(58,115,160)"/>\n`;
  out += `  <text x="979" y="31" class="muted">0%</text>\n`;
  out += `  <rect x="1012" y="21" width="14" height="12" rx="2" fill="rgb(248,65,40)"/>\n`;
  out += `  <text x="1031" y="31" class="muted">+100%</text>\n`;

  specs.forEach((sp, idx) => {
    const raw = JSON.parse(fs.readFileSync(path.join(BENCHMARKS, sp.file), "utf8"));
    const py = 72 + idx * (panelH + 14);
    out += renderDiffFlamePanel(raw.before, raw.after, 24, py, W - 48, depth, rowH, sp.title, sp.sub);
  });
  out += `  <text x="24" y="${H - 12}" class="foot">Sources: docs/performance/benchmarks/hexu-ui-palette-flamegraph.json, docs/performance/benchmarks/hexu-ui-frame-board-flamegraph.json, docs/performance/benchmarks/hexu-ui-update-workspace-flamegraph.json.</text>\n`;
  fs.writeFileSync(path.join(IMAGES, "perf-flamegraph-hexu-ui.svg"), svgWrap(W, H, "hexu-ui Differential CPU Flamegraphs", out));

  // 6. Porffor daemon worker differential flamegraph
  const pRaw = JSON.parse(fs.readFileSync(path.join(BENCHMARKS, "porffor-flamegraph.json"), "utf8"));
  const pDepth = 16;
  const pPanelH = 58 + (pDepth + 1) * rowH + 16;
  const pH = 96 + pPanelH + 24;
  let pOut = "";
  pOut += `  <text x="24" y="34" class="title">Porffor Native Daemon Worker: Differential CPU Flamegraph</text>\n`;
  pOut += `  <text x="24" y="54" class="subtitle">hexu-server/scripts/porffor-load.mjs (2,000 agents, 40-file diff, 2,000 terminal lines, 10 s turn) · 1 sample per 1,000,003 user instructions</text>\n`;
  pOut += `  <rect x="860" y="21" width="14" height="12" rx="2" fill="rgb(28,180,240)"/>\n`;
  pOut += `  <text x="879" y="31" class="muted">-100% (cut)</text>\n`;
  pOut += `  <rect x="960" y="21" width="14" height="12" rx="2" fill="rgb(58,115,160)"/>\n`;
  pOut += `  <text x="979" y="31" class="muted">0%</text>\n`;
  pOut += `  <rect x="1012" y="21" width="14" height="12" rx="2" fill="rgb(248,65,40)"/>\n`;
  pOut += `  <text x="1031" y="31" class="muted">+100%</text>\n`;
  pOut += renderDiffFlamePanel(
    pRaw.before,
    pRaw.after,
    24,
    72,
    W - 48,
    pDepth,
    rowH,
    "Daemon Worker Before (54aa1a1) → After (Porffor patches 24–26 + zero-copy terminal codec)",
    "82,956 → 62,718 samples (-24.4% total worker instructions; terminal output -75%, workspace list -26%, timeline -27%)",
  );
  pOut += `  <text x="24" y="${pH - 12}" class="foot">Source: docs/performance/benchmarks/porffor-flamegraph.json. Interactive zoomable flamegraph: docs/performance/benchmarks/porffor-flamegraph.html.</text>\n`;
  fs.writeFileSync(path.join(IMAGES, "perf-flamegraph-porffor.svg"), svgWrap(W, pH, "Porffor Daemon Differential Flamegraph", pOut));
}

// ---------------------------------------------------------------------------
// 7. Speech (STT Lab) & Storage (SQLite vs libSQL vs Turso) Lab Studies
// ---------------------------------------------------------------------------
function generateSpeechAndStorageChart(): void {
  const W = 1120;
  const H = 430;
  let out = "";
  out += `  <text x="24" y="34" class="title">Subsystem Lab Studies: Local Speech Recognition &amp; Embedded Storage</text>\n`;
  out += `  <text x="24" y="54" class="subtitle">Left: sherpa-onnx v2.0.4 vs transcribe.cpp v0.6.0 (JFK 11 s warm latency, RX 7900 XTX / 9950X) · Right: SQLite 3.55.0 vs libSQL 0.10.0 vs Turso 0.8.4</text>\n`;

  // Left panel: STT warm latency (ms, log scale) + xRT + RSS
  const lx = 24, ly = 72, lw = 532, lh = 318;
  out += `  <rect x="${lx}" y="${ly}" width="${lw}" height="${lh}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${lx + 16}" y="${ly + 24}" class="sec">Local STT Latency: 11 s Audio (ms, log scale, lower is better)</text>\n`;

  const stt = [
    { name: "transcribe.cpp Vulkan · Parakeet v2", ms: 45, xrt: "245× RT · 346 MB", color: PALETTE.after },
    { name: "transcribe.cpp Vulkan · Cohere 2.0", ms: 49, xrt: "225× RT · 405 MB", color: PALETTE.after },
    { name: "transcribe.cpp Vulkan · Moonshine", ms: 92, xrt: "119× RT · 473 MB", color: PALETTE.cyan },
    { name: "sherpa-onnx CPU (4t) · Parakeet v3", ms: 602, xrt: "18.3× RT · 1.6 GB", color: PALETTE.accent },
    { name: "transcribe.cpp CPU · Moonshine", ms: 614, xrt: "17.9× RT · 1.1 GB", color: PALETTE.accent },
    { name: "sherpa-onnx CPU (4t) · Parakeet v2", ms: 763, xrt: "14.4× RT · 1.6 GB", color: PALETTE.accent },
    { name: "transcribe.cpp CPU · Nemotron 3.5", ms: 810, xrt: "13.6× RT · 1.6 GB", color: PALETTE.amber },
    { name: "sherpa-onnx CPU (4t) · Nemotron 3.5", ms: 4418, xrt: "2.5× RT · 1.2 GB", color: PALETTE.before },
  ];

  const spx = lx + 215, spw = 205;
  const logMin = Math.log10(20), logMax = Math.log10(6000);
  const xStt = (ms: number) => spx + ((Math.log10(ms) - logMin) / (logMax - logMin)) * spw;

  for (const t of [30, 100, 300, 1000, 3000]) {
    const gx = xStt(t);
    out += `  <line x1="${gx.toFixed(1)}" y1="${ly + 38}" x2="${gx.toFixed(1)}" y2="${ly + lh - 28}" stroke="${PALETTE.grid}"/>\n`;
    out += `  <text x="${gx.toFixed(1)}" y="${ly + lh - 12}" text-anchor="middle" class="tick mono">${t >= 1000 ? `${t / 1000}s` : `${t}ms`}</text>\n`;
  }
  stt.forEach((s, i) => {
    const y = ly + 46 + i * 30;
    const w = xStt(s.ms) - spx;
    out += `  <text x="${spx - 8}" y="${y + 12}" text-anchor="end" class="lbl">${esc(s.name)}</text>\n`;
    out += `  <rect x="${spx}" y="${y + 1}" width="${w.toFixed(1)}" height="14" rx="3" fill="${s.color}"/>\n`;
    out += `  <text x="${(spx + w + 5).toFixed(1)}" y="${y + 12}" class="val mono" style="fill:${s.color}">${s.ms}ms</text>\n`;
    out += `  <text x="${lx + lw - 10}" y="${y + 23}" text-anchor="end" class="muted mono">${esc(s.xrt)}</text>\n`;
  });

  // Right panel: Storage Engine Comparison (WAL 16-reader throughput + 52-query audit)
  const rx = 572, ry = 72, rw = 524, rh = 318;
  out += `  <rect x="${rx}" y="${ry}" width="${rw}" height="${rh}" rx="8" fill="${PALETTE.panel}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${rx + 16}" y="${ry + 24}" class="sec">Storage Study: WAL 16-Reader Contention (4 s) &amp; 52-Query SQL Audit</text>\n`;

  const wal = [
    { name: "SQLite 3.55.0 (rusqlite)", reads: 986803, p50: "37.6 µs p50 · 52/52 SQL OK", color: PALETTE.after },
    { name: "Turso 0.8.4 (syscall)", reads: 296207, p50: "315.6 µs p50 · 26/52 SQL OK", color: PALETTE.amber },
    { name: "libSQL 0.10.0 (SQLite 3.45.1)", reads: 79029, p50: "712.4 µs p50 · 51/52 SQL OK", color: PALETTE.before },
    { name: "Turso 0.8.4 (io_uring)", reads: 0, p50: "Infinite livelock (351% CPU)", color: PALETTE.before },
  ];

  const wpx = rx + 185, wpw = 250, wmax = 1050000;
  const xWal = (v: number) => wpx + (v / wmax) * wpw;
  for (const t of [0, 250000, 500000, 750000, 1000000]) {
    const gx = xWal(t);
    out += `  <line x1="${gx.toFixed(1)}" y1="${ry + 38}" x2="${gx.toFixed(1)}" y2="${ry + 188}" stroke="${PALETTE.grid}"/>\n`;
    out += `  <text x="${gx.toFixed(1)}" y="${ry + 202}" text-anchor="middle" class="tick mono">${t === 0 ? "0" : `${t / 1000}K`}</text>\n`;
  }
  wal.forEach((e, i) => {
    const y = ry + 48 + i * 35;
    const w = Math.max(e.reads > 0 ? 4 : 0, xWal(e.reads) - wpx);
    out += `  <text x="${wpx - 8}" y="${y + 12}" text-anchor="end" class="lbl">${esc(e.name)}</text>\n`;
    if (w > 0) {
      out += `  <rect x="${wpx}" y="${y + 1}" width="${w.toFixed(1)}" height="14" rx="3" fill="${e.color}"/>\n`;
      out += `  <text x="${(wpx + w + 6).toFixed(1)}" y="${y + 12}" class="val mono" style="fill:${e.color}">${(e.reads / 1000).toFixed(0)}K reads</text>\n`;
    } else {
      out += `  <text x="${wpx + 4}" y="${y + 12}" class="val mono" style="fill:${PALETTE.before}">livelock (0 completed)</text>\n`;
    }
    out += `  <text x="${rx + rw - 12}" y="${y + 25}" text-anchor="end" class="muted mono">${esc(e.p50)}</text>\n`;
  });

  // Mini summary callout box inside right card
  out += `  <rect x="${rx + 16}" y="${ry + 216}" width="${rw - 32}" height="86" rx="6" fill="${PALETTE.bg}" stroke="${PALETTE.border}"/>\n`;
  out += `  <text x="${rx + 28}" y="${ry + 236}" class="val" style="fill:${PALETTE.after}">Decision: Keep upstream SQLite 3.55.0 (node:sqlite + rusqlite)</text>\n`;
  out += `  <text x="${rx + 28}" y="${ry + 254}" class="muted">• 12.5× higher 16-reader WAL throughput than libSQL; 3.3× higher than Turso syscall</text>\n`;
  out += `  <text x="${rx + 28}" y="${ry + 270}" class="muted">• O(1) WAL checkpoint (10.3K ins @ 259 MB) vs Turso O(N) (1.40M ins, 135.8×)</text>\n`;
  out += `  <text x="${rx + 28}" y="${ry + 286}" class="muted">• 1 alloc / 160 B per 50-row query vs libSQL 308 allocs / 13.3 KB &amp; Turso 264 allocs / 9.7 KB</text>\n`;

  out += `  <text x="24" y="${H - 14}" class="foot">Sources: docs/research/transcription-benchmark.md and docs/research/turso-vs-sqlite.md (interactive 1 → 100B row charts in docs/performance/benchmarks/turso-vs-sqlite.html).</text>\n`;
  fs.writeFileSync(path.join(IMAGES, "perf-speech-and-storage.svg"), svgWrap(W, H, "Speech and Storage Benchmarks", out));
}

const README_THEMES = {
  light: { text: "#1f2328", muted: "#59636e", bar: "#8c959f", native: "#bd5200", axis: "#d1d9e0" },
  dark: { text: "#f0f6fc", muted: "#9198a1", bar: "#6e7681", native: "#e87a0c", axis: "#3d444d" },
};

// The README chart: transparent, large type for phones, one file for each GitHub theme.
function generateReadmeCharts() {
  const names = ["Node + Electron", "Node + hexu-ui", "Native + hexu-ui"];
  // Medians of the full-stack comparison in docs/performance/performance-hexu-ui.md.
  const panels = [
    { title: "UI ready and connected", unit: "ms", vals: [1512.8, 137.9, 133.3] },
    { title: "Cold start including daemon", unit: "ms", vals: [3717.6, 2244.3, 765.1] },
    { title: "Combined memory (PSS)", unit: "MB", vals: [721.2, 468.3, 299.5] },
  ];
  const fmt = (v: number, unit: string) => `${v.toLocaleString("en-US", { minimumFractionDigits: 1 })} ${unit}`;
  const label = panels.map((p) => `${p.title}: ${p.vals.map((v, i) => `${names[i]} ${fmt(v, p.unit)}`).join(", ")}`).join(". ");
  const W = 560, H = 352, x = 136, barW = 330;
  for (const [theme, c] of Object.entries(README_THEMES)) {
    let out = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" role="img" aria-label="${esc(label)}">
  <style>
    text { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif; font-size: 15px; fill: ${c.muted}; }
    .title { font-size: 16px; font-weight: 600; fill: ${c.text}; }
    .native { font-weight: 600; fill: ${c.text}; }
  </style>\n`;
    panels.forEach((p, row) => {
      const top = row * 122, max = Math.max(...p.vals);
      out += `  <text x="0" y="${top + 17}" class="title">${esc(p.title)}</text>\n`;
      p.vals.forEach((v, i) => {
        const y = top + 30 + i * 25, w = (v / max) * barW, cls = i === 2 ? ' class="native"' : "";
        out += `  <text x="0" y="${y + 13}"${cls}>${esc(names[i])}</text>\n`;
        out += `  <path d="M${x} ${y}h${(w - 4).toFixed(1)}a4 4 0 0 1 4 4v8a4 4 0 0 1-4 4H${x}z" fill="${i === 2 ? c.native : c.bar}"/>\n`;
        out += `  <text x="${(x + w + 8).toFixed(1)}" y="${y + 13}"${cls}>${fmt(v, p.unit)}</text>\n`;
      });
      out += `  <path d="M${x - 0.5} ${top + 26}v74" stroke="${c.axis}"/>\n`;
    });
    fs.writeFileSync(path.join(IMAGES, `perf-readme-${theme}.svg`), `${out}</svg>\n`);
  }
}

function generateWireCharts(): void {
  // Measurements from docs/performance/performance-network.md.
  const groups = [
    {
      heading: "Session traffic",
      panels: [
        { title: "Full session payload", unit: "B", gain: "48.1× smaller (-97.9%)", values: [
          ["Legacy JSON", 377452], ["TP3", 7842],
        ] },
        { title: "Full session packets", unit: "pkts", gain: "25.6× fewer packets", values: [
          ["Legacy JSON", 769], ["TP3", 30],
        ] },
      ],
    },
    {
      heading: "Compression by workload",
      panels: [
        { title: "Cold 180-entry timeline", unit: "B", gain: "25.9× smaller timeline", values: [
          ["Legacy JSON", 57676], ["TP3 LZ4", 4593], ["TP3 DictDeflate", 2519], ["TP3 Zstd", 2228],
        ] },
        { title: "3,638 B WAN frame", unit: "B", gain: "15.8× smaller WAN frame", values: [
          ["Legacy JSON", 3638], ["TP3 LZ4", 391], ["TP3 Zstd", 311], ["TP3 Dict-Zstd", 230],
        ] },
      ],
    },
    {
      heading: "Compression cost",
      panels: [
        { title: "Dict-Zstd encode (4,125 B)", unit: "µs", gain: "38.4× faster encode", values: [
          ["node:zlib", 42.97], ["tp3_native.node", 1.12],
        ] },
      ],
    },
  ] satisfies { heading: string; panels: { title: string; unit: string; gain: string; values: [string, number][] }[] }[];
  const fmt = (value: number, unit: string) => `${value.toLocaleString("en-US")} ${unit}`;
  const label = groups.flatMap(({ panels }) => panels.map(({ title, unit, values, gain }) =>
    `${title}: ${values.map(([name, value]) => `${name} ${fmt(value, unit)}`).join(", ")}, ${gain}`)).join(". ");

  const W = 560, pad = 8, x = 139, barW = 318, rowH = 23, headingH = 28, panelGap = 34;
  const H = pad * 2 + groups.reduce((height, { panels }) =>
    height + headingH + panels.reduce((sum, { values }) => sum + panelGap + values.length * rowH, 0), 0)
    - panelGap + 23;

  for (const [theme, c] of Object.entries(README_THEMES)) {
    let out = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" role="img" aria-label="${esc(label)}">
  <style>
    text { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif; font-size: 15px; fill: ${c.muted}; }
    .heading { font-size: 17px; font-weight: 700; fill: ${c.text}; }
    .title { font-size: 16px; font-weight: 600; fill: ${c.text}; }
    .native { font-weight: 700; fill: ${c.text}; }
  </style>\n`;
    let top = pad;
    for (const { heading, panels } of groups) {
      out += `  <text x="${pad}" y="${top + 17}" class="heading">${esc(heading)}</text>\n`;
      out += `  <path d="M${pad} ${top + 23.5}H${W - pad}" stroke="${c.axis}"/>\n`;
      top += headingH;
      for (const { title, unit, values, gain } of panels) {
        out += `  <text x="${pad}" y="${top + 17}" class="title">${esc(title)}</text>\n`;
        out += `  <text x="${W - pad}" y="${top + 17}" text-anchor="end" class="native">${esc(gain)}</text>\n`;
        values.forEach(([name, value], i) => {
          const y = top + 26 + i * rowH;
          const width = (value / values[0][1]) * barW;
          const isBest = i === values.length - 1;
          const cls = isBest ? ' class="native"' : "";
          out += `  <text x="${pad}" y="${y + 12}"${cls}>${esc(name)}</text>\n`;
          out += `  <path d="M${x} ${y}h${(width - 4).toFixed(1)}a4 4 0 0 1 4 4v7a4 4 0 0 1-4 4H${x}z" fill="${isBest ? c.native : c.bar}"/>\n`;
          out += `  <text x="${(x + width + 8).toFixed(1)}" y="${y + 12}"${cls}>${fmt(value, unit)}</text>\n`;
        });
        out += `  <path d="M${x - 0.5} ${top + 23}v${values.length * rowH}" stroke="${c.axis}"/>\n`;
        top += panelGap + values.length * rowH;
      }
    }
    fs.writeFileSync(path.join(IMAGES, `perf-wire-tp3-${theme}.svg`), `${out}</svg>\n`);
  }
}

generateFrametimeChart();
generateScalingChart();
generateHexuUiSpeedupsChart();
generateRuntimeComparisonChart();
generateFlamegraphs();
generateSpeechAndStorageChart();
generateReadmeCharts();
generateWireCharts();
console.log("Generated 11 SVG performance charts and flamegraphs in docs/images/charts/");
