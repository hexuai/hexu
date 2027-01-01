# Subsystems

Per-subsystem architectural references complementing [architecture.md](../architecture.md).

## Core subsystems

| Page | Owns | Primary code |
| --- | --- | --- |
| [wire-protocol.md](wire-protocol.md) | TP1/TP3 binary protocol, compression, 3-way parity, fixture checks | `native/tpui/src/turbopaseo.rs`, `native/tp3-napi/tp3_native.c`, `paseo/packages/protocol/` |
| [retained-panes.md](retained-panes.md) | Retained GPU panel/row caching, invalidation signals, whole-pixel rules | `native/tpui/src/pane.rs` |
| [cli-launcher.md](cli-launcher.md) | Rust `tp` CLI architecture, lifecycle, services, migration, update selection | `src/tp/src/`, `tp/` |
| [porffor-runtime.md](porffor-runtime.md) | Ahead-of-time `paseo-tp` runtime, supervisor/worker split, FFI shims, static libs | `patches/porffor/`, `native/single/`, `native/pty/`, `native/xterm/`, `native/static/` |

## Interface contracts (`docs/reference/`)

| Page | Owns | Primary code |
| --- | --- | --- |
| [backends.md](../reference/backends.md) | TPUI `Backend` trait, `UiCommand`/`DaemonEvent` boundary, omittable features, Paseo coupling | `native/tpui/src/client/` |
| [plugin-interface.md](../reference/plugin-interface.md) | Compiled TPUI plugin runtime, adapters (`tpui`, Paseo, DSH), Manager actions | `scripts/plugin-host/`, `native/tpui/src/plugin_aot.rs` |
| [plugin-summaries.md](../reference/plugin-summaries.md) | Read-only `manager.summary` contract, fallbacks, timeouts, redaction | `plugins/manager/` |
| [manager-website-parity.md](../reference/manager-website-parity.md) | Manager action coverage and exclusions vs website features | `plugins/manager/` |
