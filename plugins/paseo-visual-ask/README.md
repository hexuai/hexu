# Visual Ask

Interactive native visual prompts for coding agents in TurboPaseo.

## Overview

`paseo-visual-ask` injects the `visual_ask` tool into interactive agent sessions and streams prompts to connected TPUI windows over plugin subscriptions (`visual_ask.watch`, `visual_ask.reply`, `visual_ask.list`).

## Supported widgets

1. **`annotator`** — Circle, arrow, bounding box, and numbered pin callouts on a screenshot or preview, returned in normalized `[0.0..=1.0]` coordinates.
2. **`nudger`** — Direct-manipulation card preview with draggable edges and synced token sliders (width, padding, corner radius, gap, font size, accent tint).
3. **`tradeoff`** — 2D coordinate pad with customizable axes, optional anchors, crosshair puck, and normalized `{ x, y }` readout.
4. **`ab_picker`** — Swipe diff curtain, side-by-side comparison, variant picker with zoom controls, and direct handoff to `annotator`.
5. **`sketchpad`** — Interactive node-and-wire flow canvas with sticky notes, cross-out markers, and undo.
6. **`priority_board`** — Drag-to-sort and keyboard-reorderable columns (`Do Now`, `Next`, `Skip`, or custom columns).
7. **`motion_curve`** — Interactive cubic-bezier easing graph with duration slider, presets, and reduced-motion manual scrub fallback.

## Playground

Open the Command Palette (`Ctrl+K` / `Cmd+K`) and choose **Visual Ask** (or **Visual Ask Playground**) to test all seven widgets with sample data at any time.
