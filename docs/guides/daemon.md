# Native daemon and `hexu`

`hexu-server` is the managed background service for hexu. The [1.0 gateway](../architecture.md#managed-host) supervises the bundled native `hexu-paseo` backend. Use `hexu` to install and manage it on Linux x64, macOS, and Windows x64. **Already running upstream Paseo? [Check conflicts](#migrate-from-paseo-or-paseo-bun) first.** Both use `~/.paseo` and port `6767` by default. See [switch between installations](#switch-between-hexu-and-paseo).

[All docs](../README.md) · [Quickstart](../../README.md#quickstart) · [Desktop app](hexu-ui.md) · [Install](#installation) · [Trial](#side-by-side-trial) · [Plugins](#bundled-plugins) · [Existing daemon](#use-hexu-ui-with-an-existing-paseo-or-paseo-bun-daemon) · [Shared home](#shared-paseo-home) · [Switch](#switch-between-hexu-and-paseo) · [Migrate](#migrate-from-paseo-or-paseo-bun) · [From TurboPaseo](#migrate-from-turbopaseo) · [Commands](#commands) · [Diagnostics](#diagnostics) · [Updates](#updates-and-rollback) · [SSH](#connect-over-ssh-hexu-ssh) · [Terminals/events](#scriptable-terminals-and-events) · [Limits](#memory-and-cpu-limits) · [Workspace](#per-workspace-containment) · [Disk I/O](#automatic-disk-io-limits-on-linux) · [Temp/cache](#temporary-filesystem) · [Git](#git-executable) · [Workspaces](#workspace-folders) · [XFS](#worktrees-on-xfs) · [Scripts](#scripts-and-agents)

## Installation

Existing upstream Paseo users: use [side-by-side trial](#side-by-side-trial). Fresh homes:
- **Linux x64 / macOS:** run the [quickstart installer](../../README.md#linux-and-macos); add bin dir to `PATH` if prompted. Script verifies launcher `.sha256`; launcher verifies downloads.
- **Windows x64:** fetch `hexu-windows-x64.exe` + `.sha256` from newest [CLI release](https://github.com/maci0/hexu-cli/releases) containing it, verify `Get-FileHash .\hexu-windows-x64.exe -Algorithm SHA256` (PowerShell), rename `hexu.exe` on `PATH`, run `hexu install`, add install `bin` to `PATH`.

Run `hexu start`, verify [`hexu status`](#diagnostics), [connect the app](hexu-ui.md#connect-to-a-daemon).

### Installed files

Default prefix `~/.local` (keep `HEXU_PREFIX` set for later `hexu` calls if changed):
- Server bundle: `<prefix>/opt/hexu/paseo-<backend-version>-porffor-<host>/` contains `hexu-server` and the `hexu-paseo` executable and helpers.
- Commands: `<prefix>/bin/hexu` manages the bundle. The installer retains the compatibility alias `<prefix>/bin/hexud` and can add `bin/paseo` on fresh or migrated homes (`.cmd` on Windows).
- Linux/Windows UI: `<prefix>/bin/hexu-ui` + `hexu.desktop` (Linux), `<prefix>/bin/hexu-ui.cmd` (Windows)
- macOS 13+ UI: `/Applications/hexu.app` (`~/Applications/hexu.app` if unwritable); picks newest macOS release (reports missing UI without DMG; `hexu update` updates app; `hexu remove` keeps it).

Static Linux resolves `/etc/hosts`+DNS only (no Avahi `.local`). Install Git, coding tools, and `clang` separately. See the [external plugin requirements](porffor-port.md#external-plugins-without-nodejs) and [desktop requirements](hexu-ui.md#install-or-build). The standalone `./hexu-server-linux-x64` launcher unpacks to an installation cache. Set `HEXU_SERVER_DIR` to select the cache directory. Use `hexu start` for a managed installation.

### Side-by-side trial

Launcher on `main` detects existing Paseo homes (config/DB/PID/socket, no hexu markers), skips `paseo`, leaves existing commands/daemons/units untouched ([plugins](#bundled-plugins)). **Released installers may pull older launchers that write plugins to existing homes.** Use an unused prefix, home, and port in a separate shell (keep trial `bin` off `PATH`, Linux x64/macOS):

```sh
export HEXU_PREFIX="$HOME/.local/hexu-trial" PASEO_HOME="$HOME/.paseo-trial" PASEO_LISTEN=127.0.0.1:6770
curl -fsSL https://hexu.ai/install.sh | sh
"$HEXU_PREFIX/bin/hexu" start
"$HEXU_PREFIX/bin/hexu" status
```

Verify port 6770; [connect the app](hexu-ui.md#connect-to-a-daemon) to `ws://127.0.0.1:6770/ws` (normal UI paths apply). Cleanup: `"$HEXU_PREFIX/bin/hexu" stop`, close shell.

## Bundled plugins

[Plugins](../../plugins/): Computer Use, aliases, cleanup, Daybreak, [Manager](hexu-ui.md#manager), [Parquet recorder](../../plugins/parquet/README.md), [Subscriptions](hexu-ui.md#subscriptions), [Visual Ask](../../plugins/visual-ask/README.md), YOLO, [Sortie](../../plugins/sortie/README.md).
- **Fresh home:** `hexu install` copies to `<PASEO_HOME>/plugins/<id>/`, registers in `config.json`, sets `pluginsEnabled` if unset; enables Sortie if CLI found, Daybreak if eligible hardware-key session exists, and seeds `parquet` disabled by default.
- **Existing Paseo home:** pre-migration, current launchers skip plugin/config edits on install/update/rollback; opt in via [`hexu migrate`](#migrate-from-paseo-or-paseo-bun) or `hexu plugins sync [--home <path>]`.
- **Updates:** refreshes `.hexu-bundled` dirs, preserves enablement, tracks IDs in `<PASEO_HOME>/plugins/.hexu-seeded.json` (`0600`), skips user-installed/removed seeded plugins.

If Manager is missing on a compatible local daemon, `hexu-ui` installs/enables `<PASEO_HOME>/plugins/.hexu-ui/manager/` live, sets `pluginsEnabled` only if unset and no other plugin would start, keeps disabled plugins off, remembers per-daemon removals, reloads only unmodified own copies. `hexu plugins sync` does not reload running daemons; run [`hexu restart`](#commands) on hexu.

## Manage local skills

Use `hexu skills` to manage local `SKILL.md` directories. The launcher embeds the [desktop skills](hexu-ui.md#skills) and core `hexu` skills (`hexu`, `hexu-advisor`, `hexu-committee`, `hexu-handoff`, `hexu-help`, `hexu-plugin`) for offline installation, while keeping backwards compatibility with `paseo` and `paseo-*` skills.

- `hexu skills list --json` reports each installed copy and each available bundled skill with its source, path, and status. Status is `installed`, `update-available`, `modified`, or `available`. Listing checks bundled and local sources offline. Use `update --check` to check a Git source.
- `hexu skills install hexu` or `hexu skills install hexu-ui-plugin` copies one skill to `~/.agents/skills`. Use `--all` for every skill from the selected source. Use `--from ./skills` for a local directory, or pass a Git repository URL to use its default branch. `hexu` takes the name from `SKILL.md` frontmatter, falling back to the containing folder. Use `--dir <target>` to install to a different skills directory. `hexu` remembers custom directories across commands.
- `hexu skills update --check` reports pending updates without changing installed copies. Drop `--check` to apply updates. Pass a name to select one skill across the supported agent directories and registered custom directories. Use `--all` or omit the name to select all installed skills.
- `hexu skills remove <name>` removes the named skill from those directories. Review the paths with `list` first.

`hexu` records installed file hashes in `.hexu-managed-files.json` and retains backwards compatibility with existing `.paseo-managed-files.json` installs (including `paseo`, `paseo-*`, and `paseo-tidy`). Install and update report edited copies as `skipped_user`. Removal refuses edited copies. **Pass `--force` only after reviewing local changes**. A forced update or reinstall can replace the entire skill directory, and a forced removal deletes it. `hexu` rejects symlinked files and skill directories when modifying skills. Reload agent skills after changes.

## Use `hexu-ui` with an existing Paseo or Paseo Bun daemon

Keep Standard Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running; [install `hexu-ui` alone](hexu-ui.md#install-or-build), [connect](hexu-ui.md#connect-to-a-daemon). Check [compatibility](hexu-ui.md#daemon-compatibility) before switching.

## Shared Paseo home

hexu keeps its own state in `~/.hexu` (`HEXU_HOME`) and stores per-backend data under `~/.hexu/<backend>`. For the `hexu-paseo` backend, `~/.hexu/paseo` links to `~/.paseo` so sessions and workspaces interoperate with upstream Paseo:

| Path | Holds |
| --- | --- |
| `~/.hexu/paseo` | Link to `~/.paseo`: `paseo.db`, agents, sessions, workspaces, plugins, daemon settings |
| `~/.hexu/config.json` | [Settings of the `hexu` CLI](#memory-and-cpu-limits) |
| `~/.hexu/ui/` | Settings and state of the app |

`hexu install`, `start`, `restart`, `service install` and `migrate --fix` create the link, and `~/.paseo` if it is missing. Nothing is copied or moved. On Windows the link is a directory junction if the account may not create symbolic links.

The daemon home is the first of these: `--home <path>`, `PASEO_HOME`, the folder that `~/.hexu/paseo` leads to, `~/.paseo`. Commands that get one of the first two create no link.

- **Other folder:** replace `~/.hexu/paseo` with a link to it. hexu never changes an existing link.
- **Home of its own:** put a real folder at `~/.hexu/paseo`. hexu then shares nothing with Paseo.
- **Missing folder:** if the link leads to a folder that is gone, such as one on a drive that is not connected, `hexu start` fails with exit code 3 and starts no empty home.

The standalone server and upstream `paseo` commands use `--home`, `PASEO_HOME`, or `~/.paseo` for the backend home.

### Switch between hexu and Paseo

Both daemons see the same sessions and workspaces. Only one can run on a home at a time: `paseo.pid` in the home refuses the second. **Stopping a daemon interrupts active turns.**

Without a service:

```sh
hexu stop && paseo daemon start     # to Paseo
paseo daemon stop && hexu start     # back to hexu
```

After a fresh install or `hexu migrate`, `<prefix>/bin/paseo` can point to the managed server. Check with `readlink -f "$(command -v paseo)"`, and call upstream Paseo by its own path if so.

With systemd user services, starting one unit stops the other:

```sh
systemctl --user start paseo.service    # to Paseo
systemctl --user start hexu.service     # back to hexu
```

The enabled unit starts at the next login. Keep one enabled: `systemctl --user disable hexu.service && systemctl --user enable paseo.service`, or the reverse.

Versions limit the way back:

- **Paseo 0.23 and later** keep sessions in `paseo.db`. Added tables and columns do not disturb the other daemon. After a breaking schema change the older daemon refuses to start with `DatabaseSchemaTooNewError` and leaves the data alone: update it.
- **Paseo before 0.23** does not read `paseo.db`, so sessions that a newer daemon moved there are missing in it.

Compare the bundled backend version in the installed `package.json` with the version of your upstream Paseo before switching.

## Migrate from Paseo or Paseo Bun

Use [setup wizard](hexu-ui.md#setup-wizard) locally or `hexu migrate` on original home (outside trial shells). **Switching interrupts active agents/turns.**

1. `hexu migrate --dry-run`: inspect home, paths, service, backups (no edits).
2. `hexu migrate`: confirm fixes (backups `.pre-hexu-migrate.bak`; prints manual package-manager/admin steps). A systemd user service becomes `hexu.service`, enabled if the earlier one was; `paseo.service` stays, disabled.
3. Switch via owning method: manual (`paseo daemon stop` / `paseo-bun daemon stop`, then `hexu start`); systemd user unit (`systemctl --user start hexu.service`, which stops `paseo.service`); desktop-managed (stop in owning app; auto-shutdown skipped).
4. Run `hexu doctor` and `hexu status` to confirm the executable and backend home. Verify your workspaces and agents in `hexu-ui`.

Rollback: [switch back](#switch-between-hexu-and-paseo); restore other files from their backups.

### Migration options

Audits: system packages/global installs/shims (Homebrew, Nix, Flatpak, Scoop, Chocolatey); `PATH` order/symlinks/shell files/agent config/crontabs; user/vendor systemd units, lingering, mount assertions, LaunchAgents, Windows Startup/Scheduled Tasks, XDG autostart; stale sockets, orphans, home/DB ownership, worktrees, unpacked releases, prereqs, plugin conflicts.

Flags: `--dry-run` (inspect only, no prompts); `--fix`/`--apply` (apply user-owned fixes; no prompt in JSON/non-interactive); `--yes`/`-y` (skip confirmation); `--install-service` (with fixes on Linux, create/enable `hexu.service` in `$XDG_CONFIG_HOME/systemd/user` or `~/.config/systemd/user` if missing); `--include-daemon` (allow switch/restart; unattended: `hexu migrate --fix --include-daemon --yes`).

Generated units run chosen launcher/home with `PATH` = install `bin` + absolute user-manager/system dirs; enabled without starting unless daemon switch confirmed. macOS updates LaunchAgents; Windows Startup/Scheduled Tasks inspect-only.

### Migrate from TurboPaseo

TurboPaseo is the former name of hexu. Its programs cannot update themselves to hexu:

1. Run the [installer](#installation).
2. `hexu migrate --dry-run`, then `hexu migrate`. It copies `turbopaseo/config.json` to `~/.hexu/config.json`, takes over the bundled plugins, moves a service to `hexu.service`, and, once nothing runs from them, removes `paseo-tp`, `tpui`, their releases and menu entries and moves `tp` aside.
3. Start `hexu-ui`. On its first start it copies settings, drafts, pairings and statistics of `tpui` to `~/.hexu/ui/`. Crash records, bug reports and microVM records stay behind in the old state folder.

Agents, sessions and workspaces stay in `~/.paseo`.

## Commands

`hexu help <cmd>` / `hexu schema <cmd>`. Lifecycle, diagnostics, migration, config, update, SSH, terminal, event, plugin-sync accept `--home <path>` ([default](#shared-paseo-home)).

- `hexu start`: start with saved [limits](#memory-and-cpu-limits).
- `hexu reload`: replace worker on active release; keep supervisor, limits, active turns, terminals.
- `hexu restart`: replace supervisor+worker with saved [limits](#memory-and-cpu-limits).
- `hexu stop`: stop daemon, agents, terminals.
- `hexu config [list|get|set|unset]`: list/edit `<name> [<value>]`. `hexu config list --json` returns `items` + shared launcher `path` ([limits](#memory-and-cpu-limits), [mounts](#temporary-filesystem)). Home `config.json` stores [workspace containment](#per-workspace-containment), [ugit](#git-executable), [worktree dir](#workspace-folders).
- [`hexu migrate`](#migrate-from-paseo-or-paseo-bun), [`hexu plugins sync`](#bundled-plugins), [`hexu skills`](#manage-local-skills), [`hexu pair`](#pair-another-device), [`hexu ssh <host>`](#connect-over-ssh-hexu-ssh) (`--list`), [`hexu term`](#scriptable-terminals-and-events), [`hexu events`](#scriptable-terminals-and-events) (text/NDJSON).

**Verify target before `--force`** (`stop`/`reload`/`restart` across installs).

### Diagnostics

- `hexu status [--json]`: release, executable, home, unit, uptime, start time, RSS, swap, CPU, providers, relay (Linux adds threads, fds, cgroup v2); read-only `/api/health` (250 ms timeout: healthy/unresponsive/not ready). **Standard Paseo** warns of [missing features](hexu-ui.md#daemon-compatibility) (`-o text` in pipelines).
- `hexu doctor`: checks install, launchers, daemon target (foreign owner: compare executable vs prefix dir; **switching interrupts work**: stop via owning launcher/service, `hexu start` from target install on same home, re-run `hexu doctor`). Reports [outdated local skills](hexu-ui.md#skills) in `issues` (when release has files/checksums) and missing [Computer Use prereqs](../../plugins/cua-driver/README.md#set-up-the-daemon-host) (non-failing).
- `hexu logs [-n N] [-f]`: default 100 lines (`--lines`, `--follow`; e.g. `hexu logs -n 50 -f`).

### Scriptable terminals and events

Accept `--host <url>` or `PASEO_HOST` (WS URL, `host:port`, Unix socket), else local daemon; set `PASEO_PASSWORD` if needed. Target terminals by ID, unique prefix, or label. Local state: `<PASEO_HOME>/hexu-term-state.json` (`0600`).

```sh
hexu term run --label review
hexu term send review 'git status --short' Enter
hexu term capture review --lines 20
hexu term attach review
```

`Ctrl+]` detaches leaving shell running. One-shot: `hexu term run --label checks -- bun test`, then `hexu term wait checks`.
- `hexu term list [--workspace <id>] [--json]`: ID, label, status, exit code, cwd, workspace.
- `hexu term run [--label <name>] [--cwd <dir>] [--workspace <id>] [--] [cmd...]`: default shell or cmd (no `--workspace`: cwd locally, `.` remotely).
- `hexu term wait <id-or-label> [--timeout <sec>]`: block, propagate exit code.
- `hexu term capture <id-or-label> [--lines <N>] [--raw]`: screen+scrollback (`-n`/`--lines`, `--raw` ANSI).
- `hexu term send <id-or-label> <text...> [--literal]`: expands `Enter`, `Tab`, `C-c`, etc. unless `--literal`.
- `hexu term attach <id-or-label>`: raw TTY, live resize, `Ctrl-]` detach, auto-reconnect across disconnects/restarts.
- `hexu term kill <id-or-label> [--workspace <id>]` stops one; `hexu term kill --orphans [--dry-run] [--workspace <id>]` reaps/previews orphaned detached sessions (preserves workspace scripts & attached terminals).
- `hexu events [--type <filter>] [--agent <id>] [--workspace <id>] [--json]`: read-only WS stream until `SIGINT`/`SIGTERM`/stdout close. `--type`: comma-separated categories/names/globs (e.g. `agent,terminal --json`); filter by `--agent` (ID/prefix) or `--workspace`.

### Updates and rollback

`hexu update --check [--json]` previews [three tracks](../releases/releases.md#release-tracks) (4 s timeout each): launcher (`hexu-v*`), UI (`hexu-ui-v*`), server bundle (`hexu-server-v*`). Check `hexu help update` for installed flags. Disk files update while running daemon keeps old release.

- `hexu install [local-build]`: latest or local build (e.g. `dist/hexu-server-linux-x64` + adjacent `.sha256`).
- `hexu update`/`upgrade`: launcher, daemon, UI. `--apply` switches running local daemon from this install on daemon/plugin change ([may interrupt turns](#memory-and-cpu-limits)).
- Use `--only-ui`, `--only-daemon`, or `--only-hexu` to update one component. Updating the daemon also updates eligible bundled plugins. `--only daemon` and the compatibility form `--only hexud` also select the daemon. On macOS the UI update uses `hexu-ui-macos.dmg`. The CLI update verifies SHA-256 and `--version` before activation.
- `hexu releases`: retained, active, rollback releases.
- `hexu rollback [tag]`: select previous/named (`hexu restart` to switch); `--only hexu`/`--only hexu-ui` rolls back that program only.
- `hexu prune [--dry-run] [--keep <N>]`: preview/delete older releases (default keep 3, min 1).
- `hexu remove`: remove release/links (stop daemon first; keeps launcher, settings, `~/.paseo`).

Without `--apply`: `hexu restart` (full) or `hexu reload` (worker), then `hexu status`. `hexu` <= v0.22.4-13: run `hexu update` twice. Linux x64 `install`/`update` accept `--appimage`. Verifies `transcribe.cpp` SHA-256 (Vulkan/CPU Linux+Windows, Metal Apple Silicon, CPU Intel Mac; version in `transcribe.json`).

#### Earlier versions and automatic rollback

Keeps current + 3 prior versions; `hexu install`/`update` prune older after verified install (never current, rollback target, or in-use). Under `<prefix>/opt/hexu/`:
- `hexu` (`versions/hexu/<tag>/`): must report tag + read command table before/after swap; else restores old, `hexu update` fails.
- `hexu-server` (`paseo-<backend-version>-porffor-<host>[-N]/`): must answer within 120 s of `hexu start`/`restart`/`reload`/`update --apply` (`HEXU_START_WINDOW=<sec>`) and stay up. If it fails, `current` reverts to the last answering release and starts it. The command reports the cause.
- `hexu-ui` (`versions/hexu-ui/<tag>/`): must show window + keep event loop up 1 s ([`hexu-ui` rollback](hexu-ui.md#when-a-new-version-does-not-start)).

`hexu update` skips rolled-back/abandoned versions until newer release unless forced with `--only hexu`, `--only daemon`, or `--only hexu-ui`. `hexu update --check --json` reports skipped releases under `skipped`. No auto-rollback for daemons without a prior answering release on this host or non-`hexu` starters (e.g. systemd): use `hexu rollback && hexu restart`. The installer preserves an external `bin/paseo`. A foreign `bin/hexud` conflicts with the installed compatibility alias. Both external files survive rollback.

## Pair another device

**Anyone with the pairing QR code or link can access the daemon.** Keep it private. Run `hexu pair` on the host to invoke the managed backend's pairing command. Use `--home <path>` for a different local home, `--host <endpoint>` for a running daemon, and `--relay` for relay pairing. Scan the QR code in the hexu or Paseo mobile app, or copy the link. Redirected output defaults to JSON. An offline offer activates on start.

## Connect over SSH (`hexu ssh`)

Uses SSH client (`User`, `Port`, `IdentityFile`, `ProxyJump`, agent), no relay.
1. `hexu ssh --list`: concrete `~/.ssh/config` + include aliases (no wildcards/negations; `--config <path>` or `HEXU_SSH_CONFIG`).
2. `hexu ssh <host>` (alias or `user@host`): inspect missing/stopped remote daemon first (**`--bootstrap` can install software and start remote daemon**).
3. Opens/reuses persistent loopback tunnel in `<PASEO_HOME>/hosts.json`; interactive runs launch `hexu-ui` at `ws://127.0.0.1:<port>/ws` if installed (`--no-open` skips).

Stable local port `16767..17766` (override `--port <port>`; destination `--remote-port <port>`). Non-interactive/`--json` uses SSH batch mode (configure auth first).

## Memory and CPU limits

Linux `hexu start` applies `~/.hexu/config.json` to daemon+descendants. Edit `hexu config set/unset`, apply `hexu restart`, verify `hexu status`. Formats (shared with [workspace limits](#per-workspace-containment)): binary `K`/`M`/`G`/`T` (decimals OK) or whole `1%`–`100%` (RAM for memory/swap).

- `memory` (default `80%` RAM): size (`16G`), %, min `256M`, `none`
- `cpu` (default `95%` cores): %, cores (`2.5`, min `0.1`), `none`
- `swap` (default `none`, unlimited): size, %, `0` (no swap), `none`
- `tasks` (default `none`, unlimited): count >=100, `none`
- `sandbox` (default `auto`): transient systemd scope → writable `cgroup` v2 → `ulimit` (or `none`). First two cap group (OOM kill, CPU throttle); `ulimit` caps per-process memory only. `hexu-ui` **Resources** edits local `hexu` CPU live+persists (separate systemd units keep own).

`hexu restart` keeps state, history, queues, and terminals. Existing terminals keep their old limits and clients reconnect. On Linux and macOS, `--keep-agents` preserves agent processes. Windows or older versions can interrupt turns. `agents.resumeOnStartup` resumes eligible work. The legacy direct `hexud daemon start` command bypasses CLI-applied limits. Use `hexu start` to apply them. Without `loginctl enable-linger`, systemd stops the service at logout. To start at boot, register the service separately.

## Per-workspace containment

Covers agents, MCP stdio, terminals, scripts (default off). Enable: `hexu config set workspace-sandbox auto` (reloads `daemon.workspaceSandbox` from `<PASEO_HOME>/config.json`); disable: `hexu config unset workspace-sandbox`. Caps (default `none`): `workspace-memory` (size/% RAM, min `16M`), `workspace-swap` (size/% RAM/`0`), `workspace-cpu` (>=`0.1` cores or % cores), `workspace-tasks` (`16`–`4,294,967,295`).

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

Build and test the [Rust CLI](https://github.com/maci0/hexu-cli) from its checkout with `gust cargo build --locked --bin hexu` and `gust cargo test --locked`. See [development](../development.md) for installer tests against a mock release server. Linux Blender/SolidCraft: [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md).
