# turbopaseo

![turbopaseo](docs/logo.png)

A native [Paseo](https://github.com/getpaseo/paseo) v0.22.4 port using Porffor.

The Porffor daemon started by `tp start` is experimental. You can run [tpui](#tpui)
with regular Paseo or Paseo Bun.

The `paseo` submodule tracks `maci0/paseo` (`0.22.4-bun`), which carries the guarded Porffor runtime paths. Builds apply patches from `patches/porffor/` (compiler) and `patches/porffor-node-modules/` (dependencies). Native binaries go to `builds/` (Paseo to `builds/porffor/`) and candidate archives to `dist/`.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows, download `tp-windows-x64.exe` from the
[latest release](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run
`tp install`.

The script installs `tp`, which installs the latest
[release](https://github.com/maci0/turbopaseo/releases). Both verify each file against its
`.sha256` asset. Under `~/.local` (override with `TP_PREFIX`), `tp` places the release in
`opt/turbopaseo/paseo-<version>-porffor-<host>/` and links `bin/paseo`. On Linux x64 the release
includes [tpui](#tpui), which `tp` links as `bin/tpui` and adds to the desktop's menu.

```
tp status        # installed release, link target, daemon and its limits
tp update        # update tp and Paseo to the latest release; also tp upgrade
tp start         # start the daemon within limits; also tp stop, tp restart
tp config        # show the limits; change one with tp config set
tp install dist/paseo-0.22.4-porffor-linux-x64.tar.gz   # a local build
tp remove        # delete the release and its links; ~/.paseo and tp stay
tp doctor        # check the install, launchers and daemon target
tp logs -n 50 -f # follow the daemon log after showing its last 50 lines
tp releases      # list the active release and rollback target
tp rollback      # switch to the previous release, or pass a tag from tp releases
tp prune --dry-run # preview cleanup; omit --dry-run to delete eligible releases on Linux
```

`tp doctor`, `tp logs` and the lifecycle commands accept `--home`. They default to `PASEO_HOME` or `~/.paseo`. `tp stop` and `tp restart` require `--force` when they detect a daemon from another installation.

`tp` refuses to replace a `bin/paseo` that is not its own symlink, such as an npm-installed Paseo. Use `tp restart` after `tp update`, `tp install`, or `tp rollback` to switch a running daemon to the selected release. Updates retain old release files so running daemons can still load their assets. The native daemon uses `~/.paseo` and port 6767 like Node Paseo, so stop a Node daemon first or pass `--home` to another directory. Tested against a local stand-in for GitHub releases: download through a redirect, checksum mismatch, install, update and remove. A package installed this way runs `daemon config set`, `daemon start`, `status`, `ls`, `provider ls` and `daemon stop` with the repo hidden.

### Memory limit

On Linux, `tp start` caps memory for the daemon, its agents, terminals and scripts at 80% of installed memory by default. At the cap the kernel kills one process in the group, usually the largest, and the rest keep running.

```
tp config set memory 16G  # or 50%, or none
tp config set swap 0      # also cpu 8 (cores) and tasks 4096; no limit by default
tp config unset memory    # back to 80%
tp restart                # apply and keep terminals
```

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

### Scripts and agents

`tp` prints text in a terminal and JSON otherwise; `-o text` or `-o json` chooses. Results go to
stdout, progress, hints and errors to stderr. `tp` never asks questions, and each kind of error has
its own exit code. `tp schema` describes all commands, fields and codes in the format of
[clispec](https://clispec.dev) 0.2, with one difference taken from its 0.3 draft: text output gets
text errors, not JSON ones. `make tp-check` tests a build.

## tpui

`tpui` is a native desktop client for Paseo, in development. It is in the Linux x64 release and
needs OpenGL and Wayland or X11. To build the client standalone, run `make tpui` with Rust 1.98
and Zig 0.17 or newer. The source is in [native/tpui](native/tpui) and the binary is at
`builds/tpui/tpui`.

If your daemon is already running, skip the start command. Otherwise, start one of these daemons.

- Regular [Paseo](https://github.com/getpaseo/paseo): `paseo daemon start`
- [Paseo Bun](https://github.com/maci0/paseo-bun): `paseo-bun daemon start`

Launch the client to connect to the local daemon on port 6767.

```sh
./builds/tpui/tpui --url ws://127.0.0.1:6767/ws
```

Use `tpui` in place of `./builds/tpui/tpui` if the binary is on your PATH. For a daemon on
another host or port, pass its WebSocket URL to `--url`.

The workspace tab bar has buttons for a new libghostty-vt terminal or an embedded browser tab.
The screenshots show demo data.

In **Settings → Skills**, use **Install TPUI skills** to install the
[tabbar skill](native/tpui/skills/tabbar/SKILL.md) on your computer, or **Install Paseo skills**
to install the selected Paseo skills on the connected daemon. On Linux and macOS, you can also
install the tabbar skill with `tpui tabbar install-skill "$HOME/.agents/skills"`. Reload your
agent's skills after installation.

[TPUI mobile](native/tpui/mobile/) shares the Rust protocol with native iOS and Android clients.
The [macOS app](native/tpui/macos/) links the desktop client into a Swift AppKit shell.

![A conversation with its tool calls, tasks and background work](docs/tpui-chat.png)

**Inbox** lists agents waiting for input, failures, rate limits and unread results. Its count
excludes finished work. When only unread results remain, **Finished** shows their count.
**Working** lists running agents. Expand **Tools** for tasks, schedules, resources and statistics.

- Ctrl+Shift+I opens the next agent needing attention without answering a request.
- Ctrl+Alt+Enter sends a text reply and advances. Use Command instead of Ctrl on macOS.
- Right-click an agent and choose **Open beside conversation** to compare two chats.
- In **Changes**, click a file to open its diff over the window. Esc or a click outside closes it.
- Click a workspace diff line to append its location and text to the draft.
  Add feedback and repeat for other lines before sending. **Turn edits** shows patches
  recorded by tools for a single turn. The arrows switch turns.

Expand **Execution timeline** below a prompt to see the turn's messages, tool calls and
failures. Select an event to jump to it in the chat. When only one timestamp is available,
the timeline shows a milestone. Enable **Reply details** to see provider-reported metrics
on completed turns. Select the gauge for **Turn statistics** and available session totals.

In **Tools → Agent arena**, choose a workspace and models for two proposals and a judge.
The judge receives the question and both answers. All three agents use the same workspace
and their normal permissions. The prompts ask for written answers only. Each run can incur
provider charges. The round stays in the current client. Its chats remain in the workspace.

**Settings → Budgets** sets token and USD limits per agent session. Both default to
unlimited. TPUI warns when reported usage reaches a limit and can request that the active
turn stop. Monitoring requires a connected client. Providers may omit, round or delay
totals, so spending can exceed the limit.

**Resources** shows the CPU, memory and disk use of every process that agents, terminals and
scripts started, grouped by project and agent. Other tabs list disk space per project, leftover
systemd units and scratch files, the sessions and memories of agents, and what to clean up.

![Processes of each agent with their CPU, memory and disk use](docs/tpui-resources.png)

**Statistics** counts the tokens that Claude Code, Codex, OpenCode, Antigravity and microagent
used on this computer, what those tokens would cost at API list prices, and the lines that agents
wrote with their edit tools. Break the numbers down by model, thinking level, provider, project,
agent or subagent. A calendar shows the activity of the last year. Click a day or a row to see
only that. The first look reads all transcripts, which can take several minutes. The counts stay
when an agent deletes its transcripts. **Settings → Plugins** turns the page off.

![Cost per day, a calendar of activity and totals for 30 days](docs/tpui-statistics.png)

**Stroll** (Ctrl+Shift+P) takes your agents to the promenade. Running ones walk, idle ones doze on
a bench, and one that finished waits for you with a balloon. Click an agent to open it.

![Agents walking and dozing on a promenade by the sea](docs/tpui-stroll.png)

**Vibe mode** (Ctrl+Shift+J) fills the screen with a record that your agents play. Each agent has
a groove and a typeface, and its actions become notes. Move the pointer to bend the light around
the record. Old captions drift into the distance while the current one stays in place.
A repeating phrase means an agent has a question. Press **J** to go to it. A resolving chord
marks a finished turn, and silence means nobody is working.
Space lets you talk to the chosen agent through Paseo's dictation, which hushes the music. Every
other message box takes dictation too, with Ctrl+D or its microphone button. With the built-in
YOLO UI selected, Vibe mode enables auto-approval on entry and turns it off on exit if Vibe mode
turned it on.

Open **YOLO mode** in the sidebar to control built-in auto-approval. Its switch in
**Settings → Plugins** removes the built-in UI. To use the UI of an installed `paseo-yolo`, open its
row there, choose **Plugin UI**, select **Turn on** to run compiled plugins, and compile the plugin
if prompted.

**Settings → Plugins** lists the plugins of the daemon, failed ones first with their error. The
drawing beside each plugin shows which parts of the window it adds to. Click a row to list them,
choose which UI the app shows, open the plugin's page, read its log, or restart or remove it.

Choose a sound in the top bar or press **S** to cycle through nine styles. They crossfade
over two seconds. Vibe plays [recorded notes](native/tpui/assets/instruments) and synthesizes
other instruments locally.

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
wrote to, or press Space to replay how it all grew.

![Agents as planets and stars, joined by the messages between them](docs/tpui-graph.png)

Panels slide, folds open and close, rows and tabs glide into place, conversations glide as text streams in, and themes open like a curtain from the pointer. Changes are in place and clickable from the first frame. Disable animation in **Settings > Motion**.

**Settings** also change the daemon: which providers can be started, which tools agents get, what
happens to them after a restart or an idle hour, and a system prompt for all of them. Everyone
connected to that daemon gets the change.

| Changes beside the conversation | Subscriptions and their limits |
|---|---|
| ![Changed files in a side panel](docs/tpui-changes.png) | ![Usage of each account](docs/tpui-subscriptions.png) |

| Task board | Schedules and heartbeats |
|---|---|
| ![Agents in columns by what they need](docs/tpui-tasks.png) | ![Agents that run on a timer](docs/tpui-schedules.png) |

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

The Linux x64 build of v0.22.4 matches Node on the recorded CLI cases, runs the daemon
with its built-in plugins, and keeps terminals across a daemon restart. On one machine it
started the daemon in 0.8 s (Node: 3.2 s) with about half the memory.

Claude and OpenCode agents, relay, speech and the browser app work natively. Plugins
run natively without Node.js. An external plugin with server code is compiled on first load,
which needs `clang` and takes about a minute; the result is cached. The release workflow builds and
checks Linux x64 (Ubuntu 24.04), macOS arm64 and x64, and Windows x64.

[Porffor verification and methodology](docs/porffor-port.md) ·
[Research](docs/porffor-research.md) ·
[Experiment roadmap](docs/porffor-roadmap.md) ·
[Fixes to send to Porffor](docs/porffor-upstream.md)

## Docs

- [Performance](docs/performance.md): benchmarks
- [Upstream candidates](docs/upstream.md): fixes worth sending to other projects
