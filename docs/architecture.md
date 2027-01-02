# Architecture

hexu connects desktop, mobile, web, and CLI clients to coding agents on local and remote hosts. In 1.0, a managed host exposes one `hexu-server` gateway. The gateway runs independently of its first backend, `hexu-paseo`.

Explore the [architecture atlas](https://hexu.ai/architecture/) and [interactive host trace](https://hexu.ai/architecture/hosts.html).

## Managed host

```mermaid
flowchart LR
    UI["hexu-ui (desktop and browser)"]
    Mobile["Hexu for Android and iOS"]
    CLI["hexu CLI"]
    Installer["GUI installers (Linux musl and Windows)"]
    Relay["relay.paseo.sh"]
    subgraph Host["Managed host"]
        Launcher["Self-extracting launcher"]
        Gateway["hexu-server (Tokio gateway)"]
        Backend["Backend trait"]
        Paseo["hexu-paseo backend (supervisor and worker)"]
        PaseoCli["hexu-paseo (sibling CLI)"]
        Future["Additional backends (future)"]
        Workers["Backend workers and plugins"]
        Recorder["Parquet plugin (opt-in)"]
        Writer["hexu-parquet (Rust writer)"]
        Launcher -->|Unpacks and invokes| Gateway
        Gateway -->|Other commands| PaseoCli
        Gateway <-->|Private loopback TCP in daemon mode| Paseo
        Gateway -->|Daemon mode| Backend
        Backend -->|PaseoBackend| Paseo
        Backend -.-> Future
        Paseo --> Workers
        Paseo -->|Events| Recorder
        Recorder -->|NDJSON| Writer
    end
    UI <-->|Loopback TCP transport| Gateway
    UI <-->|Local fast path or configured external listener| Paseo
    UI <-->|Paired relay| Relay
    Mobile <-->|Reachable WebSocket| Gateway
    Mobile <-->|Paired relay| Relay
    Relay <-->|Paseo protected stream| Paseo
    CLI -->|Installs and starts| Launcher
    CLI <-->|Host operations| Gateway
    Installer -->|Installs| Launcher
```

1. The self-extracting launcher unpacks the release bundle once per bundled payload. The bundle contains the Tokio gateway, the sibling `hexu-paseo` executable and its helpers, and the bundled plugins.
2. The unpacked `hexu-server` invokes the sibling `hexu-paseo` CLI for operations outside foreground daemon mode. Under `hexu-server daemon run`, `PaseoBackend` starts the sibling `hexu-paseo-daemon` supervisor, which owns the worker.
3. The Tokio gateway binds the client-facing TCP listener at `127.0.0.1:6767` or a configured loopback address. It forwards bytes in both directions to a private ephemeral loopback port opened by the backend worker. Tokio sets `TCP_NODELAY` on both legs and copies directly with one 64 KiB buffer per direction. On Unix, `SIGHUP` requests backend reload and `SIGTERM` or `SIGINT` initiates graceful shutdown through the backend.
4. During `hexu restart` or `hexu update --apply`, `hexu-server daemon handover` warms a replacement gateway in the background, verifies readiness, and transfers the listening socket on Unix via `SCM_RIGHTS` (or rebinds on Windows). Warm-up failures roll back without interrupting live traffic. On cutover, established WebSocket sessions receive a `daemon_handover` notice and close `1012` so `hexu-ui` reconnects immediately to the replacement gateway. See [`hexu-server` architecture](https://github.com/hexuai/hexu-server/blob/main/docs/architecture.md#warm-handover-updates) for the state machine and limits.
5. The backend owns the local Unix socket / shared-memory fast path, non-loopback listeners, and configured Unix or named-pipe listeners. It also handles protocol negotiation, device admission, grants, schedules, plugins, and agent sessions.

Client and launcher state lives under `HEXU_HOME` (default `~/.hexu`). The managed Paseo backend uses `~/.hexu/server/paseo`, one folder with `~/.paseo`. See [shared Paseo home](guides/daemon.md#shared-paseo-home) for overrides and coexistence.

## Paseo protocol and pairing in 1.0

`hexu-paseo` owns the existing end-to-end handshake and encryption, preserves the daemon identity in `~/.paseo/daemon-keypair.json` and `server-id`, and connects to `relay.paseo.sh` for paired clients. The gateway transparently forwards the wire protocol. Existing `hexu-ui` and upstream Paseo UI clients keep their wire format, device admission, and paired identity. See [Paseo compatibility](reference/paseo-compatibility.md).

## Event recording in 1.0

The bundled [Parquet recorder](../plugins/parquet/README.md) is off by default. When enabled, the plugin subscribes to the backend's events and writes backend-agnostic NDJSON to the `hexu-parquet` CLI on stdin. The Rust writer lives in [`plugins/parquet/writer/`](../plugins/parquet/writer/) and can ingest records from other backends too. The [1.1+ plan](roadmap.md#hexu-11-gateway-evolution) moves recording to a built-in sink on a shared event bus.

## Two backend boundaries

| Boundary | Owner | Contract |
| --- | --- | --- |
| Process backend | [`hexuai/hexu-server`](https://github.com/hexuai/hexu-server) | Its Rust `Backend` trait encapsulates child lifecycle and the private endpoint. `PaseoBackend` is the 1.0 implementation. Additional implementations can keep the same client-facing protocol and launcher entry points, leaving the CLI, UI, and installer unchanged. |
| Client adapter | [`hexuai/hexu-ui`](https://github.com/hexuai/hexu-ui) | Its separate `Backend` trait in [`src/client/backend.rs`](https://github.com/hexuai/hexu-ui/blob/main/src/client/backend.rs) selects a client adapter by address. The UI sends `UiCommand` and receives `DaemonEvent`. The adapter negotiates transport and `ServerFeatures`. |

Shared Rust contracts across clients, servers, and plugins live in [`hexuai/hexu-core`](https://github.com/hexuai/hexu-core) (protocol, auth, events, domain, config, origin, network, and plugin/backend/history/memory/storage/update/usage APIs).

Upstream Paseo and external adapters can connect independently of the managed gateway. See the [client backend contract](reference/backends.md), [Paseo compatibility](reference/paseo-compatibility.md), and [backend recipe](cookbook/adding-a-backend.md).

## Client transports

| Path | Protocol and scope |
| --- | --- |
| Managed loopback connection | Clients connect to the gateway over TCP. The gateway forwards the backend's WebSocket traffic and negotiated TP3 frames as bytes. |
| Local fast path | Compatible local clients can negotiate TP3 over the backend's `tp3.sock` Unix socket and shared-memory ring. They reach the backend directly. See [Paseo compatibility](reference/paseo-compatibility.md) for negotiation and resume. |
| Remote / LAN / SSH | The backend owns configured non-loopback listeners. [`hexu ssh`](guides/daemon.md#connect-over-ssh-hexu-ssh) can tunnel to the loopback listener through OpenSSH using existing credentials and `ProxyJump`. |
| Mobile / external relay | Paseo pairing can use its protected relay, `relay.paseo.sh`. The relay is scoped to the Paseo protocol and device pairing. |
| Computer Use | `cua-driver` uses Linux DMA-BUF / POSIX shared memory for local sessions. Remote or SSH hosts use TailRemote if available or binary VNC. |

## Repositories and release ownership

| Repository | Ownership | Releases |
| --- | --- | --- |
| [`hexuai/hexu`](https://github.com/hexuai/hexu) | Umbrella documentation, [bundled plugins](../plugins/), [skills](../skills/), [examples](../examples/plugins/), native Linux (static musl) and Windows GUI installers (`installer/`), and unified desktop packaging (`packaging/`). | `hexu-packages-v*` |
| [`hexuai/hexu-cli`](https://github.com/hexuai/hexu-cli) | Rust `hexu` CLI and `install.sh`. Installs and updates components, manages services and limits, connects hosts, validates plugin manifests, and exposes automation commands. | `hexu-v*` |
| [`hexuai/hexu-ui`](https://github.com/hexuai/hexu-ui) | Native Rust desktop app (`hexu.ui.elements@1`, Connectors, Agent Profiler, Workspace Hive & Arena, unified Tasks Kanban, adaptive prefetch), experimental browser build, shared code for [separate Android and iOS apps](user/mobile.md), pinned `deps/ghostty/`, and self-contained `skills/`. | `hexu-ui-v*` |
| [`hexuai/hexu-server`](https://github.com/hexuai/hexu-server) | Standalone Tokio forwarding gateway, warm-handover control plane, native WASM plugin host, process `Backend` trait, self-extracting launcher, Porffor build inputs, and release packaging. | `hexu-server-v*` |
| [`hexuai/hexu-core`](https://github.com/hexuai/hexu-core) | Shared Rust crates and contracts across clients, servers, and plugin APIs. | Workspace crates |
| [`hexuai/hexu-paseo`](https://github.com/hexuai/hexu-paseo/tree/0.23.3-hexu) | Paseo backend fork, its protocol and server packages. The server release bundles the sibling build and its [helpers](glossary.md#backends-and-helpers). | Backend revision `0.23.3-hexu`, independent of the gateway version |
| [`hexuai/hexu-plugins`](https://github.com/hexuai/hexu-plugins) | Community Plugin Shop: SHA-pinned, screenshot-verified, security-audited plugins across 5 WASM languages (Rust, Go/TinyGo, Zig, C, AssemblyScript) and TypeScript. | Published registry |
| [`hexuai/hexu.ai`](https://github.com/hexuai/hexu.ai) | Product website, `/plugins/` showcase, and published copy of the architecture atlas. | Website deploys separately |

The gateway tag identifies the release bundle. The bundled backend version comes from its own build. See [release tracks](releases/releases.md) and [development](development.md) for the build and publishing entry points.

## Related docs

- [Glossary](glossary.md) for naming and paths
- [Documentation standard](documentation-standard.md) for writing and verifying docs
- [Plugin interface](reference/plugin-interface.md) for client adapters and Manager actions
- [Interchangeable agent daemons](research/daemon-adapters.md) for proposals beyond the 1.0 process boundary
- [Roadmap](roadmap.md#hexu-11-gateway-evolution) for planned gateway protocol termination, backend routing, and built-in services
