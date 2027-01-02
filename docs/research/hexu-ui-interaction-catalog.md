# Exhaustive hexu-ui User Interaction Catalog

Research snapshot of 24 `ActiveView` screens, 10 `ExplorerTab` panels, 23 `SettingsSection` tabs and 28 remappable `ShortcutAction` bindings. Each section maps controls to source files under `hexu-ui/src/`.

## Summary by Domain

1. [Global input](#1-global-shortcuts-chords-input-clipboard-space-hold--os-dnd) · Window-wide / `Composer` / `Overlay`
2. [Window chrome](#2-window-chrome-titlebars-phone-bar-fitpanel-glass--curtain) · `Titlebar`, `Chrome`, backdrop
3. [Sidebar and workspaces](#3-left-sidebar-theme-menu-workspace-picker-add-project--new-workspace) · `Sidebar`, `Page`, `Overlay`
4. [Tabs and splits](#4-tab-rail-agent-tabs-workspace-tabs-tab-drag--split-panes) · `Chrome`, `Tabs`, `Conversation`, `Overlay`
5. [Command palette and switcher](#5-command-palette-workspace-switcher--spoken-commands) · `Overlay`
6. [Dialogs and overlays](#6-overlays-dialogs-toasts-help-fps-hud-quick-terminal-manager-dictation--ping) · `Overlay`, Foreground
7. [Media and Markdown](#7-media-inline-images-lightbox-svghtml-mermaid--markdown) · `Conversation`, `Overlay`
8. [Composer](#8-composer-editor-completions-attachments-dictation-broadcast-toolbar-status-pills-queue) · `Composer`, popups · `ui/composer/*`
9. [Conversation](#9-conversation-timeline-questions-waterfall-turn-rail-find--overview) · `Conversation`, `Overlay` · `ui/timeline/*`
10. [Explorer](#10-right-explorer-10-tabs--diff-popup) · `Explorer`, `Overlay` · `ui/explorer/*`
11. [Terminal and browser](#11-terminals--embedded-browser) · `Page` / Split Pane
12. [Monitoring and cleanup](#12-monitoring-resources-filesystem-storage-suggestions-scratch-stale-and-agent-data) · `Page`
13. [Schedules, tasks and agents](#13-schedules-better-paseo-spydrhive-arena--agent-graph) · `Page`, `Sidebar`, `Conversation` · `ui/hive/*`, `ui/arena/*`, `ui/agent_graph/*`
14. [Statistics, maps and tools](#14-statistics-workspace-map-sweep-session-import-bug-reports-visual-ask--microvm) · `Page`, `Overlay`
15. [Ambient modes](#15-ambient-modes-vibe-mode-and-stroll) · Fullscreen / `Overlay` · `ui/vibe/*`
16. [Settings and shared widgets](#16-settings-23-sections-setup-wizard-accounts-plugins-skills-yolo--shared-widgets) · `Page`, `Overlay` · `ui/accounts/*`, `ui/plugins/*`, `ui/skills/*`

## 1. Global Shortcuts, Chords, Input, Clipboard, Space-Hold & OS DnD

**Keybindings Engine** · `keybindings.rs`, `ui/shortcuts.rs`

Defaults or overrides. Prefix arms `state.chord_state.pending`. Complete or cancel (`Escape`). Drop paired `Event::Text`.

1-stroke & 2-stroke chords (`Cmd/Ctrl`, `Alt`, `F1-F20`, 1.2s timeout)

**Remappable Shortcuts (28)** · `keybindings.rs`, `ui/shortcuts.rs`

Terminals claim split/zoom/close/unsplit/QuickTerminal by default.

- `Cmd/Ctrl+K` (Palette All), `Cmd/Ctrl+Shift+K` (Commands), `Cmd/Ctrl+P` (Files), `Cmd/Ctrl+Shift+I` (NextAttention), `Cmd/Ctrl+N` (NewWorkspace)
- `Cmd/Ctrl+T` (NewAgent), `Cmd/Ctrl+W` (CloseTab), `Cmd/Ctrl+\` (SplitRight), `Cmd/Ctrl+Shift+\` (SplitDown), `Cmd/Ctrl+Shift+W` (CloseSplitPane)
- `Cmd/Ctrl+Shift+Enter` (ToggleMaximizePane), `Cmd/Ctrl+Alt+\` (UnsplitAll), `Cmd/Ctrl+]`/`[` (Next/PrevSplitPane), `Cmd/Ctrl+Shift+M` (ToggleBroadcast), `Cmd/Ctrl+Shift+G` (NewTabGroup)
- `Cmd/Ctrl+Shift+F` (FocusMode), `Cmd/Ctrl+Shift+H` (ZenMode), `Cmd/Ctrl+Shift+J` (VibeMode), `` Cmd/Ctrl+` `` (QuickTerminal), `Cmd/Ctrl+B` (ToggleSidebar)
- `Cmd/Ctrl+E` (ToggleExplorer), `Cmd/Ctrl+L` (FocusComposer), `Cmd/Ctrl+D` (ToggleDictation), `Cmd/Ctrl+Alt+T` (CycleTheme), `Cmd/Ctrl+Shift+P` (Stroll)
- `Cmd/Ctrl+Shift+Y` (OpenTasks), `Cmd/Ctrl+,` (OpenSettings)

**Fixed Global Shortcuts** · `ui/shortcuts.rs`, `ui/app_frame.rs`

- `/` (Palette All when unfocused & not on Kanban)
- `Alt+Q` / `Alt+Shift+Q` (Workspace Switcher + `Alt+Arrows`/`Alt+Esc`/release `Alt`)
- Mouse `Extra1`/`Extra2` or `Alt+Left/Right` (workspace history)
- Hold `Cmd/Ctrl` (`jump_hints` 1-9 badges)
- `Cmd/Ctrl+1..9` (jump sidebar target)
- `Alt+1..9` (jump tab)
- `Ctrl+Tab`/`Ctrl+PageDown` & `Ctrl+Shift+Tab`/`Ctrl+PageUp` (step tabs)
- `Alt+Enter` / `Alt+Shift+Backspace` (Allow/Deny approval)
- `Enter` while recording dictation
- `Cmd/Ctrl+F` / `F3` / `Cmd/Ctrl+G` / `Shift+F3` / `Cmd/Ctrl+Shift+G` (Find in conversation or terminal)
- `PageUp`/`PageDown`/`Home`/`End`/`ArrowUp`/`ArrowDown` (`ScrollKey`)
- `Escape` cascade (dictation -> board reply -> Find -> block details -> schedules editor -> sidebar filter -> Kanban deselect -> view step back -> Conversation -> stop running agent)

**Manager & Space-Hold Dictation** · `ui/input.rs`, `ui/manager_dictation.rs`

Opens `manager.dictation` or starts inline `space_dictation`. Tapping bare Space inserts `' '`.

- `Ctrl+Space` (tap or hold >=0.16s anywhere incl. Vibe Mode)
- Hold bare `Space` on empty composer / NewWorkspace / BugReports

**Clipboard & OS File DnD** · `ui/input.rs`, `ui/app_frame.rs`

Route to Board, Composer, Terminal or active field. File hover shows full-window `paseo_drop_overlay`. Sync copies via `on_local_clipboard_copy`.

- Cut/Copy/Paste (`Cmd/Ctrl+X/C/V`, Win `Shift+Del`/`Ctrl+Ins`/`Shift+Ins`, `Event::PasteImage`)
- Hover & drop OS files (native + Wayland DnD)

**Preview Modal Wheel Lock** · `ui/input.rs`, `ui/app_frame.rs`

Stash wheel input before background panes run. Restore only for the modal.

Mouse wheel while Image Lightbox or Mermaid Fullscreen is open

## 2. Window Chrome, Titlebars, Phone Bar, `FitPanel`, Glass & Curtain

**Custom Titlebar (Standard / Platinum / NeXTSTEP / Aero / Glass)** · `ui/titlebar.rs`

Reconcile OS drag release.

Drag grip (`StartDrag`), Double-click grip (`Maximized`), Right-click system menu (`Restore`, `Minimize`, `Maximize`, `Close`), 4px edge & 18px corner resize drag (`BeginResize`), Minimize/Maximize-Restore/Close caption buttons

**Win2k & WinXP Window Frame + Menu Bar** · `ui/win2k_window.rs`, `ui/winxp_window.rs`, `ui/command_center.rs`

Menus include palette commands and `File → Exit`.

- Caption drag/double-click/right-click/caption buttons/edge & corner resize
- **File / View / Go / Tools** menus (Click, hover switches open menu)
- Dialog caption `X`

**Phone Toolbar (iOS)** · `ui/phone.rs`

Includes host switching.

**Connection**, **New workspace**, **Command palette**, **Resume conversation**, **Back to Workspaces** (Click)

**Side Panel Dividers** · `ui/fit.rs`

Invalidate adjacent panels.

- Drag edge (resize sidebar 220-600, left tabs 160-440, explorer 310-1200, details 320-55%)
- Double-click edge (3-frame auto-fit)

**Glass Lighting & Theme Curtain** · `ui/glass.rs`, `ui/curtain.rs`

Curtain uses a snapshot overlay.

- Pointer move (`GlassLighting` caustic uniform in `glass.wgsl`)
- Theme switch aperture/fade transition

## 3. Left Sidebar, Theme Menu, Workspace Picker, Add Project & New Workspace

**Sidebar Header & Pinned Manager** · `ui/sidebar.rs`

Manager opens chat or rename dialog.

- **Hide sidebar**, Workspace badge (Click/Right-click), **New workspace**, **Command palette**, Header right-click (**Show/Hide Tasks card**)
- Pinned Manager row (Click, `Shift+Click` split, Right-click: Open / Open beside / Rename / Unpin)

**Attention Sections & Tools Tree** · `ui/sidebar.rs`

- Inbox / Finished / Working folds & agent rows (Click, `Shift+Click`, Hover prefetch + tooltip)
- **Tools** fold & 5 group headers (Click, Right-click expand/collapse/customize)
- 17+ Tool & AOT Plugin rows (Click, Hover prefetch + tooltip, Right-click page-specific action menus & Hide from sidebar)

**Sidebar Filter, Focus Sets & List Header** · `ui/sidebar.rs`

Rebuild `sidebar_tree` and update `config`.

- **Filter workspaces** (`Text`, `Esc`), **Matching tabs only** checkbox, **Focus sets** menu (All / saved sets / New set / Rename / Delete), **Add project (`+`)**, **Group and sort** menu (Group by, Sort by, Nest projects, Group similar names, Show agents, Show subagents, Show Tasks card, Pin Manager)
- Empty-state buttons

**Sidebar Rows (Groups, Bundles, Workspaces, Agents, Provider Subagents)** · `ui/sidebar.rs`

- Group header (Click fold, Hover `+`, Right-click New workspace / Copy path / Focus sets / Remove project)
- Bundle row (Click fold)
- Workspace row (Click select, Chevron fold, Hover `+`/`Pin`/`Archive`, Vertical drag reorder pinned, `Alt+Up/Down` reorder, Hover prefetch, Right-click Rename / New agent / Pin / Focus sets / Copy path / Open PR / Archive / Remove)
- Agent row (Click, Drag `DraggedSession`, Hover Pin/Archive/prefetch, Right-click Rename / Open tab / Split / Close tab / Pin / Copy path / Archive)
- Provider subagent row (Click, Hover Archive, Right-click Open/Archive)

**Sidebar Footer & Theme Menu** · `ui/sidebar.rs`, `ui/sidebar/themes.rs`, `ui/theme_rows.rs`

Refresh targets the daemon.

**Host switcher** select (hosts/Local daemon/Connection), **Clipboard sync** toggle, **Notifications mode** cycle, **Wire traffic** hover graph, **Help (`?`)** hover/click menu, AOT footer icons, **Zen**, **Vibe/Dock Orb** (Click/Right-click/`Shift+F10`), **YOLO**, **Restart/Update**, **Refresh**, **Theme** popup (`Text` filter, `ArrowUp/Down`, 140ms hover live-preview, `Enter`/`Click`, `Esc` restore), **Settings**

**Workspace Picker & Add Project Dialog** · `ui/workspace_picker.rs`, `ui/add_project.rs`

- Reusable `workspace_picker` (filter, `ArrowUp/Down`, `Enter`, `Esc`, Click)
- `AddProject` modal (`Folder`/`Clone`/`New folder` tabs + `Cmd/Ctrl+1/2/3`, debounced directory/GitHub search, `ArrowUp/Down`/`PageUp/Down`, Click/`Double-click`/`Enter`, `Esc`/Backdrop)

**New Workspace Page & Home Hero** · `ui/new_workspace.rs`, `ui/home.rs`

Edit `new_workspace` and spawn workspace/agent.

Setup pills (`Project`, `Isolation`, `Branch` + BranchOff/Checkout, `Title`), Destination strip + MicroVM entrance, Prompt editor + completions + alias preview + attachments + dictation + Send, Toolbar pills (`Provider`, `Model`+usage, `Profile`, `Thinking`, `Mode`, `Options`, `Account`+usage, `Daybreak`), Home starter cards (Click) & interactive turbine (Hover), Session Import entrance

## 4. Tab Rail, Agent Tabs, Workspace Tabs, Tab Drag & Split Panes

**Top Tab Rail Chrome** · `ui/tab_rail.rs`

**Show sidebar**, **Move tabs to left/top**, **New tab (`+`)** menu (New agent/workspace, Browser, Terminal), **Explorer**, **Focus**, **Vibe/Orb**, **Zen**, **Palette**, **Split right/down**, **Overview**, **Unsplit**, **Restart to update**, **YOLO** pill

**Agent Tabs & Tab Groups** · `ui/tabs.rs`

Prefetch timelines and images.

- Primary press select (mouse), `Cmd/Ctrl+Click` broadcast toggle, Middle-click/`X` close, Wheel horizontal scroll, `<`/`>` scroll buttons, `All N tabs` overflow menu (select/broadcast/pin/close), Hover prefetch + 280ms preview card, Right-click context menu (Rename, Pin, Split/Move/Close pane, Broadcast, Group add/remove, Copy path, Close/Close others/Close right, Archive)
- Group chip (Click collapse, Hover member preview, Drag, Right-click Rename / 8 color swatches / Expand-Collapse / 4 split presets / Multi-send / Ungroup / Close group)

**Workspace Tabs (Terminal/Browser/Arena/Spydr)** · `ui/workspace_tab.rs`

Click select, Middle-click/`X` close, Drag into split, Wheel scroll, Overflow menu, Right-click (Rename, Split/Move/Show-only/Close pane, Close)

**Tab / Group / Pane Drag-and-Drop** · `ui/tab_drag.rs`

Create, swap or replace panes.

Drag >=5px (in-bar smooth reorder, group add/remove, edge auto-scroll, tear-off ghost pill + 5-zone split drop wireframe, `Esc` cancel)

**Split Panes** · `ui/split.rs`

Updates `state.split_layout`.

- Divider drag (magnetic 50% detent + tooltip), Divider double-click (50%), Divider `Arrow` keys (±2%)
- Inactive pane click (focus)
- Header grip drag
- Header picker (Agents/Terminals/Browser/CUA)
- **Stop**, **Multi-send**, **Arrange panes** (4 presets + split/maximize/swap/equalize/multi-send/unsplit), **Maximize/Restore**, **Close**, Header right-click menu
- Empty pane quick-pick & create buttons

## 5. Command Palette, Workspace Switcher & Spoken Commands

**Command Palette (`Cmd/Ctrl+K`, `/`)** · `ui/command_center.rs`

Fuzzy search and instant dispatch across 103 commands, workspaces, agents, files, diffs, profiles, accounts, AOT commands, themes and history.

Search `Text` (inline prefixes `>`, `@`, `/`, `#`, `:`), `Tab`/`Shift+Tab` scope cycle, `Backspace` reset empty scope, `ArrowUp/Down`/`PageUp/Down`/`Home`/`End`, `Enter` (2nd confirm for destructive commands), `Escape`/Backdrop, Scope chip `X`, Clear `X`, Scope bar pills, Result row Click & Hover (prefetch agent/workspace. 140ms live theme preview), 250ms debounced daemon conversation search

**Workspace Switcher (`Alt+Q`)** · `ui/switcher.rs`

Grid of recent workspaces.

`Alt+Q`/`Alt+Shift+Q`, `Alt+Arrows`, `Alt+Esc`, release `Alt`, Card click

**Spoken Local Commands** · `ui/command_center/spoken.rs`

Execute safe multi-step plans locally without model calls (navigation, panels, themes, fonts, FPS, splits, modes, switching).

Natural-language Manager commands (`spoken::plan`)

## 6. Overlays, Dialogs, Toasts, Help, FPS HUD, Quick Terminal, Manager Dictation & Ping

**Confirmation & System Modals** · `ui/dialogs.rs`, `ui/widgets.rs`

Confirm destructive actions and handle pairing requests.

- `confirm_dialog` (`clicked_alone` confirm / Cancel / `Esc` / Backdrop / WinXP `X`) for Detach, Clear Goal, Loss Question, Remove Host, YOLO Confirm (+ duration segmented control)
- Incoming LAN Pairing (**Deny**)

**Toasts & Update Toast** · `ui/notifications.rs`, `ui/update_toast.rs`

Undo archive and display chord indicators.

- Toast hover (pauses timer), **Undo**, **Dismiss (`X`)**, Manager reply click
- Update Toast card click (Restart / Update / ReloadDaemon / Settings) & **Dismiss (`X`)**

**Help (`?`) & Frame Stats HUD** · `ui/help.rs`, `ui/frame_stats.rs`

- Help hover preview & click menu (**Frame timing overlay**, **Copy diagnostics**, **Feature tour**, **Report issue**, **Docs**, sparkline hover)
- FPS HUD hover telemetry tooltip & click quick settings (**VSync**, **Motion**, **Max FPS** presets + custom)

**Quick Terminal & Manager Dictation** · `ui/quick_terminal.rs`, `ui/manager_dictation.rs`, `ui/ping.rs`

- `` ` `` / `` Shift+` `` / `` Cmd/Ctrl+` `` Quake drop-down terminal (full terminal I/O)
- Manager Dictation (`Ctrl+Space` overlay: editable text, Mic disc, removable/inspectable context pills, Send/Cancel/`Esc`) + Manager Rename dialog
- Radar Ping locate/subtle highlight

## 7. Media (Inline Images, Lightbox, SVG/HTML), Mermaid & Markdown

**Inline Images, SVG & HTML** · `media.rs`

- Hover (50ms native prefetch + floating Copy / Expand pill + resolution badge), Click (Lightbox), Right-click (**Copy image**)
- SVG/HTML **Preview/Source**, **Copy source**, HTML **Open in hexu/External browser**

**Image Lightbox** · `media.rs`

Fullscreen gallery.

- Wheel/pinch zoom (`0.25x-16x`), Drag pan, Double-click Fit/1:1, Click outside close, Right-click Copy, Minimap click/drag
- Top bar & keys: `Esc` Close, `C`/`Cmd+C` Copy, `O` Open externally, `←`/`→` Gallery or Pan (`Shift+Arrows`), `B` Backdrop, `1` 1:1/Fit, `+`/`=`/`0`/`-` Zoom

**Inline & Fullscreen Mermaid** · `mermaid.rs`

Inline: Copy source, Fullscreen, Copy PNG, Preview/Source, `Ctrl/Cmd+Wheel` zoom, Drag pan, Click/Double-click, Right-click Copy, `- 100% +` zoom pill. Fullscreen: `Esc`, Copy source/PNG/SVG, `+`/`=`/`0`/`-`, Wheel zoom, Drag pan, Double-click reset

**Markdown Selection, Links, Checkboxes & File Preview Modal** · `markdown.rs`, `ui/link_card.rs`, `ui/link_menu.rs`

- Drag/double-click/triple-click/`Shift+Click`/`Cmd+A`/`Cmd+C`/`Esc` cross-block selection
- Link hover preview card (`link_card.rs`), Click (`Ctrl/Cmd+Click` external), Right-click context menu (`link_menu.rs`)
- Task checkbox click
- Code block Copy & horizontal scroll
- File Preview Modal (`Esc`/Backdrop/`X`, External, Copy, Preview/Source, Scroll + `ScrollKey`)

## 8. Composer (Editor, Completions, Attachments, Dictation, Broadcast, Toolbar, Status Pills, Queue)

**Editor, History & Completions** · `ui/composer/editor.rs`, `ui/composer/view.rs`, `ui/completions.rs`

`Pane::Composer` expands aliases and inserts references.

- Multiline Markdown editor (`Enter`/`Cmd+Enter` send, `Shift+Enter` newline, `Cmd+Alt+Enter` send & advance, `ArrowUp`/`Down` history, empty `Home`/`End` timeline scroll, paste image, drop `DraggedSession`, hover alias preview)
- `/` & `@` Completions popup (`ArrowUp`/`Down`, `Tab`/`Enter`/Click accept, `Esc` dismiss, hover/scroll)

**Attachments, Dictation, Send/Stop & Broadcast** · `ui/composer/attachments.rs`, `buttons.rs`, `broadcast.rs`, `view.rs`

- `+` Attach menu (Choose files / Paste image), thumbnail hover/click/right-click/`×`
- Mic disc & Dictation strip (Insert `Check`, Cancel `X`)
- Send/Stop disc
- Broadcast picker (All tabs / All panes / Groups / Clear / per-tab checkboxes) & Broadcast bar (target chip focus/`×`, `Stop N`, `Split`/`Grid`, `Clear`)

**Toolbar Selects & Options** · `ui/composer/settings.rs`, `microvm.rs`, `profiles.rs`, `usage.rs`, `options.rs`, `daybreak.rs`, `plugins.rs`

Apply live or stage changes.

**MicroVM** menu (Suspend/Resume/Start/Open/Network/Access/Resources/Settings/Destroy), **Provider**, **Model** (Agent profiles submenu + filter + View usage side card + Refresh usage), **Thinking**, **Mode** (+ Codex Daybreak toggle), Inline option controls & **Options** fold-out (multi-toggle stays open), **Account** (radial gauge, API/subscription usage card, Auto, accounts, Pin past limit, Banked reset, Fork provider, Manage accounts), standalone **Daybreak** pill, AOT plugin composer selects

**Status Pills & Queue Card** · `ui/composer/status.rs`, `work.rs`, `heartbeats.rs`, `pills.rs`, `ui/pull_request.rs`, `ui/subagents.rs`, `ui/queue.rs`

- Parent back-pill, **Subagents** popover (Archive finished, open/detach/archive rows), Profile/Progress tooltips, **Tasks** popover, **Changed lines** (`+A −D`), **Foreground wait** (jump tool/processes), **Background work** popover (Stop), **Heartbeats** popover (Run/Pause/Resume/Delete/Open Schedules), **Agent steps** menu, **Budgets** pill, **Sortie** pill, **CUA** pill (Click/Drag/Right-click split menu), **Pull Request** popover (filter checks, open check/PR, copy link), Staged switch pills (Cancel / Switch now), **CPU** pill, AOT pills
- **Queue card** (fold header, Send now, Edit in composer, Remove confirm)

## 9. Conversation Timeline, Questions, Waterfall, Turn Rail, Find & Overview

**Timeline Viewport & Empty States** · `ui/timeline/view.rs`, `scroll.rs`, `empty.rs`, `subagents.rs`

`Pane::Conversation`.

- Vertical scroll + `ScrollKey` + top auto-prefetch
- Floating **Jump to latest / New reply** pill
- Empty/error recovery buttons (Try again, Connection settings, New workspace, Session import, New agent, Reopen tab/all, Recent agents)
- Provider subagent **Back** bar

**User & Assistant Messages** · `ui/timeline/messages.rs`, `rows.rs`, `quotes.rs`

User: Markdown links/images, attached file chips, `<hexu-ui-context>` fold + Copy, bubble width drag/double-click/`ArrowLeft/Right`, hover Copy/Copy link/Quote. Assistant: cross-block selection (`AssistantQuoteSelection`), Copy/Copy link/Quote (or Quote selection)/**Turn statistics** popover, usage tooltip

**Tool Calls, Groups, Reasoning, Work Cards & Activity** · `ui/timeline/headers.rs`, `tools.rs`, `details.rs`, `work_card.rs`, `activity.rs`

- Collapsed turn & tool group folds
- Reasoning & Tool call click fold / hover prefetch & details panel / right-click (Details, Copy, Quote) / linked subagent button
- Work Card click / `N failed` filter badge / `N files edited` / per-file inline diff & right-click (Details, Copy path)
- Quiet-agent **Stop** inline confirm

**Permissions & Interactive Questions** · `ui/timeline/permissions.rs`, `ui/question.rs`

- Permission card Allow / Secondary / Deny buttons + `Alt+Enter` / `Alt+Shift+Backspace` (scrolls into view first if off-screen)
- Question form: tabs (`Alt+Left/Right`), option rows (`1-9`), `Other` input (`Enter`), Next / Submit (`Cmd/Ctrl+Enter`) / Dismiss

**Execution Waterfall, Turn Rail, Find & Overview** · `ui/execution_timeline.rs`, `ui/turn_rail.rs`, `ui/find.rs`, `ui/overview.rs`

- Execution timeline fold / `Slowest`/`Timeline` toggle / `Failed`/`Tools`/`All` filters / crosshair scrub / step click jump
- Turn Rail cosine-magnify hover preview / click spring-jump / drag scrub
- Find bar (`Cmd+F`, `Enter`/`F3`/`Cmd+G`, `Shift+Enter`/`Shift+F3`/`Cmd+Shift+G`, `Esc`, Prev/Next/Close, 300ms daemon search)
- Overview card (Close, Changes/Files/Disk/Processes/Browser links, Goal Pause/Resume/Clear, Context/Progress tooltips + Clear progress, Subagents rows + Inspect all + Archive finished)

## 10. Right Explorer (10 Tabs & Diff Popup)

**Dock & Tab Bar** · `ui/explorer.rs`

`Pane::Explorer`.

Resize drag (`310-1200px`), keyboard scroll forwarding, 10 tab switches (Memory, Files, Changes, Tasks, Disk, Processes, Agents, Board, Sortie, CUA), **Refresh**, CUA tab drag/right-click/split-open & split placeholder buttons

**Files & File Preview** · `ui/explorer/files.rs`, `ui/explorer.rs`

- Filter (`Esc`), Collapse all, Tree/Folder toggle
- Tree keys (`↑↓←→`/`Enter`), dir/file hover prefetch, click expand/preview, right-click menus, error retry, breadcrumbs
- Preview Back, Copy file, media/SVG/Mermaid/HTML/code viewers

**Changes & Full-Window Diff Popup** · `ui/explorer.rs`

`Pane::Explorer` and `Pane::Overlay`.

- Workspace/Turn-edits toggle, Turn prev/next, Git scope (`All`/`Uncommitted`/`Committed`), Tree/Diff, Unified/Split, Whitespace, Filter (`/` + status chips), Collapse/Expand all, Reset reviewed
- Tree dir/file click & right-click
- Diff file fold, Reviewed check, **Click code line to add review draft**, Minimap click/drag
- Diff Popup (`Esc`/Backdrop/`X`, `[`/`]`/`Alt+Up/Down`, `V` reviewed, `U`/`S` mode, `O` open file)

**Tasks, Disk, Processes, Subagents** · `ui/explorer/tasks.rs`, `ui/disk.rs`, `ui/explorer/processes.rs`, `ui/explorer/subagents.rs`

Tasks: `All`/`Open`/`Done`, Kanban button, agent headers, task expand + Copy (`Esc` collapse). Disk: Worktree & Scratch click-open/right-click Copy path/`N more`. Processes: search (`:port`), `All`/`Active`/`Ports`, Sort, `By agent`/`Tree`, Collapse/Expand, Open Resources, port forwards/pills, group/process click inspect + hover `×` confirm + right-click menus. Subagents: `← Main agent`, Archive finished, Paseo/roster rows

**Board, Sortie & Memory** · `ui/explorer/board.rs`, `board/content.rs`, `sortie.rs`, `memory.rs`

Includes Manager memory management.

Board: Posts/Members toggle, Owner Avatar Picker (Choose/Paste/New portrait/Reset/`Esc`), Member Open/Mention, Search, Workstream chips, Pinned strip (fold/jump/unpin/menu), Post cards (hover prefetch/Reply/Pin, click Thread, `Show more/less`, right-click menu, `Latest` pill), Thread detail (`← Posts`/`Esc`, Copy/Pin/Open), Reference/Attachment chips & thumbnails, Composer (Attach/Drop/Paste/Link picker/`Enter` post). Sortie: Plugin settings/AOT tree. Memory: Filter, Compress, `+` Add fact, Sort, Category, Edit/Delete confirm, Add/Edit form (`Cmd+Enter`/`Esc`)

**Computer Use (CUA)** · `ui/cua.rs`

Local/private streaming with full HID forwarding.

- Retry, Hand back, `This agent`/`Workspace default`, 2×2 target radio grid (Off/Auto/Local/Private), Take control, Use default, Start desktop
- Live Remote Desktop Canvas (zero-lag early hover/pointer/buttons/wheel/keyboard/IME/Copy/Cut forwarding)
- Setup fold (Copy command, Pull image, Recheck)
- Local control (Enable, Start/Stop confirm, Cursor overlay & motion)
- Private desktop (Isolation, Workspace share, Start/Stop/Reset confirms)
- Diagnostics fold (Copy binary/socket, Custom socket override Apply/Clear, Run diagnostics)

## 11. Terminals & Embedded Browser

**Terminal** · `ui/terminal.rs`

Ghostty VT in `Pane::Page`, splits and Quick Terminal.

- Tab rail select/close/rename/split
- Empty pane **New terminal**
- Canvas click focus, drag select (`Shift` forces selection), click clear or open hovered URL/file (`Shift+Click` external, `Cmd/Ctrl+Click` side explorer), hover link probe/underline/tooltip, program mouse forwarding (`Pointer::Program`), wheel scrollback/arrows/mouse, right-click menu (Link/File actions, Copy, Paste, Select All), full keyboard/IME/Copy/Cut/Paste encoding, Reconnecting pill **Clear**, Inline Find bar (`Enter`/`Shift+Enter`/`Esc`/Prev/Next/Close)

**Browser** · `ui/browser.rs`

Embedded Chromium/CDP.

- Tab rail select/close/split
- Back/Forward/Reload, URL field + `Enter` (`Cmd/Ctrl+L` focus), External browser, Empty/Blank **New tab** / **Open localhost:3000** / **Let agents use browser**
- Viewport pointer move/press/release/wheel & keyboard/text/paste forwarding
- JS alert/confirm/prompt/beforeunload dialogs
- Isolated Profile bar (Default profile, Paste sign-in code, multi-tab select/close)

## 12. Monitoring: Resources, Filesystem, Storage, Suggestions, Scratch, Stale, and Agent Data

**Resources** · `ui/processes.rs`, `ui/processes/details.rs`

System and agent metrics and QoS.

Refresh, CPU limit menu, Linux Disk I/O limit menu, Simple/Standard/Expert modes, `2 min`/`15 min` window, 8 Summary Tiles (hover scrub crosshair + click detail drawer), Sub-tabs (Running, Folders, Filesystem, Units, Scratch, Agent data, Suggestions, Auto-optimize), Filter (`:port`), Auto-optimize checkbox & status pill, Listening ports pills (Click/Right-click) & Port Forwarding form/rows, Resource footprint bar click filter, Process table sort headers, Tree fold click & long-press depth slider, Row fold/inspect/right-click priority menu (CPU/I/O nice)/Agent priority dropdown/Open workspace/End confirm, Details copy buttons, Folders disk-bar & rows, Auto-optimize log (toggle, Restore, filter)

**Filesystem & Storage** · `ui/fs_stats.rs`, `ui/storage.rs`

Includes SQLite maintenance.

- Kernel I/O refresh/hover/3 scrubbable graphs/Disks fold
- Mounted FS Copy mount & Btrfs details fold
- Git Worktrees Prune confirm, Origin bar/pills filter, Repos fold/slice/sort, Repo expand & Pack (`git gc`), Worktree Copy/Open. Storage drawer: Refresh/Close, Cache graph scrub, DB Copy path / Measure tables / Compact confirm / Directory & Largest folds, Slowest SQL sort & Copy SQL

**Suggestions, Scratch, Stale & Agent Data** · `ui/suggestions.rs`, `ui/scratch.rs`, `ui/stale.rs`, `ui/agent_data.rs`

- Suggestions click-jump / End confirm / Copy / Ask agent cleanup modal
- Scratch group fold / Open workspace / Open agent / Copy path
- Stale bulk Archive/Remove confirm / Show all / row open & remove
- Agent Data kind filter (`All`/`Sessions`/`Memories`/`Other`), group fold, Open agent, Copy path

## 13. Schedules, Better Paseo, Spydr/Hive, Arena & Agent Graph

**Schedules** · `ui/schedules.rs`

Cron and heartbeat schedules.

New schedule, Refresh, Create/Edit form (Task + Compress + Name, Workspace + Provider, Repeat segmented + cadence chips/days/time/cron, Time zone fold, Save/Cancel), Upcoming timeline click/hover pips, Current/Ended & filter, Row expand/logs + Open agent/Run now/Pause-Resume/Edit/Delete confirm, Expanded Copy prompt/Workspace link/Reload runs/Run open agent

**Better Paseo** · `ui/better_paseo.rs`

- Block Details right panel (`Esc`, `+`/`=`/`-`/`0` zoom, `W` wrap, `←`/`→` step, resize drag, Back/Prev/Next/Close, Formatted/Raw or Changes/Whole file, Copy, Quote, WorkCard filter/drill, Linked subagents)
- Kanban Board (`/` filter, `Space` details, `↑↓←→`/`HJKL`/`Home`/`End`, `Enter`, `S` stop, `U` read, `A` archive, Sort/Filter popup, Telemetry pills, Lane fold, Card select/double-click/inline Approve-Deny/hover actions, Right details drawer)
- Sidebar Tasks Card (Click board, Subagents toggle, Lane columns, Right-click menu)

**Hive** · `ui/hive.rs`, `web.rs`, `timeline.rs`, `replay.rs`, `task_menu.rs`

Multi-agent task graph, replay and configuration.

- Tab rail, Retry save, Run selector, Replay toggle, Activity toggle, Timeline toggle, Settings, New task, Status chips
- Canvas drag pan, wheel/pinch zoom, background deselect, node hover/click/double-click fold/right-click `task_menu`, Minimap click/drag, Hive/Tree toggle, `-`/`+`/`F`/`A` & Agents-at-once stepper, Canvas keys (`N`, `Enter`, `F`, `A`, `-`/`+`, Arrows), Action banner
- Replay Play/Pause/Step, Speed, Live, Scrub slider (`←`/`→`/`Home`/`End`)
- Timeline Gantt & Activity rows
- Task Details (Approve, Reject feedback, Retry, Pause/Resume, Fold, Delete/Stop confirm, Open chat, Copy result, Worker comparisons)
- New Run form (`Cmd+Enter`/Start)
- Hive Settings (Limits, Models, Presets)

**Agent Arena** · `ui/arena.rs`, `ui/arena/antics.rs`

Side-by-side duels.

Tab rail, Show/Hide visualizations, Theme dropdown, Mute sounds, Stop/New round/Replay victory, Lobby clickable props (Duck, Fighters, Versus, Pit Beasts, Judge, Lamp, Banners, Crowd), Setup (Workspace, Prompt + send shortcut/disc, Judge/A/B model pickers, 4 Presets), Active/Finished round (Open chat, error select, Show all/less)

**Agent Graph** · `ui/agent_graph.rs`, `ui/agent_graph/views.rs`

Classic 3D/2D: Primary drag orbit (3D)/pan (2D), Shift/Right/Middle drag pan, Wheel/pinch zoom, Keys (`Space` replay, `F` fit, `2`/`3`, Arrows), Planet hover/click/double-click, Project label click, Sky deselect, Top controls (5 Graph modes, Project atlas, Legend, Filter project, Archived, Fit, 3D/2D), History timeline (Play/Pause, scrub histogram, Go live), Right Detail Card (Close, Open chat, Connections). Paged Roster modes (Guild/Platinum/Sortie/Hive): Prev/Next page, Filter, Archived, Mode menu, Tile hover/click/double-click, Go to parent, Open agent, Keyboard grid nav

## 14. Statistics, Workspace Map, Sweep, Session Import, Bug Reports, Visual Ask & MicroVM

**Statistics** · `ui/statistics.rs`

Usage, tokens, cost and code metrics.

Range & Metric segmented controls, Filter chips & Clear all, KPI tooltips, Stacked bar chart hover/click day filter, Favorites hover/click filter, Heatmap hover/click day filter, Breakdown dimension tabs/row filter/Open agent/Show all, Update prices

**Workspace Map & Sweep** · `ui/workspace_map.rs`, `ui/sweep.rs`

Map: auto-focused search (`Enter` opens first match), tile hover/focus/click. Sweep: Undo (`Z`), Filter chips (`All`/`Clean`/`Has changes`/`No agents`), Keep 90d (`K`), Snooze 1w (`S`), Archive (`A`), Open (`O`), Skip (`N`/`→`), Prev (`←`), Up Next queue jump

**Session Import & Bug Reports** · `ui/session_import.rs`, `ui/bug_reports.rs`

External CLI sessions and automated crash triage/PR filing.

Import: Refresh, Search, Scope, Provider chips, Temp folders checkbox, Open settings, Row tick/Import/Open, Show older, Keys (`↑↓`/`Space`/`Enter`), Batch bar (Clear/Import/Stop/Dismiss). Bug Reports: Report form (attachments, description, `Cmd+Enter`/Start), Checks/Chart/Cases, Case detail (triage/edit/file/fix/PR/diff/log/copy/link PR/delete confirms), Global Crash & Stop modals, Bug Report settings

**Visual Ask** · `ui/visual_ask/*`

- Playground (Reset, 7 interactive canvas/board widgets in tabs, Copy JSON)
- Live Modal (`Esc`/Submit/Cancel)
- **Annotator** (Freehand/Arrow/Box/Pin, colors, Undo/Clear, keys, pin notes)
- **Nudger** (canvas resize/padding/radius handles, sliders, swatches)
- **2D Tradeoff Pad** (drag/keys/snap anchors)
- **A/B Picker** (Swipe/Side-by-side/Variants, zoom, stars, Annotator handoff, feedback)
- **Sketchpad** (Add/Move/Connect/Sticky/Cross-Out/Undo/keys)
- **Priority Board** (drag/key/toolbar reorder across columns)
- **Motion Curve** (P1/P2 bezier handles, Play/Pause/Scrub, Duration, Presets)

**MicroVM** · `ui/microvm.rs`

Sandboxed smolvm jobs.

Entrance button, Panel (Back, One-shot/Persistent, Check/Create/Suspend/Resume/Start/Destroy confirm, Task prompt + Run, Copy output, Size sliders), Settings (Recheck, Install confirm, Session/Workspace/Network controls, Sliders, Command/Image, Run test, Check updates, Guide links)

## 15. Ambient Modes: Vibe Mode and Stroll

**Vibe Mode** · `ui/vibe.rs`, `vibe/menu.rs`, `vibe/panel.rs`, `vibe/panel/dump.rs`

- Fullscreen keys (`Cmd+Shift+J`, `Cmd+Shift+H`, `Ctrl+Tab`/`[`/`]`, `Esc` cascade, `Space` tap/hold talk, `Enter` finish/approve, `Y`/`N`, `V`/`S`/`T`/`P`/`H`/`M`/`↑`/`↓`/`/`/`PgUp`/`PgDn`/`J`/`-`), 12 spoken voice commands
- Top HUD (YOLO, prev/next, Potato, Sound style menu, layout, mood, music, hands-free, type, minimize + context menu, leave)
- Record stage (pointer lens, groove click, mic disc, bank `<`/`>`)
- Potato panel (bank, lamp tooltips, agent rows/paddles, 4 rockers, mic, CRT Hold/Live click)
- Stream timeline
- Permission/Asking/Typing overlays
- Minimized Dock Orb (Click restore, Right-click/`Shift+F10` full menu)

**Stroll** · `ui/stroll.rs`

Promenade easter egg and live agent switcher.

Keys (`Esc`, `←`/`→` time, `T` presets, `R` live, `F` fireworks), Wheel time scrub, Pointer parallax/cat gaze, Sun/Moon orb drag, Agent walkers click-open, 6 interactive props (balloon, sloop, ice cream cart, cat, guitarist, dog), Background clicks (water ripple/dolphins, night meteor, promenade pigeons)

## 16. Settings (23 Sections), Setup Wizard, Accounts, Plugins, Skills, YOLO & Shared Widgets

**Settings Shell & 23 Sections** · `ui/settings.rs`, `ui/settings/*`, `ui/daemon_settings/*`, `ui/voice_settings.rs`, `ui/plugin_settings/*`, `ui/mcp_settings.rs`

Desktop and daemon settings in `Pane::Page`.

Header (`Setup wizard`, `Feature tour`, `Ctrl+F` search with `↑↓`/`Enter`/`Esc`/pagination, `Settings level` segmented), Left Nav (5 collapsible groups, 23 sections, narrow select), Level-hint jump buttons

- **Appearance** (theme grid, Auto light/dark menus, density, terminal theme, Zen, titlebar)
- **Animations** (Motion + Arena + 7 effect toggles + Home anim)
- **Typography** (4 specimen tiles + 4 sliders, code font, width, bubble %, split gap)
- **Sidebar** (sort, names, trailing, sections, tools and categories, list details, reset confirm)
- **Keybindings** (filter, Reset all, per-action live 1/2-stroke recorder + reset)
- **Chat** (default agent and model, send keys, spellcheck, links, conversation display)
- **Timeline & tasks** (Better Paseo)
- **Voice** (mic test, Space delay, mute, context bias + custom vocab pills, local/OpenAI dictation & voice mode + model catalog download/delete)
- **Notifications**
- **Agents** (profiles CRUD/reorder, shell, lifecycle, hooks confirm, prompts, tools, sandbox, per-provider settings)
- **Manager** (name, instant commands, request log)
- **Budgets**
- **Skills**
- **Git**
- **Bug Reports**
- **Plugins** (search, 5 filter chips, virtualized rows, install/remove confirms, screenshot lightbox, UI mode, reload/logs, build from source)
- **MCP** (server list, status, tools inspection, add/edit/remove MCP server configuration)
- **Connection** (URL/password, QR pairing, clipboard sync, LAN discovery/PIN, saved remotes)
- **Local Daemon** (self-install, lifecycle confirms, runtime switch confirm, config/limits sliders, logs, migration check, rollback confirm)
- **Doctor**
- **Performance** (VSync, Max FPS + custom slider, Frame timing HUD, Adaptive prefetch toggle & learned model reset)
- **Experimental** (4 toggles with risks, microVM options, 2 daemon plugins, Turn all off confirm)
- **Updates** (auto-update, hexu-ui/daemon install/reload)

**Setup Wizard & Feature Tour** · `ui/setup.rs`, `ui/setup/*`

- `Enter` primary, `Back`, `Skip`, `Leave`, Tour `Done`/`Full wizard`/`Close`/`Esc`
- 9 steps in order · Start (level), Features (4 presets + keys `1-4`), Daemon (local/remote/switch), Tools (install CLI or Reuse/Sign-in/Skip), Layout, Messages, Dictation (auto-pick/download/advanced), Sessions, Review (per-step Edit + Finish)
- Optional Explore Tour (7 cards + keys `1-7` + theme grid + tool launchers)

**Accounts & Subscriptions** · `ui/plugins/dashboard.rs`, `ui/accounts.rs`, `ui/accounts/editor.rs`

Multi-provider routing, quotas and credentials.

- Dashboard header (Add account menu, Refresh, Preferences/Backups/Activity, Display filter/sort/layout/Hide CLI, Planning toggle)
- Provider group headers
- Account cards/rows (Default/Next/Clear limit/Enable/Refresh/Browser profile + `More actions` menu + Details/meters)
- Modal editors (Sign-in OAuth/device/code, Rename, Remove confirm, Redeem, Reset browser, Add, API/Azure/Bedrock/Vertex, Import/Homes/Migrate/Sessions/HideCli/Fork, Proxy/Priority/Ceiling/Fast/Plan, Preferences, Backups/Activity/Preview/Family/Order/Details)

**Plugin Screens, Skills & YOLO** · `ui/plugins.rs`, `ui/skills.rs`, `ui/skills/usage.rs`, `ui/yolo.rs`

- Better Paseo List Board (filter, 4 folds, workspace/agent hover actions)
- Aliases (Compress, form, search, fold/copy/edit/delete)
- Cleanup (Rescan, stuck purge, subprocess end, stale)
- AOT Plugin screen switcher & dynamic UI tree
- Skills (Check updates, Rescan, 4 tabs: Library/Updates/Hygiene/Usage, master-detail & narrow accordions, Open/Copy/Update/Unlink/Consolidate confirms, Usage time range & recent reads jump)
- YOLO (Disable plugin, Enable/Disable, Extend 15m/Keep on, Waiting Approve/Deny, Audit filter/clear/jump)

**Shared Widget Primitives** · `ui/widgets.rs`, `ui/theme_rows.rs`, `ui/settings.rs`

Shared across views.

`nav_category`, `fold_row`, `IconButton`, `tool_chip`, `TextButton`/`busy_button`, `confirm_removal` (`clicked_alone`), `confirm_dialog`/`dialog_with_actions`, `checkbox`, `radio_row`, `toggle_switch`, `segmented_control`, `text_field`/`put_line_edit` (with Cut/Copy/Paste/Delete/Select-All/Undo context menu), `growing_field`/`message_editor`, `search_field`, `select`/`menu_row`/`submenu_row`/`menu_filter`/`model_menu`/`thinking_menu`/`theme_menu`, `stepper`, `slider`/`slider_row`, `copy_button`/`command_box`, `ScrollKey`/`scroll_with_key`/`page`, tooltips
