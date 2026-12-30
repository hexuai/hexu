# Icons

## App icon

Edit `TurboPaseo.svg` for the logo and `rotor.svg` for the animated turbine.
Run `bun native/tpui/assets/icons/export.ts` from the repo root with
`rsvg-convert` and ImageMagick 7 installed to regenerate the PNGs.
`TurboPaseo.blend` retains the previous 3D design.

| Use | Output |
| --- | --- |
| Desktop | 48, 64, 128, 256, 512 and 1024 px icons, with a 1024 px copy at `docs/images/logo.png` |
| Compact | 16 and 32 px desktop icons with pixel-aligned speed marks |
| iOS | 1024 px RGB `TPUI.png` in `AppIcon.appiconset` |
| Android | 432 px RGBA `drawable-xxxhdpi/tpui_foreground.png` |
| New conversation | `turbine.png` with two transparent 256 px tiles, rotor on the left and bolt on the right |

## Interface icons

| Directory | Source | Licence | Changes |
| --- | --- | --- | --- |
| `lucide/` | `lucide-react-native` 1.50.0 | ISC, `lucide/LICENSE` | Written as SVG, white, stroke width 1.5, 2 for `check.svg` |
| `brands/` | `simple-icons` 16.40.0 | CC0-1.0, `brands/LICENSE.md` | White fill, title removed |
| `brands/antigravity.svg`, `brands/grok.svg`, `brands/openai.svg`, `brands/zai.svg` | `@lobehub/icons-static-svg` 1.107.0 | MIT, `brands/LICENSE-lobe-icons` | White fill, title removed |
| `brands/microagent.svg` | Project SVG | Project licence | White fill |
| `brands/muse.svg` | `plugins/muse-provider/icon.svg` in Paseo | Apache-2.0 | White fill |
| `brands-color/` | Same paths as `brands/` | Same licences as `brands/` | Brand colours; darkened on light themes |
| `files/` | `material-icon-theme` 5.32.0 | MIT, `files/LICENSE` | Colours at 65% OKLab chroma |
| `win2k/` | [`win2kcss`](https://github.com/maci0/win2kcss) `src/icons` at b311712, `properties.svg` at cbaf447 | MIT, `win2k/LICENSE` | None |

`src/icons.rs` embeds the icons. White icons take the theme colour at paint time. `FileIcon::image_on` darkens pale `files/` colours on light themes. Use `widgets::paint_icon` at an even size for whole-pixel alignment.

Windows 2000 uses alternate 16 and 32 pixel drawings from `win2k/` via `win2k::drawing`.
