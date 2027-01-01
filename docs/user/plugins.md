# Plugins

Plugins extend hexu with daemon RPCs, agent tools, Manager actions, and native `hexu-ui` screens. **Review plugin source before enabling:** plugins execute with the daemon's host permissions.

## Install plugins from a repository or folder

### Desktop (`hexu-ui`)

1. Open **Settings → Plugins → Add from repo / folder**.
2. Pick **Active workspace**, paste a local path or Git source (`owner/repo`, HTTPS, or SSH with optional `?path=...#ref`), or click **Choose folder**.
3. Click **Discover**, inspect the ID, adapter, badges, and declared permissions, then choose **Install** (copy) or **Link** (local development checkout).

### CLI (`hexu plugin`)

```sh
hexu plugin discover ./gust --json
hexu plugin add ./gust --plugin gust --link --enable
hexu plugin list
hexu plugin update gust
hexu plugin remove gust
```

CLI installs default to disabled unless `--enable` is passed and take effect on the next daemon start. See [repository plugin installation](../guides/external-plugins.md) for source URL syntax, manifest rules (`hexu-plugin.json` / `paseo-plugin.json`), and Manager installation actions.

## Bundled plugins

`hexu install` seeds bundled plugins on fresh or hexu-managed homes (leaving unmigrated upstream Paseo homes untouched until `hexu migrate` or `hexu plugins sync`):

| Plugin | Purpose | Default | Guide |
| --- | --- | --- | --- |
| `manager` | Pinned workspace assistant, voice commands, Memory, layout/schedule/MicroVM actions | Enabled | [Manager](../../plugins/manager/README.md) |
| `cua-driver` | Host and container Computer Use (`Desktop` tab) with DMA-BUF/SHM, TailRemote, and VNC | Enabled | [Computer Use](../../plugins/cua-driver/README.md) |
| `sortie` | Remote Sortie VM sessions, live CPU/RAM/disk/net stats, saved logs, sync/shell | Enabled if `sortie` on `PATH` | [Sortie](../../plugins/sortie/README.md) |
| `visual-ask` | Interactive native visual widgets for coding agents | Enabled | [Visual Ask](../../plugins/visual-ask/README.md) |
| `parquet` | Local Parquet event recorder for DuckDB/Polars/Spark (stores full transcripts) | Disabled | [Parquet recorder](../../plugins/parquet/README.md) |
| `shared-board` | EXPERIMENTAL & POTENTIALLY DANGEROUS. Share untrusted workspace or project text by Tailcat ID | Disabled | [Shared Board](../../plugins/shared-board/README.md) |
| `subscriptions` | Multi-account quota tracking, failover, and per-agent account switching | Enabled | [Subscriptions](../guides/hexu-ui.md#subscriptions) |
| `alias` | Custom `/slash` command shortcuts | Enabled | [Plugin controls](../guides/hexu-ui.md#plugin-controls) |
| `cleanup` | Idle subagent, workspace, and worktree cleanup | Enabled | [Resources and cleanup](../guides/hexu-ui.md#resources-and-cleanup) |
| `daybreak` | Hardware-key-gated workflow mode | Enabled if eligible key found | [Plugin controls](../guides/hexu-ui.md#plugin-controls) |
| `yolo` | Time-boxed auto-approval mode (`/yolo`) | Enabled (unarmed) | [Plugin controls](../guides/hexu-ui.md#plugin-controls) |

## Authoring plugins

To build your own plugin with `index.hexu.tsx`, typed settings, and Manager actions, follow [Adding a plugin](../cookbook/adding-a-plugin.md) and the [plugin authoring guide](../guides/writing-plugins.md).
