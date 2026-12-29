# Native daemon and `tp`

Install and run the experimental Porffor-compiled Paseo daemon (`paseo-tp`) and its launcher (`tp`) without Node.js on Linux x64, macOS, and Windows x64. The native daemon shares `~/.paseo` and port `6767` with Paseo, so follow the migration steps below if you already run Paseo or Paseo Bun.

[Quickstart](../../README.md#quickstart) · [Installation](#installation) · [Use with Paseo](#use-tpui-with-an-existing-paseo-or-paseo-bun-daemon) · [Migration](#migrate-from-paseo-or-paseo-bun) · [Commands](#commands) · [Daemon limits](#memory-and-cpu-limits) · [Workspace limits](#per-workspace-containment) · [Auto I/O](#automatic-disk-io-limits-on-linux) · [Mounts](#temporary-filesystem) · [Worktrees](#worktrees-on-xfs) · [Scripts](#scripts-and-agents)

## Installation

On Linux x64 and macOS, install `tp` and the native CLI, `paseo-tp`, alongside any existing Paseo installation.

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows, download `tp-windows-x64.exe` from the
[latest release](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run
`tp install`.

The script installs `tp`, which installs the latest
[release](https://github.com/maci0/turbopaseo/releases). Both verify each file against its
`.sha256` asset. Under `~/.local` (override with `TP_PREFIX`), `tp` places the release in
`opt/turbopaseo/paseo-<version>-porffor-<host>/` and links `bin/paseo-tp` (`bin/paseo-tp.cmd` on Windows), with `bin/paseo` as a second name for it. On Linux x64 it also
installs [tpui](tpui.md), links it as `bin/tpui` and adds it to the desktop's menu.

Each program ships as a separate file.

| File | Contents | Needs on Linux |
|---|---|---|
| `tp-<host>` | installs, updates and configures Paseo, and starts and stops its daemon | nothing, it is static |
| `paseo-tp-<host>` | the daemon and the `paseo-tp` command, also called `paseo` | nothing, its programs are static |
| `tpui-linux-x64` | the desktop client | glibc 2.28 or newer and the graphics driver, which works only with the system's C library |

`paseo-tp` also runs without `tp`: `./paseo-tp-linux-x64 daemon start`. On its first start it
unpacks its programs to `~/.local/share/paseo-tp`, or the folder in `PASEO_TP_DIR`. A new version
unpacks beside the old one, whose folder you can delete once no daemon runs from it. Git and the
agents you use have to be installed, and `clang` for [plugins with server code](porffor-port.md#external-plugins-without-nodejs).

The static programs find hosts only in `/etc/hosts` and DNS. A `.local` name that Avahi resolves
for other programs does not work in them.

## Use `tpui` with an existing Paseo or Paseo Bun daemon

Keep Node Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running. On Linux x64, install and launch TPUI with `~/.local/bin` on `PATH`.

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
tpui
```

TPUI connects to `ws://127.0.0.1:6767/ws` by default, and automatically upgrades to the local TP3 Unix socket and shared-memory ring (`SHM`) when talking to a same-host TurboPaseo daemon on Linux or macOS. Use `tpui --url ws://<host>:<port>/ws` for another host or port.

You can also [install TPUI alone](tpui.md#install-or-build).

## Migrate from Paseo or Paseo Bun

After installing `tp`, run `tp migrate` to audit and resolve conflicts automatically, or use the [setup wizard](tpui.md#setup-wizard).

TurboPaseo shares `~/.paseo` and port `6767`, importing agents and workspaces on startup. Switching daemons interrupts running agents.

1. [Install](#installation) or run `tp update`. If an older `tp` refuses to update because another installation owns `bin/paseo`, rerun the installer.
2. **Audit and fix conflicts with `tp migrate`:**

   ```sh
   tp migrate                      # scan and offer safe, reversible fixes in a terminal
   tp migrate --dry-run            # inspect only without prompting or changing files
   tp migrate --fix --yes          # apply safe user-owned fixes non-interactively
   tp migrate --install-service --fix  # Linux: also create and enable ~/.config/systemd/user/paseo.service
   ```

   `tp migrate` backs up every overwritten user file with `.pre-tp-migrate.bak` and prints exact manual commands for package-manager or root-owned removals. It audits:

   - System and package-manager installs (`pacman`, `dpkg`, `rpm`, Homebrew, Nix, Flatpak, `npm`/`bun`/`pnpm`/`yarn` globals, version-manager shims, Scoop, Chocolatey).
   - `PATH` precedence, shadowed or foreign `bin/paseo` and `bin/paseo-tp` shims, broken symlinks, and stale `tpui` links.
   - User and vendor systemd units (`/usr/lib`, `/lib`, `/etc/systemd/user`, including enabled/failed state, linger, and `AssertPathIsMountPoint=`), macOS LaunchAgents, Windows Startup/Scheduled Tasks, and XDG autostart entries.
   - Stale sockets, orphaned Paseo processes, `PASEO_HOME` / SQLite ownership and `worktrees.root`, runtime prerequisites (`git`, cgroup v2, `bwrap`/`socat`, glibc for `tpui`, `clang` for external server plugins), hardcoded old Paseo paths in agent configs or crontab, and unused standalone unpack folders.

3. **Switch the daemon:**
   - **Manual:** Run `paseo daemon stop` (or `paseo-bun daemon stop`), then `tp start`, or run `tp migrate --fix --include-daemon --yes`.
   - **systemd user service (`paseo.service`):** Run `tp migrate --fix` to back up and update a user unit (or write `~/.config/systemd/user/<unit>.d/zz-turbopaseo.conf` for a vendor unit under `/usr/lib`, `/lib`, or `/etc/systemd/user`) and reload systemd, then run `systemctl --user restart paseo.service`. To edit it manually instead, set `ExecStart` as shown, then run `systemctl --user daemon-reload && systemctl --user restart paseo.service`.
     ```ini
     [Service]
     ExecStart=
     ExecStart=/bin/zsh -ilc "exec %h/.local/bin/paseo-tp daemon run --home %h/.paseo"
     ```
4. **Verify:** Run `tp doctor && tp status && paseo-tp --version`.

To test side by side, use a separate home and a free port, for example `PASEO_LISTEN=127.0.0.1:6770 tp start --home ~/.paseo-native`. To roll back, stop the native daemon (`tp stop` or revert `ExecStart`) and restart your previous daemon on `~/.paseo`.

## Commands

```
tp status        # installed release, link target, daemon and its limits
tp update        # update tp and Paseo to the latest release; also tp upgrade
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
```

`tp doctor`, `tp migrate`, `tp logs` and the lifecycle commands accept `--home`. They default to `PASEO_HOME` or `~/.paseo`. `tp stop` and `tp restart` require `--force` when they detect a daemon from another installation. `tp migrate` never stops or restarts a running daemon unless `--include-daemon` is passed and confirmed.

`tp install` also downloads the precompiled `transcribe.cpp` library for the machine (Vulkan and CPU on Linux and Windows, Metal on Apple Silicon, CPU on Intel Macs) and checks its SHA-256. Each TurboPaseo build records the latest upstream release in `transcribe.json`.

`tp` leaves a `bin/paseo` of another installation alone and warns; use `paseo-tp` there. It refuses to install over a `bin/paseo-tp` that is not its own. Both names also work after rollback to an older release.

With `tp` v0.22.4-13 or older, run `tp update` twice because the first run updates only `tp`. Use `tp restart` after `tp update`, `tp install`, or `tp rollback` to switch a running daemon to the selected release. Updates retain old release files so running daemons can still load their assets.

## Memory and CPU limits

On Linux, `tp start` limits the daemon, its agents, terminals and scripts, and all they start, to 80% of installed memory and 95% of all processor cores by default. The limits apply to the group as a whole. At the memory limit the kernel kills one process in the group, usually the largest, and the rest keep running. At the CPU limit the whole group slows down, including the daemon.

```
tp config set memory 16G  # or 50%, or none
tp config set cpu 50%     # of all cores; or 8 (cores), or none
tp config set swap 0      # also tasks 4096; no limit by default
tp config unset memory    # back to 80%
tp restart                # apply and keep terminals
```

**Resources** in TPUI has a menu that changes the CPU limit of a running daemon on the same computer at once. If `tp` started the daemon, the menu also saves the limit as `tp config set cpu` does. If the daemon runs as a systemd user service, systemd keeps the limit for that service, `tp config` does not apply, and there is no limit until you pick one.

`tp config set sandbox` picks what sets the limits. `auto`, the default, takes the first that works:

| Sandbox | Needs | Limits |
|---|---|---|
| `systemd` | systemd and cgroup v2 | all, in a transient scope |
| `cgroup` | a writable `/sys/fs/cgroup` (v2), such as root without systemd | all |
| `ulimit` | nothing | memory of each process, not the total |

`tp restart` saves daemon state in the same Paseo home, leaves terminal processes running, and waits for the replacement daemon to be ready. Clients briefly disconnect. Agent history and queued messages survive. Terminals that stay running keep their existing resource limits. In-flight agent turns are interrupted and eligible sessions receive a resume prompt when `agents.resumeOnStartup` is enabled.

`none` sets no limits. These daemon-wide limits apply only on Linux. `paseo-tp daemon start` sets none itself,
while `paseo-tp daemon restart` keeps those of `tp start`. Without
`loginctl enable-linger`, systemd stops the daemon at logout. `tp start` does not start it at boot.

## Per-workspace containment

Off by default (`workspace-sandbox=none`). When enabled, agents, MCP stdio servers, terminals, and workspace scripts run inside per-workspace containment stored under `daemon.workspaceSandbox` in `<PASEO_HOME>/config.json` (changes reload live):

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
| `cgroup` | Linux (cgroup v2) | Child cgroups (`workspaces/ws_*`) under `tp`'s delegated parent cgroup (`daemon/` + `workspaces/`), enforcing global + per-workspace caps, fair CPU sharing (`cpu.weight`), workspace-scoped OOM kills, and atomic `cgroup.kill` on archive. |
| `systemd` | Linux (systemd) | Per-workspace transient user slices (`paseo-<home>-ws_*.slice`) with runtime limits and `systemctl stop` teardown. |
| `job` | Windows (8+) | Per-workspace named Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, no breakaway) with memory/CPU/process caps and `TerminateJobObject` on archive. |
| `process-group` | macOS / POSIX | Best-effort process-group and env-marker (`PASEO_WORKSPACE_SANDBOX_ID`) tracking and orphan cleanup; does **not** enforce aggregate RAM, CPU, or task caps. |
| `auto` | All | Linux: `cgroup` → `systemd` → `process-group`; Windows: `job`; macOS: `process-group`. |

- On Linux, `tp start` delegates the daemon scope (`Delegate=yes`) into `daemon/` and `workspaces/` before launching Bubblewrap (`*-mount`), so per-workspace cgroups stay bounded by the global `memory`/`swap`/`cpu`/`tasks` ceiling and compose with plugin `launchWrap` hooks and `bwrap` mounts.
- Active workspace cgroups/slices/jobs/PID files are tracked in `<PASEO_HOME>/workspace-sandboxes.json` (mode `0600`), so archiving a workspace after `tp restart` still terminates pre-restart terminals and double-forked/`setsid()` orphans without harming sibling workspaces.
- `tp status` shows active workspace cgroup count and memory under `limits`; `tp doctor` flags `workspace-sandbox=cgroup` when the running daemon lacks a delegated `workspaces/` subtree.

## Automatic disk I/O limits on Linux

In the disk limit menu of **Resources**, choose **Auto** to limit disk activity when Btrfs commits stall, metadata space runs low, or the kernel reports I/O pressure, writeback or busy disks. Pressure raises the limit's severity immediately. Three consecutive calmer samples lower it one step.

| Setting | Read cap per disk | Write cap per disk |
| --- | --- | --- |
| Gentle | Unlimited | 150 MiB/s, 2,000 IOPS |
| Heavy | 150 MiB/s, 2,000 IOPS | 40 MiB/s, 500 IOPS |
| Strict | 50 MiB/s, 500 IOPS | 10 MiB/s, 150 IOPS |

The control requires a local daemon with a dedicated systemd unit and a writable cgroup v2 `io.max`. It targets the populated `workspaces/` subtree when available, otherwise the daemon and its children. The menu shows the target and disks. Existing disk caps prevent activation. **No limit** or a normal TPUI exit removes this session's limits.

## Temporary filesystem

On Linux (especially Btrfs hosts), Paseo and its agents can use separate RAM-backed `tmpfs` or dedicated disk mounts (e.g. ext4/XFS loopback) for high-churn temp, scratch, and cache directories:

| Folder | `tp config` key | Env vars set | Typical agent writes |
| --- | --- | --- | --- |
| `/tmp` | `tmp-mount` | `TMPDIR`, `TMP`, `TEMP` | temp files, sockets, build scratch |
| `/var/tmp` | `var-tmp-mount` | — | persistent temp files |
| `~/.scratch` | `scratch-mount` | — | user-home agent scratch folders |
| `~/.cache` | `cache-mount` | `XDG_CACHE_HOME` | `uv`, `pip`, `go-build`, `zig`, `ccache`, `sccache`, `pnpm`, `yarn`, Playwright, HuggingFace, clones |
| `~/.npm` | `npm-mount` | `npm_config_cache` | `npm` / `npx` package cache and logs |

Keep `PASEO_HOME` and project repositories outside replaced folders. For `~/.cache` and `~/.npm`, prefer a persistent disk mount over `tmpfs` (a `tmpfs` starts empty on every daemon start and holds caches in RAM); copy any needed existing host caches into the mount directory first. Programs outside the daemon keep using the host directories.

For a local daemon, **Resources → Scratch files** in TPUI shows files in `/tmp`, `/var/tmp`, `~/.scratch` and `~/.cache` as the daemon sees them.

### Daemon started by `tp`

Mounts require Bubblewrap (`bwrap`), unprivileged user namespaces and a short, writable `XDG_RUNTIME_DIR` outside the replaced folders for IPC. `tmpfs` counts against the daemon cgroup memory budget. A full stop and start lets terminal workers inherit the mounts and **closes running terminals**.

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

Use `tp config unset <key>` to restore a host folder on the next full start, for example `tp config unset tmp-mount`.

To use existing mounts instead of RAM for temporary directories, run `tp config set tmp-mount /mnt/paseo-tmp` and `tp config set var-tmp-mount /mnt/paseo-var-tmp` before the full stop and start.

### Existing systemd user service

Run `systemctl --user edit paseo.service` with your unit's name. This example uses RAM for disposable files.

```ini
[Service]
TemporaryFileSystem=/tmp:mode=1777 /var/tmp:mode=1777 %h/.scratch:mode=0700
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

This alternative binds an existing loopback mount at `/mnt/paseo-tmp` to `/tmp`.

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-tmp

[Service]
BindPaths=/mnt/paseo-tmp:/tmp
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

The mount must be writable by your user. `AssertPathIsMountPoint=` prevents startup if the backing filesystem is missing. The user service needs kernel support for unprivileged user namespaces. The [systemd execution environment reference](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html) describes both mount directives.

For `~/.cache`, add `BindPaths=/mnt/paseo-cache:%h/.cache` and `Environment=XDG_CACHE_HOME=%h/.cache`.
For `/var/tmp`, add `BindPaths=/mnt/paseo-var-tmp:/var/tmp`.

To put all five directories on one disk, create writable `tmp`, `var-tmp`, `scratch`, `cache` and `npm` directories on the mount. For a volume mounted at `/mnt/paseo-xfs`, use this drop-in instead.

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-xfs

[Service]
BindPaths=/mnt/paseo-xfs/tmp:/tmp /mnt/paseo-xfs/var-tmp:/var/tmp
BindPaths=/mnt/paseo-xfs/scratch:%h/.scratch /mnt/paseo-xfs/cache:%h/.cache /mnt/paseo-xfs/npm:%h/.npm
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_CACHE_HOME=%h/.cache npm_config_cache=%h/.npm XDG_RUNTIME_DIR=%t
```

Restart with `systemctl --user restart paseo.service`, which closes the unit's running terminals. Then run `findmnt -T /tmp` from an agent shell to verify the backing filesystem. Repeat for each mounted path.

## Git executable

Use **Settings → Git → Use ugit** in TPUI, or set the same Paseo option with
`tp config set ugit true` or `tp config set ugit false`. Use `tp config unset ugit` to restore
the daemon default. Pass `--home` when the service uses a separate Paseo home.

## Workspace folders

A workspace runs agents and terminals together. In a managed workspace, Paseo creates the working
directory and tracks it as the workspace's own. The folder choice in TPUI sets where the work happens.

| Choice | Where the work happens |
|---|---|
| **New worktree** | Select a Git project and choose **New worktree** in the folder menu. Paseo creates a managed Git worktree, a separate checkout of that repository, and starts the workspace's agents there. |
| **Project folder** | Agents work directly in the existing project directory, so edits appear in that checkout. |
| **No project** | Paseo creates a standalone managed folder under `<PASEO_HOME>/workspaces`, without a Git checkout. |

## Worktrees on XFS

`worktrees.root` sets the parent directory for **New worktree** checkouts (existing worktrees stay in place; direct `git worktree add` uses its own destination). On Btrfs hosts with heavy worktree churn, placing worktrees, `/tmp`, and `~/.cache` on a fixed-size XFS volume or loopback image caps disk use and isolates metadata churn.

1. **Prepare the XFS volume:** Mount a fixed-size XFS volume or loopback image at `/mnt/paseo-xfs` outside existing worktree and temp directories, then create writable `worktrees`, `tmp`, and `cache` subdirectories. Monitor free space with `df -h /mnt/paseo-xfs`.
   - For a loopback image: allocate the full file size first (optionally run `chattr +C` on Btrfs before allocation for disposable scratch, which disables checksums and compression), format with `mkfs.xfs -m reflink=1`, and mount persistently with `loop` before starting Paseo ([XFS formatting](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [Loop mounts](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs file attributes](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).
2. **Point Paseo at the worktree directory:** Set it in **TPUI → Settings → Git → Worktrees → Worktree directory** or run:

```sh
tp config set worktrees-root /mnt/paseo-xfs/worktrees
```

Pass `--home` when targeting another Paseo home. `tp config get` and `tp config unset` work on the same key; relative paths resolve from `PASEO_HOME`, and a blank or unset value restores `<PASEO_HOME>/worktrees`.

3. **Optional: route `/tmp` and `~/.cache` to the same volume:** Copy any needed host caches first (see [Temporary filesystem](#temporary-filesystem)), then add a systemd user drop-in:

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-xfs

[Service]
BindPaths=/mnt/paseo-xfs/tmp:/tmp /mnt/paseo-xfs/cache:%h/.cache
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_CACHE_HOME=%h/.cache XDG_RUNTIME_DIR=%t
```

Keep `AssertPathIsMountPoint=` even if you only redirect worktrees so the service refuses to start against an unmounted directory, and keep your memory limits.

4. **Restart and verify:** Run `systemctl --user restart paseo.service`, create a managed workspace, and run `findmnt -T "$PWD"` and `findmnt -T /tmp` in an agent shell.

Keep existing worktrees accessible while in use. Git reflinks require source and destination on the same XFS mount; measure stock Git checkout cost before switching.

## Scripts and agents

On Linux, the optional [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md) lets agents discover
Blender and SolidCraft without starting a copy of each server in every session.

`tp` prints text in a terminal and JSON otherwise; `-o text` or `-o json` chooses. Results go to
stdout, progress, hints and errors to stderr. Non-interactive and JSON runs never prompt for input.
In a terminal, `tp migrate` offers to apply safe fixes unless `--dry-run` or `--yes` is passed.
Each kind of error has its own exit code. `tp schema` describes all commands, fields and codes in the format of
[clispec](https://clispec.dev) 0.2, with one difference taken from its 0.3 draft: text output gets
text errors, not JSON ones.

Run `make tp-check` to test a local `tp` build against a mock release server (covering redirects,
checksum mismatches, install, update, removal, and CLI output conventions).
