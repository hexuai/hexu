# hexu-ui Performance: Frame Budgets, Scaling, and Flamegraphs

Desktop startup, memory, frame costs, scaling.

[Docs](../README.md) · [Measurement log](performance.md#measurement-log) · [Method](#methodology-and-invariants) · [Frames](#1-whole-frame-latency-retained-gpu-panels-paners) · [Scaling](#2-algorithmic-scaling-n--1-to-100000) · [Flamegraphs](#interactive-flamegraph-and-regression-index) · [Reproduction](#reproduction)

## Full-Stack Comparison: Electron UI vs hexu-ui (`sortie` VM)

2026-12-29, quiet 4-core Xeon `sortie` VM (Linux `6.12`, Xvfb `1280×800`, 1200×800 window, isolated `PASEO_HOME`), Paseo `v0.23.0`, med 3 alternating A/B/C rounds: **Plain+Electron** (`@getpaseo/cli@0.23.0` Node `v24.22.3` + `Paseo-0.23.0-x64.tar.gz` Electron 44), **Node+hexu-ui** (same daemon + `hexu-ui` `v0.23.0-tp-6`), **Native+hexu-ui** (Porffor daemon + `hexu-ui` `v0.23.0-tp-6`).

| Metric | Plain + Electron | Node + hexu-ui | Native + hexu-ui |
| --- | ---: | ---: | ---: |
| UI mapped / ready+WS | 375.6 / 1,512.8 ms | 75.3 / 137.9 ms | **71.0 / 133.3 ms** |
| UI startup CPU | 2,370 ms | 150 ms | **130 ms** |
| Daemon cold start (wall / CPU) | 2,204.8 / 2,640 ms | 2,106.4 / 2,500 ms | **627.5 / 820 ms** |
| Combined cold start | 3,717.6 ms | 2,244.3 ms | **765.1 ms** |
| UI steady RAM (RSS / PSS) | 679.5 / 373.4 MB | 161.2 / 121.9 MB | **161.6 / 122.5 MB** |
| Daemon steady RAM (RSS / PSS) | 495.5 / 347.7 MB | 493.3 / 345.6 MB | **193.9 / 177.0 MB** |
| **Combined RAM (RSS / PSS)** | **1,175.1 / 721.2 MB** | **655.2 / 468.3 MB** | **355.5 / 299.5 MB** |
| Procs (UI / threads) | 10 (6 / 61) | 5 (1 / 22) | **4 (1 / 22)** |
| Unpacked (UI / stack) | 503.7 / 1,132.3 MB | 98.2 / 726.8 MB | **98.2 / 379.7 MB** |

No GPU → Mesa `llvmpipe` OpenGL (adds SW RSS/CPU). Real-GPU figures follow.

## Cold start

2026-12-31, PGO release, default host: The first frame is drawn 23.9 ms after launch with the files in memory (51.2 ms before), and after 41.3 ms with the binary and the fonts read from disk (300.4 ms before).

### Profile-guided release measurements

2026-12-31, `f989f8b0` vs the changes below, both PGO `release` builds as CI makes them (portable x86-64, glibc 2.28), alternating starts of `--bench-startup-json` in a private headless KWin on the default host (btrfs on NVMe, load 3-6). Times are medians from the launch of the process:

| Files | Runs | First frame drawn | Window shown and closed |
| --- | ---: | ---: | ---: |
| In memory | 21 | `51.2 → 23.9 ms` (-53%) | `56.9 → 40.4 ms` |
| Binary and `/usr/share/fonts` evicted | 15 | `300.4 → 41.3 ms` (-86%) | `304.9 → 55.4 ms` |
| Only the binary evicted | 15 | `96.1 → 45.5 ms` (-53%) | `100.7 → 62.0 ms` |
| `drop_caches` before each start, `sortie` VM, Xvfb, software Vulkan | 11 | `131.9 → 96.9 ms` (-27%) | `180.8 → 145.7 ms` |

Evicted means `posix_fadvise(POSIX_FADV_DONTNEED)`, which leaves pages that another process maps. Shared libraries, the GPU driver and its shader cache stay in memory, so a start after a reboot takes longer. The host of the VM may keep the disk of the VM in memory.

- **Fonts:** a start read the headers of all installed fonts (279 of 373 ms with cold files). [`font_cache.rs`](https://github.com/hexuai/hexu-ui/blob/main/src/font_cache.rs) keeps the chosen files, their sizes and times, and how the desktop draws text in `~/.cache/hexu-ui/fonts.json`. 5 s after the start a thread looks again and applies what is new. The first start, one after a change of version, language or a chosen font file, and classic themes search as before. A chosen installed monospaced font also searches all fonts.
- **Order of work:** the Vulkan instance, device and pipelines start before the window ([`early.rs`](https://github.com/hexuai/hexu-ui/blob/main/vendor/egui-wgpu/src/early.rs)), and the letters of the first frame are drawn on the font thread. With a graphics card, the loader skips the software driver of Mesa and its LLVM. Title bar settings and the clipboard no longer hold up the window.
- **File layout:** [`hexu-ui-link.ts`](https://github.com/hexuai/hexu-ui/blob/main/scripts/hexu-ui-link.ts) puts the 12.0 MB of functions that recorded starts run next to each other, and embedded files of 32 KB or more apart from small constants. Without it these functions lie all over 80 MB of code, and btrfs reads up to 4 MB around each page fault. Unprofiled builds, only the binary evicted: first draw `73.7 → 54.7 ms`.
- **Floor:** the Vulkan loader and driver alone take 11-15 ms in a C program, so a new process with a GPU window cannot start in 1% of the time before.
- **Rejected:** reading the start functions ahead with `posix_fadvise` (`47.4 → 47.3-48.1 ms`; the request itself costs 1-3 ms); starting `hexu`, `git` and `bwrap` later (`98 → 99 ms`); packed relocations (need glibc 2.36; relocating takes 0.6-1.5 ms); a fixed load address (gives up address randomization).
- **Checks:** 2,842 desktop and 50 mobile tests passed on Linux; six planted faults in the font cache and driver choice each failed a test. Screenshots of a first and a second start match pixel for pixel with Vulkan, OpenGL, `WGPU_BACKEND=gl` and no Vulkan driver. All 1,363 `--bench-digest` frames match when both builds run in the same folder (5 of 5 repeats each). An earlier run of the new build on a busy VM had 1 different frame (`chat.CollapseTurns.Detailed 3`), which did not come back; its cause is unknown.
- **Not measured:** other GPUs, a reboot, Windows and macOS. Only the window and font thread changes apply there: the font cache, the early GPU setup, the driver choice and the file layout are for Linux.

Run: `HEXU_UI_LAUNCH_NS=<monotonic ns> hexu-ui --bench-startup-json --url ws://127.0.0.1:9/ws`.

### Startup follow-up (`0d7e546e`+)

Non-PGO `release` builds on Linux (Ryzen 9 9950X, Radeon RX 7900 XTX, Wayland, Rust 1.101.0, `HEXU_UI_NO_BUILTIN_PLUGINS=1`, cached `fonts.json`, `setupPending: false`).

- **Shipped changes:** skip decoding `eframe`'s default PNG icon on Linux ([`epi_integration.rs`](https://github.com/hexuai/hexu-ui/blob/main/vendor/eframe/src/native/epi_integration.rs)); hand `wgpu::Instance` out of [`early.rs`](https://github.com/hexuai/hexu-ui/blob/main/vendor/egui-wgpu/src/early.rs) before adapter/device/renderer creation so surface creation overlaps (always calling `done()` via a drop guard, and retrying with a fresh unfiltered instance in [`winit.rs`](https://github.com/hexuai/hexu-ui/blob/main/vendor/egui-wgpu/src/winit.rs) when the first `create_normal_surface`, `take_gpu()`, or `render_state_of` fails); create `egui-wgpu`'s general, software, and clear pipelines lazily ([`renderer.rs`](https://github.com/hexuai/hexu-ui/blob/main/vendor/egui-wgpu/src/renderer.rs), `Renderer::new_with_software`); preload the expected `pixels_per_point` first in [`icon_atlas.rs`](https://github.com/hexuai/hexu-ui/blob/main/src/icon_atlas.rs), then flush remaining distinct common desktop scales (`1.0`, `2.0`, `1.25`, `1.5`) incrementally so stale saved scales still hit; pre-warm ASCII glyphs only for the three shell UI weights (`Regular`, `Medium`, `SemiBold`). OS system font fallback (`system_font_fallback: true`) and Vulkan layer selection (`vulkan_drivers.rs` only sets `VK_LOADER_DRIVERS_DISABLE=*lvp*`) stay at their defaults.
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

## Methodology and Invariants

1 ms p50/p95 UI budget (layout, tessellation, upload, submit). `perf_event_open` (`instructions:u`, `cycles:u`, `cache-misses:u`, `branch-misses:u`) + global allocator on Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`, RX 7900). Exactness: `--bench-digest`, per-key cache tests, `HEXU_UI_SHOTS` pairs.

## 1. Whole-Frame Latency: Retained GPU Panels (`pane.rs`)

Linux offloads upload/submit/present to render thread. PGO @ load 9-13: UI CPU med p50 `0.37-0.63`, p95 `0.68-0.89 ms` (`1.01` typing); load 8-10: all p95 <=0.91 ms (3 runs); load >=27: p95 `1.1-2.2 ms` ([details](performance.md#hexu-ui-frame-time-with-a-thread-that-draws)).

### Before the thread that draws

[Details](performance.md#hexu-ui-frame-time-after-64fff24) (excl. acquire/submit/present): idle/hover/scroll/sidebar/typing p50 `1.15-2.06 → 0.47-1.44 ms`, 2.2-4.1× fewer ins.

![hexu-ui whole-frame cost before and after retained GPU panels](../images/charts/perf-hexu-ui-frametime.svg)

### Release frame measurements

Baseline [#249](https://github.com/hexuai/hexu/pull/249) (`fc5f9cde`) → optimized. Shared Linux 7.3.10 host, Ryzen 9 7950X, Radeon RX 7900 XTX, Mesa 26.3.2, Rust 1.100.1. Locked `bench` releases, 3 GiB process limit, no swap, 40 warmup frames per run. Frame results use medians of three alternating pairs (optimized first at 960 frames). LongChat at 1,920 frames uses four pairs, two per order.

[Render cases](https://github.com/hexuai/hexu-ui/blob/main/src/bench/render.rs) · four logical CPUs, 1280×820 pixels, p50/p95/p99. CPU spans layout through submission, GPU only the render pass.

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

- Both scenes traverse the full strip for geometry and input. Over 480 frames, OpenTabs (500 ungrouped tabs) cut allocations/frame from 4,493/4,626/4,795 to 1,450/1,583/1,752. GroupedTabs (2,000 tabs, all but one collapsed into one chip) cut median allocations from 4,408 to 2,404.
- Compare equal run lengths because conversation repaint frequency varies. OpenTabs GPU p95 rose at 480 frames despite unchanged shape, job and mesh byte percentiles, then recovered at 960. LongChat showed no consistent gain. CPU p95 rose at 480 despite nearly identical instruction counts, CPU p99 rose at 960 and fell slightly vs baseline at 1,920, where both CPU and GPU p95 remained higher.
- Peak RSS (KiB) · six scenes 187,112 → 185,140, four 480-frame scenes 187,452 → 185,728, two 960-frame scenes 145,592 → 144,112, separate LongChat 145,142 → 144,398.
- All 1,363 frame digests matched. Xvfb/glow task board and command palette screenshots were byte-identical across builds and retained/fresh draws. Both X11 sessions logged two BadWindow messages on exit. Seven guards caught all seven injected faults in a test copy. Disabling the culling guard painted 256 titles across 920 pixels, failing visibility.

## 2. Algorithmic Scaling (`N = 1` to `100,000`)

`8dd4e99→b4a6358`, 22 workloads ([report](benchmarks/hexu-ui-perf.html), [JSON](benchmarks/hexu-ui-perf.json), [changes](performance.md#key-architectural-and-algorithmic-changes)); ins @ 10K (bounded @ 100K): `update.agent` 125.1× (`179.12→1.43M`), `update.workspace` 99.1× (`131.27→1.33M`, O(N)→O(log N)); `palette.idle` 25.8× (`46.69→1.81M`), `frame.sidebar` 5.2× (O(N)→O(1)); `history.load` 6.4× (O(N²)→O(N)); `frame.board` 7.3×; `palette.type` 4.0×; `stream.code` 3.7× @ 100 KB (O(doc)→O(delta)); `find.type` 34.8× (`226.1→10.6→6.50M`, O(rows×matches)→O(rows+matches)).

![hexu-ui log-log algorithmic scaling curves](../images/charts/perf-hexu-ui-scaling.svg)

**Import page (`0e0081b`, visible rows, re-sorts on filter):** `10/1K/10K` (ins, CPU): `frame.import` `1.37M(0.16ms)/1.42M(0.16)/1.48M(0.22)`; `import.type` `1.80M(0.27)/2.05M(0.36)/3.96M(0.87)`. Whole frames (600 sessions, 2419×1623, 320 agents, 1×6-8 s @ load 67-118; >1 ms; calm unmeasured; repaints/f unlike `pane.rs`, 2.4× idle ins vs chat; p50/p95 ms, import vs chat): spinners `1.46/2.61`(3.35M) vs `0.93/1.71`(1.41M); hover `1.99/2.97`(3.43M) vs `1.55/2.67`(1.79M); scroll `1.78/2.62`(3.60M) vs `1.76/2.59`(2.70M).

[Scaling report](benchmarks/hexu-ui-scale.html) ([JSON](benchmarks/hexu-ui-scale.json)): text layout cache, streaming Markdown, workspace index rebuilds (`M` measured, `P` projected).

**Pickers/streaming/skills:** [Pickers/web timing](../research/picker-performance.md) ([report](benchmarks/hexu-ui-pickers.html)): @ 10K empty split 381×, `@` 7.8×, `@task` 5.5×; `deriveStreamTurnTiming` 13.7×. Skills (`hexu-ui/src/skills.rs`): `inotify`, reused `PathBuf`+`FileStamp`, lockstep dedup, lazy Hygiene, precomputed haystacks cut warm rescan `63.15→0.0293 ms` (2,155×; 158 skills, 38 dup groups).

![Measured speedups across hexu-ui, pickers, Find, streaming, and skills](../images/charts/perf-hexu-ui-speedups.svg)

### Large workspace operations

These Linux `rustc -O` models measure individual operations outside the frame loop. Workspace measurements exclude drawing and restoring the incoming workspace. Socket measurements exclude kernel I/O and decoding.

| Operation | Time µs | Allocated bytes |
| --- | ---: | ---: |
| Save outgoing Explorer data, 100,000 diff lines and 10,000 files | 6,912 → 0.28 | 12,028,261 → 1,112 |
| Same operation, 1,000 diff lines and 100 files | 26.02 → 0.16 | 119,977 → 1,112 |
| Plan history loads, 10,000 agents in one workspace and 48 tabs | 1,791 → 344 | 1,777,644 → 21,334 |
| Same agent count, 5,000 in the workspace and 500 tabs | 10,616 → 442 | 1,682,660 → 79,614 |

- [Explorer](https://github.com/hexuai/hexu-ui/blob/main/src/state/explorer.rs) moves discarded trees and diffs into the LRU. Switching scopes still copies a snapshot because two scopes can resolve to the same live comparison. Five alternating pairs of 21 fixtures used the extracted save methods. Large-case instructions dropped from 53.78M to 1,605 and cycles from 18.32M to 1,868.
- [History planning](https://github.com/hexuai/hexu-ui/blob/main/src/state/history.rs) keeps the best 128 ranked candidates and all open tabs. The daemon takes up to 48 additional agents. The local cache prefers the active workspace. Five alternating pairs used precomputed status, constant fetch limits and no I/O. The 48-tab case used 25 calls per run and the 500-tab case used two.
- [Socket buffering](https://github.com/hexuai/hexu-ui/blob/main/src/daemon_socket.rs) advances a cursor and compacts partial frames on refill. A burst of 128 × 64-byte frames moves zero unread bytes, down from 520,192. In three alternating pairs of 1,000 groups of 20 ready 8 KiB reads, p50/p95/p99 µs fell from 4.05/4.21/4.35 to 0.50/0.54/0.70. One 8 KiB frame was flat at 0.224 → 0.223 µs p50. Delaying the buffer reset until refill was rejected after a 359 → 381 ns single-frame pilot.

## 3. Differential CPU Flamegraphs

Sampled `instructions:u`, identical inputs/ops (width = base, blue = cut, red = hotter).

![hexu-ui differential CPU flamegraphs](../images/charts/perf-flamegraph-hexu-ui.svg)

### Interactive Flamegraph and Regression Index

Base → candidate samples (10K unless noted):
- `palette.idle` `558→13` ([HTML](benchmarks/hexu-ui-palette-flamegraph.html), [JSON](benchmarks/hexu-ui-palette-flamegraph.json)) · `frame.board` `799→21` ([HTML](benchmarks/hexu-ui-frame-board-flamegraph.html), [JSON](benchmarks/hexu-ui-frame-board-flamegraph.json)) · `find.type` `2,599→121` ([HTML](benchmarks/hexu-ui-find-flamegraph.html), [JSON](benchmarks/hexu-ui-find-flamegraph.json))
- `update.workspace` `579→30` ([HTML](benchmarks/hexu-ui-update-workspace-flamegraph.html), [JSON](benchmarks/hexu-ui-update-workspace-flamegraph.json)) · `history.load` `948→142` ([HTML](benchmarks/hexu-ui-history-flamegraph.html), [JSON](benchmarks/hexu-ui-history-flamegraph.json)) · `stream.code` (100 KB) `10,853→1,801` ([HTML](benchmarks/hexu-ui-stream-code-flamegraph.html), [JSON](benchmarks/hexu-ui-stream-code-flamegraph.json)) · `frame.hover` `84→102` noise ([HTML](benchmarks/hexu-ui-frame-hover-flamegraph.html), [JSON](benchmarks/hexu-ui-frame-hover-flamegraph.json))
- [Picker profiles](../research/picker-performance.md#profiles) (10K empty split/`@`/`@task`); [desktop sweep](../research/picker-performance.md#verification-and-remaining-costs) (25 workloads).

## Reproduction

Repo root, `bench`-feature binaries (`hexu-ui-profile.sh` needs Linux `perf`):

```sh
bun scripts/perf-charts.ts
HEXU_UI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench-build>  # HEXU_UI_PANES=0 for baseline
python3 ../hexu-ui/scripts/hexu-ui-scale-report.py --run Before=<old-bin> After=<new-bin>
../hexu-ui/scripts/hexu-ui-profile.sh <bench-build> update.workspace=10000 after.data
```
