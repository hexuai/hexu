# Retained GPU panes (`pane.rs`)

Caches painted panels and list rows across frames in [native/tpui/src/pane.rs](../../native/tpui/src/pane.rs) so unchanged regions skip layout, tessellation, and upload. Performance rules: [tpui-performance.md](../guidelines/tpui-performance.md); profiling workflow: [profiling-tpui-frames.md](../cookbook/profiling-tpui-frames.md).

## Retained units

- **Panels (`pane::show`):** top-level regions (sidebar, conversation, explorer, right pane).
- **Rows/slots (`pane::row`, `pane::slot`):** scrollable list rows that translate vertically without repainting.

Under `wgpu`, cached vertex/index buffers stay resident on the GPU without per-frame copies. Widget hit rectangles still register each frame for accurate hit-testing.

## Repaint triggers and signals

Automatic repaints occur on:
- Window-wide changes: daemon events, clicks, keys, resize, DPI scale, theme, glyph atlas rebuild, menu open/close, worker completion, or a new clock second when displaying time text.
- Wheel scrolling over a panel or row `pane::wheel` region.
- Pointer/geometry movement changing a recorded `PointerReads` query (widget, `pane::zone`, or `pane::scrub`; cursor-only widgets excluded).
- Typing in the message composer.

Code inside retained panes MUST report other picture changes:

| Dependency | Call |
| --- | --- |
| State mutation outside daemon event / click | Increment `state.changes` |
| Time-based expiration / countdown | `pane::changes_in` |
| Active shimmer / spinner / hover fade | `pane::moving` / `pane::spinner` / `pane::fading` |
| Non-widget pointer-dependent look | `pane::zone` / `pane::scrub` |

## Invariants and debugging

- **Whole pixels:** keep retained sizes/offsets whole-pixel (sub-pixels repaint).
- **Overlays:** `moving`, `spinner`, and `fading` draw over cached geometry each frame without invalidating the panel.
- **Bypass:** `TPUI_PANES=0` repaints everything every frame for stale-cache debugging.
- **Visual check:** `--bench-digest` excludes draw order, batching, atlas placement, paint callbacks, and shaders; verify via `shot` in `TPUI_SCRIPT` with `TPUI_SHOTS`.
