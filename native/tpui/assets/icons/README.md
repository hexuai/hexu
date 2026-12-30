# Icons

## App icon

Edit `TurboPaseo.svg` (logo) / `rotor.svg` (turbine); run `bun native/tpui/assets/icons/export.ts` from repo root (`rsvg-convert`, ImageMagick 7). `TurboPaseo.blend` holds the old 3D design.

| Use | Output |
| --- | --- |
| Desktop | 48, 64, 128, 256, 512, 1024 px icons, plus 1024 px `docs/images/logo.png` |
| Compact | 16, 32 px with pixel-aligned speed marks |
| iOS / Android | 1024 px RGB `AppIcon.appiconset/TPUI.png`; 432 px RGBA `drawable-xxxhdpi/tpui_foreground.png` |
| New chat | `turbine.png`: two transparent 256 px tiles (rotor left, bolt right) |

## Interface icons

| Directory | Source | Licence | Changes |
| --- | --- | --- | --- |
| `lucide/` | `lucide-react-native` 1.50.0 | ISC (`lucide/LICENSE`) | White SVG, stroke 1.5 (`check.svg`: 2) |
| `brands/` | `simple-icons` 16.40.0 | CC0-1.0 (`brands/LICENSE.md`) | White fill, no title |
| `brands/{antigravity,grok,openai,zai}.svg` | `@lobehub/icons-static-svg` 1.107.0 | MIT (`brands/LICENSE-lobe-icons`) | White fill, no title |
| `brands/microagent.svg` | Project SVG | Project licence | White fill |
| `brands/muse.svg` | Paseo `plugins/muse-provider/icon.svg` | Apache-2.0 | White fill |
| `brands-color/` | Same paths as `brands/` | Same | Brand colours (darkened on light) |
| `files/` | `material-icon-theme` 5.32.0 | MIT (`files/LICENSE`) | 65% OKLab chroma |
| `win2k/` | [`win2kcss`](https://github.com/maci0/win2kcss) `b311712` (`properties.svg` `cbaf447`) | MIT (`win2k/LICENSE`) | None |

Embedded by `src/icons.rs`. White icons tint per theme; `FileIcon::image_on` darkens pale `files/` colours on light themes. Use `widgets::paint_icon` at even sizes for whole-pixel alignment; Windows 2000 swaps 16/32 px `win2k/` drawings via `win2k::drawing`.
