# TPUI plugin interface

TPUI runs a plugin against an interface of its own. An adapter translates the SDK that a plugin was written for into that interface, so the window and the Manager do not know which SDK it was. The Paseo SDK is the only adapter in this build.

To write or port a plugin, use the [plugin UI guide](../../native/tpui/skills/tpui-plugin/SKILL.md). This reference is for work on TPUI itself.

## Parts

```mermaid
flowchart LR
  Plugin -- SDK calls --> Adapter
  Adapter --> Runtime[Runtime and elements]
  Runtime -- JSON output --> TPUI
  TPUI -- JSON input --> Runtime
  Manager -- list, describe, run --> TPUI
```

| Part | File in `scripts/plugin-host` |
| --- | --- |
| State of a run, hooks, places, requests, actions | [runtime.js](../../scripts/plugin-host/runtime.js) |
| Elements and styles, React Native names | [elements.js](../../scripts/plugin-host/elements.js) |
| TanStack Query and zod stand-ins | [query.js](../../scripts/plugin-host/query.js), [zod.js](../../scripts/plugin-host/zod.js) |
| Paseo adapter | [paseo.js](../../scripts/plugin-host/paseo.js) |
| The functions that TPUI calls | [main.js](../../scripts/plugin-host/main.js) |

[build-porffor-plugin-so.mjs](../../scripts/build-porffor-plugin-so.mjs) bundles these files with the plugin and compiles them. [plugin_aot.rs](../../native/tpui/src/plugin_aot.rs) loads the library and holds the Rust types of the JSON.

## A run

TPUI calls the plugin with one JSON object and gets one back. A run never waits: the answer to a request arrives with the input of a later run.

| Direction | Content |
| --- | --- |
| Input | `event`, `answers`, and the agents, workspaces, settings and theme that the plugin may read |
| Output | What the plugin draws in each place, its commands, and `effects`: requests, toasts, opened pages, answers |

## Add an adapter

An adapter is a module that main.js imports as `plugin-adapter`.

1. Re-export `runtime.js` and `elements.js`, and add the names that the SDK exports.
2. Put what the plugin registers into the places of `runtime.js`, such as `__screens`, `__settingsScreens` and `__composerItems`.
3. Turn requests to the server into `__call(name, input)`.
4. Offer everything that the plugin can do with `__offerAction`. The Manager then needs no code for the new kind of plugin.
5. Export `createPluginContext()`, `listCommands()` and `surfaceProps(input)`.
6. Choose the adapter by the plugin's kind in `build-porffor-plugin-so.mjs`, which always takes `paseo.js` today.

## Actions

An action is something that the plugin can do for the Manager. The Manager's tool `manager_plugin_actions` lists, describes and runs the actions of all loaded plugins. Its catalog comes from the plugins when it is asked for, so a plugin that is new or was compiled again needs no change in the Manager.

| Field | Meaning |
| --- | --- |
| `id` | Unique in the plugin |
| `title`, `description` | Text for the Manager |
| `effect` | `read`, or `change` for everything that is not known to only read |
| `input` | JSON Schema of the input |

The Paseo adapter offers these without changes to the plugin:

| In the plugin | Action |
| --- | --- |
| `defineRpc` in code that the client imports | The request, with its zod input as the schema |
| `defineSettings`, except device settings | `settings.ID.read` and `settings.ID.change`, which keeps the fields that are left out |
| Commands and slash commands | The command, with its arguments as text |

`managerActions` in `paseo-plugin.json` adds what the code does not say. Paseo ignores the field.

```json
{
  "managerActions": {
    "notes.list": { "description": "List the notes.", "effect": "read" },
    "notes.sign-in": { "hidden": true }
  }
}
```

Hide an action whose output is a secret or a picture. `hidden` keeps it from the Manager only: the plugin's own code can still call it.

### Messages

| Event to the plugin | Effect from the plugin |
| --- | --- |
| `{ "kind": "describe", "call": 7 }` | `{ "kind": "answer", "call": 7, "output": { "actions": [...] } }` |
| `{ "kind": "act", "call": 8, "id": "notes.list", "input": {} }` | `{ "kind": "answer", "call": 8, "output": ... }` or `"error": "text"` |

### Safety and limits

- TPUI asks the plugin for the effect of an action before each run. It refuses a `change` without `confirm: true`, and `dryRun: true` runs nothing.
- `effect` is the plugin author's word. TPUI cannot check that a `read` changes nothing.
- A plugin has 10 seconds to describe itself and 80 seconds to finish an action. After that the Manager is told to check the state, because the action may still finish.
- A library that was compiled before actions existed does not answer. `list` names it in `didNotAnswer`. Recompile it.
- The Manager treats everything from the plugin as untrusted data. It removes fields that can hold secrets from the output and shows at most 32 KB.
- Only a plugin whose client code runs in TPUI offers actions. **Settings → Plugins → Run compiled plugins** has to be on, exactly one TPUI window has to be connected, and compiled plugins run only on Linux. For plugins that TPUI does not run, use [summaries](plugin-summaries.md).
