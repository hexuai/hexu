# Sortie for Paseo

Browse Sortie sessions on selected daemon host (search name/ID/state/backend/profile/repo/branch) with details+saved run log previews.

## Install

Needs Paseo 0.22.4+ and `sortie -o json ls` on daemon PATH. Enable **Settings → Plugins**, then on daemon host from repo root: `paseo plugin install "$PWD/plugins/sortie"`. Open sidebar **Sortie**. hexu-ui: **Settings → Plugins → Compiled plugins → Run compiled plugins**, **Compile all**, **Tools → Sortie**.

## Session data

Running sessions sort first; fleet counts follow search filter. Cards show backend+saved `sortie libvirt` hardware/network details (may be stale). Header shows refresh time; failed refreshes keep prior list marked stale.

## Live stats

**Show live stats** graphs CPU/memory/disk/network (2 min) for running machines on current page+details (per-machine CPU/RAM history) via 1 `sortie stats` SSH stream/machine (wakes sleeping machines; stops 15s after last panel closes; persists until **Stop stats**/app close in native clients).

## Sortie Manager

**Open Sortie Manager** runs `sortie manager` on loopback (free port; stops with plugin), opens signed in (built-in browser in hexu-ui, new tab on web, else system browser; daemon host only). Needs release-pinned Bun (`~/.bun/bin` checked before PATH).

## Saved logs

On-demand preview (<=200 lines/16,000 chars) reads local saved log only (never attaches). RPCs need daemon-owner access.

## Workspace view

**Sortie** pill opens workspace tab beside **Files**/**Changes** (workspace-panel clients), filtered to checkout's GitHub origin+exact branch; pill shows running count when available. Sidebar **Sortie** lists all host sessions.

## Workspace terminals

- **Sync:** uploads workspace to `~/sortie-sync` on running machine (check secrets first; overwrites matching, keeps remote-only).
- **Open shell:** SSH. **Attach:** reconnect workload. **Follow logs:** separate streaming terminal (close to stop).
- **Launch session:** detached Git run (check repo/branch/backend/profile; may incur charges; output in terminal).
- **Stop workload:** keeps machine. **Resume machine:** Grok/RunPod only. **Release machine:** exact name (or ID if unnamed), runs Sortie removal checks. Refresh after completion.
