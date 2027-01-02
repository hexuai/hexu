# Visual Ask

Interactive native visual prompts for coding agents in hexu.

![Visual Ask with two numbered pins and notes on a Cleanup screenshot](assets/screenshot-annotation.png)

## Overview

`visual-ask` injects `visual_ask` into interactive agent sessions and streams prompts to connected hexu windows via plugin subscriptions (`visual_ask.watch`/`visual_ask.reply`/`visual_ask.list`).

## Supported widgets

1. **`annotator`** - Circle/arrow/box/numbered pins on screenshot/preview; returns normalized `[0.0..=1.0]` coords.
2. **`nudger`** - Draggable-edge card preview + synced token sliders (width/padding/corner radius/gap/font size/accent tint).
3. **`tradeoff`** - 2D pad with custom axes, optional anchors, crosshair puck, normalized `{ x, y }` readout.
4. **`ab_picker`** - Swipe diff, side-by-side, variant picker, zoom, handoff to `annotator`.
5. **`sketchpad`** - Node-and-wire canvas with sticky notes, cross-outs, undo.
6. **`priority_board`** - Drag/keyboard-reorderable columns (`Do Now`/`Next`/`Skip`/custom).
7. **`motion_curve`** - Cubic-bezier easing graph, duration slider, presets, reduced-motion manual scrub fallback.

## Playground

Command Palette (`Ctrl+K`/`Cmd+K`) → **Visual Ask** (or **Visual Ask Playground**) tests all 7 widgets with sample data.
