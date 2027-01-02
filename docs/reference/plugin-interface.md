# `hexu-ui` plugin interface

Adapters translate plugin SDKs into a common interface for UI and Manager while preserving two-way compatibility with upstream Paseo daemons and apps. To build a plugin, see [Write and ship a plugin](../guides/writing-plugins.md). For UI porting details, see the [plugin UI guide](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md).

## Parts

```mermaid
flowchart LR
  Plugin["Plugin"] -->|SDK calls| Adapter["Client SDK adapter"]
  Adapter --> Runtime["Runtime and elements"]
  Runtime -->|JSON output| UI["hexu-ui"]
  UI -->|JSON input| Runtime
  Manager["Manager"] -->|List, describe, run| UI
```

Files in `hexu-server/scripts/plugin-host`:
- [runtime.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/runtime.js): run state, hooks, places, requests, actions
- [elements.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/elements.js): elements, styles, React Native names
- [query.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/query.js), [zod.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/zod.js): TanStack Query and zod shims
- [hexu.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/hexu.js), [paseo.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/paseo.js), [dsh.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/dsh.js): adapters
- [headless-entry.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/headless-entry.js): Manager bridge entry for server-only plugins
- [main.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/main.js): `hexu-ui` entrypoints

[build-porffor-plugin-so.mjs](https://github.com/hexuai/hexu-server/blob/main/scripts/build-porffor-plugin-so.mjs) bundles/compiles host + plugin; [plugin_aot.rs](https://github.com/hexuai/hexu-ui/blob/main/src/plugin_aot.rs) loads the shared library or WASM UI module and defines Rust JSON types; `hexu-plugin-api` (`adapters.rs`) classifies package roles purely from reconciled metadata and a relative file inventory without executing plugin code.

## Dual-compatible manifest specification

### Manifest files and fail-closed reconciliation

Daemons (`hexu-paseo` and upstream Paseo) load `paseo-plugin.json`. The Hexu CLI and [repository installer](../guides/external-plugins.md#repository-layout) accept either `hexu-plugin.json` or `paseo-plugin.json` (each must be a regular JSON file `<= 256 KiB`, never a symbolic link):

- **Fail-closed conflict rejection:** If both `hexu-plugin.json` and `paseo-plugin.json` exist in the same plugin folder, their parsed JSON content MUST be identical. Any difference fails discovery and installation immediately (`conflicting plugin manifests`) without loading plugin code.
- **Installer materialization:** When a repository ships only `hexu-plugin.json`, `hexu plugin add` copies or links it as `paseo-plugin.json` in the installed plugin directory so the daemon can load it without mutating the source checkout.
- **Direct upstream Paseo install:** To work with `paseo plugin install` on stock Paseo without going through the Hexu installer, ship `paseo-plugin.json` directly (or keep both files identical in CI).

### Manifest fields

Keep standard Paseo fields accurate and place Hexu additive metadata at the top level. Stock Paseo's manifest loader strips unknown top-level keys without error, whereas unknown keys inside `requirements` trigger warnings.

| Field | Required | Scope | Rules and behavior |
| --- | --- | --- | --- |
| `id` | Yes | Standard | Bare slug matching `^[a-z][a-z0-9-]*$`, `<= 128` bytes, `paseo` reserved. Must be globally unique, match `managerSummary.id` when declared, and stay stable across upgrades. |
| `name` | Recommended | Standard | Non-empty trimmed display name with no ASCII control characters. |
| `version` | Recommended | Additive | Non-empty trimmed package version string (validated by CLI discovery; ignored by stock Paseo daemon). |
| `description` | Recommended | Standard | Non-empty trimmed one-line summary of what the plugin does. |
| `license` | Recommended | Additive | SPDX license identifier (for example `"MIT"` or `"Apache-2.0"`) for package auditing and catalogs. |
| `repository` | Recommended | Additive | Canonical source repository URL (or `{ "type", "url" }`) for provenance and review. |
| `icon` | Optional | Standard | Package-relative `.png` path (forward slashes; no leading `/`, `..`, `\`, `:`, `?`, `#`, or control chars). |
| `media` | Optional | Standard | Array of package-relative asset paths or `https://` screenshot URLs. |
| `requirements.paseo` | Recommended | Standard | Valid npm semver range (for example `">=0.23.0"`). Applies to daemon and app unless `requirements.app` is also set. Omitting it falls back to legacy `<0.8.0` and fails compatibility checks on current daemons. |
| `requirements.app` | Optional | Standard | Valid npm semver range for the Paseo app when app and daemon minimum versions differ. Do not add non-standard keys inside `requirements`. |
| `permissions` | Optional | Additive | Human-readable permission summaries displayed at discovery/install time. Advisory metadata only (not a sandbox); server RPC authorization is enforced by `permissions` on `defineRpc` / `defineSubscription`. |
| `managerSummary` | Optional | Additive | `{ "id": "<plugin-id>", "description": "<= 240 chars>" }` declaring headless read-only summaries via `manager.summary`. See [plugin-summaries.md](plugin-summaries.md). |
| `managerActions` | Optional | Additive | Map of `<actionId>` → action metadata (`title`, `description`, `effect`, `hidden`, `rpc`, `route`, `input`). See [Actions](#actions) and [Manager action metadata](#manager-action-metadata). |
| `wasm` | Optional | Additive (Hexu) | Strict object `{ "abi": 1, "ui"?: "<rel>.wasm", "server"?: "<rel>.wasm" }`. Requires `abi === 1`, at least one role (`ui` or `server`), and relative `.wasm` paths (no `:`, `\`, control chars, `.`, `..`, or empty segments). Mutually exclusive with `build`; never falls through to script entries. |
| `build` | Optional | Standard | Non-empty array of non-empty argv string arrays (for example `[["cargo", "install", "--locked", "--path", "server"]]`). Cannot be combined with `wasm`. |
| `experimental` | Optional | Additive | Boolean flag (`true`) marking experimental plugins for UI warnings and opt-in badges. |

### Manager action metadata

Each entry in `managerActions` is keyed by action ID and supports:

- `title` (`string`, optional): concise label for Manager and confirmation prompts (defaults to the action ID).
- `description` (`string`, optional): short explanation of what the action reads or changes (treated by Manager as untrusted data).
- `effect` (`"read" | "change"`, recommended): explicit side-effect classification. Always mark read-only actions `"read"` and mutations `"change"`; any omitted or unknown value defaults fail-closed to `"change"` (requiring `confirm: true`).
- `hidden` (`boolean`, optional): when `true`, hides the action from Manager discovery and execution (`manager_plugin_actions`) while allowing plugin UI code to invoke it. Always hide actions that return credentials, secrets, raw prompts, or large binary/image blobs.
- `rpc` (`boolean`, optional): when `true` (and `hidden` is not `true`), maps the action ID directly to the plugin's daemon RPC of the same name for server-only plugins.
- `route` (`string`, optional): `"<METHOD> <relative-path>"` (for example `"POST /notes"`) exposed via `dsh.fetch` for DSH plugins.
- `input` (`object`, optional): strict JSON Schema object describing allowed arguments. Always declare `"type": "object"`, explicit `properties` and `required` fields, and `"additionalProperties": false` so unexpected keys are rejected before dispatch.

Example dual-compatible `paseo-plugin.json` (or identical `hexu-plugin.json`):

```json
{
  "id": "example-bookmarks",
  "name": "Shared Bookmarks",
  "version": "1.0.0",
  "description": "Save and search workspace links across Hexu and Paseo.",
  "license": "MIT",
  "repository": "https://github.com/example/hexu-plugin-bookmarks",
  "media": ["assets/screenshot-main.png"],
  "requirements": {
    "paseo": ">=0.23.0"
  },
  "permissions": ["workspace.read", "workspace.write"],
  "managerSummary": {
    "id": "example-bookmarks",
    "description": "Saved bookmark counts grouped by workspace."
  },
  "managerActions": {
    "bookmarks.list": {
      "rpc": true,
      "title": "List bookmarks",
      "description": "List saved bookmark titles and URLs for a workspace.",
      "effect": "read",
      "input": {
        "type": "object",
        "properties": {
          "workspaceId": { "type": "string", "minLength": 1 }
        },
        "required": ["workspaceId"],
        "additionalProperties": false
      }
    },
    "bookmarks.add": {
      "rpc": true,
      "title": "Add bookmark",
      "description": "Save a new bookmark for a workspace.",
      "effect": "change",
      "input": {
        "type": "object",
        "properties": {
          "workspaceId": { "type": "string", "minLength": 1 },
          "url": { "type": "string", "minLength": 1 }
        },
        "required": ["workspaceId", "url"],
        "additionalProperties": false
      }
    },
    "bookmarks.export-token": {
      "hidden": true
    }
  }
}
```

## Two-way Hexu and upstream Paseo compatibility

Hexu and upstream Paseo share the Paseo v1 plugin protocol, `paseo-plugin.json`, `index.server.ts`, and `index.client.tsx`. See [hexu and the Paseo backend](paseo-compatibility.md) for transport and host-level interoperability.

### Compatibility rules

1. **Stock Paseo ignores additive Hexu fields:** Upstream Paseo parses `paseo-plugin.json` with a non-strict top-level schema and strips `version`, `license`, `repository`, `permissions`, `managerSummary`, `managerActions`, `wasm`, and `experimental` without failing load. Keep `requirements.paseo` valid for both hosts and avoid extra keys inside `requirements`.
2. **Hexu loads stock Paseo plugins unchanged:** Any plugin with `paseo-plugin.json`, `index.server.ts` (or `.tsx`), and `index.client.tsx` (or `.ts`/`.jsx`/`.js`) runs on `hexu-paseo` and compiles in `hexu-ui` through the `paseo.js` adapter. Imported `defineRpc`, host-scoped `defineSettings`, and commands are automatically surfaced to Manager.
3. **Dual-client packaging (`index.hexu.tsx` + `index.client.tsx`):** Ship `index.hexu.tsx` (`hexu/plugin`) alongside `index.client.tsx` (`@getpaseo/plugin/client`, React Native) backed by one `index.server.ts` and `shared/contracts.ts`. `hexu-ui` selects `index.hexu.tsx` first; upstream Paseo web, desktop, iOS, and Android ignore `index.hexu.tsx` and load `index.client.tsx`. See [Shared Bookmarks](../../examples/plugins/dual-client-bookmarks/).
4. **Keep `wasm` separate from dual script packages:** When `manifest.wasm` is declared, Hexu enforces strict WASM ABI v1 discovery and never falls through to `index.hexu.*`, `index.client.*`, or `index.server.*` — even when only `wasm.server` is declared (which yields no script UI). Upstream Paseo ignores `wasm` and cannot run `.wasm` guests, and `hexu-paseo` rejects manifests declaring both `wasm` and `build`.
5. **Fail closed when a Hexu-only daemon RPC or capability is unavailable on stock Paseo:**
   - **Server handlers (`index.server.ts`):** Feature-detect optional Hexu-only daemon APIs before calling them (for example, checking that an optional host method or daemon capability exists). When a Hexu-only RPC or capability is absent on stock Paseo, fail closed: return an explicit unsupported/unavailable error (or `{ status: "unavailable", reason }` from `manager.summary`) rather than crashing, silently bypassing checks, or fabricating `0` metrics.
   - **Client entries (`index.client.tsx`):** Guard optional host registrations (`typeof client.add... === "function"`) and daemon capability flags so unsupported Hexu-only features stay hidden or show a clear unsupported notice on stock Paseo web and mobile clients.
   - **RPC permissions:** Always declare explicit `permissions` on every `defineRpc` and `defineSubscription` (undeclared permissions default to `["daemon.manage"]`) and prefer caller-scoped `context.paseo` over `server.paseo` inside request handlers.

## Adapters

Discovery classifies client and server roles strictly from the reconciled manifest, `package.json`, and validated package-relative file inventory without executing plugin code.

### Role and entry priority

When `manifest.wasm` is present:
- `wasm.abi` MUST equal `1` (otherwise discovery fails closed with `unsupported wasm abi`).
- `wasm.ui` and `wasm.server` (when present) MUST be relative `.wasm` paths with no `:`, `\`, control chars, `.`, `..`, or empty segments (otherwise `invalid wasm module path`).
- At least one of `wasm.ui` or `wasm.server` MUST be set (otherwise `missing wasm role`).
- **No script fallthrough:** `wasm.ui` selects the `WasmV1` client and `wasm.server` selects the `WasmV1` server. A server-only WASM manifest suppresses script client discovery completely.

When `manifest.wasm` is absent, `hexu-ui` compiles the first matching client entry in priority order:
1. `index.hexu.tsx` / `index.hexu.ts` → `hexu.js` (`hexu/plugin`, types in [hexu.d.ts](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/hexu.d.ts))
2. `index.tpui.tsx` / `index.tpui.ts` → legacy entry (the CLI installer maps `index.tpui.*` to `index.hexu.*` when no `index.hexu.*` exists)
3. `index.client.tsx` / `index.client.ts` / `index.client.jsx` / `index.client.js` → `paseo.js` (`@getpaseo/plugin/client`, React Native subset)
4. `package.json` with an object `dsh.client` and a valid relative `exports["./client"]` (string or `{ "default": "..." }`) pointing to an existing file → `dsh.js` (browser React + HTML subset)
5. Headless Manager bridge (`headless-entry.js`) → selected only when `index.server.ts` exists and `managerActions` contains at least one entry with `"rpc": true` and `"hidden"` not `true`

For script servers (when `manifest.wasm` is absent), `index.server.ts` or `index.server.tsx` selects the TypeScript daemon server runtime.

### DSH plugins

Only the browser half runs (no DSH host); the plugin's daemon server MUST answer:
- `dsh.fetch` (`url`, `method`, `body` → `status`, `json`) from `fetch`
- `dsh.settings.read` (`id` → `value`, `revision`) from `ctx.configForms.get(id)`
- `dsh.settings.mutate` (`id`, `ops` → same as `read`) on setting change

Visible slots: `main`, `sidebar.panellist`, `conversation.composer.dock`, `plugins.row.config`. Other slots drop (error if no valid entries remain). Missing services/modules error naming the missing item. Stylesheets support single-class rules only: colors, text/gap sizes, border radius, font weight, flex direction.

## A run

`hexu-ui` sends one JSON input and receives one JSON output synchronously (never waits; request answers arrive in a later run):
- **Input:** `event`, `answers`, permitted agents, workspaces, settings, theme.
- **Output:** per-place UI trees, commands, `effects` (requests, toasts, opened pages, answers).

## Add an adapter

Imported by `main.js` as `plugin-adapter`:
1. Re-export `runtime.js` and `elements.js` plus SDK exports.
2. Register plugin contributions into `runtime.js` places (`__screens`, `__settingsScreens`, `__composerItems`, etc.).
3. Map server requests to `__call(name, input)`.
4. Expose capabilities via `__offerAction` (Manager needs zero adapter-specific code).
5. Export `createPluginContext()`, `listCommands()`, `surfaceProps(input)`.
6. Wire adapter selection in `build-porffor-plugin-so.mjs`, entry detection in `plugin_aot.rs` (`find_client_entry`), and role classification in `hexu-plugin-api` (`adapters.rs`).

## Actions

Manager tool `manager_plugin_actions` lists, describes, and invokes loaded plugins' actions dynamically (no Manager changes on new/recompiled plugins).

Action fields: `id` (unique per plugin), `title`, `description`, `effect` (`"read"` or `"change"` for anything not known read-only), `input` (strict JSON Schema object with `"additionalProperties": false`).

Registration:
- Direct (`hexu/plugin`): `ui.action({ id, title, description, effect, input, run, slash? })`.
- Paseo adapter (automatic): `defineRpc` in code that the client imports (request + zod schema; `manager.summary` defaults to `effect: "read"`, all other RPCs default to `"change"` unless overridden in `managerActions`); `defineSettings` excluding device-scoped settings (`settings.<id>.read` as `"read"`, `settings.<id>.change` as `"change"` preserving omitted fields); commands/slash commands (text args).
- DSH adapter: settings same as Paseo (`settings.<id>.read` / `.change`); routes declared via `managerActions` (`"route": "POST /notes"`, `title`, `effect`, `input`).
- Headless Manager bridge (server-only): a manifest `managerActions` entry with `"rpc": true` (and not `"hidden": true`) maps its key to the daemon RPC of the same name. Its manifest metadata supplies `title`, `description`, `effect`, and JSON Schema `input`. Requires `index.server.ts` and applies when no client UI entry wins. See [Snippet Vault](../../examples/plugins/snippet-vault/).

`paseo-plugin.json` (or `hexu-plugin.json`) `managerActions` augments or overrides metadata (safely ignored by stock Paseo):

```json
{
  "managerActions": {
    "notes.list": { "description": "List the notes.", "effect": "read" },
    "notes.delete": {
      "title": "Delete note",
      "description": "Delete one note by ID.",
      "effect": "change",
      "input": {
        "type": "object",
        "properties": { "id": { "type": "string", "minLength": 1 } },
        "required": ["id"],
        "additionalProperties": false
      }
    },
    "notes.sign-in": { "hidden": true }
  }
}
```

Hide actions returning secrets, prompts, or images (`hidden: true` hides from Manager only; plugin code still calls them).

### Messages

- Describe: `{ "kind": "describe", "call": 7 }` → `{ "kind": "answer", "call": 7, "output": { "actions": [...] } }`
- Act: `{ "kind": "act", "call": 8, "id": "notes.list", "input": {} }` → `{ "kind": "answer", "call": 8, "output": ... }` or `"error": "text"`

### Safety and limits

- `hexu-ui` queries `effect` before each run: refuses `"change"` without `confirm: true`; `dryRun: true` previews without executing.
- `effect` is author-asserted; `hexu-ui` cannot verify `"read"` has no side effects. Any omitted or unrecognized `effect` defaults fail-closed to `"change"`.
- Timeouts: 10 s describe, 80 s act (on timeout, Manager is told to check state because the action may still complete).
- Libraries compiled pre-actions do not answer (`list` reports under `didNotAnswer`; recompile).
- Manager marks plugin action output `untrusted: true`, strips sensitive/prototype keys and schema `default`/`examples`/`example`/`const` values during `describe`, sanitizes strings/nesting (`maxDepth: 8`, `maxStringLen: 4000`, `maxArrayLen: 100`, `maxObjectKeys: 100`), and enforces a 32 KiB output cap.
- Client actions and the headless `ManagerBridge` require a compiled client library and one connected `hexu-ui` window (with **Settings → Experimental → Compiled plugins** enabled on Linux). Daemon-exposed `rpc:` and `tool:` actions can be invoked without a compiled client where supported; for read-only headless inspection without any UI window, use [summaries](plugin-summaries.md).
