# Performance

## Performance Document Set

- [TPUI frame budgets, scaling and flamegraphs](performance-tpui.md): retained GPU panels, `N = 1` to `100K` scaling, Find, Markdown, skills ([report](benchmarks/tpui-perf.html), [JSON](benchmarks/tpui-perf.json), [flamegraphs](performance-tpui.md#interactive-flamegraph-and-regression-index))
- [Native Porffor runtime and subsystems](performance-runtime.md): comparison with Node, patches 24-26, PTY, `node:sqlite` cache, `native/xterm` ([flamegraph](benchmarks/porffor-flamegraph.html), [primitive sweep](benchmarks/porffor-primitive-sweep.html), [PTY JSON](benchmarks/porffor-pty-bench.json))
- [Desktop pickers and web turn timing](../research/picker-performance.md) ([report](benchmarks/tpui-pickers.html), [desktop check](benchmarks/tpui-desktop-check.html), [profiles](benchmarks/picker-profiles/))
- [SQLite 3.55.0 vs libSQL vs Turso 0.8.4](../research/turso-vs-sqlite.md) ([report](benchmarks/turso-vs-sqlite.html), [JSON](benchmarks/turso-vs-sqlite.json))
- [Transcription benchmark](../research/transcription-benchmark.md) ([script](../../scripts/stt-benchmark-lab.ts))

`bun scripts/perf-charts.ts` redraws the SVG figures from saved JSON:
[frame time](../images/charts/perf-tpui-frametime.svg),
[TPUI scaling](../images/charts/perf-tpui-scaling.svg), [TPUI speedups](../images/charts/perf-tpui-speedups.svg),
[runtime](../images/charts/perf-runtime-comparison.svg), [TPUI flamegraphs](../images/charts/perf-flamegraph-tpui.svg),
[Porffor flamegraph](../images/charts/perf-flamegraph-porffor.svg),
[speech & storage](../images/charts/perf-speech-and-storage.svg). The README charts ([light](../images/charts/perf-readme-light.svg),
[dark](../images/charts/perf-readme-dark.svg)) use the full-stack medians in [performance-tpui.md](performance-tpui.md).

In sections dated 2026-12-28 and 2026-12-29, the host is, unless stated otherwise, a shared Ryzen 9 9950X (16C/32T, Linux `7.4.0-6-cachyos`) with a Radeon RX 7900, and "load" is its load average. `M` counts millions of instructions.

---

## Daemon latency with a large heap

A full garbage collection used to stop the daemon for as long as it took to mark the whole heap. On Linux,
patch `35` marks heaps above 32 MB in a forked copy, and the daemon frees memory in slices of about 0.5 ms.

2026-12-29, 4-core `sortie` VM, `scripts/porffor-latency.mjs`: 2,000 agents, 12 streaming turns, 12 clients. For the
test, the worker also held 800 MB of live objects and allocated 20 MB/s. Three alternating runs of 60 s, ping round trip:

| | Before | After |
| --- | ---: | ---: |
| Longest | 733, 730, 845 ms | 35, 42, 43 ms |
| Pings over 50 ms | 2, 6, 2 | 0, 0, 0 |
| p99 | 10.4, 13.7, 10.1 ms | 12.4, 12.8, 11.0 ms |
| p95 | 3.7, 4.3, 3.7 ms | 4.8, 4.3, 4.5 ms |
| Pings over 2 ms | 9.8, 9.3, 9.1% | 11.6, 11.3, 11.6% |
| Worker CPU, share of a core | 27, 24, 28% | 30, 30, 30% |

These pings were timed on the event loop of the twelve clients, so the p95, p99 and 2 ms rows include delay of the
test itself. The probe now has its own thread. With it, on a VM that lost a third of its CPU time to other machines,
the longest ping was 1,266 to 1,473 ms before and 168, 201 and 1,027 ms after.

The longest ping also depends on the disk. On a desktop with a busy btrfs disk it was 170 to 1,638 ms before and 691 to
1,334 ms after: the daemon syncs `paseo.db` on its main thread. In a trace of 60 s, every stop over 60 ms was such a wait,
and none was a garbage collection.

Pings over 2 ms remain. Collections of new objects run more often, because the nursery is 8 MB instead of up to
32 MB. The snapshot itself stops the daemon while the kernel copies its page tables: about 25 ms per GB of memory on a
Ryzen 9 9950X.

A daemon in daily use, at 0.9 to 1.2 GB, had a median event-loop p99 of 178 to 246 ms before the patch. Pinged at 0.8 GB
for 40 s, twice, it answered with a p95 of 0.3 and 0.5 ms; 1.0 and 1.6% of the pings took over 2 ms, up to 165 ms. The
effect of the patch there has not been measured.

`make porffor-gc-pause-check` checks that no reachable object is lost during background collections. In its two parts,
the longest timer delay fell from 57 to 15 ms and from 85 to 16 ms; p99 rose from 0.8 to 4.3 ms and from 2.1 to 6.5 ms.

### Database syncs

SQLite copies its log into `paseo.db` inside the commit that crosses a limit, and syncs both files there. Paseo moves this
to a worker thread, which a Porffor program cannot start. In Linux programs,
[sqlite-checkpoint.c](../../native/static/sqlite-checkpoint.c) now does it on a native thread, once the log exceeds
64 MB. Above 256 MB the main thread copies it.

Nine pairs of runs of 10 or 12 s, commits of 40 KB every 2 ms, on a desktop with a busy btrfs disk:

| | On the writer's thread | On a thread of its own |
| --- | ---: | ---: |
| Longest commit, median (range) | 256 ms (23 to 3,244) | 65 ms (31 to 657) |
| Time in commits over 2 ms, all runs | 19.8 s | 8.3 s |

In three of the nine pairs, the total time was higher with the thread.

In the daemon, with the load of the table above, the longest pings of four runs were 92, 174, 231 and 1,067 ms. The main thread still
writes to the log, and a write waits while btrfs saves the same page. It also syncs once whenever the log starts over.

### Child processes

libuv looks up the function that sets a child's working directory with `dlsym`, which fails in a static program. Each
such child then started with `fork`. [libuv-spawn-chdir.patch](../../native/static/libuv-spawn-chdir.patch) links the
function, so `posix_spawn` is used. Starting `sh` in another directory from a process of 1,000 MB fell from 38.4 to
1.5 ms on average (50 starts). libuv's process, signal and pipe tests give the same results with and without it.

### Rejected

- **Nursery of 2 or 4 MB:** at 1 GB, 257 to 263 and 134 to 137 of about 2,000 rounds were over 2 ms, against 73 to 74 with 8 MB.
- **Log without copy-on-write (`FS_NOCOW_FL`) on btrfs:** the longest commit was 72 to 874 ms, against 31 to 657 ms without it.
- **Skipping clean cards 64 at a time:** 932 against 955 ms, within the spread.
- **Huge pages, merged after each collection:** the fork of 512 MB fell from 6.4 to 0.3 ms on Linux 7.4, but one merge
  took 13 ms. On Linux 6.12 at least 47% of the merges failed, and one took 44 ms.

---

## Drawing without VSync

2026-12-29, `release`, 2322×1528 at 120 Hz in headless
KWin, 320 agents (24 working). One binary with **Settings → Appearance → VSync** on, off, off, on, 6 s
per part, load 3 to 23. Frames drawn per second:

| Part | VSync on | VSync off |
| --- | ---: | ---: |
| Only spinners move | 120, 120 | 7,277, 5,241 |
| Pointer over the conversation | 120, 120 | 5,676, 3,858 |
| Scrolling | 120, 120 | 3,373, 4,155 |
| Pointer over the sidebar | 120, 120 | 2,522, 3,119 |
| Typing | 120, 120 | 2,629, 2,671 |
| Process CPU, share of a core | 7, 6% | 143, 147% |
| GPU time (`drm-engine-gfx`) | 2, 2% | 41, 40% |

The display still shows 120. The two drawing threads hardly wait then, so they are not real-time:
they would starve other threads on their cores. On Wayland a window without focus keeps to the refreshes. The switch changed
rate and priority of both threads in the running window, in both
directions. Power and input latency were not measured.

## Drawing only what changed

2026-12-30, Ryzen 9 9950X with a Radeon RX 7900 XTX (Mesa 26.3.3), `release` builds, a window of 2419×1623 at
60 frames a second in headless KWin, `0bc0550` against the same commit with the change. Each image
of the swapchain keeps what was drawn on it. The next frame for that image draws only the rectangles that
differ ([`damage.rs`](../../native/tpui/vendor/egui-wgpu/src/damage.rs)).

GPU cache counters of one frame in which only spinners and a text move, from two RGP traces of each build.
They count all work of the GPU during that frame, also that of the compositor:

| | Before | After | |
| --- | ---: | ---: | ---: |
| Requests to the L0 cache | 2.72 M, 2.72 M | 0.14 M, 0.14 M | 19 times fewer |
| L1 misses | 392 k, 393 k | 31 k, 30 k | 13 times fewer |
| L2 misses | 313 k, 314 k | 18.6 k, 18.1 k | 17 times fewer |
| Read by shaders | 5.5, 5.6 MB | 0.75, 0.72 MB | 7 times less |
| Written | 6.6, 6.6 MB | 0.30, 0.30 MB | 22 times less |

Medians of three runs each in turns, with the range of the three in brackets, host load 7 to 21. The cycles and times vary more
between runs than between the builds, except for the GPU time while idle:

| | Idle before | Idle after | Scrolling before | Scrolling after |
| --- | ---: | ---: | ---: | ---: |
| UI thread, p50 / p95 / p99 in ms | 0.33 / 0.61 / 0.97 | 0.34 / 0.75 / 1.00 | 0.72 / 1.20 / 1.49 | 0.66 / 1.06 / 1.48 |
| UI thread, k instructions | 436 | 457 | 1,123 | 1,142 |
| Render thread, k instructions | 491 | 717 | 568 | 634 |
| Render thread, k cycles | 1,482 (726 to 1,680) | 1,530 (819 to 1,902) | 1,517 (1,022 to 1,718) | 955 (948 to 1,930) |
| CPU cache misses of the process, k | 66 (62 to 67) | 69 (55 to 70) | 90 (86 to 91) | 87 (86 to 91) |
| GPU time (`drm-engine-gfx`), µs per frame | 255 (213 to 271) | 172 (103 to 179) | 235 (211 to 286) | 241 (203 to 280) |

- The render thread runs 46% more instructions while idle to find the changes. CPU cache misses do not change.
  A C program that only shows such frames through Vulkan and Wayland has 13.8 k misses per frame, which leaves
  a factor of 5 at most as long as something moves.
- Frames that change more than 30% of the window are drawn whole. Scrolling therefore gains nothing: with half
  of the window drawn again, the GPU took as long as for all of it.
- Only Vulkan drivers of Mesa on Linux take part, and only the one for this Radeon was tried on a real GPU.
  `TPUI_DAMAGE=0` turns it off.

### Checks

- A build that also draws each such frame whole and compares the pixels: 0 of 55,300 frames differ since the fill has
  blending, over all pages, in the light, Liquid Glass, Vista and Windows 2000 themes, zen mode, and at a scale of 1.3.
- `drawing_what_changed_gives_the_same_pixels_as_drawing_all` does the same on the software driver, at three
  scales. Nine planted faults each fail it or a test of `damage.rs`.
- `--bench-digest`: none of 1,345 frames differs. It does not see this change, which comes after it.

### Tried and rejected

- A fill without blending before the draws of a rectangle. In the same pass, the fill sometimes landed over a
  few pixels of the next draw: 82 of 3,200 frames had a hole of 2×2 or 4×2 pixels. With blending on and a blend
  constant of zero it was 0 of 3,200. Rectangles in whole blocks of 8×8 pixels only made it rarer (1 of 4,000).
- Comparing all triangles in each frame: 1.87 M instructions on the render thread while idle, 3.5 M while
  scrolling. Kept panels now compare as one, and their parts only when they differ.
- 16 rectangles with less joined: half the L0 requests and L2 misses of now (70 k and 10.5 k, one trace
  of a `bench-fast` build), for more commands on the render thread.

## Motion and interactions at 120 Hz

2026-12-29, `release`, 3840×2160 at 120 Hz in
headless KWin, 320 agents (24 working). A `TPUI_SCRIPT` of 120 parts uses keys, clicks, wheel, drags and
almost all pages. `ecef241` with only the new measuring code against all changes,
three alternating runs each, load 30 to 100.

| | Before | After |
| --- | ---: | ---: |
| Refreshes without a new frame while something moves, after the first 12 s | 9,312 of 31,264 | 372 of 40,360 |
| The same in the first 12 s | 520–536 | 13–21 |
| Most instructions in one frame after the first 12 s | 207 M | 47 M |

Before, spinners moved 60 times a second on purpose, so every second refresh had no new frame: most of the first row, not
stutters. Of the remaining 372, 131 are in the agent graph
(22 M instructions per frame); the rest vary between runs. On a calmer
host, without the last change below, it was 6 of 40,578.

Slowest frame of an action, in instructions because times followed the load:

| Action | Before | After |
| --- | ---: | ---: |
| Start Vibe Mode | 207 M | 42 M |
| Close a tab | 94–95 M | 39 M |
| Open the task board | 90 M | 38 M |
| Next tab | 90 M | 36 M |
| Click a workspace | 80–89 M | 25–29 M |
| Type the first letter in the command palette | 74–75 M | 36–37 M |
| Change the theme | 51–55 M | 23–27 M |
| Open the agent graph | 48–50 M | 47 M |

On the calmer host these took 6.9 to 19.2 ms before and 3.4 to 11.5 ms after; a refresh lasts 8.33 ms. Vibe
Mode, the board and the next tab stayed below it in all three runs. Above it, by a single frame each time: the first palette letter and the
agent graph in two runs; closing a tab, a click on each of two workspaces and the theme in one.

What changed:

- Motion asks for the next refresh instead of setting a timer, which ran against the refreshes. In an
  unfocused window it moves 30 times a second, a whole number of refreshes apart.
- The thread loading a conversation colours its code: 200 lines before the page shows, 1,500 after.
  Tokens are kept by text and grammar, up to 2 MB of code, so known code is not parsed again, even in other
  colours or sizes.
- The agent graph's sky (32 MB) and Vibe Mode's corona shader load on a thread. The first frames lack the
  corona.
- The task board lays out the cards in view and two more per lane. Others count with the average height,
  so its scroll bar is an estimate until they were in view.
- A new theme is drawn in the frame after the one that chose it; one frame for both painted the window twice.
  A theme found by typing is previewed 140 ms after the last key, one chosen with arrow keys at once.
- The agent graph sorts agents without copying their names.

Cost with only spinners moving:

| | Before | After |
| --- | ---: | ---: |
| Process CPU, two runs, share of a core | 8.7 / 13.3% | 12.1 / 18.0% |
| GPU time (`drm-engine-gfx`), two runs | 1.7 / 1.7% | 3.1 / 3.2% |

Peak memory was 256–273 MiB before and 255–259 MiB after (ten runs each, balanced order). CPU time
of the code-colouring threads was not measured.

Scrolling costs the same 3.1 M instructions: p50 0.8 to 3.3 ms before and 0.6 to
3.0 ms after there, 1.3 to 2.6 ms and 2.4 to 2.8 ms in the three alternating runs. All had a load of 21 or more; most exceed the 1 ms budget.

Rejected: `request_repaint` instead of a delay of 1 ns. It adds a frame in
which nothing moves, and kept panels never settle into one mesh.

Checks:

- 1,332 tests passed. Faults planted behind the ten new ones made exactly these fail.
- `--bench-digest`: 14 of 1,345 frames differ, all in `palette.All` and `palette.Themes`, where the preview
  comes later. Repeated runs of a build do not differ.
- Pictures of kept and freshly painted panels differ only in spinners, clocks and the frame counter.
  Filmed theme changes show no flash or holes.

```sh
TPUI_SCRIPT="warm=12,key.ctrl+K=0.8,text.a=0.5,view.Settings=1,click.0.05.0.4=0.8,scroll=3" <bench build>
TPUI_SLOW_FRAMES=3 TPUI_SCRIPT=... <bench build>              # lists the frames above 3 ms, for perf
TPUI_FILM=key.ctrl+K TPUI_SHOTS=<folder> TPUI_SCRIPT=... <bench build>   # saves the frames of a part
```

### Second pass (`b3b9a09`)

2026-12-29, same machine, window and stand-in daemon, alternating `release` builds, load 7 to 21, with
[drawing on a thread](#drawing-without-vsync) and shared spinners already on `main`.

First opening of each of 18 pages, the palette and Vibe Mode: slowest frame,
median of three runs:

| First opening | Before | After |
| --- | ---: | ---: |
| Agent graph | 46.0 M, 9.4 ms | 34.2 M, 4.9 ms |
| Task board | 43.6 M, 5.4 ms | 33.5 M, 5.4 ms |
| Settings | 36.5 M, 6.6 ms | 21.3 M, 4.1 ms |
| First letter in the palette | 35.0 M, 3.6 ms | 19.4 M, 4.5 ms |
| Vibe Mode | 34.4 M, 3.4 ms | 33.5 M, 4.3 ms |
| YOLO mode | 22.8 M, 3.4 ms | 17.2 M, 2.8 ms |
| The other 14 pages | 10.1–19.7 M, 2.0–3.7 ms | 5.4–13.0 M, 1.5–4.8 ms |

The same action again: slowest frame, four runs with 4 to 8 repetitions each:

| Action | Instructions before | After | Median, ms | Slowest of all, ms |
| --- | ---: | ---: | ---: | ---: |
| Open the agent graph | 32.9 M | 14.1 M | 4.8 → 2.5 | 9.6 → 10.4 |
| Close a tab | 30.8 M | 19.2 M | 3.7 → 2.7 | 6.7 → 4.7 |
| Change the theme | 24.1 M | 13.9 M | 3.4 → 2.6 | 4.6 → 3.9 |
| Next tab | 23.1 M | 16.1 M | 4.0 → 3.0 | 5.6 → 5.5 |
| Open the task board | 20.7 M | 14.2 M | 2.7 → 2.9 | 5.8 → 6.9 |
| First letter in the palette | 18.5 M | 16.4 M | 4.2 → 3.8 | 8.5 → 7.1 |
| Vibe Mode | 14.5 M | 13.9 M | 2.2 → 1.9 | 5.6 → 5.7 |
| Click a workspace | 13.6 M | 10.0 M | 2.1 → 2.1 | 5.9 → 5.0 |
| Open the command palette | 11.7 M | 7.5 M | 2.5 → 2.4 | 3.5 → 7.4 |
| Open the settings | 10.5 M | 6.2 M | 2.1 → 1.5 | 8.3 → 2.9 |

After the first 12 s one of 24,319 refreshes had no new frame, in the agent graph (before: none of 24,313).
Both builds miss one to two per run in the first 12 s.

Continuous activity, eight pairs of short runs at load 3 to 9. Medians of p50 / p95 / p99 of the whole
UI-thread frame, and p50 of the instructions:

| Part | Before | After |
| --- | ---: | ---: |
| Pointer over rows | 0.19 / 0.60 / 0.84 ms, 0.6 M | 0.13 / 0.27 / 0.44 ms, 0.6 M |
| Scroll the sidebar | 0.26 / 0.55 / 0.73 ms, 1.4 M | 0.21 / 0.37 / 0.45 ms, 1.4 M |
| Scroll a conversation | 0.30 / 1.00 / 1.21 ms, 1.4 M | 0.29 / 0.69 / 1.01 ms, 1.4 M |
| Task board with spinners | 0.51 / 1.46 / 1.95 ms, 4.2 M | 0.44 / 0.84 / 1.25 ms, 4.1 M |
| Agent graph turning | 2.15 / 3.56 / 5.10 ms, 18.4 M | 0.68 / 1.56 / 2.15 ms, 4.9 M |

Typing is left out: the message box had no focus, so the keys went nowhere. The [third pass](#third-pass-9f5876d)
has it. All p50 meet the 1 ms budget; p95 of the agent graph does not. After the warm-up
no refresh of 11,377 lacked a new frame (before: 9 of 11,368). A run took 2.4 s of CPU time instead
of 3.5 s (median). Peak memory in the runs above was 260–273 MiB (before: 274–282).

What changed:

- A shader draws the [agent graph](#on-the-gpu).
- A click or key drops the kept panels. In the next frame, a panel with unchanged shapes reuses
  its triangles on the GPU.
- When a panel asks for a second pass of a frame, only that panel is painted again.
- Loaded history, compact agent or workspace updates, terminal output and the graph's inputs mark
  only the panels showing them, not the whole window.
- Text layout no longer depends on color, so another theme lays out no text again.
- [`epaint`](../../native/tpui/vendor/README.md) keeps `harfrust`'s shaping plans, once made
  for each new text. Its glyph atlas starts four times as high, because a frame in which it grows is laid out
  twice.
- `memcpy`, `roundf` and the like come from glibc. `zig cc` links those of its compiler runtime, which do not
  use the CPU's vector instructions. Alone it saves 1 to 2% of instructions.

Rejected:

- Glibc sine and cosine: their last bit differs, and so did 4 digest frames.
- Keeping the other rows of a panel that asks for a second pass: rows measured in the first got another
  height, in 70 digest frames.

Checks:

- 1,643 tests passed, and 104 of `epaint`. Each of 14 faults planted behind the new ones made
  its test fail.
- `--bench-digest`: none of 1,345 frames differs, against a build with the old atlas height,
  which changes all texture coordinates. Four sidebar frames show a time and differ between runs hours
  apart, on `main` too.
- GPU window pictures differ from `main` by more than 2% in at most 241 of 2.25 million
  pixels, where something moves.

### Third pass (`9f5876d`)

2026-12-30, same machine and window, alternating `release` builds, load 4 to 15. The stand-in daemon has the
sizes of a busy host: 320 active and 433 archived agents in 48 projects, the largest with 290. The passes above
had 320 agents in 20 projects of one size and none archived, which hid what the agent graph costs.

In 18 runs of each build, 7 of 48,301 refreshes after the warm-up had no new frame (before: 28 of 48,296). Frames
that took longer than a refresh, 8.33 ms: 1 (before: 21, of them 16 in the agent graph). It took 11.1 ms, of
which the thread ran for 7.7.

First opening, median of three runs of the slowest frame. The pages that are not listed went from 6.5–14.6 M to
5.4–12.7 M and took at most 4.2 ms:

| First opening | Before | After |
| --- | ---: | ---: |
| Agent graph | 102.2 M, 11.3 ms | 49.8 M, 5.9 ms |
| Task board | 34.2 M, 4.0 ms | 27.9 M, 3.8 ms |
| Vibe Mode | 33.1 M, 3.1 ms | 25.2 M, 3.3 ms |
| Settings | 26.1 M, 3.6 ms | 18.7 M, 4.1 ms |
| YOLO mode | 18.5 M, 3.5 ms | 13.8 M, 3.0 ms |

Letters in the command palette, four runs with two each. The frame that previews a theme, 140 ms after a letter that
finds one, paints the window as before (17 M):

| Letter | Instructions | Median, ms | Slowest of all, ms |
| --- | ---: | ---: | ---: |
| First | 17.2 → 7.7 M | 2.6 → 1.3 | 3.7 → 1.8 |
| Second | 14.1 → 6.2 M | 2.6 → 1.3 | 3.9 → 2.0 |
| Third | 12.1 → 4.1 M | 2.3 → 1.0 | 4.1 → 1.4 |

Continuous activity, twelve pairs. Medians of p50 / p95 / p99 of the whole UI-thread frame, and p50 of the
instructions:

| Part | Before | After |
| --- | ---: | ---: |
| Pointer over rows | 0.13 / 0.44 / 0.61 ms, 0.8 M | 0.15 / 0.48 / 0.62 ms, 0.5 M |
| Scroll the sidebar | 0.28 / 0.77 / 1.01 ms, 0.9 M | 0.14 / 0.60 / 0.74 ms, 0.6 M |
| Scroll a conversation | 0.37 / 0.95 / 1.10 ms, 1.5 M | 0.27 / 0.63 / 0.83 ms, 1.2 M |
| Type a message | 0.31 / 0.73 / 1.31 ms, 1.4 M | 0.23 / 0.65 / 1.17 ms, 1.1 M |
| Task board, first 2 s | 0.74 / 1.25 / 1.73 ms, 4.3 M | 0.60 / 1.13 / 1.45 ms, 4.1 M |
| Agent graph, first 2 s | 1.25 / 2.99 / 3.79 ms, 12.7 M | 1.26 / 2.89 / 3.59 ms, 9.2 M |

Typing and scrolling meet the 1 ms budget at p95. The first two seconds of the task board and the agent graph do
not: the graph still reads histories and moves its agents to their places then. The p50 of a part differs by up to
five times between runs of one build, so small differences in time prove nothing. Peak memory stayed at
261–283 MiB (before: 262–282).

What changed:

- Letters in the palette's field, and arrow keys while no themes are listed, paint only the palette.
- The graph reads the agents, archived agents and provider subagents again only after one of them may have changed
  (`tracked.rs` counts each mutable use).
- The graph lays out a name only if the smallest possible one has room. Of 400 agents in one project fewer than
  100 are laid out, before all of them. A grid finds the discs near a name.
- [`epaint`](../../native/tpui/vendor/README.md) measures a font for the auto-hinter once for all sizes, and hints a
  glyph once for all its positions within a pixel.

What remains of the first frame of the graph: a quarter is the layout, which catches up on 100 ms at once. To start
it at zero would change the first pictures.

Rejected:

- Scanning eight neighbors at a time in the graph's layout: 1.8 → 1.2 M per step for 320 agents in one project, but
  0.1 ms at most, and slower for 20 agents.
- Laying out the graph's names over several frames: names would come later.
- Having arrow keys among themes paint only the palette: the preview then came a refresh later.

Checks:

- 1,811 tests passed, and those of `epaint` for fonts. Faults planted behind the new ones made them fail.
- `--bench-digest`: none of 1,345 frames differs.
- Hinted outlines are equal to those of a hinter made anew, for every seventh glyph of all shipped fonts in seven
  pairs of size and weight.

## Painting a full terminal

2026-12-29, 4-core cloud VM, `bench-fast`, median of 349 frames: 200 by 50 cells, a letter each,
JetBrains Mono at 13 px. Each cell used to be its own text; now all letters are one text
and all fills and lines one mesh. Each distinct letter is laid out once per frame.

| Per frame | Paint | Tessellate |
| --- | ---: | ---: |
| Dark letters on light, a text for each cell | 2.42 ms | 0.72 ms |
| Dark letters on light, one text | 0.66 ms | 0.12 ms |
| Light letters on dark, a text for each cell, painted twice | 2.96 ms | 2.61 ms |
| Light letters on dark, one text, painted twice | 1.41 ms | 0.73 ms |

Light letters are painted again at part opacity, since their edges are too dark
otherwise. The two ways differ by one of 256 levels in 4 pixels of a 1145 by 845 terminal. Reading the
cells takes 0.47 ms more. A terminal is painted only when it changes, but one full of letters still
exceeds the 1 ms budget.

## Process sampler

2026-12-29, daily use with 1,750 to 2,030 processes, `release`. CPU time of the thread
reading `/proc` every two seconds, over 30 to 80 s in a visible window. The builds ran one after
another, not alternating, beside other work.

| Build | Files read of each process | CPU of one core |
| --- | --- | ---: |
| `d45162f` | open files and watches in each sample | 14.6% |
| `cd20e2d` | open files of an idle process in each fifth sample | 12.9% |
| `4aee2cc` | and its file watches in each fifteenth | 6.2% |

Reading open files took 76% of `perf` samples with `d45162f`. With `cd20e2d` 55% were in the
`fdinfo` files of inotify handles, which list every watch. A process that opens files is read at once. The
thread stops while nobody reads its samples: a hidden window used about 10% of a core before `8f7cd84`.

## Static Linux programs

2026-12-29. Paseo 0.23.0 built twice from the same sources on a 4-core
Ubuntu 24.04 VM: with musl and own libraries by Zig 0.17.1, and with system
libraries by clang 18.1.3 as in earlier releases. Compiler and library versions differ
too, so this compares ways to build, not musl with glibc. Three alternating rounds of
`scripts/porffor-bench.py --runs 3 --requests 200 --idle-seconds 4`: median (lowest–highest round).

| Metric | Shared libraries | Static |
| --- | ---: | ---: |
| `paseo --version` | 6.6 ms (6.4–6.8) | 5.2 ms (5.2–5.5) |
| `paseo status`, daemon running | 33.1 ms (31.1–39.8) | 30.1 ms (29.3–31.1) |
| Daemon start | 524 ms (423–525) | 423 ms (423–424) |
| Daemon start, CPU | 600 ms (560–620) | 380 ms (370–380) |
| Daemon memory (RSS) | 201 MB (200–201) | 181 MB (181–181) |
| 200 requests for the 2.7 MB Brotli asset, CPU | 90 ms (90–100) | 110 ms (110–110) |
| 200 requests for the HTML page, CPU | 50 ms (50–60) | 10 ms (10–20) |
| Size of the CLI, daemon and both workers | 142 MB | 174 MB |

CPU is counted in steps of 10 ms. Only Brotli got more expensive.

## Crash logs and bug reports

2026-12-29, `bench-fast` on a VM, `main` with and without the change (`cf691e0`). Three alternating
runs of `--bench-scale`, frame CPU time in µs:

| Workload | Without | With |
| --- | ---: | ---: |
| `message.agent` | 5.6–6.6 | 5.6 |
| `switch.seen` | 1,727–1,807 | 1,754–1,806 |
| `frame.hover` | 1,038–1,060 | 1,027–1,049 |
| `frame.scroll` | 1,168–1,192 | 1,161–1,190 |
| `frame.sidebar` | 228–230 | 228–230 |

Differences are within the spread between runs.

- Crash log setup takes 0.18 ms of the start. The first frame came after 102.1 ms without
  and 103.5 ms with it (12 runs each, Xvfb).
- `--bench-digest` differs in 15 of 1,345 frames, all in `palette.All`, `palette.Commands` and
  `view.Settings`, which have new entries. Two runs without the change do not differ.
- The release keeps function names for crash logs (`strip = "debuginfo"`), about
  14.5 MB of its 120.4 MB.

## Favorites in the statistics

2026-12-29, load 44–92. The favorite prompt comes from Paseo's database,
here 7.8 GB with 2.0 million timeline rows, about 14,000 of them messages. The first count reads
each agent's messages through the index on scope and type; later counts read new rows only.

| First count, release builds, one run each | Time from opening the page | Prompts |
| --- | ---: | ---: |
| Scan of all rows, run second with the file partly cached | 27.4 s | 8,815 |
| By index | 3.3 s | 8,814 |

One message arrived between the runs. Both builds dropped about 90 messages whose id another
message had; ids are now compared together with the time.

A report over 97,630 usage rows gives the same numbers, now with favorites. Its maps use the
app's fast hasher. Over four alternating runs at load above 100, instructions went from 9.36 to
8.05 G and cycles from 9.07 to 9.33 G: no time gain to claim.

## Closing a browser tab

2026-12-29, load 140–240. The browser engine handles one command at a
time and waits for Chromium's answer. The tab strip waited for the engine, so a hung page
kept its tab. TPUI now removes the tab by the frame after the click or `Ctrl+W`, and
the engine drops its pending and queued work there.

| Case, one run each | Before | After |
| --- | ---: | ---: |
| Click on X until a picture without the tab, server that never answers | 39,325 ms | 169 ms |
| Click on X until a picture without the tab, idle blank tab | 165 ms | 165 ms |
| Engine closes the tab, server that never answers, 200 queued pointer moves | 64.8 s | < 1 s |

The clicks ran in `release` under Xvfb. 165 and 169 ms are the first
picture after the click, so upper limits. The last row comes from the unoptimized test
build; `a_page_that_never_answers_does_not_hold_up_closing_its_tab` checks its limit.

## TPUI tab switches on a loaded host

2026-12-29, 123 GB of memory, load 135 to 210 from builds. The running app had 905 MB in
zram and 145 MB in memory. Its UI thread had taken 711,000 major page faults but waited only 6.6 s
for a CPU in 4,268 s of work, as it is `SCHED_RR`. A page from zram costs 4.1 to 5.2 µs.

`--bench-scale switch` times the first frame after selecting another tab: layout and tessellation
without a window, two `bench-fast` runs. `switch.swapped` first swaps the heap out with
`MADV_PAGEOUT`; `switch.kept` does so after `perf::keep_in_memory`.

| Rows | Never swapped (ms) | Swapped, before (ms) | Kept, after (ms) | First time shown (ms) |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 0.65–0.66 | 5.33–5.95 | 0.65–0.74 | 4.08–4.30 |
| 100 | 1.07–1.24 | 8.51–8.65 | 1.08–1.24 | 5.36–5.64 |
| 1,000 | 2.31–2.51 | 15.99–17.56 | 2.17–2.32 | 5.55–5.57 |
| 10,000 | 9.62–11.43 | 34.53–34.76 | 9.32–10.59 | 13.49–14.26 |

- `perf::keep_in_memory` calls `mlockall` after the first frame, also for memory touched later (4 ms with 64 MB).
  It needs an unlimited `RLIMIT_MEMLOCK` (`ulimit -l`) and otherwise does nothing,
  as allocations would fail at the limit. Past a sixteenth of physical memory the app
  gives the lock up until it restarts.
- Pressing the mouse opens a tab; before, the release did, so clicks also waited for the
  button. A finger and Ctrl+Click still act on the release. A tab dragged out of the strip brings
  back the conversation from before the press, to be dropped beside it.
- Sidebar rows still open on the release: dragging one into the message box needs the
  open conversation.

Remaining: the frame passes over all history rows twice, at about 500 instructions per row, so
its cost follows the history's length. Real-window switches, with upload and GPU time, were
not measured.

## Spoken words in Vibe Mode

2026-12-29, Xvfb at 1440×900 with a software Vulkan renderer, six invented agents, a
stand-in microphone. `TPUI_SCRIPT` counted frames of a `bench-fast` build per half second,
in two overlapping runs at load about 65.

| Part | Instructions per frame, p50 of each half second | Layout p50 |
| --- | ---: | ---: |
| Music only | 3.80–3.83 M | 0.50–0.67 ms |
| Space held, words on screen | 3.84–4.05 M | 0.56–0.82 ms |
| Words fly, label pulses | 4.06–4.37 M | 0.61–0.86 ms |
| Two seconds and more afterwards | 4.07–4.25 M | 0.48–0.68 ms |

The count also rises with the notes on the record, so words and pulse cost less than the
differences. The UI thread used 1.5 to 2.8 ms of CPU per frame in every part, music
included: above the 1 ms budget. A build without the change and a real GPU were not measured.

## Agent graph label placement

2026-12-29, Xvfb at 1440×900, 15-agent stand-in daemon. Labels are placed
once per render. Before the change, debug placement alone took 76 / 154 / 1,961 µs at
p50 / p95 / p99 over 306 renders.

Both paths ran in one instrumented release binary, the app
at opt-level 1 without LTO: three seconds of the live 3D
view after one second of warm-up. Instructions and cycles are user-space UI thread
counts of `perf stat` per recorded frame; times come from
`FrameStats`. Labels include placement and drawing preparation on the CPU.

| Run | Frames | Instructions/frame (M) | Cycles/frame (M) | Frame CPU p50 / p95 / p99 (ms) | Layout p50 / p95 / p99 (ms) | Labels p50 / p95 / p99 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| before 1 | 226 | 5.91 | 8.30 | 4.094 / 6.336 / 9.375 | 0.895 / 1.314 / 1.664 | 0.026 / 0.041 / 0.052 |
| after 1 | 182 | 5.99 | 10.54 | 5.864 / 8.518 / 10.813 | 1.122 / 1.558 / 1.866 | 0.039 / 0.060 / 0.073 |
| before 2 | 123 | 5.96 | 11.23 | 6.652 / 10.454 / 12.880 | 1.243 / 1.726 / 1.871 | 0.037 / 0.059 / 0.068 |
| after 2 | 206 | 6.03 | 9.15 | 4.558 / 7.335 / 24.563 | 1.011 / 1.396 / 1.590 | 0.034 / 0.058 / 0.065 |

Instructions rose by 1–2% in both pairs; frame percentiles varied between runs. All
exceeded the 1 ms budget. GPU time was not measured.

In the rotation test immediate hiding produced 40 blinks; keeping the last side and the original
fade timing, 9. Applying the extra room for new labels to their own discs hid all agent
labels in the stand-in view, so the final placement checks it against other discs only and
passes with visible labels.

## Disk tab of the explorer

2026-12-29, Xvfb at 1440×900 with software rendering, stand-in daemon, `bench-fast`.
With the tab open, Refresh was pressed once per second for 14 s, listing 5,000 scratch files of the
workspace anew.

| Listing split by place and totalled | Instructions/frame p50 / p95 (M) | Layout p50 / p95 / p99 (ms) | Host load |
| --- | ---: | ---: | ---: |
| in the frame that shows it | 7.9 / 28.1 | 0.52 / 5.88 / 55.36 | about 200 |
| by the thread that makes it | 7.9 / 10.7 | 0.66 / 1.73 / 3.32 | 65 to 80 |

The load makes the times incomparable. On an idle four-core VM the second build took 0.95 / 1.40 /
1.61 ms with the files and 0.77 / 1.38 / 1.45 ms without.

Threads read worktrees, folders and history, the worktrees only while the tab is in
view. A listing took 69 ms for `/tmp` with 32,430 entries and 78 ms for `~/.cache` with 419. The tab looked the same
kept and painted anew.

## Agent graph drawing

2026-12-29, load 100 to 180, both `bench-fast` builds of one tree. `--bench-digest` gives the same 1,345
hashes, 420 of them of the graph (turning, near, flat, lit, chosen and past, 120 agents).

The real window, 2419×1623 on the GPU in headless KWin, 100 agents, both binaries at once,
`TPUI_SCRIPT` parts `idle` and `hover` of 6 s. Milliseconds are p50 / p95 / p99, counts
p50 of the UI thread.

| Run | Whole frame (ms) | Layout (ms) | Instructions (M) | Cycles (M) | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: |
| before, idle 1 | 5.18 / 6.13 / 7.04 | 3.43 / 4.01 / 4.53 | 23.5 | 27.5 | 2,383 |
| after, idle 1 | 3.83 / 4.91 / 5.32 | 2.13 / 2.67 / 2.97 | 12.3 | 20.9 | 926 |
| before, hover 1 | 4.95 / 5.89 / 6.77 | 3.27 / 3.84 / 4.16 | 23.6 | 26.0 | 2,384 |
| after, hover 1 | 3.69 / 4.58 / 5.54 | 1.99 / 2.50 / 3.03 | 12.2 | 20.0 | 915 |
| before, idle 2 | 5.31 / 6.68 / 7.22 | 3.52 / 4.28 / 4.66 | 23.5 | 28.1 | 2,384 |
| after, idle 2 | 3.95 / 5.16 / 5.81 | 2.14 / 2.79 / 3.16 | 12.2 | 21.5 | 915 |
| before, hover 2 | 5.35 / 6.77 / 7.37 | 3.56 / 4.34 / 4.55 | 23.5 | 28.4 | 2,384 |
| after, hover 2 | 4.00 / 5.48 / 6.08 | 2.18 / 2.93 / 3.21 | 12.2 | 21.8 | 916 |

Layout and tessellation without a window (`--bench-scale frame.graph=N`), two alternating runs:

| Agents | Instructions (M) | Cycles (M) | Allocations | Allocated (MB) |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 21.1 → 10.5 | 16.1, 16.4 → 5.6, 6.9 | 2,060 → 371 | 9.1 → 6.3 |
| 300 | 31.1 → 15.7 | 29.6, 32.0 → 15.9, 15.4 | 3,723 → 378 | 13.4 → 9.7 |
| 1,000 | 63.4 → 30.9 | 82.7, 61.0 → 45.0, 41.6 | 7,218 → 429 | 30.7 → 18.1 |

What changed:

- Camera sines, cosines and focal length are computed per frame, not per point.
- The 900 specks of dust, the circles and planet points are tables. Only a planet's spin, place and
  light are computed per frame; the rest is kept per body, keyed by size step, tilt,
  surface and colour.
- Time line bars are tessellated again only when their place, the count of past ones,
  scale, tessellation options or activity change.
- All lines share one list of points, and the mesh reuses the memory of the last one.

The frame still took about four times the 1 ms budget, with 120,000 cache misses:
triangles are written, copied by the tessellator and copied again for the GPU. The
[shader](#on-the-gpu) avoids that. GPU time was not measured.

Rejected: inlining the projection of a point, and writing an unturned sprite without sine and
cosine. Instructions rose by 2–4 %, cycles stayed within the noise.

### On the GPU

2026-12-29, on `b3b9a09`. The UI thread writes 64 bytes per light, link, ring and planet, and
[`graph.wgsl`](../../native/tpui/src/ui/agent_graph/graph.wgsl) works out the triangles. Times are in the [second
pass](#second-pass-b3b9a09), with 320 agents at 3840×2160. The drawing thread's p50 went from 0.74 to 0.30 ms. GPU
time was not measured.

OpenGL and a graph fading in or out still use CPU triangles.

The GPU rounds in other places, so pictures are not bit for bit the same. A test draws six views both
ways on a software renderer: the mean difference is 0.0003 to 0.0012 of 255 steps, and at most 93 of 4.2
million values are off by more than 3. Links 7% wider, or glows 4% larger or 4% dimmer, make it fail. Without
a Vulkan driver it says so.

## Sky of Vibe Mode

2026-12-29, on `c03a6e3`, load 7 to 14, `release` with the `bench` feature, 3840×2160 at 120 Hz in headless
KWin, 320 agents. Order: before, after, after, before, twice, so four runs of 9 s each. Lowest and highest value
of the four:

| Per frame | Before | After |
| --- | ---: | ---: |
| UI thread, p50 (ms) | 0.35–0.42 | 0.11–0.16 |
| UI thread, p95 (ms) | 0.45–0.70 | 0.16–0.42 |
| UI thread, p99 (ms) | 0.59–1.13 | 0.18–0.53 |
| Drawing thread, p50 / p95 / p99 (ms) | 0.15–0.31 / 0.22–0.48 / 0.46–0.82 | 0.09–0.15 / 0.13–0.33 / 0.16–0.45 |
| Instructions of the UI thread, p50 / p95 / p99 (M) | 3.85 / 4.36 / 4.38 | 0.95 / 1.13 / 1.13 |
| Cycles of the UI thread, p50 (M) | 1.65–2.29 | 0.49–0.83 |
| Cycles of the UI thread, p95 (M) | 2.46–3.85 | 0.76–2.28 |
| GPU time per refresh (ms) | 0.70–0.76 | 0.62–0.65 |
| Allocations | 394 | 404 |

The UI thread's time covers layout, tessellation and handover; the drawing thread uploads, encodes and
presents. GPU time is the whole process's, from `fdinfo`.

Before, the UI thread wrote 22,000 to 31,000 vertices per frame for stars, rails, currents, rocks and the
record, and copying them was most of the drawing thread's upload. Now
[`sky.wgsl`](../../native/tpui/src/ui/vibe/sky/sky.wgsl) works them out from lists that stay on the GPU. A
frame uploads 816 bytes of numbers for them and draws them in five instanced draws with one pipeline. Flares,
the needle and the lens stay a mesh of fewer than 1,000 vertices.

[`corona.wgsl`](../../native/tpui/src/ui/vibe/sky/corona.wgsl) skips the pressure wave when it has no power,
and stops at the edge where its light is zero.

The CPU still draws the whole sky with OpenGL, and on wgpu until the shader has compiled on its thread.

In four more runs of idle, sidebar, scrolling, typing, agent graph and Settings, instructions differ by at most
1% at p50 except for scrolling (1.37 to 1.42 M in both builds), and times by less than the spread of one build.

### Left out, from estimates

- Drawing all rectangles with one shader that computes their distance to the edge. Tessellating them costs
  about 340,000 cycles (0.06 ms) per frame in Settings and 195,000 (0.04 ms) on the task board, which is the
  most it could save. Rectangles alternate with text, so it needs a pipeline switch at each change or one
  shader for both. It would also change the pixels of rounded corners. Tessellation is about 12% of the UI
  thread's time over all pages, and layout most of the rest.
- Arena and Spydr have at most about 150 painted items. They were measured idle only, not during a fight or a
  run.

### Checks

- `--bench-digest` gives the same 1,345 hashes. It has no GPU, so it covers the CPU drawing.
- A test draws six skies both ways on Mesa's software driver. In five, the worst difference is 1 to 2 of 255
  steps. After 4,000 s of play the mean is 0.0075 and 370 of 4.1 million values are off by more than 3. The
  test fails with a changed star phase, no lens, a stronger sheen, other ink on light themes or a changed
  choice of rocks. It also fails when the CPU writes 1,000 vertices or more.
- Pictures of the window in dark and light, with wgpu and OpenGL, look the same as before. The corona is
  drawn with wgpu only, as before.

## Sidebar with one-row projects and bundles

2026-12-29, 4-core Xeon VM without hardware counters, `bench-fast`, `8ba5b39` and the change alternating, two runs each. CPU time from
`--bench-scale sort.sidebar,frame.sidebar`:

| Case | Workspaces | Before | After |
| --- | ---: | ---: | ---: |
| Frame, pointer over the sidebar | 100 | 203–208 µs | 206–211 µs |
| Frame, pointer over the sidebar | 1,000 | 245–262 µs | 239–252 µs |
| All rows built again | 100 | 179–200 µs | 197–281 µs |
| All rows built again | 1,000 | 1.46–1.92 ms | 1.72–1.77 ms |

- Frames differ by less than two runs of one build. The new pass over names adds 32 bytes per
  workspace to a build of the rows.
- Grouped by activity, each workspace update rebuilds all rows, as the group follows the time.
- The benchmark's names make no bundles. Upload and GPU time were not measured.

## TPUI frame time with a thread that draws

2026-12-29, headless KWin at 60 Hz, window of 2419×1595. The budget is 1 ms on the UI thread at p50 and p95 for
layout, tessellation, upload and submit. Scene: stand-in daemon, 320 agents (24 working), a conversation of 300 rows,
12 changed files.

Three profile-guided `release` builds ran at the same moment, 8 s per part, three runs, host load 9 to 13.
*Before* is `cf691e0` with a profile of its own. *Draw thread* is `31c1a82`, and *Now* adds the pointer changes
below. These two share a profile that is older than `31c1a82`, so code that changed since then has none. Each value
is the median of the three runs for p50 / p95 / p99.

CPU time of the UI thread per frame, in ms. The last column has three later runs at load 8 to 10, with these changes
on `ea02afb`:

| Part | Before | Draw thread | Now | Now, less load |
| --- | ---: | ---: | ---: | ---: |
| Only spinners move | 0.80 / 1.07 / 1.48 | 0.42 / 0.69 / 0.97 | 0.40 / 0.68 / 0.88 | 0.19 / 0.44 / 0.70 |
| Pointer over the conversation | 0.55 / 1.10 / 1.36 | 0.41 / 0.77 / 0.94 | 0.38 / 0.72 / 0.96 | 0.33 / 0.68 / 0.97 |
| Scrolling | 0.97 / 1.34 / 1.87 | 0.60 / 0.92 / 1.46 | 0.60 / 0.89 / 1.35 | 0.58 / 0.89 / 1.26 |
| Pointer over the sidebar | 0.92 / 1.76 / 2.72 | 0.59 / 1.06 / 2.21 | 0.37 / 0.89 / 1.55 | 0.40 / 0.76 / 1.09 |
| Typing | 0.85 / 1.30 / 1.69 | 0.63 / 1.01 / 1.23 | 0.63 / 1.01 / 1.45 | 0.28 / 0.67 / 0.90 |

The whole frame by the clock, which the popup of the frame counter shows, is at most 0.55 / 0.93 / 1.46 ms now.
In single runs at load 9 to 13, the p95 of scrolling, of the pointer over the sidebar and of typing reached 1.02 to
1.14 ms of CPU time. At load 8 to 10 no run had a p95 above 0.91 ms. The thread that draws takes another 0.23–0.39 / 0.47–0.64 / 0.57–0.88 ms, which is outside of the budget.

Times follow the load of the host. At load 40 to 50 the p95 was 1.1 to 2.2 ms with most of these changes, and 1.9
to 3.4 ms before. At load 27 it was 1.1 to 2.2 ms. The budget is therefore met on a host with some work, not on a
full one. The work per frame does not depend on the load:

| Part | Instructions, p50 (p95), before → now | Cache misses, p50 | Allocations, p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.25 → 0.44 M (1.59 → 0.49 M) | 36 → 22 k | 587 → 428 |
| Pointer over the conversation | 1.60 → 0.46 M (2.16 → 0.93 M) | 44 → 24 k | 670 → 444 |
| Scrolling | 2.43 → 1.03 M (2.85 → 1.43 M) | 58 → 41 k | 1,233 → 806 |
| Pointer over the sidebar | 2.23 → 0.51 M (2.59 → 1.29 M) | 53 → 24 k | 1,263 → 481 |
| Typing | 1.63 → 0.83 M (2.00 → 1.19 M) | 47 → 36 k | 780 → 620 |

These are instructions of the program on the UI thread. The kernel adds 0.06 M there, 0.22 M before. The thread
that draws takes 0.51 to 0.53 M and 0.17 M in the kernel. Together the two threads run fewer instructions than the
one before: 1.3 M instead of 1.9 M with the pointer over the conversation, 1.4 M instead of 1.9 M while typing.

### What changed

- On Linux, a thread of its own uploads, submits and presents
  ([`threaded.rs`](../../native/tpui/vendor/egui-wgpu/src/threaded.rs)). The UI thread made about 40 calls into the
  driver per frame, and waited in some.
- All spinners of a panel are one draw, from one arc that is tessellated once per frame.
- A kept panel registers its widgets in one call (`Ui::interact_many`), a third of an idle frame before.
- The overview card and the turn rail are kept while the conversation scrolls.
- The hover fill of rows, icon buttons and tabs fades without painting them.
- A kept part is painted again only when something that it asked about the pointer changed: a widget, an area or a
  cursor ([`PointerReads`](../../native/tpui/vendor/egui/src/pointer_reads.rs)). Before, any widget under
  the pointer counted, such as a line of text. Scrolling for 8 s painted 1,018 rows before and 747 after.
- A tooltip that waits, and a scroll bar under the pointer, no longer have their panel painted in each frame.
- Daemon events that arrive together wake the window once, and only the panels they change are painted
  (`client::deliver`). Before, such a batch had the whole window painted.

### Reading older figures

Without the thread that draws, the whole frame by the clock left out what followed the submit: acquiring the next
picture, submitting and presenting. The sections below have such figures, so their times are too low for the
budget. In the runs above *Before* has a p50 of 0.41 to 0.77 ms by the clock and 0.55 to 0.97 ms of CPU time.

A recorded profile fits later commits as long as the dependencies stay the same. After `egui-wgpu` was vendored,
the old one no longer applied, which cost 0.26 to 0.34 M instructions per frame until it was recorded again.

### Tried and rejected

| Variant | Result |
| --- | --- |
| One draw per spinner on the GPU | 0.12–0.15 M instructions less on the UI thread, 0.7 M more on the one that draws |
| Moving the UI thread to a core whose neighbor is idle | p50 equal, p95 within the noise at load 50 to 76 (scrolling 1.88 and 2.05 ms on, 1.83 and 2.26 ms off) |
| Preferring the L3 cache with less load | No consistent gain in 3 runs |
| Prefetching the code of a frame | p50 rose in most parts |
| Linking with `-z keep-text-section-prefix` | No difference in 3 runs |
| `-enable-split-machine-functions` | Equal or worse |

BOLT 20 after the profile-guided build took 48% fewer branches. In 3 runs the cycles at p95 fell by 12 to 32% for
the pointer over the sidebar and by 9 to 27% while typing. Scrolling went from 2.34, 4.02 and 7.28 M to 3.48, 3.65
and 6.70 M. It is not in the release: it needs a build with relocations and another tool in CI.

### Checks

- All tests passed in four runs. Faults planted behind each new test were caught.
- Painted fresh (`TPUI_PANES=0`), 1 of 1,345 `--bench-digest` frames differs from `31c1a82`: the transparent rim of
  a bar at the edge of the view.
- With kept panels, 86 frames differ, because they now match fresh painting more often. Frames in which a kept part
  shows something else than fresh painting went from 112 to 33. In 76 of them the small duration bar of a turn was
  1 px too high after its row had scrolled into view. The 33 are of kinds that `31c1a82` has too: the end of a line
  in the sidebar half a pixel short, a thin fill missing in streamed code, a hover fill, and code that is colored
  on a thread.
- Pictures of kept panels against the same window painted anew: no pixel differs in 7 places of the pointer, with
  the clock held still. After scrolling, 35 of 48 pairs differ in at most 7 pixels by one step of color. In the
  other 13, rows are 1 px too high until they are painted again. `31c1a82` has such rows in 11 of 48 pairs, and
  the misplaced bar in 13 more.
- Not measured: other GPUs and compositors, 120 Hz, power, and Windows and macOS, which draw on the UI thread.

```sh
TPUI_SCRIPT="idle=6,idle=8,hover=8,scroll=8,sidebar=8,click_composer=1,type=8" <bench build>
```

## TPUI frame time (after `64fff24`)

2026-12-29. Whole-frame UI-thread budget: 1 ms (layout, tessellation, upload, submit).

[`pane.rs`](../../native/tpui/src/pane.rs) keeps the geometry of the 5 primary panels (sidebar, tabs, conversation, message box, explorer) and their rows in GPU buffers. A row update repaints that row and shifts the others. Paired runs against a stand-in daemon (320 agents, 24 working, 300-row chat, split diff, 2419×1623 @ 60 fps; 2×10 s/part, load 11–20):

| Part | p50 (ms), before → after | p95 (ms), before → after | Instructions at p50 (ms), before → after |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.72–1.90 → 0.71–0.73 | 2.53–2.56 → 1.12–1.16 | 6.15 M → 1.50 M (4.1×) |
| Pointer over conversation | 1.66–1.68 → 0.56–0.76 | 1.98–2.49 → 1.11–1.31 | 6.24 M → 2.25 M (2.8×) |
| Scrolling | 1.15–2.06 → 0.62–1.44 | 1.93–2.93 → 1.11–2.23 | 6.50 M → 2.89 M (2.2×) |
| Pointer over sidebar | 1.47–1.51 → 0.55–0.87 | 1.91–2.42 → 1.07–1.41 | 6.48 M → 2.67 M (2.4×) |
| Typing | 1.66–1.67 → 0.47–0.80 | 2.04–2.68 → 0.72–1.58 | 6.45 M → 1.96 M (3.3×) |

At 10 daemon events/s (streaming + status): p50 0.99–1.97 → 0.58–1.14 ms, p95 1.96–2.66 → 1.16–1.82 ms, above 1 ms in most parts. At load 25–40 wall times double, instructions do not change. Measured one build before the commit, whose final edit only avoids a second layout when the atlas grows with nothing retained. First 16 s: p95 2.31–2.85 → 2.49–2.89 ms, p99 4.09–5.22 → 4.51–5.46 ms. Clicks, non-composer keys, open menus/dialogs, Find and split resizing still repaint everything. RSS: 198.6 → 200.2 MB; reserved GPU memory: 267.6 MB.

### What changed

- `state.rs` tracks what each daemon event changes (another agent: its sidebar row and tabs; the active agent's stream: tail rows).
- Retained parts hold ref-counted texture handles; `egui-wgpu` freed unrequested SVG sizes that a bind group still used.
- Sorting non-overlapping triangles by texture and clip cut idle draw calls 313 → ~70; identical spinners share one tessellated arc per frame; per-row IDs keep hover bound during scroll.

### Measuring the history (after `9878405`)

Unshown rows had estimated heights, and up to 8 per frame were laid out from the oldest on, shifting visible text and forcing a second layout. Now the nearest offscreen rows are laid out for up to 0.5 ms/frame; heights and scroll offset apply on the next frame (not during key/click motion with a fixed target). First-16 s p99 fell 23.8–24.1 M → 15.6–15.9 M ins and 8.7–9.9 → 6.8–7.4 ms (2 paired runs, load 40–55); p50/p95 unchanged. At 400 px/frame wheel speed, text moved 379–423 px into unmeasured rows and now matches measured history. Chat/Find `--bench-digest` scenes shift scroll positions unless history is measured first (then 0/925 diffs).

### Clips in panels drawn as one mesh (after `3d0ae32`)

Panels unchanged >4 frames with >6 draws merge into one mesh. Merging pre-clipped bounds dropped inner clip rects, so trailing tabs bled under arrow/menu buttons. Draws now keep full triangle bounds, so active clips survive. Paired `793bab3` before/after (320 working agents, 1800×1200 @ 60 fps, `bench-fast`, load 150–200; 10 s spinners, 8 s hover):

| Part | p50 (ms), before → after | p95 (ms) | p99 (ms) | Instructions at p50 (M) | Cycles at p50 (M) | Draws/frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Only spinners move, run 1 | 1.61 → 1.77 | 2.04 → 2.59 | 2.47 → 3.29 | 1.30 → 1.30 | 11.03 → 11.42 | 60.7 → 63.3 |
| Only spinners move, run 2 | 1.28 → 1.30 | 1.66 → 1.71 | 2.12 → 2.06 | 1.30 → 1.31 | 8.09 → 8.35 | 60.5 → 63.3 |
| Pointer over conversation, run 1 | 2.03 → 1.87 | 3.26 → 2.84 | 4.47 → 3.20 | 1.39 → 1.39 | 13.18 → 11.78 | 67.1 → 69.8 |
| Pointer over conversation, run 2 | 1.48 → 1.46 | 2.23 → 2.11 | 2.52 → 2.50 | 1.39 → 1.39 | 9.24 → 9.26 | 67.0 → 69.5 |

Kept clips add ~3 draws/frame; timing diffs are noise (both >1 ms at this load; GPU time unmeasured). 0/925 `--bench-digest` diffs (it skips kept meshes); retained and fresh screenshots match past the strip end.

### With the shipped settings (`4576ccc`)

Same scene, `release` (2×10 s paired runs, load 18–23):

| Part | p50 (ms), `64fff24` → `4576ccc` | p95 (ms) | Instructions at p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.44–1.68 → 0.63–0.70 | 2.60–2.98 → 1.17–1.33 | 5.81 M → 1.46 M |
| Pointer over conversation | 1.50–1.82 → 0.66–0.96 | 2.62–3.00 → 1.34–1.77 | 5.89 M → 2.18 M |
| Scrolling | 1.56–1.66 → 0.88–1.06 | 2.09–2.39 → 1.25–1.53 | 6.14 M → 2.78 M |
| Pointer over sidebar | 1.57–1.84 → 0.79–1.10 | 2.43–3.30 → 1.30–1.94 | 6.15 M → 2.56 M |
| Typing | 1.67–1.68 → 0.84–0.85 | 2.30–2.66 → 1.17–1.48 | 6.13 M → 1.91 M |

p50 stays ≤1 ms except scrolling and sidebar hover in 1 of 2 runs; p95 >1 ms everywhere and follows load (scrolling's 2.78 M ins took 4.4–10.8 M cycles).

### Profile-guided build

`make tpui TPUI_PGO=1` builds twice, training on `scripts/tpui-session.ts` (Xvfb window + stand-in daemon) and `--bench-digest`. It needs Bun, Xvfb, a Vulkan or Mesa software driver, and `llvm-profdata` (`rustup component add llvm-tools`). On a 4-core VM it takes 23 instead of 14 min; the binary is portable across x86-64 CPUs, unlike that of `scripts/build-tpui-pgo.ts` (host CPU, trained on headless `--bench`).

`4576ccc` without → with PGO (2 paired runs, load 18–37):

| Part | p50 (ms), without → with | p95 (ms) | Instructions at p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 0.65–1.05 → 0.51–0.88 | 1.16–1.66 → 0.89–1.47 | 1.46 M → 1.33 M |
| Pointer over conversation | 0.93–1.02 → 0.79–0.84 | 1.41–1.59 → 1.17–1.35 | 2.17 M → 1.97 M |
| Scrolling | 0.93–1.39 → 0.80–1.23 | 1.44–2.39 → 1.23–2.10 | 2.78 M → 2.53 M |
| Pointer over sidebar | 1.27–1.43 → 1.12–1.25 | 1.98–2.50 → 1.78–2.14 | 2.56 M → 2.34 M |
| Typing | 0.84–1.19 → 0.69–0.94 | 1.46–2.01 → 1.18–1.59 | 1.91 M → 1.69 M |

Calmest two runs (load 11–16, `4576ccc` vs `dd98f21` + VM profile):

| Part | p50 (ms), without → with | p95 (ms) |
| --- | ---: | ---: |
| Only spinners move | 0.53–0.59 → 0.32–0.54 | 0.75–1.38 → 0.54–1.02 |
| Pointer over conversation | 0.57–1.26 → 0.45–1.09 | 0.90–2.25 → 0.80–1.77 |
| Scrolling | 0.94–1.18 → 0.80–1.08 | 1.66–2.10 → 1.53–1.93 |
| Pointer over sidebar | 0.64–0.88 → 0.65–0.85 | 0.93–1.51 → 0.97–1.62 |
| Typing | 0.60–0.62 → 0.51–0.61 | 0.95–0.98 → 0.83–0.98 |

In the better run only scrolling exceeds 1 ms at p95; in the other only typing meets it. `0b30706` with PGO (1 run, load 12–14): p50 0.50–0.79 ms, p95 0.74 ms (typing) to 1.32 ms (conversation hover). First-16 s p99 dropped 4.36–4.44 → 3.69–3.79 ms (load 18–37). Profiles from the VM's Mesa software Vulkan save as many instructions as GPU-trained ones. The binary shrank 107 → 92 MB; Linux release CI uses PGO.

### Tried and rejected

- Replaying stored meshes via egui: still copied and uploaded every frame.
- glibc `malloc` tuning, hugepages for code, UI-thread pinning: within noise.
- `--bench-digest`-only PGO: 0–3% fewer ins in `release`, no measurable time gain, as headless runs skip upload, submit and kept panels.

### Checks

957 tests passed (18 invalidation/retention). `--bench-digest`: 21/925 frames differ in 1-frame hover due to row IDs; ≤2 `stream.mixed` frames vary within a build (async highlighting). `TPUI_SCRIPT="warm=16,scroll=2,shot=4"` with `TPUI_SHOTS=<folder>`: 5 retained-vs-fresh pairs differed only on moving elements.

```sh
TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench build>
TPUI_PANES=0 <bench build>   # keeps nothing
```

## Full-repository optimization pass (`8dd4e99` → `b4a6358`)

2026-12-28, `instructions:u` counters (`perf_event_paranoid = 1`; `bpftrace` unavailable without `CAP_DAC_READ_SEARCH`), clean `bench-fast` (`--features bench`) builds.

### TPUI scaling and frame budgets

The [scale report](benchmarks/tpui-perf.html) and its [JSON](benchmarks/tpui-perf.json) hold instructions, allocations and bytes per op of all 22 workloads (Before `8dd4e99`, After `b4a6358`). [performance-tpui.md](performance-tpui.md#2-algorithmic-scaling-n--1-to-100000) lists the largest gains. The smallest at 10K are `sort.workspaces` 1.44×, `sort.agents` 1.35× and `stream.table` 1.03×. At 100K, `update.agent`, `update.workspace`, `palette.idle`, `history.load` and `frame.sidebar` were skipped before (>8 s) and now run.

Differential CPU flamegraphs (same input and op count): [update.workspace](benchmarks/tpui-update-workspace-flamegraph.html), [palette.idle](benchmarks/tpui-palette-flamegraph.html), [frame.board](benchmarks/tpui-frame-board-flamegraph.html), [history.load](benchmarks/tpui-history-flamegraph.html), [stream.code](benchmarks/tpui-stream-code-flamegraph.html), [frame.hover](benchmarks/tpui-frame-hover-flamegraph.html).

### Native, Porffor, xterm, and CLI improvements

| Workload | Before → After |
| --- | ---: |
| PTY 1 MB burst, elapsed / worker CPU / events (`4367359`) | 415.8 → 115.4 ms / 12.88 → 8.27 ms / 33 → 24 |
| PTY 10 MB burst, elapsed / worker CPU | 3,888.9 → 1,758.8 ms / 104.4 → 80.8 ms |
| PTY idle worker CPU | 0.067 → 0.034 ms/s |
| `node:sqlite` `.run()` / `.get()` (N=5,000) / `.all()` (50K rows) (`29b99e4`) | 25.2 → 10.9 / 28.3 → 13.0 / 48.0 → 36.5 ms |
| `SerializeAddon`, 2,000 / 5,000 rows, Porffor native, identical hash (`dcd5cb4`) | 233.8 → 74.8 / 612.4 → 179.9 ms |

The PTY changes are in `native/pty/pty.c` and `native/porffor/pty.mjs`, the SQLite cache in `patches/porffor/31-runtime-node-sqlite-cache-prepared-statements.patch`, the serializer in `native/xterm`. `tp/daemon.ts` and `tp/index.ts` (`ad67d4c`) no longer spawn redundant `daemon status`, copy with `Buffer.concat`, or download an unchanged release (`.sha256` pre-check).

### Key architectural and algorithmic changes

**Streaming & syntax highlighting (`4b1c73a`)**: `CodeLines` galleys shape only new and trailing lines instead of cloning all `LayoutSection`s; a column-0 `OpenFence` fast path appends in O(delta), matching `pulldown_cmark`'s trailing 1..=3 space buffering; thread-local syntax lookup and readiness caches avoid per-call mutex contention and 200+ syntax scans.

**Timeline, sorting, sidebar, palette, kanban, frame loop (`85b04a8`..`b4a6358`)**:

- `history.load` O(N²) → O(N): O(1) `pending_sent` guard and `call_id` index. Fast ASCII UTC ISO-8601 parsing, cached local clock formatting.
- Incremental `attention_rows` and `running_agent_ids` replace per-frame full-agent scans in `show_attention` and `has_any_running_agent`.
- Sidebar: reveal misses cached by `(selection, versions, row_count)`, so 100K-agent frames stay O(1); borrowed project keys, single-pass status bucketing, in-place truncation.
- Palette: O(visible) virtualization, cached sections, ASCII fast-path matcher.
- Kanban: O(log N) binary-search `lane_tops` culling, `Arc<Vec<f32>>` heights, O(1) revision fingerprints.
- `render_cache` skips eligibility, hashing, recording and baking when `TPUI_REPLAY` is unset.
- Lock-free `text_pixel`, cached `menu_width`, lazy composer popup sizing, O(1) `is_last` tab check, count-only Myers diff stats, zero-alloc ASCII `find::matches_str`, 64 MiB/256-entry SVG LRU cache, per-scan `units` canonicalization cache.
- `gpu.rs` skips DRM/KFD scans that NVML covers; `agent_graph.rs` has O(log H) `Body::worked`, adjacency list `Galaxy::around` and reusable `settle()` buffers; `browser.rs` uses `OnceLock` browser discovery and 32-char stack IHDR decode; `fs_stats.rs` gates `/proc`/`/sys` reads by mount.

**Native**:

- PTY: ring-head O(1) write queue, non-blocking direct write, 256 KiB read buffer with adaptive coalescing (`< 4096 B` re-arms immediately, `>= 4096 B` waits 2 ms).
- SQLite: 128-entry per-database LRU cache of prepared statements and column names.
- xterm: O(R·C) array-joined `SerializeAddon`, packed fg/bg integer fast path, linear `utf32ToString`.

### Tried and rejected

- **Immediate PTY re-arm whenever `size < buffer_len` (`pty.c` v1):** Linux PTY reads return 4 KiB chunks, so 1 MB bursts made 289 events (baseline 33) and RSS rose 7 → 17 MB. The coalescing above replaced it.
- **Skipping offscreen closed turn headers (`ChatDisplay::CollapseTurns`, `ui/timeline.rs`):** 4 scroll-frame `--bench-digest` diffs; reverted, keeping batched offscreen row spacing (`skipped_space`).

### Verification and commands

- TPUI: 618/619 tests at `b4a6358`, incl. isolated-`PASEO_HOME` CDP browser E2E (pre-existing failure: `ui::tests::the_empty_states_of_all_pages_are_at_the_same_height`); `cargo clippy --bins` clean on modified modules; 0/915 `--bench-digest` diffs on clean `XDG_*` runs per wave; `TPUI_FUZZ=10000` Markdown streaming fuzz passed.
- Native/CLI: `make -s porffor-pty-check`, `make -s tp-check` and `git apply --reverse --check --unidiff-zero --directory=native/xterm/upstream native/xterm/local.patch` passed.

```sh
python3 scripts/tpui-scale-report.py --run Before@8dd4e99=<old> After@b4a6358=<new>
scripts/tpui-profile.sh <binary> update.workspace=10000 after_update_workspace.data
python3 scripts/porffor-flamegraph.py --before before.data --after after.data --out-json docs/performance/benchmarks/tpui-update-workspace-flamegraph.json --out-html docs/performance/benchmarks/tpui-update-workspace-flamegraph.html
make -s porffor-pty-bench
```

## TPUI Find and streamed Markdown

Ryzen 9 9950X, synthetic cases on optimized `9a4d83f` with and without the changes:

| Workload | Instructions/op (before → after) | Allocs/op (before → after) |
| --- | ---: | ---: |
| Find, 10,000 conversation rows | 226.1 M → 10.6 M | 35,222 → 5,472 |
| Streamed prose, 100,000 bytes | 12.6 M → 2.04 M | 12,433 → 692 |
| Streamed table, 10,000 bytes | 6.86 M → 5.14 M | 5,210 → 2,798 |
| Idle Find, 10,000 rows | 4.15 M → 4.15 M | 790 → 790 |

Find selects the active result in one pass over ordered rows and matches (O(rows × matches) → O(rows + matches)); ASCII counting skips the folded allocation, non-ASCII keeps case-folding. Markdown keeps completed top-level blocks and re-parses only the active suffix; link definitions trigger a full parse, and open tables re-parse but reuse unchanged cell layouts. History forecasts exclude setup time (the synthetic 100K load exceeded its forecast; production pages history). [Find flamegraphs](benchmarks/tpui-find-flamegraph.html): 2,599 → 121 samples on identical input/ops (the eBPF tracer lacked capability). 530 isolated TPUI tests passed (3 ignored); 100K generated Markdown streaming parity tests, optimized build and Clippy passed on Linux.

```sh
python3 scripts/tpui-scale-report.py
python3 scripts/tpui-scale-report.py --run Before=<old> After=<new> --cases find stream.prose,stream.table=10000
scripts/tpui-profile.sh <binary> find.type=10000 find.data
python3 scripts/porffor-flamegraph.py --from-json docs/performance/benchmarks/tpui-find-flamegraph.json --out-html docs/performance/benchmarks/tpui-find-flamegraph.html
```

## Native terminal readiness

Ryzen 9 9950X, identical synthetic workload and compiler flags, median of 5 runs at 1 MB; CPU covers the worker, elapsed time includes the shell. Timer polling → readiness pipe ([samples](benchmarks/porffor-pty-bench.json), also a 10 MB candidate whose timer build was skipped by forecast): 2,570 → 311 ms, 37.2 → 10.9 ms worker CPU and 248 → 28 output events; echo median / p95 (100 RTT) 6.33 / 10.57 → 0.36 / 1.88 ms; idle worker CPU 6.59 → 0.07 ms/s.

A native thread waits on PTY readiness and wakes JS via a pipe. The first read after idle runs at once, later ones batch in 64 KiB buffers. Verified on Linux (smoke: ordered UTF-8, queued input, resize, exit; native worker: auth, output, shutdown; FD-exhaustion child reaping); macOS/Windows pending. Run `make -s porffor-pty-bench`.

## Porffor patches 24–26 and the terminal codec

2026-12-28, load 25–75, so results compare user-space instructions (which vary a few percent where CPU time doubles). Before: `54aa1a1`. Node: `v26.15.1` running the same Paseo.

### Daemon load

`scripts/porffor-load.mjs` sends fixed work to an isolated daemon with 2,000 stored agents. Million worker instructions/request (2 paired runs, 1 for Node; the diff's change is within noise):

| Request | Before | After | Node |
| --- | ---: | ---: | ---: |
| List 100 of 2,000 agents | 187.3 | 140.3 | 106.0 |
| List workspaces | 214.4 | 159.1 | 132.0 |
| Read a file | 7.5 | 5.6 | 2.4 |
| List commits | 38.3 | 36.7 | 52.7 |
| Diff of 40 files, highlighted once | 986 | 974 | 412 |
| HTML page | 0.5 | 0.4 | 0.5 |
| 2,000 lines of terminal output | 298.6 | 75.0 | 38.1 |
| Ten-second mock agent turn | 910 | 868 | 353 |
| Read a timeline | 6.5 | 4.7 | 2.8 |

Private memory after load: 171–188 MB (before 216–218, Node 212). 3 s after start the worker holds 150 vs 131 MB (fewer early GC cycles); idle collection 2 s later drops both to ~120 MB. Five binaries grew +1.4 MB (+1.0%). See the [flamegraphs](benchmarks/porffor-flamegraph.html) and [primitive sweeps](benchmarks/porffor-primitive-sweep.html) (1 to 10¹¹ items).

### What changed

| Hot path | Before | After | Instructions per item |
| --- | --- | --- | ---: |
| Terminal frames between workers | A `Buffer` view per value | Short strings read in place | 3.7× fewer to read a frame |
| `localeCompare` sort | Collation elements for every pair | Direct for ASCII letters and digits | 708,737 → 32,182 |
| `Buffer.equals`, `compare` | JS loop | `memcmp` | 3,818 → 5 |
| UTF-8 file to string | Per byte | Runs of ASCII, 32 bytes a step | 1,183 → 120 |
| Base64 both ways, 12 bytes | JS loop | C table | 1,958 → 271 |
| `crypto.randomUUID` | A system call each | Pool of 128 | 19,618 → 2,483 |
| `includes` and `indexOf` | Generic equality | Scan by type | 233 → 37 |
| Object spread | Key by key | Copy of shape and values | 4,134 → 1,054 |
| `JSON.parse` of records | Every key parsed and looked up | Next key predicted from the shape | 11,058 → 4,017 |
| Date to ISO text | Generic year search | Civil calendar arithmetic | 2,290 → 841 |
| `structuredClone` of records | Class checks per object | Plain objects first | 18,506 → 7,640 |
| Optional and non-plain property reads | Full lookup | Inline cache by type and shape | in the daemon load |

Slower: `RegExp.test` +11%, throw/catch +6%, `parseInt` +5%. The GC cap above 32 MB went from 2× to 1× live size: 300K parsed records peak 453 → 217 MB (+5% ins); 1M-line split -13% RAM (+11% ins). Object insertion past 32,768 keys is linear, not quadratic; >65,535 keys now throw `RangeError` instead of silently emptying (Node has no limit).

- **Rejected:** Highlighter units at `-O2` vs `-Oz` (7.5% fewer ins alone, none in the daemon diff, +213 KB); regex inline cache without own props (no change); protocol schema unit at `-O1`/`-Oz` (still 230 s on 1 core: clang SROA on 1 function with >8,000 locals).
- **Remaining:** Highlighting dominates the first diff (2.4× Node, spread across small parser methods); deleting keys from large objects rebuilds the key index (13,200 ins/key @ 1K, not hit in measured requests); `uint8` loops cost 16× Node (needs Porffor type inference); splitting large module initializers would cut the longest compile unit. Unmeasured: macOS, Windows, arm64, real provider sessions.
- **Checks:** `make porffor-smoke` (`porffor-node-parity-check`), PTY, bcrypt, terminal, speech and CLI parity pass. CLI suite: 51/52 (`44-usage` fails before and after, as native refuses external plugins; patch 26 fixed `37-hub-deploy` and `47-hub-run` by removing a `node:readline` cycle). Test262 (`Array`, `Date`, `Object`, `String`, `TypedArray`): all 77 tests differing under `tcc` (random crashes) agree under `clang`.

```sh
node scripts/porffor-load.mjs <paseo> <web-ui-dir> [--perf out.data]
python3 scripts/porffor-primitive-sweep.py --base <old> --new <new> --load base=<a.json> new=<b.json> node=<c.json> --out-json docs/performance/benchmarks/porffor-primitive-sweep.json --out-html docs/performance/benchmarks/porffor-primitive-sweep.html
python3 scripts/porffor-flamegraph.py --before <old.data> --after <new.data> --out-json docs/performance/benchmarks/porffor-flamegraph.json --out-html docs/performance/benchmarks/porffor-flamegraph.html
```

`--from-json` redraws either page from saved results.

## Paseo v0.22.4-8

2026-12-25, quiet Linux x64 host (4-core Intel Xeon @ 2.00 GHz, 15.64 GiB RAM, glibc 2.39, load 0.04). Alternating `v0.22.4-8` (`tp8`), `v0.22.4-3` (`tp3`) and Node `v24.22.3` with the same 2,520,479 B (2.52 MB) Brotli asset; non-GIL Node `http.Agent` for `c=8` bursts.

### Binary sizes and ELF sections

| Binary | `v0.22.4-8` | `v0.22.4-3` | `.text` (`tp8` / `tp3`) | `.rodata` (`tp8` / `tp3`) | `.rela.dyn` (`tp8` / `tp3`) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `paseo` | 30.51 MB | 35.52 MB | 25.52 / 29.94 MB | 4.68 / 4.66 MB | 288 B / 628,008 B |
| `paseo-daemon` | 6.52 MB | 7.18 MB | 5.29 / 5.67 MB | 1.10 / 1.15 MB | 240 B / 225,096 B |
| `paseo-worker` | 84.81 MB | 87.53 MB | 77.65 / 78.50 MB | 6.30 / 6.02 MB | 288 B / 2,189,592 B |
| `paseo-speech-worker` | 6.36 MB | 7.29 MB | 5.07 / 6.25 MB | 1.12 / 0.65 MB | 288 B / 236,256 B |
| `paseo-terminal-worker` | 6.72 MB | 7.65 MB | 5.39 / 6.61 MB | 1.18 / 0.67 MB | 240 B / 247,800 B |
| **Total (5 binaries)** | **134.91 MB** | **145.17 MB** | — | — | **1,344 B / 3,526,752 B (-99.96%)** |

### Quiet-host 3-way comparison

| Metric | `v0.22.4-8` | `v0.22.4-3` | Node `v24.22.3` |
| --- | ---: | ---: | ---: |
| CLI `--version` (p50, n=10; `wait4` med) | 9.17 ms (8.30) | 52.41 ms | 93.10 ms |
| CLI `--help` (p50, n=10) | 12.26 ms | 53.77 ms | 101.31 ms |
| CLI `daemon status`, stopped (p50, n=10) | 45.88 ms | 87.17 ms | 311.34 ms |
| CLI `daemon status`, running (p50, n=5) | 55.69 ms | 93.66 ms | 354.16 ms |
| CLI `ls --json` (p50, n=5) | 24.56 ms | 65.46 ms | 169.39 ms |
| Daemon cold start, wall (p50, n=5; min) | 1,237.0 ms (1,133) | 1,584.2 ms (1,578) | 5,829.9 ms (5,620) |
| Daemon cold start, CPU (p50, n=5) | 1,060 ms | 1,390 ms | 7,320 ms |
| Daemon cold start, minor faults (p50, n=5) | 28,262 | 47,157 | 143,942 |
| Daemon stop, wall (p50, n=5) | 134.27 ms | 168.37 ms | 485.12 ms |
| Daemon idle RSS / PSS | 144.86 / 137.71 MB | 206.97 / 198.86 MB | 473.96 / 320.07 MB |
| Daemon idle CPU over 10 s | 100 ms (1.0%) | 20 ms (0.2%) | 70 ms (0.7%) |
| Post-workload end RSS / PSS | 166.77 / 159.80 MB | 227.96 / 219.97 MB | 592.23 / 430.26 MB |
| HTTP `/api/health`, serial (p50 / rps) | 0.53 ms / 1,686 | 0.64 ms / 1,485 | 0.66 ms / 1,221 |
| HTTP `/api/health`, `c=8` (1.6K burst; 10K sweep) | 4,336 rps (220 ms CPU) / 8,318 rps | 4,392 (340 ms) / 4,810 | 5,111 (350 ms) / 7,753 |
| HTTP `/api/status`, serial (p50 / rps) | 0.56 ms / 1,718 | 0.63 ms / 1,482 | 0.57 ms / 1,586 |
| HTTP `/` HTML, serial (p50 / rps) | 0.68 ms / 1,328 | 1.78 ms / 527 | 0.88 ms / 904 |
| HTTP Brotli 2.52 MB, serial (p50 / rps / CPU) | 1.60 ms / 493.0 / 90 ms | 8.75 / 90.6 / 950 ms | 10.25 / 70.5 / 2,790 ms |
| HTTP Brotli 2.52 MB, `c=8` (rps / MB/s / CPU) | 291.2 / 699.9 / 70 ms | 156.7 / 376.7 / 530 ms | 119.6 / 287.6 / 1,540 ms |
| WS connect, fresh-daemon 1st (warm client) | 8.40 ms | 10.43 ms | 13.46 ms |
| WS connect, warm (p50, n=5) | 5.67 ms | 6.54 ms | 9.76 ms |
| WS `getDaemonStatus`, serial (p50) | 1.08 ms | 1.37 ms | 1.93 ms |
| WS `getDaemonStatus`, `c=16` (rps / p95) | 2,104.9 / 10.53 ms | 1,486.4 / 14.57 ms | 786.9 / 24.67 ms |
| WS `fetchAgents`, serial (p50) | 0.67 ms | 0.69 ms | 0.78 ms |
| WS `fetchAgents`, `c=16` (rps) | 4,860.9 rps | 4,294.4 rps | 3,722.7 rps |
| Git `checkoutStatus` (p50, 500f/50m/10u) | 14.03 ms | 30.54 ms | 24.69 ms |
| Git `checkoutDiff` (p50, n=10; 1st cold) | 46.23 ms (249.7) | 688.52 ms (705.6) | 490.36 ms (490.9) |
| Git `checkoutCommit` (p50, n=5) | 75.27 ms | 115.74 ms | 98.11 ms |
| `fs.watch` 1,000-dir idle CPU (10 s) | 70 ms (0.7%) | 40 ms (0.4%) | 150 ms (1.5%) |
| `fs.watch` change latency (p50, n=5) | 52.61 ms | 52.85 ms | 52.49 ms |

### 12-decade scaling sweeps

`scripts/porffor-scale-report.py` sweeps `10⁰`–`10¹¹`, marks points measured (`M`), projected (`P`, validated linear fit) or not applicable (`N/A`, runtime/host limit), and emits JSON + offline HTML/SVG (byte-identical on `--from-json`). All fits had `R²_log ≥ 0.92`:

| Sweep | Measured | Porffor `-O2` / `v0.22.4-8` | Node `v24.22.3` | Notes |
| --- | --- | --- | --- | --- |
| `json_stringify` | 1 B–100 MB | `0.12 µs → 229.3 ms` (`436 MB/s`, M=9 P=1 N/A=2, `R²_log=0.9514`) | `0.14 µs → 344.4 ms` (`290 MB/s`, M=9 P=0 N/A=3, `R²_log=0.99997`) | Porffor `1.50×` @ 100 MB; Node hits V8 512 MiB string cap @ `1 GB`, Porffor hits 2 GiB i32 / 4 GiB u32 cap @ `10 GB` |
| `fs_read_file_sync` | 1 B–100 MB | `8.0 µs → 188.9 ms` (M=9 P=1 N/A=2, `R²_log=0.9204`) | `11.2 µs → 63.9 ms` (M=9 P=1 N/A=2, `R²_log=0.9994`) | Porffor leads ≤1 MB (`0.52` vs `0.62 ms`), Node ≥10 MB (`6.36` vs `12.30 ms`); both N/A >2 GiB |
| `http_operations` (`/api/health`, `c=8`) | 1–10K reqs | `0.79 → 1,202.2 ms` (`8,318 req/s`, M=5 P=7, `R²_log=0.9824`) | `1.76 → 1,289.8 ms` (`7,753 req/s`, M=5 P=7, `R²_log=0.9675`) | `tp3`: `1.12 → 2,078.8 ms` (`4,810 req/s`, `R²_log=0.9900`); `tp8` is `1.73×` `tp3`, `1.07×` Node |
| `git_file_counts` (`git status -z`) | 1–10K files | `4.69 → 22.03 ms` (M=5 P=2 N/A=5, `R²_log=0.9871`) | `5.89 → 22.33 ms` (M=5 P=2 N/A=5, `R²_log=0.9935`) | Both N/A ≥10M files (`/tmp` inode & Git index cap) |

```sh
python3 scripts/porffor-scale-report.py --input <compare.json> --porf-bin <paseo> --profile <profile.json> --out-html <report.html> --out-json <scale.json>
```

### Physical-floor assessment

- **CLI `--version` (`8.30–9.17 ms`, 169 syscalls, 0 `io_uring_setup`/`epoll_create1`, 1,193 minor faults):** A minimal C `puts("0.22.4")` with the same 12 `.so` libs (`libcrypto`, `libssl`, `libuv`, `libstdc++`, `libbrotli*`, `libzstd`) takes `5.38 ms` (809 minor faults; bare libc `2.07 ms`). The `2.9–3.8 ms` above that need `dlopen` or static linking.
- **Daemon cold start (`1,133–1,237 ms`):** Spawn (`+56 ms`), pre-log `paseo-worker` init (`~744 ms`, 24,409 minor faults, `120.85 MB` RSS vs `167.28 MB`/43,394 in `tp3`), SQLite `Agent storage initialized` (`~106 ms`, 0 WAL-checkpointer errors), `Server listening` (`+915 ms`), readiness (`+1,224 ms`, `~309 ms` for 21 built-in plugins + `paseo-terminal-worker`). >10% gains require splitting `paseo-worker` or changing readiness.
- **HTTP/Brotli & WS RPC:** Bound by loopback, event loop and protocol; keeping `-O2` on `zod/v4/{core,classic}` lifted `fetchAgents` `4,002 → 4,861` and `getDaemonStatus` `1,373 → 2,105 req/s`.
- **Git:** Raw sequential `git` in this 500f/50m repo takes `~30–35 ms` (`status` 8.9, `diff HEAD` 14.9, `diff --cached` 6.1 ms); warm `checkoutDiff` (1-file miss `54.6 ms`) is `~12–16 ms` above that (≤10–15 ms possible by overlapping post-`rev-parse` spawns).
- **`fs.watch`:** `50 ms` debounce plus `~2.6 ms` inotify + WS.

No >5–10% gain remains here without architectural rewrites or parity/safety trade-offs.

## Paseo v0.22.4 on Porffor alpha 28

2026-12-24, one shared Linux x64 host with 32 hardware threads, Node 26.15.1 running
the same patched source. Mean of two interleaved rounds of `scripts/porffor-bench.py`
`--runs 3 --requests 100 --idle-seconds 8` with synthetic web assets (5 KB of HTML, a
2.9 MB Brotli file). Load moved single rounds
by up to 40%, so ignore small differences.

| Workload | Node | `-O2` (default) | `-O3` |
| --- | ---: | ---: | ---: |
| `--version`, CPU | 59 ms | 16 ms | 16 ms |
| `ls`, CPU | 101 ms | 21 ms | 22 ms |
| `daemon status`, stopped, CPU | 222 ms | 38 ms | 38 ms |
| `daemon status`, running, CPU | 222 ms | 40 ms | 40 ms |
| Daemon start, CPU | 4,150 ms | 690 ms | 740 ms |
| Daemon start, wall | 3,221 ms | 838 ms | 891 ms |
| Daemon stop, wall | 253 ms | 130 ms | 132 ms |
| Daemon process-tree RSS | 411 MB | 222 MB | 224 MB |
| Idle daemon, CPU over 8 s | 30 ms | 75 ms | 80 ms |
| HTML, CPU per 100 requests | 40 ms | 60 ms | 65 ms |
| Brotli asset, CPU per 100 requests | 1,655 ms | 540 ms | 540 ms |

Node is ahead on the idle daemon and small HTML responses.

These runs had no workspace open, so they missed the folder polling in the
[port log](../guides/porffor-port.md#native-verification). With a clone of the Paseo repository
open (one 2026-12-25 run each, `packages/app` removed for the 693-folder rows, 20 s to settle):

| Folders | Build | CPU over about 20 s | Request, median / longest | File change reported after |
| ---: | --- | ---: | ---: | ---: |
| 693 | Published v0.22.4 | 19.16 s | 38 / 702 ms | 1.4 s |
| 693 | Patch 13 | 0.11 s | 1.6 / 11 ms | 1.0 s |
| 1,063 | Published v0.22.4 | 0.63 s, watcher setup timed out | 1.1 / 10 ms | 7.5 s |
| 1,063 | Patch 13 | 0.24 s | 1.1 / 39 ms | 1.2 s |
| 1,063 | Node | 0.11 s | 1.4 / 10 ms | 1.3 s |

### Three-hour soak

2026-12-25, `scripts/porffor-soak.mjs` on the same host, one run each: 10,000 agents, a round of
listing, timeline, terminal and web requests every two seconds, and 90 mock agent turns.

| | Node | Published v0.22.4 | Patch 13 |
| --- | ---: | ---: | ---: |
| Failed requests | 0 | 0 | 0 |
| Idle CPU over 5 minutes, before / after | 1.00 / 0.65 s | 7.28 / 7.11 s | 0.99 / 0.35 s |
| CPU, whole run | 619 s | 1,189 s | 977 s |
| Agent list, median in the last hour | 52 ms | 101 ms | 74 ms |
| RSS, median in the last 20 minutes | 399 MB | 266 MB | 313 MB |

Under this steady load, the native daemon uses more CPU than Node.

With patch 13, the live heap grew from 65 to 87 MB, as the mock provider
keeps every event. In a one-hour run without turns (`--no-turns`), it was
63.6 MB after 15 minutes and 63.7 MB after 60. RSS excludes swapped memory, so it
understates growth.

The [release workflow](https://github.com/maci0/turbopaseo/actions/runs/51597967634)
compared the installed archive with npm Paseo v0.22.4, one round each on a GitHub runner:

| Workload | Node | Porffor |
| --- | ---: | ---: |
| `--version`, CPU | 41 ms | 21 ms |
| `ls`, CPU | 84 ms | 26 ms |
| `daemon status`, stopped, CPU | 172 ms | 36 ms |
| `daemon status`, running, CPU | 199 ms | 38 ms |
| Daemon start, CPU | 3,120 ms | 580 ms |
| Daemon start, wall | 2,282 ms | 746 ms |
| Daemon stop, wall | 222 ms | 134 ms |
| Daemon process-tree RSS | 499 MB | 243 MB |
| Idle daemon, CPU | 50 ms | 40 ms |
| HTML, CPU per 100 requests | 40 ms | 60 ms |
| Brotli asset, CPU per 100 requests | 1,080 ms | 340 ms |

`-O3` is not worth using: CLI commands execute within 1% of the instructions
of `-O2`, five CPU-bound programs saved 1 to 5%, and binaries are
slightly larger.

| Binary | v0.20.1, `-O0` | v0.22.4, `-O2 -s` |
| --- | ---: | ---: |
| CLI | 121.6 MB | 34.9 MB |
| Supervisor | 14.3 MB | 7.0 MB |
| Terminal worker | 17.3 MB | 7.7 MB |
| Speech worker | 16.1 MB | 7.3 MB |
| Daemon worker | 313.6 MB | 87.4 MB |

### Build time

One C file, `porf_main.c`, held up the daemon worker: clang spent over 11 CPU minutes,
mostly in register allocation, on a 56,000-case switch dispatching dynamic calls.
Patch 12 makes it a function table: under 2 minutes, and no
compiler process above 1.6 GB. The first `-O2` worker build took 32 minutes with
six jobs; rebuilding 1,387 of its 2,176 units with the patch took 11. A change to
one unit rebuilds the terminal or speech worker in about 20 seconds.
The JavaScript step builds protocol and relay once each and the three independent packages in parallel.

Older figures below are `-O0` builds. The v0.20.1 CI comparison is in the
[research notes](../research/porffor-research.md#paseo-v0201-in-ci).

## Paseo v0.20.0

Published Linux x64 Porffor archive against npm `@getpaseo/cli@0.20.0` on Node
v24.22.3, with isolated homes, loopback, no relay or speech, and the same Expo
web assets, on a four-CPU quota of a Xeon Platinum 8573C. CLI: median
CPU time of five runs after a warm-up. CPU time excludes scheduler wait; wall
time varies with load.

| CLI command | Node CPU | Porffor CPU |
| --- | ---: | ---: |
| `--version` | 101 ms | 62 ms |
| `--help` | 238 ms | 54 ms |
| `daemon status`, stopped | 1,903 ms | 6,055 ms |
| `daemon status`, running | 2,300 ms | 5,016 ms |
| `ls` | 212 ms | 93 ms |
| `workspace ls` | 299 ms | 52 ms |
| `terminal ls` | 275 ms | 50 ms |

Start and stop are medians of three runs. CPU and RSS cover live supervisor and worker descendants, so RSS can count shared pages repeatedly. HTTP batches used serial loopback
requests and a 2,833,594-byte Brotli asset.

| Daemon workload | Node | Porffor |
| --- | ---: | ---: |
| Daemon start, CPU | 18.48 s | 14.12 s |
| Daemon start, wall | 18.88 s | 15.68 s |
| Daemon stop, wall | 2.07 s | 4.88 s |
| Daemon idle, CPU over 10 s | 240 ms | 180 ms |
| Daemon idle, process-tree RSS | 694 MB | 467 MB |
| HTML, CPU per 100 requests | 130 ms | 840 ms |
| HTML, median wall per request | 1.13 ms | 6.87 ms |
| Brotli asset, CPU per 100 requests | 3.35 s | 2.45 s |
| Brotli asset, median wall per request | 13.50 ms | 19.68 ms |

The released daemon needed a temporary `NODE_PATH` to a
`node_modules` with `tsx`, and its built-in plugins failed to load from the
relocated archive, so startup and memory include different plugin work.
[Release](https://github.com/maci0/turbopaseo/releases/tag/v0.20.0)

To rerun, pass each executable and the same unpacked web UI directory to
`python3 scripts/porffor-bench.py <paseo> <web-ui-dir>`. It checks HTTP status and
Brotli bytes and reports CLI CPU and wall time, daemon startup and shutdown,
CPU and RSS, and HTTP service times.

## Paseo Bun performance port

Source pin `545ba17be463d6617300a1d464e9273476ccc3b5` from Paseo Bun revision 26.
Shared changes cover conversation and workspace catalogs, Git discovery and
selected patches, timeline and Chat Find reads, and browser workspace layout and
navigation; the archive's browser UI is built from patched source. Bun AOT,
Tauri packaging and distribution versions stay in the Bun project.
[Paseo Bun workloads](https://github.com/maci0/paseo-bun/tree/235861f3e17502f7d082c5515403e21992aa6e75/benchmarks)

Merged-source probes on Node v24.22.3 isolate the algorithms:

| Workload | Legacy path | Optimized path |
| --- | ---: | ---: |
| Rank the first page of one million conversations, CPU | 2,066 ms | 568 ms |
| Rank one million conversations with a cursor, CPU | 940 ms | 571 ms |
| Wrap backward across one million Chat Find hits, requests | 4,999 | 245 |
| Focus history across one million tabs, wall | 11.31 ms | 0.0035 ms |

The Chat Find fixture had no request latency; its optimized path took 621 ms
wall time versus 576 ms. Streaming 100,000 worktrees used 176,000 KiB peak RSS
and 525 ms CPU, versus 190,000 KiB and 360 ms buffered. A selected
patch among 10,000 Git paths opened in 111 ms. The focus fixture
compares copied with reused membership.

For 1,000 verified daemon-execution lookups over 10,000 SQLite catalog records,
Porffor used 16.37 s of CPU without the execution index and 110 ms with it;
Node 12.17 s and 67 ms (medians of three runs of one
query; only that index is dropped).

End to end on Node, stock npm Paseo and the merged checkout on one host
with the same new Expo export and 2,860,112-byte Brotli asset. Startup and CLI
values are medians of three runs.

| Workload | Stock Node | Merged Node |
| --- | ---: | ---: |
| Daemon start CPU | 14.78 s | 13.11 s |
| Daemon status CPU, stopped | 1.15 s | 2.32 s |
| Daemon status CPU, running | 1.47 s | 1.48 s |
| Idle daemon CPU over 10 s | 380 ms | 140 ms |
| Daemon process-tree RSS | 669 MB | 679 MB |
| Serve Brotli 100 times, CPU | 4.17 s | 3.93 s |

### Installed Porffor archive versus stock Node

GitHub Actions verified the installed archive, then ran both builds on one
Linux x64 runner with the same Brotli asset and bundled plugins. CLI and startup
values are medians of five runs.

| Workload | Stock Node | Merged Porffor |
| --- | ---: | ---: |
| CLI version CPU | 36 ms | 19 ms |
| CLI help CPU | 37 ms | 19 ms |
| List agents CPU | 83 ms | 27 ms |
| List workspaces CPU | 83 ms | 26 ms |
| List terminals CPU | 82 ms | 27 ms |
| Daemon status CPU, stopped | 0.66 s | 1.83 s |
| Daemon status CPU, running | 0.69 s | 1.83 s |
| Daemon startup CPU | 4.07 s | 5.16 s |
| Idle daemon CPU over 10 s | 40 ms | 80 ms |
| Idle daemon process-tree RSS | 745 MB | 432 MB |
| HTML CPU per 100 requests | 30 ms | 200 ms |
| Brotli asset CPU per 100 requests | 2880 ms | 640 ms |
| Brotli asset median wall per request | 3.83 ms | 5.41 ms |

[Verification and benchmark artifacts](https://github.com/maci0/turbopaseo/actions/runs/47859872088)

---

## Turbopaseo Binary Wire v3 (TP3) & 2-stage PGO (`tpui` + `tp3_native.node`)

2026-12-29, on this Linux host (`perf_event_paranoid = 1`) and macOS 27.3.1 arm64 (Apple M4 Pro).

### Wire & transport reductions (Legacy JSON -> TP3)

| Workload | Legacy JSON | TP3 |
| --- | ---: | ---: |
| Full session packets | 769 | 30 |
| Full session wire bytes | 377,452 B | 7,842 B |
| Live session packets | 764 | 29 |
| Medium WAN frame (3,638 B JSON) | 3,638 B | 230 B (Dict-Zstd) / 311 B (Zstd) / 391 B (LZ4) |
| Cold-bootstrap 180-entry timeline (57,676 B JSON) | 57,676 B | 2,228 B (Zstd) / 2,519 B (DictDeflate) / 4,593 B (LZ4) |
| Dict-Zstd encode (4,125 B frame, 1,000 iters) | 42.97 µs (`node:zlib`) | 1.12 µs (C persistent `ZSTD_CCtx`/`ZSTD_CDict`) |
| Batched SQLite WAL journal commit (200 entries) | n/a | 1,466.9 µs / 1 txn (7.33 µs/entry) |

The SQLite journal commits each flush in a single WAL transaction.

The live cross-process Node <-> Rust test (`daemon_socket::tests::live_cross_process_memfd_shm_io_uring_and_zstd_e2e`) verified in 0.01 s: `tp3.sock` -> `server_info` -> `flushThenSendFds(SCM_RIGHTS)` -> anonymous `memfd` + Tokio `AsyncFd` + multishot `io_uring` (`IORING_POLL_ADD_MULTI`) + zero-alloc `next_into()` + dict-Zstd (`libzstd` -> `ruzstd::FrameDecoder`) + native `DIFF_CHUNK (0x27)` / `QUEUE_UPDATE (0x28)` / `FS_FILE_UPDATE (0x29)` + bidirectional `PING`/`PONG`.

### 2-stage LLVM PGO + `target-cpu=native` (`scripts/build-tpui-pgo.ts`, `scripts/build-tp3-native.mjs`)

**Linux x86-64 (`bench-fast`, alternating `perf stat` `tpui --bench`):**

| Run | `instructions:u` | `cycles:u` | Default eframe (µs/f) | Heavy 120-agent retained (µs/f) | Interactive slide (µs/f) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `BASE-1` | 61,786,629,488 | 39,590,683,256 | 68.77 | 167.08 | 283.38 |
| `PGO -1` | 55,974,070,929 | 26,484,830,987 | 81.29 | 118.43 | 128.75 |
| `BASE-2` | 61,811,920,216 | 31,481,081,200 | 70.57 | 118.37 | 382.53 |
| `PGO -2` | 56,071,961,335 | 27,811,744,682 | 61.38 | 94.83 | 152.94 |

**macOS arm64 (M4 Pro, `bench-fast`, 7-run alternating medians; 925/925 `--bench-digest` byte-identical, sha256 `ad2c9e1a...`):**

| Scene | Baseline (µs/f) | PGO (µs/f) |
| --- | ---: | ---: |
| Default (retained / eframe / HUD) | 68.15 / 65.95 / 23.34 | 59.71 / 58.08 / 19.19 |
| Heavy 120-agent / Kanban (retained) | 98.36 / 136.78 | 87.00 / 117.44 |
| Interactive timeline (cache-bypassed) | 114.62 | 102.57 |
| Panel slide (still / moving) | 132.94 / 142.41 | 114.73 / 124.44 |
| Theme change (pooled) | 187.24 | 163.60 |

**`tp3_native.node` PGO + ThinLTO (`scripts/build-tp3-native.mjs`):**
- M4 Pro (Apple Clang, `-mcpu=native`, 5 alternating pairs, identical digests): median `8,353.9 -> 8,024.6 ms` (no overlap).
- Linux x86-64 (Clang, `-march=native`, vs GCC `-O3`): cycles `905.6 M / 733.7 M -> 760.7 M / 722.3 M`, p50 `4.34 / 3.32 -> 3.16 / 3.33 µs`. GCC PGO rejected (+1.8% ins, higher cycle variance).
