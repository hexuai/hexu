# Workspace Checklist

Workspace-scoped checklist plugin built for the native `hexu/plugin` SDK, featuring a Tools page, `/checklist` slash command, two-step delete confirmation, and Manager actions.

| Field | Value |
| --- | --- |
| **Plugin ID** | `workspace-checklist` |
| **Adapter pattern** | Native Hexu (`index.hexu.tsx` + `index.server.ts`) |
| **Supported hosts** | **Hexu** (`hexu-ui` compiled native UI + `hexu-server` / `hexu-paseo`); daemon RPCs also load on **upstream Paseo** (no stock Paseo UI) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | In-memory map keyed by `workspaceId` (up to 50 items per workspace, 100 workspaces; resets on daemon reload) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Declares `id: "workspace-checklist"`, `requirements.paseo: ">=0.22.4"`, and hides the UI-navigation action `checklist.open` from Manager (`"hidden": true`).
- [index.hexu.tsx](index.hexu.tsx): Registers the **Workspace Checklist** page (`checklist`, icon `ListChecks`), `/checklist` slash command, toggle switches, two-step item deletion, and Manager actions.
- [index.server.ts](index.server.ts): Implements `checklist.list`, `checklist.add`, `checklist.toggle`, and `checklist.delete` in memory per `workspaceId`.

### Manager actions (`index.hexu.tsx` & `paseo-plugin.json`)

| Action ID | Effect / Visibility | Input | Purpose |
| --- | --- | --- | --- |
| `checklist.list` | `read` | `{ workspaceId: string (1–128) }` | List checklist items for a workspace |
| `checklist.add` | `change` | `{ workspaceId, text: string (1–160) }` | Add a checklist item |
| `checklist.toggle` | `change` | `{ workspaceId, id: string (uuid) }` | Toggle an item's `done` state |
| `checklist.open` | `hidden: true` (slash `/checklist`) | `{}` | Opens the Tools page; hidden from Manager |
| `checklist.delete` | UI-only RPC | `{ workspaceId, id }` | Not registered as a Manager action |

## Try it locally

From the `hexu` checkout root:

```bash
hexu plugin discover "$PWD/examples/plugins/workspace-checklist" --json
hexu plugin add "$PWD/examples/plugins/workspace-checklist" --link --enable
```

1. In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins** and select **Compile** beside `workspace-checklist`.
2. Select a workspace, open **Tools -> Workspace Checklist** (or run `/checklist`), and add, toggle, or delete items.
3. Reload server edits with `hexu plugin reload workspace-checklist`; recompile UI edits in `hexu-ui`.

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [Plugin interface reference](../../../docs/reference/plugin-interface.md)
