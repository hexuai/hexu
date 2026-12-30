# Performance

Start with a [benchmark report](#performance-document-set) for comparisons and raw data. Use the [measurement log](#measurement-log) to find individual changes, test conditions and rejected alternatives.

[All documentation](../README.md) · [Desktop](performance-tpui.md) · [Daemon](performance-runtime.md) · [Benchmark files](benchmarks/)

## Performance Document Set

Open an HTML file locally for the interactive report. The JSON files contain the underlying data.

- [TPUI frame budgets, scaling, flamegraphs](performance-tpui.md): retained GPU panels, `N=1..100K`, Find, Markdown, skills ([report](benchmarks/tpui-perf.html), [JSON](benchmarks/tpui-perf.json), [flamegraphs](performance-tpui.md#interactive-flamegraph-and-regression-index))
- [Native Porffor runtime & subsystems](performance-runtime.md): vs Node, patches 24-26, PTY, `node:sqlite`, `native/xterm` ([flamegraph](benchmarks/porffor-flamegraph.html), [primitive sweep](benchmarks/porffor-primitive-sweep.html), [PTY JSON](benchmarks/porffor-pty-bench.json))
- [Desktop pickers & web turn timing](../research/picker-performance.md) ([report](benchmarks/tpui-pickers.html), [desktop check](benchmarks/tpui-desktop-check.html), [profiles](benchmarks/picker-profiles/))
- [SQLite 3.55.0 vs libSQL vs Turso 0.8.4](../research/turso-vs-sqlite.md) ([report](benchmarks/turso-vs-sqlite.html), [JSON](benchmarks/turso-vs-sqlite.json))
- [Transcription benchmark](../research/transcription-benchmark.md) ([script](../../scripts/stt-benchmark-lab.ts))

`bun scripts/perf-charts.ts` redraws SVGs from JSON: [frame time](../images/charts/perf-tpui-frametime.svg), [TPUI scaling](../images/charts/perf-tpui-scaling.svg), [TPUI speedups](../images/charts/perf-tpui-speedups.svg), [runtime](../images/charts/perf-runtime-comparison.svg), [TPUI flamegraphs](../images/charts/perf-flamegraph-tpui.svg), [Porffor flamegraph](../images/charts/perf-flamegraph-porffor.svg), [speech & storage](../images/charts/perf-speech-and-storage.svg); README charts ([light](../images/charts/perf-readme-light.svg), [dark](../images/charts/perf-readme-dark.svg)) use [performance-tpui.md](performance-tpui.md) medians.

## Measurement log

Use the links in each row to compare changes to the same part of the system.

| Area | Measurements |
| --- | --- |
| Frame costs | [Full frames](#full-frames-by-screen) · [Sampling](#frame-statistics-sampling) · [VSync](#drawing-without-vsync) · [Partial redraws](#drawing-only-what-changed) · [120 Hz motion](#motion-and-interactions-at-120-hz) · [Render thread](#tpui-frame-time-with-a-thread-that-draws) · [Retained panels](#tpui-frame-time-after-64fff24) |
| Navigation | [Spydr](#spydr-run-counts-and-activity) · [Sidebar](#sidebar-with-one-row-projects-and-bundles) · [Tab switching](#tpui-tab-switches-on-a-loaded-host) · [Closing browser tabs](#closing-a-browser-tab) · [Find and streaming](#tpui-find-and-streamed-markdown) · [Plugin list](#settings-plugin-list) |
| Diagnostics | [Process sampler](#process-sampler) · [Disk tab](#disk-tab-of-the-explorer) · [Statistics](#favorites-in-the-statistics) · [Crash logs](#crash-logs-and-bug-reports) |
| Ambient views | [Graph labels](#agent-graph-label-placement) · [Graph drawing](#agent-graph-drawing) · [Vibe sky](#sky-of-vibe-mode) · [Spoken words](#spoken-words-in-vibe-mode) |
| Terminal | [Painting](#painting-a-full-terminal) · [Readiness](#native-terminal-readiness) · [Wire codec](#porffor-patches-2426-and-the-terminal-codec) |
| Runtime and builds | [Large heaps](#daemon-latency-with-a-large-heap) · [Static Linux binaries](#static-linux-programs) · [Profile-guided build](#profile-guided-build) · [TP3 and PGO](#turbopaseo-binary-wire-v3-tp3--2-stage-pgo-tpui--tp3_nativenode) · [Repository-wide changes](#full-repository-optimization-pass-8dd4e99--b4a6358) |
| Earlier comparisons | [v0.22.4-8](#paseo-v0224-8) · [Alpha 28](#paseo-v0224-on-porffor-alpha-28) · [v0.20.0](#paseo-v0200) · [Paseo Bun](#paseo-bun-performance-port) |

Default host (2026-12-28..30): shared Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`), Radeon RX 7900; "load" = host load avg; `M` = million instructions.

## Spydr run counts and activity

On Linux Sortie, two debug probes of `bc92987e` measured the original Spydr loops in isolation. The approval count scanned 107 tasks in 3.8–7.9 µs per call. With seven tasks, the progress chips took 32–33 µs per redraw. Activity filtered 103 events against the subtree and painted visible rows in 0.65–2.12 ms per redraw. Both probes failed during texture cleanup after recording the timings. These figures only identify work to investigate. They do not measure whole frames or establish a speedup.

The sidebar reuses counts until a root changes. Activity indexes the last 400 events by run and rebuilds the index when the log changes. Progress chips use a fixed number of counters and navigation targets.

## Full frames by screen

The [render benchmark](../../native/tpui/src/bench/render.rs) measures one complete offscreen redraw through queue submission. CPU time includes layout, tessellation, texture and buffer updates, command encoding and submit. The separate Vulkan timestamps bracket the render pass. They exclude preceding transfers, readback, polling and presentation. Do not add the two intervals. This test bypasses window damage tracking and VSync.

### Inputs and counting

Both builds use Linux Sortie, Rust 1.101.0 and `cargo build --release --locked --features bench` in `native/tpui`. A is `28f86da3` plus the benchmark from `1d08e31`. B uses the release code at `e8f41e9`. Run `target/release/tpui --bench-render` with a Vulkan adapter supporting timestamp queries. `TPUI_SCENES=Home,Settings` restricts the scene list. `TPUI_BENCH_SHAPES=1` leaves CPU shapes for egui and disables the pane GPU path and custom shader setup. Both modes submit through wgpu.

Each scene starts in its own thread at 1,280 × 820. After 40 warmup frames, `TPUI_FRAMES=120` measures 120 pointer moves at 16 ms simulated intervals. There are 40 workspaces, 203 history entries per conversation, two conversations in Split, 200 Files entries and 200 added lines in Diff. Sidebar moves over the left panel. Home has no agent selected. Explorer.Disk and Explorer.Cua cover storage and computer use. The other pages open without live daemon data. These offscreen runs disable Cleanup to avoid a home scan. They do not cover active terminal output, browser video, remote desktop frames, every settings section, plugin pages or loaded data at arbitrary scale. Worker completion, shader readiness and wall clocks can vary.

Times are p50/p95/p99 in µs by nearest rank. Each cell shows A → B, taking the median across alternating runs for each percentile. Other columns are p50. Mesh B counts ordinary egui vertex and index bytes per frame, excluding textures, persistent buffers and callback writes. Allocations count process-wide allocator calls during CPU preparation. Hardware events cover user space on the submitting thread. Neither Sortie VM exposed hardware performance counters. Peak RSS covers the entire process, including driver allocations in host memory.

### Where the work went

The first diagnostic pass used 24 frames after warmup on the earlier `48e6faa` checkout. Scoped debug clocks include nested calls. They rank candidates only. On software Vulkan the largest CPU medians were LiquidGlass 18,104 µs, Diff 14,097, Explorer.Files 12,080, Conversation 12,056, Settings 12,001 and Split 11,964. Vibe had the longest pass at 50,056 µs.

- Settings drew 16 theme cards and 8 terminal cards per frame. Their preview functions averaged 530 µs for 17 calls and 78 µs for 8 calls, even below the viewport. The grid skips fully hidden miniatures. The shared Settings and setup grids retain fixed built-in previews. Their selection, hover, focus and accessibility stay live.
- Home replayed four parts per frame in 156 µs, then spent 534 µs in tessellation. Its 43 jobs included 120,584 ordinary mesh bytes. Meshes built before their textures reached wgpu stayed in the ordinary upload. After four stable replays, a panel can upload those runs once. Adjacent static CPU shapes share a graphics lock and runs of at least 16 can replay as meshes. Moving parts keep their order. A single group at its original clip and offset needs no second upload.
- The glass edge callback drew one triangle over the card per frame and discarded the interior. The LiquidGlass pass took 29,019 µs on the software driver. Four disjoint scissors omit the interior while preserving the viewport, shader and UVs. The backdrop still covers the window.
- The Vibe sky, corona and graph have independent animated inputs. Arena, terminal and browser content use egui geometry or textures. The existing renderer reuses dynamic vertex and index buffers, atlas bindings and pipelines. This change leaves dynamic uploads, the full clear, the startup probe and those shaders alone. Whole-view caching would also require accounting for worker results, deadlines and input handling in each view.

The initial software Vulkan run ranks the work below by CPU p50. Calls and time in `pane::paint` are means per frame. Other columns are medians. The pass runs on llvmpipe.

| Scene | CPU µs | Layout µs | Tessellation µs | Pass µs | Replay calls | Replay µs | Shapes | Jobs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LiquidGlass | 18104 | 13979 | 1173 | 29019 | 4 | 443 | 117 | 67 |
| Diff | 14097 | 9547 | 1737 | 32147 | 5 | 327 | 301 | 143 |
| Explorer.Files | 12080 | 8837 | 958 | 16437 | 5 | 372 | 107 | 63 |
| Conversation | 12056 | 8750 | 788 | 22119 | 4 | 333 | 110 | 71 |
| Settings | 12001 | 6265 | 3016 | 19466 | 2 | 127 | 585 | 84 |
| Split | 11964 | 9342 | 699 | 22058 | 4 | 239 | 97 | 58 |
| Explorer.Tasks | 11884 | 8351 | 989 | 15563 | 5 | 344 | 106 | 64 |
| Explorer.Board | 11601 | 8624 | 866 | 13599 | 5 | 283 | 104 | 62 |
| Explorer.Sortie | 11310 | 8103 | 810 | 15166 | 5 | 319 | 102 | 60 |
| Explorer.Changes | 11296 | 7778 | 832 | 14838 | 5 | 355 | 106 | 63 |
| VistaAero | 11289 | 7927 | 956 | 18366 | 4 | 329 | 124 | 69 |
| Explorer.Disk | 11183 | 7866 | 898 | 14483 | 5 | 366 | 104 | 62 |
| Explorer.Memory | 10725 | 7623 | 778 | 14275 | 5 | 289 | 104 | 62 |
| Explorer.Subagents | 10543 | 7617 | 668 | 14803 | 5 | 252 | 104 | 62 |
| Explorer.Cua | 10138 | 7081 | 736 | 14355 | 5 | 267 | 105 | 64 |
| Explorer.Processes | 10052 | 6956 | 783 | 15157 | 5 | 276 | 104 | 62 |
| Map | 9401 | 5521 | 1171 | 16062 | 2 | 171 | 147 | 16 |
| AgentGraph | 8720 | 4396 | 2237 | 19679 | 2 | 194 | 298 | 25 |
| Arena | 7974 | 4827 | 809 | 22560 | 2 | 112 | 91 | 57 |
| BetterPaseoTasks | 7974 | 4515 | 1402 | 18257 | 2 | 94 | 194 | 48 |
| NewWorkspace | 6846 | 4022 | 768 | 14296 | 2 | 210 | 156 | 44 |
| Spydr | 6437 | 4076 | 734 | 20492 | 2 | 112 | 101 | 40 |
| Yolo | 6033 | 3443 | 583 | 13642 | 2 | 121 | 60 | 29 |
| BugReports | 5795 | 3092 | 698 | 12929 | 2 | 94 | 64 | 33 |
| Sweep | 5745 | 3320 | 547 | 11742 | 2 | 102 | 50 | 13 |
| Aliases | 5644 | 3330 | 551 | 11707 | 2 | 126 | 48 | 18 |
| Vibe | 5488 | 2476 | 1299 | 50056 | 0 | 0 | 85 | 18 |
| Sidebar | 5169 | 2646 | 400 | 17025 | 4 | 165 | 64 | 33 |
| Skills | 5125 | 2859 | 636 | 10383 | 2 | 81 | 60 | 30 |
| Subscriptions | 4747 | 2648 | 403 | 10372 | 2 | 96 | 38 | 19 |
| Home | 4614 | 2256 | 534 | 15534 | 4 | 156 | 80 | 43 |
| Browser | 4368 | 2527 | 378 | 10428 | 2 | 147 | 44 | 18 |
| ImportSessions | 4008 | 2205 | 312 | 9147 | 2 | 80 | 33 | 17 |
| Processes | 3860 | 2215 | 361 | 10577 | 2 | 70 | 43 | 19 |
| Terminal | 3613 | 1928 | 261 | 9213 | 2 | 137 | 30 | 15 |
| Statistics | 3262 | 1803 | 244 | 9899 | 2 | 78 | 31 | 15 |
| Schedules | 2939 | 1622 | 223 | 10538 | 2 | 59 | 36 | 19 |

### Release comparison

No scene reached a 90% reduction in both intervals. Count a CPU p50 improvement only when the slowest candidate run beats the fastest baseline run in time, instructions and cycles. For each metric also require the median reduction to exceed the larger of the two within-build ranges. Apply both checks to pass time independently. These checks use the unrounded samples. Statistics varies with background work and is excluded from the speedup counts.

- On the Radeon with retained GPU panes, 9 of 37 scenes passed the CPU check and 15 had lower pass times. Home went from 43 to 13 jobs and 120,584 to 22,320 ordinary upload bytes. Its CPU medians were 168, 159, 165 → 128, 117, 109 µs. The largest CPU reduction was about 36% on Explorer.Sortie. The largest pass reduction was about 11% on Liquid Glass. Vibe stayed at 123 µs per pass.
- With CPU shapes, 7 scenes passed the CPU check. Browser fell from 266 to 158 µs. Allocations fell in 35 scenes including Statistics. CPU shape folding still sends the meshes to the renderer. Pass times rose slightly in 17 scenes, often by less than a microsecond.
- The p95 budget still fails on some inputs. For example, Settings with GPU panes fell from 584 to 409 µs at p50 while p95 rose from 862 to 1,056 µs. Split's p99 rose from 598 to 1,152 µs. The first run set also showed higher CPU medians for Arena and Spydr. The longer repeat below has overlapping ranges for both.
- On the Sortie VMs, the four 37-scene CPU-shape runs took 161, 290, 393 and 403 seconds in ABAB order. The GPU-pane runs took 167, 272, 326 and 341 seconds. Both use software Vulkan. No scene showed a repeatable pass speedup there. All missed the 1 ms p95 budget. The tables include these results for work counts and diagnosis. Compare CPU preparation with caution given the drift and lack of hardware counters.


The tables rank scenes by A's CPU p50 within each mode. The host uses a Ryzen 9 9950X with a Radeon RX 7900 XTX and Mesa 26.3.3. The two four-vCPU Sortie VMs use llvmpipe with LLVM 20.1.2 and Mesa 25.2.8. Only compare builds on the same machine in the same mode.

| Renderer and input | Order | Peak RSS in KiB, A → B |
| --- | --- | --- |
| Radeon with retained GPU panes | ABABAB | 213812, 244644, 236840 → 213788, 229016, 240180 |
| Radeon with CPU shapes | ABABAB | 229268, 236108, 227632 → 213344, 241020, 227608 |
| Software Vulkan with CPU shapes | ABAB | 327052, 328236 → 327568, 331000 |
| Software Vulkan with retained GPU panes | ABAB | 330808, 326884 → 327224, 331284 |

### Radeon with retained GPU panes

CPU and pass times are separate. Instructions and cycles cover each frame through submit.

| Scene | CPU µs | Pass µs | Instructions | Cycles | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Settings | 584/862/1592 → 409/1056/1604 | 45/46/47 → 45/46/46 | 3051847 → 2072188 | 2770315 → 1895743 | 410648 → 209128 | 1127 → 886 |
| Diff | 489/1204/1826 → 377/636/1157 | 97/98/98 → 97/98/98 | 2161038 → 1805057 | 2291971 → 1841181 | 309380 → 146200 | 858 → 756 |
| LiquidGlass | 392/800/938 → 274/434/774 | 50/51/51 → 45/46/46 | 1389048 → 1074803 | 1757059 → 1267544 | 252216 → 101720 | 660 → 569 |
| VistaAero | 365/735/894 → 300/798/1588 | 52/53/54 → 47/48/48 | 1366434 → 1057570 | 1682934 → 1369677 | 230000 → 84624 | 653 → 563 |
| BetterPaseoTasks | 348/758/1198 → 354/529/1179 | 36/37/37 → 36/37/37 | 1716462 → 1716920 | 1610898 → 1726395 | 245984 → 245984 | 792 → 792 |
| Split | 344/508/598 → 235/614/1152 | 44/45/46 → 42/44/44 | 1290901 → 994147 | 1575372 → 1117186 | 156492 → 32160 | 603 → 512 |
| Explorer.Board | 326/1041/1868 → 245/507/1336 | 37/39/39 → 35/36/37 | 1195453 → 888595 | 1516897 → 1130803 | 188996 → 51208 | 556 → 465 |
| Skills | 324/608/878 → 360/890/1482 | 34/35/36 → 34/35/36 | 1482999 → 1478728 | 1512927 → 1571192 | 257232 → 257232 | 589 → 589 |
| Explorer.Processes | 311/500/769 → 214/427/1265 | 37/39/39 → 35/37/37 | 1195451 → 887287 | 1401881 → 1010271 | 188892 → 51208 | 557 → 466 |
| Explorer.Changes | 310/543/989 → 251/472/1274 | 37/39/39 → 35/37/37 | 1213344 → 891168 | 1416357 → 1118623 | 199356 → 51208 | 560 → 465 |
| Explorer.Tasks | 308/487/975 → 251/733/1275 | 37/38/39 → 34/36/36 | 1187970 → 848818 | 1431571 → 1096112 | 211204 → 51208 | 535 → 440 |
| Explorer.Cua | 307/533/669 → 221/429/680 | 36/39/39 → 35/37/37 | 1203944 → 891521 | 1405316 → 1013708 | 186604 → 51208 | 558 → 465 |
| Conversation | 306/610/1084 → 230/554/1345 | 43/44/45 → 41/42/43 | 1199849 → 903480 | 1449461 → 998282 | 195276 → 70488 | 543 → 454 |
| Explorer.Files | 300/516/1079 → 248/434/546 | 37/39/39 → 35/37/37 | 1220192 → 891709 | 1381449 → 1132895 | 206604 → 51208 | 562 → 465 |
| Explorer.Subagents | 296/462/834 → 235/708/1280 | 36/38/39 → 34/36/37 | 1165626 → 847967 | 1368418 → 1066681 | 196932 → 51208 | 530 → 440 |
| NewWorkspace | 295/947/1257 → 233/667/1040 | 41/42/42 → 41/42/42 | 1089175 → 1089822 | 1292147 → 1061695 | 108820 → 108820 | 532 → 532 |
| Explorer.Sortie | 294/736/1160 → 189/404/643 | 37/38/39 → 34/36/36 | 1152356 → 847066 | 1381801 → 881904 | 193916 → 51208 | 526 → 440 |
| Explorer.Memory | 292/713/1540 → 229/411/698 | 36/38/39 → 34/36/36 | 1167251 → 848338 | 1330553 → 1024335 | 198700 → 51208 | 530 → 440 |
| Explorer.Disk | 289/530/886 → 221/610/1012 | 36/38/39 → 35/37/37 | 1195853 → 888133 | 1371866 → 1018861 | 188892 → 51208 | 557 → 466 |
| Spydr | 287/378/762 → 312/566/723 | 40/41/41 → 40/41/41 | 1295362 → 1295679 | 1252184 → 1472982 | 146092 → 146092 | 646 → 646 |
| Arena | 250/418/829 → 285/669/1532 | 38/39/39 → 38/39/39 | 1176219 → 1176656 | 1157096 → 1327808 | 111272 → 111272 | 619 → 619 |
| Map | 233/533/990 → 247/586/1082 | 29/30/30 → 29/30/30 | 1208173 → 1205605 | 1083101 → 1148098 | 155344 → 155344 | 383 → 383 |
| Yolo | 210/281/619 → 208/315/568 | 31/32/32 → 31/32/32 | 902861 → 902657 | 955267 → 931760 | 86932 → 86932 | 456 → 456 |
| Vibe | 205/464/1355 → 206/349/951 | 123/124/125 → 123/124/125 | 844678 → 847926 | 877362 → 915809 | 191932 → 191932 | 362 → 362 |
| Sidebar | 203/472/980 → 233/752/978 | 40/41/41 → 40/41/42 | 682333 → 673722 | 877063 → 954561 | 65552 → 58528 | 349 → 349 |
| Aliases | 193/514/745 → 200/430/812 | 29/30/30 → 29/30/30 | 736332 → 735719 | 866454 → 872775 | 68824 → 68824 | 369 → 369 |
| BugReports | 192/251/321 → 181/651/1010 | 30/30/31 → 30/31/31 | 839890 → 840209 | 873413 → 847829 | 96376 → 96376 | 403 → 403 |
| AgentGraph | 185/435/722 → 203/411/1098 | 36/37/37 → 36/37/37 | 888545 → 889072 | 823245 → 934325 | 125972 → 125972 | 350 → 350 |
| Processes | 181/452/944 → 159/249/686 | 28/29/29 → 28/29/29 | 630661 → 629634 | 783050 → 706190 | 55144 → 55144 | 338 → 338 |
| Browser | 179/243/455 → 168/268/824 | 28/29/30 → 28/29/29 | 663109 → 661561 | 810950 → 749686 | 62800 → 62800 | 334 → 334 |
| Subscriptions | 179/552/879 → 168/292/944 | 28/29/29 → 28/29/29 | 608954 → 609278 | 786527 → 734173 | 47784 → 47784 | 334 → 334 |
| Sweep | 174/389/594 → 167/518/1033 | 30/31/31 → 30/31/31 | 672512 → 673089 | 770615 → 734124 | 77584 → 77584 | 306 → 306 |
| Home | 165/592/1218 → 117/219/711 | 36/37/37 → 34/35/36 | 667587 → 438533 | 722577 → 499005 | 120584 → 22320 | 307 → 236 |
| Schedules | 154/580/1328 → 145/282/993 | 28/29/29 → 28/29/29 | 594906 → 593005 | 686317 → 658282 | 44248 → 44248 | 326 → 326 |
| Terminal | 149/274/755 → 134/198/244 | 28/28/29 → 28/29/29 | 493506 → 493958 | 636428 → 552904 | 34712 → 34712 | 277 → 277 |
| Statistics | 147/234/468 → 419/1422/2002 | 28/29/29 → 34/35/35 | 551612 → 2176776 | 648892 → 1942921 | 45112 → 169848 | 297 → 546 |
| ImportSessions | 144/271/448 → 152/287/927 | 28/28/29 → 28/28/29 | 570001 → 567494 | 650705 → 668091 | 44240 → 44240 | 309 → 309 |

### Radeon with CPU shapes

CPU and pass times are separate. Instructions and cycles cover each frame through submit.

| Scene | CPU µs | Pass µs | Instructions | Cycles | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Settings | 713/2120/3495 → 516/896/1405 | 47/48/48 → 46/48/48 | 3529026 → 2879910 | 3262746 → 2406161 | 518440 → 518440 | 1221 → 972 |
| Diff | 608/1530/2441 → 562/1387/2132 | 99/100/101 → 96/97/98 | 2900185 → 2430095 | 2920916 → 2578232 | 406916 → 406916 | 995 → 908 |
| Vibe | 524/1540/2412 → 495/770/1223 | 76/78/78 → 76/78/78 | 3609496 → 3607886 | 2527895 → 2412420 | 792940 → 792732 | 330 → 330 |
| Explorer.Disk | 456/1186/1608 → 337/915/1439 | 36/37/37 → 36/37/37 | 1805772 → 1450193 | 2102554 → 1551329 | 290340 → 290340 | 642 → 582 |
| LiquidGlass | 440/924/1625 → 390/753/1388 | 42/43/44 → 42/43/44 | 2146593 → 1747041 | 2097163 → 1800851 | 400764 → 400764 | 763 → 689 |
| Conversation | 423/1013/1291 → 333/772/1292 | 42/44/44 → 42/44/44 | 1851297 → 1492460 | 1920415 → 1591165 | 294164 → 294164 | 649 → 591 |
| Explorer.Changes | 419/882/1611 → 361/677/1184 | 36/37/37 → 36/37/37 | 1845851 → 1444909 | 1896819 → 1620492 | 300804 → 300804 | 650 → 581 |
| BetterPaseoTasks | 416/881/1409 → 383/633/1052 | 37/39/39 → 38/39/40 | 2172984 → 1903493 | 1956157 → 1796564 | 351064 → 351064 | 882 → 834 |
| Explorer.Files | 412/823/1108 → 338/776/1418 | 36/37/38 → 36/37/37 | 1870192 → 1450415 | 1864510 → 1588011 | 308052 → 308052 | 654 → 583 |
| VistaAero | 410/596/976 → 407/1017/1517 | 42/43/44 → 42/44/45 | 2094381 → 1705999 | 1963663 → 1855652 | 361452 → 361452 | 756 → 684 |
| Spydr | 401/1284/1878 → 343/724/1445 | 41/43/43 → 42/43/43 | 1751917 → 1484677 | 1854633 → 1535374 | 251172 → 251172 | 737 → 689 |
| Explorer.Memory | 398/1049/1444 → 323/540/1281 | 36/37/38 → 36/37/37 | 1818314 → 1461980 | 1776897 → 1547261 | 297588 → 297588 | 634 → 574 |
| Explorer.Tasks | 393/894/1412 → 328/819/1195 | 36/37/38 → 36/37/38 | 1867254 → 1441523 | 1851788 → 1511003 | 310092 → 310092 | 646 → 570 |
| Split | 392/689/1374 → 415/627/1020 | 44/45/45 → 44/45/45 | 2163735 → 1807534 | 1895094 → 1998398 | 315188 → 315188 | 835 → 777 |
| Explorer.Board | 392/604/1054 → 331/565/802 | 36/37/38 → 36/37/37 | 1808243 → 1450393 | 1806478 → 1530134 | 290444 → 290444 | 641 → 581 |
| Skills | 392/1204/1809 → 341/1100/1840 | 36/37/37 → 36/38/38 | 1932387 → 1663625 | 1874612 → 1662482 | 362312 → 362312 | 679 → 631 |
| Explorer.Processes | 391/1095/2760 → 327/706/1178 | 36/37/37 → 36/37/37 | 1805660 → 1450861 | 1802831 → 1554255 | 290340 → 290340 | 642 → 582 |
| Explorer.Subagents | 387/753/1417 → 328/741/1039 | 36/37/38 → 36/37/37 | 1816572 → 1459886 | 1789769 → 1530145 | 295820 → 295820 | 634 → 574 |
| Explorer.Cua | 386/594/1178 → 346/827/1128 | 36/37/37 → 36/37/37 | 1807982 → 1453810 | 1823059 → 1638558 | 288052 → 288052 | 649 → 589 |
| Arena | 371/688/1105 → 297/544/923 | 39/41/41 → 40/41/41 | 1628521 → 1359739 | 1702331 → 1401545 | 216352 → 216352 | 707 → 660 |
| Explorer.Sortie | 355/650/1138 → 349/816/1196 | 36/37/37 → 36/37/37 | 1798068 → 1444008 | 1715567 → 1631532 | 292804 → 292804 | 628 → 568 |
| Map | 338/727/1049 → 262/565/680 | 31/31/32 → 31/32/32 | 1660518 → 1386198 | 1580678 → 1206055 | 260424 → 260424 | 474 → 426 |
| NewWorkspace | 317/800/1262 → 300/828/1422 | 42/44/44 → 43/44/44 | 1554635 → 1276851 | 1470635 → 1413096 | 216612 → 216612 | 624 → 574 |
| Statistics | 275/1226/3624 → 159/300/552 | 29/36/36 → 29/29/31 | 1008555 → 737088 | 1208642 → 733586 | 150192 → 150192 | 633 → 341 |
| Browser | 266/800/1716 → 158/284/960 | 30/32/32 → 30/31/32 | 1127664 → 860000 | 1239052 → 722467 | 170592 → 170592 | 425 → 384 |
| BugReports | 254/554/1415 → 237/410/703 | 31/32/32 → 31/33/33 | 1293709 → 1021632 | 1185840 → 1102023 | 201456 → 201456 | 493 → 444 |
| Yolo | 251/757/1113 → 239/492/767 | 32/34/34 → 32/34/34 | 1355445 → 1084881 | 1185565 → 1147669 | 192012 → 192012 | 547 → 499 |
| Schedules | 243/885/1656 → 176/469/846 | 29/30/31 → 29/31/31 | 1043559 → 773076 | 1092225 → 807052 | 149328 → 149328 | 416 → 368 |
| AgentGraph | 241/345/432 → 212/373/605 | 37/39/39 → 38/38/39 | 1336963 → 1069399 | 1166162 → 987629 | 231052 → 231052 | 440 → 392 |
| Aliases | 238/535/1286 → 220/361/826 | 31/32/32 → 31/32/32 | 1186756 → 914702 | 1115427 → 995201 | 173904 → 173904 | 460 → 412 |
| Sweep | 238/561/1126 → 212/556/695 | 31/33/33 → 31/33/33 | 1123178 → 850558 | 1119738 → 930012 | 182664 → 182664 | 399 → 351 |
| Processes | 235/710/1104 → 190/438/797 | 29/30/31 → 30/31/31 | 1082595 → 810313 | 1030986 → 821138 | 160224 → 160224 | 428 → 380 |
| Sidebar | 219/752/1013 → 247/765/1540 | 35/37/37 → 35/36/37 | 963910 → 940800 | 995318 → 1009802 | 131128 → 131128 | 378 → 379 |
| Subscriptions | 218/365/637 → 205/596/1019 | 29/30/30 → 29/30/31 | 1059582 → 787903 | 915139 → 931655 | 152864 → 152864 | 424 → 376 |
| ImportSessions | 205/515/1760 → 188/545/1074 | 29/30/30 → 29/30/31 | 1018504 → 748092 | 924694 → 833922 | 149320 → 149320 | 400 → 352 |
| Terminal | 200/680/983 → 141/304/442 | 29/31/31 → 29/30/31 | 963792 → 686482 | 926924 → 640981 | 142504 → 142504 | 370 → 324 |
| Home | 187/288/501 → 156/204/606 | 35/37/37 → 36/37/37 | 893832 → 625378 | 836301 → 702517 | 125704 → 125704 | 333 → 288 |

### Software Vulkan with CPU shapes

Both stages run on the CPU. Pass time is the software rasterizer's Vulkan interval. Layout and tessellation are part of CPU time.

| Scene | CPU µs | Pass µs | Layout µs | Tessellation µs | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Settings | 3705/6390/7622 → 3157/7320/20764 | 47296/62034/70959 → 62553/93797/107244 | 1918 → 1607 | 913 → 683 | 518440 → 518440 | 1226 → 977 |
| Diff | 3434/6418/12064 → 3062/8449/13224 | 79220/109637/122920 → 92001/133434/148760 | 1686 → 1534 | 833 → 621 | 406916 → 406916 | 995 → 911 |
| AgentGraph | 3361/6152/9472 → 3368/8655/13766 | 70385/100497/108864 → 98120/137417/156167 | 1765 → 1826 | 778 → 696 | 915564 → 920588 | 542 → 496 |
| Split | 2739/6268/8366 → 2527/3406/7284 | 45211/64455/73811 → 52220/76916/90013 | 1407 → 1337 | 584 → 457 | 315188 → 315188 | 840 → 778 |
| LiquidGlass | 2593/6322/11855 → 2305/4256/8680 | 43436/69408/82773 → 51591/73135/81134 | 1279 → 1172 | 581 → 454 | 400764 → 400764 | 768 → 694 |
| VistaAero | 2552/6875/17329 → 2296/8307/16431 | 41491/74116/84594 → 59454/97931/117624 | 1287 → 1199 | 571 → 436 | 361452 → 361452 | 761 → 689 |
| Explorer.Subagents | 2530/6081/7831 → 2203/7045/10939 | 40312/57539/60877 → 40917/63135/72356 | 1283 → 1106 | 506 → 381 | 295820 → 295820 | 636 → 579 |
| Spydr | 2520/3313/6696 → 2413/5216/7831 | 44791/72872/92959 → 61218/91150/102685 | 1393 → 1350 | 465 → 371 | 302972 → 302972 | 873 → 825 |
| BetterPaseoTasks | 2489/3702/7512 → 2451/4983/9262 | 38673/53204/86691 → 51778/76183/85033 | 1250 → 1302 | 566 → 474 | 351064 → 351064 | 885 → 839 |
| Conversation | 2483/5582/11183 → 2120/6405/12406 | 43390/57306/68266 → 48112/75300/85103 | 1256 → 1091 | 518 → 381 | 294164 → 294164 | 654 → 596 |
| Explorer.Tasks | 2464/3386/7036 → 2181/6653/12369 | 43287/61337/67079 → 48419/77302/92296 | 1216 → 1127 | 516 → 368 | 310092 → 310092 | 648 → 575 |
| Vibe | 2450/3871/6701 → 2592/6119/10359 | 100466/149148/157854 → 116366/164545/179310 | 1410 → 1505 | 421 → 453 | 663824 → 664552 | 330 → 330 |
| Explorer.Board | 2427/5572/8938 → 2101/5960/8768 | 39383/58967/75574 → 41126/56981/64704 | 1251 → 1096 | 496 → 361 | 290444 → 290444 | 642 → 581 |
| Explorer.Processes | 2409/5165/11818 → 2268/5663/10937 | 37768/62551/74105 → 42097/65855/76270 | 1241 → 1191 | 480 → 380 | 290340 → 290340 | 642 → 582 |
| Explorer.Changes | 2390/3655/7228 → 2062/4177/7142 | 35727/52086/61863 → 40399/52852/64839 | 1207 → 1078 | 488 → 345 | 300804 → 300804 | 650 → 581 |
| Explorer.Memory | 2385/3572/7050 → 2211/4592/10567 | 37397/51346/72465 → 44262/71902/88260 | 1225 → 1133 | 501 → 390 | 297588 → 297588 | 637 → 578 |
| Explorer.Files | 2377/4172/8788 → 2230/2819/10115 | 39052/54684/57551 → 50670/82953/91863 | 1207 → 1191 | 494 → 383 | 308052 → 308052 | 655 → 583 |
| Explorer.Cua | 2350/4814/8320 → 2168/3759/7261 | 37722/52212/65388 → 42612/60071/71630 | 1199 → 1131 | 470 → 372 | 288052 → 288052 | 649 → 589 |
| Explorer.Disk | 2348/2927/6403 → 2087/5302/7855 | 39522/56424/67807 → 36944/51163/66108 | 1181 → 1085 | 474 → 361 | 290340 → 290340 | 642 → 582 |
| Explorer.Sortie | 2293/4128/5981 → 2231/3602/7820 | 40663/57254/64213 → 39024/56576/62021 | 1171 → 1148 | 469 → 375 | 292804 → 292804 | 631 → 573 |
| NewWorkspace | 2194/5255/8207 → 2076/4418/13369 | 48294/74431/79687 → 53379/81682/93202 | 1190 → 1198 | 387 → 284 | 211892 → 211892 | 601 → 552 |
| Arena | 2134/4758/9612 → 2120/4429/15381 | 40573/62645/76787 → 67387/100781/117023 | 1154 → 1194 | 371 → 278 | 216352 → 216352 | 712 → 661 |
| Map | 2059/2809/4934 → 1871/9936/20984 | 27465/39523/42797 → 53191/76181/79965 | 1078 → 1004 | 438 → 322 | 260424 → 260424 | 477 → 431 |
| Processes | 1932/2898/8579 → 1514/4110/11486 | 30910/42372/48402 → 50416/84856/95936 | 1011 → 827 | 350 → 207 | 160224 → 160224 | 431 → 385 |
| Skills | 1859/4088/10571 → 1854/5456/10562 | 30493/51049/62925 → 51290/86849/106512 | 975 → 986 | 355 → 265 | 196976 → 196976 | 504 → 457 |
| Yolo | 1837/3298/8227 → 1808/3784/9896 | 28479/44894/56430 → 44627/66606/75373 | 940 → 977 | 360 → 271 | 192012 → 192012 | 550 → 504 |
| BugReports | 1831/4103/6926 → 1787/2657/8454 | 32656/49978/62787 → 47021/76441/84094 | 895 → 934 | 376 → 272 | 201456 → 201456 | 496 → 447 |
| Aliases | 1811/6262/12197 → 1762/2407/9113 | 31287/47013/54024 → 41576/62362/80254 | 950 → 989 | 319 → 237 | 173904 → 173904 | 463 → 417 |
| Browser | 1803/5566/13704 → 1634/3821/9598 | 30708/41380/45197 → 39571/60210/64689 | 948 → 893 | 329 → 224 | 170592 → 170592 | 428 → 384 |
| Subscriptions | 1692/2256/4105 → 1579/1958/9584 | 26766/35956/39181 → 42897/69572/75112 | 853 → 858 | 299 → 211 | 152864 → 152864 | 427 → 381 |
| Sweep | 1692/2793/5633 → 1559/2335/6010 | 27491/34849/39493 → 42156/67536/90913 | 847 → 849 | 338 → 230 | 182664 → 182664 | 402 → 354 |
| Statistics | 1690/2889/4096 → 1448/1931/5085 | 27258/48657/64100 → 37743/66797/80782 | 868 → 792 | 302 → 183 | 148528 → 148528 | 394 → 348 |
| ImportSessions | 1634/2429/6241 → 1449/1831/2366 | 26618/42210/49775 → 37782/58018/66214 | 815 → 782 | 305 → 189 | 149320 → 149320 | 403 → 357 |
| Schedules | 1628/2204/5732 → 1604/2167/6118 | 27108/39531/44970 → 37308/48678/57448 | 837 → 875 | 294 → 207 | 149328 → 149328 | 419 → 373 |
| Terminal | 1590/1953/2260 → 1398/3735/9730 | 27217/40205/53392 → 40437/59044/67928 | 819 → 728 | 284 → 171 | 142504 → 142504 | 373 → 329 |
| Home | 1528/1725/3843 → 1261/1898/3936 | 32842/44683/51206 → 38090/57586/77286 | 764 → 654 | 262 → 145 | 125704 → 125704 | 333 → 288 |
| Sidebar | 1513/2202/5186 → 1544/2886/6283 | 31902/45079/47741 → 44674/67612/76214 | 766 → 785 | 250 → 246 | 131128 → 131128 | 366 → 371 |

### Software Vulkan with retained GPU panes

Both stages run on the CPU. Pass time is the software rasterizer's Vulkan interval. Layout and tessellation are part of CPU time.

| Scene | CPU µs | Pass µs | Layout µs | Tessellation µs | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Settings | 2566/5756/7494 → 2235/6460/10203 | 41484/57779/65832 → 51598/74107/86069 | 1438 → 1296 | 536 → 335 | 410648 → 209128 | 1132 → 891 |
| Diff | 2369/4697/8874 → 2145/3838/8018 | 64402/82998/93046 → 76890/105888/135499 | 1303 → 1300 | 410 → 281 | 309380 → 146200 | 863 → 761 |
| LiquidGlass | 2046/3075/7926 → 1717/3817/10225 | 44817/60472/71077 → 53323/77289/95240 | 1253 → 1192 | 234 → 108 | 252216 → 82072 | 665 → 574 |
| VistaAero | 1995/4593/6945 → 1671/3414/10014 | 45517/61749/68731 → 56965/87803/110738 | 1226 → 1149 | 221 → 101 | 230000 → 84624 | 658 → 568 |
| BetterPaseoTasks | 1959/4434/6443 → 1872/5495/11099 | 33694/54342/63783 → 51604/78220/97194 | 1106 → 1083 | 326 → 313 | 245984 → 245984 | 795 → 797 |
| Spydr | 1823/2473/6822 → 1883/7491/13937 | 42782/59268/69372 → 57851/95610/116649 | 1097 → 1129 | 229 → 240 | 197892 → 197892 | 781 → 783 |
| Split | 1801/4141/9430 → 1730/4568/10417 | 38394/54769/59242 → 44942/67794/78968 | 1089 → 1210 | 169 → 68 | 156492 → 32160 | 603 → 512 |
| Explorer.Changes | 1787/4376/6591 → 1489/4183/7387 | 34900/48427/51421 → 37173/57102/60585 | 1035 → 979 | 197 → 74 | 199356 → 51208 | 560 → 465 |
| AgentGraph | 1771/4055/6692 → 1843/4945/12552 | 65359/95000/99536 → 94689/125444/145273 | 950 → 969 | 317 → 347 | 289864 → 302284 | 436 → 438 |
| Explorer.Files | 1768/3934/8274 → 1495/3076/5241 | 35830/52964/58532 → 36925/55975/66028 | 1034 → 981 | 202 → 76 | 206604 → 51208 | 562 → 465 |
| Explorer.Board | 1768/3752/5773 → 1550/3375/6068 | 33612/46661/55868 → 39762/60657/66517 | 1022 → 1012 | 192 → 77 | 188996 → 51208 | 556 → 465 |
| Explorer.Processes | 1737/3711/5531 → 1488/3057/6425 | 32644/45177/57403 → 40578/59942/70296 | 1001 → 967 | 187 → 75 | 188892 → 51208 | 557 → 466 |
| Explorer.Cua | 1721/2492/9629 → 1512/4314/7399 | 35336/48717/56461 → 42641/63366/68850 | 995 → 974 | 188 → 76 | 186604 → 51208 | 558 → 465 |
| Explorer.Sortie | 1711/6295/9758 → 1474/3502/6431 | 38555/59611/68370 → 41190/59281/67146 | 994 → 966 | 185 → 76 | 193916 → 51208 | 529 → 445 |
| Explorer.Tasks | 1702/2172/4782 → 1493/6638/14600 | 33619/44314/49697 → 41365/63674/77823 | 980 → 957 | 195 → 76 | 211204 → 51208 | 528 → 442 |
| Explorer.Memory | 1697/3447/7692 → 1469/3758/5438 | 35583/56347/59653 → 42717/63491/81901 | 974 → 970 | 193 → 75 | 198700 → 51208 | 533 → 445 |
| Explorer.Disk | 1677/4010/7160 → 1473/3086/6846 | 34008/50373/59034 → 42511/62025/78245 | 964 → 960 | 184 → 73 | 188892 → 51208 | 557 → 466 |
| Conversation | 1677/3656/7060 → 1502/3710/6197 | 35200/47565/58852 → 39888/61122/68664 | 952 → 954 | 189 → 90 | 195276 → 70488 | 548 → 459 |
| Explorer.Subagents | 1668/3580/6777 → 1465/4180/7731 | 32125/42095/47832 → 39066/58510/74878 | 987 → 961 | 140 → 79 | 124070 → 51208 | 522 → 445 |
| Arena | 1611/2971/7154 → 1681/5917/10582 | 33320/46930/50422 → 46443/69768/79337 | 973 → 1008 | 156 → 165 | 111272 → 111272 | 619 → 622 |
| Map | 1587/2811/8612 → 1543/4265/6956 | 28591/43401/52320 → 32180/52041/76248 | 923 → 905 | 241 → 226 | 155344 → 155344 | 386 → 388 |
| NewWorkspace | 1583/4255/8368 → 1497/3053/7606 | 30978/44062/50394 → 43539/66097/75868 | 964 → 910 | 169 → 161 | 104100 → 104100 | 510 → 510 |
| Yolo | 1377/3302/4330 → 1381/2845/6839 | 36790/57561/65981 → 40562/64608/75762 | 803 → 804 | 148 → 144 | 86932 → 86932 | 461 → 461 |
| Skills | 1373/3430/4729 → 1338/2478/5742 | 22813/36126/39639 → 33776/53736/66901 | 796 → 780 | 153 → 145 | 91896 → 91896 | 409 → 414 |
| BugReports | 1370/6167/9017 → 1297/2904/7491 | 31478/48322/55049 → 36114/60070/75719 | 763 → 732 | 156 → 148 | 96376 → 96376 | 406 → 408 |
| Aliases | 1317/2338/5661 → 1284/2259/5964 | 29537/50132/56702 → 41522/74243/88914 | 807 → 787 | 120 → 116 | 68824 → 68824 | 374 → 374 |
| Sweep | 1250/3803/7541 → 1234/5687/16952 | 31384/45957/57677 → 37754/62452/75652 | 721 → 712 | 128 → 125 | 77584 → 77584 | 309 → 311 |
| Processes | 1185/2467/6604 → 1230/2629/7881 | 25318/36560/42943 → 34225/51861/59269 | 700 → 712 | 106 → 104 | 55144 → 55144 | 341 → 343 |
| Subscriptions | 1182/3124/11396 → 1137/3241/8211 | 28413/49448/61202 → 33074/54901/81870 | 688 → 670 | 96 → 93 | 47784 → 47784 | 337 → 339 |
| Browser | 1174/2984/6503 → 1198/2551/4680 | 25484/35609/43284 → 34282/55763/59724 | 706 → 718 | 105 → 104 | 62800 → 62800 | 337 → 337 |
| Vibe | 1164/2108/3928 → 1163/2750/4014 | 97257/133983/164997 → 117432/157140/176993 | 552 → 555 | 220 → 209 | 191932 → 191932 | 362 → 362 |
| Schedules | 1155/2282/4906 → 1164/2040/11913 | 26588/41254/56253 → 38471/61155/70022 | 681 → 685 | 90 → 87 | 44248 → 44248 | 329 → 329 |
| ImportSessions | 1142/2584/4219 → 1136/1996/7442 | 28240/45016/50658 → 34538/57779/65552 | 670 → 671 | 89 → 87 | 44240 → 44240 | 314 → 314 |
| Sidebar | 1101/2096/5712 → 1226/2312/3755 | 28674/40484/51686 → 31604/49184/55897 | 595 → 667 | 75 → 89 | 43936 → 58528 | 335 → 344 |
| Statistics | 1062/1414/2250 → 1134/2115/4646 | 24471/35833/43086 → 33991/58348/70104 | 622 → 674 | 81 → 82 | 43448 → 43448 | 302 → 304 |
| Home | 1028/1192/1952 → 938/1853/4574 | 27037/36280/39675 → 28509/45612/50051 | 528 → 556 | 128 → 55 | 120584 → 22320 | 307 → 236 |
| Terminal | 988/1332/5901 → 1036/2037/8874 | 20861/34552/40163 → 28246/44972/58365 | 579 → 603 | 71 → 72 | 34712 → 34712 | 280 → 280 |

### Repeat measurements on the Radeon

With GPU panes and 360 measured frames per scene, ABABAB, Arena's CPU medians were 299, 228, 280 → 285, 310, 277 µs. Spydr's were 357, 257, 295 → 321, 306, 312 µs. Peak RSS in KiB was 214,252, 220,876, 219,096 → 217,768, 214,176, 201,296.

| Scene | CPU µs | Pass µs | Instructions | Cycles | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Settings | 600/1130/1918 → 461/1065/1846 | 45/46/46 → 45/46/47 | 3048876 → 2073247 | 2840114 → 2078300 | 410648 → 209128 | 1127 → 886 |
| Statistics | 378/733/1764 → 414/941/1433 | 34/34/35 → 34/34/35 | 2176997 → 2176291 | 1801162 → 1949284 | 169848 → 169848 | 546 → 546 |
| Spydr | 295/423/770 → 312/628/1422 | 40/48/49 → 40/48/48 | 1296822 → 1297256 | 1390872 → 1451822 | 146092 → 146092 | 646 → 646 |
| Arena | 280/630/1141 → 285/688/1385 | 38/39/39 → 38/39/39 | 1184158 → 1185386 | 1292873 → 1315265 | 111480 → 111480 | 629 → 629 |
| Vibe | 199/504/1006 → 206/543/951 | 123/124/125 → 123/124/125 | 846136 → 848266 | 903258 → 939111 | 191932 → 191932 | 362 → 362 |
| Home | 148/248/794 → 128/450/893 | 36/36/37 → 34/34/36 | 667015 → 438579 | 668488 → 556325 | 120584 → 22320 | 307 → 236 |

Statistics changed content while the worker was finishing. At 120 frames, some GPU runs had 31 shapes at p50 and others had 565. The 2,400-frame repeat below uses ABABAB for each mode. With GPU panes, mesh bytes agreed across all six runs. With CPU shapes, one baseline still had 150,192 bytes instead of 275,136. Neither mode supports a speedup claim. Peak RSS in KiB was 128,444, 125,584, 124,500 → 121,940, 124,424, 126,880 with GPU panes and 113,620, 123,972, 125,240 → 126,980, 124,008, 112,468 with CPU shapes.

| Scene | CPU µs | Pass µs | Instructions | Cycles | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| GPU panes | 463/1361/2281 → 426/1367/2210 | 34/35/35 → 34/35/35 | 2178004 → 2178340 | 2162183 → 2001930 | 170056 → 170056 | 548 → 548 |
| CPU shapes | 462/998/1865 → 446/1010/1680 | 35/36/37 → 35/37/37 | 2628975 → 2360796 | 2226320 → 2116035 | 275136 → 275136 | 641 → 593 |

### Window and list checks

The window benchmark runs a disconnected 1,280 × 820 dark window on Xvfb with motion and VSync off. Hover lasts three seconds on Home, Settings, Agent Graph and Statistics and two seconds on the other pages. It follows a warmup or a view switch. ABAB, median p50/p95/p99 in µs. The wgpu drawing thread includes driver waits. The GL path draws on the UI thread. These figures come from the window hooks, separate from pass timestamps. Sample counts range from 8 to 93 frames on glow and 22 to 301 on wgpu. Short runs can report the maximum as p95 or p99. Treat these as diagnostics.

| Window | Scene | CPU frame µs | Drawing thread µs |
| --- | --- | ---: | ---: |
| glow | Home | 3451/17073/37101 → 3407/12482/20396 | n/a |
| glow | Settings | 15807/40155/59527 → 13197/35063/43823 | n/a |
| glow | AgentGraph | 9280/24949/34052 → 6451/18217/28397 | n/a |
| glow | Statistics | 5459/30870/43051 → 3306/18590/22075 | n/a |
| glow | Terminal | 3762/24875/44047 → 4402/33916/44978 | n/a |
| glow | Browser | 3826/12077/17039 → 4177/24872/33960 | n/a |
| glow | Processes | 6563/37778/64099 → 4081/40609/47990 | n/a |
| glow | Cleanup | 12898/40422/42717 → 4377/30658/36757 | n/a |
| glow | Arena | 11522/58888/63815 → 5580/29090/37157 | n/a |
| glow | Spydr | 11473/85669/85669 → 7317/29464/30641 | n/a |
| glow | Schedules | 4352/31679/41586 → 4149/16445/32331 | n/a |
| glow | BetterPaseoTasks | 4593/18689/24113 → 4315/36953/46926 | n/a |
| glow | NewWorkspace | 10117/23202/28176 → 8865/49335/50208 | n/a |
| glow | Skills | 5262/19373/45598 → 5449/14759/20286 | n/a |
| glow | Map | 4109/22977/30582 → 7531/24652/30957 | n/a |
| glow | Sweep | 3832/16497/24975 → 3830/17785/21918 | n/a |
| glow | ImportSessions | 3967/14317/21517 → 4890/17406/23236 | n/a |
| glow | BugReports | 7803/26267/36163 → 5418/15432/19877 | n/a |
| glow | Aliases | 8477/55796/56247 → 4313/16367/28457 | n/a |
| glow | Subscriptions | 7948/21660/30298 → 8190/44480/49763 | n/a |
| glow | Yolo | 4272/18241/29258 → 4764/15293/20422 | n/a |
| wgpu | Home | 6551/24176/38642 → 7658/25500/36553 | 643/6306/10909 → 575/7401/15864 |
| wgpu | Settings | 8676/29037/40160 → 9922/27522/40510 | 1047/6736/9551 → 873/7516/16466 |
| wgpu | AgentGraph | 14902/50456/82816 → 14992/58637/68987 | 78828/110299/122647 → 81734/111174/138204 |
| wgpu | Statistics | 7043/24666/32840 → 6555/25061/34715 | 644/4803/12523 → 616/7218/11880 |
| wgpu | Terminal | 6962/25309/30296 → 7728/23123/34016 | 618/5333/9667 → 641/5087/10249 |
| wgpu | Browser | 7088/27387/34641 → 6383/28097/40861 | 701/6064/14674 → 650/6531/11666 |
| wgpu | Processes | 6924/23184/33261 → 12723/33671/37011 | 620/6879/12843 → 764/13291/17619 |
| wgpu | Cleanup | 7366/24077/36184 → 7727/23038/34768 | 625/4245/8226 → 679/4779/10970 |
| wgpu | Arena | 6468/30876/40787 → 7650/25765/37948 | 664/9638/19039 → 701/5147/12557 |
| wgpu | Spydr | 10610/44089/52979 → 17366/61840/79302 | 54478/88723/104232 → 71052/97339/99170 |
| wgpu | Schedules | 6980/36621/49371 → 6981/41256/66050 | 670/54770/75851 → 727/53016/72394 |
| wgpu | BetterPaseoTasks | 7175/25591/35546 → 6177/25350/38572 | 599/7900/15526 → 538/3337/5015 |
| wgpu | NewWorkspace | 12850/53934/62776 → 15391/43303/64684 | 60903/89090/92331 → 53701/79389/80920 |
| wgpu | Skills | 7624/26379/40856 → 6947/29248/40814 | 639/24595/41046 → 661/6210/22637 |
| wgpu | Map | 7876/33488/39720 → 10146/39897/64849 | 665/43764/51070 → 1131/46703/61214 |
| wgpu | Sweep | 6456/25488/34559 → 7195/30951/63013 | 596/19082/29190 → 676/24654/49293 |
| wgpu | ImportSessions | 7499/23972/40722 → 6378/26857/37008 | 648/4271/9286 → 608/5386/10626 |
| wgpu | BugReports | 7290/25961/30661 → 7615/27233/36128 | 783/5012/36665 → 729/5293/8867 |
| wgpu | Aliases | 7056/26761/34496 → 9068/38892/46405 | 816/5102/10993 → 772/6079/16949 |
| wgpu | Subscriptions | 7174/28963/42478 → 6842/22080/36556 | 581/37410/57696 → 586/34586/40708 |
| wgpu | Yolo | 9093/31625/44500 → 8825/29842/43585 | 724/5893/9389 → 764/8025/15664 |

The scale check uses `--bench-scale` with each case set to the indicated input size on the Sortie software Vulkan VM, ABAB. Entries are CPU µs per operation / allocations per operation, A → B. This measures the calling thread before driver submission.

| Case | 100 | 1,000 | 10,000 |
| --- | ---: | ---: | ---: |
| frame.hover | 574 → 511 / 704 → 659 | 1300 → 1255 / 1318 → 1263 | 2543 → 3173 / 1299 → 1246 |
| frame.scroll | 709 → 710 / 863 → 819 | 1610 → 1528 / 1583 → 1537 | 3126 → 3439 / 1555 → 1499 |
| frame.sidebar | 433 → 397 / 565 → 565 | 461 → 435 / 619 → 618 | 449 → 452 / 645 → 645 |
| frame.board | 780 → 646 / 890 → 856 | 904 → 814 / 973 → 935 | 2562 → 2304 / 1001 → 967 |
| frame.import | 527 → 469 / 490 → 462 | 552 → 519 / 490 → 471 | 820 → 831 / 490 → 462 |

At 10,000 rows the two hover runs took 2,541 and 2,544 → 3,968 and 2,379 µs. Scrolling took 3,408 and 2,844 → 4,189 and 2,689 µs. The candidate is slower in one pair and faster in the other. Both builds still have input-size costs. These results do not establish visible-row complexity throughout the UI.

### Parity and rejected variants

The exactness check uses `--bench-digest` without disabling pane retention. It covers 1,345 frames. The release output has SHA-256 `d97eddf1fc58d4e1c158b54a5f2793a65a257559bdb598bc3da757820b00fe4c` on both builds.

All kept and fresh PNGs matched byte for byte across the two builds with identical configuration paths. The 14 cases are Home and Settings on each of wgpu dark, glow dark, wgpu Vista and wgpu Liquid Glass, plus Terminal, Schedules, Statistics, Agent Graph, Spydr and scrolled Settings on wgpu dark. Use `TPUI_SHOTS` with `TPUI_SCRIPT=warm=0.7,point.0.5.0.5=0.6,shot=8,view.Settings=0.8,point.0.5.0.5=0.6,shot=8`. The extra sequence uses `warm=0.8,point.0.92.0.15=0.7,view.Terminal=0.8,shot=7,view.Schedules=0.8,shot=7,view.Statistics=0.8,shot=7,view.AgentGraph=0.8,shot=7,view.Spydr=0.8,shot=7,view.Settings=0.8,notch.0.65.0.66=1.3,shot=7`.

The pane store sweeps every 64 passes. Each picture keeps at most one folded sequence, replayed only at its original clip and position. The existing picture match checks scale, atlas, tessellation options, shapes, child parts and geometry. The preview ID includes the UI scope and theme. Its key adds both coordinates. Partly visible previews and those with fractional physical sizes paint directly. A hidden panel checks the last invalidation pass for its pane. Replaying a parent can show its child rows without advancing their individual counters.

The tests check counts, triangles and pixels. In disposable builds, removing the options or part key check, hiding a replaced texture, uploading a single group twice, shrinking the rim inset, preventing preview reuse, zeroing the coordinate key, and missing a hidden invalidation each failed the corresponding test. The rim test compares a full draw with four scissors at 1×, 1.25× and 1.75×, for both materials and two clips. It requires the scissors to cover less than a third of the original area.

Rejected variants had observable differences.

- Folding CPU shapes for every consumer broke nine tests that read individual shapes. Only renderers opt into mesh replay. A 12-scene pilot on the earlier checkout measured Settings at 430/657/737 → 257/326/367 µs on the Radeon, with a 48/48/49 → 49/50/50 µs pass. The pilot lacked the hidden-panel fix.
- On `28f86da3`, treating nested rows as hidden panels changed the scrollbar in `chat.Full.Detailed 2`. Retaining a clipped Settings preview added 236 triangles in `view.Settings 4`. The scrolled window differed too. That build measured Settings at 422/584/637 → 314/426/732 µs and 410,648 → 209,128 mesh bytes on the Radeon. These measurements do not count as a speedup.

## Workspace picker

The [picker](../../native/tpui/src/ui/workspace_picker.rs) groups workspaces when the menu opens or the query, project data, workspace data or nesting changes. Scrolling visits the visible rows plus one extra row. The schedule trigger remembers the workspace for its current folder until the folder or workspace revision changes.

On a four-core Linux Sortie VM, the original Spydr menu laid out 128 choices per pass in about 1.05 ms in a warm debug build. The work-count test bounds layout to 11 rows in a 640 × 520 window with 154 workspaces.

With 128 project roots and 63 icons, ten icon misses took 43 to 48 µs scanning the roots and 1.79 to 1.86 µs checking ancestors from the closest first. Each of three alternating runs averaged 10,000 batches in an isolated Rust 1.101.0 probe compiled with `-O`. Neither measurement covers release frame time.

## Settings plugin list

The expanded card separates two fixed-height runs. Only cards intersecting the viewport and the expanded card register controls. The index rebuilds when the query, filter or plugin data changes.

On a four-core Linux Sortie VM, the previous list built 63 named controls for 16 daemon plugins and 1,055 for 512 on each Settings pass (700 × 1,600 AccessKit harness, ten debug passes averaging 2.52 and 32.97 ms). These timings cover the debug harness only. The [visible-card test](../../native/tpui/src/ui/plugin_settings.rs) bounds work with 512 plugins. The screenshot cache holds six textures of at most 1,600 × 1,000 pixels, with up to two decodes in flight.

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

On 2026-12-30, sampling process CPU time and wire counters once per second reduced CPU clock reads from 240 to 2 in a two-second test at 120 frames/s. Moving the clock read back before the sampling check produced 240 reads and failed the test. The Linux clock call alone cost 0.32/0.39/0.45 µs including timing overhead (100,000 calls). The window runs show no consistent speedup.

Sortie built A (`ee9ba9a`) and B (`9bff97b`) with Rust 1.101.0 and `cargo build --locked --profile bench-fast --features bench`. All 1,345 `--bench-digest` hashes matched. An earlier comparison across different Settings revisions differed on 10 frames and was discarded.

Linux X11, Mesa 26.3.3, Radeon RX 7900 XTX or Mesa software rendering, VSync off, disconnected window, `TPUI_SCRIPT=warm=1,hover=4`, `--size 1280x820`. FPS counts redraws during hover. Instructions and cycles are UI thread medians. Times are p50/p95/p99 in µs. UI time excludes display waits. Vulkan drawing time includes render thread waits. Gaps measure consecutive input hooks under 100 ms. Neither measures GPU execution directly.

| Renderer | Build | Frames | FPS | Instructions | Cycles | UI | Drawing | Gaps |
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

- **Wire (Legacy JSON → TP3):** full session `769→30` pkts (`377,452→7,842 B`); live `764→29` pkts; 3,638 B WAN frame `230 B` (Dict-Zstd) / `311` (Zstd) / `391` (LZ4); cold 180-entry timeline (57,676 B) `2,228` (Zstd) / `2,519` (DictDeflate) / `4,593 B` (LZ4); Dict-Zstd encode (4,125 B × 1K) `42.97 µs` (`node:zlib`) → `1.12 µs` (persistent `ZSTD_CCtx`/`ZSTD_CDict`); batched SQLite WAL flush (200 entries) `1,466.9 µs` / 1 txn (`7.33 µs`/entry).
- **Live cross-process test (`daemon_socket::tests::live_cross_process_memfd_shm_io_uring_and_zstd_e2e`, 0.01 s):** `tp3.sock` → `server_info` → `flushThenSendFds(SCM_RIGHTS)` → `memfd` + Tokio `AsyncFd` + multishot `io_uring` (`IORING_POLL_ADD_MULTI`) + zero-alloc `next_into()` + dict-Zstd (`libzstd` → `ruzstd::FrameDecoder`) + `DIFF_CHUNK (0x27)` / `QUEUE_UPDATE (0x28)` / `FS_FILE_UPDATE (0x29)` + `PING`/`PONG`.
- **Linux x86-64 PGO (`scripts/build-tpui-pgo.ts`, `bench-fast`, `perf stat tpui --bench`; ins / cyc / eframe / 120-agent / slide µs/f):** `BASE-1` `61,786,629,488 / 39,590,683,256 / 68.77 / 167.08 / 283.38`; `PGO-1` `55,974,070,929 / 26,484,830,987 / 81.29 / 118.43 / 128.75`; `BASE-2` `61,811,920,216 / 31,481,081,200 / 70.57 / 118.37 / 382.53`; `PGO-2` `56,071,961,335 / 27,811,744,682 / 61.38 / 94.83 / 152.94`.
- **macOS M4 Pro PGO (7-run med, 925/925 `--bench-digest` sha256 `ad2c9e1a...`, Base → PGO µs/f):** default retained/eframe/HUD `68.15/65.95/23.34 → 59.71/58.08/19.19`; 120-agent/Kanban `98.36/136.78 → 87.00/117.44`; cache-bypassed timeline `114.62→102.57`; slide still/moving `132.94/142.41 → 114.73/124.44`; pooled theme `187.24→163.60`.
- **`tp3_native.node` PGO+ThinLTO (`scripts/build-tp3-native.mjs`):** M4 Pro (`-mcpu=native`, 5 pairs, identical digests) `8,353.9→8,024.6 ms`; Linux Clang `-march=native` vs GCC `-O3` cyc `905.6/733.7→760.7/722.3M`, p50 `4.34/3.32→3.16/3.33 µs`. GCC PGO rejected (+1.8% ins, higher variance).
