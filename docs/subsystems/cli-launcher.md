# `tp` CLI launcher

Standalone Rust CLI for installing, updating, migrating, and supervising TurboPaseo. User command guide: [guides/daemon.md](../guides/daemon.md).

## Codebase layout

| Path | Owns |
| --- | --- |
| [src/tp/src/main.rs](../../src/tp/src/main.rs), `src/tp/src/` | Shipped Rust `tp` binary (`cargo build --release --locked`, `make tp`) |
| `src/tp/src/commands.json`, `settings.json` | Schema metadata (`tp help`, `tp schema`) and launcher settings |
| [tp/VERSION](../../tp/VERSION) | Version source for standalone `tp-v*` releases (`1.0.0`+) |
| `tp/` (`index.ts`, `*.ts`, `*.test.ts`) | TS reference implementation and tests (`tp/updates.ts` shared with `site/build.ts`) |
| `scripts/tp-check.py` | End-to-end CLI smoke check (`make tp-check`) |

## Responsibilities

- **Install/updates (`install.rs`, `updates.rs`, `versions.rs`):** SHA-256 verification, 4-version rollback store, independent `tp-v*`/`tpui-v*`/`v*-tp-*` resolution ([releases.md](../releases/releases.md#how-clients-resolve-updates)).
- **Existing-home protection (`plugins.rs`, `migrate.rs`):** leaves unmigrated Standard Paseo homes untouched until `tp migrate` or `tp plugins sync`.
- **Lifecycle/services (`daemon.rs`, `service.rs`, `status.rs`):** `start`/`reload`/`restart`/`stop`, OS user services (`systemd`, LaunchAgent, Windows Scheduled Task), resource limits, `/api/health` diagnostics.
- **Remote/scriptable (`ssh.rs`, `term.rs`, `events.rs`, `ws.rs`):** SSH/WS/Unix-socket terminals (`tp term`) and NDJSON streams (`tp events`); stores terminal state `0600` in `<PASEO_HOME>/tp-term-state.json`.
- **Portable releases:** builds without host-CPU tuning (`opt-level = "z"`, `lto = "fat"`, `panic = "abort"`, keeping symbols for crash reports).
