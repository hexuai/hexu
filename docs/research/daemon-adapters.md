# Interchangeable agent daemons

Proposed design based on TurboPaseo revision `c6ae8dbf`. A user could connect the same window to Paseo, Ghostex, OpenMausBot or a custom server. Manager, plugins and the Parquet recorder would share the same operations and events. Start with Ghostex to test the boundary against an independently designed server.

[Interactive architecture atlas](https://maci0.github.io/turbopaseo/architecture/) · [Printable diagrams](daemon-atlas/architecture.pdf)

## Where to put the boundary

The [desktop backend contract](../reference/backends.md) already routes addresses and switches connections. Paseo provides the full daemon connection. The desktop prototype adds read-only Ghostex and OpenMausBot adapters. The [registry](../../native/tpui/src/client/backend.rs) selects one backend per link, and TPUI mobile has its own connection. A second desktop transport alone would leave Paseo-specific assumptions in replies, storage, lifecycle controls, tunnels and plugins.

Keep the window's asynchronous command and event channels. Introduce a shared domain model between those channels and the adapters. Keep the existing Paseo wire types and codecs inside the Paseo implementation. Migrate individual JSON replies in [answers.rs](../../native/tpui/src/answers.rs) to typed results before reusing them across backends.

Each host owns a connection, negotiated capabilities, credentials, outstanding requests and subscriptions. Key resources by backend, stable host ID and native resource ID. Include the connection generation on pending work. Discard late replies from superseded connections. A window can initially select one host, then subscribe to multiple independent links once IDs and caches are isolated.

### Two clients of the core

Hexu skills call the `hexu` CLI. Each command describes its arguments, effects and results. The CLI calls the same scoped operations as the UI. Keep provider selection and translation behind the core API. Preserve the selected host when an operation fails.

The stock Paseo mobile app connects to the Paseo daemon directly or through its protected relay. It can keep using the same daemon as a Hexu adapter. A desktop adapter alone cannot serve the mobile app. To expose another backend, put a Paseo-compatible gateway in front of the core. Preserve pairing, authentication, server IDs, JSON negotiation, agent sessions, permissions, notifications, subscriptions and the plugin catalog. Test reconnects and unsupported operations with a stock client before advertising support. Keep the gateway optional.

Hexu shares `~/.hexu` across components. An absolute `HEXU_HOME` changes that root. Reserve `manager/<backend>/<server-scope>/` for Manager state, built-in memory and new agent workspaces. Preserve native daemon data, existing working directories and sibling stores.

## Where plugins run

A plugin can ship components for several layers. **Manager belongs primarily at the core API layer.** Its provider component connects the agent to its tools. Its UI component presents the chat and handles requests that need a window. The green boxes show the proposed split of today's Paseo Manager.

```mermaid
flowchart TB
  subgraph UI["UI plugins · one window"]
    Chat["Manager chat and memory editor"]
    Panels["Plugin panels and actions"]
    Bridge["Trusted window bridge<br/>Layout and confirmations"]
  end
  subgraph Core["Core API · shared across windows"]
    Manager["Manager plugin<br/>Workflows, memory and target selection"]
    Router["Operation catalog and dispatch<br/>Capabilities, permissions and targets"]
    Events["Normalized events"]
    Recorder["Parquet recorder"]
    Manager -->|invoke| Router
    Events --> Recorder
    Events --> Manager
  end
  subgraph Hosts["Daemon adapters and provider plugins · one connection per host"]
    Paseo["Paseo daemon<br/>Manager compatibility plugin"]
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
  Skills["Hexu skills"] --> CLI["hexu CLI"] --> Router
  Mobile["Paseo mobile"] -->|existing protocol| Paseo
  Mobile -.-> Gateway["Proposed Paseo gateway"] -.-> Router
  Manager --> Data["Hexu home · manager subtree"]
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

The target core routes a launch to the selected execution owner. Today TPUI also runs [smolvm guest jobs](agent-microvms.md#shipped-in-tpui) directly. Keep that route explicit until a host advertises equivalent launch and recovery semantics.

- [Daemon mount namespaces](../guides/daemon.md#temporary-filesystem) change selected paths for a daemon tree through bwrap or systemd.
- [Workspace containment](../guides/daemon.md#per-workspace-containment) groups processes for cleanup and, where supported, resource limits. It can coexist with daemon mounts.
- A smolvm guest has its own kernel. Check workspace access and network policy separately. Host-side tool calls remain outside the guest.
- A Sortie job runs on a remote machine. Bind files, results and cleanup to the selected machine and checkout.

Bind files, Git, subprocesses, PTYs and language servers to the same execution target. Keep confirmation separate from enforcement. See the [DeepSeek Harness comparison](plugins/deepseek-harness.md#carry-into-the-shared-core) for acceptance tests. Record the effective policy with the session. Refuse a launch if the host cannot enforce a required boundary.

### Migrating paseo-manager

The [server entry](../../plugins/manager/index.server.ts) currently binds Paseo hooks, builds agent tools, opens the Manager store and handles requests to the window. The [client entry](../../plugins/manager/index.client.tsx) registers no UI. TPUI renders the pinned chat natively and [dispatches plugin actions](../../native/tpui/src/manager/plugin_actions.rs). Move responsibilities incrementally so existing installations keep their chat and memory.

1. Keep the existing Paseo RPC names and tool bindings as a compatibility layer. Delegate one read operation at a time to the core. Compare replies against the current [Manager contracts](../../plugins/manager/README.md#action-reference).
2. Move orchestration and memory behind the core API. Preserve one writer per store and bind existing data to its original host. Keep the Manager agent's home host distinct from the host it acts on.
3. Register live window actions through the [plugin action interface](../reference/plugin-interface.md#actions). Keep rendering and confirmation in TPUI. Withdraw actions when their window closes. Return an unavailable result if the target disappears before dispatch.
4. Enable additional adapters per operation. Verify that a Paseo-hosted Manager can list authorized OpenMausBot threads while writes remain unavailable. Test that closing TPUI removes layout actions while headless reads still work.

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

Feed the [Parquet writer](../../plugins/parquet/README.md#record-another-backend) from the same stream. Deduplicate replay by source identity, record gaps explicitly and keep disk writes off the UI thread. A snapshot source can report observed changes only. Mark inferred events so replay and statistics do not claim a complete history.

## Adapter evidence and open questions

Use the least invasive supported interface for each daemon. Keep process ownership independent of connection ownership.

| Adapter | Evidence and first integration |
| --- | --- |
| Paseo | Preserve existing WebSocket, relay and negotiated binary connections. Move local setup, storage paths, updates and tunnel handling behind Paseo services. |
| Ghostex | The installed CLI returned a JSON session list with global references, project fields, agent names and status. CLI help advertises chat history, messaging, creation, fork and terminal attachment. Verify reference stability, transcript pagination, delivery receipts and a live event source before advertising them. |
| OpenMausBot | The installed app has a local SQLite message store with thread IDs, timestamps, roles and typed records. Read-only inspection found user and bot text plus activity and options. Investigate a supported server API for live operations. Treat any local history reader as version-specific and read-only. |
| Custom | Offer a Rust adapter and a versioned bidirectional RPC interface over stdio or a local socket. Negotiate capabilities, correlate replies by ID, support cancellation and reject incompatible versions before dispatch. |

Require explicit local configuration to launch an external adapter. A remote address must never select an arbitrary executable. Manage only processes the host owns. Keep connection secrets out of displayed addresses, logs and persisted defaults. Switching to an external daemon must never start, stop or update local Paseo.

## Migration and verification

Land each step with a working Paseo path. Use isolated homes and ports for live tests.

1. Extract domain types and operation descriptors. Compare Paseo snapshots, histories and errors against existing fixtures.
2. Share unsupported-operation handling and connection handover. Exercise disconnects, stale replies, empty pages, duplicate IDs and draft recovery with the [scripted backend](../../native/tpui/src/client/backend/tests.rs).
3. Scope credentials, storage, discovery and lifecycle to the selected host. Verify external hosts cannot invoke local Paseo controls.
4. Add Ghostex session discovery and history. Test messaging in a disposable session before enabling it. Verify switching back to Paseo.
5. Implement OpenMausBot against its verified interface. Test unsupported actions and distinguish text, activity and interactive records.
6. Route Manager, plugins and recording through the catalog and event stream. Compare recorded events with source fixtures including unknown types and replay.
7. Publish the external adapter SDK with a small echo server. Run the same conformance suite against built-in and external implementations.
8. Enable concurrent hosts. Test overlapping agent IDs, independent reconnects, cache isolation and correct routing of Manager actions. Port the shared contract to mobile and web with platform-specific transports.
