# Repository editing rules

Maps and deep guides: [docs/architecture.md](docs/architecture.md) (before cross-cutting changes), [docs/development.md](docs/development.md) (layout/commands), [docs/guidelines/README.md](docs/guidelines/README.md) (review rules), [docs/AGENTS.md](docs/AGENTS.md) (doc standard, tier taxonomy, slop checklist, word budgets).

Before finishing any task that adds or modifies docs or comments (incl. this file), review and condense **only affected content and relevant dependencies** (never repository-wide); leave generated, third-party, and submodule files alone:
- Cut filler, verbosity, and redundancy via targeted edits; consolidate overlaps (incl. cross-file) only when meaning, scope, applicability, and precedence match.
- Preserve meaning, intent, constraints, invariants, requirements, prohibitions, exceptions, conditions, qualifiers, ordering, dependencies, normative terms (`MUST`, `SHOULD`, `MAY`), verification steps, paths, commands, refs, statuses, and decisions.
- Leave functional code, machine-readable directives, annotations, and tooling-sensitive comments unchanged.
- Prioritize accuracy, completeness, and clarity over brevity; leave text unchanged when equivalence is uncertain or gain is negligible.
- Verify the diff once for omissions, new assumptions, weakened requirements, and behavior changes (repeat only for fixes).

## Documentation rules

Run `make docs-check` after doc edits ([docs/AGENTS.md](docs/AGENTS.md)).
- **One home per fact:** one owning doc per rule/procedure/table, linked elsewhere. Keep `AGENTS.md` rules 1–3 lines; link deeper homes.
- **Form and depth:** separate task guides (start state to outcome) from references (behavior/flags/limits), or label clearly. Open substantial guides with an outcome summary, major sections with an orienting sentence, ordered from basic use (prerequisites, safe path, verification, recovery) to maintainer detail.
- **Current state:** present tense for shipped behavior; keep history, releases, and investigations in commits/PRs/research docs. Omit status labels and reasoning transcripts; keep contracts, constraints, and non-obvious rationale.
- **Direct prose:** name actor and action; one term per concept; one instruction per sentence (lists for >=3 items). Split paragraph walls; reserve bold/alerts for behavior-changing clauses, pre-action risks, and key UI labels.
- **Verify claims and links:** check commands, flags, defaults, and paths against checkout; update docs with code. Use relative Markdown links without line numbers; tags/PR numbers for history.

# Tooling

- Follow [clig.dev and clispec.dev](docs/guidelines/cli.md) for user-facing command-line tools.

- Use `bun` over `npm` wherever possible, except in `paseo/` (`npm` + `package-lock.json`). Write scripts in TypeScript (`bun`), not Python.
- Run heavy builds/benches (`cargo build/test`, Porffor, multi-run benches) on `sortie` VMs where possible: `sortie run -d --keep --no-hold shell`, `sortie sync`/`--upload`, `sortie exec`, `sortie cp`/`--download`, `sortie rm` (or `--rm`/`--ttl`).
- `sortie sync` preserves old mtimes and never deletes: sync into a fresh dir or `touch` sources and confirm cargo logs `Compiling tpui`.
- Build `--locked`. Only `Cargo.lock` pins `fastframe-*`; update deliberately in a dedicated commit.
- Push `paseo` commits to `maci0/paseo` before committing the submodule pin.
- `native/xterm/upstream` is generated: edit `local.patch` and run `native/xterm/scripts/vendor.ts`.
- Pin workflow actions by commit; downloads by version + SHA-256.
- CI macOS jobs are optional (runners can stall hours): merge/release once Linux/Windows pass. New macOS jobs MUST set `continue-on-error: true` and `publish` MUST NOT need them. Report macOS unchecked until passed.
- Builds for other machines MUST NOT target host CPU (`build-tpui-pgo.ts` always does; `build-tp3-native.mjs` unless `--portable`).

# Daemon, stored data and tests

Checklist & recipe: [docs/guidelines/daemon-and-storage.md](docs/guidelines/daemon-and-storage.md), [docs/cookbook/updating-wire-protocol.md](docs/cookbook/updating-wire-protocol.md).

- Never stop/restart the port-6767 daemon without permission (hosts running agents, incl. yours). Test on an isolated `PASEO_HOME` and port.
- Older/newer daemons connect: gate versioned features on `state.features()`. New reply fields MUST be optional/defaulted; new tagged enums MUST have `#[serde(other)]` (unparseable payloads can drop silently).
- TP wire format: update `native/tpui/src/turbopaseo.rs`, `native/tp3-napi/tp3_native.c`, and `paseo/packages/protocol/src/turbopaseo*.ts` together, version-negotiated. Regenerate `native/tpui/testdata` via `bun scripts/tp-wire-fixture.ts write native/tpui/testdata` and run `make tpui-wire-check` (compares both directions with current submodule).
- UI reaches servers only via `UiCommand`/`DaemonEvent`; build wire messages in `native/tpui/src/client` ([docs/reference/backends.md](docs/reference/backends.md)).
- After reconnect, resend only daemon-deduplicated commands (messages by ID); other waiting commands MUST error when disconnected/dropped.
- Write state atomically via `session::write_private` (`0600`); pre-create private SQLite files `0600`. Open daemon/other-agent DBs and transcripts read-only.
- Bump store version on layout/semantics changes; rebuild other-version caches; leave newer non-cache data untouched.
- Open agent/plugin/page links via `browser::open_link` or `browser::open_external_url` (scheme-checked).
- Under `cfg!(test)`, settings/state/cache writes and sound MUST be disabled or use temp paths. Tests missing required tools/files/env MUST fail or print not-run.
- CI compiles `tpui` + tests on Linux/Windows/macOS, runs full suite on Linux only (subset Windows, GPU sampler macOS): report other platforms untested unless run. After editing `protocol.rs` or `turbopaseo.rs`, run `cargo test --locked` in `native/tpui/mobile`.

# Interface rules (`native/tpui`)

Rationale: [docs/guidelines/tpui-ui.md](docs/guidelines/tpui-ui.md).

- Prefer `ui/widgets.rs`. Hand-painted controls MUST set role/name/state via `widget_info` and render keyboard focus + hover.
- Use `Palette` colors, never literals (except art, brand marks, charts). Color-coded status MUST also use text, icon, or spoken name.
- Confirm stops/deletes via `loss.rs`, `confirm_removal`, or `confirm_dialog`. Double-click's 2nd half MUST NOT confirm.
- On request failure, revert optimistic UI, show error, and restore typed text.
- Stop decorative motion when **Settings → Motion** is off (`motion::is_on()`).

# Frame, hot path and cache rules (`native/tpui`)

Details, retained panes, and recipe: [docs/guidelines/tpui-performance.md](docs/guidelines/tpui-performance.md), [docs/subsystems/retained-panes.md](docs/subsystems/retained-panes.md), [docs/cookbook/profiling-tpui-frames.md](docs/cookbook/profiling-tpui-frames.md).

- Whole-frame UI-thread budget: 1 ms p50/p95 (layout, tessellation, upload, submit). Frame counter shows layout only; popup shows whole frame.
- Before editing a hot path, name loop, frequency, input size, and measured cost (measure first if missing); rank by cost.
- Cut order: stale/wrong output, work that cannot reach screen, per-frame values computed per item, per-frame allocs/copies, recomputed same-input results, cheaper evaluation. Prefer removing a stage over tuning.
- List cost follows visible rows, never length.
- Cross-frame caches MUST key every input read (theme, scale, font size, width, clip, atlas, revision). Use revisions/dirty flags only if every writer sets them; addresses only while immutable/alive. Bound size and prove hits by counter/test.
- Panels/rows stay retained (`pane.rs`) and repaint on daemon events, clicks, keys, finished threads, and requested frames. Code in them MUST report other picture changes: state (`state.changes`), time (`pane::changes_in`), animation (`pane::moving`), non-widget pointer look (`pane::zone`).
- Exact cuts MUST keep `--bench-digest` unchanged on inputs taking both paths. For kept results, also test changing each key input alone matches fresh. Pixel changes alter look (user decides).
- Report whole-frame instructions, cycles, and p50/p95/p99 from alternating optimized runs on identical input (not avg FPS, layout alone, or fewer ins with more cycles). Separate CPU prep and GPU time.
- Keep retained sizes/offsets whole-pixel (sub-pixels repaint).
- Digests exclude draw order, batching, atlas placement, paint callbacks, shaders; verify via `shot` in `TPUI_SCRIPT` with `TPUI_SHOTS`.
- Prove once each new digest/pixel/cache test fails on a planted fault. Guard speedups with work-count tests, never time limits.
- Within-build spread is not a result. `--bench-scale` measures calling thread only: report worker threads when offloading and peak RAM when retaining/buffering more data. Confirm shipping claims with `release`, not `bench-fast`.
- Between input event and resulting frame: no file/socket/process I/O, full-doc parsing, or waiting on worker locks held for such work. Never drop/reorder/delay input to save a frame. Late replies MUST NOT replace newer input.
- Motion uses elapsed time clamped after stalls (never per-frame constant); smooth with `1 - exp(-rate * dt)`. Keep clocks `f64`; subtract start before casting `f32`.
- Repaint only on change (`request_repaint_after` next deadline; `request_repaint` only while moving). Nothing animates while hidden. Workers block on events, never poll.
- Record results and rejected variants with numbers in [docs/performance/performance.md](docs/performance/performance.md). Never weaken tests, digests, or budgets.
