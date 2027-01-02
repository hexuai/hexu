# Glossary

Authoritative naming and terminology for hexu, aligned with `BRAND.md` in `hexuai/hexu-brand`.

## Product and binaries

| Term | Writing style | Meaning |
| --- | --- | --- |
| hexu | Lowercase plain text everywhere (including sentence start; rephrase if awkward) | The product as a whole and the user-facing app. Never write Hexu, HEXU, HexU, Hexu AI, or hexu.ai for the product. |
| `hexu` | Code | Standalone Rust CLI (`hexuai/hexu-cli`) used across all backends for installs, daemon lifecycle, SSH, terminals, skills, plugins, and diagnostics. Never introduce `hexuctl` or per-backend CLI names. |
| `hexu-ui` | Code | Native Rust app in `hexuai/hexu-ui` with desktop, experimental web (`web/`), and shared code linked by the separate Android and iOS repositories. |
| `hexu-server` | Code | Standalone Tokio gateway, warm-handover controller, native WASM plugin host, and backend supervisor. The self-extracting asset is `hexu-server-<os>-<arch>` (with `.exe` on Windows). `hexu-server-v*` versions the gateway bundle independently of its backend. |
| `hexud` | Code | Legacy binary and asset name (`hexud-<os>-<arch>`) retained for compatibility with older installs. |
| `hexu-installer` | Code | Standalone native GUI onboarding installer (`installer/` in `hexuai/hexu`), published in `hexu-packages-v*` as `hexu-installer-windows-x64.exe` (Windows x64) and `hexu-installer-linux-x64` (3.7 MB static musl Linux x64 binary with Wayland/X11 GUI and headless fallback). |
| `hexu-core` | Code | Shared Rust crates workspace (`hexuai/hexu-core`) owning protocol, auth, events, domain, and plugin/backend/storage/update contracts. |
| `hexu-cloud` | Code | Planned managed hosting. See [where agents run](user/hosting.md). |
| hexu.ai | Lowercase, no `www` | Official website (`https://hexu.ai`). |

## Backends and helpers

| Term | Meaning |
| --- | --- |
| `hexu-<backend>` | A first-party backend built for hexu. `hexu-paseo` is the first implementation, based on the `0.23.3-hexu` fork. External daemons retain their own names. |
| `hexu-<backend>-<job>` | Helper binaries for a first-party backend, such as `hexu-paseo-daemon`, `hexu-paseo-worker`, `hexu-paseo-terminal-worker`, `hexu-paseo-speech-worker`, `hexu-paseo-transcribe`, `hexu-paseo-plugin-compiler`, `libhexu-paseo-pty`, and `libhexu-paseo-sherpa`. Upstream interop flags and marker files (such as `--paseo-terminal-worker` and `paseo-terminal-worker-runtime.json`) remain unchanged. |
| `Backend` | In `hexu-server`, the trait that abstracts managed process lifecycle and the private endpoint. In `hexu-ui`, the separate trait for client command and event adapters. See [the two boundaries](https://github.com/hexuai/hexu-server/blob/main/docs/architecture.md#v10-transparent-forwarding). |
| `PaseoBackend` | The 1.0 server implementation of `Backend`. It starts and supervises the sibling `hexu-paseo` executable. |
| `~/.hexu/server/<backend>` | Per-backend data path under `HEXU_HOME` (`~/.hexu`). For `hexu-paseo`, `~/.hexu/server/paseo` and `~/.paseo` are one folder by default, so upstream Paseo sees the same data. |
| Paseo / Standard Paseo | Separate upstream project (`getpaseo/paseo`). The `hexu-paseo` backend implements its protocol and home layout. |
| TurboPaseo / TPUI / `tp` | Former names of hexu, `hexu-ui`, and `hexu`. See [migration](guides/daemon.md#migrate-from-turbopaseo). |

## Protocol and features

| Term | Meaning |
| --- | --- |
| TP1 / TP3 | hexu binary wire protocol revisions negotiated over the v1 JSON handshake, adding Zstd/LZ4 compression, delta replay, and local Unix socket + SHM transport (`tp3.sock`). |
| Warm handover | Two-phase server upgrade/restart (`hexu-server daemon handover`) that warms a standby gateway in the background, verifies readiness, transfers the listening socket on Unix via `SCM_RIGHTS` (or rebinds on Windows), and signals established WebSocket clients to reconnect cleanly. |
| Plugin Shop | Community plugin registry ([`hexuai/hexu-plugins`](https://github.com/hexuai/hexu-plugins), browseable at [hexu.ai/plugins](https://hexu.ai/plugins/)) distributing SHA-pinned, screenshot-verified, security-audited plugins across 5 WASM languages (Rust, Go/TinyGo, Zig, C, AssemblyScript) and TypeScript. |
| Connectors | First-class MCP integrations in `hexu-ui` (**Settings > Connectors** and Onboarding Wizard) with 15 curated presets plus custom remote/stdio servers, lazy-on-demand startup, read-only defaults, and zero-plaintext `SecretRef` storage. |
| Agent Profiler | Zero-cost lazy timing profiler and interactive GPU Flamegraph/Waterfall in the Activity Inspector **Profile** tab (`hexu-ui`), computing spans purely on demand from in-memory timeline rows. |
| `hexu.ui.elements@1` | Reusable UI element and scientific visualization library (`LinePlot`, `ScatterPlot`, `BarChart`, `Histogram`, `Heatmap`, `MetricCard`, `DataTable`, and structural widgets) shared across Plugin AOT, Visual Ask, and native views. |
| Autoresearch | Bundled scientific experiment dashboard plugin (`plugins/autoresearch/`) tracking benchmark baselines, hypotheses, Pareto tradeoffs, and experiment ledgers using `hexu.ui.elements@1`. |
| Manager | Pinned workspace assistant (`plugins/manager/`) with voice commands, Inbox triage, layout control, schedules, MicroVMs, and Memory. |
| Desktop tab / Computer Use (CUA) | First-class workspace tab (`ActiveView::Cua`) backed by `plugins/cua-driver/`, streaming host or container desktops via local DMA-BUF/SHM, optional external TailRemote WebRTC, or daemon binary VNC. |
| TailRemote | Optional externally installed AGPL-3.0 remote desktop host detected by `cua-driver` via CLI shell-out (zero vendored AGPL code). |
| Hive | Multi-agent task decomposition workflow in `hexu-ui` with per-workspace concurrent instances (plus Host Hive for legacy runs), nested tasks, reviews, and workload estimates. |
| Agent Arena | Per-workspace side-by-side prompt comparison with two contestant agents, a judge, and shared Blind Compare ratings. |
| Tasks Kanban | Unified native Kanban board in `hexu-ui` switching between Agents and workspace Work cards (`plugins/kanban/`). |
| Visual Ask | Interactive native UI widget plugin (`plugins/visual-ask/`) for structured agent prompts, including `chart` scientific visualizations. |
| Vibe Mode | Ambient musical view mapping agent activity to procedural grooves and a minimizable dock orb. |
| Zen Mode | Distraction-free E-ink grayscale workspace mode hiding chrome and decorative motion. |
| Agent Office | Live ambient workspace view showing running, waiting, finished, and idle agents with direct jump-to-chat navigation. |
| Sweep | Keyboard-driven triage view for keeping, snoozing, or archiving idle workspaces. |
| `gust` / `sortie` | Distributed Rust/Zig build wrapper (`gust`) and ephemeral VM runner (`sortie`) used for development and CI. |
