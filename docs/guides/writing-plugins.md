# Write and ship a plugin

Build a daemon RPC and native page, then add settings and Manager actions. [Runnable examples](../../examples/plugins/README.md)

## Install your first plugin in five minutes

Use a local test daemon and `hexu` CLI (`paseo` for upstream Paseo). Native preview requires Linux, hexu, [prepared Porffor toolchain](#verify-both-halves), Node.js, C compiler and esbuild. The starter checks Git on the daemon’s PATH.

1. Review the [starter](../../examples/plugins/external-repo-starter/hexu-plugin/). From the checkout root, copy and install it.

   ```bash
   plugin_dir="$(mktemp -d)/hexu-plugin"
   cp -R examples/plugins/external-repo-starter/hexu-plugin "$plugin_dir"
   hexu plugin add "$plugin_dir" --enable
   hexu plugin list
   ```

   Start the test daemon with the updated configuration. For live installation on a remote or custom daemon, use the backend CLI through `hexu-server` instead of the two `hexu` commands. For example, with the Paseo backend run `hexu-server --host localhost:6778 plugin install "$plugin_dir"` then `hexu-server --host localhost:6778 plugin ls`. Verify `external-repo-starter` is running.

2. If hexu cannot locate the checkout, set `HEXU_UI_PLUGIN_COMPILER` to the absolute path of `../hexu-server/scripts/build-porffor-plugin-so.mjs`. Connect to that daemon. Enable **Settings → Experimental → Compiled plugins** and select **Compile** on the plugin row.
3. **Tools → Tool Status → Check again** shows the daemon’s Git version or explains its absence. Edit the installed [client heading](../../examples/plugins/external-repo-starter/hexu-plugin/index.hexu.tsx) and **Recompile** to verify.

## Choose a client adapter

Clients handle input and navigation. Daemons validate, manage data and execute tools. See [entry priority and SDKs](../reference/plugin-interface.md#adapters).

- [Workspace Checklist](../../examples/plugins/workspace-checklist/index.hexu.tsx) · Native `index.hexu.tsx` (`hexu/plugin`) registers a Tools row/page and slash command.
- [Focus Timer](../../examples/plugins/focus-timer/index.client.tsx) · Paseo React Native `index.client.tsx` adds a web/mobile composer dock pill and settings page. Also compiles for hexu.
- [DSH Notes](../../examples/plugins/dsh-notes/) · Declare `dsh.client` and `exports["./client"]` in `package.json`. Pair the browser half with [daemon RPCs](../reference/plugin-interface.md#dsh-plugins).
- [Snippet Vault](../../examples/plugins/snippet-vault/) · Headless `index.server.ts` with manifest `managerActions`.
- [Shared Bookmarks](../../examples/plugins/dual-client-bookmarks/) · Both clients share one server, RPCs and validation. hexu prefers the native entry. Paseo loads `index.client.tsx`.

## Define the manifest, RPC, and UI

1. Place [`hexu-plugin.json` or `paseo-plugin.json`](external-plugins.md#repository-layout) beside entries. Customize the [checklist manifest](../../examples/plugins/workspace-checklist/paseo-plugin.json) with unique stable `id`, `name`, `description` and minimum daemon/app versions.
2. Define [contracts](../../examples/plugins/dual-client-bookmarks/shared/contracts.ts) with `defineRpc` and Zod. Register [handlers](../../examples/plugins/dual-client-bookmarks/index.server.ts) via `server.handle` in `index.server.ts`’s default export. Access `hexu-paseo` resources through the caller’s `context.paseo`. Undeclared RPC permissions default to Owner’s `daemon.manage`.
3. Check [SDK types](https://github.com/hexuai/hexu-server/blob/main/scripts/plugin-host/hexu.d.ts) and [slot support](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md#what-hexu-ui-shows). Register UI in the client default export. Use `page` for Tools, `action` with `slash` for commands, and [semantic `useTheme()` colors plus visible status text](../../examples/plugins/build-monitor/index.hexu.tsx). Paseo clients need phone-sized layouts, React Native controls and `theme.colors`.

Share contracts and plain data in `shared/`. Isolate dependencies in entries or `client/` and `server/`. Clean up timers and subscriptions. Persist across reloads via settings or daemon-side `dataDir`.

## Add typed settings

- [Schema](../../examples/plugins/focus-timer/shared/contracts.ts) · Version with `defineSettings`. Focus Timer bounds host-scoped durations and supplies defaults.
- [Server](../../examples/plugins/focus-timer/index.server.ts) · Call `server.registerSettings` and read current preferences each session start. Always validate server-side, even with form checks. AOT uses a Zod shim.
- [Form](../../examples/plugins/focus-timer/index.client.tsx) · Load values and display drafts via `useSettings`. Save against the revision at edit start. On conflicting saves, show the error and offer reload.

## Expose actions to Manager

Separate `effect: "read"` from `effect: "change"` (mutations or triggered work require confirmation). [Build Monitor](../../examples/plugins/build-monitor/index.hexu.tsx) separates status from retry.

- Native · Register `ui.action` with ID, title, object-shaped JSON Schema input and handler (usually calls an RPC).
- Paseo · Describe, classify or hide imported RPCs by ID in [`managerActions`](../../examples/plugins/focus-timer/paseo-plugin.json).
- Headless · [Opt in](../../examples/plugins/snippet-vault/paseo-plugin.json) with `"rpc": true` per RPC. Match keys to RPC names. Supply `title`, `description`, `effect` and object-shaped JSON Schema `input`. hexu compiles a bridge for discovery and execution.

Validate untrusted inputs server-side. Return compact structured results without credentials, private content, raw environment variables or subprocess errors. [Snippet Vault](../../examples/plugins/snippet-vault/index.server.ts) lists names and lengths, leaving content RPC unlisted. Check [confirmation, output and client limits](../reference/plugin-interface.md#safety-and-limits).

## Ship the plugin in a tool repository

Copy the [starter](../../examples/plugins/external-repo-starter/hexu-plugin/README.md) alongside tool sources (e.g. `gust/hexu-plugin/`) with manifest, server, native entry and README. Probe your tool using fixed commands or validated arguments. Set a short timeout. Return only required UI or Manager fields.

[Install from a subfolder](external-plugins.md). The daemon loads its manifest.

- Local development · `hexu plugin add "$PWD/hexu-plugin" --link --enable`
- Managed Git · `hexu plugin add 'owner/tool?path=hexu-plugin#v1.0.0'`
- Running daemon · `hexu-server plugin install github:owner/tool:hexu-plugin --ref v1.0.0`

## Verify both halves

On Linux with Node.js 24+ and a C compiler, [prepare Porffor and check isolation](../cookbook/adding-a-plugin.md#3-validate-compilation-and-contracts). From the umbrella checkout, reuse that compiler with sibling `hexu-server` and `hexu-paseo` repositories (overrides `HEXU_SERVER_REPO_DIR` and `HEXU_PASEO_DIR`).

```sh
node scripts/porffor-plugin-examples-check.ts "$porffor_checkout"
```

The [gallery check](../../scripts/porffor-plugin-examples-check.ts) compiles every client (both bookmark entries and headless bridge included), loads each library and exchanges UI events and RPC answers with handlers. Add scenarios for new examples.

Test valid and invalid daemon requests, Manager `describe` schemas, reads, confirmed changes, empty data, failures and recovery as in the build dashboard scenario.

- Server edits · `hexu plugin reload <id>` on the test daemon. On older CLIs, use `hexu-server plugin reload <id>`. For startup or RPC failures, run `hexu-server plugin logs <id>`.
- Native edits · Recompile in hexu.
- React Native (`index.client.tsx`) · Reload and test narrow windows and dark themes.

| Symptom | Check |
| --- | --- |
| Missing Tools row | Connected daemon running plugin, compiled plugins enabled, page registered |
| Missing AOT export | Adapter imports and supported primitives |
| Missing Porffor/esbuild | Pinned compiler and dependencies in `HEXU_PASEO_DIR` (default `../hexu-paseo`) |
| RPC/save failure | Logs and input/output schemas. Reload stale settings before retrying. |
| Missing Manager action | Library advertisement, manifest visibility and recompilation |
