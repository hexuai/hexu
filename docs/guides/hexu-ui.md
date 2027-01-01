# hexu desktop guide

Native Rust desktop app (fastframe, egui, wgpu) for coding agents across pluggable [backends](../reference/backends.md): run agents and review work beside terminals or browsers. Screenshots show demo data.

[All docs](../README.md) · [Daemon](daemon.md) · [Mobile](https://github.com/maci0/hexu-ui/tree/main/mobile)

- **Start:** [Install/build](#install-or-build) · [Wizard](#setup-wizard) · [Connect](#connect-to-a-daemon) · [Compatibility](#daemon-compatibility) · [Runtimes](#local-daemon-control)
- **Navigate:** [Workspaces](#workspaces-and-agents) · [Find](#finding-a-workspace) · [Sweep](#sweep) · [Import](#importing-sessions) · [Changes](#agents-and-changes)
- **Launch:** [Profiles](#agent-profiles) · [Subscriptions](#subscriptions) · [Schedules](#schedules)
- **Coordinate:** [Manager](#manager) · [Board](#workspace-board) · [Panes/terminals/browser](#terminals-and-browser-tabs) · [Computer Use](#computer-use) · [Arena](#agent-arena) · [Hive](#hive)
- **Monitor:** [Resources/cleanup](#resources-and-cleanup) · [Statistics](#statistics) · [Bug reports](#bug-reports)
- **Configure:** [Settings](#find-a-setting) · [Skills](#skills) · [Plugins/YOLO](#plugins-and-yolo-mode) · [Budgets/voice](#budgets-and-voice) · [Daemon](#daemon-settings)
- **Customize:** [Appearance/motion](#appearance-and-motion) · [Stroll](#stroll) · [Vibe](#vibe-mode) · [Graph](#agent-graph)

## Install or build

Get hexu at [Downloads](https://hexu.ai/#install); verify `.sha256` on [releases](https://github.com/maci0/hexu-ui/releases). [UI and daemon release separately](../releases/releases.md#release-tracks), so check each component in its own repository.

| Platform | Steps and requirements |
| --- | --- |
| Linux x64 | `hexu-ui-linux-x64` or `hexu-ui-linux-x64.AppImage`; `chmod +x` (or properties). Needs glibc 2.28+, Vulkan/OpenGL, Wayland/X11. |
| Linux Flatpak | `flatpak install --user ./hexu-ui-linux-x64.flatpak`, then `flatpak run ai.hexu.app` ([details](https://github.com/maci0/hexu-ui/blob/main/linux/README.md#flatpak)). |
| macOS 13+ | Universal `hexu-ui-macos.dmg`; run `hexu.app` or drag to Applications. Unnotarized: **System Settings → Privacy & Security**. |
| Windows 10+ x64 | `hexu-ui-windows-x64.exe` from writable folder (in-place updates). Unsigned: verify SHA-256; in Edge choose **… → Keep**, then **Delete ⌄ → Keep anyway** (on launch: **More info → Run anyway**). State: `%APPDATA%\hexu-ui`, `%LOCALAPPDATA%\hexu-ui`. |

**Install hexu** ([wizard](#setup-wizard) or **Settings → Updates**; check card destination): adds Start Menu (Windows) / app menu (Linux), copies to `/Applications` or `~/Applications` (macOS). Or run [`install.sh`](../../install.sh) (Linux/macOS).

Keeps existing `hexu` in `~/.local/bin` (`$HEXU_PREFIX/bin`); SHA-256 checks downloads. Failed download keeps app; retry via **Retry hexu CLI** when online. No `PATH` change needed. **Not now** hides for session; **Don't ask again** saves.

### Updates

The app looks for releases of itself, `hexu`, and `hexu-server` shortly after launch and every 6 h. A notice at the bottom left names what is available or ready:

- Click it to update and restart. Reloading a daemon asks first, because it can stop agents.
- Its **Dismiss** button hides it until there is another version. **Settings → Updates** shows the same state.
- Zen Mode, Settings and open dialogs hide it.

**Settings → Updates → Update and restart automatically** (on by default) installs new `hexu-ui` releases after a SHA-256 check and restarts after 3 s without input. `hexu` and `hexu-server` are updated only after a click. For source builds, the switch only covers restarting into a new build.

#### When a new version does not start

If a new `hexu-ui` ends before its window has been up for a second, the version before it is put back and started. A notice and **Settings → Updates** name the failed version. Automatic updates leave it out; **Try again** installs it once more.

hexu keeps its current version and the 3 before it: in [`versions/hexu-ui`](daemon.md#earlier-versions-and-automatic-rollback) when `hexu` installed it, otherwise under `~/.hexu/ui/versions/`.

A version that hangs without a window is not ended. End it and start hexu again to go back. Flatpaks and source builds have no automatic rollback; use `flatpak update --commit` for a Flatpak.

[Source build](https://github.com/maci0/hexu-ui) (Rust 1.98+, Zig 0.17+):
1. `make release` (or `make release HEXU_UI_PGO=1` for [two-pass PGO](../performance/performance.md#profile-guided-build)).
2. Launch `./builds/hexu-ui/hexu-ui` (`hexu-ui.exe`); [connect](#connect-to-a-daemon).
3. `make check` tests desktop and mobile.

Swift AppKit shell: [macOS builds](https://github.com/maci0/hexu-ui/tree/main/macos).

### Deep links

hexu accepts `hexu://` and `paseo://` with the same routes. Scheme names are case-insensitive. Run `hexu-ui "hexu://settings/connection"` to open Connection settings. If hexu is running, the existing window handles the link.

Use `hexu://` for links that should open hexu from another app. The Linux and Windows installers preserve an existing handler for `paseo://`. Linux packages advertise both schemes through their desktop entries, and macOS through the app bundle.

## Setup wizard

Opens first launch; reopen via **Settings → Setup wizard** or Command Center.

1. Pick [settings level](#find-a-setting) (permissions unchanged).
2. Answer **How do you use AI?** (**Just getting started**, **Daily builder**, **Orchestrating a fleet**, or **Daredevil**) to set starting sidebar tools, CPU activity, FPS HUD, and (for **Daredevil**) experimental features without arming YOLO mode. Toggle any tool later in **Settings → Plugins**; rerunning setup keeps manual tool edits unless you pick an option.
3. Keep connection, **Install and start** locally, connect remotely, or **Skip for now** (offline).
4. Check detected tools/logins (`PATH`, Homebrew, winget, MSYS2; paths shown). None found: pick one → **Install and set up** (check Node.js/npm; **Installation details** shows manual command). Verifies download, rescans.
5. Per tool: **Reuse** (copies file login to private local Subscriptions profile; originals untouched, re-login on expiry), **Sign in fresh** (Keychain or older Subscriptions plugin), or **Skip**. Remote accounts: host [Subscriptions](#subscriptions).
6. Preview layout, **Feel**, send shortcut, alerts. [Playful or Calm](#playful-or-calm) sets the playful extras. **Enable dictation** downloads model (language/hardware); **Show advanced settings** picks provider, model, device.
7. Review → **Finish** (saves desktop prefs). **Choose sessions** opens importer.

Connection, install, account, and voice edits apply immediately; **Leave without saving** keeps them.

**Review switch**: check [compatibility](#daemon-compatibility) first. **Confirming interrupts active work.** The new daemon uses the [same backend home](daemon.md#shared-paseo-home).

- Systemd user service: `hexu migrate` creates `hexu.service` from it and starts that; the earlier service runs again on failure or 45 s timeout. **Go back** returns to it.
- No service: `hexu restart --force`.

### Playful or Calm

**Feel** in the layout step sets the defaults of the settings that only entertain. **Calm** turns off:

| Setting | Turn it on again |
| --- | --- |
| Agent Arena duel and its sounds | **Settings → Animations & effects → Arena visualizations** or **Show visualizations** on the Agent Arena page |
| Home animation | **Settings → Animations & effects → Home animation** |

**Playful** (default) keeps them as they are. Either answer preserves your interface motion, activity indicator and alert settings. Running setup again keeps changes made since, unless you change the answer. Going from **Calm** to **Playful** turns both on.

![The Feel choice with Calm selected, beside a preview of the home page](../images/onboarding/hexu-ui-setup-feel.webp)

## Find a setting

**Settings** search: `Ctrl+F` (`Cmd+F` macOS) across all levels; arrows pick, **Enter** opens, **Esc** clears. Levels accumulate:

| Level | Pages | More on pages of a lower level |
| --- | --- | --- |
| Simple | Appearance, Text and layout, Chat, Notifications, Updates | |
| Standard (default) | Animations & effects, Sidebar, Keyboard shortcuts, Timeline & tasks (Better Paseo), Voice, Agents, Manager, Skills, Plugins, Budgets, Connection, Local daemon, Bug reports | Window titlebar; code font, reading width, split view; sending while an agent runs, conversation display; alert events |
| Expert | Git, Performance, Doctor | Agent shell, metadata, system prompt, tools, workspace limits; Manager request log; resource limits, mounts and migration check |
| Experimental | Experimental: microVMs, Auto-optimize, compiled plugins, plugin catalog, Agent Freeze, Shared Board, each with its risk | Building plugins from source |

Links and search results open their page at any level and raise the level when needed.

**Switch to** raises saved level; lowering keeps hidden values. **Keyboard shortcuts**: click to record key or two-key chord; fix conflicts by rebinding/resetting; works inside focused terminals.

**Text and layout** sample focuses slider (arrows adjust). **Chat → New chats** sets the default agent and model; choosing others for a new chat changes them too. The **Chat** preview reads **Text and layout** width + **Timeline & tasks** steps.

**Notifications**: **Standard** (selected events), **Needs input** (questions/permissions), **Quiet** (desktop silent; phones alert). **Hide notification previews** replaces titles/messages with generic notice. **Send test notification** checks delivery.

Toasts above the message box report results inside the window. A toast stays while the pointer rests on it; errors and warnings stay longer and can be dismissed.

Daemon-wide (when supported):
- **Agents → Check provider usage**: polls account usage.
- **Agents → Terminal agent hooks**: reports terminal-agent activity (confirming edits host configs).
- Expert **Agents → Metadata generation**: title/branch/commit/PR prompts (blank = default).
- Expert **Agents → Workspace limits**: [containment](daemon.md#per-workspace-containment) (blank = unlimited).
- Expert **Git**: max Git starts/s and concurrent (save separately).

## Connect to a daemon

Leave running daemons alone. To start locally, run `hexu start` ([hexu](daemon.md#installation)). `hexu-ui` also connects to custom [backends](../reference/backends.md) or existing Paseo daemons (`paseo daemon start` or archived `paseo-bun daemon start`).

Launch `hexu-ui` (default `ws://127.0.0.1:6767/ws`, override with `hexu-ui --url ws://<host>:<port>/ws`). Linux/macOS auto-switch to TP3 Unix socket + SHM when the local backend supports it.

hexu restores tabs, groups, and splits per daemon. The sidebar host picker shows live connection status. Hosts with no reported presence show **Unknown**. Sidebar **?** shows connection, UI build, and daemon version. Check [status/logs](daemon.md#diagnostics) if unresponsive.

[Pair devices](daemon.md#pair-another-device): **Settings → Connection → Show pairing QR code** (or **Copy pairing link**). Hides on leaving Connection; excluded from clipboard sync.

### Daemon compatibility

See [Paseo backend compatibility](../reference/paseo-compatibility.md) for connection paths, daemon capabilities, and shared storage with the `hexu-paseo` backend and upstream Paseo, or [`hexu-ui` backends](../reference/backends.md) for custom servers.

### Local daemon control

**Settings → Local daemon** (via Settings, host switcher, or `Ctrl+K` / `Cmd+K` Command Center). Check home, PID, address, release, Linux limits first.

If `hexu` is missing, choose **Install hexu CLI**. The app verifies the download with SHA-256 and refreshes the daemon status after installation. **Install hexu CLI and daemon** in **Settings → Updates** and **Install and start** in the setup wizard download a missing CLI before setting up the daemon.

1. Compare **hexu (native)** and **Standard Paseo** paths/versions (active badge = running).
2. **Switching interrupts work.** Confirm after [compatibility check](#daemon-compatibility) to switch on port 6767.
3. Verify badge; retry/restore on failure. Manage Standard Paseo via `paseo daemon`.

hexu **Start**, **Reload** (worker only; update launcher or Restart if missing), **Restart**, **Stop** use [launcher](daemon.md#commands) (last 3 confirm). [Limits](daemon.md#memory-and-cpu-limits) apply next start/restart; [mounts](daemon.md#temporary-filesystem) need stop + start.

**Logs**: copy logs, open [Doctor](daemon.md#diagnostics). **Installed releases**: retained versions, confirms rollback. At Expert: **Resource limits and hexu config** and **Migration check** (preview; fixes exclude switching).

## Terminals and browser tabs

**+** opens libghostty-vt terminal or browser; all connected clients (desktop, mobile, and compatible Paseo clients) share terminals (size/colors follow last active).

Drag agent, terminal, browser, or Computer Use tab to pane edge to split; drop header on pane center to swap. Right-click: split, **Show in place of**, close. Drag the boundary to resize panes. In **Settings → Text and layout**, set **Split pane gap** from 0 to 12 px (reset restores 2 px).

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

Agents can call `capture_terminal` and `send_terminal_keys`. Enable `browser_*` tools (incl. frames) in daemon settings or empty browser tab. Agent popups open in background tabs; hexu denies and reports page confirm/prompt dialogs under agent control; you can answer them when interacting with the page yourself.

## Skills

For offline installation and scripted updates, see [manage local skills](daemon.md#manage-local-skills).

**Settings → Skills**: **Install hexu skills** (local Linux/macOS) and **Install built-in skills** (daemon).

- [hexu](../../skills/hexu/SKILL.md), [hexu-advisor](../../skills/hexu-advisor/SKILL.md), [hexu-committee](../../skills/hexu-committee/SKILL.md), [hexu-handoff](../../skills/hexu-handoff/SKILL.md), [hexu-help](../../skills/hexu-help/SKILL.md), [hexu-plugin](../../skills/hexu-plugin/SKILL.md): core Hexu orchestration, help, and plugin skills (with `paseo` / `paseo-*` backwards compatibility).
- [hexu-ui](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-ui/SKILL.md): desktop guide covering Manager actions, Visual Ask, Computer Use, split panes, embedded browser, Arena, Hive, Kanban, themes, and shortcuts.
- [hexu-ui-tabbar](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-ui-tabbar/SKILL.md): tab groups (`hexu-ui tabbar install-skill "$HOME/.agents/skills"`).
- [hexu-ui-plugin](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-ui-plugin/SKILL.md): adapt plugin UIs for `hexu-ui` (Bun, Node.js, repo checkout).
- [hexu-tidy](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-tidy/SKILL.md): names projects/workspaces/agents on online hosts, adds icons (Bun; keeps existing `paseo-tidy` installs updatable).
- [hexu-ui-bug-triage](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-ui-bug-triage/SKILL.md) & [hexu-ui-bug-fix](https://github.com/maci0/hexu-ui/blob/main/skills/hexu-ui-bug-fix/SKILL.md): diagnose/fix hexu bugs (used by **Bug reports** agents).

**Doctor** and **Skills** flag modified/outdated copies (**Open Skills** shows their folders). **Update** overwrites bundled files (incl. local edits), backs up to `.hexu-ui-backup-<name>-<timestamp>/original`, and rechecks. Reload agent skills afterward.

## Workspaces and agents

Sidebar switches workspaces and shows attention state; header shows workspace/worktree (hover: branch/path; click: switch).

![A checkout conversation with a shipping calculation and a test run](../images/screenshots/hexu-ui-chat.png)

- **Inbox**: questions, permissions, failures, rate limits, unread replies (excl. finished). **Finished**: unread only.
- **Working**: marks quiet after 3 min silence (check before confirming **Stop**). **Unfinished**: open tool calls on idle agents.
- **Tools**: tasks, schedules, resources, statistics. Hide pages in **Settings → Plugins** (hiding Schedules keeps jobs running).

### Manager

With `manager` on, the pinned row sits above the sidebar or vertical tabs. Shift-click to keep the current view alongside Manager.

Hold `Ctrl+Space` and release to send your dictation after transcription. You can also tap to start recording and tap again to send after transcription. The overlay shows captured UI attachments, including selected chat text, while you record. Click **×** on an attachment to leave it out of the message. Press `Esc` to cancel before sending.

hexu carries out interface commands itself, without a turn of the Manager. Say e.g. “turn on Vibe Mode, but don't make it fullscreen”, “switch to light mode and hide the sidebar”, “make the font bigger” or “go to the billing workspace”. While you speak, a line with a lightning icon shows the command it understood. The command runs when you release the keys. If you tapped to record, it runs after 0.8 seconds of silence. hexu only does this when it understands every word. Questions, conditions and anything that stops, closes, archives or approves go to the Manager. Your next message tells the Manager what hexu did. Turn this off with **Settings → Manager → Instant commands**.

#### Find slow and failed requests

`hexu-ui --manager-log` reports how long `Ctrl+Space` requests took at each step, from the first word to the finished action. It lists the slowest requests, recent failures and simple requests that an instant command could cover. `hexu-ui --manager-log --json` prints every record: the text, live-text corrections, model, effort, context size, reasoning time, each tool and window action with its result, and whether you asked again.

hexu keeps the log in `manager-requests.jsonl` and `manager-requests.1.jsonl` in its state folder, at most about 8 MB, readable only by you. It never sends the log anywhere. Times to the Manager's reply need its row pinned or its chat open. Turn the log off with **Settings → Manager → Log Manager requests** (Expert).

See [Review before sending and recording limits](#budgets-and-voice).

Ask e.g. “Which agents need my approval?” or “Show the last 30 lines of the build terminal beside this chat.” Triages Inbox, manages Hive, arranges panes, navigates browser, runs commands, schedules work, switches accounts (confirm targets first).

Manager can inspect current settings, open **Execution timeline** or **Auto-optimize**, and change live settings. With a local daemon managed by `hexu`, it can read `hexu config` and set [experimental `ugit`](daemon.md#git-executable).

Manager can list and read sanitized read-only summaries across plugins (including YOLO, Cleanup, Alias, Daybreak, Computer Use, Sortie, and Subscriptions) via `manager_plugin_summaries`. See [plugin summary contract](../reference/plugin-summaries.md).

**Memory** inspects, edits, compresses, or deletes saved preferences. See [action reference](../../plugins/manager/README.md#action-reference) and [live window access](../../plugins/manager/README.md#live-hexu-requests).

### Agent profiles

Reuse launch settings/instructions across workspaces. Everyone on the daemon can see the profile and its system prompt; agents read the description to decide when to use it.

1. **Settings → Agents → Agent profiles → New profile**.
2. Name, provider, controls; **Appearance and provider options** adds icon, color, JSON options.
3. **Save profile** (appears once daemon confirms).
4. Pick **Profile** in composer / **New workspace**, or Command Center **New agent with** `<name>`; review before sending.

Lists available providers in Settings order (clear filter → **Move up**, **Move down**, **Move to top**). **Clear profile** restores prior settings; restart before send clears selection. Badge shows launch profile. Edits/deletes leave running agents unchanged.

Existing chats: model menu → **Agent profiles** (runtime settings; new provider stages switch; system prompts launch-only).

### Workspace board

**Board** (right pane) posts workspace updates (<=4,000 chars, `Shift+Enter` newline; leading `@handle` queues turn; **Members** lists handles). Groups by day/author, shows **to** targets and New divider, pauses follow on scroll-up (**Latest** returns with unread count), expands on click, keeps/searches last 250 posts/workspace. **Install built-in skills** includes [paseo-board](https://github.com/maci0/hexu-paseo/blob/0.23.2-tp/skills/paseo-board/SKILL.md).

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

Hive and new schedules list pinned workspaces first, then project groups in sidebar order (Agent Arena uses same outside a workspace; schedules also include project folders without workspaces). Filter by name, project, branch, or path; `Up`/`Down`, `Enter` selects, `Esc` keeps current.

### Schedules

**Tools → Schedules**: schedules start a new agent per run; heartbeats return to an existing agent.

1. **New schedule** → task (name optional).
2. **Runs in**: pick [workspace or project folder](#choosing-a-workspace), assistant, cadence, time zone → **Save**.
3. Row shows destination; expand for **Workspace** link. Search by workspace, project, or directory.

In either schedule form, choose **Compress** below the task to shorten the draft with Manager. Review the result before saving.

Use **Run now**, pause, or resume.

### Importing sessions

Setup **Choose sessions** or **Tools → Import sessions** (**Start fresh** leaves past chats untouched). Windows: run `hexu start` where tools work (MSYS needs executables or npm `.cmd`).

1. Search unimported host sessions by text, agent, or workspace (newest first). **Temporary folders** adds `/tmp`, `.cache`, etc. (choice remembered; excludes daemon-created sessions).
2. **Import** opens in its folder's workspace (creating if needed). Batch: arrows, `Space` selects, `Enter` imports in order (**Stop** keeps selection).

![Session importer with two conversations selected](../images/screenshots/hexu-ui-import.png)

### Agents and changes

- `Ctrl+Shift+I` visits the next agent needing attention without answering its request; `Ctrl+Alt+Enter` sends and advances (`Cmd` on macOS). Right-click → **Open beside conversation** compares chats.
- `Esc` first closes what is open: it clears or leaves a field, answers an inline question with **Keep**, or closes a thread or details in the right panel. With nothing open it stops the running agent.
- Drag across blocks to copy one Markdown selection; click checkboxes to toggle locally.
- **Waiting on command** (above composer) shows foreground command and elapsed time; **Stop** cancels.
- **Changes**: click diff line to append location + text to draft (`Esc`/outside closes). **Turn edits** shows per-turn patches.
- **Disk** (local daemon, beside **Changes**): git worktrees (size, last use, workers) + agent files in `/tmp`, `/var/tmp`, `.scratch`, `~/.scratch`, `~/.cache` (named <=1 h after creation, excl. shared caches like `uv`), Antigravity scratch, largest first; click opens workspace/agent.
- **Processes** (beside **Disk**): workspace agent-spawned processes (**By agent** collapsing identical siblings, or **Tree**); filter command/PID/`:port`, **All**/**Active**/**Ports**, sort **CPU**/**RAM**/**Name**/**Ports**, expand/collapse all; shows cmdline/PID/PPID/folder/uptime/ports; confirmed kill per process/tree/group/agent.
- **Execution timeline** jumps to messages/tools/failures (1 timestamp = milestone); **Reply details** shows provider metrics; gauge opens **Turn statistics** + session totals; context meter marks compaction thresholds; **?** footer shows latency, layout time, protocol.

| Changes beside the conversation | [Subscriptions and their limits](#subscriptions) |
| --- | --- |
| ![Changed files in a side panel](../images/screenshots/hexu-ui-changes.png) | ![Account cards with usage limits and reset times](../images/screenshots/hexu-ui-subscriptions.png) |

| Task board | [Schedules and heartbeats](#schedules) |
| --- | --- |
| ![Agents in columns by what they need](../images/screenshots/hexu-ui-tasks.png) | ![Agents that run on a timer](../images/screenshots/hexu-ui-schedules.png) |

## Agent Arena

**Tools → Agent Arena**: prompt runs on agents A, B, and judge (pick provider/model/thinking each, or **Presets** for all three, + workspace if outside one); share workspace permissions (written answers only), may incur charges. Round stays in current client; chats save titled by role+question. With the duel visible, use **Show all** to expand a reply.

Duel themes (**Gladiators**, **Pirates**, **Samurai**, **Space**, **Wild West**): text strikes, thinking charges, tool calls trigger named moves (HP/MP decorative); judge's 1st line names winner (loser meets lions/sharks/dragons/aliens/crocodiles; ties spare both). Disable flash/shake via **Settings → Appearance → Motion → Animate the interface**; hide duel/audio via header image button or **Zen Mode** (keeps pref). Starts muted; speaker enables fighters/announcer/crowd/SFX (result/crowd only without animation). Remembers providers/models/mute across arenas/restarts; duel toggle shared. Pre-round scene (poke fighter, pet beast, ask judge) hides 9 secrets.

With the duel hidden, Agent Arena shows the verdict, the judge’s reason, and the question above both answers. Use **Read full judge’s comparison** when available to see the judge’s detailed assessment. The answer cards show each agent’s model, effort, status, and elapsed time, including time spent waiting for input. Token counts and cost appear when the daemon reports them. Narrow windows stack the cards. If the judge’s reply has no recognizable winner or tie, Agent Arena shows the reply under **No clear verdict**.

![A samurai has won a round. The verdict and both answers follow below the duel](../images/screenshots/hexu-ui-arena.png)

## Hive

**Tools → Hive** splits work in one workspace (shared permissions, possible charges). Keep hexu open to launch agents; runs resume on reopen.

Hive opens alongside Chat and Arena in either tab layout. hexu remembers the open Hive tab for each workspace.

1. Describe task, pick [workspace](#choosing-a-workspace), check provider/model.
2. Git repos create worktree from default branch (uncheck **Create a new worktree for this run** to stay in folder).
3. [**Run options**](../images/screenshots/hexu-ui-spydr-launch.webp): split depth (this run, default 3; **High workload** estimates tasks before retries). Concurrency, workers/task, task limits affect whole daemon.
4. **Start** (`Ctrl+Enter` / `⌘ Enter` macOS). If worktree creation fails, the draft stays open and the run does not start. Sidebar counts active and awaiting-approval runs.
5. Switch from **Activity** to **Execution timeline** to compare nested tasks, worker attempts and reviews by start time and duration.
6. Select a task or use the arrows for results, reviews and chats. In **Hive** view, press `Enter` with no selection to open the root task.
7. Right-click a task to inspect it or open its associated agent chat when available. Approve a pending result or request changes with feedback. Press `N` to start a draft.

Defaults: 4 agents total, 1 worker/task, 40 tasks/run. Multiple workers receive instructions to return answers without editing files. Finished chats archive unless **Keep chats** is on.

Hive settings save automatically for this daemon. **Models** lets you override the default for each role. **Presets** replace role assignments immediately and may change the default model. Disable Hive in **Settings → Plugins**.

Hive and the model picker share benchmark scores. hexu refreshes scores weekly from `models.dev/models.json` without opening **Statistics** or sending usage data. hexu saves the last valid snapshot to `model-benchmarks.json` in its state directory with user-only permissions. Hive compares scores within the same benchmark and version. The built-in Artificial Analysis snapshot supplies fallback scores.

**Reset this run** clears only the draft’s depth and split request. Reset icons restore individual defaults. In **Limits**, **Reset splitting and work** restores those two sections across runs and preserves review and model settings.

![A top-level Queen task split into honeycomb subtask cells, with busy bees at work](../images/screenshots/hexu-ui-spydr.png)

## Resources and cleanup

The starred **Paseo** row stays at the top of the process list.

**Resources**: CPU/RAM/disk/network/DB/processes by project/agent (**Simple**/**Standard**/**Expert**), disk, FS/SQLite stats, leftover systemd units, scratch, sessions/memories, cleanup. Menu beside **Refresh** sets daemon CPU limit ([limits](daemon.md#memory-and-cpu-limits)).

Auto-optimize is off by default and applies to local, non-Flatpak sessions. Enable **Settings → Experimental → Auto-optimize**, then tick **Auto-optimize** above the process list. Sustained CPU, memory, disk I/O, or free space pressure lowers scheduling priority for **Low**, **Background**, and heavily loaded **Normal** agents. **Normal** is the default. Focused and **High** priority agents stay responsive.

Click the status badge or open **Auto-optimize** to see current pressure, policy thresholds, and the latest 200 decisions from this hexu session. Filter for actions, restores, or skipped and failed changes. The badge and log show scheduling limits and background errors. **Restore** sets an agent to **High** priority. Use its priority control in **Running** to change it back.

Disabling Auto-optimize, disconnecting, or quitting restores scheduling settings. After a crash, hexu checks its private restore journal and skips reused PIDs. Linux uses writable workspace weights for isolated agents only. Without nice-restore rights or writable CPU weights, hexu can lower I/O priority only.

![Processes of each agent with their CPU, memory and disk use](../images/screenshots/hexu-ui-resources.png)

**Cleanup** (`cleanup`): silent subagents and >1 h agent-spawned processes (excl. MCP; click opens chat), >=7 d idle agents/workspaces, empty projects; archive or remove singly or in bulk (skips pinned/open/busy). Dirty/unmerged worktrees list separately with reasons (cannot archive there). Ending idle agent's subagents reloads; failures stay listed.

## Statistics

**Statistics** (disable in **Settings → Plugins**) tracks local Claude Code, Codex, OpenCode, Antigravity, and microagent tokens, API list-price cost, edit-tool lines by model/thinking/provider/project/agent/subagent + 1-year calendar. **Your favorites**: top agent/model/project/weekday/hour (requests) and most-sent user prompt (excl. agent/schedule/restart; stored from 2nd send). Click days/rows/favorites to filter.

First scan reads all transcripts and daemon history (minutes); refreshes every 5 min while open. Stored in `~/.hexu/ui/statistics.db` (survives `~/.claude`/`~/.codex`/account deletion; open page first for recent minutes). Prices auto-refresh weekly from models.dev (**Update prices** manual), no usage sent; delisted models keep last price. Manager's `manager_statistics` tool reads this database strictly read-only (respecting `HEXU_HOME`, no hexu window required), querying only `usage`, `contexts`, `agents`, and `projects`.

![Daily cost by provider and totals for the past 30 days](../images/screenshots/hexu-ui-statistics.png)

## Budgets and voice

Hold `Space` in an empty chat or **New workspace** composer and release to send after transcription. hexu sends to the chat or new-chat target where you started recording and uses its usual Enter send behavior. If that draft has text or attachments when transcription finishes, hexu adds the transcript to the draft. Press `Esc` to cancel before sending. In chat or on **New workspace**, `Ctrl+D` toggles recording and inserts the transcript for you to send.

Turn on **Review before sending** under **Settings → Voice → Dictation** to keep chat hold-`Space` and Manager `Ctrl+Space` dictation in a draft until you send it. Manager keeps the remaining attachments with its draft.

Toggle dictation stays on through pauses until you stop it. hexu shows a countdown in the last minute of a 30-minute recording, then stops and keeps the transcript as a draft. Vibe Mode's hands-free setting sends after 10 seconds of silence.

**Settings → Budgets**: per-session token and USD limits (check [model prices/effort](model-usage.md)). **Reset to default** clears draft; **Apply budgets** saves. Warns or requests stop while connected (providers may omit/round/delay totals, so overrun is possible).

**Settings → Voice**: **Test input** records 3 s locally. **Hold Space to dictate** sets empty-composer delay (default 50 ms, 0 ms for instant start). Pick benchmark preset or device (Auto/GPU/CPU) and provider: local (sherpa-onnx, downloadable transcribe.cpp GGUF) or OpenAI-compatible API. **Voice → Audio → Mute system audio while dictating** defaults on, restoring mute state afterward.

## Plugins and YOLO mode

**Settings → Plugins**: counts installed/enabled/updatable daemon plugins. **All** adds built-in pages + **Discover**; search name/ID/description/source/author/category.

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

**Stroll** (`Ctrl+Shift+P`) shows every agent on a promenade by the sea. Click an agent to open its chat. A ring marks the chat you came from.

| Agent | On the promenade |
| --- | --- |
| Running | Walks. A bubble shows each new tool call of a loaded chat, or the progress the agent reports. Two who meet stop to greet. |
| Subagent of a running agent | Follows its parent |
| Needs input | Waves |
| Finished | Waits with a balloon. Rockets in the project's color go up if it finishes while you watch. |
| Failed | Stands under a rain cloud |
| Out of quota | Queues for ice cream |
| Idle | Dozes on a bench |

The dog walks with a running agent and chases the pigeons, and the guitarist plays while anyone works. Click the cat, dog, guitarist, boat, balloon, pigeons, sea, or night sky to get a reaction.

Sky and light follow the local time, and the moon shows its real phase.

| Input | Effect |
| --- | --- |
| `←` `→`, wheel, or dragging the sun or moon | Change the hour |
| `T` | Step through dawn, noon, dusk, midnight, and live time |
| `R` | Return to live time |
| `F` | Fireworks |
| `Esc` | Go back |

With **Settings → Animations & effects → Motion** off, the scene stands still and `F` does nothing.

![Agents walking and dozing on a promenade by the sea](../images/screenshots/hexu-ui-stroll.png)

### Vibe Mode

`Ctrl+Shift+J` or sidebar footer disc. Each agent gets a groove: repeating phrase = question (`J` jumps), resolving chord = done, silence = idle. `-` or **Minimize Vibe Mode** plays from dock orb (click restores).

Right-click disc, orb, or minimize button (or `Shift+F10` focused) for voice, agent, appearance, or exit. Minimized dictation fills message box; hands-free auto-send resumes on restore.

Hold `Space` to dictate and release to send; tap `Space` to record until `Enter`. Music halves during dictation (check [system audio muting](#budgets-and-voice)). Entry/exit leaves YOLO unchanged; lightning button enables it.

Top bar / `S` crossfades (2 s) 9 styles ([notes](https://github.com/maci0/hexu-ui/blob/main/assets/instruments) + synth; macOS/Windows default audio, macOS mic prompt once; Linux PipeWire/PulseAudio/ALSA/FFmpeg): **Orbit** (organ, cellos, violins), **Focus** (upright piano, drone), **Drive** (kick, synth bass, claps), **Reggae** (steelpan, offbeat guitar, organ), **Jazz** (muted trumpet, upright bass, brushed drums), **Chiptune** (C64 SID arps, sawtooth bass), **Marimba** (bars, hand drums), **Erhu** (erhu, guzheng, dizi, pipa tremolo), **Classic** (read bells, edit plucks by size, command drums). **Random** rotates to a different style every 8–12 minutes at a chord boundary while Vibe Mode is open and unmuted, showing the playing style in the menu; picking any named style turns it off.

Except Classic, tracks **Resources** (CPU accents, RAM stereo, disk echo; **Sync to Resources**). `V`: mood/key/tempo. `P`/**Potato**: [low-power panel](../images/screenshots/hexu-ui-vibe-potato.png) (black dark/cream light; name/paddle selects lamp, hex freezes/resumes); panel/sound/sync persist. Shows 10 agents (`[`/`]`, `PgUp`/`PgDn`; audio/rim cover all), <=4 voices/step (2 Focus); questions/failures prioritize.

![A record with a groove for each agent and a mark for everything it did](../images/screenshots/hexu-ui-vibe.png)

### Agent graph

Choose **Guild Hall** for portraits, **Platinum** for desktop icons, **Sortie** for context and activity, or **Hive** for parent connections.

**Classic** 3D/2D galaxy: projects = systems, longer history = larger planet, working = star, inter-agent messages = comets. Click: stats/recipients; `Space` replays growth; filter isolates project. Persists in `~/.hexu/ui/agent-graph.db` past deletion/unlisting; renders 2,000 most recent.

![Agents as planets and stars, joined by the messages between them](../images/screenshots/hexu-ui-graph.png)

## Appearance and motion

The palette button at the foot of the sidebar opens the theme menu. Type to filter it; the arrow keys go through every group. Hovering or focusing a row previews its theme, a click or `Enter` saves it, and `Esc` restores the saved one. In the filter, `Enter` saves the first match. **Settings → Appearance** and the command palette (`Ctrl+K`, then `#`) list the same groups: **Light**, **Dark**, **Retro**, **Accessibility** and **Plugins**, without empty ones. **Auto** stands above them.

**Auto** follows the system between one light and one dark theme, **Light** and **Dark** by default. Choose another pair in **Settings → Appearance** under the **Auto** card: each side lists only themes that fit it, including plugin themes that declare a light or dark appearance. A theme that is no longer available gives way to the default. `~/.hexu/ui/config.json` stores the pair as `autoLightTheme` and `autoDarkTheme` (`plugin:<id>` for a plugin theme).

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

The High Contrast themes keep interface text at a contrast of at least 7:1, disabled text included. Hovered and selected items have an outline, the keyboard focus has a 3-point ring, disabled buttons are dashed, and an agent's status also has a shape. Terminal text reaches 7:1 on the terminal's own background. A color that a program paints behind its text can leave less.

| Windows 2000 | Windows XP |
| --- | --- |
| ![Classic window controls and menu bar](../images/screenshots/hexu-ui-windows-2000.png) | ![Blue Luna title bar and cream panels](../images/screenshots/hexu-ui-winxp.webp) |

**Settings → Appearance → Window titlebar** (`hexu-ui --titlebar custom|system`): **Custom** (default) draws theme-matched bar (Vista Aero glass, Liquid Glass traffic lights, or light/dark; drag, double-click maximize, edge resize, right-click menu); **System** syncs native bar to light/dark (Windows 2000, XP and Mac OS 9 always use classic chrome).

| Windows Vista Aero | macOS Liquid Glass |
| --- | --- |
| ![A conversation and its changes in the Windows Vista Aero theme](../images/screenshots/hexu-ui-vista-aero.png) | ![A conversation and its changes in the macOS Liquid Glass theme](../images/screenshots/hexu-ui-liquid-glass.png) |

Double-click panel edge to fit text. Animations (slides, folds, rows/tabs/streams, curtain themes, composer light closing into rings: green done, amber question, red failure) take input frame 1; disable in **Settings → Animations & effects → Motion**.

The frame counter measures layout. Hover for whole-frame timing. Click to open **Frame Timing** and adjust **VSync**, **Max FPS** and **Motion**.

Frames sync to refresh; disabling **Settings → Performance → VSync** runs focused windows uncapped (more power, tearing; `--renderer glow` needs restart, ignored Wayland). **Max FPS** (`Uncapped`, presets, 15–1000) caps animated repaints (min with VSync; idle/input unaffected).

**Zen Mode** (`Ctrl+Shift+H`, leaf icon, **Settings → Appearance**, Command Center) shows the **E-ink** theme and turns images, logos, and colored terminals into shades between its ink and paper, with shaped status indicators. Your saved theme stays as it is: previews still show in color, a theme you pick meanwhile appears when you leave, and terminals follow **Terminal style** (**Match app theme** follows E-ink). It hides the sidebar, explorer, tab strip, logo, traffic graph, and Arena duel. With **Animate the interface** enabled, the page turns to paper at once and what color is left fades as the side panels slide away and the chat expands. The Vibe, Zen, and Command Palette icons glide to the top-right control bar, where Focus stays in reach. The transition takes 1.2 seconds and reverses from its current position if you toggle Zen Mode again. Incoming replies fade in gently. Vibe uses Potato mode and browser pages keep their own animations. Leaving Zen Mode restores your theme (also a plugin theme or **Auto**), which the paper fades into within 0.34 seconds, and ordinary motion.

Tabs activate on mouse-down. Linux with unlimited `ulimit -l` locks memory out of swap until >1/16 RAM.

## Daemon settings

**Settings** edits daemon-wide options for all clients: enabled providers, provider settings (e.g. Antigravity **Queued messages**), agent tools, post-restart/1-hour idle behavior, global system prompt.
