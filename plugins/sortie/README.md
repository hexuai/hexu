# Sortie

Browse Sortie sessions and saved run logs on your daemon host (search name, ID, state, backend, profile, repo, or branch) with resource details and workspace terminal controls.

![Sortie showing resource charts and controls for a running release VM](assets/screenshot-sessions.png)

[Launch a session with a workspace, backend and profile](assets/screenshot-launch.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `sortie` |
| **Display name** | Sortie |
| **Summary** | Browse Sortie sessions and saved run logs on your host. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.22.4` |
| **Entrypoints** | `index.server.ts`, `index.client.tsx` (Paseo React Native client) |

## Host compatibility

- **Hexu (`hexu-ui` / `hexu-server` / `hexu-cli`):** Bundled with Hexu. In `hexu-ui`, enable **Settings → Plugins → Compiled plugins → Run compiled plugins** (or **Settings → Experimental → Compiled plugins**), select **Compile all**, and open **Tools → Sortie** or the workspace **Sortie** tab.
- **Upstream Paseo (desktop / mobile / web / daemon `>=0.22.4`):** Compatible directly via `paseo-plugin.json` and `index.client.tsx`. The sidebar **Sortie** screen works across desktop, mobile, and web; the workspace panel and composer pill are feature-guarded (`workspaceLayout` and `addComposerPillItem`) and appear automatically on hosts that support workspace panels.
- **Daemon host prerequisites:** Requires `sortie` on the daemon `PATH` (`sortie -o json ls`). **Open Sortie Manager** also requires release-pinned Bun (`~/.bun/bin` checked before `PATH`).

## Install and reload

Bundled with Hexu. To install from a `hexu` repository checkout on a compatible daemon (`>=0.22.4`):

- **Hexu CLI:**
  ```sh
  hexu plugin add "$PWD/plugins/sortie" --enable
  # For a linked development checkout:
  hexu plugin add "$PWD/plugins/sortie" --link --enable
  # Reload after server edits:
  hexu plugin reload sortie
  ```
- **Upstream Paseo CLI:**
  ```sh
  paseo plugin install "$PWD/plugins/sortie"
  # Reload after updates:
  paseo plugin reload sortie
  ```

## Manager integration

- **`managerSummary` (`sortie`):** Registered via the read-only `manager.summary` RPC and available headlessly through `manager_plugin_summaries`. Reports Sortie VM session counts by machine, backend, and profile.
- **`managerActions`:**

  | Action ID | Effect | Description |
  | --- | --- | --- |
  | `sessions.list` | `read` | List Sortie sessions. Job 0 refreshes; while pending, resend the returned job number. |
  | `sessions.saved-log` | `read` | Read a session's saved run log. |
  | `terminals.workspaces` | `read` | Find workspaces that can open a Sortie terminal. |
  | `terminals.profiles` | `read` | List launch profiles. |
  | `sessions.load` | `change` | Measure CPU, memory and disk of up to 12 sessions. Can wake sleeping machines. |
  | `terminals.start` | `change` | Open a terminal to attach to, sync, follow, launch, stop, resume or release a session. |

  `change` actions require explicit confirmation (`confirm: true`) in Manager. `manager.open` is marked `"hidden": true` in `paseo-plugin.json` because it returns a signed-in local Sortie Manager URL.

## Session data

Running sessions sort first; fleet counts follow the search filter. Cards show backend and saved `sortie libvirt` hardware/network details (which may be stale). The header shows refresh time; failed refreshes keep the prior list marked stale.

## Live stats

**Show live stats** graphs CPU/memory/disk/network (2 min) for running machines on the current page and details (per-machine CPU/RAM history) via 1 `sortie stats` SSH stream per machine (wakes sleeping machines; stops 15 s after the last panel closes; persists until **Stop stats** or app close in native clients).

## Sortie Manager

**Open Sortie Manager** runs `sortie manager` on loopback (free port; stops with the plugin) and opens signed in (built-in browser in Hexu, new tab on web, else system browser; daemon host only). Needs release-pinned Bun (`~/.bun/bin` checked before `PATH`).

## Saved logs

On-demand preview (`<= 200` lines / 16,000 chars) reads the local saved log only (never attaches).

## Workspace view

The **Sortie** pill opens a workspace tab beside **Files** / **Changes** (on workspace-panel clients), filtered to the checkout's GitHub origin and exact branch; the pill shows the running count when available. Sidebar **Sortie** lists all host sessions.

## Workspace terminals

- **Sync:** Uploads the workspace to `~/sortie-sync` on a running machine (check secrets first; overwrites matching files, keeps remote-only files).
- **Open shell:** SSH. **Attach:** Reconnect workload. **Follow logs:** Separate streaming terminal (close to stop).
- **Launch session:** Detached Git run (check repo/branch/backend/profile; may incur charges; output in terminal).
- **Stop workload:** Keeps machine. **Resume machine:** Grok/RunPod only. **Release machine:** Exact name (or ID if unnamed); runs Sortie removal checks. Refresh after completion.

## Permissions and safety

- **Permissions:** All Sortie RPCs and `manager.summary` require daemon-owner `daemon.manage` access.
- **Side-effect awareness:** `sessions.load` and live stats can wake sleeping machines; `terminals.start` can upload workspace files (audit for secrets before syncing), launch cloud VMs that incur charges, or release machines. `manager.open` binds loopback on the daemon host only and is hidden from Manager.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
