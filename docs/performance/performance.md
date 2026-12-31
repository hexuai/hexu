# Performance

[Benchmark reports](#performance-document-set) hold comparisons and raw data; [measurement log](#measurement-log) indexes changes, conditions, and rejections.

[Docs](../README.md) · [Desktop](performance-tpui.md) · [Daemon](performance-runtime.md) · [Benchmarks](benchmarks/)

## Performance Document Set

HTML files are interactive local reports; JSON files hold raw data.

- [TPUI frame budgets, scaling, flamegraphs](performance-tpui.md): retained GPU panels, `N=1..100K`, Find, Markdown, skills ([report](benchmarks/tpui-perf.html), [JSON](benchmarks/tpui-perf.json), [render frames JSON](benchmarks/tpui-render-frames.json), [interactions JSON](benchmarks/tpui-interactions.json), [occlusion JSON](benchmarks/tpui-render-occlusion.json), [sub-1 ms & tabs JSON](benchmarks/tpui-sub1ms-and-tabs.json), [perf log tables JSON](benchmarks/tpui-perf-log-tables.json), [flamegraphs](performance-tpui.md#interactive-flamegraph-and-regression-index))
- [Native Porffor runtime & subsystems](performance-runtime.md): vs Node, patches 24-26, PTY, `node:sqlite`, `native/xterm` ([flamegraph](benchmarks/porffor-flamegraph.html), [primitive sweep](benchmarks/porffor-primitive-sweep.html), [PTY JSON](benchmarks/porffor-pty-bench.json))
- [Desktop pickers & web turn timing](../research/picker-performance.md) ([report](benchmarks/tpui-pickers.html), [desktop check](benchmarks/tpui-desktop-check.html), [profiles](benchmarks/picker-profiles/))
- [SQLite 3.55.0 vs libSQL vs Turso 0.8.4](../research/turso-vs-sqlite.md) ([report](benchmarks/turso-vs-sqlite.html), [JSON](benchmarks/turso-vs-sqlite.json))
- [Transcription benchmark](../research/transcription-benchmark.md) ([script](../../scripts/stt-benchmark-lab.ts))

`bun scripts/perf-charts.ts` redraws SVGs from JSON: [frame time](../images/charts/perf-tpui-frametime.svg), [scaling](../images/charts/perf-tpui-scaling.svg), [speedups](../images/charts/perf-tpui-speedups.svg), [runtime](../images/charts/perf-runtime-comparison.svg), [TPUI flamegraphs](../images/charts/perf-flamegraph-tpui.svg), [Porffor flamegraph](../images/charts/perf-flamegraph-porffor.svg), [speech & storage](../images/charts/perf-speech-and-storage.svg); README charts ([light](../images/charts/perf-readme-light.svg), [dark](../images/charts/perf-readme-dark.svg)) use [performance-tpui.md](performance-tpui.md) medians.

## UI interaction benchmark

[interactions.rs](../../native/tpui/src/bench/interactions.rs) replays 1280×820 pointer/keyboard input against a synthetic daemon, asserting sidebar, Explorer, lightbox, palette, and view-tour destinations across multiple workspaces/tabs, history with 2 PNG previews, file tree, diffs, Board posts, schedules, Spydr runs, processes, and agent graph.

Build/run from repo root with fresh state dir and fixed adapter, CPU affinity, and rounds:

```sh
cargo build --manifest-path native/tpui/Cargo.toml --locked --release --features bench
bench_home=$(mktemp -d)
XDG_CONFIG_HOME="$bench_home/config" XDG_STATE_HOME="$bench_home/state" \
  XDG_CACHE_HOME="$bench_home/cache" PASEO_HOME="$bench_home/paseo" TPUI_FRAMES=120 \
  native/tpui/target/release/tpui --bench-interactions --bench-json > interactions.json
```

Table → stderr; `--bench-json` → JSON summary + samples on stdout; `TPUI_FRAMES` (default 120) sets rounds. Rehearsal discovers controls via a11y bounds; each round starts fresh and alternates cold/hover order.
- CPU frame time = input → submit (JSON adds calling-thread CPU); Linux perf counts calling-thread ins/cycles; allocs are process-wide (may include workers).
- GPU time = render pass only (readback/waits outside CPU). Unsupported counters print `n/a` / `null`.
- Tour transitions include press, release, and next frame (`tour.overall` pools all); report p50/p95/p99 + max CPU; ins/cycles/allocs are per-frame medians.
- Tab samples start with timeline + attachment bytes loaded; inline Markdown image arrives via synthetic daemon. Hover advances clock to 50 ms prefetch deadline, replays response, and waits for both previews before click; cold replays after first paint. Counts raster jobs, mock image requests through first paint, ready dims, and summed abs row-height delta (first → settled); worker waits excluded.
- Compare 2 release builds in alternating ABABAB order, keeping raw JSON; check spread before claiming speedups.

### Linux release baseline

3 release runs, Linux, Rust 1.101.0, Ryzen 9 9950X, RX 7900 XTX (RADV NAVI31, Mesa 26.3.3-arch3.1), 120 rounds pinned to CPUs 2,5,10,8. Triples = p50/p95/p99. `776edd74` (on `main` `0280e784`). Cells = 3-run medians except CPU max (worst across runs). GPU = render pass. Windows/macOS unchecked.

Full 44-row table in [tpui-interactions.json](benchmarks/tpui-interactions.json).

Pooled 3-run image counts/deltas:

| First paint | Dimensions ready, min | Image requests, max | Decodes queued, max | Row height delta, p50/p95/p99/max pt |
| --- | ---: | ---: | ---: | ---: |
| `tab.cold.first_paint` | 0/2 | 1 | 1 | 80.0/80.0/108.0/108.0 |
| `tab.hover.first_paint` | 2/2 | 0 | 0 | 0.0/0.0/0.0/0.0 |

Shared-host tour CPU p50: 2,484 / 1,031 / 981 µs; median calling-thread CPU p50/p95/p99: 960/5,190/8,973 µs. Image counts and 0 prefetched delta hold across all 360 pairs.

From `native/tpui`: `cargo test --locked -j 16 --features bench -- bench tab_prefetch` → 16 passed, 0 failed, 2 ignored, 2,605 filtered; bypassing hover prefetch trips first-frame image readiness.

### Interaction costs with targeted invalidation

First 120-round run (`6a9698b7` + fixture fix `1b2857f7`, echoing the Explorer request ID missing from both halves of the fixture, which kept the merged revision from compiling with `bench`; both builds use identical inputs and assertions matching `400dea10`) ranked highest p50: hover first paint (2,863 µs), cold first paint (2,598), palette jump (2,578), file content (2,384), palette open (2,230), highlight (2,165), schedule content (1,864). Largest tour p95 tails: Graph→Settings (12,726 µs) and Spydr→Resources (8,683 µs); their pointer-up frames took 26.69M and 19.44M ins at p50. Fixture: 12 workspaces, 32 history items/chat before previews, 2 images, 80 Rust lines, 12 schedules, 36 procs, 8 Spydr runs.

- File/Explorer/image/schedule replies mark only consumers; obsolete file replies skip panes; primary press right of sidebar reuses clean sidebar once before rail/page dispatch (releases/retries repaint); palette accepts empty modifier events.
- Clipped theme cards keep widget/layout; drag readers share press snapshot; view compare borrows selection.
- Graph worker samples grain/eddies once/point across six 680×512 maps + small discs and stops atlas generation on view drop (switching away keeps worker; repeated teardown magnifies gain).

Command: `/usr/bin/time -v taskset -c 2,5,10,8 "$binary" --bench-interactions --bench-json`. A = `1b2857f7`, B = `f311515d` (later commits: tests/docs only), Rust 1.101.0, same Linux RX 7900 XTX host, no `libghostty-vt`, 6 alternating ABABAB runs with fresh homes, 120 rounds/run. Triples = p50/p95/p99 µs (A→B 3-run medians; max = worst frame; p50 Δ unrounded; ins/cycles = user calling thread; allocs = process).

**No transition hit 99% latency cut.** Lower on B: 4/44 p50, 4/44 p95, 11/44 p99. Only `tab.hover.prepare` separated across all 3 runs at every percentile (-56.8% p50, -71.1% ins, -58.2% cyc, -72.8% allocs). `explorer.expand`, `tour.conversation_to_split`, `tour.resources_to_graph` had lower p50 with overlapping ranges. Other 40 rows had higher p50 (hover/cold first paint +12.1%/+13.8% despite -7.0%/-7.8% ins; palette jump +32.8% on flat ins; tour p99 +27.1%); 1-min host load 23–40, nice -4 → no general speedup claim.

All 360 hover samples/build: 2/2 dims ready, 0 reqs/decodes, 0.0 pt delta. Cold: min 0/2 ready, max 1 req/decode, p50/p95/p99/max height delta 80/108/108/108 pt.

Full 44-row table in [tpui-interactions.json](benchmarks/tpui-interactions.json).

<details>
<summary>Run spread and calling-thread CPU time</summary>

Each CPU p50 column lists the three runs in order. Tail deltas use whole-frame CPU time. Thread triples exclude time off CPU.

Full 44-row table in [tpui-interactions.json](benchmarks/tpui-interactions.json).

</details>

Total process times include workers and untimed setup. Peak RSS is in KiB.

Full 6-row table in [tpui-interactions.json](benchmarks/tpui-interactions.json).

No new workers or cross-frame caches. 12-round `perf record -e cycles:u -F 1999`: `paseo-graph` took 65.99% of 39.21B cycles (A) → 23.06% of 23.66B (B); image previews 0.37% → 0.73%; grammar 0.18% → 0.36% (different host loads; identifies off-UI worker cost).

Direct painting (`TPUI_PANES=0`, 2 alternating 12-round B trials) raised `tab.hover.prepare` ins `818,024→2,600,264` (allocs `543→1,413`) and `817,934→2,597,684` (`526→1,399`), tour p50 ins `2.65/2.66M→2.94M`; wall too noisy.

<details>
<summary>Excluded comparison under shifting host load</summary>

Initial run switched A normal → B idle (aborted). Full normal-priority ABABAB ran as 1-min load fell 72→23: all 44 CPU medians dropped but every A/B p50 range overlapped (e.g. palette jump A `6,905/6,449/1,664` vs B `6,611/2,067/2,953 µs`, ins +0.1%). Not valid for speedups.

Full 44-row table in [tpui-interactions.json](benchmarks/tpui-interactions.json).

Total process times include workers and untimed setup. Peak RSS is in KiB.

Full 6-row table in [tpui-interactions.json](benchmarks/tpui-interactions.json).

</details>

`--bench-digest` (same config path): 1,363 identical lines (SHA-256 `2c578a7c100d251ceab16108095e32a6e63704b208192dcdc0818635a9a43c8a`). Xvfb 1440×960 (motion/HUD off, disconnected): byte-identical kept/fresh PNGs at all 4 settled stops and across builds; press test compares input-frame shapes:

```sh
TPUI_SCRIPT='warm=1,point.0.92.0.15=0.7,shot=6,view.Schedules=1,shot=6,view.Settings=1,shot=6,notch.0.65.0.66=1.3,shot=6' \
  TPUI_SHOTS="$shots" "$binary" --url ws://127.0.0.1:49328/ws --no-builtin-plugins
```

Linux `cargo test --locked --features bench` (`native/tpui`, `ionice -c 2 -n 4`): 2,641 passed, 2 failed (also on A: palette scroll 4 vs 11 pt overhang; refreshing subscriptions spinner motion), 12 ignored; without starting I/O priority, priority-restoration test also failed on A/B. Windows/macOS unchecked.

64 focused tests passed parallel+serial (0 failed/ignored, 2,591 filtered); test-only barrier fixes viewport/revision prefetch worker race. 7 planted faults failed their checks (disable sidebar reuse, reject empty palette modifiers, invalidate all panes, deep-clone drag snapshot, paint clipped labels, ignore graph cancel, perturb shared grain):

```sh
cargo test --locked --features bench -- bench::interactions pane::tests tab_prefetch \
  drag_readers_share preview_and_schedule_replies an_abandoned_graph shared_surface_samples clipped_theme_cards
```

## Measurement log

Use the links in each row to compare changes to the same part of the system.

| Area | Measurements |
| --- | --- |
| Desktop scaling | [Tab groups, agent trees and Find](#tab-groups-agent-trees-and-find) · [Tab drawing and agent lists](#tab-drawing-and-agent-lists) · [Tabs and agent indexes](#large-tab-sets-and-agent-indexes) · [History, tables, workspace switches and socket reads](#long-conversations-and-workspace-switches) · [Agent trees, Find, tool output, boards, terminal cells and diffs](#desktop-scaling-on-large-inputs) |
| Frame costs | [Cold start](#tpui-cold-start) · [Sub-1 ms Zen, Find, Settings, Platinum and Agent Graph](#sub-1-ms-zen-find-settings-platinum-and-agent-graph-frames) · [UI interactions](#ui-interaction-benchmark) · [Render pipeline & occlusion](#render-pipeline-and-occlusion) · [Full frames](#full-frames-by-screen) · [Sampling](#frame-statistics-sampling) · [VSync](#drawing-without-vsync) · [Partial redraws](#drawing-only-what-changed) · [120 Hz motion](#motion-and-interactions-at-120-hz) · [Zen mode transition](#zen-mode-transition) · [Render thread](#tpui-frame-time-with-a-thread-that-draws) · [Retained panels](#tpui-frame-time-after-64fff24) |
| Navigation | [Spydr](#spydr-run-counts-and-activity) · [Sidebar](#sidebar-with-one-row-projects-and-bundles) · [Tab switching](#tpui-tab-switches-on-a-loaded-host) · [Closing browser tabs](#closing-a-browser-tab) · [Find and streaming](#tpui-find-and-streamed-markdown) · [Plugin list](#settings-plugin-list) |
| Diagnostics | [Process sampler](#process-sampler) · [Manager resource history](#manager-resource-history) · [Disk tab](#disk-tab-of-the-explorer) · [Statistics](#favorites-in-the-statistics) · [Crash logs](#crash-logs-and-bug-reports) |
| Computer Use | [CUA desktop streaming and input](#cua-desktop-streaming-and-input) |
| Manager | [Spoken commands](#spoken-manager-commands) |
| Ambient views | [Graph labels](#agent-graph-label-placement) · [Graph drawing](#agent-graph-drawing) · [Vibe sky](#sky-of-vibe-mode) · [Spoken words](#spoken-words-in-vibe-mode) |
| Terminal | [Painting](#painting-a-full-terminal) · [Readiness](#native-terminal-readiness) · [Wire codec](#porffor-patches-2426-and-the-terminal-codec) |
| Runtime and builds | [Large heaps](#daemon-latency-with-a-large-heap) · [Static Linux binaries](#static-linux-programs) · [Profile-guided build](#profile-guided-build) · [TP3 and PGO](#turbopaseo-binary-wire-v3-tp3--2-stage-pgo-tpui--tp3_nativenode) · [Repository-wide changes](#full-repository-optimization-pass-8dd4e99--b4a6358) |
| Earlier comparisons | [v0.22.4-8](#paseo-v0224-8) · [Alpha 28](#paseo-v0224-on-porffor-alpha-28) · [v0.20.0](#paseo-v0200) · [Paseo Bun](#paseo-bun-performance-port) |

Default host (2026-12-28..30): shared Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`), Radeon RX 7900; "load" = host load avg; `M` = million instructions.

## CUA desktop streaming and input

Three-tier zero-network transport (falls back to `capture_preview` + JSON `send_input` on older daemons):

0. **Linux zero-copy GPU DMA-BUF (`plugins/cua-driver/server/container.ts`, `native/tpui/src/{main,cua/shm}.rs`):** Hosts with `/dev/dri` pass `--device /dev/dri`; `tpui` enables `VULKAN_EXTERNAL_MEMORY_DMA_BUF` when supported (Windows: `VULKAN_EXTERNAL_MEMORY_WIN32` when available). `ShmConnection` listens on optional `dmabufSockPath`, hot-swapping `ShmGpuSurface::from_dmabuf_fd`/`import_dmabuf_texture` when single-plane VRAM DMA-BUFs arrive via `SCM_RIGHTS` + `wgpu-hal` `texture_from_dmabuf_fd` (`VK_KHR_external_memory_fd`, `VK_EXT_external_memory_dma_buf`, `VK_EXT_image_drm_format_modifier`) — zero CPU `memcpy`/DDR5/PCIe copy, 120–1,880+ FPS 8K (`7680x4320`).
1. **Unix zero-copy POSIX SHM (`plugins/cua-driver/server/shm-bridge.ts`, `native/tpui/src/cua/shm.rs`):** Linux/Unix (incl. macOS `#[cfg(unix)]` `mmap` → Metal `Bgra8Unorm`) bind-mounts a host-owned `0700` dir (`$XDG_RUNTIME_DIR/paseo-cua-shm` or `/dev/shm/paseo-cua-shm-$UID`) at `/run/paseo-cua-shm:rw`. With `musl-gcc` on Linux, `ShmBridgeManager` caches a ~105 KB static raw-X11 C bridge (`-static -O3 -pthread`; fallback: v2 Python `ctypes`) speaking MIT-SHM 1.2 (`AttachFd` + 32-deep pipelined `ShmGetImage`), `DAMAGE`, `XFIXES`, `XRandR` (`RRScreenChangeNotify`), and `XTEST` over `/tmp/.X11-unix/X1`; disables `xfwm4` SW compositing without `/dev/dri`; writes dirty `Bgra8Unorm` rects to a 64-slot seqlock ring (32 MB L3 circular arena); dedicated `pthread` input thread on its own X11 socket drains lock-free SPSC ring (`in_head`/`in_tail`, gated by `control_allowed`) with 500 us adaptive `pause` spin before Linux `FUTEX_WAIT` (`bridge_sleeping = 2`). Host `ShmConnection` uploads dirty slices via `Queue::write_texture` into persistent `Bgra8Unorm` (zero swizzle/BindGroup churn), tracks `live_dimensions()`, skips wakes while active (`consumer_sleeping`), wakes via `SYS_futex(FUTEX_WAKE)` (`in.sock` fallback on Python/non-Linux), and touches a 1×1 sentinel `set_partial` before `render_cache::try_replay` (no pane invalidation).
2. **Binary VNC fallback & low-latency input (`plugins/cua-driver/server/vnc-stream.ts`, `native/tpui/src/{cua/vnc,ui/cua,main}.rs`):** Remote/Windows/non-SHM streams raw RFB 3.8 over binary plugin subscriptions (`0x20`) + pipelined `desktop_wire` RPCs (`0x22`) via container exec stdio (no TCP; local uses `tp3_shm`). Rust decoder handles `CopyRect`, `Tight` (`libjpeg-turbo`→`zune-jpeg` SIMD + fill/palette/zlib), `ZRLE` (`zlib-rs`), `Raw`, `ContinuousUpdates` (`-313`), `Fence` (`-312`), `DesktopSize` (`-223`), `Cursor` (`-239`) into coalescing dirty-rect mailbox (`TextureHandle::set_partial`). Cross-platform `raw_input_hook` (`ui::cua::forward_raw_input_early`) forwards hover `PointerMoved` pre-layout; `sync_surface_config` sets `desired_maximum_frame_latency = Some(1)` while controlling; remote cursor paints on foreground layer (incl. `try_replay`) without repainting `Pane::Explorer`/`Conversation`.

2026-12-30, isolated `docker.io/trycua/xfce-cua:latest` (`1280x900` & `7680x4320`, `Xtigervnc 1.12.0` / `libgbm.so.1` on `/dev/dri/renderD128`), default host, `--locked -- --ignored` (`live_8k_120fps_dmabuf_wgpu_end_to_end`, `live_shm_1000fps_wgpu_end_to_end`, `live_tigervnc_end_to_end`):
- **Baseline (`docker exec` `ffmpeg -f x11grab -frames:v 1` + `base64` + SHA-256, 5 s):** `10.09` FPS (`99.0` p50 / `102.3` ms p99), `80.2%` container CPU (idle), `0.42 MB/s`; serialized JSON `send_input`, `250 ms` open settle, `pane::scrub` per move.
- **GPU DMA-BUF 8K (`7680x4320`, `132.7 MB/f`, `libgbm` → `SCM_RIGHTS` → `wgpu` quad pass + wait, 3 s):** `1,887.7` FPS (`5,664` f, `250.5 GB/s`, `499.1` p50 / `686.9 us` p95, `0` CPU B copied).
- **MIT-SHM 1.2 static C → `wgpu` `Bgra8Unorm` (unthrottled, 3 s, 32 MB L3):**
  - `32x32` (`1,024 px/f`): `211,814.6–279,390.2` FPS (`635k–838k` f, bridge `245k–360k`), `write_texture` `2.5–2.8` p50 / `3.5–3.9 us` p95.
  - `64x64` (`4,116 px/f`): `96,592.6` FPS (`289,782` f, `397.6 Mpix/s` = `1.59 GB/s`, bridge `97,015.5`), `write_texture` `3.7` p50 / `7.5 us` p95.
  - `200x400` / `640x480` / `1280x900` (Python v1 on `xfce-cua`): `16,728.3` FPS med (`1,438 Mpix/s` = `5.75 GB/s`, `31.0 us` p50) / `4,214.5` (`8.53 GB/s`, `189.2 us` p50) / `1,865.5` (`8.11 GB/s`, `398.3 us` p50).
- **MIT-SHM 1.2 static C at 8K (`7680x4320`, `132.7 MB/f`, SW `Xtigervnc :2`, 2 s):** `32x32` `400,324.0` FPS (`1.8 us` p50), `64x64` `255,187.2` (`3.0 us` p50, `4.18 GB/s`), `200x400` `24,168.7` (`31.2 us` p50, `7.73 GB/s`), `1920x1080` `418.0` (`954.8 us` p50), full 8K `36.9` FPS (`22.48 ms` p50, `4.90 GB/s`, bounded by 1-thread DDR5 `100.7` FPS / `13.36 GB/s` and `Xtigervnc` `ShmGetImage` `28.9` FPS).
- **MIT-SHM 1.2 CPU:** v3 C bridge idle `0.33%` (`-99.6%`; v2 `1.08%`); 60 FPS UI anim `59.4` FPS @ `3.74%` incl. generator (`-95.3%`).
- **SHM SPSC input → C `XTEST` RTT (`n=500` hot / `n=30` cold, 500 us spin + `FUTEX_WAKE`):**
  - v2 single-thread (idle): `10.36 / 15.65 / 38.29 us` (p50/p95/p99), `8.52 us` min (`3.41 us` over `6.95 us` `QueryPointer`).
  - v3 `pthread` (`30/30` `FUTEX_WAKE`): idle hot `41.61 us` p50 (`16.63` over `24.98 us` `QueryPointer`, `24.62` min), cold `159.90 us` p50; saturated `64x64` anim hot `175.92 us` p50 (`5.50` over `170.42 us` `QueryPointer`, no HOL blocking), cold `234.02 us` p50. Live `XRandR` (`1280x900→1024x768→1280x900`) updates in place.
  - Local cursor: 0 ms lag. Fallback `SOCK_DGRAM` → Python `XTest`: `52.5 / 89.3 us` p50/p95.
  - Verified Linux x86-64 (`tpui` + `tpui_mobile` + Bun plugins); macOS/Windows untested.
- **VNC fallback:** idle (`Tight`/`ZRLE`+`CU`+`Cursor`) `0.6%` CPU (`-99.3%`), `0.005 MB/s`; 60 Hz mouse (`-239`) `2.3%` (`-97.1%`), `0.006 MB/s`, 0 repaints; 60 FPS UI (`800x600`, 4 s) `65.16` FPS, `6.5%` incl. generator (`-91.9%`), `0.08 MB/s`, decode `261.4 / 289.1 us` p50/p95; 60 FPS photo (`960x600`, 4 s, `Tight`+SIMD) `68.06` FPS, `22.4%` incl. generator (`-72.1%`), `15.54 MB/s`, decode `129.4 / 615.8 us` p50/p95.
- **`Explorer.Cua` (`--bench-render`, RX 7900 XTX, 120 f):** CPU `137.9/226.8/238.1 us`, GPU `16.6/17.4/17.9 us`, `938,704` ins, `657,474` cyc.

**Rejected:**
- Polling `recv(in_sock, MSG_DONTWAIT)` in spin loop + spinning after idle timeouts: v3 idle CPU `2.33%`, hot RTT `461.03 us` (moving `in_sock` off fast path + spinning only after real work → `0.33%`, 11× faster RTT).
- `xfwm4` SW compositing (`use_compositing=true`) + `XDamageReportBoundingBox` on shared `Xlib`/`XCB`: capped `902–918` FPS (`poll=1,005–1,172 us`, 1 ms GLib timer); disabling without `/dev/dri` raised `XDamageReportNonEmpty` `897→40,616/s` and GPU `16,728.3` FPS med (`1,865.5` full-screen).
- `vncconfig -set FrameRate=1000`: rejected by `Xtigervnc 1.12.0` (`setting param FrameRate=1000 failed`), ~60–68 FPS cap.
- HW H.264/HEVC WebRTC (`tailremote`): `trycua/xfce-cua` lacks `/dev/dri`; SW encode adds latency/CPU.
- ZRLE-only (`16`, level 1): `59.7` FPS / `4.3%` flat UI, but `24.2` FPS / `74.5%` (`37.1 MB/s`) on `960x600` photo.
- Raw-only (`0`) + `CopyRect`: `58.9` FPS / `20.0%` photo, but `129.4 MB/s` + `11.0%` host JS CPU.
- Direct bridge TCP (`172.17.0.x:5901`): `63.1` FPS / `19.9%` container / `2.5%` host JS vs `63.0 / 19.2% / 1.9%` over `docker exec` stdio (extra `inspect`, no win).

## Sub-1 ms Zen, Find, Settings, Platinum and Agent Graph frames

Seven pixel-identical cuts bring Zen mid-flight, Find, Settings, Mac OS 9 Platinum, Agent Graph, and Glass/Aero Explorer under 1 ms p95:
- **GPU batch overlap ([gpu.rs](../../native/tpui/src/pane/gpu.rs)):** pair `Batch::areas` with triangle index ranges; bbox-reject before triangle overlap checks (cuts quadratic `tris_overlap_areas` on `PlatinumSettings`).
- **Zen mid-flight ([pane.rs](../../native/tpui/src/pane.rs), `ui/{app_frame,sidebar,explorer}.rs`):** `show_sliding` (narrow horizontal clip only when `clip.width() < place.width()`) + `Kept::drawn_x` keep sliding docks/chat retained instead of `paint_direct`.
- **Find (`ui/{find,page,timeline/view,timeline/rows}.rs`, `flow.rs`):** non-split overlay outside `Pane::Conversation`; key `Conversation` on `Find::render_key()`; track queued scroll via `Find::scrolled`; keep other 6 panels retained (`flow::is_drawer_moving` keeps fading `overview_drawer` direct).
- **Settings & Platinum ([settings.rs](../../native/tpui/src/ui/settings.rs), [macos9.rs](../../native/tpui/src/macos9.rs), [page.rs](../../native/tpui/src/ui/page.rs)):** retain Settings header, nav, theme grid, and lower cards via `Part::exact_clip` (culls offscreen previews, nav hover skips body); retain Mac OS 9 tab rail in `Pane::Chrome`; batch `caption` bevels into one `Mesh`.
- **Agent Graph (`ui/agent_graph{,/atlas,/views,/views/art}.rs`):** cache pre-tessellated `Arc<Mesh>` backdrops (`valley`/`finder`/`rack`/`silk`/`vents`/`meter`) keyed on rect/tessellation/theme; retain ambient tiles via `pane::area`; reuse `View` scratch, row height, axis labels; store `(radius, radius_sq)` in `NameDiscs`; reserve `Canvas::planet`.
- **Board & Spydr ([board.rs](../../native/tpui/src/ui/explorer/board.rs), [timeline.rs](../../native/tpui/src/ui/spydr/timeline.rs)):** borrow posts/members; `paint_cached_text` on ruler ticks/rows.

### Whole-frame measurements

Baseline `origin/main` `c9596fe2`; locked `release --features bench`; 4 balanced AB/BA pairs, 1280×820 Linux (9950X, RX 7900 XTX, load 4.35–5.35). GPU panes: 240 f; CPU fallback (`TPUI_BENCH_SHAPES=1`): 120 f. Triples = median `p50/p95/p99` (base → opt). CPU = layout→submit; GPU = pass. Worker count unchanged. Peak RSS (20 scenes): GPU `290.5→291.1`, CPU `289.8→290.7 MiB`.

**GPU panes (`wgpu`, 4 balanced AB/BA pairs, 240 frames):**

Full 20-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

**CPU fallback (`TPUI_BENCH_SHAPES=1`, 4 balanced AB/BA pairs, 120 frames):**

Full 20-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

### Verification and rejected variants

- **Verification:** `--bench-digest` matched `c9596fe2` (1,363/1,363, 0 diffs). Xvfb `TPUI_SCRIPT`+`TPUI_SHOTS` across Mac OS 9/Dark/Light/Vista/Glass/Settings/Graph/Spydr on `wgpu`, Vulkan `llvmpipe`, and `glow`: 36/36 `base==cand`, 18/18 `kept==anew` (`AE=0`). `cargo test --locked --bin tpui`: 2,568 passed, 0 failed, 5 ignored; all 5 new tests failed on planted faults. macOS/Windows unrun.
- **Rejected:** unconditional `wide = full` in `pane::show_sliding` broke `static_cb` folding (`draws: groups` 720→4,560, 949 digest diffs); crisp `edge()` on `macos9::caption` Min/Max shifted 32 AA pixels; default `pane::row` on `settings::theme_grid` (with `MARGIN`) painted all 17 previews on resize.

## Tab groups, agent trees and Find

[tabs.rs](../../native/tpui/src/ui/tabs.rs) borrows IDs and unfiltered group slices (pinned/filtered keep original ordering; header actions/drag snapshot); [subagents.rs](../../native/tpui/src/subagents.rs) packs sibling IDs contiguously and shares one root name; [find.rs](../../native/tpui/src/ui/find.rs) streams char/byte offsets, uses `memchr2` (x86-64 SSE2/AVX2) for sparse ASCII, compacts matching rows as queries grow, and uses KMP for >32-char queries in non-ASCII text to bound repeated-prefix work.

### Whole frames and memory

Base [#254](https://github.com/maci0/turbopaseo/pull/254) (`d000bdce`), locked `release --features bench`, medians (base→opt), Ryzen 9 7950X, RX 7900 XTX, Mesa 26.3.2, Linux 7.3.10, <=3 GiB RAM, no swap. [render.rs](../../native/tpui/src/bench/render.rs): 4 idle-sampled CPUs, 1280×820, 40 warm + 360 f, 4 balanced pairs. Triples = p50/p95/p99; CPU = layout→submit; GPU = pass.

Full 7-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

Allocs/f: 2,000-tab scene (1,999 in collapsed group) `2,404/2,537/2,706 → 404/537/705`; 500 ungrouped `1,450/1,616/1,752 → 950/1,083/1,251`. Peak RSS (7 scenes): `185,166 → 185,712 KiB`. Both tab scenes improved at all percentiles; DenseFind improved p50 but regressed p95/p99; LongChat p99 rose. 1,363/1,363 digests matched #254; Xvfb/glow board+palette shots matched byte-for-byte across builds and kept/fresh (1 baseline pair differed only by 1×20 caret; 2 X11 BadWindow on exit).

### Calling-thread measurements

[bench.rs](../../native/tpui/src/bench.rs), 1 CPU: 10K = 4 pairs; 100K = 3 extra alternating pairs (#254 first). Alloc bytes = process-wide incl. reallocs; synthetic fixtures; typing/hover per key/frame.

Full 11-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

- 100K subagent chain: alloc calls `600,058→200,023`, peak extra heap `30,233,086→20,119,840 B`, 100K sweep median peak RSS `352,528→434,728 KiB`.
- Single-workspace [sort](../../native/tpui/src/state/index.rs) compares 6-byte packed timestamps (in 24 B record padding on 64-bit targets, fallback on irregular prefix), then full strings on ties: 100K cache misses -62% on same 2.72 MB. [sidebar_tree.rs](../../native/tpui/src/sidebar_tree.rs) carries workspace refs (10K peak extra heap `60,661→191,733 B`). Multi-send @ 100K +0.7% CPU; Find typing flat ins.
- Mixed 100K sweep peak RSS +23% (`351,904/360,040/352,528 → 352,936/435,224/434,728 KiB`, unexplained); 3 fresh isolated pairs/case (opt first) all dropped:

Full 4-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

### Narrowing the timestamp optimization

Cross-workspace packing slowed 6/8 10K pairs (`12.84→13.63 ms`, `62.21→66.83M` cyc despite `25.91→22.69M` ins); single-workspace took `12.12→12.57 ms` (`59.42→61.08M` cyc, improved 5/8). Only double-sorted single-workspace path keeps packing.

<details>
<summary>Measurements before removing packing from the cross-workspace sort</summary>

100K sweep under load: chain `338.12→123.99`, tabs `115.42→58.65`, multi-send `65.28→59.76`, single-ws sort `220.33→124.16 ms`; peak RSS `339,716→339,484 KiB`. 960f runs (load 20→40, paused <6 GiB / resumed >=12 GiB free): RSS `181,780→180,972 KiB`; 480f on calmer cores: `185,618→184,690 KiB` (4 balanced pairs each).

Full 14-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

Under load, GroupedTabs p50 fell (fewer ins) but p95 rose `1,418→1,888 µs`; OpenTabs and Find tails also rose. On calmer cores, tab p95 fell; DenseFind p95 stayed higher (`791→852 µs`).

</details>

Run with [instrumented release build](#whole-frames):

```sh
native/tpui/target/release/tpui --bench-scale tabs.grouped=100000,tabs.broadcast=100000,sort.one_workspace=100000,subagents.chain=100000
TPUI_FRAMES=360 TPUI_SCENES=GroupedTabs,OpenTabs,Conversation,LongChat,LongFind,DenseFind,Sidebar native/tpui/target/release/tpui --bench-render
```

### Earlier comparisons

An 8-byte timestamp key grew sort records 24→32 B and deferred hidden palette metadata: 4 10K pairs slowed agent sort `4.20→4.35 ms` and palette typing `2.89→3.12 ms`; final build packs 6 B and restores palette matcher. Isolated 10K padded-record sort (excl. workspace rebuilds): bytewise `0.74→0.78`, interleaved `0.79`, numeric `0.74→0.50 ms`; 100K two-sort numeric `34.7→24.1 ms`.

<details>
<summary>Earlier frame measurements and controls</summary>

Base #254. 360f (3 pairs, load 22–30, pre-Unicode-KMP/root-slot); 480f (3 pairs, post-fix); 960f (4 balanced pairs). Timing varied even on flat-ins controls.

Full 16-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

Earlier 100K under load: chain `332.75→148.13`, tabs `115.91→82.88`, multi-send `66.99→61.35`, 1-ws sort `220.46→112.13 ms`; lighter load after exact link sizing: `131.49→62.68`, `33.71→32.54`, `21.50→20.11`, `75.17→72.54 ms`.

</details>

### Isolated work and rejected variants

Linux `rustc -O`, 1 CPU, excl. rendering/I/O/delivery; medians of 3 alternating pairs unless noted.

Full 12-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json) ([tabs_layout.rs](../../native/tpui/src/tabs_layout.rs), [tabs.rs](../../native/tpui/src/state/tabs.rs), [work_card.rs](../../native/tpui/src/ui/timeline/work_card.rs)).

- Strip construction (drop 1 warm, med 5): allocs `100,005→5`, bytes `6,565,963→3,277,099` (full `tabs.grouped` also builds owned workspace order).
- Multi-send validates once, dedups by immutable agent address (later subs recheck); borrowed-string `HashSet` took `10.5–12.4` vs `7.3–7.8 ms`. Bulk reopen moves IDs out of closed set, filters existing, keeps pending cancellations closed.
- Work cards borrow paths/rows, collect detail IDs on click, preserve duplicate-ID order.
- Rejected: scalar short-filename loop (`303/356→404/457 µs`); extra title prefixes (`856→353 µs` on 3 queries, +100 KB/10K agents + invalidation); 32 B scalar Find chunk (`490→646 µs` dense, `18→25 ns` short).
- KMP replaced prefix-retrying streaming search on 1,001-char query: folds `49,549,500→50,000`, time `275,879→321 µs` (dense 100-char `276→347 µs`; 1 machine word/query char).
- Agent index: reserving +1 root slot cut 10K chain bytes `3,549,160→2,749,280`; post-discovery sizing cut 100K/2-root array `200,002→100,002` slots (`8,000,080→4,000,080 B`).
- Differential checks matched 100K Find, 100K timestamp, 10K cyclic/orphan tree, and 4,950 duplicate-ID edit cases; planted faults (restoring extra copies, over-allocation, repeated folding, wrong offsets, truncated time key) tripped guards.

## Tab drawing and agent lists

[tabs.rs](../../native/tpui/src/ui/tabs.rs) borrows IDs, indexes groups once/pass, rebuilds drag order only on move, and skips title/icon paint for settled tabs >48 px past clip unless active/focused/hovered/menu-open (keys/drag/a11y/selection stay). Width fitting skips sorting when min width >= share (Linux x86-64 emits `minps`).

### Release frame measurements

Base [#249](https://github.com/maci0/turbopaseo/pull/249) (`fc5f9cde`), Linux 7.3.10, Ryzen 9 7950X, RX 7900 XTX, Mesa 26.3.2, Rust 1.100.1, locked `release --features bench`, 40 warm, <=3 GiB RAM, no swap. Medians of 3 alternating pairs (1,920f LongChat: 4 balanced pairs; 960f: opt first). [render.rs](../../native/tpui/src/bench/render.rs): 4 CPUs, 1280×820; triples = p50/p95/p99; CPU = layout→submit, GPU = pass.

Full 13-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json); key `OpenTabs` 960f row:

| Scene | Frames | CPU µs | GPU µs | Instructions (M) | Cycles (M) |
| --- | ---: | ---: | ---: | ---: | ---: |
| OpenTabs | 960 | 704/843/1,081 → 412/493/582 | 16/17/17 → 16/17/17 | 6.88/7.29/7.46 → 4.18/4.59/4.75 | 3.60/4.28/5.49 → 2.08/2.48/2.85 |

- OpenTabs (500 ungrouped): 480f allocs/f `4,493/4,626/4,795 → 1,450/1,583/1,752`. GroupedTabs (2,000, 1,999 collapsed): median allocs `4,408→2,404`. Geometry/input still visit full strip.
- 480f OpenTabs GPU p95 `17→33 µs` (same shapes/jobs/bytes; gone at 960f). LongChat showed no consistent gain (480f CPU p95 `699→777`, 960f p99 `893→1,232`, 1,920f p99 slightly down / p95 higher); compare equal lengths only.
- Peak RSS (KiB): 6 scenes `187,112→185,140`, four 480f `187,452→185,728`, two 960f `145,592→144,112`, LongChat `145,142→144,398`.
- 1,363/1,363 digests matched; Xvfb/glow board+palette shots matched across builds & kept/fresh (2 X11 BadWindow on exit); 7 guards caught 7 planted faults (disabling cull painted 256 titles in 920 px strip).

### Tab operations at scale

[bench.rs](../../native/tpui/src/bench.rs), 1 CPU, calling thread; allocated bytes = process incl. reallocs; synthetic data. Size = tabs (tab ops), agents (sort/chain), workspaces+files (palette), rows (hover). 10K/100K: 3 alternating pairs interleaved with render; 100K repeat: 5 pairs (opt first), no render.

Full 17-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

Ordering 100,000 tabs used 200,009 → 100,008 allocation calls and 12,054,853 → 9,665,963 bytes of peak extra heap. Closing other tabs used 200,019 → 100,019 calls. Its peak extra heap increased from 5,338,241 to 6,386,809 bytes because the closed set now fills before pruning open tabs and groups. Peak process RSS across all four 100K operations in the separate sweep was 358,716 → 359,452 KiB.

An earlier version halved allocation calls for ordering but left its cycles flat at 327.53M → 328.07M. Closing other tabs regressed in five pairs from 88.48 to 104.19 ms (469.36M → 551.83M cycles, 385.14M → 388.75M instructions). The final version skips redundant lookups for grouped tabs, checks filtering and activity in one pass, reuses one reading-position key and uses the closed set for pruning when it was empty. Older closed tabs keep their pins.

Building the 10K subagent tree used approximately 58M instructions in both builds. Its timing moved in opposite directions across runs. The tree traversal changes affect queries after construction. At 100K, setting multi-send targets took 3.6% longer in the separate sweep with unchanged allocation counts. This case includes subscription setup. The composer models below cover the summary and picker separately.

Run the large tab operations and frame comparison with the [instrumented build](#whole-frames).

```sh
native/tpui/target/release/tpui --bench-scale tabs.grouped=100000,tabs.broadcast=100000,tabs.close_others=100000,sort.one_workspace=100000
TPUI_FRAMES=480 TPUI_SCENES=GroupedTabs,OpenTabs,LongChat,LongFind native/tpui/target/release/tpui --bench-render
```

### Isolated work and storage

The following Linux `rustc -O` models use synthetic records. Times are per operation, with the median across three alternating pairs unless noted. They exclude GPU work, network traffic and disk I/O.

Full 12-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json) ([tabbar.rs](../../native/tpui/src/tabbar.rs), [archive.rs](../../native/tpui/src/state/archive.rs), [cleanup.rs](../../native/tpui/src/state/cleanup.rs), [empty.rs](../../native/tpui/src/ui/timeline/empty.rs), [index.rs](../../native/tpui/src/state/index.rs)).

- Tab list matched original JSON/error/groups on 8,192 generated requests. Split-picker index on 8 tabs: 205 vs 72 ns scan (lists <=16 keep scan). Deferring order until drag commit avoids 208 µs copy of 10K IDs/frame.
- History prefetch indexes only after 8 stale rows/drain: warming 10K loaded chats `561→230 µs`, -10K ID copies; unconditional filtering slowed empty cache `178→243 µs` (final cold `178` vs `184 µs`).
- [broadcast.rs](../../native/tpui/src/ui/composer/broadcast.rs) counts statuses and borrows <=6 chips: 10K targets (2 pairs) `1,331–1,372 → 230–239 µs`, -20K ID copies; 1,024-target picker `3,513–3,635 → 95–148 µs`; clipped rows keep keyboard/a11y.
- [subagents.rs](../../native/tpui/src/subagents.rs) iterative traversal (100K nodes, 8 children/branch, 1/4 running): full count `25.64→15.56 ms`; best-case early-exit yes/no (1st child: 1 vs 99,999 descendants, 4 old vs 100K new checks/run) `23.52 ms → 61 ns` (warm only; confirmation still counts all, cancel keeps DFS); provider order `42.33→27.19 ms`, matched 10K cyclic/dup trees.
- [snapshot.rs](../../native/tpui/src/client/snapshot.rs) shares immutable dirs (5 pairs, 10K agents + 10K workspaces, excl. SQLite/scheduling): handoff `7.59 ms → 110 ns` (near timer floor), encode/compress `15.09→12.48 ms`, save peak RSS `36,604→16,900 KiB`; load reuses 1 JSON buffer (`18.68→17.66 ms` overlapping, RSS `23,576→20,732 KiB`; per-buffer free rejected: RSS `23,564→25,684 KiB`).

## Large tab sets and agent indexes

`fc880e4c` ([#241](https://github.com/maci0/turbopaseo/pull/241)) vs follow-up on `c6b70d6e` (same benchmark fixtures), medians of 3 alternating locked `release --features bench` pairs on Linux 7.3.10 (Ryzen 9 7950X, RX 7900 XTX, <=3 GiB RAM, no swap; scale 1 CPU, render 4 CPUs).

### Tab and agent operations

[bench.rs](../../native/tpui/src/bench.rs): 10K items/bytes (`first.graph`: 750 agents); CPU/HW = calling thread, allocs = process. All agents in 1 workspace, 1st selected, rest grouped reversed; multi-send selects all; close-others keeps running open (measured after final ID-ownership change; others precede it).

Full 9-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

Allocated bytes include reallocations. Peak extra bytes measure the largest increase in live heap during the operation.

Full 9-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

- [index.rs](../../native/tpui/src/state/index.rs) reuses ID buffers and shares status across workspace/global lists (1 buffer for single large workspace; 2nd buffer raised peak extra heap to 565,333 B).
- [command_center.rs](../../native/tpui/src/ui/command_center.rs) checks ASCII prefixes first and bins large dense scores into 64 stable bins (else comparison sort).
- [timeline.rs](../../native/tpui/src/state/timeline.rs) reuses parsed timestamp for activity/clocks/tool ms: @ 10K shared-timestamp rows, CPU/row `0.820→0.762 µs`, ins `9,092→8,668`, cyc `4,362→4,024`, allocs `8.2→7.2`.
- [tabs.rs](../../native/tpui/src/state/tabs.rs): initial multi-send/close-others allocated `1,184,868`/`2,657,558 B`; skipping identical sub list avoids 2nd index; in-place close filter cut bytes to `1,871,222` but raised peak to `1,120,335 B`; final drops temp index first and moves IDs to closed set. Mixed sweep peak RSS `534,248→538,520 KiB`.
- Synthetic 100K run (peak RSS `358,888 KiB`, no live sessions): `tabs.grouped` 68.8, `tabs.broadcast` 25.9, `tabs.close_others` 96.0, `sort.one_workspace` 76.6 ms.

### Whole frames with tabs

[render.rs](../../native/tpui/src/bench/render.rs): 40 warm + 150 f @ 1280×820; GroupedTabs = 2,000 tabs (1,999 collapsed), OpenTabs = 500 ungrouped; triples = p50/p95/p99; CPU = layout→submit, GPU = pass.

Full 6-row table in [tpui-sub1ms-and-tabs.json](benchmarks/tpui-sub1ms-and-tabs.json).

[tabs.rs](../../native/tpui/src/ui/tabs.rs) builds 1 ordering/draw (pins first, collapsed groups borrow IDs, top-4 status dots in fixed array): GroupedTabs allocs/f `8,431/8,547/8,711 → 4,400/4,516/4,680`; 6-scene peak RSS `228,268→227,080 KiB`. [markdown.rs](../../native/tpui/src/markdown.rs) keeps width maxima for completed rows only (unfinished links can shrink last cell; lone pipe stays paragraph; 128-row append test measures <=2 rows). Ordinary Conversation/AgentGraph showed no gain; 1 slow opt run hit GroupedTabs 2,285 vs 630/612 µs (1 ms p95 not met every run). 1,363/1,363 digests matched (incl. 18 with 360-tab group; keeping chip collapsed broke all 6 expanded frames; ref repeat at another time changed sidebar frames). Fresh-state Xvfb/glow board+palette shots matched across builds & kept/fresh (2 X11 `BadWindow` on exit, status 0).

```sh
native/tpui/target/release/tpui --bench-scale tabs.grouped=10000,tabs.broadcast=10000,tabs.close_others=10000,sort.one_workspace=10000
TPUI_FRAMES=150 TPUI_SCENES=GroupedTabs,OpenTabs native/tpui/target/release/tpui --bench-render
```

### Isolated measurements

Linux `rustc -O`, medians of alternating pairs, excl. render/GPU:
- **[sidebar_tree.rs](../../native/tpui/src/sidebar_tree.rs) (5 pairs, 10K agents/1 ws):** first-title hit `728→0.193 µs`, miss `673→367 µs`, allocs `10,008→5` (`359,006→191 B`); 10K 1-agent ws 3-word search `14.30→7.46 ms` (checks ws names before IDs; eager ID lookup rejected: `0.80→2.88 ms` on all-hit).
- **[timeline_cache.rs](../../native/tpui/src/timeline_cache.rs) (3 pairs, in-memory SQLite):** 2 active msgs across 100K retired chunks `7,010→13.84 µs` (groups starts <=64 apart, reuses stmt); 100 msgs spaced 2 apart `56.88→56.10 µs` (per-gap seek `156–173` vs `95–103 µs`). Large-row scratch retained: `16,777,480→262,144 B`.
- **[line_diff.rs](../../native/tpui/src/line_diff.rs) (5 pairs × 20, 1K lines, every 20th unchanged):** matching shared sequence directly cut pre-split ops `8,907→55.3 µs`, string counts `4,183→91.8 µs` (reorders still 42.89M ins; 1,200-line over-cutoff `56→61 µs`; matched 580,168 pairs; always-alloc presence vec rejected: +1,000 B, `2,319→2,383 µs`).
- **[tabs_layout.rs](../../native/tpui/src/tabs_layout.rs) (3 pairs, 10K equal-len IDs):** reversed collapsed `117.6→1.01`, reversed pins `113.9→1.26`, every-3rd pinned `205.2→0.94 ms`; bytes `3.51→0.74 MB`; 8 plain `235→95 ns`, 8 grouped `457→634 ns` (old UI called twice). Fx hash rejected on 100K sequential IDs (`214–280` vs `31–40 ms` default).
- **[workspaces.rs](../../native/tpui/src/state/workspaces.rs) (3 pairs, 10K reverse custom):** placement `101.9→1.30 ms`; restore 10K w/ 5K open `99.6→0.95 ms`; 10 tabs `174→144 ns` (overlap); matched 10K random states.

### Graph collision checks

[agent_graph.rs](../../native/tpui/src/agent_graph.rs) packs positions/radii in groups of 8 for SIMD distance checks, falling back to exact order on hit (a collision can move a node into range of the next; largest project needs 96 B scratch/8 agents rounded to vector capacity). 3 seeded springless pairs matched ticks/checksums:

| Graph tick | Elapsed p50/p95/p99 µs | Instructions (M) | Cycles (M) | Peak RSS (KiB) |
| --- | ---: | ---: | ---: | ---: |
| 750 agents, 48 projects | 136/212/493 → 53/145/311 | 1.97 → 0.85 | 0.59 → 0.30 | 3,500 → 3,384 |
| 1,000 agents, one project | 1,108/1,703/2,031 → 289/605/1,061 | 17.46 → 4.18 | 4.95 → 1.66 | 3,596 → 3,640 |
| 320 agents, 16 projects | 14.6/16.1/22.1 → 12.9/14.3/20.5 | 0.198 → 0.191 | 0.074 → 0.068 | 3,288 → 3,120 |

## Render pipeline and occlusion

Retained `Pane::{Page,Overlay,Chrome,Titlebar}`, GPU-retained card meshes, exact triangle-overlap batch coalescing, back-to-front opaque occlusion culling (`egui-wgpu` + `egui_glow`), adapter-specialized shaders (`fs_main_gamma_fast`, `fs_main_gamma_sw`, blend-free SW solid pipelines), cached static Glass/Aero backdrops, and `egui`/`epaint` cuts reduce CPU prep and render-pass cost on HW GPU and SW renderers with identical pixels and no new persistent workers.

### Inputs and counting

Linux Sortie, Rust 1.101.0, `cargo build --release --locked --features bench` (`native/tpui`, identical `ghostty-vt`). A = `e72cbe59`, B = branch. Shared Ryzen 9 9950X host: RX 7900 XTX (HW Vulkan/GL), Mesa `llvmpipe` (`/usr/share/vulkan/icd.d/lvp_icd.json`, SW Vulkan), `LIBGL_ALWAYS_SOFTWARE=1` (SW GL), ABABAB order. `--bench-render`: `TPUI_FRAMES=120` (37 scenes Radeon), `40` (10 scenes `llvmpipe`). Windowed `glow`: Xvfb `1280x820`, dark, custom titlebar, isolated config with VSync/motion/HUD off, `TPUI_SCRIPT="warm=1.0,hover=3.0,view.Settings=0.8,hover=3.0"`. macOS/Windows untested.

CPU and pass stay separate; cells = 3-run median A→B (`p50/p95/p99`, others p50). Strict speedup rule matches [Full frames by screen](#full-frames-by-screen) (excl. `Statistics`).

Full 6-row table in [tpui-render-occlusion.json](benchmarks/tpui-render-occlusion.json).

### Summary across modes

- **Radeon GPU panes (37 scenes):** 36/36 non-Statistics pass strict GPU check, 9/36 CPU. Total CPU p50 -26.7% (`6,155→4,511 µs`, geomean -27.9%), ins -36.9% (`37.1M→23.4M`, geomean -37.8%), cyc -29.1% (`29.3M→20.8M`), mesh B -61.5% (`3.35→1.29 MB`), allocs -28.3% (`21,485→15,396`), GPU pass p50 -13.1% (`691→600 µs`: `Sidebar` -30.5%, `Diff` -30.2%, `Home` -25.1%, `Split` -17.6%, `Conversation` -15.3%). Retained pages >50% CPU cut (`Settings` -72.4%, `Skills` -68.1%, `Map` -65.9%, `Sweep` -59.8%, `Yolo` -57.7%, `BetterPaseoTasks` -51.0%).
- **Radeon CPU shapes (`TPUI_BENCH_SHAPES=1`, 37 scenes):** 35/36 GPU, 18/36 CPU. Total CPU p50 -31.1% (`6,879→4,737 µs`, geomean -33.1%), ins -40.1% (`53.6M→32.1M`, geomean -43.4%), cyc -33.5% (`33.3M→22.1M`), allocs -33.0% (`24,842→16,648`), GPU pass p50 -9.1% (`685→622 µs`).
- **SW Vulkan `llvmpipe` CPU shapes (10 scenes):** 9/10 SW pass. Pass p50 -37.5% (`28,377→17,750 µs`, geomean -39.0%: `Diff` -56.9%, `Home` -51.2%, `Sidebar` -50.2%, `Explorer.Files` -41.4%, `Split` -37.9%), CPU prep p50 -32.1% (`3,406→2,312 µs`), cyc -31.5%, allocs -40.3%.
- **SW Vulkan `llvmpipe` GPU panes (10 scenes):** pass p50 -24.6% (`26,516→20,001 µs`, geomean -25.3%: `Diff` -50.9%, `Sidebar` -38.2%, `Home` -33.4%, `BetterPaseoTasks` -24.0%), CPU p50 -16.5% (`2,840→2,371 µs`: `Settings` -61.4%, `BetterPaseoTasks` -42.9%), ins -27.1%, mesh B -69.6%, allocs -35.1%.
- **Windowed `glow`:** GPU Home hover p50 -54.1% (`481/946/1066→221/393/568 µs`, layout -57.0%, cyc -57.5%), Settings -16.7% (`947/1602/2145→788/1149/1399 µs`, cyc -28.5%); SW (`LIBGL_ALWAYS_SOFTWARE=1`) Home -22.9% (`1180/1430/1862→910/1215/1342 µs`, cyc -33.1%), Settings -2.3% p50 / -12.6% p95 (`2540/3310/3440→2481/2892/3764 µs`, cyc -6.5%).

### Radeon with retained GPU panes (`e72cbe59` → candidate)

Full 37-row table in [tpui-render-occlusion.json](benchmarks/tpui-render-occlusion.json).

### Radeon with CPU shapes (`e72cbe59` → candidate)

Full 37-row table in [tpui-render-occlusion.json](benchmarks/tpui-render-occlusion.json).

### Software Vulkan `llvmpipe` on host (`e72cbe59` → candidate)

Both stages run on CPU; Pass µs is the software Vulkan rasterizer interval.

#### `llvmpipe` with CPU shapes

Full 10-row table in [tpui-render-occlusion.json](benchmarks/tpui-render-occlusion.json).

#### `llvmpipe` with retained GPU panes

Full 10-row table in [tpui-render-occlusion.json](benchmarks/tpui-render-occlusion.json).

### Windowed OpenGL `glow` (`e72cbe59` → candidate)

Full 4-row table in [tpui-render-occlusion.json](benchmarks/tpui-render-occlusion.json).

### Parity and rejected variants

- **Exactness:** `--bench-digest` SHA-256 `b7f1821c2f697431a0ea55f48623f532daacdd558f0b71a5f14736ef59e75a1b` identical across builds in same minute. 18/18 `kept`/`anew` PNG pairs across `wgpu` (dark/light/Vista/Glass/extra/`llvmpipe`) and `glow` (GPU/SW) match (`AE=0`). New tests (`exact_batch_coalescing_merges_interleaved_icons_and_preserves_overlapping_order`, `coalesce_cpu_meshes_merges_disjoint_and_keeps_overlapping_order`, `pane_chrome_and_titlebar_retain_and_invalidate_on_key_change`, `cached_backdrop_matches_analytical_shader_pixels`, `occlude::tests::*`, `subtract_occluders_never_drops_unhit_strips_when_cap_is_reached`) failed on planted faults.
- **Rejected:** HW GPU `solid_pipeline` (`blend: None` @ 4,096 px²: Radeon +85–144% from RADV color-buffer flushes + pipeline-state invalidation; `DeviceType::Cpu` only); runtime `uv == 0` branch in HW `fs_main_gamma_fast` (`llvmpipe` -14%, Radeon +9% / +3.4 µs; split into `fs_main_gamma_fast` + `fs_main_gamma_sw`); scissor-strip `subtract_occluders` on all dynamic meshes (Radeon +10%, `llvmpipe` +37%; restricted to `is_fully_occluded` on small meshes + `subtract_occluders` on CPU large `>=120,000 px²`, `<=256` indices dynamic backgrounds); disabling HW dynamic occlusion (saved ~2% CPU, regressed Radeon `Home` +35% `24.5→33.0 µs`, `Sidebar` +36% `26.7→36.2 µs`; kept w/ 48-index cap); lowering `STILL` `4→2` (`Split` +10% ins from repeated `fold()` uploads during hover); `scan_sw_solid_runs` `4,096→1,024 px²` (`Home` `llvmpipe` +11% ins from excess pipeline switches); clearing `ScrollArea` `state.vel[d]` on `stick_to_end`/clamp (cut 15 scenes 35–50% in `bench-fast`, shifted `chat.*`/`find` 1 px post-`settle()`); retaining `ActiveView::NewWorkspace` in `Pane::Page` (+8.3% ins `1,162k→1,259k`, composer schedules `motion::next_frame` every frame `Page: due: 60`).

## Long conversations and workspace switches

Base = [first desktop scaling pass](#desktop-scaling-on-large-inputs) (same host/method). 100K sweep precedes final streamed-table height change (no tables).

### History storage and long chats

Linux x86-64 timeline row: `864→312 B`; detailed calls allocate/reuse separate 568 B payload (at exact capacity, all-detailed = 880 B/row + allocator). Reloads index prior rows by position to reuse Markdown/timing. [turn_rail.rs](../../native/tpui/src/ui/turn_rail.rs) packs prompt index/pos/status into `72→16 B/turn`, reading preview metadata on hover only. Timeline still visits offscreen rows for scroll offsets (100K original hover: 64% layout, 16% grouping).

| 100,000-row scale case | Thread CPU µs | Instructions (M) | Cycles (M) | Allocated bytes |
| --- | ---: | ---: | ---: | ---: |
| `frame.hover` | 9,337 → 7,962 | 50.95 → 35.41 | 50.31 → 43.20 | 5,965,882 → 2,180,647 |
| `frame.long_turn` | 8,006 → 8,105 | 47.50 → 31.60 | 43.51 → 43.73 | 895,756 → 890,620 |

`frame.long_turn` flat; `history.load=100000` peak extra heap `149,665,954→110,639,147 B`, allocs `7.6→8.2/row`, 3-case peak RSS `255,864→234,824 KiB`. 10K `find.type`: `17.95→16.73 ms/f`, peak extra heap `74.62→65.62 MB`, standalone RSS `150,720→138,248 KiB` (mixed sweep `186,784→144,228 KiB`, varies with prior process allocs; pre-table-height-reuse `187,196→200,052 KiB`).

### Rendering and search

[render.rs](../../native/tpui/src/bench/render.rs): 40 warm + 150 f. `LongChat`/`LongFind` = 10K rows (`turn`); `StreamTable` = 200 rows + 1/f. CPU = through submit; GPU = pass; triples = p50/p95/p99.

Full 5-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

5-scene peak RSS: `193,688→184,108 KiB`. `LongFind` slowed in short runs; 480f repeat (3 pairs): `LongFind` CPU `554/654/708→532/587/743 µs` (cyc `2.86/3.34/3.60→2.76/2.99/3.62M`, p99 higher); `StreamTable` `1,460/2,059/2,472→376/400/467 µs` (`6,979→1,276` allocs/med f).

[markdown.rs](../../native/tpui/src/markdown.rs) shares layout jobs with shaped text; top-level pipe-table appends parse only header/separator/unfinished/new rows (prefix still line-counted; interruptions/ambiguous/CR use full parser; width changes invalidate heights; selection/Find/a11y/Win2k keep full layout). Parser test: `5,181→61 B`/append; disabling height reuse laid out 130 vs <20 rows; matched fresh across text/width/font/theme changes and 20K generated docs. 1,345/1,345 digests matched (3 palette frames varied in earlier baseline rerun); Xvfb/glow shots matched at same caret phase. 3,500-agent chain (1 child slot/parent): 974,782 B peak extra heap, 1.34 ms.

### Isolated operations

Linux `rustc -O` outside frame loop (excl. draw/restore/kernel I/O/decode):

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

- [explorer.rs](../../native/tpui/src/state/explorer.rs) moves discarded trees/diffs to LRU (scope switch still snapshots; 5 pairs × 21 fixtures; large ins `53.78M→1,605`, cyc `18.32M→1,868`).
- [history.rs](../../native/tpui/src/state/history.rs) keeps top 128 ranked + open tabs (daemon <=48 more; cache prefers active ws; 5 pairs with precomputed status, constant fetch limits, no I/O; 48-tab 25 calls/run, 500-tab 2).
- [daemon_socket.rs](../../native/tpui/src/daemon_socket.rs) advances cursor, compacts on refill: 128×64 B burst moves `520,192→0 B`; 3 pairs × 1K × 20 ready 8 KiB reads `4.05/4.21/4.35 → 0.50/0.54/0.70 µs`; single 8 KiB flat (`0.224→0.223 µs`); delayed reset rejected (`359→381 ns`).

## Desktop scaling on large inputs

Rebuilding a chain of 3,500 running agents: `17.41 s → 1.38 ms` ([subagents.rs](../../native/tpui/src/subagents.rs) assigns owners from roots, propagates activity once/edge instead of cubic ancestor walk; child sort unchanged).

Linux 7.3.10, Ryzen 9 7950X, RX 7900 XTX, Mesa 26.3.2, Rust 1.100.1; medians of 3 alternating locked `release --features bench` pairs from `163db30f` (first 2 rows precede final multi-char Find; repeat took `1,380` and `2,889 µs`).

### Work per operation

[bench.rs](../../native/tpui/src/bench.rs): calling thread pre-submit; allocated bytes = process incl. reallocs; run via `--bench-scale <case>`.

Full 9-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

Chain peak extra heap `1,182,704→1,226,710 B` (temp edge list); owners, orphans, child order, and statuses matched 100,842 5-agent cases (cycles/missing parents). Sidebar indexes project IDs/roots once for empty-project check (3K ws + 3K empty).
- Status updates borrow tool output (32 updates on 4 MiB result).
- Compact palette rows cut peak extra heap `2,512,892→1,306,087 B`; boxing raised allocs/key `2,637→2,660`; CPU overlapped (`4.53–6.03` vs `3.81–6.09 ms`).
- Initial Find measures unvisited rows for jumps/scroll (`turn` = 4f avg, flat). Isolated 1M ASCII `k` misses (`rustc -O`, 3 pairs × 20): `t` `261→38 µs`, `tu` `384→17 µs` (single-char only: `932 µs`; final uses `memchr2`).
- Combined scale sweep peak RSS `178,940→187,152 KiB` (last 7 + `sort.empty=1000`; process creates fresh threads for samples); 4 render scenes `157,248→157,924 KiB`.

### Whole frames

[render.rs](../../native/tpui/src/bench/render.rs): 1,280×820, 40 warm; CPU = layout→submit, GPU = pass; triples = p50/p95/p99.

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

Conversation control: no gain, higher p99. 1,345/1,345 `--bench-digest` matched (SHA-256 `82413e301a886295284de9daa039c542c09021bfcf67e71c5e5f740564bb3fa2`). Xvfb/glow shots matched kept/fresh (20-px caret diff only, matched at same phase).

```sh
make tpui-ghostty
TPUI_GHOSTTY_PREFIX="$PWD/builds/ghostty-vt" cargo build --manifest-path native/tpui/Cargo.toml --locked --release --features bench
TPUI_SCENES=Conversation,ToolOutput,DenseFind,LargeBoard TPUI_FRAMES=150 native/tpui/target/release/tpui --bench-render
```

- `ToolOutput`: Find forces redraw of collapsed 4 MiB task; menu borrows payload; without descriptors, only direct child links.
- `DenseFind`: 4,000 `t` in 10K-char reply; cumulative match index/msg; matched 40K ASCII/Unicode cases.
- `LargeBoard`: 10K live tasks; lane rebuild / mut agent map invalidates live cost subtotal (archived still sums/f; planted faults failed cost test 64 vs 68 and single-owner check).

### Terminal and diff measurements

Isolated Linux `rustc -O` (excl. paint/GPU):
- **[terminal.rs](../../native/tpui/src/terminal.rs) (200×50, 100 warm, 1K reads, 3 pairs):** shared ASCII + reserved grid cut full-ASCII allocs `10,013→1` (`1,320,560→400,000 B`), p50/p95/p99 `331/356/454 → 149/155/199 µs`; mixed Unicode `324/396/531 → 241/321/484 µs` (`8,013→4,001` allocs); blank `171/238/313 → 144/190/250 µs`; cell text, positions, colors, and flags matched.
- **[line_diff.rs](../../native/tpui/src/line_diff.rs) (5 pairs × 20, pre-split):** skipping unreachable Myers cut 10→10K (1 shared) `1,921→2.41 µs` (`54.04M→40.6K` ins, `9.13M→10.9K` cyc); 1K disjoint `2,679→28.2 µs`.
- Single middle edit in 10K lines (100 calls): `182→6.92 µs`, `1,048,652→208 B` (matching byte blocks + edit distance without script; double-ended iter rejected @ `197 µs`; omitting short direct search slowed first/last `519→577 µs` vs `299 µs` with it). Matched 580,072 pairs incl. Unicode, mixed EOL, 2,048-edit cutoff.

## Spydr run counts and activity

Linux Sortie, 2 debug probes `bc92987e` (isolated, failed post-timing texture cleanup): approval count (107 tasks) `3.8–7.9 µs/call`; progress chips (7) `32–33 µs/redraw`; Activity (103 events filtered + visible rows) `0.65–2.12 ms/redraw`. Fix: sidebar caches counts until root changes; Activity indexes last 400 events/run (rebuilt on log change); chips use fixed counters.

Spydr indexes calls by task preserving worker order: dense IDs use 2 arrays (16 B/call contiguous on 64-bit Linux); gaps >4 slots/call use hash map for queue heads.

### Isolated operations

`cargo test --locked --release --features bench --bin tpui spydr -- --ignored --nocapture --test-threads=1` (`native/tpui`, Linux, 1 call/task; cold incl. build; sparse stride 100):

Full 7-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

`TPUI_SPYDR_STRESS=1` tests 65,536/131,072/262,144 contiguous calls (default limit 40): at 262,144 (3 release runs, 1 scan pass/run), scan `34.0/127.7/94.5 s`, cold `1.72/2.03/2.81 ms`, warm `282/295/323 µs`, RSS `301,356/301,444 KiB`. Extracted `rustc -O` (136 B records, RSS `10,772 KiB`): 4K sparse map on-demand `185` vs reserved `84.3 µs`; shared sparse queue/web map mixes task IDs (4K stride-4,096 warm pass: std map `34.6`, raw Fx `256`, mixed Fx `13.4 µs`; in-tree probe includes this stride).

- **Budget checks:** 4-way tree to root (+1 `usize`/task; split/delete update ancestors, load rebuilds bottom-up outside timed loop): 29 checks @ 40 tasks `10.5 µs→272 ns`; 374 @ 500 `1.55 ms→9.33 µs`.
- **Removal** (index+compact, 1 call/task, empty outbox): extracted `rustc -O` 40 `5.71→1.40 µs`, 4K `19.1 ms→139 µs`, 40K `2.06 s→2.40 ms` (batched RSS `18,892 KiB`); in-tree release `1.14 µs`, `147 µs`, `3.27 ms`.
- **Radial layout** (BFS slices, 4-way, stretch 1.4, x-sweep >128): extracted 40 `9.09→1.91 µs` (x-sort `2.58` vs `1.54`), 200 all-pairs `40.7` vs `20.0`, 500 `765→57.5 µs`, 4K `28.7 ms→580 µs`; bitwise match across 864 layouts; in-tree release `2.03 / 75.0 / 822 µs`.
- **Reply selection (`bench_history_reply`):** backward scan to last prompt, moving first error or nonblank assistant reply, med 3×2K (unpadded, reused page; trailing blanks visit more, trimming padded replies can allocate): 1×128 B `25→9 ns`, 20×4 KiB `1,084→8 ns`, 200×16 KiB `42,371→8 ns`.
- **Parent summaries (`bench_summary`):** stops at 2 nonempty paragraphs or 400 chars (1,604 B UTF-8 prefix fast path, retries full if undecided), med 3 runs: 3 B `370→52 ns`, 480 KB short paras `2.10 ms→151 ns`, 100K short lines `1.49 ms→2.86 µs`, 600 KB Unicode line `267 µs→962 ns`.
- **Fenced prompts (`bench_candidate_listing`, 8 candidates, med 3):** 128 B `3.54 µs→486 ns`; 64 KiB plain `655→24.8`, fenced `716→446`, backticks `1,331→441 µs`; 8×1 MiB RSS `45,280→18,676 KiB`.

### Loaded web frames

Build in `native/tpui` with `cargo build --locked --release --features bench`; run `TPUI_SCENES=Spydr.Loaded TPUI_FRAMES=360 target/release/tpui --bench-render` (341 tasks, 4 levels, 256 queued workers; `TPUI_SCENES=Spydr.Loaded target/release/tpui --bench-digest` adds 120 pointer frames; `Spydr` is empty). `rustc -O` probes (341 tasks): labels/tooltips `17.6→8.1` (ptr check) `→3.4 µs` (+borrowed); 256 leaf details `6.38 µs` vs `646 ns` for 60 reported (manager counts all); packed web geometry (1 curve/f): 3 ordered maps `25.8`, 1 map `10.4`, Fx `3.95`, direct vec `1.2 µs`.

Linux RX 7900 XTX, release `b3e39b78` + fixture (graph texture preloaded before frame 1 because async arrival varied digests), med 3 alternating runs, 40 warm + 360 f (CPU = UI→submit, GPU = pass):

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

Packed CPU p95 `503–534 µs`; med allocs `4,295→1,221`, mesh B `1,347,760→366,256`, max RSS `195,240→198,460 KiB`. 1,465/1,465 digests matched twice per build (SHA-256 `d94c1e7fe3bf2152c7c95d3fc4f12949f876fb13b8bec290f907a9cb4fc38133`); Xvfb SW Vulkan shots matched byte-for-byte (motion off).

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

## Theme transition baseline

Curtain captures old theme once, replaying batches through <=4 expanding-aperture clips for 340 ms. `TPUI_SCENES=ThemeChange TPUI_FRAMES=132 target/release/tpui --bench-render` runs 6 Midnight↔Paseo Dark switches (1,280×820, 40 ws, 203 history, 40 warm, 22f/switch @ 16 ms; earlier preview runs had 3 reveals/132f). Reports CPU→submit and render-pass separately; bypasses damage tracking by default.

- **Diagnostics:** Xvfb SW Vulkan (1,000×800, 4×`key.ctrl+alt+T=0.45`, 22–29f/part): UI CPU p50/p95/p99 `1.58–1.88 / 2.07–2.42 / 2.27–2.67 ms`, wall `5.17–7.03 / 16.73–23.08 / 21.11–34.01 ms`, ins `1.27–1.38M`, cyc `6.75–7.99M` (no GPU timestamps). `perf record -e cpu-clock:u -F 997 --clockid monotonic` (`TPUI_SLOW_FRAMES=0`, 24×0.40 s, 174f, 631 samples): SW Vulkan 155, LLVM 89, AccessKit 28, tessellation 13. Headless Weston Radeon (1,000×800, 7–8f/1.6 s): whole-frame p50 `1.47–2.05`, p95/p99 `1.95–2.26 ms`.
- **Snapshot (`TPUI_BENCH_CURTAIN_SNAPSHOT=1`; separate `TPUI_BENCH_THEME_SHOTS=<existing dir>` saves 1 PNG/frame for same-frame comparison at fixed times):** rasterizes outgoing once, direct texel load per strip (`snapshot_frames`, `cpu_sum_us`, `pass_sum_us` incl. capture; first 4 runs captured 0 frames so both paths replayed meshes; 0-capture runs now rejected). Isolated Radeon opaque probe (9f, 1×/1.25×/1.75×): textured egui differed 0–33 channels by 1 LSB; direct texel load matched all 9f (<=12 verts/f; planted 1-px offset failed 8,910 channels @ 1×). 4 alternating Radeon runs (3 captures/132f): CPU sum `24.30→23.42 ms` (-3.6%), GPU sum `2.83→2.71 ms` (-4.3%), CPU p50/p95/p99 `111/571/1,003→115/552/1,062 µs`, GPU `19.28/32.20/34.14→19.26/23.34/42.64 µs`, mesh p95 `1,235,232→55,344 B`, ins `848,732→865,041`, cyc `541,965→561,798`, RSS `106,620→106,906 KiB`. 44f captures varied across process starts (`1,967–7,706 px` even original vs original; `479–1,069` vs snapshot).
- **Damage geometry:** 3-step delta across 41f = 4.81M changed px (8 >30% cutoff, peak 435,773); 40 px rows × 20 cols = 8.69M px (12 >30%). Outgoing 25%→28% @ 1,280×820: 64 px row-grouped `344,064` vs strip-grouped `376,832` of 1,049,600 px; 20-col × 40-px = `285,184 px`. 2,430-step sweep (5 sizes × 3 pts × 60/120 Hz × 1–3 buffers, 30% cutoff): 64×64 = 39.63%, 20×40 = 17.48% (2,101 partial), 32 px = 16.84%.
- **Retained mesh (`TPUI_BENCH_CURTAIN_MESH=1`, `retained_mesh_frames`):** translucent alpha-126 fixture failed snapshot (3,128 channels); retained pane GPU buffers passed all 6 Radeon tests incl. translucent + paired conversation. 4 alternating 132f runs (60 retained f; high load spread orig `38.13–75.59 ms`, GPU p99 `34.32–149.28 µs`): CPU sum `67.15→45.00 ms`, GPU `3.37→3.68 ms`, CPU `336/1,466/2,618→238/1,042/1,945 µs`, GPU `22.16/38.06/87.58→22.42/38.70/92.84 µs`, ins `0.85/3.16/6.12→0.86/4.34/6.25M`, cyc `1.43/5.66/11.57→1.02/4.87/8.50M`, mesh p95 `1,235,232→55,344 B`, RSS `105,296→105,370 KiB`.
- **Control (`TPUI_BENCH_NO_CURTAIN=1`, `reveal_frames`):** 4 rotated runs (60 reveal f), delta over control: orig `+7.33 ms` CPU / `+285.0 µs` GPU; retained `+1.62 ms` (-78%; 1 neg, others `0.89–2.36`) / `+242.2 µs` (-15%); snapshot `+4.22 ms` (-42%) / `+162.0 µs` (-43%). Whole-frame p95 (orig/ret/ctrl/snap): CPU `658/653/471/595`, GPU `32.34/31.20/20.26/23.46 µs`. Capture batching reuses unclipped mesh VBO/IBO (planted clone failed; 1,345/1,345 digests matched).
- **Damage tracking (`TPUI_BENCH_DAMAGE=1`, 3 targets, 30% cutoff):** 64×64 tiles (4 runs): 92/132 partial (ctrl 124), drawn px 46.74M orig / 46.53M ret / 46.58M snap / 11.94M ctrl, added GPU `1.34 / 1.22 / 1.04 ms` (orig CPU `68.18–111.66`, ret `47.70–89.74 ms`, crossed 0). Corrected 6-switch (120 reveal f, 40-px rows): 54 partial / 78 full (all >30% cutoff, 0 invalidation/undescribed; ctrl 108/24); added CPU `42.10 / 6.92 (-84%) / 8.16 (-81%) ms`, added GPU `1.48 / 1.42 (-4%) / 1.22 (-17%) ms`, mesh p95 `1,235,232 → 55,344 B`:

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

- **Cutoff & shader stats (`TPUI_BENCH_DAMAGE_LIMIT`, `TPUI_BENCH_SHADER_STATS=1` on adapters with pipeline-stats support, separate from timing):** @ 30%, orig added `3.13M` VS / `259.4M` FS; retained `-67%` VS / `-0.4%` FS; snapshot `-83%` VS / `-13%` FS. @ 75%, orig +22 partial, `225.8M` FS / `4.38M` VS; snapshot `203.5M` FS (-22%). Timing (4 runs, queries off) 30%→50%→75% added GPU: orig `1.48→1.49→1.63`, ret `1.43→1.43→1.46`, snap `1.22→1.23→1.26 ms`; orig GPU `21.10/34.90/35.80 → 21.06/38.12/39.82 µs`, CPU `746/1,787/2,678 → 873/2,444/3,004 µs` (ins `5.29/10.14/15.47 → 5.61/10.14/15.47M`, cyc `3.76/8.47/13.22→4.08/11.23/14.65M`) → keep 30%.
- **Opaque aperture (`TPUI_BENCH_CURTAIN_OPAQUE_APERTURE=1`, `opaque_aperture_frames`; assumes outgoing covers backdrop and clips only shapes preceding outgoing draw):** 4 strips cover 5.07M px / 20f (24.2%); paired test matched over black/white at all 1,049,600 px. With retained mesh (120f): added GPU `1.42→1.01 ms` (orig `1.48`), FS `258.4→206.8M`, full redraws `78→90`, CPU `278/1,636/2,071→186/1,198/1,646 µs` (paired `-12.68..+18.35 ms`, inconclusive), GPU `21.08/33.20/34.60→19.58/21.68/21.88 µs`, ins `1.38/7.97/9.22→1.56/7.97/8.10M`, cyc `1.30/8.05/9.54→0.87/5.98/7.27M` (50%/75% stayed 90 full, `1.01 ms`). With snapshot @ 30%: added GPU `1.47` (orig) / `1.21` (snap) → `0.84 ms`, FS `259.2→174.6M`, GPU `20.94/34.58/35.80→16.80/21.52/29.22 µs`, CPU `677/1,523/2,082→246/1,444/1,646 µs`, ins `5.29/10.14/15.48→1.53/7.89/7.96M`, cyc `3.35/7.49/9.95→1.18/6.84/7.73M`.
- **Aperture damage (`TPUI_BENCH_APERTURE_DAMAGE=1`, `TPUI_BENCH_VERIFY_DAMAGE=1` run separately from timing, `TPUI_BENCH_APERTURE_PROJECT=1`):** recording damage pre-clip recovered 12 partial redraws, cutting FS `174.5→145.0M`, added GPU `0.833→0.819 ms` (orig `1.466`), added CPU `14.06→8.64 ms` (orig `52.31`), CPU `203/1,410/1,746 → 171/1,182/1,592 µs`, GPU `16.78/21.30/28.98 → 16.34/21.34/29.50 µs`, ins `1.53/7.89/7.96 → 1.31/7.89/7.97M`, cyc `0.95/6.70/8.59 → 0.81/5.65/6.87M`. Verify matched all 40+132f (54 partial) for both snapshot and retained. Projection passed 172f + planted-fault test, but @ 30% raised added GPU `0.820→0.836 ms` (@ 100% saved 19.6M FS / 0.048 ms, still `1.125 ms`). With damage off (full redraws): orig added `+0.576 ms` GPU, snapshot+aperture `-0.056 ms` vs full-redraw control (still adds vs partial control), paired CPU `9.77→8.74 ms`, CPU `254/1,161/1,504→132/1,302/1,777 µs`, GPU `20.24/34.02/35.14→19.28/21.32/29.42 µs`, ins `1.26/6.04/6.22 → 0.87/6.05/6.21M`, cyc `1.30/6.02/7.31 → 0.62/6.30/8.40M`.
- **Capture/upload (`TPUI_BENCH_CURTAIN_PROFILE=1`):** 6-switch capture `1.41 ms` orig / `1.50 ms` snap; bake `1.96 ms` vs retained upload `0.86 ms`; 120f overlay record `65 / 45 / 50 µs`. Display target differed `9,060 / 1,049,600 px` vs legacy outgoing (unbatched meshes: `7,216 px`). Borrowing outgoing meshes cut 6 uploads `1.155→0.889 ms` (1,345/1,345 digests; CPU `176/1,309/1,634→178/1,196/1,420 µs`, ins `1.38/7.97/9.23→1.38/7.97/9.21M`, cyc `0.85/6.54/8.05→0.84/6.00/6.95M`, GPU `20.96–20.98 / 33.92–34.68 µs`). Snapshot bake moves singly-owned buffers (planted clone failed). Single-texture batching shortcut: probe (80×256 quads) `606→299 µs` single-tex, `2,599→2,553 µs` mixed (planted fault failed); 6-switch capture `1.669→1.489 ms`, GPU sum `2.611→2.613 ms`, CPU `166/1,652/2,296→160/1,290/2,538 µs`, GPU `20.52/44.20/44.54→21.02/44.28/44.58 µs`, ins `1.31/7.97/14.96M`, cyc `0.83/8.22/11.10 → 0.80/6.07/11.68M`, 1,345/1,345 digests.
- **Flat Radeon profile & floor:** 1,320f @ 1,999 Hz: `ThemeChange` CPU `199/762/1,633`, GPU `19.2/31.3/33.9 µs`, tess `98.3 µs` p95, mesh `1,234,400 B` p95, unresolved libc `176/828`, RADV `75/828`; `Conversation` CPU `205/440/688`, GPU `19.6/20.1/20.6 µs`, tess `23.0 µs`, mesh `70,488 B`, libc `72/717`, RADV `83/717`. Empty pass floor (41 warm + 1,280 passes @ 1,280×820): load-only `18.5/58.6/141.2 µs` CPU, `0.24/0.24/0.24 µs` GPU; clear-only `17.5/43.8/68.0 µs` CPU, `1.60/1.64/1.68 µs` GPU (99% cut from ~111 / ~19.28 µs would need ~1.11 / ~0.193 µs).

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

Full 16-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

## Drawing without VSync

2026-12-29, `release`, 2322×1528 @ 120 Hz headless KWin, 320 agents (24 working), ABBA (on/off/off/on), 6 s/part, load 3-23 (on → off): FPS spinners `120, 120 → 7,277, 5,241`, chat hover `120, 120 → 5,676, 3,858`, scroll `120, 120 → 3,373, 4,155`, sidebar `120, 120 → 2,522, 3,119`, typing `120, 120 → 2,629, 2,671`; CPU `7, 6% → 143, 147%` core; GPU `drm-engine-gfx` `2, 2% → 41, 40%`. Display stays 120 Hz; draw threads non-RT (avoids core starvation); unfocused Wayland keeps refresh pace; live toggle works both ways; power/input latency unmeasured.

## Explorer row and tool diff hover prefetch

Linux work-count fixtures: 128-target sweep @ 20 ms/row starts 0 prefetches; 51 ms dwell starts 1 job/revision; warm revisit starts 0. Explorer cache hits open listings/previews with 0 daemon requests; board selects <=4 attachments from root + first 8 replies; diff checks first-draw syntax spans and counts UI-thread tokenization.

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

Capture loop updates 1/512 fixed counters/frame; worker drains counters and visits each tracked process once/sample (ring+cells capped at 512 KiB, 0 post-init allocs). Isolated 22M-tick loop (9950X, CPU 6, 3 alternating pairs): `4.67/4.67/5.11 → 7.75/7.86/7.63 ns`, ins `148→194`, cyc `24→41`. Background 2 s sampling regressed SW Vulkan scroll p95 (`1,988/1,605/1,765 → 3,536/2,791/2,205 µs`); history-only now waits ~8 s. Helper bench (45 reqs, 235 procs, incl. JSON; user+kernel CPU): detailed `2.69/2.58/2.71 s` vs history `1.48/1.58/12.84 s` (3rd run RSS `38,708` vs `15,728/15,556 KiB`). 8 s variant vs base (3 alternating `release`, 4 CPUs, Xvfb SW Vulkan 1050×780, 2 llvmpipe threads, Settings scroll/hover; p50/p95/p99 µs; render incl. present; no HW GPU):

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

Scroll p95 fell in all 3 pairs; hover p95 `+137/+597/-485 µs`; UI CPU p95 <500 µs (wall >1 ms SW); 1,363/1,363 digests matched with identical settings paths.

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

### Hover prefetch work counts

Linux [tab_prefetch/tests.rs](../../native/tpui/src/state/tab_prefetch/tests.rs): 40 targets @ 10 ms send 0 requests; 50 ms dwell sends 1 request (<=100 entries); image pass checks <=24 recent rows, <=8 images/batch (82-row fixture requests 3 recent, skips old; 100-attachment requests 8, 0 duplicates on re-hover); inline + attachment row heights match first vs later frames post-prefetch.

Linux [sidebar_prefetch/tests.rs](../../native/tpui/src/state/sidebar_prefetch/tests.rs): 50 rows @ 10 ms send 0 requests; settled agent/workspace/Inbox/Working row requests 1 page (<=100 entries) and warms image dims via tab preview cache; same-revision re-hover sends 0 duplicates; 50 settled rows cap cache at 32; warm Files/Schedules avoid 2nd click request; late prefetch cannot overwrite manual refresh.

## Spoken words in Vibe Mode

2026-12-29, Xvfb 1440×900 software Vulkan, 6 mock agents, mock mic, `bench-fast`, 2 overlapping runs @ load ~65 (per-0.5 s p50 ins / layout): music `3.80-3.83M / 0.50-0.67 ms`, Space held `3.84-4.05M / 0.56-0.82`, fly+pulse `4.06-4.37M / 0.61-0.86`, >=2 s after `4.07-4.25M / 0.48-0.68` (rises with record notes). UI CPU 1.5-2.8 ms/f (>1 ms); baseline & GPU unmeasured.

## Spoken Manager commands

2026-12-31. `Ctrl+Space` words stream while speaking; TPUI executes UI commands directly (Manager model previously took p50 7.8 s, min 3.3 s, max 20.0 s from message to first window action across 13 stored requests).

**Method:** `scripts/voice-command-bench.mts` feeds 60 Kokoro phrases (`native/tpui/testdata/voice-commands.json`, clean single voice; real speech misheard more often) to daemon dictation at speaking speed; `tpui --bench-voice FILE` (`bench` feature, `bench-fast`) replays into Manager prompt headlessly and checks action (excl. network/window/GPU):

```sh
(cd paseo && npx tsx ../scripts/voice-command-bench.mts --out DIR --device cpu --model parakeet-tdt-0.6b-v2-int8)
tpui --bench-voice DIR/parakeet-tdt-0.6b-v2-int8-cpu.json
```

ms (p50/p95/max), key release at end of last word (0) or +200 ms (negative = understood before phrase end; TPUI itself: 3–4 ms p50, <=22 ms max):

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

CPU depends on host load (none idle): Parakeet v2 @ load ~16 → 88/264 ms (p50/p95); Cohere Nano CPU @ load ~25 → 69/164/392 ms, @ load 65–80 → 1.6 s p50 / 28 s max. `transcribe.cpp` threads barrier-sync, so daemon uses `clamp(free_cores, 2, 6)` (Cohere Nano ms p50/p95/max by threads):

| Load | 1 | 2 | 3 | 4 | 6 | 8 | 16 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 41-60 | 366 / 682 / 712 | 226 / 599 / 976 | 180 / 1,373 / 2,276 | 175 / 1,573 / 11,368 | 148 / 1,669 / 13,680 | | |
| 33-48 | | | | | 133 / 204 / 212 | 122 / 198 / 243 | 157 / 26,058 / 41,460 |

**Rejected:** fixed 6/16 threads; fixed 160 ms silence wait (now 80–160 ms by model speed); `minimized` param on Vibe tool (`minimize_vibe` exists).

### Requests that go to the Manager model

7/13 requests began with a tool search, and others listed settings before changing one. Model now starts with 13 window tools (`plugins/paseo-manager/shared/quick-tools.ts`), and `manager_set_setting` lists common keys/values. Warmed Opus 5.6 session (default effort, 10 requests × 2, instant mock tools, timed until first actionable tool call excluding listings/dry runs and tool/window time; long stored chats @ 321K tokens took 2.4 s p50 first reply):

| | Before | After |
| --- | --- | --- |
| Six requests that finished in both, p50 / max | 6.2 / 10.7 s | 1.8 / 6.1 s |
| All ten, p50 / max | not comparable | 1.7 / 6.1 s |
| Requests that took one model step | 0 of 20 | 18 of 20 |

4 settings requests failed before (mock had no settings list). Low effort gave 2.4 vs 2.5 s p50 (6 reqs, all tools); Haiku 5.5 gave 1.7 s p50 but missed 1 request.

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

### Classic graph surfaces and rings

Rotating maps: `256×128 → 680×512` (10.625×); existing worker bakes RGBA atlas (`3→16 MiB`) once pre-warmup; small planets use lit discs + split ring sprites (100 distant ringed planets = 400 marks / 1 draw, 0 offscreen).

2026-12-30, `c9cd55f`, `cargo build --locked --release --features bench -j 16` (`native/tpui`, Linux 16C/32T, Mesa 26.3.3, no `ghostty-vt`), `TPUI_SCENES=GraphOrbit,GraphNear TPUI_FRAMES=600 target/release/tpui --bench-render` (1280×820 Vulkan, 320 agents, 1 per workspace, 160 talks, 360 warm + 600 f @ 16 ms, Near = 1.9× zoom). Before: layout 487/591 µs p50, tessellation 71/104 µs. Triples = p50/p95/p99 (ABABAB = 3-run median):

Full 10-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

Unpinned (load 96→86): RSS `196.8/207.9/198.0/199.1/198.7/196.9 MiB`; CPU p95 `1.053/1.015 ms`. Pinned (`taskset -c 8-11`, load 37→34): RSS `199.9, 200.2, 201.2, 200.8, 201.4, 200.7 MiB`, p50 improved 1.32×/1.47× CPU, 1.37×/1.26× GPU (only pinned met 1 ms p95; neither hit 2×). Med allocs `337→309` / `343→322`, egui mesh B `192,940→138,300` / `303,044→179,892` (excl. callback instances). Rejected 1st variant (unindexed sky grid, repeated extent calc, grainier; unpaired single 600f run): `798/1440 µs` CPU, `32.3/41.2 µs` GPU, `1.786/2.655M` ins. 943/943 non-graph digests matched (420 graph frames changed); `TPUI_SCRIPT=warm=0.6,graph.16=4,shot=18` (+`click.0.393.0.450=2,` for selection) showed no seams; 6-view GPU diff <=93/4,198,400 channels >3; planted uniform-refresh skip failed cache test.

### Live graph views

Guild Hall, Platinum, Sortie, Spydr retain `Pane::Page` (family index tracks graph/ws/agent/filter rev; lazy labels; planted history-invalidation fault fails test). Floating tooltip kept 1,143/1,150 Guild Hall frames live (20 agents, Xvfb); footer replaces it.

2026-12-30, Linux headless KWin 1280×840, 320 agents × 48 history, 2 alternating `bench-fast` pairs (3 s hover after 4 s + 3 s idle; both runs listed; RSS `138–143→137–144 MiB`; GPU/draw separate):

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

Cycle counts vary in both directions. Frames that rebuild the graph during history reads can exceed 1 ms. Guild Hall rebuilt its page 37 times in one 3 s idle sample (2,690 µs p95) and zero times in the other (861 µs p95).

The release run allows 12 s for histories, then measures 4 s idle and 4 s hover. Timings are p50/p95/p99 in µs. Layout is part of the UI frame. Draw includes the render thread’s waits through presentation. GPU time was unmeasured. These pointer-only measurements use the build from before the keyboard routing fix.

Full 8-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

## Sky of Vibe Mode

2026-12-29 (`c03a6e3`), load 7-14, `release --features bench`, 3840×2160 @ 120 Hz headless KWin, 320 agents, 2×ABBA (4×9 s min-max, before → after): UI `0.35-0.42→0.11-0.16` p50, `0.45-0.70→0.16-0.42` p95, `0.59-1.13→0.18-0.53 ms` p99, ins `3.85/4.36/4.38 → 0.95/1.13/1.13M`, cyc p50 `1.65-2.29→0.49-0.83M`, p95 `2.46-3.85→0.76-2.28M`, allocs `394→404`; draw thread `0.15-0.31/0.22-0.48/0.46-0.82 → 0.09-0.15/0.13-0.33/0.16-0.45 ms`; process GPU `fdinfo` `0.70-0.76 → 0.62-0.65 ms`/refresh.

[`sky.wgsl`](../../native/tpui/src/ui/vibe/sky/sky.wgsl) replaces 22-31K CPU vertices with GPU lists, 816 B/f uniforms, and 5 instanced draws in 1 pipeline (flares/needle/lens <1K vertices); [`corona.wgsl`](../../native/tpui/src/ui/vibe/sky/corona.wgsl) skips zero-power waves & clamps at zero-light edge; OpenGL & pre-compile wgpu stay CPU. 4 runs across other views stayed <=1% p50 ins (scroll 1.37-1.42M both).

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

## TPUI cold start

2026-12-31, `f989f8b0` vs candidate, portable x86-64 glibc 2.28 PGO `release`, alternating `--bench-startup-json` in headless KWin (default host, btrfs/NVMe, load 3–6; medians from launch):

Full 4-row table in [tpui-perf-log-tables.json](benchmarks/tpui-perf-log-tables.json).

Evicted = `posix_fadvise(POSIX_FADV_DONTNEED)` (leaves pages mapped by another process; shared libs/GPU driver/shader cache stay resident; VM host may cache disk).
- **Fonts:** [`font_cache.rs`](../../native/tpui/src/font_cache.rs) caches chosen files/mtimes/sizes/rendering in `~/.cache/tpui/fonts.json` (was 279/373 ms cold); background refresh after 5 s; full scan on first start, version/locale/font change, classic themes, or custom monospace font.
- **Order:** Vulkan instance/device/pipelines start pre-window ([`early.rs`](../../native/tpui/vendor/egui-wgpu/src/early.rs)); first-frame glyphs raster on font thread; hardware GPU skips Mesa SW/LLVM; titlebar/clipboard off critical path.
- **Layout:** [`tpui-link.ts`](../../scripts/tpui-link.ts) groups 12.0 MB startup code (previously scattered across 80 MB where btrfs reads up to 4 MB/fault) and isolates >=32 KB blobs (unprofiled binary-evicted `73.7→54.7 ms`).
- **Floor & rejected:** Vulkan loader+driver floor = 11–15 ms (1% target impossible). Rejected: `posix_fadvise` readahead (`47.4→47.3–48.1 ms`, +1–3 ms call); deferring `tp`/`git`/`bwrap` (`98→99 ms`); packed relocs (needs glibc 2.36; reloc 0.6–1.5 ms); fixed load address (loses ASLR).
- **Checks:** 2,842 desktop + 50 mobile Linux tests; 6 planted faults in font cache and driver selection caught; 1st/2nd start PNGs match across Vulkan/GL/`WGPU_BACKEND=gl`/no-Vulkan; 1,363/1,363 digests match in same folder (5/5 repeats; 1 earlier busy-VM diff `chat.CollapseTurns.Detailed 3` non-repro). Unmeasured: other GPUs, reboot, Windows/macOS (only window+font thread apply there).

Run: `TPUI_LAUNCH_NS=<monotonic ns> tpui --bench-startup-json --url ws://127.0.0.1:9/ws`.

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

`make tpui TPUI_PGO=1` trains on `scripts/tpui-session.ts` (Xvfb + stand-in daemon) & `--bench-digest` (needs Bun, Xvfb, Weston, Vulkan/Mesa, `llvm-profdata` via `rustup component add llvm-tools`; 23 vs 14 min on 4-core VM; portable x86-64, unlike host-CPU `scripts/build-tpui-pgo.ts`). On Linux it also records starts under X11 and Wayland, and [`tpui-link.ts`](../../scripts/tpui-link.ts) puts what they run [together in the file](#tpui-cold-start).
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

## Composer Markdown delimiter scan

Linux (9950X, Rust 1.101.0 `rustc -O`, 3 pairs, 100 warm + 1K samples): [markdown.rs](../../native/tpui/src/ui/composer/markdown.rs) reuses 1 emphasis stack/scan: 65,520 B prose `67/85/111 µs` (per-line alloc `60/73/140`), 65,518 B / 12,784 matched delimiters `172/208/257 µs` (`183/241/469`). Scan only; frame/GPU unmeasured.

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

## Lightbox and palette prefetch

50 ms dwell triggers prefetch on the hovered chat/board thumbnail or highlighted palette row using the existing image worker. Lightbox cache: 3 textures <=4,194,304 px each (48 MiB RGBA), 1 decode in flight, <=8 MiB encoded/source. Palette reuses tab prefetch limits (100 entries, 24-row window, 8 images, 32 batches). Linux work-count tests verify 0 requests <50 ms, 1 on settle, 0 on warm hit, LRU eviction on 4th insert, and native-size first draw; frame/GPU cost unmeasured.
