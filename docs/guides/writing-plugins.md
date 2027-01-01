# Write and ship a plugin

Start with a working server RPC and a small native page, then choose a client adapter, add settings, and expose deliberate actions to Manager. The [gallery](../../examples/plugins/README.md) has runnable source for each pattern.

## Install your first plugin in five minutes

Use a running local test daemon and the `hexu` CLI (or `paseo` CLI when targeting an upstream Paseo daemon). For the native preview, use hexu on Linux with the checkout's Porffor compiler, Node.js, a C compiler, and esbuild available. Prepare the toolchain once using the commands under [Verify both halves](#verify-both-halves).

1. From the checkout root, copy the [external tool starter](../../examples/plugins/external-repo-starter/hexu-plugin/) to a development folder and install it.

   ```bash
   plugin_dir="$(mktemp -d)/hexu-plugin"
   cp -R examples/plugins/external-repo-starter/hexu-plugin "$plugin_dir"
   hexu plugin add "$plugin_dir" --enable
   hexu plugin list
   ```

   For an already-running remote or custom test daemon (such as `localhost:6778` on the Paseo backend), use the installed backend CLI through its `hexud` compatibility alias. Run `hexud --host localhost:6778 plugin install "$plugin_dir"` and `hexud --host localhost:6778 plugin ls`. Check that `external-repo-starter` is running. The example needs Git on the daemon's PATH.

2. Connect hexu to the same daemon. Set `HEXU_UI_PLUGIN_COMPILER` to the absolute path of `scripts/build-porffor-plugin-so.mjs` if your hexu installation cannot find the checkout. Enable **Settings → Plugins → Run compiled plugins**, then choose **Compile** on the plugin row.
3. Open **Tools → Tool Status** and choose **Check again**. The card calls the daemon and displays its Git version or explains that Git is unavailable. Change the heading in [the client entry](../../examples/plugins/external-repo-starter/hexu-plugin/index.hexu.tsx), then choose **Recompile** to see it change.

## Choose a client adapter

Pick the entry files based on where users need to see your plugin. The client handles input and navigation. The daemon handles validation, data, and tool execution.

| Target | Entry to copy | Pattern |
| --- | --- | --- |
| hexu native | `index.hexu.tsx` using `hexu/plugin` | [Workspace Checklist](../../examples/plugins/workspace-checklist/index.hexu.tsx) registers one **Tools** row, its page, and a slash command. |
| Paseo backend clients (web and mobile) | `index.client.tsx` using the Paseo SDK and React Native | [Focus Timer](../../examples/plugins/focus-timer/index.client.tsx) uses a composer dock pill and a settings page. Its entry also compiles for hexu. |
| Existing DSH browser half | `package.json` with `dsh.client` and an `exports["./client"]` entry | [DSH Notes](../../examples/plugins/dsh-notes/) implements the matching daemon RPCs. See the [DSH adapter contract](../reference/plugin-interface.md#dsh-plugins). |
| Headless with Manager actions | `index.server.ts` and `managerActions` in the manifest | [Snippet Vault](../../examples/plugins/snippet-vault/) declares RPC-backed actions without shipping a client entry. |
| Dual client (`hexu` native + Paseo client fallback) | Both client entries, one `index.server.ts` | [Shared Bookmarks](../../examples/plugins/dual-client-bookmarks/) shares RPC definitions and validation. hexu prefers `index.hexu.tsx`; Paseo clients load `index.client.tsx`. |

## Define the manifest, RPC, and UI

1. Put `hexu-plugin.json` (or `paseo-plugin.json` for Paseo backend compatibility) next to the entry files. Set `id` to a unique, stable install ID. Supply `name`, `description`, and version requirements for the oldest compatible daemon and app. Copy the [checklist manifest](../../examples/plugins/workspace-checklist/paseo-plugin.json) and set your own values.
2. Use `defineRpc` and Zod schemas to name and validate each operation. Register handlers with `server.handle` in the default export of `index.server.ts`. Read and write through the calling account's `context.paseo` on the `hexu-paseo` backend when accessing daemon resources. Without an explicit permission declaration, RPCs require the Owner's `daemon.manage` permission. See the [bookmark contracts](../../examples/plugins/dual-client-bookmarks/shared/contracts.ts) and [server handlers](../../examples/plugins/dual-client-bookmarks/index.server.ts).
3. Register UI in the client entry's default export. The [checklist](../../examples/plugins/workspace-checklist/index.hexu.tsx) uses `page` for the Tools navigation and `action` with `slash` for the command. The [build monitor](../../examples/plugins/build-monitor/index.hexu.tsx) uses semantic palette colors from `useTheme()` and visible status text. When also targeting Paseo React Native clients, use React Native controls, `theme.colors`, and a compact layout that fits a phone. Read the [native SDK types](../../scripts/plugin-host/hexu.d.ts) and [slot compatibility guide](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md#what-hexu-ui-shows) before choosing a slot.

Use `shared/` for contracts and plain data imported by both sides. Keep UI and daemon dependencies in their respective entries or in `client/` and `server/`. Release timers and subscriptions in cleanup. If your plugin needs to retain state beyond a reload, store it in settings or in the plugin's daemon-side `dataDir`.

## Add typed settings

Define a versioned schema with `defineSettings`. [Focus Timer's preferences](../../examples/plugins/focus-timer/shared/contracts.ts) declare host-scoped durations with numeric bounds and defaults. Its [server](../../examples/plugins/focus-timer/index.server.ts) calls `server.registerSettings` and reads the current preferences each time it starts a session.

In [the settings page](../../examples/plugins/focus-timer/index.client.tsx), use `useSettings` to load values and return the current draft to the form. Save with the revision captured when the user started editing. If another client saved first, show the error and let the user reload. Validate at the daemon boundary even if the form prevents invalid input. The AOT client uses a Zod shim.

## Expose actions to Manager

Use `effect: "read"` for read-only operations and `effect: "change"` for operations that mutate state or trigger work. Manager asks for confirmation on changes. Keep reads and changes distinct, as [Build Monitor](../../examples/plugins/build-monitor/index.hexu.tsx) does with status and retry.

- Native clients call `ui.action` with an ID, title, object-shaped JSON Schema input, and a handler. The handler usually requests a server RPC.
- The Paseo adapter derives actions from the RPCs the client imports. Describe, classify, or hide them by ID in `managerActions`, as [Focus Timer](../../examples/plugins/focus-timer/paseo-plugin.json) does.
- For a server-only plugin, opt specific RPCs into Manager with `"rpc": true` in [the manifest](../../examples/plugins/snippet-vault/paseo-plugin.json). Each action key must match the RPC name. Provide `title`, `description`, `effect`, and object-shaped JSON Schema `input`. hexu compiles a bridge from the manifest so Manager can describe and run the action in the usual way.

Treat action inputs as untrusted and validate them in the server handler. Return small structured results. [Snippet Vault](../../examples/plugins/snippet-vault/index.server.ts) returns names and lengths to Manager and leaves the content RPC unlisted. Avoid returning credentials, private contents, raw environment variables, or raw subprocess errors. See [Manager limits](../reference/plugin-interface.md#safety-and-limits) for confirmation, output limits, and required client configuration.

## Ship the plugin in a tool repository

Put an independent plugin root inside your existing tool checkout. For example, `gust/hexu-plugin/` can sit alongside the tool's source, with its own manifest, server entry, native entry, and README. Copy the [external repo starter](../../examples/plugins/external-repo-starter/hexu-plugin/README.md) and point your server probe at your tool. Keep tool commands fixed or validate allowed arguments before running them. Set a short timeout and return only the fields the UI or Manager needs.

Install the subfolder by absolute path during development (`hexu plugin add "$PWD/hexu-plugin" --link --enable`). For a managed Git install, use `hexu plugin add 'owner/tool?path=hexu-plugin#v1.0.0'` (or `hexud plugin install github:owner/tool:hexu-plugin --ref v1.0.0` on a running daemon). The daemon loads the manifest in the selected subfolder. For discovery and installation through hexu, see [Install a plugin from a repository](external-plugins.md).

## Verify both halves

From the hexu checkout root, prepare the compiler and installed dependencies in the sibling `hexu-paseo` checkout (default `../hexu-paseo`, override with `HEXU_PASEO_DIR`). These commands assume a modern Node.js and a C compiler on PATH.

```bash
git clone -b 0.23.2-tp https://github.com/maci0/hexu-paseo.git ../hexu-paseo
(cd "${HEXU_PASEO_DIR:-../hexu-paseo}" && npm ci)
make porffor-compiler
node scripts/build-porffor-plugin-so.mjs \
  examples/plugins/build-monitor/index.hexu.tsx /tmp/build-monitor.so
make porffor-plugin-error-check
```

The gallery check compiles each client entry, including both bookmark entries and the headless bridge, loads each shared library, and exchanges UI events and RPC answers with its server handlers. Add a scenario there when expanding the gallery. For your own plugin, verify valid and invalid requests against the actual daemon, inspect the schemas with Manager's `describe`, and exercise the read and confirmed change paths. Try empty data, a failed request, and recovery, as the [build dashboard scenario](../../scripts/porffor-plugin-examples-check.ts) does.

After editing server code, reload the plugin on the test daemon using the installed backend CLI. With its `hexud` compatibility alias, run `hexud plugin reload <id>`. Run `hexud plugin logs <id>` if startup or an RPC fails. For native client changes, recompile in hexu. For a React Native (`index.client.tsx`) client change, reload the plugin and test in a narrow window and a dark theme.

| Symptom | Check |
| --- | --- |
| No Tools row | Confirm the plugin is running on the connected daemon, compiled plugins are on, and the entry registers a page. |
| AOT reports a missing export | Check the adapter's supported imports and use a supported primitive. |
| Compile cannot find Porffor or esbuild | Prepare the pinned compiler and install dependencies in `HEXU_PASEO_DIR` (default `../hexu-paseo`). |
| RPC rejects or the form stops saving | Read plugin logs, compare input and output schemas, and reload stale settings before saving again. |
| Manager cannot find the action | Check whether the loaded library advertises it, the manifest hides it, or a fresh compile is needed. |
