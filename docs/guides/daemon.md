# Native daemon and `tp`

Install and manage the experimental Porffor-compiled Paseo daemon (`paseo-tp`) with `tp` on Linux x64, macOS or Windows x64. It runs without Node.js. **If you already use Paseo, [check for conflicts](#migrate-from-paseo-or-paseo-bun) before starting it.** Both use `~/.paseo` and port `6767` by default.

[All documentation](../README.md) · [Quickstart](../../README.md#quickstart) · [TPUI guide](tpui.md)

| Task | In this guide |
| --- | --- |
| Set up | [Installation](#installation) · [Bundled plugins](#bundled-plugins) · [Keep Paseo](#use-tpui-with-an-existing-paseo-or-paseo-bun-daemon) · [Migrate](#migrate-from-paseo-or-paseo-bun) |
| Run `tp` | [Commands](#commands) · [Diagnostics](#diagnostics) · [Updates and rollback](#updates-and-rollback) · [Scripts and agents](#scripts-and-agents) |
| Limit usage | [Memory and CPU](#memory-and-cpu-limits) · [Workspace containment](#per-workspace-containment) · [Automatic disk I/O](#automatic-disk-io-limits-on-linux) |
| Configure storage | [Temporary files and caches](#temporary-filesystem) · [Git executable](#git-executable) · [Workspace folders](#workspace-folders) · [Worktrees on XFS](#worktrees-on-xfs) |

## Installation

Follow the [installation steps for your platform](../../README.md#try-the-experimental-native-daemon). On Linux and macOS, add the installer’s bin directory to `PATH` if prompted.

The script installs `tp`, which installs the latest available [release](https://github.com/maci0/turbopaseo/releases). Both verify `.sha256` assets. The installation prefix defaults to `~/.local`. Set `TP_PREFIX` to change it.

- The daemon lives in `opt/turbopaseo/paseo-<version>-porffor-<host>/` under the prefix.
- The launcher creates `bin/paseo-tp` and, on fresh or migrated homes when available, `bin/paseo`. Windows uses `bin/paseo-tp.cmd` and `bin/paseo.cmd`.
- Linux x64 adds `bin/tpui` and a desktop entry (`turbopaseo.desktop`). Windows x64 adds `bin/tpui.cmd`. For the Linux AppImage option, see [installation and update flags](#updates-and-rollback).
- When `~/.paseo` already belongs to an unmigrated Paseo installation, `install.sh` and `tp install` install side by side and leave existing `bin/paseo`, `config.json`, `plugins/`, daemons, and service units untouched until you run `tp migrate` or `tp plugins sync`.

macOS 13+: `install.sh` installs or updates `TurboPaseo.app` in `/Applications` (or `~/Applications` if `/Applications` is not writable), migrating any existing `TPUI.app` (falling back to newest release with macOS assets, or erroring after installing `tp`+daemon if none exist). `tp update` updates installed `TurboPaseo.app` or migrates `TPUI.app` (`tp update --only tpui` installs/updates from `tpui-macos.dmg`); `tp remove` keeps it.

- `tp-<host>` / `paseo-tp-<host>`: static on Linux; launcher (`tp`) and daemon/`paseo-tp`/`paseo` CLI.
- `tpui-linux-x64`: needs glibc 2.28+ and system graphics driver.

Without `tp`, run `./paseo-tp-linux-x64 daemon start` (unpacks to `~/.local/share/paseo-tp` or `PASEO_TP_DIR` beside old versions; delete old dirs once stopped). Install Git, agents, and `clang` ([external server plugins](porffor-port.md#external-plugins-without-nodejs)) separately. Static binaries resolve `/etc/hosts` and DNS only (no Avahi `.local`).

## Bundled plugins

`paseo-tp` bundles server-backed plugins under [`plugins/`](../../plugins/), including `cua-driver`, `paseo-alias`, `paseo-cleanup`, `paseo-daybreak`, [`paseo-manager`](../../plugins/paseo-manager/README.md), `paseo-subscriptions`, `paseo-yolo` and [`sortie`](../../plugins/sortie/README.md). `tp install`, `tp update`, and `tp plugins sync [--home <path>]` copy them to `<PASEO_HOME>/plugins/<id>/` and register new ones as directory plugins in `config.json`:
- **Fresh:** seeds the bundled plugins, marks `.turbopaseo-bundled`, records IDs in `<PASEO_HOME>/plugins/.turbopaseo-seeded.json` (`0600`), sets `pluginsEnabled` if unset.
- **Updates:** refreshes `.turbopaseo-bundled` dirs, keeping `config.json` flags (e.g. `enabled: false`).
- **Existing unmigrated Paseo home:** `tp install`, `tp update`, and `tp rollback` leave `config.json` and `plugins/` untouched when `<PASEO_HOME>` already has Paseo data without TurboPaseo plugin markers. Run `tp migrate` or `tp plugins sync` to seed bundled plugins explicitly.
- **Skipped:** user-installed IDs (no `.turbopaseo-bundled`, in `sources.json`, or other path) and user-removed previously seeded plugins (missing dir or `config.json` entry).

`tp plugins sync` leaves the running daemon unchanged. Run [`tp restart`](#commands) to load the updates.

## Use `tpui` with an existing Paseo or Paseo Bun daemon

Leave Node Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running. [Install TPUI alone](tpui.md#install-or-build) or use the Linux x64 installer above. Then [connect TPUI](tpui.md#connect-to-a-daemon).

## Migrate from Paseo or Paseo Bun

Use `tp migrate` or [setup wizard](tpui.md#setup-wizard). Imports agents/workspaces on startup; switching interrupts running agents.

1. [Install](#installation) or `tp update` (rerun installer if older `tp` refuses due to foreign `bin/paseo`).
2. **Audit and fix conflicts:** run `tp migrate` (interactive), `--dry-run` (inspect only), `--fix --yes` (non-interactive user-owned fixes), or `--install-service --fix` (Linux: create/enable `~/.config/systemd/user/paseo.service`). Backs up overwritten user files to `.pre-tp-migrate.bak` and prints commands for package-manager/root removals. Audits:
   - Installs: `pacman`, `dpkg`, `rpm`, Homebrew, Nix, Flatpak, `npm`/`bun`/`pnpm`/`yarn` globals, version-manager shims, Scoop, Chocolatey.
   - `PATH` precedence, shadowed/foreign `bin/paseo` and `bin/paseo-tp` shims, broken symlinks, stale `tpui` links.
   - User/vendor systemd units (`/usr/lib`, `/lib`, `/etc/systemd/user`; enabled/failed, linger, `AssertPathIsMountPoint=`), macOS LaunchAgents, Windows Startup/Scheduled Tasks, XDG autostart.
   - Stale sockets, orphan processes, `PASEO_HOME`/SQLite ownership, `worktrees.root`, prerequisites (`git`, cgroup v2, `bwrap`/`socat`, glibc, `clang`), old Paseo paths in agent configs/crontab, unused standalone unpack folders.
3. **Switch daemon:**
   - **Manual:** `paseo daemon stop` (or `paseo-bun daemon stop`), then `tp start`; or `tp migrate --fix --include-daemon --yes`.
   - **systemd user service (`paseo.service`):** `tp migrate --fix` updates a user unit (with backup) or writes `~/.config/systemd/user/<unit>.d/zz-turbopaseo.conf` for vendor units and reloads systemd; then run `systemctl --user restart paseo.service`. Manually, set `ExecStart` and run `systemctl --user daemon-reload && systemctl --user restart paseo.service`:
     ```ini
     [Service]
     ExecStart=
     ExecStart=/bin/zsh -ilc "exec %h/.local/bin/paseo-tp daemon run --home %h/.paseo"
     ```
4. **Verify:** `tp doctor && tp status && paseo-tp --version`.

To test side by side, use a separate home and port. Run `PASEO_LISTEN=127.0.0.1:6770 tp start --home ~/.paseo-native`. Check it with `tp status --home ~/.paseo-native` and stop it with `tp stop --home ~/.paseo-native`.

To undo a migration on the default home, run `tp stop` or revert the service’s `ExecStart`. Restart the previous daemon on `~/.paseo`.

## Commands

Use `tp help <command>` for options or `tp schema <command>` for a machine-readable command description. The lifecycle, diagnostics, migration, configuration, update, SSH, terminal, event stream and plugin sync commands accept `--home <path>` for the daemon home (default `PASEO_HOME` or `~/.paseo`).

| Command | Effect |
| --- | --- |
| `tp start` | Start the daemon with the saved [limits](#memory-and-cpu-limits). |
| `tp reload` | Replace the worker on the active release. Keep the supervisor, limits, active turns and terminals. |
| `tp restart` | Replace the supervisor and worker and apply saved limits. See [restart behavior](#memory-and-cpu-limits) before restarting. |
| `tp stop` | Stop the daemon, agents and terminals. |
| `tp config` | List settings. Use `tp config get <name>`, `tp config set <name> <value>` or `tp config unset <name>` to inspect, change or reset one. |
| [`tp migrate`](#migrate-from-paseo-or-paseo-bun) | Inspect conflicts and choose which fixes to apply. |
| [`tp plugins sync`](#bundled-plugins) | Refresh bundled plugins. |
| [`tp ssh <host>`](#connect-over-ssh-tp-ssh) | Connect to a remote daemon via `~/.ssh/config` without manual relay pairing. Use `tp ssh --list` to list configured aliases. |
| [`tp term`](#scriptable-terminals-and-events) | Run, wait for, capture, send keys to, interactively attach to, or reap daemon-managed terminals. |
| [`tp events`](#scriptable-terminals-and-events) | Stream live read-only daemon, agent, workspace and terminal events as timestamped text or NDJSON. |

**Check the target before using `--force`.** It allows `stop`, `reload` and `restart` to act on a daemon from another installation.

### Diagnostics

Start with `tp status`. If the daemon is unhealthy, check the installation and follow its log.

- `tp status [--json]` reports the release, binary path, home, user service (`paseo.service` or LaunchAgent), uptime, start time, RSS, swap, CPU, providers and relay. Linux also reports threads, file descriptors and cgroup v2 usage and limits. The read-only `/api/health` probe has a 250 ms timeout. Status is stopped or running (healthy, unresponsive or not ready). The text output lists [Standard Paseo limitations](tpui.md#local-daemon-control) when the running executable identifies it.
- `tp doctor` checks the installation, launchers and daemon target. It also lists missing [Computer Use prerequisites](../../plugins/cua-driver/README.md#set-up-the-daemon-host) without failing the check.
- `tp logs -n 50 -f` shows the last 50 lines and follows new output.

### Scriptable terminals and events

Drive daemon-managed terminals and react to live events from shell scripts or agents. All `tp term` and `tp events` commands accept `--home <path>` (local daemon) or `--host <url>` (`ws://`, `wss://`, `host:port`, or Unix socket path) and `PASEO_PASSWORD` when required.

| Command | Effect |
| --- | --- |
| `tp term list [--workspace <id>] [--json]` | List active terminals with ID, label, status, exit code, cwd and workspace. |
| `tp term run [--label <name>] [--cwd <dir>] [--workspace <id>] [--] [cmd...]` | Spawn a command (or default shell when omitted) in a daemon terminal, persist label/exit metadata (`0600`), and print its ID/label. |
| `tp term wait <id-or-label> [--timeout <sec>]` | Block until the terminal finishes and exit with its exit code. |
| `tp term capture <id-or-label> [--lines <N>] [--raw]` | Print terminal screen and scrollback text to stdout (ANSI stripped unless `--raw`). |
| `tp term send <id-or-label> <text...> [--literal]` | Send keystrokes or text input (expands standalone tokens such as `Enter`, `Tab`, `C-c` unless `--literal`). |
| `tp term attach <id-or-label>` | Attach interactively with raw TTY pass-through, live resize forwarding, `Ctrl-]` detach, and automatic reconnect across transient disconnects or daemon restarts. |
| `tp term kill <id-or-label>` / `tp term kill --orphans [--dry-run] [--workspace <id>]` | Stop one terminal, or list/reap orphaned detached terminal sessions while preserving workspace scripts and live attached clients. |
| `tp events [--type <filter>] [--agent <id>] [--workspace <id>] [--json]` | Connect read-only to the daemon WebSocket and stream live daemon, agent, workspace and terminal events as timestamped lines or NDJSON until `SIGINT`, `SIGTERM`, or stdout closes. |

### Updates and rollback

Run `tp update --check` to preview updates. Installed files can change while the daemon keeps using its old release.

| Command | Effect |
| --- | --- |
| `tp install [local-build]` | Install the latest release or a local build such as `dist/paseo-tp-linux-x64` with its adjacent `.sha256` file. |
| `tp update` (alias `upgrade`) | Update the installation. Use `--only` with `tp`, `paseo-tp` or `tpui` to limit the update. Add `--apply` to switch a running local daemon when its release or bundled plugins change. |
| `tp releases` | List retained releases, the active release and the rollback target. |
| `tp rollback [tag]` | Select the previous or named release. Run `tp restart` to switch the daemon. |
| `tp prune --dry-run` | Preview old releases eligible for deletion. On Linux, `tp prune` removes them. |
| `tp remove` | Remove the installed release and links. Stop the daemon first. The launcher, its settings and `~/.paseo` stay in place. |

After installation or an update without `--apply`, use [`tp restart`](#commands) to switch the entire daemon. Use `tp reload` to replace only the worker. Verify with `tp status`. On `tp` v0.22.4-13 or earlier, run `tp update` twice because the first run updates the launcher.

Both installation and update accept `--appimage` on Linux x64. The installer verifies the SHA-256 of `transcribe.cpp` (Vulkan and CPU on Linux and Windows, Metal on Apple Silicon, CPU on Intel Macs). See `transcribe.json` for the version.

The launcher warns about an existing foreign `bin/paseo` and leaves it alone. Use `paseo-tp` in that case. It refuses to replace a foreign `bin/paseo-tp`. Both command names survive rollback.

## Connect over SSH (`tp ssh`)

`tp ssh <host>` connects to a remote Paseo daemon using your existing `ssh` client and `~/.ssh/config` (`Host` aliases, `User`, `Port`, `IdentityFile`, `ProxyJump`, `Include`, and the SSH agent) without manual relay pairing.

1. **List configured SSH aliases:** run `tp ssh --list` (or `tp ssh --list --json`). Wildcard and negated `Host` patterns (`*`, `?`, `!`) are skipped while inherited defaults apply with OpenSSH first-match-wins order.
2. **Connect to a remote host:** run `tp ssh <host>`. `tp` checks whether `paseo-tp` is installed and running on the remote host, opens (or reuses) a persistent background `ssh -f -N -L` tunnel on a deterministic local port (`16767`..`17766`, override with `--port`), registers the forwarded endpoint in `<PASEO_HOME>/hosts.json` for TPUI discovery, and launches `tpui --url ws://127.0.0.1:<port>/ws` in interactive TTY runs (pass `--no-open` to skip launching `tpui`).
3. **Install or start remotely:** pass `--bootstrap` (`tp ssh <host> --bootstrap`) to install TurboPaseo on the remote host if missing and start its daemon before establishing the tunnel.

Use `--remote-port <port>` to override auto-detected remote daemon ports, `--config <path>` (or `TP_SSH_CONFIG`) to read an alternate SSH config file, and `--json` for structured output. Non-interactive and `--json` runs pass `-o BatchMode=yes` to `ssh` and never prompt.

## Memory and CPU limits

Linux `tp start` caps daemon + descendants together (defaults: 80% RAM, 95% all cores; memory OOM-kills one process, usually the largest; CPU throttles the whole group, daemon included). `tp config set`: `memory 16G|50%|none` (`unset`→80%), `cpu 50%` (of all cores) | `8` (cores) | `none`, `swap 0` / `tasks 4096` (unlimited default), `sandbox auto|systemd|cgroup|ulimit|none` (`auto` default picks first that works; `none` sets no limits), then `tp restart`.

TPUI **Resources** changes local CPU limit live (saves to `tp config` if `tp`-started); systemd services keep own limits (unlimited until set) and ignore `tp config`. Sandboxes: `systemd` (systemd + cgroup v2 transient scope, all limits), `cgroup` (writable cgroup v2 `/sys/fs/cgroup`, all limits), `ulimit` (per-process RAM only).

`tp restart` keeps state, history, queues and terminals. Existing terminals retain their old limits. Clients reconnect. On Linux and macOS, daemons that support `--keep-agents` also preserve active agent processes. On Windows and older daemons, active turns can be interrupted. Eligible sessions resume if `agents.resumeOnStartup` is on.

`paseo-tp daemon start` has no limits (`daemon restart` keeps `tp start`'s). Without `loginctl enable-linger`, systemd stops the daemon at logout; `tp start` does not run at boot.

## Per-workspace containment

Off by default (`workspace-sandbox=none`); contains each workspace's agents, MCP stdio servers, terminals, and scripts, live-reloaded via `daemon.workspaceSandbox` in `<PASEO_HOME>/config.json`. `tp config set`: `workspace-sandbox none|auto|cgroup|systemd|job|process-group` (`unset` disables), `workspace-memory 4G|25%|none` (min 16M), `workspace-cpu 50%|2|0.5|none`, `workspace-swap 0|size|none`, `workspace-tasks 512|none` (min 16).

- `cgroup` (Linux cgroup v2): `workspaces/ws_*` under `tp`'s delegated parent (`daemon/` + `workspaces/`); global+workspace caps, `cpu.weight`, scoped OOM, atomic `cgroup.kill` on archive.
- `systemd` (Linux): transient slices (`paseo-<home>-ws_*.slice`) with runtime limits, `systemctl stop` teardown.
- `job` (Windows 8+): named Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, no breakaway), memory/CPU/proc caps, `TerminateJobObject`.
- `process-group` (macOS/POSIX): process-group + `PASEO_WORKSPACE_SANDBOX_ID` orphan cleanup; **no** aggregate RAM/CPU/task caps.
- `auto`: Linux `cgroup`→`systemd`→`process-group`; Windows `job`; macOS `process-group`.

Linux `tp start` sets `Delegate=yes` before `bwrap` (`*-mount`), staying under global limits and combining with `launchWrap`. `<PASEO_HOME>/workspace-sandboxes.json` (`0600`) persists tracking so post-restart archive kills old terminals and `setsid()`/double-forked orphans safely. `tp status` shows workspace cgroup count/RAM; `tp doctor` flags `workspace-sandbox=cgroup` when lacking a delegated `workspaces/` subtree.

## Automatic disk I/O limits on Linux

**Resources → Disk limit → Auto** caps I/O on Btrfs commit stalls, low metadata, kernel I/O pressure, writeback, or busy disks (pressure escalates immediately; 3 calmer samples in a row lower it one step):
- **Gentle:** unlimited read; write 150 MiB/s, 2,000 IOPS
- **Heavy:** read 150 MiB/s, 2,000 IOPS; write 40 MiB/s, 500 IOPS
- **Strict:** read 50 MiB/s, 500 IOPS; write 10 MiB/s, 150 IOPS

Needs local daemon in own systemd unit, writable cgroup v2 `io.max`, no existing disk caps. Targets populated `workspaces/` (else daemon + children); menu shows target and disks. **No limit** or normal TPUI exit removes this session's caps.

## Temporary filesystem

Linux (especially Btrfs) `tmpfs` or disk mounts (ext4/XFS loopback):
- `/tmp` (`tmp-mount`; `TMPDIR`, `TMP`, `TEMP`): temp files, sockets, build scratch
- `/var/tmp` (`var-tmp-mount`; no env): persistent temp
- `~/.scratch` (`scratch-mount`; no env): agent scratch
- `~/.cache` (`cache-mount`; `XDG_CACHE_HOME`): `uv`, `pip`, `go-build`, `zig`, `ccache`, `sccache`, `pnpm`, `yarn`, Playwright, HuggingFace, clones
- `~/.npm` (`npm-mount`; `npm_config_cache`): `npm`/`npx` cache/logs

Keep `PASEO_HOME` and repos outside replaced folders; prefer disk mounts for `~/.cache`/`~/.npm` (copy needed caches first; `tmpfs` clears per daemon and uses RAM). Outside processes keep host folders. **Resources → Scratch files** views daemon's `/tmp`, `/var/tmp`, `~/.scratch`, `~/.cache`.

### Daemon started by `tp`

Needs `bwrap`, unprivileged user namespaces, and short writable `XDG_RUNTIME_DIR` outside replaced paths. `tmpfs` counts against daemon RAM limit; terminal workers see changes only after `tp stop && tp start` (**closes terminals**). Set via `tp config set <key> tmpfs|/mnt/...` (`unset` restores host folder on full start).

### Existing systemd user service

Needs user-writable mounts + unprivileged user namespaces ([systemd.exec](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html)). Run `systemctl --user edit paseo.service` and use either option:

RAM `tmpfs` for disposable folders:

```ini
[Service]
TemporaryFileSystem=/tmp:mode=1777 /var/tmp:mode=1777 %h/.scratch:mode=0700
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

Or disk binds (create writable `tmp`, `var-tmp`, `scratch`, `cache`, and `npm` dirs on `/mnt/paseo-xfs`; keep only matching paths/env vars for a subset):

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-xfs
[Service]
BindPaths=/mnt/paseo-xfs/tmp:/tmp /mnt/paseo-xfs/var-tmp:/var/tmp /mnt/paseo-xfs/scratch:%h/.scratch /mnt/paseo-xfs/cache:%h/.cache /mnt/paseo-xfs/npm:%h/.npm
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_CACHE_HOME=%h/.cache npm_config_cache=%h/.npm XDG_RUNTIME_DIR=%t
```

`AssertPathIsMountPoint=` blocks startup if unmounted. Apply via `systemctl --user restart paseo.service` (closes unit terminals); verify in agent shell with `findmnt -T /tmp`.

## Git executable

Choose **Settings → Git → Use ugit** or run `tp config set ugit true` to use ugit. Set it to `false` for Git or `auto` for the daemon default. `tp config unset ugit` restores `auto`.

## Workspace folders

Choose **New worktree** for a managed Git checkout or **Project folder** to edit an existing checkout. **No project** creates a managed folder under `<PASEO_HOME>/workspaces` without Git.

## Worktrees on XFS

`worktrees.root` parents **New worktree** checkouts (existing worktrees and direct `git worktree add` keep paths). On Btrfs, fixed-size XFS caps disk use and isolates metadata churn:

1. Mount fixed-size XFS at `/mnt/paseo-xfs` (outside existing worktree/temp paths) with writable `worktrees`, `tmp`, `cache` (`df -h /mnt/paseo-xfs`). Loopback: for disposable Btrfs scratch, optionally run `chattr +C` before allocating (disables checksums/compression), preallocate full size, format `mkfs.xfs -m reflink=1`, persist `loop` mount before Paseo starts ([mkfs.xfs](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [mount loop](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs attrs](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).
2. **TPUI → Settings → Git → Worktrees → Worktree directory** or `tp config set worktrees-root /mnt/paseo-xfs/worktrees` (`get`/`unset`/`--home`; relative to `PASEO_HOME`; blank/unset → `<PASEO_HOME>/worktrees`).
3. Optional `/tmp` + `~/.cache`: copy host caches first, then add the disk drop-in above with only its `tmp` and `cache` binds and variables (`AssertPathIsMountPoint=/mnt/paseo-xfs` even for worktrees alone; keep memory limits).
4. `systemctl --user restart paseo.service`, create managed workspace, verify `findmnt -T "$PWD"` and `findmnt -T /tmp`.

Keep worktrees accessible while active; Git reflinks require same XFS mount (benchmark stock Git first).

## Scripts and agents

By default, `tp` prints text in a terminal and JSON elsewhere. Override this with `-o text` or `-o json`. Results go to stdout. Progress, hints and errors go to stderr.

Non-interactive and JSON runs never prompt. In a terminal, [`tp migrate`](#migrate-from-paseo-or-paseo-bun) offers safe fixes unless you pass `--dry-run` or `--yes`.

The CLI uses distinct exit codes. `tp schema` follows [clispec](https://clispec.dev) 0.2 and text errors follow the 0.3 draft. Run `make tp-check` to test redirects, checksum mismatches, installation, updates, removal and CLI output against a mock release server.

For Blender and SolidCraft on Linux, see the [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md).
