# Icons

| Directory | Source | Licence | Changes |
| --- | --- | --- | --- |
| `lucide/` | `lucide-react-native` 1.50.0 | ISC, `lucide/LICENSE` | Written as SVG, white, stroke width 1.5, 2 for `check.svg` |
| `brands/` | `simple-icons` 16.40.0 | CC0-1.0, `brands/LICENSE.md` | White fill, title removed |
| `brands/antigravity.svg`, `brands/grok.svg`, `brands/openai.svg` | `@lobehub/icons-static-svg` 1.107.0 | MIT, `brands/LICENSE-lobe-icons` | White fill, title removed |
| `files/` | `material-icon-theme` 5.32.0 | MIT, `files/LICENSE` | Colours at 65% OKLab chroma |

`src/icons.rs` embeds them. White icons take their colour from the theme at paint time.
On light themes, `FileIcon::image_on` darkens the pale colours of `files/`.
Paint them through `widgets::paint_icon` at an even size so they land on whole pixels.
