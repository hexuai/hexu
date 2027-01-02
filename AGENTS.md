# Repository editing rules

Before finishing, review every doc/comment edit (incl. this file), limited to affected content and dependencies. Leave generated files, third-party files, and submodules alone.
- Cut filler/redundancy; prefer targeted edits. Merge overlaps (incl. cross-file) only when meaning, scope, applicability, and precedence match.
- Preserve meaning, intent, constraints, invariants, requirements, prohibitions, exceptions, conditions, qualifiers, ordering, dependencies, normative terms (`MUST`, `SHOULD`, `MAY`), verification, paths, commands, refs, statuses, and decisions.
- Leave functional code, machine-readable directives, annotations, and tooling comments unchanged.
- Accuracy, completeness, and clarity outrank brevity; keep text when equivalence is uncertain or gain is negligible.
- Check the diff once for omissions, new assumptions, weakened requirements, and behavior changes (repeat only for fixes).

## Shipped LLM Prompts

Every prompt, skill, system instruction, and tool/schema description shipped to an LLM MUST use the absolute fewest words possible without degrading meaning, accuracy, constraints, or edge-case safety.

## GitHub Issues

- When you find a bug, missing feature, or mismatch in another `hexuai/*` component, open a GitHub issue in that repository (`gh issue create -R hexuai/<repo>`) with repro steps and expected vs actual behavior (check existing open issues first to avoid duplicates).
- Regularly check this repository's open GitHub issues (`gh issue list`) and fix issues in scope.

## Documentation rules

- **One home per fact:** one owning doc per rule/procedure/table, linked elsewhere. Keep `AGENTS.md` rules 1-3 lines; link deeper guides.
- **Root `README.md`:** keep it concise and scannable (~60-90 lines) with clear hexu-first identity, runnable quickstart/build commands, a core component table, and direct links into `docs/`.
- **Single-source `docs/` hierarchy:** maintain `docs/README.md` (index), `docs/architecture.md` (system overview and component ownership tables), `docs/development.md`, `docs/glossary.md`, `docs/user/`, `docs/cookbook/`, and `docs/roadmap.md`; cross-link instead of duplicating.
- **Backend framing:** frame hexu as the primary platform and Paseo (`hexu-paseo`) strictly as one supported backend, keeping Paseo references only at genuine protocol, interop, or migration boundaries.
- **Form and depth:** separate task guides (start state to outcome) from references (behavior/flags/limits), or label clearly. Open substantial guides with an outcome summary, major sections with an orienting sentence, ordered from basic use (prerequisites, safe path, verification, recovery) to maintainer detail.
- **Current state:** present tense for shipped behavior; keep history, releases, and investigations in commits/PRs/research docs. Omit status labels and reasoning transcripts; keep contracts, constraints, and non-obvious rationale.
- **Direct prose:** name actor and action; one term per concept; one instruction per sentence (lists for >=3 items). Split paragraph walls. Reserve bold/alerts for behavior-changing clauses, pre-action risks, and key UI labels. Use zero em dashes and zero AI attribution.
- **Verify claims and links:** check commands, flags, defaults, and paths against checkout; update docs with code. Verify all internal Markdown links with `bun scripts/check-doc-links.ts`. Use relative Markdown links without line numbers; tags/PR numbers for history.

## Release notes and changelog standards

- **Curate manually:** write release notes by hand; never publish raw `--generate-notes` commit dumps.
- **Standard sections:** group tight, user-visible bullets strictly under `### New Features`, `### Improvements`, `### Bug Fixes`, `### Breaking Changes` / `### Upgrade Guide` (only when applicable), and `### Chores` (brief). Omit decorative boilerplate sections such as theme callouts unless that release changed or fixed the theme.
- **Direct prose:** write one plain sentence per bullet naming what changed for users or operators with PR links (`#123`), without bolded mini-headline prefixes on every bullet or internal CI summaries at the top.
- **Technical footer:** end with concise install or upgrade commands when relevant, a verified `Asset | Size (bytes) | SHA-256` `### Checksums` table, and a `Full Changelog:` link.
- **Clean release hygiene:** ship zero `paseo` or `turbopaseo` release asset filenames, zero em or en dashes, zero personal home paths, zero third-party harness names, and zero AI attribution; verify SHA-256 digests against every uploaded release asset.

# Tooling

- Use `bun` over `npm` wherever possible, except in the separate `hexu-paseo` checkout (`npm` + `package-lock.json`).
- Write scripts in TypeScript (`bun`), not Python.
- Run heavy builds/benches (`cargo build/test`, Porffor, multi-run benches) on `sortie` VMs wherever possible: `sortie run -d --keep --no-hold shell`, `sortie sync`/`--upload`, `sortie exec`, `sortie cp`/`--download`, `sortie rm` (or `--rm`/`--ttl`).
- Wrap local and agent Cargo/Zig builds with `gust` (`gust cargo test --locked -j 64`, `gust cargo build --locked -j 64`, or `CARGO_BUILD_JOBS=64`; `gust zig build`) to saturate enrolled `sortie` workers (`gust workers list`, `gust workers set gust-1 ...`) with concurrent `rustc` and verified caching; pass `gust --local` when keeping source local.
- `sortie sync` sets old mtimes and never deletes: sync into a fresh dir or `touch` sources and confirm cargo logs `Compiling hexu-ui`.
- Build `--locked`. Only `Cargo.lock` pins `fastframe-*`; update deliberately in a dedicated commit.
- Keep `hexuai/hexu-paseo` as a separate sibling checkout at `../hexu-paseo` (override with `HEXU_PASEO_DIR`); it has its own CI and release workflows.
- In `hexu-server`, `deps/xterm/upstream` is generated: edit `deps/xterm/local.patch` and run `deps/xterm/scripts/vendor.ts`.
- Pin workflow actions by commit; downloads by version + SHA-256.
- CI macOS jobs are optional (runners can stall hours): merge/release once Linux/Windows pass. New macOS jobs MUST set `continue-on-error: true` and `publish` MUST NOT need them. Report macOS unchecked until passed.
- Builds for other machines MUST NOT target host CPU (`scripts/build-hexu-ui-pgo.ts` in `hexu-ui` always does; `scripts/build-tp3-native.mjs` in `hexu-server` unless `--portable`).

# Daemon, stored data and tests

- Never stop/restart the port-6767 daemon without permission (hosts running agents, incl. yours). Test on an isolated `PASEO_HOME`, `HEXU_HOME` and port (`XDG_*` does not move `~/.hexu`).
- Older/newer daemons connect: gate versioned features on `state.features()`. New reply fields MUST be optional/defaulted; new tagged enums MUST have `#[serde(other)]` (unparseable payloads can drop silently).
- TP wire format: update `hexu-ui` (`src/turbopaseo.rs`), `hexu-server` (`deps/tp3-napi/tp3_native.c`), and `hexu-paseo` (`packages/protocol/src/turbopaseo*.ts`) together, version-negotiated. In `hexu-ui`, regenerate `testdata` via `bun scripts/tp-wire-fixture.ts write testdata` and run `make wire-check` (compares both directions with `HEXU_PASEO_DIR` / `../hexu-paseo`).
- UI code reaches a server only via `UiCommand`/`DaemonEvent`; build wire messages in `src/client` of `hexu-ui`. Contract: [docs/reference/backends.md](docs/reference/backends.md).
- After reconnect, resend only daemon-deduplicated commands (messages by ID); other waiting commands MUST error when disconnected/dropped.
- Write state atomically via `session::write_private` (`0600`); pre-create private SQLite files `0600`. Open daemon/other-agent DBs and transcripts read-only.
- Bump store version on layout/semantics changes; rebuild other-version caches; leave newer non-cache data untouched.
- Open agent/plugin/page links via `browser::open_link` or `browser::open_external_url` (scheme-checked).
- Under `cfg!(test)`, settings/state/cache writes and sound MUST be disabled or use temp paths. Tests missing required tools/files/env MUST fail or print not-run.
- `hexu-ui` CI compiles the app + tests on Linux/Windows/macOS, runs full suite on Linux only (subset Windows, GPU sampler macOS): report other platforms untested unless run. After editing `src/protocol.rs`, `src/turbopaseo.rs`, `src/connection.rs`, or `src/relay.rs`, run `cargo test --locked` in `../android/rust` if it is checked out.

# Interface rules (`hexu-ui`)

- Prefer `src/ui/widgets.rs`. Hand-painted controls MUST set role/name/state via `widget_info` and render keyboard focus + hover.
- Use `Palette` colors, never literals (except art, brand marks, charts). Color-coded status MUST also use text, icon, or spoken name.
- Confirm stops/deletes via `loss.rs`, `confirm_removal`, or `confirm_dialog`. Double-click's 2nd half MUST NOT confirm.
- On request failure, revert optimistic UI, show error, and restore typed text.
- Stop decorative motion when **Settings → Motion** is off (`motion::is_on()`).

# Frame, hot path and cache rules (`hexu-ui`)

- Whole-frame UI-thread budget: 1 ms p50/p95 (layout, tessellation, upload, submit). Frame counter shows layout only; its popup shows whole frame.
- Before editing a hot path, name loop, frequency, input size, and measured cost (measure first if missing). Rank by cost.
- Cut order: stale/wrong output, work that cannot reach the screen, per-frame values computed per item, per-frame allocs/copies, recomputed same-input results, cheaper evaluation. Prefer removing a stage over tuning.
- List cost follows visible rows, never length.
- Cross-frame caches MUST key every input read (theme, scale, font size, width, clip, atlas, revision). Use revisions/dirty flags only if every writer sets them; addresses only while immutable/alive. Bound size and prove hits by counter/test.
- Panels/rows stay retained (`pane.rs`) and repaint on daemon events, clicks, keys, finished threads, and requested frames. Code in them MUST report other picture changes: state (`state.changes`), time (`pane::changes_in`), animation (`pane::moving`), non-widget pointer look (`pane::zone`).
- Exact cuts MUST keep `--bench-digest` unchanged on inputs taking both paths. For kept results, also test changing each key input alone matches fresh. Pixel changes alter look (user decides).
- Report whole-frame instructions, cycles, and p50/p95/p99 from alternating optimized runs on identical input (not avg FPS, layout alone, or fewer ins with more cycles). Separate CPU prep and GPU time.
- Keep retained sizes/offsets whole-pixel (sub-pixels repaint).
- Digests exclude draw order, batching, atlas placement, paint callbacks, shaders; verify via `shot` in `HEXU_UI_SCRIPT` with `HEXU_UI_SHOTS`.
- Prove once each new digest/pixel/cache test fails on a planted fault. Guard speedups with work-count tests, never time limits.
- Within-build spread is not a result. `--bench-scale` measures calling thread only: report worker threads when offloading and peak RAM when retaining/buffering more data. Confirm shipping claims with `release`, not `bench-fast`.
- Between input event and resulting frame: no file/socket/process I/O, full-doc parsing, or waiting on worker locks held for such work. Never drop/reorder/delay input to save a frame. Late replies MUST NOT replace newer input.
- Motion uses elapsed time clamped after stalls (never per-frame constant); smooth with `1 - exp(-rate * dt)`. Keep clocks `f64`; subtract start before casting `f32`.
- Repaint only on change (`request_repaint_after` next deadline; `request_repaint` only while moving). Nothing animates while hidden. Workers block on events, never poll.
- Record results and rejected variants with numbers in [docs/performance/performance.md](docs/performance/performance.md). Never weaken tests, digests, or budgets.
