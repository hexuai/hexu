# Native daemon and `tp`

Experimental Porffor-compiled Paseo daemon (`paseo-tp`) and launcher (`tp`) without Node.js on Linux x64, macOS, and Windows x64. Shares `~/.paseo` and port `6767` with Paseo; existing users should [migrate](#migrate-from-paseo-or-paseo-bun).

[Quickstart](../../README.md#quickstart) · [Installation](#installation) · [Bundled plugins](#bundled-plugins) · [Use with Paseo](#use-tpui-with-an-existing-paseo-or-paseo-bun-daemon) · [Migration](#migrate-from-paseo-or-paseo-bun) · [Commands](#commands) · [Daemon limits](#memory-and-cpu-limits) · [Workspace limits](#per-workspace-containment) · [Auto I/O](#automatic-disk-io-limits-on-linux) · [Mounts](#temporary-filesystem) · [Worktrees](#worktrees-on-xfs) · [Scripts](#scripts-and-agents)

## Installation

Linux x64 / macOS (alongside Paseo): `curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh`. Windows: download `tp-windows-x64.exe` from [latest release](https://github.com/maci0/turbopaseo/releases/latest), rename to `tp.exe`, run `tp install`.

The script installs `tp`, which installs the latest release from [releases](https://github.com/maci0/turbopaseo/releases); both verify `.sha256` assets. Under `~/.local` (or `TP_PREFIX`), installs to `opt/turbopaseo/paseo-<version>-porffor-<host>/` and links `bin/paseo-tp` (`bin/paseo-tp.cmd` on Windows) and `bin/paseo`. Linux/Windows x64 also install [tpui](tpui.md) (`bin/tpui` + Linux desktop entry; `bin/tpui.cmd` Windows; pass `--appimage` on Linux x64 to use the AppImage instead of the raw binary).

macOS 13+: `install.sh` installs or updates `TurboPaseo.app` in `/Applications` (or `~/Applications` if `/Applications` is not writable), migrating any existing `TPUI.app` (falling back to newest release with macOS assets, or erroring after installing `tp`+daemon if none exist). `tp update` updates installed `TurboPaseo.app` or migrates `TPUI.app` (`tp update --only tpui` installs/updates from `tpui-macos.dmg`); `tp remove` keeps it.

- `tp-<host>` / `paseo-tp-<host>`: static on Linux; launcher (`tp`) and daemon/`paseo-tp`/`paseo` CLI.
- `tpui-linux-x64`: needs glibc 2.28+ and system graphics driver.

Without `tp`, run `./paseo-tp-linux-x64 daemon start` (unpacks to `~/.local/share/paseo-tp` or `PASEO_TP_DIR` beside old versions; delete old dirs once stopped). Install Git, agents, and `clang` ([external server plugins](porffor-port.md#external-plugins-without-nodejs)) separately. Static binaries resolve `/etc/hosts` and DNS only (no Avahi `.local`).

## Bundled plugins

`paseo-tp` bundles seven server-backed plugins under `plugins/`: `cua-driver`, `paseo-alias`, `paseo-cleanup`, `paseo-daybreak`, `paseo-subscriptions`, `paseo-yolo`, `sortie`. `tp install`, `tp update`, and `tp plugins sync [--home <path>]` copy them to `<PASEO_HOME>/plugins/<id>/` and register new ones as directory plugins in `config.json`:
- **Fresh:** seeds all seven, marks `.turbopaseo-bundled`, records IDs in `<PASEO_HOME>/plugins/.turbopaseo-seeded.json` (`0600`), sets `pluginsEnabled` if unset.
- **Updates:** refreshes `.turbopaseo-bundled` dirs, keeping `config.json` flags (e.g. `enabled: false`).
- **Skipped:** user-installed IDs (no `.turbopaseo-bundled`, in `sources.json`, or other path) and user-removed previously seeded plugins (missing dir or `config.json` entry).

Sync does not restart the daemon; run `tp restart` to load updates.

## Use `tpui` with an existing Paseo or Paseo Bun daemon

Keep Node Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running; on Linux x64 (`~/.local/bin` on `PATH`), run `install.sh` then `tpui`, or [install TPUI alone](tpui.md#install-or-build). Connects to `ws://127.0.0.1:6767/ws`, auto-upgrades to local TP3 Unix socket + shared-memory ring (`SHM`) on same-host Linux/macOS TurboPaseo daemons; use `tpui --url ws://<host>:<port>/ws` for other endpoints.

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

Test side by side: `PASEO_LISTEN=127.0.0.1:6770 tp start --home ~/.paseo-native`. Roll back: `tp stop` (or revert `ExecStart`) and restart prior daemon on `~/.paseo`.

## Commands

- `tp status [--json]` (`tp schema status`): release, binary path, home, user service (`paseo.service`/LaunchAgent), health (`running (healthy|unresponsive|not ready)` or `stopped`, read-only 250 ms `/api/health`), uptime/start, RSS/swap, CPU, Linux threads/FDs, providers/relay, cgroup v2 limits/usage.
- `tp update [--check] [--only tp|paseo-tp|tpui] [--appimage]` (alias `upgrade`); `tp install [local-build]` (installs latest release, or a local build such as `dist/paseo-tp-linux-x64`; also downloads SHA-256-verified `transcribe.cpp` for Linux/Windows Vulkan+CPU, Apple Silicon Metal, Intel Mac CPU; version in `transcribe.json`).
- `tp start | stop | restart` (`--force` for foreign daemon on stop/restart); `tp config [get|set|unset]`; `tp remove` (deletes release and links; `~/.paseo` & `tp` stay).
- `tp doctor` (checks install, launchers, daemon target; lists what [Computer Use](../../plugins/cua-driver/README.md#set-up-the-daemon-host) still needs, without failing); `tp migrate` (`--include-daemon` + confirm to stop/restart); `tp logs -n 50 -f` (shows last 50 lines and follows).
- `tp releases` (lists active release and rollback target); `tp rollback [tag]` (switches to previous or named release); `tp prune [--dry-run]` (Linux: deletes eligible old releases; preview with `--dry-run`); `tp plugins sync`.
- `tp ssh <host> [--bootstrap] [--port <port>] [--remote-port <port>] [--no-open] [--config <path>]` (connects to a remote daemon via `~/.ssh/config` without manual relay pairing); `tp ssh --list [--json]` (lists non-wildcard `Host` aliases from `~/.ssh/config`).

`doctor`, `migrate`, `logs`, `plugins sync`, `ssh`, and lifecycle accept `--home` (default `PASEO_HOME`/`~/.paseo`). `tp` warns about and leaves a foreign `bin/paseo` alone (use `paseo-tp`), refuses to replace a foreign `bin/paseo-tp`, and both command names survive rollback. On `tp` <=v0.22.4-13 run `tp update` twice (1st updates `tp`). Run `tp restart` after `update`/`install`/`rollback` (old release files stay for running daemons).

## Connect over SSH (`tp ssh`)

`tp ssh <host>` connects to a remote Paseo daemon using your existing `ssh` client and `~/.ssh/config` (`Host` aliases, `User`, `Port`, `IdentityFile`, `ProxyJump`, `Include`, and the SSH agent) without manual relay pairing.

1. **List configured SSH aliases:** run `tp ssh --list` (or `tp ssh --list --json`). Wildcard and negated `Host` patterns (`*`, `?`, `!`) are skipped while inherited defaults apply with OpenSSH first-match-wins order.
2. **Connect to a remote host:** run `tp ssh <host>`. `tp` checks whether `paseo-tp` is installed and running on the remote host, opens (or reuses) a persistent background `ssh -f -N -L` tunnel on a deterministic local port (`16767`..`17766`, override with `--port`), registers the forwarded endpoint in `<PASEO_HOME>/hosts.json` for TPUI discovery, and launches `tpui --url ws://127.0.0.1:<port>/ws` in interactive TTY runs (pass `--no-open` to skip launching `tpui`).
3. **Install or start remotely:** pass `--bootstrap` (`tp ssh <host> --bootstrap`) to install TurboPaseo on the remote host if missing and start its daemon before establishing the tunnel.

Use `--remote-port <port>` to override auto-detected remote daemon ports, `--config <path>` (or `TP_SSH_CONFIG`) to read an alternate SSH config file, and `--json` for structured output. Non-interactive and `--json` runs pass `-o BatchMode=yes` to `ssh` and never prompt.

## Memory and CPU limits

Linux `tp start` caps daemon + descendants together (defaults: 80% RAM, 95% all cores; memory OOM-kills one process, usually the largest; CPU throttles the whole group, daemon included). `tp config set`: `memory 16G|50%|none` (`unset`→80%), `cpu 50%` (of all cores) | `8` (cores) | `none`, `swap 0` / `tasks 4096` (unlimited default), `sandbox auto|systemd|cgroup|ulimit|none` (`auto` default picks first that works; `none` sets no limits), then `tp restart`.

TPUI **Resources** changes local CPU limit live (saves to `tp config` if `tp`-started); systemd services keep own limits (unlimited until set) and ignore `tp config`. Sandboxes: `systemd` (systemd + cgroup v2 transient scope, all limits), `cgroup` (writable cgroup v2 `/sys/fs/cgroup`, all limits), `ulimit` (per-process RAM only).

`tp restart` keeps state, history, queues, and terminals (old limits); clients reconnect, active turns interrupt, eligible sessions resume if `agents.resumeOnStartup` is on. `paseo-tp daemon start` has no limits (`daemon restart` keeps `tp start`'s). Without `loginctl enable-linger`, systemd stops the daemon at logout; `tp start` does not run at boot.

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

**Settings → Git → Use ugit** or `tp config set ugit true|false` (`unset` restores default; `--home` supported).

## Workspace folders

**New worktree** (managed Git worktree checkout), **Project folder** (edits existing checkout), **No project** (managed non-Git `<PASEO_HOME>/workspaces`).

## Worktrees on XFS

`worktrees.root` parents **New worktree** checkouts (existing worktrees and direct `git worktree add` keep paths). On Btrfs, fixed-size XFS caps disk use and isolates metadata churn:

1. Mount fixed-size XFS at `/mnt/paseo-xfs` (outside existing worktree/temp paths) with writable `worktrees`, `tmp`, `cache` (`df -h /mnt/paseo-xfs`). Loopback: for disposable Btrfs scratch, optionally run `chattr +C` before allocating (disables checksums/compression), preallocate full size, format `mkfs.xfs -m reflink=1`, persist `loop` mount before Paseo starts ([mkfs.xfs](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [mount loop](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs attrs](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).
2. **TPUI → Settings → Git → Worktrees → Worktree directory** or `tp config set worktrees-root /mnt/paseo-xfs/worktrees` (`get`/`unset`/`--home`; relative to `PASEO_HOME`; blank/unset → `<PASEO_HOME>/worktrees`).
3. Optional `/tmp` + `~/.cache`: copy host caches first, then add the disk drop-in above with only its `tmp` and `cache` binds and variables (`AssertPathIsMountPoint=/mnt/paseo-xfs` even for worktrees alone; keep memory limits).
4. `systemctl --user restart paseo.service`, create managed workspace, verify `findmnt -T "$PWD"` and `findmnt -T /tmp`.

Keep worktrees accessible while active; Git reflinks require same XFS mount (benchmark stock Git first).

## Scripts and agents

Linux optional [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md) exposes Blender and SolidCraft without per-session launches. `tp` prints text on TTY, JSON otherwise (`-o text|json`): results stdout; progress/hints/errors stderr; non-interactive/JSON never prompt; TTY `tp migrate` offers safe fixes unless `--dry-run`/`--yes`. Distinct exit codes; `tp schema` uses [clispec](https://clispec.dev) 0.2 (text errors follow 0.3 draft). `make tp-check` tests local `tp` vs mock release server (redirects, checksum mismatches, install/update/remove, CLI output).
