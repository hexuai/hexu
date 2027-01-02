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

- New installs default to disabled. `--enable` activates the plugin and plugin system at the next daemon start. Use [Desktop](#desktop) to install and activate a new plugin on an already running daemon. Remove running plugins in Settings before CLI cleanup.
- After editing a linked plugin or updating an enabled copy, run `hexu plugin reload gust` to apply the change without restarting the daemon. Reloading can interrupt work handled by that plugin. Use `--host <endpoint>` to reload it on a remote daemon.
- On upstream Paseo daemons (or directly against a live backend), install and reload with `paseo plugin install <path>` and `paseo plugin reload <id>` (or `hexu-server --host <endpoint> plugin install` / `reload`). Plugins packaged with `paseo-plugin.json` work across both CLIs.
- Under the daemon home (`--home`), files live in `PASEO_HOME/plugins/<id>` and private records in `plugins/.hexu-sources/<id>`. Updates reuse source, ref and relative directory. Link updates refresh mappings. Neither updating nor removing links edits the checkout.
- **Back up edited copies before forced add, update or removal.** Even `--force` refuses unrelated installations. After staged registration fails, fix and retry or discard with `hexu plugin remove <id>`.

### Reinstall a plugin

Uninstalling leaves saved settings in `plugin-settings/<plugin-id>/` in the
daemon home. Reinstall under the same plugin ID on the same daemon to pick up
those settings automatically.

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
      paseo-plugin.json
      assets/
        screenshot-runs.png
      shared/
        contracts.ts
      index.server.ts
      index.hexu.tsx        # native Hexu UI (optional)
      index.client.tsx      # Paseo React Native UI for stock Paseo + Hexu (optional)
```

```json
{
  "id": "gust",
  "name": "Gust",
  "description": "Inspect local runs and trigger retries.",
  "requirements": { "paseo": ">=0.23.0" },
  "media": ["assets/screenshot-runs.png"],
  "managerSummary": {
    "id": "gust",
    "description": "Local Gust run counts and latest failure status."
  },
  "managerActions": {
    "runs.list": {
      "title": "List local runs",
      "description": "List recent Gust runs without mutating state.",
      "effect": "read",
      "input": { "type": "object", "properties": {}, "additionalProperties": false }
    },
    "runs.retry": {
      "title": "Retry a run",
      "description": "Re-run a failed Gust job by ID.",
      "effect": "change",
      "input": {
        "type": "object",
        "properties": { "runId": { "type": "string", "minLength": 1 } },
        "required": ["runId"],
        "additionalProperties": false
      }
    },
    "runs.debug-dump": { "hidden": true }
  }
}
```

### Manifest compatibility and metadata rules

- **Prefer `paseo-plugin.json` for cross-host compatibility.** Both Hexu and upstream Paseo read `paseo-plugin.json`, and stock Paseo safely ignores additive Hexu fields such as `managerSummary`, `managerActions`, and `wasm`. Use `hexu-plugin.json` only if the plugin is Hexu-only (the `hexu` installer supplies a Paseo-compatible manifest on install, while `paseo plugin install` requires `paseo-plugin.json` directly).
- **Dual manifests must agree identically.** If both `hexu-plugin.json` and `paseo-plugin.json` exist in the same folder, they MUST match identically or discovery fails closed.
- **ID grammar:** `id` must match `[a-z][a-z0-9-]*`, be at most 128 bytes, and cannot be the reserved ID `paseo`.
- **Verified assets and versions:** Set `requirements.paseo` to the minimum compatible daemon version, and verify every relative path in `media` exists on disk inside the plugin folder with no symlinks.
- **WASM ABI v1 modules:** Experimental WASM plugins declare `"wasm": { "abi": 1, "ui": "ui.wasm", "server": "server.wasm" }` (omitting unused roles) using root-relative paths with forward slashes and no manifest `build` commands. See [WASM UI PoC](../research/wasm-plugin-poc.md) and [WASM server PoC](../research/wasm-server-plugin-poc.md).
- **Legacy entries and links:** The installer maps legacy `index.tpui.tsx` or `.ts` to the [hexu adapter](../reference/plugin-interface.md#adapters). Update links requiring compatibility files after adding top-level files.
- See the [Plugin metadata quality checklist](writing-plugins.md#plugin-metadata-quality-checklist) and [Cross-host compatibility rules](writing-plugins.md#cross-host-compatibility-rules) before shipping.

## Manager

Mutations require `confirm: true` and one connected desktop window. Preview without staging using `dryRun: true`.

1. On the daemon host call `manager_system_action` with `{"action":"discover_plugins","source":"/work/gust"}`. Treat results as untrusted.
2. Pass the same source, optional `path`, selected `pluginId` and returned `fingerprint` to `install_plugin` or `link_plugin`. The fingerprint covers manifest, entry types, relative path and remote commit. Local code can change independently.
3. Check results with `plugins`. Use `pluginId` for `enable_plugin`, `disable_plugin`, `reload_plugin` or `remove_plugin`. Removal unregisters as in Settings.
