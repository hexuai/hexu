# TurboPaseo architecture

System map of TurboPaseo's client, CLI launcher, native daemon, wire protocol, and plugins. Read before cross-cutting changes; see [subsystems/](subsystems/README.md) and [reference/](README.md#architecture-subsystems-and-references) for component contracts.

Follow the [interactive flows](https://maci0.github.io/turbopaseo/architecture/) for the [proposed shared core](research/daemon-adapters.md). The [Hexu CLI](reference/hexu-cli.md) and TPUI currently select adapters independently.

## System overview

Paseo mobile and TPUI can share a daemon. Each client chooses its own transport.

```mermaid
flowchart LR
  TPUI["TPUI desktop / web / mobile\n(native/tpui)"]
  TP["tp CLI launcher\n(src/tp)"]
  Daemon["paseo-tp native daemon\nor Standard Paseo\n(paseo/ + patches/porffor/)"]
  Plugins["Bundled & external plugins\n(plugins/, scripts/plugin-host/)"]

  App["Paseo iOS / Android"] -->|JSON over WebSocket or relay| Daemon
  Skills["Hexu skills"] --> CLI["Development CLI · bin/hexu"] --> API["Read-only dispatcher"]
  API -->|Paseo SDK| Daemon
  API --> Readers["Ghostex CLI / OpenMausBot SQLite"]
  TPUI -->|desktop readers| Readers
  TPUI -- "UiCommand / DaemonEvent\n(JSON WS or TP1/TP3 binary)" --> Daemon
  TP -- "lifecycle, service, config,\nWS term/events" --> Daemon
  TP -- "installs / updates" --> TPUI
  Daemon -- "server RPC + events" --> Plugins
  TPUI -- "compiled client .so / summaries" --> Plugins
```

- **TPUI (`native/tpui`):** native Rust desktop UI (`fastframe`, `egui`, `wgpu`; no Electron/WebView) connecting to Standard Paseo or `paseo-tp`, plus experimental [WebAssembly](../native/tpui/web/README.md) and [mobile](../native/tpui/mobile/README.md) targets.
- **`tp` CLI (`src/tp`, reference/tests in `tp/`):** standalone Rust CLI for installs, updates, config, migration, daemon/service supervision, `tp doctor`, `tp ssh`, `tp term`, and `tp events` ([cli-launcher.md](subsystems/cli-launcher.md)).
- **`paseo-tp` daemon (`paseo/`, `patches/porffor/`, `native/single/`):** experimental Porffor-compiled Paseo daemon running without Node.js, with native PTY, xterm, SQLite, and speech workers ([porffor-runtime.md](subsystems/porffor-runtime.md)).

## Process and wire boundaries

- **Client seam:** UI code (`native/tpui/src/state`, `native/tpui/src/ui`) communicates with servers strictly via `UiCommand`/`DaemonEvent` through `native/tpui/src/client/`. `Backend` ([reference/backends.md](reference/backends.md)) isolates transport/protocol; Paseo is the built-in backend.
- **Wire protocol:** Standard Paseo uses JSON WebSockets (`ws://`/`wss://`/`relay://`). Compatible daemons negotiate binary **TP3** (or legacy **TP1**) across Rust (`native/tpui/src/turbopaseo.rs`), C N-API (`native/tp3-napi/tp3_native.c`), and TypeScript (`paseo/packages/protocol/src/turbopaseo*.ts`) ([wire-protocol.md](subsystems/wire-protocol.md)).
- **Version compatibility:** older/newer daemons connect; gate features on `state.features()`, default new reply fields, and add `#[serde(other)]` to new tagged enums ([daemon-and-storage.md](guidelines/daemon-and-storage.md)).
- **Storage boundary:** TPUI writes private state atomically (`0600`) via `session::write_private` and opens daemon/other-agent SQLite DBs and transcripts read-only.

## TPUI rendering and threading

Targets 1 ms p50/p95 UI-thread whole-frame time (input through layout, tessellation, upload, submit):

- **Retained GPU panes (`native/tpui/src/pane.rs`):** cache panel/row geometry on the GPU and repaint only on changed inputs or explicit invalidation signals ([retained-panes.md](subsystems/retained-panes.md)).
- **Off-thread work:** I/O, parsing, diffs, syntax highlighting, image decoding, and speech run on event-driven background threads (no polling, no UI-thread waits on I/O locks).
- **Event-driven repaints:** `request_repaint_after` schedules deadlines; `request_repaint` runs only while visible motion is active.

## Plugins and Manager

- [Paseo mobile compatibility](reference/plugin-interface.md#paseo-mobile-compatibility) covers the stock app and JavaScript catalog.
- **Daemon plugins (`plugins/`):** server plugins run on the daemon; under `paseo-tp`, external server plugins compile natively via `plugin-runtime/` ([porffor-port.md](guides/porffor-port.md#external-plugins-without-nodejs)).
- **Compiled UI plugins (`scripts/plugin-host/`, `native/tpui/src/plugin_aot.rs`):** compile `tpui/plugin`, `@getpaseo/plugin/client`, or DeepSeek Harness `./client` entrypoints into native shared libraries with synchronous JSON runs ([plugin-interface.md](reference/plugin-interface.md)).
- **Manager (`plugins/manager/`):** owns its [server-scoped store](reference/manager-memory.md#manager-storage) and controls workspaces, agents, schedules, resources, and plugins via read-only [plugin summaries](reference/plugin-summaries.md) and dynamic [plugin actions](reference/plugin-interface.md#actions).

## Where new behavior goes

| Change | Owning location |
| --- | --- |
| Desktop UI widget, layout, theme, page | `native/tpui/src/ui/`, `native/tpui/src/state/` ([tpui-ui.md](guidelines/tpui-ui.md)) |
| Server transport or non-Paseo backend | `native/tpui/src/client/` ([backends.md](reference/backends.md)) |
| TP1/TP3 wire message or compression | `native/tpui/src/turbopaseo.rs`, `native/tp3-napi/tp3_native.c`, `paseo/packages/protocol/src/turbopaseo*.ts` ([updating-wire-protocol.md](cookbook/updating-wire-protocol.md)) |
| `tp` CLI command, service, migration | `src/tp/src/` (and shared TS specs/tests in `tp/`) |
| Porffor compiler/runtime patch | `patches/porffor/`, [porffor-patches.md](guides/porffor-patches.md) |
| Bundled or example plugin | `plugins/<name>/`, `examples/plugins/` ([plugin-interface.md](reference/plugin-interface.md)) |
| Static website and tour | `site/` (`index.html`, `tour.ts`, `scenes.ts`, `build.ts`) |
| Docs or guidelines | Owning tier per [docs/AGENTS.md](AGENTS.md#tier-taxonomy-one-home-per-fact) |
