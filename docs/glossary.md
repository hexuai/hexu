# Glossary

Canonical TurboPaseo terminology (one term per concept). Link here when introducing a term.

## Products and runtimes

- **TPUI** — Native Rust desktop client (`native/tpui`; `fastframe`, `egui`, `wgpu`), plus experimental WebAssembly (`native/tpui/web`) and mobile (`native/tpui/mobile`) targets.
- **`tp`** — Standalone Rust CLI (`src/tp`) for installing, updating, migrating, configuring, and supervising daemons, plus `tp doctor`, `tp ssh`, `tp term`, and `tp events`.
- **`paseo-tp`** — Experimental Paseo daemon and CLI ahead-of-time compiled with Porffor (no Node.js).
- **Standard Paseo** — Upstream Node.js Paseo daemon/CLI (`getpaseo/paseo`); TPUI connects without migration.
- **Porffor** — Ahead-of-time JS/TS-to-native compiler building `paseo-tp` (`porffor-revision` + `patches/porffor/`).

## Transport and rendering

- **Backend** — Rust `Backend` in `native/tpui/src/client/` translating between TPUI's `UiCommand`/`DaemonEvent` seam and a server protocol. Paseo is the sole built-in backend ([backends.md](reference/backends.md)).
- **TP3 / TP1** — Version-negotiated binary WebSocket wire protocols (TP3 current, TP1 legacy) using interned, delta-encoded, Zstd/LZ4-compressed super-frames ([wire-protocol.md](subsystems/wire-protocol.md)).
- **Retained pane** — GPU-cached panel or list row in `native/tpui/src/pane.rs` that skips layout/tessellation/upload until inputs or invalidation signals change ([retained-panes.md](subsystems/retained-panes.md)).

## Features and plugins

- **Manager** — Pinned assistant plugin (`plugins/manager`) controlling workspaces, agents, schedules, resources, and live TPUI via chat or voice.
- **Hive** (internal module: `spydr`) — Multi-agent task tree splitting work across workers with run tracking and approvals ([tpui.md](guides/tpui.md#hive)).
- **Sweep** — Triage view for reviewing idle workspaces with undoable Keep/Snooze actions ([tpui.md](guides/tpui.md#sweep)).
- **Sortie** — VM runner and plugin (`plugins/sortie`) for isolated VM sessions and offloading heavy builds/benchmarks.
- **Visual Ask** — Bundled plugin (`plugins/visual-ask`) exposing `visual_ask` for native interactive TPUI widgets returning JSON.
- **Plugin action** — Typed capability (`read` or `change`) offered by a compiled TPUI plugin to Manager via `manager_plugin_actions` ([plugin-interface.md](reference/plugin-interface.md#actions)).
- **Plugin summary** — Read-only, sanitized, untrusted JSON snapshot (`manager.summary` RPC or fallback) for `manager_plugin_summaries` ([plugin-summaries.md](reference/plugin-summaries.md)).

## Modes and research

- **Vibe mode** — Ambient audio/visual view giving each agent a groove, minimizable to a dock orb ([tpui.md](guides/tpui.md#vibe-mode)).
- **Zen mode** — Distraction-free E-ink grayscale presentation hiding decorative motion and update notices ([tpui.md](guides/tpui.md#appearance-and-motion)).
- **Vellum** — Research track on local-first shared state, history retention, and sync architectures ([vellum/README.md](research/vellum/README.md)).
