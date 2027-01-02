# Shared Bookmarks

Dual-client bookmark manager that provides a native `hexu/plugin` desktop screen in Hexu and a React Native screen in upstream Paseo while sharing one daemon server and typed contract module.

| Field | Value |
| --- | --- |
| **Plugin ID** | `dual-client-bookmarks` |
| **Adapter pattern** | Dual-Client (`index.hexu.tsx` + `index.client.tsx`, sharing `index.server.ts` and `shared/contracts.ts`) |
| **Supported hosts** | **Hexu** (`hexu-ui` selects `index.hexu.tsx` first) **and** **upstream Paseo** (web, desktop, and mobile load `index.client.tsx`) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | In-memory bookmark list (HTTP/HTTPS URLs without credentials, deduplicated, up to 50 items; resets on daemon reload) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Dual-compatible manifest (`id: "dual-client-bookmarks"`, `requirements.paseo: ">=0.22.4"`) with additive `managerActions` metadata safely ignored by upstream Paseo.
- [shared/contracts.ts](shared/contracts.ts): Shared Zod and `defineRpc` contracts (`bookmarks.list`, `bookmarks.add`, `bookmarks.remove`) imported by both clients and the server.
- [index.hexu.tsx](index.hexu.tsx): Native Hexu page (`bookmarks`, icon `Bookmark`) using `hexu/plugin` controls, `openUrl`, and direct `ui.action` registrations.
- [index.client.tsx](index.client.tsx): Paseo React Native screen and sidebar header row (`addScreen`, `addSidebarHeaderItem`) using `@getpaseo/plugin/client`, `react-native`, and `theme.colors`.
- [index.server.ts](index.server.ts): Daemon RPC handlers validating HTTP/HTTPS URLs and maintaining the in-memory list.

### Manager actions (`paseo-plugin.json` & `index.hexu.tsx`)

| Action ID | Effect | Input | Purpose |
| --- | --- | --- | --- |
| `bookmarks.list` | `read` | `{}` | List saved bookmarks |
| `bookmarks.add` | `change` | `{ title: string (1–80), url: string (1–512) }` | Save a bookmark with an HTTP or HTTPS URL |
| `bookmarks.remove` | `change` | `{ id: string (uuid) }` | Remove a saved bookmark by ID |

## Try it locally

From the `hexu` checkout root:

```bash
# Inspect discovery and adapter selection (runs no plugin code)
hexu plugin discover "$PWD/examples/plugins/dual-client-bookmarks" --json

# Hexu local linked development
hexu plugin add "$PWD/examples/plugins/dual-client-bookmarks" --link --enable

# Upstream Paseo (or add --host localhost:6778 for a test daemon)
paseo plugin install "$PWD/examples/plugins/dual-client-bookmarks"
```

- In `hexu-ui` (Linux), enable **Settings -> Experimental -> Compiled plugins**, select **Compile** beside `dual-client-bookmarks`, and open **Tools -> Shared Bookmarks**.
- In upstream Paseo (web, desktop, or mobile), open **Shared Bookmarks** from the sidebar header.
- Reload server changes with `hexu plugin reload dual-client-bookmarks` (or `paseo plugin reload dual-client-bookmarks`).

## Related docs

- [Plugin examples](../README.md)
- [Write and ship a plugin](../../../docs/guides/writing-plugins.md)
- [Two-way Hexu and upstream Paseo compatibility](../../../docs/reference/plugin-interface.md#two-way-hexu-and-upstream-paseo-compatibility)
