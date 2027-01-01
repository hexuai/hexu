# Architecture

hexu is a multi-host coding-agent control plane and native Rust desktop application (`hexu-ui`). It separates the client interface, host lifecycle management, and agent backends so one window can drive local or remote agent servers across multiple protocols. `hexu-paseo` is the first supported backend.

Interactive diagrams live in the [architecture atlas](https://hexu.ai/architecture/) ([printable PDF](research/daemon-atlas/architecture.pdf)) and [host trace](research/daemon-atlas/hosts.html).

## System overview

```mermaid
flowchart TB
  subgraph Clients["Clients"]
    UI["hexu-ui (Desktop, Mobile, Web)"]
    CLI["hexu CLI & skills"]
  end
  subgraph Seam["Backend & Host Core"]
    Link["Backend registry & UiCommand / DaemonEvent channels"]
    Server["hexu-server / hexud (host lifecycle, limits, routing)"]
  end
  subgraph Backends["Pluggable Backends"]
    BuiltIn["hexu-paseo (built-in Porffor backend)"]
    External["External daemons (upstream Paseo, Ghostex, OpenMausBot, custom)"]
  end
  subgraph Runtime["Coding Harnesses & Execution"]
    Harnesses["Claude Code, Codex, OpenCode, Antigravity"]
    Exec["Host process, Linux cgroup v2 / bwrap, smolvm microVM, Sortie VM"]
  end

  UI --> Link
  CLI --> Server
  Link --> BuiltIn
  Link --> External
  Server --> BuiltIn
  BuiltIn --> Harnesses
  External --> Harnesses
  Harnesses --> Exec
```

## Process and host model

- **Release 1 layout:** `hexu` installs and supervises `hexud` (`hexud-<os>-<arch>`), which runs the Porffor-compiled `hexu-paseo` backend without Node.js. Start locally with `hexu start`.
- **Target multi-backend layout:** Each managed host runs one on-demand `hexu-server` (`hexu-server-<os>-<arch>`) per user and `HEXU_HOME`. `hexu-server` manages grants, schedules, Manager state, and normalized events while keeping backend worker lifetimes independent so a core restart never kills running agents or terminals. Backend selection uses `hexu start --backend <name>` (see [daemon adapters](research/daemon-adapters.md)).
- **State isolation:** Client and launcher state lives under `~/.hexu` (`HEXU_HOME`). Per-backend state lives under `~/.hexu/<backend>/`. For `hexu-paseo` and upstream Paseo interop, `~/.hexu/paseo` links to `~/.paseo` unless replaced by a standalone directory (see [shared backend home](guides/daemon.md#shared-paseo-home)).

## Multi-backend seam

UI code never builds or parses wire messages directly. All server communication crosses the `UiCommand` / `DaemonEvent` channels through the `Backend` trait in [`maci0/hexu-ui` (`src/client/backend.rs`)](https://github.com/maci0/hexu-ui/blob/main/src/client/backend.rs):

- **Scheme routing:** Each backend claims its own URL schemes; `ws://`, `wss://`, and `relay://` route to the Paseo backend today.
- **Capability gating:** Connected servers advertise features via `ServerFeatures` (`state.features()`). Unadvertised flags default to off so `hexu-ui` hides or disables unsupported controls cleanly instead of guessing by version.
- **Graceful omission:** Backends that omit files, diffs, terminals, schedules, or plugins answer unsupported commands directly via `command_error` or typed empty responses (see [backend contract](reference/backends.md#leave-features-out)).
- **Domain boundary:** Wire codecs and protocol types stay inside each backend module. See [adding a backend](cookbook/adding-a-backend.md) and [Paseo backend compatibility](reference/paseo-compatibility.md).

## Transport, TLS, and relay rules

| Path | Protocol | Scope and rules |
| --- | --- | --- |
| Local `hexu-paseo` | v1 JSON handshake upgrading to TP3 binary framing over Unix socket + shared-memory ring (`tp3.sock` / `memfd`) | Auto-selected on supported Linux/macOS hosts; replays missed updates from the daemon resume journal. |
| Remote / LAN / SSH | WebSocket (`ws://`, `wss://`) with optional TP3 frames, or persistent loopback tunnel via `hexu ssh` | `hexu ssh` delegates auth and `ProxyJump` to OpenSSH without relay pairing. |
| Mobile / external relay | Paseo Noise_NK protected relay (`relay.paseo.sh`) | Scoped strictly to Paseo backend pairing (`hexu pair --relay`). Non-Paseo traffic MUST NOT traverse `relay.paseo.sh`. |
| Hosted (`hexu-cloud`) | Direct authenticated TLS to `hexu-server` | Planned multi-tenant control plane; per-tenant identity and storage isolation. |
| Computer Use (CUA) | Local Linux DMA-BUF / POSIX SHM, optional external TailRemote WebRTC, or daemon binary VNC fallback | Local SHM is disabled for remote/SSH hosts; remote hosts switch between TailRemote and binary VNC in the Desktop tab. |

## Core components

| Component | Path / repository | Responsibility |
| --- | --- | --- |
| `hexu` CLI | [`maci0/hexu-cli`](https://github.com/maci0/hexu-cli) | Standalone Rust launcher: install, update, rollback, service management, resource limits, `hexu ssh`, `hexu term`, `hexu events`, `hexu skills`, `hexu plugin`, `hexu migrate`, `hexu doctor`. |
| `hexu-installer` | [`maci0/hexu-cli` (`installer/`)](https://github.com/maci0/hexu-cli/tree/main/installer) | Standalone native Windows GUI onboarding installer (`hexu-installer-windows-x64.exe`) with SHA-256 verification, `PATH`, Start Menu, and URL scheme registration. |
| `hexu-ui` desktop | [`maci0/hexu-ui`](https://github.com/maci0/hexu-ui) | Native Rust GUI (fastframe, egui, wgpu, libghostty-vt): workspaces, chat, diffs, split panes, Desktop/CUA tab, Manager, Hive, Arena, Vibe Mode, Zen Mode, Stroll, local telemetry, AOT plugin host. |
| `hexu-ui` mobile | [`maci0/hexu-ui` (`mobile/`)](https://github.com/maci0/hexu-ui/tree/main/mobile) | iOS (UIKit + SwiftUI) and Android (JNI Views) clients sharing `protocol.rs`. |
| `hexu-ui` web | [`maci0/hexu-ui` (`web/`)](https://github.com/maci0/hexu-ui/tree/main/web) | Experimental WebAssembly (`wasm32-unknown-unknown`) WebGL2/WebGPU browser build. |
| `hexu-server` | [`maci0/hexu-server`](https://github.com/maci0/hexu-server) | Self-extracting launcher, pinned Porffor compiler patches, static musl library build, PTY/xterm/speech/transcribe/TP3 native bridges, and release packaging. |
| `hexu-paseo` backend | [`maci0/hexu-paseo`](https://github.com/maci0/hexu-paseo) | Separate sibling repository (`../hexu-paseo` or `HEXU_PASEO_DIR`) containing the Paseo-compatible daemon, server packages, and upstream CLI test suite. |
| Bundled plugins | [`plugins/`](../plugins/) | `manager`, `cua-driver`, `sortie`, `visual-ask`, `parquet`, `subscriptions`, `alias`, `cleanup`, `daybreak`, `yolo`. |
| Skills | [`skills/`](../skills/), [`maci0/hexu-ui` (`skills/`)](https://github.com/maci0/hexu-ui/tree/main/skills) | Offline-bundled agent skills (`hexu`, `hexu-ui`, `hexu-ui-plugin`, `hexu-ui-tabbar`, `hexu-tidy`, bug triage/fix) installed via `hexu skills` or Settings. |

## Related docs

- [Glossary](glossary.md) for approved names and paths
- [`hexu-ui` backend contract](reference/backends.md) for Rust `Backend` trait rules
- [Interchangeable agent daemons](research/daemon-adapters.md) for the full multi-backend target design
- [Plugin interface](reference/plugin-interface.md) for client adapters (`hexu/plugin`, Paseo React Native, DSH) and Manager actions
- [Roadmap](roadmap.md) for the multi-repo split and upcoming backend milestones
