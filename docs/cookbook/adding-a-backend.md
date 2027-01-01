# Recipe: Adding a backend

Connect `hexu-ui` to a new agent server by implementing the Rust `Backend` trait. For the complete command/event contract and remaining Paseo-coupled UI areas, see [`hexu-ui` backends](../reference/backends.md) and [Interchangeable agent daemons](../research/daemon-adapters.md).

## 1. Choose the integration route

| Route | When to choose it |
| --- | --- |
| **Speak the Paseo WebSocket protocol** | You control the server and want immediate compatibility with `hexu-ui`, `hexu`, and existing Paseo mobile/web clients without modifying `hexu-ui`. |
| **Implement the Rust `Backend` trait** | You are integrating an existing server with its own protocol or local store (such as Ghostex, OpenMausBot, or a custom RPC server). |

## 2. Implement `Backend` in `native/hexu-ui/src/client/`

1. Create a new module under `native/hexu-ui/src/client/` (use [`client/backend/tests.rs`](https://github.com/maci0/hexu-ui/blob/main/src/client/backend/tests.rs) as a minimal reference).
2. Claim a dedicated URL scheme (for example `mine://host:port`); `ws://`, `wss://`, and `relay://` belong to the Paseo backend.
3. Register the backend in `BACKENDS` in [`client/backend.rs`](https://github.com/maci0/hexu-ui/blob/main/src/client/backend.rs) before the catch-all Paseo entry.
4. Return `Address::Secret` from `check` and override `shown` whenever addresses can carry tokens or passwords so credentials are never persisted or displayed.

## 3. Honor lifecycle and capability rules

- Emit `Connecting` (with `shown`), then drain `Link::owed` events, then emit `Connected(ServerInfo)`, `WorkspacesSnapshot`, and `AgentsSnapshot` with a stable `server_id`.
- Keep `ServerFeatures` fields off for unsupported capabilities and `hexu` (binary wire version) at `0`.
- Answer ungated commands explicitly (`TimelineFailed`, `HistoryRead`, `ArchivedAgentsListed`, `HostResourcesUnsupported`, `ProviderSubagentsListed`, `FileListLoaded`, `DiffLoaded`, `TerminalsRefused`, `PluginsListed`, `SchedulesFailed`, etc.) so the UI never hangs waiting; see [leave features out](../reference/backends.md#leave-features-out).
- Handle `Reconnect` by returning `Exit::HostSwitched` when `!Link::is_own` for the new address, and `Exit::WindowClosed` when the command channel closes.
- Never resend non-deduplicated mutations after a reconnect.

## 4. Verify isolation and tests

```sh
cd native/hexu-ui
HOME=/home/maci gust cargo test --locked -j 64 client::backend
```

A guard test in `client/backend/tests.rs` fails if UI code outside `client/` builds a wire message directly.
