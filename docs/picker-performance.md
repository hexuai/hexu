# Desktop pickers and web turn timing

[Interactive charts](tpui-pickers.html) · [Measurements and sample ranges](tpui-pickers.json)

## Scope and acceptance

The starting tree was `4d7c17e`. Commit `9570c4c` adds measurements without changing application behavior. The tests use one local Linux x86-64 host, an AMD Ryzen 9 9950X with 32 logical CPUs, kernel 7.4.0-6-cachyos, rustc 1.101.0 and Node 26.15.1. The Rust UI uses the locked `bench-fast` profile (optimization level 3, 16 codegen units, no LTO). The web fixture uses the repository's pinned Paseo revision `ebde2382`.

The host was busy, with load averages above 100. We ran the compared workloads serially. Other jobs on the machine and overlapping builds affected elapsed time. At 10,000 agents, the original picker frames had less than 1.5% spread in retired instructions. The acceptance threshold was a repeatable 10% reduction with matching results. Interpret the CPU and elapsed times as host observations. There are too few independent samples to estimate tail latency. All workloads are synthetic.

## Desktop

The frame fixture creates one agent per workspace in 16 projects, selects the first agent, warms the UI, then moves the pointer over four frames per sample. It uses the real egui layout, rendering and completion code with a local simulated daemon. The benchmark counts user-mode instructions, cycles, cache misses and branch misses on the measured thread. Allocator totals cover the process. Peak extra heap is relative to the live input at the start of the timed window. Each size gets three to nine samples. The existing harness forecasts an eight-second step limit and stops at 3 GiB live heap. Directory sweeps stop at 100,000 agents. The charts retain all 12 powers of ten and leave unmeasured scales empty.

Median cost per frame at 10,000 agents, three samples per build. The middle column isolates bounded selection at `4e9458a`. Commit `58fedd2` also skips the duplicate pre-input lookup when a session choice is already selected and no key was pressed. The displayed list still refreshes after editing.

| Interaction | Original instructions | Bounded | Final | Reduction | Original → final CPU ms | Allocations/frame |
|---|---:|---:|---:|---:|---:|---:|
| Empty split | 1,160.25 M | 3.05 M | 3.05 M | 99.7% (381×) | 118.54 → 0.64 | 11,168 → 1,159 |
| `@` | 37.44 M | 7.03 M | 4.77 M | 87.3% (7.8×) | 13.79 → 3.92 | 41,015 → 966 |
| `@task` | 51.28 M | 16.04 M | 9.28 M | 81.9% (5.5×) | 15.69 → 3.87 | 81,015 → 972 |

At 100 agents, both mention cases cleared the 10% instruction threshold. The empty split first cleared it at 1,000. At 10,000, final CPU time ranged from 0.50–0.88 ms for the empty pane, 3.21–6.50 ms for `@` and 3.38–4.76 ms for `@task`. Frame allocation volume fell from 2.03 to 1.19 MB, 5.34 to 1.02 MB and 5.50 to 1.02 MB respectively. The standalone session and web tests compare only the original and changed implementations.

### Empty split pane

The UI displays at most 20 suggestions. The old implementation cloned all listed IDs and searched an ever-growing vector for duplicates. The new scan borrows IDs and stops at the twentieth distinct eligible choice. Workspace tabs still precede other agents. Previously, deduplication took O(N²) comparisons and O(N) extra IDs in the worst case. With a fixed 20-row cap it takes O(N) comparisons and O(1) additional references. The cost of producing the workspace tab order and checking visible panes remains separate. This shortcut cannot provide a total count or pagination beyond the first 20.

### Session mentions

For the mixed picker, a sorted prefix holds at most three matches. The complete ordering key includes rank, reverse update time, title and ID. [Slice partitioning](https://doc.rust-lang.org/std/primitive.slice.html#method.partition_point) finds the insertion position because the prefix stays sorted. For M matches, sorting all M keys cost O(M log M) time and O(M) temporary storage. Inserting into a fixed three-element list takes O(M) time and O(1) temporary keys. Explicit `@session:` still sorts and returns all matches. Both paths scan candidate text, lowercase the query once, reuse ASCII scratch space and retain Unicode lowercasing. A best-possible title match skips ID ranking.

The standalone Rust benchmark extracts production functions, traverses deterministic synthetic vectors and alternates variants over five repeats. Its fixture includes Unicode titles, missing timestamps, duplicate titles and shuffled IDs. It measures allocation volume separately from elapsed time. It excludes the hash map and UI. At 100,000 agents, a bare mention fell from 200,039 allocations to 26. Isolated elapsed times were inconsistent for partial, absent and explicit-all queries. Use the full-frame results for interaction costs.

## Web stream

The bundled web UI calls `deriveStreamTurnTiming` on updates. An active head extending a cached turn copied every carried ID. The patch keeps the carried IDs and new IDs separate until a turn closes. For T carried IDs and H head items, an extension without a turn boundary falls from O(T + H) work and temporary IDs to O(H). Closing the turn still visits the IDs in order to populate the completion map. Cached tails remain immutable.

The Node fixture warms the cached tail for 1,000 iterations, forces GC before timing, rotates among 128 head revisions and verifies a completed-turn checksum. Each of five repeats uses a fresh process, alternating order. The report uses 100,000 updates per sample through 1,000 carried rows and 3,000 updates above that, retaining the shorter runs as raw data. CPU time includes worker threads and peak RSS includes process setup. These measurements cover the timing function only.

| Carried rows | New rows | Median CPU µs/update before → after | Reduction | Speedup |
|---:|---:|---:|---:|---:|
| 1,000 | 1 | 4.039 → 0.461 | 88.6% | 8.8× |
| 1,000 | 8 | 5.500 → 0.476 | 91.3% | 11.6× |
| 10,000 | 1 | 26.893 → 1.966 | 92.7% | 13.7× |
| 10,000 | 8 | 28.802 → 3.945 | 86.3% | 7.3× |

Through 100 rows, the direction varied. For ten carried rows and one head row the median rose from 0.382 to 0.441 µs. At 1,000 rows with a one-row head, the five CPU samples ranged from 3.279–6.611 µs before and 0.356–0.552 µs after. At 100,000 carried rows with an eight-row head, median peak RSS fell from 189.3 MB to 99.7 MB. Sizes above 100,000 exceed the fixture limit.

## Profiles

Each recording samples user instructions only while the benchmark enables its perf counters. Flame widths estimate instructions per frame from the sampling period and operation count. The differential links use the original widths, so removed work remains visible. See the [profile directory](picker-profiles/) for the reverse view and folded stacks.

| Frame | Before | After | Differential | Period | Samples before → after |
|---|---|---|---|---:|---:|
| Empty split | [SVG](picker-profiles/split_empty-before.svg) | [SVG](picker-profiles/split_empty-after.svg) | [SVG](picker-profiles/split_empty-diff-before.svg) | 1,000,003 | 13,920 → 36 |
| Bare mention | [SVG](picker-profiles/mention-before.svg) | [SVG](picker-profiles/mention-after.svg) | [SVG](picker-profiles/mention-diff-before.svg) | 50,009 | 2,355 → 357 |
| Partial mention | [SVG](picker-profiles/partial-before.svg) | [SVG](picker-profiles/partial-after.svg) | [SVG](picker-profiles/partial-diff-before.svg) | 50,009 | 2,209 → 703 |

The empty-pane profile compares the original with `4e9458a`. Its filter and libc calls accounted for 98.4% of baseline samples. The two mention profiles compare the original with `58fedd2`. Ranking appeared in 958 and 984 baseline samples. With an 8 KiB DWARF stack window, 14, 338 and 656 candidate samples respectively had no resolved frames. Those profiles cannot reliably rank remaining functions. No lost-event warning appeared. Profiling ran separately from acceptance measurements. The host denied bpftrace access without CAP_DAC_READ_SEARCH. Kernel waits, scheduler delays, I/O and off-CPU stacks remain unmeasured.

## Reproduction

Run from the repository root with the pinned Paseo submodule and its npm dependencies available. Use a separate worktree for each Rust build. The report can be redrawn from saved JSON with just Python.

```sh
python3 scripts/tpui-scale-report.py --output-stem tpui-pickers
work=$(mktemp -d)
for rev in 9570c4c 4e9458a 58fedd2; do
  git worktree add --detach "$work/$rev" "$rev"
  (cd "$work/$rev/native/tpui" && CARGO_TARGET_DIR="$work/target" cargo build --locked --profile bench-fast --features bench)
  cp "$work/target/bench-fast/tpui" "$work/$rev.bin"
  mkdir "$work/$rev-home"
  HOME="$work/$rev-home" "$work/$rev.bin" --bench-scale frame.mention,frame.partial,frame.split_empty > "$work/$rev.json"
done
node scripts/session-bench.mjs --candidate 4e9458a --samples 5 > "$work/sessions.json"
patch="$work/turn-timing.patch"
git show 58fedd2:patches/paseo/turn-timing.patch > "$patch"
node scripts/turn-timing-bench.mjs --mode unit --patch "$patch"
node scripts/turn-timing-bench.mjs --mode verify --patch "$patch"
node scripts/turn-timing-bench.mjs --mode both --patch "$patch" --sizes 0,1,10,100,1000,10000,100000 --heads 1,8 --runs 5 --iterations 3000 > "$work/web.jsonl"
node scripts/turn-timing-bench.mjs --mode both --patch "$patch" --sizes 0,1,10,100,1000 --heads 1,8 --runs 5 --iterations 100000 > "$work/short.jsonl"
scripts/tpui-picker-report.py --before "$work/9570c4c.json" --intermediate "$work/4e9458a.json" --intermediate-revision 4e9458a --after "$work/58fedd2.json" --revision 58fedd2 --session "$work/sessions.json" --web "$work/web.jsonl" --web-short "$work/short.jsonl"
TPUI_PERF_PERIOD=1000003 scripts/tpui-picker-profile.sh frame.split_empty=10000 "$work/9570c4c.bin" "$work/4e9458a.bin" "$work/split_empty"
for name in mention partial; do
  TPUI_PERF_PERIOD=50009 scripts/tpui-picker-profile.sh "frame.$name=10000" "$work/9570c4c.bin" "$work/58fedd2.bin" "$work/$name"
done
```

## Verification and remaining costs

The [desktop regression sweep](tpui-desktop-check.html) covers 25 workloads. The [raw results](tpui-desktop-check.json) contain 130 measured baseline points and 98 final points. The time forecast stopped several cases earlier on the second run. At each workload's largest shared size, the largest instruction increase was 4.4% for galley lookup (431 to 450 instructions). This aggregate sweep is separate from the targeted runs above.

The `direct_10000` entries record a separate check at fixed size. Workspace updates, scrolling, hovering, long turns, palette typing and Find were within 1% of the original instruction counts. Find was expensive in both builds, at 716–722 million instructions per keystroke with 10,000 rows. The first search lays out previously unmeasured rows. Most samples in the separate Find profile had no resolved stack, so the share attributable to layout is unknown. Changing offscreen height estimates can affect search positioning and scrolling. The same layout code was being edited concurrently.

```sh
python3 scripts/tpui-scale-report.py --output-stem tpui-desktop-check
python3 scripts/tpui-scale-report.py --output-stem tpui-desktop-check --cases sort,message,update,history,stream,ui,frame,compose,palette,find --run Baseline@9570c4c="$work/9570c4c.bin" Final@58fedd2="$work/58fedd2.bin"
for rev in 9570c4c 58fedd2; do
  HOME="$work/$rev-home" "$work/$rev.bin" --bench-scale find.type=10000,frame.hover=10000,frame.scroll=10000,frame.long_turn=10000,update.workspace=10000,palette.type=10000 > "$work/$rev-direct.json"
done
```

- The Linux debug test binary built with `cargo test --locked --offline --no-run` passed 715 tests with four ignored using `--test-threads=4` and an isolated Paseo home. This tested the isolated performance branch without concurrent changes to main. The release CI build with Ghostty was not run.
- The session harness matched 21,046 baseline results. Web turn timing passed 11 unit tests per build and 16,048 differential checks, including map iteration order and reuse. The patch applied cleanly to the pinned revision. The fixture executes under Node. Browser rendering, the full release archive and its startup time were not measured.
- The first `--bench-digest` comparison between `9570c4c` and `4e9458a` differed on six of 925 chat frames. All six also varied in repeated runs of the original binary. Exact render parity is unverified.
- The reports redraw from JSON without network access. Offline Chromium checks exercised the metric selectors, hover tooltips and 12-row tables. The SVGs parsed as XML. ShellCheck and `uvx ty check scripts/tpui-scale-report.py scripts/tpui-picker-report.py` passed.
- Rust 1.101 `cargo clippy --offline --locked --bins --features bench --no-deps` completed with 102 warnings across the binary. The only warning in the three modified Rust files concerned the existing argument count of `show_list`. Rust builds emitted deprecation, unused-variable and dead-code warnings. The three Rust files differ from default rustfmt output. The repository's existing layout was preserved outside the changes.

The parallel audit also identified potential repeated SQLite text reads, archived-workspace membership scans, installer archive copies, large grouped tab lists, mobile directory rebuilds and PTY polling. These are static findings. The active checkout had separate work in the daemon, timeline, terminal, installer and protocol code. There was no isolated device workload for Android, iOS, Windows or macOS. The measurements here do not establish a benefit on those targets. No change to the wire protocol, allocator ownership, archive verification or runtime patches was accepted on static evidence alone. Platform builds, leak and race checks, sanitizers and a quiet-host rerun remain unverified.
