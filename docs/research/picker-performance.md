# Desktop pickers and web turn timing

[Interactive charts](../performance/benchmarks/tpui-pickers.html) · [Measurements and sample ranges](../performance/benchmarks/tpui-pickers.json)

## Scope and acceptance

Base: `4d7c17e`; `9570c4c` adds measurement hooks only. Host: Linux x86-64, AMD Ryzen 9 9950X (32 logical CPUs), kernel `7.4.0-6-cachyos`, rustc 1.101.0, Node 26.15.1. Rust uses locked `bench-fast` (`opt-level = 3`, 16 CGUs, no LTO); web uses pinned Paseo `ebde2382`. Host load >100 affected serial wall time; at 10K agents baseline retired-instruction spread was <1.5%. Acceptance: repeatable >=10% reduction with matching outputs. All workloads are synthetic; CPU/wall times are host observations (too few samples for tail latency).

## Desktop

Fixture: 1 agent/workspace across 16 projects, first agent selected, warmed UI, 4 pointer-move frames/sample with real egui layout/rendering/completion against a simulated daemon. Counters: thread user-mode instructions, cycles, cache/branch misses; process allocator totals; peak extra heap above live input. 3-9 samples/size; 8 s forecast and 3 GiB live-heap caps (sweeps stop at 100K; charts keep 12 decades).

Median cost/frame @ 10K agents (3 samples/build). `4e9458a` isolates bounded selection; `58fedd2` also skips duplicate pre-input lookup when a session choice is already selected without key input (list still refreshes on edit).

| Interaction | Original ins | Bounded | Final | Reduction | Original -> final CPU ms | Allocs/frame |
|---|---:|---:|---:|---:|---:|---:|
| Empty split | 1,160.25 M | 3.05 M | 3.05 M | 99.7% (381x) | 118.54 -> 0.64 | 11,168 -> 1,159 |
| `@` | 37.44 M | 7.03 M | 4.77 M | 87.3% (7.8x) | 13.79 -> 3.92 | 41,015 -> 966 |
| `@task` | 51.28 M | 16.04 M | 9.28 M | 81.9% (5.5x) | 15.69 -> 3.87 | 81,015 -> 972 |

Mentions cleared >=10% at 100 agents; empty split at 1,000. At 10K: final CPU ranges 0.50-0.88 ms (empty split), 3.21-6.50 ms (`@`), 3.38-4.76 ms (`@task`); alloc bytes/frame fell 2.03->1.19 MB, 5.34->1.02 MB, 5.50->1.02 MB. Standalone session/web tests compare original vs final only.

- **Empty split pane:** UI shows <=20 suggestions. Replaced cloning all IDs + O(N^2) dedup with a borrowed scan stopping at 20 distinct eligible choices (workspace tabs still precede others): O(N^2) comparisons / O(N) IDs -> O(N) / O(1). Tab ordering and visible-pane checks stay separate; shortcut precludes total count or pagination >20.
- **Session mentions:** Mixed picker keeps a <=3-item sorted prefix keyed by `(rank, reverse updated_at, title, id)` via [`partition_point`](https://doc.rust-lang.org/std/primitive.slice.html#method.partition_point), cutting O(M log M) time / O(M) keys to O(M) / O(1). Explicit `@session:` still sorts/returns all matches. Both paths lowercase query once, reuse ASCII scratch, keep Unicode lowercasing, and skip ID ranking on best-possible title matches. Standalone Rust bench (production fns over synthetic vectors with Unicode titles, missing timestamps, duplicate titles, shuffled IDs; 5 alternating repeats, no HashMap/UI): at 100K agents bare mention allocs dropped 200,039 -> 26 (isolated wall times varied for partial/absent/explicit-all; use full-frame results for interaction cost).

## Web stream

`deriveStreamTurnTiming` previously copied all carried IDs on every active-head extension. Keeping carried and new IDs separate until turn close cuts extension work/storage from O(T + H) to O(H) (closing still traverses in order to populate completion map; cached tails stay immutable). Node fixture: 1K-iter warmup, forced GC, 128 rotating head revisions, completed-turn checksum; 5 fresh-process alternating repeats; 100K updates/sample <=1K carried rows, 3K above (shorter runs in raw data). CPU includes worker threads; peak RSS includes process setup.

| Carried rows | New rows | Median CPU us/update before -> after | Reduction | Speedup |
|---:|---:|---:|---:|---:|
| 1,000 | 1 | 4.039 -> 0.461 | 88.6% | 8.8x |
| 1,000 | 8 | 5.500 -> 0.476 | 91.3% | 11.6x |
| 10,000 | 1 | 26.893 -> 1.966 | 92.7% | 13.7x |
| 10,000 | 8 | 28.802 -> 3.945 | 86.3% | 7.3x |

<=100 rows varied in direction (e.g., 10 carried / 1 head: 0.382 -> 0.441 us). At 1K/1: 5-sample ranges 3.279-6.611 -> 0.356-0.552 us. At 100K/8 (fixture limit): median peak RSS 189.3 -> 99.7 MB.

## Profiles

User-instruction sampling active only during perf-counter windows; widths estimate instructions/frame from period and op count. Differentials use baseline widths to keep removed work visible. Reverse views and folded stacks live in [picker-profiles/](../performance/benchmarks/picker-profiles/).

| Frame | Before | After | Differential | Period | Samples before -> after |
|---|---|---|---|---:|---:|
| Empty split | [SVG](../performance/benchmarks/picker-profiles/split_empty-before.svg) | [SVG](../performance/benchmarks/picker-profiles/split_empty-after.svg) | [SVG](../performance/benchmarks/picker-profiles/split_empty-diff-before.svg) | 1,000,003 | 13,920 -> 36 |
| Bare mention | [SVG](../performance/benchmarks/picker-profiles/mention-before.svg) | [SVG](../performance/benchmarks/picker-profiles/mention-after.svg) | [SVG](../performance/benchmarks/picker-profiles/mention-diff-before.svg) | 50,009 | 2,355 -> 357 |
| Partial mention | [SVG](../performance/benchmarks/picker-profiles/partial-before.svg) | [SVG](../performance/benchmarks/picker-profiles/partial-after.svg) | [SVG](../performance/benchmarks/picker-profiles/partial-diff-before.svg) | 50,009 | 2,209 -> 703 |

Empty split compares baseline vs `4e9458a` (filter + libc = 98.4% of baseline). Mentions compare baseline vs `58fedd2` (ranking = 958 and 984 baseline samples). Under 8 KiB DWARF stack windows, 14, 338, and 656 candidate samples lacked resolved frames (cannot rank remaining functions). No lost events; profiled separately from acceptance runs. `bpftrace` denied (no `CAP_DAC_READ_SEARCH`); kernel/scheduler/I/O/off-CPU stacks unmeasured.

## Reproduction

Run from repo root with pinned `paseo` and its npm deps; use separate worktrees per Rust build. Redrawing reports from JSON needs Python only.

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

[Desktop regression sweep](../performance/benchmarks/tpui-desktop-check.html) ([JSON](../performance/benchmarks/tpui-desktop-check.json)): 25 workloads, 130 baseline / 98 final points (forecast stopped some run-2 cases earlier); max increase at largest shared size: +4.4% (galley lookup, 431->450 ins). Separate `direct_10000` check: workspace updates, scroll, hover, long turns, palette typing, and Find stayed within 1% of baseline; Find cost 716-722 M ins/keystroke @ 10K rows in both builds (initial search lays out unmeasured rows; most Find stacks unresolved; changing offscreen height estimates affects scroll/search positioning and layout was under concurrent edits).

```sh
python3 scripts/tpui-scale-report.py --output-stem tpui-desktop-check
python3 scripts/tpui-scale-report.py --output-stem tpui-desktop-check --cases sort,message,update,history,stream,ui,frame,compose,palette,find --run Baseline@9570c4c="$work/9570c4c.bin" Final@58fedd2="$work/58fedd2.bin"
for rev in 9570c4c 58fedd2; do
  HOME="$work/$rev-home" "$work/$rev.bin" --bench-scale find.type=10000,frame.hover=10000,frame.scroll=10000,frame.long_turn=10000,update.workspace=10000,palette.type=10000 > "$work/$rev-direct.json"
done
```

- Linux debug `cargo test --locked --offline --no-run` (`--test-threads=4`, isolated `PASEO_HOME`, branch without concurrent `main` edits): 715 passed, 4 ignored; release CI with Ghostty not run.
- Session harness matched 21,046 baseline results. Web turn timing: 11 unit tests/build + 16,048 differential checks (incl. map order/reuse); patch applied cleanly to pinned rev; Node only (browser rendering, release archive, startup unmeasured).
- `--bench-digest` (`9570c4c` vs `4e9458a`): 6/925 chat frames differed, all 6 also varying across baseline repeats; exact render parity unverified.
- Reports redraw offline; Chromium verified selectors, tooltips, 12-row tables; SVGs valid XML; ShellCheck and `uvx ty check scripts/tpui-scale-report.py scripts/tpui-picker-report.py` passed.
- Rust 1.101 `cargo clippy --offline --locked --bins --features bench --no-deps`: 102 binary warnings (only 1 in the 3 edited files: pre-existing `show_list` arg count); builds emit deprecation/unused/dead-code warnings; the 3 files differ from default `rustfmt` (existing layout preserved).

Static-only audit leads (unacted without measurements; concurrent edits active): repeated SQLite text reads, archived-workspace membership scans, installer archive copies, large grouped tab lists, mobile directory rebuilds, PTY polling. Unverified: Android, iOS, Windows, macOS, wire/allocator/archive/runtime changes, leak/race/sanitizer checks, quiet-host rerun.
