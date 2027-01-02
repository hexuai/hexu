# DSH Notes

Example plugin written for the DSH browser adapter, pairing a browser-side DSH client module with a TypeScript daemon server that handles `dsh.*` RPCs and route-mapped Manager actions.

| Field | Value |
| --- | --- |
| **Plugin ID** | `dsh-notes` |
| **Adapter pattern** | DSH (`package.json` `dsh.client` + `exports["./client"]` -> `lib/client.js`, paired with `index.server.ts`) |
| **Supported hosts** | **Hexu** (`hexu-ui` DSH adapter + `hexu-server` / `hexu-paseo`) and **DSH** (`lib/client.js` has no Hexu-specific imports); daemon RPCs also validate on **upstream Paseo** (no stock Paseo UI) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) + [package.json](package.json) |
| **State** | In-memory notes list and `limit` setting (default `10`, range `1..1000`; resets on daemon reload) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Declares `id: "dsh-notes"`, `requirements.paseo: ">=0.22.4"`, and route-mapped `managerActions`.
- [package.json](package.json): Declares `"dsh": { "client": { "platform": "web" } }` and `"exports": { "./client": { "default": "./lib/client.js" } }` so adapter discovery selects the DSH client runtime.
- [lib/client.js](lib/client.js): Browser module registered via `window.__ModuleLoader__.load`, injecting `slots` (`main`, `sidebar.panellist`, `conversation.composer.dock`, `plugins.row.config`), `configForms`, and `locale`, calling `/notes` via `fetch`.
- [index.server.ts](index.server.ts): Daemon server answering `dsh.fetch` (`GET`, `POST`, `DELETE /notes`), `dsh.settings.read`, and `dsh.settings.mutate`.

### Manager actions (`paseo-plugin.json`)

| Action ID | Effect | Route | Input | Purpose |
| --- | --- | --- | --- | --- |
| `notes.list` | `read` | `GET /notes` | `{}` | List saved notes |
| `notes.add` | `change` | `POST /notes` | `{ text: string }` (`minLength: 1`) | Add a note |
| `notes.clear` | `change` | `DELETE /notes` | `{}` | Delete all notes |

## Try it locally

From the `hexu` checkout root:

```bash
hexu plugin discover "$PWD/examples/plugins/dsh-notes" --json
hexu plugin add "$PWD/examples/plugins/dsh-notes" --link --enable
```

1. In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins** and select **Compile** beside `dsh-notes`.
2. Open **Tools -> DSH Notes** to add or clear notes, check the composer dock chip, and adjust the note cap in plugin row settings.
3. Reload server edits with `hexu plugin reload dsh-notes`; recompile in `hexu-ui` after editing `lib/client.js`.

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [DSH plugin contract](../../../docs/reference/plugin-interface.md#dsh-plugins)
- Compare with [Hexu Notes](../hexu-ui-notes/README.md) and [Paseo Notes](../paseo-notes/README.md)
