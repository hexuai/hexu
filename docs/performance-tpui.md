# TPUI Performance: Frame Budgets, Scaling, and Flamegraphs

Methodology, whole-frame measurements, multi-decade scaling curves, and differential CPU flamegraphs for `native/tpui`. Full chronological logs: [docs/performance.md](performance.md) and [docs/picker-performance.md](picker-performance.md).

## Methodology and Invariants

- **Budget:** 1 ms at p50 and p95 on the UI thread (layout, tessellation, GPU upload, submit).
- **Counters:** User-mode hardware counters (`perf_event_open` `instructions:u`, `cycles:u`, `cache-misses:u`, `branch-misses:u`) on the measured thread + global allocator tracking (allocs, bytes, peak extra heap). Multi-run wall/CPU ranges on AMD Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`, Radeon RX 7900 series).
- **Exactness:** `--bench-digest` frame hashes, per-key cache tests, and `TPUI_SHOTS` pixel pairs comparing retained panels against full repaints.

## 1. Whole-Frame Latency: Retained GPU Panels (`pane.rs`)

[`pane.rs`](../native/tpui/src/pane.rs) retains geometry for the five primary panels (sidebar, tabs, conversation, message box, explorer) and their rows in GPU buffers; single-row updates repaint only that row and shift others by offset. Non-overlapping texture/clip batching cut idle draw calls 313 -> ~70, and identical spinners share one tessellated arc/frame.

Workload: stand-in daemon, 320 agents (24 working), 300-row chat, split diff, 2419x1623 @ 60 fps, two paired 10 s runs/profile. Full per-profile table, rejected experiments, and checks: [performance.md](performance.md#tpui-frame-time-after-64fff24).

![TPUI whole-frame cost before and after retained GPU panels](perf-tpui-frametime.svg)

- **Idle / hover / scroll / sidebar / typing:** p50 fell 1.15-2.06 -> 0.47-1.44 ms (2.2-4.1x fewer instructions: 6.15-6.50 M -> 1.50-2.89 M); at 10 daemon events/s, p50 0.99-1.97 -> 0.58-1.14 ms, p95 1.96-2.66 -> 1.16-1.82 ms. RSS +1.6 MB (198.6 -> 200.2 MB); reserved GPU memory 267.6 MB.

## 2. Algorithmic Scaling (`N = 1` to `100,000`)

Pass `8dd4e99` -> `b4a6358` eliminated O(N) per-frame scans and O(N^2) history/dedup loops across 22 workloads ([interactive 12-decade scaling report](tpui-perf.html), [raw JSON](tpui-perf.json), [full table](performance.md#tpui-scaling-and-frame-budgets)):

![TPUI log-log algorithmic scaling curves](perf-tpui-scaling.svg)

- **Top shifts @ 10K (bounded at 100K):** `update.agent` 125.1x (`179.12 M -> 1.43 M` ins, O(N)->O(log N)), `update.workspace` 99.1x (`131.27 M -> 1.33 M`), `palette.idle` 25.8x (`46.69 M -> 1.81 M`, O(1)), `frame.board` 7.3x, `history.load` 6.4x (O(N^2)->O(N)), `frame.sidebar` 5.2x (O(1)), `palette.type` 4.0x, `stream.code` 3.7x @ 100 KB (O(doc)->O(delta)), and `find.type` 34.8x total (`226.1 M -> 10.6 M -> 6.50 M`, O(rows*matches)->O(rows+matches)).

### Import Page

A release of `0e0081b` lays out only visible rows and re-sorts only on search/filter changes:

| Workload | 10 sessions | 1,000 | 10,000 |
| --- | ---: | ---: | ---: |
| `frame.import` (pointer over rows) | 1.37 M ins, 0.16 ms CPU | 1.42 M, 0.16 ms | 1.48 M, 0.22 ms |
| `import.type` (one search letter) | 1.80 M, 0.27 ms | 2.05 M, 0.36 ms | 3.96 M, 0.87 ms |

Whole frames with 600 sessions (2419x1623, 320 agents, one 6-8 s run beside a conversation in the same build) missed 1 ms at host load 67-118 (calm host unmeasured). Pages repaint every frame (unlike `pane.rs`), so an idle import page takes 2.4x the instructions of an idle conversation:

| Interaction | Import page p50 / p95 | Conversation p50 / p95 | Instructions at p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.46 / 2.61 ms | 0.93 / 1.71 ms | 3.35 M, 1.41 M |
| Pointer over rows | 1.99 / 2.97 ms | 1.55 / 2.67 ms | 3.43 M, 1.79 M |
| Scrolling | 1.78 / 2.62 ms | 1.76 / 2.59 ms | 3.60 M, 2.70 M |

### Pickers, Streaming, and Skills Scanning

![Measured speedups across TPUI, pickers, Find, streaming, and skills](perf-tpui-speedups.svg)

- **Pickers ([picker-performance.md](picker-performance.md), [interactive report](tpui-pickers.html)):** At 10K agents, empty split dropped 1,160.25 M -> 3.05 M ins (381x, 118.54 -> 0.64 ms CPU) via a 20-item bounded borrowed scan; `@` and `@task` dropped 7.8x and 5.5x via a fixed 3-item sorted prefix (`partition_point`), cutting allocs from 41K-81K to <1K/frame.
- **Web turn timing:** `deriveStreamTurnTiming` separates carried IDs from active head IDs until turn close (O(T + H) -> O(H)): 26.89 -> 1.97 us CPU at 10K carried rows (13.7x), peak RSS 189.3 -> 99.7 MB at 100K rows.
- **Skills (`native/tpui/src/skills.rs`):** Event-scoped Linux `inotify`, reused `PathBuf` + carried `FileStamp`, lockstep duplicate checks, lazy Hygiene consolidations, and precomputed UI haystacks cut warm rescans 63.15 -> 0.0293 ms (2,155x, -99.95%) with 100% parity (158 skills, 38 duplicate groups).

## 3. Differential CPU Flamegraphs

Sampled `perf_event` `instructions:u` on identical inputs and op counts; width = baseline share, blue = eliminated, red = hotter.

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
bun scripts/perf-charts.ts                                  # regenerate static SVGs
TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>
TPUI_PANES=0 TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>
python3 scripts/tpui-scale-report.py --run Before=<old-bin> After=<new-bin>
scripts/tpui-profile.sh <bench-build> update.workspace=10000 after.data
```
