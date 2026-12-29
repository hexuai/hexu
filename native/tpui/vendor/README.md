# Vendored egui renderers

`egui-wgpu` and `egui_glow` 0.38.1 from crates.io, with [`local.patch`](local.patch). It adds
`set_greyscale`, which makes the fragment shader draw every mesh in shades of grey: text, icons,
pictures, browser pages and plugins alike. Low dopamine mode uses it. egui has no hook for a shader
of its own.

`[patch.crates-io]` in [`../Cargo.toml`](../Cargo.toml) puts them in place of the published crates. To
move to another egui version, change the versions and checksums in [`vendor.ts`](vendor.ts), then:

```sh
bun native/tpui/vendor/vendor.ts          # writes both crates
bun native/tpui/vendor/vendor.ts --check  # compares them with the pinned crates and local.patch
```

Both are licensed MIT OR Apache-2.0, see [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).
