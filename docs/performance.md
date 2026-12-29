# Performance

## Performance Document Set

| Document | Scope | Interactive / Raw Artifacts |
| --- | --- | --- |
| [TPUI Frame Budgets, Scaling & Flamegraphs](performance-tpui.md) | Retained GPU panels (`pane.rs`), 12-decade scaling (`N = 1` to `100K`), Find, Markdown, skills scanning, differential CPU flamegraphs | [tpui-perf.html](tpui-perf.html) ([JSON](tpui-perf.json)), [7 HTML flamegraphs](performance-tpui.md#interactive-flamegraph-and-regression-index) |
| [Native Porffor Runtime & Subsystems](performance-runtime.md) | Quiet-host 3-way Porffor vs Node comparison, Porffor patches 24-26, PTY pipe & coalescing, `node:sqlite` cache, `native/xterm`, 3-hour soak | [porffor-flamegraph.html](porffor-flamegraph.html), [porffor-primitive-sweep.html](porffor-primitive-sweep.html), [porffor-pty-bench.json](porffor-pty-bench.json) |
| [Desktop Pickers & Web Turn Timing](picker-performance.md) | Empty split picker (381x), `@` / `@task` mentions (7.8x / 5.5x), `deriveStreamTurnTiming` (13.7x), 25-workload desktop regression sweep | [tpui-pickers.html](tpui-pickers.html), [tpui-desktop-check.html](tpui-desktop-check.html), [picker-profiles/](picker-profiles/) |
| [SQLite 3.55.0 vs libSQL vs Turso 0.8.4](turso-vs-sqlite.md) | 1 -> 100B row scaling, 52-query Paseo SQL audit, 14 `vitest` suites, 16-reader WAL contention | [turso-vs-sqlite.html](turso-vs-sqlite.html) ([JSON](turso-vs-sqlite.json)) |
| [Transcription Benchmark Lab](transcription-benchmark.md) | `sherpa-onnx` v2.0.4 vs `transcribe.cpp` v0.6.0 (CPU & Vulkan GPU): latency, xRT, WER across speed/noise/torture, peak RSS | [scripts/stt-benchmark-lab.ts](../scripts/stt-benchmark-lab.ts) |

`bun scripts/perf-charts.ts` regenerates the static SVG figures for GitHub from saved JSON data:
[frame time](perf-tpui-frametime.svg),
[TPUI scaling](perf-tpui-scaling.svg), [TPUI speedups](perf-tpui-speedups.svg),
[runtime comparison](perf-runtime-comparison.svg), [TPUI flamegraphs](perf-flamegraph-tpui.svg),
[Porffor flamegraph](perf-flamegraph-porffor.svg), and
[speech & storage](perf-speech-and-storage.svg).

---

## Motion and interactions at 120 Hz

2026-12-29, Ryzen 9 9950X with a Radeon RX 7900, `release` builds, a window of 3840×2160 at 120 Hz in
headless KWin, 320 agents (24 working). A `TPUI_SCRIPT` of 120 parts uses keys, clicks, wheel, drags and
almost all pages. `ecef241` with only the new measuring code against the same commit with all changes,
three runs each in turns, host load 30 to 100.

| | Before | After |
| --- | ---: | ---: |
| Refreshes without a new frame while something moves, after the first 12 s | 9,312 of 31,264 | 372 of 40,360 |
| The same in the first 12 s | 520–536 | 13–21 |
| Most instructions in one frame after the first 12 s | 207 M | 47 M |

Before, spinners moved 60 times a second on purpose, so every second refresh had no new frame. That is
most of the first row. It is not a count of stutters. Of the 372 that remain, 131 are in the agent graph,
whose frames take 22 M instructions. The others are spread over the parts and vary between runs. On a calmer
host, with changes still without the last one below, it was 6 of 40,578.

The slowest frame of an action, as instructions because the times followed the load:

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

On the calmer host these took 6.9 to 19.2 ms before and 3.4 to 11.5 ms after. A refresh lasts 8.33 ms. Vibe
Mode, the board and the next tab stayed below it in all three runs. The first letter in the palette and the
agent graph were above it in two runs. Closing a tab, a click on each of two workspaces and the theme were
above it in one. Each time it was a single frame.

What changed:

- What moves asks for the next refresh instead of setting a timer, which ran against the refreshes. In a
  window that the user is not at, it moves 30 times a second, a whole number of refreshes apart.
- The thread that loads a conversation colours its code: 200 lines before the page shows, 1,500 more after.
  Tokens are kept by text and grammar, up to 2 MB of code. A frame that shows known code again, in other
  colours or sizes too, parses nothing.
- The sky of the agent graph (32 MB) and the shader of the corona in Vibe Mode load on a thread. The corona is
  missing in the first frames.
- The task board lays out the cards in view and two more per lane. The others count as high as the average,
  so its scroll bar is an estimate until they were in view.
- A new theme is drawn in the frame after the one that chose it. Both in one frame painted the window twice.
  A theme found by typing is previewed 140 ms after the last key, one chosen with the arrow keys at once.
- The agent graph sorts its agents without copying their names.

What it costs, with only spinners moving:

| | Before | After |
| --- | ---: | ---: |
| Process CPU, two runs, share of a core | 8.7 / 13.3% | 12.1 / 18.0% |
| GPU time (`drm-engine-gfx`), two runs | 1.7 / 1.7% | 3.1 / 3.2% |

Peak memory was 256–273 MiB before and 255–259 MiB after, in ten runs each in balanced order. The CPU time
of the threads that now colour code was not measured.

Scrolling costs the same: 3.1 M instructions, and in those runs a p50 of 0.8 to 3.3 ms before and 0.6 to
3.0 ms after. In the three alternating runs above it was 1.3 to 2.6 ms and 2.4 to 2.8 ms, also at equal
instructions. All of these runs had a load of 21 or more, and most are above the budget of 1 ms.

Rejected: asking for the next frame with `request_repaint` instead of a delay of 1 ns. It adds a frame in
which nothing moves, and kept panels never settle into one mesh.

Checks:

- 1,332 tests passed. With faults planted behind the ten new ones, exactly these failed.
- `--bench-digest`: 14 of 1,345 frames differ, all in `palette.All` and `palette.Themes`, where the preview
  comes later. Two runs of each build do not differ.
- Pictures of kept panels and of the window painted anew differ only in spinners, clocks and the frame counter.
  Filmed changes of the theme show no flash and no holes.

```sh
TPUI_SCRIPT="warm=12,key.ctrl+K=0.8,text.a=0.5,view.Settings=1,click.0.05.0.4=0.8,scroll=3" <bench build>
TPUI_SLOW_FRAMES=3 TPUI_SCRIPT=... <bench build>              # lists the frames above 3 ms, for perf
TPUI_FILM=key.ctrl+K TPUI_SHOTS=<folder> TPUI_SCRIPT=... <bench build>   # saves the frames of a part
```

## Painting a full terminal

2026-12-29, 4-core cloud VM, `bench-fast` build, median of 349 frames: 200 by 50 cells, each with a letter,
painted with JetBrains Mono at 13 px. Each cell used to be a text of its own. Now all letters are one text,
and all fills and lines one mesh. Letters repeat, so each is laid out once per frame.

| Per frame | Paint | Tessellate |
| --- | ---: | ---: |
| Dark letters on light, a text for each cell | 2.42 ms | 0.72 ms |
| Dark letters on light, one text | 0.66 ms | 0.12 ms |
| Light letters on dark, a text for each cell, painted twice | 2.96 ms | 2.61 ms |
| Light letters on dark, one text, painted twice | 1.41 ms | 0.73 ms |

Light letters are painted a second time with part of their opacity, since their edges come out too dark
otherwise. The two ways differ by one of 256 levels in 4 pixels of a 1145 by 845 terminal. Reading the
cells takes 0.47 ms more. A terminal is only painted when it changes, but one full of letters is still
over the budget of 1 ms.

## Process sampler

2026-12-29, Ryzen 9 9950X in daily use with 1,750 to 2,030 processes, release build. CPU time of the thread
that reads `/proc` every two seconds, over 30 to 80 s in a visible window. The three builds ran one after
the other, not in turns, and other work went on.

| Build | Files read of each process | CPU of one core |
| --- | --- | ---: |
| `d45162f` | open files and watches in each sample | 14.6% |
| `cd20e2d` | open files of an idle process in each fifth sample | 12.9% |
| `4aee2cc` | and its file watches in each fifteenth | 6.2% |

With `d45162f` 76% of the samples of `perf` were in reading open files. With `cd20e2d` 55% were in the
`fdinfo` files of inotify handles, which list every watch. A process that opens files is read at once. The
thread stops while nobody reads its samples: a hidden window used about 10% of a core before `8f7cd84`.

## Static Linux programs

2026-12-29. Paseo 0.23.0 built twice from the same sources on a virtual machine with 4 cores and
Ubuntu 24.04: linked with musl and its own libraries by Zig 0.17.1, and linked with the system's
libraries by clang 18.1.3 as in earlier releases. The compiler and the versions of the libraries differ
too, so the numbers compare the two ways to build, not musl with glibc. Three rounds in turns of
`scripts/porffor-bench.py --runs 3 --requests 200 --idle-seconds 4`; the table has the median, and the
lowest and highest round.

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

CPU is counted in steps of 10 ms. Serving Brotli is the only measured load that got more expensive.

## Crash logs and bug reports

2026-12-29, `bench-fast` builds on a VM, `main` with and without the change (`cf691e0`). Three alternating
runs of `--bench-scale`, CPU time of a frame:

| Workload | Without | With |
| --- | ---: | ---: |
| `message.agent` | 5.6–6.6 µs | 5.6 µs |
| `switch.seen` | 1,727–1,807 µs | 1,754–1,806 µs |
| `frame.hover` | 1,038–1,060 µs | 1,027–1,049 µs |
| `frame.scroll` | 1,168–1,192 µs | 1,161–1,190 µs |
| `frame.sidebar` | 228–230 µs | 228–230 µs |

The differences are within the spread between runs.

- The crash log setup takes 0.18 ms of the start. The first frame came after 102.1 ms without the change
  and 103.5 ms with it (12 runs each under Xvfb).
- `--bench-digest` differs in 15 of 1,345 frames, all in `palette.All`, `palette.Commands` and
  `view.Settings`, which have new entries. Two runs without the change do not differ.
- The release keeps function names for the frames in a crash log (`strip = "debuginfo"`), which adds about
  14.5 MB. It has 120.4 MB.

## Favorites in the statistics

2026-12-29, Ryzen 9 9950X, shared host at load 44–92. The favorite prompt comes from Paseo's database,
here 7.8 GB with 2.0 million timeline rows. About 14,000 of them are messages. The first count reads the
messages of each agent through the index on scope and type. Later counts read new rows only.

| First count, release builds, one run each | Time from opening the page | Prompts |
| --- | ---: | ---: |
| Scan of all rows, run second with the file partly cached | 27.4 s | 8,815 |
| By index | 3.3 s | 8,814 |

One message arrived between the runs. Both builds dropped about 90 messages with an id that another
message had. Ids are now compared together with the time.

A report over 97,630 rows of usage gives the same numbers as before, now with favorites. Its maps use the
fast hasher of the app. Over four alternating runs, at a load above 100, instructions went from 9.36 to
8.05 G and cycles from 9.07 to 9.33 G, so there is no gain in time to claim.

## Closing a browser tab

2026-12-29, Ryzen 9 9950X, shared host at load 140–240. The browser engine handles one command at a
time and waits for Chromium's answer to each. The tab strip waited for the engine, so a page that
hung kept its tab on screen. TPUI now removes the tab by the frame after the click or `Ctrl+W`, and
the engine gives up its pending and queued work in that tab.

| Case, one run each | Before | After |
| --- | ---: | ---: |
| Click on X until a picture without the tab, server that never answers | 39,325 ms | 169 ms |
| Click on X until a picture without the tab, idle blank tab | 165 ms | 165 ms |
| Engine closes the tab, server that never answers, 200 queued pointer moves | 64.8 s | < 1 s |

The clicks ran in release builds under Xvfb. The times of 165 and 169 ms are those of the first
picture taken after the click, so they are upper limits. The last row comes from the unoptimized test
build, and `a_page_that_never_answers_does_not_hold_up_closing_its_tab` checks its limit.

## TPUI tab switches on a loaded host

2026-12-29, Ryzen 9 9950X with 123 GB, load 135 to 210 from other builds. The running app had 905 MB in
zram and 145 MB in memory. Its UI thread had taken 711,000 major page faults, but had waited only 6.6 s
for a CPU in 4,268 s of work, as it is already `SCHED_RR`. A page from zram costs the thread 4.1 to 5.2 µs.

`--bench-scale switch` times the first frame after another tab is selected: layout and tessellation
without a window, in two runs with `bench-fast`. `switch.swapped` first moves the heap to swap with
`MADV_PAGEOUT`. `switch.kept` does the same after `perf::keep_in_memory`.

| Rows | Never swapped | Swapped, before | Kept, after | First time shown |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 0.65–0.66 ms | 5.33–5.95 ms | 0.65–0.74 ms | 4.08–4.30 ms |
| 100 | 1.07–1.24 ms | 8.51–8.65 ms | 1.08–1.24 ms | 5.36–5.64 ms |
| 1,000 | 2.31–2.51 ms | 15.99–17.56 ms | 2.17–2.32 ms | 5.55–5.57 ms |
| 10,000 | 9.62–11.43 ms | 34.53–34.76 ms | 9.32–10.59 ms | 13.49–14.26 ms |

- `perf::keep_in_memory` calls `mlockall` after the first frame, for what is touched from then on as well.
  It took 4 ms with 64 MB in memory. It needs an unlimited `RLIMIT_MEMLOCK` (`ulimit -l`), and does nothing
  elsewhere, as allocations would fail at the limit. Past a sixteenth of the physical memory the app
  gives the lock up until it restarts.
- A press of the mouse opens a tab. Before, the release did, so each click also waited for as long as the
  button was down. A finger and Ctrl+Click still act on the release. A tab dragged out of the strip brings
  back the conversation from before the press, to be dropped beside it.
- Rows in the sidebar still open on the release: dragging one into the message box needs the
  conversation that is open.

What remains: the frame goes over all rows of the history twice, at about 500 instructions per row, so
its cost follows the length of the history. Switches of the real window, with upload and GPU time, were
not measured.

## Spoken words in Vibe Mode

2026-12-29, Ryzen 9 9950X, Xvfb at 1440×900 with a software Vulkan renderer, six invented agents and a
stand-in microphone. `TPUI_SCRIPT` counted each frame of a `bench-fast` build in parts of half a second.
The two runs overlapped, at a host load of about 65.

| Part | Instructions per frame, p50 of each half second | Layout p50 |
| --- | ---: | ---: |
| Music only | 3.80–3.83 M | 0.50–0.67 ms |
| Space held, words on screen | 3.84–4.05 M | 0.56–0.82 ms |
| Words fly, label pulses | 4.06–4.37 M | 0.61–0.86 ms |
| Two seconds and more afterwards | 4.07–4.25 M | 0.48–0.68 ms |

The count also rises with the notes on the record, so the words and the pulse cost less than the
difference between the parts. The UI thread used 1.5 to 2.8 ms of CPU per frame in every part, music only
included, which is above the budget of 1 ms. Neither a build without the change nor a real GPU was measured.

## Agent graph label placement

2026-12-29, Ryzen 9 9950X, Xvfb at 1440×900 with the 15-agent stand-in daemon. The graph places
labels once per render. Before the change, debug placement alone took 76 / 154 / 1,961 µs at
p50 / p95 / p99 over 306 renders.

The optimized comparison used the same instrumented release binary for both paths, with the app
built at opt-level 1 and LTO disabled for the app. Each run sampled three seconds of the live 3D
view after opening it and warming for one second. Instructions and cycles are user-space UI thread
counts from `perf stat`, divided by the recorded frame count. Frame and layout times come from
`FrameStats`. The label stage includes placement and drawing preparations on the CPU.

| Run | Frames | Instructions/frame (M) | Cycles/frame (M) | Frame CPU p50 / p95 / p99 (ms) | Layout p50 / p95 / p99 (ms) | Labels p50 / p95 / p99 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| before 1 | 226 | 5.91 | 8.30 | 4.094 / 6.336 / 9.375 | 0.895 / 1.314 / 1.664 | 0.026 / 0.041 / 0.052 |
| after 1 | 182 | 5.99 | 10.54 | 5.864 / 8.518 / 10.813 | 1.122 / 1.558 / 1.866 | 0.039 / 0.060 / 0.073 |
| before 2 | 123 | 5.96 | 11.23 | 6.652 / 10.454 / 12.880 | 1.243 / 1.726 / 1.871 | 0.037 / 0.059 / 0.068 |
| after 2 | 206 | 6.03 | 9.15 | 4.558 / 7.335 / 24.563 | 1.011 / 1.396 / 1.590 | 0.034 / 0.058 / 0.065 |

UI thread instructions rose by 1–2% in both pairs. Frame CPU percentiles varied between runs. The
Xvfb runs exceeded the 1 ms whole-frame CPU budget. GPU time was not measured.

Immediate hiding produced 40 blinks in the rotation test. Keeping the last side and the original
fade timing produced 9. Applying the extra room for new labels to their own discs hid all agent
labels in the stand-in view. The final placement checks that extra room against other discs and
passes the rotation test with visible labels.

## Disk tab of the explorer

2026-12-29, Ryzen 9 9950X, Xvfb at 1440×900 with software rendering, a stand-in daemon and a `bench-fast`
build. The tab was open and Refresh was pressed once per second for 14 s, with 5,000 scratch files of the
shown workspace. Each press brings a new listing.

| Listing split by place and totalled | Instructions/frame p50 / p95 (M) | Layout p50 / p95 / p99 (ms) | Host load |
| --- | ---: | ---: | ---: |
| in the frame that shows it | 7.9 / 28.1 | 0.52 / 5.88 / 55.36 | about 200 |
| by the thread that makes it | 7.9 / 10.7 | 0.66 / 1.73 / 3.32 | 65 to 80 |

The times are not comparable because of the load. On an idle four-core VM the second build took 0.95 / 1.40 /
1.61 ms with the 5,000 files and 0.77 / 1.38 / 1.45 ms without them.

Threads read the worktrees, the folders and the history. The worktrees are read only while the tab is in
view. One listing took 69 ms for `/tmp` with 32,430 entries and 78 ms for `~/.cache` with 419. In a picture
of kept panels and one painted anew, the tab was the same.

## Agent graph drawing

2026-12-29, Ryzen 9 9950X with other builds running (load 100 to 180). Both binaries are
`bench-fast` builds of the same tree. The picture is unchanged: `--bench-digest` gives the same 1,345
hashes, 420 of them of the graph (turning, near, flat, lit, chosen and past, with 120 agents).

The real window, 2419×1623 on the GPU in headless KWin, 100 agents, both binaries at the same time.
`idle` and `hover` are the parts of `TPUI_SCRIPT`, 6 s each. Milliseconds are p50 / p95 / p99, counts
are p50 of the UI thread.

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

Layout and tessellation without a window (`--bench-scale frame.graph=N`), two alternating runs each:

| Agents | Instructions (M) | Cycles (M) | Allocations | Allocated (MB) |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 21.1 → 10.5 | 16.1, 16.4 → 5.6, 6.9 | 2,060 → 371 | 9.1 → 6.3 |
| 300 | 31.1 → 15.7 | 29.6, 32.0 → 15.9, 15.4 | 3,723 → 378 | 13.4 → 9.7 |
| 1,000 | 63.4 → 30.9 | 82.7, 61.0 → 45.0, 41.6 | 7,218 → 429 | 30.7 → 18.1 |

What changed:

- The sines, cosines and focal length of the camera are computed once per frame, not for each point.
- The 900 specks of dust, the circles and the points of a planet are tables. Only the spin, place and
  light of a planet are computed in each frame. The rest is kept per body, with its size step, tilt,
  surface and colour as the key.
- The bars of the time line are tessellated again only when their place, the count of past ones, the
  scale, the tessellation options or the activity change.
- All lines share one list of points, and the mesh takes over the memory of the last one.

The whole frame is still about four times the budget of 1 ms. The UI thread has 120,000 cache misses
per frame. The triangles are written, copied by the tessellator and copied again for the GPU. Drawing
planets, lights and lines as instances with an own shader would avoid most of that. GPU time was not
measured.

Tried and rejected: inlining the projection of a point, and writing a sprite at once without sine and
cosine when it is not turned. Instructions rose by 2–4 %, cycles stayed within the noise.

## Sidebar with one-row projects and bundles

2026-12-29, 4-core Xeon VM, `bench-fast`, `8ba5b39` and the change in turn, two runs each. CPU time from
`--bench-scale sort.sidebar,frame.sidebar`, as the VM has no hardware counters.

| Case | Workspaces | Before | After |
| --- | ---: | ---: | ---: |
| Frame, pointer over the sidebar | 100 | 203–208 µs | 206–211 µs |
| Frame, pointer over the sidebar | 1,000 | 245–262 µs | 239–252 µs |
| All rows built again | 100 | 179–200 µs | 197–281 µs |
| All rows built again | 1,000 | 1.46–1.92 ms | 1.72–1.77 ms |

- The frames differ by less than two runs of one build do. The new pass over the names adds 32 bytes per
  workspace to a build of the rows.
- Grouped by activity, each update of a workspace builds all rows again, as the group follows the time.
- The names in the benchmark make no bundles. Upload and GPU time were not measured.

## TPUI frame time (after `64fff24`)

2026-12-29, Linux `7.4.0-6-cachyos` x86-64, AMD Ryzen 9 9950X, Radeon RX 7900 series. A frame here is
all that the UI thread does for it: layout, tessellation, upload and submit. The budget is 1 ms.

Most of a frame went into laying out and tessellating what had not changed. `pane.rs` now keeps the
geometry of the five panels (sidebar, tabs, conversation, message box, explorer) and of their rows in
GPU buffers. A frame that changes one row paints that row, moves the others by an offset and draws the
rest from before.

Both builds ran at the same time against a stand-in daemon with 320 agents, 24 of them working, a
conversation of 300 rows and a split diff, at 2419×1623 and 60 frames/s. Two runs of 10 s per part,
host load 11 to 20 from other work:

| Part | p50, before → after | p95, before → after | Instructions at p50, before → after |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.72–1.90 → 0.71–0.73 ms | 2.53–2.56 → 1.12–1.16 ms | 6.15 M → 1.50 M |
| Pointer over the conversation | 1.66–1.68 → 0.56–0.76 ms | 1.98–2.49 → 1.11–1.31 ms | 6.24 M → 2.25 M |
| Scrolling | 1.15–2.06 → 0.62–1.44 ms | 1.93–2.93 → 1.11–2.23 ms | 6.50 M → 2.89 M |
| Pointer over the sidebar | 1.47–1.51 → 0.55–0.87 ms | 1.91–2.42 → 1.07–1.41 ms | 6.48 M → 2.67 M |
| Typing | 1.66–1.67 → 0.47–0.80 ms | 2.04–2.68 → 0.72–1.58 ms | 6.45 M → 1.96 M |

With ten daemon events per second (the shown agent writes, others change their status), p50 went from
0.99–1.97 to 0.58–1.14 ms and p95 from 1.96–2.66 to 1.16–1.82 ms. p95 is above the budget in most parts.
Times depend on the load: at 25 to 40 both builds took about twice as long. Instruction counts did not
change. The times are from one build earlier than this commit. The last change only avoids a second layout
when the glyph atlas grows in a frame that keeps nothing.

The first 16 s, while agents and conversations load, stayed as they were: p95 2.31–2.85 → 2.49–2.89 ms, p99
4.09–5.22 → 4.51–5.46 ms. Clicks, keys outside the message box, open menus and dialogs, Find and split
resizing paint everything, as before. Resident memory grew from 198.6 to 200.2 MB. Reserved GPU memory
stayed at 267.6 MB.

### What changed

- Panels and rows stay on the GPU until something they show changes. [`pane.rs`](../native/tpui/src/pane.rs)
  lists the reasons. `state.rs` notes what a daemon event changes: an update of another agent repaints its
  sidebar row and the tabs, new text of the shown agent its last rows.
- What is kept holds a counted reference to its textures. egui frees the sizes of an SVG that nothing asked
  for in the last frames once it has several, and `egui-wgpu` destroys a freed texture even while a bind
  group points to it. Drawing with one ends the program.
- Triangles are ordered by texture and clip rectangle where they do not overlap. An idle frame went from
  313 to about 70 draw calls.
- Spinners that look the same share one tessellated arc per frame.
- Rows have an id of their own, so the hover state stays with its row when the list scrolls.

### Measuring the history (after `9878405`)

A row that was never shown has an estimated height until it is laid out once. Up to eight rows were laid
out per frame, from the oldest on. That moved the text in view, so each of these frames took a second
layout. Now they are laid out beside the view, the nearest first, for up to 0.5 ms per frame. Their heights
apply in the next frame, together with the matching scroll offset. Nothing is measured while a key or a
click moves the list, because the goal of that motion is fixed when it starts.

In the first 16 s, p99 went from 23.8–24.1 M to 15.6–15.9 M instructions and from 8.7–9.9 to 6.8–7.4 ms (two
runs side by side, host load 40 to 55). p50 and p95 stayed as they were. With the wheel at 400 px per frame,
the text moved by 379 to 423 px where the view reached unmeasured rows, and coasted less far. It now moves
as in a measured history.

The chat and Find scenes of `--bench-digest` scroll through unmeasured history, so they show other
positions. With the history measured first, none of the 925 frames differs.

### Clips in panels drawn as one mesh (after `3d0ae32`)

A panel shown unchanged for more than four frames becomes one mesh if it takes more than six draws. That
mesh lost the clip rectangles inside the panel, because the bounds compared with each clip were already
cut off at it. A tab at the end of the strip then ran on below the arrow and the menu button. Draws now
keep the bounds of all their triangles, and a clip that cuts something off stays.

Both builds, `793bab3` with and without the change, ran at the same time with 320 working agents at
1800×1200 and 60 frames/s, `bench-fast`
profile, host load 150 to 200. Two runs, with 10 s of moving spinners and 8 s of the pointer over the
conversation:

| Part | Whole frame p50, before → after | p95 | p99 | Instructions at p50 | Cycles at p50 | Draws per frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Only spinners move, run 1 | 1.61 → 1.77 ms | 2.04 → 2.59 ms | 2.47 → 3.29 ms | 1.30 → 1.30 M | 11.03 → 11.42 M | 60.7 → 63.3 |
| Only spinners move, run 2 | 1.28 → 1.30 ms | 1.66 → 1.71 ms | 2.12 → 2.06 ms | 1.30 → 1.31 M | 8.09 → 8.35 M | 60.5 → 63.3 |
| Pointer over the conversation, run 1 | 2.03 → 1.87 ms | 3.26 → 2.84 ms | 4.47 → 3.20 ms | 1.39 → 1.39 M | 13.18 → 11.78 M | 67.1 → 69.8 |
| Pointer over the conversation, run 2 | 1.48 → 1.46 ms | 2.23 → 2.11 ms | 2.52 → 2.50 ms | 1.39 → 1.39 M | 9.24 → 9.26 M | 67.0 → 69.5 |

The kept clips cost about three draws per frame. The times differ in both directions between runs, and
both builds are above the budget at this load. GPU time was not measured. None of the 925 frames of
`--bench-digest` differs, but it does not draw kept meshes. Past the end of the strip, the picture from kept
parts now equals the one painted anew.

### With the shipped settings (`4576ccc`)

The tables above come from `bench-fast` builds. These use the `release` profile, on the same scene, with two
runs side by side of 10 s per part, host load 18 to 23:

| Part | p50, `64fff24` → `4576ccc` | p95 | Instructions at p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 1.44–1.68 → 0.63–0.70 ms | 2.60–2.98 → 1.17–1.33 ms | 5.81 M → 1.46 M |
| Pointer over the conversation | 1.50–1.82 → 0.66–0.96 ms | 2.62–3.00 → 1.34–1.77 ms | 5.89 M → 2.18 M |
| Scrolling | 1.56–1.66 → 0.88–1.06 ms | 2.09–2.39 → 1.25–1.53 ms | 6.14 M → 2.78 M |
| Pointer over the sidebar | 1.57–1.84 → 0.79–1.10 ms | 2.43–3.30 → 1.30–1.94 ms | 6.15 M → 2.56 M |
| Typing | 1.67–1.68 → 0.84–0.85 ms | 2.30–2.66 → 1.17–1.48 ms | 6.13 M → 1.91 M |

p50 is within the budget except for scrolling and the pointer over the sidebar in one of the two runs. p95 is
above it in every part and depends on the other work on the host: the 2.78 M instructions of scrolling took
4.4 to 10.8 M cycles, depending on the run.

### Profile-guided build

`make tpui TPUI_PGO=1` builds twice: once to record a session, once optimized for it. The session is
`scripts/tpui-session.ts`, which drives a window on its own Xvfb against a stand-in daemon, followed by
`--bench-digest`. It needs Bun, Xvfb, a Vulkan driver (Mesa's software one is enough) and `llvm-profdata` of
rustc's LLVM version (`rustup component add llvm-tools`). On a VM with 4 cores it took 23 minutes instead
of 14. The result runs on any x86-64 CPU. `scripts/build-tpui-pgo.ts` targets the CPU of the host and records
`--bench`, which has no window.

`4576ccc` without and with the profile, two runs side by side, host load 18 to 37:

| Part | p50, without → with | p95 | Instructions at p50 |
| --- | ---: | ---: | ---: |
| Only spinners move | 0.65–1.05 → 0.51–0.88 ms | 1.16–1.66 → 0.89–1.47 ms | 1.46 M → 1.33 M |
| Pointer over the conversation | 0.93–1.02 → 0.79–0.84 ms | 1.41–1.59 → 1.17–1.35 ms | 2.17 M → 1.97 M |
| Scrolling | 0.93–1.39 → 0.80–1.23 ms | 1.44–2.39 → 1.23–2.10 ms | 2.78 M → 2.53 M |
| Pointer over the sidebar | 1.27–1.43 → 1.12–1.25 ms | 1.98–2.50 → 1.78–2.14 ms | 2.56 M → 2.34 M |
| Typing | 0.84–1.19 → 0.69–0.94 ms | 1.46–2.01 → 1.18–1.59 ms | 1.91 M → 1.69 M |

The calmest two runs, at a load of 11 to 16, compare `4576ccc` with `dd98f21` and a profile from the VM:

| Part | p50, without → with | p95 |
| --- | ---: | ---: |
| Only spinners move | 0.53–0.59 → 0.32–0.54 ms | 0.75–1.38 → 0.54–1.02 ms |
| Pointer over the conversation | 0.57–1.26 → 0.45–1.09 ms | 0.90–2.25 → 0.80–1.77 ms |
| Scrolling | 0.94–1.18 → 0.80–1.08 ms | 1.66–2.10 → 1.53–1.93 ms |
| Pointer over the sidebar | 0.64–0.88 → 0.65–0.85 ms | 0.93–1.51 → 0.97–1.62 ms |
| Typing | 0.60–0.62 → 0.51–0.61 ms | 0.95–0.98 → 0.83–0.98 ms |

In the better of these runs, only scrolling is above the budget at p95. In the other, only typing is within it.
`0b30706` with a profile, in one run at a load of 12 to 14: p50 0.50 to 0.79 ms in all parts, p95 0.74 ms
(typing) to 1.32 ms (pointer over the conversation).

In the first 16 s, p99 went from 4.36–4.44 to 3.69–3.79 ms at a load of 18 to 37. A profile recorded on the VM
with Mesa's software Vulkan saves as many instructions as one from the GPU of the host. The binary shrank from
107 to 92 MB. The release workflow builds the Linux client this way.

### Tried and rejected

- Replaying stored meshes through egui instead of GPU buffers: every frame still copied and uploaded them.
- Other glibc `malloc` thresholds, large pages for code, and pinning the UI thread: no gain above the noise.
- A profile recorded from `--bench-digest` alone: 0 to 3% fewer instructions with the `release` settings and no
  measurable time. It has no window, so upload, submit and the kept panels never run.

### Checks

- 957 tests passed, 18 of them on what makes a part repaint and how it is stored.
- `--bench-digest`: of 925 frames, 21 show another hover state for one frame because of the row ids. Up to
  two `stream.mixed` frames vary between runs of one build, since syntax colours arrive from a thread.
- `TPUI_SCRIPT="warm=16,scroll=2,shot=4"` with `TPUI_SHOTS=<folder>` saves the window from kept parts and
  painted anew. In five pairs only what moves differed.

```sh
TPUI_SCRIPT="warm=16,idle=10,hover=10,scroll=10,sidebar=10,click_composer=1,type=10" <bench build>
TPUI_PANES=0 <bench build>   # keeps nothing
```

## Full-repository optimization pass (`8dd4e99` → `b4a6358`)

2026-12-28, Linux `7.4.0-6-cachyos` x86-64, AMD Ryzen 9 9950X (16C/32T), `perf_event_paranoid = 1` (`instructions:u` hardware counters; `bpftrace` unavailable without `CAP_DAC_READ_SEARCH`). TPUI compares clean `bench-fast` (`--features bench`) builds at `8dd4e99` (Before) and `b4a6358` (After) across all 22 cases in the [12-decade scale report](tpui-perf.html) ([raw JSON](tpui-perf.json)).

### TPUI scaling and frame budgets

| Workload | N | Instructions/op (before → after) | Speedup | Allocs/op (before → after) | Alloc bytes/op (before → after) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `update.agent` | 10,000 | 179.12 M → 1.43 M | 125.05× | 250,962 → 517 | 8.89 MB → 557 KB |
| `update.agent` | 100,000 | skipped (>8 s) → 1.51 M | O(N) → O(log N) | — → 518 | — → 762 KB |
| `update.workspace` | 10,000 | 131.27 M → 1.33 M | 99.06× | 200,922 → 494 | 5.42 MB → 553 KB |
| `update.workspace` | 100,000 | skipped (>8 s) → 1.38 M | O(N) → O(log N) | — → 495 | — → 758 KB |
| `palette.idle` | 10,000 | 46.69 M → 1.81 M | 25.80× | 10,520 → 498 | 4.94 MB → 932 KB |
| `palette.idle` | 100,000 | skipped (>8 s) → 1.82 M | O(N) → O(1) | — → 499 | — → 1.14 MB |
| `frame.board` | 10,000 | 16.88 M → 2.30 M | 7.33× | 849 → 821 | 1.29 MB → 1.29 MB |
| `history.load` (per row) | 10,000 | 52,390 → 8,228 | 6.37× | 9 → 6 | 6,308 B → 6,232 B |
| `history.load` (per row) | 100,000 | skipped (>8 s) → 8,324 | O(N²) → O(N) | — → 6 | — → 5,763 B |
| `frame.sidebar` | 10,000 | 6.82 M → 1.32 M | 5.15× | 429 → 423 | 700 KB → 749 KB |
| `frame.sidebar` | 100,000 | skipped (>8 s) → 1.33 M | O(N) → O(1) | — → 423 | — → 758 KB |
| `palette.type` | 10,000 | 122.70 M → 30.45 M | 4.03× | 43,074 → 3,035 | 11.28 MB → 3.08 MB |
| `stream.code` | 100,000 | 20.61 M → 5.59 M | 3.68× | 4,893 → 1,646 | 18.08 MB → 4.63 MB |
| `sort.sidebar` | 10,000 | 83.79 M → 34.06 M | 2.46× | 180,422 → 30,358 | 3.42 MB → 501 KB |
| `frame.hover` | 10,000 | 3.95 M → 2.13 M | 1.86× | 677 → 656 | 515 KB → 497 KB |
| `frame.scroll` | 10,000 | 4.30 M → 2.36 M | 1.82× | 777 → 756 | 562 KB → 550 KB |
| `frame.long_turn` | 10,000 | 3.53 M → 2.06 M | 1.72× | 687 → 666 | 530 KB → 511 KB |
| `find.idle` | 10,000 | 4.14 M → 2.41 M | 1.71× | 790 → 729 | 562 KB → 551 KB |
| `stream.after_history` | 10,000 | 4.50 M → 2.67 M | 1.69× | 835 → 811 | 615 KB → 596 KB |
| `find.type` | 10,000 | 10.54 M → 6.50 M | 1.62× | 5,472 → 942 | 931 KB → 891 KB |
| `sort.workspaces` | 10,000 | 40.98 M → 28.51 M | 1.44× | 20,002 → 1 | 1.44 MB → 720 KB |
| `sort.agents` | 10,000 | 48.45 M → 35.98 M | 1.35× | 50,015 → 12,002 | 3.47 MB → 435 KB |
| `stream.table` | 10,000 | 5.14 M → 4.99 M | 1.03× | 2,798 → 1,922 | 1.14 MB → 1.09 MB |

Differential CPU flamegraphs (same input and operation count, `instructions:u`): [update.workspace](tpui-update-workspace-flamegraph.html), [palette.idle](tpui-palette-flamegraph.html), [frame.board](tpui-frame-board-flamegraph.html), [history.load](tpui-history-flamegraph.html), [stream.code](tpui-stream-code-flamegraph.html), [frame.hover](tpui-frame-hover-flamegraph.html).

### Native, Porffor, xterm, and CLI improvements

| Subsystem | Workload | Before → After | Change |
| --- | --- | ---: | ---: |
| `native/pty/pty.c`, `native/porffor/pty.mjs` (`4367359`) | PTY 1 MB burst (elapsed / worker CPU / events) | 415.8 ms → 115.4 ms / 12.88 ms → 8.27 ms / 33 → 24 | 3.60× faster, 1.56× less CPU |
| `native/pty/pty.c`, `native/porffor/pty.mjs` (`4367359`) | PTY 10 MB burst (elapsed / worker CPU) | 3,888.9 ms → 1,758.8 ms / 104.4 ms → 80.8 ms | 2.21× faster, 1.29× less CPU |
| `native/pty/pty.c` (`4367359`) | PTY idle worker CPU | 0.067 ms/s → 0.034 ms/s | 1.97× less CPU |
| `patches/porffor/31-runtime-node-sqlite-cache-prepared-statements.patch` (`29b99e4`) | `node:sqlite` `.run()` / `.get()` (N=5,000) / `.all()` (50K rows) | 25.2 ms → 10.9 ms / 28.3 ms → 13.0 ms / 48.0 ms → 36.5 ms | 2.31× / 2.17× / 1.31× faster |
| `native/xterm` (`dcd5cb4`) | `SerializeAddon` 2,000 / 5,000 rows (Porffor native, identical hash) | 233.8 ms → 74.8 ms / 612.4 ms → 179.9 ms | 3.13× / 3.40× faster |
| `tp/daemon.ts`, `tp/index.ts` (`ad67d4c`) | Daemon lifecycle / binary download / update check | Eliminated redundant `daemon status` spawns, `Buffer.concat` copy, and no-op downloads via `.sha256` pre-check | Lower CLI latency and I/O |

### Key architectural and algorithmic changes

- **TPUI streaming & syntax highlighting (`4b1c73a`)**: Incremental `CodeLines` galley mutation shapes only newly completed and trailing lines instead of cloning all `LayoutSection`s; column-0 `OpenFence` fast path appends in O(delta) while matching `pulldown_cmark` trailing 1..=3 space buffering; thread-local syntax lookup and readiness caches remove per-call mutex contention and 200+ syntax scans.
- **TPUI timeline, sorting, sidebar, palette, kanban, and frame loop (`85b04a8`..`b4a6358`)**: O(1) `pending_sent` guard and `call_id` index convert `history.load` from O(N²) to O(N); fast ASCII UTC ISO-8601 parsing and cached local clock formatting; incremental `attention_rows` and `running_agent_ids` indices eliminate per-frame full-agent scans in `show_attention` and `has_any_running_agent`; sidebar reveal misses are cached by `(selection, versions, row_count)` so 100K-agent frames stay O(1); zero-alloc sidebar project key borrows, single-pass status bucketing, and in-place truncation; virtualized O(visible) command palette with cached sections and ASCII fast-path matcher; O(log N) binary-search `lane_tops` kanban culling with `Arc<Vec<f32>>` heights and O(1) revision fingerprinting; `render_cache` non-replay short-circuit skips eligibility/hashing/recording/baking when `TPUI_REPLAY` is unset; lock-free `text_pixel`, cached `menu_width`, lazy composer popup sizing, O(1) `is_last` tab check, direct count-only Myers diff stats, ASCII zero-alloc `find::matches_str`, bounded 64 MiB/256-entry SVG LRU cache, per-scan `units` canonicalization cache, NVML-covered DRM/KFD scan skips in `gpu.rs`, O(log H) `Body::worked` + adjacency list `Galaxy::around` + reusable `settle()` scratch buffers in `agent_graph.rs`, `OnceLock` browser discovery + 32-char stack IHDR decode in `browser.rs`, and mount-gated `/proc`/`/sys` reads in `fs_stats.rs`.
- **Native PTY, SQLite, xterm, and `tp`**: Ring-head O(1) write queue + non-blocking direct-write fast path + 256 KiB read buffer with adaptive burst coalescing (`< 4096 B` immediate re-arm, `>= 4096 B` 2 ms coalesce); bounded 128-entry per-database LRU prepared-statement and column-name cache in Porffor `node:sqlite`; O(R·C) array-joined `SerializeAddon` + packed fg/bg integer fast path + linear `utf32ToString`.

### Tried and rejected

- **PTY immediate re-arm whenever `size < buffer_len` (`pty.c` v1)**: Linux PTY reads return 4 KiB chunks, so re-arming below 256 KiB triggered 289 events (vs 33 baseline) and spiked RSS from 7 MB to 17 MB on 1 MB bursts. Replaced with `< 4096 B` immediate re-arm for interactive echoes and 2 ms coalescing for `>= 4096 B` bursts (`3.60×` faster with 24 events and `1.56×` less CPU).
- **Skipping offscreen closed turn headers in `ChatDisplay::CollapseTurns` (`ui/timeline.rs`)**: Produced 4 isolated scroll-frame hash diffs in `--bench-digest`; reverted while keeping batched offscreen row spacing (`skipped_space`).

### Verification and commands

- TPUI: 618/619 unit tests passed at `b4a6358` including isolated-`PASEO_HOME` CDP browser E2E (`1` unrelated pre-existing failure in `ui::tests::the_empty_states_of_all_pages_are_at_the_same_height`); `cargo clippy --bins` clean on all modified modules; 0/915 `--bench-digest` frame diffs on clean `XDG_*` runs per isolated optimization wave; 10,000-doc `TPUI_FUZZ=10000` Markdown streaming fuzz test passed.
- Native/CLI: `make -s porffor-pty-check`, `make -s tp-check`, and `git apply --reverse --check --unidiff-zero --directory=native/xterm/upstream native/xterm/local.patch` all passed.

```sh
python3 scripts/tpui-scale-report.py --run Before@8dd4e99=<old> After@b4a6358=<new>
scripts/tpui-profile.sh <binary> update.workspace=10000 after_update_workspace.data
python3 scripts/porffor-flamegraph.py --before before.data --after after.data \
  --out-json docs/tpui-update-workspace-flamegraph.json \
  --out-html docs/tpui-update-workspace-flamegraph.html
make -s porffor-pty-bench
```

## TPUI Find and streamed Markdown

Linux x86-64, Ryzen 9 9950X. Synthetic cases used optimized builds from
`9a4d83f` with and without the changes. The [scale report](tpui-perf.html) includes the original audit and previous optimization builds.

| Workload | Instructions per operation, before → after | Allocations per operation, before → after |
| --- | ---: | ---: |
| Find, 10,000 conversation rows | 226.1 M → 10.6 M | 35,222 → 5,472 |
| Streamed prose, 100,000 bytes | 12.6 M → 2.04 M | 12,433 → 692 |
| Streamed table, 10,000 bytes | 6.86 M → 5.14 M | 5,210 → 2,798 |
| Idle Find, 10,000 rows | 4.15 M → 4.15 M | 790 → 790 |

Find selects the active result in one pass over ordered rows and matches, reducing O(rows × matches) to O(rows + matches). ASCII match counting skips the folded text allocation. Non-ASCII text keeps the existing case-folding path.

Markdown keeps completed top-level blocks and re-parses the active suffix.
For prose split into short blocks, parsing each append depends on the suffix
length instead of the entire document. Link definitions trigger a full parse.
Open tables are re-parsed, reusing layouts for unchanged cells.

The history benchmark's forecast now separates setup time from measured
work. The synthetic 100,000-row history load exceeded the time forecast.
Production loads one history page at a time.

The [raw data](tpui-perf.json) include repeat runs, sample ranges, CPU counters
and allocator measurements. The [Find flamegraphs](tpui-find-flamegraph.html)
use 2,599 before and 121 after samples over the same input and operation count.
The available eBPF tracer lacked the required capability.

The isolated TPUI suite passed 530 tests with three ignored. The extended
Markdown test streamed 100,000 generated documents and compared each update
with a full parse. The optimized build and Clippy passed on Linux.

```sh
python3 scripts/tpui-scale-report.py
python3 scripts/tpui-scale-report.py --run Before=<old> After=<new> \
  --cases find stream.prose,stream.table=10000
scripts/tpui-profile.sh <binary> find.type=10000 find.data
python3 scripts/porffor-flamegraph.py --from-json docs/tpui-find-flamegraph.json \
  --out-html docs/tpui-find-flamegraph.html
```

## Native terminal readiness

Linux x86-64, Ryzen 9 9950X. Both builds used the same synthetic workload and
compiler flags. Output cases report the median of five runs at 1 MB. CPU time
covers the worker process, and elapsed time includes the shell.

| Metric | Timer polling | Readiness pipe |
| --- | ---: | ---: |
| Elapsed time, 1 MB | 2,570 ms | 311 ms |
| Worker CPU time, 1 MB | 37.2 ms | 10.9 ms |
| Output events, 1 MB | 248 | 28 |
| Echo median, 100 round trips | 6.33 ms | 0.36 ms |
| Echo p95 | 10.57 ms | 1.88 ms |
| Idle worker CPU per second | 6.59 ms | 0.07 ms |

The native thread waits for PTY readiness and wakes JavaScript through a
pipe. The first read after idle runs immediately, then reads batch output in
64 KiB buffers while the terminal is active. The Linux smoke test covers
ordered UTF-8 output, queued input, resize, and exit. The native worker check
covers authentication, shell output, and shutdown. The descriptor exhaustion check confirmed child reaping on startup failure. macOS and Windows verification is pending.

Run `make -s porffor-pty-bench` to repeat the benchmark.
[Saved samples](porffor-pty-bench.json) include the 10 MB candidate run. The
timer build skipped that size because it exceeded the time forecast.

## Porffor patches 24–26 and the terminal codec

2026-12-28, Ryzen 9 9950X (32 threads), shared host at load 25–75, so results compare
user-space instructions, which vary by a few percent between runs where CPU time doubles.
Before is `54aa1a1`. Node is v26.15.1 running the same Paseo.

### Daemon load

`scripts/porffor-load.mjs` starts an isolated daemon with 2,000 stored agents and sends fixed
work. Million worker instructions per request, two paired runs before and after, one for Node:

| Request | Before | After | Change | Node |
| --- | ---: | ---: | ---: | ---: |
| List 100 of 2,000 agents | 187.3 | 140.3 | -25% | 106.0 |
| List workspaces | 214.4 | 159.1 | -26% | 132.0 |
| Read a file | 7.5 | 5.6 | -25% | 2.4 |
| List commits | 38.3 | 36.7 | -4% | 52.7 |
| Diff of 40 files, highlighted once | 986 | 974 | within noise | 412 |
| HTML page | 0.5 | 0.4 | -17% | 0.5 |
| 2,000 lines of terminal output | 298.6 | 75.0 | -75% | 38.1 |
| Ten-second mock agent turn | 910 | 868 | -5% | 353 |
| Read a timeline | 6.5 | 4.7 | -27% | 2.8 |

Private memory after the load is 171–188 MB (216–218 before, 212 on Node). Three seconds after
start the worker holds 150 MB instead of 131 MB, because faster allocation gives the collector
fewer early cycles; the idle collection two seconds later brings both to about 120 MB. The five binaries grow by 1.4 MB (1.0%).

[Flamegraphs](porffor-flamegraph.html) show the worker before, after and as a difference.
[Primitive sweeps](porffor-primitive-sweep.html) show CPU time per item from 1 to 10¹¹ items,
measured, projected or impossible, and instructions for every primitive. Both pages are self-contained. Commands follow at the end of this section.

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

Slower: `RegExp.test` by 11%, throwing and catching by 6%, `parseInt` by 5%.

The collector let garbage reach twice the live heap while most of it survived. Above 32 MB it
now stops at the live size: parsing 300,000 records peaks at 217 MB instead of 453 MB for 5%
more instructions, and splitting a million-line string costs 11% more for 13% less memory.

Filling an object with 65,535 keys was quadratic past 32,768 and is now linear. More keys than
that silently emptied the object and now throw a `RangeError`; Node has no such limit.

### Tried and rejected

| Experiment | Result |
| --- | --- |
| Highlighter units at `-O2` instead of `-Oz` | 7.5% fewer instructions alone, none in the daemon diff, 213 KB more code |
| Inline cache for regular expressions without own properties | No change in any regular expression case |
| The protocol schema unit at `-O1` or `-Oz` | Still 230 s of one core: clang's scalar replacement on one function with over 8,000 locals |

### What remains

- Highlighting is most of a first diff and 2.4 times Node's cost. It is spread over the parser's
  small methods, without a dominant frame.
- Deleting keys from a large object rebuilds its key index: 13,200 instructions per key at
  1,000 keys. No measured request does it.
- `uint8` reads in a loop cost 16 times Node's, which compiles them to loads. That needs type
  inference in Porffor, not another fast path.
- Splitting large module initializers would shorten the longest compile unit, and with it the
  build.

Not measured: macOS, Windows, arm64, and real provider sessions.

### Checks

`make porffor-smoke` includes `porffor-node-parity-check`, which runs the changed builtins
natively and under Node and compares the output. PTY, bcrypt, terminal, speech and CLI parity
checks pass. The CLI suite passes 51 of 52 tests: `44-usage` fails before and after, because it
needs a third-party plugin, which native builds refuse. `37-hub-deploy` and `47-hub-run` failed
before and pass since patch 26 removed the `node:readline` import cycle. On
test262's Array, Date, Object, String and TypedArray directories, all 77 tests whose result
differed under tcc, which crashes at random with both compilers, agree when built with clang.

```sh
node scripts/porffor-load.mjs <paseo> <web-ui-dir> [--perf out.data]
python3 scripts/porffor-primitive-sweep.py --base <old> --new <new> \
  --load base=<a.json> new=<b.json> node=<c.json> \
  --out-json docs/porffor-primitive-sweep.json --out-html docs/porffor-primitive-sweep.html
python3 scripts/porffor-flamegraph.py --before <old.data> --after <new.data> \
  --out-json docs/porffor-flamegraph.json --out-html docs/porffor-flamegraph.html
```

`--from-json` redraws either page from its saved results.

## Paseo v0.22.4-8

2026-12-25, quiet Linux x64 host (4-core Intel Xeon @ 2.00 GHz, 15.64 GiB RAM, glibc 2.39,
load 0.04). Alternating 3-way comparison of installed `v0.22.4-8` (`tp8`), `v0.22.4-3`
(`tp3`), and Node `v24.22.3` with the same 2,520,479-byte (2.52 MB) Brotli asset and
non-GIL Node `http.Agent` for `c=8` HTTP bursts.

### Binary sizes and ELF sections

| Binary | `v0.22.4-8` | `v0.22.4-3` | Delta | `.text` (`tp8` / `tp3`) | `.rodata` (`tp8` / `tp3`) | `.rela.dyn` (`tp8` / `tp3`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `paseo` | 30.51 MB | 35.52 MB | -14.1% | 25.52 / 29.94 MB | 4.68 / 4.66 MB | 288 B / 628,008 B |
| `paseo-daemon` | 6.52 MB | 7.18 MB | -9.2% | 5.29 / 5.67 MB | 1.10 / 1.15 MB | 240 B / 225,096 B |
| `paseo-worker` | 84.81 MB | 87.53 MB | -3.1% | 77.65 / 78.50 MB | 6.30 / 6.02 MB | 288 B / 2,189,592 B |
| `paseo-speech-worker` | 6.36 MB | 7.29 MB | -12.8% | 5.07 / 6.25 MB | 1.12 / 0.65 MB | 288 B / 236,256 B |
| `paseo-terminal-worker` | 6.72 MB | 7.65 MB | -12.2% | 5.39 / 6.61 MB | 1.18 / 0.67 MB | 240 B / 247,800 B |
| **Total (5 binaries)** | **134.91 MB** | **145.17 MB** | **-7.1%** | — | — | **1,344 B / 3,526,752 B (-99.96%)** |

### Quiet-host 3-way comparison

| Metric | `v0.22.4-8` | `v0.22.4-3` | Node `v24.22.3` | `tp8` vs `tp3` | `tp8` vs Node |
| --- | ---: | ---: | ---: | ---: | ---: |
| CLI `--version` (p50, n=10; `wait4` med) | 9.17 ms (8.30) | 52.41 ms | 93.10 ms | 5.72× faster | 10.15× faster |
| CLI `--help` (p50, n=10) | 12.26 ms | 53.77 ms | 101.31 ms | 4.39× faster | 8.26× faster |
| CLI `daemon status`, stopped (p50, n=10) | 45.88 ms | 87.17 ms | 311.34 ms | 1.90× faster | 6.79× faster |
| CLI `daemon status`, running (p50, n=5) | 55.69 ms | 93.66 ms | 354.16 ms | 1.68× faster | 6.36× faster |
| CLI `ls --json` (p50, n=5) | 24.56 ms | 65.46 ms | 169.39 ms | 2.67× faster | 6.90× faster |
| Daemon cold start, wall (p50, n=5; min) | 1,237.0 ms (1,133) | 1,584.2 ms (1,578) | 5,829.9 ms (5,620) | 1.28× (1.39× min) | 4.71× (4.96× min) |
| Daemon cold start, CPU (p50, n=5) | 1,060 ms | 1,390 ms | 7,320 ms | 1.31× less | 6.91× less |
| Daemon cold start, minor faults (p50, n=5) | 28,262 | 47,157 | 143,942 | 1.67× fewer | 5.09× fewer |
| Daemon stop, wall (p50, n=5) | 134.27 ms | 168.37 ms | 485.12 ms | 1.25× faster | 3.61× faster |
| Daemon idle RSS / PSS | 144.86 / 137.71 MB | 206.97 / 198.86 MB | 473.96 / 320.07 MB | 1.43× / 1.44× smaller | 3.27× / 2.32× smaller |
| Daemon idle CPU over 10 s | 100 ms (1.0%) | 20 ms (0.2%) | 70 ms (0.7%) | 0.20× | 0.70× |
| Post-workload end RSS / PSS | 166.77 / 159.80 MB | 227.96 / 219.97 MB | 592.23 / 430.26 MB | 1.37× / 1.38× smaller | 3.55× / 2.69× smaller |
| HTTP `/api/health`, serial (p50 / rps) | 0.53 ms / 1,686 | 0.64 ms / 1,485 | 0.66 ms / 1,221 | 1.14× faster | 1.38× faster |
| HTTP `/api/health`, `c=8` (1.6K burst; 10K sweep) | 4,336 rps (220 ms CPU) / 8,318 rps | 4,392 (340 ms) / 4,810 | 5,111 (350 ms) / 7,753 | 1.73× (10K) | 1.07× (10K), 1.59× less CPU |
| HTTP `/api/status`, serial (p50 / rps) | 0.56 ms / 1,718 | 0.63 ms / 1,482 | 0.57 ms / 1,586 | 1.16× faster | 1.08× faster |
| HTTP `/` HTML, serial (p50 / rps) | 0.68 ms / 1,328 | 1.78 ms / 527 | 0.88 ms / 904 | 2.52× faster | 1.47× faster |
| HTTP Brotli 2.52 MB, serial (p50 / rps / CPU) | 1.60 ms / 493.0 / 90 ms | 8.75 / 90.6 / 950 ms | 10.25 / 70.5 / 2,790 ms | 5.44× (10.6× less CPU) | 6.99× (31.0× less CPU) |
| HTTP Brotli 2.52 MB, `c=8` (rps / MB/s / CPU) | 291.2 / 699.9 / 70 ms | 156.7 / 376.7 / 530 ms | 119.6 / 287.6 / 1,540 ms | 1.86× (7.6× less CPU) | 2.43× (22.0× less CPU) |
| WS connect, fresh-daemon 1st (warm client) | 8.40 ms | 10.43 ms | 13.46 ms | 1.24× faster | 1.60× faster |
| WS connect, warm (p50, n=5) | 5.67 ms | 6.54 ms | 9.76 ms | 1.15× faster | 1.72× faster |
| WS `getDaemonStatus`, serial (p50) | 1.08 ms | 1.37 ms | 1.93 ms | 1.27× faster | 1.79× faster |
| WS `getDaemonStatus`, `c=16` (rps / p95) | 2,104.9 / 10.53 ms | 1,486.4 / 14.57 ms | 786.9 / 24.67 ms | 1.42× faster | 2.67× faster |
| WS `fetchAgents`, serial (p50) | 0.67 ms | 0.69 ms | 0.78 ms | 1.03× faster | 1.16× faster |
| WS `fetchAgents`, `c=16` (rps) | 4,860.9 rps | 4,294.4 rps | 3,722.7 rps | 1.13× faster | 1.31× faster |
| Git `checkoutStatus` (p50, 500f/50m/10u) | 14.03 ms | 30.54 ms | 24.69 ms | 2.18× faster | 1.76× faster |
| Git `checkoutDiff` (p50, n=10; 1st cold) | 46.23 ms (249.7) | 688.52 ms (705.6) | 490.36 ms (490.9) | 14.89× (2.83× cold) | 10.61× (1.97× cold) |
| Git `checkoutCommit` (p50, n=5) | 75.27 ms | 115.74 ms | 98.11 ms | 1.54× faster | 1.30× faster |
| `fs.watch` 1,000-dir idle CPU (10 s) | 70 ms (0.7%) | 40 ms (0.4%) | 150 ms (1.5%) | 0.57× | 2.14× less CPU |
| `fs.watch` change latency (p50, n=5) | 52.61 ms | 52.85 ms | 52.49 ms | 1.00× | 1.00× (50 ms debounce) |

### 12-decade scaling sweeps

`scripts/porffor-scale-report.py` sweeps 12 powers of ten (`10⁰`–`10¹¹`), labeling each
point measured (`M`), projected (`P`, validated linear fit), or not applicable (`N/A`,
runtime or host limit), and emits a JSON sidecar plus a self-contained offline HTML/SVG
report (byte-identical on `--from-json` regeneration). All fits achieved `R²_log ≥ 0.92`:

| Sweep | Measured range | Porffor `-O2` / `v0.22.4-8` | Node `v24.22.3` | Notes |
| --- | --- | --- | --- | --- |
| `json_stringify` | 1 B–100 MB | `0.12 µs → 229.3 ms` (`436 MB/s`, M=9, P=1, N/A=2, `R²_log=0.9514`) | `0.14 µs → 344.4 ms` (`290 MB/s`, M=9, P=0, N/A=3, `R²_log=0.99997`) | Porffor `1.50×` faster at 100 MB; Node hits V8 512 MiB string cap at `1 GB` (`10⁹ B`), Porffor hits 2 GiB i32 / 4 GiB u32 cap at `10 GB` (`10¹⁰ B`) |
| `fs_read_file_sync` | 1 B–100 MB | `8.0 µs → 188.9 ms` (M=9, P=1, N/A=2, `R²_log=0.9204`) | `11.2 µs → 63.9 ms` (M=9, P=1, N/A=2, `R²_log=0.9994`) | Porffor faster through 1 MB (`0.52` vs `0.62 ms`); Node faster at `≥10 MB` (`6.36` vs `12.30 ms`); both N/A above 2 GiB |
| `http_operations` (`/api/health`, `c=8`) | 1–10K reqs | `0.79 ms → 1,202.2 ms` (`8,318 req/s`, M=5, P=7, N/A=0, `R²_log=0.9824`) | `1.76 ms → 1,289.8 ms` (`7,753 req/s`, M=5, P=7, N/A=0, `R²_log=0.9675`) | `v0.22.4-3`: `1.12 ms → 2,078.8 ms` (`4,810 req/s`, `R²_log=0.9900`); `v0.22.4-8` is `1.73×` `v0.22.4-3` and `1.07×` Node |
| `git_file_counts` (`git status -z`) | 1–10K files | `4.69 ms → 22.03 ms` (M=5, P=2, N/A=5, `R²_log=0.9871`) | `5.89 ms → 22.33 ms` (M=5, P=2, N/A=5, `R²_log=0.9935`) | Both N/A at `≥10M` files (host `/tmp` free inode and single-repo Git index cap) |

```sh
python3 scripts/porffor-scale-report.py \
  --input <compare.json> --porf-bin <paseo> --profile <profile.json> \
  --out-html <report.html> --out-json <scale.json>
```

### Physical-floor assessment

- **CLI `--version` (`8.30–9.17 ms`, `169` syscalls, `0` `io_uring_setup` / `epoll_create1`,
  `1,193` minor faults)**: A C `puts("0.22.4")` binary linked against the same 12 shared
  libraries (`libcrypto`, `libssl`, `libuv`, `libstdc++`, `libbrotli*`, `libzstd`) takes
  `5.38 ms` (`809` minor faults; `2.07 ms` bare libc), leaving `2.9–3.8 ms` above `ld.so`
  and library constructors. Closing that gap requires `dlopen` or static-linking rewrites.
- **Daemon cold start (`1,133–1,237 ms`, `Server listening` at `+915 ms`) and RSS
  (`144.86 MB` idle / `166.77 MB` end)**: Waterfall is CLI→supervisor→worker spawn
  (`+56 ms`), pre-log `paseo-worker` init (`~744 ms`, `24,409` minor faults, `120.85 MB`
  RSS vs `167.28 MB` and `43,394` minor faults in `v0.22.4-3`), SQLite `Agent storage
  initialized` (`~106 ms`, `0` WAL-checkpointer errors), and post-listen readiness
  (`+915 → +1,224 ms`, `~309 ms` for 21 built-in plugins and `paseo-terminal-worker`
  launch). Further `>10%` gains require splitting the `84.81 MB` `paseo-worker` binary or
  changing the upstream readiness contract.
- **HTTP and Brotli (`699.9 MB/s` `c=8`, `8,318 req/s` 10K sweep, `22–31×` less CPU on
  Brotli)**: Bounded by kernel loopback copies, single event loop, and benchmark client
  parsing.
- **WebSocket RPC (`0.67–1.08 ms` serial, `2,105–4,861 req/s` `c=16`, `5.67 ms` warm
  connect)**: Ahead of both `v0.22.4-3` (`1.13×–1.42×`) and Node (`1.31×–2.67×`) across
  every metric; restoring `-O2` on hot `zod/v4/core` and `zod/v4/classic` raised
  `fetchAgents` (`4,002 → 4,861 req/s`) and `getDaemonStatus` (`1,373 → 2,105 req/s`).
  Bounded by protocol and loopback overhead.
- **Git (`checkoutStatus` `14.03 ms`, `checkoutDiff` `46.23 ms`, `checkoutCommit`
  `75.27 ms`)**: Raw sequential `git` commands in this 500-file / 50-modified repo take
  `~30–35 ms` (`status` `8.9 ms`, `diff HEAD` `14.9 ms`, `diff --cached` `6.1 ms`). Warm
  `checkoutDiff` (`10.61×` faster than Node; 1-file cache miss `54.6 ms`) sits `~12–16 ms`
  above raw `git` exec (at most ~10–15 ms possible by overlapping post-`rev-parse` spawns).
- **`fs.watch` (`52.61 ms` latency, `0.7%` idle CPU)**: Floored by the `50 ms` debounce
  timer (`~2.6 ms` actual inotify and WS delivery).

No `>5–10%` optimization remains across these axes without architectural rewrites
(splitting `paseo-worker`, `dlopen`-ing CLI shared libraries, or relaxing the
21-plugin/terminal-worker readiness gate) or parity/safety trade-offs.

## Paseo v0.22.4 on Porffor alpha 28

2026-12-24, one shared Linux x64 host with 32 hardware threads, Node 26.15.1 running
the same patched source. Two interleaved rounds of `scripts/porffor-bench.py` with
`--runs 3 --requests 100 --idle-seconds 8` and synthetic web assets (5 KB of HTML, a
2.9 MB Brotli file). Each cell is the mean of the two rounds. Load moved single rounds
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

Node is ahead on the idle daemon and on small HTML responses.

These runs had no workspace open, so they missed the folder polling described in the
[port log](porffor-port.md#native-verification). With a clone of the Paseo repository
open (one 2026-12-25 run each, `packages/app` removed for the 693-folder rows), after
20 s to settle:

| Folders | Build | CPU over about 20 s | Request, median / longest | File change reported after |
| ---: | --- | ---: | ---: | ---: |
| 693 | Published v0.22.4 | 19.16 s | 38 / 702 ms | 1.4 s |
| 693 | Patch 13 | 0.11 s | 1.6 / 11 ms | 1.0 s |
| 1,063 | Published v0.22.4 | 0.63 s, watcher setup timed out | 1.1 / 10 ms | 7.5 s |
| 1,063 | Patch 13 | 0.24 s | 1.1 / 39 ms | 1.2 s |
| 1,063 | Node | 0.11 s | 1.4 / 10 ms | 1.3 s |

### Three-hour soak

2026-12-25, `scripts/porffor-soak.mjs` on the same shared host: 10,000 agents, a round of
listing, timeline, terminal and web requests every two seconds, and 90 mock agent turns.
One run each.

| | Node | Published v0.22.4 | Patch 13 |
| --- | ---: | ---: | ---: |
| Failed requests | 0 | 0 | 0 |
| Idle CPU over 5 minutes, before / after | 1.00 / 0.65 s | 7.28 / 7.11 s | 0.99 / 0.35 s |
| CPU, whole run | 619 s | 1,189 s | 977 s |
| Agent list, median in the last hour | 52 ms | 101 ms | 74 ms |
| RSS, median in the last 20 minutes | 399 MB | 266 MB | 313 MB |

Under this steady load, the native daemon uses more CPU than Node.

With patch 13, the live heap grew from 65 to 87 MB over the three hours. The mock provider
keeps every event. In a one-hour run without turns (`--no-turns`), the live heap was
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

`-O3` is not worth using. CLI commands execute within 1% of the same number of
instructions as `-O2`; five CPU-bound programs saved 1 to 5%, and the binaries are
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
mostly in register allocation, on a 56,000-case switch that dispatches dynamic calls.
Compiler patch 12 makes it a function table. The file now takes under 2 minutes, and no
compiler process needs more than 1.6 GB. The first `-O2` worker build took 32 minutes with
six jobs; rebuilding 1,387 of its 2,176 units with the patch took 11. A change that
touches one unit rebuilds the terminal or speech worker in about 20 seconds.

The JavaScript step now builds protocol and relay once each and builds the three independent packages in parallel.

Older figures below are `-O0` builds. The v0.20.1 CI comparison is in the
[research notes](porffor-research.md#paseo-v0201-in-ci).

## Paseo v0.20.0

Published Linux x64 Porffor archive against npm `@getpaseo/cli@0.20.0` on Node
v24.22.3. Both used isolated homes, loopback, no relay or speech, and the same Expo
web assets, on a four-CPU Linux quota of a Xeon Platinum 8573C. CLI results are median
CPU time across five runs after one warm-up. CPU time excludes scheduler wait; wall
time varies with host load.

| CLI command | Node CPU | Porffor CPU | Porffor / Node |
| --- | ---: | ---: | ---: |
| `--version` | 101 ms | 62 ms | 0.62× |
| `--help` | 238 ms | 54 ms | 0.23× |
| `daemon status`, stopped | 1,903 ms | 6,055 ms | 3.18× |
| `daemon status`, running | 2,300 ms | 5,016 ms | 2.18× |
| `ls` | 212 ms | 93 ms | 0.44× |
| `workspace ls` | 299 ms | 52 ms | 0.18× |
| `terminal ls` | 275 ms | 50 ms | 0.18× |

Start and stop figures are medians of three runs. CPU and RSS totals cover live supervisor and worker descendants, so summed RSS can count shared pages more than once. HTTP batches used serial loopback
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

The released Porffor daemon needed a temporary `NODE_PATH` pointing at a
`node_modules` with `tsx`. Its built-in plugins failed to load from the
relocated archive, so daemon startup and memory include different plugin work.
[Release](https://github.com/maci0/turbopaseo/releases/tag/v0.20.0)

To rerun, pass each executable and the same unpacked web UI directory to
`python3 scripts/porffor-bench.py <paseo> <web-ui-dir>`. It checks HTTP status and
Brotli bytes and reports CLI CPU and wall time, daemon startup and shutdown, daemon
CPU and RSS, and HTTP service times.

## Paseo Bun performance port

Source pin `545ba17be463d6617300a1d464e9273476ccc3b5` from Paseo Bun revision 26.
The shared changes cover conversation and workspace catalogs, Git discovery and
selected patches, timeline and Chat Find reads, and browser workspace layout and
navigation. The archive's browser UI is built from patched source. Bun AOT,
Tauri packaging, and distribution version changes stay in the Bun project.
[Paseo Bun workloads](https://github.com/maci0/paseo-bun/tree/235861f3e17502f7d082c5515403e21992aa6e75/benchmarks)

Merged-source probes on Node v24.22.3 isolate the algorithms before the
native archive comparison.

| Workload | Legacy path | Optimized path |
| --- | ---: | ---: |
| Rank the first page of one million conversations, CPU | 2,066 ms | 568 ms |
| Rank one million conversations with a cursor, CPU | 940 ms | 571 ms |
| Wrap backward across one million Chat Find hits, requests | 4,999 | 245 |
| Focus history across one million tabs, wall | 11.31 ms | 0.0035 ms |

The Chat Find fixture had no request latency. Its optimized path took 621 ms
wall time versus 576 ms. Streaming 100,000 worktrees used 176,000 KiB peak RSS
and 525 ms CPU, versus 190,000 KiB and 360 ms CPU when buffered. A selected
patch among 10,000 Git paths opened in 111 ms wall time. The focus fixture
compares copied membership with reused membership.

For 1,000 verified daemon-execution lookups over 10,000 SQLite catalog records,
Porffor used 16.37 s of CPU without the execution index and 110 ms with it;
Node used 12.17 s and 67 ms. Values are medians of three runs of the same
query. The unindexed fixture drops only the execution index.

End to end on Node, stock npm Paseo and the merged checkout ran on the same host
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
Linux x64 runner with the same 2,860,112-byte Brotli asset. CLI and startup
values are medians of five runs. Both daemons loaded their bundled plugins.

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

2026-12-29. Verified on Linux `7.4.0-6-cachyos` x86-64 (AMD Ryzen 9 9950X, `perf_event_paranoid = 1`) and macOS 27.3.1 arm64 (Apple M4 Pro).

### Wire & transport reductions (Legacy JSON -> TP3)

| Workload | Legacy JSON | TP3 | Reduction |
| --- | ---: | ---: | ---: |
| Full session packets | 769 | 30 | 96.10% fewer packets |
| Full session wire bytes | 377,452 B | 7,842 B | 97.92% fewer bytes |
| Live session packets | 764 | 29 | 96.20% fewer packets |
| Medium WAN frame (3,638 B JSON) | 3,638 B | 230 B (Dict-Zstd) / 311 B (Zstd) / 391 B (LZ4) | 93.68% cut |
| Cold-bootstrap 180-entry timeline (57,676 B JSON) | 57,676 B | 2,228 B (Zstd) / 2,519 B (DictDeflate) / 4,593 B (LZ4) | 96.14% cut |
| Dict-Zstd encode (4,125 B frame, 1,000 iters) | 42.97 µs (`node:zlib`) | 1.12 µs (C persistent `ZSTD_CCtx`/`ZSTD_CDict`) | 38.35x faster |
| Batched SQLite WAL journal commit (200 entries) | n/a | 1,466.9 µs / 1 txn (7.33 µs/entry) | Single WAL txn per flush |

- Live cross-process Node <-> Rust test (`daemon_socket::tests::live_cross_process_memfd_shm_io_uring_and_zstd_e2e`): verified `tp3.sock` -> `server_info` -> `flushThenSendFds(SCM_RIGHTS)` -> anonymous `memfd` + Tokio `AsyncFd` + multishot `io_uring` (`IORING_POLL_ADD_MULTI`) + zero-alloc `next_into()` + dict-Zstd (`libzstd` -> `ruzstd::FrameDecoder`) + native `DIFF_CHUNK (0x27)` / `QUEUE_UPDATE (0x28)` / `FS_FILE_UPDATE (0x29)` + bidirectional `PING`/`PONG` in 0.01 s.

### 2-stage LLVM PGO + `target-cpu=native` (`scripts/build-tpui-pgo.ts`, `scripts/build-tp3-native.mjs`)

**Linux x86-64 (AMD Ryzen 9 9950X, `bench-fast`, alternating `perf stat` runs of `tpui --bench`):**

| Run | `instructions:u` | `cycles:u` | Default eframe (µs/frame) | Heavy 120-agent retained (µs/frame) | Interactive moving slide (µs/frame) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `BASE-1` | 61,786,629,488 | 39,590,683,256 | 68.77 | 167.08 | 283.38 |
| `PGO -1` | 55,974,070,929 (-9.41%) | 26,484,830,987 (-33.10%) | 81.29 | 118.43 | 128.75 |
| `BASE-2` | 61,811,920,216 | 31,481,081,200 | 70.57 | 118.37 | 382.53 |
| `PGO -2` | 56,071,961,335 (-9.29%) | 27,811,744,682 (-11.66%) | 61.38 | 94.83 | 152.94 |

**macOS arm64 (Apple M4 Pro, `bench-fast`, medians of 7 alternating `tpui --bench` runs; 925/925 `--bench-digest` frames byte-identical, sha256 `ad2c9e1a...`):**

| Scene | Baseline (µs/frame) | PGO (µs/frame) | Change |
| --- | ---: | ---: | ---: |
| Default, retained path | 68.15 | 59.71 | -12.4% |
| Default, eframe path | 65.95 | 58.08 | -11.9% |
| Default, HUD | 23.34 | 19.19 | -17.8% |
| Heavy (120 agents), retained | 98.36 | 87.00 | -11.6% |
| Heavy Kanban, retained | 136.78 | 117.44 | -14.1% |
| Interactive timeline, cache-bypassed | 114.62 | 102.57 | -10.5% |
| Panel slide (still / moving) | 132.94 / 142.41 | 114.73 / 124.44 | -13.7% / -12.6% |
| Theme change (pooled) | 187.24 | 163.60 | -12.6% |

**`tp3_native.node` PGO + ThinLTO (`scripts/build-tp3-native.mjs`):**

- Apple M4 Pro (Apple Clang PGO + ThinLTO + `-mcpu=native`, 5 alternating pairs, identical digests): median `8,353.9 ms -> 8,024.6 ms` (-3.9%, no overlap).
- Linux x86-64 (Clang PGO + ThinLTO + `-march=native` vs GCC `-O3` baseline): cycles `905.6 M / 733.7 M -> 760.7 M / 722.3 M`, p50 `4.34 / 3.32 µs -> 3.16 / 3.33 µs`. GCC PGO on Linux was tried and rejected (+1.8% instructions and higher cycle variance vs Clang PGO).
