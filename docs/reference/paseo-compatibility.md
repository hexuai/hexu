# hexu and the Paseo backend

`hexu-paseo` is the first backend managed by `hexu-server`. It shares the Paseo v1 WebSocket protocol and daemon data layout with upstream Paseo. See [Connect to a daemon](../guides/hexu-ui.md#connect-to-a-daemon) for setup and [the 1.0 pairing boundary](../architecture.md#paseo-protocol-and-pairing-in-10) for the gateway's role.

## `hexu-ui` with `hexu-server`

This pair provides the full hexu desktop feature set, subject to host platform, settings, permissions, and enabled plugins.

| Area | Support |
| --- | --- |
| Wire and transport | The handshake starts in v1 JSON. With both peers advertising TP3, the link upgrades to binary protocol v3. Over WebSocket it carries TP3 frames. On supported local Unix hosts, `hexu-ui` can connect through the TP3 Unix socket and negotiate a shared-memory ring, retaining the socket when SHM is unavailable. TP3 can replay missed session updates while the server's resume journal still covers the gap. |
| Daemon runtime | The 1.0 gateway forwards to the sibling Porffor build of `hexu-paseo`. When the server advertises `features.warmHandover`, `hexu-ui` reconnects immediately and silently on `daemon_handover` + close `1012` instead of showing a disconnect banner. [Restart handoff and launcher limits](../guides/daemon.md#memory-and-cpu-limits) depend on the host platform and the daemon's advertised capabilities. |
| Agents, workspaces, and terminals | Chat and workspace operations, diffs, file browsing, and shared terminals use the daemon. Capability flags enable features such as stream resume, archive warnings or undo, and remote forwarding. Agent profiles need configured profiles. Themes and window layouts belong to the client. |
| Bundled plugins and Manager | The installer seeds bundled plugins on eligible homes. Manager needs the enabled `manager` plugin and its provider setup. UI actions use the connected hexu window. See [bundled plugins](../guides/daemon.md#bundled-plugins) and [Manager](../guides/hexu-ui.md#manager). |
| Hive and Board | [Hive](../guides/hexu-ui.md#hive) is a hexu-ui workflow over agents and workspaces. [Board](../guides/hexu-ui.md#workspace-board) is gated on the daemon's `workspaceBoard` capability. Pins and threads have their own flags. |
| Computer Use | Requires the [CUA driver plugin](../../plugins/cua-driver/README.md) and a supported desktop or container. Live plugin streams need `pluginSubscriptions`. Local capture and transport depend on host support. |
| Resources and QoS | hexu-ui reads local process telemetry on supported hosts. `hexu-paseo` also offers remote resource data. Resource QoS is a local process control and needs the experimental setting and a supported host. Daemon cgroup limits are a separate [Linux capability](../guides/daemon.md#per-workspace-containment). |

See the [client handshake](https://github.com/hexuai/hexu-ui/blob/main/src/client/connection.rs), [transport selection](https://github.com/hexuai/hexu-ui/blob/main/src/daemon_socket.rs), and [daemon negotiation](https://github.com/hexuai/hexu-paseo/blob/0.23.3-hexu/packages/server/src/server/websocket-server.ts).

## hexu-ui with an upstream Paseo daemon

Use a standard `ws://` or `wss://` Paseo endpoint. The desktop reads the connected daemon's feature set via `state.features()`. An omitted flag defaults to off, so newer daemon versions can add support without a client-side version guess.

| Area | What works and what degrades |
| --- | --- |
| Standard v1 WebSocket | Chat, workspace operations, diffs, files, and shared terminals use the standard protocol. Local UI features such as tab layouts and themes remain available. Standard terminal and bulk-transfer frames can coexist with JSON messages. |
| TP3 transport and delta replay | TP3 requires explicit negotiation. A standard upstream daemon without the extension stays on the v1 path with normal reconnect and refresh. |
| Feature-gated controls | Agent queue and history search, archive undo, terminal resume, clipboard sync, warm handover, and forward or reverse tunnels follow their advertised flags. Without `features.warmHandover`, `hexu-ui` falls back to standard exponential reconnect backoff. Connectors compile to standard `mcpServers` entries so stock Paseo daemons run them via MCP, and the Agent Profiler runs strictly client-side from in-memory timeline rows with full stock Paseo parity. The UI hides or disables dependent controls when flags are missing. |
| Plugins, Board, and live data | Basic plugin RPCs use the Paseo protocol. Registry install or update, subscriptions, and Board controls depend on the daemon and installed plugins. Manage aliases and subscriptions through compatible plugins. |
| Resources | Supported local telemetry still works. Remote Resources requires the hexu daemon's resource reporting. Database compaction is gated separately on `databaseCompaction`. |

The [feature schema](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs), [connection state](https://github.com/hexuai/hexu-ui/blob/main/src/state.rs), and [backend reference](backends.md#leave-features-out) define the defaults and missing-feature behavior.

## Paseo web, desktop, iOS, and Android with hexu-server

Use the regular Paseo app, including the full upstream iOS and Android app, as a Paseo protocol client of the managed backend. Its interface and available operations follow the app version and the daemon's advertised capabilities.

| Area | Support |
| --- | --- |
| Direct connection | All four clients speak the standard Paseo v1 protocol over WebSocket. Browser clients also follow browser origin and mixed-content rules. The regular Paseo apps do not require the native TP3 transport. |
| Relay and pairing links | Enable relay on the daemon and use [the pairing flow](../guides/daemon.md#pair-another-device). A compatible app reads the Paseo connection offer and uses the protected Noise_NK relay when required by the offer. Pairing, relay routing, and the application protocol are separate layers. |
| Device authentication | The daemon supports Paseo device credentials and the device-key handshake. Enrollment requires the corresponding pairing or invitation flow and the daemon's access policy. |
| Plugin UI | The apps load compatible Paseo client bundles, including React Native UI from `index.client.tsx`. The daemon runs server RPCs. Native hexu pages, compiled Manager actions, Hive, and the hexu Resources UI are desktop client features. |
| Paths | The Paseo client can be remote. It does not need the daemon's data directory or the hexu desktop settings directory mounted on the phone. |

See the shared [connection offer schema](https://github.com/hexuai/hexu-paseo/blob/0.23.3-hexu/packages/protocol/src/connection-offer.ts), [protected relay transport](https://github.com/hexuai/hexu-paseo/blob/0.23.3-hexu/packages/relay/src/secure-channel.ts), and [device admission and protocol negotiation](https://github.com/hexuai/hexu-paseo/blob/0.23.3-hexu/packages/server/src/server/websocket-server.ts). See the [Hexu mobile connection guide](../user/mobile.md) for Android and iOS setup.

## Plugins, CLI, and storage

| Item | Interoperability |
| --- | --- |
| Manifest | Both daemons load `paseo-plugin.json`. The [hexu repository installer](../guides/external-plugins.md#repository-layout) also accepts `hexu-plugin.json` and supplies a Paseo-compatible manifest during installation. The `hexu-plugin/` folder name is a convention for packaging an [external tool plugin](../../examples/plugins/external-repo-starter/hexu-plugin/README.md). |
| Dual client | [Shared Bookmarks](../../examples/plugins/dual-client-bookmarks/) uses `index.hexu.tsx` in hexu and `index.client.tsx` in Paseo web, desktop, and mobile. Both call the same `index.server.ts` handlers through shared contracts. See the [adapter rules](plugin-interface.md#adapters) and [authoring guide](../guides/writing-plugins.md). |
| Plugin RPCs and data | Daemons own installation, settings, and RPC execution. Version requirements and permissions still apply. For backend server-side compilation and its cache, see [external plugins without Node.js](../guides/porffor-port.md#external-plugins-without-nodejs). |
| CLI | `hexu` installs, starts, and manages `hexu-server`. The upstream `paseo` CLI can target a compatible running service with `--host`. Some hexu installs place a `paseo` launcher on PATH, so check which executable you invoke when comparing runtimes. |
| Daemon state | `PASEO_HOME` selects the home containing daemon configuration, sessions, workspaces, and plugins. Both daemons default to `~/.paseo` and port 6767. Give parallel trial instances separate homes and listener ports. |
| hexu state | `HEXU_HOME` defaults to `~/.hexu` and holds launcher and UI settings. The `hexu` launcher can resolve daemon state through its `paseo` link. See [home precedence and switching](../guides/daemon.md#shared-paseo-home). |

Manifest lookup and home resolution are implemented in the [daemon manifest loader](https://github.com/hexuai/hexu-paseo/blob/0.23.3-hexu/packages/server/src/server/plugins/manifest.ts), [Paseo home resolver](https://github.com/hexuai/hexu-paseo/blob/0.23.3-hexu/packages/server/src/server/paseo-home.ts), and [hexu home bridge](https://github.com/hexuai/hexu-ui/blob/main/install/paseo_home.rs).
