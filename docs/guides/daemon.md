# Native daemon and `tp`

Run the experimental Porffor-compiled Paseo daemon (`paseo-tp`) and its launcher (`tp`) without Node.js on Linux x64, macOS and Windows x64. It shares `~/.paseo` and port `6767` with Paseo: if you already run Paseo or Paseo Bun, [migrate](#migrate-from-paseo-or-paseo-bun).

[Quickstart](../../README.md#quickstart) · [Installation](#installation) · [Bundled plugins](#bundled-plugins) · [Use with Paseo](#use-tpui-with-an-existing-paseo-or-paseo-bun-daemon) · [Migration](#migrate-from-paseo-or-paseo-bun) · [Commands](#commands) · [Daemon limits](#memory-and-cpu-limits) · [Workspace limits](#per-workspace-containment) · [Auto I/O](#automatic-disk-io-limits-on-linux) · [Mounts](#temporary-filesystem) · [Worktrees](#worktrees-on-xfs) · [Scripts](#scripts-and-agents)

## Installation

Linux x64 and macOS, alongside any Paseo installation:

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

Windows: download `tp-windows-x64.exe` from the
[latest release](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run
`tp install`.

The script installs `tp`, which installs the latest
[release](https://github.com/maci0/turbopaseo/releases). Both verify files against their
`.sha256` assets. Under `~/.local` (or `TP_PREFIX`), the release goes to
`opt/turbopaseo/paseo-<version>-porffor-<host>/`, linked as `bin/paseo-tp` (`bin/paseo-tp.cmd` on Windows) and `bin/paseo`. Linux x64 and Windows x64 also get
[tpui](tpui.md) (`bin/tpui` with a desktop menu entry on Linux x64, `bin/tpui.cmd` on Windows x64). Pass `--appimage` on Linux x64 to install or update the AppImage instead of the raw binary.

On macOS 13 or newer, the script also installs TPUI. It replaces `TPUI.app` in `~/Applications` or
`/Applications`, or adds it to `~/Applications` if neither has it. If the latest release has no macOS
files, the script takes the newest older release that has them. Without any release with TPUI, it
installs `tp` and the daemon and exits with an error. `tp update` updates an installed `TPUI.app`
(and `tp update --only tpui` installs or updates it from `tpui-macos.dmg`); `tp remove` leaves `TPUI.app` in place.

| File | Contents | Needs on Linux |
|---|---|---|
| `tp-<host>` | installs, updates and configures Paseo; starts and stops its daemon | nothing (static) |
| `paseo-tp-<host>` | the daemon and the `paseo-tp` command, also called `paseo` | nothing (static programs) |
| `tpui-linux-x64` | the desktop client | glibc 2.28 or newer and the graphics driver, which works only with the system's C library |

Without `tp`, run `./paseo-tp-linux-x64 daemon start`. The first start unpacks to
`~/.local/share/paseo-tp` or `PASEO_TP_DIR`. New versions unpack beside old ones; delete an old folder
once no daemon runs from it. Install Git and your agents yourself, and `clang` for
[plugins with server code](porffor-port.md#external-plugins-without-nodejs).

Static programs resolve hosts only through `/etc/hosts` and DNS, not Avahi `.local` names.

## Bundled plugins

`paseo-tp` releases carry seven default server-backed Paseo plugins under `plugins/`: `cua-driver`, `paseo-alias`, `paseo-cleanup`, `paseo-daybreak`, `paseo-subscriptions`, `paseo-yolo` and `sortie`.

`tp install`, `tp update` and `tp plugins sync` copy bundled plugins into `<PASEO_HOME>/plugins/<id>/` and register newly seeded ones as directory plugins in `<PASEO_HOME>/config.json`:

- **Fresh installs:** seeds every bundled plugin, marks each directory with `.turbopaseo-bundled`, records seeded IDs in `<PASEO_HOME>/plugins/.turbopaseo-seeded.json` (mode `0600`) and enables plugins if `pluginsEnabled` is unset.
- **Updates:** refreshes directories that carry `.turbopaseo-bundled` to the new release while keeping existing `config.json` flags (such as `enabled: false`).
- **User-installed plugins:** skips any plugin ID already present without `.turbopaseo-bundled`, tracked in `sources.json`, or configured in `config.json` at another path.
- **User removals:** skips any previously seeded plugin whose directory was deleted or whose entry was removed from `config.json`.

Run `tp plugins sync --home <path>` to seed or refresh another Paseo home. Syncing does not restart a running daemon; run `tp restart` to load updated plugins.

## Use `tpui` with an existing Paseo or Paseo Bun daemon

Keep Node Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running. On Linux x64, with `~/.local/bin` on `PATH`:

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
tpui
```

TPUI connects to `ws://127.0.0.1:6767/ws` and upgrades to the TP3 Unix socket and shared-memory ring (`SHM`) with a same-host TurboPaseo daemon on Linux or macOS. For another host or port, use `tpui --url ws://<host>:<port>/ws`.
You can also [install TPUI alone](tpui.md#install-or-build).

## Migrate from Paseo or Paseo Bun

Use `tp migrate` as below, or the [setup wizard](tpui.md#setup-wizard). TurboPaseo imports agents and workspaces on startup. Switching daemons interrupts running agents.

1. [Install](#installation) or run `tp update`. If an older `tp` refuses because another installation owns `bin/paseo`, rerun the installer.
2. **Audit and fix conflicts:**

   ```sh
   tp migrate                      # scan and offer safe, reversible fixes in a terminal
   tp migrate --dry-run            # inspect only without prompting or changing files
   tp migrate --fix --yes          # apply safe user-owned fixes non-interactively
   tp migrate --install-service --fix  # Linux: also create and enable ~/.config/systemd/user/paseo.service
   ```

   `tp migrate` backs up overwritten user files as `.pre-tp-migrate.bak` and prints commands for package-manager or root-owned removals. It audits:

   - Installs: `pacman`, `dpkg`, `rpm`, Homebrew, Nix, Flatpak, `npm`/`bun`/`pnpm`/`yarn` globals, version-manager shims, Scoop, Chocolatey.
   - `PATH` precedence, shadowed or foreign `bin/paseo` and `bin/paseo-tp` shims, broken symlinks, stale `tpui` links.
   - User and vendor systemd units (`/usr/lib`, `/lib`, `/etc/systemd/user`; enabled/failed state, linger, `AssertPathIsMountPoint=`), macOS LaunchAgents, Windows Startup/Scheduled Tasks, XDG autostart.
   - Stale sockets, orphaned Paseo processes, `PASEO_HOME`/SQLite ownership, `worktrees.root`, prerequisites (`git`, cgroup v2, `bwrap`/`socat`, glibc for `tpui`, `clang` for external server plugins), old Paseo paths in agent configs or crontab, unused standalone unpack folders.

3. **Switch the daemon:**
   - **Manual:** `paseo daemon stop` (or `paseo-bun daemon stop`), then `tp start`; or `tp migrate --fix --include-daemon --yes`.
   - **systemd user service (`paseo.service`):** `tp migrate --fix` backs up and updates a user unit, or writes `~/.config/systemd/user/<unit>.d/zz-turbopaseo.conf` for a vendor unit, and reloads systemd. Then run `systemctl --user restart paseo.service`. By hand, set `ExecStart` as below and run `systemctl --user daemon-reload && systemctl --user restart paseo.service`.
     ```ini
     [Service]
     ExecStart=
     ExecStart=/bin/zsh -ilc "exec %h/.local/bin/paseo-tp daemon run --home %h/.paseo"
     ```
4. **Verify:** `tp doctor && tp status && paseo-tp --version`.

To test side by side, use a separate home and a free port: `PASEO_LISTEN=127.0.0.1:6770 tp start --home ~/.paseo-native`. To roll back, `tp stop` or revert `ExecStart`, then restart the previous daemon on `~/.paseo`.

## Commands

```
tp status        # installed release, daemon health, uptime, resources, service and limits
tp update        # update tp, paseo-tp and tpui to the latest release; also tp upgrade
tp update --check            # check for available updates without installing
tp update --only tpui        # update one component: tp, paseo-tp, or tpui
tp update --appimage         # Linux x64: use the AppImage for tpui
tp start         # start the daemon within limits; also tp stop, tp restart
tp config        # show the limits; change one with tp config set
tp install dist/paseo-tp-linux-x64   # a local build
tp remove        # delete the release and its links; ~/.paseo and tp stay
tp doctor        # check the install, launchers and daemon target
tp migrate       # inspect Paseo/Paseo Bun conflicts and offer safe fixes
tp logs -n 50 -f # follow the daemon log after showing its last 50 lines
tp releases      # list the active release and rollback target
tp rollback      # switch to the previous release, or pass a tag from tp releases
tp prune --dry-run # preview cleanup; omit --dry-run to delete eligible releases on Linux
tp plugins sync  # seed or refresh bundled plugins in PASEO_HOME/plugins
```

`tp status` reports the installed release, resolved binary path, selected home, detected user service (`paseo.service` on Linux or LaunchAgent on macOS), and daemon health (`running (healthy)`, `running (unresponsive)`, `running (not ready)`, or `stopped`). For a running daemon, it includes uptime and start timestamp, RSS/swap memory, cumulative CPU time, thread and open FD counts (Linux), active provider and relay summary, and active cgroup v2 limits and usage. Pass `--json` for machine-readable output (see `tp schema status`); all fields are read-only and health probing uses a 250 ms local `/api/health` timeout.

`tp doctor`, `tp migrate`, `tp logs`, `tp plugins sync` and the lifecycle commands accept `--home` (default `PASEO_HOME` or `~/.paseo`). `tp stop` and `tp restart` need `--force` for a daemon of another installation. `tp migrate` stops or restarts a running daemon only with `--include-daemon` and confirmation.

`tp install` also downloads the precompiled `transcribe.cpp` library (Vulkan and CPU on Linux and Windows, Metal on Apple Silicon, CPU on Intel Macs) and checks its SHA-256. Each build records the latest upstream release in `transcribe.json`.

`tp` warns about a `bin/paseo` of another installation and leaves it alone (use `paseo-tp` there), and refuses to replace a foreign `bin/paseo-tp`. Both names survive rollback to an older release.

With `tp` v0.22.4-13 or older, run `tp update` twice: the first run updates only `tp`. After `tp update`, `tp install` or `tp rollback`, run `tp restart` to switch a running daemon. Updates keep old release files, which running daemons may still load.

## Memory and CPU limits

On Linux, `tp start` limits the daemon and everything it starts, as one group, by default to 80% of memory and 95% of all cores. At the memory limit the kernel kills one process, usually the largest. At the CPU limit the whole group slows down, daemon included.

```
tp config set memory 16G  # or 50%, or none
tp config set cpu 50%     # of all cores; or 8 (cores), or none
tp config set swap 0      # also tasks 4096; no limit by default
tp config unset memory    # back to 80%
tp restart                # apply and keep terminals
```

The **Resources** menu in TPUI changes the CPU limit of a running local daemon at once, and saves it like `tp config set cpu` if `tp` started the daemon. For a systemd user service, systemd keeps the limit, `tp config` does not apply, and there is no limit until you pick one.

`tp config set sandbox` picks the mechanism. `auto` (default) takes the first that works; `none` sets no limits.

| Sandbox | Needs | Limits |
|---|---|---|
| `systemd` | systemd and cgroup v2 | all, in a transient scope |
| `cgroup` | a writable `/sys/fs/cgroup` (v2), such as root without systemd | all |
| `ulimit` | nothing | memory of each process, not the total |

`tp restart` keeps daemon state, history, queued messages and running terminals (with their old limits), and waits for the new daemon. Clients briefly disconnect. Turns in progress are interrupted; eligible sessions get a resume prompt if `agents.resumeOnStartup` is on.

`paseo-tp daemon start` sets no limits; `paseo-tp daemon restart` keeps those of `tp start`. Without
`loginctl enable-linger`, systemd stops the daemon at logout. `tp start` does not start it at boot.

## Per-workspace containment

Off by default (`workspace-sandbox=none`). When on, each workspace's agents, MCP stdio servers, terminals and scripts are contained. Settings live under `daemon.workspaceSandbox` in `<PASEO_HOME>/config.json` and reload live:

```sh
tp config set workspace-sandbox auto   # none, auto, cgroup, systemd, job, or process-group
tp config set workspace-memory 4G      # or 25%, or none (at least 16M)
tp config set workspace-cpu 50%        # or 2, 0.5, or none
tp config set workspace-swap 0         # or size, or none
tp config set workspace-tasks 512      # at least 16, or none
tp config unset workspace-sandbox      # disable
```

| Mode | Platform | Behavior |
| --- | --- | --- |
| `cgroup` | Linux (cgroup v2) | Child cgroups (`workspaces/ws_*`) under `tp`'s delegated parent (`daemon/` + `workspaces/`): global and workspace caps, fair CPU (`cpu.weight`), workspace-scoped OOM kills, atomic `cgroup.kill` on archive. |
| `systemd` | Linux (systemd) | Transient user slices (`paseo-<home>-ws_*.slice`) with runtime limits; `systemctl stop` teardown. |
| `job` | Windows (8+) | Named Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, no breakaway) with memory/CPU/process caps; `TerminateJobObject` on archive. |
| `process-group` | macOS / POSIX | Best-effort tracking by process group and env marker (`PASEO_WORKSPACE_SANDBOX_ID`), orphan cleanup; **no** aggregate RAM, CPU or task caps. |
| `auto` | All | Linux: `cgroup` → `systemd` → `process-group`; Windows: `job`; macOS: `process-group`. |

- On Linux, `tp start` delegates the scope (`Delegate=yes`) before launching Bubblewrap (`*-mount`), so workspace cgroups stay under the global `memory`/`swap`/`cpu`/`tasks` limits and combine with plugin `launchWrap` hooks and `bwrap` mounts.
- `<PASEO_HOME>/workspace-sandboxes.json` (mode `0600`) tracks active cgroups, slices, jobs and PID files, so archiving after `tp restart` still ends older terminals and double-forked/`setsid()` orphans without harming other workspaces.
- `tp status` shows the count and memory of workspace cgroups under `limits`. `tp doctor` flags `workspace-sandbox=cgroup` when the daemon lacks a delegated `workspaces/` subtree.

## Automatic disk I/O limits on Linux

**Auto** in the disk limit menu of **Resources** limits disk activity when Btrfs commits stall, metadata space runs low, or the kernel reports I/O pressure, writeback or busy disks. Pressure raises the severity at once; three calmer samples in a row lower it one step.

| Setting | Read cap per disk | Write cap per disk |
| --- | --- | --- |
| Gentle | Unlimited | 150 MiB/s, 2,000 IOPS |
| Heavy | 150 MiB/s, 2,000 IOPS | 40 MiB/s, 500 IOPS |
| Strict | 50 MiB/s, 500 IOPS | 10 MiB/s, 150 IOPS |

It needs a local daemon with its own systemd unit, a writable cgroup v2 `io.max` and no existing disk caps. It targets the populated `workspaces/` subtree, or else the daemon and its children; the menu shows target and disks. **No limit** or a normal TPUI exit removes this session's limits.

## Temporary filesystem

On Linux, especially on Btrfs, Paseo and its agents can use separate `tmpfs` or disk mounts (e.g. ext4/XFS loopback) for busy folders:

| Folder | `tp config` key | Env vars set | Typical agent writes |
| --- | --- | --- | --- |
| `/tmp` | `tmp-mount` | `TMPDIR`, `TMP`, `TEMP` | temp files, sockets, build scratch |
| `/var/tmp` | `var-tmp-mount` | none | persistent temp files |
| `~/.scratch` | `scratch-mount` | none | agent scratch folders |
| `~/.cache` | `cache-mount` | `XDG_CACHE_HOME` | `uv`, `pip`, `go-build`, `zig`, `ccache`, `sccache`, `pnpm`, `yarn`, Playwright, HuggingFace, clones |
| `~/.npm` | `npm-mount` | `npm_config_cache` | `npm` / `npx` cache and logs |

Keep `PASEO_HOME` and repositories outside replaced folders. Prefer a disk mount for `~/.cache` and `~/.npm`: a `tmpfs` starts empty with each daemon and holds caches in RAM. Copy needed host caches into the mount first. Programs outside the daemon keep the host folders.

**Resources → Scratch files** in TPUI shows `/tmp`, `/var/tmp`, `~/.scratch` and `~/.cache` as a local daemon sees them.

### Daemon started by `tp`

Mounts need Bubblewrap (`bwrap`), unprivileged user namespaces and a short, writable `XDG_RUNTIME_DIR` outside the replaced folders for IPC. `tmpfs` counts against the daemon's memory limit. Terminal workers get the mounts only after a full stop and start, which **closes running terminals**.

```sh
# RAM-backed tmpfs for disposable temp/scratch folders:
tp config set tmp-mount tmpfs
tp config set var-tmp-mount tmpfs
tp config set scratch-mount tmpfs

# Disk-backed mount for large reusable caches (or tmpfs if desired):
tp config set cache-mount /mnt/paseo-xfs/cache
tp config set npm-mount /mnt/paseo-xfs/npm

tp stop && tp start
```

A key also takes a mounted directory for temporary folders, such as `/mnt/paseo-tmp` for `tmp-mount` or `/mnt/paseo-var-tmp` for `var-tmp-mount`. `tp config unset <key>` restores the host folder at the next full start.

### Existing systemd user service

Run `systemctl --user edit paseo.service` with your unit's name. RAM for disposable files:

```ini
[Service]
TemporaryFileSystem=/tmp:mode=1777 /var/tmp:mode=1777 %h/.scratch:mode=0700
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

Or bind a loopback mount at `/mnt/paseo-tmp` to `/tmp`:

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-tmp

[Service]
BindPaths=/mnt/paseo-tmp:/tmp
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

The mount must be writable by your user, and the kernel must support unprivileged user namespaces. `AssertPathIsMountPoint=` prevents startup without the mount. See the [systemd reference](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html).

For `~/.cache`, add `BindPaths=/mnt/paseo-cache:%h/.cache` and `Environment=XDG_CACHE_HOME=%h/.cache`; for `/var/tmp`, `BindPaths=/mnt/paseo-var-tmp:/var/tmp`.

For all five folders on one volume at `/mnt/paseo-xfs`, create writable `tmp`, `var-tmp`, `scratch`, `cache` and `npm` directories on it and use:

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-xfs

[Service]
BindPaths=/mnt/paseo-xfs/tmp:/tmp /mnt/paseo-xfs/var-tmp:/var/tmp
BindPaths=/mnt/paseo-xfs/scratch:%h/.scratch /mnt/paseo-xfs/cache:%h/.cache /mnt/paseo-xfs/npm:%h/.npm
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_CACHE_HOME=%h/.cache npm_config_cache=%h/.npm XDG_RUNTIME_DIR=%t
```

`systemctl --user restart paseo.service` applies it and closes the unit's terminals. Verify each path from an agent shell, as in `findmnt -T /tmp`.

## Git executable

Turn on **Settings → Git → Use ugit** in TPUI, or run `tp config set ugit true` (or `false`; `tp config unset ugit` restores
the daemon default). Pass `--home` for a separate Paseo home.

## Workspace folders

The folder choice in TPUI sets where a workspace's agents and terminals work. Paseo creates and tracks the folder of a managed workspace.

| Choice | Where the work happens |
|---|---|
| **New worktree** | For a Git project: a managed Git worktree, a separate checkout. |
| **Project folder** | The existing project directory; edits appear in that checkout. |
| **No project** | A managed folder under `<PASEO_HOME>/workspaces`, without Git. |

## Worktrees on XFS

`worktrees.root` is the parent directory of **New worktree** checkouts. Existing worktrees stay, and direct `git worktree add` uses its own destination. On Btrfs with heavy worktree churn, a fixed-size XFS volume for worktrees, `/tmp` and `~/.cache` caps disk use and isolates metadata churn.

1. **Prepare the volume:** Mount fixed-size XFS at `/mnt/paseo-xfs`, outside existing worktree and temp directories, and create writable `worktrees`, `tmp` and `cache` in it. Watch free space with `df -h /mnt/paseo-xfs`.
   - Loopback image: allocate its full size first (for disposable scratch on Btrfs, optionally `chattr +C` before that, which disables checksums and compression), format with `mkfs.xfs -m reflink=1`, and mount persistently with `loop` before Paseo starts ([XFS formatting](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [Loop mounts](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs file attributes](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).
2. **Point Paseo at it** in **TPUI → Settings → Git → Worktrees → Worktree directory**, or:

```sh
tp config set worktrees-root /mnt/paseo-xfs/worktrees
```

`--home` targets another Paseo home. `tp config get` and `tp config unset` take the same key. Relative paths start at `PASEO_HOME`; blank or unset means `<PASEO_HOME>/worktrees`.

3. **Optional, `/tmp` and `~/.cache` on the same volume:** Copy needed host caches first ([Temporary filesystem](#temporary-filesystem)), then add a systemd user drop-in:

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-xfs

[Service]
BindPaths=/mnt/paseo-xfs/tmp:/tmp /mnt/paseo-xfs/cache:%h/.cache
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_CACHE_HOME=%h/.cache XDG_RUNTIME_DIR=%t
```

Keep `AssertPathIsMountPoint=` even for worktrees alone, so the service refuses to start without the mount. Keep your memory limits.

4. **Restart and verify:** Run `systemctl --user restart paseo.service`, create a managed workspace, and run `findmnt -T "$PWD"` and `findmnt -T /tmp` in an agent shell.

Keep worktrees accessible while in use. Git reflinks need source and destination on the same XFS mount; measure stock Git checkout cost before switching.

## Scripts and agents

On Linux, the optional [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md) lets agents discover
Blender and SolidCraft without starting each server in every session.

`tp` prints text in a terminal and JSON otherwise (`-o text`, `-o json`): results to
stdout; progress, hints and errors to stderr. Non-interactive and JSON runs never prompt.
In a terminal, `tp migrate` offers safe fixes unless `--dry-run` or `--yes` is passed.
Each kind of error has its own exit code. `tp schema` describes commands, fields and codes in
[clispec](https://clispec.dev) 0.2, except that text output gets
text errors, as in its 0.3 draft.

`make tp-check` tests a local `tp` build against a mock release server: redirects,
checksum mismatches, install, update, removal, CLI output conventions.
