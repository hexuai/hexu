# TPUI plugin interface

TPUI runs plugins via an internal interface; adapters translate each plugin SDK so UI and Manager stay SDK-agnostic. To build/port plugins, see [plugin UI guide](../../native/tpui/skills/tpui-plugin/SKILL.md) or [examples](../../examples/plugins/README.md). This reference is for TPUI maintainers.

## Parts

```mermaid
flowchart LR
  Plugin -- SDK calls --> Adapter
  Adapter --> Runtime[Runtime and elements]
  Runtime -- JSON output --> TPUI
  TPUI -- JSON input --> Runtime
  Manager -- list, describe, run --> TPUI
```

Files in `scripts/plugin-host`:
- [runtime.js](../../scripts/plugin-host/runtime.js): run state, hooks, places, requests, actions
- [elements.js](../../scripts/plugin-host/elements.js): elements, styles, React Native names
- [query.js](../../scripts/plugin-host/query.js), [zod.js](../../scripts/plugin-host/zod.js): TanStack Query and zod shims
- [tpui.js](../../scripts/plugin-host/tpui.js), [paseo.js](../../scripts/plugin-host/paseo.js), [dsh.js](../../scripts/plugin-host/dsh.js): adapters
- [main.js](../../scripts/plugin-host/main.js): TPUI entrypoints

[build-porffor-plugin-so.mjs](../../scripts/build-porffor-plugin-so.mjs) bundles/compiles host + plugin; [plugin_aot.rs](../../native/tpui/src/plugin_aot.rs) loads the shared library and defines Rust JSON types.

## Manifest

One `paseo-plugin.json` describes each package. A package can contribute at several [layers](../research/daemon-adapters.md#where-plugins-run). The source directory, installation default and runtime permissions are independent.

| Field | Consumer | Contract |
| --- | --- | --- |
| `id` | Launcher, daemon, TPUI | Stable installed directory, config key and RPC identity. Bundled IDs match `^[a-z][a-z0-9-]*$` and must be unique. |
| `name`, `description`, `icon`, `media` | Paseo catalog | Display metadata. Release staging copies the icon and omits promotional media. |
| `requirements` | Paseo | Compatibility ranges for daemon and app. |
| `optional` | TurboPaseo launcher | Boolean, default false. True seeds a disabled entry. [Updates](../guides/daemon.md#bundled-plugins) preserve user choices. Paseo's separate `required` setting controls daemon failure policy. |
| `bundleVersion` | TPUI and launcher | Nonnegative integer, default 0. Orders embedded Manager copies during migration. |
| `managerSummary` | Manager server | Declares a [headless summary](plugin-summaries.md). |
| `managerActions` | TPUI client host | Describes or hides [live actions](#actions). Only DSH routes create actions from metadata alone. |

[Staging](../../scripts/stage-bundled-plugins.ts) and client compilation [validate TurboPaseo fields](../../scripts/plugin-host/metadata.mjs). Staging writes opt-in bundles to `plugins/.<id>` so older launchers skip them. Current launchers accept that hidden name only when it matches the manifest ID and `optional` is true. The installed directory always uses the ID.

## Paseo mobile compatibility

The stock iOS and Android app uses the Paseo JSON connection directly or through a protected relay. Keep server identity, pairing, plugin IDs, RPC names and event shapes stable. The desktop [local readers](backends.md#local-session-history) expose no mobile endpoint.

- The daemon checks `requirements.paseo` and compiles the enabled package. The app checks `requirements.app`, falling back to `requirements.paseo`, before loading the JavaScript bundle. Preserve catalog hashes across cache hits.
- Ship `index.client.ts` or `index.client.tsx` for the stock client. A dual package may add a TPUI entry. Native shared libraries and DSH routes have no stock mobile loader.
- A server-only package can offer RPCs and tools without a mobile panel. Manager’s placeholder client leaves the pinned chat to TPUI.

The [integration check](../../scripts/porffor-mobile-plugins-check.ts) compiles staged clients with Hermes and exercises catalog, RPC and subscription behavior against an isolated daemon. It does not render device UI.

## Bundled surfaces

The daemon runs enabled server entries. A compiled client contributes only while loaded. [Summary adapters](plugin-summaries.md#initial-plugin-coverage) can read selected state without a window.

| Source | Live surface | Boundary to check |
| --- | --- | --- |
| `alias` | Slash command and alias settings | Expansions can contain private text. Prefer the names-only summary for inventory. |
| `cleanup` | Stuck agents and missing paths | Confirm purges and project deletion against the selected host. |
| `cua-driver` | Desktop target and takeover | Screen previews and raw input stay outside Manager actions. |
| `daybreak` | Composer toggle | Scope changes to the selected Codex conversation. |
| `manager` | Native pinned chat, placeholder client | One connected TPUI window handles dynamic actions. |
| `parquet` | Server events and external writer | Opt-in recording retains unencrypted conversation data. |
| `sortie` | Remote jobs, logs and terminals | Load probes can wake a host. Treat them as changes. |
| `subscriptions` | Accounts, usage and switching | Keep sign-in challenges and credentials in the account UI. |
| `visual-ask` | Agent tool and native prompt | Match responses to the pending request. |
| `yolo` | Approval mode and history | Automatic approval affects the whole daemon. |

## Adapters

TPUI compiles the first matching entry in a plugin folder:
- `index.tpui.tsx` / `.ts` → `tpui.js` (`tpui/plugin`, types in [tpui.d.ts](../../scripts/plugin-host/tpui.d.ts))
- `index.client.tsx` / `.ts` / `.jsx` / `.js` → `paseo.js` (`@getpaseo/plugin/client`, React Native)
- `package.json` `exports["./client"]` with `dsh.client` → `dsh.js` (DeepSeek Harness, React + HTML)

The daemon loads `index.server.ts` or `index.server.tsx`. A server-only plugin needs no compiled client.

### DSH plugins

Only the browser half runs (no DSH host); the plugin's Paseo server MUST answer:
- `dsh.fetch` (`url`, `method`, `body` → `status`, `json`) from `fetch`
- `dsh.settings.read` (`id` → `value`, `revision`) from `ctx.configForms.get(id)`
- `dsh.settings.mutate` (`id`, `ops` → same as `read`) on setting change

Visible slots: `main`, `sidebar.panellist`, `conversation.composer.dock`, `plugins.row.config`. Other slots drop (error if no valid entries remain). Missing services/modules error naming the missing item. Stylesheets support single-class rules only: colors, text/gap sizes, border radius, font weight, flex direction.

## A run

TPUI sends one JSON input and receives one JSON output synchronously (never waits; request answers arrive in a later run):
- **Input:** `event`, `answers`, permitted agents, workspaces, settings, theme.
- **Output:** per-place UI trees, commands, `effects` (requests, toasts, opened pages, answers).

## Add an adapter

Imported by `main.js` as `plugin-adapter`:
1. Re-export `runtime.js` and `elements.js` plus SDK exports.
2. Register plugin contributions into `runtime.js` places (`__screens`, `__settingsScreens`, `__composerItems`, etc.).
3. Map server requests to `__call(name, input)`.
4. Expose capabilities via `__offerAction` (Manager needs zero adapter-specific code).
5. Export `createPluginContext()`, `listCommands()`, `surfaceProps(input)`.
6. Wire adapter selection in `build-porffor-plugin-so.mjs` and entry detection in `plugin_aot.rs` (`find_client_entry`).

## Actions

Manager tool `manager_plugin_actions` lists, describes, and invokes loaded plugins' actions dynamically (no Manager changes on new/recompiled plugins).

Action fields: `id` (unique per plugin, 1–300 characters, no surrounding whitespace), `title`, `description`, `effect` (`read` or `change` for anything not known read-only), `input` (JSON Schema).

Registration:
- Direct (`tpui/plugin`): `tpui.action`.
- Paseo adapter (automatic): `defineRpc` in code that the client imports (request + zod schema); `defineSettings` excl. device settings (`settings.ID.read`, `settings.ID.change` preserving omitted fields); commands/slash commands (text args).
- DSH adapter: settings same as Paseo; routes declared via `managerActions` (`"route": "POST /notes"`, `title`, `input`).

`paseo-plugin.json` `managerActions` augments metadata (ignored by Paseo):

```json
{
  "managerActions": {
    "notes.list": { "description": "List the notes.", "effect": "read" },
    "notes.sign-in": { "hidden": true }
  }
}
```

Hide actions returning secrets or images. `hidden` affects Manager discovery and execution only. Plugin code can still call the underlying function. Conflicting registrations make that ID unavailable to Manager until only one remains.

The [bundled Subscriptions policy](../../scripts/stage-subscription-import.ts) keeps credential entry, imports and raw login state in the account UI. Manager can inspect [summarized account state](plugin-summaries.md#initial-plugin-coverage).

An explicit `change` in code wins over a manifest `read`. Settings writes always count as changes. DSH routes use an uppercase verb and a local path. Only GET can declare `read`. The input schema describes the request to Manager. Handlers must validate actual values and enforce authorization.

### Messages

TPUI and the compiled client exchange local events. The Paseo wire protocol stays unchanged.

1. List or inspect with `{"kind":"describe","call":7}`. The reply contains `output.actions`.
2. Before execution, include `"check":"notes.list"` in that request. Only the unique matching registration records call 7 and returns `checkedCall: 7` in its descriptor. Each registration retains up to 16 outstanding checks.
3. TPUI validates the effect and confirms the plugin is still available. It sends `{"kind":"act","id":"notes.list","call":8,"checkedCall":7,"input":{}}`. The registration consumes the check before invocation. The answer carries call 8 and either output or an error.

Removal, replacement, replay and eviction invalidate the check. Native client ABI v2 separates checked libraries from v1 in the cache. Recompile older native clients. A check binds only this dispatch. It does not authorize a later request.

### Safety and limits

- TPUI queries `effect` before each run: refuses `change` without `confirm: true`; `dryRun: true` skips execution.
- `effect` is author-asserted; TPUI cannot verify `read` has no side effects.
- Timeouts: 10 s describe, 80 s act (on timeout, Manager is told to check state because action may still complete).
- Libraries compiled pre-actions do not answer (`list` reports under `didNotAnswer`; recompile).
- Manager preserves schema field names, strips sensitive fields from previews and results, marks returned data untrusted and caps action data at 32 KiB.
- Requires client-running compiled plugin (**Settings → Plugins → Run compiled plugins** on, exactly one connected TPUI window, Linux only). Otherwise use [summaries](plugin-summaries.md).
