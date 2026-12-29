# TPUI Performance: Frame Budgets, Scaling, and Flamegraphs

Methodology, whole-frame measurements, multi-decade scaling curves, and differential CPU flamegraphs
for the native Rust desktop client (`native/tpui`). Chronological logs and raw measurements are in
[docs/performance.md](performance.md), [docs/picker-performance.md](picker-performance.md), and the
JSON/HTML sidecars linked below.

## Methodology and Invariants

- **Whole-frame budget:** 1 ms at p50 and p95 on the UI thread covering layout, tessellation, GPU
  buffer upload, and command submission (not layout alone).
- **Load-independent counters:** Scaling and regression sweeps record user-mode hardware counters
  (`perf_event_open` `instructions:u`, `cycles:u`, `cache-misses:u`, `branch-misses:u`) on the
  measured thread alongside a custom global allocator counting heap allocations, allocated bytes,
  and peak extra heap. Wall/CPU times are reported with multi-run ranges on AMD Ryzen 9 9950X
  (16C/32T, Linux `7.4.0-6-cachyos`, Radeon RX 7900 series).
- **Exactness verification:** Exact cuts are verified against `--bench-digest` frame hashes across
  the benchmark suite, unit tests covering every cache key dimension, and `TPUI_SHOTS` pixel pairs
  comparing retained panels against fresh full repaints.

## 1. Whole-Frame Latency: Retained GPU Panels (`pane.rs`)

Most of each frame previously went into re-laying out and re-tessellating unchanged panels.
[`pane.rs`](../native/tpui/src/pane.rs) retains the geometry of the five primary panels (sidebar,
tabs, conversation, message box, explorer) and their rows in GPU buffers. When one row updates,
TPUI repaints only that row, translates shifted rows by an offset, and reuses the remaining buffers.
Triangles are ordered by texture and clip rectangle where non-overlapping, cutting idle draw calls
from 313 to about 70, and identical spinners share one tessellated arc per frame.

Workload: stand-in daemon with 320 agents (24 working), 300-row conversation, split diff,
2419x1623 at 60 fps, two paired 10 s runs per interaction profile:

![TPUI whole-frame cost before and after retained GPU panels](perf-tpui-frametime.svg)

| Interaction profile | p50 before -> after | p95 before -> after | UI instructions at p50 | Reduction |
| --- | ---: | ---: | ---: | ---: |
| Only spinners move | 1.72-1.90 -> 0.71-0.73 ms | 2.53-2.56 -> 1.12-1.16 ms | 6.15 M -> 1.50 M | 4.1x |
| Pointer over conversation | 1.66-1.68 -> 0.56-0.76 ms | 1.98-2.49 -> 1.11-1.31 ms | 6.24 M -> 2.25 M | 2.8x |
| Scrolling | 1.15-2.06 -> 0.62-1.44 ms | 1.93-2.93 -> 1.11-2.23 ms | 6.50 M -> 2.89 M | 2.2x |
| Pointer over sidebar | 1.47-1.51 -> 0.55-0.87 ms | 1.91-2.42 -> 1.07-1.41 ms | 6.48 M -> 2.67 M | 2.4x |
| Typing in composer | 1.66-1.67 -> 0.47-0.80 ms | 2.04-2.68 -> 0.72-1.58 ms | 6.45 M -> 1.96 M | 3.3x |

With 10 daemon events/s (active streaming plus background status updates), p50 fell from
0.99-1.97 ms to 0.58-1.14 ms and p95 from 1.96-2.66 ms to 1.16-1.82 ms. Resident memory rose by
1.6 MB (198.6 -> 200.2 MB); reserved GPU memory stayed unchanged at 267.6 MB.

## 2. Algorithmic Scaling (`N = 1` to `100,000`)

Every list and interactive view is held to scaling with visible rows rather than total history or
agent count. The full-repository optimization pass (`8dd4e99` -> `b4a6358`) eliminated O(N) per-frame
scans and O(N^2) history/deduplication loops across 22 workloads in the
[interactive 12-decade scaling report](tpui-perf.html) ([raw JSON](tpui-perf.json)):

![TPUI log-log algorithmic scaling curves](perf-tpui-scaling.svg)

| Workload | Scale N | Instructions/op (before -> after) | Speedup | Allocs/op (before -> after) | Complexity shift |
| --- | ---: | ---: | ---: | ---: | --- |
| `update.agent` | 10,000 | 179.12 M -> 1.43 M | 125.1x | 250,962 -> 517 | O(N) -> O(log N) |
| `update.agent` | 100,000 | skipped (>8 s) -> 1.51 M | bounded | - -> 518 | O(N) -> O(log N) |
| `update.workspace` | 10,000 | 131.27 M -> 1.33 M | 99.1x | 200,922 -> 494 | O(N) -> O(log N) |
| `palette.idle` | 10,000 | 46.69 M -> 1.81 M | 25.8x | 10,520 -> 498 | O(N) -> O(1) |
| `frame.board` (Kanban) | 10,000 | 16.88 M -> 2.30 M | 7.3x | 849 -> 821 | O(N) -> O(log N) |
| `history.load` (per row) | 10,000 | 52,390 -> 8,228 | 6.4x | 9 -> 6 | O(N^2) -> O(N) |
| `frame.sidebar` | 10,000 | 6.82 M -> 1.32 M | 5.2x | 429 -> 423 | O(N) -> O(1) |
| `palette.type` | 10,000 | 122.70 M -> 30.45 M | 4.0x | 43,074 -> 3,035 | cached sections + ASCII |
| `stream.code` | 100,000 B | 20.61 M -> 5.59 M | 3.7x | 4,893 -> 1,646 | O(doc) -> O(delta) |
| `find.type` (10K rows) | 10,000 | 226.1 M -> 10.6 M -> 6.50 M | 34.8x total | 35,222 -> 942 | O(rows*matches) -> O(rows+matches) |

### Import Page

A release of `0e0081b` lays out only the rows in view, and arranges the list again when the search or
a filter changes:

| Workload | 10 sessions | 1,000 | 10,000 |
| --- | ---: | ---: | ---: |
| `frame.import` (pointer over the rows) | 1.37 M instructions, 0.16 ms CPU | 1.42 M, 0.16 ms | 1.48 M, 0.22 ms |
| `import.type` (a letter of the search) | 1.80 M, 0.27 ms | 2.05 M, 0.36 ms | 3.96 M, 0.87 ms |

Whole frames of the window with 600 sessions (2419x1623, 320 agents, one 6 to 8 s run beside a
conversation in the same build) missed the 1 ms budget on a host with a load of 67 to 118. A calm host
was not measured. Pages are painted anew in every frame, unlike the five panels of `pane.rs`, so an
idle import page takes 2.4 times the instructions of an idle conversation:

| Interaction | Import page p50 / p95 | Conversation p50 / p95 | Instructions at p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.46 / 2.61 ms | 0.93 / 1.71 ms | 3.35 M, 1.41 M |
| Pointer over the rows | 1.99 / 2.97 ms | 1.55 / 2.67 ms | 3.43 M, 1.79 M |
| Scrolling | 1.78 / 2.62 ms | 1.76 / 2.59 ms | 3.60 M, 2.70 M |

### Pickers, Streaming, and Skills Scanning

![Measured speedups across TPUI, pickers, Find, streaming, and skills](perf-tpui-speedups.svg)

- **Pickers ([picker-performance.md](picker-performance.md), [interactive report](tpui-pickers.html)):**
  At 10,000 agents, empty split suggestions dropped from 1,160.25 M to 3.05 M instructions
  (381x, 118.54 -> 0.64 ms CPU) by replacing O(N^2) vector deduplication with a 20-item bounded
  borrowed scan. Mention pickers (`@` and `@task`) dropped 7.8x and 5.5x via a fixed 3-element
  sorted prefix (`partition_point`), cutting allocations from 41K-81K/frame to <1,000/frame.
- **Web turn timing:** `deriveStreamTurnTiming` keeps carried IDs separate from active head IDs
  until turn close, reducing extension cost from O(T + H) to O(H): 26.89 -> 1.97 us CPU at 10,000
  carried rows (13.7x faster) and 189.3 -> 99.7 MB peak RSS at 100,000 rows.
- **Skills scanning (`native/tpui/src/skills.rs`):** Event-scoped Linux `inotify` invalidation,
  reused `PathBuf` + carried `FileStamp`, lockstep duplicate comparison, lazy Hygiene consolidations,
  and precomputed UI search haystacks cut warm rescans from 63.15 ms to 0.0293 ms (2,155x faster,
  99.95% reduction) with 100% parity across 158 skills and 38 duplicate groups.

## 3. Differential CPU Flamegraphs

All flamegraphs sample `perf_event` `instructions:u` over identical inputs and operation counts
before and after each optimization. Frame width shows the baseline instruction share; blue indicates
eliminated work and red indicates hotter paths.

![TPUI differential CPU flamegraphs](perf-flamegraph-tpui.svg)

### Interactive Flamegraph and Regression Index

| Workload | Baseline -> Candidate samples | Reduction | Interactive / SVG Artifact |
| --- | ---: | ---: | --- |
| `palette.idle` (10K agents) | 558 -> 13 | -97.7% | [HTML flamegraph](tpui-palette-flamegraph.html) ([JSON](tpui-palette-flamegraph.json)) |
| `frame.board` (10K agents) | 799 -> 21 | -97.4% | [HTML flamegraph](tpui-frame-board-flamegraph.html) ([JSON](tpui-frame-board-flamegraph.json)) |
| `find.type` (10K rows) | 2,599 -> 121 | -95.3% | [HTML flamegraph](tpui-find-flamegraph.html) ([JSON](tpui-find-flamegraph.json)) |
| `update.workspace` (10K agents) | 579 -> 30 | -94.8% | [HTML flamegraph](tpui-update-workspace-flamegraph.html) ([JSON](tpui-update-workspace-flamegraph.json)) |
| `history.load` (10K rows) | 948 -> 142 | -85.0% | [HTML flamegraph](tpui-history-flamegraph.html) ([JSON](tpui-history-flamegraph.json)) |
| `stream.code` (100 KB) | 10,853 -> 1,801 | -83.4% | [HTML flamegraph](tpui-stream-code-flamegraph.html) ([JSON](tpui-stream-code-flamegraph.json)) |
| `frame.hover` (10K rows) | 84 -> 102 | noise floor | [HTML flamegraph](tpui-frame-hover-flamegraph.html) ([JSON](tpui-frame-hover-flamegraph.json)) |
| Empty split picker (10K agents) | 13,920 -> 36 | -99.7% | [Before](picker-profiles/split_empty-before.svg) / [After](picker-profiles/split_empty-after.svg) / [Diff](picker-profiles/split_empty-diff-before.svg) |
| Bare `@` mention (10K agents) | 2,355 -> 357 | -84.8% | [Before](picker-profiles/mention-before.svg) / [After](picker-profiles/mention-after.svg) / [Diff](picker-profiles/mention-diff-before.svg) |
| Partial `@task` mention (10K agents) | 2,209 -> 703 | -68.2% | [Before](picker-profiles/partial-before.svg) / [After](picker-profiles/partial-after.svg) / [Diff](picker-profiles/partial-diff-before.svg) |
| 25-workload desktop check | 130 baseline / 98 final pts | max +4.4% noise | [HTML sweep](tpui-desktop-check.html) ([JSON](tpui-desktop-check.json)) |

## Reproduction

```sh
# Regenerate all static SVG charts and differential flamegraphs from saved JSON
bun scripts/perf-charts.ts

# Whole-frame retained-panel benchmark (UI thread layout + tessellation + upload + submit)
TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>
TPUI_PANES=0 TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>

# 12-decade scaling sweep and differential CPU flamegraphs
python3 scripts/tpui-scale-report.py --run Before=<old-bin> After=<new-bin>
scripts/tpui-profile.sh <bench-build> update.workspace=10000 after.data
```
