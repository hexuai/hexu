# Roadmap

Planned milestones across `hexu-ui`, Computer Use, and the managed gateway. See [Architecture](architecture.md) for the 1.0 design.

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

## hexu 1.1+ gateway evolution

In [1.0](architecture.md#managed-host), `hexu-server` transparently forwards traffic and supervises `hexu-paseo`. Starting in 1.1, the plan moves protocol handling, admission, event routing, and built-in services to the Rust gateway in stages.

```mermaid
flowchart LR
    UI["hexu-ui and upstream Paseo UI"] <-->|Existing protected protocol| Gateway["hexu-server (Rust E2E endpoint)"]
    Identity["Existing daemon keypair and server ID"] --> Gateway
    Relay["relay.paseo.sh"] <-->|Paired relay| Gateway
    Gateway <-->|Private local plaintext transport| Backends["Backend routing (Paseo and future backends)"]
    Backends --> Bus["Unified event bus"]
    Bus --> Recorder["Built-in Parquet sink (opt-in)"]
    Bus --> Services["Native Rust plugins and Hexu services"]
```

- **Identity and admission.** Terminate existing end-to-end sessions and enforce device admission in `hexu-server`. Reuse the existing `~/.paseo/daemon-keypair.json` and `server-id` so paired clients keep the same identity without re-pairing. Preserve existing client handshake and relay compatibility through the transition.
- **Private transport.** Carry plaintext between mutually trusted local processes on a Unix socket with `0600` permissions, a protected Windows named pipe, or a shared-memory ring. These are candidate transports. The local hop avoids a second layer of encryption while the public client connection retains its end-to-end protection.
- **Backend routing and events.** Route to multiple backends behind `Backend` and publish normalized, backend-agnostic events on a unified event bus. Keep a stable origin on resources, replies, and subscriptions.
- **Built-in recording.** Reuse the Rust [`hexu-parquet` writer](../plugins/parquet/writer/) as an opt-in sink. Package it with the gateway so operators can enable recording without a manual Cargo install or TypeScript plugin compilation.
- **Native services.** Move built-in plugins and Hexu services from the Paseo fork into Rust implementations behind the shared host boundary. Stage each move so existing clients and stored data keep working.

## Multi-backend control plane

See [Interchangeable agent daemons](research/daemon-adapters.md) for additional research on shared host operations and adapters.

- **Symmetric `hexu switch`.** Offer a reversible switch in both `hexu` and `hexu-ui` with schema preflight, active work confirmation, journaled service handoff, and rollback on health-check failure.
- **Backend selection.** Use one CLI to select a supported managed backend and keep separate backend homes. External clients can continue to connect directly to their daemons.
- **Typed domain layer and concurrent hosts.** Migrate remaining protocol-specific replies to typed operations and let one window subscribe to multiple hosts concurrently.

### Cross-host `smolvm` warm migration

- **Pre-flight compatibility check:** Verify target Hexu host reachability, `smolvm` availability, matching CPU architecture (`x86_64`/`arm64`), and explicit host-mount remapping (`mountMap`) before pausing the source microVM.
- **Atomic two-phase transfer and cutover:** Quiesce/pause the source microVM, export `machine.checkpoint` plus an authenticated SHA-256 manifest (and optional workspace delta), stream chunks into a private `0700` staging directory on the target host, restore and verify liveness on the target, and only then retire the source copy so split-brain cannot occur.
- **Automatic rollback on any fault:** Any transfer drop, digest mismatch, or target restore failure cleans up target staging and resumes the intact source microVM with zero lost state.
- **UI and Manager integration:** Trigger via a "Migrate to host..." action in the Agent Freeze popover and via Manager tools (`agent_migrate_plan`, `agent_migrate`, `agent_migrate_status`).

## Hosted service (`hexu-cloud`)

- Managed cloud accounts, billing, and remote host provisioning outside the session API.
- Direct authenticated TLS from `hexu-ui` and `hexu` CLI to tenant-isolated `hexu-server` instances.

## Next-wave feature program (20 parallel workstreams)

See [Next-wave feature roadmap and parallel workstream design](research/next-wave-workstreams.md) for the full architectural placement, exclusive file ownership, interfaces, acceptance criteria, and explicit skips across `hexu-ui`, `hexu-cli`, `hexu-server`, `hexu-paseo`, and `plugins/`:

- **P1 core tracks (W01-W13):** Full-transcript search + fuzzy multilingual picker, ack-safe editable/deletable steer queue, async non-blocking questions, 1-click turn fork + lazy turn jump + compaction inspector, agent terminal takeover/hand-back + background job promotion, MCP config import/OAuth/diagnostics + lazy MCP tool loading, masked pasted secrets + per-capability scopes, unified session activity summary + runtime inspector, per-turn file-change cards + commit worktree picker, versioned plugin UI slots + upgrade repair, and gateway v1.1 snapshot/event projection seam + device revoke UI.
- **P2 tracks (W14-W20):** Markdown transcript export + prompt recall + quote-reply, structured file delivery cards + chunked binary transfers, bulk archive impact preview + undo + path disambiguation, first-party `forge` PR/MR inbox plugin, CLI headless NDJSON resume + update channels, CUA approval auto-pause + dictation mic/level meter, and optional `approval-advisor` + Daybreak weekly review templates.

## Paused and exploratory research

- [Secrets Vault](research/secrets-vault.md): Narrowed local proxy pickup slice for zero-exposure LLM API key usage.
- [Dictation roadmap](research/dictation-roadmap.md): Context biasing and low-latency local speech experiments.
- [Vellum](research/vellum/README.md): Synchronized shared-state and bounded-window probes.
- [Ideas](research/ideas.md): Unscheduled proposals.

## Parallelized & Sharded Test Runners

- **Goal:** Keep PR CI, integration suites, and release verification fast (targeting sub-minute feedback) as the Rust, TypeScript, desktop UI, server, and plugin test suites grow.
- **Planned work:**
  - Partition Rust test binaries (`cargo-nextest` sharding across Sortie runner shards) so large crates (`hexu-ui`, `hexu-cli`, `hexu-server`, `installer`) run test partitions concurrently instead of on a single runner.
  - Shard backend (`hexu-paseo` Vitest/Bun) and plugin integration/interop test matrices across parallel workers with shared pre-built test artifacts (compile once, fan out test execution across N workers).
  - Explore distributed test execution over the Sortie/`gust` worker pool for both CI and local developer runs, with automated flaky-test isolation and shard balancing by historical test duration.
