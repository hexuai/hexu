# TPUI backends

Backends connect TPUI to agent servers. Desktop TPUI supports Paseo and two read-only local sources. This reference specifies `Backend` requirements, omittable features, and Paseo-coupled UI parts.

See the [daemon adapter proposal](../research/daemon-adapters.md) for Ghostex, OpenMausBot and custom servers.

## Local session history

Enter a local address in the desktop connection settings. Each connection lists sessions and loads recent text on demand. Reconnect to refresh the list.

| Address | Source | Limits |
| --- | --- | --- |
| `ghostex://local` | Installed `ghostex` CLI on PATH | Agent sessions with global references. History requires JSON rows with role and text. CLI timeout is 12 seconds. |
| `mausbot://local` | OpenMausBot's `~/.openmausbot/messages.db` opened read-only | Threads with user or bot text. Activity and interactive cards are excluded. |

Each request reads at most 500 recent rows. These adapters provide snapshots. They do not stream changes, send messages or manage the source process. Local daemon controls still manage Paseo.

## Choose a route

- **Speak Paseo protocol:** serve Paseo WebSocket messages (`ws://`/`wss://`) → works with TPUI unchanged, Paseo apps, and CLI. Prefer for custom servers needing mobile/web access.
- **Add TPUI backend:** implement Rust `Backend` for a custom protocol → works in TPUI builds including it. Covered below.

## Parts

```mermaid
flowchart LR
  UI[Window: state, ui] -- UiCommand --> Link
  Link -- DaemonEvent --> UI
  Link --- Pick{Address}
  Pick --> Paseo[Paseo: connection, session, tp]
  Pick --> Other[Your backend]
```

Files in `native/tpui/src`:
- [client/backend.rs](../../native/tpui/src/client/backend.rs): `Backend`, `Link`, backend registry
- [client/commands.rs](../../native/tpui/src/client/commands.rs): commands, failure answers
- [client/events.rs](../../native/tpui/src/client/events.rs): events
- [ask.rs](../../native/tpui/src/ask.rs): JSON-answered requests
- [protocol.rs](../../native/tpui/src/protocol.rs): agents, workspaces, timeline items, features
- [client/paseo.rs](../../native/tpui/src/client/paseo.rs), [client/connection.rs](../../native/tpui/src/client/connection.rs): Paseo backend
- [client/backend/tests.rs](../../native/tpui/src/client/backend/tests.rs): complete minimal test backend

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

`ServerFeatures` fields default off (window hides/disables dependents). Keep `turbopaseo` at `0` (Paseo binary protocol version).

Ungated features (files, diffs, terminals, schedules, plugins, model lists, daemon settings): use the [shared refusal handler](../../native/tpui/src/client/backend/unsupported.rs). Connected backends MUST finish the requests below even when unsupported. The offline handler omits them because Paseo re-requests them on reconnect.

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

## What still expects Paseo

- **JSON answers:** `Answered`, `QueueUpdate`, `HostResourcesSnapshot`, `ManagerEvent`, plugin answers use Paseo JSON schemas; translate accordingly ([answers.rs](../../native/tpui/src/answers.rs)).
- **Data types:** `AgentSnapshot`, `TimelineItem`, etc. (`protocol.rs`) carry Paseo names; populate directly.
- **Plugins:** Manager, subscriptions, aliases, Computer Use, Board are Paseo plugins/features (otherwise empty/off).
- **Parquet recorder:** runs on Paseo daemon; other servers can [forward events to its writer](../../plugins/parquet/README.md#record-another-backend).
- **Port forwarding:** [port_forward.rs](../../native/tpui/src/port_forward.rs) opens a Paseo connection; keep `network_tunnel` and `reverse_network_tunnel` off.
- **Local files:** transcript cache, storage, session import, process pages read local `PASEO_HOME`; unknown schemes count as remote.
- **Setup, updates, daemon control:** manage local Paseo/TurboPaseo regardless of shown host.
- **Mobile client:** [native/tpui/mobile](../../native/tpui/mobile/README.md) uses its own connection, not `Backend`.
