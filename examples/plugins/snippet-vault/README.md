# Snippet Vault

Server-only headless plugin storing short named snippets in memory while exposing only metadata (names and character lengths) to Manager via opted-in `managerActions` (`rpc: true`).

| Field | Value |
| --- | --- |
| **Plugin ID** | `snippet-vault` |
| **Adapter pattern** | Headless Manager (`index.server.ts` only; `hexu-ui` compiles a `ManagerBridge` from manifest `managerActions` with `"rpc": true`) |
| **Supported hosts** | **Hexu** (daemon RPCs + compiled `ManagerBridge` in `hexu-ui`) **and** **upstream Paseo** (daemon RPCs load directly; upstream Paseo ignores additive `managerActions`) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | In-memory map of up to 50 snippets (resets on daemon reload) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Declares `id: "snippet-vault"`, `requirements.paseo: ">=0.22.4"`, and `managerActions` opting in `snippets.list` and `snippets.save` with `"rpc": true` and `"additionalProperties": false`.
- [index.server.ts](index.server.ts): Implements `snippets.list`, `snippets.save`, and `snippets.get`. Intentionally omits `snippets.get` from `managerActions` so Manager cannot read raw snippet contents.

### Manager actions (`paseo-plugin.json`)

| Action ID | Mode & Effect | Input | Purpose |
| --- | --- | --- | --- |
| `snippets.list` | `rpc: true`, `read` | `{}` (`additionalProperties: false`) | List snippet names and character lengths |
| `snippets.save` | `rpc: true`, `change` | `{ name: "^[a-z][a-z0-9-]{0,39}$", text: string (1–2000) }` | Save or replace non-sensitive text and return metadata only |
| `snippets.get` | Not exposed to Manager | `{ name }` (daemon RPC only) | Left unlisted so raw content is not surfaced to Manager |

## Try it locally

From the `hexu` checkout root:

```bash
hexu plugin discover "$PWD/examples/plugins/snippet-vault" --json

# Hexu local linked development
hexu plugin add "$PWD/examples/plugins/snippet-vault" --link --enable

# Upstream Paseo (daemon RPCs only)
paseo plugin install "$PWD/examples/plugins/snippet-vault"
```

- In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins** and select **Compile** beside `snippet-vault` to build its headless Manager bridge (no Tools page is added).
- Reload daemon edits with `hexu plugin reload snippet-vault` (or `paseo plugin reload snippet-vault`).

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [Plugin interface reference](../../../docs/reference/plugin-interface.md#actions)
