# TPUI

Use TPUI to manage workspaces, agents, diffs, terminals and browser tabs on Paseo 0.23.x, Paseo Bun or TurboPaseo. The desktop client uses Rust (`egui` and `wgpu`) without Electron or a WebView. Screenshots show demo data.

[All documentation](../README.md) · [Daemon guide](daemon.md) · [Mobile clients](../../native/tpui/mobile/)

| Task | In this guide |
| --- | --- |
| Start | [Install or build](#install-or-build) · [Setup wizard](#setup-wizard) · [Connect](#connect-to-a-daemon) · [Local daemon](#local-daemon-control) |
| Navigate | [Workspaces and agents](#workspaces-and-agents) · [Find a workspace](#finding-a-workspace) · [Import sessions](#importing-sessions) · [Review changes](#agents-and-changes) |
| Coordinate | [Workspace board](#workspace-board) · [Split panes, terminals and browsers](#terminals-and-browser-tabs) · [Computer Use](#computer-use) · [Agent arena](#agent-arena) · [Spydr](#spydr) |
| Monitor | [Resources and cleanup](#resources-and-cleanup) · [Statistics](#statistics) · [Bug reports](#bug-reports) |
| Configure | [Find a setting](#find-a-setting) · [Skills](#skills) · [Plugins and YOLO](#plugins-and-yolo-mode) · [Budgets and voice](#budgets-and-voice) · [Daemon settings](#daemon-settings) |
| Customize | [Appearance and motion](#appearance-and-motion) · [Stroll](#stroll) · [Vibe mode](#vibe-mode) · [Agent graph](#agent-graph) |

## Install or build

If you also need a daemon, use the [native installer](daemon.md#installation). For TPUI alone, choose a [release](https://github.com/maci0/turbopaseo/releases) for your platform. Linux needs Vulkan or OpenGL and Wayland or X11.

- `tpui-linux-x64` / `.AppImage`: glibc 2.28+; `chmod +x` and run.
- `tpui-linux-x64.flatpak`: `flatpak install --user <file>`, `flatpak run io.github.maci0.tpui` ([Flatpak differences](../../native/tpui/linux/README.md#flatpak)).
- `tpui-macos.dmg`: macOS 13+ universal (`TurboPaseo.app`); unnotarized (allow in **System Settings → Privacy & Security** after first block).
- `tpui-windows-x64.exe`: Windows 10+ x64 standalone binary (renameable; no installer, console, or DLLs; state in `%APPDATA%\tpui` and `%LOCALAPPDATA%\tpui`; unsigned: **More info → Run anyway**; keep in a writable folder, not `Program Files`, for in-place SHA-256 self-updates).

Standalone builds check GitHub 10 s after launch and every 6 h, verify SHA-256, install, and restart on pause. **Settings → Updates** adds **Check for updates**, auto-update toggles, and updates for **TPUI** (incl. `tp`-managed) and local daemon (`paseo-tp`/`tp` via `tp update`; **Reload daemon** confirms if running). Source builds never self-update.

To build [from source](../../native/tpui), start at the repository root with Rust 1.98+ and Zig 0.17+.

1. Run `make tpui` or use `make tpui TPUI_PGO=1` for a [two-pass profile-guided build](../performance/performance.md#profile-guided-build).
2. Launch `./builds/tpui/tpui` and [connect to a daemon](#connect-to-a-daemon).
3. Run `make tpui-check` to test the desktop and mobile clients.

For the Swift AppKit shell, see [macOS builds](../../native/tpui/macos/).

## Setup wizard

The wizard opens on first launch. Reopen it from **Settings → Setup wizard** or the command palette.

1. Choose how many settings to show. This leaves agent permissions unchanged.
2. Keep the current connection, choose **Install and start** to run TurboPaseo locally, or connect to another computer. **Skip for now** lets you finish offline.
3. Review the coding tools found on this computer and where each is installed. If none are installed, select a tool and choose **Install and set up**. **Installation details** shows the command to install it by hand. Setup checks the download and scans again when installation finishes.
4. For each supported tool, choose **Reuse**, **Sign in fresh** or **Skip**. Reuse copies a file-based sign-in into a private Subscriptions profile on this computer. The original files stay in place. You may need to sign in again when the copy expires. For a Keychain login or an older Subscriptions plugin, use fresh sign-in.
5. Preview the layout, select a send shortcut and choose when to receive alerts. Where available, **Enable dictation** downloads a model for your language and hardware. **Show advanced settings** lets you select the provider, model and device.
6. Review the choices and select **Finish** to save desktop preferences. If you chose **Choose sessions**, select past conversations to import next.

Connections, installations, account changes and voice settings take effect immediately. **Leave without saving** leaves those changes in place.

If the wizard offers **Review switch**, **confirming the switch stops one daemon and starts the other on the same `~/.paseo`.**

- **systemd user service:** keeps name, writes `~/.config/systemd/user/<service>.d/zz-turbopaseo.conf`, restarts, auto-reverts after 45 s if unresponsive (same as **Go back**).
- **No service:** runs `tp restart --force`.

## Find a setting

In **Settings**, press **Ctrl+F** (**Cmd+F** on macOS) to search all levels. Use the up and down arrows to select a result. **Enter** opens the group and **Esc** clears the search.

**Standard** is the default. **Simple** shows everyday controls, **Expert** shows all stable sections, and **Experimental** adds opt-in preview features. Choosing a result marked **Switch to Standard**, **Switch to Expert**, or **Switch to Experimental** changes the saved level. Lowering the level keeps hidden values.

Select a sample in **Text and layout** to focus its size slider. Adjust it with the arrow keys. **Appearance** and **Sidebar** share the same density setting. The **Chat** preview uses the reading width from **Text and layout** and the agent steps from **Better Paseo**.

**Notifications → Hide notification previews** replaces desktop alert titles and messages on this computer. Use **Send test notification** to check the result.

These settings affect everyone on the connected daemon. TPUI shows each control when the daemon supports it.

- **Agents → Check provider usage** allows the daemon to check account usage.
- **Agents → Terminal agent hooks** reports activity from agents started in terminals. Confirming installation or removal edits agent configuration files on the daemon host.
- At Expert level, **Agents → Metadata generation** sets instructions for workspace titles, branch names, commit messages and pull request drafts. Save an empty field to restore the default.
- At Expert level, **Git** limits how many Git processes start per second and how many run at once. Save each limit separately.

## Connect to a daemon

Leave an existing daemon running. If you need to start one, use `tp start` for [TurboPaseo](daemon.md#installation), `paseo daemon start` for [Paseo](https://github.com/getpaseo/paseo) or `paseo-bun daemon start` for the archived [Paseo Bun](https://github.com/maci0/paseo-bun).

Open TPUI or run `tpui` if it is on your `PATH`. The default endpoint is `ws://127.0.0.1:6767/ws`. For another endpoint, pass `tpui --url ws://<host>:<port>/ws`. On Linux and macOS, TPUI automatically switches to a TP3 Unix socket and shared-memory ring (SHM) when the local TurboPaseo daemon supports them.

TPUI restores tabs, groups and splits for each daemon. Open **?** in the sidebar to check the connection and see the UI build and available daemon version. If the local daemon does not respond, check its [status and logs](daemon.md#diagnostics).

### Local daemon control

Open via **Settings → Local daemon**, sidebar host switcher, **Settings → Connection**, or **Ctrl+K → Local daemon** (wraps [`tp`](daemon.md#commands)):
- **Lifecycle:** state, PID, listen address, release tag, active Linux cgroup limits; **Start**, **Restart**, **Stop** (last two confirm and warn on active agents).
- **Daemon runtime:** detects installed **TurboPaseo (native)** and **Standard Paseo** builds with version, path, and active badge; confirmed switching stops the running daemon and starts the selected runtime on port 6767, with one-click retry or restore if startup fails.
- **Standard Paseo** uses JSON over WebSocket. The switch confirmation and **Settings → Connection** show the [features unavailable on Standard Paseo](../../native/tpui/standard-paseo.ts). For a local daemon, see **Settings → Local daemon** or run `tp status`. Manage a running Standard Paseo daemon with `paseo daemon`.
- **Config:** edit/reset `memory`, `cpu`, `swap`, `tasks`, `sandbox`, mounts (limits apply next start/restart; mounts require stop+start).
- **Diagnostics:** copy `tp logs`, run `tp doctor` / `tp migrate --dry-run` (confirmed safe fixes without `--include-daemon`).
- **Installed releases** lists local versions. TPUI asks for confirmation before running `tp rollback`.

## Terminals and browser tabs

**+** opens a libghostty-vt terminal or embedded browser tab. Clients on one daemon (incl. mobile and stock 0.23.0) share terminals; size/colors follow last-active client.

Agent, terminal, browser, and Computer Use tabs split identically: drag to viewport/pane edge or center, right-click (**Split right/down**, **Show in place of** another pane's tab, **Close pane**), or use pane header selector; supports multiple side-by-side terminals/browsers, shortcuts (`Ctrl+\`, `Ctrl+Shift+\`, `Ctrl+[`, `Ctrl+]`, `Ctrl+Shift+W`, `Ctrl+Alt+\`), and palette split actions.

![Agent conversation with an inline diff split alongside an embedded browser and a terminal](../images/screenshots/tpui-split.png)

Agents use Paseo tools on these tabs (incl. stock daemons): `browser_*` (incl. frames; off until enabled in daemon settings or empty browser tab; agent-clicked popups open as background tabs), `capture_terminal`, `send_terminal_keys`. Page `confirm`/`prompt` works for user clicks/typing; under agent control, auto-denies and reports to agent.

Right-click links to copy or **Open in → Built-in/External browser**; left-click default in **Settings → Chat → Links** (**Open in → Settings**); Ctrl/Cmd-click opens externally. Defaults to bundled JetBrains Mono and **White on Black** terminal colors across all app themes; **Settings → Appearance → Terminal style** picks the terminal scheme independently, **Settings → Text and layout** sets installed monospace font and terminal size; box/block/arrow glyphs join on pixel edges; low-contrast text flips light/dark.

**Ctrl+\`**, palette **Quick terminal**, or backtick when no text field or terminal has focus toggles the workspace Quick Terminal (runs until `exit`; uses the selected terminal style, translucent except Win 2000; disabling in **Settings → Plugins** shows as a tab).

## Skills

In **Settings → Skills**, choose **Install TPUI skills** for the local machine or **Install Paseo skills** for the daemon.

- [tpui-tabbar](../../native/tpui/skills/tpui-tabbar/SKILL.md): groups tabs (Linux/macOS CLI: `tpui tabbar install-skill "$HOME/.agents/skills"`).
- [tpui-plugin](../../native/tpui/skills/tpui-plugin/SKILL.md): adapts Paseo plugin UIs (needs Bun, Node.js, repo checkout).
- [paseo-tidy](../../native/tpui/skills/paseo-tidy/SKILL.md): names projects/workspaces/agents on online hosts and adds missing icons (needs Bun).
- [tpui-bug-triage](../../native/tpui/skills/tpui-bug-triage/SKILL.md) & [tpui-bug-fix](../../native/tpui/skills/tpui-bug-fix/SKILL.md): diagnose/fix TPUI bugs (given to **Bug reports** agents).

Reload agent skills after install.

## Workspaces and agents

Use the sidebar to switch workspaces and see which agents need attention.

![A conversation with its tool calls, tasks and background work](../images/screenshots/tpui-chat.png)

**Inbox** lists agents needing input, failed, rate-limited, or unread (count excludes finished; **Finished** counts unread-only). **Working** lists running agents; >=3 min silence flags `quiet <duration>` (footer, sidebar, tab preview) with confirmed **Stop**. Open tool calls on idle agents show **Unfinished**. **Tools** holds tasks, schedules, resources, statistics; **Settings → Plugins** hides pages (schedules still run). Sidebar header shows active workspace/worktree and icon (hover branch/path, click switch); window title follows active workspace/agent/view.

### Agent profiles

A profile saves launch settings on the connected daemon. Everyone using that daemon can see the profile and its system prompt. Agents can read the description to decide when to use it.

1. Search Settings for **Agent profiles**. In **Agents**, choose **New profile**.
2. Enter a name and choose a provider. Adjust the provider controls as needed. Expand **Appearance and provider options** to set an icon, color or additional options as JSON.
3. Choose **Save profile**. The profile appears in the list when the daemon confirms the save.
4. Start a chat and choose **Profile** in the composer, or search the command center for the profile name. Review the settings before sending the first message.

The picker lists profiles with available providers in the order shown in Settings. To reorder profiles, clear the Settings list filter and choose **Move up**, **Move down** or **Move to top** in the menu of a profile.

**Clear profile** restores the previous launch settings. If you restart TPUI before sending, select the profile again. A badge above the composer identifies the profile TPUI used at launch. Editing or deleting a profile leaves existing agents unchanged.

In an existing chat, open the model menu and choose **Agent profiles** to apply runtime settings. A different provider stages a switch. System prompts apply only at launch.

### Workspace board

**Board** (right pane) posts workspace updates (<=4,000 chars, Shift+Enter newline; leading `@handle` queues turn; **Members** lists handles). Groups by day/author, shows **to** targets and New divider, pauses follow on scroll-up (**Latest** returns with unread count), expands on click, keeps/searches last 250 posts/workspace. **Install Paseo skills** includes [paseo-board](https://github.com/maci0/paseo/blob/0.23.2-tp/skills/paseo-board/SKILL.md).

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
- **Tools → Sweep** lists unpinned, idle workspaces quiet for at least a week. Filter by working tree status or choose **No agents**. The progress bar covers all filters.
  - Select a row in **Up next** or browse with `←` and `→`. Press `N` to skip without deciding.
  - Press `K` to keep a workspace out of Sweep for 90 days or `S` to snooze it for one week. Press `Z` to undo the last Keep or Snooze in this session.
  - Press `O` to open the workspace or `A` to review and confirm archiving.
- Keys: `Ctrl+1..9` open first 9 (hold Ctrl for numbers); `Alt+Left/Right` & mouse side buttons (`Ctrl+Cmd+arrow` macOS) visit history; `Alt+Q` cycles last 8 (`Q` steps, release opens).
- Palette **Conversations** drops filler words ("the one where") and searches the 2 longest terms (daemon exact-phrase match).

### Choosing a workspace

In Spydr and new schedules, the picker lists pinned workspaces first, then groups the rest by project in sidebar order. Agent arena uses the same picker when opened outside a workspace. New schedules also offer project folders without a workspace.

Type part of a workspace name, project, branch or path to filter the list. Use Up and Down to move between matches. Press Enter to choose a destination or Escape to keep the current one.

### Importing sessions

Setup wizard **Choose sessions** opens importer after **Finish**; **Start fresh** leaves sessions untouched. Windows: run `tp start` from PowerShell/MSYS where agent commands work (MSYS needs `.exe` or npm `.cmd`, not aliases/functions).

**Tools → Import sessions** (New workspace **Import a session**, palette; hide in **Settings → Plugins**) lists unimported host sessions (Claude Code, Codex, OpenCode, Pi, Copilot, etc.) newest first, filterable by search/agent/workspace: **Import** creates/opens agent in folder's or new workspace; ticked import sequentially (**Stop** preserves ticks); keys arrows/Space/Enter; remembered **Temporary folders** reveals `/tmp`/`.cache`; excludes Paseo-originated sessions (archived, `~/.paseo`, Paseo-enveloped prompts).

![Sessions of Claude Code, Codex and OpenCode, two of them ticked](../images/screenshots/tpui-import.png)

### Agents and changes

Open a conversation to review a turn, inspect the files it changed or check what the agent left running.

- `Ctrl+Shift+I` opens next needing attention without answering a request; `Ctrl+Alt+Enter` sends and advances (Cmd on macOS); right-click → **Open beside conversation** compares chats.
- **Changes:** file click opens overlay diff (Esc/outside closes); line click appends location+text to draft; **Turn edits** browses per-turn tool patches.
- **Disk** (local daemon, beside **Changes**): git worktrees (size, last use, workers) + agent files in `/tmp`, `/var/tmp`, `.scratch`, `~/.scratch`, `~/.cache` (named <=1 h after creation, excl. shared caches like `uv`), Antigravity scratch, largest first; click opens workspace/agent.
- **Processes** (beside **Disk**): workspace agent-spawned processes (**By agent** collapsing identical siblings, or **Tree**); filter command/PID/`:port`, toggle **All**/**Active**/**Ports**, sort **CPU**/**RAM**/**Name**/**Ports**, expand/collapse all; inspect cmdline/PID/PPID/folder/uptime/ports; confirmed kill per process/tree/group/agent.
- **Execution timeline** jumps to messages/tools/failures (1 timestamp = milestone); **Reply details** shows provider metrics; gauge opens **Turn statistics** + session totals; context meter marks compaction thresholds; **?** footer shows latency, layout time, protocol.

| Changes beside the conversation | [Subscriptions and their limits](#subscriptions) |
| --- | --- |
| ![Changed files in a side panel](../images/screenshots/tpui-changes.png) | ![Claude and Codex accounts with five-hour, weekly and model limits](../images/screenshots/tpui-subscriptions.png) |

| Task board | Schedules and heartbeats |
| --- | --- |
| ![Agents in columns by what they need](../images/screenshots/tpui-tasks.png) | ![Agents that run on a timer](../images/screenshots/tpui-schedules.png) |

## Agent arena

**Tools → Agent arena** runs a prompt on agents A and B plus a judge (picking provider and model for each, plus a workspace if outside one); all share workspace permissions (asked for written answers only) and may incur charges. Round stays in current client; chats save in workspace titled by role+question. Verdict leads; **Show all** expands answers.

Duel themes (**Gladiators**, **Pirates**, **Samurai**, **Space**, **Wild West**): text strikes, thinking charges, tool calls trigger named moves (HP/MP decorative); judge's 1st line names winner (loser meets lions/sharks/dragons/aliens/crocodiles; ties spare both). Disable flash/shake in **Settings → Appearance → Motion → Animate the interface**; hide duel/audio via header image button or **Zen mode** (keeps pref). Starts muted; speaker enables fighters/announcer/crowd/battle SFX (result/crowd only without animation). Remembers last providers/models/mute across arenas/restarts; duel toggle shared. Clickable pre-round scene (poke fighter, pet beast, ask judge) hides 9 secrets.

![A samurai has won a round. The verdict and both answers follow below the duel](../images/screenshots/tpui-arena.png)

## Spydr

**Tools → Spydr** splits work across agents in one workspace. Agents share your permissions and may incur charges. Keep TPUI open to launch new agents. Runs resume when you reopen it.

1. Name the task, choose a [workspace](#choosing-a-workspace) and check the provider and model.
2. Open **Run options** to adjust the split depth for this run. The default is three levels. A high workload warning estimates how many tasks the run can create before retries. Changes to concurrency, workers per task and task limits also affect other runs on this daemon.
3. Select **Start** or press Ctrl+Enter (⌘ Enter on macOS). The sidebar counts active runs and those awaiting approval.
4. Select a task or use the arrow keys to inspect results, reviews and chats. Enter opens the root from the web when no task is selected. Approve the final result or send it back with feedback. Press N on the web to start another draft.

Spydr defaults to four agents across runs, one worker per task and 40 tasks per run. Multiple workers receive instructions to return answers without editing files. Spydr archives finished chats unless **Keep chats** is on.

Open Spydr settings for **Limits**, role assignments under **Models**, and **Presets**. Applying a preset replaces role assignments. Disable Spydr in **Settings → Plugins**.

![A task split into subtasks in a spider web, with a spider for each agent at work](../images/screenshots/tpui-spydr.png)

## Resources and cleanup

**Resources** shows CPU, RAM, disk, network, DB activity, and processes (agents/terminals/scripts) by project/agent (**Simple**/**Standard**/**Expert**), plus per-project disk, FS/SQLite stats, leftover systemd units, scratch files, sessions/memories, and cleanup. Menu beside **Refresh** sets daemon CPU limit ([limits](daemon.md#memory-and-cpu-limits)).

![Processes of each agent with their CPU, memory and disk use](../images/screenshots/tpui-resources.png)

**Cleanup** (`paseo-cleanup`) lists silent subagents and >1 h agent-spawned host processes (excl. MCP servers; click opens chat), plus >=7 d idle agents/workspaces and empty projects for single/bulk archive/remove (skips pinned/open/busy). Dirty or unmerged worktrees list separately with reasons and cannot archive there. Ending an idle agent's subagents reloads; failures stay listed with errors.

## Statistics

**Statistics** (disable in **Settings → Plugins**) tracks local Claude Code, Codex, OpenCode, Antigravity, and microagent tokens, API list-price cost, and edit-tool lines by model/thinking/provider/project/agent/subagent + 1-year calendar. **Your favorites** shows top agent/model/project/weekday/hour (by requests) and most-sent Paseo user prompt (excl. agent/schedule/restart prompts; stored from 2nd send). Click days/rows/favorites to filter.

First scan reads all transcripts + Paseo history (minutes); open TPUI refreshes every 5 min. Stored in `~/.local/state/tpui/statistics.db`, surviving `~/.claude`/`~/.codex`/account deletion (open page first for recent minutes). Prices auto-refresh weekly from models.dev (or **Update prices**), sending no usage data; delisted models keep last prices.

![Cost per day, favorites, a calendar of activity and totals for 30 days](../images/screenshots/tpui-statistics.png)

## Budgets and voice

**Settings → Budgets** sets token and US dollar limits per session. Check [model prices and effort hints](model-usage.md) before choosing a limit. **Reset to default** clears the draft limits. Choose **Apply budgets** to save. While connected, TPUI warns or requests a stop at the limit. Providers can omit, round or delay totals, so usage can exceed the limit.

In **Settings → Voice**, **Test input** checks the system microphone locally for three seconds. **Hold Space to dictate** sets the delay in an empty message box (2.0 seconds by default). Choose a benchmark preset or configure the device (Auto, GPU or CPU) and provider. Models can run locally (sherpa-onnx or downloadable transcribe.cpp GGUF) or on an OpenAI-compatible service.

## Plugins and YOLO mode

**Settings → Plugins** counts installed and enabled daemon plugins and known updates. **All** also shows built-in pages and directory entries loaded through **Discover**. Search by name, ID, description, source, author or category.

- Select a card to inspect its source, preview, capabilities, UI choice and diagnostics. Select the preview to enlarge it. Use the arrow keys to switch screenshots and Escape to close. Without a screenshot, the preview illustrates the interface with sample data.
- A daemon plugin’s switch controls the plugin on the host. Open its details to restart it or read its log. A standalone page’s switch controls its visibility in this app. Use **Remove** and confirm to uninstall a plugin. Required plugins stay enabled and installed.
- In **Discover**, select **Install** and review the source. Choose **Trust and install** only if you trust the plugin to run with the daemon’s permissions.
- Choose **Check for updates** on supported daemons. **Updates** lists available changes. **Update** applies the revision proposed by the daemon. Local checkouts stay under your control. Bundled plugins update with TurboPaseo.

### Plugin controls

See [bundled plugins](daemon.md#bundled-plugins) for installation and [Manager](../../plugins/paseo-manager/README.md) for voice commands and saved preferences.

- **YOLO mode** (sidebar; hide in **Settings → Plugins**): auto-approve 15 min, 30 min, 1 h, or **Until turned off** (timer, **Add 15 min**, **Keep on**); `/yolo`, `/yolo off`, `/yolo log`. Shows if the daemon's `paseo-yolo` is on and can turn it off; for its UI open row → **Plugin UI** → **Turn on** (compile if prompted).
- **Aliases** (`paseo-alias`): lists slash commands (search at >=6); appears after save, keeping form text+error on failure/conflict; `/alias add <name> <text>`, `remove <name>`, `list`.
- **Daybreak / nested:** `paseo-daybreak` adds Codex **Daybreak** on New workspace (even with **Plugin UI**; other compiled-plugin composer items show in chats only). `nested-workspaces` is web-only (TPUI nests natively).
- **Settings → Experimental** (unlocked by the 4th **Settings level**, **Experimental**, after `Simple`/`Standard`/`Expert`; also discoverable via Settings search or `Ctrl+K` **Open Experimental settings**, which switches the level to **Experimental**) surfaces opt-in preview toggles (**Porffor AOT compiled plugins**, **Official daemon plugin catalog**) with immediate persistence and **Reset all experimental features** when any flag is enabled.

### Subscriptions

With `paseo-subscriptions` enabled on the daemon, open **Subscriptions** to compare accounts and choose which one an agent uses.

1. Select **Add account** and a provider. Sign in or choose a supported API or cloud credential. API accounts bill by usage.
2. Check the account card for sign-in errors, usage and reset times. The bars show the percentage used. **Max** marks an account’s configured quota ceiling.
3. Use the star to set the provider default or choose an account for the next agent. In an existing chat, use the composer’s account picker or send `/account` followed by the account label.

Open the card menu to rename an account, configure its proxy or change its routing priority. **Subscription settings** controls when agents move and whether interrupted turns resume. **Registry backups** lets you select a saved registry to restore.

**Account display** at the top of the page switches between cards and a table, filters the accounts and sorts them. **Planning** lists the coming resets, renewals and spending limits.

## Bug reports

TPUI captures crash logs and can run an agent (most-used agent/model/thinking) to triage, file an issue, or draft a fix PR in `~/turbopaseo-bugs`, creating one workspace per bug under the **TurboPaseo Bug Triage** project. Starts via post-crash **Find the cause** or **Tools → Bug reports → Report a bug** (description+screenshots); agent asks in chat.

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

TPUI checks for crashes at startup and when reconnecting to a local daemon.

- Recurring crashes reuse Bug ID; skips prompts if PR open or **Don't ask again**.
- Shows missing prereqs (Git, Rust, authenticated [GitHub CLI](https://cli.github.com)) with commands.
- Local daemon required. Fatal TPUI crashes prompt next start (Windows logs panics only). Daemon crashes detect on reconnect from `daemon.log`; fixes require clicking **Write a fix** (even in **Full auto**), touch only this repo's daemon code, never open `paseo` submodule PRs. Disable in Bug reports settings or **Settings → Plugins**.

![A fix that waits for approval, with its files and the text of the pull request](../images/screenshots/tpui-bug-reports.png)

## Ambient views

Use Stroll to see agent status, Vibe mode to hear activity or the graph to trace messages between agents.

### Stroll

**Stroll** (`Ctrl+Shift+P`): running agents walk a promenade, idle doze on a bench, finished wait with a balloon; click opens.

![Agents walking and dozing on a promenade by the sea](../images/screenshots/tpui-stroll.png)

### Vibe mode

**Vibe mode** (`Ctrl+Shift+J`, sidebar footer disc): agents as record grooves/typefaces; actions play notes, pointer bends light, old captions drift. Repeating phrase = question (`J` jumps), resolving chord = done, silence = idle. Hold Space to dictate (release sends; tap stays open until Enter), ducking music 50%; words fly into label and pulse on send. Other boxes use `Ctrl+D`/mic. Entry and exit leave YOLO mode unchanged; the top bar's lightning button turns it on.

Top bar / `S` crossfades (2 s) 9 styles ([recorded notes](../../native/tpui/assets/instruments) + local synth; macOS/Windows default audio, macOS prompts once for mic; Linux PipeWire/PulseAudio/ALSA/FFmpeg): **Orbit** (organ swells, cellos, violins), **Focus** (upright piano, drone), **Drive** (kick, synth bass, backbeat claps), **Reggae** (steelpan, offbeat guitar, organ), **Jazz** (muted trumpet, upright bass, brushed drums), **Chiptune** (C64 SID arps, sawtooth bass), **Marimba** (wooden bars, hand drums), **Erhu** (erhu, guzheng, dizi flute, pipa tremolo), **Classic** (bells on read, louder plucks on bigger edits, drums on commands).

All except Classic track local **Resources** (CPU accents, RAM stereo width, disk echo; toggle **Sync to Resources**). `V` changes mood/key/tempo. `P` / **Potato** toggles [low-power panel](../images/screenshots/tpui-vibe-potato.png) (black dark / cream light; click name/paddle selects lamp column, hex display freezes/resumes buffer); panel/sound/sync persist. Shows 10 agents (`[`/`]` step, `PgUp`/`PgDn` switch banks; audio/rim cover all). <=4 voices/step (2 in Focus); questions/failures prioritize.

![A record with a groove for each agent and a mark for everything it did](../images/screenshots/tpui-vibe.png)

### Agent graph

3D/2D galaxy: projects = systems, longer history = larger planet, working = star, inter-agent messages = comets. Click shows stats/recipients; `Space` replays growth; filter isolates 1 project. Persists seen agents in `~/.local/state/tpui/agent-graph.db` past deletion/unlisting; renders 2,000 most recent.

![Agents as planets and stars, joined by the messages between them](../images/screenshots/tpui-graph.png)

## Appearance and motion

Sidebar palette icon previews themes on hover (click saves, Esc cancels); also **Settings → Appearance**. **Afterburner**: navy panels, amber buttons, ice-blue links. **Windows 2000** (`tpui --theme win2k`): own window controls, menu/status bars, beveled controls, scroll arrows, [win2kcss](https://github.com/maci0/win2kcss) icons, dark Command Prompt terminal. **Windows XP** (`tpui --theme winxp`): Luna cream chrome, glossy royal-blue titlebar with coral-red close button, rounded controls with amber hover glow, orange-topped tabs, green primary accents, dark Command Prompt terminal.

![A conversation and its changes in the Windows 2000 theme](../images/screenshots/tpui-windows-2000.png)

**Windows Vista Aero** (`tpui --theme vista-aero`): dark sapphire, teal/emerald Aurora ribbons, glass streaks, glossy chrome. **macOS Liquid Glass** (`tpui --theme liquid-glass`): frosted crystal, bokeh, iridescent rims, capsule controls.

**Settings → Appearance → Window titlebar** (`tpui --titlebar custom|system`) defaults to **Custom**, drawing a theme-matched titlebar (Vista Aero glass, macOS Liquid Glass traffic lights, or standard light/dark) with drag, double-click maximize, edge resize, and right-click window menu. **System** uses the native OS titlebar synced to the active light or dark theme (Windows 2000 and Windows XP always use their classic titlebars).

| Windows Vista Aero | macOS Liquid Glass |
| --- | --- |
| ![A conversation and its changes in the Windows Vista Aero theme](../images/screenshots/tpui-vista-aero.png) | ![A conversation and its changes in the macOS Liquid Glass theme](../images/screenshots/tpui-liquid-glass.png) |

Double-click side-panel edge to fit visible text. Animations (slides, folds, rows/tabs/streams, curtain themes, composer light closing into rings: green done, amber question, red failure) are interactive from frame 1; disable in **Settings → Appearance → Motion**.

Animated frames sync to refresh. Disabling **Settings → Appearance → VSync** redraws focused windows uncapped (more power, possible tearing; `--renderer glow` needs restart, ignored on Wayland). **Max FPS** (`Uncapped`, presets, 15-1000) caps animated repaints without waking idle frames or delaying input (min with VSync).

**Zen mode** (`Ctrl+Shift+H`, sidebar footer leaf, **Settings → Appearance**, `Ctrl+K`) makes window grayscale and still (stops spinners/pulses/cursor/scroll; hides turbine/traffic graph/Arena duel; locks Vibe to Potato; replaces dot colors with shapes for failed/rate-limited/finished/idle; browser animations continue); off restores theme/motion.

Tabs activate on mouse-down. Linux with unlimited `ulimit -l` locks memory out of swap until >1/16 RAM.

## Daemon settings

**Settings** edits daemon-wide options for all clients: enabled providers, provider settings (e.g. Antigravity **Queued messages**), agent tools, post-restart/1-hour idle behavior, global system prompt.
