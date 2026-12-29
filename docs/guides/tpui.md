# TPUI

TPUI is a native Rust rewrite of the Paseo desktop interface (`egui`/`wgpu`, no Electron or WebView), in development. Connected to a Paseo 0.23.0, Paseo Bun or TurboPaseo daemon, it manages workspaces, agents, diffs, terminals and embedded browser tabs. Screenshots show demo data.

[Install](#install-or-build) · [Setup](#setup-wizard) · [Connect](#connect-to-a-daemon) · [Workspaces](#workspaces-and-agents) · [Import sessions](#importing-sessions) · [Resources](#resources-and-cleanup) · [Plugins](#plugins-and-yolo-mode) · [Bug reports](#bug-reports) · [Ambient views](#ambient-views) · [Appearance](#appearance-and-motion)

## Install or build

On Linux x64 and macOS, the [install script](daemon.md#installation) installs TPUI with the native daemon. Linux needs Vulkan or OpenGL, and Wayland or X11. For TPUI alone, pick a [release](https://github.com/maci0/turbopaseo/releases):

- `tpui-linux-x64` and `tpui-linux-x64.AppImage` need glibc 2.28 or newer. Make the file executable and run it.
- `tpui-linux-x64.flatpak`: `flatpak install --user <file>`, then
  `flatpak run io.github.maci0.tpui`. See [Flatpak differences](../../native/tpui/linux/README.md#flatpak).
- `tpui-macos.dmg`: Apple silicon and Intel, macOS 13 or newer. It is not
  notarized: after the first start fails, allow it in **System Settings → Privacy & Security**.
- `tpui-windows-x64.exe`: 64-bit Windows 10 or newer. Place this single standalone executable
  anywhere writable (including your Desktop), rename it if you like, and double-click to run:
  no installer, no console window, and no runtime DLLs. Settings and runtime state live under
  `%APPDATA%\tpui` and `%LOCALAPPDATA%\tpui`, leaving the folder beside the executable clean.
  It is not signed: if Windows blocks the first start, choose **More info → Run anyway**. Keep it
  in a writable folder, not `Program Files`, so automatic SHA-256 self-updates can replace it in
  place.

Standalone downloads (AppImage, Flatpak, macOS app, Windows executable and standalone Linux binary)
check GitHub for a newer release 10 seconds after start and every 6 hours, verify its SHA-256,
install it and restart once you pause.

In **Settings → Updates**, use **Check for updates** to check immediately, toggle automatic
downloads and restarts, and update both **TPUI** (including `tp`-managed installs) and the local
native daemon (`paseo-tp` and `tp`) via `tp update`. When `paseo-tp` updates while a local TurboPaseo
daemon is running, **Reload daemon** asks for confirmation before switching it over. Your own builds never
replace themselves.

To build from [source](../../native/tpui), run `make tpui` with Rust 1.98 and Zig 0.17 or newer; the binary is `builds/tpui/tpui`. `make tpui-check` runs the tests, and `make tpui TPUI_PGO=1` makes a two-pass [profile-guided build](../performance/performance.md#profile-guided-build).

[TPUI mobile](../../native/tpui/mobile/) shares the Rust protocol with native iOS and Android clients.
The [macOS app](../../native/tpui/macos/) links the client into a Swift AppKit shell.

## Setup wizard

It shows on the first start, in **Settings → Setup wizard** and in the command palette. A small preview window shows what the theme,
spacing, sidebar and alert options change. **Enable
dictation** picks and downloads the speech model for your language and computer. **Show advanced
settings** has provider, model and device.

If this computer has Paseo data, the wizard compares its daemon with TurboPaseo's. After you choose and confirm,
it stops one and starts the other on the same `~/.paseo`:

- A systemd user service keeps its name. The wizard writes `zz-turbopaseo.conf` to
  `~/.config/systemd/user/<service>.d/` and restarts the service. If TurboPaseo does not answer
  within 45 seconds, it removes the file and restarts the earlier daemon, as **Go back** does
  later.
- Without a service, it runs `tp restart --force`.

It installs nothing and shows the command for what is missing.

## Connect to a daemon

If no daemon is running, start one. Then open TPUI.

- [Native daemon](daemon.md#commands) (experimental): `tp start`
- [Paseo](https://github.com/getpaseo/paseo): `paseo daemon start`
- [Paseo Bun](https://github.com/maci0/paseo-bun) (archived): `paseo-bun daemon start`

```sh
./builds/tpui/tpui --url ws://127.0.0.1:6767/ws
```

This connects a local build to port 6767; use `tpui` if it is on your PATH, and another WebSocket URL for another
host or port. `tpui` restores each daemon's tabs, tab groups and splits when you switch back.

### Local daemon control

Open **Settings → Local daemon** to manage a local TurboPaseo daemon through [`tp`](daemon.md#commands).
When TPUI targets a local daemon, you can also open it from the host switcher in the sidebar footer,
from **Settings → Connection**, or from the command palette (**Ctrl+K** → **Local daemon**).

- **Status and lifecycle:** inspect running state, PID, listen address, release tag, and active Linux
  cgroup limits, and run **Start**, **Restart**, or **Stop**. **Stop** and **Restart** ask for
  confirmation first and warn when agents are working.
- **Resource limits and `tp` config:** view and edit `tp config` settings such as `memory`, `cpu`,
  `swap`, `tasks`, `sandbox`, and mounts, or reset a setting to its default. Launcher limit changes
  take effect on the next daemon start or restart; mount changes require stopping and starting the
  daemon.
- **Logs and diagnostics:** view and copy recent `tp logs`, run `tp doctor`, run `tp migrate --dry-run`
  (and optionally apply safe, reversible fixes after confirmation without passing `--include-daemon`),
  and inspect retained releases or confirm a `tp rollback`.

## Terminals and browser tabs

**+** in the workspace tab bar opens a libghostty-vt terminal or an embedded browser tab.
Paseo clients on one daemon, such as the mobile app, share terminal tabs and shells; a shell takes the size and colours of the client used
last. This also works with a stock Paseo 0.23.0 daemon.

Terminal, browser, and CUA tabs split into panes the same way as agent tabs: drag any tab onto an
edge or center of the viewport or an existing pane, right-click a tab for **Split right**,
**Split down**, **Show in place of** another pane's tab, or **Close pane**, or pick any agent,
terminal, browser tab, or CUA from a split pane's header selector. Multiple terminals and browser
tabs can run side by side, and split shortcuts (`Ctrl+\`, `Ctrl+Shift+\`, `Ctrl+[`, `Ctrl+]`,
`Ctrl+Shift+W`, `Ctrl+Alt+\`) and command palette split actions work across all pane types.

Agents use the same tabs through Paseo's tools, also on a stock daemon: `browser_*` reads
and clicks pages including frames, `capture_terminal` and `send_terminal_keys` drive terminals.
Browser tools are off until enabled in the daemon's settings or on an empty browser tab. Pages
that an agent's click opens become background tabs.

Pages can ask you with `confirm` or `prompt` after you click or type in them. While an agent
operates the tab, such questions are answered no and reported to the agent.

Right-click a link in a message or panel to copy it or choose **Open in → Built-in browser** or
**External browser**. Pick the default for left-clicks in **Settings → Chat → Links** (or via
**Open in → Settings**); Ctrl-click (Command-click on macOS) opens in the external browser.

Code and terminals use the built-in JetBrains Mono. **Settings → Text and layout** offers every
installed monospaced font and a terminal text size. Lines, blocks and
prompt arrows are drawn to the pixel, so they join in every font. Text too close to its
own background colour turns light or dark.

**Ctrl+\`** or **Quick terminal** in the command palette slides the workspace's one Quick Terminal down over the page and back up; so does the
backtick key alone when no text field or terminal has the focus. Its shell runs
until `exit`. It is dark in every theme and slightly see-through, except in Windows 2000. With it off in **Settings → Plugins**, its shell shows as a tab.

## Skills

In **Settings → Skills**, **Install TPUI skills** installs these on your computer;
**Install Paseo skills** installs the selected Paseo skills on the connected daemon:

- [tpui-tabbar](../../native/tpui/skills/tpui-tabbar/SKILL.md) groups open tabs.
- [tpui-plugin](../../native/tpui/skills/tpui-plugin/SKILL.md) makes Paseo plugin UIs work in TPUI. It
  needs Bun, Node.js and a checkout of this repository.
- [paseo-tidy](../../native/tpui/skills/paseo-tidy/SKILL.md) names projects, workspaces and agents on all
  online hosts clearly and adds missing project icons. It needs Bun.
- [tpui-bug-triage](../../native/tpui/skills/tpui-bug-triage/SKILL.md) finds the cause of a TPUI bug and
  [tpui-bug-fix](../../native/tpui/skills/tpui-bug-fix/SKILL.md) fixes it. **Bug reports** gives its agents both.

Linux and macOS can also use
`tpui tabbar install-skill "$HOME/.agents/skills"`. Reload your agent's skills afterwards.

## Workspaces and agents

![A conversation with its tool calls, tasks and background work](../images/screenshots/tpui-chat.png)

**Inbox** lists agents waiting for input, failures, rate limits and unread results. Its count
excludes finished work; when only unread results remain, **Finished** counts them.
**Working** lists running agents. If a running agent produces no activity for 3 minutes, the
conversation footer, sidebar row, and tab preview flag it as quiet (`quiet <duration>`) with a
**Stop** confirmation control. Tool calls left open on an idle agent appear as **Unfinished**
instead of running. **Tools** has tasks, schedules, resources and statistics.
Unused pages can be turned off in **Settings → Plugins**; schedules still run without theirs.
The sidebar header shows the active workspace or worktree with its project icon; hover for its
branch and path, or click to switch workspaces. The window title follows the active workspace,
agent, or view.

### Workspace board

**Board** in the right pane shares updates in the workspace. Start a post
with `@handle` to queue a turn for an agent; **Members** lists handles.
Shift+Enter starts a new line; posts hold up to 4000 characters.
Posts are grouped by day and author. **to** names the agents notified, and a line marks
what is new since your last visit. Scrolling up stops following; **Latest** returns and counts
newer posts. Click a post to read all of it. The board keeps, and searches, the last 250 posts per
workspace.
**Install Paseo skills** includes its companion [paseo-board](https://github.com/maci0/paseo/blob/0.23.0-tp/skills/paseo-board/SKILL.md).

![Workspace board in the right pane showing posts grouped by day and author, @mentions, and a New divider](../images/screenshots/tpui-board.png)

### Computer use (CUA)

Install the [CUA driver plugin](../../plugins/cua-driver/README.md) on the daemon host to show the
**CUA** tab in the right pane, the **CUA** pill above the composer, and the **Explorer: CUA computer use**
and **Split with CUA computer use** palette commands. Drag or right-click the **CUA** tab or pill to
open CUA in a split pane alongside agents, terminals, or browser tabs.

- Choose **Off**, **Let it choose**, **This computer**, or **Its own desktop** for the current agent
  or as a workspace default.
- **This computer** uses the host `cua-driver` binary and starts with **Enable local control** off.
  Use **Take control** to pause agent input immediately and **Hand back** to resume.
- **Its own desktop** runs an isolated Linux desktop container on Podman or Docker with **Shared**
  or **Per-agent** isolation, optional read-only or read-write workspace mounts, and confirmed
  **Reset desktop** cleanup.
- Use **Screen preview** to capture an on-demand screenshot and **Diagnostics** to inspect
  `cua-driver` health, permissions, or a custom socket override.

### Finding a workspace

- A project with one workspace takes one row. Similarly named workspaces, such as
  "Films: Shore" and "Films: Flora", share a row with a status dot each. Three or more
  make a bundle that a click opens; **Bundle related** in the list menu turns this off.
- A blue dashed ring counts the background tasks and other agents that a workspace's agents wait for.
- Each filter word can match the name, project, branch or an agent: `holiday films` finds
  "Films: Shore" in the project Holiday.
- **Group by → Activity** sorts by your last visit or message and folds what
  was quiet for a week.
- **Workspaces** above the list limits it to a focus set, made from filter results
  or by right-clicking a row. The filter and inbox still cover all workspaces.
- **Tools → Map** shows every workspace as a tile by project, oldest first. Type to find one.
- **Tools → Sweep** goes through workspaces quiet for a week: K keeps one for 90 days,
  S puts it off for a week, A archives it, O opens it.

| Keys | Action |
|---|---|
| Ctrl+1 to Ctrl+9 | Open one of the first nine workspaces in the list. Hold Ctrl to see the numbers. |
| Alt+Left, Alt+Right, side buttons of the mouse | Back and forward through the visited workspaces (Ctrl+Command with an arrow on macOS) |
| Alt+Q | Show the last eight workspaces. Q again goes on, letting go of Alt opens. |

**Conversations** in the palette takes a half-remembered sentence. The daemon finds only
exact phrases, so tpui drops words such as "the one where" and searches for the two longest others.

### Importing sessions

In the setup wizard, **Choose sessions** opens the list after **Finish**;
**Start fresh** leaves earlier conversations in place for later.

On Windows, run `tp start` from the PowerShell or MSYS shell where your agent command works:
the daemon inherits its search path and provider settings. MSYS installs need a
Windows executable or npm `.cmd` shim, as shell aliases and functions do not carry over.

**Tools → Import sessions** (also **Import a session** on the New workspace page and in the palette) lists conversations of Claude Code, Codex, OpenCode, Pi, Copilot and
others on the daemon's host that Paseo lacks, latest first. Search, or limit
them to one agent or the open workspace.

- **Import** turns a session into an agent and opens it, in the workspace of its folder or a
  new one.
- Ticked sessions import one at a time; **Stop** keeps the rest ticked.
- Keyboard: arrows choose, Space ticks, Enter imports.
- Sessions from `/tmp`, `.cache` and other temporary or cache folders show only after
  you tick **Temporary folders**, which `tpui` remembers.
- Sessions started from Paseo are excluded: archived agents, Paseo-managed workspaces and worktrees
  under `~/.paseo`, and Paseo-enveloped prompts.

**Settings → Plugins** turns the page off.

![Sessions of Claude Code, Codex and OpenCode, two of them ticked](../images/screenshots/tpui-import.png)

### Agents and changes

- Ctrl+Shift+I opens the next agent needing attention without answering a request.
- Ctrl+Alt+Enter sends a text reply and advances. On macOS, use Command instead of Ctrl.
- Right-click an agent and choose **Open beside conversation** to compare two chats.
- In **Changes**, click a file for its diff over the window. Esc or a click outside closes it.
- **Disk**, beside **Changes**, lists the repository's git worktrees with size, last use
  and who works in them, then files that the workspace's agents left in `/tmp`,
  `/var/tmp`, `.scratch`, `~/.scratch`, `~/.cache` and Antigravity scratch folders,
  largest first. A `~/.cache` folder counts if an agent named it within an hour of its creation, except
  shared tool caches such as `uv`. Click a row to open its workspace or agent. The tab needs a
  local daemon.
- **Processes**, beside **Disk**, lists processes spawned by agents in the current workspace. It groups
  processes by agent by default and collapses repeated identical siblings into expandable groups. Filter
  by command, PID or `:port`, toggle **All**, **Active** or **Ports**, sort by **CPU**, **RAM**,
  **Name** or **Ports**, switch between **By agent** and **Tree**, or expand and collapse all groups.
  Click a process to inspect its raw command line, PID, PPID, folder, uptime and ports, or end a
  process, tree, group or agent's spawned processes after confirming.
- Click a workspace diff line to append its location and text to the draft;
  add feedback and repeat before sending. **Turn edits** shows patches
  recorded by tools in one turn. The arrows switch turns.

**Execution timeline** below a prompt shows the turn's messages, tool calls and
failures; select one to jump to it. An event with only one timestamp is a milestone. **Reply details** shows provider-reported metrics
on completed turns. The gauge opens **Turn statistics** and available session totals.
The context meter marks where each provider compacts context, and **?** in the sidebar footer
shows live latency, layout time and network protocol.

| Changes beside the conversation | Subscriptions and their limits |
|---|---|
| ![Changed files in a side panel](../images/screenshots/tpui-changes.png) | ![Usage of each account](../images/screenshots/tpui-subscriptions.png) |

| Task board | Schedules and heartbeats |
|---|---|
| ![Agents in columns by what they need](../images/screenshots/tpui-tasks.png) | ![Agents that run on a timer](../images/screenshots/tpui-schedules.png) |

## Agent arena

In **Tools → Agent arena**, write a question and pick provider and model for agent A,
agent B and the judge, who gets the question and both answers. Outside a workspace, choose one as well.
All three share the workspace with their normal permissions; the
prompts ask for written answers only. Runs can incur provider charges. The round stays in
the current client, its chats in the workspace, titled with role and question.
The verdict comes first. **Show all** expands a long answer.

The round plays as a duel among **Gladiators**, **Pirates**, **Samurai**,
**Space** or **Wild West**. Written text strikes, thinking charges, and each
tool call is a special move with the tool's name. Damage, HP and MP are decoration. The
first line of the judge's reply names the winner; the loser goes to the lions, sharks,
dragons, aliens or crocodiles. After a tie both live. The picture flashes and shakes: turn off
**Settings → Motion → Animate the interface** for a still one, or hide duel and sounds with the image button in the
header. **Zen mode** also hides them without changing that preference.

The arena starts muted. The speaker button in the header enables fighters,
announcer, crowd and battle effects; without animation, only the result and
the crowd's reaction sound.

New arenas, and all arenas after a restart, start with the providers, models and sound used last. All share the
duel setting.

Before a round the picture can be clicked: poke a fighter, pet a beast, ask the judge. It hides
nine secrets; something happens when you find them all.

![A samurai has won a round. The verdict and both answers follow below the duel](../images/screenshots/tpui-arena.png)

## Spydr

**Tools → Spydr** takes a task too large for one agent. Describe it and choose
a workspace. An agent decides whether and how to split it, subtasks can split again,
and workers do the parts. Another agent reviews each result and can send it back with notes.
Subtask results merge into their parent, and you approve the last one. The run
is a web with each agent as a spider at its task. Click a task, or move with the arrow keys, for its result, review and
chats.

The form sets agents at once, workers per task and tasks per run:
4, 1 and 40 by default, on up to three levels. The number of agents can change
during a run. Agents share the workspace folder with their normal
permissions and can incur provider charges. Several workers on one task are told to reply
without changing files. New agents start only while TPUI is open; an interrupted run continues
when you reopen it. Chats of finished agents are archived unless **Keep chats** is on.
**Settings → Plugins** turns Spydr off.

![A task split into subtasks in a spider web, with a spider for each agent at work](../images/screenshots/tpui-spydr.png)

## Resources and cleanup

**Resources** shows CPU, memory, disk, network and database activity and every process
started by agents, terminals and scripts, by project and agent, in Simple, Standard
and Expert views. Other tabs cover disk space per project, filesystem and SQLite statistics,
leftover systemd units and scratch files, agents' sessions and memories, and
cleanup. The menu beside **Refresh** limits the CPU of the daemon and its agents
([limits](daemon.md#memory-and-cpu-limits)).

![Processes of each agent with their CPU, memory and disk use](../images/screenshots/tpui-resources.png)

**Cleanup** needs the `paseo-cleanup` plugin. It lists silent subagents, and what agents
started over an hour ago and still runs on this computer, except their MCP servers. Click a
subagent or agent to open its chat.

It also lists agents and workspaces idle for seven days and projects without
workspaces, to archive or remove singly or all at once. Pinned, open and busy ones are left
out. Worktrees with uncommitted changes or commits missing from their base branch are listed
separately with the reason and cannot be archived there. Once an idle agent's subagents
ended, it reloads; if ending them fails, they stay listed with the error.

## Statistics

**Statistics** counts tokens of Claude Code, Codex, OpenCode, Antigravity and microagent
on this computer, their cost at API list prices, and lines
written with edit tools, by model, thinking level, provider, project,
agent or subagent. A calendar shows the last year. **Your favorites** are the agent,
model, project, weekday and hour with the most requests, and the prompt you sent most often
through Paseo, ignoring prompts from other agents, schedules and restarts. Click a day, row
or favorite agent, model or project to filter by it.

The first look reads all transcripts and Paseo's history, which can take minutes; an open TPUI
then refreshes every five minutes. Counts live in
`~/.local/state/tpui/statistics.db` and survive deleting `~/.claude`, `~/.codex`, or the
folder of a subscription account or other agent (open the page first to include the last minutes).
It stores a prompt's text from the second time you send it. **Settings → Plugins**
turns the page off.

Prices come from models.dev. The open page replaces a list a week old or older by itself; **Update prices**
does so at once. No usage data is sent. A model that left the
list keeps its last price.

![Cost per day, favorites, a calendar of activity and totals for 30 days](../images/screenshots/tpui-statistics.png)

## Budgets and voice

**Settings → Budgets** sets token and USD limits per agent session (default
unlimited). TPUI warns when reported usage reaches one and can request that the turn
stop. This needs a connected client, and providers may omit, round or delay
totals, so spending can exceed the limit.

**Settings → Voice** sets the hold-Space dictation delay in empty message boxes (default 2.0 s) and
the daemon's dictation and voice-mode models: local
(`sherpa-onnx` and `transcribe.cpp` GGUF, which you can download or remove) or OpenAI-compatible endpoints, the compute device
(`Auto`, `GPU`, `CPU`), and one-click presets backed by benchmarks.

## Plugins and YOLO mode

**YOLO mode** in the sidebar controls built-in auto-approval; its switch in
**Settings → Plugins** removes that UI. Turn it on for 15 minutes, 30 minutes,
1 hour, or **Until turned off**; the page shows the time left, with **Add 15 min** and **Keep on**.
Requests after that wait for you. `/yolo` asks to turn it on, `/yolo off` turns
it off, `/yolo log` opens the page. If an installed `paseo-yolo` is on in the daemon, the page
says so and can turn it off. For that plugin's UI, open its
row there, choose **Plugin UI**, select **Turn on** to run compiled plugins, and compile it
if prompted.

**Settings → Plugins → Browse** searches the daemon’s registry by name, author
or category. Select **Install**, review the source, then **Trust and install**. Plugins run
with the daemon’s permissions.

**Aliases** needs the `paseo-alias` plugin and lists your slash commands, with a search from
six on. An alias is listed once the plugin stored it. If saving fails, or another app changed
the aliases meanwhile, your text stays in the form with the reason. In a chat, use
`/alias add <name> <text>`, `/alias remove <name>` and `/alias list`.

With `paseo-daybreak`, the New workspace page has the **Daybreak** switch for Codex, even with
**Plugin UI**. Other message box items of compiled plugins appear only in chats.
`nested-workspaces` changes only Paseo's web page, so with either UI this app nests projects
in its own sidebar.

**Subscriptions** shows the accounts of `paseo-subscriptions` with their limits. **Add account** signs
in to Claude, Codex, Grok Build, Antigravity or Muse Code. An account's menu signs in again,
renames, removes, or uses a banked reset after asking. API keys, Azure, Bedrock and Vertex
accounts, proxies, shared session folders and account order are only on the plugin's own page.

**Settings → Plugins** lists the daemon's plugins, failed ones first with their error. The
drawing beside each shows which parts of the window it adds to. Click a row to list them,
choose the UI, open the plugin's page, read its log, or restart or remove it.

## Bug reports

**Bug reports** captures crash logs and can start an agent to triage the crash, file a
GitHub issue, or prepare a fix and pull request in `~/turbopaseo-bugs`. It uses your most used agent, model
and thinking level; the agent asks questions in its chat. **Find the cause**
in the question after a crash starts the agent and opens the report with its progress.
**Report a bug** in **Tools → Bug reports** starts the same flow from your description and
screenshots.

### Automation levels and publishing

**Settings → Bug reports** sets how far it goes: **Triage**, **Issue**, **Pull
request** or **Full auto**. Finding the cause can ask first or run automatically; each later
step can be disabled.

- TPUI, not the agent, publishes, after stripping secrets and personal data.
- Its confirmations show the exact text and diff.
- Pull requests are drafts until you click **Ready for review**.
- Even **Full auto** asks if the agent is unsure of the cause or
  saw no simple fix, the bug was not reproduced, a check failed, or the change touches build files.
- When work stops before a pull request, the report still offers the next step, even one that settings
  leave out; a step that cannot start explains what it needs.
- Screenshots go only to the agent; TPUI cannot redact private content in images.

### Sandbox boundaries

- **Claude Code** runs in a sandbox: commands have no network, edit only the bug checkout
  and cannot read the rest of your home folder except build tools. The agent asks before
  reaching an outside host or file, even in YOLO mode; **Full auto** always denies this.
  It needs Paseo 0.21 or newer, plus `bubblewrap` and `socat` on Linux. Broader rules
  in your Claude settings still apply.
- **Codex and other agents** cannot be sandboxed: TPUI asks before starting one, and it
  has the permissions of its active mode.
- **Settings → Bug reports → Sandbox** turns sandboxing off.

### Crash detection and prerequisites

- A recurring crash keeps its Bug ID. TPUI does not ask about crashes that
  have an open pull request or were dismissed with **Don’t ask again**.
- The page lists missing prerequisites (such as Git, Rust, a signed-in
  [GitHub CLI](https://cli.github.com)) with setup commands.
- The daemon must run on this computer. TPUI asks about its fatal crashes at the next startup. On Windows,
  only panics are logged, not native-code faults.
- Daemon crashes are detected on reconnect, only from `daemon.log` in the daemon folder.
  Their fix starts only when you click **Write a fix**
  (even in **Full auto**), changes only this repository's parts of the daemon, and never opens a
  pull request for the `paseo` submodule.
- Turn Bug reports off in its settings or in **Settings → Plugins**.

![A fix that waits for approval, with its files and the text of the pull request](../images/screenshots/tpui-bug-reports.png)

## Ambient views

### Stroll

**Stroll** (Ctrl+Shift+P) puts your agents on a promenade: running ones walk, idle ones doze on
a bench, finished ones wait with a balloon. Click an agent to open it.

![Agents walking and dozing on a promenade by the sea](../images/screenshots/tpui-stroll.png)

### Vibe mode

**Vibe mode** (Ctrl+Shift+J) fills the screen with a record your agents play. Each agent has
a groove and typeface; its actions become notes. The pointer bends the light around
the record. Old captions drift away while the current one stays.
A repeating phrase means an agent has a question (**J** goes to it), a resolving chord
a finished turn, silence that nobody is working.
Hold Space to talk to the chosen agent through Paseo's dictation and let go to send; a short tap
keeps the microphone open until Enter. Music plays at half level meanwhile.
Your words stand below the record, fly into its label when you let go, and make
it pulse once sent. Every other message box takes dictation with Ctrl+D or its
microphone button. With the built-in YOLO UI, Vibe mode turns auto-approval on at entry and
off at exit if it turned it on.

Choose a sound in the top bar, or cycle through nine styles with **S**; they crossfade
over two seconds. Vibe plays [recorded notes](../../native/tpui/assets/instruments) and synthesizes
other instruments locally. macOS and Windows use the default sound devices
and need no other program; Linux uses the programs of PipeWire, PulseAudio or ALSA, or
FFmpeg. macOS asks once for microphone access.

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

All styles except Classic follow local **Resources**: CPU adds
accents, memory widens the stereo field, disk activity adds echo. **Sync to Resources**
in the sound menu turns this off. **V** changes mood, key and tempo.

**P** or **Potato** switches between the record and a
[low-power front panel](../images/screenshots/tpui-vibe-potato.png), black on dark themes and cream on light ones.
Click an agent's name or numbered paddle to
select its lamp column, and the hex display to freeze or resume its activity buffer.
Vibe remembers panel, sound and sync.

Both views show ten agents: **[** and **]** step through agents, **Page Up**
and **Page Down** switch banks. Music and rim marks cover the other
banks too. Simultaneous notes share up to four voices per grid step, two in Focus; questions
and failures take priority.

![A record with a groove for each agent and a mark for everything it did](../images/screenshots/tpui-vibe.png)

### Agent graph

**Agent graph** shows all agents as a galaxy around you, in 3D or 2D. Each project is a system;
a longer history makes a larger planet, a working agent shines as a star,
and each message between agents is a comet. Click an agent for its figures and whom it
wrote to; Space replays the growth. The filter button shows one project alone
with its own counts and time line. Agents once read stay in
`~/.local/state/tpui/agent-graph.db`, even after their folders are deleted or Paseo no
longer lists them; the 2,000 last active are shown.

![Agents as planets and stars, joined by the messages between them](../images/screenshots/tpui-graph.png)

## Appearance and motion

The palette icon at the bottom of the sidebar previews themes on hover;
click to save, Esc to cancel. **Settings → Appearance** has them too. **Afterburner** pairs navy panels with amber buttons and ice-blue links.

**Windows 2000** (`tpui --theme win2k`) has its own window controls, menu and status bars, beveled controls, scroll arrows
and the icons of [win2kcss](https://github.com/maci0/win2kcss).

![A conversation and its changes in the Windows 2000 theme](../images/screenshots/tpui-windows-2000.png)

**Windows Vista Aero** (`tpui --theme vista-aero`) has a dark sapphire backdrop with teal and emerald Aurora ribbons, diagonal glass streaks and split glossy chrome. **macOS Liquid Glass** (`tpui --theme liquid-glass`) has luminous frosted crystal surfaces, soft optical bokeh, iridescent specular rims and capsule controls.

| Windows Vista Aero | macOS Liquid Glass |
|---|---|
| ![A conversation and its changes in the Windows Vista Aero theme](../images/screenshots/tpui-vista-aero.png) | ![A conversation and its changes in the macOS Liquid Glass theme](../images/screenshots/tpui-liquid-glass.png) |

Double-click the edge of a side panel, such as the sidebar or explorer, to fit it to the texts in
view.

Panels slide, folds open, rows, tabs and streaming conversations glide, and themes open like a curtain from the pointer. A light circles the message box of a working agent and closes into a ring when the turn ends: green when done, amber for a question, red for a failure. Changes are in place and clickable from the first frame. **Settings → Motion** disables animation.

While something moves, the window is drawn once per display refresh. Turning off **Settings → Appearance → VSync** draws a focused window as often as the computer can, at once; it uses more power and may tear. With `--renderer glow` it needs a restart and has no effect on Wayland. **Settings → Appearance → Max FPS** (`Uncapped`, presets, or 15 to 1000 FPS) limits animated repaints without waking idle frames or delaying input; with VSync, the lower of cap and refresh rate applies.

**Zen mode** (Ctrl+Shift+H, the leaf at the top right, **Settings → Appearance** or the command palette, Ctrl+K) turns the whole window grey, pictures and browser pages included, and still. Spinners, pulses, the text cursor and scrolling stop moving. The empty page loses its turbine, the sidebar its traffic graph, Agent arena its duel, and Vibe Mode keeps to the Potato panel. Failed, rate limited, finished and idle agents get marks of different shapes instead of coloured dots. Theme and motion settings return when you turn it off. Browser pages still play their own animations.

Tabs open when the mouse button goes down. On Linux with an unlimited `ulimit -l`, the app keeps its
memory out of swap, for fast switching under memory pressure, until it uses more than a sixteenth of physical memory.

## Daemon settings

**Settings** also change the daemon, for everyone connected to it: which providers can start, their
own settings (such as Antigravity's **Queued messages** mode), agents' tools, what happens to
agents after a restart or an idle hour, and a system prompt for all.
