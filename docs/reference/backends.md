# `hexu-ui` backends

The client adapter in `hexu-ui` connects a window to an agent server. This reference covers the UI crate's `Backend` trait. For managed processes behind `hexu-server`, see [the gateway boundary](https://github.com/hexuai/hexu-server/blob/main/docs/architecture.md#v10-transparent-forwarding).

## Choose a route

- **Speak the Paseo protocol:** serve WebSocket messages (`ws://`/`wss://`) matching the `hexu-paseo` wire protocol for direct compatibility with `hexu-ui` and existing Paseo clients. The managed 1.0 connection reaches `hexu-paseo` through `hexu-server`.
- **Add a native `hexu-ui` backend:** implement the Rust `Backend` trait for a custom protocol so `hexu-ui` connects directly. Covered below.

## Parts

```mermaid
flowchart LR
  UI["Window (state and UI)"] -->|UiCommand| Link["Client link"]
  Link -->|DaemonEvent| UI
  Link --> Pick{"Address scheme"}
  Pick --> Paseo["Paseo client adapter"]
  Pick --> Other["Custom client adapter"]
  Paseo <-->|Managed connection| Gateway["hexu-server (Tokio gateway)"]
  Gateway <-->|Private endpoint| Managed["hexu-paseo"]
  Paseo <-->|Direct connection| External["External Paseo daemon"]
```

Files in `hexuai/hexu-ui` under `src/`:
- [client/backend.rs](https://github.com/hexuai/hexu-ui/blob/main/src/client/backend.rs): `Backend`, `Link`, backend registry
- [client/commands.rs](https://github.com/hexuai/hexu-ui/blob/main/src/client/commands.rs): commands, failure answers
- [client/events.rs](https://github.com/hexuai/hexu-ui/blob/main/src/client/events.rs): events
- [ask.rs](https://github.com/hexuai/hexu-ui/blob/main/src/ask.rs): JSON-answered requests
- [protocol.rs](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs): agents, workspaces, timeline items, features
- [client/paseo.rs](https://github.com/hexuai/hexu-ui/blob/main/src/client/paseo.rs), [client/connection.rs](https://github.com/hexuai/hexu-ui/blob/main/src/client/connection.rs): Paseo backend
- [client/backend/tests.rs](https://github.com/hexuai/hexu-ui/blob/main/src/client/backend/tests.rs): complete minimal test backend

UI never builds/parses wire messages; a test in `client/backend/tests.rs` fails if code outside `client/` builds a Paseo message.

## Add a backend

1. Implement `Backend` in a new `client/` file.
2. Register in `BACKENDS` before `Paseo` (catch-all).
3. Use a dedicated scheme (e.g. `mine://host:port`); `ws://`, `wss://`, `relay://` belong to Paseo.
4. Return `Address::Secret` from `check` if address may carry passwords/keys (never persisted as default host).
5. Override `shown` if address may contain secrets.

## Rules for `run`

- Per attempt: emit `Connecting` with `shown` address first (host switch drops prior events).
- Emit `Link::owed` events next.
- Handle `Link::waiting` as offline: keep settings, answer rest via `command_error`.
- Emit `Connected(ServerInfo)`, `WorkspacesSnapshot`, `AgentsSnapshot`; keep `server_id` stable across restarts.
- On drop: emit `Disconnected` with reason, retry, keep accepting commands while waiting.
- On `Reconnect`: drop old host. If `!Link::is_own` for new address, store address/password in `Link` and return `Exit::HostSwitched`. Put window settings into `Link::waiting` (as `Requests::window_state` does).
- Return `Exit::WindowClosed` when command channel closes.
- Never resend messages/mutations after reconnect unless server deduplicates by ID.

Local-only commands (no server; see `handle_offline_command` in `client/connection.rs`): `ShowAlert`, `DismissAlert`, `PickFiles`, `PickBoardAvatar`, `ReadDroppedLocalImages`, `PlayFor`.

## Leave features out

`ServerFeatures` fields default off (window hides/disables dependents). Keep `hexu` at `0` (Paseo binary protocol version).

Ungated features (files, diffs, terminals, schedules, plugins, model lists, daemon settings): answer via `command_error(cmd, reason)`. It returns nothing for the commands below (Paseo re-requests on reconnect); connected backends MUST answer them directly or UI hangs waiting:

- `FetchTimeline` → `TimelineLoaded` / `TimelineFailed`
- `ReadHistory` → `HistoryRead` (`read: None`)
- `ListArchivedAgents` → `ArchivedAgentsListed` (`is_last: true`)
- `FetchHostResources` → `HostResourcesUnsupported`
- `ListProviderSubagents` → `ProviderSubagentsListed` (empty, no error; errors cause per-frame retries)
- `FetchProviderSubagentTimeline` → `ProviderSubagentTimelineFailed`
- `ListFiles` → `FileListLoaded` (error)
- `FetchDiff` → `DiffLoaded` (error)
- `ListTerminals`, `WatchTerminals` → `TerminalsRefused` (for folder)
- `ObserveTerminal` → `TerminalEnded`
- `PluginList`, `PluginCatalogGet` → `PluginsListed`, `PluginCatalogLoaded` (empty)
- `PluginRpcSubscribe` → `PluginSubscription` (`PluginNews::Refused`)
- `ListSchedules` → `SchedulesFailed`
- `SearchGithubRepos`, `DirectorySuggestions`, `BranchSuggestions` → matching `Loaded` (`Err`)

## What still expects the Paseo backend

- **JSON answers:** `Answered`, `QueueUpdate`, `HostResourcesSnapshot`, `ManagerEvent`, and plugin answers still use Paseo JSON schemas; translate accordingly ([answers.rs](https://github.com/hexuai/hexu-ui/blob/main/src/answers.rs)).
- **Data types:** `AgentSnapshot`, `TimelineItem`, etc. (`protocol.rs`) carry Paseo-origin field names; populate directly.
- **Plugins:** Manager, subscriptions, aliases, Computer Use, and Board run as daemon plugins/features (otherwise empty/off).
- **Parquet recorder:** runs on the `hexu-paseo` / Paseo backend daemon; other backends can [forward events to its writer](../../plugins/parquet/README.md#record-another-backend).
- **Port forwarding:** [port_forward.rs](https://github.com/hexuai/hexu-ui/blob/main/src/port_forward.rs) uses the Paseo tunnel protocol; keep `network_tunnel` and `reverse_network_tunnel` off for other backends.
- **Local files:** transcript cache, storage, session import, and process pages read local `PASEO_HOME` (`~/.hexu/server/paseo`); unknown schemes count as remote.
- **Setup, updates, daemon control:** manage the local `hexu-server` installation regardless of shown host.
- **Mobile apps:** The [Android and iOS apps](../user/mobile.md) use client connections to the daemon. The server’s `Backend` trait runs on the host.
