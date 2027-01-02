# Visual Ask

Interactive native visual prompts for coding agents: screenshot annotation, layout nudger, 2D tradeoff pad, A/B swipe diff, architecture sketchpad, priority board, and easing curve tweaker.

![Visual Ask with two numbered pins and notes on a Cleanup screenshot](assets/screenshot-annotation.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `visual-ask` |
| **Display name** | Visual Ask |
| **Summary** | Interactive native visual prompts for coding agents: screenshot annotation, layout nudger, 2D tradeoff pad, A/B swipe diff, architecture sketchpad, priority board, and easing curve tweaker. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.23.0` |
| **Entrypoints** | `index.server.ts` (server plugin paired with built-in native `hexu-ui` widgets) |

## Host compatibility

- **Hexu (`hexu-ui` / `hexu-server` / `hexu-cli`):** Full support (bundled with Hexu). `index.server.ts` injects the `visual_ask` tool into interactive agent sessions and streams prompts over `visual_ask.watch`, `visual_ask.reply`, and `visual_ask.list` to connected `hexu-ui` windows, which render all seven native widgets directly without requiring Porffor client compilation.
- **Upstream Paseo (desktop / mobile / web / daemon `>=0.23.0`):** The daemon server (`index.server.ts`) loads via `paseo-plugin.json` and exposes the RPC/subscription contract and `visual_ask` agent tool. Upstream Paseo desktop, mobile, and web clients do not ship the native Visual Ask widget renderer, so tool invocations require a connected `visual_ask.watch` subscriber (such as `hexu-ui`) or return unavailable/timeout when none is connected.

## Install and reload

Bundled with Hexu. To install from a `hexu` repository checkout:

- **Hexu CLI:**
  ```sh
  hexu plugin add "$PWD/plugins/visual-ask" --enable
  # For a linked development checkout:
  hexu plugin add "$PWD/plugins/visual-ask" --link --enable
  # Reload after server edits:
  hexu plugin reload visual-ask
  ```
- **Upstream Paseo CLI:**
  ```sh
  paseo plugin install "$PWD/plugins/visual-ask"
  # Reload after updates:
  paseo plugin reload visual-ask
  ```

## Manager integration

- **`managerSummary` (`visual-ask`):** Registered via the read-only `manager.summary` RPC and available headlessly through `manager_plugin_summaries`. Reports Visual Ask connected UI subscriber count, UI connection state, and pending visual prompt queue counts by widget kind.
- **`managerActions`:** None declared in `paseo-plugin.json`. Interactive coding agents invoke the `visual_ask` tool directly during sessions.

## Overview

`visual-ask` injects `visual_ask` into interactive agent sessions and streams prompts to connected `hexu-ui` windows via plugin subscriptions (`visual_ask.watch` / `visual_ask.reply` / `visual_ask.list`).

## Supported widgets

1. **`annotator`** — Circle, arrow, box, and numbered pins on a screenshot or preview; returns normalized `[0.0..=1.0]` coordinates.
2. **`nudger`** — Draggable-edge card preview + synced token sliders (width, padding, corner radius, gap, font size, accent tint).
3. **`tradeoff`** — 2D pad with custom axes, optional anchors, crosshair puck, and normalized `{ x, y }` readout.
4. **`ab_picker`** — Swipe diff, side-by-side comparison, variant picker, zoom, and handoff to `annotator`.
5. **`sketchpad`** — Node-and-wire canvas with sticky notes, cross-outs, and undo.
6. **`priority_board`** — Drag- and keyboard-reorderable columns (`Do Now` / `Next` / `Skip` / custom).
7. **`motion_curve`** — Cubic-bezier easing graph, duration slider, presets, and reduced-motion manual scrub fallback.

## Playground

Open the Command Palette (`Ctrl+K` / `Cmd+K`) → **Visual Ask** (or **Visual Ask Playground**) in `hexu-ui` to test all seven widgets with sample data.

## Permissions and safety

- **Permissions:** All plugin RPCs and subscriptions (`visual_ask.watch`, `visual_ask.reply`, `visual_ask.list`, `manager.summary`) default to daemon-owner `daemon.manage` access.
- **Session scope and bounds:** The `visual_ask` tool is attached only to interactive sessions with tool capabilities. Requests are bounded by `timeoutMs` (5 s to 15 min) and can be cancelled by the user at any time; `manager.summary` sanitizes request and agent identifiers to prevent accidental secret leakage.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
