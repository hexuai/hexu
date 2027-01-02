# hexu Notes

Minimal notes plugin written directly for the native `hexu/plugin` SDK, showcasing a Tools page, a composer chip (`messageBoxItem`), a slash command, and inline Manager actions.

| Field | Value |
| --- | --- |
| **Plugin ID** | `hexu-ui-notes` |
| **Adapter pattern** | Native Hexu (`index.hexu.tsx` + `index.server.ts`) |
| **Supported hosts** | **Hexu** (`hexu-ui` compiled native UI + `hexu-server` / `hexu-paseo`); daemon RPCs also load on **upstream Paseo** (no stock Paseo UI) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | In-memory notes array (resets when the daemon stops or reloads) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Minimal dual-compatible manifest (`id: "hexu-ui-notes"`, `requirements.paseo: ">=0.22.4"`). No manifest `managerActions` block is required because `index.hexu.tsx` registers actions directly.
- [index.hexu.tsx](index.hexu.tsx): Registers the **hexu Notes** page (`notes`, icon `NotebookPen`), a **Notes** chip in the composer (`messageBoxItem`), and three `ui.action` handlers.
- [index.server.ts](index.server.ts): Implements `notes.list`, `notes.add` (`text` 1–1000 chars), and `notes.clear` in memory.

### Manager actions (registered via `ui.action`)

| Action ID | Effect | Slash | Input | Purpose |
| --- | --- | --- | --- | --- |
| `notes.list` | `read` | — | `{}` | List notes |
| `notes.add` | `change` (default) | — | `{ text: string }` (`minLength: 1`) | Add a note |
| `notes.clear` | `change` (default) | `/clear-notes` | `{}` | Delete all notes |

## Try it locally

From the `hexu` checkout root:

```bash
hexu plugin discover "$PWD/examples/plugins/hexu-ui-notes" --json
hexu plugin add "$PWD/examples/plugins/hexu-ui-notes" --link --enable
```

1. In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins** and select **Compile** beside `hexu-ui-notes`.
2. Click the **Notes** composer chip or open **Tools -> hexu Notes** to add notes, or run `/clear-notes`.
3. Reload server changes with `hexu plugin reload hexu-ui-notes` and recompile UI edits in `hexu-ui`.

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- Compare with [Paseo Notes](../paseo-notes/README.md) and [DSH Notes](../dsh-notes/README.md)
