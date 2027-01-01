# Install a plugin from a repository

Use the desktop app or the `hexu` CLI to find a plugin in a larger repository. Git must be on the host's PATH for remote sources. **Review the source before enabling a plugin.** Plugins run with the daemon's permissions. The author declares permissions and capabilities, and the daemon does not enforce those declarations as a sandbox.

## Desktop

1. Connect to a local daemon that supports plugin installation. Install the matching `hexu` CLI on this computer.
2. Open **Settings → Plugins → Add from repo / folder**.
3. Choose **Active workspace**, paste a folder or Git source, or use **Choose folder** on Linux or Windows.
4. Select **Discover**. Check the ID, directory, adapter, server and client badges, and permissions.
5. Select **Install** for a copy or **Link** for local development. Confirm to enable the plugin. This also switches on daemon plugins if needed.
6. Check the installed card for startup errors. Use **Reload** after editing a linked plugin.

## CLI

Preview candidates without running the plugins. Supply `--plugin` when the repository has several. If IDs repeat, narrow the search with `--path`.

```sh
hexu plugin discover ./gust --json
hexu plugin add ./gust --plugin gust --link --enable
hexu plugin list
hexu plugin update gust
hexu plugin remove gust
```

New CLI installs default to disabled. `--enable` enables both the entry and the plugin system. CLI configuration changes take effect on the next daemon start. Use the desktop flow for a live install. To remove a running plugin, remove it in Settings first, then use the CLI to clean up the copy or link.

The CLI stores files under `PASEO_HOME/plugins/<id>` and private source records under `plugins/.hexu-sources/<id>`. Use `--home` to select a different daemon home. Updates reuse the source, ref and relative directory. Link updates refresh file mappings without editing the checkout. Removing a link leaves the checkout intact.

If a copy has local edits, back it up before using `--force` with add, update or remove. The installer refuses unrelated installations even with `--force`. If registration fails after staging, fix the reported error and retry or run `hexu plugin remove <id>` to discard the staged files.

## Source reference

Local directories take precedence over GitHub shorthand. Remote sources support `owner/repo`, `https://host/owner/repo.git` and `git@host:owner/repo.git`. Use Git credentials configured on the host. Append `#ref` for a branch, tag or commit. The default is the remote HEAD. Use a commit for reproducibility.

```sh
hexu plugin discover 'studio/tools?path=integrations/gust#main'
hexu plugin add 'https://github.com/studio/tools.git#v1' --path integrations/gust --enable
```

Discovery lists the root, `hexu-plugin/`, `paseo-plugin/`, `.hexu/plugins/*` and `plugins/*` first, then other matches up to three levels below the search directory. It skips hidden directories except `.hexu`, plus `node_modules`, `target`, `dist` and `build`. Narrow searches exceeding 4,096 directories or 128 plugins with `--path`. Subdirectories must be relative and cannot contain `..` or symlinks.

## Repository layout

Ship a self-contained directory. The installer copies its contents except Git metadata. Keep dependencies and assets inside it and avoid symlinks. A tool such as gust could ship this tree.

```text
gust/
  integrations/
    hexu-plugin/
      hexu-plugin.json
      index.server.ts
      index.hexu.tsx
```

```json
{
  "id": "gust",
  "name": "Gust",
  "version": "1.0.0",
  "description": "Inspect local runs",
  "permissions": ["read runs"],
  "managerActions": { "runs.list": { "effect": "read" } }
}
```

IDs match `[a-z][a-z0-9-]*` with a 128-byte limit. The daemon reserves `paseo`. A manifest can be named `hexu-plugin.json` or `paseo-plugin.json`. If both exist, their JSON must agree. The installer supplies a Paseo-compatible manifest and maps legacy `index.tpui.tsx` or `.ts` entries to the [hexu adapter](../reference/plugin-interface.md#adapters). For links that need compatibility files, run update after adding top-level files.

## Manager

Use `manager_system_action` with `{"action":"discover_plugins","source":"/work/gust"}` on the daemon host. Review the untrusted result. Pass the same source, optional `path`, selected `pluginId` and returned `fingerprint` to `install_plugin` or `link_plugin`. The fingerprint checks the manifest, entry types, relative path and remote commit. Local code can change independently.

All mutations require `confirm: true` and one connected desktop window. Use `dryRun: true` to preview without staging. Use `plugins` to check the result after a request. The actions `enable_plugin`, `disable_plugin`, `reload_plugin` and `remove_plugin` take `pluginId`. Removal unregisters the plugin just as in Settings.
