# Sortie for Paseo

Browse Sortie sessions on the selected daemon host (search name, ID, state, backend, profile, repo, branch); open details and saved run log preview.

## Install

Requires Paseo 0.22.4+ and `sortie -o json ls` on daemon PATH. Enable **Settings → Plugins**, then run on the daemon host from the TurboPaseo checkout:

```sh
paseo plugin install "$PWD/plugins/sortie"
```

Open **Sortie** in the sidebar. In TurboPaseo, enable **Settings → Plugins → Compiled plugins → Run compiled plugins**, click **Compile all**, then open **Tools → Sortie**.

## Session data

Running sessions sort first. Fleet counts follow the search filter. Cards show the backend and any saved hardware and network details from `sortie libvirt`. Saved details can be stale. Header shows the refresh time; failed refreshes keep the prior list marked stale.

## Live stats

**Show live stats** graphs CPU, memory, disk, and network (last 2 min) for running machines on the current page (and in details) with per-machine CPU and RAM histories using one `sortie stats` SSH stream per machine (wakes sleeping machines; stops 15 s after last panel closes; persists until **Stop stats** or app close in native clients).

## Sortie Manager

**Open Sortie Manager** launches `sortie manager` on loopback (own free port; stops with plugin) and opens it signed in (built-in browser in TurboPaseo, new tab on web, otherwise system browser; daemon host only). Needs its release-pinned Bun (`~/.bun/bin` checked before PATH).

## Saved logs

On-demand preview (<=200 lines, 16,000 chars) reads local saved log only (never attaches). Plugin RPCs require daemon-owner access.

## Workspace view

**Sortie** pill opens the workspace tab alongside **Files**/**Changes** (Explorer in clients that support workspace panels), filtered to the checkout's GitHub origin and exact branch; pill shows running count when available. Sidebar **Sortie** lists all host sessions.

## Workspace terminals

- **Sync** uploads the selected workspace to `~/sortie-sync` on a running machine. Check for secrets first. Matching files are overwritten and remote-only files remain.
- **Open shell** starts SSH. **Attach** reconnects to the workload. **Follow logs** streams output in a separate terminal. Close it to stop following.
- **Launch session:** detached Git workspace run (review repo, branch, backend, profile; may incur charges; progress/errors in terminal).
- **Stop workload:** keeps machine. **Resume machine:** Grok/RunPod only. **Release machine:** requires exact name (or ID if unnamed) and runs Sortie's removal checks. Refresh list after command finishes.
