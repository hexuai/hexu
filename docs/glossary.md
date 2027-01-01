# Glossary

Authoritative naming and terminology for hexu, aligned with `BRAND.md` in `maci0/hexu-brand`.

## Product and binaries

| Term | Writing style | Meaning |
| --- | --- | --- |
| hexu | Lowercase plain text everywhere (including sentence start; rephrase if awkward) | The product as a whole and the user-facing app. Never write Hexu, HEXU, HexU, Hexu AI, or hexu.ai for the product. |
| `hexu` | Code | Standalone Rust CLI (`src/hexu/`) used across all backends for installs, daemon lifecycle, SSH, terminals, skills, plugins, and diagnostics. Never introduce `hexuctl` or per-backend CLI names. |
| `hexu-ui` | Code | Native Rust desktop app (`native/hexu-ui/`), plus mobile (`native/hexu-ui/mobile/`) and experimental web (`native/hexu-ui/web/`) targets. |
| `hexu-server` | Code | hexu's background host service (standalone releases distribute `hexu-server-<os>-<arch>`). Shared cross-backend helpers use `hexu-server-<job>` (for example `hexu-server-dictate`). |
| `hexud` | Code | Release 1 binary and release archive name (`hexud-<os>-<arch>`) for the bundled native `hexu-paseo` daemon. |
| `hexu-installer` | Code | Standalone native Windows GUI onboarding installer (`hexu-installer.exe`, `src/installer/`). |
| `hexu-cloud` | Code | Planned hosted service for accounts, billing, and provisioning; each hosted machine runs `hexu-server`. |
| hexu.ai | Lowercase, no `www` | Official website (`https://hexu.ai`). |

## Backends and helpers

| Term | Meaning |
| --- | --- |
| `hexu-<backend>` | A first-party backend built for hexu, starting with `hexu-paseo` (`maci0/hexu-paseo`). Third-party daemons keep their own names (`paseo`, Ghostex, OpenMausBot). |
| `hexu-<backend>-<job>` | Helper binaries for a first-party backend, such as `hexu-paseo-daemon`, `hexu-paseo-worker`, `hexu-paseo-terminal-worker`, `hexu-paseo-speech-worker`, `hexu-paseo-transcribe`, `hexu-paseo-plugin-compiler`, `libhexu-paseo-pty`, and `libhexu-paseo-sherpa`. Upstream interop flags and marker files (such as `--paseo-terminal-worker` and `paseo-terminal-worker-runtime.json`) remain unchanged. |
| `hexu start --backend <name>` | Multi-backend selection command form once multiple backends ship (Release 1 guides use `hexu start`). |
| `~/.hexu/<backend>` | Per-backend data path under `HEXU_HOME` (`~/.hexu`). For `hexu-paseo`, `~/.hexu/paseo` links to `~/.paseo` by default so upstream Paseo installations can interoperate. |
| Paseo / Standard Paseo | Separate upstream project (`getpaseo/paseo`) whose protocol and home layout the `hexu-paseo` backend implements. hexu is not the "official Paseo app". |
| TurboPaseo / TPUI / `tp` | Former names of hexu, `hexu-ui`, and `hexu`. Used only in migration notes and wire protocol names (`TP1`, `TP3`). |

## Protocol and features

| Term | Meaning |
| --- | --- |
| TP1 / TP3 | hexu binary wire protocol revisions negotiated over the v1 JSON handshake, adding Zstd/LZ4 compression, delta replay, and local Unix socket + SHM transport (`tp3.sock`). |
| Manager | Pinned workspace assistant (`plugins/manager/`) with voice commands, Inbox triage, layout control, schedules, MicroVMs, and Memory. |
| Desktop tab / Computer Use (CUA) | First-class workspace tab (`ActiveView::Cua`) backed by `plugins/cua-driver/`, streaming host or container desktops via local DMA-BUF/SHM, optional external TailRemote WebRTC, or daemon binary VNC. |
| TailRemote | Optional externally installed AGPL-3.0 remote desktop host detected by `cua-driver` via CLI shell-out (zero vendored AGPL code). |
| Hive | Multi-agent task decomposition workflow in `hexu-ui` with nested tasks, reviews, and workload estimates. |
| Agent Arena | Side-by-side prompt comparison with two contestant agents and a judge. |
| Visual Ask | Interactive native UI widget plugin (`plugins/visual-ask/`) for structured agent prompts. |
| Vibe Mode | Ambient musical view mapping agent activity to procedural grooves and a minimizable dock orb. |
| Zen Mode | Distraction-free E-ink grayscale workspace mode hiding chrome and decorative motion. |
| Stroll | Promenade ambient view showing agent status along a seafront scene. |
| Sweep | Keyboard-driven triage view for keeping, snoozing, or archiving idle workspaces. |
| `gust` / `sortie` | Distributed Rust/Zig build wrapper (`gust`) and ephemeral VM runner (`sortie`) used for development and CI. |
