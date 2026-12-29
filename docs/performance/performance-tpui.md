# TPUI Performance: Frame Budgets, Scaling, and Flamegraphs

Summary for `native/tpui`. Full logs: [performance.md](performance.md) and [picker-performance.md](../research/picker-performance.md).

## Full-Stack Comparison: Electron UI vs TPUI (`sortie` VM)

2026-12-29, quiet 4-core Intel Xeon `sortie` VM (Linux `6.12`, `Xvfb` `1280×800`, 1200×800 window, isolated `PASEO_HOME`), Paseo `v0.23.0` release artifacts, medians of 3 alternating `A/B/C` rounds:

- **Plain Paseo + Electron:** `@getpaseo/cli@0.23.0` (Node `v24.22.3`) + `Paseo-0.23.0-x64.tar.gz` (Electron 44)
- **Node Paseo + TPUI:** the same daemon + `tpui` (`v0.23.0-tp-6`)
- **TurboPaseo + TPUI:** native Porffor + `tpui` (both `v0.23.0-tp-6`)

| Metric | Plain Paseo + Electron | Node Paseo + TPUI | TurboPaseo + TPUI |
| --- | ---: | ---: | ---: |
| UI window mapped | 375.6 ms | 75.3 ms | **71.0 ms** |
| UI ready & daemon WS connected | 1,512.8 ms | 137.9 ms | **133.3 ms** |
| UI startup CPU | 2,370 ms | 150 ms | **130 ms** |
| Daemon cold start (wall / CPU) | 2,204.8 / 2,640 ms | 2,106.4 / 2,500 ms | **627.5 / 820 ms** |
| Combined cold start (daemon + UI ready) | 3,717.6 ms | 2,244.3 ms | **765.1 ms** |
| UI steady-state RAM (RSS / PSS) | 679.5 / 373.4 MB | 161.2 / 121.9 MB | **161.6 / 122.5 MB** |
| Daemon steady-state RAM (RSS / PSS) | 495.5 / 347.7 MB | 493.3 / 345.6 MB | **193.9 / 177.0 MB** |
| **Combined RAM (RSS / PSS)** | **1,175.1 / 721.2 MB** | **655.2 / 468.3 MB** | **355.5 / 299.5 MB** |
| Process / UI thread count | 10 procs (6 UI / 61 thr) | 5 procs (1 UI / 22 thr) | **4 procs (1 UI / 22 thr)** |
| Unpacked install size (UI / full stack) | 503.7 MB / 1,132.3 MB | 98.2 MB / 726.8 MB | **98.2 MB / 379.7 MB** |

Without a GPU, TPUI runs OpenGL via Mesa `llvmpipe`, which adds software LLVM/Mesa memory to its RSS and rasterizes on the CPU. Frame latency and UI-thread CPU on a real GPU are below.

## Methodology and Invariants

- **Budget:** 1 ms at p50 and p95 on the UI thread (layout, tessellation, GPU upload, submit).
- **Counters:** User-mode hardware counters (`perf_event_open` `instructions:u`, `cycles:u`, `cache-misses:u`, `branch-misses:u`) on the measured thread, and global allocator tracking (allocs, bytes, peak extra heap). Multi-run wall/CPU ranges on AMD Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`, Radeon RX 7900 series).
- **Exactness:** `--bench-digest` frame hashes, per-key cache tests, and `TPUI_SHOTS` pixel pairs of retained panels against full repaints.

## 1. Whole-Frame Latency: Retained GPU Panels (`pane.rs`)

On Linux, a separate thread uploads, submits and presents. With a profile-guided build at host load 9 to 13, the UI thread's median CPU time per frame is 0.37–0.63 ms at p50, and at p95 0.68–0.89 ms, or 1.01 ms while typing. At load 8 to 10 every part had a p95 of 0.91 ms or less in each of three runs; at load 27 or more it was 1.1 to 2.2 ms. [Method, per-part tables, work per frame, the other thread's time and rejected variants](performance.md#tpui-frame-time-with-a-thread-that-draws).

### Before the thread that draws

[Mechanism, per-part tables, rejected experiments and checks](performance.md#tpui-frame-time-after-64fff24). These times leave out acquiring, submitting and presenting the picture.

![TPUI whole-frame cost before and after retained GPU panels](../images/charts/perf-tpui-frametime.svg)

Across idle, hover, scroll, sidebar and typing, p50 fell 1.15-2.06 -> 0.47-1.44 ms with 2.2-4.1x fewer instructions.

## 2. Algorithmic Scaling (`N = 1` to `100,000`)

Pass `8dd4e99` -> `b4a6358` removed O(N) per-frame scans and O(N^2) history/dedup loops across 22 workloads ([report](benchmarks/tpui-perf.html), [JSON](benchmarks/tpui-perf.json), [changes](performance.md#key-architectural-and-algorithmic-changes)):

![TPUI log-log algorithmic scaling curves](../images/charts/perf-tpui-scaling.svg)

Instructions at 10K, bounded at 100K:

- `update.agent` 125.1x (`179.12 M -> 1.43 M`) and `update.workspace` 99.1x (`131.27 M -> 1.33 M`), both O(N)->O(log N)
- `palette.idle` 25.8x (`46.69 M -> 1.81 M`) and `frame.sidebar` 5.2x, both O(N)->O(1)
- `history.load` 6.4x (O(N^2)->O(N)), `frame.board` 7.3x, `palette.type` 4.0x
- `stream.code` 3.7x @ 100 KB (O(doc)->O(delta))
- `find.type` 34.8x in total (`226.1 M -> 10.6 M -> 6.50 M`, O(rows*matches)->O(rows+matches))

### Import Page

A release of `0e0081b` lays out only visible rows and re-sorts only on search/filter changes:

| Workload | 10 sessions | 1,000 | 10,000 |
| --- | ---: | ---: | ---: |
| `frame.import` (pointer over rows) | 1.37 M ins, 0.16 ms CPU | 1.42 M, 0.16 ms | 1.48 M, 0.22 ms |
| `import.type` (one search letter) | 1.80 M, 0.27 ms | 2.05 M, 0.36 ms | 3.96 M, 0.87 ms |

Whole frames with 600 sessions (2419x1623, 320 agents, one 6-8 s run beside a conversation in the same build) missed 1 ms at host load 67-118 (calm host unmeasured). Pages repaint every frame, unlike `pane.rs`, so an idle import page takes 2.4x the instructions of an idle conversation:

| Interaction | Import page p50 / p95 | Conversation p50 / p95 | Instructions at p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.46 / 2.61 ms | 0.93 / 1.71 ms | 3.35 M, 1.41 M |
| Pointer over rows | 1.99 / 2.97 ms | 1.55 / 2.67 ms | 3.43 M, 1.79 M |
| Scrolling | 1.78 / 2.62 ms | 1.76 / 2.59 ms | 3.60 M, 2.70 M |

### Pickers, Streaming, and Skills Scanning

![Measured speedups across TPUI, pickers, Find, streaming, and skills](../images/charts/perf-tpui-speedups.svg)

- **[Pickers and web turn timing](../research/picker-performance.md)** ([report](benchmarks/tpui-pickers.html)): at 10K agents, empty split 381x, `@` 7.8x, `@task` 5.5x; `deriveStreamTurnTiming` 13.7x at 10K carried rows.
- **Skills (`native/tpui/src/skills.rs`):** Event-scoped Linux `inotify`, reused `PathBuf` + carried `FileStamp`, lockstep duplicate checks, lazy Hygiene consolidations and precomputed UI haystacks cut warm rescans 63.15 -> 0.0293 ms (2,155x) with 100% parity (158 skills, 38 duplicate groups).

## 3. Differential CPU Flamegraphs

Sampled `instructions:u` on identical inputs and op counts; width = baseline share, blue = eliminated, red = hotter.

![TPUI differential CPU flamegraphs](../images/charts/perf-flamegraph-tpui.svg)

### Interactive Flamegraph and Regression Index

| Workload | Baseline -> Candidate samples | Interactive / SVG Artifact |
| --- | ---: | --- |
| `palette.idle` (10K agents) | 558 -> 13 | [HTML](benchmarks/tpui-palette-flamegraph.html) ([JSON](benchmarks/tpui-palette-flamegraph.json)) |
| `frame.board` (10K agents) | 799 -> 21 | [HTML](benchmarks/tpui-frame-board-flamegraph.html) ([JSON](benchmarks/tpui-frame-board-flamegraph.json)) |
| `find.type` (10K rows) | 2,599 -> 121 | [HTML](benchmarks/tpui-find-flamegraph.html) ([JSON](benchmarks/tpui-find-flamegraph.json)) |
| `update.workspace` (10K agents) | 579 -> 30 | [HTML](benchmarks/tpui-update-workspace-flamegraph.html) ([JSON](benchmarks/tpui-update-workspace-flamegraph.json)) |
| `history.load` (10K rows) | 948 -> 142 | [HTML](benchmarks/tpui-history-flamegraph.html) ([JSON](benchmarks/tpui-history-flamegraph.json)) |
| `stream.code` (100 KB) | 10,853 -> 1,801 | [HTML](benchmarks/tpui-stream-code-flamegraph.html) ([JSON](benchmarks/tpui-stream-code-flamegraph.json)) |
| `frame.hover` (10K rows) | 84 -> 102 | [HTML](benchmarks/tpui-frame-hover-flamegraph.html) ([JSON](benchmarks/tpui-frame-hover-flamegraph.json)) |
| Empty split picker (10K agents) | 13,920 -> 36 | [Before](benchmarks/picker-profiles/split_empty-before.svg) / [After](benchmarks/picker-profiles/split_empty-after.svg) / [Diff](benchmarks/picker-profiles/split_empty-diff-before.svg) |
| Bare `@` mention (10K agents) | 2,355 -> 357 | [Before](benchmarks/picker-profiles/mention-before.svg) / [After](benchmarks/picker-profiles/mention-after.svg) / [Diff](benchmarks/picker-profiles/mention-diff-before.svg) |
| Partial `@task` mention (10K agents) | 2,209 -> 703 | [Before](benchmarks/picker-profiles/partial-before.svg) / [After](benchmarks/picker-profiles/partial-after.svg) / [Diff](benchmarks/picker-profiles/partial-diff-before.svg) |
| 25-workload desktop check | 130 baseline / 98 final pts | [HTML sweep](benchmarks/tpui-desktop-check.html) ([JSON](benchmarks/tpui-desktop-check.json)) |

`frame.hover` is at the noise floor, and the desktop check rose by at most 4.4% (noise).

## Reproduction

```sh
bun scripts/perf-charts.ts                                  # regenerate static SVGs
TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>
TPUI_PANES=0 TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>
python3 scripts/tpui-scale-report.py --run Before=<old-bin> After=<new-bin>
scripts/tpui-profile.sh <bench-build> update.workspace=10000 after.data
```
