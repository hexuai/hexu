# hexu desktop guide

Run coding agents across [backends](../reference/backends.md) and review work beside terminals or browsers. Native Rust (fastframe, egui, wgpu). Screenshots use demo data.

[All docs](../README.md) · [Daemon](daemon.md) · [Mobile apps](../user/mobile.md)

- **Start:** [Install/build](#install-or-build) · [Wizard](#setup-wizard) · [Connect](#connect-to-a-daemon) · [Compatibility](#daemon-compatibility) · [Runtimes](#local-daemon-control)
- **Navigate:** [Workspaces](#workspaces-and-agents) · [Find](#finding-a-workspace) · [Sweep](#sweep) · [Import](#importing-sessions) · [Changes](#agents-and-changes)
- **Launch:** [Profiles](#agent-profiles) · [Subscriptions](#subscriptions) · [Schedules](#schedules)
- **Coordinate:** [Manager](#manager) · [Board](#workspace-board) · [Panes/terminals/browser](#terminals-and-browser-tabs) · [Computer Use](#computer-use) · [Arena](#agent-arena) · [Hive](#hive)
- **Monitor:** [Resources/cleanup](#resources-and-cleanup) · [Statistics](#statistics) · [Bug reports](#bug-reports)
- **Configure:** [Settings](#find-a-setting) · [Skills](#skills) · [Plugins/YOLO](#plugins-and-yolo-mode) · [Budgets/voice](#budgets-and-voice) · [Daemon](#daemon-settings)
- **Customize:** [Appearance/motion](#appearance-and-motion) · [Stroll](#stroll) · [Vibe](#vibe-mode) · [Graph](#agent-graph)

## Install or build

[Download hexu](https://hexu.ai/#install). Verify the file using the `.sha256` from the same release. See [release tracks](../releases/releases.md#release-tracks) for the desktop binaries and packages.

| Platform | Steps and requirements |
| --- | --- |
| Linux x64 | `hexu-installer-linux-x64` (3.7 MB static musl GUI installer), `hexu-ui-linux-x64`, or `hexu-ui-linux-x64.AppImage`; `chmod +x` (or properties). `hexu-ui` needs glibc 2.28+, Vulkan/OpenGL, Wayland/X11. |
| Linux Flatpak | `flatpak install --user ./hexu-ui-linux-x64.flatpak`, then `flatpak run ai.hexu.app` ([details](https://github.com/hexuai/hexu-ui/blob/main/linux/README.md#flatpak)). |
| macOS 13+ | Universal `hexu-ui-macos.dmg`; run `hexu.app` or drag to Applications. Unnotarized: **System Settings → Privacy & Security**. |
| Windows 10+ x64 | `hexu-ui-windows-x64.exe` from writable folder (in-place updates). Unsigned: verify SHA-256; in Edge choose **… → Keep**, then **Delete ⌄ → Keep anyway** (on launch: **More info → Run anyway**). State: `%APPDATA%\hexu-ui`, `%LOCALAPPDATA%\hexu-ui`. |

Select **Install hexu** in the [wizard](#setup-wizard) or **Settings → Updates**. Check the destination first. This adds Windows Start/Linux app menu entries or copies to `/Applications` or `~/Applications` on macOS. Linux/macOS also support [`install.sh`](https://github.com/hexuai/hexu-cli/blob/main/install.sh).

Downloads use SHA-256. Existing `hexu` in `~/.local/bin` (`$HEXU_PREFIX/bin`) stays. No `PATH` change needed. Failed downloads leave the app installed. Select **Retry hexu CLI** online. **Not now** dismisses for this session, **Don't ask again** permanently.

### Updates

Shortly after launch and every 6 h, hexu checks `hexu-ui`, `hexu` and `hexu-server`. The bottom-left notice and **Settings → Updates** show available or ready versions. **Updates** has a card each for the desktop app, the local server and the CLI, with its own version and progress. **Roll back** returns the server or the CLI to the version before. **Update all** appears when more than one has an update.

- Click to update and restart. **Daemon reloads can stop agents** and require confirmation.
- **Dismiss** hides the notice until another version. Zen Mode, Settings and dialogs hide it temporarily.
- **Update and restart automatically** defaults on. After SHA-256 verification, `hexu-ui` installs and restarts after 3 s idle. Source builds only restart into new builds. CLI and server updates require clicks.

#### When a new version does not start

If `hexu-ui` exits before displaying its window for one second, hexu restores and starts the previous version. For a windowless hang, end it manually and relaunch. The notice and **Settings → Updates** identify the skipped version. **Try again** reinstalls it.

hexu keeps the current and 3 previous versions in [`versions/hexu-ui`](daemon.md#earlier-versions-and-automatic-rollback) for `hexu` installs, otherwise `~/.hexu/ui/versions/`. Flatpak and source builds lack automatic rollback. For Flatpak use `flatpak update --commit`.

### Build from source

[Source build](https://github.com/hexuai/hexu-ui) (Rust 1.98+, Zig 0.17+):
1. `make release` (or `make release HEXU_UI_PGO=1` for [two-pass PGO](../performance/performance.md#profile-guided-build)).
2. Launch `./builds/hexu-ui/hexu-ui` (`hexu-ui.exe`); [connect](#connect-to-a-daemon).
3. `make check` runs the desktop crate’s tests. The Android and iOS checkouts have their own test suites.

Swift AppKit shell: [macOS builds](https://github.com/hexuai/hexu-ui/tree/main/macos).

### Deep links

`hexu://` and `paseo://` share routes and case-insensitive scheme names. `hexu-ui "hexu://settings/connection"` opens Connection settings in the existing window if available.

Use `hexu://` from other apps. Linux and Windows installers preserve existing `paseo://` handlers. Linux desktop entries and macOS bundles advertise both schemes.

## Setup wizard

The desktop wizard opens on first launch. Reopen it via **Settings → Setup wizard** or the Command Center. For the browser client, see [connecting to an existing backend](../user/getting-started.md#connect-to-an-existing-backend).

1. Choose a [settings level](#find-a-setting). Permissions stay unchanged.
2. **How do you use AI?** sets initial sidebar tools, CPU activity and FPS HUD. **Just getting started**, **Daily builder**, **Orchestrating a fleet** and **Daredevil** are available. Daredevil also enables experiments without arming YOLO. Adjust **Settings → Plugins** later. Rerunning preserves manual edits unless you select a preset.
3. Keep the connection, choose **Install and start** locally, or choose **Connect to another computer**. For another computer, paste its complete pairing link or enter its WebSocket address. Use **Skip for now** to set up a connection later.
4. Review detected tools, paths and logins (`PATH`, Homebrew, winget, MSYS2). If none, check Node.js/npm and choose **Install and set up**. hexu verifies downloads and rescans. **Installation details** gives the manual command.
5. **Reuse** copies file logins into private local Subscriptions profiles, preserving originals. Sign in again on expiry. Alternatively **Sign in fresh** (Keychain or older Subscriptions plugin) or **Skip**. Manage remote accounts in host [Subscriptions](#subscriptions).
6. **Connect your tools** (skippable) lets you pick from popular built-in Connectors (staged as read-only, lazy-on-demand MCP entries) and jump to **Settings → Connectors** after setup.
7. Preview layout, [**Feel**](#playful-or-calm), send shortcut and alerts. **Enable dictation** downloads a language/hardware-matched model. **Show advanced settings** selects provider, model and device.
8. Review and **Finish** to save desktop preferences. **Choose sessions** opens import.

**Leave without saving** keeps immediate connection, installation, account and voice changes.

**Review switch**: check [compatibility](#daemon-compatibility) first. **Confirming interrupts active work.** The new daemon uses the [same backend home](daemon.md#shared-paseo-home).

- Systemd user service: `hexu migrate` creates `hexu.service` from it and starts that; the earlier service runs again on failure or 45 s timeout. **Go back** returns to it.
- No service: `hexu restart --force`.

### Playful or Calm

**Feel** changes entertainment defaults only. **Calm** disables both below.

| Setting | Turn it on again |
| --- | --- |
| Agent Arena duel and its sounds | **Settings → Animations & effects → Arena visualizations** or **Show visualizations** on the Agent Arena page |
| Home animation | **Settings → Animations & effects → Home animation** |

**Playful** (default) preserves both unless switching from **Calm**, which enables both. Reruns preserve later edits unless you change answers. Neither choice changes motion, activity indicators or alerts.

![The Feel choice with Calm selected, beside a preview of the home page](../images/onboarding/hexu-ui-setup-feel.webp)

## Find a setting

**Settings** search: `Ctrl+F` (`Cmd+F` macOS) across all levels; arrows pick, **Enter** opens, **Esc** clears. Levels accumulate:

| Level | Pages | More on pages of a lower level |
| --- | --- | --- |
| Simple | Appearance, Text and layout, Chat, Notifications, Updates | |
| Standard (default) | Animations & effects, Sidebar, Keyboard shortcuts, Timeline & tasks, Voice, Agents, Manager, Skills, Plugins, Connectors, MCP, Budgets, Connection, Local daemon, Bug reports | Window titlebar; code font, reading width, split view; sending while an agent runs, conversation display; alert events |
| Expert | Git, Performance (including Adaptive prefetch), Doctor | Agent shell, metadata, system prompt, tools, workspace limits; Manager request log; resource limits, mounts and migration check |
| Experimental | Experimental: microVMs, Auto-optimize, compiled plugins, plugin catalog, Agent Freeze, Shared Board, each with its risk | Building plugins from source |

Links and search results open their page at any level and raise the level when needed.

**Switch to** raises saved level; lowering keeps hidden values. **Keyboard shortcuts**: click to record key or two-key chord; fix conflicts by rebinding/resetting; works inside focused terminals.

**Text and layout** sample focuses slider (arrows adjust). **Chat → New chats** sets the default agent and model; choosing others for a new chat changes them too. The **Chat** preview reads **Text and layout** width + **Timeline & tasks** steps.

**Notifications**: **Standard** (selected events), **Needs input** (questions/permissions), **Quiet** (desktop silent; phones alert). **Hide notification previews** replaces titles/messages with generic notice. **Send test notification** checks delivery.

Toasts above the composer pause on hover. Errors and warnings last longer and allow dismissal.

Daemon-wide (when supported):
- **Agents → Check provider usage**: polls account usage.
- **Agents → Terminal agent hooks**: reports terminal-agent activity (confirming edits host configs).
- Expert **Agents → Metadata generation**: title/branch/commit/PR prompts (blank = default).
- Expert **Agents → Workspace limits**: [containment](daemon.md#per-workspace-containment) (blank = unlimited).
- Expert **Git**: max Git starts/s and concurrent (save separately).

## Connect to a daemon

Leave running daemons alone. For local startup use [`hexu start`](daemon.md#installation), `paseo daemon start` or archived `paseo-bun daemon start`. [Custom backends](../reference/backends.md) also work.

Launch `hexu-ui` (default `ws://127.0.0.1:6767/ws`) or `hexu-ui --url ws://<host>:<port>/ws`. Linux/macOS switch automatically to TP3 Unix socket + SHM on supported local backends.

Tabs, groups and splits restore per daemon. The sidebar picker shows live status (**Unknown** without presence). **?** shows connection, UI build and daemon version. If unresponsive, check [status/logs](daemon.md#diagnostics).

[Pair devices](daemon.md#pair-another-device) via **Settings → Connection → Show pairing QR code** or **Copy pairing link**. Pairing details hide on leaving Connection and stay out of clipboard sync.

### Daemon compatibility

[Paseo paths, capabilities and shared storage](../reference/paseo-compatibility.md) · [Custom servers](../reference/backends.md)

### Local daemon control

**Settings → Local daemon** (via Settings, host switcher, or `Ctrl+K` / `Cmd+K` Command Center). Check home, PID, address, release, Linux limits first.

Missing `hexu`? **Install hexu CLI** verifies SHA-256 and refreshes status. **Settings → Updates → Install hexu CLI and server** and wizard **Install and start** fetch a missing CLI first.

1. Compare **hexu (native)** and **Standard Paseo** paths/versions (active badge = running).
2. **Switching interrupts work.** Confirm after [compatibility check](#daemon-compatibility) to switch on port 6767.
3. Verify badge; retry/restore on failure. Manage Standard Paseo via `paseo daemon`.

hexu **Start**, **Reload** (worker only; update launcher or Restart if missing), **Restart**, **Stop** use [launcher](daemon.md#commands) (last 3 confirm). [Limits](daemon.md#memory-and-cpu-limits) apply next start/restart; [mounts](daemon.md#temporary-filesystem) need stop + start.

**Logs**: copy logs, open [Doctor](daemon.md#diagnostics). **Installed releases**: retained versions, confirms rollback. At Expert: **Resource limits and hexu config** and **Migration check** (preview; fixes exclude switching).

## Terminals and browser tabs

**+** opens libghostty-vt terminal or browser; all connected clients (desktop, mobile, and compatible Paseo clients) share terminals (size/colors follow last active).

Drag agent, terminal, browser, file preview, or Computer Use tabs to edges to split. Drop headers on centers to swap. Right-click to split, **Show in place of** or close. Drag dividers to resize. **Settings → Text and layout → Split pane gap** allows 0 to 12 px (reset 2 px).

| Action | Default (`Cmd` on macOS) |
| --- | --- |
| Split right / down | `Ctrl+\` / `Ctrl+Shift+\` |
| Previous / next pane | `Ctrl+[` / `Ctrl+]` |
| Maximize / restore | `Ctrl+Shift+Enter` |
| Close pane / all splits | `Ctrl+Shift+W` / `Ctrl+Alt+\` |

![Checkout conversation beside a browser preview and a terminal showing passing tests](../images/screenshots/hexu-ui-split.png)

### Terminal controls

`Ctrl+F` (`Cmd+F` macOS) searches; `Enter`/`Shift+Enter` steps, `Esc` closes. Right-click OSC 8 links, URLs, or file paths for actions.

- **Quick terminal**: Command Center or `` Ctrl+` `` (`` Cmd+` `` macOS; bare backtick outside inputs/terminals); runs until `exit`, translucent except Win 2000. Disable in **Settings → Plugins** for tab.
- **Settings → Appearance → Terminal style** (default **White on Black**, independent of theme); **Text and layout** sets font/size (default JetBrains Mono). Inline IME preedit, pixel-aligned box/block/arrow glyphs, contrast boost.

### Remote terminals

Direct or [SSH](daemon.md#connect-over-ssh-hexu-ssh). Resumes from last received byte after sleep/roaming (if supported/buffered); replays buffered keys in order.

- **Forward remote port:** click listening port in **Processes** (opens built-in browser). **Port forwarding** lists ends + **Stop forwarding**.
- **Reverse forward:** **Forward a port** → **To** host → local port (opt. host port) → **Forward** (remote hexu).
- **Upload file:** drop into remote terminal (inserts remote path if supported); local drop inserts shell-escaped path.
- **Clipboard sync:** opt-in per trusted client (**Settings → Connection → Clipboard sync**, default off); pause for sensitive copies.

### Browser controls

Right-click links to copy or pick built-in/external (default: **Settings → Chat → Links**; `Ctrl`/`Cmd`-click opens externally).

Agents can call `capture_terminal` and `send_terminal_keys`. Enable `browser_*` tools (including frames) in daemon settings or an empty browser tab. Agent popups open in background tabs. hexu denies and reports agent-controlled page prompts and confirmations. Answer them during manual interaction.

## Skills

For offline installation and scripted updates, see [manage local skills](daemon.md#manage-local-skills).

**Settings → Skills**: **Install hexu skills** (local Linux/macOS) and **Install built-in skills** (daemon).

- [hexu](../../skills/hexu/SKILL.md), [hexu-advisor](../../skills/hexu-advisor/SKILL.md), [hexu-committee](../../skills/hexu-committee/SKILL.md), [hexu-handoff](../../skills/hexu-handoff/SKILL.md), [hexu-help](../../skills/hexu-help/SKILL.md), [hexu-plugin](../../skills/hexu-plugin/SKILL.md): core Hexu orchestration, help, and plugin skills (with `paseo` / `paseo-*` backwards compatibility).
- [hexu-ui](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui/SKILL.md): desktop guide covering Manager actions, Visual Ask, Computer Use, split panes, embedded browser, Arena, Hive, Kanban, themes, and shortcuts.
- [hexu-ui-tabbar](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-tabbar/SKILL.md): tab groups (`hexu-ui tabbar install-skill "$HOME/.agents/skills"`).
- [hexu-ui-plugin](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md): adapt plugin UIs for `hexu-ui` (Bun, Node.js, repo checkout).
- [hexu-tidy](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-tidy/SKILL.md): names projects/workspaces/agents on online hosts, adds icons (Bun; keeps existing `paseo-tidy` installs updatable).
- [hexu-ui-bug-triage](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-bug-triage/SKILL.md) & [hexu-ui-bug-fix](https://github.com/hexuai/hexu-ui/blob/main/skills/hexu-ui-bug-fix/SKILL.md): diagnose/fix hexu bugs (used by **Bug reports** agents).

**Doctor** and **Skills** flag modified/outdated copies (**Open Skills** shows their folders). **Update** overwrites bundled files (incl. local edits), backs up to `.hexu-ui-backup-<name>-<timestamp>/original`, and rechecks. Reload agent skills afterward.

## Workspaces and agents

Sidebar switches workspaces and shows attention state; header shows workspace/worktree (hover: branch/path; click: switch).

![A checkout conversation with a shipping calculation and a test run](../images/screenshots/hexu-ui-chat.png)

- **Inbox**: questions, permissions, failures, rate limits, unread replies (excl. finished). **Finished**: unread only.
- **Working**: marks quiet after 3 min silence (check before confirming **Stop**). **Unfinished**: open tool calls on idle agents.
- **Tools**: tasks, schedules, resources, statistics. Hide pages in **Settings → Plugins** (hiding Schedules keeps jobs running).

### Manager

With `manager` enabled, Shift-click the pinned row above the sidebar or vertical tabs to open Manager alongside the current view.

Hold `Ctrl+Space` and release, or tap once to start and again to finish. Transcription sends automatically unless [review is enabled](#budgets-and-voice). During recording, **×** removes captured UI attachments such as selected chat text. `Esc` cancels before sending.

**Settings → Manager → Instant commands** lets hexu execute fully understood interface commands locally. Watch the lightning preview. Release to execute, or wait 0.8 seconds in silence after tap recording. Try “turn on Vibe Mode, but don't make it fullscreen”, “switch to light mode and hide the sidebar”, “make the font bigger” or “go to the billing workspace”.

Questions, conditions, incomplete matches and stop/close/archive/approval requests go to Manager. Your next message reports local actions. Disable Instant commands to send interface commands to Manager too.

Ask e.g. “Which agents need my approval?” or “Show the last 30 lines of the build terminal beside this chat.” Triages Inbox, manages Hive, arranges panes, navigates browser, runs commands, schedules work, switches accounts (confirm targets first).

Manager can inspect current settings, open **Execution timeline** or **Auto-optimize**, and change live settings. With a local daemon managed by `hexu`, it can read `hexu config` and set [experimental `ugit`](daemon.md#git-executable).

Manager can list and read sanitized read-only summaries across plugins (including YOLO, Cleanup, Alias, Daybreak, Computer Use, Subscriptions, and installed Plugin Shop extensions) via `manager_plugin_summaries`. See [plugin summary contract](../reference/plugin-summaries.md).

**Memory** inspects, edits, compresses, or deletes saved preferences. See [action reference](../../plugins/manager/README.md#action-reference) and [live window access](../../plugins/manager/README.md#live-hexu-requests).

#### Find slow and failed requests

- `hexu-ui --manager-log` shows `Ctrl+Space` stage times from first word through action, slowest requests, recent failures and potential instant commands.
- `hexu-ui --manager-log --json` includes all records with text, live corrections, model, effort, context size, reasoning time, tool and window actions/results, and repeat requests.
- Reply timing requires pinned Manager or open chat. State files `manager-requests.jsonl` and `manager-requests.1.jsonl` stay local, user-only (~8 MB total). Disable under **Settings → Manager → Log Manager requests** (Expert).

[Recording limits and review](#budgets-and-voice)

### Agent profiles

Reuse launch settings/instructions across workspaces. Everyone on the daemon can see the profile and its system prompt; agents read the description to decide when to use it.

1. **Settings → Agents → Agent profiles → New profile**.
2. Name, provider, controls; **Appearance and provider options** adds icon, color, JSON options.
3. **Save profile** (appears once daemon confirms).
4. Pick **Profile** in composer / **New workspace**, or Command Center **New agent with** `<name>`; review before sending.

Lists available providers in Settings order (clear filter → **Move up**, **Move down**, **Move to top**). **Clear profile** restores prior settings; restart before send clears selection. Badge shows launch profile. Edits/deletes leave running agents unchanged.

Existing chats: model menu → **Agent profiles** (runtime settings; new provider stages switch; system prompts launch-only).

### Workspace board

**Board** (right pane) posts workspace updates (<=4,000 chars, `Shift+Enter` newline; leading `@handle` queues turn; **Members** lists handles). Groups by day/author, shows **to** targets and New divider, pauses follow on scroll-up (**Latest** returns with unread count), expands on click, keeps/searches last 250 posts/workspace. **Install built-in skills** includes [paseo-board](https://github.com/hexuai/hexu-paseo/blob/0.23.3-hexu/skills/paseo-board/SKILL.md).

![Workspace board with a pinned shipping question, a reply and a New divider](../images/screenshots/hexu-ui-board.png)

### Computer Use

[Computer Use](../../plugins/cua-driver/README.md) adds right-pane **Computer Use** tab, **Tools → Plugins** page (compiled plugins on), composer pill, palette **Explorer: Computer Use** / **Split with Computer Use**:
- **Where this agent works** (agent/workspace default): **Off**, **Let it choose**, **This computer**, **Its own desktop** (Podman/Docker); last 2 stream live while visible.
- **Take control** pauses agent; **Hand back** resumes. Container view goes full (clicks send input). **Open Computer Use in split pane** sits top of tab.
- **Setup**: host prereqs (**Copy command**, **Pull desktop image**, **Recheck**; mirrored in `hexu doctor`).
- **Diagnostics**: health, permissions, custom socket.

![Computer Use panel with four places to work in a grid, two of them showing a live screen, beside an agent](../images/screenshots/hexu-ui-cua.png)

### Finding a workspace

- Drag a pinned workspace to reorder it, or focus the row and press `Alt+Up` or `Alt+Down`.
- 1-workspace projects use 1 row; similar names ("Films: Shore", "Films: Flora") share a row with dots, bundling at >=3 (**Bundle related**).
- Blue dashed ring counts awaited background tasks/agents.
- Multi-word filter matches name, project, branch, agent (`holiday films`).
- **Group by → Activity** sorts by visit/message, folding >=1-week quiet.
- **Workspaces** focus set scopes list (filter/right-click); filter/inbox cover all.
- **Tools → Map** tiles by project, oldest first (type to filter). The tiles are larger while all projects fit on the page.
- Keys: `Ctrl+1..9` open first 9 (hold `Ctrl` for labels); `Alt+Left/Right` & mouse side buttons (`Ctrl+Cmd+arrow` macOS) history; `Alt+Q` cycles last 8 (`Q` steps, release opens).
- Palette **Conversations** drops filler ("the one where"), searches 2 longest terms (exact phrase on daemon).

### Sweep

**Tools → Sweep**: unpinned, idle workspaces quiet >=1 week; filter by tree status or **No agents**. Progress covers all filters.

| Key | Action |
| --- | --- |
| `←` / `→` | Browse or pick in **Up next** |
| `N` | Skip |
| `K` / `S` | Keep (hide 90 days) / Snooze (1 week) |
| `Z` | Undo last Keep/Snooze this session |
| `O` | Open workspace |
| `A` | Confirm archive (**Undo cannot restore archives**) |

### Choosing a workspace

Hive, new schedules and Agent Arena outside workspaces list pinned workspaces first, then projects in sidebar order. Schedules include project folders without workspaces. Filter name/project/branch/path. Navigate with `Up`/`Down`, select with `Enter` or keep current with `Esc`.

### Schedules

**Tools → Schedules** starts fresh agents per run. Heartbeats revisit existing agents.

1. **New schedule** → enter task and optional name.
2. Under **Runs in**, choose [workspace or project folder](#choosing-a-workspace), assistant, cadence and time zone.
3. Either form’s **Compress** shortens drafts via Manager. Review before **Save**.

Search workspace, project or directory. Expand destination rows for the **Workspace** link. **Run now**, pause or resume.

### Importing sessions

Setup **Choose sessions** or **Tools → Import sessions** (**Start fresh** leaves past chats untouched). Windows: run `hexu start` where tools work (MSYS needs executables or npm `.cmd`).

1. Search unimported host sessions by text, agent, or workspace (newest first). **Temporary folders** adds `/tmp`, `.cache`, etc. (choice remembered; excludes daemon-created sessions).
2. **Import** opens in its folder's workspace (creating if needed). Batch: arrows, `Space` selects, `Enter` imports in order (**Stop** keeps selection).

![Session importer with two conversations selected](../images/screenshots/hexu-ui-import.png)

### Agents and changes

- `Ctrl+Shift+I` visits the next agent needing attention without answering its request; `Ctrl+Alt+Enter` sends and advances (`Cmd` on macOS). Right-click → **Open beside conversation** compares chats.
- `Esc` clears/exits fields, answers inline questions with **Keep**, or closes right-panel threads/details. **With nothing open, it stops the running agent.**
- Drag across blocks to copy one Markdown selection; click checkboxes to toggle locally.
- **Waiting on command** (above composer) shows foreground command and elapsed time; **Stop** cancels.
- **Changes**: click diff line to append location + text to draft (`Esc`/outside closes). **Turn edits** shows per-turn patches.
- **Disk** (local daemon, beside **Changes**): git worktrees (size, last use, workers) + agent files in `/tmp`, `/var/tmp`, `.scratch`, `~/.scratch`, `~/.cache` (named <=1 h after creation, excl. shared caches like `uv`), Antigravity scratch, largest first; click opens workspace/agent.
- **Processes** (beside **Disk**): workspace agent-spawned processes (**By agent** collapsing identical siblings, or **Tree**); filter command/PID/`:port`, **All**/**Active**/**Ports**, sort **CPU**/**RAM**/**Name**/**Ports**, expand/collapse all; shows cmdline/PID/PPID/folder/uptime/ports; confirmed kill per process/tree/group/agent.
- **Execution timeline & Agent Profiler:** Jump to messages, tools, and failures (1 timestamp = milestone). Open the Activity Inspector **Profile** tab (or Command Palette **Open agent profiler**) for a zero-cost interactive GPU Flamegraph and chronological Waterfall computed purely on demand from in-memory timeline rows (zero daemon RPCs, timers, or compute when closed; works identically against Hexu and stock Paseo daemons), with search highlighting, slowest-tools breakdown, and Chrome Trace JSON / `.folded` export.
- **File preview tabs:** Clicking files in Explorer, Markdown links, or the command palette opens read-only workspace file preview tabs (rendered Preview by default for Markdown, Source for line links) with splits, pinning, reordering, groups, and per-host session restore.
- **Tasks Kanban:** **Tools → Tasks** (`Ctrl+Shift+Y`) shares one native Kanban renderer across **Agents** and workspace **Work cards** (backed by the `kanban` plugin).
- **Reply details** shows provider metrics; gauge opens **Turn statistics** + session totals; context meter marks compaction thresholds; **?** footer shows latency, layout time, protocol.

| Changes beside the conversation | [Subscriptions and their limits](#subscriptions) |
| --- | --- |
| ![Changed files in a side panel](../images/screenshots/hexu-ui-changes.png) | ![Account cards with usage limits and reset times](../images/screenshots/hexu-ui-subscriptions.png) |

| Task board | [Schedules and heartbeats](#schedules) |
| --- | --- |
| ![Agents in columns by what they need](../images/screenshots/hexu-ui-tasks.png) | ![Agents that run on a timer](../images/screenshots/hexu-ui-schedules.png) |

## Agent Arena

**Tools → Agent Arena**: prompt runs on agents A, B, and judge (pick provider/model/thinking each, or **Presets** for all three, + workspace if outside one); share workspace permissions (written answers only), may incur charges. Arena duels are scoped per workspace so multiple workspaces can run duels concurrently while Blind Compare ratings stay shared. Chats save titled by role+question. With the duel visible, use **Show all** to expand a reply.

Duel themes (**Gladiators**, **Pirates**, **Samurai**, **Space**, **Wild West**): text strikes, thinking charges, tool calls trigger named moves (HP/MP decorative); judge's 1st line names winner (loser meets lions/sharks/dragons/aliens/crocodiles; ties spare both). Disable flash/shake via **Settings → Animations & effects → Motion**; hide duel/audio via header image button or **Zen Mode** (keeps pref). Starts muted; speaker enables fighters/announcer/crowd/SFX (result/crowd only without animation). Remembers providers/models/mute across arenas/restarts; duel toggle shared. Pre-round scene (poke fighter, pet beast, ask judge) hides 9 secrets.

Without the duel, the verdict, reasoning and question precede both answers. Unrecognized outcomes show the judge’s reply under **No clear verdict**. Select **Read full judge’s comparison** when available. Cards show model, effort, status, elapsed time including input waits, and daemon-reported tokens/cost. Narrow windows stack cards.

![A samurai has won a round. The verdict and both answers follow below the duel](../images/screenshots/hexu-ui-arena.png)

## Hive

**Tools → Hive** splits work within one workspace. Each workspace maintains its own Hive instance so runs advance concurrently across workspaces; existing runs stay accessible under **Host Hive**. Agents share permissions and may incur charges. Keep hexu open for launches. Runs resume on reopening. Both tab layouts remember Hive alongside Chat and Arena per workspace.

1. Describe the task, choose [workspace](#choosing-a-workspace) and check provider/model.
2. Git defaults to a worktree from the default branch. Uncheck **Create a new worktree for this run** to stay in place.
3. [**Run options**](../images/screenshots/hexu-ui-spydr-launch.webp) sets this run’s split depth (default 3). **High workload** estimates tasks before retries. Daemon-wide defaults are 4 agents, 1 worker/task and 40 tasks/run.
4. **Start** (`Ctrl+Enter`, `⌘ Enter` on macOS). Failed worktree creation leaves the draft open without starting. Sidebar counts active runs and those awaiting approval.
5. Switch **Activity** to **Execution timeline** for nested tasks, attempts and reviews by start time/duration.
6. Select tasks or use arrows for results, reviews and chats. In **Hive**, `Enter` without selection opens the root. Right-click to inspect or open available agent chats.
7. Approve results or request changes with feedback. `N` starts a draft.

Multiple workers receive answer-only instructions prohibiting file edits. Finished chats archive unless **Keep chats** is enabled.

Settings autosave per daemon. **Models** overrides role defaults. **Presets** immediately replace assignments and may change the default model. Disable Hive in **Settings → Plugins**.

Hive and the picker share weekly scores from `models.dev/models.json` without opening **Statistics** or sending usage. The last valid snapshot stays private in state file `model-benchmarks.json`. Hive compares matching benchmarks and versions, falling back to built-in Artificial Analysis scores.

**Reset this run** clears draft depth and split request only. Icons reset individual defaults. **Limits → Reset splitting and work** resets both across runs, preserving review and models.

![A top-level Queen task split into honeycomb subtask cells, with busy bees at work](../images/screenshots/hexu-ui-spydr.png)

## Resources and cleanup

The starred **Daemon** row stays at the top of the process list.

**Resources**: CPU/RAM/disk/network/DB/processes by project/agent (**Simple**/**Standard**/**Expert**), disk, FS/SQLite stats, leftover systemd units, scratch, sessions/memories, cleanup. Hold the depth control for 200 ms to open the vertical hold-and-drag tree depth slider. Menu beside **Refresh** sets daemon CPU limit ([limits](daemon.md#memory-and-cpu-limits)).

Auto-optimize defaults off and requires a local non-Flatpak session. Enable **Settings → Experimental → Auto-optimize**, then check **Auto-optimize** above processes. Sustained CPU, memory, disk I/O or free-space pressure deprioritizes **Low**, **Background** and heavily loaded **Normal** agents (default priority). Focused and **High** agents stay responsive.

The badge and **Auto-optimize** log show pressure, thresholds, limits, errors and this session’s latest 200 decisions. Filter actions, restores, skips or failures. **Restore** assigns **High**. Change back under **Running**.

Disabling, disconnecting or quitting restores scheduling. Crash recovery checks a private journal and skips reused PIDs. Linux uses writable workspace weights only for isolated agents. Without nice-restore rights or writable CPU weights, only I/O priority can drop.

![Processes of each agent with their CPU, memory and disk use](../images/screenshots/hexu-ui-resources.png)

**Cleanup** (`cleanup`): silent subagents and >1 h agent-spawned processes (excl. MCP; click opens chat), >=7 d idle agents/workspaces, empty projects; archive or remove singly or in bulk (skips pinned/open/busy). Dirty/unmerged worktrees list separately with reasons (cannot archive there). Ending idle agent's subagents reloads; failures stay listed.

## Statistics

**Statistics** (disable in **Settings → Plugins**) tracks local Claude Code, Codex, OpenCode, Antigravity, and microagent tokens, API list-price cost, edit-tool lines by model/thinking/provider/project/agent/subagent + 1-year calendar. **Your favorites**: top agent/model/project/weekday/hour (requests) and most-sent user prompt (excl. agent/schedule/restart; stored from 2nd send). Click days/rows/favorites to filter.

First scan reads all transcripts and daemon history (minutes); refreshes every 5 min while open. Stored in `~/.hexu/ui/statistics.db` (survives `~/.claude`/`~/.codex`/account deletion; open page first for recent minutes). Prices auto-refresh weekly from models.dev (**Update prices** manual), no usage sent; delisted models keep last price. Manager's `manager_statistics` tool reads this database strictly read-only (respecting `HEXU_HOME`, no hexu window required), querying only `usage`, `contexts`, `agents`, and `projects`.

![Daily cost by provider and totals for the past 30 days](../images/screenshots/hexu-ui-statistics.png)

## Budgets and voice

- In empty chat or **New workspace** composers, hold `Space` and release. Transcription uses normal Enter behavior at the original target. If text or attachments are present on completion, it appends to the draft instead. `Esc` cancels before sending.
- `Ctrl+D` toggles recording in either composer and inserts the transcript for manual sending. Pauses keep recording active.
- **Settings → Voice → Dictation → Review before sending** keeps chat hold-`Space` and Manager `Ctrl+Space` transcripts as drafts, retaining remaining Manager attachments.
- A final-minute countdown precedes the 30-minute cutoff. The transcript stays in draft. Vibe hands-free sends after 10 seconds of silence.

**Settings → Budgets**: per-session token and USD limits (check [model prices/effort](model-usage.md)). **Reset to default** clears draft; **Apply budgets** saves. Warns or requests stop while connected (providers may omit/round/delay totals, so overrun is possible).

**Settings → Voice**: **Test input** records 3 s locally. **Hold Space to dictate** sets empty-composer delay (default 50 ms, 0 ms for instant start). Pick benchmark preset or device (Auto/GPU/CPU) and provider: local (sherpa-onnx, downloadable transcribe.cpp GGUF) or OpenAI-compatible API. **Voice → Audio → Mute system audio while dictating** defaults on, restoring mute state afterward.

## Plugins and YOLO mode

**Settings → Plugins**: counts installed/enabled/updatable daemon plugins and displays per-plugin context footprints (tool count and prompt injection size; **Settings → Skills** shows separate catalog metadata and on-demand instruction totals). **All** adds built-in pages + **Discover**; search name/ID/description/source/author/category.

### Connectors

**Settings → Connectors** manages 15 curated built-in MCP connectors across Mail & Calendar, Files & Storage, Knowledge, Engineering, and Communication, plus custom remote MCP URL and local stdio connectors. Connectors default to lazy-on-demand startup and read-only access, store only typed `SecretRef` values (`EnvVar`, `Keychain`, `DaemonSecret`) with zero plaintext secrets in config or logs, and compile to standard `mcpServers` with additive `hexuConnector` metadata for stock Paseo compatibility.

- Cards: source, preview (click enlarges; arrows switch, `Esc` closes; sample if none), capabilities, UI choice, diagnostics.
- Daemon switch controls host (details: restart, log, confirm **Remove**); standalone switch toggles visibility. Required plugins stay on/installed.
- **Discover → Install**: review the source, then choose **Trust and install** only if you trust it with daemon permissions.
- **Check for updates** → **Updates** → **Update** applies daemon proposal (local checkouts untouched; bundled update with hexu). **Update all** runs all sequentially (incl. hidden), names failures, continues.
- **Compiling…** shows during Porffor client builds (still if **Motion** off).

### Plugin controls

See [bundled plugins](daemon.md#bundled-plugins) and [Manager](../../plugins/manager/README.md).

- **YOLO mode** (sidebar; hide in **Settings → Plugins**): auto-approve 15 min, 30 min, 1 h, **Until turned off** (timer, **Add 15 min**, **Keep on**); `/yolo`, `/yolo off`, `/yolo log`. Shows/disables daemon `yolo`; UI via row → **Plugin UI** → **Turn on** (compile if prompted).
- **Aliases** (`alias`): slash commands (search >=6); keeps text/error on failure/conflict; `/alias add <name> <text>`, `remove <name>`, `list`.
- **Daybreak**: **New workspace** + composer **Mode** when `daybreak` active (supported provider); hover info icon beside **Daybreak unavailable** for key/model details.
- Workspaces nest natively (`nested-workspaces` web-only).
- **Settings → Experimental**: **Compiled plugins** (Porffor AOT), **Plugin catalog** ([Experimental](#find-a-setting)); immediate save; **Turn all off** asks, then disables all.

### Subscriptions

With `subscriptions` enabled, compare accounts and pick per agent:

1. [Reuse local sign-in](#setup-wizard) or **Add account** → provider. Sign in or choose a supported API or cloud credential (API accounts bill by usage).
2. Cards show sign-in errors, usage % bars, reset times; **Max** marks quota ceiling.
3. Star sets provider default; pick per agent at launch, composer picker, or `/account` `<label>`.

Card menu: rename, proxy, routing priority. **Subscription settings**: failover threshold and interrupted-turn resume. **Registry backups**: restore saved registry. Top **Account display**: cards/table, filter, sort. **Planning**: upcoming resets, renewals, spending limits.

## Bug reports

Collects crash logs from `hexu-ui`, the managed `hexu-server` daemon, and the `hexu` CLI. An optional agent (most-used agent/model/thinking) triages, files an issue, or drafts a fix PR in `~/hexu-bugs` (one workspace/bug under **hexu Bug Triage**). Starts via post-crash **Find the cause** or **Tools → Bug reports → Report a bug** (description + screenshots); agent asks in chat.

### Automation levels and publishing

**Settings → Bug reports**: **Triage**, **Issue**, **Pull request**, **Full auto** (triage prompts or auto-runs; later steps toggleable).
- hexu publishes (not agent) after redacting secrets/PII, showing exact text/diff to confirm; PRs open draft until **Ready for review**.
- Even **Full auto** prompts if cause uncertain, fix non-simple, bug unreproduced, checks fail, or build files change.
- Later steps still offered (explaining missing prereqs); screenshots go to agent only (unredacted).

### Sandbox boundaries

- **Claude Code:** no network; edits only bug checkout; reads nothing else in home except build tools; prompts outside host/file even in YOLO (**Full auto** denies); needs Paseo 0.21+, Linux `bubblewrap`+`socat`; broader Claude settings apply.
- **Codex / others:** unsandboxed; prompts before launch with active-mode permissions.
- **Settings → Bug reports → Sandbox** disables sandboxing.

### Crash detection and prerequisites

Checks on startup, in the background for `hexu` CLI crashes, and on local daemon reconnect.
- Recurring crashes reuse Bug ID; skips if PR open or **Don't ask again**.
- Missing prereqs (Git, Rust, authenticated [GitHub CLI](https://cli.github.com)) listed with commands.
- Local daemon required. Fatal `hexu-ui` crashes prompt next start (Windows: panics only). Unexpected `hexu` CLI crashes record redacted crash metadata without free-form error text. **Settings → Bug reports → Daemon crashes and ugit failures** scans `daemon.log` on reconnect; daemon fixes require **Write a fix** (even in **Full auto**), touch only this repo's daemon code, never open `hexu-paseo` PRs. Disable in Bug reports or **Settings → Plugins**.
- When hexu receives a [ugit](daemon.md#git-executable) failure, it records the available command, stderr, and operation context. Identical failures reuse a case. Triage follows the configured consent and daily limit.

![A proposed fix with its diff and draft pull request](../images/screenshots/hexu-ui-bug-reports.png)

## Ambient views

### Stroll

`Ctrl+Shift+P` shows all agents on a seaside promenade. Click to open chat. A ring marks your previous chat.

- Running agents walk, pausing to greet each other. Bubbles show new tool calls for loaded chats or reported progress. Subagents follow running parents.
- Agents needing input wave. Finished agents hold balloons. Live finishes launch project-colored rockets.
- Failed agents stand under rain clouds. Those out of quota queue for ice cream. Idle agents doze on benches.

The dog accompanies a running agent and chases pigeons. The guitarist plays during work. Click either, the cat, boat, balloon, pigeons, sea or night sky for reactions.

Lighting and sky follow local time and actual moon phase. Change hours with `←`/`→`, wheel or sun/moon drag. `T` cycles dawn/noon/dusk/midnight/live. `R` restores live time. `F` launches fireworks. `Esc` returns.

**Settings → Animations & effects → Motion** off freezes the scene and disables `F`.

![Agents walking and dozing on a promenade by the sea](../images/screenshots/hexu-ui-stroll.png)

### Vibe Mode

`Ctrl+Shift+J` or sidebar footer disc. Each agent gets a groove: repeating phrase = question (`J` jumps), resolving chord = done, silence = idle. `-` or **Minimize Vibe Mode** plays from dock orb (click restores).

Right-click disc, orb, or minimize button (or `Shift+F10` focused) for voice, agent, appearance, or exit. Minimized dictation fills message box; hands-free auto-send resumes on restore.

Hold `Space` to dictate and release to send; tap `Space` to record until `Enter`. Music halves during dictation (check [system audio muting](#budgets-and-voice)). Entry/exit leaves YOLO unchanged; lightning button enables it.

Top bar / `S` crossfades (2 s) 9 styles ([notes](https://github.com/hexuai/hexu-ui/blob/main/assets/instruments) + synth; macOS/Windows default audio, macOS mic prompt once; Linux PipeWire/PulseAudio/ALSA/FFmpeg): **Orbit** (organ, cellos, violins), **Focus** (upright piano, drone), **Drive** (kick, synth bass, claps), **Reggae** (steelpan, offbeat guitar, organ), **Jazz** (muted trumpet, upright bass, brushed drums), **Chiptune** (C64 SID arps, sawtooth bass), **Marimba** (bars, hand drums), **Erhu** (erhu, guzheng, dizi, pipa tremolo), **Classic** (read bells, edit plucks by size, command drums). **Random** rotates to a different style every 8 to 12 minutes at a chord boundary while Vibe Mode is open and unmuted, showing the playing style in the menu; picking any named style turns it off.

Except Classic, tracks **Resources** (CPU accents, RAM stereo, disk echo; **Sync to Resources**). `V`: mood/key/tempo. `P`/**Potato**: [low-power panel](../images/screenshots/hexu-ui-vibe-potato.png) (black dark/cream light; name/paddle selects lamp, hex freezes/resumes); panel/sound/sync persist. Shows 10 agents (`[`/`]`, `PgUp`/`PgDn`; audio/rim cover all), <=4 voices/step (2 Focus); questions/failures prioritize.

![A record with a groove for each agent and a mark for everything it did](../images/screenshots/hexu-ui-vibe.png)

### Agent graph

Choose **Guild Hall** for portraits, **Platinum** for desktop icons, **Sortie** for context and activity, or **Hive** for parent connections.

**Classic** 3D/2D galaxy: projects = systems, longer history = larger planet, working = star, inter-agent messages = comets. Click: stats/recipients; `Space` replays growth; filter isolates project. Persists in `~/.hexu/ui/agent-graph.db` past deletion/unlisting; renders 2,000 most recent.

![Agents as planets and stars, joined by the messages between them](../images/screenshots/hexu-ui-graph.png)

## Appearance and motion

Open the sidebar footer palette. Type to filter, arrow through groups and hover or focus to preview. Click or press `Enter` to save (first match in filter). `Esc` restores the saved theme.

**Settings → Appearance** and Command Palette (`Ctrl+K` then `#`) show **Auto** above nonempty **Light**, **Dark**, **Retro**, **Accessibility** and **Plugins** groups.

**Auto** tracks system appearance. Choose matching light/dark themes on its settings card, including plugins declaring either appearance. Missing themes revert to **Light** or **Dark** defaults. `~/.hexu/ui/config.json` stores `autoLightTheme` and `autoDarkTheme` (`plugin:<id>` for plugins).

hexu has 27 themes + **Auto**. Flags for some of them:

| Look | Flag |
| --- | --- |
| Light / Dark | `hexu-ui --theme light` / `hexu-ui --theme dark` |
| Afterburner (navy/amber) | `hexu-ui --theme afterburner` |
| [Mac OS 9 (Platinum)](../images/screenshots/hexu-ui-macos9.webp) | `hexu-ui --theme macos9` |
| NeXTSTEP (four grays, black title bar) | `hexu-ui --theme nextstep` |
| E-ink (black on paper, thin lines, almost no color) | `hexu-ui --theme e-ink` |
| Windows 2000 (bevels, [win2kcss](https://github.com/maci0/win2kcss) icons) | `hexu-ui --theme win2k` |
| Windows XP (blue/cream Luna) | `hexu-ui --theme winxp` |
| Windows Vista Aero (Aurora, glossy) | `hexu-ui --theme vista-aero` |
| macOS Liquid Glass (frosted, capsule) | `hexu-ui --theme liquid-glass` |
| Tokyo Night ([folke](https://github.com/folke/tokyonight.nvim)'s dark "Night" colors) | `hexu-ui --theme tokyo-night` |
| [Catppuccin](https://catppuccin.com) Mocha (dark) / Latte (light) | `hexu-ui --theme catppuccin-mocha` / `hexu-ui --theme catppuccin-latte` |
| [Gruvbox](https://github.com/morhetz/gruvbox) Dark / Light (warm paper) | `hexu-ui --theme gruvbox` / `hexu-ui --theme gruvbox-light` |
| [Rosé Pine](https://rosepinetheme.com/palette) (dark) / Rosé Pine Dawn (light) | `hexu-ui --theme rose-pine` / `hexu-ui --theme rose-pine-dawn` |
| High Contrast Dark / High Contrast Light (low vision) | `hexu-ui --theme high-contrast-dark` / `hexu-ui --theme high-contrast-light` |

High Contrast maintains 7:1 minimum for UI text (including disabled) and terminal text on its own background. Program backgrounds can reduce contrast. Hover and selection add outlines, keyboard focus a 3-point ring, disabled buttons dashes and agent statuses distinct shapes.

| Windows 2000 | Windows XP |
| --- | --- |
| ![Classic window controls and menu bar](../images/screenshots/hexu-ui-windows-2000.png) | ![Blue Luna title bar and cream panels](../images/screenshots/hexu-ui-winxp.webp) |

**Settings → Appearance → Window titlebar** (`hexu-ui --titlebar custom|system`): **Custom** (default) draws theme-matched bar (Vista Aero glass, Liquid Glass traffic lights, or light/dark; drag, double-click maximize, edge resize, right-click menu); **System** syncs native bar to light/dark (Windows 2000, XP and Mac OS 9 always use classic chrome).

| Windows Vista Aero | macOS Liquid Glass |
| --- | --- |
| ![A conversation and its changes in the Windows Vista Aero theme](../images/screenshots/hexu-ui-vista-aero.png) | ![A conversation and its changes in the macOS Liquid Glass theme](../images/screenshots/hexu-ui-liquid-glass.png) |

Double-click panel edge to fit text. Animations (slides, folds, rows/tabs/streams, curtain themes, composer light closing into rings: green done, amber question, red failure) take input frame 1; disable in **Settings → Animations & effects → Motion**.

The frame counter measures layout. Hover for whole-frame timing. Click to open **Frame Timing** and adjust **VSync**, **Max FPS** and **Motion**.

Frames sync to refresh; disabling **Settings → Performance → VSync** runs focused windows uncapped (more power, tearing; `--renderer glow` needs restart, ignored Wayland). **Max FPS** (`Uncapped`, presets, 15 to 1000) caps animated repaints (min with VSync; idle/input unaffected). **Settings → Performance → Adaptive prefetch** toggles the local on-device probabilistic prefetch learner (`state_dir()/prefetch-model.json`, 128 KiB cap, zero network upload) with live diagnostics and instant reset.

**Zen Mode** (`Ctrl+Shift+H`, leaf icon, **Settings → Appearance** or Command Center) uses **E-ink** with shaped statuses and grayscale images, logos and terminals. Terminal colors follow **Terminal style** (**Match app theme** uses E-ink).

- Zen hides sidebar, Explorer, tabs, logo, traffic graph and Arena duel. Vibe uses Potato. Browser pages retain animations.
- With **Animate the interface**, paper appears immediately. Color fades as panels slide out and chat expands. Vibe, Zen and Command Palette glide to the upper right beside Focus. Toggle mid-transition to reverse the 1.2-second animation. Replies fade in.
- Color previews remain available. Zen preserves your theme unless you select another. Exiting restores ordinary motion and fades into the selected theme (including plugins or **Auto**) within 0.34 seconds.

Tabs activate on mouse-down. Linux with unlimited `ulimit -l` locks memory out of swap until >1/16 RAM.

## Daemon settings

**Settings** edits daemon-wide options for all clients: enabled providers, provider settings (e.g. Antigravity **Queued messages**), agent tools, post-restart/1-hour idle behavior, global system prompt.
