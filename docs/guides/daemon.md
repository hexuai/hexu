# Native daemon and `tp`

Manage the experimental Porffor-compiled Paseo daemon (`paseo-tp`) with `tp` on Linux x64, macOS, or Windows x64 (no Node.js). **Already using Paseo? [Check conflicts](#migrate-from-paseo-or-paseo-bun) first:** both use `~/.paseo` and port `6767` by default.

[All docs](../README.md) · [Quickstart](../../README.md#quickstart) · [TPUI](tpui.md) · [Install](#installation) · [Trial](#side-by-side-trial) · [Plugins](#bundled-plugins) · [Keep Paseo](#use-tpui-with-an-existing-paseo-or-paseo-bun-daemon) · [Migrate](#migrate-from-paseo-or-paseo-bun) · [Commands](#commands) · [Diagnostics](#diagnostics) · [Updates](#updates-and-rollback) · [SSH](#connect-over-ssh-tp-ssh) · [Terminals/events](#scriptable-terminals-and-events) · [Limits](#memory-and-cpu-limits) · [Workspace](#per-workspace-containment) · [Disk I/O](#automatic-disk-io-limits-on-linux) · [Temp/cache](#temporary-filesystem) · [Git](#git-executable) · [Workspaces](#workspace-folders) · [XFS](#worktrees-on-xfs) · [Scripts](#scripts-and-agents)

## Installation

Existing Paseo users: use a [side-by-side trial](#side-by-side-trial). Fresh homes:
- **Linux x64 / macOS:** Run the [quickstart installer](../../README.md#try-the-experimental-native-daemon); add bin dir to `PATH` if prompted. Script verifies launcher `.sha256`; launcher verifies downloads.
- **Windows x64:** Fetch `tp-windows-x64.exe` + `.sha256` from newest [CLI release](https://github.com/maci0/turbopaseo/releases) containing it. Verify via `Get-FileHash .\tp-windows-x64.exe -Algorithm SHA256` (PowerShell), rename to `tp.exe` on `PATH`, run `tp install`, add install `bin` to `PATH`.

Then `tp start`, check [`tp status`](#diagnostics), and [connect TPUI](tpui.md#connect-to-a-daemon).

### Installed files

Default prefix: `~/.local` (keep `TP_PREFIX` set for later `tp` commands if changed).
- Daemon: `<prefix>/opt/turbopaseo/paseo-<version>-porffor-<host>/`
- CLI: `<prefix>/bin/paseo-tp`; fresh/migrated homes add `bin/paseo` (`.cmd` on Windows)
- Linux/Windows UI: `<prefix>/bin/tpui` + `turbopaseo.desktop` (Linux), `<prefix>/bin/tpui.cmd` (Windows)
- macOS 13+ UI: `/Applications/TurboPaseo.app` (`~/Applications/TurboPaseo.app` if unwritable)

macOS migrates `TPUI.app` and picks the newest macOS release (reports missing UI without DMG; `tp update` updates the app; `tp remove` leaves it).

Static Linux binaries resolve `/etc/hosts` + DNS only (no Avahi `.local`). See [desktop reqs](tpui.md#install-or-build) for graphics/glibc, and install Git, coding tools, and `clang` ([external plugins](porffor-port.md#external-plugins-without-nodejs)) separately.

Standalone `./paseo-tp-linux-x64 daemon start` unpacks beside old versions in `~/.local/share/paseo-tp` or `PASEO_TP_DIR` (remove old dirs only after stopping).

### Side-by-side trial

The launcher on `main` detects existing Paseo homes (config/DB/PID/socket, no TurboPaseo markers), skips `paseo`, and leaves existing commands/daemons/units untouched ([plugins](#bundled-plugins)).

**Released installers may pull older launchers that write plugins to existing homes.** Try safely with an unused prefix, home, and port. On Linux x64 or macOS, run these commands in a separate shell (keep trial `bin` off `PATH`):

```sh
export TP_PREFIX="$HOME/.local/tp-trial"
export PASEO_HOME="$HOME/.paseo-trial"
export PASEO_LISTEN=127.0.0.1:6770
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
"$TP_PREFIX/bin/tp" start
"$TP_PREFIX/bin/tp" status
```

Verify port 6770; [connect TPUI](tpui.md#connect-to-a-daemon) to `ws://127.0.0.1:6770/ws` (normal UI paths still apply). Cleanup: `"$TP_PREFIX/bin/tp" stop` and close shell.

## Bundled plugins

[Plugins](../../plugins/): Computer Use, aliases, cleanup, Daybreak, [Manager](tpui.md#manager), [Subscriptions](tpui.md#subscriptions), YOLO, [Sortie](../../plugins/sortie/README.md).
- **Fresh home:** `tp install` copies to `<PASEO_HOME>/plugins/<id>/`, registers directory plugins in `config.json`, sets `pluginsEnabled` if unset. Sortie enables if CLI found; Daybreak if eligible hardware-key session exists.
- **Existing Paseo home:** Pre-migration, current launchers skip plugin/config edits on install, update, rollback. Opt in via [`tp migrate`](#migrate-from-paseo-or-paseo-bun) or `tp plugins sync [--home <path>]`.
- **Updates:** Refreshes `.turbopaseo-bundled` dirs, keeps enablement, tracks IDs in `<PASEO_HOME>/plugins/.turbopaseo-seeded.json` (`0600`), skips user-installed/removed seeded plugins.

If Manager is missing on a compatible local daemon, TPUI installs/enables `<PASEO_HOME>/plugins/.tpui/paseo-manager/` live, sets `pluginsEnabled` only if unset and no other plugin would start, leaves disabled plugins off, remembers per-daemon removals, and reloads only unmodified own copies. `tp plugins sync` won't reload running daemons. Run [`tp restart`](#commands) on a TurboPaseo daemon.

## Use `tpui` with an existing Paseo or Paseo Bun daemon

Keep Standard Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running; [install TPUI alone](tpui.md#install-or-build) and [connect](tpui.md#connect-to-a-daemon). Check [compatibility](tpui.md#daemon-compatibility) before switching.

## Migrate from Paseo or Paseo Bun

Use the [setup wizard](tpui.md#setup-wizard) locally or `tp migrate` on the original home (outside trial shells). **Switching interrupts active agents/turns.**

1. `tp migrate --dry-run`: inspect home, paths, service, backups (no edits).
2. `tp migrate`: confirm fixes (backups: `.pre-tp-migrate.bak`; prints manual package-manager/admin steps).
3. Switch using the method that owns the running daemon.
   - Manual: `paseo daemon stop` or `paseo-bun daemon stop`, then `tp start`.
   - Systemd user unit: inspect `~/.config/systemd/user/<unit>.d/zz-turbopaseo.conf`; restart (e.g. `systemctl --user restart paseo.service`).
   - Desktop-managed: stop in owning app (auto-shutdown skipped).
4. Run `tp doctor`, `tp status`, and `paseo-tp --version`. Confirm the expected executable and home, then check workspaces and agents in TPUI.

Rollback: stop native daemon, restore service config/backups, reload systemd, restart old daemon on original home.

Manual override (default paths, zsh; run `systemctl --user daemon-reload`, restart, re-verify):

```ini
[Service]
ExecStart=
ExecStart=/bin/zsh -ilc "exec %h/.local/bin/paseo-tp daemon run --home %h/.paseo"
```

### Migration options

Audits these conflict sources:

- System packages, global installs, and shims (Homebrew, Nix, Flatpak, Scoop, Chocolatey)
- `PATH` order, symlinks, shell files, and agent config/crontab paths
- User/vendor systemd units, lingering, mount assertions, LaunchAgents, Windows Startup/Scheduled Tasks, and XDG autostart
- Stale sockets, orphans, home/DB ownership, worktrees, unpacked releases, prerequisites, and plugin conflicts

Options:

- `--dry-run`: inspect only, no prompts.
- `--fix` / `--apply`: apply user-owned fixes. In JSON or non-interactive mode this applies changes without prompting.
- `--yes` / `-y`: skip fix confirmation.
- `--install-service`: with fixes, create/enable `paseo.service` in `$XDG_CONFIG_HOME/systemd/user` (default `~/.config/systemd/user`) on Linux if none exists.
- `--include-daemon`: allow switch/restart (unattended: `tp migrate --fix --include-daemon --yes`).

Generated units run chosen launcher/home with `PATH` = install `bin` + absolute user-manager/system dirs; enabled without starting unless daemon switch confirmed. macOS updates LaunchAgents; Windows Startup/Scheduled Tasks are inspect-only.

## Commands

`tp help <command>` / `tp schema <command>`. Lifecycle, diagnostics, migration, config, update, SSH, terminal, event, plugin-sync accept `--home <path>` (default `PASEO_HOME` or `~/.paseo`).

- `tp start`: start with saved [limits](#memory-and-cpu-limits).
- `tp reload`: replace worker on active release; keep supervisor, limits, active turns, terminals.
- `tp restart`: replace supervisor+worker with saved limits ([behavior](#memory-and-cpu-limits)).
- `tp stop`: stop daemon, agents, terminals.
- `tp config [list|get|set|unset]`: list or edit `<name> [<value>]`.
- [`tp migrate`](#migrate-from-paseo-or-paseo-bun): inspect/apply conflict fixes.
- [`tp plugins sync`](#bundled-plugins): refresh bundled plugins.
- [`tp pair`](#pair-another-device): pairing QR/link.
- [`tp ssh <host>`](#connect-over-ssh-tp-ssh): `~/.ssh/config` tunnel without relay (`--list` aliases).
- [`tp term`](#scriptable-terminals-and-events) / [`tp events`](#scriptable-terminals-and-events): drive terminals; stream read-only events (text/NDJSON).

`tp config list --json` returns `items` + shared launcher `path` ([limits](#memory-and-cpu-limits), [mounts](#temporary-filesystem)). Home `config.json` holds [workspace containment](#per-workspace-containment), [ugit](#git-executable), [worktree dir](#workspace-folders).

**Verify target before `--force`** (`stop`/`reload`/`restart` across installs).

### Diagnostics

- `tp status [--json]`: release, executable, home, unit, uptime, start time, RSS, swap, CPU, providers, relay (Linux adds threads, fds, cgroup v2). Read-only `/api/health` (250 ms timeout: healthy/unresponsive/not ready). **Standard Paseo** warns of [missing features](tpui.md#daemon-compatibility) (`-o text` in pipelines).
- `tp doctor`: checks install, launchers, daemon target (foreign owner: compare executable vs prefix dir). **Switching interrupts work:** stop via owning launcher/service, `tp start` from target install on same home, re-run `tp doctor`. Reports [outdated local skills](tpui.md#skills) in `issues` (when release has files/checksums) and missing [Computer Use prereqs](../../plugins/cua-driver/README.md#set-up-the-daemon-host) (non-failing).
- `tp logs [-n N] [-f]`: default 100 lines (`--lines`, `--follow`; e.g. `tp logs -n 50 -f`).

### Scriptable terminals and events

Both take `--host <url>` or `PASEO_HOST` (WS URL, `host:port`, Unix socket), else local daemon. Set `PASEO_PASSWORD` if needed. Target terminals by ID, unique prefix, or label.

```sh
tp term run --label review
tp term send review 'git status --short' Enter
tp term capture review --lines 20
tp term attach review
```

`Ctrl+]` detaches leaving shell running. One-shot: `tp term run --label checks -- bun test`, then `tp term wait checks`. Local state: `<PASEO_HOME>/tp-term-state.json` (`0600`).

- `tp term list [--workspace <id>] [--json]`: ID, label, status, exit code, cwd, workspace.
- `tp term run [--label <name>] [--cwd <dir>] [--workspace <id>] [--] [cmd...]`: default shell or cmd (no `--workspace`: cwd locally, `.` remotely).
- `tp term wait <id-or-label> [--timeout <sec>]`: block; propagate exit code.
- `tp term capture <id-or-label> [--lines <N>] [--raw]`: screen+scrollback (`-n`/`--lines`, `--raw` ANSI).
- `tp term send <id-or-label> <text...> [--literal]`: expands `Enter`, `Tab`, `C-c`, etc. unless `--literal`.
- `tp term attach <id-or-label>`: raw TTY, live resize, `Ctrl-]` detach, auto-reconnect across disconnects/restarts.
- Use `tp term kill <id-or-label> [--workspace <id>]` to stop one terminal. Use `tp term kill --orphans [--dry-run] [--workspace <id>]` to reap or preview orphaned detached sessions. Orphan cleanup preserves workspace scripts and attached terminals.
- `tp events [--type <filter>] [--agent <id>] [--workspace <id>] [--json]`: read-only WS stream until `SIGINT`/`SIGTERM`/stdout close. `--type`: comma-separated categories/names/globs (e.g. `agent,terminal --json`); narrow with `--agent` (ID/prefix) or `--workspace`.

### Updates and rollback

`tp update --check [--json]` previews [three tracks](../releases/releases.md#release-tracks) (4s timeout each): launcher (`tp-v*`), UI (`tpui-v*`), daemon (`v*-tp-*`; only daemon sets GitHub `/releases/latest`). Check `tp help update` for installed flags. Disk files can update while a running daemon keeps its old release.

- `tp install [local-build]`: latest release or local build (e.g. `dist/paseo-tp-linux-x64` + adjacent `.sha256`).
- `tp update` / `tp upgrade`: launcher, daemon, UI. `--apply` switches a running local daemon from this installation on daemon/plugin change ([may interrupt turns](#memory-and-cpu-limits)).
- `tp update --only-ui` (aliases `--only ui`/`tpui`): UI only (macOS: `tpui-macos.dmg`).
- `tp update --only-daemon` (aliases `--only daemon`/`paseo-tp`): daemon + eligible bundled plugins.
- `tp update --only-tp` (alias `--only tp`): launcher only (verifies SHA-256 + `--version` first).
- `tp releases`: retained, active, rollback releases.
- `tp rollback [tag]`: select previous/named release (`tp restart` to switch). `--only tp` or `--only tpui` goes back with that program alone.
- `tp prune --dry-run`: preview removable releases. `tp prune` deletes them; `--keep <N>` changes how many earlier ones stay (default 3, min 1).
- `tp remove`: remove release/links (stop daemon first; keeps launcher, settings, `~/.paseo`).

Without `--apply`: `tp restart` (full) or `tp reload` (worker), then `tp status`. `tp` <= v0.22.4-13: run `tp update` twice. Linux x64 `install`/`update` accept `--appimage`. Verifies `transcribe.cpp` SHA-256 (Vulkan/CPU Linux+Windows, Metal Apple Silicon, CPU Intel Mac; version in `transcribe.json`).

#### Earlier versions and automatic rollback

The current version and the 3 before it stay on disk. `tp install` and `tp update` delete older ones after a verified installation, never one that is current, the rollback target, or in use.

| Program | Kept in `<prefix>/opt/turbopaseo/` | A new version has to | Otherwise |
| --- | --- | --- | --- |
| `tp` | `versions/tp/<tag>/` | Report its tag and read its command table, before and after it takes the place of the old one | The old one comes back, `tp update` fails |
| `paseo-tp` | `paseo-<version>-porffor-<host>[-N]/` | Answer within 120 s of `tp start`, `restart`, `reload` or `update --apply` and keep running. `TP_START_WINDOW=<seconds>` changes the limit | `current` returns to the last release that answered and that daemon starts. The command fails and names the cause |
| `tpui` | `versions/tpui/<tag>/` | Show its window and keep its event loop running for a second | See [TPUI](tpui.md#when-a-new-version-does-not-start) |

`tp update` leaves out a version that was rolled back, or left with `tp rollback`, until there is a newer one. `tp update --only tp|paseo-tp|tpui` installs it all the same. `tp update --check --json` lists it under `skipped`.

A daemon gets no automatic rollback without an earlier release that has answered on this computer, or when something other than `tp` starts it, such as a service. Use `tp rollback`, then `tp restart`.

Foreign `bin/paseo`: warns, untouched (use `paseo-tp`). Foreign `bin/paseo-tp`: refused. Both survive rollback.

## Pair another device

**Anyone with the QR/link can access the daemon.** Keep private.

1. `tp pair` on host (`--home <path>` for another local home, or `--host <endpoint>` for a running daemon).
2. `--relay` only to enable relay pairing.
3. Scan QR in Paseo (widen terminal or use link).

Forwards to `paseo-tp pair`; redirected output defaults to JSON; offline offer works once started.

## Connect over SSH (`tp ssh`)

Uses your SSH client (`User`, `Port`, `IdentityFile`, `ProxyJump`, agent), no relay.

1. `tp ssh --list`: concrete `~/.ssh/config` + include aliases (no wildcards/negations; `--config <path>` or `TP_SSH_CONFIG`).
2. `tp ssh <host>` (alias or `user@host`). Inspect missing/stopped remote daemon first: **`--bootstrap` can install software and start a remote daemon.**
3. Opens/reuses persistent loopback tunnel in `<PASEO_HOME>/hosts.json`; interactive runs launch TPUI at `ws://127.0.0.1:<port>/ws` if installed (`--no-open` skips).

Stable local port `16767..17766`: override with `--port <port>`, or use `--remote-port <port>` to override the detected destination port. Non-interactive/`--json` uses SSH batch mode, so set up authentication first.

## Memory and CPU limits

Linux `tp start` applies `$XDG_CONFIG_HOME/turbopaseo/config.json` (or `~/.config/turbopaseo/config.json`) to daemon+descendants. `tp config set/unset`, apply via `tp restart`, verify `tp status`. Formats (shared with [workspace limits](#per-workspace-containment)): binary `K`/`M`/`G`/`T` (decimals OK) or whole `1%`–`100%` (RAM for memory/swap).

| Setting | Default | Values |
| --- | --- | --- |
| `memory` | `80%` RAM | Size (`16G`) or %, min `256M`, `none` |
| `cpu` | `95%` cores | %, cores (`2.5`, min `0.1`), `none` |
| `swap` | `none` (unlimited) | Size, %, `0` for no swap, `none` |
| `tasks` | `none` (unlimited) | Count >= 100, `none` |
| `sandbox` | `auto` | `systemd`, `cgroup`, `ulimit`, `auto`, `none` |

`auto`: transient systemd scope → writable cgroup v2 → `ulimit`. First two: group caps (OOM kill, CPU throttle); `ulimit`: per-process memory only; `none`: off. TPUI **Resources** edits local `tp` CPU live and persists (separate systemd units keep own).

`tp restart` preserves state, history, queues, terminals (old terminals keep old limits); clients reconnect. Linux/macOS daemons with `--keep-agents` preserve agent processes; Windows/older may interrupt turns (`agents.resumeOnStartup` resumes eligible). `paseo-tp daemon start` has no limits (`daemon restart` keeps `tp start`'s). Without `loginctl enable-linger`, systemd stops at logout; `tp start` does not run at boot.

## Per-workspace containment

Covers agents, MCP stdio, terminals, scripts (off by default). Enable: `tp config set workspace-sandbox auto` (reloads `daemon.workspaceSandbox` from `<PASEO_HOME>/config.json`); disable: `tp config unset workspace-sandbox`. Caps default `none`:
- `workspace-memory`: size or % RAM, min `16M`
- `workspace-swap`: size, % RAM, or `0`
- `workspace-cpu`: >= `0.1` cores or % cores
- `workspace-tasks`: integer `16`–`4,294,967,295`

Backends (`tp config set workspace-sandbox <mode>`):
- `cgroup` (Linux cgroup v2): `workspaces/ws_*` under `tp` delegated parent (`daemon/` + `workspaces/`); global+workspace caps, `cpu.weight`, scoped OOM, atomic `cgroup.kill` on archive.
- `systemd` (Linux): transient `paseo-<home>-ws_*.slice`, runtime limits, `systemctl stop`.
- `job` (Windows 8+): named Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, no breakaway), memory/CPU/proc caps, `TerminateJobObject`.
- `process-group` (macOS/POSIX): process-group + `PASEO_WORKSPACE_SANDBOX_ID` orphan cleanup; **no** aggregate RAM/CPU/task caps.
- `auto`: Linux `cgroup`→`systemd`→`process-group`; Windows `job`; macOS `process-group`.

Linux `tp start` sets `Delegate=yes` before `bwrap` (`*-mount`), under global limits, compatible with `launchWrap`. `<PASEO_HOME>/workspace-sandboxes.json` (`0600`) tracks sandboxes so post-restart archive kills old terminals and `setsid()`/double-forked orphans. `tp status` shows cgroup count/RAM; `tp doctor` flags `workspace-sandbox=cgroup` lacking delegated `workspaces/`.

## Automatic disk I/O limits on Linux

**Resources → Disk limit → Auto** caps I/O on Btrfs commit stalls, low metadata, kernel I/O pressure, writeback, busy disks (escalates immediately; 3 calmer samples lower one step):
- **Gentle:** unlimited read; write 150 MiB/s, 2,000 IOPS
- **Heavy:** read 150 MiB/s, 2,000 IOPS; write 40 MiB/s, 500 IOPS
- **Strict:** read 50 MiB/s, 500 IOPS; write 10 MiB/s, 150 IOPS

Needs local daemon in own systemd unit, writable cgroup v2 `io.max`, no existing caps. Targets populated `workspaces/` (else daemon+children); menu shows target/disks. **No limit** or normal TPUI exit removes session caps.

## Temporary filesystem

Linux mounts default `none` (host folder). Set `tmpfs` (RAM) or absolute writable dir (bind):
- `/tmp` (`tmp-mount`; `TMPDIR`, `TMP`, `TEMP`): temp, sockets, scratch
- `/var/tmp` (`var-tmp-mount`; no env): persistent temp
- `~/.scratch` (`scratch-mount`; no env): agent scratch
- `~/.cache` (`cache-mount`; `XDG_CACHE_HOME`): `uv`, `pip`, `go-build`, `zig`, `ccache`, `sccache`, `pnpm`, `yarn`, Playwright, HuggingFace, clones
- `~/.npm` (`npm-mount`; `npm_config_cache`): `npm`/`npx` cache/logs

Keep `PASEO_HOME`/repos outside replaced folders; prefer disk binds for `~/.cache`/`~/.npm` (copy caches first; `tmpfs` clears per daemon, uses RAM). Outside processes keep host folders. **Resources → Scratch files** views daemon's `/tmp`, `/var/tmp`, `~/.scratch`, `~/.cache`.

### Daemon started by `tp`

Needs `bwrap`, unprivileged user namespaces, short writable `XDG_RUNTIME_DIR` outside replaced folders. `tmpfs` counts against daemon memory limit. Example: `tp config set tmp-mount tmpfs`, `tp config set cache-mount /mnt/paseo-xfs/cache` (`tp config unset <key>` reverts). **Stopping closes agents/terminals.** Apply: `tp stop && tp start`.

### Existing systemd user service

Needs user-writable mounts + unprivileged user namespaces ([systemd.exec](https://man7.org/linux/man-pages/man5/systemd.exec.5.html)). Run `systemctl --user edit paseo.service`:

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

`AssertPathIsMountPoint=` blocks startup if unmounted. Apply: `systemctl --user restart paseo.service` (closes unit terminals); verify: `findmnt -T /tmp` in agent shell.

## Git executable

The daemon uses Git by default. To opt in to experimental ugit, turn on **Settings → Git → Use ugit** or run `tp config set ugit true`. ugit has not been fully tested and may cause unexpected Git issues.

Run `tp config set ugit false` to select Git explicitly. Run `tp config unset ugit` or `tp config set ugit auto` to clear the override and use the daemon default. The `PASEO_GIT_USE_UGIT` environment variable takes precedence over this setting.

## Workspace folders

**New worktree** = managed Git; **Project folder** = existing checkout; **No project** = managed non-Git in `<PASEO_HOME>/workspaces`. Worktree parent: **Settings → Git → Worktrees → Worktree directory** or `tp config set worktrees-root <path>` (relative to home; blank/`auto`, default = `<PASEO_HOME>/worktrees`). Restart to apply.

## Worktrees on XFS

`worktrees.root` parents **New worktree** (existing/direct `git worktree add` unchanged). Fixed-size XFS on Btrfs caps space and isolates metadata churn:
1. Mount fixed-size XFS at `/mnt/paseo-xfs` (outside worktree/temp paths), writable `worktrees`, `tmp`, `cache` (`df -h /mnt/paseo-xfs`). Loopback: optionally `chattr +C` pre-alloc (no checksums/compression on disposable Btrfs scratch), preallocate full size, `mkfs.xfs -m reflink=1`, persist `loop` mount before Paseo ([mkfs.xfs](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [mount loop](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs attrs](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).
2. `tp config set worktrees-root /mnt/paseo-xfs/worktrees` ([workspace folders](#workspace-folders)).
3. Optional `/tmp`+`~/.cache`: copy caches first, add disk drop-in above (`tmp`/`cache` only; `AssertPathIsMountPoint=/mnt/paseo-xfs` even for worktrees alone; keep memory limits).
4. `systemctl --user restart paseo.service`, create workspace, verify `findmnt -T "$PWD"` and `findmnt -T /tmp`.

Keep mounted while active; Git reflinks need same XFS mount (benchmark stock Git first).

## Scripts and agents

Output defaults to text in a terminal and JSON elsewhere. Use `--output auto|text|json` (`-o`) to select a format, `--json` to select JSON, or `--quiet` (`-q`) to suppress progress. Results go to stdout. Progress, recovery hints and errors go to stderr. `tp --help` (`-h`) and `tp --version` return plain text. Use `tp schema` for machine-readable command information. Non-interactive and JSON runs skip [migration prompts](#migration-options).

Build the [Rust CLI](../../src/tp) with `make tp`. Run `make tp-check` to test redirects, checksums, installation, updates, removal and output against a mock release server. The CLI uses distinct exit codes. `tp schema` follows [clispec](https://clispec.dev) 0.2 and text errors follow the 0.3 draft.

For Blender and SolidCraft on Linux, see the [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md).
