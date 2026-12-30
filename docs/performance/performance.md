# Performance

[Benchmark reports](#performance-document-set) hold comparisons and raw data; [measurement log](#measurement-log) indexes changes, conditions, and rejections.

[Docs](../README.md) · [Desktop](performance-tpui.md) · [Daemon](performance-runtime.md) · [Benchmarks](benchmarks/)

## Performance Document Set

HTML files are interactive local reports; JSON files hold raw data.

- [TPUI frame budgets, scaling, flamegraphs](performance-tpui.md): retained GPU panels, `N=1..100K`, Find, Markdown, skills ([report](benchmarks/tpui-perf.html), [JSON](benchmarks/tpui-perf.json), [render frames JSON](benchmarks/tpui-render-frames.json), [flamegraphs](performance-tpui.md#interactive-flamegraph-and-regression-index))
- [Native Porffor runtime & subsystems](performance-runtime.md): vs Node, patches 24-26, PTY, `node:sqlite`, `native/xterm` ([flamegraph](benchmarks/porffor-flamegraph.html), [primitive sweep](benchmarks/porffor-primitive-sweep.html), [PTY JSON](benchmarks/porffor-pty-bench.json))
- [Desktop pickers & web turn timing](../research/picker-performance.md) ([report](benchmarks/tpui-pickers.html), [desktop check](benchmarks/tpui-desktop-check.html), [profiles](benchmarks/picker-profiles/))
- [SQLite 3.55.0 vs libSQL vs Turso 0.8.4](../research/turso-vs-sqlite.md) ([report](benchmarks/turso-vs-sqlite.html), [JSON](benchmarks/turso-vs-sqlite.json))
- [Transcription benchmark](../research/transcription-benchmark.md) ([script](../../scripts/stt-benchmark-lab.ts))

`bun scripts/perf-charts.ts` redraws SVGs from JSON: [frame time](../images/charts/perf-tpui-frametime.svg), [scaling](../images/charts/perf-tpui-scaling.svg), [speedups](../images/charts/perf-tpui-speedups.svg), [runtime](../images/charts/perf-runtime-comparison.svg), [TPUI flamegraphs](../images/charts/perf-flamegraph-tpui.svg), [Porffor flamegraph](../images/charts/perf-flamegraph-porffor.svg), [speech & storage](../images/charts/perf-speech-and-storage.svg); README charts ([light](../images/charts/perf-readme-light.svg), [dark](../images/charts/perf-readme-dark.svg)) use [performance-tpui.md](performance-tpui.md) medians.

## Measurement log

Use the links in each row to compare changes to the same part of the system.

| Area | Measurements |
| --- | --- |
| Desktop scaling | [History, tables, workspace switches and socket reads](#long-conversations-and-workspace-switches) · [Agent trees, Find, tool output, boards, terminal cells and diffs](#desktop-scaling-on-large-inputs) |
| Frame costs | [Full frames](#full-frames-by-screen) · [Sampling](#frame-statistics-sampling) · [VSync](#drawing-without-vsync) · [Partial redraws](#drawing-only-what-changed) · [120 Hz motion](#motion-and-interactions-at-120-hz) · [Render thread](#tpui-frame-time-with-a-thread-that-draws) · [Retained panels](#tpui-frame-time-after-64fff24) |
| Navigation | [Spydr](#spydr-run-counts-and-activity) · [Sidebar](#sidebar-with-one-row-projects-and-bundles) · [Tab switching](#tpui-tab-switches-on-a-loaded-host) · [Closing browser tabs](#closing-a-browser-tab) · [Find and streaming](#tpui-find-and-streamed-markdown) · [Plugin list](#settings-plugin-list) |
| Diagnostics | [Process sampler](#process-sampler) · [Disk tab](#disk-tab-of-the-explorer) · [Statistics](#favorites-in-the-statistics) · [Crash logs](#crash-logs-and-bug-reports) |
| Ambient views | [Graph labels](#agent-graph-label-placement) · [Graph drawing](#agent-graph-drawing) · [Vibe sky](#sky-of-vibe-mode) · [Spoken words](#spoken-words-in-vibe-mode) |
| Terminal | [Painting](#painting-a-full-terminal) · [Readiness](#native-terminal-readiness) · [Wire codec](#porffor-patches-2426-and-the-terminal-codec) |
| Runtime and builds | [Large heaps](#daemon-latency-with-a-large-heap) · [Static Linux binaries](#static-linux-programs) · [Profile-guided build](#profile-guided-build) · [TP3 and PGO](#turbopaseo-binary-wire-v3-tp3--2-stage-pgo-tpui--tp3_nativenode) · [Repository-wide changes](#full-repository-optimization-pass-8dd4e99--b4a6358) |
| Earlier comparisons | [v0.22.4-8](#paseo-v0224-8) · [Alpha 28](#paseo-v0224-on-porffor-alpha-28) · [v0.20.0](#paseo-v0200) · [Paseo Bun](#paseo-bun-performance-port) |

Default host (2026-12-28..30): shared Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`), Radeon RX 7900; "load" = host load avg; `M` = million instructions.

## Long conversations and workspace switches

The baseline here includes the [first desktop scaling pass](#desktop-scaling-on-large-inputs). The host and comparison method are the same. The 100,000-row sweep precedes the final streamed-table height change. It contains no tables.

### History storage and long chats

On Linux x86-64 a timeline row occupies 312 bytes, down from 864. Only calls with details allocate a separate 568-byte payload. Updates reuse that allocation. At exact capacity a history made entirely of detailed calls needs 880 bytes per row plus allocator overhead. Reloads index the previous rows by position and reuse Markdown and timing data.

The [turn rail](../../native/tpui/src/ui/turn_rail.rs) stores the prompt index, fractional position and status in 16 bytes per turn instead of 72. It reads preview metadata only for the hovered turn. The timeline still visits offscreen rows to preserve scroll offsets. At 100,000 rows the original hover profile spent 64% of sampled instructions in the layout loop and 16% in grouping.

| 100,000-row scale case | Thread CPU µs | Instructions (M) | Cycles (M) | Allocated bytes |
| --- | ---: | ---: | ---: | ---: |
| `frame.hover` | 9,337 → 7,962 | 50.95 → 35.41 | 50.31 → 43.20 | 5,965,882 → 2,180,647 |
| `frame.long_turn` | 8,006 → 8,105 | 47.50 → 31.60 | 43.51 → 43.73 | 895,756 → 890,620 |

The single long turn showed no speedup. During `history.load=100000`, peak extra heap fell from 149,665,954 to 110,639,147 bytes. Allocation calls rose from 7.6 to 8.2 per row. Peak RSS across the three cases was 255,864 → 234,824 KiB.

At 10,000 rows, `find.type` took 17.95 → 16.73 ms per frame in the scale sweep. Its peak extra heap fell from 74.62 to 65.62 MB. Running only that case gave peak RSS of 150,720 → 138,248 KiB. The original mixed sweep below used 186,784 → 144,228 KiB on the final comparison. This measurement varies with the process's previous allocations. An earlier pair of builds before table height reuse gave 187,196 → 200,052 KiB.

### Rendering and search

[Render cases](../../native/tpui/src/bench/render.rs) use 150 frames after 40 warmups. `LongChat` and `LongFind` use 10,000 rows. `LongFind` keeps the query `turn` open. `StreamTable` starts with 200 body rows and appends one per frame. CPU time includes submission. GPU time covers the render pass. Triples give p50/p95/p99.

| Scene | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: |
| StreamTable | 1,106/1,258/1,446 → 390/446/559 | 41/41/43 → 41/41/43 | 13.23/15.54/15.77 → 3.14/3.16/3.17 | 5.67/6.39/7.51 → 1.96/2.26/2.51 |
| LongChat | 642/850/1,693 → 641/793/1,017 | 41/42/43 → 41/42/43 | 7.38/7.76/7.88 → 5.98/6.26/6.37 | 3.24/3.90/8.18 → 3.14/3.82/4.88 |
| LongFind | 563/634/655 → 603/850/1,064 | 44/44/45 → 44/45/45 | 5.76/5.84/5.85 → 5.38/5.46/5.46 | 2.90/3.21/3.41 → 2.99/4.24/5.34 |
| DenseFind | 867/963/1,315 → 769/884/1,094 | 52/53/53 → 52/53/54 | 9.70/9.76/9.76 → 8.68/8.76/8.77 | 4.44/4.84/6.64 → 3.96/4.47/4.68 |
| Conversation | 177/232/300 → 173/215/249 | 41/42/43 → 41/42/43 | 0.95/1.18/1.27 → 0.94/1.17/1.26 | 0.84/1.08/1.27 → 0.81/1.00/1.17 |

Peak RSS for these five scenes was 193,688 → 184,108 KiB. LongFind slowed in the short runs. Three more alternating pairs at 480 frames gave CPU 554/654/708 → 532/587/743 µs with cycles 2.86/3.34/3.60M → 2.76/2.99/3.62M. Its p99 remained higher. StreamTable at 480 frames took 1,460/2,059/2,472 → 376/400/467 µs, with 6,979 → 1,276 allocations per median frame.

[Markdown](../../native/tpui/src/markdown.rs) shares layout jobs with their shaped text. For simple top-level pipe tables, appends parse the header, separator, unfinished line and new rows. A line-count check still scans the prefix. Interruptions, ambiguous input and carriage returns take the normal parser. Changed widths invalidate old heights. Selection, Find, accessibility and Win2k keep full layout on append.

The parser test counted 61 bytes instead of 5,181 for one append. Disabling height reuse laid out all 130 rows instead of fewer than 20. Appends matched fresh layouts after text, column width, window width, font size and theme changes. Incremental parsing also matched full parsing on 20,000 generated documents.

Back-to-back `--bench-digest` runs matched across all 1,345 frames. Three palette frames in an earlier baseline changed on rerunning that same binary. Xvfb/glow retained and fresh shots matched across builds at the same caret phase. A 3,500-agent chain with one child slot per parent used 974,782 bytes of peak extra heap and took 1.34 ms in a final spot check.

### Isolated operations

These Linux `rustc -O` models measure individual operations outside the frame loop. Workspace measurements exclude drawing and restoring the incoming workspace. Socket measurements exclude kernel I/O and decoding.

| Operation | Time µs | Allocated bytes |
| --- | ---: | ---: |
| Save outgoing Explorer data, 100,000 diff lines and 10,000 files | 6,912 → 0.28 | 12,028,261 → 1,112 |
| Same operation, 1,000 diff lines and 100 files | 26.02 → 0.16 | 119,977 → 1,112 |
| Plan history loads, 10,000 agents in one workspace and 48 tabs | 1,791 → 344 | 1,777,644 → 21,334 |
| Same agent count, 5,000 in the workspace and 500 tabs | 10,616 → 442 | 1,682,660 → 79,614 |

- [Explorer](../../native/tpui/src/state/explorer.rs) moves discarded trees and diffs into the LRU. Switching scopes still copies a snapshot because two scopes can resolve to the same live comparison. Five alternating pairs of 21 fixtures used the extracted save methods. Large-case instructions dropped from 53.78M to 1,605 and cycles from 18.32M to 1,868.
- [History planning](../../native/tpui/src/state/history.rs) keeps the best 128 ranked candidates and all open tabs. The daemon takes up to 48 additional agents. The local cache prefers the active workspace. Five alternating pairs used precomputed status, constant fetch limits and no I/O. The 48-tab case used 25 calls per run and the 500-tab case used two.
- [Socket buffering](../../native/tpui/src/daemon_socket.rs) advances a cursor and compacts partial frames on refill. A burst of 128 × 64-byte frames moves zero unread bytes, down from 520,192. In three alternating pairs of 1,000 groups of 20 ready 8 KiB reads, p50/p95/p99 µs fell from 4.05/4.21/4.35 to 0.50/0.54/0.70. One 8 KiB frame was flat at 0.224 → 0.223 µs p50. Delaying the buffer reset until refill was rejected after a 359 → 381 ns single-frame pilot.

## Desktop scaling on large inputs

The largest change is in a stress case. Rebuilding a chain of 3,500 running agents takes 1.38 ms instead of 17.41 s. [Subagents](../../native/tpui/src/subagents.rs) assigns owners from the roots and propagates activity back once per edge. Walking every ancestor chain with a linear cycle check took cubic time. Child sorting is unchanged.

Linux 7.3.10, Ryzen 9 7950X, Radeon RX 7900 XTX, Mesa 26.3.2, Rust 1.100.1. Tables show medians of three alternating pairs of locked release builds with the `bench` feature, starting from `163db30f` with the same benchmark cases. The first two rows precede the final multi-character Find change. A repeat on the final build took 1,380 and 2,889 µs respectively.

### Work per operation

[Scale cases](../../native/tpui/src/bench.rs) measure the calling thread before GPU submission. Allocated bytes include reallocations across the process during the operation. Peak heap and resident memory are separate measurements. Use the case and size in the first column with `--bench-scale`.

| Case | Thread CPU µs | Instructions | Cycles | Allocated bytes |
| --- | ---: | ---: | ---: | ---: |
| `subagents.chain=3500` | 17,412,597 → 1,380 | 213.54B → 19.52M | 92.82B → 7.39M | 366,770,696 → 1,784,998 |
| `sort.empty=3000` | 41,705 → 2,976 | 628.30M → 40.94M | 218.15M → 14.78M | 4,293,024 → 4,295,672 |
| `subagents.chain=1000` | 411,253 → 399 | 5.35B → 6.14M | 2.19B → 2.06M | 29,168,036 → 735,070 |
| `tool.status=4194304` | 67.36 → 0.408 | 200,465 → 2,738 | 359,601 → 846 | 4,194,361 → 29 |
| `frame.board=10000` | 472 → 222 | 5.93M → 2.98M | 2.50M → 1.17M | 1,470,481 → 1,430,409 |
| `palette.type=10000` | 5,927 → 5,304 | 38.13M → 28.72M | 32.01M → 28.85M | 2,795,899 → 2,153,305 |
| `find.type=10000` | 17,790 → 17,521 | 179.88M → 179.44M | 90.44M → 85.93M | 42,475,417 → 42,344,349 |
| `find.idle=10000` | 404 → 404 | 4.85M → 4.85M | 2.15M → 2.17M | 1,268,702 → 1,268,702 |
| `frame.hover=10000` | 536 → 540 | 7.59M → 7.55M | 2.86M → 2.86M | 1,401,782 → 1,401,782 |

The chain's peak extra heap rose from 1,182,704 to 1,226,710 bytes with the temporary edge list. Owners, orphans, child order and statuses matched the original traversal in 100,842 five-agent cases including cycles and missing parents. The sidebar now indexes project IDs and normalized roots once when checking empty projects. That case pairs 3,000 workspaces with 3,000 empty projects.

- Status updates borrow existing tool output during task extraction. The case measures 32 updates on one call with a 4 MiB result.
- Compact palette rows cut peak extra heap from 2,512,892 to 1,306,087 bytes. Boxing owned results raised allocations per key from 2,637 to 2,660. CPU ranges overlap (4.53–6.03 vs 3.81–6.09 ms).
- Initial Find still measures unvisited rows to preserve jump targets and scroll geometry. Typing `turn` averages four frames per sample, with no clear speedup. In isolation, counting misses in a million ASCII `k` characters took 261 → 38 µs for `t` and 384 → 17 µs for `tu` (`rustc -O`, three alternating pairs of 20 calls). The single-character optimization alone took 932 µs on the two-character miss. The final version uses `memchr2` to skip a long unmatched prefix.

Peak RSS rose from 178,940 to 187,152 KiB across the combined scale sweep (last seven rows plus `sort.empty=1000`). The process creates fresh threads for samples. Peak RSS across the four render scenes was 157,248 → 157,924 KiB.

### Whole frames

[Offscreen render cases](../../native/tpui/src/bench/render.rs) use 1,280×820 pixels and 40 warmup frames. CPU time includes layout, tessellation, upload and submit. GPU timestamps cover only the render pass. Each triple gives p50/p95/p99.

| Scene | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: |
| DenseFind | 8,686/9,023/9,888 → 807/855/952 | 52/54/54 → 52/52/53 | 257.53/257.55/257.58 → 9.70/9.74/9.75 | 46.11/47.54/51.94 → 4.25/4.40/4.72 |
| ToolOutput | 1,963/2,046/2,546 → 327/354/368 | 41/43/43 → 41/42/42 | 40.70/40.77/40.78 → 2.50/2.57/2.57 | 10.29/10.69/11.52 → 1.66/1.78/1.83 |
| LargeBoard | 590/695/877 → 328/368/443 | 39/40/41 → 39/40/41 | 6.14/6.15/6.16 → 3.19/3.20/3.21 | 3.05/3.55/4.35 → 1.67/1.83/2.23 |
| Conversation | 168/201/215 → 171/203/239 | 41/42/43 → 41/42/43 | 0.95/1.18/1.27 → 0.95/1.18/1.27 | 0.81/0.97/1.06 → 0.81/1.00/1.18 |

The ordinary conversation control showed no gain and a higher p99. All 1,345 `--bench-digest` frames matched (SHA-256 `82413e301a886295284de9daa039c542c09021bfcf67e71c5e5f740564bb3fa2`). Disconnected Xvfb/glow `TPUI_SCRIPT` shots matched between retained and fresh draws. A 20-pixel difference between builds in the palette was confined to the blinking caret. Repeat captures matched at the same caret phase.

From the repository root, build the instrumented binary and run the four scenes with Ghostty enabled.

```sh
make tpui-ghostty
TPUI_GHOSTTY_PREFIX="$PWD/builds/ghostty-vt" cargo build --manifest-path native/tpui/Cargo.toml --locked --release --features bench
TPUI_SCENES=Conversation,ToolOutput,DenseFind,LargeBoard TPUI_FRAMES=150 native/tpui/target/release/tpui --bench-render
```

- `ToolOutput` opens Find to force redraws of a collapsed task with 4 MiB of output. Menu actions borrow the payload. Without provider descriptors, only a direct child session can link to the call.
- `DenseFind` highlights 4,000 occurrences of **t** in one 10,000-character reply. The match index stores one cumulative count per matching message. Highlighting advances through characters, sections and wrapped rows in order. Counts matched the original on 40,000 generated ASCII and Unicode cases.
- `LargeBoard` has 10,000 live tasks. A lane rebuild or mutable access to the agent map invalidates the live cost subtotal. Archived costs still sum in display order on every frame. Ignoring the revision failed the cost test with 64 instead of 68. Keeping the extra height array reference failed the single-owner assertion.

### Terminal and diff measurements

These isolated Linux measurements use `rustc -O` and exclude UI painting and GPU work.

- [Ghostty grid read and drop](../../native/tpui/src/terminal.rs), 200×50 cells, 100 warmups and 1,000 reads per run, three alternating pairs. Sharing ASCII text and reserving the grid cut Rust allocations from 10,013 to 1 on a full ASCII screen (1,320,560 → 400,000 bytes). Median p50/p95/p99 µs went from 331/356/454 to 149/155/199. Mixed Unicode went from 324/396/531 to 241/321/484 and 8,013 → 4,001 allocations. Blank went from 171/238/313 to 144/190/250. Cell text, positions, colors and flags matched.
- [Line diff](../../native/tpui/src/line_diff.rs), five alternating pairs of 20 calls each. Skipping unreachable Myers overlaps cut a 10 → 10,000 line replacement with one shared line from 1,921 to 2.41 µs (54.04M → 40.6K instructions, 9.13M → 10.9K cycles). Replacing 1,000 lines with disjoint text went from 2,679 to 28.2 µs. Both take pre-split lines.
- Counting a single middle edit in 10,000 lines took 182 → 6.92 µs and allocated 1,048,652 → 208 bytes (100 calls per run). Counts use matching byte blocks up to line boundaries and the edit distance without reconstructing the edit script. Rejected double-ended line iteration at 197 µs. Omitting the short direct search took 577 µs for first and last edits, versus 519 µs originally and 299 µs with it. Operations, indices and counts matched on 580,072 input pairs including Unicode, mixed line endings and the 2,048-edit boundary.

## Spydr run counts and activity

Linux Sortie, two debug probes of `bc92987e` (isolated loops, not whole frames/speedups; both failed at texture cleanup post-timing): approval count (107 tasks) `3.8–7.9 µs/call`; progress chips (7 tasks) `32–33 µs/redraw`; Activity (103 events filtered + visible rows) `0.65–2.12 ms/redraw`. Fix: sidebar caches counts until root changes; Activity indexes last 400 events by run (rebuilt on log change); progress chips use fixed counters/targets.

## Full frames by screen

[Render benchmark](../../native/tpui/src/bench/render.rs) runs one offscreen redraw through queue submit (bypasses window damage tracking/VSync). CPU = layout, tessellation, texture/buffer updates, encoding, submit; separate Vulkan timestamps bracket the render pass only (exclude transfers, readback, polling, present; do not sum). All 10 tables / 244 rows (1,625 cells): [tpui-render-frames.json](benchmarks/tpui-render-frames.json).

### Inputs and counting

Linux Sortie, Rust 1.101.0, `cargo build --release --locked --features bench` (`native/tpui`). A = `28f86da3` + bench from `1d08e31`; B = `e8f41e9`. Run `target/release/tpui --bench-render` (Vulkan timestamp queries); `TPUI_SCENES=Home,Settings` filters scenes; `TPUI_BENCH_SHAPES=1` leaves CPU shapes to egui and disables pane GPU/custom shader setup (both submit via wgpu).

1,280×820 per-scene thread, 40 warmup + `TPUI_FRAMES=120` pointer moves (16 ms simulated). Fixture: 40 workspaces, 203 history entries/chat (2 in Split), 200 Files entries, 200 added Diff lines, Sidebar moves left panel, Home unselected, Explorer.Disk/Cua cover storage/CUA; other pages lack live daemon data; Cleanup disabled (avoids home scan). Uncovered: live terminal output, browser video, remote desktop, not every settings section, plugin pages, loaded data at arbitrary scale; worker/shader/clock timing can vary.

Times: p50/p95/p99 µs (nearest rank), A → B = median across alternating runs per percentile; other cols p50. Mesh B = ordinary egui vertex+index bytes/f (excl. textures/persistent buffers/callbacks). Allocs = process-wide CPU-prep calls. HW counters = user-space submitting thread (unavailable on Sortie VMs). Peak RSS = full process incl. driver host memory.

### Where the work went

First diagnostic (24 frames post-warmup, `48e6faa`, nested debug clocks = ranking only, llvmpipe software Vulkan): largest CPU p50s LiquidGlass `18,104`, Diff `14,097`, Explorer.Files `12,080`, Conversation `12,056`, Settings `12,001`, Split `11,964 µs`; longest pass Vibe `50,056 µs` (all 37 scenes in `initial_software_vulkan` of [tpui-render-frames.json](benchmarks/tpui-render-frames.json)).

- Settings rendered 16 theme + 8 terminal cards/f even offscreen (`530 µs`/17 preview calls, `78 µs`/8). Now skips fully hidden miniatures; shared Settings/setup grids retain built-in previews with live selection, hover, focus, a11y.
- Home replayed 4 parts (`156 µs`), then tessellated `534 µs` (43 jobs, 120,584 ordinary mesh B; meshes built before texture upload stayed ordinary). After 4 stable replays, panels upload once; adjacent static CPU shapes share a graphics lock and >=16-shape runs replay as meshes (moving parts keep order; single group at original clip/offset avoids 2nd upload).
- Glass edge callback drew 1 full-card triangle discarding interior (LiquidGlass pass `29,019 µs` llvmpipe). Four disjoint scissors skip interior while keeping viewport/shader/UVs (backdrop still covers window).
- Vibe sky/corona/graph have independent animated inputs; Arena/terminal/browser use egui geometry/textures. Existing renderer already reuses dynamic buffers, atlas bindings, pipelines; dynamic uploads, full clear, startup probe, and those shaders stay unchanged (whole-view caching would also need worker results, deadlines, and input handling per view).

### Release comparison

No scene reached 90% cut in both intervals. CPU p50 win requires slowest B < fastest A in time, instructions, and cycles, with median cut > larger within-build range (pass time checked independently; unrounded samples). Statistics excluded from speedup counts (background variance).

Host: Ryzen 9 9950X, Radeon RX 7900 XTX, Mesa 26.3.3. Two 4-vCPU Sortie VMs: llvmpipe, LLVM 20.1.2, Mesa 25.2.8 (compare same host+mode only). Peak RSS per mode (KiB, A → B) lives in `peak_rss` of [tpui-render-frames.json](benchmarks/tpui-render-frames.json).

- **Radeon, GPU panes (37 scenes in `radeon_gpu_panes`):** 9/37 passed CPU check, 15 lower pass. Top CPU cut ~36% Explorer.Sortie (`294→189 µs`); top pass cut ~11% LiquidGlass (`50→45 µs`, VistaAero `52→47`); Vibe flat (`123 µs` pass). Home: 43→13 jobs, `120,584→22,320` mesh B, CPU medians `168, 159, 165 → 128, 117, 109 µs`. Budget misses: Settings p50 `584→409` but p95 `862→1,056 µs` (p99 `1,592→1,604`), Split p99 `598→1,152 µs`. First run had higher Arena (`250→285`) / Spydr (`287→312`), overlapping on 360f repeat.
- **Radeon, CPU shapes (`radeon_cpu_shapes`):** 7/37 passed CPU check; Browser `266→158 µs`; allocs fell in 35/37 scenes (incl. Statistics); pass slightly higher in 17 scenes (<1 µs typically; CPU folding still uploads meshes). Settings `713/2120/3495→516/896/1405 µs`, Diff `608/1530/2441→562/1387/2132 µs`.
- **SW Vulkan (`sw_vulkan_cpu_shapes`, `sw_vulkan_gpu_panes`):** 37-scene ABAB runs took `161, 290, 393, 403 s` (CPU shapes) and `167, 272, 326, 341 s` (GPU panes). No repeatable pass speedup; all missed 1 ms p95; diagnostic/work-count only (host drift, no HW counters).

### Repeat measurements on the Radeon

360f ABABAB w/ GPU panes (`radeon_repeat_360f`): Arena CPU medians `299, 228, 280 → 285, 310, 277 µs`, Spydr `357, 257, 295 → 321, 306, 312 µs`; RSS `214,252, 220,876, 219,096 → 217,768, 214,176, 201,296 KiB`.

Statistics varied as worker finished (120f: 31 vs 565 shapes). 2,400f ABABAB (`radeon_statistics_repeat_2400f` in [tpui-render-frames.json](benchmarks/tpui-render-frames.json); GPU panes agreed on mesh B across all 6 runs; 1 CPU-shapes baseline had `150,192` vs `275,136 B`; neither proves speedup; RSS KiB GPU `128,444, 125,584, 124,500 → 121,940, 124,424, 126,880`, CPU `113,620, 123,972, 125,240 → 126,980, 124,008, 112,468`): GPU panes CPU `463/1361/2281 → 426/1367/2210 µs`, CPU shapes `462/998/1865 → 446/1010/1680 µs`.

### Window and list checks

Disconnected 1,280×820 dark Xvfb window, motion/VSync off; hover 3 s (Home/Settings/AgentGraph/Statistics) or 2 s (others) post-warmup/switch; ABAB median p50/p95/p99 µs (8–93f glow, 22–301f wgpu; short runs can report the maximum as p95/p99; diagnostic only). wgpu draw thread includes driver waits; GL draws on UI thread; separate from pass timestamps. All 42 rows in `window_xvfb` of [tpui-render-frames.json](benchmarks/tpui-render-frames.json) (glow p50 range `3,451–15,807 → 3,306–13,197 µs`; wgpu UI `6,456–14,902 → 6,177–17,366 µs`, draw thread `581–78,828 → 538–81,734 µs`).

`--bench-scale` (100/1K/10K, Sortie SW Vulkan VM, ABAB, calling thread pre-submit) lives in `bench_scale` of [tpui-render-frames.json](benchmarks/tpui-render-frames.json). At 10K: hover `2,541, 2,544 → 3,968, 2,379 µs`; scroll `3,408, 2,844 → 4,189, 2,689 µs` (slower in 1 pair, faster in 1). Input-size costs remain; visible-row complexity unproven UI-wide.

### Parity and rejected variants

`--bench-digest` (pane retention on, 1,345f): SHA-256 `d97eddf1fc58d4e1c158b54a5f2793a65a257559bdb598bc3da757820b00fe4c` on both builds. All 14 kept/fresh PNG pairs matched byte-for-byte across the two builds with identical configuration paths (Home/Settings × wgpu dark/glow dark/Vista/Liquid Glass, plus Terminal/Schedules/Statistics/AgentGraph/Spydr/scrolled Settings on wgpu dark). `TPUI_SHOTS` outputs with `TPUI_SCRIPT` values: `warm=0.7,point.0.5.0.5=0.6,shot=8,view.Settings=0.8,point.0.5.0.5=0.6,shot=8` and `warm=0.8,point.0.92.0.15=0.7,view.Terminal=0.8,shot=7,view.Schedules=0.8,shot=7,view.Statistics=0.8,shot=7,view.AgentGraph=0.8,shot=7,view.Spydr=0.8,shot=7,view.Settings=0.8,notch.0.65.0.66=1.3,shot=7`.

Pane store sweeps every 64 passes; <=1 folded sequence/picture replayed only at original clip/position; key covers scale, atlas, tessellation options, shapes, child parts, geometry. Preview ID covers UI scope + theme; key adds both coords (partly visible or fractional physical sizes paint directly). Hidden panels check last invalidation pass; parent replay can skip child counter bumps. In disposable builds, removing options/part key check, hiding a replaced texture, uploading a single group twice, shrinking rim inset, preventing preview reuse, zeroing coord key, and missing hidden invalidation each failed its test; rim test checks full vs 4 scissors at 1×/1.25×/1.75× (both materials, 2 clips, <1/3 area).

**Rejected:**
- Folding CPU shapes globally broke 9 shape-reading tests (renderers opt into mesh replay only). Early 12-scene Radeon pilot (no hidden-panel fix): Settings `430/657/737 → 257/326/367 µs`, pass `48/48/49 → 49/50/50 µs`.
- On `28f86da3`, treating nested rows as hidden altered scrollbar in `chat.Full.Detailed 2`; retaining clipped Settings preview added 236 triangles in `view.Settings 4` and scrolled window differed. Radeon Settings `422/584/637 → 314/426/732 µs`, mesh B `410,648 → 209,128` (not counted).

## Workspace picker

[Picker](../../native/tpui/src/ui/workspace_picker.rs) groups on open or query/project/workspace/nesting change; scroll visits visible + 1 row. Schedule trigger caches workspace until folder/rev changes. 4-core Sortie VM warm debug: old Spydr menu laid out 128 choices in `~1.05 ms/pass`; work-count test bounds 154 workspaces in 640×520 to 11 rows. Icon lookup (128 roots, 63 icons, 10 misses, `-O` Rust 1.101.0, 3×10,000 batches): `43–48 µs` scanning roots vs `1.79–1.86 µs` closest-ancestor-first. Neither measures release frame time.

## Settings plugin list

Expanded card splits 2 fixed-height runs; only viewport-intersecting + expanded cards register controls; index rebuilds on query/filter/plugin change. 4-core Sortie VM debug AccessKit (700×1,600, 10 passes): old list built 63 controls/16 plugins (`2.52 ms` avg) and 1,055/512 (`32.97 ms`). [Test](../../native/tpui/src/ui/plugin_settings.rs) bounds 512 plugins. Screenshot cache: 6 textures, <=1,600×1,000, <=2 decodes in flight.

## Daemon latency with a large heap

Linux patch `35` forks a child to mark heaps >32 MB and sweeps in ~0.5 ms slices (no full stop-the-world marks).

2026-12-29, 4-core `sortie` VM, `scripts/porffor-latency.mjs`: 2K agents, 12 turns, 12 clients, 800 MB live + 20 MB/s allocs; 3 alternating 60 s runs, ping RTT (before → after): longest `733, 730, 845 → 35, 42, 43 ms`; >50 ms `2, 6, 2 → 0, 0, 0`; p99 `10.4, 13.7, 10.1 → 12.4, 12.8, 11.0 ms`; p95 `3.7, 4.3, 3.7 → 4.8, 4.3, 4.5 ms`; >2 ms `9.8, 9.3, 9.1% → 11.6, 11.3, 11.6%`; worker CPU `27, 24, 28% → 30, 30, 30%` core.

Client-loop pings include harness delay; dedicated probe thread on a VM losing 1/3 CPU: longest `1,266-1,473 → 168, 201, 1,027 ms`. Busy btrfs desktop: `170-1,638 → 691-1,334 ms` (main-thread `paseo.db` syncs caused every >60 ms pause in 60 s trace, 0 GC). >2 ms pings reflect 8 MB nursery (vs <=32 MB); snapshot page-table copy pauses ~25 ms/GB on 9950X. Daily daemon (0.9-1.2 GB) had pre-patch loop p99 178-246 ms; @ 0.8 GB (2×40 s): p95 0.3/0.5 ms, >2 ms 1.0%/1.6%, max 165 ms (post-patch unmeasured). `make porffor-gc-pause-check`: 0 lost live objects; max timer delay `57→15` and `85→16 ms`, p99 `0.8→4.3` and `2.1→6.5 ms`.

### Database syncs

[sqlite-checkpoint.c](../../native/static/sqlite-checkpoint.c) checkpoints+syncs WAL on a native Linux thread >64 MB (main thread >256 MB). 9 paired 10-12 s runs (40 KB/2 ms, busy btrfs): max commit median `256 (23-3,244) → 65 (31-657) ms`; >2 ms commit sum `19.8 → 8.3 s` (3/9 pairs higher threaded). Under daemon load above (4 runs): max ping `92, 174, 231, 1,067 ms` (main thread still writes contended WAL pages and syncs on wrap).

### Child processes

[libuv-spawn-chdir.patch](../../native/static/libuv-spawn-chdir.patch) links libuv's chdir-spawn helper statically (avoids `dlsym` failure → `fork`): `sh` spawn in another dir from 1,000 MB process dropped `38.4→1.5 ms` avg (50 runs); libuv process/signal/pipe tests unchanged.

### Rejected

- **2 / 4 MB nursery (@ 1 GB):** `257-263` / `134-137` of ~2K rounds >2 ms vs `73-74` @ 8 MB.
- **`FS_NOCOW_FL` WAL on btrfs:** max commit `72-874` vs `31-657 ms`.
- **Skip clean cards 64 at a time:** `932` vs `955 ms` (noise).
- **Huge pages merged post-GC:** 512 MB fork `6.4→0.3 ms` (Linux 7.4), 1 merge `13 ms`; Linux 6.12 >=47% merges failed (max `44 ms`).

## Frame statistics sampling

2026-12-30: sampling process CPU time and wire counters 1×/s cut clock reads `240→2` in a 2 s test @ 120 fps (reading before the check gave 240 and failed). Clock call alone: `0.32/0.39/0.45 µs` incl. overhead (100K calls); window runs show no consistent speedup.

Sortie, Rust 1.101.0, `cargo build --locked --profile bench-fast --features bench`, A (`ee9ba9a`) vs B (`9bff97b`); 1,345/1,345 `--bench-digest` matched (earlier cross-revision run differed on 10f, discarded).

Linux X11, Mesa 26.3.3, RX 7900 XTX or software, VSync off, disconnected window, `TPUI_SCRIPT=warm=1,hover=4`, `--size 1280x820`. FPS counts redraws during hover. UI excludes display waits; Vulkan draw includes render-thread waits; gaps = input-hook deltas <100 ms (no direct GPU timing). Times p50/p95/p99 µs; ins/cyc = UI medians.

| Renderer | Build | Frames | FPS | Ins | Cycles | UI | Draw | Gaps |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Vulkan GPU | A | 21637 | 5409 | 402936 | 271840 | 127/253/466 | 50/103/144 | 156/318/703 |
| Vulkan GPU | B | 23373 | 5843 | 400991 | 233004 | 112/234/535 | 48/100/148 | 136/313/732 |
| Vulkan GPU | A | 21968 | 5492 | 401364 | 255222 | 120/259/522 | 50/108/162 | 148/330/730 |
| Vulkan GPU | B | 21043 | 5261 | 401046 | 259349 | 122/301/601 | 51/117/198 | 150/387/747 |
| Vulkan CPU | A | 6783 | 1696 | 395477 | 422371 | 434/984/1386 | 60/330/542 | 505/1201/1739 |
| Vulkan CPU | B | 6461 | 1615 | 395896 | 469349 | 442/1090/1595 | 67/339/485 | 524/1280/1932 |
| Vulkan CPU | A | 4928 | 1232 | 395398 | 604961 | 569/1472/2202 | 77/401/715 | 677/1782/2751 |
| Vulkan CPU | B | 5912 | 1478 | 398350 | 533402 | 474/1199/1764 | 68/365/592 | 572/1428/2184 |
| GL GPU | A | 10719 | 2680 | 923370 | 612182 | 219/513/911 | n/a | 311/723/1200 |
| GL GPU | B | 11847 | 2962 | 920019 | 571148 | 209/386/830 | n/a | 297/546/1115 |
| GL GPU | A | 9613 | 2403 | 922981 | 698383 | 242/638/1172 | n/a | 344/871/1459 |
| GL GPU | B | 10784 | 2696 | 920686 | 591271 | 232/410/806 | n/a | 329/581/1102 |
| GL CPU | A | 1705 | 426 | 4367201 | 3884950 | 875/1557/2137 | n/a | 2190/3673/4488 |
| GL CPU | B | 1729 | 432 | 4373508 | 3809290 | 850/1607/2388 | n/a | 2112/3623/5132 |
| GL CPU | A | 1680 | 420 | 4370762 | 3869526 | 879/1668/2251 | n/a | 2172/3822/4985 |
| GL CPU | B | 2014 | 503 | 4371771 | 3177749 | 708/1228/1692 | n/a | 1848/2913/3713 |

## Drawing without VSync

2026-12-29, `release`, 2322×1528 @ 120 Hz headless KWin, 320 agents (24 working), ABBA (on/off/off/on), 6 s/part, load 3-23 (on → off): FPS spinners `120, 120 → 7,277, 5,241`, chat hover `120, 120 → 5,676, 3,858`, scroll `120, 120 → 3,373, 4,155`, sidebar `120, 120 → 2,522, 3,119`, typing `120, 120 → 2,629, 2,671`; CPU `7, 6% → 143, 147%` core; GPU `drm-engine-gfx` `2, 2% → 41, 40%`. Display stays 120 Hz; draw threads non-RT (avoids core starvation); unfocused Wayland keeps refresh pace; live toggle works both ways; power/input latency unmeasured.

## Drawing only what changed

2026-12-30, RX 7900 XTX (Mesa 26.3.3), `release`, 2419×1623 @ 60 fps headless KWin, `0bc0550` vs [`damage.rs`](../../native/tpui/vendor/egui-wgpu/src/damage.rs): swapchain images retain prior pixels and redraw changed rects only (>30% full redraw; Linux Mesa Vulkan only, tested Radeon only; `TPUI_DAMAGE=0` disables).

2 RGP traces/build (spinner+text frame, incl. compositor): L0 reqs `2.72M, 2.72M → 0.14M, 0.14M` (19× fewer), L1 misses `392k, 393k → 31k, 30k` (13× fewer), L2 misses `313k, 314k → 18.6k, 18.1k` (17× fewer), shader reads `5.5, 5.6 → 0.75, 0.72 MB` (7× less), writes `6.6, 6.6 → 0.30, 0.30 MB` (22× less).

3 alternating runs (median `[range]`, load 7-21; UI times are p50/p95/p99 ms; before → after; cycles and times vary more between runs than between builds, except idle GPU time):
- **Idle:** UI `0.33/0.61/0.97 → 0.34/0.75/1.00 ms`, UI ins `436→457k`, render ins `491→717k` (+46%), render cyc `1,482 [726-1,680] → 1,530 [819-1,902]k`, proc cache misses `66 [62-67] → 69 [55-70]k`, GPU `255 [213-271] → 172 [103-179] µs/f`.
- **Scroll:** UI `0.72/1.20/1.49 → 0.66/1.06/1.48 ms`, UI ins `1,123→1,142k`, render ins `568→634k`, render cyc `1,517 [1,022-1,718] → 955 [948-1,930]k`, cache misses `90 [86-91] → 87 [86-91]k`, GPU `235 [211-286] → 241 [203-280] µs/f` (~50% window redraws, no gain).

Minimal Vulkan/Wayland C presenter takes 13.8k misses/f (<=5× ceiling while animated).

- **Checks:** dual-render compare 0/55,300 diffs across all pages, light/Liquid Glass/Vista/Win2k, zen, 1.3× scale; `drawing_what_changed_gives_the_same_pixels_as_drawing_all` (software, 3 scales) + `damage.rs` catch 9 planted faults; 0/1,345 `--bench-digest` diffs (pre-damage).
- **Rejected:** unblended clear fill in same pass (82/3,200 frames had 2×2 or 4×2 holes; 0/3,200 with zero-constant blend; 8×8 alignment still 1/4,000); per-triangle diff (1.87M idle / 3.5M scroll render ins; coarse panel compare first); 16 looser rects (half L0/L2 `70k`/`10.5k` in 1 `bench-fast` trace, more render cmds).

## Motion and interactions at 120 Hz

2026-12-29, `release`, 3840×2160 @ 120 Hz headless KWin, 320 agents (24 working), 120-part `TPUI_SCRIPT`, `ecef241`, 3 alternating runs, load 30-100:
- Missed refreshes post-12 s `9,312/31,264 → 372/40,360` (old 60 Hz spinners caused most; remaining 372 incl. 131 in 22M-ins graph; calmer host pre-last-edit `6/40,578`); first 12 s `520-536 → 13-21`; max post-12 s frame `207M→47M`.
- Slowest action frame (ins): Vibe `207→42M`, close tab `94-95→39M`, board `90→38M`, next tab `90→36M`, workspace `80-89→25-29M`, 1st palette char `74-75→36-37M`, theme `51-55→23-27M`, graph `48-50→47M`. Calmer host wall `6.9-19.2 → 3.4-11.5 ms` (refresh 8.33 ms; Vibe/board/next-tab <=8.33 all 3 runs; palette char & graph missed 1 frame in 2 runs; close tab, 2 workspaces, theme missed 1 in 1 run).
- Spinners-only (2 runs): CPU `8.7/13.3% → 12.1/18.0%`, GPU `1.7/1.7% → 3.1/3.2%`. Peak RAM (10 balanced): `256-273 → 255-259 MiB`; highlight thread CPU unmeasured. Scroll stayed 3.1M ins: p50 `0.8-3.3 → 0.6-3.0 ms` (`1.3-2.6 → 2.4-2.8 ms` alternating, load >=21).

Changes: refresh-synced motion (30 Hz unfocused); background highlight (200 pre-show, 1,500 after; 2 MB text+grammar token cache); background graph sky (32 MB) + Vibe corona shader (1st frames lack corona); virtualized board (+2 cards/lane, avg scrollbar estimate); 1-frame deferred theme draw (typed preview 140 ms, arrows instant); zero-copy graph sort. Rejected: `request_repaint` over 1 ns delay (extra static frame stopped mesh settling). Checks: 1,332 tests + 10 planted faults; 14/1,345 `--bench-digest` diffs in `palette.All`/`Themes` (later preview, deterministic); kept-vs-fresh pixels match except spinners/clocks/FPS; filmed themes clean. Commands: `TPUI_SCRIPT="warm=12,key.ctrl+K=0.8,text.a=0.5,view.Settings=1,click.0.05.0.4=0.8,scroll=3"`, `TPUI_SLOW_FRAMES=3`, `TPUI_FILM=key.ctrl+K TPUI_SHOTS=<dir>`.

### Second pass (`b3b9a09`)

2026-12-29, same setup, alternating `release`, load 7-21 (render thread + shared spinners on `main`):
- **First opening (3-run median slowest):** graph `46.0M/9.4ms → 34.2M/4.9ms`, board `43.6M/5.4ms → 33.5M/5.4ms`, Settings `36.5M/6.6ms → 21.3M/4.1ms`, 1st palette char `35.0M/3.6ms → 19.4M/4.5ms`, Vibe `34.4M/3.4ms → 33.5M/4.3ms`, YOLO `22.8M/3.4ms → 17.2M/2.8ms`, other 14 `10.1-19.7M (2.0-3.7ms) → 5.4-13.0M (1.5-4.8ms)`.
- **Repeated (4×4-8 reps; ins, med/max ms):** graph `32.9→14.1M` (`4.8→2.5`/`9.6→10.4`), close tab `30.8→19.2M` (`3.7→2.7`/`6.7→4.7`), theme `24.1→13.9M` (`3.4→2.6`/`4.6→3.9`), next tab `23.1→16.1M` (`4.0→3.0`/`5.6→5.5`), board `20.7→14.2M` (`2.7→2.9`/`5.8→6.9`), palette char `18.5→16.4M` (`4.2→3.8`/`8.5→7.1`), Vibe `14.5→13.9M` (`2.2→1.9`/`5.6→5.7`), workspace `13.6→10.0M` (`2.1→2.1`/`5.9→5.0`), palette open `11.7→7.5M` (`2.5→2.4`/`3.5→7.4`), Settings `10.5→6.2M` (`2.1→1.5`/`8.3→2.9`). Post-12 s missed refreshes: `0/24,313 → 1/24,319` (graph); first 12 s: 1-2/run.
- **Continuous (8 pairs, load 3-9; UI p50/p95/p99 ms, p50 ins; typing unfocused, see [third pass](#third-pass-9f5876d)):** hover `0.19/0.60/0.84 (0.6M) → 0.13/0.27/0.44 (0.6M)`, sidebar scroll `0.26/0.55/0.73 (1.4M) → 0.21/0.37/0.45 (1.4M)`, chat scroll `0.30/1.00/1.21 (1.4M) → 0.29/0.69/1.01 (1.4M)`, board+spinners `0.51/1.46/1.95 (4.2M) → 0.44/0.84/1.25 (4.1M)`, rotating graph `2.15/3.56/5.10 (18.4M) → 0.68/1.56/2.15 (4.9M)` (p95 >1 ms). Post-warm missed `9/11,368 → 0/11,377`; run CPU `3.5→2.4 s`; peak RAM `274-282 → 260-273 MiB`.

Changes: [GPU graph shader](#on-the-gpu); GPU triangle reuse on unchanged panels after click/key; panel-scoped 2nd pass & invalidation (history/compact/terminal/graph); color-independent text layout; [`epaint`](../../native/tpui/vendor/README.md) `harfrust` shaping cache + 4× taller initial atlas; glibc vectorized `memcpy`/`roundf` (-1-2% ins). Rejected: glibc `sin`/`cos` (ULP diff, 4 digest frames); keeping sibling rows on 2nd pass (70 digest frames). Checks: 1,643 TPUI + 104 `epaint` tests, 14 planted faults; 0/1,345 `--bench-digest` diffs (old atlas; 4 clock sidebar frames vary hours apart on `main` too); GPU <=241/2.25M pixels >2% on moving parts.

### Third pass (`9f5876d`)

2026-12-30, same machine/window, alternating `release`, load 4-15, busy fixture (320 active + 433 archived, 48 projects, max 290 vs prior 320 uniform / 20 projects). 18 runs/build: post-warm missed `28/48,296 → 7/48,301`; >8.33 ms frames `21 (16 graph) → 1` (`11.1 ms` wall, `7.7 ms` CPU).
- **First opening (3-run med slowest):** graph `102.2M/11.3ms → 49.8M/5.9ms`, board `34.2M/4.0ms → 27.9M/3.8ms`, Vibe `33.1M/3.1ms → 25.2M/3.3ms`, Settings `26.1M/3.6ms → 18.7M/4.1ms`, YOLO `18.5M/3.5ms → 13.8M/3.0ms`, others `6.5-14.6M → 5.4-12.7M` (<=4.2 ms).
- **Palette typing (4×2; theme preview still 17M @ 140 ms):** 1st `17.2→7.7M` (`2.6→1.3`, max `3.7→1.8 ms`), 2nd `14.1→6.2M` (`2.6→1.3`/`3.9→2.0`), 3rd `12.1→4.1M` (`2.3→1.0`/`4.1→1.4`).
- **Continuous (12 pairs; UI p50/p95/p99 ms, p50 ins; p50 varies <=5× within 1 build):** hover `0.13/0.44/0.61 (0.8M) → 0.15/0.48/0.62 (0.5M)`, sidebar scroll `0.28/0.77/1.01 (0.9M) → 0.14/0.60/0.74 (0.6M)`, chat scroll `0.37/0.95/1.10 (1.5M) → 0.27/0.63/0.83 (1.2M)`, typing `0.31/0.73/1.31 (1.4M) → 0.23/0.65/1.17 (1.1M)`, board 1st 2 s `0.74/1.25/1.73 (4.3M) → 0.60/1.13/1.45 (4.1M)`, graph 1st 2 s `1.25/2.99/3.79 (12.7M) → 1.26/2.89/3.59 (9.2M)`. Typing/scroll meet 1 ms p95; board/graph 1st 2 s do not; RAM `262-282 → 261-283 MiB`.

Changes: palette-only paint on typing/non-theme arrows; `tracked.rs` dirty counters gate graph rescans; graph skips cramped labels (<100/400) + spatial disc grid; [`epaint`](../../native/tpui/vendor/README.md) shares auto-hinter font metrics across sizes and glyph hints across subpixels. Remaining 25% of 1st graph frame = 100 ms initial catch-up layout. Rejected: 8-neighbor layout scan (`1.8→1.2M`/step @ 320, <=0.1 ms, slower @ 20); multi-frame names (delayed); palette-only theme arrows (1-refresh preview delay). Checks: 1,811 TPUI + `epaint` font tests, planted faults caught; 0/1,345 `--bench-digest` diffs; hinted outlines exact on every 7th glyph across all fonts × 7 size/weight pairs.

## Painting a full terminal

2026-12-29, 4-core VM, `bench-fast`, med 349f, 200×50 cells, 13 px JetBrains Mono. Single text + single fill/line mesh (1 layout/distinct glyph/frame), paint/tessellate: dark-on-light `2.42/0.72 → 0.66/0.12 ms`; light-on-dark (double-painted partial opacity) `2.96/2.61 → 1.41/0.73 ms`. 4/1145×845 px differ by 1/256; cell read +0.47 ms; repaints on change, still >1 ms full.

## Process sampler

2026-12-29, daily use (1,750-2,030 procs), `release`, sequential 30-80 s `/proc` @ 2 s (CPU % of 1 core): `d45162f` (FDs+watches every sample; 76% perf FDs) **14.6%** → `cd20e2d` (idle FDs every 5th sample; 55% inotify `fdinfo`) **12.9%** → `4aee2cc` (idle watches every 15th) **6.2%**. Active FD openers read immediately; thread sleeps when unread (hidden window ~10% pre-`8f7cd84`).

## Static Linux programs

2026-12-29, Paseo 0.23.0, 4-core Ubuntu 24.04 VM: shared glibc (`clang 18.1.3`) vs static musl (`Zig 0.17.1` + own libs; build stacks, not libc). 3 alternating rounds `porffor-bench.py --runs 3 --requests 200 --idle-seconds 4`, med `(range)` (10 ms CPU steps): `--version` `6.6 (6.4-6.8) → 5.2 (5.2-5.5)`, running `status` `33.1 (31.1-39.8) → 30.1 (29.3-31.1)`, start wall `524 (423-525) → 423 (423-424)`, start CPU `600 (560-620) → 380 (370-380) ms`, RSS `201 (200-201) → 181 (181-181) MB`, 200× 2.7 MB Brotli CPU `90 (90-100) → 110 (110-110)` (only regression), 200× HTML CPU `50 (50-60) → 10 (10-20) ms`, 4 binaries `142 → 174 MB`.

## Crash logs and bug reports

2026-12-29, VM `bench-fast`, `main` vs `cf691e0`, 3 alternating `--bench-scale` (µs, noise): `message.agent` `5.6-6.6→5.6`, `switch.seen` `1,727-1,807→1,754-1,806`, `frame.hover` `1,038-1,060→1,027-1,049`, `frame.scroll` `1,168-1,192→1,161-1,190`, `frame.sidebar` `228-230→228-230`. Setup 0.18 ms; 1st frame `102.1→103.5 ms` (12 Xvfb runs); `--bench-digest` 15/1,345 diffs (`palette.All`/`Commands`, `view.Settings`, deterministic); `strip="debuginfo"` keeps ~14.5 MB symbols in 120.4 MB binary.

## Interface review

2026-12-30, 4-core Xeon VM (no counters, clock switches between two speeds), `bench-fast`, `main` vs `09d327b`, 10 alternating `--bench-scale` (median µs, noise ±1%): `frame.scroll=100` `592→592`, `frame.sidebar=100` `346→344`, `frame.hover=1000` `1,034→1,030`, `frame.board=100` `628→636`, `switch.new=100` `3,265→3,235`, `switch.seen=100` `1,530→1,546`, `compose.type=1000` `874→868`, `palette.type=1000` `2,227→2,295` (stricter title matching), `find.type=10` `954→984`.

## Favorites in the statistics

2026-12-29, load 44-92, 7.8 GB `paseo.db` (2.0M rows, ~14K messages), `release` (1 run each): full scan (warmed 2nd) `27.4 s` (8,815 prompts) vs `(scope, type)` index `3.3 s` (8,814; +1 arrived; later scans delta-only; ~90 dup-ID drops fixed via `(id, time)`). Fast hasher on 97,630 usage rows (4 alternating, load >100): ins `9.36→8.05G`, cyc `9.07→9.33G` (no time gain).

## Closing a browser tab

2026-12-29, load 140-240. Removes closed tab next frame and drops queued engine work: click X → tab gone (`release`, Xvfb, upper bound) hung server `39,325→169 ms`, idle blank `165→165 ms`; engine close w/ hung server + 200 moves (`a_page_that_never_answers_does_not_hold_up_closing_its_tab`, debug) `64.8 s → <1 s`.

## TPUI tab switches on a loaded host

2026-12-29, 123 GB RAM, load 135-210: 905 MB zram, 145 MB resident, 711K major faults (4.1-5.2 µs/page), 6.6 s CPU wait / 4,268 s (`SCHED_RR`). `--bench-scale switch` (2 `bench-fast`, ms; `never / MADV_PAGEOUT before / perf::keep_in_memory after / first shown`): 10 rows `0.65-0.66 / 5.33-5.95 / 0.65-0.74 / 4.08-4.30`; 100 `1.07-1.24 / 8.51-8.65 / 1.08-1.24 / 5.36-5.64`; 1K `2.31-2.51 / 15.99-17.56 / 2.17-2.32 / 5.55-5.57`; 10K `9.62-11.43 / 34.53-34.76 / 9.32-10.59 / 13.49-14.26`.

`perf::keep_in_memory` calls `mlockall` post-1st-frame (4 ms @ 64 MB; requires unlimited `ulimit -l`; unlocks >1/16 RAM until restart). Mouse-down opens tabs (touch/Ctrl+Click/sidebar stay on release; drag-out restores prior chat). Remaining: 2 passes over history (~500 ins/row); GPU switch unmeasured.

## Spoken words in Vibe Mode

2026-12-29, Xvfb 1440×900 software Vulkan, 6 mock agents, mock mic, `bench-fast`, 2 overlapping runs @ load ~65 (per-0.5 s p50 ins / layout): music `3.80-3.83M / 0.50-0.67 ms`, Space held `3.84-4.05M / 0.56-0.82`, fly+pulse `4.06-4.37M / 0.61-0.86`, >=2 s after `4.07-4.25M / 0.48-0.68` (rises with record notes). UI CPU 1.5-2.8 ms/f (>1 ms); baseline & GPU unmeasured.

## Agent graph label placement

2026-12-29, Xvfb 1440×900, 15 mock agents, opt-level 1 no-LTO release (3 s post-1 s warm; times are p50/p95/p99; pre-change debug placement `76/154/1,961 µs` / 306 renders; GPU unmeasured):
- Pair 1 (`before` 226f → `after` 182f): ins `5.91→5.99M`, cyc `8.30→10.54M`, frame `4.094/6.336/9.375 → 5.864/8.518/10.813`, layout `0.895/1.314/1.664 → 1.122/1.558/1.866`, labels `0.026/0.041/0.052 → 0.039/0.060/0.073 ms`.
- Pair 2 (`123f → 206f`): ins `5.96→6.03M`, cyc `11.23→9.15M`, frame `6.652/10.454/12.880 → 4.558/7.335/24.563`, layout `1.243/1.726/1.871 → 1.011/1.396/1.590`, labels `0.037/0.059/0.068 → 0.034/0.058/0.065 ms`.

Ins +1-2%, frame >1 ms & noisy. Rotation test: immediate hide 40 blinks → last-side+original fade 9; extra margin checked vs other discs only (own disc hid all).

## Disk tab of the explorer

2026-12-29, Xvfb 1440×900 software, mock daemon, `bench-fast`, Refresh 1/s × 14 s (5K scratch files; ins p50/p95, layout p50/p95/p99): UI-thread split `7.9/28.1M` (`0.52/5.88/55.36 ms`, load ~200) vs worker `7.9/10.7M` (`0.66/1.73/3.32 ms`, load 65-80; times incomparable). Idle 4-core VM (threaded): `0.95/1.40/1.61` with vs `0.77/1.38/1.45 ms` without the 5K files. Background reads: `/tmp` (32,430) 69 ms, `~/.cache` (419) 78 ms; worktrees read when visible; kept=fresh.

## Agent graph drawing

2026-12-29, load 100-180, `bench-fast`, identical 1,345 `--bench-digest` (420 graph, 120 agents). GPU 2419×1623 headless KWin, 100 agents, 6 s (before → after; frame p50/p95/p99 ms, layout p50/p95/p99 ms, p50 ins M, cyc M, allocs):
- Idle 1: `5.18/6.13/7.04 → 3.83/4.91/5.32`, `3.43/4.01/4.53 → 2.13/2.67/2.97`, `23.5→12.3`, `27.5→20.9`, `2,383→926`
- Hover 1: `4.95/5.89/6.77 → 3.69/4.58/5.54`, `3.27/3.84/4.16 → 1.99/2.50/3.03`, `23.6→12.2`, `26.0→20.0`, `2,384→915`
- Idle 2: `5.31/6.68/7.22 → 3.95/5.16/5.81`, `3.52/4.28/4.66 → 2.14/2.79/3.16`, `23.5→12.2`, `28.1→21.5`, `2,384→915`
- Hover 2: `5.35/6.77/7.37 → 4.00/5.48/6.08`, `3.56/4.34/4.55 → 2.18/2.93/3.21`, `23.5→12.2`, `28.4→21.8`, `2,384→916`

`--bench-scale frame.graph=N` (2 alternating): 100 `21.1→10.5M` ins, `16.1,16.4→5.6,6.9M` cyc, `2,060→371` (`9.1→6.3 MB`); 300 `31.1→15.7M`, `29.6,32.0→15.9,15.4M`, `3,723→378` (`13.4→9.7 MB`); 1K `63.4→30.9M`, `82.7,61.0→45.0,41.6M`, `7,218→429` (`30.7→18.1 MB`). Per-frame camera trig; precomputed 900 dust/circle/planet tables (cached by size step/tilt/surface/color); cached timeline bars; shared line list + reused mesh. Still ~4× 1 ms (120k misses; GPU unmeasured); [shader](#on-the-gpu) fixes. Rejected: inlining projection & unrotated sprite (+2-4% ins, cycles noise).

### On the GPU

2026-12-29 (`b3b9a09`): UI writes 64 B/primitive; [`graph.wgsl`](../../native/tpui/src/ui/agent_graph/graph.wgsl) emits triangles. Times in [second pass](#second-pass-b3b9a09) (320 agents, 3840×2160); draw thread p50 `0.74→0.30 ms` (GPU unmeasured); OpenGL/fading stay CPU. Software 6-view test: mean diff `0.0003-0.0012`/255, <=93/4.2M >3; fails on +7% link width or ±4% glow; notes missing Vulkan.

## Sky of Vibe Mode

2026-12-29 (`c03a6e3`), load 7-14, `release --features bench`, 3840×2160 @ 120 Hz headless KWin, 320 agents, 2×ABBA (4×9 s min-max, before → after): UI `0.35-0.42→0.11-0.16` p50, `0.45-0.70→0.16-0.42` p95, `0.59-1.13→0.18-0.53 ms` p99, ins `3.85/4.36/4.38 → 0.95/1.13/1.13M`, cyc p50 `1.65-2.29→0.49-0.83M`, p95 `2.46-3.85→0.76-2.28M`, allocs `394→404`; draw thread `0.15-0.31/0.22-0.48/0.46-0.82 → 0.09-0.15/0.13-0.33/0.16-0.45 ms`; process GPU `fdinfo` `0.70-0.76 → 0.62-0.65 ms`/refresh.

[`sky.wgsl`](../../native/tpui/src/ui/vibe/sky/sky.wgsl) replaces 22-31K CPU vertices with GPU lists, 816 B/f uniforms, and 5 instanced draws in 1 pipeline (flares/needle/lens <1K vertices); [`corona.wgsl`](../../native/tpui/src/ui/vibe/sky/corona.wgsl) skips zero-power waves & clamps at zero-light edge; OpenGL & pre-compile wgpu stay CPU. 4 runs across other views stayed <=1% p50 ins (scroll 1.37-1.42M both).

- **Left out:** SDF rect shader (max ~340k cyc / 0.06 ms Settings, 195k / 0.04 ms board; pipeline switches with text or altered rounded corners; tessellation ~12% UI); Arena/Spydr <=150 items (idle only).
- **Checks:** 0/1,345 `--bench-digest`; Mesa software 6-sky test max 1-2/255 on 5 views, @ 4,000 s mean 0.0075 & 370/4.1M >3 (catches star phase, lens, sheen, light ink, rocks, >=1K CPU verts); wgpu+OpenGL dark/light screenshots match (corona wgpu-only).

## Sidebar with one-row projects and bundles

2026-12-29, 4-core Xeon VM (no counters), `bench-fast`, `8ba5b39` alternating (2 runs, `--bench-scale sort.sidebar,frame.sidebar`): hover 100 ws `203-208→206-211`, 1K `245-262→239-252 µs` (noise); rebuild 100 `179-200→197-281 µs`, 1K `1.46-1.92→1.72-1.77 ms`. Name pass +32 B/ws on rebuild; Activity grouping rebuilds all per update; bench forms no bundles; upload/GPU unmeasured.

## TPUI frame time with a thread that draws

2026-12-29, headless KWin @ 60 Hz, 2419×1595, 1 ms UI budget; 320 agents (24 working), 300-row chat, 12 changed files. 3 parallel PGO `release` builds (8 s/part, 3 runs, load 9-13): *Before* (`cf691e0`, own profile), *Draw thread* (`31c1a82`), *Now* (+pointer changes, pre-`31c1a82` profile); last: 3 runs @ load 8-10 on `ea02afb` (UI CPU ms, median p50/p95/p99):
- Spinners: `0.80/1.07/1.48` → `0.42/0.69/0.97` → `0.40/0.68/0.88` → `0.19/0.44/0.70`
- Chat hover: `0.55/1.10/1.36` → `0.41/0.77/0.94` → `0.38/0.72/0.96` → `0.33/0.68/0.97`
- Scroll: `0.97/1.34/1.87` → `0.60/0.92/1.46` → `0.60/0.89/1.35` → `0.58/0.89/1.26`
- Sidebar hover: `0.92/1.76/2.72` → `0.59/1.06/2.21` → `0.37/0.89/1.55` → `0.40/0.76/1.09`
- Typing: `0.85/1.30/1.69` → `0.63/1.01/1.23` → `0.63/1.01/1.45` → `0.28/0.67/0.90`

Wall popup <=0.55/0.93/1.46 ms. Single runs @ load 9-13 hit 1.02-1.14 ms p95; @ load 8-10 all <=0.91 ms; @ load 40-50 p95 hit 1.1-2.2 (before 1.9-3.4), and 1.1-2.2 @ load 27. Draw thread adds 0.23-0.39 / 0.47-0.64 / 0.57-0.88 ms (outside budget).

Load-independent UI work (before → now; p50 `(p95)` ins, p50 misses, p50 allocs): spinners `1.25→0.44M (1.59→0.49M)`, `36→22k`, `587→428`; chat hover `1.60→0.46M (2.16→0.93M)`, `44→24k`, `670→444`; scroll `2.43→1.03M (2.85→1.43M)`, `58→41k`, `1,233→806`; sidebar `2.23→0.51M (2.59→1.29M)`, `53→24k`, `1,263→481`; typing `1.63→0.83M (2.00→1.19M)`, `47→36k`, `780→620`. Kernel adds 0.06M UI ins (0.22M before); draw thread adds 0.51-0.53M user + 0.17M kernel; combined ins fell (chat hover `1.9→1.3M`, typing `1.9→1.4M`).

- **Changes:** Linux render thread ([`threaded.rs`](../../native/tpui/vendor/egui-wgpu/src/threaded.rs)) offloads ~40 driver calls/f; shared panel spinner draw; batched `Ui::interact_many` (was 1/3 idle frame); retained overview card + turn rail on scroll; fade hover fills without repaint; [`PointerReads`](../../native/tpui/vendor/egui/src/pointer_reads.rs) repaints only when queried widget/area/cursor changes (8 s scroll `1,018→747` rows); waiting tooltips & hovered scrollbars stop repainting; `client::deliver` coalesces daemon batches to affected panels.
- **Older figures:** pre-render-thread wall excluded acquire/submit/present (*Before* 0.41-0.77 wall vs 0.55-0.97 ms CPU); vendoring `egui-wgpu` invalidated old PGO (+0.26-0.34M ins/f until re-recorded).
- **Rejected:** per-spinner GPU draw (-0.12-0.15M UI, +0.7M draw); idle-SMT pinning (p50 equal, p95 noise @ load 50-76: scroll `1.88, 2.05` vs `1.83, 2.26 ms`); L3 affinity, prefetch (p50 rose), `-z keep-text-section-prefix` (no diff), `-enable-split-machine-functions` (equal/worse); BOLT 20 post-PGO (-48% branches, p95 cyc -12-32% sidebar / -9-27% typing, scroll `2.34, 4.02, 7.28M → 3.48, 3.65, 6.70M`; skipped: needs relocations + CI tool).
- **Checks:** all tests passed (4 runs, planted faults caught); `TPUI_PANES=0` `--bench-digest` 1/1,345 diff vs `31c1a82` (edge rim); retained 86 diffs because kept-vs-fresh mismatches dropped `112→33` (76 fixed 1 px turn-bar; remaining 33 on `31c1a82` too: half-px sidebar line, thin streamed-code fill, hover fill, async highlight); pixels 0 diffs across 7 static pointer spots, post-scroll 35/48 <=7 px by 1 step, 13 have 1 px row shift (`31c1a82`: 11 + 13 bar). Unmeasured: other GPUs/compositors, 120 Hz, power, and Windows and macOS (which draw on the UI thread). Cmd: `TPUI_SCRIPT="idle=6,idle=8,hover=8,scroll=8,sidebar=8,click_composer=1,type=8"`.

## TPUI frame time (after `64fff24`)

2026-12-29. [`pane.rs`](../../native/tpui/src/pane.rs) retains the 5 primary panels (sidebar, tabs, chat, composer, explorer) and rows in GPU buffers (row updates repaint that row and shift others). Paired runs (320 agents, 24 working, 300-row chat, split diff, 2419×1623 @ 60 fps, 2×10 s/part, load 11-20; 1 build pre-atlas-growth tweak; p50, p95 ms, p50 ins): spinners `1.72-1.90→0.71-0.73`, `2.53-2.56→1.12-1.16`, `6.15→1.50M` (4.1×); chat hover `1.66-1.68→0.56-0.76`, `1.98-2.49→1.11-1.31`, `6.24→2.25M` (2.8×); scroll `1.15-2.06→0.62-1.44`, `1.93-2.93→1.11-2.23`, `6.50→2.89M` (2.2×); sidebar `1.47-1.51→0.55-0.87`, `1.91-2.42→1.07-1.41`, `6.48→2.67M` (2.4×); typing `1.66-1.67→0.47-0.80`, `2.04-2.68→0.72-1.58`, `6.45→1.96M` (3.3×).

10 daemon events/s: p50 `0.99-1.97→0.58-1.14`, p95 `1.96-2.66→1.16-1.82 ms`; load 25-40 doubles wall (same ins); first 16 s p95 `2.31-2.85→2.49-2.89`, p99 `4.09-5.22→4.51-5.46 ms`. Clicks, non-composer keys, menus/dialogs, Find, and split resize repaint fully. RSS `198.6→200.2 MB`; reserved GPU 267.6 MB.

- **Changes:** `state.rs` per-event targets; ref-counted texture handles (prevents `egui-wgpu` freeing live SVGs); non-overlapping triangle sort by texture+clip (`313→~70` idle draws); shared spinner arc; per-row IDs keep hover on scroll.
- **History (`9878405`):** measures nearest offscreen rows <=0.5 ms/f instead of <=8 oldest (applied next frame, not during fixed-target motion); 1st-16 s p99 `23.8-24.1→15.6-15.9M` ins, `8.7-9.9→6.8-7.4 ms` (2 pairs, load 40-55); 400 px/f wheel jump `379-423 px` fixed; 0/925 `--bench-digest` diffs when pre-measured.
- **Clips in merged meshes (`3d0ae32`):** panels static >4f & >6 draws merge; full triangle bounds preserve inner clips (fixes tab bleed, +~3 draws/f). Paired `793bab3` (320 working, 1800×1200 @ 60 fps, `bench-fast`, load 150-200; p50/p95/p99 ms, ins/cyc M, draws): spinners r1 `1.61/2.04/2.47→1.77/2.59/3.29`, `1.30→1.30M`, `11.03→11.42M`, `60.7→63.3`; r2 `1.28/1.66/2.12→1.30/1.71/2.06`, `1.30→1.31M`, `8.09→8.35M`, `60.5→63.3`; hover r1 `2.03/3.26/4.47→1.87/2.84/3.20`, `1.39→1.39M`, `13.18→11.78M`, `67.1→69.8`; r2 `1.48/2.23/2.52→1.46/2.11/2.50`, `1.39→1.39M`, `9.24→9.26M`, `67.0→69.5` (noise, GPU unmeasured; 0/925 digest diffs; screenshots match).
- **Shipped settings (`4576ccc`, `release`, 2×10 s, load 18-23, `64fff24→4576ccc`):** spinners `1.44-1.68→0.63-0.70` / `2.60-2.98→1.17-1.33` / `5.81→1.46M`; chat hover `1.50-1.82→0.66-0.96` / `2.62-3.00→1.34-1.77` / `5.89→2.18M`; scroll `1.56-1.66→0.88-1.06` / `2.09-2.39→1.25-1.53` / `6.14→2.78M` (`4.4-10.8M` cyc); sidebar `1.57-1.84→0.79-1.10` / `2.43-3.30→1.30-1.94` / `6.15→2.56M`; typing `1.67-1.68→0.84-0.85` / `2.30-2.66→1.17-1.48` / `6.13→1.91M`.

### Profile-guided build

`make tpui TPUI_PGO=1` trains on `scripts/tpui-session.ts` (Xvfb + stand-in daemon) & `--bench-digest` (needs Bun, Xvfb, Vulkan/Mesa, `llvm-profdata` via `rustup component add llvm-tools`; 23 vs 14 min on 4-core VM; portable x86-64, unlike host-CPU `scripts/build-tpui-pgo.ts`).
- `4576ccc` no-PGO → PGO (2 pairs, load 18-37; p50, p95 ms, ins): spinners `0.65-1.05→0.51-0.88`, `1.16-1.66→0.89-1.47`, `1.46→1.33M`; chat hover `0.93-1.02→0.79-0.84`, `1.41-1.59→1.17-1.35`, `2.17→1.97M`; scroll `0.93-1.39→0.80-1.23`, `1.44-2.39→1.23-2.10`, `2.78→2.53M`; sidebar `1.27-1.43→1.12-1.25`, `1.98-2.50→1.78-2.14`, `2.56→2.34M`; typing `0.84-1.19→0.69-0.94`, `1.46-2.01→1.18-1.59`, `1.91→1.69M`.
- Calmest 2 runs (load 11-16, `4576ccc` vs `dd98f21` + VM profile; p50, p95): spinners `0.53-0.59→0.32-0.54`, `0.75-1.38→0.54-1.02`; chat hover `0.57-1.26→0.45-1.09`, `0.90-2.25→0.80-1.77`; scroll `0.94-1.18→0.80-1.08`, `1.66-2.10→1.53-1.93`; sidebar `0.64-0.88→0.65-0.85`, `0.93-1.51→0.97-1.62`; typing `0.60-0.62→0.51-0.61`, `0.95-0.98→0.83-0.98`.
- `0b30706` + PGO (1 run, load 12-14): p50 `0.50-0.79`, p95 `0.74` (typing) to `1.32 ms` (chat hover); 1st-16 s p99 `4.36-4.44→3.69-3.79 ms` (load 18-37). VM Mesa profiles match GPU ins savings; binary `107→92 MB`; Linux CI uses PGO.
- **Rejected:** egui mesh replay (still copied/uploaded/f); `malloc` tuning, code hugepages, UI pinning (noise); `--bench-digest`-only PGO (0-3% ins, no time gain).
- **Checks:** 957 tests (18 invalidation/retention); 21/925 hover diffs (row IDs) + <=2 async `stream.mixed`; 5 `TPUI_SCRIPT="warm=16,scroll=2,shot=4"` `TPUI_SHOTS` pairs matched except moving parts. Run: `TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10"` and `TPUI_PANES=0`.

## Full-repository optimization pass (`8dd4e99` → `b4a6358`)

2026-12-28, `instructions:u` (`perf_event_paranoid=1`, no `bpftrace`/`CAP_DAC_READ_SEARCH`), `bench-fast --features bench`. 22 workloads: [report](benchmarks/tpui-perf.html), [JSON](benchmarks/tpui-perf.json), [summary](performance-tpui.md#2-algorithmic-scaling-n--1-to-100000). Smallest 10K: `sort.workspaces` 1.44×, `sort.agents` 1.35×, `stream.table` 1.03×; `update.agent`/`workspace`, `palette.idle`, `history.load`, `frame.sidebar` previously skipped @ 100K (>8 s). Flamegraphs: [update.workspace](benchmarks/tpui-update-workspace-flamegraph.html), [palette.idle](benchmarks/tpui-palette-flamegraph.html), [frame.board](benchmarks/tpui-frame-board-flamegraph.html), [history.load](benchmarks/tpui-history-flamegraph.html), [stream.code](benchmarks/tpui-stream-code-flamegraph.html), [frame.hover](benchmarks/tpui-frame-hover-flamegraph.html).

### Native, Porffor, xterm, and CLI improvements

- PTY (`4367359`, `native/pty/pty.c`, `native/porffor/pty.mjs`): 1 MB `415.8→115.4 ms` / `12.88→8.27 ms` CPU / `33→24` events; 10 MB `3,888.9→1,758.8` / `104.4→80.8 ms`; idle `0.067→0.034 ms/s`.
- `node:sqlite` (`29b99e4`, `patches/porffor/06-runtime-node-add-node-sqlite-through-node-ffi.patch`, originally patch `31`): 5K `.run()` `25.2→10.9`, `.get()` `28.3→13.0`, 50K `.all()` `48.0→36.5 ms`.
- `SerializeAddon` (`dcd5cb4`, `native/xterm`, identical hash): 2K `233.8→74.8`, 5K `612.4→179.9 ms`.
- `tp/{daemon,index}.ts` (`ad67d4c`): dropped redundant `daemon status`, `Buffer.concat` copies, unchanged downloads (`.sha256` pre-check).

### Key architectural and algorithmic changes

- **Streaming/syntax (`4b1c73a`):** `CodeLines` shapes new/trailing lines only; col-0 `OpenFence` O(delta) matching `pulldown_cmark` 1..3-space buffering; TLS syntax lookup/readiness caches avoid mutex & 200+ scans.
- **Timeline/UI (`85b04a8`..`b4a6358`):** `history.load` O(N²)→O(N) (O(1) `pending_sent` + `call_id`, ASCII ISO-8601, cached clock); incremental `attention_rows` & `running_agent_ids`; sidebar O(1) cached reveal misses `(selection, versions, row_count)`, borrowed keys, 1-pass status buckets, in-place truncate; virtualized O(visible) palette + cached sections + ASCII matcher; kanban O(log N) `lane_tops`, `Arc<Vec<f32>>` heights, O(1) fingerprints; `render_cache` bypassed without `TPUI_REPLAY`; lock-free `text_pixel`, cached `menu_width`, lazy composer popup, O(1) `is_last` tab, count-only Myers diff, zero-alloc ASCII `find::matches_str`, 64 MiB/256 SVG LRU, per-scan `units` canonicalization; `gpu.rs` skips NVML DRM/KFD; `agent_graph.rs` O(log H) `Body::worked`, adjacency `Galaxy::around`, reused `settle()` buffers; `browser.rs` `OnceLock` + 32 B stack IHDR; `fs_stats.rs` mount-gated `/proc`/`/sys`.
- **Native:** PTY O(1) ring write queue, non-blocking write, 256 KiB read buffer + adaptive coalescing (`<4096 B` immediate, `>=4096 B` 2 ms); SQLite 128-entry per-DB stmt/column LRU; xterm O(R·C) array-joined `SerializeAddon`, packed fg/bg fast path, linear `utf32ToString`.
- **Rejected:** immediate PTY re-arm on `size < buffer_len` (4 KiB reads → 289 events vs 33, RSS `7→17 MB`); skipping offscreen closed turn headers (`ChatDisplay::CollapseTurns`, 4 scroll digest diffs; kept `skipped_space`).
- **Checks & commands:** 618/619 TPUI tests @ `b4a6358` incl. CDP E2E (pre-existing fail `the_empty_states_of_all_pages_are_at_the_same_height`), clean `cargo clippy --bins`, 0/915 `--bench-digest`, `TPUI_FUZZ=10000`, `make -s porffor-pty-check`, `make -s tp-check`, `git apply --reverse --check --unidiff-zero --directory=native/xterm/upstream native/xterm/local.patch`. Reproduce: `python3 scripts/tpui-scale-report.py --run Before@8dd4e99=<old> After@b4a6358=<new>`, `scripts/tpui-profile.sh <bin> update.workspace=10000 after.data`, `python3 scripts/porffor-flamegraph.py --before before.data --after after.data --out-json ... --out-html ...`, `make -s porffor-pty-bench`.

## TPUI Find and streamed Markdown

9950X, `9a4d83f` (ins/op, allocs/op): Find 10K `226.1→10.6M` / `35,222→5,472`; idle Find 10K `4.15→4.15M` / `790→790`; streamed prose 100 KB `12.6→2.04M` / `12,433→692`; streamed table 10 KB `6.86→5.14M` / `5,210→2,798`. Find: 1-pass O(rows+matches), zero-alloc ASCII (non-ASCII folds). Markdown caches completed top-level blocks, reparses suffix (link defs reparse all; open tables reuse cells). Synthetic 100K history exceeded forecast (prod pages history). [Find flamegraphs](benchmarks/tpui-find-flamegraph.html): `2,599→121` samples (no eBPF). 530 tests (3 ignored), 100K Markdown parity, release build, Clippy passed. Cmds: `python3 scripts/tpui-scale-report.py --run Before=<old> After=<new> --cases find stream.prose,stream.table=10000`, `scripts/tpui-profile.sh <bin> find.type=10000 find.data`, `python3 scripts/porffor-flamegraph.py --from-json docs/performance/benchmarks/tpui-find-flamegraph.json --out-html docs/performance/benchmarks/tpui-find-flamegraph.html`.

## Native terminal readiness

9950X, median 5 runs @ 1 MB, timer polling → readiness pipe ([samples](benchmarks/porffor-pty-bench.json); 10 MB timer skipped by forecast): elapsed `2,570→311 ms`, worker CPU `37.2→10.9 ms`, events `248→28`; 100-RTT echo p50/p95 `6.33/10.57 → 0.36/1.88 ms`; idle CPU `6.59→0.07 ms/s`. Native thread wakes JS via pipe (1st idle read immediate, later 64 KiB batches). Verified Linux (UTF-8, queued input, resize, exit, auth/output/shutdown, FD-exhaustion reaping); macOS/Windows pending. Run `make -s porffor-pty-bench`.

## Porffor patches 24–26 and the terminal codec

2026-12-28, load 25-75 (user ins), before `54aa1a1`, Node `v26.15.1`.

`scripts/porffor-load.mjs` (2K agents, M worker ins/req; 2 pairs, 1 Node; `Before / After / Node`; diff noise): list 100/2K agents `187.3 / 140.3 / 106.0`; workspaces `214.4 / 159.1 / 132.0`; read file `7.5 / 5.6 / 2.4`; commits `38.3 / 36.7 / 52.7`; 40-file diff `986 / 974 / 412`; HTML `0.5 / 0.4 / 0.5`; 2K term lines `298.6 / 75.0 / 38.1`; 10 s mock turn `910 / 868 / 353`; timeline `6.5 / 4.7 / 2.8`. Private RAM `171-188 MB` (before `216-218`, Node `212`); 3 s post-start `150` vs `131 MB` (fewer early GCs), ~120 MB post-idle GC; 5 binaries +1.4 MB (+1.0%). [Flamegraphs](benchmarks/porffor-flamegraph.html), [primitive sweeps](benchmarks/porffor-primitive-sweep.html) (`1..10¹¹`).

- **Changes (ins/item):** terminal frames in-place short strings (3.7× fewer); `localeCompare` ASCII (`708,737→32,182`); `Buffer.equals`/`compare` `memcmp` (`3,818→5`); UTF-8 32 B ASCII runs (`1,183→120`); Base64 12 B C table (`1,958→271`); `randomUUID` 128-pool (`19,618→2,483`); `includes`/`indexOf` typed scan (`233→37`); object spread shape+values (`4,134→1,054`); `JSON.parse` shape key prediction (`11,058→4,017`); ISO Date civil math (`2,290→841`); `structuredClone` plain-object path (`18,506→7,640`); optional/non-plain IC.
- **Trade-offs:** `RegExp.test` +11%, throw/catch +6%, `parseInt` +5%. GC cap >32 MB `2×→1×` (300K records RAM `453→217 MB`, +5% ins; 1M-line split -13% RAM, +11% ins). Object keys >32,768 linear; >65,535 throws `RangeError` (Node unlimited).
- **Rejected:** highlighter `-O2` (-7.5% alone, 0 daemon diff, +213 KB); regex IC without own props (0 diff); schema `-O1`/`-Oz` (230 s clang SROA on >8K locals). **Remaining:** highlighting 2.4× Node; large-obj delete 13.2K ins/key @ 1K; `uint8` loops 16× Node; split module inits; macOS/Windows/arm64/real providers unmeasured.
- **Checks:** `make porffor-smoke`, PTY, bcrypt, terminal, speech, CLI parity pass; CLI suite 51/52 (`44-usage` external plugin; patch 26 fixed `37-hub-deploy`/`47-hub-run` `readline` cycle); Test262 (`Array`/`Date`/`Object`/`String`/`TypedArray`) all 77 `tcc`-crash diffs pass `clang`. Cmds: `node scripts/porffor-load.mjs <paseo> <web-ui-dir> [--perf out.data]`, `python3 scripts/porffor-primitive-sweep.py --base <old> --new <new> --load base=<a.json> new=<b.json> node=<c.json> --out-json docs/performance/benchmarks/porffor-primitive-sweep.json --out-html docs/performance/benchmarks/porffor-primitive-sweep.html`, `python3 scripts/porffor-flamegraph.py --before <old.data> --after <new.data> --out-json docs/performance/benchmarks/porffor-flamegraph.json --out-html docs/performance/benchmarks/porffor-flamegraph.html` (`--from-json` redraws either).

## Paseo v0.22.4-8

2026-12-25, quiet Linux x64 (4-core Xeon 2.00 GHz, 15.64 GiB, glibc 2.39, load 0.04). Alternating `tp8` (`v0.22.4-8`), `tp3` (`v0.22.4-3`), Node `v24.22.3`; 2,520,479 B (2.52 MB) Brotli; non-GIL Node `http.Agent` (`c=8`).

**ELF (`tp8 / tp3`, MB unless B):** `paseo` `30.51/35.52` (`.text` `25.52/29.94`, `.rodata` `4.68/4.66`, `.rela.dyn` `288/628,008 B`); `paseo-daemon` `6.52/7.18` (`5.29/5.67`, `1.10/1.15`, `240/225,096 B`); `paseo-worker` `84.81/87.53` (`77.65/78.50`, `6.30/6.02`, `288/2,189,592 B`); `paseo-speech-worker` `6.36/7.29` (`5.07/6.25`, `1.12/0.65`, `288/236,256 B`); `paseo-terminal-worker` `6.72/7.65` (`5.39/6.61`, `1.18/0.67`, `240/247,800 B`); **Total** `134.91/145.17 MB`, `.rela.dyn` `1,344/3,526,752 B` (-99.96%).

**3-way (`tp8 / tp3 / Node`, ms unless marked):**
- CLI p50: `--version` (n=10) `9.17 (wait4 8.30) / 52.41 / 93.10`, `--help` `12.26 / 53.77 / 101.31`, `status` stop `45.88 / 87.17 / 311.34`, run (n=5) `55.69 / 93.66 / 354.16`, `ls --json` `24.56 / 65.46 / 169.39`.
- Daemon (n=5): start wall `1,237.0 (min 1,133) / 1,584.2 (1,578) / 5,829.9 (5,620)`, CPU `1,060 / 1,390 / 7,320`, minflt `28,262 / 47,157 / 143,942`, stop `134.27 / 168.37 / 485.12`; idle RSS/PSS `144.86/137.71` / `206.97/198.86` / `473.96/320.07 MB`; 10 s idle CPU `100 (1.0%) / 20 (0.2%) / 70 (0.7%)`; end RSS/PSS `166.77/159.80` / `227.96/219.97` / `592.23/430.26 MB`.
- HTTP: `/api/health` serial `0.53 (1,686 rps) / 0.64 (1,485) / 0.66 (1,221)`, `c=8` 1.6K `4,336 (220ms) / 4,392 (340) / 5,111 (350)` & 10K `8,318 / 4,810 / 7,753 rps`; `/api/status` `0.56 (1,718) / 0.63 (1,482) / 0.57 (1,586)`; `/` HTML `0.68 (1,328) / 1.78 (527) / 0.88 (904)`; Brotli 2.52 MB serial `(1.60 ms, 493.0 rps, 90 ms CPU) / (8.75, 90.6, 950) / (10.25, 70.5, 2,790)`, `c=8` `291.2 rps (699.9 MB/s, 70ms) / 156.7 (376.7, 530) / 119.6 (287.6, 1,540)`.
- WS: connect 1st `8.40 / 10.43 / 13.46`, warm `5.67 / 6.54 / 9.76`; `getDaemonStatus` ser `1.08 / 1.37 / 1.93`, `c=16` `2,104.9 (10.53 p95) / 1,486.4 (14.57) / 786.9 (24.67)`; `fetchAgents` ser `0.67 / 0.69 / 0.78`, `c=16` `4,860.9 / 4,294.4 / 3,722.7 rps`.
- Git & watch: `checkoutStatus` (500f/50m/10u) `14.03 / 30.54 / 24.69`; `checkoutDiff` (n=10; 1st) `46.23 (249.7) / 688.52 (705.6) / 490.36 (490.9)`; `checkoutCommit` `75.27 / 115.74 / 98.11`; `fs.watch` 1K-dir 10 s CPU `70 (0.7%) / 40 (0.4%) / 150 (1.5%)`, latency `52.61 / 52.85 / 52.49`.

**12-decade sweeps** (`python3 scripts/porffor-scale-report.py --input <compare.json> --porf-bin <paseo> --profile <profile.json> --out-html <report.html> --out-json <scale.json>`, `10⁰..10¹¹`, `M` measured / `P` projected / `N/A` runtime or host limit, byte-identical `--from-json`, all `R²_log >= 0.92`): `json_stringify` 1 B-100 MB Porffor `0.12 µs→229.3 ms` (436 MB/s, M=9 P=1 N/A=2, `R²=0.9514`) vs Node `0.14 µs→344.4 ms` (290 MB/s, M=9 P=0 N/A=3, `R²=0.99997`; 1.50× @ 100 MB; caps 512 MiB Node @ 1 GB, 2 GiB/4 GiB Porffor @ 10 GB); `fs_read_file_sync` 1 B-100 MB Porffor `8.0 µs→188.9 ms` (M=9 P=1 N/A=2, `R²=0.9204`) vs Node `11.2 µs→63.9 ms` (M=9 P=1 N/A=2, `R²=0.9994`; Porffor <=1 MB `0.52` vs `0.62`, Node >=10 MB `6.36` vs `12.30`, N/A >2 GiB); `http_operations` `/api/health c=8` 1-10K `tp8` `0.79→1,202.2 ms` (8,318 rps, M=5 P=7, `R²=0.9824`) vs Node `1.76→1,289.8` (7,753, M=5 P=7, `R²=0.9675`) vs `tp3` `1.12→2,078.8` (4,810, `R²=0.9900`); `git_file_counts` (`git status -z`, 1-10K) Porffor `4.69→22.03` (M=5 P=2 N/A=5, `R²=0.9871`) vs Node `5.89→22.33 ms` (M=5 P=2 N/A=5, `R²=0.9935`, N/A >=10M).

**Physical floor:** `--version` (`8.30-9.17 ms`, 169 sys, 0 `io_uring_setup`/`epoll_create1`, 1,193 minflt) vs minimal C `puts` w/ 12 `.so` libs (`libcrypto`/`ssl`/`uv`/`stdc++`/`brotli*`/`zstd`) `5.38 ms` (809 minflt; bare libc `2.07 ms`; remaining 2.9-3.8 ms needs `dlopen`/static); cold start (`1,133-1,237 ms`): spawn `+56`, worker init `~744` (24,409 minflt, 120.85 MB vs `tp3` 167.28/43,394), SQLite `~106`, listen `+915`, ready `+1,224` (`~309` 21 built-ins + terminal; >10% gains require splitting `paseo-worker` or changing readiness); `-O2` `zod/v4/{core,classic}` lifted `fetchAgents` `4,002→4,861`, `getDaemonStatus` `1,373→2,105 rps`; raw git ~30-35 ms (`status` 8.9, `diff HEAD` 14.9, `--cached` 6.1) vs warm `checkoutDiff` (1-file miss 54.6); `fs.watch` 50 ms debounce + ~2.6 ms. No >5-10% gains remain without architectural trade-offs.

## Paseo v0.22.4 on Porffor alpha 28

2026-12-24, 32-thread Linux x64, Node 26.15.1 on same patched source; mean 2 rounds `porffor-bench.py --runs 3 --requests 100 --idle-seconds 8` (5 KB HTML, 2.9 MB Brotli; <=40% variance; no workspace open, so folder polling was missed; `Node / -O2 / -O3`, CPU unless marked wall): `--version` `59/16/16`, `ls` `101/21/22`, `status` stop `222/38/38`, run `222/40/40`, start `4,150/690/740`, start wall `3,221/838/891`, stop wall `253/130/132 ms`, RSS `411/222/224 MB`, 8 s idle `30/75/80`, 100 HTML `40/60/65`, 100 Brotli `1,655/540/540 ms` (Node led idle + HTML).

Paseo repo open (2026-12-25, 1 run each, 20 s settle; `packages/app` removed for 693 dirs; CPU over ~20 s, request median/longest, file change reported): 693 dirs v0.22.4 `19.16 s`, `38/702 ms`, `1.4 s` vs Patch 13 `0.11 s`, `1.6/11 ms`, `1.0 s`; 1,063 dirs v0.22.4 `0.63 s` (timeout), `1.1/10 ms`, `7.5 s` vs Patch 13 `0.24 s`, `1.1/39 ms`, `1.2 s` vs Node `0.11 s`, `1.4/10 ms`, `1.3 s`.

### Three-hour soak

2026-12-25, `scripts/porffor-soak.mjs` (1 run each, 10K agents, reqs / 2 s, 90 mock turns; `Node / v0.22.4 / Patch 13`): 0 fails; 5-min idle CPU `1.00/0.65` / `7.28/7.11` / `0.99/0.35 s`; total CPU `619 / 1,189 / 977 s` (native higher under steady load); last-hour list p50 `52 / 101 / 74 ms`; last-20-min RSS `399 / 266 / 313 MB`. Patch 13 live heap `65→87 MB` (mock provider retains events); 1 h `--no-turns` `63.6→63.7 MB` (RSS excludes swap).

CI [run 51597967634](https://github.com/maci0/turbopaseo/actions/runs/51597967634) vs npm v0.22.4 (1 round each, `Node → Porffor`, CPU unless marked wall): `--version` `41→21`, `ls` `84→26`, `status` stop/run `172→36`/`199→38`, start `3,120→580`, start wall `2,282→746`, stop wall `222→134 ms`, RSS `499→243 MB`, idle `50→40`, 100 HTML `40→60`, 100 Brotli `1,080→340 ms`. `-O3` rejected (<=1% CLI ins, 1-5% on 5 benches, slightly larger). Sizes (`v0.20.1 -O0 → v0.22.4 -O2 -s`): CLI `121.6→34.9`, supervisor `14.3→7.0`, terminal `17.3→7.7`, speech `16.1→7.3`, worker `313.6→87.4 MB`.

**Build time:** Patch 12 replaced `porf_main.c`'s 56K-case switch (>11 CPU min regalloc) with a fn table (<2 min, <=1.6 GB/proc). First `-O2` worker 32 min (6 jobs); 1,387/2,176 unit rebuild 11 min; 1-unit terminal/speech ~20 s; JS builds protocol/relay once & 3 pkgs in parallel. v0.20.1 `-O0` CI: [porffor-research.md](../research/porffor-research.md#paseo-v0201-in-ci).

## Paseo v0.20.0

`-O0` [release](https://github.com/maci0/turbopaseo/releases/tag/v0.20.0) vs `@getpaseo/cli@0.20.0` (Node `v24.22.3`), 4-CPU Xeon Platinum 8573C, isolated homes, no relay/speech, 2,833,594 B Brotli (`Node → Porffor`, CPU unless marked wall; CLI med 5, daemon med 3): `--version` `101→62`, `--help` `238→54`, `status` stop/run `1,903→6,055`/`2,300→5,016`, `ls` `212→93`, `workspace ls` `299→52`, `terminal ls` `275→50 ms`; start `18.48→14.12 s`, start wall `18.88→15.68 s`, stop wall `2.07→4.88 s`, 10 s idle `240→180 ms`, tree RSS `694→467 MB` (may double-count shared), 100 HTML `130→840 ms` (wall `1.13→6.87 ms`/req), 100 Brotli `3.35→2.45 s` (wall `13.50→19.68 ms`/req). Needed `NODE_PATH` (`tsx`); relocated built-ins failed, so startup and memory include different plugin work. Rerun: `python3 scripts/porffor-bench.py <paseo> <web-ui-dir>`.

## Paseo Bun performance port

Pin `545ba17be463d6617300a1d464e9273476ccc3b5` (Paseo Bun r26; shared catalog, Git, timeline/Find, web layout; Bun AOT/Tauri excluded; [benchmarks](https://github.com/maci0/paseo-bun/tree/235861f3e17502f7d082c5515403e21992aa6e75/benchmarks)). Node `v24.22.3` probes (legacy → opt): rank 1M chats p1 `2,066→568`, cursor `940→571 ms` CPU; wrap backward 1M Find `4,999→245` reqs (`576→621 ms` zero-latency wall); 1M-tab focus `11.31→0.0035 ms` wall. 100K worktrees streaming `176,000 KiB / 525 ms` vs buffered `190,000 / 360`; 10K-path Git patch `111 ms`. 1K execution SQLite lookups / 10K records (med 3, index off→on): Porffor `16.37 s → 110 ms`, Node `12.17 s → 67 ms`.

E2E Node (med 3, 2,860,112 B Brotli; `Stock → Merged`, CPU): start `14.78→13.11 s`, `status` stop/run `1.15→2.32`/`1.47→1.48 s`, 10 s idle `380→140 ms`, RSS `669→679 MB`, 100 Brotli `4.17→3.93 s`.

### Installed Porffor archive versus stock Node

GitHub Linux x64 (`-O0` build), med 5 ([artifacts](https://github.com/maci0/turbopaseo/actions/runs/47859872088); `Stock Node → Merged Porffor`, CPU unless marked wall): `--version` `36→19`, `--help` `37→19`, `ls` `83→27`, `workspace ls` `83→26`, `terminal ls` `82→27 ms`; `status` stop/run `0.66→1.83`/`0.69→1.83 s`, start `4.07→5.16 s`, 10 s idle `40→80 ms`, RSS `745→432 MB`, 100 HTML `30→200`, 100 Brotli `2,880→640 ms` (wall `3.83→5.41 ms`/req).

## Turbopaseo Binary Wire v3 (TP3) & 2-stage PGO (`tpui` + `tp3_native.node`)

2026-12-29, Linux (`perf_event_paranoid=1`) + macOS 27.3.1 arm64 (M4 Pro).

See the [network and wire protocol benchmarks](performance-network.md) for the JSON and TP3 comparison and the local transport test.

- **Batched SQLite WAL flush:** 200 entries in 1,466.9 µs in one transaction (7.33 µs per entry).
- **Linux x86-64 PGO (`scripts/build-tpui-pgo.ts`, `bench-fast`, `perf stat tpui --bench`; ins / cyc / eframe / 120-agent / slide µs/f):** `BASE-1` `61,786,629,488 / 39,590,683,256 / 68.77 / 167.08 / 283.38`; `PGO-1` `55,974,070,929 / 26,484,830,987 / 81.29 / 118.43 / 128.75`; `BASE-2` `61,811,920,216 / 31,481,081,200 / 70.57 / 118.37 / 382.53`; `PGO-2` `56,071,961,335 / 27,811,744,682 / 61.38 / 94.83 / 152.94`.
- **macOS M4 Pro PGO (7-run med, 925/925 `--bench-digest` sha256 `ad2c9e1a...`, Base → PGO µs/f):** default retained/eframe/HUD `68.15/65.95/23.34 → 59.71/58.08/19.19`; 120-agent/Kanban `98.36/136.78 → 87.00/117.44`; cache-bypassed timeline `114.62→102.57`; slide still/moving `132.94/142.41 → 114.73/124.44`; pooled theme `187.24→163.60`.
- **`tp3_native.node` PGO+ThinLTO (`scripts/build-tp3-native.mjs`):** M4 Pro (`-mcpu=native`, 5 pairs, identical digests) `8,353.9→8,024.6 ms`; Linux Clang `-march=native` vs GCC `-O3` cyc `905.6/733.7→760.7/722.3M`, p50 `4.34/3.32→3.16/3.33 µs`. GCC PGO rejected (+1.8% ins, higher variance).
