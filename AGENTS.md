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

# Tooling

- Use `bun` instead of `npm` wherever possible.
- Write scripts in TypeScript (run with `bun`), not Python.
- Use `sortie` VMs for benchmarks and heavy compilation (such as `cargo build`, `cargo test`,
  Porffor builds, and multi-run benchmarks) wherever possible instead of running them on the local
  host. Launch a VM with `sortie run -d --keep --no-hold shell`, sync code with `sortie sync` or
  `--upload`, run builds and benchmarks via `sortie exec`, copy results back with `sortie cp` or
  `--download`, and remove the VM with `sortie rm` (or `--rm` / `--ttl`).
- The macOS jobs of CI are optional, as GitHub often has no Mac for hours. Merge and release once Linux
  and Windows pass. A new macOS job MUST have `continue-on-error: true`, and `publish` MUST NOT need it.
  Report macOS as unchecked until its job has passed.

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
  size, width, clip and revision. Use a revision or dirty flag only if every writer sets it. Use an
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
- Between an input event and the frame that shows it: no file, socket or process access, no parsing
  of whole documents, no wait for a lock that a worker holds during such work. Never drop, reorder
  or delay input to save a frame. A late reply MUST NOT replace newer input.
- Motion follows elapsed time, clamped after a stall, never a constant per frame.
- Repaint only when the picture changes: `request_repaint_after` the next deadline, and
  `request_repaint` only while something moves. Nothing animates while the window is hidden. Worker
  threads block on an event instead of polling.
- Record results, and variants that were tried and rejected with their numbers, in
  [docs/performance.md](docs/performance.md). Never weaken a test, digest or budget to pass it.
