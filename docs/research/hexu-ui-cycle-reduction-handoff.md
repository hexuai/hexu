# hexu-ui Interaction Catalog & 50% CPU/GPU Cycle Reduction — Handoff

Working handoff for cataloging every user interaction in `native/hexu-ui` and reducing both CPU cycles and GPU cycles by at least 50% without losing functionality or changing look and feel.

Companion inventory: [hexu-ui User Interaction Catalog](hexu-ui-interaction-catalog.md).

## Acceptance criteria

- Exhaustive catalog of every user interaction in `native/hexu-ui` (done; see [hexu-ui-interaction-catalog.md](hexu-ui-interaction-catalog.md)).
- >= 50% reduction in both UI-thread CPU cycles/frame and GPU render-pass time/frame on identical inputs without altering appearance or removing functionality.
- Exact `--bench-digest` parity (all 1,363 lines, identical SHA-256 on fixed `HOME`/`PASEO_HOME`).
- Pixel-identical verification (`HEXU_UI_BENCH_VERIFY_DAMAGE=1` and `HEXU_UI_SCRIPT` + `HEXU_UI_SHOTS` under Xvfb).
- Work-count and cache-key unit tests (each proven once to fail on a planted fault); never weaken existing tests, digests, or budgets.
- Alternating ABABAB `--release --locked --features bench` runs (`120` rounds, `taskset -c 2,5,10,8`, fresh isolated temp homes, `/usr/bin/time -v` RSS and CPU) recorded in [performance.md](../performance/performance.md), plus `make hexu-ui-check`, `bun native/hexu-ui/vendor/vendor.ts --check`, and `make docs-check`.

## Baseline & hardware physics

Host: Linux, AMD Ryzen 9 9950X, AMD Radeon RX 7900 XTX (`RADV NAVI31`, Mesa 26.3.3-arch3.1), Rust 1.101.0, pinned `taskset -c 2,5,10,8`.

- **Baseline release binary (`--release --locked --features bench`):**
  - `--bench-digest` (1,363 lines): SHA-256 `0732369d234d5dcad928142e0fd88ea01b0404494094ee501d14d526886bb809`.
  - `--bench-interactions --bench-json` weighted mean across 42 transitions:
    - CPU cycles/frame p50: **2,985,899** (50% target: **<= 1,492,950**)
    - CPU instructions/frame p50: **3,881,075** (50% target: **<= 1,940,538**)
    - CPU allocs/frame p50: **1,781**
    - GPU pass p50: **17.84 µs** (50% target: **<= 8.92 µs**)
  - `--bench-render` (`HEXU_UI_FRAMES=60 HEXU_UI_BENCH_SHADER_STATS=1`, full redraw vs `HEXU_UI_BENCH_DAMAGE=1`):
    - `Home`: 12.64 µs (71.4M frags) vs **2.68 µs** (-79% with damage)
    - `Sidebar`: 13.56 µs (72.4M frags) vs **3.76 µs** (-72% with damage)
    - `Split`: 17.48 µs (94.0M frags) vs **5.00 µs** (-71% with damage)
    - `Conversation`: 16.92 µs (95.1M frags, `Conversation: due = 60`) vs **6.88 µs** (-59% with damage)
    - `Diff`: 32.64 µs (320.8M frags = 5.35M frags/frame)

### RX 7900 XTX (`RADV NAVI31`) GPU micro-probe findings

Measured via offscreen `wgpu` `1280×820` `Rgba8Unorm` pass timestamps (p50 of 30 frames after 10 warmups, synchronized per frame as in the benchmark harness):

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

1. **Exhaustive UI interaction catalog:** [hexu-ui-interaction-catalog.md](hexu-ui-interaction-catalog.md) covering all 23 `ActiveView` screens, 10 `ExplorerTab` panels, 20 `SettingsSection` tabs, 28 remappable `ShortcutAction` bindings, fixed shortcuts, window chrome, overlays, dialogs, ambient modes, media/markdown viewers, and shared widgets.
2. **GPU dynamic mesh batching & occlusion culling (`native/hexu-ui/vendor/egui-wgpu/` + `local.patch`):**
   - `renderer.rs`: batches contiguous dynamic `Primitive::Mesh` draws sharing `(texture_id, eff_clip)` across disjoint bounding boxes (`widest_cut` scissor widening, intrusive linked-list scratch buffers with zero per-frame allocations, staging index rebasing), skips empty and fully-occluded dynamic meshes before upload, raises hardware `max_scan_indices` to `1024` (with `<= 1280` index scan threshold covering `window_shadow` + modal rounded-rect feathering without scanning huge text meshes), and enables hardware `subtract_occluders` scissor-splitting on large low-index meshes (`>= 120,000 px²`, `<= 64` indices).
   - `occlude.rs`: extends `cull_mesh_geometry_into` to subtract later opaque occluders from translucent flat-color quads and convex fans (`dialog_backdrop`, `window_shadow`) at geometry level without promoting translucent shapes to occluders; checks `uv == 0` before alpha in `is_solid_vertex`.
   - `egui.wgsl`: switches `fs_main_gamma_fast` from `textureSample` to `textureSampleLevel(..., 0.0)` (all egui textures have 1 mip level).
   - Verified with `bun native/hexu-ui/vendor/vendor.ts --check` and `cargo test -p egui-wgpu --lib`.
3. **Retained draw context-roll minimization (`native/hexu-ui/src/pane/gpu.rs`):**
   - `draw_kept`: widens unclipped retained draw scissors to full screen (`[0, 0, width, height]`) whenever all moved triangles fit inside `cut`, and schedules pairwise-disjoint draws across multi-group panes (`groups.len() > 1`) via a stack-allocated `u64` bitmask topological scheduler prioritizing `(view, eff_cut, chunk_id, texture)`.
   - Measured GPU impact (bench-fast vs release baseline, full-frame pass): `Diff` `--bench-render` fragments **-54%** (`320.8M → 148.5M`) and GPU pass **-30%** (`32.64 → 22.84 µs`); interaction p95 drops on `explorer.files` (`32.2 → 16.9 µs`), `explorer.changes` (`30.2 → 17.0 µs`), `explorer.diff_close` (`44.9 → 33.2 µs`), `tab.hover.press` (`19.8 → 13.7 µs`), `palette.open` (`19.6 → 14.0 µs`), `lightbox.close` (`25.0 → 18.8 µs`), `palette.clear` (`28.0 → 22.4 µs`). Weighted mean full-frame GPU dropped `17.84 → 16.11 µs` (-9.7%) before CPU retention cuts.
4. **Viewport-bounded syntax highlighting (`native/hexu-ui/src/diff_cache.rs`, `native/hexu-ui/src/ui/explorer.rs`):**
   - Adds `PreviewCache::highlight_up_to` so `show_source_at` highlights visible viewport lines (+ 8-line margin) on frame 1 and schedules incremental offscreen highlighting on follow-up frames instead of running `syntect` across all lines synchronously.
5. **Complete top-level pane retention keys (`native/hexu-ui/src/ui/sidebar.rs`, `explorer.rs`, `page.rs`):**
   - Adds complete retention keys for `Pane::Sidebar`, `Pane::Explorer`, `Pane::Composer`, `Pane::Conversation`, and includes `state.schedules` in `page_key` (`Pane::Page`).

### Rejected experiments in this session (do not repeat as-is)

- **Early return on view change in `app_frame.rs` before `show_active_view`:** Skipping Pass 0 of `show_active_view` after sidebar/tab clicks caused Pass 1 to see an unpinned timeline, triggering `timeline/view.rs` (`"pinning the timeline end"`) on Pass 1 when egui's 2-pass cap deferred pinning to the next frame (`tab.hover.release` +191% ins, `tour.conversation_to_split` +283% ins, `tour.spydr_to_resources` +178% ins). Fix `timeline/view.rs` pinning first before reconsidering early discard.
- **Unbounded `max_scan_indices = 2048` on all hardware `Managed(0)` dynamic meshes:** Scanning huge text/list meshes added ~10% CPU instructions on dynamic frames; keep hardware scan bounded to `mesh.indices.len() <= 1280 || !active_occs.is_empty()` with `max_scan_indices = 1024`.
- **Bypassing `pane.rs` full-click invalidation without updating architecture:** Existing `pane::tests` (`a_part_that_looks_as_before_a_click_takes_its_picture_over`, `a_press_outside_the_sidebar_consumes_only_a_clean_picture`, `writing_and_moving_in_the_palette_paints_no_panel`) assert `KEPT.is_empty()` after click release and full repaint on palette `Escape` / theme-list `ArrowDown`; additionally, recording throwaway pressed-state GPU uploads on press regressed CPU cycles +24%.

## Remaining bottlenecks & exact root causes

### CPU (`perf record -e cycles:u` + per-transition diagnostics)

1. **`paseo-graph` background thread (~55%–70% of total process CPU on the 4 pinned cores):**
   - `native/hexu-ui/src/ui/agent_graph.rs` spawns `paseo-graph` on `tour.resources_to_graph`; `skybox::image(limit)` runs heavy procedural image generation/resizing without checking `owner.strong_count() != 0` and without caching the immutable `limit`-keyed image, starving the UI thread's L3 cache and CPU slots during subsequent interactions.
2. **UI-thread SVG icon & font rasterization (`tiny_skia`/`usvg` ~10%, `skrifa`/`vello_common` ~18% of UI thread):**
   - `native/hexu-ui/src/icon_atlas.rs` preloads only `SHELL_16/14/12` and rasterizes all other icons synchronously on the UI thread via `resvg` on first sight (`palette.open`, `tools.schedules_content`, `Settings`).
   - `palette.open` (12.4M ins), `palette.highlight` (13.8M ins), `tools.schedules_content` (16.3M ins), and `explorer.file_content` (17.8M ins) all trigger first-sight font weight/monospace glyph rasterization (`skrifa` hinting + `vello_common`) and icon rasterization on the UI thread.
3. **Full-window repaints on clicks, focus changes, and overlay keys (`native/hexu-ui/src/pane.rs`):**
   - **Important test contract discovered:** existing tests in `native/hexu-ui/src/pane/tests.rs` explicitly assert:
     - `a_part_that_looks_as_before_a_click_takes_its_picture_over`: `KEPT` is empty after a click (`"a click keeps nothing"`).
     - `a_press_outside_the_sidebar_consumes_only_a_clean_picture`: release after press repaints `Sidebar` (`paints == 1`).
     - `writing_and_moving_in_the_palette_paints_no_panel`: `Escape` repaints both panels, `ArrowDown` when `lists_themes()` is true repaints both panels, and `window.state.command_center.open` may be `false` while `focused == Some(field_id())`.
   - Any retention optimization in `pane.rs` must respect these existing test contracts (never weaken tests) or cut the cost inside the repaint itself:
     - Speed up `Recording::finish` / `pane/gpu.rs::upload_meshes` (`tris_overlap_rect` is the #1 non-allocator hexu-ui symbol in `perf`, plus `alloc`/`realloc` is ~25% of UI thread cycles).
     - Narrow `pane.rs` `stale != 0` widening (`Page | Overlay | Chrome | Titlebar`), keeping only genuinely affected panes dirty (verify against `pane::tests`).
     - Eliminate `timeline/view.rs` (`"pinning the timeline end"`) double-pass discards on tab/workspace/split switches (`tab.hover.press`, `sidebar.workspace`, `tour.conversation_to_split`).
     - Fix `Conversation: due = 60` (`vendor/egui/src/containers/scroll_area.rs` physics repainting `Conversation` every frame in `--bench-render` without shifting 1 px in `--bench-digest`).
4. **Heavy single-view layout/paint hotspots:**
   - `tour.graph_to_settings` (`settings.rs`: 8–16 `Appearance` theme preview cards).
   - `tour.spydr_to_resources` (`processes.rs`: 36 process rows + storage/disk work).
   - `tools.schedules_content` (`schedules.rs`: ISO timestamp parsing via `jiff`, repeated per-row formatting/layout).
   - `palette.open` / `palette.highlight` (`command_center.rs`: `paint_highlighted_text` uncached `LayoutJob`s, `Matcher::new` per frame, `cached_matching_sections` scoring).
   - `explorer.file_content` (`explorer.rs`: `show_code` syntax highlighting + monospace glyph shaping).

### GPU (`17.84 → 16.11 µs` so far; target `<= 8.92 µs`)

1. **Full-frame floor physics on RX 7900 XTX (`bench/interactions/gpu.rs` uses `LoadOp::Clear` + full redraw every frame):**
   - A single 1280×820 blended `fs_main_gamma_fast` quad with `LoadOp::Clear` already takes **8.40 µs** on idle-clock RX 7900 XTX; 40 unbatched scissor draws add +4 µs; each extra 1× overdraw layer adds +4.4 µs.
   - To break below **8.92 µs** full-frame (and push real windowed `HEXU_UI_BENCH_DAMAGE=1` frames even further below 2.7–6.9 µs):
     - Collapse multi-group retained panes (`Sidebar` 23 rows = 46 draws, `Conversation` 15 rows = 33 draws) into single index-packed draws on frame 1 (copying only `u32` indices into the shared `Chunk` instead of waiting `STILL = 4` frames for `fold()`, eliminating 40–70 `draw_indexed` calls and viewport/scissor changes per frame).
     - Eliminate redundant opaque background layers painted at the same depth (e.g., `page.rs` `paseo_composer_panel` + `CentralPanel` painting `p.surface0` over `app_frame.rs` `paint_card_fill(p.surface0)` — 3× screen fills before occlusion culling, and dynamic/callback boundaries prevent cross-callback geometry culling unless `CallbackTrait::occluders` + dynamic culling cover them).
     - Investigate cross-callback batching or shader/vertex-fetch cost (`Unorm8x4` color attribute vs `u32` unpack in `vs_main`, `egui-wgpu` single-pass solid-opaque handling without triggering RADV's `blend: None` hazard).
     - Measure both full-frame (`bench/interactions` and `--bench-render`) and damage-tracked (`HEXU_UI_BENCH_DAMAGE=1`, which matches real desktop `winit.rs` on Linux Vulkan).

## Next steps when resuming

1. **Wave 3A — Eliminate `paseo-graph` starvation & `tris_overlap_rect` / allocator hot paths:**
   - Add early cancellation (`owner.strong_count() != 0`) and immutable `limit`-keyed caching in `agent_graph::skybox`/`atlas`.
   - Optimize `pane/gpu.rs::tris_overlap_rect` and `Batches::add_exact` (precompute per-primitive triangle bounds or skip exact check when coarse areas are disjoint; reuse `Vec` scratch buffers to cut `alloc`/`realloc` traffic).
   - Investigate `icon_atlas.rs` bounded raster cache for immutable white `Kind::Ui` bitmaps + expanding background preload list.
2. **Wave 3B — Hot view & timeline cuts:**
   - Eliminate redundant `timeline/view.rs` `"pinning the timeline end"` discards on tab/workspace/split switches.
   - Cache `command_center.rs` highlighted row galleys / `Matcher` and optimize `schedules.rs` (pre-parse `next_run_at` timestamps once on `SchedulesListed`, avoid per-frame `jiff` parsing & string allocs), `settings.rs` theme preview cards, and `processes.rs`.
   - Fix `Conversation: due = 60` in `--bench-render` while preserving exact `--bench-digest`.
3. **Wave 3C — GPU draw/overdraw collapse:**
   - Pack multi-group retained `Chunk` indices in `pane/gpu.rs` so `Sidebar`/`Conversation` execute in 2 draws immediately on frame 1.
   - Audit remaining >1.2× overdraw frames via `HEXU_UI_BENCH_SHADER_STATS=1` (`Home`, `Sidebar`, `Conversation`, `Split`, `Diff`, `palette.*`, `lightbox.*`) and eliminate redundant layers.
4. **Wave 4 — Final verification, ABABAB `--release` benchmark & docs:**
   - Add work-count and cache-key unit tests (verify each fails once on a planted fault).
   - Build `--release --locked --features bench`, verify exact `--bench-digest` SHA-256 `0732369d234d5dcad928142e0fd88ea01b0404494094ee501d14d526886bb809` and pixel-identical `HEXU_UI_SHOTS` under Xvfb.
   - Run alternating ABABAB 120-round `--release` benchmarks (`taskset -c 2,5,10,8`, fresh isolated temp homes, `/usr/bin/time -v`), comparing untouched baseline vs optimized build on `--bench-interactions --bench-json` and `--bench-render` (full + `HEXU_UI_BENCH_DAMAGE=1` + `HEXU_UI_BENCH_SHADER_STATS=1`).
   - Run `make hexu-ui-check` (desktop + mobile), `bun native/hexu-ui/vendor/vendor.ts --check`, `cargo test --manifest-path native/hexu-ui/vendor/egui-wgpu/Cargo.toml --features winit,x11 --lib` (removing any stray vendor `Cargo.lock`), update [performance.md](../performance/performance.md), and run `make docs-check`.

## Quick reproduction commands

```bash
# Digest parity check (must match baseline SHA-256 0732369d... on identical HOME/PASEO_HOME)
HOME=/tmp/hexu-ui-digest PASEO_HOME=/tmp/hexu-ui-digest/.paseo \
  native/hexu-ui/target/bench-fast/hexu-ui --bench-digest | sha256sum

# Interaction benchmark (fast 10-round iteration; use HEXU_UI_FRAMES=120 on --release for final ABABAB)
TMPHOME=$(mktemp -d)
HOME="$TMPHOME" PASEO_HOME="$TMPHOME/.paseo" HEXU_UI_FRAMES=10 \
  taskset -c 2,5,10,8 native/hexu-ui/target/bench-fast/hexu-ui --bench-interactions --bench-json
rm -rf "$TMPHOME"

# Render benchmark with shader stats and damage verification
TMPHOME=$(mktemp -d)
HOME="$TMPHOME" PASEO_HOME="$TMPHOME/.paseo" \
  HEXU_UI_SCENES=Home,Sidebar,Conversation,Split,Diff HEXU_UI_FRAMES=60 \
  HEXU_UI_BENCH_SHADER_STATS=1 HEXU_UI_BENCH_VERIFY_DAMAGE=1 \
  taskset -c 2,5,10,8 native/hexu-ui/target/bench-fast/hexu-ui --bench-render
rm -rf "$TMPHOME"

# Vendor patch & unit test checks
bun native/hexu-ui/vendor/vendor.ts --check
cargo test --manifest-path native/hexu-ui/Cargo.toml --profile bench-fast --locked -p egui-wgpu --lib
cargo test --manifest-path native/hexu-ui/Cargo.toml --profile bench-fast --locked --features bench --lib -- pane::
make docs-check
```
