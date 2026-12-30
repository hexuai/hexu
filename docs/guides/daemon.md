# Native daemon and `tp`

Install and manage the experimental Porffor-compiled Paseo daemon (`paseo-tp`) with `tp` on Linux x64, macOS or Windows x64. It runs without Node.js. **If you already use Paseo, [check for conflicts](#migrate-from-paseo-or-paseo-bun) before starting it.** Both use `~/.paseo` and port `6767` by default.

[All documentation](../README.md) · [Quickstart](../../README.md#quickstart) · [TPUI guide](tpui.md)

| Task | In this guide |
| --- | --- |
| Set up | [Installation](#installation) · [Side-by-side trial](#side-by-side-trial) · [Bundled plugins](#bundled-plugins) · [Keep Paseo](#use-tpui-with-an-existing-paseo-or-paseo-bun-daemon) · [Migrate](#migrate-from-paseo-or-paseo-bun) |
| Run `tp` | [Commands](#commands) · [Diagnostics](#diagnostics) · [Updates and rollback](#updates-and-rollback) · [Scripts and agents](#scripts-and-agents) |
| Work remotely | [SSH](#connect-over-ssh-tp-ssh) · [Terminals and events](#scriptable-terminals-and-events) |
| Limit usage | [Memory and CPU](#memory-and-cpu-limits) · [Workspace containment](#per-workspace-containment) · [Automatic disk I/O](#automatic-disk-io-limits-on-linux) |
| Configure storage | [Temporary files and caches](#temporary-filesystem) · [Git executable](#git-executable) · [Workspace folders](#workspace-folders) · [Worktrees on XFS](#worktrees-on-xfs) |

## Installation

Choose a [side-by-side trial](#side-by-side-trial) if you already use Paseo. For a fresh home, use the steps for your platform.

- **Linux x64 and macOS.** Run the [quickstart installer](../../README.md#try-the-experimental-native-daemon). Add its bin directory to `PATH` if prompted. The script verifies the launcher against its `.sha256` file. The launcher verifies the release downloads.
- **Windows x64.** Download `tp-windows-x64.exe` and its `.sha256` from the newest [CLI release](https://github.com/maci0/turbopaseo/releases) with that asset. Compare the checksum with `Get-FileHash .\tp-windows-x64.exe -Algorithm SHA256` in PowerShell. Rename the executable to `tp.exe`, place it on `PATH` and run `tp install`. Add the installation’s `bin` directory to `PATH` for the command wrappers.

Run `tp start` on the fresh home. Check the listening address with [`tp status`](#diagnostics), then [connect TPUI](tpui.md#connect-to-a-daemon).

### Installed files

The prefix defaults to `~/.local`. Set `TP_PREFIX` before installation and keep it set for subsequent launcher commands if you change it.

| Component | Location |
| --- | --- |
| Daemon release | `<prefix>/opt/turbopaseo/paseo-<version>-porffor-<host>/` |
| CLI | `<prefix>/bin/paseo-tp` and, when available on fresh or migrated homes, `bin/paseo`. Windows uses `.cmd` wrappers. |
| Linux and Windows UI | `<prefix>/bin/tpui` and a `turbopaseo.desktop` entry on Linux, `<prefix>/bin/tpui.cmd` on Windows |
| macOS 13+ UI | `/Applications/TurboPaseo.app` or `~/Applications/TurboPaseo.app` if the system folder is unwritable |

On macOS, the script migrates an existing `TPUI.app` and looks for the newest release with macOS files. If no disk image is available, it reports the missing UI after installing the launcher and daemon. `tp update` updates an installed app and `tp remove` leaves it in place.

On Linux the launcher and daemon are static. They resolve `/etc/hosts` and DNS names only, without Avahi `.local` discovery. See [desktop requirements](tpui.md#install-or-build) for graphics and glibc. Install Git, coding tools and `clang` for [external server plugins](porffor-port.md#external-plugins-without-nodejs) separately.

To run the Linux daemon without the launcher, use `./paseo-tp-linux-x64 daemon start`. It unpacks beside older versions in `~/.local/share/paseo-tp` or `PASEO_TP_DIR`. Remove an old directory only after its daemon stops.

### Side-by-side trial

The launcher on `main` detects an existing Paseo home by its configuration, database, PID or socket files and the absence of TurboPaseo plugin markers. It skips creating a new `paseo` alias there. Installation leaves the existing command, daemon and service units in place. See [plugin handling](#bundled-plugins) for the explicit opt-in.

**The installer downloads a released launcher. Older launchers can write plugins to an existing home.** To try the native daemon alongside Paseo, use an unused prefix, home and loopback port. On Linux x64 or macOS, run these commands in a separate shell. Keep the trial bin directory off your usual `PATH`.

```sh
export TP_PREFIX="$HOME/.local/tp-trial"
export PASEO_HOME="$HOME/.paseo-trial"
export PASEO_LISTEN=127.0.0.1:6770
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
"$TP_PREFIX/bin/tp" start
"$TP_PREFIX/bin/tp" status
```

Verify that the running daemon listens on port 6770. [Connect TPUI](tpui.md#connect-to-a-daemon) to `ws://127.0.0.1:6770/ws`. The trial still uses the normal desktop app locations. When finished, run `"$TP_PREFIX/bin/tp" stop` in that shell and close it to discard the environment overrides.

## Bundled plugins

The [bundled plugins](../../plugins/) include Computer Use, aliases, cleanup, Daybreak, [Manager](tpui.md#manager), [Subscriptions](tpui.md#subscriptions), YOLO mode and [Sortie](../../plugins/sortie/README.md).

- **Fresh home.** `tp install` copies plugins into `<PASEO_HOME>/plugins/<id>/`, registers them as directory plugins in `config.json` and sets `pluginsEnabled` if unset. Sortie starts enabled only if its CLI is detected. Daybreak starts enabled only with an eligible hardware-key session.
- **Existing Paseo home.** Before migration, the current launcher skips plugin and configuration changes on install, daemon update and rollback. Apply the plugin step in [`tp migrate`](#migrate-from-paseo-or-paseo-bun) or explicitly run `tp plugins sync [--home <path>]` to register the plugins without switching daemons.
- **Updates.** The launcher refreshes directories marked `.turbopaseo-bundled` and preserves enablement choices. It tracks IDs in `<PASEO_HOME>/plugins/.turbopaseo-seeded.json` (mode `0600`). It skips user-installed plugins and previously seeded plugins whose directory or configuration entry you removed.

If Manager is missing when TPUI connects to a compatible local daemon, TPUI installs and enables it from `<PASEO_HOME>/plugins/.tpui/paseo-manager/` without a restart. TPUI sets `pluginsEnabled` only if unset and no other configured plugin would start. TPUI leaves disabled plugins off and remembers removals per daemon. Newer TPUI releases reload only their own unmodified Manager copies.

`tp plugins sync` leaves the running daemon unchanged. Run [`tp restart`](#commands) on a TurboPaseo daemon to load changes.

## Use `tpui` with an existing Paseo or Paseo Bun daemon

Leave Standard Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) running. [Install TPUI alone](tpui.md#install-or-build) and [connect](tpui.md#connect-to-a-daemon). Check [daemon compatibility](tpui.md#daemon-compatibility) before changing runtimes.

## Migrate from Paseo or Paseo Bun

Use the [setup wizard](tpui.md#setup-wizard) to switch locally or follow these steps with `tp` installed. Run them against your original Paseo home, outside any trial shell. **Switching interrupts running agents and active turns.**

1. Run `tp migrate --dry-run` to inspect conflicts without changing files. Review the target home, binary paths, service and planned backups.
2. Run `tp migrate` in a terminal to review and confirm fixes. The launcher backs up replaced user files with a `.pre-tp-migrate.bak` suffix and prints manual steps for package manager or administrator changes.
3. Switch using the method that owns the running daemon.
   - For a manual start, run `paseo daemon stop` or `paseo-bun daemon stop`, then `tp start`.
   - For a systemd user service, check the updated unit or vendor override in `~/.config/systemd/user/<unit>.d/zz-turbopaseo.conf`. Restart the matching unit, for example with `systemctl --user restart paseo.service`.
   - For a desktop-managed daemon, stop it in its owning app first. Migration skips automatic shutdown for this case.
4. Run `tp doctor`, `tp status` and `paseo-tp --version`. Confirm the expected executable and home, then open TPUI and check your workspaces and agents.

To switch back, stop the native daemon through its launcher or service. Restore the prior service configuration and any backed-up launchers you need. Reload systemd after unit changes. Restart the previous daemon on the original home.

For a manually managed systemd user unit, the following override assumes the default paths and zsh. Run `systemctl --user daemon-reload` after editing, then restart the unit and repeat the verification above.

```ini
[Service]
ExecStart=
ExecStart=/bin/zsh -ilc "exec %h/.local/bin/paseo-tp daemon run --home %h/.paseo"
```

### Migration options

The audit checks these sources of conflicts.

- System packages, global installs and version manager shims, including Homebrew, Nix, Flatpak, Scoop and Chocolatey
- `PATH` order, symlinks, shell files and old paths in agent configuration or crontab
- User and vendor systemd units, lingering, mount assertions, LaunchAgents, Windows Startup and Scheduled Tasks, and XDG autostart
- Stale sockets, orphan processes, home and database ownership, worktree paths, unpacked releases, prerequisites and plugin conflicts

| Option | Effect |
| --- | --- |
| `--dry-run` | Inspect only, without prompts. |
| `--fix` or `--apply` | Apply user-owned fixes. In JSON or non-interactive mode this enables changes without prompting. |
| `--yes` or `-y` | Skip confirmation for requested fixes. |
| `--install-service` | With fixes enabled, create and enable `paseo.service` on Linux when no Paseo user unit exists. The unit goes in `$XDG_CONFIG_HOME/systemd/user` (default `~/.config/systemd/user`). |
| `--include-daemon` | Allow a daemon switch or service restart. For unattended use, `tp migrate --fix --include-daemon --yes` also confirms the interruption. |

A new systemd unit runs the selected launcher with the chosen daemon home. Its `PATH` starts with the installation’s `bin` directory and includes absolute directories from the user manager and standard system paths. Migration enables the unit without starting it unless you also request and confirm a daemon switch. On macOS, migration can update an existing user LaunchAgent. Windows Startup entries and Scheduled Tasks are inspection only.

## Commands

Use `tp help <command>` for options or `tp schema <command>` for a machine-readable command description. The lifecycle, diagnostics, migration, configuration, update, SSH, terminal, event stream and plugin sync commands accept `--home <path>` for the daemon home (default `PASEO_HOME` or `~/.paseo`).

| Command | Effect |
| --- | --- |
| `tp start` | Start the daemon with the saved [limits](#memory-and-cpu-limits). |
| `tp reload` | Replace the worker on the active release. Keep the supervisor, limits, active turns and terminals. |
| `tp restart` | Replace the supervisor and worker and apply saved limits. See [restart behavior](#memory-and-cpu-limits) before restarting. |
| `tp stop` | Stop the daemon, agents and terminals. |
| `tp config` or `tp config list` | List settings. Use `tp config get <name>`, `tp config set <name> <value>` or `tp config unset <name>` to inspect, change or reset one. |
| [`tp migrate`](#migrate-from-paseo-or-paseo-bun) | Inspect conflicts and choose which fixes to apply. |
| [`tp plugins sync`](#bundled-plugins) | Refresh bundled plugins. |
| [`tp pair`](#pair-another-device) | Show a pairing QR code and link for the selected daemon. |
| [`tp ssh <host>`](#connect-over-ssh-tp-ssh) | Connect to a remote daemon via `~/.ssh/config` without manual relay pairing. Use `tp ssh --list` to list configured aliases. |
| [`tp term`](#scriptable-terminals-and-events) | Run, wait for, capture, send keys to, interactively attach to, or reap daemon-managed terminals. |
| [`tp events`](#scriptable-terminals-and-events) | Stream live read-only daemon, agent, workspace and terminal events as timestamped text or NDJSON. |

`tp config list --json` returns the settings in `items`. Its `path` identifies the launcher file shared across homes for [limits](#memory-and-cpu-limits) and [mounts](#temporary-filesystem). The selected home’s `config.json` holds [workspace containment](#per-workspace-containment), [ugit](#git-executable) and the [worktree directory](#workspace-folders).

**Check the target before using `--force`.** It allows `stop`, `reload` and `restart` to act on a daemon from another installation.

### Diagnostics

Start with `tp status`. If the daemon is unhealthy, check the installation and follow its log.

- `tp status [--json]` reports the release, executable, home, user service, uptime, start time, RSS, swap, CPU, providers and relay. Linux adds threads, file descriptors and cgroup v2 usage and limits. The read-only `/api/health` probe times out after 250 ms. A running daemon can be healthy, unresponsive or not ready.
- If the executable identifies **Standard Paseo**, text output warns about [unavailable features](tpui.md#daemon-compatibility). Use `tp status -o text` to see the warning in a pipeline.
- `tp doctor` checks the installation, launchers and daemon target. If another installation owns the daemon, compare its running executable with the release directory under the reported prefix. **Switching installations can interrupt work.** Stop the old daemon through its own launcher or service when convenient. Run `tp start` from the intended installation with the same home. Run `tp doctor` again to verify the executable.
- Doctor reports [outdated local skills](tpui.md#skills) in `issues` when the release provides matching files or checksums. It also lists missing [Computer Use prerequisites](../../plugins/cua-driver/README.md#set-up-the-daemon-host) without failing the check.
- `tp logs` shows 100 lines by default. Use `tp logs -n 50 -f` to follow from the last 50 lines. The long forms are `--lines` and `--follow`.

### Scriptable terminals and events

Use `tp term` to drive persistent shells and `tp events` to watch activity. Both use `--host <url>` or `PASEO_HOST` for a WebSocket URL, `host:port` or Unix socket path. Without either, they look up the local daemon in the selected home. Set `PASEO_PASSWORD` when required.

From a local project directory, start a shell and send a command. Use its ID, unique ID prefix or label for subsequent operations.

```sh
tp term run --label review
tp term send review 'git status --short' Enter
tp term capture review --lines 20
tp term attach review
```

Press `Ctrl+]` to detach and leave the shell running. For a single command, use `tp term run --label checks -- bun test` and `tp term wait checks` in a Bun project. Local labels and exit metadata live in `<PASEO_HOME>/tp-term-state.json` (mode `0600`).

| Command | Effect |
| --- | --- |
| `tp term list [--workspace <id>] [--json]` | List active terminals with ID, label, status, exit code, cwd and workspace. |
| `tp term run [--label <name>] [--cwd <dir>] [--workspace <id>] [--] [cmd...]` | Run a command or open the default shell. Without a workspace ID, open the project for the chosen directory (current directory locally, `.` remotely). |
| `tp term wait <id-or-label> [--timeout <sec>]` | Block until the terminal finishes and exit with its exit code. |
| `tp term capture <id-or-label> [--lines <N>] [--raw]` | Capture the screen and scrollback. Use `-n` or `--lines` for trailing lines and `--raw` to preserve ANSI escapes. |
| `tp term send <id-or-label> <text...> [--literal]` | Send keystrokes or text input (expands standalone tokens such as `Enter`, `Tab`, `C-c` unless `--literal`). |
| `tp term attach <id-or-label>` | Attach interactively with raw TTY pass-through, live resize forwarding, `Ctrl-]` detach, and automatic reconnect across transient disconnects or daemon restarts. |
| `tp term kill <id-or-label>` / `tp term kill --orphans [--dry-run] [--workspace <id>]` | Stop one terminal, or list/reap orphaned detached terminal sessions while preserving workspace scripts and live attached clients. |
| `tp events [--type <filter>] [--agent <id>] [--workspace <id>] [--json]` | Connect read-only to the daemon WebSocket and stream live daemon, agent, workspace and terminal events as timestamped lines or NDJSON until `SIGINT`, `SIGTERM`, or stdout closes. |

Combine categories, event names and glob patterns in a comma-separated `--type` filter. For example, `tp events --type agent,terminal --json` emits one JSON object per line. Add `--agent` with an ID or prefix, or `--workspace` with a workspace ID to narrow the stream.

### Updates and rollback

Run `tp update --check` to preview the [three release tracks](../releases/releases.md#release-tracks). The launcher (`tp-v*`), UI (`tpui-v*`) and daemon (`v*-tp-*`) update independently. Only the daemon sets GitHub’s `/releases/latest`. Use `tp update --check --json` for a machine-readable report. Each check request has a four-second timeout. Check `tp help update` for the options your installed launcher supports. Installed files can change while the daemon keeps using its old release.

| Command | Effect |
| --- | --- |
| `tp install [local-build]` | Install the latest release or a local build such as `dist/paseo-tp-linux-x64` with its adjacent `.sha256` file. |
| `tp update` or `tp upgrade` | Update the launcher first, then the daemon and UI. Add `--apply` to switch a running local daemon from this installation when the daemon or bundled plugins change. This can [interrupt active turns](#memory-and-cpu-limits). |
| `tp update --only-ui` | Update just TPUI (aliases `--only ui` and `--only tpui`). On macOS this can install the app from `tpui-macos.dmg`. |
| `tp update --only-daemon` | Update the daemon and eligible bundled plugins (aliases `--only daemon` and `--only paseo-tp`). |
| `tp update --only-tp` | Update just the launcher (alias `--only tp`). It checks the SHA-256 checksum and runs the staged CLI with `--version` before replacing the installed file. |
| `tp releases` | List retained releases, the active release and the rollback target. |
| `tp rollback [tag]` | Select the previous or named release. Run `tp restart` to switch the daemon. |
| `tp prune --dry-run` | Preview old releases eligible for deletion. On Linux, `tp prune` removes them. |
| `tp remove` | Remove the installed release and links. Stop the daemon first. The launcher, its settings and `~/.paseo` stay in place. |

After installation or an update without `--apply`, use [`tp restart`](#commands) to switch the entire daemon. Use `tp reload` to replace only the worker. Verify with `tp status`. On `tp` v0.22.4-13 or earlier, run `tp update` twice because the first run updates the launcher.

Both installation and update accept `--appimage` on Linux x64. The installer verifies the SHA-256 of `transcribe.cpp` (Vulkan and CPU on Linux and Windows, Metal on Apple Silicon, CPU on Intel Macs). See `transcribe.json` for the version.

The launcher warns about an existing foreign `bin/paseo` and leaves it alone. Use `paseo-tp` in that case. It refuses to replace a foreign `bin/paseo-tp`. Both command names survive rollback.

## Pair another device

**Anyone with the QR code or link can access the daemon.** Keep terminal output, screenshots and copied links private.

1. Run `tp pair` on the daemon host. Use `--home <path>` for another local home or `--host <endpoint>` for a running daemon.
2. If relay pairing is off, add `--relay` only if you want to enable it.
3. Scan the QR code in Paseo on the other device. If the terminal is too narrow, widen it and rerun the command or use the pairing link.

`tp pair` forwards to `paseo-tp pair`. Redirected output defaults to JSON. A local offline offer works once the daemon starts.

## Connect over SSH (`tp ssh`)

Use your SSH client to connect without relay pairing. It handles `User`, `Port`, `IdentityFile`, `ProxyJump` and the SSH agent.

1. Run `tp ssh --list` to see concrete aliases in `~/.ssh/config` and included files. The list omits wildcards and negated patterns. Pass `--config <path>` or set `TP_SSH_CONFIG` for another file.
2. Run `tp ssh <host>` with an alias or `user@host`. If the remote daemon is missing or stopped, review the remote installation first. **`tp ssh <host> --bootstrap` can install software and start a daemon on that host.**
3. Check the local address in the output. The launcher opens or reuses a persistent loopback tunnel and records it in `<PASEO_HOME>/hosts.json`. In an interactive terminal it opens the installed TPUI at `ws://127.0.0.1:<port>/ws` when available. Use `--no-open` to skip that step.

The local port is stable per host in the range 16767 to 17766. Override it with `--port <port>`. Use `--remote-port <port>` to override the detected destination port. Non-interactive and `--json` runs use SSH batch mode, so set up authentication first.

## Memory and CPU limits

On Linux, `tp start` applies launcher limits to the daemon and its descendants. Change a value with `tp config set <name> <value>` and restore the default with `tp config unset <name>`. Settings live in `$XDG_CONFIG_HOME/turbopaseo/config.json` or `~/.config/turbopaseo/config.json`. Apply changes with `tp restart` and verify them with `tp status`.

Sizes use binary units `K`, `M`, `G` or `T` and may include a decimal fraction. Percentages are whole numbers from `1%` to `100%`. Memory and swap percentages refer to installed RAM. The same formats apply to [workspace limits](#per-workspace-containment).

| Setting | Default | Accepted values |
| --- | --- | --- |
| `memory` | `80%` of RAM | Size such as `16G` or percentage, minimum `256M`, or `none` |
| `cpu` | `95%` of all cores | Percentage, number of cores such as `2.5` (minimum `0.1`), or `none` |
| `swap` | `none` (unlimited) | Size, percentage, `0` for no swap, or `none` |
| `tasks` | `none` (unlimited) | Process and thread count of at least 100 or `none` |
| `sandbox` | `auto` | `systemd`, `cgroup`, `ulimit`, `auto` or `none` |

With `auto`, the launcher tries a transient systemd scope, writable cgroup v2 and then `ulimit`. The first two enforce group limits. Exceeding the memory cap can kill a process, while CPU throttling affects the entire group. `ulimit` limits memory per process only. `none` disables launcher limits.

TPUI’s **Resources** page can change a local CPU limit live. It saves the value for daemons started by `tp`. A separately managed systemd service uses its own limits.

`tp restart` keeps state, history, queues and terminals. Existing terminals retain their old limits. Clients reconnect. On Linux and macOS, daemons that support `--keep-agents` also preserve active agent processes. On Windows and older daemons, active turns can be interrupted. Eligible sessions resume if `agents.resumeOnStartup` is on.

`paseo-tp daemon start` has no limits (`daemon restart` keeps `tp start`'s). Without `loginctl enable-linger`, systemd stops the daemon at logout; `tp start` does not run at boot.

## Per-workspace containment

Workspace containment covers agents, MCP stdio servers, terminals and scripts. It is off by default. Enable it with `tp config set workspace-sandbox auto`. The daemon reloads `daemon.workspaceSandbox` from `<PASEO_HOME>/config.json` as you make changes.

Each cap defaults to `none`. Use `tp config unset workspace-sandbox` to disable containment.

| Setting | Accepted values |
| --- | --- |
| `workspace-memory` | Size or percentage of RAM, minimum `16M` |
| `workspace-swap` | Size, percentage of RAM or `0` to disable swap |
| `workspace-cpu` | At least `0.1` cores or a percentage of all cores |
| `workspace-tasks` | Integer from 16 to 4,294,967,295 |

Choose a backend with `tp config set workspace-sandbox <mode>`.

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

On Linux, each mount defaults to `none`, which keeps the host folder. Choose `tmpfs` for RAM or an absolute path to a writable directory for a bind mount.
- `/tmp` (`tmp-mount`; `TMPDIR`, `TMP`, `TEMP`): temp files, sockets, build scratch
- `/var/tmp` (`var-tmp-mount`; no env): persistent temp
- `~/.scratch` (`scratch-mount`; no env): agent scratch
- `~/.cache` (`cache-mount`; `XDG_CACHE_HOME`): `uv`, `pip`, `go-build`, `zig`, `ccache`, `sccache`, `pnpm`, `yarn`, Playwright, HuggingFace, clones
- `~/.npm` (`npm-mount`; `npm_config_cache`): `npm`/`npx` cache/logs

Keep `PASEO_HOME` and repos outside replaced folders; prefer disk mounts for `~/.cache`/`~/.npm` (copy needed caches first; `tmpfs` clears per daemon and uses RAM). Outside processes keep host folders. **Resources → Scratch files** views daemon's `/tmp`, `/var/tmp`, `~/.scratch`, `~/.cache`.

### Daemon started by `tp`

Install `bwrap` and enable unprivileged user namespaces. Use a short, writable `XDG_RUNTIME_DIR` outside replaced folders. A `tmpfs` counts against the daemon memory limit.

For example, run `tp config set tmp-mount tmpfs` or `tp config set cache-mount /mnt/paseo-xfs/cache`. Use `tp config unset <key>` to restore a host folder. **Stopping closes agents and terminals.** When ready, run `tp stop && tp start` to apply changes to the daemon and terminal workers.

### Existing systemd user service

Needs user-writable mounts + unprivileged user namespaces ([systemd.exec](https://man7.org/linux/man-pages/man5/systemd.exec.5.html)). Run `systemctl --user edit paseo.service` and use either option:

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

Set the parent directory for new managed worktrees in **Settings → Git → Worktrees → Worktree directory** or with `tp config set worktrees-root <path>`. Relative paths start at the daemon home. Leave the field blank or set `worktrees-root` to `auto` (the default) to use `<PASEO_HOME>/worktrees`. Restart the daemon to apply the change.

## Worktrees on XFS

`worktrees.root` parents **New worktree** checkouts (existing worktrees and direct `git worktree add` keep paths). On Btrfs, fixed-size XFS caps disk use and isolates metadata churn:

1. Mount fixed-size XFS at `/mnt/paseo-xfs` (outside existing worktree/temp paths) with writable `worktrees`, `tmp`, `cache` (`df -h /mnt/paseo-xfs`). Loopback: for disposable Btrfs scratch, optionally run `chattr +C` before allocating (disables checksums/compression), preallocate full size, format `mkfs.xfs -m reflink=1`, persist `loop` mount before Paseo starts ([mkfs.xfs](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [mount loop](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs attrs](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).
2. Set the [worktree directory](#workspace-folders) with `tp config set worktrees-root /mnt/paseo-xfs/worktrees`.
3. Optional `/tmp` + `~/.cache`: copy host caches first, then add the disk drop-in above with only its `tmp` and `cache` binds and variables (`AssertPathIsMountPoint=/mnt/paseo-xfs` even for worktrees alone; keep memory limits).
4. `systemctl --user restart paseo.service`, create managed workspace, verify `findmnt -T "$PWD"` and `findmnt -T /tmp`.

Keep worktrees accessible while active; Git reflinks require same XFS mount (benchmark stock Git first).

## Scripts and agents

By default, `tp` prints text in a terminal and JSON elsewhere. Use `-o` or `--output` with `auto`, `text` or `json`. The `--json` flag selects JSON. Use `-q` or `--quiet` to suppress progress and hints. Check the launcher with `tp --version` and list commands with `tp --help` or `tp -h`. Results go to stdout. Progress, hints and errors go to stderr.

Non-interactive and JSON runs never prompt. Review [migration options](#migration-options) before automating changes.

The CLI uses distinct exit codes. `tp schema` follows [clispec](https://clispec.dev) 0.2 and text errors follow the 0.3 draft. Run `make tp-check` to test redirects, checksum mismatches, installation, updates, removal and CLI output against a mock release server.

For Blender and SolidCraft on Linux, see the [on-demand MCP proxy](../../scripts/mcp-on-demand/README.md).
