# Roadmap

Active and planned milestones across `hexu-ui`, Computer Use, multi-backend support, and repository architecture. Shipped features are documented in [User guides](README.md#user-guides).

## Desktop UI (`hexu-ui`)

### Text input spellcheck and autocorrect

- **Squiggly red underlines:** Underline misspelled prose words in composers and multi-line inputs using `Palette` danger/error tokens, excluding fenced code blocks, inline code spans, URLs, file paths, `@mentions`, and `/slash` commands.
- **Right-click correction menu:** Native context menu showing top spelling suggestions (preserving undo history and caret/selection state), **Add to dictionary**, **Ignore**, and Cut/Copy/Paste.
- **Optional autocorrect and custom dictionary:** Settings toggle for spellcheck and automatic typo correction, with user dictionary stored atomically via `session::write_private` (`0600`).
- **Hot-path invariants:** Load dictionaries and compute suggestions off the UI thread (zero file I/O between keystroke and frame; within the 1 ms UI-thread frame budget), cache tokenized checks by text revision, and support Linux (Wayland/X11), macOS, and Windows.

## Computer Use and remote desktop

### Clean-room native WebRTC CUA streamer

- **Permissively licensed native transport in `cua-driver`:** Build a lightweight, MIT/Apache (zero AGPL dependency) hardware-encoded HEVC/H.264 WebRTC streamer inside `cua-driver` that integrates directly into the `hexu-ui` Desktop (`ActiveView::Cua`) tab alongside optional external TailRemote and daemon binary VNC fallback.
- **Full desktop coverage:** Reuse `cua-driver` capture and input pipelines across Linux (both X11 and Wayland), macOS, and Windows, closing the Wayland-only Linux gap for high-FPS remote hosts.
- **Low-latency P2P with automatic fallback:** Negotiate direct P2P WebRTC media (ICE/DTLS/SRTP) over LAN, Tailscale, or WireGuard when UDP is reachable, falling back transparently to binary VNC over the daemon WebSocket on SSH, relay, or TCP-only links.
- **Virtual displays and lock-screen control:** Support headless virtual display creation, dynamic resolution matching to the Desktop tab viewport, and optional remote unlock workflows without third-party host installers.

## Multi-backend control plane

See [Interchangeable agent daemons](research/daemon-adapters.md) for the full design.

- **Symmetric `hexu switch`:** Offer one reversible, preflight-checked backend switch workflow in both `hexu` CLI and `hexu-ui` (read-only schema check, active agent/terminal confirmation, journaled service handoff, and automatic rollback on health-check failure).
- **Standalone `hexu-server` host core:** Separate host lifecycle, grants, schedules, Manager state, and normalized event recording from backend worker lifetimes so core restarts never interrupt running agents or terminals.
- **Backend selection (`hexu start --backend <name>`):** Manage first-party (`hexu-paseo`) and external (`paseo`, Ghostex, OpenMausBot, custom RPC) backends through one CLI with isolated state under `~/.hexu/<backend>`.
- **Typed domain layer and concurrent hosts:** Migrate remaining JSON replies in `answers.rs` into backend-independent domain types and allow one `hexu-ui` window to subscribe to multiple hosts simultaneously.

## Multi-repo split

Split the monorepo into focused repositories with preserved git history, independent release tracks, and standalone offline `cargo test --locked`:

| Repository | Scope |
| --- | --- |
| `maci0/hexu-cli` | `hexu` launcher CLI (`src/hexu/`) and `hexu-installer` (`src/installer/`). |
| `maci0/hexu-ui` | Native desktop, mobile, and web UI (`native/hexu-ui/`) plus pinned Ghostty dep (`deps/ghostty/`). |
| `maci0/hexu-server` | Porffor compiler patches, server native deps (`xterm`, `sherpa`, `transcribe`, `pty`, `static`, `tp3-napi`), and server packaging. |
| `maci0/hexu-paseo` | Paseo-compatible agent backend (already a separate repository). |
| `maci0/hexu-brand` | Brand tokens, logos, and style guide (already a separate repository). |
| `maci0/hexu.ai` | Product website (already a separate repository). |

## Hosted service (`hexu-cloud`)

- Managed cloud accounts, billing, and remote host provisioning outside the session API.
- Direct authenticated TLS from `hexu-ui` and `hexu` CLI to tenant-isolated `hexu-server` instances.

## Paused and exploratory research

- [Secrets Vault](research/secrets-vault.md): Narrowed local proxy pickup slice for zero-exposure LLM API key usage.
- [Dictation roadmap](research/dictation-roadmap.md): Context biasing and low-latency local speech experiments.
- [Vellum](research/vellum/README.md): Synchronized shared-state and bounded-window probes.
- [Ideas](research/ideas.md): Unscheduled proposals.
