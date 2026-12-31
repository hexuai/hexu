# Vendored egui, wgpu-core and sctk-adwaita

`eframe`, `egui`, `epaint`, `egui-wgpu` and `egui_glow` 0.38.1, `wgpu-core` 30.0.2 and `sctk-adwaita` 0.10.1
from crates.io, with [`local.patch`](local.patch):
- `eframe` checks the app’s redraw deadline before taking queued input for a native redraw. A deferred redraw is retried by the event loop.

- `egui` gets `Ui::interact_many`, which registers the widgets of a kept panel together instead of one by
  one (`pane.rs` does it in every frame), and `Context::map_request_repaint_callback` plus
  `Context::reschedule_repaints`, which let `frame_pacer.rs` pace continuous repaint delays and
  cancel stale waits immediately when Max FPS changes without replacing `eframe`'s callback.
- `egui` batches retained widget registration in `WidgetRects::insert_batch` (one layer lookup and
  pre-reserved capacity per pane), collapses `Context::create_widget` to a single context write lock,
  skips `used_ids` tracking in `Context::create_widgets` when neither clash warnings nor focus queries
  need it, and hoists per-layer transforms out of the per-widget loop in `hit_test`.
- `epaint` keeps the plan that `harfrust` shapes a script in a face with, up to 32 for a face. It made one
  for each text, a third of what a new text costs. Its glyph atlas starts 128 pixels high instead of 32. The
  background of a text leaves out the space that a row wraps at. `Mesh::intersects_bounds` early-outs on
  vertex 0, and `Tessellator::tessellate_clipped_shape` fast-paths identity-transformed `Shape::Mesh`
  values without re-running path tessellation.
- `epaint` keeps the auto-hinter's measurements of a font at up to 8 locations for all sizes; it measured again at
  each change of size. It also keeps up to 256 hinted outlines of a font, because a glyph is mostly drawn at more
  than one position within a pixel. The outlines are the same.
- `egui` records what a kept panel asked about the pointer while it was painted
  ([`PointerReads`](egui/src/pointer_reads.rs)): widgets, areas and cursors. `pane.rs` paints the panel again
  only when one of these answers changes.
- `egui` can be told when a kept panel was painted the last time (`Context::set_painted_before`). A scroll
  bar in it would otherwise be highlighted anew whenever the panel is painted. A tooltip that waits for the
  pointer to rest asks for the frame it may come in, not for every frame until then. One that is refused
  because another is still open asks for the next frame.
- Both renderers get `set_greyscale` (and `egui-wgpu` exposes `is_greyscale`), which makes the fragment
  shader take a share of the colour, up to all of it, out of every mesh: text, icons, pictures, browser pages
  and plugins alike. Zen mode fades with it. egui has no hook for a shader of its own.
- `egui-wgpu` adds specialized non-greyscale gamma fragment shaders (`fs_main_gamma_fast` for hardware GPUs,
  `fs_main_gamma_sw` with zero-texel discard and `sw_solid_pipeline` for CPU rasterizers), shared-pass state
  tracking (`EguiPass`) across `CallbackTrait::keeps_egui_pipeline` callbacks, a combined dynamic
  vertex/index upload buffer, and conservative back-to-front opaque occlusion culling
  ([`occlude.rs`](egui-wgpu/src/occlude.rs)).
- `egui_glow` adds conservative back-to-front opaque occlusion culling ([`occlude.rs`](egui_glow/src/occlude.rs))
  and a blend-free solid shader program ([`solid_vertex.glsl`](egui_glow/src/shader/solid_vertex.glsl),
  [`solid_fragment.glsl`](egui_glow/src/shader/solid_fragment.glsl)) for large flat opaque fills on software
  OpenGL renderers.
- `egui-wgpu` can paint on a thread of its own ([`threaded.rs`](egui-wgpu/src/threaded.rs)), so that the UI
  thread does not wait for the driver. `main.rs` turns it on for Linux with `winit::use_thread`.
- `egui-wgpu` draws a focused window without waiting for the Wayland compositor when vsync is off. Otherwise
  winit holds each redraw back until the next refresh.
- `egui-wgpu` draws only what differs from what an image of the swapchain already shows
  ([`damage.rs`](egui-wgpu/src/damage.rs)), on Linux with the Vulkan drivers of Mesa. A paint callback takes part when it has
  `CallbackTrait::note`. Without it, each frame that has the callback is drawn whole, and so is one with
  another size, scale or background, or with a new picture. So is one that changes much of the window. `TPUI_DAMAGE=0` draws every frame whole.
- `egui-wgpu` can set up the GPU on a thread of its own while the window is made
  ([`early.rs`](egui-wgpu/src/early.rs)). `main.rs` starts that on Linux. It guesses the format of the
  surface. With another format the pipelines are made again, and if the surface does not work with the
  adapter, the window sets up its own GPU as before. `RendererOptions` can be compared for this.
- `eframe` makes the clipboard and the accessibility adapter before the renderer, so that they do not wait
  for the GPU.
- `egui` can hand the loaded fonts of one context to another (`Context::take_fonts`, `Context::give_fonts`),
  so that a thread can load them before the window exists.
- `sctk-adwaita`, which draws the title bar of a Wayland window without one from the compositor, asks the
  desktop for colors, buttons and font only when it draws a title bar. It would otherwise run three programs
  at each start.
- `wgpu-core` keeps what was drawn on an image of the swapchain. It would otherwise clear each image that it
  acquires. `present.rs` remembers the images until the surface is configured again.

The tests of `tpui` do not include those in these crates. Run them with
`cargo test --manifest-path vendor/egui-wgpu/Cargo.toml --features winit,x11 --lib` and
`cargo test --manifest-path vendor/epaint/Cargo.toml --features default_fonts --lib`, and delete the `Cargo.lock` that each writes.

`[patch.crates-io]` in [`../Cargo.toml`](../Cargo.toml) puts them in place of the published crates. To
move to another version, change the versions and checksums in [`vendor.ts`](vendor.ts), then:

```sh
bun native/tpui/vendor/vendor.ts          # writes the crates
bun native/tpui/vendor/vendor.ts --check  # compares them with the pinned crates and local.patch
```

`sctk-adwaita` is licensed [MIT](sctk-adwaita/LICENSE). The others are licensed MIT OR Apache-2.0, see
[`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).
