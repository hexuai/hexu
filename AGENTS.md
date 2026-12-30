# Repository editing rules

Before completing a task, review every documentation and comment addition or edit, including to
this file. Limit the review to affected content and relevant dependencies, not the whole repository.
Leave generated files, third-party files and submodules alone.

- Cut filler, redundancy and unnecessary qualifiers. Prefer targeted edits to rewrites. Merge
  overlapping statements, also across files, only when meaning, scope, applicability and precedence
  match.
- Preserve technical meaning, intent, constraints, invariants, requirements, prohibitions,
  exceptions, conditions, meaningful qualifiers, ordering, dependencies, normative terms (MUST,
  SHOULD, MAY), verification steps, paths, commands, references, statuses and decisions.
- Keep functional code, machine-readable directives, annotations and tooling-sensitive comments
  unchanged.
- Accuracy, completeness and clarity outrank brevity. Keep text when equivalence is uncertain or the
  gain is negligible.
- Check the diff once for omissions, new assumptions, weakened requirements and behavior changes.
  Repeat only for corrections.

## Documentation rules

Apply these rules when adding or revising human-facing guides, references, and comments (leave
generated files, third-party code, and submodules alone):

- **One home per fact.** Keep each rule, procedure, or reference table in one owning document and
  link to it elsewhere instead of restating it. Keep `AGENTS.md` entries to standing rules of one
  to three lines and link deeper guides for rationale or examples.
- **Match form and depth to the reader.** Separate task guides (ordered steps from a stated
  starting state to an observable outcome) from references (lookup of current behavior, flags, or
  limits), or label each part clearly. Open every substantial guide with a short outcome-focused
  summary and every major section with an orienting sentence before tables, commands, or
  subsections. Order guides from basic use (prerequisites, shortest safe path, verification,
  recovery) to advanced operations and maintainer detail.
- **Document current state.** Write user guides and references in the present tense about shipped
  behavior. Keep history, release notes, and design investigations in commits, PRs, or dedicated
  research/roadmap docs. Omit implementation-status labels and reasoning transcripts (step-by-step
  derivation, test walkthroughs, review chatter) from docs and comments; keep the resulting
  contract, constraints, and non-obvious rationale.
- **Write direct technical prose.** Name the actor and action, use one consistent term per concept,
  and put one instruction per sentence (use a list for three or more steps or conditions). Split
  paragraph walls that mix unrelated rules or parenthetical asides. Reserve bold and alerts for
  clauses that change behavior, risks before acting, or key UI labels.
- **Verify claims and keep links clean.** Verify commands, flags, defaults, and paths against the
  current checkout before documenting them, and update affected docs in the same change as code
  changes. Use relative Markdown links without line numbers for repository files; use tags or PR
  numbers for historical references.

# Tooling

- Use `bun` instead of `npm` wherever possible, except in `paseo/` (uses `npm` and its `package-lock.json`).
- Write scripts in TypeScript (run with `bun`), not Python.
- Use `sortie` VMs for benchmarks and heavy compilation (such as `cargo build`, `cargo test`,
  Porffor builds, and multi-run benchmarks) wherever possible instead of running them on the local
  host. Launch a VM with `sortie run -d --keep --no-hold shell`, sync code with `sortie sync` or
  `--upload`, run builds and benchmarks via `sortie exec`, copy results back with `sortie cp` or
  `--download`, and remove the VM with `sortie rm` (or `--rm` / `--ttl`).
- `sortie sync` sets old mtimes and never deletes. Sync into a fresh directory, or `touch` sources and confirm cargo logs `Compiling tpui`; otherwise tests run the stale binary.
- Build with `--locked`. Only `Cargo.lock` pins `fastframe-*` crates; update them deliberately in a dedicated commit.
- Push `paseo` commits to `maci0/paseo` before committing the updated submodule pin.
- `native/xterm/upstream` is generated: edit `local.patch` and run `native/xterm/scripts/vendor.ts`.
- Pin workflow actions by commit, and downloads by version and SHA-256.
- The macOS jobs of CI are optional, as GitHub often has no Mac for hours. Merge and release once Linux
  and Windows pass. A new macOS job MUST have `continue-on-error: true`, and `publish` MUST NOT need it.
  Report macOS as unchecked until its job has passed.
- Builds for other machines MUST NOT target the host CPU (`build-tpui-pgo.ts` always does; `build-tp3-native.mjs` does unless passed `--portable`).

# Daemon, stored data and tests

- Never stop or restart the port-6767 daemon without permission (it hosts running agents, including yours). Test against a daemon with its own `PASEO_HOME` and port.
- Older and newer daemons connect. Gate version-dependent features on `state.features()`. New reply fields MUST be optional or defaulted, and new tagged enums MUST have `#[serde(other)]` (unparseable payloads can drop silently).
- The TP wire format lives in `native/tpui/src/turbopaseo.rs`, `native/tp3-napi/tp3_native.c`, and `paseo/packages/protocol/src/turbopaseo*.ts`. Update all three together, negotiated by version. `cargo test` decodes TypeScript output committed in `native/tpui/testdata`: after a format change, rewrite it with `bun scripts/tp-wire-fixture.ts write native/tpui/testdata`, then run `make tpui-wire-check`, which compares both directions with the current submodule.
- After reconnect, resend only daemon-deduplicated commands (messages by ID). Any other command with a waiting caller MUST fail with an error when the connection is down or drops.
- Write state files with `session::write_private` (atomic, mode 0600), and pre-create private SQLite files with mode 0600 before opening. Open daemon and other-agent databases and transcripts read-only.
- Bump a store's version when its layout or semantics change. Rebuild caches of other versions; leave non-cache data from newer versions untouched.
- Open links from agents, plugins, and pages via `browser::open_link` or `browser::open_external_url` (scheme-checked).
- Under `cfg!(test)`, code writing settings, state, or caches, or playing sound MUST be disabled or use a temporary path. Tests missing a required tool, file, or env var MUST fail or print that they did not run.
- CI compiles `tpui` and its tests on Linux, Windows and macOS, but runs all tests on Linux only (a few on Windows, those of the GPU sampler on macOS); report behavior on other platforms as untested unless run there. `native/tpui/mobile` compiles `protocol.rs` and `turbopaseo.rs`: after editing either, run `cargo test --locked` there.

# Interface rules (`native/tpui`)

- Prefer controls in `ui/widgets.rs`. Hand-painted controls MUST set role, name, and state via `widget_info` and render both keyboard focus and hover.
- Use `Palette` colors, never literals, except in art, brand marks, and charts. Status conveyed by color MUST also appear in text, icon, or spoken name.
- Before stopping work or deleting files, confirm via `loss.rs`, `confirm_removal`, or `confirm_dialog`. The second half of a double click MUST NOT confirm.
- On request failure, revert optimistic UI changes, show the error, and restore typed text.
- Stop decorative motion when **Settings → Motion** is off (`motion::is_on()`).

# Frame, hot path and cache rules (`native/tpui`)

- The budget of the UI thread for a whole frame is 1 ms at p50 and p95: layout, tessellation, upload
  and submit. The frame counter's time covers layout only; its popup shows the whole frame.
- Before changing a hot path, name the loop, how often it runs, its input size and its measured
  cost. If there is no count, take one first. Rank work by measured cost.
- Cut in this order: stale or wrong output, work that cannot reach the screen, values fixed for the
  frame but computed per item, per-frame allocations and copies, results recomputed for the same
  input, cheaper evaluation. Prefer removing a stage to tuning its loop.
- The cost of a list follows its visible rows, never its length.
- A result kept across frames MUST have a key with every input it reads, such as theme, scale, font
  size, width, clip, glyph atlas and revision. Use a revision or dirty flag only if every writer sets it. Use an
  address only while the object is immutable and alive. Bound the store, and show by a counter or
  test that it hits.
- The panels and their rows are kept (`pane.rs`) and painted again after daemon events, clicks, keys,
  finished threads and requested frames. Code in them MUST report what else changes the picture: state
  through `state.changes`, the time through `pane::changes_in`, an animation through `pane::moving`, and
  a look that depends on the pointer without a widget through `pane::zone`.
- An exact cut MUST leave `--bench-digest` unchanged on inputs that take both paths. For a kept
  result, also test that changing each key input alone gives the same output as building it fresh. A
  change of pixels is a change of look, and the user decides on it.
- Report instructions, cycles and p50/p95/p99 of the whole frame, from optimized builds on the same
  input in alternating runs. An average frame rate, layout time alone, or fewer instructions with
  more cycles is no proof. Keep CPU preparation and GPU time apart.
- Give retained parts whole-pixel sizes and offsets (sub-pixel shifts trigger repaint).
- Digests exclude draw order, batching, atlas placement, paint callbacks, and shaders; verify those with window screenshots (`shot` in `TPUI_SCRIPT` with `TPUI_SHOTS`).
- Prove once that each new digest, pixel, or cache test fails on a planted fault. Guard speedups with work-count tests, never time limits.
- Differences within single-build run-to-run spread are not results. `--bench-scale` measures the calling thread only: report worker threads when offloading work, and peak memory when retaining/buffering more data. Confirm shipping claims with `release`, not `bench-fast`.
- Between an input event and the frame that shows it: no file, socket or process access, no parsing
  of whole documents, no wait for a lock that a worker holds during such work. Never drop, reorder
  or delay input to save a frame. A late reply MUST NOT replace newer input.
- Motion follows elapsed time, clamped after a stall, never a constant per frame. Use `1 - exp(-rate * dt)` for
  smoothing. Keep clocks in `f64` and subtract the start time before casting to `f32`.
- Repaint only when the picture changes: `request_repaint_after` the next deadline, and
  `request_repaint` only while something moves. Nothing animates while the window is hidden. Worker
  threads block on an event instead of polling.
- Record results, and variants that were tried and rejected with their numbers, in
  [docs/performance/performance.md](docs/performance/performance.md). Never weaken a test, digest or budget to pass it.
