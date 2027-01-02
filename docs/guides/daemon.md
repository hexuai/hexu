# Native daemon and `hexu`

On Linux x64, macOS and Windows x64, `hexu` manages `hexu-server`. It manages the bundled Paseo service. See [choosing a host](../architecture.md#managed-host). **Running upstream Paseo? [Check conflicts](#migrate-from-paseo-or-paseo-bun) before [switching](#switch-between-hexu-and-paseo).** Both default to port `6767` and share [one daemon home](#shared-paseo-home).

[All docs](../README.md) · [Quickstart](../../README.md#quickstart) · [Desktop app](hexu-ui.md) · [Install](#installation) · [Trial](#side-by-side-trial) · [Plugins](#bundled-plugins) · [Existing daemon](#use-hexu-ui-with-an-existing-paseo-or-paseo-bun-daemon) · [Shared home](#shared-paseo-home) · [Switch](#switch-between-hexu-and-paseo) · [Migrate](#migrate-from-paseo-or-paseo-bun) · [From TurboPaseo](#migrate-from-turbopaseo) · [Commands](#commands) · [Diagnostics](#diagnostics) · [Updates](#updates-and-rollback) · [SSH](#connect-over-ssh-hexu-ssh) · [Terminals/events](#scriptable-terminals-and-events) · [Limits](#memory-and-cpu-limits) · [Workspace](#per-workspace-containment) · [Disk I/O](#automatic-disk-io-limits-on-linux) · [Temp/cache](#temporary-filesystem) · [Git](#git-executable) · [Workspaces](#workspace-folders) · [XFS](#worktrees-on-xfs) · [Scripts](#scripts-and-agents)

## Installation

Existing upstream Paseo users: use [side-by-side trial](#side-by-side-trial). Fresh homes:
- **Linux x64 / macOS:** run the [quickstart installer](../../README.md#linux-x64) (or download the 3.7 MB static musl Linux GUI installer `hexu-installer-linux-x64` from [`hexu-packages-v*` Releases](https://github.com/hexuai/hexu/releases)); add bin dir to `PATH` if prompted. Script verifies launcher `.sha256`; launcher verifies downloads.
- **Windows x64:** use the [guided installer](../user/getting-started.md#windows-x64). To install from the command line, fetch `hexu-windows-x64.exe` + `.sha256` from newest [CLI release](https://github.com/hexuai/hexu-cli/releases) containing it, verify `Get-FileHash .\hexu-windows-x64.exe -Algorithm SHA256` (PowerShell), rename `hexu.exe` on `PATH`, run `hexu install`, add install `bin` to `PATH`.

Run `hexu start`, verify [`hexu status`](#diagnostics), [connect the app](hexu-ui.md#connect-to-a-daemon).

### Installed files

The default prefix is `~/.local`. A managed install's `<prefix>/bin/hexu`
uses its own prefix, including after `hexu remove`. Set `HEXU_PREFIX` to
target a different prefix explicitly.

- Server bundle: `<prefix>/opt/hexu/paseo-<backend-version>-porffor-<host>/` contains `hexu-server` and the `hexu-paseo` executable and helpers.
- Commands: `<prefix>/bin/hexu` manages the bundle. `<prefix>/bin/hexu-server` runs the active server release. An existing `<prefix>/bin/hexud`, its former name, keeps working, but new installs have none. The installer can add `bin/paseo` on fresh or migrated homes (`.cmd` on Windows).
- Linux/Windows UI: `<prefix>/bin/hexu-ui` + `hexu.desktop` (Linux), `<prefix>/bin/hexu-ui.cmd` (Windows)
- macOS 13+ UI lives in `/Applications/hexu.app` or `~/Applications/hexu.app` if the system folder is unwritable. The quickstart script installs it. If you already have the CLI, run `hexu update --only-ui` to install the app separately. Both methods select the newest release with a macOS disk image and report when none is available. `hexu install` and `hexu update` can update an existing app. `hexu remove` keeps it.

Static Linux resolves `/etc/hosts` and DNS only (no Avahi `.local`). Install Git, coding tools and `clang` separately. Check [external plugin](porffor-port.md#external-plugins-without-nodejs) and [desktop requirements](hexu-ui.md#install-or-build). Standalone `./hexu-server-linux-x64` unpacks to a cache (`HEXU_SERVER_DIR` override). For managed installs use `hexu start`.

### Side-by-side trial

On Linux x64 or macOS, open a separate terminal with the `hexu` CLI on your PATH. Install the server into a temporary prefix with its own state and daemon home. Managed startup reads `daemon.listen` from that home's `config.json`. Choose an unused port, such as 6770.

```sh
trial="$(mktemp -d)" || exit
export HEXU_PREFIX="$trial/install" HEXU_HOME="$trial/state" PASEO_HOME="$trial/daemon"
unset PASEO_LISTEN
mkdir -p "$PASEO_HOME"
printf '%s\n' '{"daemon":{"listen":"127.0.0.1:6770","relay":{"enabled":false}}}' > "$PASEO_HOME/config.json"
hexu update --only-daemon
hexu start
hexu status
```

Verify that `hexu status` reports port 6770. Open your existing desktop app and [connect](hexu-ui.md#connect-to-a-daemon) to `ws://127.0.0.1:6770/ws`. To end the trial, run `hexu stop` in the trial terminal before closing it. The temporary directory holds the trial data.

## Bundled plugins

[Bundled plugins](../../plugins/): [Autoresearch](../../plugins/autoresearch/README.md), Computer Use (`cua-driver`), aliases, cleanup, Daybreak, [Forge](../../plugins/forge/README.md), [Approval Advisor](../../plugins/approval-advisor/README.md), [Kanban](../../plugins/kanban/README.md), [Engineering Records](../../plugins/records/README.md), [Manager](hexu-ui.md#manager), [Agent Freeze](../../plugins/agent-freeze/README.md), [Parquet recorder](../../plugins/parquet/README.md), [Shared Board](../../plugins/shared-board/README.md), [Subscriptions](hexu-ui.md#subscriptions), [Visual Ask](../../plugins/visual-ask/README.md), and YOLO. Standalone plugins such as `devtools` (`maci0/hexu-plugin-devtools`) and `sortie` (`maci0/hexu-plugin-sortie`) are distributed through the [Plugin Shop](https://github.com/hexuai/hexu-plugins) rather than bundled.
- **Fresh home:** `hexu install` copies to `<PASEO_HOME>/plugins/<id>/`, registers in `config.json`, sets `pluginsEnabled` if unset; enables Daybreak if an eligible hardware-key session exists, and seeds `parquet`, `agent-freeze`, and `shared-board` disabled by default.
- **Existing Paseo home:** pre-migration, current launchers skip plugin/config edits on install/update/rollback; opt in via [`hexu migrate`](#migrate-from-paseo-or-paseo-bun) or `hexu plugins sync [--home <path>]`.
- **Updates:** refreshes `.hexu-bundled` dirs, preserves enablement, tracks IDs in `<PASEO_HOME>/plugins/.hexu-seeded.json` (`0600`), skips user-installed/removed seeded plugins.

On compatible local daemons missing Manager, `hexu-ui` installs and enables `<PASEO_HOME>/plugins/.hexu-ui/manager/` live. It sets `pluginsEnabled` only if unset and no other plugin would start. It respects disabled plugins and per-daemon removals, reloading only its own unmodified copies.

After `hexu plugins sync`, run [`hexu restart`](#commands) on hexu. Sync alone does not reload daemons.

## Manage local skills

`hexu skills` manages local `SKILL.md` directories. The launcher bundles [desktop skills](hexu-ui.md#skills) and `hexu`, `hexu-advisor`, `hexu-committee`, `hexu-handoff`, `hexu-help` and `hexu-plugin` offline.

- `hexu skills list --json` checks installed copies and bundled/local sources offline. Reports source, path and status (`installed`, `update-available`, `modified`, `available`). Check Git with `update --check`.
- `hexu skills install hexu` or `hexu skills install hexu-ui-plugin` copies one skill to `~/.agents/skills`. `--all` installs the whole source. Use `--from ./skills` or a Git URL (default branch). Names come from `SKILL.md` frontmatter or folder. `--dir <target>` registers a persistent custom destination.
- `hexu skills update --check` previews changes. Drop `--check` to apply. A name selects one skill across supported and registered directories. `--all` or no name selects all installed skills.
- Review paths with `list` before `hexu skills remove <name>` removes matching copies across those directories.

`.hexu-managed-files.json` records installed hashes. Legacy `.paseo-managed-files.json` installs remain supported (`paseo`, `paseo-*`, `paseo-tidy`). Install/update skip edits (`skipped_user`). Removal refuses them. **Review edits before `--force`.** Forced updates/reinstalls can replace entire directories. Forced removal deletes them. Changes reject symlinked files and skill directories. Reload agent skills afterward.

## Use `hexu-ui` with an existing Paseo or Paseo Bun daemon

Keep Standard Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running; [install `hexu-ui` alone](hexu-ui.md#install-or-build), [connect](hexu-ui.md#connect-to-a-daemon). Check [compatibility](hexu-ui.md#daemon-compatibility) before switching.

## Shared Paseo home

`~/.hexu` (`HEXU_HOME`) holds shared state and `~/.hexu/server/<backend>` backend data. `hexu-paseo` shares sessions and workspaces with upstream Paseo by default.

| Path | Holds |
| --- | --- |
| `~/.hexu/server/paseo` | One folder with `~/.paseo`: `paseo.db`, agents, sessions, workspaces, plugins, daemon settings |
| `~/.hexu/config.json` | [Settings of the `hexu` CLI](#memory-and-cpu-limits) |
| `~/.hexu/ui/` | Settings and state of the app |

Daemon home precedence is `--home <path>` → `$HEXU_HOME/server/paseo` → `PASEO_HOME` → `~/.hexu/server/paseo`. With both variables set, `$HEXU_HOME/server/paseo` shares the folder that `PASEO_HOME` names. `--home` or `PASEO_HOME` alone skips link creation. Standalone server and upstream `paseo` use `--home`, `PASEO_HOME` or `~/.paseo`.

Without an override, `hexu install`, `update`, `start`, `restart`, `plugins sync`, `plugin add`, `service install` and `migrate --fix` create missing home and link without moving or copying data. An existing `~/.paseo` stays and `~/.hexu/server/paseo` links to it. Otherwise `~/.hexu/server/paseo` is the folder and `~/.paseo` the link. [`hexu migrate --move-home --fix`](../migration.md#one-folder-for-both-daemons) moves an existing one. Windows uses a junction without symlink privileges.

- Redirect `~/.hexu/server/paseo` by replacing the link yourself. hexu preserves existing links.
- For isolation, use a real directory there beside an existing `~/.paseo`. `hexu migrate` reports the two homes.
- `~/.hexu/paseo` is the link of hexu 1.1.10 and older. Its folder becomes `~/.hexu/server/paseo`.
- Missing target (e.g. disconnected drive) makes `hexu start` exit 3 without creating an empty home.

### Switch between hexu and Paseo

**Stopping interrupts active turns.** Both daemons share sessions and workspaces. `paseo.pid` allows one per home.

Before switching, compare the installed backend’s `package.json` version with upstream Paseo.

- Paseo 0.23+ uses `paseo.db`. Added columns/tables remain compatible. Breaking changes cause older daemons to refuse startup (`DatabaseSchemaTooNewError`) without modifying data. Update the older daemon.
- Earlier Paseo cannot see sessions migrated into `paseo.db`.
- If upstream Paseo reports missing entry points for bundled Alias, [restore its original plugin entry](../migration.md#restore-the-original-alias-plugin).

After fresh installation or `hexu migrate`, check `readlink -f "$(command -v paseo)"`. If `<prefix>/bin/paseo` targets the managed server, substitute upstream Paseo’s path below.

Without a service

```sh
hexu stop && paseo daemon start     # to Paseo
paseo daemon stop && hexu start     # back to hexu
```

Starting either systemd user unit stops the other.

```sh
systemctl --user start paseo.service    # to Paseo
systemctl --user start hexu.service     # back to hexu
```

Enable only one for next login with `systemctl --user disable hexu.service && systemctl --user enable paseo.service` or the reverse.

## Migrate from Paseo or Paseo Bun

Use [setup wizard](hexu-ui.md#setup-wizard) locally or `hexu migrate` on original home (outside trial shells). **Switching interrupts active agents/turns.**

1. `hexu migrate --dry-run`: inspect home, paths, service, backups (no edits).
2. `hexu migrate`: confirm fixes (backups `.pre-hexu-migrate.bak`; prints manual package-manager/admin steps). A systemd user service becomes `hexu.service`, enabled if the earlier one was; `paseo.service` stays, disabled.
3. Switch via the owner. For [manual or systemd startup](#switch-between-hexu-and-paseo), run `paseo daemon stop` or `paseo-bun daemon stop` then `hexu start`, or use `systemctl --user start hexu.service` for systemd. Desktop-managed daemons skip automatic shutdown. Stop them in their app.
4. Confirm executable and home with `hexu doctor` and `hexu status`. Verify workspaces and agents in `hexu-ui`.

Rollback: [switch back](#switch-between-hexu-and-paseo); restore other files from their backups.

### Migration options

Audits: system packages/global installs/shims (Homebrew, Nix, Flatpak, Scoop, Chocolatey); `PATH` order/symlinks/shell files/agent config/crontabs; user/vendor systemd units, lingering, mount assertions, LaunchAgents, Windows Startup/Scheduled Tasks, XDG autostart; stale sockets, orphans, home/DB ownership, worktrees, unpacked releases, prereqs, plugin conflicts.

Flags: `--dry-run` (inspect only, no prompts); `--fix`/`--apply` (apply user-owned fixes; no prompt in JSON/non-interactive); `--yes`/`-y` (skip confirmation); `--install-service` (with fixes on Linux, create/enable `hexu.service` in `$XDG_CONFIG_HOME/systemd/user` or `~/.config/systemd/user` if missing); `--move-home` (with fixes, move `~/.paseo` to `~/.hexu/server/paseo` and leave a link; daemon stopped); `--include-daemon` (allow switch/restart; unattended: `hexu migrate --fix --include-daemon --yes`).

Generated systemd units run the chosen launcher and home with the install `bin` and absolute user and system directories on `PATH`. The daemon starts when you confirm the switch. macOS migration updates LaunchAgents. On Windows, `hexu migrate` prints the commands for the [sign-in task handoff](../migration.md#windows-sign-in-tasks).

### Migrate from TurboPaseo

TurboPaseo (hexu’s former name) cannot self-update to hexu.

1. Run the [installer](#installation).
2. Run `hexu migrate --dry-run` then `hexu migrate`. Migration copies `turbopaseo/config.json` to `~/.hexu/config.json`, adopts bundled plugins and moves the service to `hexu.service`. Once unused, it removes `paseo-tp`, `tpui`, releases and menu entries and moves `tp` aside.
3. First `hexu-ui` launch copies `tpui` settings, drafts, pairings and statistics to `~/.hexu/ui/`. Crashes, bug reports and microVM records stay behind.

Agents, sessions and workspaces remain in `~/.paseo`, which hexu names `~/.hexu/server/paseo`.

## Commands

`hexu help <cmd>` / `hexu schema <cmd>`. Lifecycle, diagnostics, migration, config, update, SSH, terminal, event, plugin-sync accept `--home <path>` ([default](#shared-paseo-home)).

- `hexu start`: start with saved [limits](#memory-and-cpu-limits).
- `hexu reload`: replace worker on active release; keep supervisor, limits, active turns, terminals.
- `hexu restart`: replace supervisor+worker with saved [limits](#memory-and-cpu-limits). When the running `hexu-server` advertises a warm-handover endpoint (`handover.json`), `hexu restart` and `hexu update --apply` warm the replacement gateway in the background, transfer the listening socket on Unix via `SCM_RIGHTS` (or rebind on Windows), and roll back automatically without dropping live traffic if warm-up fails. On cutover, established WebSocket clients receive `daemon_handover` and reconnect cleanly.
- `hexu stop`: stop daemon, agents, terminals.
- `hexu config [list|get|set|unset]`: list/edit `<name> [<value>]`. `hexu config list --json` returns `items` + shared launcher `path` ([limits](#memory-and-cpu-limits), [mounts](#temporary-filesystem)). Home `config.json` stores [workspace containment](#per-workspace-containment), [ugit](#git-executable), [worktree dir](#workspace-folders).
- [`hexu migrate`](#migrate-from-paseo-or-paseo-bun), [`hexu plugins sync`](#bundled-plugins), [`hexu skills`](#manage-local-skills), [`hexu pair`](#pair-another-device), [`hexu ssh <host>`](#connect-over-ssh-hexu-ssh) (`--list`), [`hexu term`](#scriptable-terminals-and-events), [`hexu events`](#scriptable-terminals-and-events) (text/NDJSON).

**Verify target before `--force`** (`stop`/`reload`/`restart` across installs).

### Diagnostics

- `hexu status [--json]`: release, executable, home, unit, uptime, start time, RSS, swap, CPU, providers, relay (Linux adds threads, fds, cgroup v2); read-only `/api/health` (250 ms timeout: healthy/unresponsive/not ready). **Standard Paseo** warns of [missing features](hexu-ui.md#daemon-compatibility) (`-o text` in pipelines).
- `hexu doctor`: checks install, launchers, daemon target (foreign owner: compare executable vs prefix dir; **switching interrupts work**: stop via owning launcher/service, `hexu start` from target install on same home, re-run `hexu doctor`). Reports [outdated local skills](hexu-ui.md#skills) in `issues` (when release has files/checksums) and missing [Computer Use prereqs](../../plugins/cua-driver/README.md#set-up-the-daemon-host) (non-failing).
- `hexu logs [-n N] [-f]`: default 100 lines (`--lines`, `--follow`; e.g. `hexu logs -n 50 -f`).

When **Doctor** offers a Hexu repair command, copy it from the CLI output or from **Settings → Doctor**. A scoped repair keeps the inspected install prefix and daemon home in the command, including when you used `--home`. Run these commands in a Unix shell on Linux or macOS and in PowerShell on Windows. Scripts can read `findings[].fix_command` from `hexu doctor --json` when a scoped command is available.

### Scriptable terminals and events

Accept `--host <url>` or `PASEO_HOST` (WS URL, `host:port`, Unix socket), else local daemon; set `PASEO_PASSWORD` if needed. Target terminals by ID, unique prefix, or label. The CLI stores terminal metadata in `hexu-term-state.json` (`0600`) under the [selected daemon home](#shared-paseo-home) and looks up records for the connected host.

```sh
hexu term run --label review
hexu term send review 'git status --short' Enter
hexu term capture review --lines 20
hexu term attach review
```

`Ctrl+]` detaches leaving shell running. One-shot: `hexu term run --label checks -- bun test`, then `hexu term wait checks`.
- `hexu term list [--workspace <id>] [--json]`: ID, label, status, exit code, cwd, workspace.
- `hexu term run [--label <name>] [--cwd <dir>] [--workspace <id>] [--] [cmd...]`: start the default shell or run a command. The current directory is resolved locally for a local daemon. For a remote daemon, pass an absolute `--cwd` on the remote host. Without `--workspace`, the daemon opens the workspace for that directory.
- `hexu term wait <id-or-label> [--timeout <sec>]`: wait and return the exit code, or report an error if it is unknown. The CLI saves exit codes for local commands started with `hexu term run`. For a remote command, wait while it is running so the daemon can deliver the exit code.
- `hexu term capture <id-or-label> [--lines <N>] [--raw]`: screen+scrollback (`-n`/`--lines`, `--raw` ANSI).
- `hexu term send <id-or-label> <text...> [--literal]`: expands `Enter`, `Tab`, `C-c`, etc. unless `--literal`.
- `hexu term attach <id-or-label>`: raw TTY, live resize, `Ctrl-]` detach, auto-reconnect across disconnects/restarts.
- `hexu term kill <id-or-label> [--workspace <id>]` stops one; `hexu term kill --orphans [--dry-run] [--workspace <id>]` reaps/previews orphaned detached sessions (preserves workspace scripts & attached terminals).
- `hexu events [--type <filter>] [--agent <id>] [--workspace <id>] [--json]`: read-only WS stream until `SIGINT`/`SIGTERM`/stdout close. `--type`: comma-separated categories/names/globs (e.g. `agent,terminal --json`); filter by `--agent` (ID/prefix) or `--workspace`.

### Updates and rollback

`hexu update --check [--json]` previews launcher, desktop client and server updates for the current platform. See [release tracks](../releases/releases.md#release-tracks) for tag names and `hexu help update` for flags. Updating replaces files on disk. The running daemon uses its current release until you switch it.

- `hexu install [local-build]`: latest or local build (e.g. `dist/hexu-server-linux-x64` + adjacent `.sha256`).
- `hexu update`/`upgrade`: launcher, daemon, UI. `--apply` switches running local daemon from this install on daemon/plugin change ([may interrupt turns](#memory-and-cpu-limits)).
- Server updates keep a newer installed desktop client and retain the current client while a compatible desktop build is pending. Use `hexu update --only-ui` to install the desktop client on its own.
- Select one component with `--only-ui` (macOS `hexu-ui-macos.dmg`), `--only-hexu` (checks SHA-256 and `--version` before activation) or `--only-daemon` (also `--only daemon` or legacy `--only hexud`). Daemon updates include eligible bundled plugins.
- `hexu releases`: retained, active, rollback releases.
- `hexu rollback [tag]`: select previous/named (`hexu restart` to switch); `--only hexu`/`--only hexu-ui` rolls back that program only.
- `hexu prune [--dry-run] [--keep <N>]`: preview/delete older releases (default keep 3, min 1).
- `hexu remove` or `hexu uninstall`: run `hexu stop` first, then remove managed releases and launchers. The `hexu` command, daemon home and saved settings stay in place. On macOS, the app in Applications also stays installed. Run `hexu install` with the same daemon home to reuse its saved data. If the daemon home is inside the managed release directory, removal stops to protect it.

Without `--apply`: `hexu restart` (full) or `hexu reload` (worker), then `hexu status`. `hexu` <= v0.22.4-13: run `hexu update` twice. Linux x64 `install`/`update` accept `--appimage`. Verifies `transcribe.cpp` SHA-256 (Vulkan/CPU Linux+Windows, Metal Apple Silicon, CPU Intel Mac; version in `transcribe.json`).

#### Earlier versions and automatic rollback

Keeps current + 3 prior versions; `hexu install`/`update` prune older after verified install (never current, rollback target, or in-use). Under `<prefix>/opt/hexu/`:
- `hexu` (`versions/hexu/<tag>/`): must report tag + read command table before/after swap; else restores old, `hexu update` fails.
- `hexu-server` (`paseo-<backend-version>-porffor-<host>[-N]/`): must answer within 120 s of `hexu start`/`restart`/`reload`/`update --apply` (`HEXU_START_WINDOW=<sec>`) and stay up. If it fails, `current` reverts to the last answering release and starts it. The command reports the cause.
- `hexu-ui` (`versions/hexu-ui/<tag>/`): must show window + keep event loop up 1 s ([`hexu-ui` rollback](hexu-ui.md#when-a-new-version-does-not-start)).

`hexu update` skips abandoned or rolled-back versions until a newer release unless forced (`--only hexu`, `--only daemon`, `--only hexu-ui`). Inspect `skipped` with `hexu update --check --json`.

Without a previously responsive local release or when started outside `hexu` (e.g. systemd), daemons lack automatic rollback. Use `hexu rollback && hexu restart`.

Installation preserves external `bin/paseo`. An external `bin/hexu-server` stops the installation. Both survive rollback.

## Pair another device

Follow the [pairing steps](../user/cli-and-hosts.md#pairing-mobile-devices-hexu-pair) to connect a client through the relay.

- `--home <path>` selects another local daemon home. `--host <endpoint>` selects a running daemon. Use one or the other.
- A local offer can be generated while the daemon is stopped. Start it before connecting.
- Output is text in a terminal and JSON when redirected. Use `--output text` or `--json` to choose a format explicitly.

For a direct connection, enter a [WebSocket address the client can reach](../user/cli-and-hosts.md#pairing-mobile-devices-hexu-pair).

## Connect over SSH (`hexu ssh`)

Uses SSH client (`User`, `Port`, `IdentityFile`, `ProxyJump`, agent), no relay.
1. `hexu ssh --list`: concrete `~/.ssh/config` + include aliases (no wildcards/negations; `--config <path>` or `HEXU_SSH_CONFIG`).
2. `hexu ssh <host>` (alias or `user@host`): inspect missing/stopped remote daemon first (**`--bootstrap` can install software and start remote daemon**).
3. Opens/reuses persistent loopback tunnel in `<PASEO_HOME>/hosts.json`; interactive runs launch `hexu-ui` at `ws://127.0.0.1:<port>/ws` if installed (`--no-open` skips).

Stable local port `16767..17766` (override `--port <port>`; destination `--remote-port <port>`). Non-interactive/`--json` uses SSH batch mode (configure auth first).

## Memory and CPU limits

Linux `hexu start` applies `~/.hexu/config.json` to daemon+descendants. Edit `hexu config set/unset`, apply `hexu restart`, verify `hexu status`. Formats (shared with [workspace limits](#per-workspace-containment)): binary `K`/`M`/`G`/`T` (decimals OK) or whole `1%` to `100%` (RAM for memory/swap).

- `memory` (default `80%` RAM): size (`16G`), %, min `256M`, `none`
- `cpu` (default `95%` cores): %, cores (`2.5`, min `0.1`), `none`
- `swap` (default `none`, unlimited): size, %, `0` (no swap), `none`
- `tasks` (default `none`, unlimited): count >=100, `none`
- `sandbox` (default `auto`): transient systemd scope → writable `cgroup` v2 → `ulimit` (or `none`). First two cap group (OOM kill, CPU throttle); `ulimit` caps memory per process. With `memory=none`, the fallback keeps any limit inherited from the parent process. `hexu-ui` **Resources** edits local `hexu` CPU live+persists (separate systemd units keep own).

`hexu restart` preserves state, history, queues and terminals with existing limits. Clients reconnect. Linux/macOS `--keep-agents` preserves agent processes. Windows or older versions may interrupt turns. `agents.resumeOnStartup` resumes eligible work.

Use `hexu start` for CLI limits. `hexu-server daemon start` bypasses them. Without `loginctl enable-linger`, systemd stops services at logout. Register separately for boot startup.

## Per-workspace containment

Covers agents, MCP stdio, terminals, scripts (default off). Enable: `hexu config set workspace-sandbox auto` (reloads `daemon.workspaceSandbox` from `<PASEO_HOME>/config.json`); disable: `hexu config unset workspace-sandbox`. Caps (default `none`): `workspace-memory` (size/% RAM, min `16M`), `workspace-swap` (size/% RAM/`0`), `workspace-cpu` (>=`0.1` cores or % cores), `workspace-tasks` (`16` to `4,294,967,295`).

Backends (`hexu config set workspace-sandbox <mode>`):
- `cgroup` (Linux cgroup v2): `workspaces/ws_*` under `hexu` delegated parent (`daemon/`+`workspaces/`); global+workspace caps, `cpu.weight`, scoped OOM, atomic `cgroup.kill` on archive.
- `systemd` (Linux): transient `paseo-<home>-ws_*.slice`, runtime limits, `systemctl stop`.
- `job` (Windows 8+): named Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, no breakaway), memory/CPU/proc caps, `TerminateJobObject`.
- `process-group` (macOS/POSIX): process-group + `PASEO_WORKSPACE_SANDBOX_ID` orphan cleanup; **no** aggregate RAM/CPU/task caps.
- `auto`: Linux `cgroup`→`systemd`→`process-group`; Windows `job`; macOS `process-group`.

Linux `hexu start` sets `Delegate=yes` before `bwrap` (`*-mount`), under global limits, compatible with `launchWrap`. `<PASEO_HOME>/workspace-sandboxes.json` (`0600`) tracks sandboxes so post-restart archive kills old terminals and `setsid()`/double-forked orphans. `hexu status` reports cgroup count/RAM; `hexu doctor` flags `workspace-sandbox=cgroup` lacking delegated `workspaces/`.

## Automatic disk I/O limits on Linux

**Resources → Disk limit → Auto** caps I/O on Btrfs commit stalls, low metadata, kernel I/O pressure, writeback, busy disks (escalates immediately; 3 calmer samples lower one step):
- **Gentle:** read unlimited; write 150 MiB/s, 2,000 IOPS
- **Heavy:** read 150 MiB/s, 2,000 IOPS; write 40 MiB/s, 500 IOPS
- **Strict:** read 50 MiB/s, 500 IOPS; write 10 MiB/s, 150 IOPS

Needs local daemon in own systemd unit, writable cgroup v2 `io.max`, no existing caps. Targets populated `workspaces/` (else daemon+children); menu shows target/disks. **No limit** or normal `hexu-ui` exit removes session caps.

## Temporary filesystem

Linux mounts default `none` (host). Set `tmpfs` (RAM) or absolute writable dir (bind):
- `/tmp` (`tmp-mount`; `TMPDIR`, `TMP`, `TEMP`): temp, sockets, scratch
- `/var/tmp` (`var-tmp-mount`; no env): persistent temp
- `~/.scratch` (`scratch-mount`; no env): agent scratch
- `~/.cache` (`cache-mount`; `XDG_CACHE_HOME`): `uv`, `pip`, `go-build`, `zig`, `ccache`, `sccache`, `pnpm`, `yarn`, Playwright, HuggingFace, clones
- `~/.npm` (`npm-mount`; `npm_config_cache`): `npm`/`npx` cache/logs

Keep `PASEO_HOME`/repos outside replaced dirs; prefer disk binds for `~/.cache`/`~/.npm` (copy caches first; `tmpfs` clears per daemon, uses RAM). Outside processes keep host dirs. **Resources → Scratch files** inspects daemon's `/tmp`, `/var/tmp`, `~/.scratch`, `~/.cache`.

### Daemon started by `hexu`

Needs `bwrap`, unprivileged user namespaces, short writable `XDG_RUNTIME_DIR` outside replaced dirs. `tmpfs` counts against daemon memory limit. Example: `hexu config set tmp-mount tmpfs`, `hexu config set cache-mount /mnt/paseo-xfs/cache` (`hexu config unset <key>` reverts). **Stopping closes agents/terminals.** Apply: `hexu stop && hexu start`.

### Existing systemd user service

Needs user-writable mounts + unprivileged user namespaces ([systemd.exec](https://man7.org/linux/man-pages/man5/systemd.exec.5.html)). Edit via `systemctl --user edit hexu.service` (`paseo.service` for upstream Paseo):

RAM `tmpfs`:
```ini
[Service]
TemporaryFileSystem=/tmp:mode=1777 /var/tmp:mode=1777 %h/.scratch:mode=0700
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

Disk binds (writable `tmp`, `var-tmp`, `scratch`, `cache`, `npm` under `/mnt/paseo-xfs`; subset: matching paths/vars only):
```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-xfs
[Service]
BindPaths=/mnt/paseo-xfs/tmp:/tmp /mnt/paseo-xfs/var-tmp:/var/tmp /mnt/paseo-xfs/scratch:%h/.scratch /mnt/paseo-xfs/cache:%h/.cache /mnt/paseo-xfs/npm:%h/.npm
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_CACHE_HOME=%h/.cache npm_config_cache=%h/.npm XDG_RUNTIME_DIR=%t
```

`AssertPathIsMountPoint=` blocks startup if unmounted. Apply: `systemctl --user restart hexu.service` (closes unit terminals); verify `findmnt -T /tmp` in agent shell.

## Git executable

Daemon uses Git by default. Opt in to experimental ugit: **Settings → Git → Use ugit** or `hexu config set ugit true` (not fully tested; may cause unexpected Git issues). `hexu config set ugit false` forces Git; `hexu config unset ugit` / `hexu config set ugit auto` restores default. `PASEO_GIT_USE_UGIT` overrides config.

## Workspace folders

**New worktree** = managed Git; **Project folder** = existing checkout; **No project** = managed non-Git in `<PASEO_HOME>/workspaces`. Worktree parent: **Settings → Git → Worktrees → Worktree directory** or `hexu config set worktrees-root <path>` (relative to home; blank/`auto` = `<PASEO_HOME>/worktrees`). Restart to apply.

## Worktrees on XFS

`worktrees.root` parents **New worktree** (existing/direct `git worktree add` unchanged). Fixed-size XFS on Btrfs caps space and isolates metadata churn:
1. Mount fixed-size XFS at `/mnt/paseo-xfs` (outside worktree/temp paths), writable `worktrees`, `tmp`, `cache` (`df -h /mnt/paseo-xfs`). Loopback: opt. `chattr +C` pre-alloc (no checksums/compression on disposable Btrfs scratch), preallocate full size, `mkfs.xfs -m reflink=1`, persist `loop` mount before starting `hexu-server` ([mkfs.xfs](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [mount loop](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs attrs](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).
2. `hexu config set worktrees-root /mnt/paseo-xfs/worktrees` ([workspace folders](#workspace-folders)).
3. Opt. `/tmp`+`~/.cache`: copy caches first, add disk drop-in above (`tmp`/`cache` only; keep `AssertPathIsMountPoint=/mnt/paseo-xfs` even for worktrees alone; keep memory limits).
4. `systemctl --user restart hexu.service`, create workspace, verify `findmnt -T "$PWD"` and `findmnt -T /tmp`.

Keep mounted while active; Git reflinks require same XFS mount (benchmark stock Git first).

## Scripts and agents

Output defaults text in TTY, JSON elsewhere; flags `--output`/`-o auto|text|json`, `--json`, `--quiet`/`-q` (suppress progress). Results → stdout; progress/recovery hints/errors → stderr. `hexu --help` (`-h`) and `hexu --version` return plain text; `hexu schema` gives machine-readable info ([clispec](https://clispec.dev) 0.2; text errors follow 0.3 draft). Non-interactive/JSON skip [migration prompts](#migration-options). Distinct exit codes.

Build and test the [Rust CLI](https://github.com/hexuai/hexu-cli) from its checkout with `gust cargo build --locked --bin hexu` and `gust cargo test --locked`. See [development](../development.md) for installer tests against a mock release server. Linux Blender/SolidCraft: [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md).
