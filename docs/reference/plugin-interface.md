# `hexu-ui` plugin interface

Adapters translate plugin SDKs into a common interface for UI and Manager. To build a plugin, see [Write and ship a plugin](../guides/writing-plugins.md). For UI porting details, see the [plugin UI guide](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md).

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
- [main.js](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/main.js): `hexu-ui` entrypoints

[build-porffor-plugin-so.mjs](https://github.com/hexuai/hexu-server/blob/main/scripts/build-porffor-plugin-so.mjs) bundles/compiles host + plugin; [plugin_aot.rs](https://github.com/hexuai/hexu-ui/blob/main/src/plugin_aot.rs) loads the shared library and defines Rust JSON types.

## Adapters

`hexu-ui` compiles the first matching entry in a plugin folder:
- `index.hexu.tsx` / `.ts` → `hexu.js` (`hexu/plugin`, types in [hexu.d.ts](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/hexu.d.ts))
- `index.client.tsx` / `.ts` / `.jsx` / `.js` → `paseo.js` (`@getpaseo/plugin/client`, React Native)
- `package.json` `exports["./client"]` with `dsh.client` → `dsh.js` (React + HTML)

With no client entry, hexu-ui can compile a Manager bridge for a server-only plugin that opts in through its manifest.

The `hexu-paseo` backend behind `hexu-server` reads `paseo-plugin.json` and runs `index.server.ts`. The [repository installer](../guides/external-plugins.md#repository-layout) also accepts `hexu-plugin.json` and generates the compatibility manifest.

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
6. Wire adapter selection in `build-porffor-plugin-so.mjs` and entry detection in `plugin_aot.rs` (`find_client_entry`).

## Actions

Manager tool `manager_plugin_actions` lists, describes, and invokes loaded plugins' actions dynamically (no Manager changes on new/recompiled plugins).

Action fields: `id` (unique per plugin), `title`, `description`, `effect` (`read` or `change` for anything not known read-only), `input` (JSON Schema).

Registration:
- Direct (`hexu/plugin`): `hexu-ui.action`.
- Paseo adapter (automatic): `defineRpc` in code that the client imports (request + zod schema); `defineSettings` excl. device settings (`settings.ID.read`, `settings.ID.change` preserving omitted fields); commands/slash commands (text args).
- DSH adapter: settings same as Paseo; routes declared via `managerActions` (`"route": "POST /notes"`, `title`, `input`).
- Server-only: a manifest action with `"rpc": true` maps its ID to an RPC on the same plugin. Its metadata supplies the title and input schema. Requires `index.server.ts` and applies when there is no client entry. See [Snippet Vault](../../examples/plugins/snippet-vault/).

`paseo-plugin.json` `managerActions` augments metadata (ignored by Paseo):

```json
{
  "managerActions": {
    "notes.list": { "description": "List the notes.", "effect": "read" },
    "notes.sign-in": { "hidden": true }
  }
}
```

Hide actions returning secrets/images (`hidden` hides from Manager only; plugin code still calls them).

### Messages

- Describe: `{ "kind": "describe", "call": 7 }` → `{ "kind": "answer", "call": 7, "output": { "actions": [...] } }`
- Act: `{ "kind": "act", "call": 8, "id": "notes.list", "input": {} }` → `{ "kind": "answer", "call": 8, "output": ... }` or `"error": "text"`

### Safety and limits

- `hexu-ui` queries `effect` before each run: refuses `change` without `confirm: true`; `dryRun: true` skips execution.
- `effect` is author-asserted; `hexu-ui` cannot verify `read` has no side effects.
- Timeouts: 10 s describe, 80 s act (on timeout, Manager is told to check state because action may still complete).
- Libraries compiled pre-actions do not answer (`list` reports under `didNotAnswer`; recompile).
- Manager treats everything from the plugin as untrusted data, strips secret-bearing fields, caps output at 32 KB.
- Actions require a running compiled library, including server-only actions. Enable **Settings → Experimental → Compiled plugins** and connect exactly one `hexu-ui` window on Linux. Otherwise use [summaries](plugin-summaries.md).
