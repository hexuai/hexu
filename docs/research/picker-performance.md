# Desktop pickers and web turn timing

Compare desktop split and mention pickers with their baselines and inspect timing for streamed web turns.

[All documentation](../README.md) · [Profiles](#profiles) · [Reproduction](#reproduction) · [Desktop sweep](#verification-and-remaining-costs) · [Charts](../performance/benchmarks/tpui-pickers.html) · [JSON](../performance/benchmarks/tpui-pickers.json)

## Scope and acceptance

Base `4d7c17e`; `9570c4c` adds hooks only. Host: Linux x86-64, Ryzen 9 9950X (32T), kernel `7.4.0-6-cachyos`, rustc 1.101.0, Node 26.15.1. Rust: locked `bench-fast` (`opt-level=3`, 16 CGUs, no LTO); web: Paseo `ebde2382`. Load >100 affected wall times; 10K baseline ins spread <1.5%. Acceptance: repeatable >=10% cut with matching outputs (synthetic; too few samples for tail latency).

## Desktop

Fixture: 1 agent/workspace spread across 16 projects, first selected, warmed UI, 4 pointer-move frames/sample (real egui + mock daemon). Counters: thread `instructions:u`/`cycles:u`/misses, allocator totals, peak extra heap; 3-9 samples/size, 8 s / 3 GiB caps (stops @ 100K; 12-decade charts).

10K median/frame (3 samples; `4e9458a` Bounded, `58fedd2` Final also skips dup pre-input lookup without key input, refreshing on edit; orig → bounded → final ins, cut, CPU ms `(range)`, allocs/f `(MB)`):
- Empty split: `1,160.25 → 3.05 → 3.05M` (-99.7%), `118.54→0.64 (0.50-0.88)`, `11,168→1,159 (2.03→1.19)`
- `@`: `37.44 → 7.03 → 4.77M` (-87.3%), `13.79→3.92 (3.21-6.50)`, `41,015→966 (5.34→1.02)`
- `@task`: `51.28 → 16.04 → 9.28M` (-81.9%), `15.69→3.87 (3.38-4.76)`, `81,015→972 (5.50→1.02)`

Cleared >=10% @ 100 agents (mentions) & 1K (empty split). Empty split: borrowed scan stopping at 20 distinct choices (ws tabs first) replaces full ID clone + O(N²) dedup (O(N)/O(1); no total counts or >20 pagination). Mentions: <=3-item sorted prefix `(rank, rev updated_at, title, id)` via [`partition_point`](https://doc.rust-lang.org/std/primitive.slice.html#method.partition_point) (O(M)/O(1); `@session:` still returns all sorted); single query lowercase, reused ASCII scratch, Unicode kept, skips ID rank on best title match. Standalone bench (5 repeats, Unicode/dups/shuffled): 100K bare allocs `200,039→26` (isolated wall times varied; use full-frame results for interaction cost).

## Web stream

`deriveStreamTurnTiming` separates carried & new IDs until turn close: O(T+H) → O(H) (close traverses in order; cached tails immutable). Node (1K warm, forced GC, 128 heads, checksum, 5 fresh procs, 100K updates <=1K / 3K above; CPU incl. workers; median CPU µs/update by carried/new rows): `1K/1` `4.039→0.461` (8.8×; range `3.279-6.611→0.356-0.552`), `1K/8` `5.500→0.476` (11.6×), `10K/1` `26.893→1.966` (13.7×), `10K/8` `28.802→3.945` (7.3×); <=100 mixed (`10/1` `0.382→0.441`); `100K/8` median peak RSS `189.3→99.7 MB`.

## Profiles

At 10K, choose a diff by the run that sets the frame widths. The [profiles](../performance/benchmarks/picker-profiles/) capture user-space instructions separately from acceptance runs. No samples were lost. Without `bpftrace` or `CAP_DAC_READ_SEARCH`, the study excludes kernel, scheduler, I/O and off-CPU time. The 8 KiB DWARF stacks left 14, 338 and 656 candidate samples unresolved, so the remaining functions cannot be ranked.

| Workload and samples | Flamegraphs | Diff by width | Folded stacks |
| --- | --- | --- | --- |
| Empty split (`9570c4c` vs `4e9458a`, period 1,000,003, filter+libc 98.4% base): `13,920→36` | [Before](../performance/benchmarks/picker-profiles/split_empty-before.svg) · [After](../performance/benchmarks/picker-profiles/split_empty-after.svg) | [Before](../performance/benchmarks/picker-profiles/split_empty-diff-before.svg) · [After](../performance/benchmarks/picker-profiles/split_empty-diff.svg) | [Before](../performance/benchmarks/picker-profiles/split_empty-before.folded) · [After](../performance/benchmarks/picker-profiles/split_empty-after.folded) |
| `@` (`58fedd2`, period 50,009, ranking code: 958 baseline samples): `2,355→357` | [Before](../performance/benchmarks/picker-profiles/mention-before.svg) · [After](../performance/benchmarks/picker-profiles/mention-after.svg) | [Before](../performance/benchmarks/picker-profiles/mention-diff-before.svg) · [After](../performance/benchmarks/picker-profiles/mention-diff.svg) | [Before](../performance/benchmarks/picker-profiles/mention-before.folded) · [After](../performance/benchmarks/picker-profiles/mention-after.folded) |
| `@task` (`58fedd2`, period 50,009, ranking code: 984 baseline samples): `2,209→703` | [Before](../performance/benchmarks/picker-profiles/partial-before.svg) · [After](../performance/benchmarks/picker-profiles/partial-after.svg) | [Before](../performance/benchmarks/picker-profiles/partial-diff-before.svg) · [After](../performance/benchmarks/picker-profiles/partial-diff.svg) | [Before](../performance/benchmarks/picker-profiles/partial-before.folded) · [After](../performance/benchmarks/picker-profiles/partial-after.folded) |

## Reproduction

Repo root w/ pinned `paseo` + npm deps (JSON redraw needs Python only):

```sh
python3 scripts/tpui-scale-report.py --output-stem tpui-pickers
work=$(mktemp -d)
for rev in 9570c4c 4e9458a 58fedd2; do
  git worktree add --detach "$work/$rev" "$rev"
  (cd "$work/$rev/native/tpui" && CARGO_TARGET_DIR="$work/target" cargo build --locked --profile bench-fast --features bench)
  cp "$work/target/bench-fast/tpui" "$work/$rev.bin" && mkdir "$work/$rev-home"
  HOME="$work/$rev-home" "$work/$rev.bin" --bench-scale frame.mention,frame.partial,frame.split_empty > "$work/$rev.json"
done
node scripts/session-bench.mjs --candidate 4e9458a --samples 5 > "$work/sessions.json"
git show 58fedd2:patches/paseo/turn-timing.patch > "$work/turn-timing.patch"
for m in unit verify; do node scripts/turn-timing-bench.mjs --mode $m --patch "$work/turn-timing.patch"; done
node scripts/turn-timing-bench.mjs --mode both --patch "$work/turn-timing.patch" --sizes 0,1,10,100,1000,10000,100000 --heads 1,8 --runs 5 --iterations 3000 > "$work/web.jsonl"
node scripts/turn-timing-bench.mjs --mode both --patch "$work/turn-timing.patch" --sizes 0,1,10,100,1000 --heads 1,8 --runs 5 --iterations 100000 > "$work/short.jsonl"
scripts/tpui-picker-report.py --before "$work/9570c4c.json" --intermediate "$work/4e9458a.json" --intermediate-revision 4e9458a --after "$work/58fedd2.json" --revision 58fedd2 --session "$work/sessions.json" --web "$work/web.jsonl" --web-short "$work/short.jsonl"
TPUI_PERF_PERIOD=1000003 scripts/tpui-picker-profile.sh frame.split_empty=10000 "$work/9570c4c.bin" "$work/4e9458a.bin" "$work/split_empty"
for name in mention partial; do TPUI_PERF_PERIOD=50009 scripts/tpui-picker-profile.sh "frame.$name=10000" "$work/9570c4c.bin" "$work/58fedd2.bin" "$work/$name"; done
```

## Verification and remaining costs

[Desktop sweep](../performance/benchmarks/tpui-desktop-check.html) ([JSON](../performance/benchmarks/tpui-desktop-check.json)): 25 workloads, 130 base / 98 final pts (forecast stopped some run-2 cases earlier), max +4.4% at the largest shared size (galley lookup, `431→450` ins); `direct_10000` within 1%. Find cost 716-722M ins/key @ 10K in both builds (unmeasured row layout, unresolved stacks; left alone due to height estimates and concurrent edits).

```sh
python3 scripts/tpui-scale-report.py --output-stem tpui-desktop-check
python3 scripts/tpui-scale-report.py --output-stem tpui-desktop-check --cases sort,message,update,history,stream,ui,frame,compose,palette,find --run Baseline@9570c4c="$work/9570c4c.bin" Final@58fedd2="$work/58fedd2.bin"
for rev in 9570c4c 58fedd2; do
  HOME="$work/$rev-home" "$work/$rev.bin" --bench-scale find.type=10000,frame.hover=10000,frame.scroll=10000,frame.long_turn=10000,update.workspace=10000,palette.type=10000 > "$work/$rev-direct.json"
done
```

- **Tests:** Linux debug `cargo test --locked --offline --no-run` (`--test-threads=4`, isolated `PASEO_HOME`): 715 pass, 4 ignored (release CI/Ghostty unrun); 21,046 session checks; 11 web unit + 16,048 diff checks (Node only; browser rendering, release archive, startup unmeasured).
- **Parity & lint:** `--bench-digest` 6/925 chat frames differed across base repeats too; exact render parity unverified. HTML/Chromium/SVG/ShellCheck/`uvx ty check` passed; `cargo clippy` (rustc 1.101) 102 warnings (1 pre-existing in edited files: `show_list`); 3 files keep non-`rustfmt` layout.
- **Unacted static leads & gaps:** repeated SQLite reads, archived-ws scans, archive copies, large tab groups, mobile dir rebuilds, PTY polling. Unverified: Android/iOS/Win/macOS, wire/allocator/archive/runtime, sanitizers, quiet-host rerun.
