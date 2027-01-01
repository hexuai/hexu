# Interchangeable agent daemons

Proposal beyond the [1.0 gateway](../architecture.md) and [planned 1.1+ changes](../roadmap.md#hexu-11-gateway-evolution). One window could connect to Paseo, Ghostex, OpenMausBot and custom servers. Manager, plugins and Parquet could share host operations and events.

[Interactive architecture atlas](https://hexu.ai/architecture/) · [Trace 1.0 connections](https://hexu.ai/architecture/hosts.html)

## Where to put the boundary

Today the [desktop contract](../reference/backends.md) routes addresses and switches connections. The [registry](https://github.com/hexuai/hexu-ui/blob/main/src/client/backend.rs) selects one backend per link. Paseo supports full connections. Prototype Ghostex and OpenMausBot readers only inspect existing sessions. Mobile connects separately.

Adding a transport leaves Paseo assumptions in replies, storage, lifecycle, tunnels and plugins. Instead, put a shared model between asynchronous window command/event channels and adapters. Confine Paseo wire types and codecs to its adapter. Type each [JSON reply](https://github.com/hexuai/hexu-ui/blob/main/src/answers.rs) before sharing it.

- Each host owns its connection, negotiated capabilities, credentials, requests and subscriptions.
- Key resources by backend, stable host ID and native ID. Tag pending work by connection generation. Discard superseded replies.
- Start with one selected host per window. Isolate IDs and caches before subscribing to independent links simultaneously.

## Process model

[In 1.0](../architecture.md#managed-host), `hexu start` launches `hexu-server`. Its Tokio gateway forwards traffic and supervises private `hexu-paseo`, which handles protocol, admission, schedules and plugin state.

Proposed responsibilities per host

- **Clients** · `hexu-ui` and `hexu` independently select hosts and share scoped operations, bindings and value types. Windows merge results by origin. Skills call the CLI.
- **Core** · Ship independently. Route commands, enforce grants and publish scoped events. Move shared operations and schedules here as contracts stabilize.
- **Backends** · Own agents, sessions and terminals independently of core restarts. Reattach to existing daemons, including upstream Paseo directly. Supervise only explicitly managed installations.
- **Hosted servers** · Use authenticated TLS directly to the host API. Isolate tenant identities and storage. Operators update servers. `hexu-cloud` handles accounts, billing and provisioning outside the session API.

Once multiple managed implementations exist, add backend selection to common commands. Describe each command’s arguments, effects and results. Keep provider selection and translation behind the API. Preserve host selection on failure. Starting a backend never authorizes takeover. [Confirm switches](#switching-paseo-builds) when another build owns the home.

Only the core commits Manager state, grants and schedules. Lock exclusively before opening stores for writing. Concurrent clients connect to the holder. Maintain one writer during plugin transfers. After crashes, recover stores before accepting work. Stale clients reconnect and renegotiate. Windows own view state.

### State and installation identity

Share `~/.hexu` unless overridden by absolute `HEXU_HOME`. Separate installation names from storage keys.

- `~/.hexu/<backend>/` · Register stable names excluding shared stores. Never derive names from addresses or arbitrary input.
- Stock `paseo` and managed `hexu-paseo` share key `paseo`. Preserve `~/.hexu/paseo` as a link to the existing home, including default `~/.paseo` or overrides. Keep native data and working directories intact.
- `manager/<backend>/<server-scope>/` · Reserve for Manager state, built-in memory and new agent workspaces. Preserve scope across upgrades and switches. Never replace sibling stores.

### Direct connections and pairing

One independently versioned Paseo adapter serves both builds. Start with JSON and enable advertised extensions. Desktop and CLI could load it on demand without a local core. Direct mode uses daemon grants and cannot write core state. Never silently bypass failures or denials, update external daemons or auto-install Manager on them.

Keep `hexu pair` and `relay.paseo.sh` Paseo-only. The stock phone app connects directly or through the existing relay. A second server control connection displaces the first on that route. Preserve `server-id`, `daemon-keypair.json`, routes, device grants and relay settings in the Paseo home. Retain [identity and pairing during gateway migration](../roadmap.md#hexu-11-gateway-evolution).

**A terminating core can read traffic.** Scope backend credentials. Bind revocable grants to device, backend and operation. Check at dispatch and throughout subscriptions. Revoke streams on sign-out. Reject forwarding that grants owner privileges. Direct terminals need separate authorization and reachability. Core-only relay pairing routes terminal streams through the core.

Consider a hexu relay only if direct access proves insufficient. Defer mobile gateway work. Any future gateway must exclude already paired Paseo sessions and preserve pairing, authentication, server IDs, JSON negotiation, sessions, permissions, notifications, subscriptions and plugin discovery. Test reconnects and unsupported operations with a stock client.

### Switching Paseo builds

Offer identical reversible distribution switches in app and CLI. Preserve one logical server’s Manager scope, home and listener (normally `~/.paseo` and port 6767). Concurrent instances need distinct homes, identities and listeners.

1. Resolve both executables and service owners by installation path. A `paseo` alias may target hexu.
2. Before stopping anything, inspect `paseo.db` read-only. Check bidirectional schema, configuration and plugin compatibility. Explain and refuse unknown or irreversible transitions.
3. List agents, turns and terminals in use. Wait by default. Require explicit interruption permission and a one-time external service switch grant. Recheck ownership and activity before stopping.
4. Lock the switch. Journal command, service and autostart settings. Disable automatic restart. Stop through the current daemon’s service or command. Verify home and listener are free. Start the candidate there. Never replace upstream binaries or grant ongoing supervision.
5. Verify readiness, identity, workspace access and enabled relay recovery before committing. Preserve autostart policy.
6. On failure, stop the candidate, restore settings and restart the original. **If exclusive ownership is uncertain, halt and report recovery steps.**

### Independent upgrades

Extend `hexu update --only` and `hexu rollback --only` beyond 1.0’s three targets. Each program, adapter, plugin and data pack needs a stable ID, artifact, version, release tag, compatibility manifest and rollback target. Aliases and private libraries follow owners. Show installed, selected and running versions separately.

Keep `hexu-paseo-*` helpers with Paseo. Define portable request/event contracts per shared service. Migrate one adapter at a time. Retain Paseo until replacements support its features and can resume or drain streams.

- **CLI, desktop, core, adapters and managed launchers** · Resolve versioned paths on launch. Upgrade external backends with their own tools.
- **`hexu-paseo-daemon` and `hexu-paseo-worker`** · Version their control protocol. Replace workers through verified handoff. Defer supervisor changes risking active work.
- **`hexu-paseo-terminal-worker`** · New terminals use selected release. Existing PTYs retain worker, shell integration and native library until exit.
- **`hexu-paseo-speech-worker`, `hexu-paseo-transcribe`, dictation and model packs** · Expose dictation via a stream API serving multiple backends. Pin compatible workers and models per recording through completion. Clients retain capture and consent.
- **`hexu-paseo-plugin-compiler`, plugins and skill packs** · Resolve versions by manifest independently of install defaults. Check compiler, provider, core and UI compatibility. Activate matching entries together until contracts negotiate independently. Preserve settings, grants, data and opt-outs.

Negotiate protocol ranges and capabilities at every boundary. Give legacy daemons tested profiles. Verify bidirectional compatibility across current and three previous releases, including retained formats. Before activation, reject incompatibilities with installed version, required range and remedy. Defer if rollback risks data. Never silently upgrade or restart another target. Retain in-use files.

Preserve the 1.0 gateway/Paseo bundle’s `--unpack` and backend CLI entry points. Journal service, alias and release pointers to restore the running bundle on migration failure.

## Where plugins run

**Manager belongs primarily in the core API.** A feature can package multiple components. Proposed integrations follow.

```mermaid
flowchart TD
  subgraph UI["UI plugins · one window"]
    Chat["Manager chat and memory editor"]
    Panels["Plugin panels and actions"]
    Bridge["Trusted window bridge · Layout and confirmations"]
  end
  subgraph Core["Proposed host operations (after 1.0)"]
    Manager["Manager plugin · Workflows, memory and target selection"]
    Router["Operation catalog and dispatch · Capabilities, permissions and targets"]
    Events["Normalized events"]
    Recorder["Parquet recorder"]
    Manager -->|invoke| Router
    Events --> Recorder
    Events --> Manager
  end
  subgraph Hosts["Daemon adapters and provider plugins · one connection per host"]
    Paseo["Paseo adapter · Manager compatibility plugin"]
    Ghostex["Ghostex service"]
    Mausbot["OpenMausBot service"]
    Custom["Custom daemon"]
  end
  subgraph Runtime["Coding harnesses · selected per agent"]
    Binding["Harness integration · Launch or attach, stream turns, expose allowed tools"]
    Codex["Codex"]
    Claude["Claude Code"]
    OpenCode["OpenCode"]
    Binding --> Codex & Claude & OpenCode
  end
  Skills["hexu skills"] --> CLI["hexu CLI"] --> Router
  Client["hexu-ui"] --> Router
  Mobile["Paseo mobile"] -->|Direct or paired relay| Active["Paseo protocol endpoint"]
  Paseo --> Active
  Manager --> Data["hexu home · manager subtree"]
  Chat --> Manager
  Panels -->|declare actions| Router
  Router -->|window action| Bridge
  Router -->|host operation| Hosts
  Hosts -.->|native events| Events
  subgraph Execution["Execution policy · launch-capable hosts"]
    Native["Host process"]
    Scoped["Linux mount namespaces · systemd slices or cgroup v2"]
    Guest["smolvm guest · Workspace and network policy"]
    Remote["Sortie remote VM"]
  end
  Hosts -->|choose execution environment| Execution
  Execution -->|start or attach| Binding
  Binding -.->|turn events and tool calls| Hosts
  Codex & Claude & OpenCode --> Models["Model services · local or remote inference"]
  classDef manager fill:#e2f4eb,stroke:#237453,color:#153e30
  class Chat,Manager,Paseo manager
```

Daemons manage sessions and advertise launchable or attachable harnesses. Harnesses run turns, invoke tools and call model services for inference. Adapters translate host operations. Harness integrations map runtime events, calls and approval requests (e.g. Codex tool bindings). Permission decisions and implementations remain with the core or selected host.

| Layer and lifetime | Plugin duties | Manager |
| --- | --- | --- |
| Provider per daemon connection or harness session | Hooks, authentication, tool registration, native operation/event translation | Bind designated agent tools, map native session IDs |
| Core API per user and host, independent of windows | Portable workflows, scoped storage, actions, event consumers | Resolve targets, coordinate tasks, recall memory, discover tools |
| UI per window until close or unload | Panels, commands, editors, live actions | Pinned chat, memory editor, pane selection |

Manifest defaults seed `optional: true` plugins disabled. Preserve later choices. Parquet currently writes local files from Paseo hooks. Proposed provider bindings translate events for core recording and retention. Require explicit recording opt-in per scope.

Register each declared action’s owner, scope, schema and capability. Declarations confer no access. Generate only caller-available Manager tools. The host owns authorization, native confirmations and dispatch. Recheck access and target identity at execution.

### How a Manager turn travels

1. On Paseo, Manager’s Claude Code harness receives authorized catalog tools and calls its model. The model requests a remote Codex session.
2. The Paseo binding forwards the request. The core verifies caller, target host, session and operation.
3. If history is supported, the target adapter reads it. Retained transcripts allow reads with the target harness stopped.
4. Return results to the originating Claude Code turn. Scope UI and recorder events independently.

Store execution host, target host, harness and model separately. Changing models must not redirect pending actions.

### Execution boundaries

Route launches to the selected execution owner. Keep [direct hexu-ui smolvm jobs](agent-microvms.md#shipped-in-hexu-ui) explicit until hosts advertise equivalent launch and recovery.

- [Daemon mounts](../guides/daemon.md#temporary-filesystem) remap selected tree paths via bwrap or systemd.
- [Workspace containment](../guides/daemon.md#per-workspace-containment) groups processes for cleanup and supported limits. It can coexist with mounts.
- smolvm guests have separate kernels. Check workspace and network policies independently. Host tools run outside guests.
- Bind remote Sortie files, results and cleanup to the selected machine and checkout.

Record effective policy per session. Reject launches lacking required enforcement.

### Migrating the Manager plugin

Today the [server](../../plugins/manager/index.server.ts) binds Paseo hooks, builds tools, opens storage and handles window requests. The [client](../../plugins/manager/index.client.tsx) registers no UI. `hexu-ui` renders pinned chat and [dispatches actions](https://github.com/hexuai/hexu-ui/blob/main/src/manager/plugin_actions.rs).

Preserve existing chat and memory throughout migration.

1. Retain Paseo RPC names and tool bindings. Delegate reads individually, comparing [current contracts](../../plugins/manager/README.md#action-reference).
2. Move orchestration and memory behind the core API. Keep one writer per store and original host associations. Distinguish Manager’s home and target hosts.
3. [Register live actions](../reference/plugin-interface.md#actions). Keep rendering and confirmation in hexu-ui. Withdraw actions on window close. Return unavailable if targets vanish before dispatch.
4. Enable adapters per operation. Test Paseo Manager listing authorized OpenMausBot threads without writes. Closing hexu-ui must remove layout actions while preserving headless reads.

For “show this thread in a split,” read via the host adapter, then ask the selected window to split and focus. Report partial success on closure. Never redirect windows or repeat completed mutations on reconnect.

## Service contract

Adapters implement services. The core dispatches and reports availability per operation.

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

Illustrative Rust interface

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

Version catalog entries with name, description, input/result schemas, capability, side effects and deduplication guarantees. Generate Manager tools, plugin bindings, CLI commands, reference tables and conformance cases. Recheck permissions and availability at dispatch.

`agents.send` requires `agents.message`, takes target, client message ID and content, and returns a delivery receipt or error.

Example custom handshake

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

- Native operations run server-side. Adapted operations translate without semantic change. Host-provided operations use accessible local data (e.g. recorded usage reports).
- Advertise history and streaming separately. Missing capabilities mean unsupported. Hide or disable unavailable controls and return terminal results. Centralize [connected adapter responses](../reference/backends.md#leave-features-out).
- Preserve offline/reconnect rules. Fail pending mutations on disconnect unless servers deduplicate by ID. Restore drafts without losing newer input. Keep alerts and file dialogs on the local host.

## Events and recording

Use stable event IDs and preserve available source ordering.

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

Define schemas for agent creation/status, message creation/deltas/completion, tool start/output/completion, permission requests/decisions, terminal output, workspace changes, usage and plugin events. Preserve unmapped events with their original type under `backend.extension`. Retain native payloads only as recording policy permits. Redact and enforce access before fan-out.

Feed [Parquet](../../plugins/parquet/README.md#record-another-backend) from this stream. Deduplicate replay by source identity, record gaps and write off the UI thread. Snapshots report observed changes only. Mark inferences so replay and statistics reflect incomplete history.

## Adapter evidence and open questions

Prefer minimally invasive supported interfaces. Separate process and connection ownership.

- **Paseo** · Preserve WebSocket, relay and negotiated binary links. Encapsulate local setup, storage paths, updates and tunnels in Paseo services.
- **Ghostex** · Installed CLI listed JSON sessions with global references, projects, agent names and status. Help advertises history, messaging, creation, fork and terminal attachment. Verify stable references, transcript pagination, receipts and live events before advertising them.
- **OpenMausBot** · Read-only SQLite inspection found thread IDs, timestamps, roles, typed user/bot text, activity and options. Keep local readers version-specific and read-only. Investigate supported live APIs.
- **Custom** · Offer Rust adapters and versioned bidirectional RPC over stdio or local sockets. Negotiate capabilities, correlate replies by ID, support cancellation and reject incompatible versions before dispatch.

Require explicit local launch configuration for external adapters. Remote addresses must never select arbitrary executables. Manage only owned processes. Exclude secrets from displayed addresses, logs and persisted defaults. Changing connections never changes services. Only a separate [confirmed switch](#switching-paseo-builds) may stop external Paseo.

## Migration and verification

Keep Paseo working at every step. Isolate live test homes and ports.

### Check a Paseo round trip

Run the [switch check](https://github.com/hexuai/hexu-server/blob/main/scripts/porffor-standard-client-check.ts) from a built, unmodified upstream Linux Paseo checkout with dependencies including `tsx` installed. Use absolute script and installed managed launcher paths.

```sh
node --import tsx /path/to/hexu-server/scripts/porffor-standard-client-check.ts --switch /path/to/hexu-server
```

Each order runs three sequential daemons sharing one disposable home and loopback relay. Stock CLI pairs the mobile SDK once. Require protected SDK reconnection, workspace IDs from both builds and the same database file. Test physical devices and OS services separately.

### Verify the full integration

Test two windows and CLI starting simultaneously, mid-turn core failure, grants expiring mid-stream and independent updates with live terminals. Exercise both switch orders with paired phone, incompatible database, failed health check and reboot. Verify original pairing, one active service, unchanged user plugins and both builds’ workspaces.

1. Extract domain types and operation descriptors. Compare Paseo snapshots, histories and errors with existing fixtures.
2. Share unsupported responses and handover. [Script](https://github.com/hexuai/hexu-ui/blob/main/src/client/backend/tests.rs) disconnects, stale replies, empty pages, duplicate IDs and draft recovery.
3. Scope credentials, storage, discovery and lifecycle by host. Verify external hosts cannot invoke local Paseo controls.
4. Add Ghostex discovery and history. Test messaging in disposable sessions before enabling. Verify return to Paseo.
5. Implement verified OpenMausBot interface. Test unsupported actions and distinguish text, activity and interactive records.
6. Route Manager, plugins and recording through catalog and events. Compare recordings against fixtures including unknown types and replay.
7. Publish external adapter SDK and small echo server. Run identical conformance tests on built-in and external adapters.
8. Enable concurrent hosts. Test overlapping agent IDs, independent reconnects, isolated caches and Manager routing. Port the contract to mobile and web using platform-specific transports.
