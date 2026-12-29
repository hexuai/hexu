# turbopaseo

![turbopaseo](docs/logo.png)

A native [Paseo](https://github.com/getpaseo/paseo) v0.23.0 port using Porffor.

The Porffor daemon started by `tp start` is experimental. You can run [tpui](#tpui)
with regular Paseo or Paseo Bun.

The `paseo` submodule tracks `maci0/paseo` (`0.23.0-tp`), which carries the guarded Porffor runtime paths. Builds apply patches from `patches/porffor/` (compiler) and `patches/porffor-node-modules/` (dependencies). Native binaries go to `builds/` (Paseo to `builds/porffor/`) and release files to `dist/`.

## Quickstart

Install `tp`, native `paseo`, and (on Linux x64) `tpui`:

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows, download `tp-windows-x64.exe` from the
[latest release](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run
`tp install`.

The script installs `tp`, which installs the latest
[release](https://github.com/maci0/turbopaseo/releases). Both verify each file against its
`.sha256` asset. Under `~/.local` (override with `TP_PREFIX`), `tp` places the release in
`opt/turbopaseo/paseo-<version>-porffor-<host>/` and links `bin/paseo`. On Linux x64 it also
installs [tpui](#tpui), links it as `bin/tpui` and adds it to the desktop's menu.

A release has one file for each program:

| File | Contents | Needs on Linux |
|---|---|---|
| `tp-<host>` | the installer | nothing, it is static |
| `paseo-tp-<host>` | the daemon and the `paseo` command | nothing, its programs are static |
| `tpui-linux-x64` | the desktop client | glibc 2.28 or newer and the graphics driver, which works only with the system's C library |

`paseo-tp` also runs without `tp`: `./paseo-tp-linux-x64 daemon start`. On its first start it
unpacks its programs to `~/.local/share/paseo-tp`, or the folder in `PASEO_TP_DIR`. A new version
unpacks beside the old one, whose folder you can delete once no daemon runs from it. Git and the
agents you use have to be installed, and `clang` for [plugins with server code](docs/porffor-port.md#external-plugins-without-nodejs).

The static programs find hosts only in `/etc/hosts` and DNS. A `.local` name that Avahi resolves
for other programs does not work in them.

### Use `tpui` with an existing Paseo or Paseo Bun daemon

Keep your current Node Paseo or [Paseo Bun](https://github.com/maci0/paseo-bun) daemon running and
use only `tpui`. If `~/.local/bin/paseo` already belongs to another installation, install into a
separate prefix (`TP_PREFIX`) so `tp` leaves your existing `paseo` link untouched:

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | \
  TP_PREFIX="$HOME/.local/turbopaseo" sh

# Connect tpui to your existing daemon on port 6767:
"$HOME/.local/turbopaseo/bin/tpui" --url ws://127.0.0.1:6767/ws
```

If `~/.local/bin/paseo` was not already taken, the default `install.sh` puts `tpui` on your `PATH`;
run `tpui` directly (or pass `--url ws://<host>:<port>/ws` for another host or port).

Without `tp`, download `tpui-linux-x64` from the
[latest release](https://github.com/maci0/turbopaseo/releases/latest), make it executable and run it.

### Migrate fully from Paseo or Paseo Bun

TurboPaseo shares `~/.paseo` and port `6767`, importing agents and workspaces on startup.

1. **Install or update:** `curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh` (or `tp update`). If `~/.local/bin/paseo` belongs to another install (e.g., `/usr/bin/paseo-bun`), install with `TP_PREFIX="$HOME/.local/turbopaseo"` and switch the link when ready: `ln -sfn "$HOME/.local/turbopaseo/bin/paseo" "$HOME/.local/bin/paseo"`.
2. **Switch the daemon:**
   - **Manual:** `paseo daemon stop` (or `paseo-bun daemon stop`), then `tp start`.
   - **Existing systemd user service (`paseo.service`):** point `ExecStart` at `~/.local/bin/paseo` (or `%h/.local/turbopaseo/bin/paseo`), then run `systemctl --user daemon-reload && systemctl --user restart paseo.service`:
     ```ini
     [Service]
     ExecStart=
     ExecStart=/bin/zsh -ilc "exec %h/.local/bin/paseo daemon run --home %h/.paseo"
     ```
3. **Verify:** `tp doctor && tp status && paseo --version`.

The [setup wizard](#setup-wizard) of `tpui` does step 2 for you once `tp` is installed.

Test side by side first with `tp start --home ~/.paseo-native`. To roll back, stop the native daemon (`tp stop` or revert `ExecStart`), restore your previous `paseo` link, and restart it on `~/.paseo`.

### Commands

```
tp status        # installed release, link target, daemon and its limits
tp update        # update tp and Paseo to the latest release; also tp upgrade
tp start         # start the daemon within limits; also tp stop, tp restart
tp config        # show the limits; change one with tp config set
tp install dist/paseo-tp-linux-x64   # a local build
tp remove        # delete the release and its links; ~/.paseo and tp stay
tp doctor        # check the install, launchers and daemon target
tp logs -n 50 -f # follow the daemon log after showing its last 50 lines
tp releases      # list the active release and rollback target
tp rollback      # switch to the previous release, or pass a tag from tp releases
tp prune --dry-run # preview cleanup; omit --dry-run to delete eligible releases on Linux
```

`tp doctor`, `tp logs` and the lifecycle commands accept `--home`. They default to `PASEO_HOME` or `~/.paseo`. `tp stop` and `tp restart` require `--force` when they detect a daemon from another installation.

`tp` refuses to replace a `bin/paseo` that is not its own symlink, such as an npm-installed Paseo. With a `tp` of v0.22.4-13 or older, run `tp update` twice: the first run updates only `tp`. Use `tp restart` after `tp update`, `tp install`, or `tp rollback` to switch a running daemon to the selected release. Updates retain old release files so running daemons can still load their assets. The native daemon uses `~/.paseo` and port 6767 like Node Paseo, so stop a Node daemon first or pass `--home` to another directory. Tested against a local stand-in for GitHub releases: download through a redirect, checksum mismatch, install, update and remove. A package installed this way runs `daemon config set`, `daemon start`, `status`, `ls`, `provider ls` and `daemon stop` with the repo hidden.

### Memory and CPU limits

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

`none` sets no limits. macOS and Windows have no limits. `paseo daemon start` sets none itself,
while `paseo daemon restart` keeps those of `tp start`. Without
`loginctl enable-linger`, systemd stops the daemon at logout. `tp start` does not start it at boot.

### Temporary filesystem

On Linux, Paseo and its subprocesses can use a separate `/tmp`, `/var/tmp` and `~/.cache` to avoid
Btrfs metadata churn: a RAM-backed tmpfs, or a writable directory on a mounted filesystem, such as a
loopback-mounted ext4 volume. Keep `PASEO_HOME` and projects outside the replaced folders.

Agents keep clones, build output and notes in `~/.cache`, often more than in `/tmp`. Use a directory
for it: a tmpfs starts empty with each start of the daemon, and holds the caches of `uv`, Playwright
and compilers in memory. The replacement hides the host's `~/.cache` from agents, so first copy the
folders they still need. Programs outside the daemon keep using the host's.

On the same computer, **Resources → Scratch files** in TPUI lists these folders as the daemon sees them.

#### Existing systemd user service

Run `systemctl --user edit paseo.service` with your unit's name. For a tmpfs, add:

```ini
[Service]
TemporaryFileSystem=/tmp:mode=1777
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

For an existing loopback mount at `/mnt/paseo-tmp`, use this drop-in instead:

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-tmp

[Service]
BindPaths=/mnt/paseo-tmp:/tmp
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_RUNTIME_DIR=%t
```

The mount must be writable by your user. `AssertPathIsMountPoint=` prevents startup if the backing filesystem is missing. The user service needs kernel support for unprivileged user namespaces. The [systemd execution environment reference](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html) describes both mount directives.

Restart with `systemctl --user restart paseo.service`, which closes the unit's running terminals. Then run `findmnt -T /tmp` from an agent shell to verify the backing filesystem.

For `~/.cache`, add `BindPaths=/mnt/paseo-cache:%h/.cache` and `Environment=XDG_CACHE_HOME=%h/.cache`.
For `/var/tmp`, add `BindPaths=/mnt/paseo-var-tmp:/var/tmp`.

#### Daemon started by tp

```sh
tp config set tmp-mount tmpfs
# Or use an existing mount:
tp config set tmp-mount /mnt/paseo-tmp
# Also, if wanted:
tp config set cache-mount /mnt/paseo-cache     # ~/.cache
tp config set var-tmp-mount /mnt/paseo-var-tmp # /var/tmp
tp stop
tp start
```

Each override requires Bubblewrap, support for user namespaces, and a short, writable `XDG_RUNTIME_DIR` outside the replaced folder for local IPC.
Tmpfs uses memory from the daemon's cgroup budget. After changing a setting, use a full stop and start so that terminal workers also get the new mount. This closes running terminals. `tp config unset tmp-mount` restores the host `/tmp` on the next full start; the other two work the same way.

### Git executable

Use **Settings → Git → Use ugit** in TPUI, or set the same Paseo option with
`tp config set ugit true` or `tp config set ugit false`. Use `tp config unset ugit` to restore
the daemon default. Pass `--home` when the service uses a separate Paseo home.

### Workspace folders

A workspace runs agents and terminals together. In a managed workspace, Paseo creates the working
directory and tracks it as the workspace's own. The folder choice in TPUI sets where the work happens.

| Choice | Where the work happens |
|---|---|
| **New worktree** | Select a Git project and choose **New worktree** in the folder menu. Paseo creates a managed Git worktree, a separate checkout of that repository, and starts the workspace's agents there. |
| **Project folder** | Agents work directly in the existing project directory, so edits appear in that checkout. |
| **No project** | Paseo creates a standalone managed folder under `<PASEO_HOME>/workspaces`, without a Git checkout. |

### Worktrees on XFS

`worktrees.root` sets the parent directory for **New worktree** checkouts (existing worktrees stay in place; direct `git worktree add` uses its own destination). On Btrfs hosts with heavy worktree churn, mount a fixed-size XFS volume or loopback image at `/mnt/paseo-xfs` outside worktree/temp dirs, create writable `worktrees`, `tmp`, and `cache` dirs, and monitor with `df -h /mnt/paseo-xfs` (fixed size caps disk use). For a loopback image: allocate final size (optional `chattr +C` on Btrfs before allocation for disposable scratch, disabling checksums/compression), format with `mkfs.xfs -m reflink=1`, and mount persistently with `loop` before starting Paseo ([XFS formatting](https://man7.org/linux/man-pages/man8/mkfs.xfs.8.html) · [Loop mounts](https://man7.org/linux/man-pages/man8/mount.8.html#LOOP-DEVICE_SUPPORT) · [Btrfs file attributes](https://btrfs.readthedocs.io/en/latest/ch-file-attributes.html)).

Configure via **TPUI → Settings → Git → Worktrees → Worktree directory** or `tp config set worktrees-root /mnt/paseo-xfs/worktrees` (pass `--home` for another Paseo home; supports `config get`/`unset`; relative paths resolve from `PASEO_HOME`; blank/unset restores `<PASEO_HOME>/worktrees`).

To route `/tmp` and `~/.cache` to the same volume (copy needed host caches first; see [Temporary filesystem](#temporary-filesystem)), add a systemd user drop-in:

```ini
[Unit]
AssertPathIsMountPoint=/mnt/paseo-xfs

[Service]
BindPaths=/mnt/paseo-xfs/tmp:/tmp /mnt/paseo-xfs/cache:%h/.cache
Environment=TMPDIR=/tmp TMP=/tmp TEMP=/tmp XDG_CACHE_HOME=%h/.cache XDG_RUNTIME_DIR=%t
```

Keep `AssertPathIsMountPoint=` even if only redirecting worktrees (prevents starting against an unmounted dir) and keep memory limits. Restart (`systemctl --user restart paseo.service`), create a managed workspace, and verify with `findmnt -T "$PWD"` and `findmnt -T /tmp` in an agent shell. Keep existing worktrees accessible while in use. Git reflinks require source and destination on the same XFS mount; measure stock Git checkout cost before switching.

### Scripts and agents

`tp` prints text in a terminal and JSON otherwise; `-o text` or `-o json` chooses. Results go to
stdout, progress, hints and errors to stderr. `tp` never asks questions, and each kind of error has
its own exit code. `tp schema` describes all commands, fields and codes in the format of
[clispec](https://clispec.dev) 0.2, with one difference taken from its 0.3 draft: text output gets
text errors, not JSON ones. `make tp-check` tests a build.

## tpui

`tpui` is a native desktop client for Paseo, in development. `tp` installs it on Linux x64. It
needs Vulkan or OpenGL, and Wayland or X11. To build the client standalone, run `make tpui` with
Rust 1.98 and Zig 0.17 or newer. The source is in [native/tpui](native/tpui) and the binary is at
`builds/tpui/tpui`. `make tpui TPUI_PGO=1` takes two builds and makes a
[faster one](docs/performance.md#profile-guided-build).

[Releases](https://github.com/maci0/turbopaseo/releases) also have the client alone, without a daemon:

- `tpui-linux-x64.AppImage` needs glibc 2.28 or newer. Make it executable and start it.
- `tpui-linux-x64.flatpak` installs with `flatpak install --user <file>` and starts with
  `flatpak run io.github.maci0.tpui`. [What differs](native/tpui/linux/README.md#flatpak) in it.
- `tpui-macos.dmg` is for Apple silicon and Intel with macOS 13 or newer. The app is not
  notarized: after the first start fails, allow it in **System Settings → Privacy & Security**.
- `tpui-windows-x64.exe` is for 64-bit Windows 10 or newer and needs no installation. It is not
  signed: if Windows holds back the first start, choose **More info → Run anyway**. Keep it in a
  folder that you may write to, not in `Program Files`, or it cannot update itself.

These four, and a `tpui-linux-x64` that you downloaded yourself, update themselves. They ask GitHub
for a newer release 10 seconds after they start and then every 6 hours, compare the download with its
SHA-256 sum, install it and restart once you pause. **Settings → Updates** turns off each step. What
`tp` installed waits for `tp update`, and a build of your own never replaces itself.

Unless your daemon is already running, start one of these:

- Regular [Paseo](https://github.com/getpaseo/paseo): `paseo daemon start`
- [Paseo Bun](https://github.com/maci0/paseo-bun) (archived): `paseo-bun daemon start`

Launch the client to connect to the local daemon on port 6767:

```sh
./builds/tpui/tpui --url ws://127.0.0.1:6767/ws
```

Use `tpui` in place of `./builds/tpui/tpui` if the binary is on your PATH. For a daemon on
another host or port, pass its WebSocket URL to `--url`. `tpui` keeps the tabs, tab groups and splits
of each daemon and shows them again when you switch back.

#### Setup wizard

The wizard shows on the first start and behind **Settings → Setup wizard**. While you choose a theme,
spacing, sidebar and alerts, a small window beside the options shows what they change. **Enable
dictation** picks the speech model for your language and computer and downloads it. **Show advanced
settings** has the provider, model and device.

If this computer has data of Paseo, the wizard compares its daemon with TurboPaseo's and lets you
choose. It stops one daemon and starts the other after you confirm, and both use the same `~/.paseo`:

- A systemd user service keeps its name. The wizard writes `zz-turbopaseo.conf` to
  `~/.config/systemd/user/<service>.d/` and restarts the service. If TurboPaseo does not answer
  within 45 seconds, it removes the file and restarts the earlier daemon. **Go back** does the same
  later.
- Without a service, it runs `tp restart --force`.

It installs nothing, and shows the command for what is missing.

#### Tabs and terminals

The **+** menu of the workspace tab bar opens a libghostty-vt terminal or an embedded browser tab.
Terminals are shared with other Paseo clients on the same daemon, such as the mobile app: each one
shows the same tabs and shells, and a shell takes the size and colours of the client that was used
last. This works with a stock Paseo 0.23.0 daemon as well.

Agents can use the same tabs through Paseo's own tools, also with a stock daemon: `browser_*` to read
and click pages with the frames in them, and `capture_terminal` and `send_terminal_keys` for terminals.
Browser tools are off until you turn them on in the daemon's settings or on an empty browser tab. A page
that an agent opens with a click becomes a tab in the background.

A page can ask you something with `confirm` or `prompt` after you click or type in it. While an agent
operates the tab, such questions are answered with no and reported to the agent.

Code and terminals use JetBrains Mono, which is built in. **Settings → Text and layout** offers every
monospaced font installed on the computer instead, and has a text size for terminals. Lines, blocks and
prompt arrows are drawn to the pixel, so they join in every font. Text that would be hard to read on its
own background colour turns light or dark.

Press **Ctrl+`** to slide the workspace's Quick Terminal down over the page and again to slide it back up.
The backtick key alone does the same while neither a text field nor a terminal has the focus. Its shell keeps
running until `exit`. It is dark and slightly see-through in every theme. Each workspace can have one
Quick Terminal. If **Settings → Plugins** turns it off, its shell shows as a tab.
The screenshots show demo data.

In **Settings → Skills**, use **Install TPUI skills** to install these skills on your computer, or
**Install Paseo skills** to install the selected Paseo skills on the connected daemon:

- [tpui-tabbar](native/tpui/skills/tpui-tabbar/SKILL.md) organizes the open tabs in groups.
- [tpui-plugin](native/tpui/skills/tpui-plugin/SKILL.md) makes the UI of Paseo plugins work in TPUI. It
  needs Bun, Node.js and a checkout of this repository.
- [paseo-tidy](native/tpui/skills/paseo-tidy/SKILL.md) gives projects, workspaces and agents on all
  online hosts clear names, and adds missing project icons. It needs Bun.
- [tpui-bug-triage](native/tpui/skills/tpui-bug-triage/SKILL.md) finds the cause of a TPUI bug, and
  [tpui-bug-fix](native/tpui/skills/tpui-bug-fix/SKILL.md) fixes it. **Bug reports** gives both to its agents.

On Linux and macOS, you can also install the TPUI skills with
`tpui tabbar install-skill "$HOME/.agents/skills"`. Reload your agent's skills after installation.

[TPUI mobile](native/tpui/mobile/) shares the Rust protocol with native iOS and Android clients.
The [macOS app](native/tpui/macos/) links the desktop client into a Swift AppKit shell.

![A conversation with its tool calls, tasks and background work](docs/tpui-chat.png)

**Inbox** lists agents waiting for input, failures, rate limits and unread results. Its count
excludes finished work. When only unread results remain, **Finished** shows their count.
**Working** lists running agents. Expand **Tools** for tasks, schedules, resources and statistics.
Turn off pages you do not use in **Settings → Plugins**. Schedules still run while their page is off.

#### Finding a workspace

The sidebar is made for hundreds of workspaces:

- A project with one workspace takes one row. Workspaces with one kind of name, such as
  "Films: Shore" and "Films: Flora", share a row with a dot for the status of each. Three or more
  make a bundle. Click it to open it, or turn off **Bundle related** in the menu of the list.
- A blue dashed ring with a number at the right of a workspace counts what its agents wait for:
  background tasks and other agents.
- Each word of the filter can match the name, project, branch or an agent, so `holiday films` finds
  "Films: Shore" in the project Holiday.
- **Group by → Activity** sorts by when you last visited a workspace or wrote to it, and folds what
  was quiet for a week.
- Click **Workspaces** above the list to limit it to a focus set. Filter the list to make a set of
  what it finds, or right-click a row. The filter and the inbox still cover all workspaces.
- **Tools → Map** shows every workspace as a tile, project by project, oldest first. Type to find one.
- **Tools → Sweep** goes through the workspaces that were quiet for a week: K keeps one for 90 days,
  S puts it off for a week, A archives it, O opens it.

| Keys | Action |
|---|---|
| Ctrl+1 to Ctrl+9 | Open one of the first nine workspaces in the list. Hold Ctrl to see the numbers. |
| Alt+Left, Alt+Right, side buttons of the mouse | Back and forward through the visited workspaces (Ctrl+Command with an arrow on macOS) |
| Alt+Q | Show the last eight workspaces. Q again goes on, letting go of Alt opens. |

The **Conversations** search in the palette takes a half-remembered sentence. The daemon finds only
exact phrases, so tpui drops words such as "the one where" and searches for the two longest others.

#### Importing sessions

In the setup wizard, pick **Choose sessions** to open the list after **Finish**.
**Start fresh** leaves your previous conversations in place. You can import them later.

On Windows, run `tp start` from the PowerShell or MSYS shell where your agent command works.
The daemon inherits that shell’s search path and provider settings. For MSYS installs, use a
Windows executable or npm `.cmd` shim. Shell aliases and functions are local to the shell.

**Tools → Import sessions** lists the conversations that Claude Code, Codex, OpenCode, Pi, Copilot and
other agents kept on the daemon's host and Paseo does not have, latest first. Search them, or limit
them to one agent or to the open workspace.

- **Import** makes an agent of a session and opens it. It joins the workspace of its folder. If there
  is none, the daemon makes one.
- Tick several to import them together. They come in one at a time, and **Stop** keeps the rest ticked.
- With the keyboard: arrows choose, Space ticks, Enter imports.
- Sessions that ran in `/tmp` and other temporary folders are left out until you tick **Temporary
  folders**. `tpui` remembers the choice.
- A session whose agent you archived is listed again, and importing it brings that agent back.

The page is also behind **Import a session** on the New workspace page and in the palette. Turn it off
in **Settings → Plugins**.

![Sessions of Claude Code, Codex and OpenCode, two of them ticked](docs/tpui-import.png)

#### Agents and changes

- Ctrl+Shift+I opens the next agent needing attention without answering a request.
- Ctrl+Alt+Enter sends a text reply and advances. Use Command instead of Ctrl on macOS.
- Right-click an agent and choose **Open beside conversation** to compare two chats.
- In **Changes**, click a file to open its diff over the window. Esc or a click outside closes it.
- **Disk**, beside **Changes**, lists the git worktrees of the repository with their size, when each was
  last used and who works in it. Below are the files that agents of the workspace left in `/tmp`,
  `/var/tmp`, `.scratch`, `~/.scratch`, `~/.cache` and the scratch folders of Antigravity sessions, the
  largest first. A folder in `~/.cache` counts if an agent named it within an hour of its creation, except
  for caches that tools share, such as `uv`. Click a row to open its workspace or agent. The tab needs the
  daemon to run on this computer.
- Click a workspace diff line to append its location and text to the draft.
  Add feedback and repeat for other lines before sending. **Turn edits** shows patches
  recorded by tools for a single turn. The arrows switch turns.

Expand **Execution timeline** below a prompt to see the turn's messages, tool calls and
failures. Select an event to jump to it in the chat. When only one timestamp is available,
the timeline shows a milestone. Enable **Reply details** to see provider-reported metrics
on completed turns. Select the gauge for **Turn statistics** and available session totals.
The context meter marks where each provider compacts context, and **?** in the sidebar footer
shows live latency, layout time and network protocol.

In **Tools → Agent arena**, write a question and pick the provider and model of agent A,
agent B and the judge. Outside a workspace, choose one as well. The judge receives the question
and both answers. All three agents use the same workspace and their normal permissions. The
prompts ask for written answers only. Each run can incur provider charges. The round stays in
the current client. Its chats remain in the workspace, titled with their role and the question.
The verdict is shown first. A long answer shows its start until you select **Show all**.

The round is shown as a duel in one of five settings: **Gladiators**, **Pirates**, **Samurai**,
**Space** or **Wild West**. Written text turns into strikes, thinking into a charge and every
tool call into a special move that carries the tool's name. Damage, HP and MP are decoration. The
first line of the judge's reply names the winner, and the loser goes to the lions, sharks,
dragons, aliens or crocodiles. After a tie both live. The picture flashes and shakes: turn off
**Settings → Motion → Animate the interface** for a still one.

The arena is muted at first. Use the speaker button in the header to hear the fighters,
announcer, crowd and battle effects. With animation off, you hear only the result and
the crowd's reaction.

A new arena starts with the providers, models and sound you used last. After a restart, every
arena does. All arenas share the setting of the duel.

Before a round the picture can be clicked: poke a fighter, pet a beast, ask the judge. It hides
nine secrets, and something happens when you find them all.

![A samurai has won a round. The verdict and both answers follow below the duel](docs/tpui-arena.png)

**Settings → Budgets** sets token and USD limits per agent session. Both default to
unlimited. TPUI warns when reported usage reaches a limit and can request that the active
turn stop. Monitoring requires a connected client. Providers may omit, round or delay
totals, so spending can exceed the limit.

**Settings → Voice** configures dictation and voice-mode speech models on the daemon. Switch
between local models (`sherpa-onnx` and `transcribe.cpp` GGUF) and OpenAI-compatible endpoints,
choose a compute device (`Auto`, `GPU`, or `CPU`), apply benchmark-backed scenario presets in one
click, and download or remove local models.

**Resources** shows CPU, memory, disk, network and database activity alongside every process
started by agents, terminals and scripts, grouped by project and agent with Simple, Standard
and Expert views. Other tabs list disk space per project, filesystem and SQLite storage stats,
leftover systemd units and scratch files, the sessions and memories of agents, and what to
clean up. The menu beside **Refresh** limits the CPU of the daemon and its agents
([limits](#memory-and-cpu-limits)).

![Processes of each agent with their CPU, memory and disk use](docs/tpui-resources.png)

**Cleanup** needs the `paseo-cleanup` plugin. It lists subagents that went silent, and what agents
started over an hour ago and still runs on this computer, without their MCP servers. Click a
subagent or an agent to open its chat.

**Statistics** counts the tokens that Claude Code, Codex, OpenCode, Antigravity and microagent
used on this computer, what those tokens would cost at API list prices, and the lines that agents
wrote with their edit tools. Break the numbers down by model, thinking level, provider, project,
agent or subagent. A calendar shows the activity of the last year. **Your favorites** are the agent,
model, project, weekday and hour with the most requests, and the prompt that you sent most often
through Paseo. Prompts from other agents, schedules and restarts are left out. Click a day, a row or
a favorite agent, model or project to see only that. The first look reads all transcripts and the
history of Paseo, which can take several minutes. After that they are read every
five minutes while TPUI is open. The counts are kept in `~/.local/state/tpui/statistics.db`, so they
stay when you delete `~/.claude`, `~/.codex`, or the folder of a subscription account or another
agent. Open the page before you do, to count the last minutes too. The text of a prompt
is kept there from the second time that you send it. **Settings → Plugins** turns the page off.

The app has a list of prices from models.dev. When that list is a week old or older and the page is
open, the app downloads the current one by itself. No usage data is sent. A model that has left the
list keeps its last price. **Update prices** on the page downloads the list at once.

![Cost per day, favorites, a calendar of activity and totals for 30 days](docs/tpui-statistics.png)

**Stroll** (Ctrl+Shift+P) takes your agents to the promenade. Running ones walk, idle ones doze on
a bench, and one that finished waits for you with a balloon. Click an agent to open it.

![Agents walking and dozing on a promenade by the sea](docs/tpui-stroll.png)

**Vibe mode** (Ctrl+Shift+J) fills the screen with a record that your agents play. Each agent has
a groove and a typeface, and its actions become notes. Move the pointer to bend the light around
the record. Old captions drift into the distance while the current one stays in place.
A repeating phrase means an agent has a question. Press **J** to go to it. A resolving chord
marks a finished turn, and silence means nobody is working.
Hold Space to talk to the chosen agent through Paseo's dictation, and let go to send. A short tap
keeps the microphone open until you press Enter. The music goes on at half its level meanwhile.
Your words stand large below the record as you speak, fly into its label when you let go, and make
it pulse once the message goes out. Every other message box takes dictation too, with Ctrl+D or its
microphone button. With the built-in YOLO UI selected, Vibe mode enables auto-approval on entry and
turns it off on exit if Vibe mode turned it on.

Open **YOLO mode** in the sidebar to control built-in auto-approval. Its switch in
**Settings → Plugins** removes the built-in UI. To use the UI of an installed `paseo-yolo`, open its
row there, choose **Plugin UI**, select **Turn on** to run compiled plugins, and compile the plugin
if prompted.

Open **Settings → Plugins → Browse** to search the connected daemon’s registry by name, author,
or category. Select **Install**, review the source, then choose **Trust and install**. Plugins run
with the daemon’s permissions.

**Settings → Plugins** lists the plugins of the daemon, failed ones first with their error. The
drawing beside each plugin shows which parts of the window it adds to. Click a row to list them,
choose which UI the app shows, open the plugin's page, read its log, or restart or remove it.

Choose a sound in the top bar or press **S** to cycle through nine styles. They crossfade
over two seconds. Vibe plays [recorded notes](native/tpui/assets/instruments) and synthesizes
other instruments locally. On macOS and Windows, music and dictation use the default sound devices
and need no other program. On Linux they use the programs of PipeWire, PulseAudio or ALSA, or
FFmpeg. macOS asks once whether TPUI may use the microphone.

| Style | Sound |
| --- | --- |
| Orbit | Organ swells under cellos and violins |
| Focus | Soft upright piano over a quiet drone |
| Drive | A steady kick alternates with synth bass, with claps on the backbeat |
| Reggae | Reads and edits play steelpan over offbeat guitar and organ |
| Jazz | Muted trumpet, walking upright bass and brushed drums |
| Chiptune | Rapid C64 SID-style arpeggios and filtered sawtooth bass |
| Marimba | High and low wooden bars trade notes over hand drums |
| Erhu | Bowed erhu and plucked guzheng with synthesized dizi flute and pipa tremolo |
| Classic | Reads ring bells, edits pluck louder as more lines change, and commands play drums |

All styles except Classic sync to local **Resources** by default. CPU use adds
accents, memory use widens the stereo field and disk activity adds echo. Turn off **Sync to Resources**
in the sound menu to disable this. Press **V** to change the mood, key and tempo.

Press **P** or flip **Potato** to switch between the record and a
[low-power front panel](docs/tpui-vibe-potato.png). Click an agent's name or numbered paddle to
select its lamp column. Click the hex display to freeze or resume its activity buffer.
Vibe remembers the panel, sound and sync settings.

Both views show ten agents at a time. Use **[** and **]** to step through agents or **Page Up**
and **Page Down** to switch banks. The music and the marks along the record's rim follow the other
banks too. Simultaneous notes share up to four voices per grid step, or two in Focus. Questions
and failures take priority.

![A record with a groove for each agent and a mark for everything it did](docs/tpui-vibe.png)

**Agent graph** shows all agents as a galaxy around you, in 3D or 2D. Each project is a system of
its own, and the longer an agent's history, the larger its planet. A working agent shines as a star,
and a comet flies for every message between agents. Click an agent for its figures and whom it
wrote to, or press Space to replay how it all grew. The filter button shows one project without the
others, with its own counts and time line. Agents that the graph has read are kept in
`~/.local/state/tpui/agent-graph.db`. They stay in it when their folders are deleted or Paseo no
longer lists them, and the 2,000 that were active last are shown.

![Agents as planets and stars, joined by the messages between them](docs/tpui-graph.png)

**Spydr** takes a task that is too large for one agent. In **Tools → Spydr**, describe it and choose
a workspace. An agent decides whether to split it and into which subtasks, which can be split again,
and workers do the parts. Another agent reviews each result and can send it back with notes. The
results of the subtasks are merged into that of their parent, and you approve the last one. The run
hangs in a web in which each agent is a spider at its task. Click a task for its result, review and
chats, or go from task to task with the arrow keys.

The form sets how many agents work at once, how many workers do each task, and how many tasks a run
may have: 4, 1 and 40 by default, on up to three levels. The number of agents can also be changed
beside the web while a run goes on. All agents work in the folder of the workspace with their normal
permissions, and each can incur provider charges. Several workers on one task are told to reply
without changing files. New agents start only while TPUI is open, and an interrupted run continues
when you open it again. Chats of finished agents are archived unless **Keep chats** is on. Turn
Spydr off in **Settings → Plugins**.

![A task split into subtasks in a spider web, with a spider for each agent at work](docs/tpui-spydr.png)

**Bug reports** keeps a log when TPUI crashes and asks whether an agent should look for the cause. It
takes the agent, model and thinking level that you use most, gives it a checkout of the source in
`~/turbopaseo-bugs`, and can go on to a GitHub issue, a fix with a test, and a pull request. **Report a
bug** in **Tools → Bug reports** starts the same work from your own words and pictures. If the agent has a
question, it asks in its chat.

**Settings → Bug reports** sets how far it goes: **Triage**, **Issue**, **Pull request** or **Full
auto**. Finding the cause asks first or runs by itself. Each later step can also be off. TPUI does the
publishing, not the agent, and takes out secrets and personal data first. When it asks, you see the
exact text and change. A pull request opens as a draft until you click **Ready for review**. In Full
auto it still asks if the agent is not sure of the cause, the bug was not reproduced, a check failed, or
the change touches build files. Pictures go only to the agent. TPUI cannot hide what is private in them.

Claude Code works in a sandbox: its commands have no network, change only the folder of the bug, and see
nothing else of your home folder except the programs for a build. No command can leave it. The agent
asks you before it reaches a host or a file outside, also in YOLO mode, and in Full auto the answer is
always no. This needs Paseo 0.21 or newer, and on Linux `bubblewrap` and `socat`. Rules in your own
Claude settings that allow more still count. Codex and the other agents cannot be kept in a sandbox, so
TPUI asks you before one of them begins, and then it has the permissions of its mode. **Sandbox** in the
settings turns all of this off.

Each crash has a Bug ID that stays the same when it happens again. TPUI does not ask about a crash that
has an open pull request, or one that you ticked **Don’t ask again** for. The page lists what the steps
need, such as Git, Rust and a signed-in [GitHub CLI](https://cli.github.com), with the commands to set
them up. The daemon has to run on this computer. A crash that ends the app is asked about at the next
start. On Windows only panics are logged, not faults in native code. Crashes of the Paseo daemon are found
in its log when TPUI connects again. They can go as far as an issue, and are not seen if the daemon keeps
its log somewhere other than `daemon.log` in its folder. Turn Bug reports off in its settings or in
**Settings → Plugins**.

![A fix that waits for approval, with its files and the text of the pull request](docs/tpui-bug-reports.png)

Double-click the edge of the sidebar, the explorer or another side panel to fit it to the texts in
view.

Open the palette icon at the bottom of the sidebar and hover over a theme to preview it.
Click to save or press Esc to cancel. **Afterburner** pairs navy panels with amber buttons and ice-blue links.

Panels slide, folds open and close, rows and tabs glide into place, conversations glide as text streams in, and themes open like a curtain from the pointer. While an agent works, a light circles its message box. It closes into a ring when the turn ends: green when done, amber for a question, red for a failure. Changes are in place and clickable from the first frame. Disable animation in **Settings → Motion**.

While something moves, the window is drawn once per refresh of the display. Turn off **Settings → Appearance → VSync** to draw a focused window as often as the computer can. It applies at once, uses more power and may tear. With `--renderer glow` it needs a restart and has no effect on Wayland.

**Zen mode** (Ctrl+Shift+H) shows the whole window in shades of grey, pictures and browser pages included, and holds it still. Spinners, pulses, the text cursor and scrolling stop moving, the empty page loses its turbine and the sidebar its traffic graph, Vibe Mode keeps to the Potato panel, and a failed, rate limited, finished or idle agent has a mark of its own shape instead of a coloured dot. Turn it on with the leaf at the top right, in **Settings → Appearance** or from the command palette (Ctrl+K). Your theme and motion settings return when you turn it off. Pages in the browser still play their own animations.

Tabs open when the mouse button goes down. On Linux with an unlimited `ulimit -l`, the app keeps its
memory out of swap, so that switching stays fast while other programs need the memory. It stops doing
so when it uses more than a sixteenth of the physical memory.

**Settings** also change the daemon: which providers can be started, which tools agents get, what
happens to them after a restart or an idle hour, and a system prompt for all of them. Everyone
connected to that daemon gets the change.

| Changes beside the conversation | Subscriptions and their limits |
|---|---|
| ![Changed files in a side panel](docs/tpui-changes.png) | ![Usage of each account](docs/tpui-subscriptions.png) |

| Task board | Schedules and heartbeats |
|---|---|
| ![Agents in columns by what they need](docs/tpui-tasks.png) | ![Agents that run on a timer](docs/tpui-schedules.png) |

## Performance

TurboPaseo is profiled across the full stack with load-independent Linux hardware counters
(`perf_event_open` `instructions:u`), allocator tracking, 12-decade scaling sweeps (`N = 1` to
`100,000+`), paired alternating runs, and differential CPU flamegraphs. Every chart below is
generated directly from saved measurement data (`bun scripts/perf-charts.ts`).

### Headline Measurements

| Layer | Benchmark | Before / Baseline | After / TurboPaseo | Gain | Report |
| --- | --- | ---: | ---: | ---: | --- |
| **TPUI UI thread** | Whole frame (p50, 320 agents, 2419x1623 @ 60 fps) | 1.47-2.06 ms (6.15-6.50 M ins) | 0.47-1.44 ms (1.50-2.89 M ins) | 2.2-4.1x fewer ins | [performance-tpui.md](docs/performance-tpui.md) |
| **TPUI scaling** | `update.agent` / `update.workspace` @ 10K agents | 179.1 M / 131.3 M ins | 1.43 M / 1.33 M ins | 125x / 99x (O(log N)) | [tpui-perf.html](docs/tpui-perf.html) |
| **TPUI pickers** | Empty split / `@` mention @ 10K agents | 1,160.3 M / 37.4 M ins | 3.05 M / 4.77 M ins | 381x / 7.8x | [picker-performance.md](docs/picker-performance.md) |
| **TPUI search & skills** | Find (10K rows) / warm `inotify` skills rescan | 226.1 M ins / 63.15 ms | 6.50 M ins / 0.029 ms | 34.8x / 2,155x | [performance-tpui.md](docs/performance-tpui.md) |
| **Native daemon** | Cold start wall / idle RSS vs Node `v24.22.3` | 5.83 s / 474.0 MB | 1.24 s / 144.9 MB | 4.7x faster / 3.3x less RAM | [performance-runtime.md](docs/performance-runtime.md) |
| **CLI & HTTP/Git** | `--version` / Brotli 2.52 MB / Git `checkoutDiff` | 93.1 ms / 10.25 ms / 490.4 ms | 9.2 ms / 1.60 ms / 46.2 ms | 10.2x / 7.0x (31x CPU) / 10.6x | [performance-runtime.md](docs/performance-runtime.md) |
| **Native PTY** | 1 MB burst / echo median / idle CPU | 2,570 ms / 6.33 ms / 6.59 ms/s | 115.4 ms / 0.36 ms / 0.034 ms/s | 22.3x / 17.6x / 194x | [performance-runtime.md](docs/performance-runtime.md) |
| **Local STT (GPU)** | 11 s speech (`transcribe.cpp` Vulkan vs `sherpa-onnx` CPU) | 763 ms (1,617 MB RSS) | 45 ms (346 MB RSS, 245x RT) | 17x faster / 4.7x less RAM | [transcription-benchmark.md](docs/transcription-benchmark.md) |
| **Embedded storage** | 16-reader WAL throughput (SQLite 3.55 vs libSQL / Turso) | 79K / 296K reads (4 s) | 987K reads (37.6 us p50) | 12.5x / 3.3x | [turso-vs-sqlite.md](docs/turso-vs-sqlite.md) |

![TPUI whole-frame cost: retained GPU panels](docs/perf-tpui-frametime.svg)

![TPUI algorithmic scaling curves across 5 decades](docs/perf-tpui-scaling.svg)

![Native Porffor daemon vs Node.js and runtime subsystem gains](docs/perf-runtime-comparison.svg)

### Performance Document Set

- **[TPUI Frame Budgets, Scaling & Flamegraphs](docs/performance-tpui.md)**: retained GPU geometry, 12-decade log-log scaling ([tpui-perf.html](docs/tpui-perf.html)), and [differential CPU flamegraphs](docs/perf-flamegraph-tpui.svg)
- **[Native Porffor Runtime & Subsystems](docs/performance-runtime.md)**: 3-way quiet-host comparison, Porffor patches 24-26 ([porffor-primitive-sweep.html](docs/porffor-primitive-sweep.html), [differential flamegraph](docs/perf-flamegraph-porffor.svg)), PTY readiness pipe, `node:sqlite` cache, and `native/xterm`
- **[Desktop Pickers & Web Turn Timing](docs/picker-performance.md)**: bounded selection, `deriveStreamTurnTiming`, 25-workload desktop regression check ([tpui-desktop-check.html](docs/tpui-desktop-check.html)), and SVG profiles
- **[SQLite 3.55.0 vs libSQL vs Turso 0.8.4](docs/turso-vs-sqlite.md)**: 1 -> 100B row scaling ([turso-vs-sqlite.html](docs/turso-vs-sqlite.html)), 52-query audit, and WAL contention study
- **[Transcription Benchmark Lab](docs/transcription-benchmark.md)**: `sherpa-onnx` v2.0.4 vs `transcribe.cpp` v0.6.0 across speed ramps, pink noise (-5 dB), acoustic torture, and CJK/multilingual accuracy
- **[Chronological Performance Log](docs/performance.md)**: full historical record, tried-and-rejected experiments, and raw JSON datasets

## Porffor port

Builds need a C/C++ toolchain (clang is faster than gcc), `pkg-config`, Node 24 or
newer, and the libuv and OpenSSL development headers.

```
git submodule sync
git submodule update --init paseo
make porffor-deps     # npm dependencies of the pinned Paseo
make                  # the CLI
make daemon           # supervisor, daemon, terminal and speech workers
make dist             # everything, packed as a candidate archive; UI= leaves out tpui
```

The first build fetches Porffor at the commit in `porffor-revision`, applies
`patches/porffor/` and prepares it under `.scratch/porffor/`. Set `PORF` to use
another compiler. `make porffor-latest` moves the pin to Porffor's latest release and
runs the native smoke checks; a [scheduled workflow](.github/workflows/porffor-latest.yml)
does the same daily.

`PORFFOR_OPT` sets the C optimisation flags and `PORFFOR_JOBS` the number of parallel C
compilers (default 4).

`make dist` packs the binaries with the assets they load from their own directory.
[Release CI](docs/releases.md) verifies the installed archive before publishing.

## Status

The Linux x64 build matches Node on the recorded CLI cases, runs the daemon
with its built-in plugins, and keeps terminals across a daemon restart. On one machine
(measured on v0.22.4), it started the daemon in 0.8 s (Node: 3.2 s) with about half the memory.

Claude and OpenCode agents, relay, speech and the browser app work natively. Plugins
run natively without Node.js. An external plugin with server code is compiled on first load,
which needs `clang` and takes about a minute; the result is cached. The release workflow builds and
checks Linux x64 (Ubuntu 24.04), macOS arm64 and x64, and Windows x64.

[Porffor verification and methodology](docs/porffor-port.md) ·
[Research](docs/porffor-research.md) ·
[Experiment roadmap](docs/porffor-roadmap.md) ·
[Fixes to send to Porffor](docs/porffor-upstream.md)

## Docs

- [Performance](docs/performance.md): index of the [benchmark reports](#performance-document-set)
- [Dictation research](docs/dictation-research.md): settings, delays, hints and word prediction, with the [roadmap](docs/dictation-roadmap.md)
- [Ideas](docs/ideas.md) for model comparison, verified changes and configuration recovery
- [Upstream candidates](docs/upstream.md): fixes worth sending to other projects
