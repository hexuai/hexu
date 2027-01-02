# Install a plugin from a repository

**Review source before enabling.** Plugins inherit daemon permissions. Declared permissions and capabilities provide no sandbox. Remote sources require Git on the host’s `PATH`.

## Desktop

1. Connect to a compatible local daemon and install the matching `hexu` CLI locally.
2. Open **Settings → Plugins → Add from repo / folder**.
3. Select **Active workspace**, paste a folder or Git source, or **Choose folder** (Linux/Windows).
4. Select **Discover**. Check ID, directory, adapter, server/client badges and permissions.
5. **Install** copies files. **Link** uses a development checkout. Confirm for live activation, enabling daemon plugins if needed.
6. Check the installed card for errors. **Reload** linked edits.

## CLI

Discovery runs no plugin code. Select among multiple plugins with `--plugin`. Disambiguate duplicate IDs with `--path`.

```sh
hexu plugin discover ./gust --json
hexu plugin add ./gust --plugin gust --link --enable
hexu plugin list
hexu plugin update gust
hexu plugin remove gust
```

- New installs default to disabled. Pass `--enable` when adding a plugin to turn on the plugin and the plugin system for the next daemon start. Use [Desktop](#desktop) to register and activate a new plugin on a running daemon.
- `hexu plugin list` reads the saved configuration. In JSON, `pluginsEnabled` is the daemon-wide switch and each plugin’s `enabled` value is its own setting. Both have to be on for the plugin to start. For an already registered plugin on a running daemon with the plugin system enabled, use `hexu plugin enable <id>` or `hexu plugin disable <id>`.
- Remove a running plugin in Settings before cleaning up its source with the CLI.
- After editing a linked plugin or updating an enabled copy in place, run `hexu plugin reload gust` to apply the change. Reloading can interrupt work handled by that plugin. Use `--host <endpoint>` to reload it on a remote daemon. If the update changes the configured path, follow the CLI’s restart prompt.
- Under the daemon home (`--home`), files live in `PASEO_HOME/plugins/<id>` and private records in `plugins/.hexu-sources/<id>`. Updates reuse source, ref and relative directory. Link updates refresh mappings. Neither updating nor removing links edits the checkout.
- **Back up edited copies before forced add, update or removal.** Even `--force` refuses unrelated installations. After staged registration fails, fix and retry or discard with `hexu plugin remove <id>`.

### Reinstall a plugin

Uninstalling leaves saved settings in `plugin-settings/<plugin-id>/` in the
daemon home. Reinstall under the same plugin ID on the same daemon to pick up
those settings automatically.

To restore an unmodified bundled plugin removed in Settings, run
`hexu plugin add <retained-plugin-directory> --enable` for the same daemon
home. For Alias, the directory is `plugins/alias/` inside that home.
Restart the daemon if it is running.

Older daemons can delete settings during removal. If Settings says an update
is required, disable the plugin until you can update the daemon. Then remove
it from Settings or through Manager.

## Source reference

Local folders override GitHub shorthand. Remote sources use host Git credentials and accept `owner/repo`, `https://host/owner/repo.git` or `git@host:owner/repo.git`. Append `#ref` (branch, tag or commit, default remote HEAD). Pin commits for reproducibility.

```sh
hexu plugin discover 'studio/tools?path=integrations/gust#main'
hexu plugin add 'https://github.com/studio/tools.git#v1' --path integrations/gust --enable
```

Discovery prioritizes root, `hexu-plugin/`, `paseo-plugin/`, `.hexu/plugins/*` and `plugins/*`, then searches three levels deep. It skips hidden directories except `.hexu`, plus `node_modules`, `target`, `dist` and `build`. Above 4,096 directories or 128 plugins, narrow with `--path`. Require relative subdirectories without `..` or symlinks.

## Repository layout

Bundle dependencies and assets without symlinks. Installation copies the directory except Git metadata.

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

- IDs must match `[a-z][a-z0-9-]*` (128 bytes maximum, `paseo` reserved).
- `hexu-plugin.json` and `paseo-plugin.json` must agree if both exist. The installer supplies a Paseo-compatible manifest and maps legacy `index.tpui.tsx` or `.ts` to the [hexu adapter](../reference/plugin-interface.md#adapters).
- Update links requiring compatibility files after adding top-level files.

## Manager

Mutations require `confirm: true` and one connected desktop window. Preview without staging using `dryRun: true`.

1. On the daemon host call `manager_system_action` with `{"action":"discover_plugins","source":"/work/gust"}`. Treat results as untrusted.
2. Pass the same source, optional `path`, selected `pluginId` and returned `fingerprint` to `install_plugin` or `link_plugin`. The fingerprint covers manifest, entry types, relative path and remote commit. Local code can change independently.
3. Check results with `plugins`. Use `pluginId` for `enable_plugin`, `disable_plugin`, `reload_plugin` or `remove_plugin`. Removal unregisters as in Settings.
