# Voice Dictation Context Biasing

Context biasing reduces Word Error Rate on developer and hexu dictation from **46.3% to 0.6%** (−98.6% relative) and raises exact canonical domain-term accuracy from **5.7% to 98.4%** (121/123 terms) while keeping a **0.0% false-positive rate** across 20 adversarial ordinary-English control utterances, in **18.8 µs p50 / 42.9 µs p95** per utterance.

![Voice dictation context biasing before and after benchmark](../images/dictation-context-biasing.svg)

## Architecture and pipeline

Context biasing runs as a two-part, zero-I/O pipeline in `hexu-ui/src/dictation/context_bias.rs` wired into `AppState::apply_dictation_actions`.

1. **Zero-I/O context extraction (`extract_from_state`)**: At dictation stream start, hexu-ui extracts up to 128 deduplicated, priority-ranked terms strictly from already-in-memory `AppState` fields with no disk, git, process, or network I/O:
   - **User custom vocabulary** (highest priority, up to 64 saved entries from **Settings → Voice → Context biasing**).
   - **Open and changed files**: active preview file, Explorer diff list, current directory listing, and expanded file-tree entries (filename basenames plus non-generic code stems).
   - **Active workspace and git branch**: workspace name/title, project label, repo/directory basename, worktree slug, and non-generic branch segments.
   - **Active agents**: provider names, model IDs, and distinctive technical tokens from active agent titles.
   - **Core hexu and developer vocabulary**: curated product, UI, speech, and runtime identifiers (`hexu`, `hexu-ui`, `Porffor`, `Ghostty`, `MicroVM`, `Sortie`, `Vibe Mode`, `Worktree`, `Subagent`, `WebGPU`, `WebGL2`, `sherpa-onnx`, `transcribe.cpp`, `FastFrame`, etc.).
2. **Backward-compatible stream hinting (`contextTerms`)**: `build_dictation_stream_start` attaches the top 64 terms as an optional `"contextTerms"` JSON array when context biasing is enabled and omits the field when disabled. Older Paseo daemons strip unknown keys and remain wire-compatible.
3. **Deterministic phonetic + edit-distance rescoring (`ContextBiaser::rescore`)**: When `FinalTranscript` (or a limit/disconnect `DraftTranscript`) arrives, a non-overlapping dynamic-programming matcher evaluates 1–6 token spans across four precision-guarded strategies:
   - **Spoken filename recovery**: maps `<stem> dot <ext>` and unambiguous `<stem> <ext>` patterns (e.g., `"voice settings dot rs"` → `voice_settings.rs`, `"sidebar rs"` → `sidebar.rs`, `"build dot ts"` → `build.ts`) against active workspace filenames.
   - **Spelled acronym assembly**: maps letter sequences and spoken letter homophones (e.g., `"w g p u"` → `WGPU`, `"g r p c"` → `gRPC`, `"micro v m"` → `MicroVM`) against indexed acronyms.
   - **Exact compact compound joining**: joins split multi-word terms (e.g., `"hex you"` → `hexu`, `"work tree"` → `Worktree`, `"sub agent"` → `Subagent`, `"vibe mode"` → `Vibe Mode`).
   - **Phonetic + bounded Damerau-Levenshtein matching**: matches Metaphone-style phonetic keys with strict character-similarity floors and first-sound anchoring (e.g., `"poor for"` / `"por four"` → `Porffor`, `"ghost tea"` → `Ghostty`, `"sort ee"` → `Sortie`, `"hexoo"` → `hexu`).
4. **Precision shields**: Single everyday English words are shielded from fuzzy/case rewrites, strict clause/function-word boundaries prevent phrase spills (`"Check the port for the server"` stays untouched rather than matching `Porffor`), and multi-word file stems whose parts are all common English words (`"voice settings"`) are never rewritten without an explicit `"dot"` or extension cue.

## Benchmark methodology and corpus

The benchmark evaluates the compiled release Rust rescorer (`hexu-ui --bench-dictation-bias`) via `bun ../hexu-ui/scripts/bench-dictation-bias.ts` against a reproducible 90-utterance corpus (639 reference words, 123 tagged domain/workspace terms, 90 active bias terms / 64 wire hints, 200 timed iterations per utterance on Linux x86_64):

- **Core hexu (20 utterances, 29 terms)**: realistic ASR splits and phonetic confusions across product/subsystem names, plus already-correct baseline terms (`Vulkan`, `Mermaid`, `Paseo`).
- **Workspace Files (16 utterances, 19 terms)**: spoken filenames with `"dot"` and bare extensions across active hexu-ui/site files (`sidebar.rs`, `voice_settings.rs`, `context_bias.rs`, `build.ts`, `Cargo.toml`, `package.json`, etc.).
- **Acronyms & Stack (16 utterances, 32 terms)**: spelled-out acronyms (`hexu-ui`, `WGPU`, `GGUF`, `MCP`, `AOT`, `PGO`, `LTO`, `QoS`, `STT`, `TTS`) and systems stack names (`SQLite`, `libSQL`, `Turso`, `PipeWire`, `PulseAudio`, `Wayland`, `egui`, `eframe`, `epaint`, `ugit`).
- **Custom Vocab & Agents (12 utterances, 19 terms)**: 10 user-defined custom terms (`SpacetimeDB`, `ClickHouse`, `gRPC`, `Kestrel`, `Qdrant`, `N-API`, `FastEmbed`, `DuckDB`, `OpenTelemetry`, `Prometheus`) plus active workspace agent/branch tokens (`antigravity`, `claude-sonnet-4`, `hotwords`).
- **Multi-Term Mixed (6 utterances, 24 terms)**: longer developer prompts combining 4 domain terms and filenames per utterance.
- **English Controls (20 utterances, 188 words)**: ordinary English sentences deliberately containing phonetic near-misses (`sort`, `port for`, `pay so`, `ghost`, `tea`, `side bar`, `voice settings`, `you get`, `cargo`, `hive`, `torso`, `sequel`, `pass`).

Metrics are defined as:
- **WER (%)**: standard word-level Levenshtein `(S + D + I) / N` on lowercased, punctuation-normalized words (multi-word splits of one-word references can push raw category WER above 100%).
- **Domain Term Accuracy (%)**: exact canonical match rate (case, underscores, hyphens, and file extensions preserved) on all 123 tagged target terms.
- **Control False-Positive Rate (%)**: percentage of control utterances with any character-level change when biasing is enabled.

## Before vs. after results

### Overall summary

| Metric | Before (Biasing OFF) | After (Biasing ON) | Delta |
| --- | ---: | ---: | ---: |
| Overall WER (90 utterances, 639 words) | 46.32% (296 errors) | **0.63% (4 errors)** | **−98.6% relative** |
| Domain & workspace term accuracy (123 terms) | 5.69% (7/123) | **98.37% (121/123)** | **+92.7 pp** |
| Control false-positive rate (20 utterances) | 0.00% (0/20) | **0.00% (0/20)** | **0.0 pp (0/188 words)** |
| Per-utterance rescore latency (release Rust) | 0.0 µs | **18.8 µs p50 · 42.9 µs p95 · 54.5 µs p99** | **18× under 1 ms budget** |
| Context index build latency (90 terms) | n/a | **58.9 µs median** | Runs once on finalization |

### Breakdown by category

| Category | Utterances | Before WER | After WER | Before Term Acc. | After Term Acc. | Notes |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Core hexu | 20 | 41.7% | **0.0%** | 10.3% (3/29) | **100.0% (29/29)** | Includes possessive `'s` preservation |
| Workspace Files | 16 | 63.2% | **0.0%** | 0.0% (0/19) | **100.0% (19/19)** | Covers `dot rs` and bare `rs`/`ts` |
| Acronyms & Stack | 16 | 75.0% | **4.0%** | 12.5% (4/32) | **93.8% (30/32)** | 2 conservative precision-guarded misses |
| Custom Vocab & Agents | 12 | 66.2% | **0.0%** | 0.0% (0/19) | **100.0% (19/19)** | User custom terms prioritized first |
| Multi-Term Mixed | 6 | 103.3% | **0.0%** | 0.0% (0/24) | **100.0% (24/24)** | 4 terms/utterance via DP span selection |
| English Controls | 20 | 0.0% | **0.0%** | n/a | **0/20 FP** | Zero characters altered across 188 words |

### Remaining conservative misses

Two of the 123 target terms remained unchanged by design under the common-English precision guards:

- `"co hear"` → `Cohere`: `"cohear"` vs. `"cohere"` sits at character similarity 0.667, just below the 0.70 floor applied when a short 2-word phonetic match ends in a common English word (`"hear"`).
- `"sequel light"` → `SQLite`: both tokens are common English words and `"sequellight"` vs. `"sqlite"` has character similarity 0.55 (`"sql lite"` and `"lib sequel"` both recover cleanly at 100%).

## Configuration and usage

Open **Settings → Voice → Context biasing** (or search `"context biasing"` / `"custom vocabulary"` in Settings):

- **Bias dictation with workspace context** (`dictationContextBiasing`, default `true`): toggles in-memory extraction, `contextTerms` stream hinting, and `FinalTranscript` rescoring across chat, hold-Space, Manager (`Ctrl+Space`), and Vibe Mode dictation.
- **Custom vocabulary** (`dictationCustomTerms`, default `[]`): add up to 64 comma- or newline-separated project names, acronyms, or filenames. Entries are trimmed, case-insensitively deduplicated, and ranked above automatic workspace terms.

Both settings are also exposed through the Manager settings tool under the `Voice` section.

## Reproduce

Run the release benchmark and regenerate both the SVG chart and PNG preview:

```bash
gust cargo build --manifest-path ../hexu-ui/Cargo.toml --locked --release --features bench
bun ../hexu-ui/scripts/bench-dictation-bias.ts --bin ../hexu-ui/target/release/hexu-ui --svg docs/images/dictation-context-biasing.svg
```

Optional flags: `--bin <path-to-hexu-ui>` (reuse an existing `--features bench` release binary), `--svg <path>`, `--png <path>`, and `--json <path>`.
