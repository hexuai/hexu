# Interchangeable agent daemons

The target design lets one window connect to Paseo, Ghostex, OpenMausBot or a custom server. Manager, plugins and the Parquet recorder share the same operations and events. The implementation baseline is the release layout in #394. Start with Ghostex to test the boundary against an independently designed server.

[Interactive architecture atlas](https://hexu.ai/architecture/) · [Printable diagrams](daemon-atlas/architecture.pdf)

## Where to put the boundary

The [desktop backend contract](../reference/backends.md) already routes addresses and switches connections. Paseo provides the full daemon connection. The desktop prototype adds read-only Ghostex and OpenMausBot adapters. The [registry](../../native/hexu-ui/src/client/backend.rs) selects one backend per link, and hexu-ui mobile has its own connection. A second desktop transport alone would leave Paseo-specific assumptions in replies, storage, lifecycle controls, tunnels and plugins.

Keep the window's asynchronous command and event channels. Introduce a shared domain model between those channels and the adapters. Keep the existing Paseo wire types and codecs inside the Paseo implementation. Migrate individual JSON replies in [answers.rs](../../native/hexu-ui/src/answers.rs) to typed results before reusing them across backends.

Each host owns a connection, negotiated capabilities, credentials, outstanding requests and subscriptions. Key resources by backend, stable host ID and native resource ID. Include the connection generation on pending work. Discard late replies from superseded connections. A window can initially select one host, then subscribe to multiple independent links once IDs and caches are isolated.

## Process model

[Trace a connection or simulate a switch](daemon-atlas/hosts.html) · [Printable host diagram](daemon-atlas/hosts.pdf)

Release 1 distributes the Paseo build as `hexud-<os>-<arch>`. The release 1 command is `hexu start`. Keep existing filenames, tags, service commands and pairing behavior until the [bundle migration](#independent-upgrades).

After the split, each managed host runs **one on-demand `hexud` per user and hexu home**. The app joins hosts directly. No machine has to dispatch requests for the others. Stock Paseo works without `hexud`.

| Boundary | Responsibility |
| --- | --- |
| Desktop and CLI | `hexu-ui` and `hexu` select hosts independently. hexu skills call the CLI. Both use the same scoped operations. A window combines results by origin. |
| Host core | Start `hexud` on demand over a private socket or named pipe. Keep it running for schedules and unattended work. Route commands, enforce grants and publish scoped events. |
| Backend | Own agents, sessions and terminals. Use separate service lifetimes so a core restart cannot kill backend work. Reattach to existing daemons. Supervise only installations explicitly managed by hexu. |
| Hosted server | Connect directly to the same `hexud` API over authenticated TLS. Isolate each tenant's identity and storage. The operator manages updates. `hexu-cloud` handles accounts, billing and machine provisioning outside the session API. |

Use `hexu start --backend <name>` for backend selection after the split. Keep one user command across backends. Identify stock Paseo as `paseo` and the managed build as `hexu-paseo`. If another build already owns the home, require a [confirmed switch](#switching-paseo-builds). Starting a backend never authorizes a takeover.

Each CLI command describes its arguments, effects and results. Keep provider selection and translation behind the API. Preserve the selected host on failure. Share client bindings and value types. Ship the core separately so it can upgrade independently.

The core takes an exclusive lock before opening shared stores for writes. Concurrent clients connect to the lock holder. Only the core may commit Manager state, grants and schedules. Windows own their view state. Preserve one writer during transfer from an existing plugin. After a crash, recover the store before accepting work. A stale client must reconnect and renegotiate.

### State and installation identity

Share `~/.hexu` across components. An absolute `HEXU_HOME` changes that root. Keep installation names separate from storage keys.

- Use `~/.hexu/<backend>/` for backend data. Register a stable directory name that cannot collide with shared stores. Never derive it from an address or arbitrary user input.
- Both Paseo builds share the `paseo` storage key. Preserve `~/.hexu/paseo` as the link to the existing Paseo home. Keep the upstream default `~/.paseo`, explicit overrides, native data and working directories intact.
- Reserve `manager/<backend>/<server-scope>/` for Manager state, built-in memory and new agent workspaces. Keep the same server scope across upgrades and build switches. Never replace sibling stores.

### Direct connections and pairing

One independently versioned Paseo adapter supports stock `paseo` and the managed `hexu-paseo` build. Start with JSON and enable advertised extensions. The desktop and CLI can launch the adapter on demand without a local core. Direct mode uses the daemon's grants and cannot write core state. Never silently bypass a failed or denied core request. Never update external daemons or automatically install Manager on them.

Keep `hexu pair` scoped to Paseo. The stock phone app connects to either build directly or via its existing relay. A second server control connection on the same relay route displaces the first. Keep `server-id`, `daemon-keypair.json`, routes, device grants and relay settings in the Paseo home. Keep a separate core identity and device list in the hexu home across upgrades and rollbacks. Never import Paseo's private key or bind the core to Paseo's port.

A core that terminates a connection can read the traffic. Use scoped backend credentials. Bind revocable grants to a device, backend and operation. Check them at dispatch and throughout subscriptions. Revoke streams on sign-out. Reject forwarding that would elevate the caller to backend owner. Direct terminal streams require independent authorization and reachability. A relay pairing with the core alone would carry those streams through the core.

Use direct TLS for hosted servers. Never carry non-Paseo traffic through `relay.paseo.sh` without permission from its operators. Revisit a hexu-operated relay only if direct access proves insufficient. Defer a mobile gateway. A future gateway must preserve pairing, authentication, server IDs, JSON negotiation, sessions, permissions, notifications, subscriptions and plugin discovery. Exclude already paired Paseo sessions. Verify reconnects and unsupported operations with a stock client.

### Switching Paseo builds

Treat the switch as a change of distribution for one logical Paseo server. Keep the same Manager scope, Paseo home and listener (normally `~/.paseo` and port 6767). Separate simultaneous instances require distinct homes, identities and listeners.

1. Offer the same reversible switch in the app and CLI. Resolve both executables and their service owners by installation path. A `paseo` alias can point to hexu.
2. Before stopping anything, inspect `paseo.db` read-only. Check both versions against the schema, configuration and plugin formats in both directions. Refuse unknown or irreversible transitions with a reason.
3. List active agents, turns and terminals. Wait by default. Require explicit permission to interrupt work and a one-time grant to switch the external service. Recheck ownership and activity before stopping.
4. Lock the switch and journal the previous command, service and autostart settings. Disable automatic restart and stop the current daemon through its own service or command. Verify the home and listener are free. Start the candidate on that home. Never replace upstream binaries or grant ongoing supervision.
5. Check readiness, server identity, workspace access and relay recovery when enabled. Preserve the original autostart policy. Commit only after verification.
6. On failure, stop the candidate, restore the saved settings and restart the original daemon. If exclusive ownership is uncertain, stop the switch and report recovery steps.

### Independent upgrades

Give each program, adapter, plugin and data pack a stable ID, artifact, version, release tag, compatibility manifest and rollback target. Aliases and private libraries follow their owner. Extend `hexu update --only` and `hexu rollback --only` beyond the three release 1 targets. Keep installed, selected and running versions visible separately.

Keep `paseo-*` helpers with the Paseo backend. For a shared job, define a backend-independent request and event contract, then publish a separate `hexud-<job>` helper. For example, `hexud-dictate` could own dictation streams for multiple backends. Migrate one adapter at a time. Keep the Paseo path available until the shared helper supports its features and can resume or drain existing streams.

| Independent targets | Activation rule |
| --- | --- |
| CLI, desktop, core, each adapter and managed backend launcher | Resolve versioned paths at launch. Upgrade external backends with their own tools. |
| `paseo-daemon` supervisor and `paseo-worker` | Version their control protocol. Replace the worker through a verified handoff. Defer a supervisor change if it cannot preserve active work. |
| `paseo-terminal-worker` | Start new terminals on the selected release. Keep existing PTYs with their worker, shell integration and native library until exit. |
| `paseo-speech-worker`, `paseo-transcribe`, dictation and model packs | Extract dictation behind a stream API. Pin each recording to compatible workers and models until completion. Keep audio capture and consent in the client. |
| `paseo-plugin-compiler`, individual plugins and skill packs | Resolve versions by manifest, independent of install defaults. Check compiler, provider, core and UI contracts. Activate matching plugin entries together until they negotiate separate contracts. Preserve settings, grants, data and opt-outs. |

Negotiate supported protocol ranges and capabilities at each boundary. Give legacy daemons a tested compatibility profile. Reject incompatible changes before activation with the installed version, required range and remedy. Never silently upgrade or restart another target. Test the current and three previous releases in both directions, including retained data formats. Defer activation when rollback would lose data. Retain files while any process uses them.

First ship a launcher that understands both layouts and release tag schemes. Stage the verified core and managed Paseo releases beside the old bundle. Preserve `--unpack`, `--home` and `--json`. Delegate `hexud daemon …` and the existing `paseo` alias to the managed Paseo launcher. Give the core its own service command. Attach to the old backend until a safe handoff is possible. Journal service, alias and release pointers so a failed migration restores the single bundle. Subsequent upgrades are independent.

## Where plugins run

A plugin can ship components for several layers. **Manager belongs primarily at the core API layer.** Its provider component connects the agent to its tools. Its UI component presents the chat and handles requests that need a window. The green boxes show where today's Paseo Manager responsibilities move.

```mermaid
flowchart TB
  subgraph UI["UI plugins · one window"]
    Chat["Manager chat and memory editor"]
    Panels["Plugin panels and actions"]
    Bridge["Trusted window bridge<br/>Layout and confirmations"]
  end
  subgraph Core["hexud · core API on the selected host"]
    Manager["Manager plugin<br/>Workflows, memory and target selection"]
    Router["Operation catalog and dispatch<br/>Capabilities, permissions and targets"]
    Events["Normalized events"]
    Recorder["Parquet recorder"]
    Manager -->|invoke| Router
    Events --> Recorder
    Events --> Manager
  end
  subgraph Hosts["Daemon adapters and provider plugins · one connection per host"]
    Paseo["Paseo adapter<br/>Manager compatibility plugin"]
    Ghostex["Ghostex service"]
    Mausbot["OpenMausBot service"]
    Custom["Custom daemon"]
  end
  subgraph Runtime["Coding harnesses · selected per agent"]
    Binding["Harness integration<br/>Launch or attach, stream turns, expose allowed tools"]
    Codex["Codex"]
    Claude["Claude Code"]
    OpenCode["OpenCode"]
    DSH["DeepSeek Harness"]
    Binding --> Codex & Claude & OpenCode & DSH
  end
  Skills["hexu skills"] --> CLI["hexu CLI"] --> Router
  Mobile["Paseo mobile"] -->|direct or paired relay| Active["Active Paseo daemon<br/>paseo or hexu-paseo"]
  Paseo --> Active
  Manager --> Data["hexu home · manager subtree"]
  Chat --> Manager
  Panels -->|declare actions| Router
  Router -->|window action| Bridge
  Router -->|host operation| Hosts
  Hosts -.->|native events| Events
  subgraph Execution["Execution policy · launch-capable hosts"]
    Native["Host process"]
    Scoped["Linux mount namespaces<br/>systemd slices or cgroup v2"]
    Guest["smolvm guest<br/>Workspace and network policy"]
    Remote["Sortie remote VM"]
  end
  Hosts -->|choose execution environment| Execution
  Execution -->|start or attach| Binding
  Binding -.->|turn events and tool calls| Hosts
  Codex & Claude & OpenCode & DSH --> Models["Model services · local or remote inference"]
  classDef manager fill:#e2f4eb,stroke:#237453,color:#153e30
  class Chat,Manager,Paseo manager
```

A daemon manages sessions. A coding harness runs an agent's turn, calls models and invokes tools. A model service performs inference. The diagram shows possible integrations. Each daemon advertises the harnesses it can actually launch or attach to. The prototype readers can only inspect existing sessions.

Provider plugins can extend a daemon or a particular harness. A daemon adapter translates host operations. A harness integration maps native turn events, tool calls and approval requests for one runtime. For example, a Codex-specific tool binding belongs with the Codex integration. The permission decision and operation implementation stay in the core or the selected host.

| Layer | What a plugin owns | Manager example | Lifetime |
| --- | --- | --- | --- |
| Provider | Native hooks, authentication, tool registration and translation of native operations and events | Bind tools to the designated Manager agent and map native session IDs | One host connection or harness session |
| Core API | Portable workflows, scoped storage, action definitions and event consumers | Resolve targets, orchestrate tasks, recall memory and discover available tools | Independent of any window, with explicit host and user scope |
| UI | Panels, commands, editors and actions requiring live view state | Pinned chat, memory editor and pane selection | One window, until closed or unloaded |

Package one feature together. Let manifest metadata control installation defaults. Set `optional: true` to seed a disabled plugin and preserve subsequent user choices. For example, Parquet currently observes Paseo hooks and writes local files. In the target design its provider binding translates events, while a core consumer owns recording and retention. Recording requires explicit opt-in for the intended scope.

The host owns permission checks, native confirmation dialogs and final dispatch. Plugins declare what they offer. Register every action with an owner, scope, schema and required capability. Generate Manager tools only for actions available to the caller. Recheck access and target identity at execution. A plugin cannot grant itself access by declaring a capability.

### How a Manager turn travels

Suppose a Manager agent runs in Claude Code on Paseo and asks to inspect a Codex session on another host.

1. Paseo gives the Manager harness the authorized tools from the core catalog. Claude Code calls its model and receives a tool request.
2. The harness returns that request through the Paseo binding. The core verifies the caller, target host, session and operation.
3. The target adapter reads the session if its host supports history. The target harness need not be running if the host retains transcripts.
4. The result returns to the originating Claude Code turn. The UI and recorder receive the events allowed by their scopes.

Keep the Manager's execution host, target host, harness and model as separate fields. Changing models must not change the destination of a pending action.

### Execution boundaries

The target core routes a launch to the selected execution owner. Today hexu-ui also runs [smolvm guest jobs](agent-microvms.md#shipped-in-hexu-ui) directly. Keep that route explicit until a host advertises equivalent launch and recovery semantics.

- [Daemon mount namespaces](../guides/daemon.md#temporary-filesystem) change selected paths for a daemon tree through bwrap or systemd.
- [Workspace containment](../guides/daemon.md#per-workspace-containment) groups processes for cleanup and, where supported, resource limits. It can coexist with daemon mounts.
- A smolvm guest has its own kernel. Check workspace access and network policy separately. Host-side tool calls remain outside the guest.
- A Sortie job runs on a remote machine. Bind files, results and cleanup to the selected machine and checkout.

Record the effective policy with the session. Refuse a launch if the host cannot enforce a required boundary.

### Migrating paseo-manager

The [server entry](../../plugins/paseo-manager/index.server.ts) currently binds Paseo hooks, builds agent tools, opens the Manager store and handles requests to the window. The [client entry](../../plugins/paseo-manager/index.client.tsx) registers no UI. hexu-ui renders the pinned chat natively and [dispatches plugin actions](../../native/hexu-ui/src/manager/plugin_actions.rs). Move responsibilities incrementally so existing installations keep their chat and memory.

1. Keep the existing Paseo RPC names and tool bindings as a compatibility layer. Delegate one read operation at a time to the core. Compare replies against the current [Manager contracts](../../plugins/paseo-manager/README.md#action-reference).
2. Move orchestration and memory behind the core API. Preserve one writer per store and bind existing data to its original host. Keep the Manager agent's home host distinct from the host it acts on.
3. Register live window actions through the [plugin action interface](../reference/plugin-interface.md#actions). Keep rendering and confirmation in hexu-ui. Withdraw actions when their window closes. Return an unavailable result if the target disappears before dispatch.
4. Enable additional adapters per operation. Verify that a Paseo-hosted Manager can list authorized OpenMausBot threads while writes remain unavailable. Test that closing hexu-ui removes layout actions while headless reads still work.

For example, “show this thread in a split” needs two targets. The core reads the thread through its host adapter, then asks the selected window to split and focus the view. If the window closes, report which step succeeded. Never redirect the action to a different window or repeat a completed mutation on reconnect.

## Service contract

Adapters implement small services. The core owns dispatch and reports each operation's availability.

| Service | Operations |
| --- | --- |
| Daemon | Identify, authenticate, connect and negotiate API version |
| Agents | Create, message, interrupt, resume, fork and archive |
| Conversations | Page history, stream turns, handle tools and attachments |
| Workspaces | List and manage projects, workspaces and worktrees |
| Terminals | Create, attach, send input, resize and close |
| Files and Git | Read, write, watch, search, inspect changes and manage branches |
| Permissions | Deliver questions and approvals, return decisions |
| Providers | Discover models, effort settings, accounts and usage |
| Automation | Schedule jobs, heartbeats and triggers |
| Plugins | Discover extensions, invoke RPCs and manage subscriptions |
| Lifecycle | Discover installations, start, stop, update and diagnose |
| Events | Subscribe, replay and record |

For example, an illustrative Rust interface for the core services is:

```rust
pub trait DaemonBackend: Send + Sync {
    fn identity(&self) -> DaemonIdentity;
    fn capabilities(&self) -> Capabilities;
    fn agents(&self) -> &dyn AgentService;
    fn conversations(&self) -> &dyn ConversationService;
    fn events(&self) -> &dyn EventService;
    fn lifecycle(&self) -> Option<&dyn LifecycleService>;
}
```

Use a versioned operation catalog. Each entry declares its name, description, input and result schemas, required capability, side effects and deduplication guarantees. Generate Manager tools, plugin bindings, CLI commands, reference tables and conformance cases from those entries. For example, `agents.send` takes a target, client message ID and content, requires `agents.message` and returns a delivery receipt or an error. Validate permissions and availability again at dispatch.

A hypothetical handshake for a custom server might return:

```json
{
  "apiVersion": 1,
  "backend": "example",
  "hostId": "lab",
  "capabilities": {
    "agents.message": "native",
    "conversation.history": "adapted",
    "usage.reports": "host-provided",
    "terminal.attach": "unsupported"
  }
}
```

Native operations run directly on the server. Adapted operations preserve their semantics through translation. Host-provided operations use local services with access to the necessary data, such as reports over recorded usage. Missing capabilities default to unsupported. Hide or disable unavailable controls and return a terminal result to callers. Advertise history and live streaming independently.

Centralize the [unsupported command responses](../reference/backends.md#leave-features-out) for connected adapters. Preserve the existing offline and reconnect rules. Fail outstanding mutations on disconnect unless the server deduplicates them by ID. Restore drafts on failure and preserve any newer input. Keep local alerts and file dialogs in the host.

## Events and recording

Give each event a stable identity and preserve source ordering where available. An illustrative envelope is:

```ts
type DaemonEvent = {
  id: string;
  backend: string;
  hostId: string;
  workspaceId?: string;
  agentId?: string;
  timestamp: number; // Unix milliseconds
  sequence?: number;
  type: string;
  payload: unknown;
  native?: unknown;
};
```

Define schemas for agent creation and status, message creation, deltas and completion, tool start, output and completion, permission requests and decisions, terminal output, workspace changes, usage and plugin events. Preserve unmapped events as `backend.extension` with their original type. Retain native payloads where the recording policy permits. Apply redaction and access controls before fan-out.

Feed the [Parquet writer](../../plugins-optional/paseo-parquet/README.md#record-another-backend) from the same stream. Deduplicate replay by source identity, record gaps explicitly and keep disk writes off the UI thread. A snapshot source can report observed changes only. Mark inferred events so replay and statistics do not claim a complete history.

## Adapter evidence and open questions

Use the least invasive supported interface for each daemon. Keep process ownership independent of connection ownership.

| Adapter | Evidence and first integration |
| --- | --- |
| Paseo | Preserve existing WebSocket, relay and negotiated binary connections. Move local setup, storage paths, updates and tunnel handling behind Paseo services. |
| Ghostex | The installed CLI returned a JSON session list with global references, project fields, agent names and status. CLI help advertises chat history, messaging, creation, fork and terminal attachment. Verify reference stability, transcript pagination, delivery receipts and a live event source before advertising them. |
| OpenMausBot | The installed app has a local SQLite message store with thread IDs, timestamps, roles and typed records. Read-only inspection found user and bot text plus activity and options. Investigate a supported server API for live operations. Treat any local history reader as version-specific and read-only. |
| Custom | Offer a Rust adapter and a versioned bidirectional RPC interface over stdio or a local socket. Negotiate capabilities, correlate replies by ID, support cancellation and reject incompatible versions before dispatch. |

Require explicit local configuration to launch an external adapter. A remote address must never select an arbitrary executable. Manage only processes the host owns. Keep connection secrets out of displayed addresses, logs and persisted defaults. Selecting another connection never changes a service. Only a separate, confirmed [distribution switch](#switching-paseo-builds) may stop an external Paseo.

## Migration and verification

Land each step with a working Paseo path. Use isolated homes and ports for live tests.

### Check a Paseo round trip

Run the [switch check](../../scripts/porffor-standard-client-check.ts) from a built, unmodified upstream Paseo checkout on Linux. Use its installed dependencies, including `tsx`. Point to the unpacked managed CLI. Substitute absolute paths for both files.

```sh
node --import tsx /path/to/hexu/scripts/porffor-standard-client-check.ts --switch /path/to/hexud
```

Each order starts three daemons in sequence with one disposable home and a loopback relay. The stock CLI creates one pairing for the mobile SDK. The SDK must reconnect in protected mode and list the workspace IDs created on both builds. The same database file must survive. This checks process compatibility. A device and the OS service manager need separate tests.

### Verify the full integration

Test simultaneous starts with two windows and a CLI, core failure during a turn, expired grants during streaming and independent updates with live terminals. Exercise both switch orders with a paired phone, an incompatible database, a failed health check and a reboot. Verify the original pairing, only one active service, unchanged user plugins and both builds’ workspaces.

1. Extract domain types and operation descriptors. Compare Paseo snapshots, histories and errors against existing fixtures.
2. Share unsupported-operation handling and connection handover. Exercise disconnects, stale replies, empty pages, duplicate IDs and draft recovery with the [scripted backend](../../native/hexu-ui/src/client/backend/tests.rs).
3. Scope credentials, storage, discovery and lifecycle to the selected host. Verify external hosts cannot invoke local Paseo controls.
4. Add Ghostex session discovery and history. Test messaging in a disposable session before enabling it. Verify switching back to Paseo.
5. Implement OpenMausBot against its verified interface. Test unsupported actions and distinguish text, activity and interactive records.
6. Route Manager, plugins and recording through the catalog and event stream. Compare recorded events with source fixtures including unknown types and replay.
7. Publish the external adapter SDK with a small echo server. Run the same conformance suite against built-in and external implementations.
8. Enable concurrent hosts. Test overlapping agent IDs, independent reconnects, cache isolation and correct routing of Manager actions. Port the shared contract to mobile and web with platform-specific transports.
