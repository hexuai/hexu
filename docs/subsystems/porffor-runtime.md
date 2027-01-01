# Porffor native daemon (`paseo-tp`)

Ahead-of-time native compilation of `paseo/` via Porffor (no Node.js). Build/test targets: [porffor-port.md](../guides/porffor-port.md); active patches: [porffor-patches.md](../guides/porffor-patches.md).

## Components

| Path | Role |
| --- | --- |
| `paseo/` (submodule) | Paseo fork (`maci0/paseo`, branch `0.23.2-tp`): CLI, server, protocol, web UI |
| [porffor-revision](../../porffor-revision), `patches/porffor/` | Pinned Porffor commit and compiler/runtime patches applied into `.scratch/porffor/` |
| `patches/porffor-node-modules/` | Dependency patches for `paseo/` under Porffor |
| [native/single/Cargo.toml](../../native/single/Cargo.toml) | Rust self-extracting launcher for standalone `paseo-tp` |
| `native/pty/pty.c` | Native PTY helper for terminal workers |
| [native/xterm/README.md](../../native/xterm/README.md) | Source-built xterm.js (`headless`, `serialize`, `unicode-graphemes`) |
| `native/sherpa/`, `native/transcribe/` | Native speech IPC shims (`sherpa-onnx`) and transcription worker |
| `native/static/` | Pinned Zig + musl static C libraries (`sources.sha256`, `scripts/static-libs.sh`) |

## Process split

`make daemon` builds a supervisor plus replaceable workers:
- **Supervisor (`porffor-supervisor`):** owns memory/CPU/disk limits; `tp reload` swaps the worker while keeping limits, active turns, and terminals alive.
- **Daemon worker (`porffor-worker`):** runs HTTP/WS server, SQLite store, `porffor-terminal-worker`, and optional `porffor-speech-worker`.
- **Plugin runtime (`porffor-plugin-runtime`):** bundles Porffor, `esbuild`, and plugin SDK to compile external server plugins natively (`clang` required; cached in `<PASEO_HOME>/native-plugins`).

## Parity invariants

- `paseo/` MUST keep building and running under Node.js (`make paseo-check`).
- Shipped `paseo-tp` binaries MUST NOT fall back to Node.js or stub behavior.
- `scripts/porffor-replay.py` and `scripts/upstream-paseo-tests.ts` verify parity against Node.
