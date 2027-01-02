# Paseo Notes

Minimal cross-host notes plugin written for the Paseo React Native SDK (`@getpaseo/plugin/client`), running unmodified on upstream Paseo and compiled through the Paseo adapter in Hexu.

| Field | Value |
| --- | --- |
| **Plugin ID** | `paseo-notes` |
| **Adapter pattern** | Paseo React Native (`index.client.tsx` + `index.server.ts` + `shared/contracts.ts`) |
| **Supported hosts** | **Hexu** (compiled via the `hexu-ui` Paseo adapter) **and** **upstream Paseo** (web, desktop, and mobile) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | In-memory notes array (resets when the daemon stops or reloads) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Dual-compatible manifest (`id: "paseo-notes"`, `requirements.paseo: ">=0.22.4"`) with additive `managerActions` classifying the imported RPCs for Hexu Manager (ignored by upstream Paseo).
- [shared/contracts.ts](shared/contracts.ts): Shared Zod contracts for `notes.list`, `notes.add` (`text` 1–1000 chars), and `notes.clear`.
- [index.client.tsx](index.client.tsx): Registers the **Paseo Notes** screen (`notes`, icon `NotebookPen`) and a **Notes** composer pill (`addComposerPill`) using `react-native` and `theme.colors`.
- [index.server.ts](index.server.ts): Daemon RPC handlers maintaining the in-memory notes list.

### Manager actions (`paseo-plugin.json`)

| Action ID | Effect | Input | Purpose |
| --- | --- | --- | --- |
| `notes.list` | `read` | `{}` | List notes |
| `notes.add` | `change` | `{ text: string }` (1–1000 chars) | Add a note |
| `notes.clear` | `change` | `{}` | Delete all notes |

## Try it locally

From the `hexu` checkout root:

```bash
hexu plugin discover "$PWD/examples/plugins/paseo-notes" --json

# Hexu local linked development
hexu plugin add "$PWD/examples/plugins/paseo-notes" --link --enable

# Upstream Paseo (or add --host localhost:6778 for a test daemon)
paseo plugin install "$PWD/examples/plugins/paseo-notes"
```

- In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins**, select **Compile** beside `paseo-notes`, and click the **Notes** composer pill.
- In upstream Paseo, open the **Notes** composer pill or screen directly on web, desktop, or mobile.
- Reload server changes with `hexu plugin reload paseo-notes` (or `paseo plugin reload paseo-notes`).

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- Compare with [Hexu Notes](../hexu-ui-notes/README.md) and [DSH Notes](../dsh-notes/README.md)
