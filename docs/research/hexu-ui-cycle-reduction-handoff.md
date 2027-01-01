# hexu-ui Interaction Catalog & 50% CPU/GPU Cycle Reduction – Handoff

Checkpoint for reducing `hexu-ui` CPU and GPU work. The [interaction catalog](hexu-ui-interaction-catalog.md) was complete at this checkpoint. The performance target remained open.

## Acceptance criteria

Wave 4 requires **at least 50% lower UI-thread CPU cycles and GPU render-pass time per frame** on identical inputs, preserving appearance and functionality. Never weaken tests, digests or budgets.

1. Add work-count and cache-key tests. Prove each fails once on a planted fault.
2. Build `--release --locked --features bench`. With fixed `HOME`/`PASEO_HOME`, match all 1,363 `--bench-digest` lines and baseline SHA-256 `0732369d234d5dcad928142e0fd88ea01b0404494094ee501d14d526886bb809`.
3. Require identical pixels with `HEXU_UI_BENCH_VERIFY_DAMAGE=1` and Xvfb `HEXU_UI_SCRIPT` + `HEXU_UI_SHOTS`.
4. Alternate untouched baseline and optimized `--release` builds ABABAB. Use `120` rounds, `taskset -c 2,5,10,8`, fresh isolated temporary homes and `/usr/bin/time -v` for RSS and CPU. Compare `--bench-interactions --bench-json` and `--bench-render` (full, `HEXU_UI_BENCH_DAMAGE=1` and `HEXU_UI_BENCH_SHADER_STATS=1`).
5. Run `make -C ../hexu-ui check` (desktop/mobile), `bun ../hexu-ui/vendor/vendor.ts --check` and `cargo test --manifest-path ../hexu-ui/vendor/egui-wgpu/Cargo.toml --features winit,x11 --lib`. Remove stray vendor `Cargo.lock`.
6. Record results in [performance.md](../performance/performance.md). Run `bun scripts/check-doc-links.ts`.

## Baseline & hardware physics

Linux, AMD Ryzen 9 9950X, Radeon RX 7900 XTX (`RADV NAVI31`, Mesa 26.3.3-arch3.1), Rust 1.101.0. Build and pin as above.

`--bench-interactions --bench-json` weighted p50 means across 42 transitions, per frame

- CPU cycles 2,985,899 (target ≤ 1,492,950), instructions 3,881,075 (target ≤ 1,940,538), allocations 1,781
- GPU pass 17.84 µs (target ≤ 8.92 µs)

`--bench-render` (`HEXU_UI_FRAMES=60 HEXU_UI_BENCH_SHADER_STATS=1`), full redraw → `HEXU_UI_BENCH_DAMAGE=1` in µs, with full-redraw fragments

- `Home` 12.64 → 2.68 (−79%, 71.4M)
- `Sidebar` 13.56 → 3.76 (−72%, 72.4M)
- `Split` 17.48 → 5.00 (−71%, 94.0M)
- `Conversation` 16.92 → 6.88 (−59%, 95.1M, `Conversation: due = 60`)
- `Diff` 32.64 (320.8M, 5.35M/frame)

### RX 7900 XTX (`RADV NAVI31`) GPU micro-probe findings

Offscreen `wgpu` `1280×820` `Rgba8Unorm` pass timestamps, synchronized per frame as in the harness. Median of 30 frames after 10 warmups.

| Case | GPU p50 (µs) | Takeaway |
| --- | ---: | --- |
| `0_load_only` (0 draws, `LoadOp::Load`) | 0.24 | Pass setup overhead is negligible |
| `0_clear_only` (0 draws, `LoadOp::Clear`) | 1.64 | Clear costs 1.64 µs |
| `1_quad_clear_dither` (1.05M px, `fs_main_gamma_fast`, premul) | 8.40 | 1× screen floor with premul + texture sample |
| `1_quad_load_dither` (1.05M px, `LoadOp::Load`) | 6.96 | 1× screen shading + ROP RMW = 6.7 µs |
| `1_quad_clear_nodither` (`dithering = 0`) | 8.36 | Dither ALU is hidden behind texture/ROP |
| `1_quarter_quad_load` (0.26M px, `LoadOp::Load`) | 3.64 | Scales linearly with shaded pixels |
| `5x_overdraw_translucent_clear` (5.25M px) | 26.04 | ~4.4 µs per extra 1× full-screen layer |
| `40_draws_same_state` (1× screen, 40 draws) | 9.52 | +1.1 µs for 39 extra draw calls |
| `40_draws_40_bindgroups` (40 `set_bind_group(1)`) | 9.52 | Bind-group switches are free on RDNA3 |
| `40_draws_40_scissors` (40 `set_scissor_rect`) | 12.40 | **+2.9 µs** from RDNA3 context rolls |
| `40_draws_40_viewports` (40 `set_viewport`) | 12.68 | **+3.2 µs** from RDNA3 context rolls |
| `100_unbatched_small_0.1x_clear` (100 scissor draws) | 22.08 | 0.18 µs per unbatched scissor draw |
| `100_batched_small_0.1x_clear` (1 batched draw) | 4.44 | **-80%** from dynamic mesh batching |
| `solid_premul_1draw` (`fs_solid_gamma`, premul blend) | 7.88 | ROP RMW blend alone bottlenecks at ~7.9 µs |
| `fast_noblend_1draw` (`fs_main_gamma_fast`, `blend: None`) | 7.92 | `textureSample` alone bottlenecks at ~7.9 µs |
| `1_quad_solid_noblend_clear` (`fs_solid_gamma`, `blend: None`) | 4.84 | Only skipping both drops to 4.84 µs; **do not** use `blend: None` before blended draws on RADV RX 7900 due to documented pixel-ordering hazard (`renderer.rs` `Fill`) |

## Completed in this checkpoint

The catalog covers 23 `ActiveView` screens, 10 `ExplorerTab` panels, 20 `SettingsSection` tabs, 28 remappable `ShortcutAction` bindings, fixed shortcuts, chrome, overlays, dialogs, ambient modes, media/Markdown and shared widgets.

**Dynamic meshes** (`hexu-ui/vendor/egui-wgpu/` and `local.patch`)

- `renderer.rs` batches contiguous `Primitive::Mesh` draws sharing `(texture_id, eff_clip)` across disjoint bounds using `widest_cut` scissor widening, intrusive linked-list scratch (zero frame allocations) and staging index rebasing. Skip empty/fully occluded meshes before upload. Hardware `max_scan_indices` rose to `1024` with `<= 1280` scan threshold for `window_shadow` and modal rounded-rect feathering, avoiding large text scans. Hardware `subtract_occluders` splits scissors at `>= 120,000 px²` and `<= 64` indices.
- `occlude.rs` · `cull_mesh_geometry_into` subtracts later opaque occluders from translucent flat-color quads and convex fans (`dialog_backdrop`, `window_shadow`) without making them occluders. `is_solid_vertex` checks `uv == 0` before alpha.
- `egui.wgsl` · `fs_main_gamma_fast` replaces `textureSample` with `textureSampleLevel(..., 0.0)` for single-mip egui textures.
- Verified with `bun ../hexu-ui/vendor/vendor.ts --check` and `cargo test -p egui-wgpu --lib`.

**Retention and highlighting**

- `hexu-ui/src/pane/gpu.rs` · `draw_kept` widens retained scissors to `[0, 0, width, height]` when moved triangles fit `cut`. For `groups.len() > 1`, a stack `u64` bitmask schedules pairwise-disjoint draws topologically by `(view, eff_cut, chunk_id, texture)` to reduce context rolls.
- `hexu-ui/src/diff_cache.rs` and `hexu-ui/src/ui/explorer.rs` · `show_source_at` uses `PreviewCache::highlight_up_to` on visible lines plus 8 on frame 1, deferring remaining `syntect` work incrementally.
- `hexu-ui/src/ui/sidebar.rs`, `explorer.rs`, `page.rs` · Complete keys for `Pane::Sidebar`, `Pane::Explorer`, `Pane::Composer` and `Pane::Conversation`. `page_key` includes `state.schedules` for `Pane::Page`.

**Full-frame GPU results** (release baseline → bench-fast, before CPU retention cuts)

Weighted mean `17.84 → 16.11 µs` (−9.7%). `Diff` `--bench-render` fragments `320.8M → 148.5M` (−54%), pass `32.64 → 22.84 µs` (−30%). Interaction p95 also fell.

- `explorer.files` `32.2 → 16.9 µs`, `explorer.changes` `30.2 → 17.0 µs`, `explorer.diff_close` `44.9 → 33.2 µs`
- `tab.hover.press` `19.8 → 13.7 µs`, `palette.open` `19.6 → 14.0 µs`, `lightbox.close` `25.0 → 18.8 µs`, `palette.clear` `28.0 → 22.4 µs`

### Rejected experiments in this session (do not repeat as-is)

- Returning early in `app_frame.rs` skipped `show_active_view` pass 0 after sidebar/tab clicks. Pass 1 hit `timeline/view.rs` `"pinning the timeline end"`. egui’s two-pass cap deferred pinning another frame. Instructions rose 191% (`tab.hover.release`), 283% (`tour.conversation_to_split`) and 178% (`tour.spydr_to_resources`). Fix pinning first.
- Hardware `max_scan_indices = 2048` across all `Managed(0)` dynamic meshes scanned large text/lists (+~10% instructions on dynamic frames). Keep `max_scan_indices = 1024` and `mesh.indices.len() <= 1280 || !active_occs.is_empty()`.
- Bypassing `pane.rs` full-click invalidation violates the repaint contracts below. Recording disposable pressed-state GPU uploads raised CPU cycles 24%.

## Remaining bottlenecks & exact root causes

### CPU (`perf record -e cycles:u` + per-transition diagnostics)

**Wave 3A. Graph, allocation and rasterization**

- `tour.resources_to_graph` starts `paseo-graph` in `hexu-ui/src/ui/agent_graph.rs` (~55%–70% process CPU across four pinned cores). Procedural `skybox::image(limit)` generation/resizing competes for L3 and CPU on later interactions. Add cancellation via `owner.strong_count() != 0` and cache immutable images by `limit` in `agent_graph::skybox`/`atlas`.
- Optimize `Recording::finish` / `pane/gpu.rs::upload_meshes`. `tris_overlap_rect` leads non-allocator hexu-ui symbols in `perf`. `alloc`/`realloc` take ~25% of UI cycles. In `pane/gpu.rs::tris_overlap_rect` and `Batches::add_exact`, precompute triangle bounds or skip exact tests for disjoint coarse areas. Reuse `Vec` scratch.
- UI thread shares are ~10% SVG (`tiny_skia`/`usvg`), ~18% fonts (`skrifa` hinting/`vello_common`). `hexu-ui/src/icon_atlas.rs` preloads only `SHELL_16/14/12`. Other icons rasterize synchronously via `resvg` on first use, including `Settings`. Investigate broader background preload and bounded `icon_atlas.rs` caching of immutable white `Kind::Ui` bitmaps.

**Wave 3B. Repaints and hot views**

Clicks, focus and overlay keys trigger full repaints in `hexu-ui/src/pane.rs`. Narrow `stale != 0` expansion (`Page | Overlay | Chrome | Titlebar`) to affected panes or reduce repaint work. Preserve the following `pane::tests` in `hexu-ui/src/pane/tests.rs`.

- `a_part_that_looks_as_before_a_click_takes_its_picture_over` requires empty `KEPT` (`KEPT.is_empty()`) after clicks (`"a click keeps nothing"`).
- `a_press_outside_the_sidebar_consumes_only_a_clean_picture` repaints `Sidebar` on release (`paints == 1`).
- `writing_and_moving_in_the_palette_paints_no_panel` repaints both panels on `Escape` and theme-list `ArrowDown` (`lists_themes()`). `window.state.command_center.open` may be `false` with `focused == Some(field_id())`.

First-use icons and font-weight/monospace glyphs affect all four measured transitions below.

- `palette.open` (12.4M instructions) and `palette.highlight` (13.8M) · Cache `command_center.rs` `paint_highlighted_text` galleys (uncached `LayoutJob`) and the `Matcher` built per frame by `Matcher::new`. Check `cached_matching_sections` scoring.
- `tools.schedules_content` (16.3M) · In `schedules.rs` parse ISO `next_run_at` once on `SchedulesListed`. Avoid per-frame `jiff` parsing, allocations and repeated row formatting/layout.
- `explorer.file_content` (17.8M) · Check `explorer.rs` `show_code` highlighting and monospace shaping.

Also optimize `tour.graph_to_settings` (`settings.rs`, 8–16 `Appearance` previews) and `tour.spydr_to_resources` (`processes.rs`, 36 rows plus storage/disk).

Remove timeline pinning double passes on `tab.hover.press`, `sidebar.workspace` and `tour.conversation_to_split`. Fix `Conversation: due = 60` in `vendor/egui/src/containers/scroll_area.rs`. Physics repaints every `--bench-render` frame despite zero pixel movement in `--bench-digest`. Preserve exact parity.

### GPU (`17.84 → 16.11 µs` so far; target `<= 8.92 µs`)

**Wave 3C. Draw calls and overdraw**

`bench/interactions/gpu.rs` clears and redraws every frame. One blended full-screen `fs_main_gamma_fast` quad with `LoadOp::Clear` already costs 8.40 µs at idle clocks. Forty unbatched scissor draws add ~4 µs, each extra layer ~4.4 µs.

1. Pack retained `u32` indices into shared `Chunk` on frame 1 in `pane/gpu.rs`. Target two draws total for `Sidebar` (23 rows, 46 draws) and `Conversation` (15 rows, 33 draws), saving 40–70 `draw_indexed` calls and viewport/scissor changes before `fold()` at `STILL = 4`.
2. Audit >1.2× overdraw with `HEXU_UI_BENCH_SHADER_STATS=1` on `Home`, `Sidebar`, `Conversation`, `Split`, `Diff`, `palette.*` and `lightbox.*`. Remove redundant layers among three same-depth fills from `page.rs` `paseo_composer_panel` and `CentralPanel` painting `p.surface0` over `app_frame.rs` `paint_card_fill(p.surface0)`. Cross-callback geometry culling requires `CallbackTrait::occluders` and dynamic culling.
3. Investigate cross-callback batching, `Unorm8x4` versus `u32` color unpack in `vs_main` and single-pass opaque `egui-wgpu` rendering respecting the RADV `blend: None` hazard.

## Next steps when resuming

Work through 3A–3C above, then [verify Wave 4](#acceptance-criteria). Measure full frames (`bench/interactions` and `--bench-render`) and damage tracking (`HEXU_UI_BENCH_DAMAGE=1` matches Linux Vulkan `winit.rs`). Aim below 8.92 µs full-frame and improve on 2.7–6.9 µs damage-tracked.

## Quick reproduction commands

```bash
# Digest parity check (must match baseline SHA-256 0732369d... on identical HOME/PASEO_HOME)
HOME=/tmp/hexu-ui-digest PASEO_HOME=/tmp/hexu-ui-digest/.paseo \
  ../hexu-ui/target/bench-fast/hexu-ui --bench-digest | sha256sum

# Interaction benchmark (fast 10-round iteration; use HEXU_UI_FRAMES=120 on --release for final ABABAB)
TMPHOME=$(mktemp -d)
HOME="$TMPHOME" PASEO_HOME="$TMPHOME/.paseo" HEXU_UI_FRAMES=10 \
  taskset -c 2,5,10,8 ../hexu-ui/target/bench-fast/hexu-ui --bench-interactions --bench-json
rm -rf "$TMPHOME"

# Render benchmark with shader stats and damage verification
TMPHOME=$(mktemp -d)
HOME="$TMPHOME" PASEO_HOME="$TMPHOME/.paseo" \
  HEXU_UI_SCENES=Home,Sidebar,Conversation,Split,Diff HEXU_UI_FRAMES=60 \
  HEXU_UI_BENCH_SHADER_STATS=1 HEXU_UI_BENCH_VERIFY_DAMAGE=1 \
  taskset -c 2,5,10,8 ../hexu-ui/target/bench-fast/hexu-ui --bench-render
rm -rf "$TMPHOME"

# Vendor patch & unit test checks
bun ../hexu-ui/vendor/vendor.ts --check
cargo test --manifest-path ../hexu-ui/Cargo.toml --profile bench-fast --locked -p egui-wgpu --lib
cargo test --manifest-path ../hexu-ui/Cargo.toml --profile bench-fast --locked --features bench --lib -- pane::
bun scripts/check-doc-links.ts
```
