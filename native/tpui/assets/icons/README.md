# Icons

## App icon

`TurboPaseo.blend` contains four Blender 5.3 scenes. Export the PNGs at these sizes.

| Scene | Output |
| --- | --- |
| TurboPaseo | 64, 128, 256, 512 and 1024 px desktop icons. Copy the 1024 px PNG to `docs/logo.png` at the repo root. |
| Compact | 16, 32 and 48 px desktop icons with fewer light trails |
| iOS | 1024 px RGB `TPUI.png` in `AppIcon.appiconset` |
| Android | 432 px RGBA `drawable-xxxhdpi/tpui_foreground.png` |

For the new conversation page, set the Android camera's orthographic scale to 9.6.
Render the rotor and the bolt separately at 256 px with transparent backgrounds.
Place the rotor on the left and the bolt with its glints on the right in `turbine.png`.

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

`src/icons.rs` embeds the icons. White icons take the theme colour at paint time. `FileIcon::image_on` darkens pale `files/` colours on light themes. Use `widgets::paint_icon` at an even size for whole-pixel alignment.
