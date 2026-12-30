# TPUI

Connect to a Paseo daemon, start agents and review their work beside a terminal or browser. TPUI is a native Rust desktop built with fastframe, egui and wgpu. Screenshots use demo data.

[All documentation](../README.md) · [Daemon guide](daemon.md) · [Mobile clients](../../native/tpui/mobile/)

| Task | In this guide |
| --- | --- |
| Start | [Install or build](#install-or-build) · [Setup wizard](#setup-wizard) · [Connect](#connect-to-a-daemon) · [Compatibility](#daemon-compatibility) · [Switch runtimes](#local-daemon-control) |
| Navigate | [Workspaces and agents](#workspaces-and-agents) · [Find a workspace](#finding-a-workspace) · [Sweep](#sweep) · [Import sessions](#importing-sessions) · [Review changes](#agents-and-changes) |
| Launch | [Agent profiles](#agent-profiles) · [Subscriptions](#subscriptions) · [Schedules](#schedules) |
| Coordinate | [Manager](#manager) · [Workspace board](#workspace-board) · [Split panes, terminals and browsers](#terminals-and-browser-tabs) · [Computer Use](#computer-use) · [Agent arena](#agent-arena) · [Spydr](#spydr) |
| Monitor | [Resources and cleanup](#resources-and-cleanup) · [Statistics](#statistics) · [Bug reports](#bug-reports) |
| Configure | [Find a setting](#find-a-setting) · [Skills](#skills) · [Plugins and YOLO](#plugins-and-yolo-mode) · [Budgets and voice](#budgets-and-voice) · [Daemon settings](#daemon-settings) |
| Customize | [Appearance and motion](#appearance-and-motion) · [Stroll](#stroll) · [Vibe mode](#vibe-mode) · [Agent graph](#agent-graph) |

## Install or build

For TPUI alone, choose your platform under [Downloads](https://maci0.github.io/turbopaseo/#install). Check the file against its `.sha256` on the [releases page](https://github.com/maci0/turbopaseo/releases). The [UI and daemon release separately](../releases/releases.md#release-tracks), so GitHub’s Latest release can have an older desktop.

| Platform | Install and open |
| --- | --- |
| Linux x64 | Use `tpui-linux-x64` or `tpui-linux-x64.AppImage`. Allow execution in the file’s properties or use `chmod +x`, then open it. You need glibc 2.28+, Vulkan or OpenGL, and Wayland or X11. |
| Linux Flatpak | Run `flatpak install --user ./tpui-linux-x64.flatpak`, then `flatpak run io.github.maci0.tpui`. See [Flatpak differences](../../native/tpui/linux/README.md#flatpak). |
| macOS 13+ | Open the universal `tpui-macos.dmg` and open `TurboPaseo.app` or drag it to Applications. If macOS blocks the unnotarized app, review it in **System Settings → Privacy & Security**. |
| Windows 10+ x64 | Run `tpui-windows-x64.exe` from a writable folder for in-place updates. The standalone file is unsigned. After verification, use **More info → Run anyway** if prompted. State lives in `%APPDATA%\tpui` and `%LOCALAPPDATA%\tpui`. |

When you open a download, choose **Install TurboPaseo** in the [setup wizard](#setup-wizard) or **Settings → Updates**. Check the destination shown on the card. TPUI adds a Start Menu shortcut on Windows or an application menu entry on Linux. On macOS it copies the app to `/Applications` when writable or `~/Applications` for a personal install. You can also use the [shell installer](../../install.sh) on Linux and macOS.

The installer keeps an existing `tp` in `~/.local/bin` (or `$TP_PREFIX/bin`) and verifies new downloads with SHA-256. If the download fails, the desktop app stays installed. Select **Retry tp CLI** when you’re online. You can continue setup without changing your shell’s `PATH`. **Not now** hides the offer for this session. **Don't ask again** saves your choice.

Standalone builds check GitHub 10 seconds after launch and every six hours. They verify SHA-256 and restart during a pause. Source builds never self-update. In **Settings → Updates**, select **Check for updates** or adjust automatic updates. You can update a [`tp` installation](daemon.md#updates-and-rollback) here too. **Reload daemon** asks for confirmation if the daemon is running.

To build [from source](../../native/tpui), start at the repository root with Rust 1.98+ and Zig 0.17+.

1. Run `make tpui` or use `make tpui TPUI_PGO=1` for a [two-pass profile-guided build](../performance/performance.md#profile-guided-build).
2. Launch `./builds/tpui/tpui` (`tpui.exe` on Windows) and [connect to a daemon](#connect-to-a-daemon).
3. Run `make tpui-check` to test the desktop and mobile clients.

For the Swift AppKit shell, see [macOS builds](../../native/tpui/macos/).

## Setup wizard

The wizard opens on first launch. Reopen it from **Settings → Setup wizard** or the command palette.

1. Choose a [settings level](#find-a-setting). This leaves agent permissions unchanged.
2. Keep the current connection, choose **Install and start** to run TurboPaseo locally, or connect to another computer. **Skip for now** lets you finish offline.
3. Review detected tools and saved sign-ins. TPUI checks `PATH` and common install locations including Homebrew, winget and MSYS2. Each row shows the path. If no tool is installed, choose one and select **Install and set up**. Check whether it requires Node.js with npm. **Installation details** shows the command to install it by hand. Setup verifies the download and scans again after installation.
4. For each supported tool, choose **Reuse**, **Sign in fresh** or **Skip**. Reuse copies a file-based sign-in into a private Subscriptions profile on this computer. The original files stay in place. You may need to sign in again when the copy expires. For a Keychain login or an older Subscriptions plugin, use fresh sign-in. Local logins stay on this computer. For a remote daemon, add accounts in [Subscriptions](#subscriptions) on that host.
5. Preview the layout, select a send shortcut and choose when to receive alerts. Where available, **Enable dictation** downloads a model for your language and hardware. **Show advanced settings** lets you select the provider, model and device.
6. Review the choices and select **Finish** to save desktop preferences. If you chose **Choose sessions**, select past conversations to import next.

Connections, installations, account changes and voice settings take effect immediately. **Leave without saving** leaves those changes in place.

If the wizard offers **Review switch**, [check compatibility](#daemon-compatibility) first. **Confirming interrupts active work.** The new daemon uses the same Paseo home.

- For a systemd user service, the wizard writes `~/.config/systemd/user/<service>.d/zz-turbopaseo.conf` and restarts the service. It tries to restore the previous configuration if startup fails or the daemon does not respond within 45 seconds. **Go back** reverts the override.
- Without a service, switching a running daemon to TurboPaseo uses `tp restart --force`.

## Find a setting

In **Settings**, press **Ctrl+F** (**Cmd+F** on macOS) to search all levels. Use the up and down arrows to select a result. **Enter** opens the group and **Esc** clears the search.

The settings level controls which sections you see. Each level includes the previous one.

| Level | Sections |
| --- | --- |
| Simple | Appearance, Text and layout, Keyboard shortcuts, Chat, Notifications, Connection, Local daemon, Budgets, Updates |
| Standard (default) | Sidebar, Better Paseo, Voice, Agents, Skills, Plugins, Bug reports |
| Expert | Git, Doctor and advanced controls in other sections |
| Experimental | Opt-in previews under Experimental |

Selecting a search result marked **Switch to** changes the saved level. Lowering it keeps hidden values. In **Keyboard shortcuts**, click a binding to record a shortcut or two-key chord. Resolve flagged conflicts by rebinding or resetting the shortcut. Custom bindings also work with a terminal focused.

Select a sample in **Text and layout** to focus its size slider. Adjust it with the arrow keys. **Appearance** and **Sidebar** share the same density setting. The **Chat** preview uses the reading width from **Text and layout** and the agent steps from **Better Paseo**.

In **Notifications**, choose **Standard** to select events, **Needs input** for questions and permission requests, or **Quiet** to silence desktop alerts. A paired phone can still notify you. **Hide notification previews** replaces alert titles and messages with a generic notice. Use **Send test notification** to check the result.

These settings affect everyone on the connected daemon. TPUI shows each control when the daemon supports it.

- **Agents → Check provider usage** allows the daemon to check account usage.
- **Agents → Terminal agent hooks** reports activity from agents started in terminals. Confirming installation or removal edits agent configuration files on the daemon host.
- At Expert level, **Agents → Metadata generation** sets instructions for workspace titles, branch names, commit messages and pull request drafts. Save an empty field to restore the default.
- At Expert level, **Agents → Workspace limits** sets [per-workspace containment](daemon.md#per-workspace-containment). Leave a cap blank for no limit.
- At Expert level, **Git** limits how many Git processes start per second and how many run at once. Save each limit separately.

## Connect to a daemon

Leave an existing daemon running. If you need to start one, use `tp start` for [TurboPaseo](daemon.md#installation), `paseo daemon start` for [Paseo](https://github.com/getpaseo/paseo) or `paseo-bun daemon start` for the archived [Paseo Bun](https://github.com/maci0/paseo-bun).

Open TPUI or run `tpui` if it is on your `PATH`. The default endpoint is `ws://127.0.0.1:6767/ws`. For another endpoint, pass `tpui --url ws://<host>:<port>/ws`. On Linux and macOS, TPUI automatically switches to a TP3 Unix socket and shared-memory ring (SHM) when the local TurboPaseo daemon supports them.

TPUI restores tabs, groups and splits for each daemon. Open **?** in the sidebar to check the connection and see the UI build and available daemon version. If the local daemon does not respond, check its [status and logs](daemon.md#diagnostics).

To [pair another device](daemon.md#pair-another-device), open **Settings → Connection** and select **Show pairing QR code**. Scan the code or choose **Copy pairing link**. TPUI hides the code when you leave Connection and excludes pairing links from outbound clipboard sync.

### Daemon compatibility

TPUI connects to upstream Standard Paseo over JSON WebSocket. Check **Settings → Connection** for the running daemon’s capabilities. TPUI enables extensions when the daemon advertises them.

| Capability | Standard Paseo | TurboPaseo |
| --- | --- | --- |
| Chat, workspaces, shared terminals, themes and pane layouts | Yes | Yes |
| Subscriptions and aliases | Require running plugins | Require running plugins |
| [Agent profiles](#agent-profiles) | Requires profile and configuration support | Requires profile and configuration support |
| Native Porffor runtime and [launcher limits](daemon.md#memory-and-cpu-limits) | No | Yes, with Linux limits |
| TP binary protocol, delta sync and lossless terminal resume | No | Yes |
| Agent handoff on restart | No | [Platform dependent](daemon.md#memory-and-cpu-limits) |
| Reverse port forwarding, LAN pairing and clipboard sync | No | Yes |
| Remote resource monitoring and daemon database compaction | No | Yes |

### Local daemon control

Open **Settings → Local daemon** from Settings, the sidebar host switcher or Command Center (`Ctrl+K`, `Cmd+K` on macOS). Check the daemon home, PID, listen address, release and active Linux limits before making changes.

1. Under **Daemon runtime**, compare the path and version for **TurboPaseo (native)** and **Standard Paseo**. The active badge shows which is running.
2. **Switching interrupts work.** Review the [compatibility warning](#daemon-compatibility) and confirm to stop the running daemon and start the selected one on port 6767.
3. Check the active badge again. If startup fails, retry or restore the previous runtime. Manage Standard Paseo from a shell with `paseo daemon`.

For TurboPaseo, **Start**, **Reload**, **Restart** and **Stop** use the [launcher](daemon.md#commands). Reload, Restart and Stop ask for confirmation. Reload replaces only the worker. If your launcher lacks Reload, update it or choose Restart separately. Changes to [limits](daemon.md#memory-and-cpu-limits) apply at the next start or restart. [Mount changes](daemon.md#temporary-filesystem) require a full stop and start.

Use **Logs and diagnostics** to copy logs, run [`tp doctor`](daemon.md#diagnostics) or preview migration. Confirmed migration fixes here exclude daemon switches. **Installed releases** lists retained versions and asks before rollback.

## Terminals and browser tabs

Select **+** to open a libghostty-vt terminal or embedded browser. Clients on one daemon, including mobile and Standard Paseo 0.23.0, share terminals. Size and colors follow the last active client.

Drag an agent, terminal, browser or Computer Use tab to a pane edge to split the view. Drop a pane header on another pane’s center to swap them. Right-click a tab to split, replace a tab with **Show in place of**, or close a pane.

| Action | Default shortcut (use Cmd for Ctrl on macOS) |
| --- | --- |
| Split right or down | `Ctrl+\` or `Ctrl+Shift+\` |
| Focus previous or next pane | `Ctrl+[` or `Ctrl+]` |
| Maximize or restore a pane | `Ctrl+Shift+Enter` |
| Close pane or remove all splits | `Ctrl+Shift+W` or `Ctrl+Alt+\` |

![Agent conversation with an inline diff split alongside an embedded browser and a terminal](../images/screenshots/tpui-split.png)

### Terminal controls

Focus the terminal and press `Ctrl+F` (`Cmd+F` on macOS) to search. Use Enter and Shift+Enter to move between matches and Esc to close Find. Right-click an OSC 8 hyperlink, detected URL or recognized file path for link actions.

- **Quick terminal** in Command Center or Ctrl+backtick (Cmd+backtick on macOS) toggles the workspace shell. Backtick alone works outside text fields and terminals. The shell keeps running until `exit`. It uses your terminal style and is translucent except in Windows 2000. Disabling Quick terminal in **Settings → Plugins** shows it as a tab.
- **Settings → Appearance → Terminal style** changes the color scheme independently of the app theme. The default is **White on Black**. **Text and layout** sets the monospace font and size. TPUI defaults to JetBrains Mono, displays IME preedit inline and aligns box, block and arrow glyphs to pixel edges. It adjusts low-contrast text for readability.

### Remote terminals

Connect to a remote daemon directly or [over SSH](daemon.md#connect-over-ssh-tp-ssh). After sleep or a network change, TPUI resumes from the last received byte if the daemon supports resume and still has the output. It sends buffered keystrokes in order when the stream resumes.

- **Forward a remote service.** Click a listening port in **Processes** to forward and open it in the built-in browser. **Port forwarding** lists both ends and offers **Stop forwarding**.
- **Expose a local service to the remote host.** Select **Forward a port**, choose **To** followed by the host name, enter the local port and optionally a different host port, then select **Forward**. Reverse forwarding requires TurboPaseo on the remote host.
- **Upload a file.** Drop it into a remote terminal that supports uploads. TPUI inserts the remote path. A local terminal receives the shell-escaped local path.
- **Share copied text.** Enable **Settings → Connection → Clipboard sync** on each trusted client using the same daemon. Sync is off by default. Pause it before copying sensitive text.

### Browser controls

Right-click a link to copy it or choose a built-in or external browser. Set the default in **Settings → Chat → Links**. Ctrl/Cmd-click opens chat links externally.

Agents can use `capture_terminal` and `send_terminal_keys`. Enable `browser_*` tools in daemon settings or an empty browser tab to give agents browser access, including frames. Agent clicks open popups in background tabs. TPUI denies and reports page confirmation and prompt dialogs during agent control. You can respond when you interact with the page yourself.

## Skills

In **Settings → Skills**, choose **Install TPUI skills** for the local machine on Linux or macOS. Choose **Install built-in skills** for the connected daemon.

- [tpui-tabbar](../../native/tpui/skills/tpui-tabbar/SKILL.md): groups tabs (Linux/macOS CLI: `tpui tabbar install-skill "$HOME/.agents/skills"`).
- [tpui-plugin](../../native/tpui/skills/tpui-plugin/SKILL.md): adapts Paseo plugin UIs (needs Bun, Node.js, repo checkout).
- [paseo-tidy](../../native/tpui/skills/paseo-tidy/SKILL.md): names projects/workspaces/agents on online hosts and adds missing icons (needs Bun).
- [tpui-bug-triage](../../native/tpui/skills/tpui-bug-triage/SKILL.md) & [tpui-bug-fix](../../native/tpui/skills/tpui-bug-fix/SKILL.md): diagnose/fix TPUI bugs (given to **Bug reports** agents).

**Settings → Doctor** and **Settings → Skills** flag installed local copies that differ from TPUI or the active Paseo release. Choose **Open Skills** in Doctor to review the paths.

**Update outdated skills** replaces bundled files, including local edits, and rechecks the copies. Each previous directory stays beside the skill in `.tpui-backup-<name>-<timestamp>/original`. Reload agent skills after installation or update.

## Workspaces and agents

Use the sidebar to switch workspaces and see which agents need attention. The header shows the active workspace or worktree. Hover for the branch and path or click to switch.

![A conversation with its tool calls, tasks and background work](../images/screenshots/tpui-chat.png)

- **Inbox** collects questions, permission requests, failures, rate limits and unread replies. Its count excludes finished agents. **Finished** counts only unread conversations.
- **Working** flags running agents as quiet after three minutes of silence. Check the conversation before confirming **Stop**. **Unfinished** marks open tool calls on idle agents.
- **Tools** includes tasks, schedules, resources and statistics. Hide individual pages in **Settings → Plugins**. Hiding Schedules leaves jobs running.

### Manager

With `paseo-manager` enabled, open the pinned Manager row above the sidebar or vertical tabs. Shift-click to keep the current view beside the chat. Hold `Alt+Space` on Linux or Windows, or `Cmd+Space` on macOS, to dictate from anywhere in TPUI.

Try asking “Which agents need my approval?” or “Show the last 30 lines of the build terminal beside this chat.” Manager can triage the Inbox, manage Spydr runs, arrange panes, navigate browser tabs, run terminal commands, schedule work and switch accounts. Review the targets before confirming an action.

Open **Memory** with Manager to inspect, edit, compress or delete saved preferences. See the [Manager action reference](../../plugins/paseo-manager/README.md#action-reference) for confirmation requirements and [live window access](../../plugins/paseo-manager/README.md#live-tpui-requests).

### Agent profiles

On daemons that support profiles, save launch settings and instructions once and reuse them across workspaces. Everyone using that daemon can see the profile and its system prompt. Agents can read the description to decide when to use it.

1. Search Settings for **Agent profiles**. In **Agents**, choose **New profile**.
2. Enter a name and choose a provider. Adjust the provider controls as needed. Expand **Appearance and provider options** to set an icon, color or additional options as JSON.
3. Choose **Save profile**. The profile appears in the list when the daemon confirms the save.
4. Choose **Profile** in the new chat composer or **New workspace**. Alternatively, search Command Center for the profile name and select **New agent with** followed by the name. Review the settings before sending the first message.

The picker lists profiles with available providers in the order shown in Settings. To reorder profiles, clear the Settings list filter and choose **Move up**, **Move down** or **Move to top** in the menu of a profile.

**Clear profile** restores the previous launch settings. If you restart TPUI before sending, select the profile again. A badge above the composer identifies the profile TPUI used at launch. Editing or deleting a profile leaves existing agents unchanged.

In an existing chat, open the model menu and choose **Agent profiles** to apply runtime settings. A different provider stages a switch. System prompts apply only at launch.

### Workspace board

**Board** (right pane) posts workspace updates (<=4,000 chars, Shift+Enter newline; leading `@handle` queues turn; **Members** lists handles). Groups by day/author, shows **to** targets and New divider, pauses follow on scroll-up (**Latest** returns with unread count), expands on click, keeps/searches last 250 posts/workspace. **Install built-in skills** includes [paseo-board](https://github.com/maci0/paseo/blob/0.23.2-tp/skills/paseo-board/SKILL.md).

![Workspace board in the right pane showing posts grouped by day and author, @mentions, and a New divider](../images/screenshots/tpui-board.png)

### Computer Use

The [Computer Use plugin](../../plugins/cua-driver/README.md) on the daemon host adds the right-pane tab **Computer Use**, the same page under **Tools → Plugins** (with compiled plugins on), a composer pill while an agent uses it, and the palette commands **Explorer: Computer Use** / **Split with Computer Use** (splittable):
- **Where this agent works** (per agent or workspace default) has four tiles: **Off**, **Let it choose**, **This computer**, and **Its own desktop** (Podman/Docker container). The last two show their screen live while it is in view.
- **Take control** pauses the agent; **Hand back** resumes it. With its own desktop, the panel then shows that desktop in full, and a click on it sends it your mouse and keyboard. **Open Computer Use in split pane**, at the top of the tab, puts the panel beside the conversation.
- **Setup** lists what each place needs on the daemon host, with **Copy command**, **Pull desktop image**, and **Recheck**. `tp doctor` prints the same list.
- **Diagnostics** checks driver health and permissions, and sets a custom socket.

![Computer Use panel with four places to work in a grid, two of them showing a live screen, beside an agent](../images/screenshots/tpui-cua.png)

### Finding a workspace

Filter the sidebar to open a workspace directly, or use Map and Sweep to review groups of workspaces.

- 1-workspace projects take 1 row; similarly named workspaces ("Films: Shore", "Films: Flora") share a row with status dots, bundling at >=3 (toggle **Bundle related**).
- Blue dashed ring counts awaited background tasks/agents.
- Multi-word filter matches name, project, branch, or agent (`holiday films`).
- **Group by → Activity** sorts by visit/message, folding >=1-week quiet.
- **Workspaces** focus set scopes list (from filter/right-click); filter/inbox cover all.
- **Tools → Map** tiles workspaces by project, oldest first. Type to search.
- Keys: `Ctrl+1..9` open first 9 (hold Ctrl for numbers); `Alt+Left/Right` & mouse side buttons (`Ctrl+Cmd+arrow` macOS) visit history; `Alt+Q` cycles last 8 (`Q` steps, release opens).
- Palette **Conversations** drops filler words ("the one where") and searches the 2 longest terms (daemon exact-phrase match).

### Sweep

Open **Tools → Sweep** to review unpinned, idle workspaces quiet for at least a week. Filter by working tree status or choose **No agents**. Progress covers all filters.

| Key | Decision |
| --- | --- |
| ← or → | Browse workspaces or select one in **Up next**. |
| N | Skip without deciding. |
| K or S | Keep out of Sweep for 90 days or snooze for one week. |
| Z | Undo the last Keep or Snooze in this session. |
| O | Open the workspace. |
| A | Review and confirm archiving. **Undo does not restore an archive.** |

### Choosing a workspace

In Spydr and new schedules, the picker lists pinned workspaces first, then groups the rest by project in sidebar order. Agent arena uses the same picker when opened outside a workspace. New schedules also offer project folders without a workspace.

Type part of a workspace name, project, branch or path to filter the list. Use Up and Down to move between matches. Press Enter to choose a destination or Escape to keep the current one.

### Schedules

Open **Tools → Schedules** to see where recurring tasks run. A schedule starts a new agent for each run. A heartbeat returns to an existing agent.

1. Select **New schedule** and enter the task. A name is optional.
2. Under **Runs in**, choose the [workspace or project folder](#choosing-a-workspace) and assistant. Set the cadence and time zone, then select **Save**.
3. Check the destination on the schedule row. Expand it to see **Workspace** and open the linked workspace when available. Search by workspace, project or directory to find related jobs.

Use **Run now** to trigger a run. Pause or resume the schedule to control future runs.

### Importing sessions

Select **Choose sessions** in setup or open **Tools → Import sessions** later. **Start fresh** leaves previous conversations alone. On Windows, run `tp start` from a shell where the tools work. MSYS needs executables or npm `.cmd` launchers.

1. Search unimported sessions on the daemon host by text, agent or workspace. The newest appear first. **Temporary folders** includes locations such as `/tmp` and `.cache`. TPUI remembers the choice and excludes sessions created through Paseo.
2. Choose **Import** to open a session in its folder’s workspace or create one. For a batch, move with the arrow keys, select with Space and press Enter. Sessions import in order. **Stop** keeps the selection.

![Session importer with two conversations selected](../images/screenshots/tpui-import.png)

### Agents and changes

Open a conversation to review a turn, inspect the files it changed or check what the agent left running.

- Press `Ctrl+Shift+I` to visit the next agent needing attention without answering a request. `Ctrl+Alt+Enter` sends and advances. Use Cmd for Ctrl on macOS. Right-click and choose **Open beside conversation** to compare chats.
- Drag across paragraphs, lists and code blocks to copy one Markdown selection. Click a task checkbox to toggle its local state.
- Select **Waiting on command** above the composer to inspect the foreground command and elapsed time. Use **Stop** to cancel the turn.
- Open a file in **Changes** to review its diff. Select a line to append its location and text to the draft. Press Esc or click outside to close. **Turn edits** shows patches from each turn.
- **Disk** (local daemon, beside **Changes**): git worktrees (size, last use, workers) + agent files in `/tmp`, `/var/tmp`, `.scratch`, `~/.scratch`, `~/.cache` (named <=1 h after creation, excl. shared caches like `uv`), Antigravity scratch, largest first; click opens workspace/agent.
- **Processes** (beside **Disk**): workspace agent-spawned processes (**By agent** collapsing identical siblings, or **Tree**); filter command/PID/`:port`, toggle **All**/**Active**/**Ports**, sort **CPU**/**RAM**/**Name**/**Ports**, expand/collapse all; inspect cmdline/PID/PPID/folder/uptime/ports; confirmed kill per process/tree/group/agent.
- **Execution timeline** jumps to messages/tools/failures (1 timestamp = milestone); **Reply details** shows provider metrics; gauge opens **Turn statistics** + session totals; context meter marks compaction thresholds; **?** footer shows latency, layout time, protocol.

| Changes beside the conversation | [Subscriptions and their limits](#subscriptions) |
| --- | --- |
| ![Changed files in a side panel](../images/screenshots/tpui-changes.png) | ![Account cards with usage limits and reset times](../images/screenshots/tpui-subscriptions.png) |

| Task board | [Schedules and heartbeats](#schedules) |
| --- | --- |
| ![Agents in columns by what they need](../images/screenshots/tpui-tasks.png) | ![Agents that run on a timer](../images/screenshots/tpui-schedules.png) |

## Agent arena

**Tools → Agent arena** runs a prompt on agents A and B plus a judge (picking provider and model for each, plus a workspace if outside one); all share workspace permissions (asked for written answers only) and may incur charges. Round stays in current client; chats save in workspace titled by role+question. Verdict leads; **Show all** expands answers.

Duel themes (**Gladiators**, **Pirates**, **Samurai**, **Space**, **Wild West**): text strikes, thinking charges, tool calls trigger named moves (HP/MP decorative); judge's 1st line names winner (loser meets lions/sharks/dragons/aliens/crocodiles; ties spare both). Disable flash/shake in **Settings → Appearance → Motion → Animate the interface**; hide duel/audio via header image button or **Zen mode** (keeps pref). Starts muted; speaker enables fighters/announcer/crowd/battle SFX (result/crowd only without animation). Remembers last providers/models/mute across arenas/restarts; duel toggle shared. Clickable pre-round scene (poke fighter, pet beast, ask judge) hides 9 secrets.

![A samurai has won a round. The verdict and both answers follow below the duel](../images/screenshots/tpui-arena.png)

## Spydr

**Tools → Spydr** splits work across agents in one workspace. Agents share your permissions and may incur charges. Keep TPUI open to launch new agents. Runs resume when you reopen it.

1. Describe the task, choose a [workspace](#choosing-a-workspace) and check the provider and model.
2. For Git projects, Spydr creates a worktree from the default branch. Clear **Create a new worktree for this run** to work in the selected folder instead.
3. To customize a run before launch, open **Run options**. Split depth applies to this run and defaults to three levels. **High workload** estimates the task count before retries. Reduce the depth to limit this run. Changes to concurrency, workers per task and task limits also affect other runs on this daemon.
4. Select **Start** or press Ctrl+Enter (⌘ Enter on macOS). If worktree creation fails, the draft stays open and the run does not start. The sidebar counts active runs and those awaiting approval.
5. Select a task or use the arrow keys to inspect results, reviews and chats. Enter opens the root from the web when no task is selected. Approve the final result or send it back with feedback. Press N on the web to start another draft.

Spydr defaults to four agents across runs, one worker per task and 40 tasks per run. Multiple workers receive instructions to return answers without editing files. Spydr archives finished chats unless **Keep chats** is on.

Open Spydr settings for **Limits**, role assignments under **Models**, and **Presets**. Applying a preset replaces role assignments. Disable Spydr in **Settings → Plugins**.

Use the reset icon beside a control to restore its default. **Reset to defaults** in **Limits** restores **Splitting** and **Work** for this daemon. In **Run options** it also clears the draft’s split overrides.

![A task split into subtasks in a spider web, with a spider for each agent at work](../images/screenshots/tpui-spydr.png)

## Resources and cleanup

**Resources** shows CPU, RAM, disk, network, DB activity, and processes (agents/terminals/scripts) by project/agent (**Simple**/**Standard**/**Expert**), plus per-project disk, FS/SQLite stats, leftover systemd units, scratch files, sessions/memories, and cleanup. Menu beside **Refresh** sets daemon CPU limit ([limits](daemon.md#memory-and-cpu-limits)).

To let background work yield CPU and disk time, enable **Settings → Experimental → Automatic resource QoS**. Then
turn on **Auto-optimize** in Resources on a local host outside Flatpak. Both switches default to off.
Select **High**, **Normal** (default), **Low** or **Background** on an agent row. Focused and High agents
stay responsive. Under sustained CPU, memory, disk activity or free space pressure, TPUI lowers priority
for Low and Background agents and heavy Normal consumers. Hover the status badge to see recent changes.

Turning off either switch, disconnecting or quitting restores the original settings. After a crash,
TPUI checks its private restore journal on startup and skips reused process IDs. Linux uses writable
workspace weights only for an isolated agent. Without permission to restore nice, TPUI leaves nice
unchanged and can still lower I/O priority. The badge reports restrictions and failed restores.

![Processes of each agent with their CPU, memory and disk use](../images/screenshots/tpui-resources.png)

**Cleanup** (`paseo-cleanup`) lists silent subagents and >1 h agent-spawned host processes (excl. MCP servers; click opens chat), plus >=7 d idle agents/workspaces and empty projects for single/bulk archive/remove (skips pinned/open/busy). Dirty or unmerged worktrees list separately with reasons and cannot archive there. Ending an idle agent's subagents reloads; failures stay listed with errors.

## Statistics

**Statistics** (disable in **Settings → Plugins**) tracks local Claude Code, Codex, OpenCode, Antigravity, and microagent tokens, API list-price cost, and edit-tool lines by model/thinking/provider/project/agent/subagent + 1-year calendar. **Your favorites** shows top agent/model/project/weekday/hour (by requests) and most-sent Paseo user prompt (excl. agent/schedule/restart prompts; stored from 2nd send). Click days/rows/favorites to filter.

First scan reads all transcripts + Paseo history (minutes); open TPUI refreshes every 5 min. Stored in `~/.local/state/tpui/statistics.db`, surviving `~/.claude`/`~/.codex`/account deletion (open page first for recent minutes). Prices auto-refresh weekly from models.dev (or **Update prices**), sending no usage data; delisted models keep last prices.

![Cost per day, favorites, a calendar of activity and totals for 30 days](../images/screenshots/tpui-statistics.png)

## Budgets and voice

**Settings → Budgets** sets token and US dollar limits per session. Check [model prices and effort hints](model-usage.md) before choosing a limit. **Reset to default** clears the draft limits. Choose **Apply budgets** to save. While connected, TPUI warns or requests a stop at the limit. Providers can omit, round or delay totals, so usage can exceed the limit.

In **Settings → Voice**, **Test input** checks the system microphone locally for three seconds. **Hold Space to dictate** sets the delay in an empty message box (2.0 seconds by default). Choose a benchmark preset or configure the device (Auto, GPU or CPU) and provider. Models can run locally (sherpa-onnx or downloadable transcribe.cpp GGUF) or on an OpenAI-compatible service.

**Voice → Audio → Mute system audio while dictating** is on by default. TPUI mutes system output during recording and restores the previous mute state afterward.

## Plugins and YOLO mode

**Settings → Plugins** counts installed and enabled daemon plugins and known updates. **All** also shows built-in pages and directory entries loaded through **Discover**. Search by name, ID, description, source, author or category.

- Select a card to inspect its source, preview, capabilities, UI choice and diagnostics. Select the preview to enlarge it. Use the arrow keys to switch screenshots and Escape to close. Without a screenshot, the preview illustrates the interface with sample data.
- A daemon plugin’s switch controls the plugin on the host. Open its details to restart it or read its log. A standalone page’s switch controls its visibility in this app. Use **Remove** and confirm to uninstall a plugin. Required plugins stay enabled and installed.
- In **Discover**, select **Install** and review the source. Choose **Trust and install** only if you trust the plugin to run with the daemon’s permissions.
- Choose **Check for updates** on supported daemons. **Updates** lists available changes. **Update** applies the revision proposed by the daemon. Local checkouts stay under your control. Bundled plugins update with TurboPaseo.
- **Update all** applies all current proposals one at a time, including plugins hidden by search or filters. If an update fails, the manager names the plugin and continues with the next one.
- While Porffor builds a plugin’s client code, its card shows **Compiling…**. The spinner stays still when **Motion** is off.

### Plugin controls

See [bundled plugins](daemon.md#bundled-plugins) for installation and [Manager](../../plugins/paseo-manager/README.md) for voice commands and saved preferences.

- **YOLO mode** (sidebar; hide in **Settings → Plugins**): auto-approve 15 min, 30 min, 1 h, or **Until turned off** (timer, **Add 15 min**, **Keep on**); `/yolo`, `/yolo off`, `/yolo log`. Shows if the daemon's `paseo-yolo` is on and can turn it off; for its UI open row → **Plugin UI** → **Turn on** (compile if prompted).
- **Aliases** (`paseo-alias`): lists slash commands (search at >=6); appears after save, keeping form text+error on failure/conflict; `/alias add <name> <text>`, `remove <name>`, `list`.
- **Daybreak** appears in **New workspace** and in the composer’s **Mode** menu when `paseo-daybreak` is active for a supported provider. Toggle it for eligible chats. Hover over the info icon beside **Daybreak unavailable** to check the session’s hardware-key sign-in or model eligibility.
- TPUI nests workspaces directly. The `nested-workspaces` plugin is web-only.
- **Settings → Experimental** offers **Porffor AOT compiled plugins** and **Official daemon plugin catalog** at the [Experimental level](#find-a-setting). Changes save immediately. **Turn all off** disables every preview.

### Subscriptions

With `paseo-subscriptions` enabled on the daemon, open **Subscriptions** to compare accounts and choose which one an agent uses.

1. [Reuse a local sign-in during setup](#setup-wizard) or select **Add account** and a provider on the dashboard. Sign in or choose a supported API or cloud credential. API accounts bill by usage.
2. Check the account card for sign-in errors, usage and reset times. The bars show the percentage used. **Max** marks an account’s configured quota ceiling.
3. Use the star to set the provider default or choose an account for the next agent. In an existing chat, use the composer’s account picker or send `/account` followed by the account label.

Open the card menu to rename an account, configure its proxy or change its routing priority. **Subscription settings** controls when agents move and whether interrupted turns resume. **Registry backups** lets you select a saved registry to restore.

**Account display** at the top of the page switches between cards and a table, filters the accounts and sorts them. **Planning** lists the coming resets, renewals and spending limits.

## Bug reports

Bug reports collects crashes from TPUI, the paseo-tp daemon, and the tp CLI. TPUI can run an agent (most-used agent/model/thinking) to triage, file an issue, or draft a fix PR in `~/turbopaseo-bugs`, creating one workspace per bug under the **TurboPaseo Bug Triage** project. Starts via post-crash **Find the cause** or **Tools → Bug reports → Report a bug** (description+screenshots); agent asks in chat.

### Automation levels and publishing

**Settings → Bug reports**: **Triage**, **Issue**, **Pull request**, **Full auto** (triage can prompt or auto-run; later steps toggleable).
- TPUI, not the agent, publishes after redacting secrets/PII, showing exact text/diff in confirmations; PRs open as drafts until **Ready for review**.
- Even **Full auto** prompts if cause is uncertain, fix non-simple, bug unreproduced, checks fail, or build files change.
- Reports still offer later steps (explaining missing prereqs); screenshots go to agent only (unredacted).

### Sandbox boundaries

Check the provider before starting a bug report agent.

- **Claude Code:** no network; edits only the bug checkout; reads nothing else in your home folder except build tools; prompts on outside host/file even in YOLO (**Full auto** denies); needs Paseo 0.21+, Linux `bubblewrap`+`socat`; broader Claude settings still apply.
- **Codex / others:** unsandboxed; prompts before launch with active-mode permissions.
- **Settings → Bug reports → Sandbox** turns sandboxing off.

### Crash detection and prerequisites

TPUI shows fatal TPUI crashes on the next start. On Windows it records TPUI panics only. While open, TPUI checks for tp CLI crashes in the background. The CLI records unexpected JavaScript failures with the error type, command name, and available source locations. It omits free-form error text.

- Recurring crashes reuse Bug ID; skips prompts if PR open or **Don't ask again**.
- Shows missing prereqs (Git, Rust, authenticated [GitHub CLI](https://cli.github.com)) with commands.
- Bug reports requires a local daemon. **Settings → Bug reports → paseo-tp crashes** controls whether TPUI scans the local daemon log on reconnect. Daemon fixes require clicking **Write a fix** even in **Full auto** and can change only code in this repository.
- Disable crash triage in **Settings → Bug reports** or **Settings → Plugins**.

![A fix that waits for approval, with its files and the text of the pull request](../images/screenshots/tpui-bug-reports.png)

## Ambient views

Use Stroll to see agent status, Vibe mode to hear activity or the graph to trace messages between agents.

### Stroll

**Stroll** (`Ctrl+Shift+P`): running agents walk a promenade, idle doze on a bench, finished wait with a balloon; click opens.

![Agents walking and dozing on a promenade by the sea](../images/screenshots/tpui-stroll.png)

### Vibe mode

Open **Vibe mode** with `Ctrl+Shift+J` or the sidebar footer disc. Each agent has a groove on the record. A repeating phrase signals a question (`J` jumps to it), a resolving chord signals completion and silence means idle.

Press `-` or select **Minimize Vibe mode** to keep the music playing from the dock orb while you work. Click the orb to restore the full view.

Right-click the disc, the orb or the fullscreen minimize button to change voice, agent and appearance options or exit Vibe mode. With the control focused, press `Shift+F10` to open the same menu. While minimized, dictation fills the message box. If you select hands-free mode while minimized, automatic sending starts when you restore Vibe mode.

Hold Space to dictate to the selected agent and release to send. Tap Space to keep recording until Enter. Vibe lowers its music by half during dictation. Check [system audio muting](#budgets-and-voice) if you want to hear it while recording. Entry and exit leave YOLO mode unchanged. The lightning button turns it on.

Top bar / `S` crossfades (2 s) 9 styles ([recorded notes](../../native/tpui/assets/instruments) + local synth; macOS/Windows default audio, macOS prompts once for mic; Linux PipeWire/PulseAudio/ALSA/FFmpeg): **Orbit** (organ swells, cellos, violins), **Focus** (upright piano, drone), **Drive** (kick, synth bass, backbeat claps), **Reggae** (steelpan, offbeat guitar, organ), **Jazz** (muted trumpet, upright bass, brushed drums), **Chiptune** (C64 SID arps, sawtooth bass), **Marimba** (wooden bars, hand drums), **Erhu** (erhu, guzheng, dizi flute, pipa tremolo), **Classic** (bells on read, louder plucks on bigger edits, drums on commands).

All except Classic track local **Resources** (CPU accents, RAM stereo width, disk echo; toggle **Sync to Resources**). `V` changes mood/key/tempo. `P` / **Potato** toggles [low-power panel](../images/screenshots/tpui-vibe-potato.png) (black dark / cream light; click name/paddle selects lamp column, hex display freezes/resumes buffer); panel/sound/sync persist. Shows 10 agents (`[`/`]` step, `PgUp`/`PgDn` switch banks; audio/rim cover all). <=4 voices/step (2 in Focus); questions/failures prioritize.

![A record with a groove for each agent and a mark for everything it did](../images/screenshots/tpui-vibe.png)

### Agent graph

3D/2D galaxy: projects = systems, longer history = larger planet, working = star, inter-agent messages = comets. Click shows stats/recipients; `Space` replays growth; filter isolates 1 project. Persists seen agents in `~/.local/state/tpui/agent-graph.db` past deletion/unlisting; renders 2,000 most recent.

![Agents as planets and stars, joined by the messages between them](../images/screenshots/tpui-graph.png)

## Appearance and motion

Hover over a theme in the sidebar palette to preview it. Click to save or press Esc to cancel. **Settings → Appearance** offers the same choices. The picker includes 15 themes plus **Auto**, which follows the system.

| Look | Launch option |
| --- | --- |
| Light or Paseo Dark | `tpui --theme light` or `tpui --theme dark` |
| Afterburner with navy panels and amber buttons | `tpui --theme afterburner` |
| Windows 2000 with classic beveled controls and [win2kcss](https://github.com/maci0/win2kcss) icons | `tpui --theme win2k` |
| Windows XP with the blue and cream Luna window frame | `tpui --theme winxp` |
| Windows Vista Aero with Aurora ribbons and glossy controls | `tpui --theme vista-aero` |
| macOS Liquid Glass with frosted panels and capsule controls | `tpui --theme liquid-glass` |

| Windows 2000 | Windows XP |
| --- | --- |
| ![Classic window controls and menu bar](../images/screenshots/tpui-windows-2000.png) | ![Blue Luna title bar and cream panels](../images/screenshots/tpui-winxp.webp) |

**Settings → Appearance → Window titlebar** (`tpui --titlebar custom|system`) defaults to **Custom**, drawing a theme-matched titlebar (Vista Aero glass, macOS Liquid Glass traffic lights, or standard light/dark) with drag, double-click maximize, edge resize, and right-click window menu. **System** uses the native OS titlebar synced to the active light or dark theme (Windows 2000 and Windows XP always use their classic titlebars).

| Windows Vista Aero | macOS Liquid Glass |
| --- | --- |
| ![A conversation and its changes in the Windows Vista Aero theme](../images/screenshots/tpui-vista-aero.png) | ![A conversation and its changes in the macOS Liquid Glass theme](../images/screenshots/tpui-liquid-glass.png) |

Double-click side-panel edge to fit visible text. Animations (slides, folds, rows/tabs/streams, curtain themes, composer light closing into rings: green done, amber question, red failure) are interactive from frame 1; disable in **Settings → Appearance → Motion**.

Animated frames sync to refresh. Disabling **Settings → Appearance → VSync** redraws focused windows uncapped (more power, possible tearing; `--renderer glow` needs restart, ignored on Wayland). **Max FPS** (`Uncapped`, presets, 15-1000) caps animated repaints without waking idle frames or delaying input (min with VSync).

Toggle **Zen mode** with `Ctrl+Shift+H`, the sidebar leaf, **Settings → Appearance** or Command Center. It makes TPUI still and grayscale, replaces colored status dots with shapes, hides the turbine, traffic graph and Arena duel, and keeps Vibe in Potato mode. Browser animations continue. Turn Zen off to restore the previous theme and motion settings.

Tabs activate on mouse-down. Linux with unlimited `ulimit -l` locks memory out of swap until >1/16 RAM.

## Daemon settings

**Settings** edits daemon-wide options for all clients: enabled providers, provider settings (e.g. Antigravity **Queued messages**), agent tools, post-restart/1-hour idle behavior, global system prompt.
