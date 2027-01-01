# Performance

[Benchmark reports](#performance-document-set) hold comparisons and raw data; [measurement log](#measurement-log) indexes changes, conditions, and rejections.

[Docs](../README.md) · [Desktop](performance-hexu-ui.md) · [Daemon](performance-runtime.md) · [Benchmarks](benchmarks/)

## Performance Document Set

Run commands from the umbrella checkout with sibling component repositories unless a section specifies another directory. The measurement log records historical binary names, targets and flags from the measured revisions.

HTML files are interactive local reports; JSON files hold raw data.

- [hexu-ui frame budgets, scaling, flamegraphs](performance-hexu-ui.md): retained GPU panels, `N=1..100K`, Find, Markdown, skills ([report](benchmarks/hexu-ui-perf.html), [JSON](benchmarks/hexu-ui-perf.json), [render frames JSON](benchmarks/hexu-ui-render-frames.json), [flamegraphs](performance-hexu-ui.md#interactive-flamegraph-and-regression-index))
- Desktop measurements in JSON cover [interactions](benchmarks/hexu-ui-interactions.json), [render occlusion](benchmarks/hexu-ui-render-occlusion.json), [sub-millisecond frames and tabs](benchmarks/hexu-ui-sub1ms-and-tabs.json), and [conversation and workspace switching](benchmarks/hexu-ui-perf-log-tables.json).
- [Native Porffor runtime & subsystems](performance-runtime.md): vs Node, patches 24-26, PTY, `node:sqlite`, `deps/xterm` ([flamegraph](benchmarks/porffor-flamegraph.html), [primitive sweep](benchmarks/porffor-primitive-sweep.html), [PTY JSON](benchmarks/porffor-pty-bench.json))
- [Desktop pickers & web turn timing](../research/picker-performance.md) ([report](benchmarks/hexu-ui-pickers.html), [desktop check](benchmarks/hexu-ui-desktop-check.html), [profiles](benchmarks/picker-profiles/))
- [SQLite 3.55.0 vs libSQL vs Turso 0.8.4](../research/turso-vs-sqlite.md) ([report](benchmarks/turso-vs-sqlite.html), [JSON](benchmarks/turso-vs-sqlite.json))
- [Transcription benchmark](../research/transcription-benchmark.md) ([script](https://github.com/maci0/hexu-server/blob/main/scripts/stt-benchmark-lab.ts))

`bun scripts/perf-charts.ts` redraws SVGs from JSON: [frame time](../images/charts/perf-hexu-ui-frametime.svg), [scaling](../images/charts/perf-hexu-ui-scaling.svg), [speedups](../images/charts/perf-hexu-ui-speedups.svg), [runtime](../images/charts/perf-runtime-comparison.svg), [hexu-ui flamegraphs](../images/charts/perf-flamegraph-hexu-ui.svg), [Porffor flamegraph](../images/charts/perf-flamegraph-porffor.svg), [speech & storage](../images/charts/perf-speech-and-storage.svg); README charts ([light](../images/charts/perf-readme-light.svg), [dark](../images/charts/perf-readme-dark.svg)) use [performance-hexu-ui.md](performance-hexu-ui.md) medians.

## UI interaction benchmark

The [interaction suite](https://github.com/maci0/hexu-ui/blob/main/src/bench/interactions.rs) replays pointer and keyboard input at 1280 × 820 against a synthetic daemon. It asserts each destination in the sidebar, Explorer, lightbox, command palette and view-switching tour. The fixtures contain multiple workspaces and tabs, conversation history with two PNG previews, a file tree, diffs, Board posts, schedules, Spydr runs, a process snapshot and agent relationships.

Build and run from the repository root. Give each run a fresh state directory and keep the adapter, CPU affinity and round count fixed across builds.

```sh
cargo build --manifest-path ../hexu-ui/Cargo.toml --locked --release --features bench
bench_home=$(mktemp -d)
HEXU_HOME="$bench_home/hexu" XDG_CONFIG_HOME="$bench_home/config" \
  XDG_CACHE_HOME="$bench_home/cache" PASEO_HOME="$bench_home/paseo" HEXU_UI_FRAMES=120 \
  ../hexu-ui/target/release/hexu-ui --bench-interactions --bench-json > interactions.json
```

The human-readable table goes to stderr. Add `--bench-json` for the JSON summary and individual samples on stdout. `HEXU_UI_FRAMES` sets the number of rounds and defaults to 120. A rehearsal discovers the controls via accessibility bounds before sampling. Each round starts each route with a fresh app and reverses the cold and hover order every other round.

- CPU frame time spans input processing, layout, tessellation, upload and queue submission. JSON also includes calling-thread CPU time. Linux perf events count instructions and cycles on the calling thread. The allocation counter covers the process and can include concurrent worker activity.
- GPU time covers the render pass. Timestamp readback and device waits happen outside the CPU interval. Unsupported timestamp or performance counters appear as `n/a` in the table and `null` in JSON.
- Tour transitions include the pointer-down, pointer-up and next frame. `tour.overall` pools the frames of the tour. Report p50/p95/p99 and the maximum per-frame CPU time. Instructions, cycles and allocations in the table are per-frame medians.
- Each tab sample starts with the destination timeline and attachment bytes loaded. The inline Markdown image arrives through the synthetic daemon. The hover path advances the input clock to the 50 ms prefetch deadline, replays the response and waits for both previews before clicking. The cold path replays that response after first paint. The benchmark counts raster jobs queued and mock image requests through first paint. It reports ready dimensions for both sources and sums the absolute height change of their two rows between first paint and settled paint. Worker waits are outside the measured intervals.
- For comparison, run two release builds in alternating ABABAB order with matching settings. Keep each run's raw JSON. Compare the distributions and within-build spread before attributing a difference to a change.

### Linux release baseline

Three release runs on Linux with Rust 1.101.0, an AMD Ryzen 9 9950X and AMD Radeon RX 7900 XTX (RADV NAVI31) (Mesa 26.3.3-arch3.1). Each run uses 120 rounds pinned to logical CPUs 2,5,10,8. The time triples are p50/p95/p99. The measured implementation is `776edd74`, based on main at `0280e784`. Each cell is the median of the three runs except CPU max, which is the largest frame observed across the runs. GPU times measure the render pass. Windows and macOS are unchecked.

| Transition | Frames | CPU µs | CPU max µs | GPU µs | Instructions | Cycles | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `explorer.board` | 360 | 1153/3335/4099 | 48381 | 18/20/21 | 3802223 | 5775590 | 1955 |
| `explorer.changes` | 360 | 1043/2787/5427 | 38041 | 18/33/33 | 4693904 | 5118256 | 1843 |
| `explorer.diff` | 360 | 1299/3389/6095 | 44141 | 18/33/34 | 7043949 | 6444298 | 2353 |
| `explorer.diff_close` | 240 | 893/2258/3376 | 38586 | 16/46/46 | 4242960 | 4428878 | 1854 |
| `explorer.expand` | 360 | 1106/2901/4637 | 31339 | 18/18/19 | 2830129 | 5466766 | 1491 |
| `explorer.file` | 360 | 941/2246/5319 | 102294 | 18/18/19 | 3411034 | 4636189 | 1764 |
| `explorer.file_content` | 120 | 2138/4450/7772 | 33899 | 15/17/17 | 12533671 | 10537352 | 5478 |
| `explorer.files` | 360 | 864/2286/5596 | 22995 | 19/33/33 | 3530793 | 4267267 | 1994 |
| `explorer.post` | 360 | 1067/3230/5239 | 32065 | 21/21/22 | 4213018 | 5306389 | 2038 |
| `lightbox.close` | 120 | 750/2118/3226 | 10803 | 25/26/26 | 2695123 | 3585556 | 1442 |
| `lightbox.open` | 360 | 1188/3259/6938 | 31879 | 20/21/22 | 3741905 | 5758387 | 1875 |
| `palette.clear` | 120 | 1035/2832/7389 | 15423 | 28/28/29 | 3569368 | 5119946 | 1867 |
| `palette.destination` | 120 | 1443/3353/8359 | 23346 | 18/19/19 | 6831075 | 7370812 | 4313 |
| `palette.filter` | 120 | 1298/3276/5552 | 19173 | 26/26/26 | 5037705 | 6711804 | 3129 |
| `palette.filter_target` | 120 | 960/2462/4779 | 46430 | 26/27/27 | 3319279 | 4918717 | 2010 |
| `palette.highlight` | 120 | 1967/4183/9129 | 37167 | 28/28/28 | 9778385 | 10022815 | 5501 |
| `palette.jump` | 120 | 2455/5643/11901 | 34597 | 18/18/19 | 10557546 | 11712337 | 6681 |
| `palette.open` | 120 | 1882/4352/6103 | 28563 | 20/20/20 | 8796674 | 9513664 | 4847 |
| `sidebar.agent` | 360 | 770/2554/3680 | 48754 | 17/20/21 | 2815969 | 3830084 | 1400 |
| `sidebar.inbox` | 360 | 925/3477/4800 | 62639 | 17/20/20 | 2933915 | 4509727 | 1460 |
| `sidebar.workspace` | 360 | 1227/4435/6239 | 33200 | 17/20/20 | 3063954 | 6159936 | 1512 |
| `tab.cold.first_paint` | 120 | 2857/5447/9247 | 43671 | 17/17/17 | 6988182 | 12269137 | 4542 |
| `tab.cold.follow_up` | 600 | 363/1820/2835 | 60547 | 19/19/20 | 1232004 | 1765173 | 356 |
| `tab.cold.press` | 120 | 2857/5447/9247 | 43671 | 17/17/17 | 6988182 | 12269137 | 4542 |
| `tab.cold.release` | 120 | 1389/3926/6457 | 34717 | 20/20/20 | 3068151 | 5799479 | 1778 |
| `tab.hover.deadline` | 120 | 587/2022/3832 | 9965 | 16/17/17 | 2089917 | 2739158 | 569 |
| `tab.hover.enter` | 120 | 400/864/3637 | 58631 | 18/18/19 | 916254 | 1906931 | 485 |
| `tab.hover.first_paint` | 120 | 2696/5396/11049 | 95740 | 20/20/21 | 7714118 | 13225733 | 4979 |
| `tab.hover.follow_up` | 600 | 306/1460/2668 | 19000 | 18/19/19 | 543365 | 1405802 | 213 |
| `tab.hover.prepare` | 120 | 1282/3353/4542 | 94496 | 16/18/19 | 2823935 | 5652306 | 2006 |
| `tab.hover.press` | 120 | 2696/5396/11049 | 95740 | 20/20/21 | 7714118 | 13225733 | 4979 |
| `tab.hover.release` | 120 | 871/2128/4428 | 51433 | 20/21/21 | 2577541 | 4372042 | 1377 |
| `tab.hover.request` | 120 | 391/1157/1820 | 42152 | 16/17/17 | 634350 | 1776883 | 400 |
| `tools.expand` | 360 | 909/2598/4816 | 29578 | 19/20/20 | 3071012 | 4418811 | 2549 |
| `tools.schedules` | 360 | 663/2344/3652 | 87659 | 14/20/20 | 2604385 | 3196042 | 1395 |
| `tools.schedules_content` | 120 | 1933/4039/7104 | 63188 | 15/15/16 | 9578475 | 9268718 | 5125 |
| `tour.conversation_to_split` | 360 | 1038/7222/11030 | 111566 | 19/20/21 | 2661031 | 4707569 | 1422 |
| `tour.conversation_to_spydr` | 360 | 905/5087/12473 | 71856 | 17/20/20 | 2669786 | 4294964 | 1404 |
| `tour.graph_to_settings` | 360 | 889/14452/30258 | 103903 | 21/21/22 | 1823963 | 4198200 | 989 |
| `tour.overall` | 2520 | 1031/8114/15645 | 530741 | 18/21/21 | 2671473 | 4781114 | 1430 |
| `tour.resources_to_graph` | 360 | 1016/5035/10082 | 530741 | 17/18/18 | 3657260 | 4712456 | 1667 |
| `tour.settings_to_conversation` | 360 | 1409/4321/9399 | 52776 | 20/20/21 | 3790256 | 6631186 | 2475 |
| `tour.split_to_conversation` | 360 | 1056/3571/5658 | 164142 | 17/18/18 | 3001117 | 5066088 | 1641 |
| `tour.spydr_to_resources` | 360 | 732/10645/16760 | 110151 | 15/18/18 | 1938392 | 3568780 | 1074 |

Image work counts and layout deltas pool the three runs.

| First paint | Dimensions ready, min | Image requests, max | Decodes queued, max | Row height delta, p50/p95/p99/max pt |
| --- | ---: | ---: | ---: | ---: |
| `tab.cold.first_paint` | 0/2 | 1 | 1 | 80.0/80.0/108.0/108.0 |
| `tab.hover.first_paint` | 2/2 | 0 | 0 | 0.0/0.0/0.0/0.0 |

The shared host produced tour CPU p50 values of 2,484, 1,031 and 981 µs across the three runs. The median calling-thread CPU p50/p95/p99 is 960/5,190/8,973 µs. The image work counts and zero prefetched layout delta hold in all 360 pairs.

From `hexu-ui`, run `cargo test --locked -j 16 --features bench -- bench tab_prefetch`. The Linux test run reports 16 passed, 0 failed, 2 ignored and 2,605 filtered out. Bypassing hover prefetch in the test process trips the first-frame image readiness assertion.

### Interaction costs with targeted invalidation

The first 120-round run at `6a9698b7` plus the fixture repair in `1b2857f7` ranked hover first paint (2,863 µs), cold first paint (2,598), palette jump (2,578), file content (2,384), palette open (2,230), highlight (2,165) and schedule content (1,864) highest by whole-frame p50. The new Explorer request ID was missing in both halves of the fixture's file exchange, so the merged revision did not compile with `bench`. Both builds echo the ID and use the same benchmark inputs and assertions.

The tour's largest tails were Graph to Settings and Spydr to Resources at 12,726 and 8,683 µs p95. Their pointer-up frames alone took 26.69M and 19.44M instructions at p50. The input has 12 workspaces, 32 history items per conversation before previews, two images, 80 lines of Rust, 12 schedules, 36 processes and eight Spydr runs.

- File, Explorer, image and schedule replies mark their consumers. Obsolete file replies leave panes alone. A primary press to the right of the sidebar may use the preceding clean sidebar picture once, before dispatch to the rail or page. Releases and retries repaint. Palette navigation accepts redundant empty modifier events.
- Clipped theme cards keep their widget and layout. Drag readers share the press snapshot. The view comparison borrows the current selection.
- The graph worker samples grain and eddies once per point across six 680 × 512 maps and the small discs. It stops atlas generation when its owning view is destroyed. Switching away with the view still alive keeps the worker. Repeated app teardown in this suite magnifies the benefit of cancellation.

Use the [interaction benchmark](#ui-interaction-benchmark) build and environment above with `/usr/bin/time -v taskset -c 2,5,10,8 "$binary" --bench-interactions --bench-json`. A is `1b2857f7` and B is `f311515d` (subsequent changes affect only tests and docs). The fixture repair matches upstream `400dea10`. Both use Rust 1.101.0 on Linux with the same Ryzen 9 9950X, RX 7900 XTX and RADV Mesa 26.3.3-arch3.1 as the earlier baseline. Neither build has libghostty-vt. The six runs alternate ABABAB with fresh homes and 120 rounds apiece.

The table reports whole-frame CPU preparation through queue submission, with GPU pass time separate. Triples give p50/p95/p99 in µs. Arrows run from A to B. Each value is the median of three runs except max, the worst frame across three. The p50 delta uses unrounded times. Instructions and cycles count user space on the calling thread. Allocation counts cover the process. All three counters are per-frame medians. First paint and press can report the same frame. The tour total pools its steps.

**No transition reached a 99% latency cut.** Four of 44 rows had lower p50, four had lower p95 and eleven had lower p99. Only hover preparation separated the builds across all three runs at each percentile. Its p50 fell 56.8%, instructions 71.1%, cycles 58.2% and allocations 72.8%. Explorer expansion, conversation to split and Resources to Graph had lower p50 with overlapping ranges.

The other 40 rows had higher p50. Hover and cold first paint took 12.1% and 13.8% longer despite 7.0% and 7.8% fewer instructions. Palette jump rose 32.8% with nearly unchanged instructions. Tour p99 rose 27.1%. The shared host's one-minute load ranged from 23 to 40 at run boundaries. All six processes ran on the normal scheduler at nice -4. The spread precludes a general speedup claim.

All 360 hover samples per build had both dimensions ready at first paint, zero requests and decodes queued through first paint, and 0.0 pt row height change. On both cold paths, minimum readiness was 0/2, maximum requests and decodes were one each, and p50/p95/p99/max height changes were 80/108/108/108 pt.

| Transition | CPU µs A | CPU µs B | p50 Δ | Max µs | GPU µs | Instructions | Cycles | Allocations |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `explorer.board` | 1637/4095/6026 | 1659/4500/6039 | 1.3% | 8097 → 9641 | 18/20/21 → 18/20/21 | 3808597 → 3816958 | 8262069 → 8183797 | 1968 → 1966 |
| `explorer.changes` | 1486/3366/4834 | 1604/3736/4866 | 7.9% | 7544 → 8917 | 18/33/33 → 18/30/32 | 4704729 → 4713194 | 7425350 → 7809463 | 1841 → 1839 |
| `explorer.diff` | 1670/3900/5449 | 1866/4447/5254 | 11.7% | 9456 → 16726 | 18/34/34 → 18/34/34 | 7056120 → 7063253 | 8392383 → 8503542 | 2351 → 2349 |
| `explorer.diff_close` | 1309/3082/3588 | 1608/3425/4797 | 22.9% | 7698 → 6882 | 16/46/46 → 16/46/46 | 4205118 → 4200900 | 6689861 → 7839462 | 1850 → 1843 |
| `explorer.expand` | 1789/4572/6560 | 1703/5082/6472 | -4.8% | 14635 → 13856 | 17/19/19 → 17/18/19 | 6934678 → 5780477 | 9159917 → 8548266 | 2260 → 2139 |
| `explorer.file` | 1194/2586/3347 | 1354/2906/3898 | 13.4% | 9531 → 6576 | 18/18/19 → 16/18/19 | 3379465 → 3382808 | 6001370 → 6455794 | 1761 → 1768 |
| `explorer.file_content` | 2755/5661/9087 | 3220/5948/7912 | 16.9% | 19247 → 11223 | 15/17/18 → 15/16/16 | 12548841 → 12550010 | 13933120 → 15300396 | 5478 → 5475 |
| `explorer.files` | 1304/2694/3919 | 1377/3243/4514 | 5.6% | 5750 → 8524 | 19/33/33 → 16/33/33 | 3558057 → 3555955 | 6651817 → 6675358 | 1992 → 1990 |
| `explorer.post` | 1366/4219/5812 | 1390/4559/6681 | 1.7% | 7999 → 16416 | 16/21/21 → 16/19/20 | 4107556 → 3130237 | 6898342 → 6865247 | 2014 → 1433 |
| `lightbox.close` | 1039/2217/3174 | 1293/2554/3693 | 24.4% | 4553 → 5953 | 25/26/26 → 25/26/26 | 2703290 → 2700921 | 5184430 → 6096180 | 1434 → 1432 |
| `lightbox.open` | 1660/3971/4903 | 1680/4396/5231 | 1.2% | 7906 → 10659 | 21/25/26 → 21/25/25 | 3255807 → 3257588 | 8117022 → 8207483 | 2164 → 2162 |
| `palette.clear` | 1515/3132/4046 | 1793/3817/4902 | 18.3% | 10820 → 5940 | 28/29/29 → 28/29/29 | 3598133 → 3593066 | 7568069 → 8784098 | 1875 → 1873 |
| `palette.destination` | 2025/4283/5017 | 2449/4589/5268 | 21.0% | 8159 → 7981 | 18/19/19 → 18/19/19 | 6859825 → 6856560 | 10382914 → 11284276 | 4309 → 4305 |
| `palette.filter` | 1977/5400/6288 | 2465/5193/5841 | 24.7% | 12192 → 8860 | 26/26/26 → 26/26/26 | 5061516 → 5062930 | 9909687 → 11293447 | 3130 → 3128 |
| `palette.filter_target` | 1421/3307/4126 | 1730/3351/5179 | 21.7% | 7072 → 6421 | 26/27/27 → 26/27/27 | 3334197 → 3338720 | 7302688 → 8462940 | 2008 → 2006 |
| `palette.highlight` | 2580/4849/5499 | 3296/5789/7301 | 27.7% | 11705 → 9207 | 28/28/28 → 28/28/28 | 9757164 → 9759892 | 13008589 → 15610794 | 5479 → 5477 |
| `palette.jump` | 3014/6826/9813 | 4002/7068/8546 | 32.8% | 12618 → 10100 | 18/18/19 → 18/18/18 | 10569918 → 10569444 | 15411600 → 18900821 | 6671 → 6667 |
| `palette.open` | 2639/4541/5694 | 3344/5081/6046 | 26.7% | 14585 → 11901 | 20/20/20 → 20/20/20 | 8807461 → 8806492 | 13850501 → 16104272 | 4837 → 4835 |
| `sidebar.agent` | 831/2909/4517 | 1041/2950/4976 | 25.2% | 10140 → 8412 | 17/20/20 → 17/20/20 | 2825050 → 2824887 | 4151955 → 4879916 | 1395 → 1393 |
| `sidebar.inbox` | 1229/4212/6144 | 1382/4545/5981 | 12.5% | 12337 → 11197 | 17/20/20 → 18/20/20 | 2943818 → 2944166 | 6313790 → 6570291 | 1455 → 1453 |
| `sidebar.workspace` | 1535/5356/6728 | 1781/5903/7611 | 16.0% | 13108 → 12777 | 17/20/20 → 17/20/20 | 3072118 → 3073268 | 7796283 → 8137430 | 1507 → 1505 |
| `tab.cold.first_paint` | 3337/5913/7716 | 3797/6572/7419 | 13.8% | 9989 → 12048 | 17/17/17 → 17/17/17 | 6977324 → 6434166 | 15115965 → 15511718 | 4536 → 4071 |
| `tab.cold.follow_up` | 466/2974/3903 | 491/2987/4517 | 5.3% | 7036 → 8253 | 18/19/19 → 18/19/19 | 839826 → 838598 | 2219862 → 2356700 | 352 → 350 |
| `tab.cold.press` | 3337/5913/7716 | 3797/6572/7419 | 13.8% | 9989 → 12048 | 17/17/17 → 17/17/17 | 6977324 → 6434166 | 15115965 → 15511718 | 4536 → 4071 |
| `tab.cold.release` | 1451/3389/4857 | 1790/4239/6644 | 23.4% | 5636 → 7977 | 20/20/20 → 20/20/20 | 3075736 → 3079177 | 6961003 → 8337027 | 1775 → 1768 |
| `tab.hover.deadline` | 755/1477/2439 | 781/1397/2483 | 3.4% | 3558 → 2971 | 16/17/18 → 16/17/17 | 2075710 → 2079067 | 3245418 → 3662402 | 550 → 548 |
| `tab.hover.enter` | 490/960/1466 | 566/1056/1364 | 15.5% | 3432 → 3006 | 18/18/19 → 18/19/19 | 916748 → 917691 | 2386152 → 2574524 | 480 → 478 |
| `tab.hover.first_paint` | 3158/5805/6652 | 3541/5808/7616 | 12.1% | 10861 → 13718 | 20/20/20 → 20/20/21 | 7751134 → 7206204 | 15837095 → 16643232 | 4971 → 4516 |
| `tab.hover.follow_up` | 415/1987/3029 | 415/2085/3518 | 0.1% | 7825 → 5634 | 18/19/19 → 18/19/19 | 546438 → 544353 | 1978025 → 2024475 | 209 → 207 |
| `tab.hover.prepare` | 1421/3131/3684 | 614/1309/2052 | -56.8% | 5512 → 2589 | 16/18/18 → 16/18/18 | 2826519 → 817241 | 6913726 → 2887898 | 1996 → 543 |
| `tab.hover.press` | 3158/5805/6652 | 3541/5808/7616 | 12.1% | 10861 → 13718 | 20/20/20 → 20/20/21 | 7751134 → 7206204 | 15837095 → 16643232 | 4971 → 4516 |
| `tab.hover.release` | 1092/2038/2620 | 1331/3107/3491 | 21.9% | 5452 → 5775 | 20/21/21 → 20/21/21 | 2589531 → 2583004 | 5250584 → 6441949 | 1372 → 1366 |
| `tab.hover.request` | 964/2420/3202 | 1068/2316/3531 | 10.8% | 4814 → 3952 | 16/18/18 → 16/18/18 | 1279770 → 1282027 | 4799629 → 5159921 | 970 → 968 |
| `tools.expand` | 1153/2876/4386 | 1349/3395/4573 | 17.0% | 8333 → 7388 | 19/20/20 → 19/20/20 | 3041613 → 3029511 | 5829258 → 6472901 | 2494 → 2492 |
| `tools.schedules` | 836/2882/3485 | 939/3454/4364 | 12.4% | 10532 → 9293 | 14/20/20 → 14/20/20 | 2613245 → 2611831 | 4093064 → 4506443 | 1390 → 1388 |
| `tools.schedules_content` | 2201/4974/7286 | 2573/5635/6904 | 16.9% | 13302 → 11940 | 15/16/16 → 15/16/16 | 9582854 → 9411328 | 10926788 → 12517957 | 5121 → 4981 |
| `tour.conversation_to_split` | 1323/6550/8448 | 1146/8129/12752 | -13.4% | 14550 → 27165 | 19/20/20 → 18/19/19 | 2670107 → 1800813 | 6039266 → 5642472 | 1417 → 862 |
| `tour.conversation_to_spydr` | 1219/6728/11202 | 1354/9062/13219 | 11.0% | 19878 → 20827 | 17/20/20 → 17/20/20 | 2679471 → 2673150 | 5830298 → 6410352 | 1399 → 1397 |
| `tour.graph_to_settings` | 1093/12674/17777 | 1099/13584/19695 | 0.6% | 31991 → 27911 | 21/21/22 → 21/21/22 | 1831844 → 1832472 | 5297791 → 5319301 | 984 → 983 |
| `tour.overall` | 1293/8021/12651 | 1360/8685/16079 | 5.2% | 31991 → 29421 | 18/21/21 → 18/21/21 | 2679471 → 2656482 | 6312660 → 6476875 | 1425 → 1397 |
| `tour.resources_to_graph` | 1392/5042/8675 | 1368/5347/10558 | -1.7% | 17263 → 15388 | 17/18/18 → 17/18/18 | 3691858 → 3690725 | 6648655 → 6618071 | 1666 → 1664 |
| `tour.settings_to_conversation` | 1833/4086/5911 | 1948/4690/6549 | 6.2% | 9979 → 11521 | 20/20/21 → 20/20/21 | 3807872 → 3801932 | 8391745 → 9076598 | 2466 → 2418 |
| `tour.split_to_conversation` | 1065/3694/4487 | 1086/4309/6630 | 1.9% | 7687 → 15006 | 17/18/18 → 18/19/19 | 3005837 → 2116360 | 5347922 → 5185791 | 1633 → 1052 |
| `tour.spydr_to_resources` | 1112/9300/12634 | 1225/11701/20743 | 10.2% | 25414 → 29421 | 15/18/18 → 15/18/18 | 1969406 → 1966289 | 5320995 → 5984184 | 1069 → 1067 |

<details>
<summary>Run spread and calling-thread CPU time</summary>

Each CPU p50 column lists the three runs in order. Tail deltas use whole-frame CPU time. Thread triples exclude time off CPU.

| Transition | A p50 µs | B p50 µs | p95 Δ | p99 Δ | Thread µs | Instructions Δ | Cycles Δ | Allocations Δ |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `explorer.board` | 2863/1043/1637 | 1683/1659/1427 | 9.9% | 0.2% | 1620/4069/5942 → 1621/4235/5221 | 0.2% | -0.9% | -0.1% |
| `explorer.changes` | 2697/1032/1486 | 1763/1604/1196 | 11.0% | 0.7% | 1458/3340/4781 → 1569/3316/4321 | 0.2% | 5.2% | -0.1% |
| `explorer.diff` | 3087/1249/1670 | 2061/1866/1385 | 14.0% | -3.6% | 1614/3794/5407 → 1765/4038/5173 | 0.1% | 1.3% | -0.1% |
| `explorer.diff_close` | 2423/911/1309 | 1608/1609/1003 | 11.1% | 33.7% | 1298/2927/3400 → 1580/2754/3537 | -0.1% | 17.2% | -0.4% |
| `explorer.expand` | 3037/1283/1789 | 1903/1703/1656 | 11.2% | -1.3% | 1769/4507/6028 → 1683/4994/6127 | -16.6% | -6.7% | -5.4% |
| `explorer.file` | 2148/821/1194 | 1357/1354/924 | 12.4% | 16.4% | 1173/2400/3009 → 1339/2390/2796 | 0.1% | 7.6% | 0.4% |
| `explorer.file_content` | 4349/1982/2755 | 3220/3260/2220 | 5.1% | -12.9% | 2646/5130/8608 → 3017/5517/7502 | 0.0% | 9.8% | -0.1% |
| `explorer.files` | 2346/839/1304 | 1405/1377/980 | 20.4% | 15.2% | 1277/2630/3438 → 1358/2832/3512 | -0.1% | 0.4% | -0.1% |
| `explorer.post` | 2838/1103/1366 | 1547/1390/1267 | 8.1% | 15.0% | 1349/4117/5399 → 1382/4531/6290 | -23.8% | -0.5% | -28.8% |
| `lightbox.close` | 1937/765/1039 | 1343/1293/886 | 15.2% | 16.4% | 1035/2174/3142 → 1286/2361/2687 | -0.1% | 17.6% | -0.1% |
| `lightbox.open` | 2873/1175/1660 | 1872/1680/1445 | 10.7% | 6.7% | 1622/3565/4726 → 1665/3987/5120 | 0.1% | 1.1% | -0.1% |
| `palette.clear` | 2694/1049/1515 | 1937/1793/1276 | 21.9% | 21.1% | 1472/2985/4002 → 1786/3199/4798 | -0.1% | 16.1% | -0.1% |
| `palette.destination` | 3291/1411/2025 | 2449/2469/1749 | 7.1% | 5.0% | 1988/4004/4883 → 2295/3811/4492 | -0.0% | 8.7% | -0.1% |
| `palette.filter` | 3372/1430/1977 | 2549/2465/1947 | -3.8% | -7.1% | 1946/4873/6055 → 2276/5146/5770 | 0.0% | 14.0% | -0.1% |
| `palette.filter_target` | 2619/993/1421 | 1950/1730/1218 | 1.3% | 25.5% | 1416/3247/3726 → 1699/3044/3906 | 0.1% | 15.9% | -0.1% |
| `palette.highlight` | 4474/2021/2580 | 3457/3296/2428 | 19.4% | 32.8% | 2519/4822/5466 → 3079/5070/5886 | 0.0% | 20.0% | -0.0% |
| `palette.jump` | 5375/2403/3014 | 4002/4241/2732 | 3.5% | -12.9% | 2945/6784/7847 → 3801/6512/7797 | -0.0% | 22.6% | -0.1% |
| `palette.open` | 4548/2070/2639 | 3344/3502/2343 | 11.9% | 6.2% | 2623/4492/5663 → 3197/5039/5589 | -0.0% | 16.3% | -0.0% |
| `sidebar.agent` | 1923/681/831 | 1153/1041/844 | 1.4% | 10.2% | 825/2636/3405 → 1036/2832/4024 | -0.0% | 17.5% | -0.1% |
| `sidebar.inbox` | 2325/802/1229 | 1546/1382/1100 | 7.9% | -2.6% | 1222/4109/5856 → 1351/4345/5758 | 0.0% | 4.1% | -0.1% |
| `sidebar.workspace` | 3001/1125/1535 | 1999/1781/1347 | 10.2% | 13.1% | 1523/5213/6673 → 1742/5223/6586 | 0.0% | 4.4% | -0.1% |
| `tab.cold.first_paint` | 5309/2523/3337 | 3797/3826/2498 | 11.1% | -3.9% | 3015/5478/6197 → 3166/5330/5756 | -7.8% | 2.6% | -10.3% |
| `tab.cold.follow_up` | 729/315/466 | 491/510/406 | 0.5% | 15.7% | 459/2884/3759 → 484/2922/3794 | -0.1% | 6.2% | -0.6% |
| `tab.cold.press` | 5309/2523/3337 | 3797/3826/2498 | 11.1% | -3.9% | 3015/5478/6197 → 3166/5330/5756 | -7.8% | 2.6% | -10.3% |
| `tab.cold.release` | 2541/1153/1451 | 1888/1790/1555 | 25.1% | 36.8% | 1399/2683/3076 → 1759/3181/4617 | 0.1% | 19.8% | -0.4% |
| `tab.hover.deadline` | 1099/490/755 | 781/796/615 | -5.4% | 1.8% | 660/1275/1470 → 769/1285/1540 | 0.2% | 12.8% | -0.4% |
| `tab.hover.enter` | 800/342/490 | 590/566/463 | 10.1% | -6.9% | 487/954/1454 → 556/1006/1288 | 0.1% | 7.9% | -0.4% |
| `tab.hover.first_paint` | 5155/2262/3158 | 3720/3541/2720 | 0.1% | 14.5% | 3030/5676/6416 → 3399/5693/6289 | -7.0% | 5.1% | -9.2% |
| `tab.hover.follow_up` | 649/300/415 | 415/468/401 | 4.9% | 16.1% | 409/1937/2658 → 407/2056/2803 | -0.4% | 2.3% | -1.0% |
| `tab.hover.prepare` | 2209/926/1421 | 614/624/447 | -58.2% | -44.3% | 1383/2565/3190 → 612/1151/1466 | -71.1% | -58.2% | -72.8% |
| `tab.hover.press` | 5155/2262/3158 | 3720/3541/2720 | 0.1% | 14.5% | 3030/5676/6416 → 3399/5693/6289 | -7.0% | 5.1% | -9.2% |
| `tab.hover.release` | 1869/741/1092 | 1399/1331/968 | 52.5% | 33.2% | 1076/2025/2605 → 1319/2379/3086 | -0.3% | 22.7% | -0.4% |
| `tab.hover.request` | 1483/615/964 | 1106/1068/827 | -4.3% | 10.3% | 940/1806/2626 → 1055/1907/2301 | 0.2% | 7.5% | -0.2% |
| `tools.expand` | 2161/808/1153 | 1440/1349/1029 | 18.0% | 4.3% | 1141/2766/3758 → 1337/2913/3847 | -0.4% | 11.0% | -0.1% |
| `tools.schedules` | 1600/602/836 | 1004/939/771 | 19.8% | 25.2% | 825/2729/3428 → 931/2878/3944 | -0.1% | 10.1% | -0.1% |
| `tools.schedules_content` | 3954/1647/2201 | 2573/2763/1813 | 13.3% | -5.2% | 2148/4940/7226 → 2512/4914/6609 | -1.8% | 14.6% | -2.7% |
| `tour.conversation_to_split` | 1918/886/1323 | 1127/1146/1305 | 24.1% | 50.9% | 1198/6271/7852 → 1124/6646/8447 | -32.6% | -6.6% | -39.2% |
| `tour.conversation_to_spydr` | 2055/828/1219 | 1422/1354/1341 | 34.7% | 18.0% | 1180/5253/6715 → 1309/5868/7263 | -0.2% | 9.9% | -0.1% |
| `tour.graph_to_settings` | 1567/639/1093 | 1094/1169/1099 | 7.2% | 10.8% | 1075/10033/12671 → 1063/10404/13239 | 0.0% | 0.4% | -0.1% |
| `tour.overall` | 2147/893/1293 | 1370/1360/1261 | 8.3% | 27.1% | 1245/6351/9816 → 1331/7139/10119 | -0.9% | 2.6% | -2.0% |
| `tour.resources_to_graph` | 2463/890/1392 | 1462/1368/1272 | 6.1% | 21.7% | 1288/4549/5988 → 1352/4437/5659 | -0.0% | -0.5% | -0.1% |
| `tour.settings_to_conversation` | 2594/1251/1833 | 1948/2024/1478 | 14.8% | 10.8% | 1640/3744/4990 → 1860/3827/4382 | -0.2% | 8.2% | -1.9% |
| `tour.split_to_conversation` | 2083/885/1065 | 1086/1086/1020 | 16.6% | 47.7% | 1051/3284/4091 → 1067/3803/4791 | -29.6% | -3.0% | -35.6% |
| `tour.spydr_to_resources` | 1977/650/1112 | 1225/1333/1006 | 25.8% | 64.2% | 1085/8093/10156 → 1190/7909/9672 | -0.2% | 12.5% | -0.2% |

</details>

Total process times include workers and untimed setup. Peak RSS is in KiB.

| Run | User s | System s | Peak RSS |
|---|---:|---:|---:|
| A7 | 138.05 | 6.91 | 380148 |
| B7 | 60.15 | 4.55 | 335196 |
| A8 | 82.80 | 2.20 | 374444 |
| B8 | 53.55 | 2.64 | 333348 |
| A9 | 99.57 | 2.73 | 421812 |
| B9 | 54.47 | 3.02 | 333496 |

No new workers or cross-frame caches were added. Two separate 12-round profiles (`perf record -e cycles:u -F 1999`) attributed 65.99% of 39.21B sampled cycles to `paseo-graph` on A and 23.06% of 23.66B on B. Image previews accounted for 0.37% and 0.73%, grammar for 0.18% and 0.36%. These are process profiles under different host loads. They identify worker costs outside the UI counters.

Painting every pane directly increased work. In two alternating 12-round B trials with normal retention then `HEXU_UI_PANES=0`, hover preparation went from 818,024 to 2,600,264 instructions and 543 to 1,413 allocations, then from 817,934 to 2,597,684 and 526 to 1,399. Tour p50 instructions rose from 2.65M and 2.66M to 2.94M. Wall times varied too widely to infer a speedup.

<details>
<summary>Excluded comparison under shifting host load</summary>

An initial attempt switched scheduling class from normal on A to idle on B and stopped before B finished. A subsequent full ABABAB series stayed at normal priority but the shared host's one-minute load fell from 72 to 23. All 44 CPU medians fell, yet every row's A and B p50 ranges overlapped. For example, palette jump p50 ran at 6,905/6,449/1,664 µs on A and 6,611/2,067/2,953 µs on B with only 0.1% more instructions. These results use the same columns as the main comparison and do not establish speedups.

| Transition | CPU µs A | CPU µs B | p50 Δ | Max µs | GPU µs | Instructions | Cycles | Allocations |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `explorer.board` | 3243/6342/7198 | 1478/5497/7113 | -54.4% | 8743 → 8954 | 19/20/21 → 18/20/21 | 3806483 → 3814608 | 13516764 → 7399778 | 1968 → 1966 |
| `explorer.changes` | 3046/5314/6246 | 1271/3874/5147 | -58.3% | 6919 → 10716 | 18/33/33 → 18/30/31 | 4700272 → 4715533 | 13251953 → 6493659 | 1841 → 1839 |
| `explorer.diff` | 3576/5896/7119 | 1521/4992/5946 | -57.5% | 10649 → 12169 | 18/34/34 → 18/34/34 | 7039986 → 7050524 | 15759297 → 7630135 | 2351 → 2349 |
| `explorer.diff_close` | 2859/4725/5080 | 1143/3507/4360 | -60.0% | 6226 → 9454 | 16/46/46 → 16/46/46 | 4202662 → 4203058 | 12877316 → 5836936 | 1852 → 1843 |
| `explorer.expand` | 3328/6269/7382 | 1578/5679/7776 | -52.6% | 11542 → 8912 | 18/19/19 → 17/18/19 | 6934064 → 5778768 | 14408750 → 7984249 | 2260 → 2139 |
| `explorer.file` | 2497/4413/5064 | 958/2967/3550 | -61.7% | 6271 → 5546 | 18/19/19 → 16/18/19 | 3378101 → 3381054 | 11121188 → 4823680 | 1761 → 1768 |
| `explorer.file_content` | 4771/7738/8837 | 2536/6288/8649 | -46.8% | 10522 → 11941 | 15/17/18 → 15/16/16 | 12548623 → 12552949 | 21793777 → 12847117 | 5478 → 5475 |
| `explorer.files` | 2654/4690/5201 | 1072/3381/4171 | -59.6% | 9744 → 6807 | 19/33/33 → 16/33/33 | 3557295 → 3554122 | 12278122 → 5481379 | 1992 → 1990 |
| `explorer.post` | 3523/6315/7314 | 1151/5439/7284 | -67.3% | 12985 → 9672 | 16/21/21 → 16/18/20 | 4104882 → 3130436 | 16206595 → 5774757 | 2014 → 1433 |
| `lightbox.close` | 2275/4065/4536 | 953/2959/3775 | -58.1% | 5634 → 5118 | 25/26/26 → 25/26/26 | 2699944 → 2699287 | 9912733 → 4797382 | 1434 → 1432 |
| `lightbox.open` | 3380/6108/6923 | 1383/4726/6795 | -59.1% | 10374 → 9045 | 21/25/26 → 21/25/25 | 3254583 → 3254775 | 14980124 → 7009607 | 2164 → 2162 |
| `palette.clear` | 3034/4972/6042 | 1289/4268/4747 | -57.5% | 7210 → 6504 | 28/29/29 → 28/29/29 | 3591958 → 3593540 | 13818721 → 6429666 | 1875 → 1873 |
| `palette.destination` | 3924/5921/7266 | 1752/5089/5577 | -55.3% | 10927 → 8106 | 19/19/19 → 18/19/19 | 6854009 → 6854175 | 17904037 → 9030522 | 4309 → 4305 |
| `palette.filter` | 3847/6849/8132 | 1822/5814/7271 | -52.6% | 9690 → 8301 | 26/26/26 → 26/26/26 | 5058672 → 5060947 | 16541722 → 9342384 | 3130 → 3128 |
| `palette.filter_target` | 3172/5245/5695 | 1286/3904/4614 | -59.5% | 7684 → 7560 | 26/27/27 → 26/27/27 | 3332700 → 3333154 | 13658897 → 6308698 | 2008 → 2006 |
| `palette.highlight` | 4885/7037/7815 | 2424/6388/8377 | -50.4% | 9073 → 9147 | 28/28/28 → 28/28/28 | 9755039 → 9756606 | 22422030 → 12137750 | 5479 → 5477 |
| `palette.jump` | 6449/8919/9639 | 2953/8353/9210 | -54.2% | 18807 → 11127 | 18/18/19 → 18/18/19 | 10559515 → 10565725 | 30190040 → 14981216 | 6671 → 6667 |
| `palette.open` | 4596/6323/7309 | 2407/5800/6384 | -47.6% | 13514 → 8902 | 20/20/20 → 20/20/20 | 8807591 → 8808645 | 21779612 → 12125922 | 4837 → 4835 |
| `sidebar.agent` | 2208/4977/6176 | 781/3134/5099 | -64.6% | 11397 → 7296 | 18/20/21 → 18/20/20 | 2821939 → 2821713 | 9938660 → 3892852 | 1395 → 1393 |
| `sidebar.inbox` | 2500/6585/7734 | 1078/5508/6570 | -56.9% | 12889 → 8716 | 18/20/20 → 18/20/20 | 2940725 → 2941849 | 11120412 → 5414824 | 1455 → 1453 |
| `sidebar.workspace` | 2892/7571/8985 | 1305/6637/8304 | -54.9% | 16659 → 11929 | 17/20/20 → 17/20/20 | 3069181 → 3069927 | 13153589 → 6611091 | 1507 → 1505 |
| `tab.cold.first_paint` | 5637/7752/10600 | 2972/6830/9377 | -47.3% | 15326 → 10653 | 17/17/17 → 17/17/17 | 6970562 → 6436490 | 24847996 → 13695510 | 4537 → 4071 |
| `tab.cold.follow_up` | 828/4606/5903 | 429/3383/4991 | -48.2% | 10071 → 8987 | 18/19/19 → 18/19/19 | 839735 → 838617 | 3851983 → 2086706 | 352 → 350 |
| `tab.cold.press` | 5637/7752/10600 | 2972/6830/9377 | -47.3% | 15326 → 10653 | 17/17/17 → 17/17/17 | 6970562 → 6436490 | 24847996 → 13695510 | 4537 → 4071 |
| `tab.cold.release` | 2786/4823/6778 | 1482/3516/4223 | -46.8% | 12121 → 6881 | 20/20/20 → 20/20/20 | 3067560 → 3086787 | 12328869 → 7377320 | 1772 → 1769 |
| `tab.hover.deadline` | 1086/1992/2899 | 607/1617/2099 | -44.1% | 4077 → 4966 | 16/17/17 → 16/17/17 | 2077516 → 2079080 | 4984776 → 2953373 | 550 → 548 |
| `tab.hover.enter` | 789/1332/2540 | 439/1204/1409 | -44.3% | 4169 → 4567 | 18/18/19 → 18/18/19 | 916937 → 917668 | 3749335 → 2028799 | 480 → 478 |
| `tab.hover.first_paint` | 5365/7766/8818 | 2836/6740/8023 | -47.1% | 15349 → 12171 | 20/20/21 → 20/20/20 | 7728579 → 7207989 | 25489691 → 14257872 | 4970 → 4516 |
| `tab.hover.follow_up` | 780/3599/4708 | 383/2185/3470 | -50.9% | 8768 → 6671 | 18/19/19 → 18/19/19 | 546583 → 544083 | 3592981 → 1872264 | 209 → 207 |
| `tab.hover.prepare` | 2502/4015/5257 | 450/1412/3215 | -82.0% | 8038 → 4634 | 16/18/19 → 16/18/19 | 2822794 → 817869 | 10788503 → 2197917 | 1990 → 541 |
| `tab.hover.press` | 5365/7766/8818 | 2836/6740/8023 | -47.1% | 15349 → 12171 | 20/20/21 → 20/20/20 | 7728579 → 7207989 | 25489691 → 14257872 | 4970 → 4516 |
| `tab.hover.release` | 2066/3844/4544 | 1057/2644/2988 | -48.8% | 5181 → 6452 | 20/21/21 → 20/21/21 | 2584644 → 2584845 | 9216727 → 5196939 | 1372 → 1366 |
| `tab.hover.request` | 1563/3609/4380 | 780/2233/3125 | -50.1% | 9285 → 5253 | 16/18/19 → 16/18/19 | 1280447 → 1282864 | 7440412 → 3876951 | 972 → 968 |
| `tools.expand` | 2536/4969/6147 | 1042/3336/5131 | -58.9% | 10822 → 8493 | 19/20/21 → 19/20/20 | 3030885 → 3032822 | 11482370 → 5285643 | 2494 → 2492 |
| `tools.schedules` | 1945/4948/5776 | 706/3421/4892 | -63.7% | 7731 → 8678 | 14/20/20 → 14/20/20 | 2610105 → 2608993 | 8864161 → 3592241 | 1390 → 1388 |
| `tools.schedules_content` | 4245/6788/8792 | 2096/5558/7695 | -50.6% | 10464 → 9910 | 15/16/16 → 15/16/16 | 9581893 → 9407472 | 19616622 → 10689250 | 5121 → 4981 |
| `tour.conversation_to_split` | 2530/9662/14707 | 1061/7490/9611 | -58.1% | 20376 → 25465 | 19/20/21 → 18/19/20 | 2666893 → 1801024 | 10536430 → 5072084 | 1417 → 862 |
| `tour.conversation_to_spydr` | 2215/12607/15915 | 1211/6839/10715 | -45.3% | 19574 → 20607 | 17/20/21 → 17/20/20 | 2676413 → 2674561 | 9707491 → 6109362 | 1399 → 1397 |
| `tour.graph_to_settings` | 2258/19432/28750 | 873/12054/16203 | -61.3% | 46675 → 35901 | 21/21/22 → 21/21/22 | 1831007 → 1830166 | 8817885 → 4341247 | 984 → 983 |
| `tour.overall` | 2918/13363/21989 | 1094/7380/12054 | -62.5% | 46675 → 35901 | 18/21/21 → 18/21/21 | 2677616 → 2654009 | 11252249 → 5502821 | 1425 → 1397 |
| `tour.resources_to_graph` | 3211/10320/12953 | 1094/5061/6972 | -65.9% | 16550 → 17832 | 17/18/18 → 17/18/18 | 3688949 → 3689221 | 12854751 → 5605234 | 1666 → 1664 |
| `tour.settings_to_conversation` | 3521/7452/9807 | 1432/4136/5043 | -59.3% | 13533 → 11979 | 20/20/21 → 20/20/21 | 3801709 → 3803241 | 14614894 → 7159681 | 2466 → 2418 |
| `tour.split_to_conversation` | 2516/6055/8321 | 867/3986/6146 | -65.6% | 14301 → 28597 | 17/18/18 → 17/19/19 | 3002825 → 2116169 | 11443525 → 4338044 | 1633 → 1052 |
| `tour.spydr_to_resources` | 3159/19801/24879 | 1017/9130/12683 | -67.8% | 31838 → 29209 | 15/18/18 → 15/18/18 | 1969857 → 1967529 | 9738742 → 5108103 | 1069 → 1067 |

Total process times include workers and untimed setup. Peak RSS is in KiB.

| Run | User s | System s | Peak RSS |
|---|---:|---:|---:|
| A4 | 139.29 | 5.45 | 374728 |
| B4 | 75.76 | 4.37 | 334164 |
| A5 | 137.61 | 4.97 | 379232 |
| B5 | 34.55 | 1.70 | 333184 |
| A6 | 73.35 | 1.72 | 421676 |
| B6 | 53.39 | 4.17 | 334276 |

</details>

Both `--bench-digest` outputs contain 1,363 identical lines (SHA-256 `2c578a7c100d251ceab16108095e32a6e63704b208192dcdc0818635a9a43c8a`). Use the same config path for comparisons because Settings displays it. Under Xvfb at 1440 × 960 with motion and the HUD disabled, an isolated disconnected window produced byte-identical kept and fresh PNGs at all four stops in each build. The corresponding PNGs also match across builds. The shots cover settled views. The press test compares shapes on the input frame.

```sh
HEXU_UI_SCRIPT='warm=1,point.0.92.0.15=0.7,shot=6,view.Schedules=1,shot=6,view.Settings=1,shot=6,notch.0.65.0.66=1.3,shot=6' \
  HEXU_UI_SHOTS="$shots" "$binary" --url ws://127.0.0.1:49328/ws --no-builtin-plugins
```

Linux `cargo test --locked --features bench` in `hexu-ui` with `ionice -c 2 -n 4` passed 2,641, failed 2 and ignored 12. Both failures also reproduce on A. The palette scroll test measures 4 pt instead of 11 pt of overhang and the refreshing subscriptions test expects spinner motion. Without an explicit starting I/O priority the priority restoration test also failed on A and B. Windows and macOS are unchecked.

From `hexu-ui`, the 64 focused tests passed both in parallel and serially (0 failed, 0 ignored, 2,591 filtered out). The viewport and revision prefetch test previously raced worker completion. A test-only barrier now holds both new jobs pending through the existing assertions. Seven planted faults each failed the corresponding check before restoration. They disabled sidebar reuse, rejected empty palette modifier notifications, invalidated all panes, deep-cloned the drag snapshot, painted clipped labels, ignored graph cancellation and perturbed the shared grain sample.

```sh
cargo test --locked --features bench -- bench::interactions pane::tests tab_prefetch \
  drag_readers_share preview_and_schedule_replies an_abandoned_graph shared_surface_samples clipped_theme_cards
```

## Measurement log

Use the links in each row to compare changes to the same part of the system.

| Area | Measurements |
| --- | --- |
| Desktop scaling | [Tab groups, agent trees and Find](#tab-groups-agent-trees-and-find) · [Tab drawing and agent lists](#tab-drawing-and-agent-lists) · [Tabs and agent indexes](#large-tab-sets-and-agent-indexes) · [History, tables, workspace switches and socket reads](#long-conversations-and-workspace-switches) · [Agent trees, Find, tool output, boards, terminal cells and diffs](#desktop-scaling-on-large-inputs) |
| Frame costs | [Cold start](#hexu-ui-cold-start) · [Sub-1 ms Zen, Find, Settings, Platinum and Agent Graph](#sub-1-ms-zen-find-settings-platinum-and-agent-graph-frames) · [UI interactions](#ui-interaction-benchmark) · [Render pipeline & occlusion](#render-pipeline-and-occlusion) · [Full frames](#full-frames-by-screen) · [Sampling](#frame-statistics-sampling) · [VSync](#drawing-without-vsync) · [Partial redraws](#drawing-only-what-changed) · [120 Hz motion](#motion-and-interactions-at-120-hz) · [Zen mode transition](#zen-mode-transition) · [Render thread](#hexu-ui-frame-time-with-a-thread-that-draws) · [Retained panels](#hexu-ui-frame-time-after-64fff24) |
| Navigation | [Spydr](#spydr-run-counts-and-activity) · [Sidebar](#sidebar-with-one-row-projects-and-bundles) · [Tab switching](#hexu-ui-tab-switches-on-a-loaded-host) · [Closing browser tabs](#closing-a-browser-tab) · [Find and streaming](#hexu-ui-find-and-streamed-markdown) · [Plugin list](#settings-plugin-list) |
| Diagnostics | [Process sampler](#process-sampler) · [Manager resource history](#manager-resource-history) · [Disk tab](#disk-tab-of-the-explorer) · [Statistics](#favorites-in-the-statistics) · [Crash logs](#crash-logs-and-bug-reports) |
| Computer Use | [CUA desktop streaming and input](#cua-desktop-streaming-and-input) |
| Manager | [Spoken commands](#spoken-manager-commands) |
| Ambient views | [Graph labels](#agent-graph-label-placement) · [Graph drawing](#agent-graph-drawing) · [Vibe sky](#sky-of-vibe-mode) · [Spoken words](#spoken-words-in-vibe-mode) |
| Terminal | [Painting](#painting-a-full-terminal) · [Readiness](#native-terminal-readiness) · [Wire codec](#porffor-patches-2426-and-the-terminal-codec) |
| Runtime and builds | [Large heaps](#daemon-latency-with-a-large-heap) · [Static Linux binaries](#static-linux-programs) · [Profile-guided build](#profile-guided-build) · [TP3 and PGO](#hexu-binary-wire-v3-tp3--2-stage-pgo-hexu-ui--tp3_nativenode) · [Repository-wide changes](#full-repository-optimization-pass-8dd4e99--b4a6358) |
| Earlier comparisons | [v0.22.4-8](#paseo-v0224-8) · [Alpha 28](#paseo-v0224-on-porffor-alpha-28) · [v0.20.0](#paseo-v0200) · [Paseo Bun](#paseo-bun-performance-port) |

Default host (2026-12-28..30): shared Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`), Radeon RX 7900; "load" = host load avg; `M` = million instructions.

## CUA desktop streaming and input

The CUA private-desktop panel uses a three-tier zero-network transport (falling back to `capture_preview` and JSON `send_input` on older daemons):

0. **Local Linux zero-copy GPU DMA-BUF (`plugins/cua-driver/server/container.ts`, `hexu-ui/src/main.rs`, `hexu-ui/src/cua/shm.rs`):** On Linux hosts with `/dev/dri`, containers receive `--device /dev/dri` and `hexu-ui` enables `wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF` when supported (Windows also opts into `VULKAN_EXTERNAL_MEMORY_WIN32` when available). `ShmConnection` listens on optional `dmabufSockPath` and hot-swaps `ShmGpuSurface::from_dmabuf_fd` / `import_dmabuf_texture` when single-plane GPU VRAM DMA-BUFs arrive over `SCM_RIGHTS` via `wgpu-hal` `texture_from_dmabuf_fd` (`VK_KHR_external_memory_fd` + `VK_EXT_external_memory_dma_buf` + `VK_EXT_image_drm_format_modifier`), eliminating CPU `memcpy`, DDR5 traffic, and PCIe transfers for 120-1,880+ FPS full-screen 8K (`7680x4320`) frames.
1. **Local Unix zero-copy POSIX SHM (`plugins/cua-driver/server/shm-bridge.ts`, `hexu-ui/src/cua/shm.rs`):** On Linux (and Unix hosts including macOS via `#[cfg(unix)]` `mmap` -> Metal `Bgra8Unorm`), a host-owned `0700` directory (`$XDG_RUNTIME_DIR/paseo-cua-shm` or `/dev/shm/paseo-cua-shm-$UID`) is bind-mounted into Linux desktop containers at `/run/paseo-cua-shm:rw`. When `musl-gcc` is available on Linux, `ShmBridgeManager` compiles a ~105 KB static zero-dependency raw-X11 C bridge once (`-static -O3 -pthread`, cached in the SHM directory; falls back to the v2 Python `ctypes` bridge otherwise) that speaks MIT-SHM 1.2 (`AttachFd` + 32-deep pipelined `ShmGetImage`), `DAMAGE`, `XFIXES`, `XRandR` (`RRScreenChangeNotify` live resize), and `XTEST` directly over `/tmp/.X11-unix/X1`, disables software `xfwm4` compositing when `/dev/dri` is absent, writes damaged `Bgra8Unorm` rectangles into a 64-slot seqlock ring backed by a 32 MB L3-cache-resident circular pixel arena, and runs a dedicated `pthread` input thread on its own X11 socket consuming the lock-free SHM SPSC ring (`in_head`/`in_tail`, gated by daemon-owned `control_allowed`) with a zero-syscall 500 us adaptive `pause` spin window before sleeping in cross-process Linux `FUTEX_WAIT` (`bridge_sleeping = 2`). On the host, `ShmConnection` uploads dirty slices directly from `mmap` into a persistent `wgpu::TextureFormat::Bgra8Unorm` texture via `wgpu::Queue::write_texture` (zero swizzle, zero `BindGroup` churn), tracks `live_dimensions()` across `XRandR` resizes, skips wake syscalls while active (`consumer_sleeping`), wakes sleeping Linux bridges via `SYS_futex(FUTEX_WAKE)` (`in.sock` fallback on Python/non-Linux), and touches a 1x1 sentinel `set_partial` before `render_cache::try_replay` so frames present without invalidating retained panes or replay.
2. **Zero-network binary VNC fallback & cross-platform low-latency input (`plugins/cua-driver/server/vnc-stream.ts`, `hexu-ui/src/cua/vnc.rs`, `hexu-ui/src/ui/cua.rs`, `hexu-ui/src/main.rs`):** Remote daemons, Windows, macOS without SHM, and pre-existing containers without `/run/paseo-cua-shm` stream raw RFB 3.8 frames over Paseo binary plugin subscriptions (`0x20`) and pipelined `desktop_wire` RPCs (`0x22`) via the container runtime's local exec channel (no host/bridge TCP networking; `tp3_shm` carries frames locally). A persistent Rust decoder decodes `CopyRect`, `Tight` (`libjpeg-turbo` SIMD -> `zune-jpeg` SIMD + lossless fill/palette/zlib), `ZRLE` (`zlib-rs`), `Raw`, `ContinuousUpdates` (`-313`), `Fence` (`-312`), `DesktopSize` (`-223`), and `Cursor` (`-239`) into a coalescing dirty-rect mailbox uploaded via `TextureHandle::set_partial`. Across all platforms (Linux, macOS, Windows, and remote VNC), `eframe::App::raw_input_hook` (`ui::cua::forward_raw_input_early`) forwards hover `PointerMoved` events before `egui` layout/tessellation, `sync_surface_config` sets `desired_maximum_frame_latency = Some(1)` while CUA controls the desktop, and the remote cursor sprite paints on a foreground layer (including on `try_replay` frames) without repainting `Pane::Explorer` or `Pane::Conversation`.

2026-12-30, isolated `docker.io/trycua/xfce-cua:latest` (`1280x900` & `7680x4320`, `Xtigervnc 1.12.0` / `libgbm.so.1` on `/dev/dri/renderD128`), default host (Ryzen 9 9950X, Radeon RX 7900 XTX), `hexu-ui` builds (`live_8k_120fps_dmabuf_wgpu_end_to_end`, `live_shm_1000fps_wgpu_end_to_end`, and `live_tigervnc_end_to_end`, `--locked -- --ignored`):

- **Baseline (`docker exec` `ffmpeg -f x11grab -frames:v 1` + `base64` + SHA-256, 5 s):** `10.09` FPS (`99.0` ms p50, `102.3` ms p99), `80.2%` container CPU even on a static desktop, `0.42 MB/s`; control input serialized one JSON `send_input` RPC per RTT with a `250 ms` open settle and `pane::scrub` repainting on every pointer move.
- **Zero-copy GPU DMA-BUF full-screen 8K (`7680x4320`, `132.7 MB/f`, `libgbm` on `/dev/dri/renderD128` -> `SCM_RIGHTS` -> `wgpu` `texture_from_dmabuf_fd` -> full 8K-to-8K WGSL textured-quad render pass + GPU wait, 3 s):** `1,887.7` FPS (`5,664` GPU frames, `250.5 GB/s` effective VRAM throughput, `499.1 us` p50 / `686.9 us` p95 full-frame GPU completion, `0` CPU bytes copied).
- **Zero-copy MIT-SHM 1.2 static C bridge -> `wgpu` `Bgra8Unorm` (unthrottled, 3 s, 32 MB L3 arena):**
  - `32x32` dirty rect (`1,024 px/f`): `211,814.6`-`279,390.2` FPS (`635k`-`838k` GPU frames, bridge `245k`-`360k` FPS), `write_texture` `2.5`-`2.8 us` p50 / `3.5`-`3.9 us` p95.
  - `64x64` dirty rect (`4,116 px/f`): `96,592.6` FPS (`289,782` GPU frames, `397.6 Mpix/s` = `1.59 GB/s`, bridge `97,015.5` FPS), `write_texture` `3.7 us` p50 / `7.5 us` p95.
  - `200x400` / `640x480` / `1280x900` (Python v1 bridge baseline on `xfce-cua`): `16,728.3` FPS median (`1,438 Mpix/s` = `5.75 GB/s`, `31.0 us` p50) / `4,214.5` FPS (`8.53 GB/s`, `189.2 us` p50) / `1,865.5` FPS (`8.11 GB/s`, `398.3 us` p50).
- **Zero-copy MIT-SHM 1.2 static C bridge at 8K (`7680x4320`, `132.7 MB/f`, software `Xtigervnc :2`, 2 s):** `32x32` dirty `400,324.0` FPS (`1.8 us` p50), `64x64` dirty `255,187.2` FPS (`3.0 us` p50, `4.18 GB/s`), `200x400` dirty `24,168.7` FPS (`31.2 us` p50, `7.73 GB/s`), `1920x1080` region `418.0` FPS (`954.8 us` p50), full `7680x4320` 8K software frame `36.9` FPS (`22.48 ms` p50, `4.90 GB/s`, bounded by DDR5 1-thread copy ceiling of `100.7` FPS / `13.36 GB/s` and `Xtigervnc` `ShmGetImage` at `28.9` FPS).
- **Zero-copy MIT-SHM 1.2 idle & 60 FPS CPU:** static C bridge v3 (dedicated input thread + `FUTEX_WAIT`, zero idle spin on timeout) idle `0.33%` container CPU (`-99.6%`; v2 single-threaded `1.08%`); 60 FPS UI anim `59.4` FPS at `3.74%` container CPU incl. generator (`-95.3%`).
- **Zero-syscall SHM SPSC input ring -> static C `XTEST` RTT (`n=500` hot / `n=30` cold, 500 us adaptive spin + `FUTEX_WAKE`):**
  - Single-threaded v2 baseline (idle display): `10.36 us` p50 (`0.010 ms`), `15.65 us` p95, `38.29 us` p99, `8.52 us` min (`3.41 us` net delta above raw `QueryPointer` at `6.95 us`).
  - Dedicated `pthread` input thread v3 (`30/30` cross-process `FUTEX_WAKE` wakes): idle display hot `41.61 us` p50 (`16.63 us` delta over `24.98 us` `QueryPointer`, `24.62 us` min), cold `FUTEX_WAKE` `159.90 us` p50; under saturated 64x64 dirty-rect display load (`anim` concurrent) hot `175.92 us` p50 (`5.50 us` delta over `170.42 us` `QueryPointer`, zero head-of-line blocking behind `ShmGetImage`), cold `FUTEX_WAKE` `234.02 us` p50. Live `XRandR` resize (`1280x900 -> 1024x768 -> 1280x900`) updates header dimensions in place without restarting the bridge.
  - Local cursor renders at native pointer refresh (0 ms local lag). Fallback Unix-socket `SOCK_DGRAM` -> Python `XTest` RTT: `52.5 us` p50 / `89.3 us` p95.
  - Platform coverage: live benchmarks and unit tests verified on Linux x86-64 (`hexu-ui` + `hexu_ui_mobile` + Bun plugin suites); macOS (`#[cfg(unix)]` Metal SHM) and Windows (`VULKAN_EXTERNAL_MEMORY_WIN32` / `raw_input_hook`) untested in this Linux environment.
- **VNC fallback idle desktop (`Tight`/`ZRLE` + `CU` + `Cursor`):** `0.6%` container CPU (`-99.3%`), `0.005 MB/s`.
- **VNC fallback 60 Hz mouse motion (`Cursor -239`):** `2.3%` container CPU (`-97.1%`), `0.006 MB/s`, zero pane repaints.
- **VNC fallback 60 FPS UI animation (`800x600`, 4 s):** `65.16` FPS, `6.5%` container CPU incl. generator (`-91.9%`), `0.08 MB/s`, Rust decode `261.4 us` p50 / `289.1 us` p95.
- **VNC fallback 60 FPS photographic (`960x600`, 4 s, `Tight` + `libjpeg-turbo` -> `zune-jpeg` SIMD):** `68.06` FPS, `22.4%` container CPU incl. generator (`-72.1%`), `15.54 MB/s`, Rust decode `129.4 us` p50 / `615.8 us` p95.
- **`Explorer.Cua` render frame (`--bench-render`, Radeon RX 7900 XTX, 120 f):** CPU `137.9 / 226.8 / 238.1 us` (p50/p95/p99), GPU pass `16.6 / 17.4 / 17.9 us`, `938,704` ins, `657,474` cycles.

**Rejected:**
- **Polling `recv(in_sock, MSG_DONTWAIT)` on every spin iteration + spinning after idle `poll`/`FUTEX_WAIT` timeouts:** inflated v3 bridge idle CPU to `2.33%` and hot RTT to `461.03 us` p50; moving legacy `in_sock` checks off the fast spin path and only entering the 500 us spin window after real work dropped idle CPU to `0.33%` and hot RTT by 11x.
- **SHM bridge with `xfwm4` software compositing enabled (`use_compositing=true`) + `XDamageReportBoundingBox` on shared `Xlib`/`XCB`:** capped at `902-918` FPS (`poll=1,005-1,172 us`) because `xfwm4` redirected windows through a software copy and 1 ms GLib repaint timer; disabling software compositing when `/dev/dri` is absent raised `XDamageReportNonEmpty` delivery from `897/s` to `40,616/s` and end-to-end GPU throughput to `16,728.3` FPS median (`1,865.5` FPS full-screen).
- **Raising `Xtigervnc` `FrameRate` (`vncconfig -set FrameRate=1000`):** rejected by `Xtigervnc 1.12.0` (`setting param FrameRate=1000 failed`), capping VNC at ~60-68 FPS.
- **Hardware H.264/HEVC WebRTC (e.g. `tailremote`):** `trycua/xfce-cua` has no `/dev/dri` GPU device, and software video encoding adds latency and CPU overhead vs zero-copy SHM.
- **ZRLE-only (`16`, compression level 1) without `Tight`:** hit `59.7` FPS / `4.3%` CPU on flat UI, but dropped to `24.2` FPS at `74.5%` container CPU (`37.1 MB/s`) on the `960x600` photographic workload.
- **Raw-only (`0`) + `CopyRect`:** hit `58.9` FPS / `20.0%` container CPU on `960x600` photographic, but saturated `129.4 MB/s` and `11.0%` host JS CPU (unsuitable for remote daemons).
- **Direct container bridge TCP (`172.17.0.x:5901`):** `63.1` FPS / `19.9%` container / `2.5%` host JS on `Tight+TurboJPEG` vs `63.0` FPS / `19.2%` / `1.9%` over `docker exec` stdio; required bridge networking and an extra `inspect` call for no CPU win.

## Sub-1 ms Zen, Find, Settings, Platinum and Agent Graph frames

Seven targeted cuts bring Zen mid-flight transitions, Find, Settings, Mac OS 9 Platinum, Agent Graph views, and Glass/Aero Explorer views cleanly under the 1 ms UI-thread p95 budget without changing any pixel.

- **GPU pane batch overlap (`hexu-ui/src/pane/gpu.rs`):** [gpu.rs](https://github.com/maci0/hexu-ui/blob/main/src/pane/gpu.rs) pairs each sub-area in `Batch::areas` with its triangle index range and rejects non-overlapping batches by bounding box before checking triangles, removing quadratic `tris_overlap_areas` scans on dense views such as `PlatinumSettings`.
- **Zen mid-flight retention (`hexu-ui/src/pane.rs`, `hexu-ui/src/ui/app_frame.rs`, `hexu-ui/src/ui/sidebar.rs`, `hexu-ui/src/ui/explorer.rs`):** [pane.rs](https://github.com/maci0/hexu-ui/blob/main/src/pane.rs) adds `show_sliding` (horizontal clip narrowing only while `clip.width() < place.width()`) and tracks `drawn_x` on `Kept` so sliding docks and contained chat rows stay retained during the Zen dock slide instead of forcing direct repaints via `paint_direct`.
- **Find retention (`hexu-ui/src/ui/find.rs`, `hexu-ui/src/ui/page.rs`, `hexu-ui/src/ui/timeline/view.rs`, `hexu-ui/src/ui/timeline/rows.rs`, `hexu-ui/src/flow.rs`):** Non-split Find renders its overlay bar outside `Pane::Conversation`, keys `Pane::Conversation` on `Find::render_key()`, tracks queued scroll frames via `Find::scrolled`, and keeps the other six panels retained on steady Find frames (`flow::is_drawer_moving` keeps `overview_drawer` direct while fading).
- **Settings and Mac OS 9 Platinum (`hexu-ui/src/ui/settings.rs`, `hexu-ui/src/macos9.rs`, `hexu-ui/src/ui/page.rs`):** [settings.rs](https://github.com/maci0/hexu-ui/blob/main/src/ui/settings.rs) retains the Settings header, left nav, Appearance theme grid, and below-grid cards with `Part::exact_clip` so offscreen theme previews stay culled while nav hover skips body repaints; [page.rs](https://github.com/maci0/hexu-ui/blob/main/src/ui/page.rs) retains the Mac OS 9 tab rail in `Pane::Chrome`; [macos9.rs](https://github.com/maci0/hexu-ui/blob/main/src/macos9.rs) batches `caption`'s outer and inner bevels into one `Mesh`.
- **Agent Graph views and scratch reuse (`hexu-ui/src/ui/agent_graph.rs`, `hexu-ui/src/ui/agent_graph/atlas.rs`, `hexu-ui/src/ui/agent_graph/views.rs`, `hexu-ui/src/ui/agent_graph/views/art.rs`):** Static backdrop art (`valley`, `finder`, `rack`, `silk`, `vents`, `meter`) caches pre-tessellated `Arc<Mesh>` keyed on rect, tessellation options, and theme colors; each ambient tile retains via `pane::area`; `View` reuses per-frame scratch buffers, caches row height and axis labels, stores `(radius, radius_sq)` in `NameDiscs`, and pre-reserves `Canvas::planet` geometry.
- **Board and Spydr timeline (`hexu-ui/src/ui/explorer/board.rs`, `hexu-ui/src/ui/spydr/timeline.rs`):** [board.rs](https://github.com/maci0/hexu-ui/blob/main/src/ui/explorer/board.rs) borrows posts and member slices instead of cloning per visible post; [timeline.rs](https://github.com/maci0/hexu-ui/blob/main/src/ui/spydr/timeline.rs) uses `paint_cached_text` on ruler ticks and rows.

### Whole-frame measurements

Baseline is `origin/main` at `c9596fe2`. Both binaries are locked `release` builds with `--features bench`, measured in four balanced AB/BA pairs at 1280x820 on Linux (Ryzen 9 9950X, Radeon RX 7900 XTX, load 4.35-5.35). GPU panes run 240 measured frames per scene; CPU fallback (`HEXU_UI_BENCH_SHAPES=1`) runs 120 measured frames. Triples are median `p50/p95/p99` across the four runs (baseline → optimized). CPU covers layout through submission; GPU covers the render pass. Worker thread count is unchanged.

Peak RSS across the 20 scenes: GPU panes `290.5 → 291.1 MiB`; CPU fallback `289.8 → 290.7 MiB`.

**GPU panes (`wgpu`, 4 balanced AB/BA pairs, 240 frames):**

| Scene | CPU µs (p50/p95/p99) | GPU µs (p50/p95/p99) | Ins p50 (M) | Cyc p50 (M) |
| --- | ---: | ---: | ---: | ---: |
| ZenFlight | 532/1,206/1,579 → 298/817/1,446 | 16/17/17 → 16/19/19 | 2.06 → 1.48 | 2.58 → 1.40 |
| DenseFind | 1,165/2,084/2,541 → 124/572/1,855 | 24/25/25 → 21/21/21 | 8.21 → 0.58 | 5.56 → 0.56 |
| Settings | 83/823/1,174 → 79/446/649 | 20/20/20 → 20/20/20 | 0.42 → 0.42 | 0.38 → 0.35 |
| PlatinumSettings | 90/873/1,319 → 87/464/945 | 23/23/23 → 22/23/23 | 0.46 → 0.44 | 0.39 → 0.38 |
| Platinum | 148/397/635 → 147/305/542 | 17/17/17 → 16/16/16 | 0.75 → 0.69 | 0.71 → 0.68 |
| PlatinumBoard | 144/372/602 → 139/311/466 | 16/16/16 → 15/16/16 | 0.74 → 0.69 | 0.68 → 0.64 |
| GraphOrbit | 244/521/659 → 208/393/800 | 32/33/33 → 32/33/33 | 1.77 → 1.72 | 1.20 → 1.01 |
| GraphNear | 370/770/962 → 353/575/986 | 41/42/42 → 41/41/42 | 2.65 → 2.58 | 1.76 → 1.69 |
| GraphGuild | 75/234/385 → 69/178/326 | 24/24/24 → 22/22/22 | 0.46 → 0.43 | 0.33 → 0.31 |
| GraphPlatinum | 63/303/722 → 66/235/492 | 17/17/17 → 16/19/19 | 0.42 → 0.43 | 0.28 → 0.30 |
| GraphSortie | 80/471/776 → 80/403/741 | 21/21/21 → 18/19/19 | 0.44 → 0.41 | 0.36 → 0.35 |
| GraphSpydr | 76/337/541 → 77/296/503 | 21/21/21 → 17/18/19 | 0.46 → 0.42 | 0.32 → 0.35 |
| GlassSortie | 176/457/629 → 196/537/1,062 | 17/17/17 → 17/17/17 | 0.93 → 0.92 | 0.84 → 0.94 |
| GlassBoard | 189/415/623 → 204/499/780 | 17/17/17 → 17/17/17 | 0.97 → 0.96 | 0.89 → 0.95 |
| GlassSpydr | 189/417/705 → 207/496/933 | 21/22/22 → 21/22/22 | 0.99 → 0.99 | 0.89 → 0.95 |
| AeroSortie | 172/471/752 → 181/447/762 | 17/17/17 → 17/17/17 | 0.89 → 0.88 | 0.81 → 0.87 |
| AeroBoard | 178/454/644 → 182/429/698 | 17/17/17 → 17/17/17 | 0.93 → 0.92 | 0.84 → 0.89 |
| AeroSpydr | 203/477/730 → 200/461/754 | 21/22/22 → 21/21/22 | 1.02 → 1.02 | 0.95 → 0.97 |
| LiquidGlass | 203/456/752 → 210/541/1,140 | 19/19/19 → 19/19/19 | 0.97 → 0.97 | 0.96 → 0.96 |
| VistaAero | 193/445/666 → 201/511/764 | 19/19/19 → 19/20/20 | 0.93 → 0.93 | 0.92 → 0.95 |

**CPU fallback (`HEXU_UI_BENCH_SHAPES=1`, 4 balanced AB/BA pairs, 120 frames):**

| Scene | CPU µs (p50/p95/p99) | GPU µs (p50/p95/p99) | Ins p50 (M) | Cyc p50 (M) |
| --- | ---: | ---: | ---: | ---: |
| ZenFlight | 490/727/1,048 → 387/643/991 | 17/20/21 → 17/20/21 | 3.14 → 2.49 | 2.51 → 1.93 |
| DenseFind | 955/1,521/1,977 → 335/1,109/1,300 | 24/25/25 → 24/24/24 | 8.27 → 0.87 | 4.74 → 1.58 |
| Settings | 162/761/1,038 → 139/359/724 | 21/21/21 → 21/21/21 | 0.50 → 0.51 | 0.80 → 0.66 |
| PlatinumSettings | 164/851/1,093 → 135/376/490 | 20/21/21 → 20/21/21 | 0.51 → 0.49 | 0.80 → 0.61 |
| Platinum | 162/433/704 → 135/259/382 | 24/24/24 → 24/24/24 | 0.82 → 0.78 | 0.75 → 0.67 |
| PlatinumBoard | 163/349/670 → 150/258/420 | 24/24/24 → 23/24/24 | 0.81 → 0.77 | 0.80 → 0.72 |
| GraphOrbit | 418/727/1,292 → 371/520/643 | 34/34/34 → 34/34/34 | 3.64 → 3.48 | 2.11 → 1.88 |
| GraphNear | 696/1,086/1,389 → 631/937/1,316 | 42/43/43 → 42/43/43 | 6.32 → 6.32 | 3.54 → 3.26 |
| GraphGuild | 116/211/285 → 114/195/370 | 30/30/31 → 26/27/27 | 0.56 → 0.53 | 0.57 → 0.55 |
| GraphPlatinum | 117/293/597 → 110/265/563 | 32/35/35 → 31/31/31 | 0.49 → 0.55 | 0.56 → 0.53 |
| GraphSortie | 170/477/656 → 146/322/487 | 26/26/26 → 24/24/24 | 0.50 → 0.50 | 0.77 → 0.72 |
| GraphSpydr | 132/242/412 → 119/248/528 | 26/26/26 → 23/23/23 | 0.51 → 0.50 | 0.64 → 0.59 |
| GlassSortie | 199/439/606 → 188/358/507 | 17/18/18 → 17/18/18 | 0.92 → 0.92 | 0.95 → 0.90 |
| GlassBoard | 177/328/464 → 193/338/636 | 17/18/18 → 17/18/18 | 0.93 → 0.93 | 0.88 → 0.92 |
| GlassSpydr | 185/320/601 → 157/304/479 | 22/22/22 → 22/22/22 | 0.99 → 0.99 | 0.91 → 0.78 |
| AeroSortie | 210/433/766 → 162/319/529 | 17/18/18 → 17/18/18 | 0.88 → 0.89 | 0.97 → 0.80 |
| AeroBoard | 179/319/461 → 181/283/423 | 17/18/18 → 17/18/18 | 0.90 → 0.90 | 0.89 → 0.86 |
| AeroSpydr | 189/431/574 → 160/321/719 | 21/21/21 → 21/21/21 | 1.01 → 1.01 | 0.94 → 0.78 |
| LiquidGlass | 222/494/717 → 186/304/488 | 19/20/20 → 19/20/20 | 0.92 → 0.92 | 1.07 → 0.92 |
| VistaAero | 218/463/721 → 195/358/503 | 19/19/19 → 19/19/19 | 0.89 → 0.89 | 1.07 → 0.90 |

### Verification and rejected variants

- **Verification:** `hexu-ui --bench-digest` matched `c9596fe2` on all 1,363 frames (0 diffs). Xvfb screenshot captures (`HEXU_UI_SCRIPT` + `HEXU_UI_SHOTS`) across Mac OS 9, Dark, Light, Vista Aero, Liquid Glass, Settings, Agent Graph, and Spydr on `wgpu`, Vulkan `llvmpipe`, and `glow` matched byte for byte on all 36 `base == cand` pairs and all 18 `cand kept == anew` pairs (`AE=0`). `cargo test --locked --bin hexu-ui` passed 2,568 tests (0 failed, 5 ignored), and all five new work-count and cache tests failed on planted faults. macOS and Windows were not run locally.
- **Rejected:** Unconditionally setting `wide = full` in `pane::show_sliding` broke `static_cb` folding at rest (`draws: groups` jumped from 720 to 4,560 and 949 digest frames differed); replacing feathered `rect_stroke` with crisp `edge()` on `macos9::caption` Minimize/Maximize icons shifted 32 anti-aliased pixels; wrapping `settings::theme_grid` in a default `pane::row` (with vertical `MARGIN` expansion) painted all 17 theme previews on viewport resize instead of only visible ones.

## Tab groups, agent trees and Find

The [tab strip](https://github.com/maci0/hexu-ui/blob/main/src/ui/tabs.rs) borrows IDs and the member slices of unfiltered groups. Pinned and filtered members still follow the original ordering rules. Header actions and drag reordering can change membership during a frame, so those paths take an owned snapshot.

The [subagent index](https://github.com/maci0/hexu-ui/blob/main/src/subagents.rs) stores sibling IDs in contiguous ranges and shares one root name across descendants. [Find](https://github.com/maci0/hexu-ui/blob/main/src/ui/find.rs) streams character and byte offsets, uses `memchr2` for sparse ASCII candidates and compacts matching rows as the query grows. The x86-64 binary includes SSE2 and AVX2 implementations of the scan. For queries over 32 characters in non-ASCII text, Knuth–Morris–Pratt matching bounds the work on repeated prefixes.

### Whole frames and memory

The baseline is [#254](https://github.com/maci0/hexu/pull/254) at `d000bdce`. Locked release builds use the `bench` feature. Arrows show baseline → optimized, using the median of each build’s runs. The shared host has a Ryzen 9 7950X with a Radeon RX 7900 XTX, Mesa 26.3.2 and Linux 7.3.10. Benchmark processes use at most 3 GiB each with swap disabled.

The [render cases](https://github.com/maci0/hexu-ui/blob/main/src/bench/render.rs) run on four logical CPUs at 1280×820, with 40 warmup frames followed by 360 measured frames. There are four pairs, two starting with each build. The four CPUs were selected by sampling idle time before the run. Triples give p50/p95/p99. CPU includes layout through submission. GPU covers the render pass.

| Scene | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: |
| GroupedTabs | 548/756/920 → 417/565/625 | 33/33/34 → 33/33/34 | 6.34/6.75/6.92 → 4.56/4.97/5.14 | 2.67/3.66/4.39 → 2.02/2.69/2.89 |
| OpenTabs | 445/633/723 → 410/489/607 | 33/33/34 → 33/33/34 | 4.18/4.59/4.75 → 4.02/4.43/4.59 | 2.16/3.06/3.46 → 1.99/2.31/2.65 |
| LongFind | 588/813/905 → 563/733/824 | 43/44/45 → 43/44/45 | 5.14/5.23/5.23 → 5.13/5.21/5.22 | 2.88/3.93/4.23 → 2.77/3.31/3.60 |
| DenseFind | 824/1,033/1,183 → 773/1,167/1,619 | 51/52/53 → 51/52/53 | 8.47/8.49/8.50 → 8.24/8.26/8.27 | 4.06/5.06/5.70 → 3.83/5.64/7.53 |
| LongChat | 675/949/1,079 → 672/870/1,121 | 35/36/37 → 35/36/37 | 6.10/6.57/6.74 → 6.10/6.55/6.73 | 3.24/4.41/5.10 → 3.24/4.12/5.18 |
| Sidebar | 130/211/261 → 124/199/235 | 28/28/29 → 28/28/29 | 0.57/0.99/1.17 → 0.57/0.99/1.17 | 0.56/0.96/1.18 → 0.54/0.93/1.09 |
| Conversation | 159/245/312 → 144/210/238 | 35/35/36 → 35/35/36 | 0.64/1.17/1.21 → 0.64/1.17/1.22 | 0.69/1.11/1.35 → 0.65/0.98/1.08 |

The 2,000-tab scene with 1,999 tabs in a collapsed group went from 2,404/2,537/2,706 to 404/537/705 allocation calls per frame. The scene with 500 ungrouped tabs went from 1,450/1,616/1,752 to 950/1,083/1,251. Peak RSS over the seven scenes was 185,166 → 185,712 KiB. Both tab scenes improved at all three CPU percentiles. DenseFind improved at p50 but regressed at p95 and p99. LongChat p99 also rose.

All 1,363 frame digests matched #254. The task board and palette screenshots matched byte for byte across builds and between retained and fresh draws under Xvfb/glow at the same cursor phase. One baseline pair differed only by the 1×20-pixel blinking cursor. X11 logged two BadWindow messages on exit in each session.

### Calling-thread measurements

The [scale cases](https://github.com/maci0/hexu-ui/blob/main/src/bench.rs) use one logical CPU. The 10K sweep uses the same four pairs as rendering. The 100K measurements use three additional alternating pairs, starting with #254.

Allocation traffic counts bytes across the process, including reallocations. The fixtures use synthetic tabs, agents, workspaces and history rows. Typing and hover costs are per key or frame.

| Case | Size | CPU µs | Instructions (M) | Cycles (M) | Cache misses | Allocated bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `sort.agents` | 10K | 5,460.83 → 4,301.09 | 25.89 → 24.81 | 27.83 → 22.13 | 282,802 → 272,411 | 272,000 → 272,000 |
| `sort.sidebar` | 10K | 10,565.21 → 6,993.99 | 45.96 → 31.32 | 53.89 → 35.90 | 450,699 → 318,685 | 820,970 → 1,082,730 |
| `subagents.chain` | 10K | 7,501.36 → 1,677.14 | 57.92 → 16.90 | 36.80 → 8.58 | 356,374 → 177,088 | 5,756,838 → 2,749,280 |
| `tabs.grouped` | 10K | 1,994.89 → 1,368.09 | 23.68 → 18.37 | 10.06 → 6.90 | 78,910 → 64,052 | 1,186,235 → 946,261 |
| `tabs.broadcast` | 10K | 981.53 → 679.09 | 12.44 → 9.84 | 4.85 → 3.41 | 62,136 → 62,547 | 775,252 → 765,252 |
| `sort.one_workspace` | 10K | 2,808.59 → 2,492.74 | 29.04 → 24.37 | 14.12 → 12.71 | 288,972 → 196,926 | 272,000 → 272,000 |
| `find.type` | 10K | 18,430.92 → 15,639.26 | 167.05 → 166.91 | 90.08 → 78.52 | 500,241 → 482,890 | 39,487,157 → 39,376,762 |
| `subagents.chain` | 100K | 170,344.75 → 75,981.80 | 559.11 → 170.90 | 850.86 → 351.22 | 5,432,858 → 2,868,175 | 47,935,254 → 24,314,016 |
| `tabs.grouped` | 100K | 48,452.27 → 36,399.07 | 227.32 → 177.13 | 249.99 → 189.75 | 1,433,947 → 1,181,347 | 10,845,627 → 8,445,653 |
| `tabs.broadcast` | 100K | 25,274.73 → 25,443.49 | 121.53 → 98.14 | 130.84 → 128.49 | 705,131 → 722,007 | 7,657,444 → 7,557,444 |
| `sort.one_workspace` | 100K | 92,643.61 → 84,308.22 | 346.53 → 278.32 | 477.11 → 430.92 | 4,663,057 → 1,771,184 | 2,720,000 → 2,720,000 |

- Building the 100K subagent chain used 600,058 → 200,023 allocation calls. Peak extra heap for that operation was 30,233,086 → 20,119,840 bytes. Median peak RSS for the 100K sweep was 352,528 → 434,728 KiB.
- [Sorting](https://github.com/maci0/hexu-ui/blob/main/src/state/index.rs) in the single-workspace path compares packed timestamps through seconds, then full strings on ties. Any irregular prefix triggers full comparisons for that sort. The six-byte prefix fits in the padding of the existing 24-byte record on 64-bit targets. [Sidebar grouping](https://github.com/maci0/hexu-ui/blob/main/src/sidebar_tree.rs) carries workspace references through bundling and row construction. Its 10K peak extra heap was 60,661 → 191,733 bytes.
- Sorting 100K agents in one workspace reduced cache misses by 62% while requesting the same 2.72 MB. Multi-send setup at that size took 0.7% more CPU time. Find typing varied across sweeps with little change in instruction count.

The mixed 100K sweep increased median peak RSS by 23%. Individual peaks were 351,904 / 360,040 / 352,528 KiB before and 352,936 / 435,224 / 434,728 KiB after. To separate the operations, three more alternating pairs per case ran in fresh processes, optimized first. Every isolated median fell, but the mixed-run increase remains unexplained.

| 100K case | Peak process RSS (KiB) |
| --- | ---: |
| Build subagent chain | 292,996 → 275,896 |
| Order grouped tabs | 323,760 → 321,552 |
| Set multi-send targets | 351,012 → 349,268 |
| Sort one workspace | 323,520 → 320,648 |

### Narrowing the timestamp optimization

Packing for every workspace slowed the 10K cross-workspace sort in six of eight extra pairs. It took 12.84 → 13.63 ms and 62.21 → 66.83M cycles despite fewer instructions (25.91 → 22.69M). The single-workspace sort took 12.12 → 12.57 ms and 59.42 → 61.08M cycles in the same pairs and improved in five. Only the path that sorts the same records twice keeps packing.

<details>
<summary>Measurements before removing packing from the cross-workspace sort</summary>

A separate 100K sweep on this build under load measured 338.12 → 123.99 ms for the chain, 115.42 → 58.65 ms for tab ordering, 65.28 → 59.76 ms for multi-send and 220.33 → 124.16 ms for the single-workspace sort. Process RSS peaked at 339,716 → 339,484 KiB.

The 960-frame runs started with a one-minute host load of 20 and finished at 40. The launcher paused between pairs when available memory fell below 6 GiB and resumed at 12 GiB. Peak RSS was 181,780 → 180,972 KiB. A second comparison used four less busy cores and 480 measured frames with 185,618 → 184,690 KiB peak RSS. Each build ran first twice across four pairs at each length.

| Scene | Frames | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: | ---: |
| GroupedTabs | 960 | 1,016/1,418/1,750 → 908/1,888/3,973 | 33/34/34 → 33/34/35 | 6.34/6.75/6.92 → 4.56/4.98/5.14 | 4.84/6.74/7.95 → 4.13/7.89/10.73 |
| OpenTabs | 960 | 836/1,224/1,948 → 923/1,892/6,099 | 33/34/34 → 33/34/34 | 4.17/4.59/4.75 → 4.02/4.43/4.60 | 3.89/5.31/6.95 → 4.15/6.71/9.56 |
| LongFind | 960 | 1,679/2,605/3,223 → 1,810/2,825/4,598 | 43/45/45 → 43/45/45 | 4.71/5.18/5.23 → 4.70/5.17/5.22 | 8.02/12.24/14.89 → 8.21/11.72/14.10 |
| DenseFind | 960 | 1,766/2,571/3,738 → 1,977/5,668/10,394 | 51/53/53 → 52/53/53 | 8.46/8.48/8.49 → 8.22/8.25/8.27 | 8.20/10.52/12.50 → 9.08/12.40/13.80 |
| LongChat | 960 | 2,284/3,834/7,262 → 2,122/4,187/15,771 | 35/37/37 → 35/37/37 | 5.39/6.43/6.62 → 5.38/6.40/6.62 | 10.38/14.81/16.48 → 9.65/15.61/18.64 |
| Sidebar | 960 | 209/501/909 → 216/560/951 | 28/28/29 → 28/28/29 | 0.57/0.98/1.17 → 0.57/0.98/1.17 | 0.81/1.80/2.34 → 0.82/1.82/2.23 |
| Conversation | 960 | 216/524/895 → 232/726/1,884 | 35/35/36 → 35/36/36 | 0.58/1.13/1.21 → 0.58/1.13/1.21 | 0.85/1.98/2.59 → 0.90/2.17/3.00 |
| GroupedTabs | 480 | 512/577/692 → 403/472/532 | 33/34/34 → 33/34/34 | 6.34/6.75/6.92 → 4.56/4.97/5.14 | 2.54/2.85/3.11 → 1.99/2.33/2.53 |
| OpenTabs | 480 | 420/506/655 → 405/473/534 | 33/34/34 → 33/34/34 | 4.17/4.59/4.75 → 4.02/4.43/4.59 | 2.07/2.42/3.09 → 2.00/2.31/2.51 |
| LongFind | 480 | 528/596/717 → 530/578/641 | 43/44/45 → 43/44/45 | 4.76/5.21/5.23 → 4.76/5.20/5.22 | 2.62/2.87/3.46 → 2.64/2.86/3.06 |
| DenseFind | 480 | 757/791/908 → 761/852/978 | 51/52/53 → 51/53/53 | 8.46/8.49/8.49 → 8.23/8.25/8.27 | 3.82/3.92/4.21 → 3.84/4.21/4.78 |
| LongChat | 480 | 585/700/874 → 580/663/714 | 35/36/37 → 35/37/37 | 5.94/6.51/6.64 → 5.93/6.50/6.63 | 2.88/3.24/4.17 → 2.85/3.09/3.21 |
| Sidebar | 480 | 124/197/240 → 123/194/230 | 28/28/29 → 28/29/30 | 0.57/0.99/1.17 → 0.57/0.99/1.17 | 0.54/0.92/1.05 → 0.54/0.91/1.03 |
| Conversation | 480 | 135/206/222 → 137/205/219 | 35/36/36 → 35/36/36 | 0.59/1.17/1.21 → 0.59/1.17/1.21 | 0.59/0.95/1.02 → 0.61/0.95/1.02 |

Under load, grouped tabs used fewer instructions and improved at p50, but p95 rose from 1,418 to 1,888 µs. The 500 open tabs and both Find scenes also had higher tail latency. On less busy cores, grouped and open tab p95 fell. DenseFind p95 remained higher at 791 → 852 µs.

</details>

Run the large cases with the [instrumented release build](#whole-frames).

```sh
../hexu-ui/target/release/hexu-ui --bench-scale tabs.grouped=100000,tabs.broadcast=100000,sort.one_workspace=100000,subagents.chain=100000
HEXU_UI_FRAMES=360 HEXU_UI_SCENES=GroupedTabs,OpenTabs,Conversation,LongChat,LongFind,DenseFind,Sidebar ../hexu-ui/target/release/hexu-ui --bench-render
```

### Earlier comparisons

A first version used an eight-byte timestamp key and deferred reading hidden command-palette metadata. The extra key grew every sort record from 24 to 32 bytes. In four balanced 10K pairs the agent sort rose from 4.20 to 4.35 ms and palette typing rose from 2.89 to 3.12 ms. The final build packs the key into six bytes and restores the original palette matcher.

The isolated 10K sort model took 0.74 → 0.78 ms with bytewise comparison of compact keys and 0.74 → 0.50 ms with a numeric comparison. Interleaving key construction with the initial lookup took 0.79 ms with bytewise comparison. A 100K model with two sorts took 34.7 → 24.1 ms with the numeric key. This measures sorting padded records, excluding workspace rebuilds. The complete app measurements above include those rebuilds.

<details>
<summary>Earlier frame measurements and controls</summary>

The first tests under load used three alternating pairs of 360 frames per scene. One-minute host load was about 22–30. This build still retried long Unicode matches at each candidate and reserved one extra root slot. Three subsequent pairs used 480 frames after those two changes. The last four pairs used 960 frames, with each build going first twice. All three comparisons use #254 as the baseline. Timing varied even on controls with similar instruction counts.

| Scene | Frames | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: | ---: |
| GroupedTabs | 360 | 554/704/822 → 422/563/636 | 33/33/34 → 33/34/34 | 6.34/6.75/6.92 → 4.56/4.97/5.14 | 2.73/3.49/4.12 → 2.05/2.74/3.12 |
| OpenTabs | 360 | 456/640/832 → 417/614/672 | 33/34/34 → 33/34/34 | 4.18/4.59/4.75 → 4.03/4.44/4.60 | 2.21/3.10/3.47 → 2.04/3.02/3.31 |
| LongFind | 360 | 646/942/1,469 → 626/1,069/1,352 | 43/45/45 → 43/44/45 | 5.14/5.22/5.23 → 5.13/5.22/5.23 | 3.20/4.52/7.26 → 3.10/5.31/6.67 |
| DenseFind | 360 | 839/1,259/1,573 → 822/1,132/1,487 | 51/53/53 → 51/53/53 | 8.47/8.49/8.49 → 8.21/8.26/8.27 | 4.18/5.60/6.26 → 4.10/5.55/7.36 |
| LongChat | 360 | 1,133/3,083/3,501 → 751/1,244/1,588 | 35/37/37 → 35/37/37 | 6.10/6.57/6.74 → 6.10/6.56/6.73 | 5.46/15.28/16.85 → 3.63/5.92/7.81 |
| Sidebar | 360 | 149/238/270 → 137/226/260 | 28/29/29 → 28/28/30 | 0.57/0.99/1.17 → 0.57/0.99/1.17 | 0.63/1.07/1.26 → 0.60/1.05/1.21 |
| Conversation | 360 | 168/271/387 → 153/233/270 | 35/35/36 → 35/36/36 | 0.64/1.17/1.22 → 0.64/1.17/1.21 | 0.75/1.24/1.78 → 0.67/1.06/1.30 |
| GroupedTabs | 480 | 504/575/704 → 397/512/614 | 33/34/34 → 33/34/34 | 6.34/6.75/6.92 → 4.56/4.97/5.14 | 2.59/2.89/3.17 → 2.03/2.48/2.84 |
| OpenTabs | 480 | 410/479/611 → 390/482/685 | 33/34/34 → 33/34/34 | 4.18/4.59/4.75 → 4.00/4.41/4.57 | 2.10/2.39/2.79 → 2.00/2.41/2.86 |
| LongFind | 480 | 539/657/978 → 537/618/776 | 43/45/45 → 43/44/45 | 4.77/5.21/5.23 → 4.76/5.21/5.23 | 2.77/3.24/3.63 → 2.75/3.12/3.51 |
| DenseFind | 480 | 749/791/896 → 728/836/1,046 | 51/53/53 → 51/53/53 | 8.48/8.51/8.51 → 8.19/8.25/8.26 | 3.89/4.10/4.41 → 3.80/4.04/4.76 |
| LongChat | 480 | 576/669/754 → 588/702/864 | 35/37/37 → 35/36/37 | 5.94/6.51/6.64 → 5.94/6.51/6.64 | 2.92/3.27/3.51 → 2.98/3.33/3.88 |
| GroupedTabs | 960 | 496/571/666 → 390/464/538 | 33/33/34 → 33/33/34 | 6.34/6.75/6.92 → 4.56/4.97/5.14 | 2.57/2.90/3.20 → 2.00/2.37/2.71 |
| OpenTabs | 960 | 405/472/587 → 390/467/553 | 33/33/34 → 33/33/34 | 4.17/4.59/4.75 → 4.00/4.41/4.57 | 2.09/2.43/2.79 → 2.00/2.40/2.69 |
| DenseFind | 960 | 732/780/869 → 723/851/1,025 | 51/52/53 → 51/52/53 | 8.46/8.51/8.51 → 8.21/8.26/8.28 | 3.85/4.05/4.46 → 3.79/4.06/4.45 |
| LongChat | 960 | 542/660/855 → 550/649/769 | 35/36/37 → 35/36/37 | 5.39/6.42/6.62 → 5.39/6.42/6.62 | 2.76/3.14/3.82 → 2.78/3.16/3.44 |

The earlier 100K sweep under load took 332.75 → 148.13 ms for the subagent chain, 115.91 → 82.88 ms for tab ordering, 66.99 → 61.35 ms for multi-send and 220.46 → 112.13 ms for sorting within a workspace. After sizing links exactly, a lighter-load run took 131.49 → 62.68 ms, 33.71 → 32.54 ms, 21.50 → 20.11 ms and 75.17 → 72.54 ms respectively.

</details>

### Isolated work and rejected variants

These Linux `rustc -O` probes exercise extracted routines or simplified data models on one logical CPU. They exclude rendering, I/O and command delivery. Times are medians of three alternating pairs unless noted.

| Operation | Synthetic input | #254 → optimized |
| --- | --- | ---: |
| [Build strip entries](https://github.com/maci0/hexu-ui/blob/main/src/tabs_layout.rs) from existing tab IDs | 100K tabs, 99,999 in one group | 11.76 → 5.03 ms |
| [Set up multi-send](https://github.com/maci0/hexu-ui/blob/main/src/state/tabs.rs), including target count and subscription IDs | 100K targets in reverse order | 66.98 → 27.74 ms |
| Reopen active tabs, two pairs | 10K open and 10K closed | 120–139 → 2.55–2.96 ms |
| [Prepare work card and select edits](https://github.com/maci0/hexu-ui/blob/main/src/ui/timeline/work_card.rs) | 10K rows, one expanded file | 9,289 → 41 µs |
| Same, three expanded files | 10K rows | 14,287 → 178 µs |
| Same, three collapsed files | 10K rows | 149 → 68 µs |
| Find sparse matches in ASCII | 1 MB with 1,000 matches | 727 → 32 µs |
| Find an absent ASCII query | 1 MB | 24.1 → 25.4 µs |
| Find `te` in mixed-script text | 10K repetitions of `test: Grüße 東京` | 1,378 → 464 µs |
| Find 1,000 `é` characters followed by `x` | 50K repetitions of `É` | 2,262 → 362 µs |
| Find 100 consecutive `é` characters | Same text | 339 → 390 µs |
| Find `éx` | Same text | 445 → 656 µs |

- Strip construction used 100,005 → 5 allocation calls and requested 6,565,963 → 3,277,099 bytes. Each process dropped one warmup sample and took the median of five runs. The full `tabs.grouped` command also assembles the workspace tab list and returns an owned order.
- Multi-send validates targets once and deduplicates by the stable address of each agent during the immutable borrow. Later subscriptions recheck membership. A separate standard hash set of borrowed strings took 10.5–12.4 ms for validation alone versus 7.3–7.8 ms before. Bulk reopening moves IDs out of the closed set, filters the batch against existing tabs and keeps pending cancellations closed.
- Work cards borrow paths and edit rows. They collect detail IDs on clicks. If row IDs repeat, the expanded diff still includes every matching row in the original order.
- Scanning short file names with a scalar loop slowed two runs from 303/356 to 404/457 µs. Keeping extra title prefixes cut a three-query lookup model from 856 to 353 µs but retained another 100 KB per 10K agents and required additional invalidation. The final version omits both variants.
- A 32-byte scalar chunk scan slowed dense Find matches from 490 to 646 µs and short matches from 18 to 25 ns.
- An intermediate streaming search retried prefixes on every near miss. For the 1,001-character query above, replacing it with Knuth–Morris–Pratt reduced the number of character folds from 49,549,500 to 50,000 and time from 275,879 to 321 µs. Dense 100-character matches took 276 → 347 µs in this separate comparison. The prefix table uses one temporary machine word per query character.
- The first agent index reserved space only for children, forcing a reallocation for the root. Reserving one more slot reduced requested bytes from 3,549,160 to 2,749,280 in the 10K chain model. With 100K children under two roots that slot was still insufficient. Sizing after discovery cut the retained array from 200,002 to 100,002 slots (8,000,080 → 4,000,080 bytes).
- Differential probes matched 100,000 Find cases, 100,000 timestamp comparisons, 10,000 trees with cycles and missing parents and 4,950 edit selections with repeated IDs. Deliberately restoring extra copies, over-allocation, repeated folding, incorrect offsets or a truncated time key failed the corresponding guards.

## Tab drawing and agent lists

The [tab strip](https://github.com/maci0/hexu-ui/blob/main/src/ui/tabs.rs) borrows IDs for layout, indexes groups once per pass and builds a new drag order only when a tab or group moves. Settled tabs beyond the 48-pixel margin around the clip skip title and icon painting unless active, focused, hovered or showing a menu. Keyboard actions, drag geometry, accessibility and selection still run.

Fitting skips sorting when all widths exceed the first share and the minimum width is at least that share. The Linux x86-64 release emits vector `minps` instructions for clamping.

### Release frame measurements

Arrows compare the baseline to the optimized build. The baseline is [#249](https://github.com/maci0/hexu/pull/249) at `fc5f9cde`. The shared host runs Linux 7.3.10 with a Ryzen 9 7950X, Radeon RX 7900 XTX, Mesa 26.3.2 and Rust 1.100.1. Locked release builds use the `bench` feature. Each run starts with 40 warmup frames. Frame comparisons use medians of three alternating pairs except for the 1,920-frame LongChat check, which uses four pairs, two in each order. Benchmark processes have a 3 GiB limit and no swap. The 960-frame pairs start with the optimized build.

The [render cases](https://github.com/maci0/hexu-ui/blob/main/src/bench/render.rs) use four logical CPUs and 1280×820 pixels. CPU covers layout through submission. GPU covers only the render pass. Triples give p50/p95/p99.

| Scene | Frames | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: | ---: |
| OpenTabs | 150 | 690/764/857 → 407/515/628 | 16/17/17 → 16/17/17 | 6.88/7.28/7.45 → 4.17/4.58/4.75 | 3.53/3.91/4.38 → 2.04/2.54/2.73 |
| GroupedTabs | 150 | 606/695/781 → 511/596/653 | 16/17/17 → 16/17/17 | 7.70/8.11/8.28 → 6.41/6.75/6.92 | 3.08/3.53/3.95 → 2.60/3.02/3.33 |
| LongChat | 150 | 662/779/861 → 620/762/817 | 17/18/18 → 17/18/18 | 6.36/6.64/6.76 → 6.35/6.63/6.75 | 3.25/3.86/4.28 → 3.08/3.62/4.07 |
| LongFind | 150 | 571/650/720 → 551/648/694 | 21/22/22 → 21/22/22 | 5.15/5.23/5.23 → 5.15/5.23/5.23 | 2.89/3.25/3.70 → 2.81/3.11/3.52 |
| OpenTabs | 480 | 701/817/1,008 → 413/497/582 | 16/17/17 → 16/33/34 | 6.88/7.29/7.46 → 4.17/4.59/4.75 | 3.59/4.14/4.52 → 2.09/2.51/2.86 |
| GroupedTabs | 480 | 616/733/912 → 505/644/785 | 16/17/17 → 16/17/17 | 7.71/8.12/8.29 → 6.34/6.75/6.92 | 3.15/3.58/4.15 → 2.58/3.20/3.95 |
| LongChat | 480 | 595/699/825 → 594/777/881 | 17/18/18 → 17/18/18 | 5.94/6.52/6.65 → 5.94/6.51/6.64 | 2.99/3.39/3.93 → 2.97/3.78/4.47 |
| LongFind | 480 | 545/676/807 → 533/600/706 | 21/22/22 → 21/22/22 | 4.76/5.21/5.23 → 4.77/5.21/5.23 | 2.79/3.30/3.97 → 2.73/3.05/3.52 |
| OpenTabs | 960 | 704/843/1,081 → 412/493/582 | 16/17/17 → 16/17/17 | 6.88/7.29/7.46 → 4.18/4.59/4.75 | 3.60/4.28/5.49 → 2.08/2.48/2.85 |
| LongChat | 960 | 579/742/893 → 570/732/1,232 | 17/18/18 → 17/35/36 | 5.40/6.43/6.63 → 5.39/6.42/6.62 | 2.87/3.66/4.42 → 2.85/3.62/6.00 |
| LongChat | 1920 | 282/659/847 → 285/682/815 | 17/26/27 → 17/34/35 | 2.58/6.28/6.55 → 2.58/6.28/6.55 | 1.39/3.20/4.01 → 1.41/3.34/3.99 |
| Conversation | 150 | 158/215/233 → 158/208/248 | 17/17/18 → 17/17/18 | 0.74/1.20/1.22 → 0.74/1.20/1.21 | 0.75/1.02/1.13 → 0.74/0.97/1.04 |
| Sidebar | 150 | 127/199/225 → 122/197/224 | 14/14/14 → 14/14/14 | 0.57/1.00/1.17 → 0.57/1.00/1.17 | 0.57/0.97/1.10 → 0.55/0.95/1.09 |

- OpenTabs redraws 500 ungrouped tabs. Allocation calls per frame went from 4,493/4,626/4,795 to 1,450/1,583/1,752 over 480 frames. GroupedTabs redraws 2,000 tabs with all but one collapsed into one chip. Its median allocation count went from 4,408 to 2,404 over 480 frames. Geometry and input still visit the full strip.
- The 480-frame OpenTabs GPU p95 increased from 17 to 33 µs despite unchanged shape, job and mesh byte percentiles. LongChat CPU p95 increased from 699 to 777 µs with nearly identical instruction counts. The OpenTabs GPU increase disappeared in the 960-frame repeat. LongChat CPU p99 rose from 893 to 1,232 µs in that run. Over 1,920 frames its p99 fell slightly, but p95 remained higher for both CPU and GPU. The data show no consistent LongChat gain. Compare builds at equal run lengths because the proportion of frames repainting the conversation varies.
- Peak RSS was 187,112 → 185,140 KiB across the six scenes, 187,452 → 185,728 KiB across the four 480-frame scenes and 145,592 → 144,112 KiB across the two 960-frame scenes. The separate LongChat check used 145,142 → 144,398 KiB.
- All 1,363 frame digests matched. The task board and command palette screenshots matched byte for byte across builds and between retained and fresh draws under Xvfb/glow. Both X11 sessions logged two BadWindow messages on exit. Seven guards caught seven deliberately introduced faults in a separate test copy. Disabling the culling guard painted 256 titles in a 920-pixel strip and failed the visibility test.

### Tab operations at scale

[Scale cases](https://github.com/maci0/hexu-ui/blob/main/src/bench.rs) run on one logical CPU and measure the calling thread. Allocated bytes include reallocations across the process. The fixture uses synthetic data, with no live sessions. The first two sizes alternate three times per build, interleaved with render runs. Size counts tabs for tab operations, agents for sorting and chain construction, workspaces and files for the palette, and rows for chat hover. The 100K repeat uses five alternating pairs, starting with the optimized binary, without interleaved rendering.

| Operation | Size | CPU ms | Instructions (M) | Cycles (M) | Cache misses | Allocated bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `tabs.grouped` | 10K | 2.53 → 1.97 | 30.89 → 23.68 | 13.39 → 10.36 | 139,322 → 76,777 | 1,495,125 → 1,186,235 |
| `tabs.broadcast` | 10K | 0.86 → 0.83 | 12.39 → 12.44 | 4.48 → 4.27 | 61,932 → 61,918 | 775,252 → 775,252 |
| `tabs.close_others` | 10K | 3.61 → 2.75 | 40.32 → 27.59 | 19.13 → 14.54 | 232,484 → 149,946 | 1,399,529 → 970,088 |
| `sort.one_workspace` | 10K | 2.48 → 2.57 | 29.02 → 29.04 | 13.10 → 13.61 | 288,261 → 286,091 | 272,000 → 272,000 |
| `sort.agents` | 10K | 5.12 → 5.10 | 25.91 → 25.86 | 27.38 → 27.26 | 272,619 → 264,608 | 272,000 → 272,000 |
| `subagents.chain` | 10K | 5.31 → 5.65 | 57.94 → 57.92 | 28.21 → 30.00 | 360,487 → 368,764 | 5,756,838 → 5,756,838 |
| `palette.type` | 10K | 4.37 → 4.18 | 20.08 → 20.08 | 23.55 → 22.25 | 185,184 → 186,885 | 2,145,287 → 2,145,287 |
| `frame.hover` | 10K | 0.45 → 0.44 | 5.68 → 5.67 | 2.39 → 2.32 | 70,645 → 72,717 | 1,034,555 → 1,034,549 |
| `tabs.grouped` | 100K | 74.08 → 44.89 | 300.94 → 227.89 | 373.42 → 227.78 | 1,980,163 → 1,419,244 | 14,034,517 → 10,845,627 |
| `tabs.broadcast` | 100K | 24.87 → 25.40 | 122.85 → 122.53 | 127.60 → 132.69 | 709,435 → 708,824 | 7,657,444 → 7,657,444 |
| `tabs.close_others` | 100K | 92.99 → 64.62 | 385.16 → 262.51 | 502.31 → 349.38 | 3,058,257 → 2,097,804 | 12,432,649 → 8,685,512 |
| `sort.one_workspace` | 100K | 73.29 → 75.32 | 346.56 → 346.53 | 392.64 → 402.59 | 4,352,042 → 4,440,011 | 2,720,000 → 2,720,000 |
| `subagents.chain` | 10K repeat | 6.18 → 5.64 | 58.02 → 58.02 | 32.86 → 29.97 | 380,275 → 372,423 | 5,756,838 → 5,756,838 |
| `tabs.grouped` | 100K repeat | 69.94 → 45.89 | 300.97 → 228.32 | 352.11 → 231.24 | 1,962,379 → 1,349,011 | 14,034,517 → 10,845,627 |
| `tabs.broadcast` | 100K repeat | 26.27 → 27.21 | 122.84 → 123.34 | 135.79 → 137.14 | 695,516 → 646,899 | 7,657,444 → 7,657,444 |
| `tabs.close_others` | 100K repeat | 98.23 → 66.01 | 385.16 → 262.52 | 524.35 → 353.41 | 3,082,728 → 2,159,499 | 12,432,649 → 8,685,512 |
| `sort.one_workspace` | 100K repeat | 75.88 → 76.04 | 346.50 → 346.70 | 402.87 → 406.66 | 4,181,034 → 4,352,103 | 2,720,000 → 2,720,000 |

Ordering 100,000 tabs used 200,009 → 100,008 allocation calls and 12,054,853 → 9,665,963 bytes of peak extra heap. Closing other tabs used 200,019 → 100,019 calls. Its peak extra heap increased from 5,338,241 to 6,386,809 bytes because the closed set now fills before pruning open tabs and groups. Peak process RSS across all four 100K operations in the separate sweep was 358,716 → 359,452 KiB.

An earlier version halved allocation calls for ordering but left its cycles flat at 327.53M → 328.07M. Closing other tabs regressed in five pairs from 88.48 to 104.19 ms (469.36M → 551.83M cycles, 385.14M → 388.75M instructions). The final version skips redundant lookups for grouped tabs, checks filtering and activity in one pass, reuses one reading-position key and uses the closed set for pruning when it was empty. Older closed tabs keep their pins.

Building the 10K subagent tree used approximately 58M instructions in both builds. Its timing moved in opposite directions across runs. The tree traversal changes affect queries after construction. At 100K, setting multi-send targets took 3.6% longer in the separate sweep with unchanged allocation counts. This case includes subscription setup. The composer models below cover the summary and picker separately.

Run the large tab operations and frame comparison with the [instrumented build](#whole-frames).

```sh
../hexu-ui/target/release/hexu-ui --bench-scale tabs.grouped=100000,tabs.broadcast=100000,tabs.close_others=100000,sort.one_workspace=100000
HEXU_UI_FRAMES=480 HEXU_UI_SCENES=GroupedTabs,OpenTabs,LongChat,LongFind ../hexu-ui/target/release/hexu-ui --bench-render
```

### Isolated work and storage

The following Linux `rustc -O` models use synthetic records. Times are per operation, with the median across three alternating pairs unless noted. They exclude GPU work, network traffic and disk I/O.

| Operation | Size | Before → after |
| --- | --- | ---: |
| Resolve each tab group ID once, including index construction | 10K groups | 113,115 → 624 µs |
| [List tabs](https://github.com/maci0/hexu-ui/blob/main/src/tabbar.rs), including JSON construction, five pairs | 10K tabs, one per group | 222,287 → 11,969 µs |
| Split-pane picker membership checks, all agents already open | 10K tabs | 95,946 → 261 µs |
| [Drain prefetch queue](https://github.com/maci0/hexu-ui/blob/main/src/state/history.rs), already current | 10K tabs | 97,940 → 375 µs |
| Drain prefetch queue, stale and closed | 10K tabs | 210,950 → 1,022 µs |
| [Check pending archives](https://github.com/maci0/hexu-ui/blob/main/src/state/archive.rs), all direct children pending | 10K requests | 120,478 → 296 µs |
| Check pending provider archives | 10K requests | 198,373 → 348 µs |
| [Check requested cleanup IDs](https://github.com/maci0/hexu-ui/blob/main/src/state/cleanup.rs) against fresh results | 10K requested, 10K candidates | 96,569 → 315 µs |
| [Select four recent agents](https://github.com/maci0/hexu-ui/blob/main/src/ui/timeline/empty.rs) | 10K agents | 3,674 → 165 µs |
| [Refresh workspace totals](https://github.com/maci0/hexu-ui/blob/main/src/state/index.rs) on agent update, five pairs | 10K agents | 440 → 176 µs |
| Find the latest open agent, five pairs | 10K agents | 496 → 183 µs |
| Move one changed creation time from the middle to the end, five pairs | 10K agents | 511 → 11.8 µs |

- The tab list matched the original JSON or error and resulting groups across 8,192 generated requests. Indexing eight tabs in the split picker cost 205 ns versus 72 ns scanning them. Lists up to 16 still use the scan. Deferring the order until a drag commits avoids a 208 µs copy of 10,000 IDs on intermediate frames.
- History prefetch builds a membership index only after eight stale rows in the same drain. Warming 10,000 loaded conversations took 561 → 230 µs and avoided 10,000 ID copies. Unconditional filtering slowed the empty-cache case from 178 to 243 µs. The final cold case took 178 µs versus 184 µs initially.
- [Multi-send](https://github.com/maci0/hexu-ui/blob/main/src/ui/composer/broadcast.rs) counts statuses and borrows up to six chips. Two pairs at 10,000 targets took 1,331–1,372 → 230–239 µs and removed 20,000 ID copies. At 1,024 targets the picker membership model took 3,513–3,635 → 95–148 µs. Clipped rows still register keyboard and accessibility interactions.
- [Agent trees](https://github.com/maci0/hexu-ui/blob/main/src/subagents.rs) use iterative traversal. In a 100,000-node tree with eight children per full branch and every fourth agent running, a full count took 25.64 → 15.56 ms. The best-case yes/no check found work on the first child, visiting one descendant instead of 99,999. It took 23.52 ms → 61 ns with four old and 100,000 new checks per run. This measures a warm early exit only. Confirmation still counts every unfinished descendant and cancellation retains depth-first order. Provider ordering took 42.33 → 27.19 ms and matched 10,000 generated trees including cycles and duplicate IDs.
- [Disconnect snapshots](https://github.com/maci0/hexu-ui/blob/main/src/client/snapshot.rs) share immutable directories with the writer. Five pairs with 10,000 agents and 10,000 workspaces measured the handoff alone at 7.59 ms → 110 ns, near the timer floor. Encoding and compression on the writer took 15.09 → 12.48 ms. Save peak RSS fell from 36,604 to 16,900 KiB. The load path reuses one JSON buffer and took 18.68 → 17.66 ms with overlapping times and 23,576 → 20,732 KiB peak RSS. Freeing each buffer separately was rejected after peak RSS rose from 23,564 to 25,684 KiB. These tests exclude SQLite and thread scheduling.

## Large tab sets and agent indexes

These measurements compare `fc880e4c` from [#241](https://github.com/maci0/hexu/pull/241) with the follow-up based on `c6b70d6e`. Both use the same benchmark fixtures. Numbers are medians of three alternating pairs of locked release builds with the `bench` feature on a shared Linux 7.3.10 host with a Ryzen 9 7950X and a Radeon RX 7900 XTX. Release benchmark processes have a 3 GiB limit and no swap. Scale runs use one logical CPU and rendering uses four.

### Tab and agent operations

[Scale cases](https://github.com/maci0/hexu-ui/blob/main/src/bench.rs) use 10,000 items or bytes, except `first.graph` with 750 agents. CPU time and hardware counters cover the calling thread. Allocations cover the process. The tab fixture puts all agents in one workspace, selects the first and groups the rest in reverse order. The multi-send case selects every open tab. Closing other tabs keeps running agents open. The bulk close case is measured separately after the final change to ID ownership. Other cases and the mixed sweep precede that change.

| Case | CPU µs | Instructions (M) | Cycles (M) | Cache misses |
| --- | ---: | ---: | ---: | ---: |
| `tabs.grouped` | 192,452 → 2,434 | 2,483.94 → 30.88 | 1,015.09 → 12.88 | 10,037,828 → 146,567 |
| `tabs.broadcast` | 195,364 → 823 | 2,475.75 → 12.39 | 1,030.49 → 4.28 | 106,602 → 61,490 |
| `tabs.close_others` | 311,289 → 4,760 | 4,231.07 → 40.27 | 1,632.39 → 25.28 | 71,297,748 → 239,862 |
| `sort.one_workspace` | 8,541 → 2,479 | 116.89 → 29.03 | 44.52 → 13.17 | 429,583 → 288,052 |
| `sort.agents` | 6,885 → 4,777 | 36.08 → 25.88 | 36.78 → 25.73 | 336,810 → 262,217 |
| `palette.type` | 4,801 → 3,656 | 27.29 → 20.33 | 25.26 → 19.74 | 189,456 → 184,813 |
| `stream.table` | 281 → 269 | 2.88 → 2.69 | 1.50 → 1.43 | 50,530 → 49,173 |
| `frame.hover` | 480 → 475 | 6.02 → 6.05 | 2.53 → 2.53 | 88,309 → 85,844 |
| `first.graph` | 3,939 → 3,650 | 39.59 → 28.60 | 20.63 → 19.07 | 123,444 → 121,593 |

Allocated bytes include reallocations. Peak extra bytes measure the largest increase in live heap during the operation.

| Case | Allocation calls | Allocated bytes | Peak extra bytes |
| --- | ---: | ---: | ---: |
| `tabs.grouped` | 20,019 → 20,009 | 2,162,749 → 1,495,125 | 1,769,629 → 1,267,653 |
| `tabs.broadcast` | 20,003 → 20,004 | 857,780 → 775,252 | 617,780 → 617,780 |
| `tabs.close_others` | 29,040 → 20,018 | 2,151,542 → 1,399,529 | 970,950 → 587,631 |
| `sort.one_workspace` | 12,003 → 2 | 674,668 → 272,000 | 320,000 → 240,000 |
| `sort.agents` | 12,002 → 2 | 434,668 → 272,000 | 320,000 → 240,000 |
| `palette.type` | 2,660 → 2,649 | 2,153,321 → 2,142,265 | 1,306,087 → 1,255,015 |
| `stream.table` | 1,257 → 1,184 | 859,347 → 832,452 | 1,767,324 → 1,767,328 |
| `frame.hover` | 1,222 → 1,222 | 1,136,883 → 1,136,856 | 1,125,078 → 1,125,078 |
| `first.graph` | 10,471 → 10,468 | 29,819,999 → 29,823,723 | 27,735,189 → 27,738,933 |

- The [agent index](https://github.com/maci0/hexu-ui/blob/main/src/state/index.rs) reuses ID buffers and shares status results between the workspace and global lists. With one large workspace both sort orders use the same buffer. A second buffer raised peak extra heap to 565,333 bytes in that case.
- The [command palette](https://github.com/maci0/hexu-ui/blob/main/src/ui/command_center.rs) checks ASCII prefixes before scanning other candidate positions. It distributes large sets of closely spaced scores into 64 bins in source order. Other score ranges use comparison sorting.
- [History loading](https://github.com/maci0/hexu-ui/blob/main/src/state/timeline.rs) reuses a parsed timestamp for activity, row clocks and millisecond tool timing. At 10,000 rows with a shared timestamp, CPU per row was 0.820 → 0.762 µs, instructions 9,092 → 8,668, cycles 4,362 → 4,024 and allocations 8.2 → 7.2.
- The first [multi-send and bulk close](https://github.com/maci0/hexu-ui/blob/main/src/state/tabs.rs) variants allocated 1,184,868 and 2,657,558 bytes respectively. Skipping an identical subscription list avoids a second multi-send index. Filtering the original tab vector in place brought bulk close to 1,871,222 bytes but raised the peak to 1,120,335. The final version releases the temporary index first and moves the IDs to the closed set. Peak RSS for the mixed sweep was 534,248 → 538,520 KiB.

A separate run at 100,000 tabs used 358,888 KiB peak RSS. Thread CPU time was 68.8 ms for `tabs.grouped`, 25.9 ms for `tabs.broadcast`, 96.0 ms for `tabs.close_others`, 76.6 ms for `sort.one_workspace`. This run includes synthetic state and command construction only. It does not open live sessions.

### Whole frames with tabs

[Render cases](https://github.com/maci0/hexu-ui/blob/main/src/bench/render.rs) measure 150 frames at 1280×820 after 40 warmups. Both tab scenes redraw the tab pane on each frame. GroupedTabs has 2,000 tabs, with all but the first collapsed into one chip. OpenTabs has 500 ungrouped tabs. Triples are p50/p95/p99. CPU includes layout, tessellation, upload and submit. GPU timestamps cover the render pass.

| Scene | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: |
| GroupedTabs | 8,263/9,387/10,096 → 630/755/1,024 | 39/41/41 → 38/40/40 | 104.55/104.76/105.00 → 7.77/7.98/8.22 | 42.53/48.42/53.13 → 3.23/3.84/5.17 |
| OpenTabs | 766/935/1,154 → 700/796/860 | 38/40/41 → 38/40/40 | 7.70/7.90/8.12 → 6.96/7.17/7.41 | 3.96/4.77/6.01 → 3.64/4.06/4.41 |
| StreamTable | 384/485/525 → 371/396/465 | 41/42/43 → 41/42/43 | 3.14/3.16/3.17 → 3.09/3.09/3.10 | 1.95/2.26/2.61 → 1.89/2.02/2.36 |
| AgentGraph | 162/195/215 → 164/205/220 | 36/37/37 → 36/37/38 | 0.96/0.96/0.96 → 0.97/0.97/0.97 | 0.75/0.86/0.96 → 0.75/0.92/0.99 |
| Conversation | 173/231/299 → 181/258/354 | 41/42/44 → 41/42/44 | 0.94/1.17/1.26 → 0.94/1.17/1.26 | 0.82/1.07/1.23 → 0.85/1.20/1.52 |
| LongChat | 617/979/1,299 → 591/737/913 | 41/42/43 → 41/42/43 | 6.00/6.27/6.39 → 6.03/6.30/6.42 | 3.06/4.63/5.49 → 2.98/3.80/4.59 |

The [tab strip](https://github.com/maci0/hexu-ui/blob/main/src/ui/tabs.rs) builds one ordering per draw. Pins lead the list and collapsed groups borrow their member IDs. The four most urgent status dots fit in a fixed array. GroupedTabs allocation calls per frame were 8,431/8,547/8,711 → 4,400/4,516/4,680. Peak RSS across the six scenes was 228,268 → 227,080 KiB.

[Streamed tables](https://github.com/maci0/hexu-ui/blob/main/src/markdown.rs) keep width maxima only for completed rows. An unfinished link can shrink the last cell. A lone pipe still displays as a paragraph until the next cell arrives. A test appending to 128 rows checks that at most two rows need width measurements.

Ordinary conversation and settled graph frames showed no speedup. One optimized run was slow across all scenes, with GroupedTabs at 2,285 µs p50 versus 630 and 612 µs in the other two. The 1 ms p95 target does not hold on every run.

Back-to-back `--bench-digest` runs matched on all 1,363 frames, including 18 with a 360-tab group. Keeping the chip collapsed during expansion in a test copy changed all six expanded frames. A repeat of the reference binary at a different time changed some sidebar frames.

With fresh state, the task board and command palette screenshots matched byte for byte across both builds and between retained and fresh draws. Both Xvfb/glow sessions logged two X11 `BadWindow` errors on exit and returned status 0.

Run the tab cases with the [instrumented build](#whole-frames).

```sh
../hexu-ui/target/release/hexu-ui --bench-scale tabs.grouped=10000,tabs.broadcast=10000,tabs.close_others=10000,sort.one_workspace=10000
HEXU_UI_FRAMES=150 HEXU_UI_SCENES=GroupedTabs,OpenTabs ../hexu-ui/target/release/hexu-ui --bench-render
```

### Isolated measurements

These Linux `rustc -O` runs exercise individual operations. Times are medians across alternating pairs. They exclude rendering and GPU work.

- For [sidebar search](https://github.com/maci0/hexu-ui/blob/main/src/sidebar_tree.rs), five pairs with simplified names and 10,000 agents in one workspace took 728 → 0.193 µs for a first-title hit and 673 → 367 µs for a miss. Both went from 10,008 allocations to 5 (359,006 → 191 bytes). Searching 10,000 single-agent workspaces for three words took 14.30 → 7.46 ms. Checking the workspace names first avoids fetching IDs when they already match. Rejected eager ID lookup after a 0.80 → 2.88 ms all-name-hit run.
- For the [timeline cache](https://github.com/maci0/hexu-ui/blob/main/src/timeline_cache.rs), three pairs on in-memory SQLite with a minimal row decoder took 7,010 → 13.84 µs for two active messages separated by 100,000 retired text chunks. The reader groups sequence starts up to 64 apart and reuses the prepared statement. Reading 100 messages spaced two apart took 56.88 → 56.10 µs. Seeking across every gap took 156–173 µs versus 95–103 µs in a separate pilot. The large-row fixture now retains 262,144 bytes of scratch after the read. Previously the worker held 16,777,480 bytes until its next request.
- The [line diff](https://github.com/maci0/hexu-ui/blob/main/src/line_diff.rs) can match every shared line directly when their sequences agree, including duplicates. Otherwise the original search decides the alignment. Five pairs of 20 calls on 1,000 lines with every twentieth line unchanged took 8,907 → 55.3 µs for operations on pre-split lines and 4,183 → 91.8 µs for counts from strings. Reordered pairs still took 42.89M instructions. A 1,200-line case above the edit cutoff took 56 → 61 µs. Operations and counts matched on 580,168 pairs. Rejected always allocating the presence vector for reorders (+1,000 bytes and 2,319 → 2,383 µs for 1,000 lines).
- For [tab ordering](https://github.com/maci0/hexu-ui/blob/main/src/tabs_layout.rs), three pairs with 10,000 equal-length IDs took 117.6 → 1.01 ms for one reversed collapsed group, 113.9 → 1.26 ms for reversed pins and 205.2 → 0.94 ms for the group with every third tab pinned. Reusing the strip order for the count and last tab reduced allocated bytes from 3.51 to 0.74 MB for the collapsed group. A single ordering call on eight plain tabs took 235 → 95 ns and on eight grouped tabs 457 → 634 ns. The old UI called it twice. Rejected Fx hashing after two pairs with 100,000 sequential IDs took 214–280 ms versus 31–40 ms with Rust's default hasher.
- For [workspace placement](https://github.com/maci0/hexu-ui/blob/main/src/state/workspaces.rs), three pairs in a 10,000-ID model with reverse custom order took 101.9 → 1.30 ms. Restoring 10,000 tabs with 5,000 already open took 99.6 → 0.95 ms. Ordinary ten-tab results overlapped at 174 → 144 ns. Placement and restoration matched the original across 10,000 randomized states.

### Graph collision checks

The [agent graph](https://github.com/maci0/hexu-ui/blob/main/src/agent_graph.rs) packs each project’s positions and radii into groups of eight for vectorized distance tests. If any pair could collide, the solver checks the batch in the original order. A collision can move a node into range of the next one. Three pairs with seeded positions and no springs gave matching tick counts and position checksums. The largest project needs 96 bytes of scratch per eight agents, rounded to vector capacity.

| Graph tick | Elapsed p50/p95/p99 µs | Instructions (M) | Cycles (M) | Peak RSS (KiB) |
| --- | ---: | ---: | ---: | ---: |
| 750 agents, 48 projects | 136/212/493 → 53/145/311 | 1.97 → 0.85 | 0.59 → 0.30 | 3,500 → 3,384 |
| 1,000 agents, one project | 1,108/1,703/2,031 → 289/605/1,061 | 17.46 → 4.18 | 4.95 → 1.66 | 3,596 → 3,640 |
| 320 agents, 16 projects | 14.6/16.1/22.1 → 12.9/14.3/20.5 | 0.198 → 0.191 | 0.074 → 0.068 | 3,288 → 3,120 |

## Render pipeline and occlusion

Retained pane coverage (`Pane::Page`, `Pane::Overlay`, `Pane::Chrome`, `Pane::Titlebar`), GPU-retained card meshes, exact triangle-overlap batch coalescing, back-to-front opaque occlusion culling (`egui-wgpu` and `egui_glow`), adapter-specialized shaders (`fs_main_gamma_fast`, `fs_main_gamma_sw`, and blend-free software solid pipelines), cached static Liquid Glass / Vista Aero backdrops, and `egui`/`epaint` hot-path cuts reduce both CPU preparation and render-pass cost across hardware GPU and CPU software fallback renderers without altering the appearance. No new persistent worker threads are added.

### Inputs and counting

Both builds use Linux Sortie, Rust 1.101.0, and `cargo build --release --locked --features bench` in `hexu-ui` with identical `ghostty-vt` linkage. A is `e72cbe59`. B is this branch. All runs execute on the shared Ryzen 9 9950X host (Radeon RX 7900 XTX for hardware Vulkan/OpenGL, Mesa `llvmpipe` via `/usr/share/vulkan/icd.d/lvp_icd.json` for software Vulkan, and `LIBGL_ALWAYS_SOFTWARE=1` for software OpenGL) in alternating ABABAB order. Offscreen `--bench-render` runs use `HEXU_UI_FRAMES=120` on all 37 scenes for Radeon and `HEXU_UI_FRAMES=40` on 10 representative scenes for `llvmpipe`. Windowed `glow` runs use Xvfb (`1280x820`, dark theme, custom titlebar, isolated config with VSync, motion, and FPS HUD off) with `HEXU_UI_SCRIPT="warm=1.0,hover=3.0,view.Settings=0.8,hover=3.0"`. macOS and Windows were not tested.

CPU preparation and pass intervals remain separate; do not add them. Each cell shows A → B taking the median across the 3 alternating runs for p50/p95/p99 (other columns are p50). Strict speedup checks follow the same rule as [Full frames by screen](#full-frames-by-screen): the slowest candidate run beats the fastest baseline run and the median delta exceeds the larger within-build spread (requiring time, instructions, and cycles for CPU; pass time independently for GPU/software pass; excluding `Statistics`).

| Mode | Order | Peak RSS in KiB, A → B |
| --- | --- | --- |
| Radeon with retained GPU panes (37 scenes, 120 frames) | ABABAB | 804280, 649416, 630380 → 551596, 688380, 876648 |
| Radeon with CPU shapes (`HEXU_UI_BENCH_SHAPES=1`, 37 scenes, 120 frames) | ABABAB | 328720, 664552, 425204 → 580136, 274928, 285520 |
| Software Vulkan `llvmpipe` with retained GPU panes (10 scenes, 40 frames) | ABABAB | 221396, 216776, 217860 → 255788, 246400, 229728 |
| Software Vulkan `llvmpipe` with CPU shapes (10 scenes, 40 frames) | ABABAB | 208084, 210068, 217264 → 227932, 218904, 218924 |
| Windowed OpenGL `glow` on GPU (`warm+hover` Home & Settings) | ABABAB | 142392, 144864, 144376 → 144080, 143592, 141744 |
| Windowed OpenGL `glow` software (`LIBGL_ALWAYS_SOFTWARE=1`) | ABABAB | 188228, 187600, 188572 → 187748, 189712, 188496 |

### Summary across modes

- **Radeon with retained GPU panes (37 scenes):** 36/36 non-Statistics scenes pass the strict GPU pass check and 9/36 pass the strict CPU check. Total CPU p50 drops 26.7% (`6,155 → 4,511 µs`, geomean -27.9%), instructions drop 36.9% (`37.1M → 23.4M`, geomean -37.8%), cycles drop 29.1% (`29.3M → 20.8M`), ordinary mesh upload bytes drop 61.5% (`3.35 MB → 1.29 MB`), allocations drop 28.3% (`21,485 → 15,396`), and GPU pass p50 drops 13.1% (`691 → 600 µs`; `Sidebar` -30.5%, `Diff` -30.2%, `Home` -25.1%, `Split` -17.6%, `Conversation` -15.3%). Retained pages exceed 50% CPU reduction (`Settings` -72.4%, `Skills` -68.1%, `Map` -65.9%, `Sweep` -59.8%, `Yolo` -57.7%, `BetterPaseoTasks` -51.0%).
- **Radeon with CPU shapes (`HEXU_UI_BENCH_SHAPES=1`, 37 scenes):** 35/36 pass the strict GPU pass check and 18/36 pass the strict CPU check. Total CPU p50 drops 31.1% (`6,879 → 4,737 µs`, geomean -33.1%), instructions drop 40.1% (`53.6M → 32.1M`, geomean -43.4%), cycles drop 33.5% (`33.3M → 22.1M`), allocations drop 33.0% (`24,842 → 16,648`), and GPU pass p50 drops 9.1% (`685 → 622 µs`).
- **Software Vulkan `llvmpipe` with CPU shapes (10 scenes):** 9/10 pass the strict software pass check. Total software rasterizer pass p50 drops 37.5% (`28,377 → 17,750 µs`, geomean -39.0%; `Diff` -56.9%, `Home` -51.2%, `Sidebar` -50.2%, `Explorer.Files` -41.4%, `Split` -37.9%), CPU preparation p50 drops 32.1% (`3,406 → 2,312 µs`), cycles drop 31.5%, and allocations drop 40.3%.
- **Software Vulkan `llvmpipe` with retained GPU panes (10 scenes):** Total pass p50 drops 24.6% (`26,516 → 20,001 µs`, geomean -25.3%; `Diff` -50.9%, `Sidebar` -38.2%, `Home` -33.4%, `BetterPaseoTasks` -24.0%), CPU p50 drops 16.5% (`2,840 → 2,371 µs`; `Settings` -61.4%, `BetterPaseoTasks` -42.9%), instructions drop 27.1%, mesh bytes drop 69.6%, and allocations drop 35.1%.
- **Windowed OpenGL `glow`:** On GPU, Home hover total frame p50 drops 54.1% (`481/946/1066 → 221/393/568 µs`, layout -57.0%, cycles -57.5%) and Settings hover drops 16.7% (`947/1602/2145 → 788/1149/1399 µs`, cycles -28.5%). On software OpenGL (`LIBGL_ALWAYS_SOFTWARE=1`), Home hover drops 22.9% (`1180/1430/1862 → 910/1215/1342 µs`, cycles -33.1%) and Settings hover drops 2.3% at p50 / 12.6% at p95 (`2540/3310/3440 → 2481/2892/3764 µs`, cycles -6.5%).

### Radeon with retained GPU panes (`e72cbe59` → candidate)

| Scene | CPU µs | Pass µs | Instructions | Cycles | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| VistaAero | 359/1527/1929 → 216/483/864 | 23/23/23 → 19/20/20 | 1063038 → 945108 | 1643395 → 1017286 | 84624 → 52856 | 791 → 572 |
| Spydr | 307/697/1289 → 272/1363/2502 | 19/19/20 → 18/18/18 | 1298358 → 1161700 | 1412121 → 1315630 | 146092 → 131084 | 914 → 913 |
| LiquidGlass | 272/1248/1876 → 239/1160/1544 | 21/22/22 → 19/19/20 | 1083769 → 997217 | 1341263 → 1099307 | 101720 → 52792 | 801 → 619 |
| Settings | 253/357/451 → 70/679/911 | 22/22/22 → 20/20/20 | 2128232 → 424116 | 1219000 → 309072 | 214016 → 7376 | 908 → 209 |
| BetterPaseoTasks | 239/403/962 → 117/1252/2065 | 17/18/18 → 16/17/17 | 1717604 → 425183 | 1194156 → 515913 | 245984 → 7376 | 967 → 316 |
| Arena | 237/698/1001 → 245/946/1316 | 18/19/19 → 16/16/17 | 1180005 → 982902 | 1131643 → 1201037 | 111272 → 91680 | 1324 → 1386 |
| Skills | 235/458/825 → 75/394/524 | 16/16/16 → 14/14/14 | 1244991 → 397741 | 1160112 → 312539 | 157736 → 7376 | 750 → 231 |
| Statistics | 229/363/521 → 60/497/586 | 16/16/16 → 14/15/15 | 2205005 → 385660 | 1111266 → 251094 | 167944 → 7376 | 1205 → 364 |
| NewWorkspace | 222/725/1094 → 173/637/1426 | 20/20/20 → 18/18/19 | 1092167 → 958294 | 1072168 → 809505 | 108820 → 93084 | 689 → 576 |
| Diff | 219/315/392 → 166/392/472 | 46/47/47 → 32/33/33 | 1811211 → 919731 | 1068165 → 770885 | 146200 → 41880 | 774 → 468 |
| Sweep | 211/505/1033 → 85/585/863 | 16/16/16 → 14/14/14 | 1431119 → 366634 | 1049563 → 368579 | 168464 → 7376 | 641 → 217 |
| Yolo | 206/1110/1475 → 87/372/776 | 15/15/15 → 13/13/13 | 904825 → 352500 | 964685 → 391272 | 86932 → 7376 | 506 → 216 |
| Vibe | 203/740/1044 → 179/621/857 | 59/59/60 → 56/57/57 | 848864 → 829880 | 950161 → 816951 | 191932 → 191932 | 526 → 458 |
| Map | 198/329/374 → 68/274/987 | 14/14/15 → 13/13/13 | 1208072 → 368860 | 939886 → 272753 | 155344 → 7376 | 433 → 246 |
| AgentGraph | 181/315/445 → 156/335/432 | 18/18/18 → 16/16/17 | 890768 → 795708 | 895052 → 731280 | 125972 → 110444 | 839 → 1459 |
| Split | 151/292/337 → 162/276/365 | 20/21/21 → 17/17/17 | 1008495 → 877987 | 727118 → 755151 | 32160 → 7936 | 552 → 459 |
| Aliases | 141/510/1103 → 103/339/793 | 14/14/14 → 12/13/13 | 737780 → 349011 | 641320 → 457090 | 68824 → 7376 | 419 → 214 |
| Explorer.Tasks | 138/243/262 → 130/245/295 | 16/17/18 → 15/15/15 | 864583 → 749012 | 644688 → 600374 | 51208 → 30576 | 463 → 383 |
| BugReports | 137/667/1060 → 78/269/633 | 14/14/15 → 12/12/13 | 842516 → 363564 | 646250 → 337647 | 96376 → 7376 | 453 → 251 |
| Schedules | 137/433/777 → 69/214/603 | 13/14/14 → 12/12/13 | 594676 → 347489 | 614566 → 286968 | 44248 → 7376 | 463 → 244 |
| Explorer.Board | 134/226/254 → 116/228/333 | 17/17/18 → 15/15/15 | 894141 → 779664 | 635530 → 534474 | 51208 → 30576 | 483 → 407 |
| Subscriptions | 133/730/1169 → 89/262/603 | 13/14/14 → 12/12/12 | 610453 → 351213 | 588595 → 386759 | 38568 → 7376 | 357 → 252 |
| Explorer.Changes | 132/231/255 → 130/269/347 | 17/17/18 → 15/15/15 | 894949 → 780634 | 612846 → 607123 | 51208 → 30576 | 483 → 407 |
| Explorer.Files | 130/246/317 → 130/250/312 | 17/18/18 → 15/15/16 | 894623 → 779677 | 608083 → 615497 | 51208 → 30576 | 483 → 407 |
| Explorer.Cua | 128/220/251 → 133/237/303 | 17/17/18 → 15/15/15 | 897317 → 784034 | 587428 → 616323 | 51208 → 30576 | 483 → 407 |
| ImportSessions | 128/336/823 → 72/155/807 | 13/14/14 → 12/12/12 | 569240 → 347141 | 572149 → 315000 | 44240 → 7376 | 328 → 226 |
| Explorer.Sortie | 126/227/270 → 114/232/300 | 16/17/17 → 15/15/15 | 861854 → 747377 | 614996 → 527183 | 51208 → 30576 | 463 → 383 |
| Explorer.Memory | 123/222/263 → 128/220/271 | 16/17/17 → 15/15/15 | 861959 → 747369 | 604487 → 604402 | 51208 → 30576 | 463 → 383 |
| Explorer.Disk | 118/204/237 → 128/238/265 | 17/17/18 → 15/15/15 | 893079 → 779635 | 579174 → 619983 | 51208 → 30576 | 484 → 408 |
| Conversation | 118/217/248 → 133/234/273 | 20/20/21 → 17/17/17 | 910646 → 776922 | 576298 → 651038 | 70488 → 49856 | 472 → 397 |
| Explorer.Subagents | 116/201/240 → 132/224/270 | 16/17/17 → 15/15/15 | 861365 → 748088 | 548013 → 641843 | 51208 → 30576 | 463 → 383 |
| Explorer.Processes | 115/203/237 → 137/255/313 | 17/17/18 → 15/15/15 | 892874 → 779633 | 564324 → 637769 | 51208 → 30576 | 484 → 408 |
| Sidebar | 93/204/315 → 110/245/304 | 19/20/20 → 13/14/14 | 676789 → 591473 | 443273 → 505158 | 58528 → 44144 | 359 → 307 |
| Browser | 85/171/222 → 51/135/163 | 14/14/14 → 12/12/12 | 673325 → 362687 | 394400 → 211817 | 62800 → 7376 | 358 → 208 |
| Processes | 79/104/187 → 54/149/226 | 14/14/14 → 12/12/13 | 647034 → 357428 | 374058 → 224448 | 55976 → 7376 | 357 → 211 |
| Terminal | 65/161/171 → 52/128/157 | 13/13/13 → 12/12/12 | 507901 → 356597 | 293095 → 216345 | 34712 → 7376 | 301 → 208 |
| Home | 56/121/176 → 52/133/152 | 16/17/17 → 12/12/12 | 440932 → 361037 | 251834 → 222622 | 22320 → 7936 | 246 → 193 |

### Radeon with CPU shapes (`e72cbe59` → candidate)

| Scene | CPU µs | Pass µs | Instructions | Cycles | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| LiquidGlass | 373/604/743 → 204/614/1028 | 20/21/21 → 19/20/20 | 1763709 → 1058637 | 1799429 → 966455 | 400764 → 400996 | 991 → 654 |
| Vibe | 353/660/997 → 432/796/1042 | 37/37/37 → 36/37/37 | 3607603 → 3586248 | 1804403 → 2108956 | 792420 → 792420 | 744 → 1045 |
| Statistics | 329/946/1482 → 62/145/163 | 17/17/18 → 13/14/14 | 2391699 → 424827 | 1642473 → 270167 | 272400 → 150192 | 1686 → 214 |
| Settings | 316/409/458 → 137/466/555 | 22/23/23 → 21/21/21 | 2928712 → 748817 | 1547270 → 680540 | 523328 → 523328 | 994 → 271 |
| BetterPaseoTasks | 292/565/1034 → 145/680/1120 | 18/18/19 → 17/18/18 | 1907668 → 601173 | 1426520 → 643170 | 351064 → 351064 | 1116 → 496 |
| Diff | 269/353/383 → 218/276/487 | 46/46/47 → 42/44/44 | 2434378 → 1914717 | 1371795 → 1068964 | 406916 → 406916 | 926 → 767 |
| VistaAero | 241/378/541 → 180/391/476 | 20/21/21 → 19/19/19 | 1729088 → 1015598 | 1181418 → 836899 | 361452 → 361684 | 912 → 678 |
| Spydr | 234/532/805 → 180/244/307 | 20/20/21 → 19/19/19 | 1485965 → 1217178 | 1137393 → 861821 | 251172 → 251172 | 946 → 1351 |
| Map | 227/390/552 → 87/229/699 | 15/15/15 → 14/14/15 | 1387569 → 505297 | 1065149 → 382432 | 260424 → 260424 | 599 → 259 |
| Sweep | 223/561/1187 → 87/280/696 | 17/17/17 → 16/16/17 | 1611760 → 511276 | 1079101 → 387297 | 273544 → 273544 | 724 → 260 |
| Split | 213/310/346 → 160/247/264 | 21/21/21 → 17/19/20 | 1825953 → 1243661 | 1034030 → 812649 | 315396 → 315396 | 819 → 595 |
| Arena | 186/310/482 → 197/352/506 | 19/19/19 → 17/17/18 | 1360118 → 1045832 | 885577 → 926637 | 216352 → 216352 | 822 → 1205 |
| Skills | 183/386/813 → 134/435/658 | 17/17/17 → 16/16/17 | 1423290 → 819605 | 901431 → 634687 | 262816 → 262816 | 799 → 436 |
| NewWorkspace | 183/347/495 → 156/290/453 | 20/21/21 → 20/20/20 | 1279910 → 1012536 | 869280 → 738009 | 216612 → 216612 | 791 → 659 |
| Conversation | 179/254/313 → 135/211/239 | 20/21/21 → 17/19/20 | 1497829 → 947658 | 863640 → 630819 | 294164 → 294164 | 610 → 416 |
| Explorer.Files | 175/251/340 → 149/241/285 | 17/17/18 → 15/16/16 | 1454985 → 976864 | 843234 → 705427 | 308052 → 308052 | 602 → 427 |
| Explorer.Memory | 173/235/290 → 129/178/282 | 17/18/18 → 14/16/16 | 1476343 → 956774 | 846252 → 612710 | 297588 → 297588 | 598 → 417 |
| Explorer.Disk | 173/244/273 → 131/170/264 | 17/17/18 → 14/16/16 | 1455426 → 966788 | 838017 → 624646 | 290340 → 290340 | 601 → 428 |
| Explorer.Processes | 173/259/297 → 137/224/259 | 17/17/18 → 14/16/16 | 1454762 → 966989 | 839305 → 658445 | 290340 → 290340 | 601 → 428 |
| Explorer.Changes | 172/237/269 → 141/252/301 | 17/17/17 → 14/16/16 | 1449585 → 973017 | 831269 → 666717 | 300804 → 300804 | 600 → 427 |
| Explorer.Board | 172/253/321 → 131/191/234 | 17/17/18 → 14/16/16 | 1456682 → 966269 | 832873 → 620265 | 290444 → 290444 | 600 → 427 |
| Explorer.Tasks | 172/224/277 → 132/191/241 | 17/17/18 → 14/16/16 | 1454955 → 965250 | 835928 → 623759 | 310092 → 310092 | 594 → 417 |
| Explorer.Subagents | 171/207/290 → 140/242/268 | 17/17/18 → 14/16/16 | 1473059 → 956343 | 828801 → 656154 | 295820 → 295820 | 598 → 417 |
| Explorer.Cua | 170/206/252 → 127/160/207 | 17/17/18 → 14/16/16 | 1459802 → 970503 | 822756 → 606052 | 288052 → 288052 | 608 → 429 |
| Explorer.Sortie | 167/196/237 → 125/153/183 | 17/17/18 → 14/16/16 | 1454542 → 953464 | 815554 → 594746 | 292804 → 292804 | 592 → 417 |
| AgentGraph | 158/283/551 → 108/153/214 | 18/18/19 → 18/18/18 | 1072076 → 849926 | 725772 → 508685 | 231052 → 231052 | 576 → 486 |
| BugReports | 137/278/1105 → 80/148/317 | 15/15/16 → 14/15/15 | 1024685 → 456795 | 637747 → 338714 | 201456 → 201456 | 458 → 220 |
| Yolo | 134/221/248 → 77/133/243 | 16/16/16 → 15/15/15 | 1096586 → 446500 | 630869 → 317893 | 192012 → 192012 | 549 → 216 |
| Aliases | 126/225/247 → 80/312/426 | 15/15/15 → 14/14/14 | 924887 → 442928 | 574597 → 332131 | 173904 → 173904 | 445 → 218 |
| Schedules | 123/502/1169 → 75/107/118 | 14/14/15 → 14/14/14 | 775691 → 424884 | 584093 → 307528 | 149328 → 149328 | 691 → 330 |
| ImportSessions | 111/243/336 → 68/101/203 | 14/14/14 → 13/14/14 | 751126 → 424921 | 506110 → 284164 | 149320 → 149320 | 402 → 257 |
| Sidebar | 106/172/258 → 82/165/257 | 17/17/17 → 17/17/17 | 943129 → 606245 | 502647 → 365454 | 131128 → 131128 | 389 → 298 |
| Browser | 104/183/208 → 64/70/160 | 14/15/15 → 13/13/13 | 866748 → 436056 | 490296 → 283654 | 170592 → 170592 | 403 → 214 |
| Subscriptions | 101/148/327 → 63/69/84 | 14/14/14 → 14/14/14 | 800303 → 426468 | 463986 → 267853 | 143648 → 143648 | 411 → 218 |
| Processes | 100/120/199 → 64/146/173 | 14/14/15 → 14/14/14 | 829351 → 434652 | 466531 → 283996 | 161056 → 161056 | 399 → 219 |
| Terminal | 86/89/123 → 60/66/151 | 14/14/14 → 13/13/13 | 699171 → 412651 | 396669 → 261381 | 142504 → 142504 | 348 → 212 |
| Home | 77/82/168 → 62/95/160 | 17/17/17 → 17/17/17 | 629944 → 441593 | 356572 → 269406 | 125704 → 125704 | 298 → 220 |

### Software Vulkan `llvmpipe` on host (`e72cbe59` → candidate)

Both stages run on CPU; Pass µs is the software Vulkan rasterizer interval.

#### `llvmpipe` with CPU shapes

| Scene | CPU µs | Pass µs | Instructions | Cycles | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: |
| Settings | 505/652/889 → 317/518/892 | 3590/4501/5622 → 2970/3962/4054 | 2803263 → 2419810 | 2511783 → 1576388 | 989 → 272 |
| BetterPaseoTasks | 426/579/1449 → 201/594/670 | 2691/3143/8239 → 1735/2690/3651 | 1811731 → 978365 | 2155780 → 1069348 | 843 → 254 |
| Diff | 411/678/892 → 295/488/594 | 4393/5096/6732 → 1895/2363/2894 | 2282459 → 2613390 | 2066857 → 1523266 | 927 → 767 |
| Split | 402/593/760 → 303/478/537 | 3021/4006/5156 → 1876/2792/3037 | 1726439 → 1971761 | 2037248 → 1617995 | 819 → 614 |
| Explorer.Files | 377/557/1253 → 228/321/492 | 2804/3603/5097 → 1643/2388/4426 | 1355252 → 1428272 | 1919295 → 1172515 | 600 → 434 |
| LiquidGlass | 348/460/536 → 231/317/380 | 2837/3381/5059 → 2042/2721/4175 | 1645133 → 1423511 | 1750908 → 1184947 | 707 → 413 |
| Conversation | 324/429/463 → 245/364/504 | 2903/3299/4740 → 1942/2674/4042 | 1444839 → 1416635 | 1731988 → 1251479 | 646 → 426 |
| VistaAero | 315/407/554 → 215/271/322 | 2615/3865/6864 → 1908/2579/3388 | 1539704 → 1401187 | 1576606 → 1095242 | 659 → 395 |
| Sidebar | 170/328/528 → 157/295/388 | 1785/3458/4189 → 890/1211/1471 | 877579 → 990604 | 859861 → 756417 | 390 → 304 |
| Home | 128/214/274 → 119/144/161 | 1737/2110/3026 → 848/1085/2634 | 562409 → 687851 | 682238 → 605865 | 298 → 224 |

#### `llvmpipe` with retained GPU panes

| Scene | CPU µs | Pass µs | Instructions | Cycles | Mesh B | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Settings | 552/721/728 → 213/863/1672 | 3491/4026/5281 → 2991/3674/3801 | 2000406 → 465349 | 2799825 → 1127827 | 214016 → 7376 | 903 → 211 |
| Diff | 446/637/803 → 332/667/793 | 4271/5006/5502 → 2096/2888/3343 | 1688258 → 997968 | 2229887 → 1773995 | 146200 → 41880 | 775 → 477 |
| VistaAero | 325/456/720 → 278/424/477 | 2645/3959/4943 → 2150/2793/4581 | 888700 → 841224 | 1634710 → 1406443 | 84624 → 52856 | 508 → 388 |
| BetterPaseoTasks | 302/460/525 → 173/694/902 | 2575/3039/5119 → 1956/2659/3066 | 1630973 → 464859 | 1544388 → 870702 | 245984 → 7376 | 801 → 232 |
| LiquidGlass | 277/436/673 → 327/476/573 | 2674/3204/4786 → 2342/2865/5563 | 989193 → 1102850 | 1374954 → 1732134 | 101720 → 52792 | 587 → 469 |
| Split | 243/565/799 → 253/402/468 | 2737/3203/4861 → 2389/3025/3589 | 956985 → 1047488 | 1303966 → 1359972 | 32160 → 7936 | 548 → 519 |
| Explorer.Files | 231/298/331 → 282/424/630 | 2407/2808/4451 → 2003/2906/3651 | 804244 → 903460 | 1237835 → 1432245 | 51208 → 30576 | 465 → 451 |
| Conversation | 209/309/933 → 268/395/440 | 2584/2962/4807 → 2071/3031/4893 | 878919 → 995857 | 1062687 → 1368700 | 70488 → 49856 | 513 → 444 |
| Sidebar | 149/319/387 → 140/342/449 | 1694/2106/2769 → 1046/1673/3135 | 603296 → 691240 | 764677 → 708413 | 72160 → 57776 | 359 → 311 |
| Home | 106/118/143 → 106/139/184 | 1438/2106/3838 → 958/1247/2998 | 390737 → 390472 | 540943 → 567249 | 22320 → 7936 | 246 → 198 |

### Windowed OpenGL `glow` (`e72cbe59` → candidate)

| Renderer | Scene | Total frame µs | Layout µs | Cycles |
| --- | --- | ---: | ---: | ---: |
| `glow` GPU | Home hover | 481/946/1066 → 221/393/568 | 249/453/521 → 107/217/302 | 2694583 → 1144895 |
| `glow` GPU | Settings hover | 947/1602/2145 → 788/1149/1399 | 420/749/1011 → 331/533/652 | 4292669 → 3069475 |
| `glow` SW (`LIBGL_ALWAYS_SOFTWARE=1`) | Home hover | 1180/1430/1862 → 910/1215/1342 | 389/477/615 → 303/400/423 | 10725873 → 7172613 |
| `glow` SW (`LIBGL_ALWAYS_SOFTWARE=1`) | Settings hover | 2540/3310/3440 → 2481/2892/3764 | 581/775/887 → 526/647/986 | 16104551 → 15051725 |

### Parity and rejected variants

- **Exactness:** `--bench-digest` produces identical SHA-256 `b7f1821c2f697431a0ea55f48623f532daacdd558f0b71a5f14736ef59e75a1b` across both release builds in the same minute. All 18/18 `kept` vs `anew` PNG pairs across `wgpu` (dark, light, Vista Aero, Liquid Glass, extra views, `llvmpipe`) and `glow` (GPU and software OpenGL) match byte-for-byte (`AE = 0`). All new unit tests (`exact_batch_coalescing_merges_interleaved_icons_and_preserves_overlapping_order`, `coalesce_cpu_meshes_merges_disjoint_and_keeps_overlapping_order`, `pane_chrome_and_titlebar_retain_and_invalidate_on_key_change`, `cached_backdrop_matches_analytical_shader_pixels`, `occlude::tests::*`, and `subtract_occluders_never_drops_unhit_strips_when_cap_is_reached`) were verified to fail on planted faults.
- **Rejected – hardware GPU `solid_pipeline` (`blend: None` at 4,096 px²):** Regressed Radeon GPU pass +85% to +144% from RADV color-buffer flushes and pipeline-state invalidation; restricted to `DeviceType::Cpu`.
- **Rejected – runtime `uv == 0` branch inside hardware GPU `fs_main_gamma_fast`:** Helped `llvmpipe` -14% but regressed Radeon GPU pass +9% (+3.4 µs); split into branchless `fs_main_gamma_fast` for hardware GPUs and `fs_main_gamma_sw` for CPU adapters.
- **Rejected – scissor-strip `subtract_occluders` on all dynamic meshes:** Regressed Radeon pass +10% and `llvmpipe` +37%; restricted to `is_fully_occluded` on small dynamic meshes plus `subtract_occluders` only on large (`>= 120,000 px²`, `<= 256` indices) dynamic backgrounds on CPU adapters.
- **Rejected – disabling dynamic occlusion culling on hardware GPUs:** Saved ~2% CPU preparation on GPU panes but regressed Radeon GPU pass +35% on `Home` (`24.5 → 33.0 µs`) and +36% on `Sidebar` (`26.7 → 36.2 µs`); retained with a 48-index hardware scan cap.
- **Rejected – lowering `STILL` from `4` to `2`:** Increased `Split` instructions +10% from repeated `fold()` uploads during hover sweeps.
- **Rejected – lowering `scan_sw_solid_runs` threshold from `4,096` to `1,024 px²`:** Added +11% CPU instructions on `Home` `llvmpipe` from excess pipeline switches.
- **Rejected – clearing `ScrollArea` `state.vel[d]` on `stick_to_end` / clamp:** Cut 15 conversation/explorer scenes by 35%–50% in `bench-fast` but shifted `chat.*` and `find` by 1 px after `settle()` in `--bench-digest`; reverted to preserve exact digest parity.
- **Rejected – retaining `ActiveView::NewWorkspace` in `Pane::Page`:** Regressed `NewWorkspace` instructions +8.3% (`1,162k → 1,259k`) because its composer schedules `motion::next_frame` every frame (`Page: due: 60`); reverted.

## Long conversations and workspace switches

The baseline here includes the [first desktop scaling pass](#desktop-scaling-on-large-inputs). The host and comparison method are the same. The 100,000-row sweep precedes the final streamed-table height change. It contains no tables.

### History storage and long chats

On Linux x86-64 a timeline row occupies 312 bytes, down from 864. Only calls with details allocate a separate 568-byte payload. Updates reuse that allocation. At exact capacity a history made entirely of detailed calls needs 880 bytes per row plus allocator overhead. Reloads index the previous rows by position and reuse Markdown and timing data.

The [turn rail](https://github.com/maci0/hexu-ui/blob/main/src/ui/turn_rail.rs) stores the prompt index, fractional position and status in 16 bytes per turn instead of 72. It reads preview metadata only for the hovered turn. The timeline still visits offscreen rows to preserve scroll offsets. At 100,000 rows the original hover profile spent 64% of sampled instructions in the layout loop and 16% in grouping.

| 100,000-row scale case | Thread CPU µs | Instructions (M) | Cycles (M) | Allocated bytes |
| --- | ---: | ---: | ---: | ---: |
| `frame.hover` | 9,337 → 7,962 | 50.95 → 35.41 | 50.31 → 43.20 | 5,965,882 → 2,180,647 |
| `frame.long_turn` | 8,006 → 8,105 | 47.50 → 31.60 | 43.51 → 43.73 | 895,756 → 890,620 |

The single long turn showed no speedup. During `history.load=100000`, peak extra heap fell from 149,665,954 to 110,639,147 bytes. Allocation calls rose from 7.6 to 8.2 per row. Peak RSS across the three cases was 255,864 → 234,824 KiB.

At 10,000 rows, `find.type` took 17.95 → 16.73 ms per frame in the scale sweep. Its peak extra heap fell from 74.62 to 65.62 MB. Running only that case gave peak RSS of 150,720 → 138,248 KiB. The original mixed sweep below used 186,784 → 144,228 KiB on the final comparison. This measurement varies with the process's previous allocations. An earlier pair of builds before table height reuse gave 187,196 → 200,052 KiB.

### Rendering and search

[Render cases](https://github.com/maci0/hexu-ui/blob/main/src/bench/render.rs) use 150 frames after 40 warmups. `LongChat` and `LongFind` use 10,000 rows. `LongFind` keeps the query `turn` open. `StreamTable` starts with 200 body rows and appends one per frame. CPU time includes submission. GPU time covers the render pass. Triples give p50/p95/p99.

| Scene | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: |
| StreamTable | 1,106/1,258/1,446 → 390/446/559 | 41/41/43 → 41/41/43 | 13.23/15.54/15.77 → 3.14/3.16/3.17 | 5.67/6.39/7.51 → 1.96/2.26/2.51 |
| LongChat | 642/850/1,693 → 641/793/1,017 | 41/42/43 → 41/42/43 | 7.38/7.76/7.88 → 5.98/6.26/6.37 | 3.24/3.90/8.18 → 3.14/3.82/4.88 |
| LongFind | 563/634/655 → 603/850/1,064 | 44/44/45 → 44/45/45 | 5.76/5.84/5.85 → 5.38/5.46/5.46 | 2.90/3.21/3.41 → 2.99/4.24/5.34 |
| DenseFind | 867/963/1,315 → 769/884/1,094 | 52/53/53 → 52/53/54 | 9.70/9.76/9.76 → 8.68/8.76/8.77 | 4.44/4.84/6.64 → 3.96/4.47/4.68 |
| Conversation | 177/232/300 → 173/215/249 | 41/42/43 → 41/42/43 | 0.95/1.18/1.27 → 0.94/1.17/1.26 | 0.84/1.08/1.27 → 0.81/1.00/1.17 |

Peak RSS for these five scenes was 193,688 → 184,108 KiB. LongFind slowed in the short runs. Three more alternating pairs at 480 frames gave CPU 554/654/708 → 532/587/743 µs with cycles 2.86/3.34/3.60M → 2.76/2.99/3.62M. Its p99 remained higher. StreamTable at 480 frames took 1,460/2,059/2,472 → 376/400/467 µs, with 6,979 → 1,276 allocations per median frame.

[Markdown](https://github.com/maci0/hexu-ui/blob/main/src/markdown.rs) shares layout jobs with their shaped text. For simple top-level pipe tables, appends parse the header, separator, unfinished line and new rows. A line-count check still scans the prefix. Interruptions, ambiguous input and carriage returns take the normal parser. Changed widths invalidate old heights. Selection, Find, accessibility and Win2k keep full layout on append.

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

- [Explorer](https://github.com/maci0/hexu-ui/blob/main/src/state/explorer.rs) moves discarded trees and diffs into the LRU. Switching scopes still copies a snapshot because two scopes can resolve to the same live comparison. Five alternating pairs of 21 fixtures used the extracted save methods. Large-case instructions dropped from 53.78M to 1,605 and cycles from 18.32M to 1,868.
- [History planning](https://github.com/maci0/hexu-ui/blob/main/src/state/history.rs) keeps the best 128 ranked candidates and all open tabs. The daemon takes up to 48 additional agents. The local cache prefers the active workspace. Five alternating pairs used precomputed status, constant fetch limits and no I/O. The 48-tab case used 25 calls per run and the 500-tab case used two.
- [Socket buffering](https://github.com/maci0/hexu-ui/blob/main/src/daemon_socket.rs) advances a cursor and compacts partial frames on refill. A burst of 128 × 64-byte frames moves zero unread bytes, down from 520,192. In three alternating pairs of 1,000 groups of 20 ready 8 KiB reads, p50/p95/p99 µs fell from 4.05/4.21/4.35 to 0.50/0.54/0.70. One 8 KiB frame was flat at 0.224 → 0.223 µs p50. Delaying the buffer reset until refill was rejected after a 359 → 381 ns single-frame pilot.

## Desktop scaling on large inputs

The largest change is in a stress case. Rebuilding a chain of 3,500 running agents takes 1.38 ms instead of 17.41 s. [Subagents](https://github.com/maci0/hexu-ui/blob/main/src/subagents.rs) assigns owners from the roots and propagates activity back once per edge. Walking every ancestor chain with a linear cycle check took cubic time. Child sorting is unchanged.

Linux 7.3.10, Ryzen 9 7950X, Radeon RX 7900 XTX, Mesa 26.3.2, Rust 1.100.1. Tables show medians of three alternating pairs of locked release builds with the `bench` feature, starting from `163db30f` with the same benchmark cases. The first two rows precede the final multi-character Find change. A repeat on the final build took 1,380 and 2,889 µs respectively.

### Work per operation

[Scale cases](https://github.com/maci0/hexu-ui/blob/main/src/bench.rs) measure the calling thread before GPU submission. Allocated bytes include reallocations across the process during the operation. Peak heap and resident memory are separate measurements. Use the case and size in the first column with `--bench-scale`.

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

[Offscreen render cases](https://github.com/maci0/hexu-ui/blob/main/src/bench/render.rs) use 1,280×820 pixels and 40 warmup frames. CPU time includes layout, tessellation, upload and submit. GPU timestamps cover only the render pass. Each triple gives p50/p95/p99.

| Scene | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: |
| DenseFind | 8,686/9,023/9,888 → 807/855/952 | 52/54/54 → 52/52/53 | 257.53/257.55/257.58 → 9.70/9.74/9.75 | 46.11/47.54/51.94 → 4.25/4.40/4.72 |
| ToolOutput | 1,963/2,046/2,546 → 327/354/368 | 41/43/43 → 41/42/42 | 40.70/40.77/40.78 → 2.50/2.57/2.57 | 10.29/10.69/11.52 → 1.66/1.78/1.83 |
| LargeBoard | 590/695/877 → 328/368/443 | 39/40/41 → 39/40/41 | 6.14/6.15/6.16 → 3.19/3.20/3.21 | 3.05/3.55/4.35 → 1.67/1.83/2.23 |
| Conversation | 168/201/215 → 171/203/239 | 41/42/43 → 41/42/43 | 0.95/1.18/1.27 → 0.95/1.18/1.27 | 0.81/0.97/1.06 → 0.81/1.00/1.18 |

The ordinary conversation control showed no gain and a higher p99. All 1,345 `--bench-digest` frames matched (SHA-256 `82413e301a886295284de9daa039c542c09021bfcf67e71c5e5f740564bb3fa2`). Disconnected Xvfb/glow `HEXU_UI_SCRIPT` shots matched between retained and fresh draws. A 20-pixel difference between builds in the palette was confined to the blinking caret. Repeat captures matched at the same caret phase.

From the repository root, build the instrumented binary and run the four scenes with Ghostty enabled.

```sh
make -C ../hexu-ui ghostty
HEXU_UI_GHOSTTY_PREFIX="$PWD/../hexu-ui/builds/ghostty-vt" cargo build --manifest-path ../hexu-ui/Cargo.toml --locked --release --features bench
HEXU_UI_SCENES=Conversation,ToolOutput,DenseFind,LargeBoard HEXU_UI_FRAMES=150 ../hexu-ui/target/release/hexu-ui --bench-render
```

- `ToolOutput` opens Find to force redraws of a collapsed task with 4 MiB of output. Menu actions borrow the payload. Without provider descriptors, only a direct child session can link to the call.
- `DenseFind` highlights 4,000 occurrences of **t** in one 10,000-character reply. The match index stores one cumulative count per matching message. Highlighting advances through characters, sections and wrapped rows in order. Counts matched the original on 40,000 generated ASCII and Unicode cases.
- `LargeBoard` has 10,000 live tasks. A lane rebuild or mutable access to the agent map invalidates the live cost subtotal. Archived costs still sum in display order on every frame. Ignoring the revision failed the cost test with 64 instead of 68. Keeping the extra height array reference failed the single-owner assertion.

### Terminal and diff measurements

These isolated Linux measurements use `rustc -O` and exclude UI painting and GPU work.

- [Ghostty grid read and drop](https://github.com/maci0/hexu-ui/blob/main/src/terminal.rs), 200×50 cells, 100 warmups and 1,000 reads per run, three alternating pairs. Sharing ASCII text and reserving the grid cut Rust allocations from 10,013 to 1 on a full ASCII screen (1,320,560 → 400,000 bytes). Median p50/p95/p99 µs went from 331/356/454 to 149/155/199. Mixed Unicode went from 324/396/531 to 241/321/484 and 8,013 → 4,001 allocations. Blank went from 171/238/313 to 144/190/250. Cell text, positions, colors and flags matched.
- [Line diff](https://github.com/maci0/hexu-ui/blob/main/src/line_diff.rs), five alternating pairs of 20 calls each. Skipping unreachable Myers overlaps cut a 10 → 10,000 line replacement with one shared line from 1,921 to 2.41 µs (54.04M → 40.6K instructions, 9.13M → 10.9K cycles). Replacing 1,000 lines with disjoint text went from 2,679 to 28.2 µs. Both take pre-split lines.
- Counting a single middle edit in 10,000 lines took 182 → 6.92 µs and allocated 1,048,652 → 208 bytes (100 calls per run). Counts use matching byte blocks up to line boundaries and the edit distance without reconstructing the edit script. Rejected double-ended line iteration at 197 µs. Omitting the short direct search took 577 µs for first and last edits, versus 519 µs originally and 299 µs with it. Operations, indices and counts matched on 580,072 input pairs including Unicode, mixed line endings and the 2,048-edit boundary.

## Spydr run counts and activity

Linux Sortie, two debug probes of `bc92987e` (isolated loops, not whole frames/speedups; both failed at texture cleanup post-timing): approval count (107 tasks) `3.8–7.9 µs/call`; progress chips (7 tasks) `32–33 µs/redraw`; Activity (103 events filtered + visible rows) `0.65–2.12 ms/redraw`. Fix: sidebar caches counts until root changes; Activity indexes last 400 events by run (rebuilt on log change); progress chips use fixed counters/targets.

Spydr indexes calls by task for scheduler passes, web cards and manager snapshots. Queue positions preserve worker order. Dense IDs use two arrays (16 bytes/call for contiguous unique IDs on 64-bit Linux). Gaps spanning more than four slots per call use a hash map for queue heads.

### Isolated operations

From `hexu-ui`, run `cargo test --locked --release --features bench --bin hexu-ui spydr -- --ignored --nocapture --test-threads=1`. Local Linux, one call per task. A pass counts matches for every task. Cold includes building the index. Sparse IDs have stride 100.

| Tasks | Scan | Cold | Warm |
|---|---:|---:|---:|
| 4 contiguous | 23 ns | 77 ns | 22 ns |
| 40 contiguous | 333 ns | 138 ns | 65 ns |
| 40 sparse | 355 ns | 362 ns | 93 ns |
| 4,000 contiguous | 5.57 ms | 9.34 µs | 4.83 µs |
| 4,000 sparse | 5.98 ms | 34.4 µs | 13.7 µs |
| 40,000 contiguous | 898 ms | 104 µs | 36.5 µs |
| 40,000 sparse | 844 ms | 403 µs | 175 µs |

Set `HEXU_UI_SPYDR_STRESS=1` for synthetic contiguous queues of 65,536, 131,072 and 262,144 calls. At 262,144, three release runs took 34.0/127.7/94.5 s scanning, 1.72/2.03/2.81 ms cold and 282/295/323 µs warm. Each scan took one pass, so shared-host load matters. Two standalone test processes peaked at 301,356 and 301,444 KiB including fixtures. This measures lookup throughput at extreme scale. The default run limit is 40 tasks.

An extracted probe (`rustc -O`, 136-byte call records) took 185 µs growing the sparse map on demand vs 84.3 µs reserving it at 4,000. Peak RSS across sizes through 40,000 was 10,772 KiB.

Sparse queue heads and web nodes share a map that mixes task IDs before hashing. In an extracted probe with 4,000 IDs spaced 4,096 apart, a warm pass took 34.6 µs with the standard map, 256 µs with raw Fx keys and 13.4 µs with mixed Fx keys. The in-tree probe includes this stride.

Budget checks walk to the root in a four-way tree. Split and delete update ancestor counts, and load rebuilds them bottom up (outside the timed loop). Counts add one `usize` per task. Release timings for 29 checks at 40 tasks were 10.5 µs → 272 ns and for 374 checks at 500 tasks, 1.55 ms → 9.33 µs.

Removal includes building the index and compacting the queue, with one queued call per task and an empty outbox. The extracted probe (`rustc -O`) took 5.71 → 1.40 µs at 40 calls, 19.1 ms → 139 µs at 4,000 and 2.06 s → 2.40 ms at 40,000. Peak RSS for batched removal was 18,892 KiB including fixtures. In-tree release times were 1.14 µs, 147 µs and 3.27 ms respectively.

Radial layout uses breadth-first slices and checks an overlapping pair until it separates. An extracted Linux probe (`rustc -O`, four-way trees, stretch 1.4) took 9.09 → 1.91 µs at 40 tasks, 765 → 57.5 µs at 500 and 28.7 ms → 580 µs at 4,000. Sorting by x for every size cost 2.58 vs 1.54 µs at 40. Checking all pairs cost 40.7 vs 20.0 µs at 200, so the sweep starts above 128. Coordinates matched bitwise across 864 synthetic layouts. In-tree release times were 2.03 µs, 75.0 µs and 822 µs at 40, 500 and 4,000 tasks.

Reply selection scans backward to the last prompt and moves the first error or nonblank assistant reply it encounters. The release probe `bench_history_reply` compares forward copying with backward selection on pages ending in an unpadded reply. Median times across three runs of 2,000 selections were 25 → 9 ns for one 128-byte message, 1,084 → 8 ns for 20 × 4 KiB and 42,371 → 8 ns for 200 × 16 KiB. The probe reuses the page and excludes fetching, decoding and dropping it. Trailing blank entries require more visits, and trimming padded replies can allocate.

Parent summaries stop after two nonempty paragraphs or 400 characters. Large replies first use a UTF-8 prefix of up to 1,604 bytes to bound the newline search. If headings or trailing whitespace leave the summary undecided, extraction retries with the full input. In three Linux release runs of `bench_summary`, median times for full processing → early exit were 370 → 52 ns for three bytes, 2.10 ms → 151 ns for 480,000 bytes of short paragraphs, 1.49 ms → 2.86 µs for 100,000 short lines and 267 µs → 962 ns for one 600,000-byte Unicode line.

Spydr writes fenced results directly into reviewer, synthesizer and aggregator prompts. In three Linux release runs of `bench_candidate_listing`, median times for eight candidates fell from 3.54 µs to 486 ns for 128 bytes each. At 64 KiB each, plain text took 655 → 24.8 µs, repeated fenced code took 716 → 446 µs and all backticks took 1,331 → 441 µs. An extracted prompt assembly probe with eight 1 MiB replies peaked at 45,280 → 18,676 KiB RSS across two runs per variant.

### Loaded web frames

For the loaded web, build with `cargo build --locked --release --features bench` in `hexu-ui`. Run `HEXU_UI_SCENES=Spydr.Loaded HEXU_UI_FRAMES=360 target/release/hexu-ui --bench-render`. The fixture has 341 tasks in four branching levels and 256 queued workers. `HEXU_UI_SCENES=Spydr.Loaded target/release/hexu-ui --bench-digest` adds 120 pointer frames to the usual digest. The original `Spydr` scene opens an empty page.

Local Linux string probes (`rustc -O`, 341 tasks) took 17.6 µs for card labels and tooltips, 8.1 µs with a pointer check and 3.4 µs with the check and borrowed labels. Building call details for all 256 leaves took 6.38 µs vs 646 ns when limited to the 60 reported tasks. The manager still counts all calls.

The web packs geometry in task ID order and computes each connecting curve at most once per frame. A synthetic geometry pass over 341 contiguous IDs took 25.8 µs with three ordered maps, 10.4 µs with one, 3.95 µs with an Fx map and 1.2 µs with direct vector offsets.

Linux RX 7900 XTX, release, `b3e39b78` plus the same fixture in all three builds. Load the graph texture before frame one because its asynchronous arrival changed the digest between repeats. Medians of three alternating runs per build, 40 warmup frames then 360 measured frames each. CPU covers UI through queue submit. Vulkan timestamps cover the render pass separately.

| Metric, p50 / p95 / p99 | Original | Before packing geometry | Packed |
|---|---:|---:|---:|
| CPU µs | 1,072 / 1,175 / 1,214 | 542 / 624 / 668 | 444 / 508 / 575 |
| Instructions (millions) | 12.83 / 13.00 / 13.00 | 6.05 / 6.12 / 6.12 | 5.25 / 5.25 / 5.25 |
| Cycles (millions) | 5.61 / 6.15 / 6.29 | 2.89 / 3.32 / 3.48 | 2.35 / 2.71 / 3.10 |
| GPU pass µs | 25.2 / 25.8 / 26.0 | 24.9 / 25.4 / 25.7 | 24.9 / 25.4 / 25.6 |

Packed CPU p95 ranged from 503 to 534 µs. Median allocations fell from 4,295 to 1,221 and mesh bytes from 1,347,760 to 366,256. Maximum process RSS across runs rose from 195,240 to 198,460 KiB. All 1,465 digest frames matched twice per build (SHA-256 `d94c1e7fe3bf2152c7c95d3fc4f12949f876fb13b8bec290f907a9cb4fc38133`). With motion off, retained and freshly painted `shot` PNGs matched byte-for-byte across builds on Xvfb with software Vulkan.

## Full frames by screen

[Render benchmark](https://github.com/maci0/hexu-ui/blob/main/src/bench/render.rs) runs one offscreen redraw through queue submit (bypasses window damage tracking/VSync). CPU = layout, tessellation, texture/buffer updates, encoding, submit; separate Vulkan timestamps bracket the render pass only (exclude transfers, readback, polling, present; do not sum). All 10 tables / 244 rows (1,625 cells): [hexu-ui-render-frames.json](benchmarks/hexu-ui-render-frames.json).

### Inputs and counting

Linux Sortie, Rust 1.101.0, `cargo build --release --locked --features bench` (`hexu-ui`). A = `28f86da3` + bench from `1d08e31`; B = `e8f41e9`. Run `target/release/hexu-ui --bench-render` (Vulkan timestamp queries); `HEXU_UI_SCENES=Home,Settings` filters scenes; `HEXU_UI_BENCH_SHAPES=1` leaves CPU shapes to egui and disables pane GPU/custom shader setup (both submit via wgpu).

1,280×820 per-scene thread, 40 warmup + `HEXU_UI_FRAMES=120` pointer moves (16 ms simulated). Fixture: 40 workspaces, 203 history entries/chat (2 in Split), 200 Files entries, 200 added Diff lines, Sidebar moves left panel, Home unselected, Explorer.Disk/Cua cover storage/CUA; other pages lack live daemon data; Cleanup disabled (avoids home scan). Uncovered: live terminal output, browser video, remote desktop, not every settings section, plugin pages, loaded data at arbitrary scale; worker/shader/clock timing can vary.

Times: p50/p95/p99 µs (nearest rank), A → B = median across alternating runs per percentile; other cols p50. Mesh B = ordinary egui vertex+index bytes/f (excl. textures/persistent buffers/callbacks). Allocs = process-wide CPU-prep calls. HW counters = user-space submitting thread (unavailable on Sortie VMs). Peak RSS = full process incl. driver host memory.

### Where the work went

First diagnostic (24 frames post-warmup, `48e6faa`, nested debug clocks = ranking only, llvmpipe software Vulkan): largest CPU p50s LiquidGlass `18,104`, Diff `14,097`, Explorer.Files `12,080`, Conversation `12,056`, Settings `12,001`, Split `11,964 µs`; longest pass Vibe `50,056 µs` (all 37 scenes in `initial_software_vulkan` of [hexu-ui-render-frames.json](benchmarks/hexu-ui-render-frames.json)).

- Settings rendered 16 theme + 8 terminal cards/f even offscreen (`530 µs`/17 preview calls, `78 µs`/8). Now skips fully hidden miniatures; shared Settings/setup grids retain built-in previews with live selection, hover, focus, a11y.
- Home replayed 4 parts (`156 µs`), then tessellated `534 µs` (43 jobs, 120,584 ordinary mesh B; meshes built before texture upload stayed ordinary). After 4 stable replays, panels upload once; adjacent static CPU shapes share a graphics lock and >=16-shape runs replay as meshes (moving parts keep order; single group at original clip/offset avoids 2nd upload).
- Glass edge callback drew 1 full-card triangle discarding interior (LiquidGlass pass `29,019 µs` llvmpipe). Four disjoint scissors skip interior while keeping viewport/shader/UVs (backdrop still covers window).
- Vibe sky/corona/graph have independent animated inputs; Arena/terminal/browser use egui geometry/textures. Existing renderer already reuses dynamic buffers, atlas bindings, pipelines; dynamic uploads, full clear, startup probe, and those shaders stay unchanged (whole-view caching would also need worker results, deadlines, and input handling per view).

### Release comparison

No scene reached 90% cut in both intervals. CPU p50 win requires slowest B < fastest A in time, instructions, and cycles, with median cut > larger within-build range (pass time checked independently; unrounded samples). Statistics excluded from speedup counts (background variance).

Host: Ryzen 9 9950X, Radeon RX 7900 XTX, Mesa 26.3.3. Two 4-vCPU Sortie VMs: llvmpipe, LLVM 20.1.2, Mesa 25.2.8 (compare same host+mode only). Peak RSS per mode (KiB, A → B) lives in `peak_rss` of [hexu-ui-render-frames.json](benchmarks/hexu-ui-render-frames.json).

- **Radeon, GPU panes (37 scenes in `radeon_gpu_panes`):** 9/37 passed CPU check, 15 lower pass. Top CPU cut ~36% Explorer.Sortie (`294→189 µs`); top pass cut ~11% LiquidGlass (`50→45 µs`, VistaAero `52→47`); Vibe flat (`123 µs` pass). Home: 43→13 jobs, `120,584→22,320` mesh B, CPU medians `168, 159, 165 → 128, 117, 109 µs`. Budget misses: Settings p50 `584→409` but p95 `862→1,056 µs` (p99 `1,592→1,604`), Split p99 `598→1,152 µs`. First run had higher Arena (`250→285`) / Spydr (`287→312`), overlapping on 360f repeat.
- **Radeon, CPU shapes (`radeon_cpu_shapes`):** 7/37 passed CPU check; Browser `266→158 µs`; allocs fell in 35/37 scenes (incl. Statistics); pass slightly higher in 17 scenes (<1 µs typically; CPU folding still uploads meshes). Settings `713/2120/3495→516/896/1405 µs`, Diff `608/1530/2441→562/1387/2132 µs`.
- **SW Vulkan (`sw_vulkan_cpu_shapes`, `sw_vulkan_gpu_panes`):** 37-scene ABAB runs took `161, 290, 393, 403 s` (CPU shapes) and `167, 272, 326, 341 s` (GPU panes). No repeatable pass speedup; all missed 1 ms p95; diagnostic/work-count only (host drift, no HW counters).

### Repeat measurements on the Radeon

360f ABABAB w/ GPU panes (`radeon_repeat_360f`): Arena CPU medians `299, 228, 280 → 285, 310, 277 µs`, Spydr `357, 257, 295 → 321, 306, 312 µs`; RSS `214,252, 220,876, 219,096 → 217,768, 214,176, 201,296 KiB`.

Statistics varied as worker finished (120f: 31 vs 565 shapes). 2,400f ABABAB (`radeon_statistics_repeat_2400f` in [hexu-ui-render-frames.json](benchmarks/hexu-ui-render-frames.json); GPU panes agreed on mesh B across all 6 runs; 1 CPU-shapes baseline had `150,192` vs `275,136 B`; neither proves speedup; RSS KiB GPU `128,444, 125,584, 124,500 → 121,940, 124,424, 126,880`, CPU `113,620, 123,972, 125,240 → 126,980, 124,008, 112,468`): GPU panes CPU `463/1361/2281 → 426/1367/2210 µs`, CPU shapes `462/998/1865 → 446/1010/1680 µs`.

### Window and list checks

Disconnected 1,280×820 dark Xvfb window, motion/VSync off; hover 3 s (Home/Settings/AgentGraph/Statistics) or 2 s (others) post-warmup/switch; ABAB median p50/p95/p99 µs (8–93f glow, 22–301f wgpu; short runs can report the maximum as p95/p99; diagnostic only). wgpu draw thread includes driver waits; GL draws on UI thread; separate from pass timestamps. All 42 rows in `window_xvfb` of [hexu-ui-render-frames.json](benchmarks/hexu-ui-render-frames.json) (glow p50 range `3,451–15,807 → 3,306–13,197 µs`; wgpu UI `6,456–14,902 → 6,177–17,366 µs`, draw thread `581–78,828 → 538–81,734 µs`).

`--bench-scale` (100/1K/10K, Sortie SW Vulkan VM, ABAB, calling thread pre-submit) lives in `bench_scale` of [hexu-ui-render-frames.json](benchmarks/hexu-ui-render-frames.json). At 10K: hover `2,541, 2,544 → 3,968, 2,379 µs`; scroll `3,408, 2,844 → 4,189, 2,689 µs` (slower in 1 pair, faster in 1). Input-size costs remain; visible-row complexity unproven UI-wide.

### Parity and rejected variants

`--bench-digest` (pane retention on, 1,345f): SHA-256 `d97eddf1fc58d4e1c158b54a5f2793a65a257559bdb598bc3da757820b00fe4c` on both builds. All 14 kept/fresh PNG pairs matched byte-for-byte across the two builds with identical configuration paths (Home/Settings × wgpu dark/glow dark/Vista/Liquid Glass, plus Terminal/Schedules/Statistics/AgentGraph/Spydr/scrolled Settings on wgpu dark). `HEXU_UI_SHOTS` outputs with `HEXU_UI_SCRIPT` values: `warm=0.7,point.0.5.0.5=0.6,shot=8,view.Settings=0.8,point.0.5.0.5=0.6,shot=8` and `warm=0.8,point.0.92.0.15=0.7,view.Terminal=0.8,shot=7,view.Schedules=0.8,shot=7,view.Statistics=0.8,shot=7,view.AgentGraph=0.8,shot=7,view.Spydr=0.8,shot=7,view.Settings=0.8,notch.0.65.0.66=1.3,shot=7`.

Pane store sweeps every 64 passes; <=1 folded sequence/picture replayed only at original clip/position; key covers scale, atlas, tessellation options, shapes, child parts, geometry. Preview ID covers UI scope + theme name; key adds both coords and the colors (partly visible or fractional physical sizes paint directly). Hidden panels check last invalidation pass; parent replay can skip child counter bumps. In disposable builds, removing options/part key check, hiding a replaced texture, uploading a single group twice, shrinking rim inset, preventing preview reuse, zeroing coord key, and missing hidden invalidation each failed its test; rim test checks full vs 4 scissors at 1×/1.25×/1.75× (both materials, 2 clips, <1/3 area).

**Rejected:**
- Folding CPU shapes globally broke 9 shape-reading tests (renderers opt into mesh replay only). Early 12-scene Radeon pilot (no hidden-panel fix): Settings `430/657/737 → 257/326/367 µs`, pass `48/48/49 → 49/50/50 µs`.
- On `28f86da3`, treating nested rows as hidden altered scrollbar in `chat.Full.Detailed 2`; retaining clipped Settings preview added 236 triangles in `view.Settings 4` and scrolled window differed. Radeon Settings `422/584/637 → 314/426/732 µs`, mesh B `410,648 → 209,128` (not counted).

## Theme menu

Linux Sortie, `bench-fast`, a temporary in-process test timing the calling thread. With 30 themes (17 built-in, 13 from a plugin), p50 per pass: 17 built-in palettes `0.35 µs`, 13 plugin palettes `15.9 µs`, grouping and matching `2.0 µs` without a query and `4.3 µs` with one. A pass of the menu alone took `110 µs` p50 and `140 µs` p95, against `5.3 µs` closed. Palettes are therefore built each frame, only for the rows in view, and no palette cache was added. The release build and the whole frame were not measured.

## Theme transition baseline

The curtain captures the old theme once, then replays its mesh batches through up to four expanding-aperture clips per refresh for 340 ms. `HEXU_UI_SCENES=ThemeChange HEXU_UI_FRAMES=132 target/release/hexu-ui --bench-render` schedules six theme changes at 1,280×820 with 40 workspaces and 203 history entries. After 40 warmup frames, the scene alternates the configured theme between Midnight and Paseo Dark every 22 frames at 16 ms per frame with the pointer fixed. It checks that all six changes reach the renderer. The earlier preview-based measurements below included three reveals per 132 frames because the UI could restore the configured theme. The offscreen benchmark reports CPU through submit and a separate render-pass timestamp. It bypasses window damage tracking by default.

Diagnostic on the existing local release binary, Xvfb with software Vulkan, 1,000×800, disconnected Home, four `key.ctrl+alt+T=0.45` script parts after skipping setup. Each part sampled 22–29 frames, including the input and settled frames. Across parts, UI-thread CPU p50/p95/p99 ranges were `1.58–1.88 / 2.07–2.42 / 2.27–2.67 ms`. Whole-frame wall ranges were `5.17–7.03 / 16.73–23.08 / 21.11–34.01 ms`. Median instructions were `1.27–1.38M` and median cycles were `6.75–7.99M`. A separate filmed run captured the aperture. This diagnostic did not collect GPU timestamps.

A flat CPU profile (`perf record -e cpu-clock:u -F 997 --clockid monotonic`, `HEXU_UI_SLOW_FRAMES=0`, 24 parts of 0.40 s) collected 631 main-thread samples across 174 timed theme script frames. The software Vulkan driver accounted for 155 samples, LLVM for 89, AccessKit for 28, and tessellation symbols for 13. This ranks sampled symbols on software Vulkan only.

An isolated headless Weston session on the Radeon host captured the original aperture in a 1,000×800 Wayland window. An unfilmed rerun sampled only 7–8 frames per 1.6 s theme script part, including settled frames. Whole-frame p50 ranged from 1.47–2.05 ms, with p95 and p99 both taking the maximum of 1.95–2.26 ms. Use the fixed-time render scene for the transition cost comparison.

`HEXU_UI_BENCH_CURTAIN_SNAPSHOT=1` enables the snapshot experiment in a build with `--features bench`. It rasterizes the outgoing meshes once and uses a direct texel load for each visible strip. For `ThemeChange`, check `snapshot_frames` for captures and compare `cpu_sum_us` and `pass_sum_us` across complete transitions. The pass sum includes both capture and display render passes.

Set `HEXU_UI_BENCH_THEME_SHOTS` to an existing directory in a separate `ThemeChange` run to save one PNG per measured frame. Compare the same frame numbers from the two paths at the benchmark's fixed animation times.

An isolated Radeon probe using the registry `egui-wgpu` renderer and the repository's aperture and mesh clipping code found 0–33 differing channels across nine opaque fixture frames at 1×, 1.25×, and 1.75× scale. All differences were one 8-bit level. A readback before compositing matched the original pixels, locating the difference in the textured egui draw. The direct texel load matched all nine frames and used at most 12 vertices per frame for the outgoing picture. A planted one-pixel sample offset failed on 8,910 channels at 1×. The opaque fixture also passed with the vendored renderer in the locked Linux release test.

The first four alternating Radeon release runs captured zero snapshot frames. Both paths used mesh replay, so the measurements provide no speedup estimate. The benchmark rejects a snapshot run with zero captures. The next experiment accepts multiple managed textures and preserves their sampler options.

Four alternating Radeon release runs of the managed-texture variant captured three snapshots per 132 measured frames. Median totals across runs were 24.30→23.42 ms CPU through submit and 2.83→2.71 ms GPU render passes, including capture. Whole-frame CPU p50/p95/p99 were 111/571/1,003→115/552/1,062 µs. GPU pass p50/p95/p99 were 19.28/32.20/34.14→19.26/23.34/42.64 µs. Ordinary mesh upload p95 fell from 1,235,232 to 55,344 bytes. Median submitting-thread instructions and cycles rose from 848,732 and 541,965 to 865,041 and 561,798. Median peak RSS was 106,620→106,906 KiB. These runs cut scene CPU and GPU totals by 3.6% and 4.3% respectively, with higher p99s.

Separate 44-frame capture runs differed by 479–1,069 pixels per frame between mesh replay and snapshot. Two original-path runs differed by 1,967–7,706 pixels per frame. The independently rendered scenes vary across process starts, so these captures cannot establish pixel equality.

Comparing each captured original frame with the frame three steps earlier found 4.81 million changed pixels over 41 comparisons. Eight comparisons exceeded the 30% full-redraw cutoff even with per-pixel precision, with a peak of 435,773 changed pixels. Wrapping the same changes in 40-pixel rows and 20 columns raised the redraw area to 8.69 million pixels and pushed 12 comparisons over the cutoff. These counts include the live view and glow. They explain why minimizing the old image's damage alone leaves substantial repaint work.

For the outgoing snapshot alone, the damage algorithm covering a 25% to 28% opening at 1,280×820 reported 344,064 of 1,049,600 pixels with 64-pixel tiles grouped by row, down from 376,832 with tiles grouped by strip. The work-count test verifies coverage of the changed pixels, reuse at the outer corner, and invalidation when the snapshot changes. These counts exclude the live view and glow.

A geometry-only sweep across five viewport sizes, three pointer positions, 60 and 120 Hz, and one to three retained buffers covered 2,430 reveal steps. With the full-render cutoff at 30%, 64×64 tiles marked 39.63% of aggregate pixels for redraw. Using 20 viewport-relative columns and 40-pixel rows marked 17.48%, with 2,101 partial steps. At the 1,280×820 sample above it marked 285,184 pixels, below the cutoff. The 32-pixel variant marked 16.84% in the sweep and required more row notes. These are damage-area counts for the outgoing image, not measured GPU time for the full frame.

Changing the opaque fixture's background to alpha 126 produced 3,128 differing channels in the first comparison frame on the Radeon. `HEXU_UI_BENCH_CURTAIN_MESH=1` exercises an alternative that reuses the pane renderer's GPU buffers and applies the original scissor strips and blend order. Check `retained_mesh_frames` to confirm activation. Pixel coverage includes a translucent fixture.

The translucent fixture passed in the locked Linux release suite on the Radeon. The multi-scale fixture initially shared a retained texture cache across independent egui contexts. Giving each fixture its own pane GPU cache made all four focused tests pass against the vendored renderer in the standalone probe. The fixture also verifies that replacing a managed texture invalidates a retained draw.

The locked Linux release suite passed all six curtain tests on the Radeon, including a paired conversation frame. The paired test paints the same incoming light-theme frame under two copies of the same outgoing picture and compares retained geometry against mesh replay pixel for pixel.

The retained-mesh variant drew 60 retained frames in each of four alternating 132-frame Radeon release runs. Median CPU totals were 67.15→45.00 ms and GPU pass totals were 3.37→3.68 ms. CPU p50/p95/p99 were 336/1,466/2,618→238/1,042/1,945 µs. GPU pass percentiles were 22.16/38.06/87.58→22.42/38.70/92.84 µs. Submitting-thread instructions were 0.85/3.16/6.12→0.86/4.34/6.25 million, and cycles were 1.43/5.66/11.57→1.02/4.87/8.50 million. Mesh upload p95 was 1,235,232→55,344 bytes and peak RSS was 105,296→105,370 KiB. Original-path CPU totals ranged from 38.13 to 75.59 ms, and GPU pass p99 ranged from 34.32 to 149.28 µs. Treat elapsed-time differences as preliminary under this load.

Set `HEXU_UI_BENCH_NO_CURTAIN=1` to measure the same `ThemeChange` schedule with the curtain suppressed. Use `reveal_frames` to verify the original animation ran and the control had zero reveal frames.

Four rotated runs of the original, retained mesh, curtain-free control, and snapshot used the same 132-frame schedule on the Radeon. Each animated run reported 60 reveal frames. Subtracting each matched control run and taking the median across runs gives 7.33 ms added CPU and 285.0 µs added GPU pass time for the original curtain. Retained meshes measured 1.62 ms added CPU and 242.2 µs added GPU time, reductions of 78% and 15%. Snapshot measured 4.22 ms added CPU and 162.0 µs added GPU time, reductions of 42% and 43%. One retained CPU difference was negative and the other three ranged from 0.89–2.36 ms. Whole-frame p95 CPU was 658/653/471/595 µs for original/retained/control/snapshot and p95 GPU pass was 32.34/31.20/20.26/23.46 µs. The CPU differences are sensitive to host load. Neither variant reached a 99% cut.

Capture batching keeps the vertex and index buffers of a mesh already inside its clip. The focused work-count test confirmed both buffers were reused and failed when the clone was restored in the scratch build. All 1,345 render digests matched before and after the change.

`HEXU_UI_BENCH_DAMAGE=1` rotates three retained offscreen targets and applies the renderer's damage tracking. It records partial frames and drawn pixels. It falls back to a full render when damage covers more than 30% of the target or the renderer cannot describe the frame. This measures repaint cost with retained targets and excludes surface acquisition and presentation.

Four rotated Radeon runs with 64×64 snapshot tiles drew partial frames on 92 of 132 frames for each animated path versus 124 for the curtain-free control. Median drawn pixels were 46.74 million original, 46.53 million retained mesh, 46.58 million snapshot, and 11.94 million control. Relative to matched control runs, median added GPU pass time was 1.34 ms original, 1.22 ms retained mesh, and 1.04 ms snapshot. The original CPU totals ranged from 68.18–111.66 ms and the retained totals from 47.70–89.74 ms. The paired retained CPU differences versus control crossed zero, so this run cannot establish its added CPU cost. The next damage run also counts why frames fell back to full rendering.

The corrected six-switch fixture produced 120 reveal frames in each 132-frame run. With the 40-pixel, viewport-relative rows, all three animated paths used 54 partial redraws and 78 full redraws, compared with 108 partial and 24 full in the control. Every full redraw was due to damage exceeding the 30% cutoff. Texture invalidations and undescribed frames were both zero. Median original, retained, and snapshot added CPU times were 42.10, 6.92, and 8.16 ms. Added GPU pass times were 1.48, 1.42, and 1.22 ms. Retention cut added CPU time by 84% and added GPU time by 4%. Snapshot cut them by 81% and 17%, respectively. Ordinary mesh bytes p95 were 1,235,232 original and 55,344 in either experiment.

Whole-frame p50/p95/p99 from the corrected runs, in microseconds for timings and millions for counters:

| Path | CPU | GPU pass | Instructions | Cycles |
| --- | --- | --- | --- | --- |
| Original | 508/1,179/1,632 | 21.14/34.78/36.10 | 5.29/10.14/15.47 | 2.52/5.35/7.97 |
| Retained | 167/1,082/1,290 | 21.22/33.14/34.38 | 1.38/7.97/9.22 | 0.83/5.61/6.10 |
| Snapshot | 166/1,058/1,265 | 20.88/24.94/44.52 | 1.31/7.89/7.97 | 0.81/5.32/6.12 |
| Control | 137/885/995 | 9.06/20.40/21.20 | 0.95/4.93/7.11 | 0.66/4.50/5.16 |

`HEXU_UI_BENCH_DAMAGE_LIMIT` overrides the offscreen benchmark's partial-redraw cutoff. `HEXU_UI_BENCH_SHADER_STATS=1` counts vertex and fragment shader invocations for the display and snapshot passes on adapters with pipeline statistics support. Use separate runs for timing because statistics queries can change submission cost.

In the six-switch Radeon release sweep, the 30% cutoff added 3.13 million vertex and 259.4 million fragment invocations over the curtain-free control. Retained geometry cut added vertex invocations by 67% and added fragment invocations by 0.4%. The snapshot cut them by 83% and 13%, respectively. Raising the cutoff to 75% let the original path draw 22 more partial frames and reduced its added fragment work to 225.8 million, while added vertex work rose to 4.38 million. At 75%, the snapshot had the fewest added fragment invocations in the sweep at 203.5 million, 22% below the original path at 30%.

Four rotated release timing runs per cutoff, with shader queries off, found that the extra partial redraws did not improve GPU time. From 30% to 50% to 75%, median curtain-added GPU time rose from 1.48 to 1.49 to 1.63 ms for the original path, from 1.43 to 1.43 to 1.46 ms for retained geometry, and from 1.22 to 1.23 to 1.26 ms for the snapshot. Original whole-frame GPU p50/p95/p99 at 30% were 21.10/34.90/35.80 µs versus 21.06/38.12/39.82 µs at 75%. Original CPU p50/p95/p99 rose from 746/1,787/2,678 to 873/2,444/3,004 µs, with instructions at 5.29/10.14/15.47 to 5.61/10.14/15.47 million and cycles at 3.76/8.47/13.22 to 4.08/11.23/14.65 million. Timing varies with host load, and the GPU results favor keeping the 30% cutoff in this fixture.

The four outer scissor strips cover 5.07 million pixel positions summed across the 20 reveal frames after each switch, or 24.2% of the viewport area across those frames. This bounds the screen area where the outgoing picture could hide incoming draws. In the paired Radeon release test, the outgoing conversation triangles rendered identically over black and white at all 1,049,600 pixels. Clipping the incoming shapes to the aperture in that test also preserved every pixel.

For the `ThemeChange` fixture, combine `HEXU_UI_BENCH_CURTAIN_OPAQUE_APERTURE=1` with `HEXU_UI_BENCH_CURTAIN_MESH=1` to measure how much skipping covered incoming draws saves. Check `opaque_aperture_frames` for activation. The experiment assumes the outgoing picture covers the backdrop and only clips shapes preceding the outgoing draw.

The aperture clip ran on all 120 reveal frames in the Radeon release sweep. It cut median curtain-added GPU time from 1.42 ms with retained geometry to 1.01 ms, versus 1.48 ms for the original curtain. Added fragment invocations fell from 258.4 to 206.8 million. The clip caused 90 full redraws versus 78 with retained geometry. Whole-frame CPU p50/p95/p99 were 278/1,636/2,071→186/1,198/1,646 µs. GPU was 21.08/33.20/34.60→19.58/21.68/21.88 µs. Instructions were 1.38/7.97/9.22→1.56/7.97/8.10 million and cycles were 1.30/8.05/9.54→0.87/5.98/7.27 million. Paired CPU totals for the clip ranged from 12.68 ms below the curtain-free control to 18.35 ms above it, so they do not establish an added CPU time reduction.

The retained geometry and aperture clip still forced 90 full redraws at both 50% and 75% cutoffs. Added GPU time stayed at 1.01 ms. In a separate four-run rotation at 30%, combining the clip and snapshot reduced median added GPU time from 1.47 ms for the original curtain and 1.21 ms for the snapshot alone to 0.84 ms. Added fragment work fell from 259.2 to 174.6 million versus the original. Whole-frame GPU p50/p95/p99 fell from 20.94/34.58/35.80 to 16.80/21.52/29.22 µs. Whole-frame CPU p50/p95/p99 were 677/1,523/2,082→246/1,444/1,646 µs, with instructions of 5.29/10.14/15.48→1.53/7.89/7.96 million and cycles of 3.35/7.49/9.95→1.18/6.84/7.73 million. Snapshot timing includes all six captures and the combined version still depends on backdrop coverage.

`HEXU_UI_BENCH_APERTURE_DAMAGE=1` records damage before clipping incoming draw jobs. As the aperture moves, the outgoing snapshot's damage covers newly exposed pixels while stationary incoming notes remain reusable. With the snapshot and aperture flags on, this recovered the 12 partial redraws lost to the moving clip. Added fragment invocations fell from 174.5 to 145.0 million and added GPU time from 0.833 to 0.819 ms. Median paired added CPU time fell from 14.06 to 8.64 ms. Original curtain totals in the same rotation were 1.466 ms added GPU and 52.31 ms added CPU. Whole-frame CPU p50/p95/p99 for pre-tessellation clipping and clipping after damage notes were 203/1,410/1,746 and 171/1,182/1,592 µs. GPU was 16.78/21.30/28.98 and 16.34/21.34/29.50 µs. Instructions were 1.53/7.89/7.96 and 1.31/7.89/7.97 million, with cycles of 0.95/6.70/8.59 and 0.81/5.65/6.87 million.

`HEXU_UI_BENCH_VERIFY_DAMAGE=1` compares each output with a full redraw of the same draw jobs. Run it separately from timing. All 40 warmup frames and 132 measured frames matched on the Radeon with stable aperture damage for both snapshot and retained geometry, including all 54 measured partial redraws in each run. `HEXU_UI_BENCH_APERTURE_PROJECT=1` further intersects incoming damage with the visible aperture while tracking the outgoing picture and overlays separately.

The projected damage work-count test covers hidden and partly visible incoming changes, plus overlay changes outside the aperture. It passed in a standalone run with the vendored damage functions. Removing the incoming intersection caused the hidden rectangle to be redrawn and failed the test.

The projected damage path also passed the same-frame Radeon comparison across 172 frames. At the 30% cutoff, both aperture paths drew 54 partial frames. Projection raised median curtain-added GPU time from 0.820 to 0.836 ms. At 100%, projection saved 19.6 million added fragment invocations and 0.048 ms of added GPU time compared with stable damage at the same cutoff. Even with 132 partial draws, its added GPU time was 1.125 ms, higher than either path at 30%.

With damage tracking disabled and every frame redrawn, the original curtain added 0.576 ms of GPU time to the curtain-free control over six switches. Snapshot with stable aperture clipping used 0.056 ms less GPU time than that control, including captures, as the hidden incoming draws were skipped. This comparison uses a full-redraw control. Against the ordinary partial-redraw control, the same variant still adds GPU work. Paired CPU overhead with full redraws was 9.77→8.74 ms. Whole-frame CPU p50/p95/p99 were 254/1,161/1,504→132/1,302/1,777 µs, GPU was 20.24/34.02/35.14→19.28/21.32/29.42 µs, instructions were 1.26/6.04/6.22→0.87/6.05/6.21 million, and cycles were 1.30/6.02/7.31→0.62/6.30/8.40 million.

`HEXU_UI_BENCH_CURTAIN_PROFILE=1` reports CPU time spent in atlas acquisition, picture tessellation and batching, uploading retained geometry or baking the snapshot, and recording the overlay shapes. In four rotated Radeon release runs, median picture capture took 1.41 ms for the original path and 1.50 ms for the snapshot with stable aperture damage across six switches. Snapshot bake took a further 1.96 ms through submit, compared with 0.86 ms for retained mesh upload. Recording the overlay shapes across 120 reveal frames took 65 µs original, 45 µs retained mesh, and 50 µs snapshot. The overlay figures exclude tessellation and rendering of the resulting shapes.

In the same-frame conversation comparison, the already rendered display target differed from the legacy outgoing picture at 9,060 of 1,049,600 pixels. Drawing the original tessellated meshes with their original scissor rectangles, before CPU batching, differed at 7,216 pixels. Both substitutions would change the transition in that fixture.

The retained upload now borrows the outgoing meshes through the same uploader used by the panes. Across four alternating Radeon release runs of the copy and borrow paths, median CPU time for six uploads fell from 1.155 to 0.889 ms. All 1,345 render digests matched. Whole-frame CPU p50/p95/p99 were 176/1,309/1,634→178/1,196/1,420 µs. Instructions were 1.38/7.97/9.23→1.38/7.97/9.21 million and cycles were 0.85/6.54/8.05→0.84/6.00/6.95 million. GPU was 20.96–20.98 µs p50 and 33.92–34.68 µs p99. The run-to-run CPU spread limits conclusions about the whole-frame speedup.

Snapshot baking moves singly owned source mesh buffers into the bake jobs and restores their original texture IDs afterward. All four focused curtain tests passed against the vendored renderer on Radeon, including opaque pixel comparisons at three scales. Restoring the temporary clone failed the buffer reuse assertion.

When all source meshes share one texture, batching can combine them in order without looking for overlapping draws of other textures. An optimized isolated probe with 80 meshes of 256 quads each reduced median batching time from 606 to 299 µs for one texture and from 2,599 to 2,553 µs for mixed textures. The probe compared identical batch output in both cases. The focused work-count test also confirmed that a mixed input with an offscreen mesh gives the same output. Disabling the shortcut restored two detailed scans and failed the test.

In four alternating Radeon release runs across six theme changes, the single-texture shortcut reduced median capture CPU time from 1.669 to 1.489 ms. Total GPU render-pass time was 2.611→2.613 ms. Whole-frame CPU p50/p95/p99 were 166/1,652/2,296→160/1,290/2,538 µs. GPU pass p50/p95/p99 were 20.52/44.20/44.54→21.02/44.28/44.58 µs. Instructions were 1.31/7.97/14.96 million in both variants. Cycles were 0.83/8.22/11.10→0.80/6.07/11.68 million. All 1,345 render digests matched byte for byte.

A flat Radeon CPU profile of the original path sampled 1,320 frames per scene at 1,999 Hz. `ThemeChange` p50/p95/p99 were 199/762/1,633 µs CPU and 19.2/31.3/33.9 µs GPU pass. Tessellation reached 98.3 µs p95 and ordinary mesh upload reached 1,234,400 bytes p95. The `Conversation` control measured 205/440/688 µs CPU, 19.6/20.1/20.6 µs GPU pass, 23.0 µs p95 tessellation, and 70,488 mesh bytes. The sampler attributed 176 of 828 render-thread samples to unresolved libc symbols during theme changes versus 72 of 717 in the control. The Radeon driver accounted for 75 and 83 samples, respectively. The two scenes have different pointer input, so these figures locate costs without estimating a speedup.

A standalone Radeon timing probe submitted 1,280 empty passes after 41 warmup passes at 1,280×820. The load-only pass measured 18.5/58.6/141.2 µs CPU through submit and 0.24/0.24/0.24 µs GPU at p50/p95/p99. Clear-only measured 17.5/43.8/68.0 µs CPU and 1.60/1.64/1.68 µs GPU. The CPU time includes timestamp resolve setup, and both cases exclude presentation. In the whole-frame benchmark, a 99% cut from the original ~111 µs CPU and ~19.28 µs GPU p50 would require ~1.11 µs CPU and ~0.193 µs GPU.

## Workspace picker

[Picker](https://github.com/maci0/hexu-ui/blob/main/src/ui/workspace_picker.rs) groups on open or query/project/workspace/nesting change; scroll visits visible + 1 row. Schedule trigger caches workspace until folder/rev changes. 4-core Sortie VM warm debug: old Spydr menu laid out 128 choices in `~1.05 ms/pass`; work-count test bounds 154 workspaces in 640×520 to 11 rows. Icon lookup (128 roots, 63 icons, 10 misses, `-O` Rust 1.101.0, 3×10,000 batches): `43–48 µs` scanning roots vs `1.79–1.86 µs` closest-ancestor-first. Neither measures release frame time.

## Settings plugin list

Expanded card splits 2 fixed-height runs; only viewport-intersecting + expanded cards register controls; index rebuilds on query/filter/plugin change. 4-core Sortie VM debug AccessKit (700×1,600, 10 passes): old list built 63 controls/16 plugins (`2.52 ms` avg) and 1,055/512 (`32.97 ms`). [Test](https://github.com/maci0/hexu-ui/blob/main/src/ui/plugin_settings.rs) bounds 512 plugins. Screenshot cache: 6 textures, <=1,600×1,000, <=2 decodes in flight.

## Daemon latency with a large heap

Linux patch `35` forks a child to mark heaps >32 MB and sweeps in ~0.5 ms slices (no full stop-the-world marks).

2026-12-29, 4-core `sortie` VM, `../hexu-server/scripts/porffor-latency.mjs`: 2K agents, 12 turns, 12 clients, 800 MB live + 20 MB/s allocs; 3 alternating 60 s runs, ping RTT (before → after): longest `733, 730, 845 → 35, 42, 43 ms`; >50 ms `2, 6, 2 → 0, 0, 0`; p99 `10.4, 13.7, 10.1 → 12.4, 12.8, 11.0 ms`; p95 `3.7, 4.3, 3.7 → 4.8, 4.3, 4.5 ms`; >2 ms `9.8, 9.3, 9.1% → 11.6, 11.3, 11.6%`; worker CPU `27, 24, 28% → 30, 30, 30%` core.

Client-loop pings include harness delay; dedicated probe thread on a VM losing 1/3 CPU: longest `1,266-1,473 → 168, 201, 1,027 ms`. Busy btrfs desktop: `170-1,638 → 691-1,334 ms` (main-thread `paseo.db` syncs caused every >60 ms pause in 60 s trace, 0 GC). >2 ms pings reflect 8 MB nursery (vs <=32 MB); snapshot page-table copy pauses ~25 ms/GB on 9950X. Daily daemon (0.9-1.2 GB) had pre-patch loop p99 178-246 ms; @ 0.8 GB (2×40 s): p95 0.3/0.5 ms, >2 ms 1.0%/1.6%, max 165 ms (post-patch unmeasured). `make porffor-gc-pause-check`: 0 lost live objects; max timer delay `57→15` and `85→16 ms`, p99 `0.8→4.3` and `2.1→6.5 ms`.

### Database syncs

[sqlite-checkpoint.c](https://github.com/maci0/hexu-server/blob/main/deps/static/sqlite-checkpoint.c) checkpoints+syncs WAL on a native Linux thread >64 MB (main thread >256 MB). 9 paired 10-12 s runs (40 KB/2 ms, busy btrfs): max commit median `256 (23-3,244) → 65 (31-657) ms`; >2 ms commit sum `19.8 → 8.3 s` (3/9 pairs higher threaded). Under daemon load above (4 runs): max ping `92, 174, 231, 1,067 ms` (main thread still writes contended WAL pages and syncs on wrap).

### Child processes

[libuv-spawn-chdir.patch](https://github.com/maci0/hexu-server/blob/main/deps/static/libuv-spawn-chdir.patch) links libuv's chdir-spawn helper statically (avoids `dlsym` failure → `fork`): `sh` spawn in another dir from 1,000 MB process dropped `38.4→1.5 ms` avg (50 runs); libuv process/signal/pipe tests unchanged.

### Rejected

- **2 / 4 MB nursery (@ 1 GB):** `257-263` / `134-137` of ~2K rounds >2 ms vs `73-74` @ 8 MB.
- **`FS_NOCOW_FL` WAL on btrfs:** max commit `72-874` vs `31-657 ms`.
- **Skip clean cards 64 at a time:** `932` vs `955 ms` (noise).
- **Huge pages merged post-GC:** 512 MB fork `6.4→0.3 ms` (Linux 7.4), 1 merge `13 ms`; Linux 6.12 >=47% merges failed (max `44 ms`).

## Frame statistics sampling

2026-12-30: sampling process CPU time and wire counters 1×/s cut clock reads `240→2` in a 2 s test @ 120 fps (reading before the check gave 240 and failed). Clock call alone: `0.32/0.39/0.45 µs` incl. overhead (100K calls); window runs show no consistent speedup.

Sortie, Rust 1.101.0, `cargo build --locked --profile bench-fast --features bench`, A (`ee9ba9a`) vs B (`9bff97b`); 1,345/1,345 `--bench-digest` matched (earlier cross-revision run differed on 10f, discarded).

Linux X11, Mesa 26.3.3, RX 7900 XTX or software, VSync off, disconnected window, `HEXU_UI_SCRIPT=warm=1,hover=4`, `--size 1280x820`. FPS counts redraws during hover. UI excludes display waits; Vulkan draw includes render-thread waits; gaps = input-hook deltas <100 ms (no direct GPU timing). Times p50/p95/p99 µs; ins/cyc = UI medians.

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

## Explorer row and tool diff hover prefetch

The Linux work-count fixtures simulate a sweep across 128 targets at 20 ms per row. The sweep starts zero prefetches. A 51 ms dwell starts one job per target revision. Revisiting a retained key starts zero jobs.

An Explorer cache hit opens the directory listing or text preview with zero further daemon requests. The board fixture selects at most four attachments from the root and first eight replies. The diff fixture checks the first draw against the expected syntax spans and counts UI-thread tokenization separately.

## Drawing only what changed

2026-12-30, RX 7900 XTX (Mesa 26.3.3), `release`, 2419×1623 @ 60 fps headless KWin, `0bc0550` vs [`damage.rs`](https://github.com/maci0/hexu-ui/blob/main/vendor/egui-wgpu/src/damage.rs): swapchain images retain prior pixels and redraw changed rects only (>30% full redraw; Linux Mesa Vulkan only, tested Radeon only; `HEXU_UI_DAMAGE=0` disables).

2 RGP traces/build (spinner+text frame, incl. compositor): L0 reqs `2.72M, 2.72M → 0.14M, 0.14M` (19× fewer), L1 misses `392k, 393k → 31k, 30k` (13× fewer), L2 misses `313k, 314k → 18.6k, 18.1k` (17× fewer), shader reads `5.5, 5.6 → 0.75, 0.72 MB` (7× less), writes `6.6, 6.6 → 0.30, 0.30 MB` (22× less).

3 alternating runs (median `[range]`, load 7-21; UI times are p50/p95/p99 ms; before → after; cycles and times vary more between runs than between builds, except idle GPU time):
- **Idle:** UI `0.33/0.61/0.97 → 0.34/0.75/1.00 ms`, UI ins `436→457k`, render ins `491→717k` (+46%), render cyc `1,482 [726-1,680] → 1,530 [819-1,902]k`, proc cache misses `66 [62-67] → 69 [55-70]k`, GPU `255 [213-271] → 172 [103-179] µs/f`.
- **Scroll:** UI `0.72/1.20/1.49 → 0.66/1.06/1.48 ms`, UI ins `1,123→1,142k`, render ins `568→634k`, render cyc `1,517 [1,022-1,718] → 955 [948-1,930]k`, cache misses `90 [86-91] → 87 [86-91]k`, GPU `235 [211-286] → 241 [203-280] µs/f` (~50% window redraws, no gain).

Minimal Vulkan/Wayland C presenter takes 13.8k misses/f (<=5× ceiling while animated).

- **Checks:** dual-render compare 0/55,300 diffs across all pages, light/Liquid Glass/Vista/Win2k, zen, 1.3× scale; `drawing_what_changed_gives_the_same_pixels_as_drawing_all` (software, 3 scales) + `damage.rs` catch 9 planted faults; 0/1,345 `--bench-digest` diffs (pre-damage).
- **Rejected:** unblended clear fill in same pass (82/3,200 frames had 2×2 or 4×2 holes; 0/3,200 with zero-constant blend; 8×8 alignment still 1/4,000); per-triangle diff (1.87M idle / 3.5M scroll render ins; coarse panel compare first); 16 looser rects (half L0/L2 `70k`/`10.5k` in 1 `bench-fast` trace, more render cmds).

## Motion and interactions at 120 Hz

2026-12-29, `release`, 3840×2160 @ 120 Hz headless KWin, 320 agents (24 working), 120-part `HEXU_UI_SCRIPT`, `ecef241`, 3 alternating runs, load 30-100:
- Missed refreshes post-12 s `9,312/31,264 → 372/40,360` (old 60 Hz spinners caused most; remaining 372 incl. 131 in 22M-ins graph; calmer host pre-last-edit `6/40,578`); first 12 s `520-536 → 13-21`; max post-12 s frame `207M→47M`.
- Slowest action frame (ins): Vibe `207→42M`, close tab `94-95→39M`, board `90→38M`, next tab `90→36M`, workspace `80-89→25-29M`, 1st palette char `74-75→36-37M`, theme `51-55→23-27M`, graph `48-50→47M`. Calmer host wall `6.9-19.2 → 3.4-11.5 ms` (refresh 8.33 ms; Vibe/board/next-tab <=8.33 all 3 runs; palette char & graph missed 1 frame in 2 runs; close tab, 2 workspaces, theme missed 1 in 1 run).
- Spinners-only (2 runs): CPU `8.7/13.3% → 12.1/18.0%`, GPU `1.7/1.7% → 3.1/3.2%`. Peak RAM (10 balanced): `256-273 → 255-259 MiB`; highlight thread CPU unmeasured. Scroll stayed 3.1M ins: p50 `0.8-3.3 → 0.6-3.0 ms` (`1.3-2.6 → 2.4-2.8 ms` alternating, load >=21).

Changes: refresh-synced motion (30 Hz unfocused); background highlight (200 pre-show, 1,500 after; 2 MB text+grammar token cache); background graph sky (32 MB) + Vibe corona shader (1st frames lack corona); virtualized board (+2 cards/lane, avg scrollbar estimate); 1-frame deferred theme draw (typed preview 140 ms, arrows instant); zero-copy graph sort. Rejected: `request_repaint` over 1 ns delay (extra static frame stopped mesh settling). Checks: 1,332 tests + 10 planted faults; 14/1,345 `--bench-digest` diffs in `palette.All`/`Themes` (later preview, deterministic); kept-vs-fresh pixels match except spinners/clocks/FPS; filmed themes clean. Commands: `HEXU_UI_SCRIPT="warm=12,key.ctrl+K=0.8,text.a=0.5,view.Settings=1,click.0.05.0.4=0.8,scroll=3"`, `HEXU_UI_SLOW_FRAMES=3`, `HEXU_UI_FILM=key.ctrl+K HEXU_UI_SHOTS=<dir>`.

### Second pass (`b3b9a09`)

2026-12-29, same setup, alternating `release`, load 7-21 (render thread + shared spinners on `main`):
- **First opening (3-run median slowest):** graph `46.0M/9.4ms → 34.2M/4.9ms`, board `43.6M/5.4ms → 33.5M/5.4ms`, Settings `36.5M/6.6ms → 21.3M/4.1ms`, 1st palette char `35.0M/3.6ms → 19.4M/4.5ms`, Vibe `34.4M/3.4ms → 33.5M/4.3ms`, YOLO `22.8M/3.4ms → 17.2M/2.8ms`, other 14 `10.1-19.7M (2.0-3.7ms) → 5.4-13.0M (1.5-4.8ms)`.
- **Repeated (4×4-8 reps; ins, med/max ms):** graph `32.9→14.1M` (`4.8→2.5`/`9.6→10.4`), close tab `30.8→19.2M` (`3.7→2.7`/`6.7→4.7`), theme `24.1→13.9M` (`3.4→2.6`/`4.6→3.9`), next tab `23.1→16.1M` (`4.0→3.0`/`5.6→5.5`), board `20.7→14.2M` (`2.7→2.9`/`5.8→6.9`), palette char `18.5→16.4M` (`4.2→3.8`/`8.5→7.1`), Vibe `14.5→13.9M` (`2.2→1.9`/`5.6→5.7`), workspace `13.6→10.0M` (`2.1→2.1`/`5.9→5.0`), palette open `11.7→7.5M` (`2.5→2.4`/`3.5→7.4`), Settings `10.5→6.2M` (`2.1→1.5`/`8.3→2.9`). Post-12 s missed refreshes: `0/24,313 → 1/24,319` (graph); first 12 s: 1-2/run.
- **Continuous (8 pairs, load 3-9; UI p50/p95/p99 ms, p50 ins; typing unfocused, see [third pass](#third-pass-9f5876d)):** hover `0.19/0.60/0.84 (0.6M) → 0.13/0.27/0.44 (0.6M)`, sidebar scroll `0.26/0.55/0.73 (1.4M) → 0.21/0.37/0.45 (1.4M)`, chat scroll `0.30/1.00/1.21 (1.4M) → 0.29/0.69/1.01 (1.4M)`, board+spinners `0.51/1.46/1.95 (4.2M) → 0.44/0.84/1.25 (4.1M)`, rotating graph `2.15/3.56/5.10 (18.4M) → 0.68/1.56/2.15 (4.9M)` (p95 >1 ms). Post-warm missed `9/11,368 → 0/11,377`; run CPU `3.5→2.4 s`; peak RAM `274-282 → 260-273 MiB`.

Changes: [GPU graph shader](#on-the-gpu); GPU triangle reuse on unchanged panels after click/key; panel-scoped 2nd pass & invalidation (history/compact/terminal/graph); color-independent text layout; [`epaint`](https://github.com/maci0/hexu-ui/blob/main/vendor/README.md) `harfrust` shaping cache + 4× taller initial atlas; glibc vectorized `memcpy`/`roundf` (-1-2% ins). Rejected: glibc `sin`/`cos` (ULP diff, 4 digest frames); keeping sibling rows on 2nd pass (70 digest frames). Checks: 1,643 hexu-ui + 104 `epaint` tests, 14 planted faults; 0/1,345 `--bench-digest` diffs (old atlas; 4 clock sidebar frames vary hours apart on `main` too); GPU <=241/2.25M pixels >2% on moving parts.

### Third pass (`9f5876d`)

2026-12-30, same machine/window, alternating `release`, load 4-15, busy fixture (320 active + 433 archived, 48 projects, max 290 vs prior 320 uniform / 20 projects). 18 runs/build: post-warm missed `28/48,296 → 7/48,301`; >8.33 ms frames `21 (16 graph) → 1` (`11.1 ms` wall, `7.7 ms` CPU).
- **First opening (3-run med slowest):** graph `102.2M/11.3ms → 49.8M/5.9ms`, board `34.2M/4.0ms → 27.9M/3.8ms`, Vibe `33.1M/3.1ms → 25.2M/3.3ms`, Settings `26.1M/3.6ms → 18.7M/4.1ms`, YOLO `18.5M/3.5ms → 13.8M/3.0ms`, others `6.5-14.6M → 5.4-12.7M` (<=4.2 ms).
- **Palette typing (4×2; theme preview still 17M @ 140 ms):** 1st `17.2→7.7M` (`2.6→1.3`, max `3.7→1.8 ms`), 2nd `14.1→6.2M` (`2.6→1.3`/`3.9→2.0`), 3rd `12.1→4.1M` (`2.3→1.0`/`4.1→1.4`).
- **Continuous (12 pairs; UI p50/p95/p99 ms, p50 ins; p50 varies <=5× within 1 build):** hover `0.13/0.44/0.61 (0.8M) → 0.15/0.48/0.62 (0.5M)`, sidebar scroll `0.28/0.77/1.01 (0.9M) → 0.14/0.60/0.74 (0.6M)`, chat scroll `0.37/0.95/1.10 (1.5M) → 0.27/0.63/0.83 (1.2M)`, typing `0.31/0.73/1.31 (1.4M) → 0.23/0.65/1.17 (1.1M)`, board 1st 2 s `0.74/1.25/1.73 (4.3M) → 0.60/1.13/1.45 (4.1M)`, graph 1st 2 s `1.25/2.99/3.79 (12.7M) → 1.26/2.89/3.59 (9.2M)`. Typing/scroll meet 1 ms p95; board/graph 1st 2 s do not; RAM `262-282 → 261-283 MiB`.

Changes: palette-only paint on typing/non-theme arrows; `tracked.rs` dirty counters gate graph rescans; graph skips cramped labels (<100/400) + spatial disc grid; [`epaint`](https://github.com/maci0/hexu-ui/blob/main/vendor/README.md) shares auto-hinter font metrics across sizes and glyph hints across subpixels. Remaining 25% of 1st graph frame = 100 ms initial catch-up layout. Rejected: 8-neighbor layout scan (`1.8→1.2M`/step @ 320, <=0.1 ms, slower @ 20); multi-frame names (delayed); palette-only theme arrows (1-refresh preview delay). Checks: 1,811 hexu-ui + `epaint` font tests, planted faults caught; 0/1,345 `--bench-digest` diffs; hinted outlines exact on every 7th glyph across all fonts × 7 size/weight pairs.

### Zen mode transition

2026-12-30, `bench-fast`, dark theme, 2416×1623 @ 120 Hz headless KWin, 320 agents, 79 tabs, explorer open, `main` (`7af98c3`) vs gradual color fade, 2×2 alternating runs with 4 toggles each, load 15-33:
- **Instructions per frame (p50):** entering `9.12→8.34M`, leaving `8.2→7.5M`. The transition takes 1.2 s instead of 1.0 s, so entering draws `122→147` frames.
- **Whole frame:** p50 of single toggles `1.2-2.2 → 1.0-3.2 ms`, too noisy to rank. Both exceed the 1 ms budget while the docks move and the chat wraps anew.
- **Pacing (1 logged run):** at most 14 ms between frames of a transition, then no frame for 310 ms.

## Painting a full terminal

2026-12-29, 4-core VM, `bench-fast`, med 349f, 200×50 cells, 13 px JetBrains Mono. Single text + single fill/line mesh (1 layout/distinct glyph/frame), paint/tessellate: dark-on-light `2.42/0.72 → 0.66/0.12 ms`; light-on-dark (double-painted partial opacity) `2.96/2.61 → 1.41/0.73 ms`. 4/1145×845 px differ by 1/256; cell read +0.47 ms; repaints on change, still >1 ms full.

## Process sampler

2026-12-29, daily use (1,750-2,030 procs), `release`, sequential 30-80 s `/proc` @ 2 s (CPU % of 1 core): `d45162f` (FDs+watches every sample; 76% perf FDs) **14.6%** → `cd20e2d` (idle FDs every 5th sample; 55% inotify `fdinfo`) **12.9%** → `4aee2cc` (idle watches every 15th) **6.2%**. Active FD openers read immediately; thread sleeps when unread (hidden window ~10% pre-`8f7cd84`).

### Manager resource history

The capture loop updates one of 512 fixed counters per measured frame. The process worker drains the counters and visits each tracked process once per history sample. The history storage test caps the ring and cells at 512 KiB and checks for zero recording allocations after initialization.

On the Ryzen 9 9950X, an optimized isolated loop ran 22 million frame-stat updates per binary, alternating three baseline and three capture runs on CPU 6. Each tick took a frame duration from a repeating range of 512 values. The per-run median update cost was 4.67/4.67/5.11 ns before capture and 7.75/7.86/7.63 ns with capture. Median user-space instructions per tick rose from 148 to 194 and cycles rose from 24 to 41. This isolates the CPU recording path.

The first variant sampled every two seconds even in the background. In three alternating optimized Vulkan software runs, scroll p95 frame time was 1,988/1,605/1,765 µs before history and 3,536/2,791/2,205 µs with that cadence. History-only turns now wait about eight seconds between readings.

A separate Linux helper benchmark sent 45 requests per run with 235 tracked processes at the start. User plus kernel CPU time was 2.69/2.58/2.71 s for detailed readings and 1.48/1.58/12.84 s for history readings. The third history run also used 38,708 KiB of peak RSS, compared with 15,728 and 15,556 KiB in the first two. These helper runs include snapshot JSON encoding.

The eight-second variant ran against the baseline in three alternating `release` runs on the same host and four logical CPUs. Xvfb used software Vulkan at 1050 × 780 with two llvmpipe threads. `HEXU_UI_SCRIPT` selected Settings and replayed scroll and hover. The table uses the median of the three runs for each statistic. Times are p50/p95/p99 in µs. The render column includes presentation waits. GPU hardware time is unavailable in this fixture.

| Input | Build | UI frame | UI thread CPU | Render thread | Instructions p50 | Cycles p50 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Scroll | Baseline | 337/2,067/3,062 | 154/326/430 | 419/909/1,225 | 639,444 | 468,965 |
| Scroll | History | 316/1,833/2,512 | 161/268/351 | 425/750/1,044 | 639,973 | 498,856 |
| Hover | Baseline | 931/2,119/3,062 | 163/269/363 | 523/2,017/2,622 | 651,960 | 504,363 |
| Hover | History | 831/2,289/3,428 | 184/330/414 | 592/2,299/2,858 | 652,583 | 594,794 |

Scroll frame p95 fell in all three pairs. Hover frame p95 changed by +137, +597, and -485 µs. UI-thread CPU p95 stayed below 500 µs in all six runs for these inputs. Whole-frame wall p95 exceeded 1 ms on both builds in this software fixture. All 1,363 frame digests matched with identical settings paths.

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

## hexu-ui tab switches on a loaded host

2026-12-29, 123 GB RAM, load 135-210: 905 MB zram, 145 MB resident, 711K major faults (4.1-5.2 µs/page), 6.6 s CPU wait / 4,268 s (`SCHED_RR`). `--bench-scale switch` (2 `bench-fast`, ms; `never / MADV_PAGEOUT before / perf::keep_in_memory after / first shown`): 10 rows `0.65-0.66 / 5.33-5.95 / 0.65-0.74 / 4.08-4.30`; 100 `1.07-1.24 / 8.51-8.65 / 1.08-1.24 / 5.36-5.64`; 1K `2.31-2.51 / 15.99-17.56 / 2.17-2.32 / 5.55-5.57`; 10K `9.62-11.43 / 34.53-34.76 / 9.32-10.59 / 13.49-14.26`.

`perf::keep_in_memory` calls `mlockall` post-1st-frame (4 ms @ 64 MB; requires unlimited `ulimit -l`; unlocks >1/16 RAM until restart). Mouse-down opens tabs (touch/Ctrl+Click/sidebar stay on release; drag-out restores prior chat). Remaining: 2 passes over history (~500 ins/row); GPU switch unmeasured.

### Hover prefetch work counts

In the Linux [hover tests](https://github.com/maci0/hexu-ui/blob/main/src/state/tab_prefetch/tests.rs), 40 pointer targets at 10 ms intervals send zero history and image requests. A 50 ms stay on an unloaded tab sends one request for up to 100 history entries. The image pass examines at most 24 recent rows and selects at most eight images per batch. The 82-row fixture requests three recent images and skips the old image. The 100-attachment fixture requests eight images, then makes zero duplicate requests after the pointer leaves and returns. A fixture with one inline raster and one attachment measures the same row heights on the first and subsequent frames after a completed prefetch.

In the Linux [sidebar hover tests](https://github.com/maci0/hexu-ui/blob/main/src/state/sidebar_prefetch/tests.rs), 50 rows crossed at 10 ms intervals send zero requests. A settled agent, workspace, Inbox, or Working row asks for one page of up to 100 entries and warms the image dimensions through the tab preview cache. Re-hovering the same revision sends zero duplicate history or image requests. Fifty settled rows leave 32 history entries in the sidebar prefetch cache. The tests also check that a warm Files root and Schedules list avoid a second request on click and that a late prefetched root cannot replace a manual refresh.

## Spoken words in Vibe Mode

2026-12-29, Xvfb 1440×900 software Vulkan, 6 mock agents, mock mic, `bench-fast`, 2 overlapping runs @ load ~65 (per-0.5 s p50 ins / layout): music `3.80-3.83M / 0.50-0.67 ms`, Space held `3.84-4.05M / 0.56-0.82`, fly+pulse `4.06-4.37M / 0.61-0.86`, >=2 s after `4.07-4.25M / 0.48-0.68` (rises with record notes). UI CPU 1.5-2.8 ms/f (>1 ms); baseline & GPU unmeasured.

## Spoken Manager commands

2026-12-31. The words of a `Ctrl+Space` request appear while the user speaks, and hexu-ui carries out interface commands itself. A request to the Manager model took p50 7.8 s, min 3.3 s and max 20.0 s from message to first window action (13 requests in the stored chats of the default host).

**Method:** `../hexu-ui/scripts/voice-command-bench.mts` says the 60 phrases of `hexu-ui/testdata/voice-commands.json` to the daemon's dictation code at speaking speed and records each text with its time. `hexu-ui --bench-voice FILE` (feature `bench`) replays the recording into the Manager prompt, draws each frame without a window, and checks the action. Clips come from Kokoro (one voice, no noise), so real speech will be misheard more often. Network, window system and GPU time are excluded. Profile `bench-fast`.

```sh
(cd ../hexu-paseo && npx tsx ../hexu-ui/scripts/voice-command-bench.mts --out DIR --device cpu --model parakeet-tdt-0.6b-v2-int8)
hexu-ui --bench-voice DIR/parakeet-tdt-0.6b-v2-int8-cpu.json
```

Milliseconds, p50 / p95 / max, with the keys released as the last word ends, or 200 ms later:

| Model | Host load | Release | First word after first sound | Command known after last word | Action on screen after release | Right |
| --- | --- | --- | --- | --- | --- | --- |
| Cohere Nano, GPU | 30-45 | 0 | 264 / 295 / 499 | -76 / 54 / 62 | 32 / 62 / 491 | 60 of 60 |
| Cohere Nano, GPU | 30-45 | 200 | 266 / 322 / 523 | -81 / 143 / 236 | 5 / 18 / 36 | 60 of 60 |
| Parakeet v2, CPU | 30-45 | 0 | 283 / 444 / 493 | -52 / 272 / 349 | 86 / 350 / 426 | 59 of 60 |
| Parakeet v2, CPU | 30-45 | 200 | 302 / 444 / 502 | 39 / 462 / 620 | 74 / 394 / 600 | 59 of 60 |

hexu-ui's own part is p50 3-4 ms and at most 22 ms. A negative time means the command was understood before the phrase ended.

**CPU:** other programs decide the result. Parakeet v2 at load ~16 had the final text p50 88 / p95 264 ms after a release with the last word. Cohere Nano on the CPU had it at p50 69 / p95 164 / max 392 ms at load ~25, but p50 1.6 s and up to 28 s at load 65-80. No run had an idle host.

`transcribe.cpp` threads wait for each other, so one thread that gets no core holds up all. Time to transcribe a clip with Cohere Nano, by thread count (p50 / p95 / max ms):

| Load | 1 | 2 | 3 | 4 | 6 | 8 | 16 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 41-60 | 366 / 682 / 712 | 226 / 599 / 976 | 180 / 1,373 / 2,276 | 175 / 1,573 / 11,368 | 148 / 1,669 / 13,680 | | |
| 33-48 | | | | | 133 / 204 / 212 | 122 / 198 / 243 | 157 / 26,058 / 41,460 |

The daemon therefore uses the free cores, at least 2 and at most 6.

**Rejected:** a fixed 6 or 16 threads (stalls above); a fixed 160 ms wait for quiet before the final run (now 80-160 ms, by model speed); a `minimized` parameter for the Manager's Vibe tool (`minimize_vibe` already does it).

### Requests that go to the Manager model

7 of those 13 requests began with a tool search, and others listed the settings before changing one. The model now has 13 window tools from the start (`plugins/paseo-manager/shared/quick-tools.ts`), and `manager_set_setting` names common keys with their values.

**Method:** a session with the Manager's prompt and tools, warmed by one message, gets one request. Time runs until the model asks for an action, not a listing or dry run. A stand-in answers every tool call at once, so tool and window time are excluded. Opus 5.6, default effort, 10 requests twice, before and after at the same time.

| | Before | After |
| --- | --- | --- |
| Six requests that finished in both, p50 / max | 6.2 / 10.7 s | 1.8 / 6.1 s |
| All ten, p50 / max | not comparable | 1.7 / 6.1 s |
| Requests that took one model step | 0 of 20 | 18 of 20 |

Four requests change a setting. Before, the model gave up on them, as the stand-in has no settings to list. Sessions were short. A long Manager chat answers more slowly: the first reply in the stored chats took p50 2.4 s at p50 321,000 tokens.

Low effort gained little (p50 2.4 against 2.5 s over six requests, with every tool loaded and no settings named). Haiku 5.5 had p50 1.7 s in that setup but did not finish one request.

The Manager operating prompt without saved notes shrank from 3,787 to 2,968 bytes. It uses the dictation snapshot when it identifies the target and names the two sidebar grouping settings in the setting tool. A warm Opus context trial with other MCP servers and skills excluded first reported p50 2.40 s versus 2.69 s with them included (10 requests per setup). The harness counted a read-only layout lookup in one case, and a provider limit interrupted the repeat. The trial did not establish a speedup.

The Flash model through microagent v0.73.1 over ACP made the expected tool call on five synthetic brightness requests. From the warm request to the first matching call, min/p50/max were 0.50/0.78/1.77 s. With reasoning disabled, the same fixture returned all five expected calls at 0.48/0.72/1.04 s. Each setup used one stub MCP tool and excluded hexu-ui execution. Five requests per setup give no reliable estimate of the effect of reasoning.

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

2026-12-29 (`b3b9a09`): UI writes 64 B/primitive; [`graph.wgsl`](https://github.com/maci0/hexu-ui/blob/main/src/ui/agent_graph/graph.wgsl) emits triangles. Times in [second pass](#second-pass-b3b9a09) (320 agents, 3840×2160); draw thread p50 `0.74→0.30 ms` (GPU unmeasured); OpenGL/fading stay CPU. Software 6-view test: mean diff `0.0003-0.0012`/255, <=93/4.2M >3; fails on +7% link width or ±4% glow; notes missing Vulkan.

### Classic graph surfaces and rings

Each rotating map has 680×512 texels per turn, up from 256×128 (10.625×). The existing graph worker bakes the atlas once before warmup. Its RGBA storage grows from 3 to 16 MiB. No new worker runs per frame. Small planets use lit discs and split ring sprites. The work test gives 100 distant ringed planets 400 marks in one draw and zero marks outside the view.

On 2026-12-30 both releases used `c9cd55f` with the same benchmark fixture, before integrating the live graph controls. Build in `hexu-ui` with `cargo build --locked --release --features bench -j 16` on Linux (16 cores, 32 threads, Mesa 26.3.3) without `ghostty-vt`. Run `HEXU_UI_SCENES=GraphOrbit,GraphNear HEXU_UI_FRAMES=600 target/release/hexu-ui --bench-render`. The Vulkan target is 1280×820 with 320 agents, one per workspace, and 160 talks. After texture loading, the pointer sweeps in 16 ms steps of simulated time for 360 warm and 600 measured frames. Near zooms 1.9× during warmup.

Whole-frame CPU prep covers layout through tessellation, upload, encoding and submission. Counters cover user space on the calling thread. GPU timestamps bracket the full render pass. Readback follows the timed work. Before editing, the per-frame layout dominated at 487/591 µs p50 (Orbit/Near), followed by rendering and submission, then tessellation at 71/104 µs. The initial release sample and each series below show p50/p95/p99. For each ABABAB series take the median of three runs at each percentile.

| Series | View | Build | CPU µs | GPU µs | Instructions M | Cycles M |
| --- | --- | --- | --- | --- | --- | --- |
| Initial | Orbit | Before | 938/2676/5115 | 44.2/45.1/45.4 | 2.711/2.762/2.776 | 4.269/8.354/10.348 |
| Initial | Near | Before | 1096/2960/4844 | 51.9/52.9/53.3 | 3.870/3.955/3.967 | 4.931/9.934/11.093 |
| Unpinned | Orbit | Before | 495.2/1266.3/1643.9 | 44.4/45.3/45.7 | 2.711/2.759/2.776 | 2.371/5.935/7.435 |
| Unpinned | Orbit | After | 436.3/1053.3/1314.1 | 32.3/33.2/33.4 | 1.737/1.750/1.753 | 1.951/4.494/5.528 |
| Unpinned | Near | Before | 613.7/1516.5/2172.3 | 52.0/53.1/53.6 | 3.869/3.953/3.968 | 3.061/6.984/8.558 |
| Unpinned | Near | After | 455.5/1015.0/1286.7 | 41.2/42.0/42.4 | 2.622/2.682/2.699 | 2.244/4.794/6.262 |
| Pinned | Orbit | Before | 301.2/414.6/449.6 | 44.3/45.0/45.3 | 2.710/2.758/2.774 | 1.456/2.001/2.156 |
| Pinned | Orbit | After | 228.6/357.0/399.0 | 32.3/32.7/33.2 | 1.737/1.750/1.753 | 1.089/1.688/1.840 |
| Pinned | Near | Before | 377.9/614.4/664.8 | 51.9/52.8/53.1 | 3.868/3.952/3.967 | 1.865/3.010/3.218 |
| Pinned | Near | After | 256.5/337.3/482.1 | 41.1/41.7/42.1 | 2.620/2.682/2.702 | 1.255/1.648/2.119 |

The unpinned series ran under high load (one-minute average 96 to 86). Peak RSS in run order was 196.8, 207.9, 198.0, 199.1, 198.7 and 196.9 MiB. The repeat used `taskset -c 8-11` (load 37 to 34). Peak RSS was 199.9, 200.2, 201.2, 200.8, 201.4 and 200.7 MiB.

Neither series reached 2×. Pinned p50 improved 1.32×/1.47× on CPU and 1.37×/1.26× on GPU (Orbit/Near). Only the pinned series met 1 ms at both p50 and p95. Unpinned CPU p95 still reached 1.053/1.015 ms. Load and affinity both changed between series.

Orbit and Near reduce median allocations from 337 to 309 and 343 to 322. Median egui mesh bytes fall from 192,940 to 138,300 and 303,044 to 179,892. These counts exclude the graph callback's instance bytes. The first variant kept the unindexed sky grid, repeated extent calculation and grainier textures. Its single 600-frame run measured 798/1440 µs CPU, 32.3/41.2 µs GPU and 1.786/2.655 M instructions at p50 (Orbit/Near). Rejected for grain and extra work. The unpaired timings do not isolate those changes.

All 943 non-graph frames in `--bench-digest` matched. All 420 graph frames changed with the artwork and labels. Inspect `HEXU_UI_SHOTS` with motion off and `HEXU_UI_SCRIPT=warm=0.6,graph.16=4,shot=18`. Insert `click.0.393.0.450=2,` before `shot` for selection. The overview, selection and Zen captures showed no visible seams. The six-view GPU comparison differed by more than 3 in at most 93 of 4,198,400 channel values. Deliberately skipping uniform refresh after the first upload failed the cache test on field 0 and broke pixel parity.

### Live graph views

Guild Hall, Platinum, Sortie and Spydr keep the visible page in `Pane::Page`. The family index changes on a graph rebuild, workspace or agent revision, or filter change. Labels are built on first display. The cache test fails with the history invalidation skipped. A floating tooltip kept the page live for 1,143 of 1,150 Guild Hall frames under a stationary pointer (20 agents, Xvfb). The footer shows the same details on hover.

2026-12-30, Linux, headless KWin, 1280×840, 320 agents, 48 history entries each. Two alternating `bench-fast` pairs compare floating tooltips and animated dots with the footer and GPU activity rings. Each cell lists both runs of the 3 s hover sweep after 4 s on the graph and 3 s idle. Instruction and cycle counts cover the UI thread. The draw thread and GPU run separately. Peak process RSS across views was 138 to 143 MiB before and 137 to 144 MiB after.

| View | Whole frame p50/p95/p99 µs, before | After | p50 instructions k, before to after | p50 cycles k, before to after |
| --- | --- | --- | --- | --- |
| Guild Hall | 396/967/1186, 742/1226/1906 | 478/861/1501, 708/1024/2484 | 299,298 to 278,279 | 2228,4261 to 2531,3971 |
| Platinum | 815/1402/1789, 526/768/1499 | 604/927/1956, 786/984/2336 | 339,339 to 286,284 | 4493,2928 to 3459,4361 |
| Sortie | 623/1027/1293, 588/958/1472 | 474/849/1616, 696/1038/2513 | 299,299 to 280,280 | 3578,3221 to 2833,3882 |
| Spydr | 465/2647/6775, 703/950/1049 | 618/857/1010, 591/771/888 | 341,340 to 280,280 | 2708,3828 to 3618,3183 |

Cycle counts vary in both directions. Frames that rebuild the graph during history reads can exceed 1 ms. Guild Hall rebuilt its page 37 times in one 3 s idle sample (2,690 µs p95) and zero times in the other (861 µs p95).

The release run allows 12 s for histories, then measures 4 s idle and 4 s hover. Timings are p50/p95/p99 in µs. Layout is part of the UI frame. Draw includes the render thread’s waits through presentation. GPU time was unmeasured. These pointer-only measurements use the build from before the keyboard routing fix.

| View | Frames | Whole UI frame | Layout | Draw | p50 ins k | p50 cycles k | Peak MiB |
| --- | ---: | --- | --- | --- | ---: | ---: | ---: |
| Guild Hall idle | 202 | 600/835/926 | 324/499/554 | 710/934/1057 | 265 | 3336 | 155 |
| Guild Hall hover | 230 | 615/936/1712 | 325/556/1456 | 740/1039/1116 | 275 | 3447 | 155 |
| Platinum idle | 237 | 616/818/952 | 335/472/581 | 763/970/1107 | 271 | 3327 | 152 |
| Platinum hover | 237 | 614/795/1815 | 322/469/1618 | 749/960/1102 | 282 | 3385 | 152 |
| Sortie idle | 234 | 531/741/927 | 291/420/536 | 636/820/955 | 264 | 3080 | 145 |
| Sortie hover | 237 | 558/869/1782 | 295/467/1502 | 626/881/1048 | 275 | 3161 | 145 |
| Spydr idle | 225 | 431/589/692 | 235/339/413 | 528/684/717 | 265 | 2402 | 144 |
| Spydr hover | 234 | 446/676/770 | 231/377/446 | 523/663/937 | 277 | 2444 | 144 |

## Sky of Vibe Mode

2026-12-29 (`c03a6e3`), load 7-14, `release --features bench`, 3840×2160 @ 120 Hz headless KWin, 320 agents, 2×ABBA (4×9 s min-max, before → after): UI `0.35-0.42→0.11-0.16` p50, `0.45-0.70→0.16-0.42` p95, `0.59-1.13→0.18-0.53 ms` p99, ins `3.85/4.36/4.38 → 0.95/1.13/1.13M`, cyc p50 `1.65-2.29→0.49-0.83M`, p95 `2.46-3.85→0.76-2.28M`, allocs `394→404`; draw thread `0.15-0.31/0.22-0.48/0.46-0.82 → 0.09-0.15/0.13-0.33/0.16-0.45 ms`; process GPU `fdinfo` `0.70-0.76 → 0.62-0.65 ms`/refresh.

[`sky.wgsl`](https://github.com/maci0/hexu-ui/blob/main/src/ui/vibe/sky/sky.wgsl) replaces 22-31K CPU vertices with GPU lists, 816 B/f uniforms, and 5 instanced draws in 1 pipeline (flares/needle/lens <1K vertices); [`corona.wgsl`](https://github.com/maci0/hexu-ui/blob/main/src/ui/vibe/sky/corona.wgsl) skips zero-power waves & clamps at zero-light edge; OpenGL & pre-compile wgpu stay CPU. 4 runs across other views stayed <=1% p50 ins (scroll 1.37-1.42M both).

- **Left out:** SDF rect shader (max ~340k cyc / 0.06 ms Settings, 195k / 0.04 ms board; pipeline switches with text or altered rounded corners; tessellation ~12% UI); Arena/Spydr <=150 items (idle only).
- **Checks:** 0/1,345 `--bench-digest`; Mesa software 6-sky test max 1-2/255 on 5 views, @ 4,000 s mean 0.0075 & 370/4.1M >3 (catches star phase, lens, sheen, light ink, rocks, >=1K CPU verts); wgpu+OpenGL dark/light screenshots match (corona wgpu-only).

## Stroll with animals, bubbles, and reflections

2026-12-31, 4-core `sortie` VM, Xvfb 1280×836, software Vulkan, 15 invented agents, `bench-fast` on `b1fed96`, old and new scene alternating (2 runs of 6 s, 55-66 frames each; p50 per run):
- UI-thread CPU: `1.83, 1.94→2.15, 2.31 ms`
- Layout: `0.90, 1.31→1.08, 1.42 ms`
- Allocations: `1,597, 1,642→2,120, 2,160`

Both scenes exceed the 1 ms UI budget on this VM while open. The scene draws nothing while closed. Reserving vertex and index space for each mesh cut `2,369-2,584` allocations to `2,120-2,160`. The software renderer dominates the whole-frame time (`13.7, 14.2→13.7, 18.7 ms`), and the VM has no instruction counters. Unmeasured: GPU time, `release` builds, and other platforms.

## Sidebar with one-row projects and bundles

2026-12-29, 4-core Xeon VM (no counters), `bench-fast`, `8ba5b39` alternating (2 runs, `--bench-scale sort.sidebar,frame.sidebar`): hover 100 ws `203-208→206-211`, 1K `245-262→239-252 µs` (noise); rebuild 100 `179-200→197-281 µs`, 1K `1.46-1.92→1.72-1.77 ms`. Name pass +32 B/ws on rebuild; Activity grouping rebuilds all per update; bench forms no bundles; upload/GPU unmeasured.

## hexu-ui cold start

2026-12-31, `f989f8b0` vs the changes below, both PGO `release` builds as CI makes them (portable x86-64, glibc 2.28), alternating starts of `--bench-startup-json` in a private headless KWin on the default host (btrfs on NVMe, load 3-6). Times are medians from the launch of the process:

| Files | Runs | First frame drawn | Window shown and closed |
| --- | ---: | ---: | ---: |
| In memory | 21 | `51.2 → 23.9 ms` (-53%) | `56.9 → 40.4 ms` |
| Binary and `/usr/share/fonts` evicted | 15 | `300.4 → 41.3 ms` (-86%) | `304.9 → 55.4 ms` |
| Only the binary evicted | 15 | `96.1 → 45.5 ms` (-53%) | `100.7 → 62.0 ms` |
| `drop_caches` before each start, `sortie` VM, Xvfb, software Vulkan | 11 | `131.9 → 96.9 ms` (-27%) | `180.8 → 145.7 ms` |

Evicted means `posix_fadvise(POSIX_FADV_DONTNEED)`, which leaves pages that another process maps. Shared libraries, the GPU driver and its shader cache stay in memory, so a start after a reboot takes longer. The host of the VM may keep the disk of the VM in memory.

- **Fonts:** a start read the headers of all installed fonts (279 of 373 ms with cold files). [`font_cache.rs`](https://github.com/maci0/hexu-ui/blob/main/src/font_cache.rs) keeps the chosen files, their sizes and times, and how the desktop draws text in `~/.cache/hexu-ui/fonts.json`. 5 s after the start a thread looks again and applies what is new. The first start, one after a change of version, language or a chosen font file, and classic themes search as before. A chosen installed monospaced font also searches all fonts.
- **Order of work:** the Vulkan instance, device and pipelines start before the window ([`early.rs`](https://github.com/maci0/hexu-ui/blob/main/vendor/egui-wgpu/src/early.rs)), and the letters of the first frame are drawn on the font thread. With a graphics card, the loader skips the software driver of Mesa and its LLVM. Title bar settings and the clipboard no longer hold up the window.
- **File layout:** [`hexu-ui-link.ts`](https://github.com/maci0/hexu-ui/blob/main/scripts/hexu-ui-link.ts) puts the 12.0 MB of functions that recorded starts run next to each other, and embedded files of 32 KB or more apart from small constants. Without it these functions lie all over 80 MB of code, and btrfs reads up to 4 MB around each page fault. Unprofiled builds, only the binary evicted: first draw `73.7 → 54.7 ms`.
- **Floor:** the Vulkan loader and driver alone take 11-15 ms in a C program, so a new process with a GPU window cannot start in 1% of the time before.
- **Rejected:** reading the start functions ahead with `posix_fadvise` (`47.4 → 47.3-48.1 ms`; the request itself costs 1-3 ms); starting `hexu`, `git` and `bwrap` later (`98 → 99 ms`); packed relocations (need glibc 2.36; relocating takes 0.6-1.5 ms); a fixed load address (gives up address randomization).
- **Checks:** 2,842 desktop and 50 mobile tests passed on Linux; six planted faults in the font cache and driver choice each failed a test. Screenshots of a first and a second start match pixel for pixel with Vulkan, OpenGL, `WGPU_BACKEND=gl` and no Vulkan driver. All 1,363 `--bench-digest` frames match when both builds run in the same folder (5 of 5 repeats each). An earlier run of the new build on a busy VM had 1 different frame (`chat.CollapseTurns.Detailed 3`), which did not come back; its cause is unknown.
- **Not measured:** other GPUs, a reboot, Windows and macOS. Only the window and font thread changes apply there: the font cache, the early GPU setup, the driver choice and the file layout are for Linux.

Run: `HEXU_UI_LAUNCH_NS=<monotonic ns> hexu-ui --bench-startup-json --url ws://127.0.0.1:9/ws`.

### Startup follow-up (`0d7e546e`+)

Non-PGO `release` builds on Linux (Ryzen 9 9950X, Radeon RX 7900 XTX, Wayland, Rust 1.101.0, `HEXU_UI_NO_BUILTIN_PLUGINS=1`, cached `fonts.json`, `setupPending: false`).

- **Shipped changes:** skip decoding `eframe`'s default PNG icon on Linux ([`epi_integration.rs`](https://github.com/maci0/hexu-ui/blob/main/vendor/eframe/src/native/epi_integration.rs)); hand `wgpu::Instance` out of [`early.rs`](https://github.com/maci0/hexu-ui/blob/main/vendor/egui-wgpu/src/early.rs) before adapter/device/renderer creation so surface creation overlaps (always calling `done()` via a drop guard, and retrying with a fresh unfiltered instance in [`winit.rs`](https://github.com/maci0/hexu-ui/blob/main/vendor/egui-wgpu/src/winit.rs) when the first `create_normal_surface`, `take_gpu()`, or `render_state_of` fails); create `egui-wgpu`'s general, software, and clear pipelines lazily ([`renderer.rs`](https://github.com/maci0/hexu-ui/blob/main/vendor/egui-wgpu/src/renderer.rs), `Renderer::new_with_software`); preload the expected `pixels_per_point` first in [`icon_atlas.rs`](https://github.com/maci0/hexu-ui/blob/main/src/icon_atlas.rs), then flush remaining distinct common desktop scales (`1.0`, `2.0`, `1.25`, `1.5`) incrementally so stale saved scales still hit; pre-warm ASCII glyphs only for the three shell UI weights (`Regular`, `Medium`, `SemiBold`). OS system font fallback (`system_font_fallback: true`) and Vulkan layer selection (`vulkan_drivers.rs` only sets `VK_LOADER_DRIVERS_DISABLE=*lvp*`) stay at their defaults.
- **Pre-revert alternating review benchmark** (`556e2dfb` vs `a4c338fe`, before restoring `system_font_fallback: true`, loader-managed Vulkan layers, the `take_gpu() == None` instance retry, and fallback icon scales):
  - **Normal Vulkan layers on** (21 warm pairs): `first_gpu_draw_end` p50 `33.97 → 30.85 ms` (`-9.2%`, 21/21 pairs faster; p95 `36.92 → 32.97`, p99 `37.67 → 33.26`).
  - **Other modes** (p50 `first_gpu_draw_end`, pairs won): warm (31) `32.85 → 28.93 ms` (`-11.9%`, 30/31); binary evicted (17) `61.70 → 58.49 ms` (`-5.2%`, 16/17); binary + fonts evicted (17) `62.65 → 57.49 ms` (`-8.2%`, 16/17); fresh (13) `48.86 → 39.02 ms` (`-20.1%`, 13/13); matched 1.5x scale (21) `54.04 → 50.36 ms` (`-6.8%`, 18/21); stale saved scale (21) `54.44 → 49.32 ms` (`-9.4%`, 20/21).
  - **Counters** (10 runs, p50): instructions `679.8M → 292.8M`, cycles `292.5M → 164.2M`, task-clock `80.4 → 55.1 ms`, minor faults `7,950 → 6,610`.
  - **Icon rasters & font-ready:** warm `fontReadyFromLaunchMs` `17.79 → 14.82 ms`; frame-0 shell icon rasters `17 → 7` at 1x (`0.894 → 0.411 ms`) and `15 → 7` at matched 1.5x (`0.952 → 0.414 ms`). On stale saved scale (`556e2dfb` only preloaded one scale), rasters rose `15 → 25` (`0.951 → 1.290 ms`), which keeping fallback desktop scales after the expected scale fixes.
- **Earlier pre-revert runs vs `0d7e546e`** (same `system_font_fallback: false` + `VK_LOADER_LAYERS_DISABLE=~all~` build): `perf stat` (3 alternating warm pairs, median) instructions `425.1M → 206.0M` (-51.5%), cycles `410.6M → 244.1M` (-40.6%), task-clock `128.4 → 84.3 ms` (-34.3%), minor faults `8,170 → 6,294` (-23.0%); wall-clock medians (load 56.7) warm (21 pairs) `81.34 → 71.95 ms` (-11.5%), binary + `/usr/share/fonts` evicted (9 pairs) `134.72 → 112.19 ms` (-16.7%), binary evicted (11 pairs) `151.00 → 151.03 ms` (0.0%; `gpu_adapter` `97.03 → 89.62 ms`).
- **PGO + `hexu-ui-link.ts` build** (pre-revert, LLVM 23.1.7, `12.64 MB` `.text.start`, load 44-59; not paired with a PGO `0d7e546e` build): `perf stat` (5 warm runs, median) `200.9M` instructions, `192.3M` cycles, `68.6 ms` task-clock, `6,036` minor faults; `first_gpu_draw_end` warm (21 runs) `62.82 ms` (min `46.06`), binary evicted (15 runs) `74.09 ms` (min `69.92`), binary + `/usr/share/fonts` evicted (15 runs) `73.37 ms` (min `70.55`).
- **Frame-0 icon preload alignment** (non-PGO `--features bench`, 17 alternating warm pairs vs pre-alignment, load 74.2): moving `Settings`/`Palette`/`RefreshCw` to 14 px, dropping closed-Tools icons, and adding footer icons cut frame-0 UI-thread SVG rasters `13 → 4` (`min=max`, `0.453 → 0.283 ms`), sidebar delta `3.454 → 3.290 ms`, and `perf stat` (5 pairs) instructions `207.2M → 205.7M` (-0.7%). Wall-clock `first_gpu_draw_end` was noisy under load 74.2 (`47.63 → 48.52 ms`, already diverged before sidebar).
- **Physical floor (this host, non-PGO):** static C no-op `1.015 ms` median (min `0.309`), dynamic C no-op `1.337 ms` (min `0.452`), `hexu-ui --version` `4.770 ms` (min `3.344`), bare `dlopen("/usr/lib/libvulkan_radeon.so")` `8.65-13.77 ms` (pulls in `libLLVM.so.23.1`), `vkCreateInstance` + `vkEnumeratePhysicalDevices` (`*lvp*` disabled) `16.67-23.60 ms`, `wl_display_connect` + `eglInitialize` `27.20-32.36 ms`. A 99% cold-start reduction to first GPU draw (`<0.24 ms` warm / `<0.41 ms` evicted vs `0d7e546e`) is below the OS and driver floor.
- **Rejected:** `system_font_fallback: false` (removes OS fallback fonts, rendering CJK/RTL/emoji/math glyphs as boxes); `VK_LOADER_LAYERS_DISABLE=~all~` and `~implicit~` (blanket layer disable overrides Mesa's implicit device-selection layer, explicit `VK_IMPLICIT_LAYER_PATH`, overlays, and capture tools); `MESA_VK_DEVICE_SELECT=1002:744c!` (adapter time rose in single-block probe); dropping eager ASCII pre-layout in `load_fonts` (15 alternating pairs, load 43.2: instructions `207.0M → 190.5M` [-8.0%], cycles `240.8M → 192.0M` [-20.3%], task-clock `80.0 → 68.5 ms` [-14.4%], `fonts_loaded` `14.59 → 10.40 ms`, but shifted glyph rasterization onto frame 0: `ui_after_sidebar` `27.02 → 28.34 ms`, `first_gpu_draw_end` `31.50 → 31.81 ms`).
- **Checks:** `vulkan_drivers` and `icon_atlas` tests (incl. `startup_scales_prioritizes_expected_and_keeps_distinct_desktop_fallbacks`), `egui-wgpu` lib tests (incl. `run_with_done_calls_done_on_return_and_panic`), and `bun ../hexu-ui/vendor/vendor.ts --check` (all 7 crates).
- **Not measured:** post-revert paired benchmark with `system_font_fallback: true` and fallback desktop icon scales, paired PGO `0d7e546e` vs new build, Windows, macOS, and other GPUs.

## hexu-ui frame time with a thread that draws

2026-12-29, headless KWin @ 60 Hz, 2419×1595, 1 ms UI budget; 320 agents (24 working), 300-row chat, 12 changed files. 3 parallel PGO `release` builds (8 s/part, 3 runs, load 9-13): *Before* (`cf691e0`, own profile), *Draw thread* (`31c1a82`), *Now* (+pointer changes, pre-`31c1a82` profile); last: 3 runs @ load 8-10 on `ea02afb` (UI CPU ms, median p50/p95/p99):
- Spinners: `0.80/1.07/1.48` → `0.42/0.69/0.97` → `0.40/0.68/0.88` → `0.19/0.44/0.70`
- Chat hover: `0.55/1.10/1.36` → `0.41/0.77/0.94` → `0.38/0.72/0.96` → `0.33/0.68/0.97`
- Scroll: `0.97/1.34/1.87` → `0.60/0.92/1.46` → `0.60/0.89/1.35` → `0.58/0.89/1.26`
- Sidebar hover: `0.92/1.76/2.72` → `0.59/1.06/2.21` → `0.37/0.89/1.55` → `0.40/0.76/1.09`
- Typing: `0.85/1.30/1.69` → `0.63/1.01/1.23` → `0.63/1.01/1.45` → `0.28/0.67/0.90`

Wall popup <=0.55/0.93/1.46 ms. Single runs @ load 9-13 hit 1.02-1.14 ms p95; @ load 8-10 all <=0.91 ms; @ load 40-50 p95 hit 1.1-2.2 (before 1.9-3.4), and 1.1-2.2 @ load 27. Draw thread adds 0.23-0.39 / 0.47-0.64 / 0.57-0.88 ms (outside budget).

Load-independent UI work (before → now; p50 `(p95)` ins, p50 misses, p50 allocs): spinners `1.25→0.44M (1.59→0.49M)`, `36→22k`, `587→428`; chat hover `1.60→0.46M (2.16→0.93M)`, `44→24k`, `670→444`; scroll `2.43→1.03M (2.85→1.43M)`, `58→41k`, `1,233→806`; sidebar `2.23→0.51M (2.59→1.29M)`, `53→24k`, `1,263→481`; typing `1.63→0.83M (2.00→1.19M)`, `47→36k`, `780→620`. Kernel adds 0.06M UI ins (0.22M before); draw thread adds 0.51-0.53M user + 0.17M kernel; combined ins fell (chat hover `1.9→1.3M`, typing `1.9→1.4M`).

- **Changes:** Linux render thread ([`threaded.rs`](https://github.com/maci0/hexu-ui/blob/main/vendor/egui-wgpu/src/threaded.rs)) offloads ~40 driver calls/f; shared panel spinner draw; batched `Ui::interact_many` (was 1/3 idle frame); retained overview card + turn rail on scroll; fade hover fills without repaint; [`PointerReads`](https://github.com/maci0/hexu-ui/blob/main/vendor/egui/src/pointer_reads.rs) repaints only when queried widget/area/cursor changes (8 s scroll `1,018→747` rows); waiting tooltips & hovered scrollbars stop repainting; `client::deliver` coalesces daemon batches to affected panels.
- **Older figures:** pre-render-thread wall excluded acquire/submit/present (*Before* 0.41-0.77 wall vs 0.55-0.97 ms CPU); vendoring `egui-wgpu` invalidated old PGO (+0.26-0.34M ins/f until re-recorded).
- **Rejected:** per-spinner GPU draw (-0.12-0.15M UI, +0.7M draw); idle-SMT pinning (p50 equal, p95 noise @ load 50-76: scroll `1.88, 2.05` vs `1.83, 2.26 ms`); L3 affinity, prefetch (p50 rose), `-z keep-text-section-prefix` (no diff), `-enable-split-machine-functions` (equal/worse); BOLT 20 post-PGO (-48% branches, p95 cyc -12-32% sidebar / -9-27% typing, scroll `2.34, 4.02, 7.28M → 3.48, 3.65, 6.70M`; skipped: needs relocations + CI tool).
- **Checks:** all tests passed (4 runs, planted faults caught); `HEXU_UI_PANES=0` `--bench-digest` 1/1,345 diff vs `31c1a82` (edge rim); retained 86 diffs because kept-vs-fresh mismatches dropped `112→33` (76 fixed 1 px turn-bar; remaining 33 on `31c1a82` too: half-px sidebar line, thin streamed-code fill, hover fill, async highlight); pixels 0 diffs across 7 static pointer spots, post-scroll 35/48 <=7 px by 1 step, 13 have 1 px row shift (`31c1a82`: 11 + 13 bar). Unmeasured: other GPUs/compositors, 120 Hz, power, and Windows and macOS (which draw on the UI thread). Cmd: `HEXU_UI_SCRIPT="idle=6,idle=8,hover=8,scroll=8,sidebar=8,click_composer=1,type=8"`.

## hexu-ui frame time (after `64fff24`)

2026-12-29. [`pane.rs`](https://github.com/maci0/hexu-ui/blob/main/src/pane.rs) retains the 5 primary panels (sidebar, tabs, chat, composer, explorer) and rows in GPU buffers (row updates repaint that row and shift others). Paired runs (320 agents, 24 working, 300-row chat, split diff, 2419×1623 @ 60 fps, 2×10 s/part, load 11-20; 1 build pre-atlas-growth tweak; p50, p95 ms, p50 ins): spinners `1.72-1.90→0.71-0.73`, `2.53-2.56→1.12-1.16`, `6.15→1.50M` (4.1×); chat hover `1.66-1.68→0.56-0.76`, `1.98-2.49→1.11-1.31`, `6.24→2.25M` (2.8×); scroll `1.15-2.06→0.62-1.44`, `1.93-2.93→1.11-2.23`, `6.50→2.89M` (2.2×); sidebar `1.47-1.51→0.55-0.87`, `1.91-2.42→1.07-1.41`, `6.48→2.67M` (2.4×); typing `1.66-1.67→0.47-0.80`, `2.04-2.68→0.72-1.58`, `6.45→1.96M` (3.3×).

10 daemon events/s: p50 `0.99-1.97→0.58-1.14`, p95 `1.96-2.66→1.16-1.82 ms`; load 25-40 doubles wall (same ins); first 16 s p95 `2.31-2.85→2.49-2.89`, p99 `4.09-5.22→4.51-5.46 ms`. Clicks, non-composer keys, menus/dialogs, Find, and split resize repaint fully. RSS `198.6→200.2 MB`; reserved GPU 267.6 MB.

- **Changes:** `state.rs` per-event targets; ref-counted texture handles (prevents `egui-wgpu` freeing live SVGs); non-overlapping triangle sort by texture+clip (`313→~70` idle draws); shared spinner arc; per-row IDs keep hover on scroll.
- **History (`9878405`):** measures nearest offscreen rows <=0.5 ms/f instead of <=8 oldest (applied next frame, not during fixed-target motion); 1st-16 s p99 `23.8-24.1→15.6-15.9M` ins, `8.7-9.9→6.8-7.4 ms` (2 pairs, load 40-55); 400 px/f wheel jump `379-423 px` fixed; 0/925 `--bench-digest` diffs when pre-measured.
- **Clips in merged meshes (`3d0ae32`):** panels static >4f & >6 draws merge; full triangle bounds preserve inner clips (fixes tab bleed, +~3 draws/f). Paired `793bab3` (320 working, 1800×1200 @ 60 fps, `bench-fast`, load 150-200; p50/p95/p99 ms, ins/cyc M, draws): spinners r1 `1.61/2.04/2.47→1.77/2.59/3.29`, `1.30→1.30M`, `11.03→11.42M`, `60.7→63.3`; r2 `1.28/1.66/2.12→1.30/1.71/2.06`, `1.30→1.31M`, `8.09→8.35M`, `60.5→63.3`; hover r1 `2.03/3.26/4.47→1.87/2.84/3.20`, `1.39→1.39M`, `13.18→11.78M`, `67.1→69.8`; r2 `1.48/2.23/2.52→1.46/2.11/2.50`, `1.39→1.39M`, `9.24→9.26M`, `67.0→69.5` (noise, GPU unmeasured; 0/925 digest diffs; screenshots match).
- **Shipped settings (`4576ccc`, `release`, 2×10 s, load 18-23, `64fff24→4576ccc`):** spinners `1.44-1.68→0.63-0.70` / `2.60-2.98→1.17-1.33` / `5.81→1.46M`; chat hover `1.50-1.82→0.66-0.96` / `2.62-3.00→1.34-1.77` / `5.89→2.18M`; scroll `1.56-1.66→0.88-1.06` / `2.09-2.39→1.25-1.53` / `6.14→2.78M` (`4.4-10.8M` cyc); sidebar `1.57-1.84→0.79-1.10` / `2.43-3.30→1.30-1.94` / `6.15→2.56M`; typing `1.67-1.68→0.84-0.85` / `2.30-2.66→1.17-1.48` / `6.13→1.91M`.

### Profile-guided build

`make -C ../hexu-ui release HEXU_UI_PGO=1` trains on `../hexu-ui/scripts/hexu-ui-session.ts` (Xvfb + stand-in daemon) & `--bench-digest` (needs Bun, Xvfb, Weston, Vulkan/Mesa, `llvm-profdata` via `rustup component add llvm-tools`; 23 vs 14 min on 4-core VM; portable x86-64, unlike host-CPU `../hexu-ui/scripts/build-hexu-ui-pgo.ts`). On Linux it also records starts under X11 and Wayland, and [`hexu-ui-link.ts`](https://github.com/maci0/hexu-ui/blob/main/scripts/hexu-ui-link.ts) puts what they run [together in the file](#hexu-ui-cold-start).
- `4576ccc` no-PGO → PGO (2 pairs, load 18-37; p50, p95 ms, ins): spinners `0.65-1.05→0.51-0.88`, `1.16-1.66→0.89-1.47`, `1.46→1.33M`; chat hover `0.93-1.02→0.79-0.84`, `1.41-1.59→1.17-1.35`, `2.17→1.97M`; scroll `0.93-1.39→0.80-1.23`, `1.44-2.39→1.23-2.10`, `2.78→2.53M`; sidebar `1.27-1.43→1.12-1.25`, `1.98-2.50→1.78-2.14`, `2.56→2.34M`; typing `0.84-1.19→0.69-0.94`, `1.46-2.01→1.18-1.59`, `1.91→1.69M`.
- Calmest 2 runs (load 11-16, `4576ccc` vs `dd98f21` + VM profile; p50, p95): spinners `0.53-0.59→0.32-0.54`, `0.75-1.38→0.54-1.02`; chat hover `0.57-1.26→0.45-1.09`, `0.90-2.25→0.80-1.77`; scroll `0.94-1.18→0.80-1.08`, `1.66-2.10→1.53-1.93`; sidebar `0.64-0.88→0.65-0.85`, `0.93-1.51→0.97-1.62`; typing `0.60-0.62→0.51-0.61`, `0.95-0.98→0.83-0.98`.
- `0b30706` + PGO (1 run, load 12-14): p50 `0.50-0.79`, p95 `0.74` (typing) to `1.32 ms` (chat hover); 1st-16 s p99 `4.36-4.44→3.69-3.79 ms` (load 18-37). VM Mesa profiles match GPU ins savings; binary `107→92 MB`; Linux CI uses PGO.
- **Rejected:** egui mesh replay (still copied/uploaded/f); `malloc` tuning, code hugepages, UI pinning (noise); `--bench-digest`-only PGO (0-3% ins, no time gain).
- **Checks:** 957 tests (18 invalidation/retention); 21/925 hover diffs (row IDs) + <=2 async `stream.mixed`; 5 `HEXU_UI_SCRIPT="warm=16,scroll=2,shot=4"` `HEXU_UI_SHOTS` pairs matched except moving parts. Run: `HEXU_UI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10"` and `HEXU_UI_PANES=0`.

## Full-repository optimization pass (`8dd4e99` → `b4a6358`)

2026-12-28, `instructions:u` (`perf_event_paranoid=1`, no `bpftrace`/`CAP_DAC_READ_SEARCH`), `bench-fast --features bench`. 22 workloads: [report](benchmarks/hexu-ui-perf.html), [JSON](benchmarks/hexu-ui-perf.json), [summary](performance-hexu-ui.md#2-algorithmic-scaling-n--1-to-100000). Smallest 10K: `sort.workspaces` 1.44×, `sort.agents` 1.35×, `stream.table` 1.03×; `update.agent`/`workspace`, `palette.idle`, `history.load`, `frame.sidebar` previously skipped @ 100K (>8 s). Flamegraphs: [update.workspace](benchmarks/hexu-ui-update-workspace-flamegraph.html), [palette.idle](benchmarks/hexu-ui-palette-flamegraph.html), [frame.board](benchmarks/hexu-ui-frame-board-flamegraph.html), [history.load](benchmarks/hexu-ui-history-flamegraph.html), [stream.code](benchmarks/hexu-ui-stream-code-flamegraph.html), [frame.hover](benchmarks/hexu-ui-frame-hover-flamegraph.html).

### Native, Porffor, xterm, and CLI improvements

- PTY (`4367359`, `deps/pty/pty.c`, `native/porffor/pty.mjs`): 1 MB `415.8→115.4 ms` / `12.88→8.27 ms` CPU / `33→24` events; 10 MB `3,888.9→1,758.8` / `104.4→80.8 ms`; idle `0.067→0.034 ms/s`.
- `node:sqlite` (`29b99e4`, `porffor/patches/06-runtime-node-add-node-sqlite-through-node-ffi.patch`, originally patch `31`): 5K `.run()` `25.2→10.9`, `.get()` `28.3→13.0`, 50K `.all()` `48.0→36.5 ms`.
- `SerializeAddon` (`dcd5cb4`, `deps/xterm`, identical hash): 2K `233.8→74.8`, 5K `612.4→179.9 ms`.
- `hexu/{daemon,index}.ts` (`ad67d4c`): dropped redundant `daemon status`, `Buffer.concat` copies, unchanged downloads (`.sha256` pre-check).

### Key architectural and algorithmic changes

- **Streaming/syntax (`4b1c73a`):** `CodeLines` shapes new/trailing lines only; col-0 `OpenFence` O(delta) matching `pulldown_cmark` 1..3-space buffering; TLS syntax lookup/readiness caches avoid mutex & 200+ scans.
- **Timeline/UI (`85b04a8`..`b4a6358`):** `history.load` O(N²)→O(N) (O(1) `pending_sent` + `call_id`, ASCII ISO-8601, cached clock); incremental `attention_rows` & `running_agent_ids`; sidebar O(1) cached reveal misses `(selection, versions, row_count)`, borrowed keys, 1-pass status buckets, in-place truncate; virtualized O(visible) palette + cached sections + ASCII matcher; kanban O(log N) `lane_tops`, `Arc<Vec<f32>>` heights, O(1) fingerprints; `render_cache` bypassed without `HEXU_UI_REPLAY`; lock-free `text_pixel`, cached `menu_width`, lazy composer popup, O(1) `is_last` tab, count-only Myers diff, zero-alloc ASCII `find::matches_str`, 64 MiB/256 SVG LRU, per-scan `units` canonicalization; `gpu.rs` skips NVML DRM/KFD; `agent_graph.rs` O(log H) `Body::worked`, adjacency `Galaxy::around`, reused `settle()` buffers; `browser.rs` `OnceLock` + 32 B stack IHDR; `fs_stats.rs` mount-gated `/proc`/`/sys`.
- **Native:** PTY O(1) ring write queue, non-blocking write, 256 KiB read buffer + adaptive coalescing (`<4096 B` immediate, `>=4096 B` 2 ms); SQLite 128-entry per-DB stmt/column LRU; xterm O(R·C) array-joined `SerializeAddon`, packed fg/bg fast path, linear `utf32ToString`.
- **Rejected:** immediate PTY re-arm on `size < buffer_len` (4 KiB reads → 289 events vs 33, RSS `7→17 MB`); skipping offscreen closed turn headers (`ChatDisplay::CollapseTurns`, 4 scroll digest diffs; kept `skipped_space`).
- **Checks & commands:** 618/619 hexu-ui tests @ `b4a6358` incl. CDP E2E (pre-existing fail `the_empty_states_of_all_pages_are_at_the_same_height`), clean `cargo clippy --bins`, 0/915 `--bench-digest`, `HEXU_UI_FUZZ=10000`, `make -s porffor-pty-check`, `make -s hexu-check`, `git apply --reverse --check --unidiff-zero --directory=deps/xterm/upstream deps/xterm/local.patch`. Reproduce: `python3 ../hexu-ui/scripts/hexu-ui-scale-report.py --run Before@8dd4e99=<old> After@b4a6358=<new>`, `../hexu-ui/scripts/hexu-ui-profile.sh <bin> update.workspace=10000 after.data`, `python3 ../hexu-server/scripts/porffor-flamegraph.py --before before.data --after after.data --out-json ... --out-html ...`, `make -s porffor-pty-bench`.

## hexu-ui Find and streamed Markdown

9950X, `9a4d83f` (ins/op, allocs/op): Find 10K `226.1→10.6M` / `35,222→5,472`; idle Find 10K `4.15→4.15M` / `790→790`; streamed prose 100 KB `12.6→2.04M` / `12,433→692`; streamed table 10 KB `6.86→5.14M` / `5,210→2,798`. Find: 1-pass O(rows+matches), zero-alloc ASCII (non-ASCII folds). Markdown caches completed top-level blocks, reparses suffix (link defs reparse all; open tables reuse cells). Synthetic 100K history exceeded forecast (prod pages history). [Find flamegraphs](benchmarks/hexu-ui-find-flamegraph.html): `2,599→121` samples (no eBPF). 530 tests (3 ignored), 100K Markdown parity, release build, Clippy passed. Cmds: `python3 ../hexu-ui/scripts/hexu-ui-scale-report.py --run Before=<old> After=<new> --cases find stream.prose,stream.table=10000`, `../hexu-ui/scripts/hexu-ui-profile.sh <bin> find.type=10000 find.data`, `python3 ../hexu-server/scripts/porffor-flamegraph.py --from-json docs/performance/benchmarks/hexu-ui-find-flamegraph.json --out-html docs/performance/benchmarks/hexu-ui-find-flamegraph.html`.

## Composer Markdown delimiter scan

On Linux (Ryzen 9 9950X, Rust 1.101.0, `rustc -O`), three alternating pairs measured the [delimiter scan](https://github.com/maci0/hexu-ui/blob/main/src/ui/composer/markdown.rs) with 100 warmups and 1,000 samples per input. Median p50/p95/p99 across runs was 67/85/111 µs for 65,520 bytes of prose and 172/208/257 µs for 65,518 bytes containing 12,784 matched delimiters. The per-line allocation variant measured 60/73/140 µs and 183/241/469 µs, respectively. The composer reuses one emphasis stack per scan to avoid allocating it on each line. The probe covers delimiter scanning only. Frame preparation and GPU time remain unmeasured.

## Native terminal readiness

9950X, median 5 runs @ 1 MB, timer polling → readiness pipe ([samples](benchmarks/porffor-pty-bench.json); 10 MB timer skipped by forecast): elapsed `2,570→311 ms`, worker CPU `37.2→10.9 ms`, events `248→28`; 100-RTT echo p50/p95 `6.33/10.57 → 0.36/1.88 ms`; idle CPU `6.59→0.07 ms/s`. Native thread wakes JS via pipe (1st idle read immediate, later 64 KiB batches). Verified Linux (UTF-8, queued input, resize, exit, auth/output/shutdown, FD-exhaustion reaping); macOS/Windows pending. Run `make -s porffor-pty-bench`.

## Porffor patches 24–26 and the terminal codec

2026-12-28, load 25-75 (user ins), before `54aa1a1`, Node `v26.15.1`.

`../hexu-server/scripts/porffor-load.mjs` (2K agents, M worker ins/req; 2 pairs, 1 Node; `Before / After / Node`; diff noise): list 100/2K agents `187.3 / 140.3 / 106.0`; workspaces `214.4 / 159.1 / 132.0`; read file `7.5 / 5.6 / 2.4`; commits `38.3 / 36.7 / 52.7`; 40-file diff `986 / 974 / 412`; HTML `0.5 / 0.4 / 0.5`; 2K term lines `298.6 / 75.0 / 38.1`; 10 s mock turn `910 / 868 / 353`; timeline `6.5 / 4.7 / 2.8`. Private RAM `171-188 MB` (before `216-218`, Node `212`); 3 s post-start `150` vs `131 MB` (fewer early GCs), ~120 MB post-idle GC; 5 binaries +1.4 MB (+1.0%). [Flamegraphs](benchmarks/porffor-flamegraph.html), [primitive sweeps](benchmarks/porffor-primitive-sweep.html) (`1..10¹¹`).

- **Changes (ins/item):** terminal frames in-place short strings (3.7× fewer); `localeCompare` ASCII (`708,737→32,182`); `Buffer.equals`/`compare` `memcmp` (`3,818→5`); UTF-8 32 B ASCII runs (`1,183→120`); Base64 12 B C table (`1,958→271`); `randomUUID` 128-pool (`19,618→2,483`); `includes`/`indexOf` typed scan (`233→37`); object spread shape+values (`4,134→1,054`); `JSON.parse` shape key prediction (`11,058→4,017`); ISO Date civil math (`2,290→841`); `structuredClone` plain-object path (`18,506→7,640`); optional/non-plain IC.
- **Trade-offs:** `RegExp.test` +11%, throw/catch +6%, `parseInt` +5%. GC cap >32 MB `2×→1×` (300K records RAM `453→217 MB`, +5% ins; 1M-line split -13% RAM, +11% ins). Object keys >32,768 linear; >65,535 throws `RangeError` (Node unlimited).
- **Rejected:** highlighter `-O2` (-7.5% alone, 0 daemon diff, +213 KB); regex IC without own props (0 diff); schema `-O1`/`-Oz` (230 s clang SROA on >8K locals). **Remaining:** highlighting 2.4× Node; large-obj delete 13.2K ins/key @ 1K; `uint8` loops 16× Node; split module inits; macOS/Windows/arm64/real providers unmeasured.
- **Checks:** `make porffor-smoke`, PTY, bcrypt, terminal, speech, CLI parity pass; CLI suite 51/52 (`44-usage` external plugin; patch 26 fixed `37-hub-deploy`/`47-hub-run` `readline` cycle); Test262 (`Array`/`Date`/`Object`/`String`/`TypedArray`) all 77 `tcc`-crash diffs pass `clang`. Cmds: `node ../hexu-server/scripts/porffor-load.mjs <paseo> <web-ui-dir> [--perf out.data]`, `python3 ../hexu-server/scripts/porffor-primitive-sweep.py --base <old> --new <new> --load base=<a.json> new=<b.json> node=<c.json> --out-json docs/performance/benchmarks/porffor-primitive-sweep.json --out-html docs/performance/benchmarks/porffor-primitive-sweep.html`, `python3 ../hexu-server/scripts/porffor-flamegraph.py --before <old.data> --after <new.data> --out-json docs/performance/benchmarks/porffor-flamegraph.json --out-html docs/performance/benchmarks/porffor-flamegraph.html` (`--from-json` redraws either).

## Paseo v0.22.4-8

2026-12-25, quiet Linux x64 (4-core Xeon 2.00 GHz, 15.64 GiB, glibc 2.39, load 0.04). Alternating `tp8` (`v0.22.4-8`), `tp3` (`v0.22.4-3`), Node `v24.22.3`; 2,520,479 B (2.52 MB) Brotli; non-GIL Node `http.Agent` (`c=8`).

**ELF (`tp8 / tp3`, MB unless B):** `paseo` `30.51/35.52` (`.text` `25.52/29.94`, `.rodata` `4.68/4.66`, `.rela.dyn` `288/628,008 B`); `paseo-daemon` `6.52/7.18` (`5.29/5.67`, `1.10/1.15`, `240/225,096 B`); `paseo-worker` `84.81/87.53` (`77.65/78.50`, `6.30/6.02`, `288/2,189,592 B`); `paseo-speech-worker` `6.36/7.29` (`5.07/6.25`, `1.12/0.65`, `288/236,256 B`); `paseo-terminal-worker` `6.72/7.65` (`5.39/6.61`, `1.18/0.67`, `240/247,800 B`); **Total** `134.91/145.17 MB`, `.rela.dyn` `1,344/3,526,752 B` (-99.96%).

**3-way (`tp8 / tp3 / Node`, ms unless marked):**
- CLI p50: `--version` (n=10) `9.17 (wait4 8.30) / 52.41 / 93.10`, `--help` `12.26 / 53.77 / 101.31`, `status` stop `45.88 / 87.17 / 311.34`, run (n=5) `55.69 / 93.66 / 354.16`, `ls --json` `24.56 / 65.46 / 169.39`.
- Daemon (n=5): start wall `1,237.0 (min 1,133) / 1,584.2 (1,578) / 5,829.9 (5,620)`, CPU `1,060 / 1,390 / 7,320`, minflt `28,262 / 47,157 / 143,942`, stop `134.27 / 168.37 / 485.12`; idle RSS/PSS `144.86/137.71` / `206.97/198.86` / `473.96/320.07 MB`; 10 s idle CPU `100 (1.0%) / 20 (0.2%) / 70 (0.7%)`; end RSS/PSS `166.77/159.80` / `227.96/219.97` / `592.23/430.26 MB`.
- HTTP: `/api/health` serial `0.53 (1,686 rps) / 0.64 (1,485) / 0.66 (1,221)`, `c=8` 1.6K `4,336 (220ms) / 4,392 (340) / 5,111 (350)` & 10K `8,318 / 4,810 / 7,753 rps`; `/api/status` `0.56 (1,718) / 0.63 (1,482) / 0.57 (1,586)`; `/` HTML `0.68 (1,328) / 1.78 (527) / 0.88 (904)`; Brotli 2.52 MB serial `(1.60 ms, 493.0 rps, 90 ms CPU) / (8.75, 90.6, 950) / (10.25, 70.5, 2,790)`, `c=8` `291.2 rps (699.9 MB/s, 70ms) / 156.7 (376.7, 530) / 119.6 (287.6, 1,540)`.
- WS: connect 1st `8.40 / 10.43 / 13.46`, warm `5.67 / 6.54 / 9.76`; `getDaemonStatus` ser `1.08 / 1.37 / 1.93`, `c=16` `2,104.9 (10.53 p95) / 1,486.4 (14.57) / 786.9 (24.67)`; `fetchAgents` ser `0.67 / 0.69 / 0.78`, `c=16` `4,860.9 / 4,294.4 / 3,722.7 rps`.
- Git & watch: `checkoutStatus` (500f/50m/10u) `14.03 / 30.54 / 24.69`; `checkoutDiff` (n=10; 1st) `46.23 (249.7) / 688.52 (705.6) / 490.36 (490.9)`; `checkoutCommit` `75.27 / 115.74 / 98.11`; `fs.watch` 1K-dir 10 s CPU `70 (0.7%) / 40 (0.4%) / 150 (1.5%)`, latency `52.61 / 52.85 / 52.49`.

**12-decade sweeps** (`python3 ../hexu-server/scripts/porffor-scale-report.py --input <compare.json> --porf-bin <paseo> --profile <profile.json> --out-html <report.html> --out-json <scale.json>`, `10⁰..10¹¹`, `M` measured / `P` projected / `N/A` runtime or host limit, byte-identical `--from-json`, all `R²_log >= 0.92`): `json_stringify` 1 B-100 MB Porffor `0.12 µs→229.3 ms` (436 MB/s, M=9 P=1 N/A=2, `R²=0.9514`) vs Node `0.14 µs→344.4 ms` (290 MB/s, M=9 P=0 N/A=3, `R²=0.99997`; 1.50× @ 100 MB; caps 512 MiB Node @ 1 GB, 2 GiB/4 GiB Porffor @ 10 GB); `fs_read_file_sync` 1 B-100 MB Porffor `8.0 µs→188.9 ms` (M=9 P=1 N/A=2, `R²=0.9204`) vs Node `11.2 µs→63.9 ms` (M=9 P=1 N/A=2, `R²=0.9994`; Porffor <=1 MB `0.52` vs `0.62`, Node >=10 MB `6.36` vs `12.30`, N/A >2 GiB); `http_operations` `/api/health c=8` 1-10K `tp8` `0.79→1,202.2 ms` (8,318 rps, M=5 P=7, `R²=0.9824`) vs Node `1.76→1,289.8` (7,753, M=5 P=7, `R²=0.9675`) vs `tp3` `1.12→2,078.8` (4,810, `R²=0.9900`); `git_file_counts` (`git status -z`, 1-10K) Porffor `4.69→22.03` (M=5 P=2 N/A=5, `R²=0.9871`) vs Node `5.89→22.33 ms` (M=5 P=2 N/A=5, `R²=0.9935`, N/A >=10M).

**Physical floor:** `--version` (`8.30-9.17 ms`, 169 sys, 0 `io_uring_setup`/`epoll_create1`, 1,193 minflt) vs minimal C `puts` w/ 12 `.so` libs (`libcrypto`/`ssl`/`uv`/`stdc++`/`brotli*`/`zstd`) `5.38 ms` (809 minflt; bare libc `2.07 ms`; remaining 2.9-3.8 ms needs `dlopen`/static); cold start (`1,133-1,237 ms`): spawn `+56`, worker init `~744` (24,409 minflt, 120.85 MB vs `tp3` 167.28/43,394), SQLite `~106`, listen `+915`, ready `+1,224` (`~309` 21 built-ins + terminal; >10% gains require splitting `paseo-worker` or changing readiness); `-O2` `zod/v4/{core,classic}` lifted `fetchAgents` `4,002→4,861`, `getDaemonStatus` `1,373→2,105 rps`; raw git ~30-35 ms (`status` 8.9, `diff HEAD` 14.9, `--cached` 6.1) vs warm `checkoutDiff` (1-file miss 54.6); `fs.watch` 50 ms debounce + ~2.6 ms. No >5-10% gains remain without architectural trade-offs.

## Paseo v0.22.4 on Porffor alpha 28

2026-12-24, 32-thread Linux x64, Node 26.15.1 on same patched source; mean 2 rounds `porffor-bench.py --runs 3 --requests 100 --idle-seconds 8` (5 KB HTML, 2.9 MB Brotli; <=40% variance; no workspace open, so folder polling was missed; `Node / -O2 / -O3`, CPU unless marked wall): `--version` `59/16/16`, `ls` `101/21/22`, `status` stop `222/38/38`, run `222/40/40`, start `4,150/690/740`, start wall `3,221/838/891`, stop wall `253/130/132 ms`, RSS `411/222/224 MB`, 8 s idle `30/75/80`, 100 HTML `40/60/65`, 100 Brotli `1,655/540/540 ms` (Node led idle + HTML).

Paseo repo open (2026-12-25, 1 run each, 20 s settle; `packages/app` removed for 693 dirs; CPU over ~20 s, request median/longest, file change reported): 693 dirs v0.22.4 `19.16 s`, `38/702 ms`, `1.4 s` vs Patch 13 `0.11 s`, `1.6/11 ms`, `1.0 s`; 1,063 dirs v0.22.4 `0.63 s` (timeout), `1.1/10 ms`, `7.5 s` vs Patch 13 `0.24 s`, `1.1/39 ms`, `1.2 s` vs Node `0.11 s`, `1.4/10 ms`, `1.3 s`.

### Three-hour soak

2026-12-25, `../hexu-server/scripts/porffor-soak.mjs` (1 run each, 10K agents, reqs / 2 s, 90 mock turns; `Node / v0.22.4 / Patch 13`): 0 fails; 5-min idle CPU `1.00/0.65` / `7.28/7.11` / `0.99/0.35 s`; total CPU `619 / 1,189 / 977 s` (native higher under steady load); last-hour list p50 `52 / 101 / 74 ms`; last-20-min RSS `399 / 266 / 313 MB`. Patch 13 live heap `65→87 MB` (mock provider retains events); 1 h `--no-turns` `63.6→63.7 MB` (RSS excludes swap).

CI [run 51597967634](https://github.com/maci0/hexu/actions/runs/51597967634) vs npm v0.22.4 (1 round each, `Node → Porffor`, CPU unless marked wall): `--version` `41→21`, `ls` `84→26`, `status` stop/run `172→36`/`199→38`, start `3,120→580`, start wall `2,282→746`, stop wall `222→134 ms`, RSS `499→243 MB`, idle `50→40`, 100 HTML `40→60`, 100 Brotli `1,080→340 ms`. `-O3` rejected (<=1% CLI ins, 1-5% on 5 benches, slightly larger). Sizes (`v0.20.1 -O0 → v0.22.4 -O2 -s`): CLI `121.6→34.9`, supervisor `14.3→7.0`, terminal `17.3→7.7`, speech `16.1→7.3`, worker `313.6→87.4 MB`.

**Build time:** Patch 12 replaced `porf_main.c`'s 56K-case switch (>11 CPU min regalloc) with a fn table (<2 min, <=1.6 GB/proc). First `-O2` worker 32 min (6 jobs); 1,387/2,176 unit rebuild 11 min; 1-unit terminal/speech ~20 s; JS builds protocol/relay once & 3 pkgs in parallel. v0.20.1 `-O0` CI: [porffor-research.md](../research/porffor-research.md#paseo-v0201-in-ci).

## Paseo v0.20.0

`-O0` v0.20.0 release vs `@getpaseo/cli@0.20.0` (Node `v24.22.3`), 4-CPU Xeon Platinum 8573C, isolated homes, no relay/speech, 2,833,594 B Brotli (`Node → Porffor`, CPU unless marked wall; CLI med 5, daemon med 3): `--version` `101→62`, `--help` `238→54`, `status` stop/run `1,903→6,055`/`2,300→5,016`, `ls` `212→93`, `workspace ls` `299→52`, `terminal ls` `275→50 ms`; start `18.48→14.12 s`, start wall `18.88→15.68 s`, stop wall `2.07→4.88 s`, 10 s idle `240→180 ms`, tree RSS `694→467 MB` (may double-count shared), 100 HTML `130→840 ms` (wall `1.13→6.87 ms`/req), 100 Brotli `3.35→2.45 s` (wall `13.50→19.68 ms`/req). Needed `NODE_PATH` (`tsx`); relocated built-ins failed, so startup and memory include different plugin work. Rerun: `python3 ../hexu-server/scripts/porffor-bench.py <paseo> <web-ui-dir>`.

## Paseo Bun performance port

Pin `545ba17be463d6617300a1d464e9273476ccc3b5` (Paseo Bun r26; shared catalog, Git, timeline/Find, web layout; Bun AOT/Tauri excluded; [benchmarks](https://github.com/maci0/paseo-bun/tree/235861f3e17502f7d082c5515403e21992aa6e75/benchmarks)). Node `v24.22.3` probes (legacy → opt): rank 1M chats p1 `2,066→568`, cursor `940→571 ms` CPU; wrap backward 1M Find `4,999→245` reqs (`576→621 ms` zero-latency wall); 1M-tab focus `11.31→0.0035 ms` wall. 100K worktrees streaming `176,000 KiB / 525 ms` vs buffered `190,000 / 360`; 10K-path Git patch `111 ms`. 1K execution SQLite lookups / 10K records (med 3, index off→on): Porffor `16.37 s → 110 ms`, Node `12.17 s → 67 ms`.

E2E Node (med 3, 2,860,112 B Brotli; `Stock → Merged`, CPU): start `14.78→13.11 s`, `status` stop/run `1.15→2.32`/`1.47→1.48 s`, 10 s idle `380→140 ms`, RSS `669→679 MB`, 100 Brotli `4.17→3.93 s`.

### Installed Porffor archive versus stock Node

GitHub Linux x64 (`-O0` build), med 5 ([artifacts](https://github.com/maci0/hexu/actions/runs/47859872088); `Stock Node → Merged Porffor`, CPU unless marked wall): `--version` `36→19`, `--help` `37→19`, `ls` `83→27`, `workspace ls` `83→26`, `terminal ls` `82→27 ms`; `status` stop/run `0.66→1.83`/`0.69→1.83 s`, start `4.07→5.16 s`, 10 s idle `40→80 ms`, RSS `745→432 MB`, 100 HTML `30→200`, 100 Brotli `2,880→640 ms` (wall `3.83→5.41 ms`/req).

## hexu Binary Wire v3 (TP3) & 2-stage PGO (`hexu-ui` + `tp3_native.node`)

2026-12-29, Linux (`perf_event_paranoid=1`) + macOS 27.3.1 arm64 (M4 Pro).

See the [network and wire protocol benchmarks](performance-network.md) for the JSON and TP3 comparison and the local transport test.

- **Batched SQLite WAL flush:** 200 entries in 1,466.9 µs in one transaction (7.33 µs per entry).
- **Linux x86-64 PGO (`../hexu-ui/scripts/build-hexu-ui-pgo.ts`, `bench-fast`, `perf stat hexu-ui --bench`; ins / cyc / eframe / 120-agent / slide µs/f):** `BASE-1` `61,786,629,488 / 39,590,683,256 / 68.77 / 167.08 / 283.38`; `PGO-1` `55,974,070,929 / 26,484,830,987 / 81.29 / 118.43 / 128.75`; `BASE-2` `61,811,920,216 / 31,481,081,200 / 70.57 / 118.37 / 382.53`; `PGO-2` `56,071,961,335 / 27,811,744,682 / 61.38 / 94.83 / 152.94`.
- **macOS M4 Pro PGO (7-run med, 925/925 `--bench-digest` sha256 `ad2c9e1a...`, Base → PGO µs/f):** default retained/eframe/HUD `68.15/65.95/23.34 → 59.71/58.08/19.19`; 120-agent/Kanban `98.36/136.78 → 87.00/117.44`; cache-bypassed timeline `114.62→102.57`; slide still/moving `132.94/142.41 → 114.73/124.44`; pooled theme `187.24→163.60`.
- **`tp3_native.node` PGO+ThinLTO (`../hexu-server/scripts/build-tp3-native.mjs`):** M4 Pro (`-mcpu=native`, 5 pairs, identical digests) `8,353.9→8,024.6 ms`; Linux Clang `-march=native` vs GCC `-O3` cyc `905.6/733.7→760.7/722.3M`, p50 `4.34/3.32→3.16/3.33 µs`. GCC PGO rejected (+1.8% ins, higher variance).

## Lightbox and palette prefetch

The image hover path runs for the one visible thumbnail under the pointer in chat or the board. The palette uses the highlighted result from its visible rows or keyboard selection. Each path waits for 50 ms on the same target. File reads and raster decoding use the existing image worker.

The lightbox cache keeps three textures of at most 4,194,304 pixels each (48 MiB total of RGBA texture data). It allows one decode in flight and accepts up to 8 MiB of encoded data per source. The palette reuses the tab prefetch engine's 100-entry history limit, 24-row preview window, eight-image cap and 32 cached batches.

The Linux work-count tests verify zero requests during sweeps shorter than 50 ms, one request for a settled highlight, zero duplicate work on a warm hit and eviction of the least recently used texture on the fourth insertion. They also check that the first frame draws the native-size texture once prefetch completes. Whole-frame timings and GPU upload cost were not measured.

## `hexu-ui` binary size reduction

Linux x86-64 plain `release` builds (Rust 1.101.0, LLVM 23.1.7, `panic = "unwind"`, `aws-lc-rs` post-quantum TLS, `egui = 3`, `.eh_frame` intact, PIE/ASLR/RELRO intact, all 35 Mermaid diagrams and `parity-svg` intact, `sctk-adwaita` intact). Baseline `0d7e546e` plain `release`: **`173,150,008` B (`165.13 MiB`)** (`-50%` target: `<= 86,575,004` B / `82.56 MiB`).

| Stage | Build settings / changes | File bytes (MiB) | Delta vs baseline | `.text` | `.rodata` | `.gcc_except_table` | `.eh_frame` | Symbols |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Baseline | `opt-level = 3`, ThinLTO, `cgu = 16`, `panic = "unwind"`, GNU `ld` | 173,150,008 (165.13) | n/a | 105.06 MB | 27.60 MB | 3.42 MB | 7.45 MB | 30.14 MB (`.symtab`+`.strtab`) |
| Stage 1 | `lto = "fat"`, `cgu = 1`, `panic = "abort"`, deps `"z"` + 20 hot deps `3` | 109,386,312 (104.32) | -36.8% | 60.54 MB | 26.55 MB | 0.01 MB | 4.81 MB | 12.59 MB (`.symtab`+`.strtab`) |
| Stage 2 | + `hexu-ui` `"z"`, lossless `rice128` PCM, LLD `--icf=safe` | 90,940,936 (86.73) | -47.5% | 44.99 MB | 21.30 MB | 0.01 MB | 5.61 MB | 13.98 MB (`.symtab`+`.strtab`) |
| Stage 3 | + `parts.webp`, zlib-9 bundles, `ring` TLS (drop `aws-lc-sys`/`ehttp`), `serde_json`/fonts/codecs `"z"` | 87,888,016 (83.82) | -49.2% | 43.91 MB | 19.38 MB | 0.01 MB | 5.61 MB | 14.02 MB (`.symtab`+`.strtab`) |
| Stage 4 | + drop `epaint_default_fonts`, `egui` `"z"`, `--remap-path-prefix` | 86,798,088 (82.78) | -49.9% | 43.65 MB | 18.44 MB | 0.01 MB | 5.63 MB | 14.11 MB (`.symtab`+`.strtab`) |
| PR unpacked | `panic = "unwind"`, `aws-lc-rs`, `egui = 3`, LLD `--icf=safe`, `--remap-path-prefix` | 96,168,208 (91.71) | -44.5% | 48.11 MB | 18.20 MB | 2.13 MB | 6.46 MB | 16.29 MB (`.symtab`+`.strtab`) |
| **PR packed** | **+ `../hexu-ui/scripts/hexu-ui-pack-symbols.ts` (`.hexu_ui_sym` zstd-19, strip `.symtab`/`.strtab`)** | **80,880,520 (77.13)** | **-53.3%** | **48.11 MB** | **18.20 MB** | **2.13 MB** | **6.46 MB** | **997,006 B (`.hexu_ui_sym`)** |

- **Compressed symbol table (`../hexu-ui/scripts/hexu-ui-pack-symbols.ts`, `hexu-ui/src/crash/symbols.rs`):** packs `87,299` demangled function symbols (`TPSYM1`, `10,874,012` B raw → `997,006` B zstd-19 non-ALLOC `.hexu_ui_sym`, saving `15,287,688` B on disk with `0` B mapped at startup). `crash/signals.rs` (`name_frames`) and `crash.rs` (`write_panic` via `signals::capture_own_frames()`) lazily decode `.hexu_ui_sym` using existing `ruzstd` (no new crate deps, no `addr2line` subprocess required; falls back to `addr2line` on unstripped builds). Wired into `../hexu-ui/scripts/hexu-ui-pgo.ts` on Linux.
- **Lossless asset compression** (all verified bit-exact / `visDiff: 0, alphaDiff: 0`):
  - 322 `.pcm` recordings (`src/sound/pcm_codec.rs`, `build.rs`): fixed predictor order 0..4 with cross-block state + 128-sample Rice coding (`11.91 MB → 6,770,747 B`, -43.2%; beats `flac -8` on a 40-file sample `1,180,771` vs `1,461,280 B`), lazily decoded via `OnceLock<Box<[u8]>>`.
  - `assets/vibe/parts.png` → lossless `parts.webp` (`653,210 → 234,126 B`, -64.2%).
  - Single-blob `zlib-9` via existing `flate2` (`zlib-rs`): `paseo-manager` (`714 KB → 106,879 B`), `icons/win2k` (`590 KB → 91,991 B`), `JetBrainsMonoNL` 4 TTFs (`845 KB → 416,134 B`), `prices/models.json` (`85 KB → 9,291 B`).
- **Removed redundant dependencies:** `epaint_default_fonts` (`Ubuntu-Light.ttf` `361,676 B` + `Hack-Regular.ttf` `309,408 B`; `hexu-ui` uses `InterVariable.ttf` + `JetBrainsMonoNL`; `winit = "0.30.13"` kept explicit so `sctk-adwaita` stays enabled). `aws-lc-rs`, `egui_extras/http`, and `ureq` default features remain intact (full post-quantum TLS `X25519MLKEM768`, zero overlap with `main.rs`/`media.rs`).
- **Notes and rejected variants:**
  - Non-alternating `hexu-ui --bench` (`µs/frame`, default eframe / 120-agent / Kanban / slide moving / theme moving): Stage 1 `75.74 / 104.64 / 90.75 / 146.51 / 179.11`, Stage 2 `61.35 / 78.37 / 70.75 / 91.97 / 127.04`, Stage 3 `57.44 / 76.05 / 66.36 / 82.35 / 116.69`, Stage 4 (`egui = "z"`) `103.09 / 145.69 / 122.10 / 180.19 / 218.53` (noisy shared host), PR packed (`egui = 3`, `panic = "unwind"`, `aws-lc-rs`) `57.55 / 74.42 / 83.27 / 101.35 / 140.41` (`egui empty floor: 1.86 µs/f`). Alternating quiet-host `release` p50/p95/p99 runs comparing `hexu-ui = "z"` vs `3` were not run here.
  - **Rejected:** `panic = "abort"` (breaks worker-thread panic isolation and `early.rs` fallback); switching `rustls` from `aws-lc-rs` to `ring` (drops post-quantum key exchange); `-Csymbol-mangling-version=legacy` (requires `-Z unstable-options`); disabling `merman` `native-compact` (`hexu-ui` uses `NativeCompact` by default); `--icf=all` (only `0.07 MB` byte-duplicate `.text` remained after `--icf=safe`); `hybrid512` LPC audio (only `-0.22 MB` vs `rice128`); stripping symbols without `.hexu_ui_sym` / dropping `.eh_frame` (breaks `crash.rs` / `addr2line`); `pie = false` / `relro = false` (weakens security).
- **Checks:** `77 passed, 0 failed` (`win2k`, `mono_font`, `statistics::prices`, `manager::bundle`, `icon_atlas`, `sound`, `arena::fight::audio`, `crash::signals::tests::the_lines_of_a_signal_become_a_log`, debug on `c73befb6`); `27 passed, 0 failed` (`crash::`, release on `c73befb6`, including `a_panic_leaves_a_log_and_the_app_goes_on` and `crash::symbols::*`); `.hexu_ui_sym` binary-search round-trip matched `10/10` sampled `hexu_ui::` symbols from unpacked `nm`; `X11+Vulkan`, `X11+Glow`, `Wayland+Vulkan`, and `Wayland+Glow` launches exited `0` on the `80,880,520` B packed binary; Windows and macOS not tested.

## Non-UI binaries, AOT plugins, and WebAssembly size reduction

Linux x86-64 release builds measured against `origin/main` (`a4c338fe`, post-#373; Rust 1.101.0, Clang 23.1.7, LLD 23.1.7, Zig 0.17.1, Binaryen `wasm-opt` 134, `wasm-bindgen` 0.2.130). Portable builds keep baseline target CPUs (`-mcpu=baseline` / no `-march=native`).

| Target | Baseline bytes (MiB) | After bytes (MiB) | Delta |
| --- | ---: | ---: | ---: |
| `hexu-linux-x64` (`hexu-cli`) | 7,039,008 (6.71) | 3,449,472 (3.29) | -51.0% |
| `hexud` single launcher stub (`hexu-server`) | 586,952 (0.56) | 494,296 (0.47) | -15.8% |
| `hexud` (Porffor CLI) | 49,780,264 (47.47) | 43,238,392 (41.24) | -13.1% |
| `paseo-daemon` (Porffor supervisor) | 11,209,816 (10.69) | 10,741,976 (10.24) | -4.2% |
| `paseo-worker` (Porffor daemon worker) | 103,114,072 (98.34) | 90,011,768 (85.84) | -12.7% |
| `paseo-terminal-worker` | 13,437,784 (12.82) | 10,932,072 (10.43) | -18.6% |
| `paseo-speech-worker` | 46,376,912 (44.23) | 45,221,200 (43.13) | -2.5% |
| `paseo-transcribe` | 2,119,472 (2.02) | 142,040 (0.14) | -93.3% |
| `plugin-runtime/paseo-plugin-compiler` | 41,530,488 (39.61) | 31,284,280 (29.84) | -24.7% |
| `plugin-runtime/porf` | 10,207,848 (9.74) | 7,351,544 (7.01) | -28.0% |
| 8 bundled AOT plugin `.so`s (total) | 35,386,792 (33.75) | 10,531,264 (10.04) | -70.2% |
| `tp3_native.node` (portable, non-PGO) | 50,104 (0.05) | 36,672 (0.03) | -26.8% |
| `tp3_native.node` (portable, PGO+ThinLTO) | 54,408 (0.05) | 37,888 (0.04) | -30.4% |
| **Native binaries + AOT plugins total** (non-PGO `tp3`) | **320,839,512 (305.97)** | **253,434,976 (241.69)** | **-21.0%** |
| `hexu_ui_web_bg.wasm` (raw) | 55,532,069 (52.96) | 38,635,420 (36.85) | -30.4% |
| `hexu_ui_web_bg.wasm` (gzip-9) | 24,295,426 (23.17) | 19,175,159 (18.29) | -21.1% |

Per-plugin AOT `.so` breakdown (`../hexu-server/scripts/precompile-bundled-plugins.ts` portable x86-64 `glibc 2.28`): `cua-driver` `3,861,952 → 1,155,008` B (-70.1%), `paseo-alias` `4,133,408 → 1,227,680` B (-70.3%), `paseo-cleanup` `3,965,976 → 1,181,784` B (-70.2%), `paseo-daybreak` `3,696,856 → 1,104,776` B (-70.1%), `paseo-manager` `3,540,664 → 1,057,112` B (-70.1%), `paseo-subscriptions` `7,631,672 → 2,255,336` B (-70.4%), `paseo-yolo` `4,221,680 → 1,250,360` B (-70.4%), `sortie` `4,334,584 → 1,299,208` B (-70.0%).

- **`hexu` CLI (`hexu-cli/`) and `hexu-server`:** `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `strip = "debuginfo"` (keeps symbol names for `crash.rs` backtraces), deduplicated `base64` (`0.22` → `0.23`), deflate-compressed `commands.json` (`92,776` B) via existing `flate2`, and replaced 15 ASCII regex checks with small direct helpers to drop `regex`, `regex-automata`, `regex-syntax`, and `aho-corasick`. `hexu-server` adds `opt-level = "z"` and `lto = "fat"`.
- **Porffor binaries, static libs, `paseo-speech-worker`, and `paseo-transcribe`:**
  - `../hexu-ui/scripts/zig-cc.sh` forwards `-Xclang -Oz` whenever Zig 0.17.1 compiles C/C++ with `-Oz` (Zig's C driver otherwise downgrades `-Oz` to `-cc1 -Os`), and preserves `-fuse-ld=*` when `ZIG_TARGET` is unset so `paseo-speech-worker` links with LLD + `--icf=safe`.
  - `porffor/patches/39-compiler-size-flags.patch` enables `-fvisibility=hidden` on non-debug Linux builds, adds `-Wl,--icf=safe` when linking with host LLD, and compiles cold units (`porf_thunks`, `ws-outbound`, `messages.ts`, `packages/protocol`, `highlight`, `acp-internal`, `xterm`, `agent_providers`, `plugins`, and `node_modules` except `zod/v4/{core,classic}`) at `-Oz` while keeping hot runtime/server/`zod/v4/{core,classic}` units at `-O2`.
  - `../hexu-server/scripts/static-libs.sh` and `Makefile` compile static C libraries and `libporf-linked.a` with `-fno-unwind-tables -fno-asynchronous-unwind-tables -fno-ident` (including OpenSSL `./Configure`), strip `paseo-transcribe` with `-Oz -fno-exceptions -fno-rtti -fno-unwind-tables -fno-asynchronous-unwind-tables -ffunction-sections -fdata-sections -fvisibility=hidden -g0 -s -Wl,--gc-sections`, and enable `--compress-data` on `paseo-terminal-worker`, `paseo-speech-worker`, `paseo-plugin-compiler`, and `porf`. About `35 MiB` of `paseo-speech-worker` remains in prebuilt upstream `sherpa-onnx`/`onnxruntime` static archives built without `-ffunction-sections` or `SHT_LLVM_ADDRSIG`.
- **Bundled AOT plugin `.so`s (`../hexu-server/scripts/build-porffor-plugin-so.mjs`):** compile at `-Oz` (`-Xclang -Oz` on portable Zig builds) instead of `-O0`, enable Porffor `--compress-data`, strip unwind tables/ident/symbols, and use `-Wl,--hash-style=gnu` (plus host LLD `--icf=safe` on non-portable builds).
- **`tp3_native.node` (`../hexu-server/scripts/build-tp3-native.mjs`):** keeps `-O3` and PGO+ThinLTO, adding `-fvisibility=hidden`, `-ffunction-sections`, `-fdata-sections`, `-fno-ident`, `-fno-unwind-tables`, `-fno-asynchronous-unwind-tables`, `-Wl,--gc-sections`, `-Wl,--as-needed`, `-s` (`-Wl,-dead_strip -Wl,-x` on macOS), and auto-detected LLD `-Wl,--icf=safe -Wl,--hash-style=gnu` on final Linux links.
- **`hexu-ui-web` WASM (`hexu-ui/Cargo.toml`, `hexu-ui/web/build.ts`, `hexu-ui/src/manager/bundle.rs`):** switches `[profile.wasm-release]` to `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1` (inheriting `opt-level = 3` on frame-hot UI crates), switches `wasm-opt` from `-O3` to `-Oz`, gates `egui/default_fonts` dev-dependency to `not(target_arch = "wasm32")` so `[[example]] hexu_ui_web` drops `epaint_default_fonts`, and omits desktop-only `manager.zlib` on `wasm32`.
- **Rejected variants:**
  - `--compress-data` on `hexud` CLI: saved `4.28 MB` on disk (`49.78 → 45.50 MB` before `-Xclang -Oz`) but raised median `hexud --version` wall time from `4.02 ms` to `11.25 ms` (upfront LZ4 decode vs demand-paged startup). Kept uncompressed (`43.24 MB` with `-Xclang -Oz`, `4.81 ms` median).
  - `-fomit-frame-pointer` on Zig x86-64 `-Oz`: increased `ws-outbound.aot-0` `.text` from `349,981` B to `353,987` B (`+4.0 KiB`) due to `rsp` SIB-byte encoding overhead.
  - `wasm-opt -Oz --converge` on `hexu_ui_web_bg.wasm`: saved only `25,924` B (`38,635,420 → 38,609,496` B) for `+49 s` of build time.
  - `-Wl,--icf=safe` on `zig cc` links: Zig 0.17.1 rejects `--icf` in its linker argument parser.
- **Checks (Linux x86-64; Windows and macOS unchecked):**
  - `cargo test --manifest-path ../hexu-cli/Cargo.toml --locked -- --test-threads=1`: `92 passed, 0 failed` (`37` unit, `29` `cli`, `9` `rollback`, `17` `transport`); `make hexu-check`: passed.
  - `cargo test --manifest-path ../hexu-server/Cargo.toml --locked`: `7 passed, 0 failed`.
  - `make porffor-plugin-error-check`: passed (`errors`, `actions`, `hexu-ui-notes`, `dsh-notes`, `paseo-notes`); all 8 portable `.so`s passed `ldd -r` (zero undefined symbols) and `objdump -T` `GLIBC <= 2.28`; `bun test scripts/precompile-bundled-plugins.test.ts scripts/bundled-plugins.test.ts`: `10 passed, 0 failed`.
  - `make porffor-smoke` subset (13 checks: `regexp`, `event-loop-delay`, `signal`, `async-return`, `call-return-type`, `sqlite`, `web-stream`, `stdio`, `fs-watch`, `readline`, `child-process`, `generator-gc`, `node-parity`) and `porffor-pty-check`: passed.
  - `node ../hexu-server/scripts/build-tp3-native.mjs --portable`: PGO training workload (LZ4 block/stream, memfd SHM ring, eventfd/watcher, terminal frame encoder, zstd dict) passed.
  - `cargo check --manifest-path ../hexu-ui/Cargo.toml --locked` and `make -C ../hexu-ui web-check` (`15 passed, 0 failed, 1 ignored`): passed.

## High Contrast and E-ink themes

Linux Sortie VM (4 vCPU, `llvmpipe`), `release` with `bench`, `--bench-render`, 240 frames a run, 6 rounds that rotate the order of the four. CPU time of the UI thread per frame without the render pass, in µs: median of the runs (lowest..highest).

| Scene | Build, theme | p50 | p95 | p99 |
| --- | --- | ---: | ---: | ---: |
| Conversation | `99097c60`, Dark | 646 (530..821) | 1,114 (919..1,594) | 1,355 (1,144..3,273) |
| Conversation | new, Dark | 625 (569..697) | 1,065 (996..1,140) | 1,333 (1,176..1,393) |
| Conversation | new, High Contrast Dark | 657 (590..798) | 1,216 (1,083..1,854) | 1,461 (1,406..4,120) |
| Conversation | new, E-ink | 609 (447..963) | 1,097 (738..2,396) | 2,180 (978..5,888) |
| Settings | `99097c60`, Dark | 530 (413..665) | 1,450 (1,330..1,688) | 1,819 (1,667..2,050) |
| Settings | new, Dark | 502 (438..606) | 1,289 (1,176..1,513) | 1,644 (1,582..1,959) |
| Settings | new, High Contrast Dark | 545 (436..752) | 1,376 (1,102..1,803) | 1,752 (1,633..2,009) |
| Settings | new, E-ink | 448 (398..620) | 1,244 (1,058..1,453) | 1,565 (1,400..1,980) |

The runs overlap, so no difference is shown. p95 is over 1 ms on this VM in every row, `99097c60` included. Instructions, cycles, real GPU time, Windows and macOS were not measured.
