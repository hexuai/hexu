# TPUI backends

A backend connects TPUI to an agent server. Paseo is the only backend in this build. This reference covers what a second one has to implement, which features it can leave out, and which parts of the window still expect Paseo.

## Choose a route

| Route | What you write | What works with it |
| --- | --- | --- |
| Speak the Paseo protocol | A server that answers Paseo's WebSocket messages at `ws://` or `wss://` | TPUI without changes, and the Paseo apps and CLI |
| Add a backend to TPUI | A Rust type that implements `Backend`, for a server with its own protocol | TPUI builds that include it |

Prefer the first route when the server is yours to design and phones or the web app should reach it too. The rest of this page is about the second.

## Parts

```mermaid
flowchart LR
  UI[Window: state, ui] -- UiCommand --> Link
  Link -- DaemonEvent --> UI
  Link --- Pick{Address}
  Pick --> Paseo[Paseo: connection, session, tp]
  Pick --> Other[Your backend]
```

| Part | File in `native/tpui/src` |
| --- | --- |
| `Backend`, `Link`, list of backends | [client/backend.rs](../../native/tpui/src/client/backend.rs) |
| Commands, and the answer to one that failed | [client/commands.rs](../../native/tpui/src/client/commands.rs) |
| Events | [client/events.rs](../../native/tpui/src/client/events.rs) |
| Requests with an answer in JSON | [ask.rs](../../native/tpui/src/ask.rs) |
| Agents, workspaces, timeline items, features | [protocol.rs](../../native/tpui/src/protocol.rs) |
| Paseo as a backend | [client/paseo.rs](../../native/tpui/src/client/paseo.rs), [client/connection.rs](../../native/tpui/src/client/connection.rs) |
| A complete small backend, used as a test | [client/backend/tests.rs](../../native/tpui/src/client/backend/tests.rs) |

The window never builds or parses a message of the server. A test in `client/backend/tests.rs` fails when code outside `client/` builds a Paseo message.

## Add a backend

1. Implement `Backend` in a new file in `client/`.
2. Put it in `BACKENDS` before `Paseo`, which takes every address that is left.
3. Use an address scheme of its own, such as `mine://host:port`. Addresses with `ws://`, `wss://` and `relay://` belong to Paseo.
4. Return `Address::Secret` from `check` for an address that may hold a password or key. TPUI does not write those to disk as the default host.
5. Override `shown` if an address may hold a secret.

## Rules for `run`

- For each connection attempt, first send `Connecting` with the address from `shown`. After a host switch the window drops every event before it.
- Then send the events in `Link::owed`.
- Treat the commands in `Link::waiting` as given without a connection: keep the settings, and answer the rest with `command_error`.
- Send `Connected(ServerInfo)`, `WorkspacesSnapshot` and `AgentsSnapshot`. Give `server_id` a value that stays the same across restarts.
- Send `Disconnected` with a reason when the connection breaks, then try again. Take commands while waiting.
- On `Reconnect`, stop using the old host. If `Link::is_own` is false for the new address, store the address and password in the link and return `Exit::HostSwitched`. Put the settings of the window into `Link::waiting`, as `Requests::window_state` does.
- Return `Exit::WindowClosed` when the command channel ends.
- Do not send a message or change again after a reconnect unless the server recognizes repeats by ID.

These commands belong to the window and need no server: `ShowAlert`, `DismissAlert`, `PickFiles`, `PickBoardAvatar`, `ReadDroppedLocalImages`, `PlayFor`. `handle_offline_command` in `client/connection.rs` shows how each is served.

## Leave features out

Every field of `ServerFeatures` is off unless the server sets it, and the window hides or disables what depends on it. Leave `turbopaseo` at 0, since it is the version of Paseo's binary protocol.

Other features have no such field: files, diffs, terminals, schedules, plugins, model lists and daemon settings. Answer their commands with `command_error(cmd, reason)`. It returns nothing for the commands below, because Paseo's next connection asks for them again. A backend that stays connected must answer these itself, or the window goes on waiting:

| Command | Answer |
| --- | --- |
| `FetchTimeline` | `TimelineLoaded` or `TimelineFailed` |
| `ReadHistory` | `HistoryRead` with `read: None` |
| `ListArchivedAgents` | `ArchivedAgentsListed` with `is_last: true` |
| `FetchHostResources` | `HostResourcesUnsupported` |
| `ListProviderSubagents` | `ProviderSubagentsListed` with an empty list and no error. An error makes the window ask again in each frame. |
| `FetchProviderSubagentTimeline` | `ProviderSubagentTimelineFailed` |
| `ListFiles` | `FileListLoaded` with an error |
| `FetchDiff` | `DiffLoaded` with an error |
| `ListTerminals`, `WatchTerminals` | `TerminalsRefused` for the folder |
| `ObserveTerminal` | `TerminalEnded` |
| `PluginList`, `PluginCatalogGet` | `PluginsListed`, `PluginCatalogLoaded` with an empty list |
| `PluginRpcSubscribe` | `PluginSubscription` with `PluginNews::Refused` |
| `ListSchedules` | `SchedulesFailed` |
| `SearchGithubRepos`, `DirectorySuggestions`, `BranchSuggestions` | The matching `Loaded` event with `Err` |

## What still expects Paseo

- **JSON answers.** `Answered`, `QueueUpdate`, `HostResourcesSnapshot`, `ManagerEvent` and plugin answers carry JSON with Paseo's field names. A backend translates its own data into those fields. The readers are in [answers.rs](../../native/tpui/src/answers.rs).
- **Data types.** `AgentSnapshot`, `TimelineItem` and the other types in `protocol.rs` are named after Paseo's data and are also used to read it. A backend can fill them directly.
- **Plugins.** The Manager, subscriptions, aliases, Computer Use and the Board are Paseo plugins or features. Without them their pages stay empty or off.
- **Parquet recorder.** The plugin runs in the Paseo daemon. Another server can [send its events to the same writer](../../plugins-optional/paseo-parquet/README.md#record-another-backend).
- **Port forwarding.** [port_forward.rs](../../native/tpui/src/port_forward.rs) opens its own Paseo connection. Leave `network_tunnel` and `reverse_network_tunnel` off.
- **Local files.** Transcript cache, storage, session import and process pages read `PASEO_HOME` for a Paseo daemon on the same machine. TPUI treats an address with an unknown scheme as another machine.
- **Setup, updates and daemon control.** These manage the local Paseo or TurboPaseo installation, whatever host the window shows.
- **Mobile client.** [native/tpui/mobile](../../native/tpui/mobile/README.md) has a connection of its own and does not use `Backend`.
