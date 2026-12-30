# TPUI Performance: Frame Budgets, Scaling, and Flamegraphs

Compare desktop startup and memory, then isolate frame costs and scaling bottlenecks in TPUI.

[All documentation](../README.md) · [Measurement log](performance.md#measurement-log) · [Method](#methodology-and-invariants) · [Frames](#1-whole-frame-latency-retained-gpu-panels-paners) · [Scaling](#2-algorithmic-scaling-n--1-to-100000) · [Flamegraphs](#interactive-flamegraph-and-regression-index) · [Reproduction](#reproduction)

## Full-Stack Comparison: Electron UI vs TPUI (`sortie` VM)

2026-12-29, quiet 4-core Xeon `sortie` VM (Linux `6.12`, `Xvfb` `1280×800`, 1200×800 window, isolated `PASEO_HOME`), Paseo `v0.23.0` releases, medians of 3 alternating `A/B/C` rounds:
- **Plain + Electron:** `@getpaseo/cli@0.23.0` (Node `v24.22.3`) + `Paseo-0.23.0-x64.tar.gz` (Electron 44)
- **Node + TPUI:** same daemon + `tpui` (`v0.23.0-tp-6`)
- **Native + TPUI:** Porffor + `tpui` (`v0.23.0-tp-6`)

| Metric | Plain + Electron | Node + TPUI | Native + TPUI |
| --- | ---: | ---: | ---: |
| UI mapped / ready+WS | 375.6 / 1,512.8 ms | 75.3 / 137.9 ms | **71.0 / 133.3 ms** |
| UI startup CPU | 2,370 ms | 150 ms | **130 ms** |
| Daemon cold start (wall / CPU) | 2,204.8 / 2,640 ms | 2,106.4 / 2,500 ms | **627.5 / 820 ms** |
| Combined cold start | 3,717.6 ms | 2,244.3 ms | **765.1 ms** |
| UI steady-state RAM (RSS / PSS) | 679.5 / 373.4 MB | 161.2 / 121.9 MB | **161.6 / 122.5 MB** |
| Daemon steady-state RAM (RSS / PSS) | 495.5 / 347.7 MB | 493.3 / 345.6 MB | **193.9 / 177.0 MB** |
| **Combined RAM (RSS / PSS)** | **1,175.1 / 721.2 MB** | **655.2 / 468.3 MB** | **355.5 / 299.5 MB** |
| Procs (UI / threads) | 10 (6 / 61) | 5 (1 / 22) | **4 (1 / 22)** |
| Unpacked size (UI / stack) | 503.7 MB / 1,132.3 MB | 98.2 MB / 726.8 MB | **98.2 MB / 379.7 MB** |

Without a GPU, TPUI uses Mesa `llvmpipe` OpenGL (adds software RSS and CPU rasterization). Real-GPU figures follow.

## Methodology and Invariants

1 ms p50/p95 UI-thread budget (layout, tessellation, upload, submit). Thread `perf_event_open` (`instructions:u`, `cycles:u`, `cache-misses:u`, `branch-misses:u`) + global allocator stats on Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`, RX 7900). Exactness via `--bench-digest`, per-key cache tests, `TPUI_SHOTS` pixel pairs.

## 1. Whole-Frame Latency: Retained GPU Panels (`pane.rs`)

Linux offloads upload/submit/present to a render thread. PGO @ load 9-13: UI CPU median p50 `0.37-0.63 ms`, p95 `0.68-0.89 ms` (`1.01` typing); load 8-10: all p95 <=0.91 ms across 3 runs; load >=27: p95 `1.1-2.2 ms`. [Details & rejections](performance.md#tpui-frame-time-with-a-thread-that-draws).

### Before the thread that draws

[Details](performance.md#tpui-frame-time-after-64fff24) (excludes acquire/submit/present). Idle/hover/scroll/sidebar/typing p50 `1.15-2.06 → 0.47-1.44 ms`, 2.2-4.1× fewer ins.

![TPUI whole-frame cost before and after retained GPU panels](../images/charts/perf-tpui-frametime.svg)

## 2. Algorithmic Scaling (`N = 1` to `100,000`)

`8dd4e99→b4a6358` across 22 workloads ([report](benchmarks/tpui-perf.html), [JSON](benchmarks/tpui-perf.json), [changes](performance.md#key-architectural-and-algorithmic-changes)); instructions @ 10K (bounded @ 100K): `update.agent` 125.1× (`179.12→1.43M`) & `update.workspace` 99.1× (`131.27→1.33M`, O(N)→O(log N)); `palette.idle` 25.8× (`46.69→1.81M`) & `frame.sidebar` 5.2× (O(N)→O(1)); `history.load` 6.4× (O(N²)→O(N)); `frame.board` 7.3×; `palette.type` 4.0×; `stream.code` 3.7× @ 100 KB (O(doc)→O(delta)); `find.type` 34.8× (`226.1→10.6→6.50M`, O(rows×matches)→O(rows+matches)).

![TPUI log-log algorithmic scaling curves](../images/charts/perf-tpui-scaling.svg)

**Import page (`0e0081b`, visible rows only, re-sorts on filter change):** `10 / 1K / 10K` sessions (instructions, CPU): `frame.import` `1.37M (0.16ms) / 1.42M (0.16) / 1.48M (0.22)`; `import.type` `1.80M (0.27) / 2.05M (0.36) / 3.96M (0.87)`. Whole frames (600 sessions, 2419×1623, 320 agents, one 6-8 s run at load 67-118; missed 1 ms; calm unmeasured; repaints every frame unlike `pane.rs`, 2.4× idle ins vs chat; p50/p95 ms, import vs conversation): spinners `1.46/2.61` (3.35M) vs `0.93/1.71 ms` (1.41M); hover `1.99/2.97` (3.43M) vs `1.55/2.67` (1.79M); scroll `1.78/2.62` (3.60M) vs `1.76/2.59` (2.70M).

The separate [scaling report](benchmarks/tpui-scale.html) ([JSON](benchmarks/tpui-scale.json)) covers text layout cache lookups, streaming Markdown and workspace index rebuilds. It distinguishes measurements (M) from projections (P).

**Pickers, streaming & skills:** [Pickers/web turn timing](../research/picker-performance.md) ([report](benchmarks/tpui-pickers.html)): @ 10K empty split 381×, `@` 7.8×, `@task` 5.5×; `deriveStreamTurnTiming` 13.7×. Skills (`native/tpui/src/skills.rs`): `inotify`, reused `PathBuf`+`FileStamp`, lockstep dedup, lazy Hygiene, precomputed haystacks cut warm rescan `63.15→0.0293 ms` (2,155×; 158 skills, 38 dup groups).

![Measured speedups across TPUI, pickers, Find, streaming, and skills](../images/charts/perf-tpui-speedups.svg)

## 3. Differential CPU Flamegraphs

Sampled `instructions:u` on identical inputs/ops (width = baseline, blue = cut, red = hotter).

![TPUI differential CPU flamegraphs](../images/charts/perf-flamegraph-tpui.svg)

### Interactive Flamegraph and Regression Index

Baseline → candidate samples (10K unless noted):
- `palette.idle` `558→13` ([HTML](benchmarks/tpui-palette-flamegraph.html), [JSON](benchmarks/tpui-palette-flamegraph.json)) · `frame.board` `799→21` ([HTML](benchmarks/tpui-frame-board-flamegraph.html), [JSON](benchmarks/tpui-frame-board-flamegraph.json)) · `find.type` `2,599→121` ([HTML](benchmarks/tpui-find-flamegraph.html), [JSON](benchmarks/tpui-find-flamegraph.json))
- `update.workspace` `579→30` ([HTML](benchmarks/tpui-update-workspace-flamegraph.html), [JSON](benchmarks/tpui-update-workspace-flamegraph.json)) · `history.load` `948→142` ([HTML](benchmarks/tpui-history-flamegraph.html), [JSON](benchmarks/tpui-history-flamegraph.json)) · `stream.code` (100 KB) `10,853→1,801` ([HTML](benchmarks/tpui-stream-code-flamegraph.html), [JSON](benchmarks/tpui-stream-code-flamegraph.json)) · `frame.hover` `84→102` noise ([HTML](benchmarks/tpui-frame-hover-flamegraph.html), [JSON](benchmarks/tpui-frame-hover-flamegraph.json))
- [Picker profiles](../research/picker-performance.md#profiles) compare empty splits, `@` and `@task` at 10K. See the [desktop sweep](../research/picker-performance.md#verification-and-remaining-costs) for the 25-workload regression check.

## Reproduction

Run from the repository root. Substitute TPUI binaries built with the `bench` feature for the placeholders. The profile script needs Linux `perf`.

```sh
bun scripts/perf-charts.ts
TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>  # add TPUI_PANES=0 for baseline
python3 scripts/tpui-scale-report.py --run Before=<old-bin> After=<new-bin>
scripts/tpui-profile.sh <bench-build> update.workspace=10000 after.data
```
