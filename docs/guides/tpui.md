# TPUI

TPUI is a full, fresh native Rust rewrite of the Paseo desktop interface (`egui`/`wgpu`, not an Electron or WebView wrapper), currently in development. Connect it to an existing Paseo 0.23.0, Paseo Bun, or TurboPaseo native daemon to manage workspaces, agents, diffs, terminals, and embedded browser tabs. The screenshots below show demo data.

[Install](#install-or-build) · [Setup](#setup-wizard) · [Connect](#connect-to-a-daemon) · [Workspaces](#workspaces-and-agents) · [Import sessions](#importing-sessions) · [Resources](#resources-and-cleanup) · [Plugins](#plugins-and-yolo-mode) · [Bug reports](#bug-reports) · [Ambient views](#ambient-views) · [Appearance](#appearance-and-motion)

## Install or build

On Linux x64, [`tp`](daemon.md#installation) installs TPUI alongside the native daemon. The Linux client needs Vulkan or OpenGL, and Wayland or X11. To use TPUI by itself, choose a [release](https://github.com/maci0/turbopaseo/releases) for your platform.

- `tpui-linux-x64` needs glibc 2.28 or newer. Make it executable and run it.
- `tpui-linux-x64.AppImage` needs glibc 2.28 or newer. Make it executable and start it.
- `tpui-linux-x64.flatpak` installs with `flatpak install --user <file>` and starts with
  `flatpak run io.github.maci0.tpui`. See [Flatpak differences](../../native/tpui/linux/README.md#flatpak).
- `tpui-macos.dmg` is for Apple silicon and Intel with macOS 13 or newer. The app is not
  notarized: after the first start fails, allow it in **System Settings → Privacy & Security**.
- `tpui-windows-x64.exe` is for 64-bit Windows 10 or newer and needs no installation. It is not
  signed: if Windows holds back the first start, choose **More info → Run anyway**. Keep it in a
  folder that you may write to, not in `Program Files`, or it cannot update itself.

Standalone downloads update themselves. They check GitHub
for a newer release 10 seconds after they start and then every 6 hours, compare the download with its
SHA-256 sum, install it and restart once you pause. **Settings → Updates** turns off each step. What
`tp` installed waits for `tp update`, and a build of your own never replaces itself.

To build the client from [source](../../native/tpui), run `make tpui` with Rust 1.98 and Zig 0.17 or newer. The binary is `builds/tpui/tpui`. Run `make tpui-check` for tests or `make tpui TPUI_PGO=1` for a [profile-guided build](../performance/performance.md#profile-guided-build) in two passes.

[TPUI mobile](../../native/tpui/mobile/) shares the Rust protocol with native iOS and Android clients.
The [macOS app](../../native/tpui/macos/) links the desktop client into a Swift AppKit shell.

## Setup wizard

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

## Connect to a daemon

If your daemon is running, open TPUI. Otherwise, start one daemon.

- [Native daemon](daemon.md#commands) (experimental) with `tp start`
- Regular [Paseo](https://github.com/getpaseo/paseo): `paseo daemon start`
- [Paseo Bun](https://github.com/maci0/paseo-bun) (archived): `paseo-bun daemon start`

A local build connects to port 6767 with this command.

```sh
./builds/tpui/tpui --url ws://127.0.0.1:6767/ws
```

Use `tpui` in place of `./builds/tpui/tpui` if the binary is on your PATH. For a daemon on
another host or port, pass its WebSocket URL to `--url`. `tpui` keeps the tabs, tab groups and splits
of each daemon and shows them again when you switch back.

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

Press **Ctrl+\`** to slide the workspace's Quick Terminal down over the page and again to slide it back up.
The backtick key alone does the same while neither a text field nor a terminal has the focus. Its shell keeps
running until `exit`. It is dark and slightly see-through in every theme. Each workspace can have one
Quick Terminal. If **Settings → Plugins** turns it off, its shell shows as a tab.

## Skills

In **Settings → Skills**, use **Install TPUI skills** to install these skills on your computer, or
**Install Paseo skills** to install the selected Paseo skills on the connected daemon:

- [tpui-tabbar](../../native/tpui/skills/tpui-tabbar/SKILL.md) organizes the open tabs in groups.
- [tpui-plugin](../../native/tpui/skills/tpui-plugin/SKILL.md) makes the UI of Paseo plugins work in TPUI. It
  needs Bun, Node.js and a checkout of this repository.
- [paseo-tidy](../../native/tpui/skills/paseo-tidy/SKILL.md) gives projects, workspaces and agents on all
  online hosts clear names, and adds missing project icons. It needs Bun.
- [tpui-bug-triage](../../native/tpui/skills/tpui-bug-triage/SKILL.md) finds the cause of a TPUI bug, and
  [tpui-bug-fix](../../native/tpui/skills/tpui-bug-fix/SKILL.md) fixes it. **Bug reports** gives both to its agents.

On Linux and macOS, you can also install the TPUI skills with
`tpui tabbar install-skill "$HOME/.agents/skills"`. Reload your agent's skills after installation.

## Workspaces and agents

![A conversation with its tool calls, tasks and background work](../images/screenshots/tpui-chat.png)

**Inbox** lists agents waiting for input, failures, rate limits and unread results. Its count
excludes finished work. When only unread results remain, **Finished** shows their count.
**Working** lists running agents. Expand **Tools** for tasks, schedules, resources and statistics.
Turn off pages you do not use in **Settings → Plugins**. Schedules still run while their page is off.

### Workspace board

Open **Board** in the right pane to share updates in the current workspace. Start a post
with `@handle` to queue a turn for an agent. **Members** lists the available handles.
Shift+Enter starts a new line, and a post has up to 4000 characters.
Posts are grouped by day and author. **to** names the agents that a post notified, and a line marks
what is new since your last visit. Scroll up to stop following. **Latest** goes back and counts the
posts that came in meanwhile. Click a post to read all of it. The board keeps the last 250 posts of a
workspace and deletes older ones, so search covers only those.
**Install Paseo skills** includes [paseo-board](https://github.com/maci0/paseo/blob/0.23.0-tp/skills/paseo-board/SKILL.md),
a companion to the Paseo orchestration skill.

![Workspace board in the right pane showing posts grouped by day and author, @mentions, and a New divider](../images/screenshots/tpui-board.png)

### Finding a workspace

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

### Importing sessions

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
- Sessions that ran in `/tmp`, `.cache`, and other temporary or cache folders are left out until
  you tick **Temporary folders**. `tpui` remembers the choice.
- Sessions started from Paseo — including archived agents, Paseo-managed workspaces and worktrees
  under `~/.paseo`, and Paseo-enveloped prompts — are excluded.

The page is also behind **Import a session** on the New workspace page and in the palette. Turn it off
in **Settings → Plugins**.

![Sessions of Claude Code, Codex and OpenCode, two of them ticked](../images/screenshots/tpui-import.png)

### Agents and changes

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

| Changes beside the conversation | Subscriptions and their limits |
|---|---|
| ![Changed files in a side panel](../images/screenshots/tpui-changes.png) | ![Usage of each account](../images/screenshots/tpui-subscriptions.png) |

| Task board | Schedules and heartbeats |
|---|---|
| ![Agents in columns by what they need](../images/screenshots/tpui-tasks.png) | ![Agents that run on a timer](../images/screenshots/tpui-schedules.png) |

## Agent arena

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
**Settings → Motion → Animate the interface** for a still one, or use the image button in the
header to hide the duel visualization and its sounds altogether. Visualizations are also off
automatically in **Zen mode** without changing your saved preference.

The arena is muted at first. Use the speaker button in the header to hear the fighters,
announcer, crowd and battle effects. With animation off, you hear only the result and
the crowd's reaction.

A new arena starts with the providers, models and sound you used last. After a restart, every
arena does. All arenas share the setting of the duel.

Before a round the picture can be clicked: poke a fighter, pet a beast, ask the judge. It hides
nine secrets, and something happens when you find them all.

![A samurai has won a round. The verdict and both answers follow below the duel](../images/screenshots/tpui-arena.png)

## Spydr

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

![A task split into subtasks in a spider web, with a spider for each agent at work](../images/screenshots/tpui-spydr.png)

## Resources and cleanup

**Resources** shows CPU, memory, disk, network and database activity alongside every process
started by agents, terminals and scripts, grouped by project and agent with Simple, Standard
and Expert views. Other tabs list disk space per project, filesystem and SQLite storage stats,
leftover systemd units and scratch files, the sessions and memories of agents, and what to
clean up. The menu beside **Refresh** limits the CPU of the daemon and its agents
([limits](daemon.md#memory-and-cpu-limits)).

![Processes of each agent with their CPU, memory and disk use](../images/screenshots/tpui-resources.png)

**Cleanup** needs the `paseo-cleanup` plugin. It lists subagents that went silent, and what agents
started over an hour ago and still runs on this computer, without their MCP servers. Click a
subagent or an agent to open its chat.

The page also lists agents and workspaces without activity for seven days, and projects without
workspaces. Archive or remove them one at a time or all at once. Pinned, open and busy ones are left
out. A worktree with uncommitted changes or commits that are not on its base branch is listed
separately with the reason and cannot be archived there. After the subagents of an idle agent
ended, that agent reloads. If ending them fails, they stay in the list with the error.

## Statistics

**Statistics** counts the tokens that Claude Code, Codex, OpenCode, Antigravity and microagent
used on this computer, what those tokens would cost at API list prices, and the lines that agents
wrote with their edit tools. Break the numbers down by model, thinking level, provider, project,
agent or subagent. A calendar shows the activity of the last year. **Your favorites** are the agent,
model, project, weekday and hour with the most requests, and the prompt that you sent most often
through Paseo (prompts from other agents, schedules and restarts are left out). Click a day, a row
or a favorite agent, model or project to see only that.

The first look reads all transcripts and the history of Paseo, which can take several minutes; after
that, TPUI refreshes them every five minutes while open. Counts are kept in
`~/.local/state/tpui/statistics.db`, so they stay when you delete `~/.claude`, `~/.codex`, or the
folder of a subscription account or another agent (open the page first to include the last minutes).
The text of a prompt is kept there from the second time that you send it. **Settings → Plugins**
turns the page off.

The app has a list of prices from models.dev. When that list is a week old or older and the page is
open, the app downloads the current one by itself. No usage data is sent. A model that has left the
list keeps its last price. **Update prices** on the page downloads the list at once.

![Cost per day, favorites, a calendar of activity and totals for 30 days](../images/screenshots/tpui-statistics.png)

## Budgets and voice

**Settings → Budgets** sets token and USD limits per agent session. Both default to
unlimited. TPUI warns when reported usage reaches a limit and can request that the active
turn stop. Monitoring requires a connected client. Providers may omit, round or delay
totals, so spending can exceed the limit.

**Settings → Voice** sets the hold-Space dictation delay in empty message boxes (default 2.0 s) and
configures dictation and voice-mode speech models on the daemon. Switch between local models
(`sherpa-onnx` and `transcribe.cpp` GGUF) and OpenAI-compatible endpoints, choose a compute device
(`Auto`, `GPU`, or `CPU`), apply benchmark-backed scenario presets in one click, and download or
remove local models.

## Plugins and YOLO mode

Open **YOLO mode** in the sidebar to control built-in auto-approval. Its switch in
**Settings → Plugins** removes the built-in UI. When you turn it on, choose 15 minutes, 30 minutes,
1 hour, or **Until turned off**; the page shows the time left, with **Add 15 min** and **Keep on**.
Requests that arrive after the time is up wait for you. `/yolo` asks to turn it on, `/yolo off` turns
it off, and `/yolo log` opens the page. If an installed `paseo-yolo` is on in the daemon, the page
says so and can turn it off. To use the UI of an installed `paseo-yolo`, open its
row there, choose **Plugin UI**, select **Turn on** to run compiled plugins, and compile the plugin
if prompted.

Open **Settings → Plugins → Browse** to search the connected daemon’s registry by name, author,
or category. Select **Install**, review the source, then choose **Trust and install**. Plugins run
with the daemon’s permissions.

**Aliases** needs the `paseo-alias` plugin. Its page lists your slash commands, with a search from
six on. An alias is in the list once the plugin stored it. If saving fails, or the aliases changed
in another app meanwhile, your text stays in the form with the reason. In a chat,
`/alias add <name> <text>`, `/alias remove <name>` and `/alias list` do the same.

With `paseo-daybreak`, the New workspace page has the **Daybreak** switch for Codex, also when the
plugin is set to **Plugin UI**. Other message box items of compiled plugins are only in chats.
`nested-workspaces` changes only the web page of Paseo, so with either UI this app nests the projects
in its own sidebar.

**Subscriptions** shows the accounts of `paseo-subscriptions` with their limits. **Add account** signs
in to Claude, Codex, Grok Build, Antigravity or Muse Code. The menu of an account signs in again,
renames or removes it, or uses a banked reset after asking. API keys, Azure, Bedrock and Vertex
accounts, proxies, shared session folders and the order of accounts are only on the plugin's own page.

**Settings → Plugins** lists the plugins of the daemon, failed ones first with their error. The
drawing beside each plugin shows which parts of the window it adds to. Click a row to list them,
choose which UI the app shows, open the plugin's page, read its log, or restart or remove it.

## Bug reports

**Bug reports** captures crash logs and optionally starts an agent to triage the crash, file a
GitHub issue, or prepare a fix and pull request in `~/turbopaseo-bugs`. It selects the agent, model,
and thinking level you use most; if the agent has a question, it asks in its chat. **Find the cause**
in the question after a crash starts the agent and opens the report, which shows its progress. Use
**Report a bug** in **Tools → Bug reports** to start the same flow from your own description and
screenshots.

### Automation levels and publishing

Choose how far the workflow goes in **Settings → Bug reports**: **Triage**, **Issue**, **Pull
request**, or **Full auto**. Finding the cause can ask first or run automatically, and each later
step can be disabled individually.

- TPUI—not the agent—handles publishing and strips secrets and personal data first.
- When TPUI asks for confirmation, it shows the exact text and diff before publishing.
- Pull requests open as drafts until you click **Ready for review**.
- Even in **Full auto**, TPUI still asks before proceeding if the agent is unsure of the cause or
  saw no simple fix, the bug was not reproduced, a check failed, or the change touches build files.
- When work stops before a pull request, the report still offers the next step even when settings
  leave it out; a step that cannot start yet explains what it needs.
- Screenshots go only to the agent; TPUI cannot redact private content inside images.

### Sandbox boundaries

- **Claude Code** runs in a sandbox: commands have no network access, can edit only the bug checkout
  folder, and cannot read the rest of your home folder except build tools. The agent asks before
  reaching an outside host or file (including in YOLO mode), and **Full auto** always denies those
  requests. This requires Paseo 0.21 or newer, plus `bubblewrap` and `socat` on Linux. Broader rules
  in your own Claude settings still apply.
- **Codex and other agents** cannot be sandboxed, so TPUI asks before starting one and the agent
  runs with the permissions of its active mode.
- Turn **Sandbox** off in **Settings → Bug reports** to disable sandboxing.

### Crash detection and prerequisites

- Each crash receives a stable Bug ID across recurrences. TPUI skips prompting for crashes that
  already have an open pull request or were dismissed with **Don’t ask again**.
- The **Bug reports** page lists missing prerequisites (such as Git, Rust, and a signed-in
  [GitHub CLI](https://cli.github.com)) with setup commands.
- The daemon must run on this computer. Fatal TPUI crashes prompt on the next startup. On Windows,
  only panics are logged, not native-code faults.
- Paseo daemon crashes are detected from `daemon.log` in the daemon folder on reconnect; logs stored
  elsewhere are not detected. A fix for a daemon crash starts only when you click **Write a fix**
  (even in **Full auto**), changes only what this repository has of the daemon, and never opens a
  pull request for the `paseo` submodule.
- Turn Bug reports off in its settings or in **Settings → Plugins**.

![A fix that waits for approval, with its files and the text of the pull request](../images/screenshots/tpui-bug-reports.png)

## Ambient views

### Stroll

**Stroll** (Ctrl+Shift+P) takes your agents to the promenade. Running ones walk, idle ones doze on
a bench, and one that finished waits for you with a balloon. Click an agent to open it.

![Agents walking and dozing on a promenade by the sea](../images/screenshots/tpui-stroll.png)

### Vibe mode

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

Choose a sound in the top bar or press **S** to cycle through nine styles. They crossfade
over two seconds. Vibe plays [recorded notes](../../native/tpui/assets/instruments) and synthesizes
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
[low-power front panel](../images/screenshots/tpui-vibe-potato.png), black on dark themes and cream on light ones.
Click an agent's name or numbered paddle to
select its lamp column. Click the hex display to freeze or resume its activity buffer.
Vibe remembers the panel, sound and sync settings.

Both views show ten agents at a time. Use **[** and **]** to step through agents or **Page Up**
and **Page Down** to switch banks. The music and the marks along the record's rim follow the other
banks too. Simultaneous notes share up to four voices per grid step, or two in Focus. Questions
and failures take priority.

![A record with a groove for each agent and a mark for everything it did](../images/screenshots/tpui-vibe.png)

### Agent graph

**Agent graph** shows all agents as a galaxy around you, in 3D or 2D. Each project is a system of
its own, and the longer an agent's history, the larger its planet. A working agent shines as a star,
and a comet flies for every message between agents. Click an agent for its figures and whom it
wrote to, or press Space to replay how it all grew. The filter button shows one project without the
others, with its own counts and time line. Agents that the graph has read are kept in
`~/.local/state/tpui/agent-graph.db`. They stay in it when their folders are deleted or Paseo no
longer lists them, and the 2,000 that were active last are shown.

![Agents as planets and stars, joined by the messages between them](../images/screenshots/tpui-graph.png)

## Appearance and motion

Choose **Windows 2000** in **Settings → Appearance** or start `tpui --theme win2k`.
This theme uses its own window controls, menu and status bars, beveled controls, scroll arrows
and the icons from [win2kcss](https://github.com/maci0/win2kcss).

![A conversation and its changes in the Windows 2000 theme](../images/screenshots/tpui-windows-2000.png)

Double-click the edge of the sidebar, the explorer or another side panel to fit it to the texts in
view.

Open the palette icon at the bottom of the sidebar and hover over a theme to preview it.
Click to save or press Esc to cancel. **Afterburner** pairs navy panels with amber buttons and ice-blue links.

Choose **Windows Vista Aero** (`tpui --theme vista-aero`) for a dark sapphire backdrop with teal and emerald Aurora ribbons, diagonal glass streaks, and split glossy chrome. Choose **macOS Liquid Glass** (`tpui --theme liquid-glass`) for luminous frosted crystal surfaces, soft optical bokeh, iridescent specular rims, and capsule controls.

| Windows Vista Aero | macOS Liquid Glass |
|---|---|
| ![A conversation and its changes in the Windows Vista Aero theme](../images/screenshots/tpui-vista-aero.png) | ![A conversation and its changes in the macOS Liquid Glass theme](../images/screenshots/tpui-liquid-glass.png) |

Panels slide, folds open and close, rows and tabs glide into place, conversations glide as text streams in, and themes open like a curtain from the pointer. While an agent works, a light circles its message box. It closes into a ring when the turn ends: green when done, amber for a question, red for a failure. Changes are in place and clickable from the first frame. Disable animation in **Settings → Motion**.

While something moves, the window is drawn once per refresh of the display. Turn off **Settings → Appearance → VSync** to draw a focused window as often as the computer can. It applies at once, uses more power and may tear. With `--renderer glow` it needs a restart and has no effect on Wayland. Set **Settings → Appearance → Max FPS** (`Uncapped`, presets, or a custom cap from 15 to 1000 FPS) to limit animated repaints without waking idle frames or delaying input; with VSync on, the display refresh rate also caps presented frames, while lower caps still apply.

**Zen mode** (Ctrl+Shift+H) shows the whole window in shades of grey, pictures and browser pages included, and holds it still. Spinners, pulses, the text cursor and scrolling stop moving, the empty page loses its turbine, the sidebar its traffic graph and Agent arena its duel visualization, Vibe Mode keeps to the Potato panel, and a failed, rate limited, finished or idle agent has a mark of its own shape instead of a coloured dot. Turn it on with the leaf at the top right, in **Settings → Appearance** or from the command palette (Ctrl+K). Your theme and motion settings return when you turn it off. Pages in the browser still play their own animations.

Tabs open when the mouse button goes down. On Linux with an unlimited `ulimit -l`, the app keeps its
memory out of swap, so that switching stays fast while other programs need the memory. It stops doing
so when it uses more than a sixteenth of the physical memory.

## Daemon settings

**Settings** also change the daemon: which providers can be started and their provider-specific
settings (such as Antigravity's **Queued messages** mode), which tools agents get, what happens to
them after a restart or an idle hour, and a system prompt for all of them. Everyone connected to
that daemon gets the change.
