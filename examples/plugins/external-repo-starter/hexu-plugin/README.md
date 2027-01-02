# Tool Status (External Repository Starter)

Starter template for shipping a plugin inside an external tool repository (such as `<tool>/hexu-plugin/`). Checks `git --version` on the daemon using fixed arguments and returns availability and version without exposing raw process output.

| Field | Value |
| --- | --- |
| **Plugin ID** | `external-repo-starter` (replace with your own unique ID when copying) |
| **Adapter pattern** | Native Hexu (`index.hexu.tsx` + `index.server.ts`) |
| **Supported hosts** | **Hexu** (`hexu-ui` compiled native UI + `hexu-server` / `hexu-paseo`); uses `paseo-plugin.json` so daemon RPCs also load on **upstream Paseo** (add `index.client.tsx` for a stock Paseo UI) |
| **Manifest** | [paseo-plugin.json](paseo-plugin.json) (`requirements.paseo: ">=0.22.4"`) |
| **State** | Cached daemon probe result in memory (resets on reload) |

## Entry points & metadata

- [paseo-plugin.json](paseo-plugin.json): Dual-compatible manifest (`id: "external-repo-starter"`, `requirements.paseo: ">=0.22.4"`). Keeping the filename `paseo-plugin.json` lets both `hexu plugin add` and `paseo plugin install` load the subfolder directly.
- [index.hexu.tsx](index.hexu.tsx): Native Hexu status card (`tool`, icon `Wrench`) with a **Check again** button and direct `ui.action` registrations.
- [index.server.ts](index.server.ts): Daemon RPCs (`tool.status`, `tool.refresh`) running fixed `git --version` via `execFile` with a 3-second timeout and 1024-byte buffer cap, keeping raw stdout, stderr, and process errors out of responses.

### Manager actions (registered via `ui.action`)

| Action ID | Effect | Input | Purpose |
| --- | --- | --- | --- |
| `tool.status` | `read` | `{}` | Read cached availability and version (runs probe if uncached) |
| `tool.refresh` | `read` | `{}` | Re-run the daemon probe and update cached status |

## Customize and try locally

Copy this directory into your tool repository as `hexu-plugin/`, choose your own `id` in `paseo-plugin.json`, and replace the `git --version` probe with your tool's version or health check (the tool must be on the daemon's `PATH`).

### Test directly from the `hexu` checkout

```bash
hexu plugin discover "$PWD/examples/plugins/external-repo-starter/hexu-plugin" --json
hexu plugin add "$PWD/examples/plugins/external-repo-starter/hexu-plugin" --link --enable
```

### Local development in your tool repository

From the root of your tool checkout:

```bash
# Hexu linked development
hexu plugin add "$PWD/hexu-plugin" --link --enable

# Upstream Paseo local install
paseo plugin install "$PWD/hexu-plugin"
```

### Install from a GitHub subfolder release

Replace `owner/tool` and `v1.0.0` with your repository and tag:

```bash
# Hexu CLI
hexu plugin add 'owner/tool?path=hexu-plugin#v1.0.0'

# Upstream Paseo or live daemon CLI
paseo plugin install github:owner/tool:hexu-plugin --ref v1.0.0
```

Enable **Settings -> Experimental -> Compiled plugins** in `hexu-ui` (Linux), select **Compile** beside the plugin, and open **Tools -> Tool Status**. Reload daemon edits with `hexu plugin reload external-repo-starter` (or your custom ID).

## Related docs

- [Plugin examples](../../README.md)
- [Write and ship a plugin](../../../../docs/guides/writing-plugins.md)
- [Install a plugin from a repository](../../../../docs/guides/external-plugins.md)
