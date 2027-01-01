# TPUI performance and caching guidelines

Review rules for frame budgets, hot paths, caches, retained panes, input responsiveness, and benchmarking in `native/tpui`. Step-by-step workflow: [profiling-tpui-frames.md](../cookbook/profiling-tpui-frames.md).

## Frame budget and hot paths

- **Budget:** <=1 ms p50/p95 UI-thread whole-frame time (layout, tessellation, upload, submit). Frame counter shows layout only; popup shows whole frame.
- **Measure first:** name loop, frequency, input size, and measured cost before editing; rank by cost.
- **Cut order** (remove stages before tuning): (1) stale/wrong output, (2) off-screen work, (3) per-frame values computed per item, (4) per-frame allocs/copies, (5) recomputed same-input results, (6) cheaper evaluation.
- **Lists:** cost follows visible rows, never length.

## Caches and retained panes

- **Cache keys:** cross-frame caches MUST key every read input (theme, scale, font size, width, clip, atlas, revision). Use revisions/dirty flags only if every writer sets them; addresses only while immutable and alive.
- **Bounds & tests:** bound cache size; prove hits by counter/test; test changing each key input alone matches fresh output.
- **Retained panes:** panels/rows stay retained in [pane.rs](../../native/tpui/src/pane.rs) ([retained-panes.md](../subsystems/retained-panes.md)). Report non-automatic changes (`state.changes`, `pane::changes_in`, `pane::moving`, `pane::zone`) and keep retained sizes/offsets whole-pixel.

## Input isolation

- Between input event and resulting frame: no file/socket/process I/O, full-doc parsing, or waiting on worker locks held for such work.
- Never drop, reorder, or delay input to save a frame; late replies MUST NOT overwrite newer input.

## Motion and repaint discipline

- Drive motion from elapsed time clamped after stalls (never per-frame constants); smooth with `1 - exp(-rate * dt)`.
- Keep clocks `f64`; subtract start before casting to `f32`.
- Repaint only on change (`request_repaint_after` next deadline; `request_repaint` only while moving). Nothing animates while hidden. Workers block on events, never poll.

## Verification and reporting

- **Exactness:** exact cuts MUST keep `--bench-digest` identical across both paths; check draw order, batching, atlas placement, paint callbacks, and shaders via `shot` in `TPUI_SCRIPT` + `TPUI_SHOTS`. Pixel changes need user approval.
- **Tests:** guard speedups with work-count tests (never time limits); prove once each new digest/pixel/cache test fails on a planted fault.
- **Benchmarks:** report whole-frame instructions, cycles, and p50/p95/p99 from alternating `--release` runs (never `bench-fast`, avg FPS, layout alone, or fewer ins with more cycles), with CPU prep and GPU time separate. Report worker threads when offloading and peak RAM when retaining more data; within-build spread is not a result.
- **Log:** record results and rejected variants with numbers in [performance.md](../performance/performance.md); never weaken tests, digests, or budgets.
