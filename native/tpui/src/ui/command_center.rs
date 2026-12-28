use crate::client::UiCommand;
use crate::motion::Pill;
use crate::clipboard::write_clipboard_text;
use crate::config::{ContentWidthPreset, DensityPreset, SidebarSort};
use crate::diff_cache::with_explorer_state;
use crate::icons::{FileIcon, Icon};
use crate::session::kept_scroll;
use crate::state::{ActiveView, AppState, CommandScope, ExplorerTab, model_name, relative_time};
use crate::theme::{Palette, ThemeKind, ui_font, ui_mono, ui_row};
use crate::ui::explorer;
use crate::ui::tabs;
use crate::ui::widgets::{
    Tone, cached_no_wrap_galley, dialog_backdrop, hairline, hover_fill, key_cap, key_cap_label,
    neutral_fill, paint_file_icon, paint_hover, paint_icon, paint_status_indicator, paint_truncated_text,
    put_line_edit, row_galley_top, selected_fill, truncated_galley,
};
use egui::emath::GuiRounding as _;
use egui::{
    Color32, CornerRadius, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, TextFormat, Ui,
    Vec2, text::LayoutJob, text::TextWrapping,
};
use fastframe_fonts::Weight;
use std::collections::HashSet;

const PANEL_WIDTH: f32 = 660.0;
/// Rows that Page Up and Page Down move by.
const PAGE: usize = 8;
const PANEL_MAX_HEIGHT: f32 = 540.0;
const SEARCH_HEIGHT: f32 = 44.0;
const SCOPE_BAR_HEIGHT: f32 = 30.0;
const FOOTER_HEIGHT: f32 = 32.0;
const LIST_PAD: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    NewWorkspace,
    NewAgentInWorkspace,
    AddProject,
    StopAgent,
    TogglePinWorkspace,
    CloseTab,
    CloseOtherTabs,
    ReopenClosedTabs,
    NewTabGroup,
    RemoveTabFromGroup,
    SplitHorizontal,
    SplitVertical,
    CloseSplitPane,
    UnsplitAll,
    NextSplitPane,
    PrevSplitPane,
    ToggleBroadcastAll,
    BroadcastSplitPanes,
    ClearBroadcast,
    CopyWorkspacePath,
    ArchiveAgent,
    ArchiveWorkspace,
    Open(Page),
    ExplorerTab(ExplorerTab),
    NextTab,
    PrevTab,
    FocusComposer,
    ToggleDictation,
    ToggleSidebar,
    ToggleExplorer,
    Find,
    AnswerRequest { allow: bool },
    ToggleFocus,
    ToggleOverview,
    CycleTheme,
    Density(DensityPreset),
    ContentWidth(ContentWidthPreset),
    SidebarSort(SidebarSort),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Refresh,
    Settings,
    ToggleHud,
    Stroll,
    ToggleVibeMode,
    ToggleYoloMode,
    Restart,
}

/// A screen of its own that the palette can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Tasks,
    Schedules,
    AgentGraph,
    Processes,
    Subscriptions,
    Aliases,
    Cleanup,
    Yolo,
}

impl Page {
    const fn view(self) -> ActiveView {
        match self {
            Self::Tasks => ActiveView::BetterPaseoTasks,
            Self::Schedules => ActiveView::Schedules,
            Self::AgentGraph => ActiveView::AgentGraph,
            Self::Processes => ActiveView::Processes,
            Self::Subscriptions => ActiveView::Subscriptions,
            Self::Aliases => ActiveView::Aliases,
            Self::Cleanup => ActiveView::Cleanup,
            Self::Yolo => ActiveView::Yolo,
        }
    }

    /// Whether the sidebar lists it too.
    fn is_available(self, state: &AppState) -> bool {
        match self {
            Self::Tasks => state.use_builtin_better_paseo(),
            Self::Schedules | Self::AgentGraph => true,
            Self::Processes => state.sees_processes(),
            Self::Subscriptions => {
                state.use_builtin_subscriptions() && state.has_plugin("paseo-subscriptions")
            }
            Self::Aliases => state.use_builtin_aliases() && state.has_plugin("paseo-alias"),
            Self::Cleanup => state.use_builtin_cleanup() && state.has_plugin("paseo-cleanup"),
            Self::Yolo => state.config.builtin_plugin_uis.use_yolo(),
        }
    }
}

impl Command {
    const ALL: [Self; 60] = [
        Self::NewWorkspace,
        Self::NewAgentInWorkspace,
        Self::AddProject,
        Self::StopAgent,
        Self::TogglePinWorkspace,
        Self::CloseTab,
        Self::CloseOtherTabs,
        Self::ReopenClosedTabs,
        Self::NewTabGroup,
        Self::RemoveTabFromGroup,
        Self::SplitHorizontal,
        Self::SplitVertical,
        Self::CloseSplitPane,
        Self::UnsplitAll,
        Self::NextSplitPane,
        Self::PrevSplitPane,
        Self::ToggleBroadcastAll,
        Self::BroadcastSplitPanes,
        Self::ClearBroadcast,
        Self::CopyWorkspacePath,
        Self::ArchiveAgent,
        Self::ArchiveWorkspace,
        Self::Open(Page::Tasks),
        Self::Open(Page::Schedules),
        Self::Open(Page::AgentGraph),
        Self::Open(Page::Processes),
        Self::Open(Page::Subscriptions),
        Self::Open(Page::Aliases),
        Self::Open(Page::Cleanup),
        Self::Open(Page::Yolo),
        Self::ExplorerTab(ExplorerTab::Files),
        Self::ExplorerTab(ExplorerTab::Changes),
        Self::ExplorerTab(ExplorerTab::Terminals),
        Self::ExplorerTab(ExplorerTab::Browser),
        Self::NextTab,
        Self::PrevTab,
        Self::FocusComposer,
        Self::ToggleDictation,
        Self::ToggleSidebar,
        Self::ToggleExplorer,
        Self::Find,
        Self::ToggleFocus,
        Self::ToggleOverview,
        Self::CycleTheme,
        Self::Density(DensityPreset::Compact),
        Self::Density(DensityPreset::Default),
        Self::Density(DensityPreset::Comfortable),
        Self::ContentWidth(ContentWidthPreset::Narrow),
        Self::ContentWidth(ContentWidthPreset::Default),
        Self::ContentWidth(ContentWidthPreset::Wide),
        Self::ContentWidth(ContentWidthPreset::Full),
        Self::SidebarSort(SidebarSort::StatusPriority),
        Self::SidebarSort(SidebarSort::UpdatedAt),
        Self::SidebarSort(SidebarSort::CreatedAt),
        Self::SidebarSort(SidebarSort::AlphabeticalAsc),
        Self::SidebarSort(SidebarSort::AlphabeticalDesc),
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomReset,
        Self::Refresh,
    ];

    /// Secondary system commands appended after primary commands.
    const SYSTEM: [Self; 6] = [
        Self::Settings,
        Self::ToggleHud,
        Self::Stroll,
        Self::ToggleVibeMode,
        Self::ToggleYoloMode,
        Self::Restart,
    ];

    fn all_commands() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().chain(Self::SYSTEM)
    }

    /// Whether the command has to be chosen twice. One Enter too many should not archive work.
    const fn asks_first(self) -> bool {
        matches!(self, Self::ArchiveAgent | Self::ArchiveWorkspace)
    }

    fn is_available(self, state: &AppState) -> bool {
        match self {
            Self::Open(page) => page.is_available(state),
            Self::ToggleYoloMode => state.config.builtin_plugin_uis.use_yolo(),
            Self::NewAgentInWorkspace | Self::TogglePinWorkspace | Self::ArchiveWorkspace => {
                state.selected_workspace_id.is_some()
            }
            Self::StopAgent => state
                .selected_agent_id
                .as_ref()
                .and_then(|id| state.agents.get(id))
                .is_some_and(|a| a.snapshot.is_running()),
            Self::CloseTab | Self::ArchiveAgent | Self::NewTabGroup => {
                state.selected_agent_id.is_some()
            }
            Self::RemoveTabFromGroup => state
                .selected_agent_id
                .as_deref()
                .is_some_and(|id| state.tab_groups.group_of(id).is_some()),
            Self::SplitHorizontal | Self::SplitVertical => state.selected_agent_id.is_some(),
            Self::CloseSplitPane
            | Self::UnsplitAll
            | Self::NextSplitPane
            | Self::PrevSplitPane
            | Self::BroadcastSplitPanes => state.is_split(),
            Self::ToggleBroadcastAll => !state.visual_workspace_tabs().is_empty(),
            Self::ClearBroadcast => state.broadcast.active,
            Self::AnswerRequest { .. } => state.waits_for_approval(),
            Self::CloseOtherTabs | Self::NextTab | Self::PrevTab => {
                state.selected_agent_id.is_some() && state.workspace_tabs().len() > 1
            }
            Self::ReopenClosedTabs => {
                state.selected_workspace_id.is_some() && !state.closed_tabs.is_empty()
            }
            Self::CopyWorkspacePath => state.selected_directory().is_some(),
            Self::ToggleOverview => {
                state.active_view == ActiveView::Conversation && state.selected_agent_id.is_some()
            }
            _ => true,
        }
    }

    fn label_for(self, state: &AppState) -> &'static str {
        match self {
            Self::TogglePinWorkspace => {
                if state
                    .selected_workspace_id
                    .as_deref()
                    .is_some_and(|id| state.workspace_is_pinned(id))
                {
                    "Unpin current workspace"
                } else {
                    "Pin current workspace"
                }
            }
            _ => self.label(),
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::NewWorkspace => "New workspace",
            Self::NewAgentInWorkspace => "New agent in workspace",
            Self::AddProject => "Add project",
            Self::StopAgent => "Stop running agent",
            Self::TogglePinWorkspace => "Pin current workspace",
            Self::CloseTab => "Close current tab",
            Self::CloseOtherTabs => "Close other tabs",
            Self::ReopenClosedTabs => "Reopen closed tabs",
            Self::NewTabGroup => "Add current tab to new group",
            Self::RemoveTabFromGroup => "Remove current tab from group",
            Self::SplitHorizontal => "Split pane horizontally (side-by-side)",
            Self::SplitVertical => "Split pane vertically (stacked)",
            Self::CloseSplitPane => "Close current split pane",
            Self::UnsplitAll => "Unsplit (exit split view)",
            Self::NextSplitPane => "Focus next split pane",
            Self::PrevSplitPane => "Focus previous split pane",
            Self::ToggleBroadcastAll => "Toggle multi-send to all tabs",
            Self::BroadcastSplitPanes => "Multi-send to all split panes",
            Self::ClearBroadcast => "Clear multi-send targets",
            Self::CopyWorkspacePath => "Copy workspace path",
            Self::ArchiveAgent => "Archive current agent",
            Self::ArchiveWorkspace => "Archive current workspace",
            Self::Open(Page::Tasks) => "Tasks",
            Self::Open(Page::Schedules) => "Schedules",
            Self::Open(Page::AgentGraph) => "Agent graph",
            Self::Open(Page::Processes) => "Resources",
            Self::Open(Page::Subscriptions) => "Subscriptions",
            Self::Open(Page::Aliases) => "Aliases",
            Self::Open(Page::Cleanup) => "Cleanup",
            Self::Open(Page::Yolo) => "YOLO mode",
            Self::ExplorerTab(ExplorerTab::Files) => "Explorer: files",
            Self::ExplorerTab(ExplorerTab::Changes) => "Explorer: git changes",
            Self::ExplorerTab(ExplorerTab::Terminals) => "Explorer: terminals",
            Self::ExplorerTab(ExplorerTab::Browser) => "Explorer: browser",
            Self::NextTab => "Next tab",
            Self::PrevTab => "Previous tab",
            Self::FocusComposer => "Focus message box",
            Self::ToggleDictation => "Start/stop dictation",
            Self::ToggleSidebar => "Toggle sidebar",
            Self::ToggleExplorer => "Toggle explorer",
            Self::Find => "Find in conversation",
            Self::AnswerRequest { allow: true } => "Allow the waiting request",
            Self::AnswerRequest { allow: false } => "Deny the waiting request",
            Self::ToggleFocus => "Toggle focus mode",
            Self::ToggleOverview => "Toggle conversation overview",
            Self::CycleTheme => "Cycle theme",
            Self::Density(DensityPreset::Compact) => "Layout density: compact",
            Self::Density(DensityPreset::Default) => "Layout density: default",
            Self::Density(DensityPreset::Comfortable) => "Layout density: comfortable",
            Self::ContentWidth(ContentWidthPreset::Narrow) => "Content width: focus (680 px)",
            Self::ContentWidth(ContentWidthPreset::Default) => "Content width: default (820 px)",
            Self::ContentWidth(ContentWidthPreset::Wide) => "Content width: wide (1200 px)",
            Self::ContentWidth(ContentWidthPreset::Full) => "Content width: full (100%)",
            Self::SidebarSort(SidebarSort::StatusPriority) => "Sort workspaces: status",
            Self::SidebarSort(SidebarSort::UpdatedAt) => "Sort workspaces: recent",
            Self::SidebarSort(SidebarSort::CreatedAt) => "Sort workspaces: created",
            Self::SidebarSort(SidebarSort::AlphabeticalAsc) => "Sort workspaces: A to Z",
            Self::SidebarSort(SidebarSort::AlphabeticalDesc) => "Sort workspaces: Z to A",
            Self::ZoomIn => "Zoom in",
            Self::ZoomOut => "Zoom out",
            Self::ZoomReset => "Reset zoom",
            Self::Refresh => "Refresh",
            Self::Settings => "Settings",
            Self::ToggleHud => "Toggle frame timing",
            Self::Stroll => "Go for a paseo",
            Self::ToggleVibeMode => "Vibe mode",
            Self::ToggleYoloMode => "Toggle YOLO mode",
            Self::Restart => "Restart Paseo",
        }
    }

    const fn keywords(self) -> &'static str {
        match self {
            Self::NewWorkspace => "create start session chat",
            Self::NewAgentInWorkspace => "tab spawn chat",
            Self::AddProject => "repo repository clone folder directory",
            Self::StopAgent => "cancel interrupt abort halt kill",
            Self::TogglePinWorkspace => "star favorite bookmark",
            Self::CloseTab => "dismiss hide",
            Self::CloseOtherTabs => "clean tabs",
            Self::ReopenClosedTabs => "restore undo tab",
            Self::NewTabGroup => "tab group organize color folder chip",
            Self::RemoveTabFromGroup => "ungroup tab remove",
            Self::SplitHorizontal => "split pane columns right left side by side tab",
            Self::SplitVertical => "split pane rows down top bottom stacked tab",
            Self::CloseSplitPane => "pane unsplit close",
            Self::UnsplitAll => "unsplit exit single pane maximize close split",
            Self::NextSplitPane => "pane switch cycle focus split",
            Self::PrevSplitPane => "pane switch cycle focus split",
            Self::ToggleBroadcastAll => "broadcast multi send multiple tabs message all",
            Self::BroadcastSplitPanes => "broadcast multi send split panes message",
            Self::ClearBroadcast => "broadcast multi send stop single tab",
            Self::CopyWorkspacePath => "clipboard cwd folder directory",
            Self::ArchiveAgent => "delete remove hide",
            Self::ArchiveWorkspace => "delete remove hide",
            Self::Open(Page::Tasks) => "kanban board todo issues",
            Self::Open(Page::Schedules) => "cron timer automation",
            Self::Open(Page::AgentGraph) => "galaxy network 3d 2d history messages replay",
            Self::Open(Page::Processes) => "cpu memory monitor system",
            Self::Open(Page::Subscriptions) => "accounts billing quota usage",
            Self::Open(Page::Aliases) => "slash shortcuts prompts macros",
            Self::Open(Page::Cleanup) => "stuck prune sweep",
            Self::Open(Page::Yolo) => "auto approve permissions",
            Self::ExplorerTab(ExplorerTab::Files) => "tree browse code",
            Self::ExplorerTab(ExplorerTab::Changes) => "diff status staged unstaged",
            Self::ExplorerTab(ExplorerTab::Terminals) => "shell console bash",
            Self::ExplorerTab(ExplorerTab::Browser) => "web browser tab preview url page",
            Self::NextTab => "switch forward",
            Self::PrevTab => "switch back",
            Self::FocusComposer => "input prompt chat type",
            Self::ToggleDictation => "voice speech mic microphone transcribe record talk dictate",
            Self::ToggleSidebar => "left panel navigation hide show",
            Self::ToggleExplorer => "right panel files diff hide show",
            Self::Find => "search text match history",
            Self::AnswerRequest { allow: true } => "approve accept permission yes",
            Self::AnswerRequest { allow: false } => "reject refuse permission no",
            Self::ToggleFocus => "zen distraction free fullscreen",
            Self::ToggleOverview => "outline summary toc",
            Self::CycleTheme => "appearance colors dark light next",
            Self::Density(_) => "spacing padding row height",
            Self::ContentWidth(_) => "column reading narrow wide",
            Self::SidebarSort(_) => "order alphabetical name",
            Self::ZoomIn => "scale larger bigger font",
            Self::ZoomOut => "scale smaller font",
            Self::ZoomReset => "scale 100% default",
            Self::Refresh => "reload sync daemon reconnect",
            Self::Settings => "preferences config options",
            Self::ToggleHud => "fps performance benchmark stats overlay",
            Self::Stroll => "walk promenade easter egg animation",
            Self::ToggleVibeMode => "vibe fullscreen voice music record sound ambient yolo hands free",
            Self::ToggleYoloMode => "yolo auto approve permissions allow all",
            Self::Restart => "reload update relaunch",
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::NewWorkspace => Icon::SquarePen,
            Self::NewAgentInWorkspace => Icon::Plus,
            Self::AddProject => Icon::FolderPlus,
            Self::StopAgent => Icon::CircleStop,
            Self::TogglePinWorkspace => Icon::Pin,
            Self::CloseTab | Self::CloseOtherTabs | Self::CloseSplitPane | Self::ClearBroadcast => {
                Icon::X
            }
            Self::ReopenClosedTabs => Icon::RotateCcw,
            Self::NewTabGroup => Icon::Blocks,
            Self::RemoveTabFromGroup => Icon::Unlink,
            Self::SplitHorizontal => Icon::Columns2,
            Self::SplitVertical => Icon::Rows2,
            Self::UnsplitAll => Icon::SquareMinus,
            Self::NextSplitPane => Icon::ArrowRight,
            Self::PrevSplitPane => Icon::ArrowLeft,
            Self::ToggleBroadcastAll | Self::BroadcastSplitPanes => Icon::Users,
            Self::CopyWorkspacePath => Icon::Copy,
            Self::ArchiveAgent | Self::ArchiveWorkspace => Icon::Archive,
            Self::Open(Page::Tasks) => Icon::SquareKanban,
            Self::Open(Page::Schedules) => Icon::Clock,
            Self::Open(Page::AgentGraph) => Icon::Waypoints,
            Self::Open(Page::Processes) => Icon::Cpu,
            Self::Open(Page::Subscriptions) => Icon::Gauge,
            Self::Open(Page::Aliases) => Icon::SquareSlash,
            Self::Open(Page::Cleanup) => Icon::BrushCleaning,
            Self::Open(Page::Yolo) => Icon::Zap,
            Self::ExplorerTab(ExplorerTab::Files) => Icon::FolderOpen,
            Self::ExplorerTab(ExplorerTab::Changes) => Icon::FileDiff,
            Self::ExplorerTab(ExplorerTab::Terminals) => Icon::SquareTerminal,
            Self::ExplorerTab(ExplorerTab::Browser) => Icon::Globe,
            Self::NextTab => Icon::ArrowRight,
            Self::PrevTab => Icon::ArrowLeft,
            Self::FocusComposer => Icon::MessageSquare,
            Self::ToggleDictation => Icon::MicVocal,
            Self::ToggleSidebar => Icon::PanelLeft,
            Self::ToggleExplorer => Icon::PanelRight,
            Self::Find => Icon::Search,
            Self::AnswerRequest { allow: true } => Icon::ShieldCheck,
            Self::AnswerRequest { allow: false } => Icon::CircleX,
            Self::ToggleFocus => Icon::Maximize2,
            Self::ToggleOverview => Icon::Summary,
            Self::CycleTheme => Icon::Palette,
            Self::Density(_) => Icon::ListChevronsDownUp,
            Self::ContentWidth(_) => Icon::TextWrap,
            Self::SidebarSort(_) => Icon::ListFilter,
            Self::ZoomIn | Self::ZoomOut | Self::ZoomReset => Icon::Type,
            Self::Refresh => Icon::RefreshCw,
            Self::Settings => Icon::Settings,
            Self::ToggleHud => Icon::Gauge,
            Self::Stroll => Icon::Bot,
            Self::ToggleVibeMode => Icon::Disc3,
            Self::ToggleYoloMode => Icon::Zap,
            Self::Restart => Icon::CircleArrowUp,
        }
    }

    fn shortcut(self, state: &AppState) -> &'static str {
        match self {
            Self::NewWorkspace => "Ctrl+N",
            Self::NewAgentInWorkspace => "Ctrl+T",
            Self::CloseTab => "Ctrl+W",
            Self::CloseSplitPane => "Ctrl+Shift+W",
            Self::UnsplitAll => "Ctrl+Alt+\\",
            Self::SplitHorizontal => "Ctrl+\\",
            Self::SplitVertical => "Ctrl+Shift+\\",
            Self::NextSplitPane => "Ctrl+]",
            Self::PrevSplitPane => "Ctrl+[",
            Self::NewTabGroup => "Ctrl+Shift+G",
            Self::ToggleBroadcastAll => "Ctrl+Shift+M",
            Self::NextTab => "Ctrl+Tab",
            Self::PrevTab => "Ctrl+Shift+Tab",
            Self::FocusComposer => "Ctrl+L",
            Self::ToggleDictation => "Ctrl+D",
            Self::ToggleSidebar => "Ctrl+B",
            Self::ToggleExplorer => "Ctrl+E",
            Self::Find => "Ctrl+F",
            Self::AnswerRequest { allow: true } => "Alt+Enter",
            Self::AnswerRequest { allow: false } => "Alt+Shift+Backspace",
            Self::ToggleFocus => "Ctrl+Shift+F",
            Self::CycleTheme => "Ctrl+Alt+T",
            Self::Stroll => "Ctrl+Shift+P",
            Self::ToggleVibeMode => "Ctrl+Shift+J",
            Self::Open(Page::Tasks) if state.config.use_better_paseo_kanban() => "Ctrl+Shift+Y",
            _ => "",
        }
    }

    fn is_active(self, state: &AppState) -> bool {
        match self {
            Self::Density(d) => state.config.density == d,
            Self::ContentWidth(w) => state.config.content_width == w,
            Self::SidebarSort(s) => state.config.sidebar_sort == s,
            Self::ToggleFocus => state.focus_mode,
            Self::ToggleOverview => state.config.show_overview,
            Self::ToggleHud => state.frame_stats.show_hud,
            Self::ToggleDictation => {
                state.dictation.is_recording() || state.dictation.is_transcribing()
            }
            Self::ToggleVibeMode => state.vibe.active,
            Self::ToggleYoloMode => state.yolo_mode,
            Self::ToggleBroadcastAll => state.broadcast.active,
            Self::UnsplitAll => state.is_split(),
            _ => false,
        }
    }

    fn status_badge(self, state: &AppState) -> Option<(String, bool)> {
        match self {
            Self::Restart if state.update_ready => Some(("Update ready".into(), true)),
            Self::ToggleDictation if state.dictation.is_recording() => {
                Some(("Recording".into(), true))
            }
            Self::ToggleDictation if state.dictation.is_transcribing() => {
                Some(("Transcribing".into(), false))
            }
            Self::ToggleVibeMode if state.vibe.active => Some(("On".into(), true)),
            Self::ToggleYoloMode if state.yolo_mode => Some(("On".into(), true)),
            Self::ToggleBroadcastAll if state.broadcast.active => Some((
                format!("{} tabs", state.broadcast_valid_targets().len()),
                true,
            )),
            Self::ExplorerTab(ExplorerTab::Changes) if !state.explorer.diff_files.is_empty() => {
                Some((format!("{} changed", state.explorer.diff_files.len()), false))
            }
            Self::ExplorerTab(ExplorerTab::Browser) if !state.browser.tabs.is_empty() => {
                Some((format!("{} open", state.browser.tabs.len()), false))
            }
            Self::ToggleSidebar if state.show_left_sidebar && !state.focus_mode => {
                Some(("Shown".into(), false))
            }
            Self::ToggleExplorer if state.show_right_explorer && !state.focus_mode => {
                Some(("Shown".into(), false))
            }
            _ => None,
        }
    }

    /// Stable key used for the Recent section.
    fn recent_key(self) -> String {
        format!("cmd:{self:?}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    Workspace(String),
    Agent(String),
    DiffFile {
        path: String,
        status: String,
        additions: u32,
        deletions: u32,
    },
    ExplorerFile {
        name: String,
        path: String,
        is_dir: bool,
    },
    Command(Command),
    AotScreen {
        plugin_id: String,
        screen_id: String,
        title: String,
        icon: Icon,
    },
    AotCommand {
        plugin_id: String,
        command_id: String,
        title: String,
        icon: Icon,
    },
    Theme(ThemeKind),
    PluginTheme {
        id: String,
        name: String,
        palette: [Color32; 3],
        dark: bool,
    },
}

impl Item {
    fn label<'a>(&'a self, state: &'a AppState) -> &'a str {
        match self {
            Self::Workspace(id) => state
                .workspaces
                .get(id)
                .map_or("", |ws| ws.title_across_projects()),
            Self::Agent(id) => state
                .agents
                .get(id)
                .map_or("", |agent| agent.snapshot.display_title()),
            Self::DiffFile { path, .. } => path.rsplit('/').next().unwrap_or(path),
            Self::ExplorerFile { name, .. } => name,
            Self::Command(command) => command.label_for(state),
            Self::AotScreen { title, .. } | Self::AotCommand { title, .. } => title,
            Self::Theme(kind) => kind.name(),
            Self::PluginTheme { name, .. } => name,
        }
    }

    fn recent_key(&self) -> Option<String> {
        match self {
            Self::Workspace(id) => Some(format!("ws:{id}")),
            Self::Agent(id) => Some(format!("ag:{id}")),
            Self::Command(c) if !c.asks_first() => Some(c.recent_key()),
            Self::AotScreen {
                plugin_id,
                screen_id,
                ..
            } => Some(format!("aot:{plugin_id}:{screen_id}")),
            Self::Theme(k) => Some(format!("theme:{k:?}")),
            Self::PluginTheme { id, .. } => Some(format!("ptheme:{id}")),
            _ => None,
        }
    }

    fn footer_context(&self, state: &AppState) -> Option<String> {
        match self {
            Self::Workspace(id) => state.workspaces.get(id).map(|ws| {
                let dir = ws.directory();
                if dir.is_empty() {
                    ws.name_beside_title().to_owned()
                } else {
                    crate::state::home_relative(std::path::Path::new(dir))
                }
            }),
            Self::Agent(id) => state.agents.get(id).map(|entry| {
                let provider = crate::state::provider_name(&state.providers, &entry.snapshot.provider);
                match entry.snapshot.model.as_deref() {
                    Some(m) if !m.is_empty() => {
                        format!(
                            "{provider}, {}",
                            model_name(&state.providers, &entry.snapshot.provider, m)
                        )
                    }
                    _ => provider,
                }
            }),
            Self::DiffFile { path, .. } | Self::ExplorerFile { path, .. } => Some(path.clone()),
            Self::Theme(_) | Self::PluginTheme { .. } => {
                Some("Live preview, Esc reverts".to_owned())
            }
            Self::AotScreen { plugin_id, .. } | Self::AotCommand { plugin_id, .. } => {
                Some(format!("Plugin: {}", state.plugin_name(plugin_id)))
            }
            Self::Command(cmd) => match cmd {
                Command::CopyWorkspacePath => state
                    .selected_directory()
                    .map(|d| crate::state::home_relative(std::path::Path::new(d))),
                Command::ZoomIn | Command::ZoomOut | Command::ZoomReset => None,
                _ => None,
            },
        }
    }
}

/// One matched row, carrying its fuzzy score and matched character indices in the display label.
#[derive(Clone, Debug)]
struct ScoredItem {
    item: Item,
    score: i32,
    matches: Vec<usize>,
}

/// Parses an inline scope prefix (`>`, `@`, `/`, `#`, `:`) when no explicit scope pill is active.
fn parse_scope_and_query(explicit: CommandScope, raw: &str) -> (CommandScope, &str, bool) {
    let trimmed = raw.trim_start();
    if explicit == CommandScope::All
        && let Some(first) = trimmed.chars().next()
    {
        let inferred = match first {
            '>' => Some(CommandScope::Commands),
            '@' => Some(CommandScope::Workspaces),
            '/' => Some(CommandScope::Files),
            '#' | ':' => Some(CommandScope::Themes),
            _ => None,
        };
        if let Some(scope) = inferred {
            let rest = trimmed[first.len_utf8()..].trim();
            return (scope, rest, true);
        }
    }
    (explicit, raw.trim(), false)
}

/// Scores texts against one query. Reuses its buffers, as each frame scores everything in the list.
struct Matcher {
    query: Vec<char>,
    query_ascii: Option<Vec<u8>>,
    text: Vec<char>,
    lower: Vec<char>,
    secondary: String,
}

impl Matcher {
    fn new(query: &str) -> Self {
        let query_chars: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
        let query_ascii = query_chars
            .iter()
            .all(char::is_ascii)
            .then(|| query_chars.iter().map(|&c| c as u8).collect());
        Self {
            query: query_chars,
            query_ascii,
            text: Vec::new(),
            lower: Vec::new(),
            secondary: String::new(),
        }
    }

    /// Returns the score and the indices of the matched characters in `text`. Prefers exact
    /// matches, prefixes, contiguous substrings, and word-boundary hits.
    fn score(&mut self, text: &str) -> Option<(i32, Vec<usize>)> {
        let q_chars = &self.query;
        if q_chars.is_empty() {
            return Some((0, Vec::new()));
        }
        if text.is_ascii()
            && let Some(q_bytes) = self.query_ascii.as_deref()
        {
            return score_ascii(text.as_bytes(), q_bytes);
        }
        self.text.clear();
        self.text.extend(text.chars());
        self.lower.clear();
        self.lower.extend(self.text.iter().map(|c| {
            if c.is_ascii() {
                c.to_ascii_lowercase()
            } else {
                c.to_lowercase().next().unwrap_or(*c)
            }
        }));
        let (t_orig, t_lower) = (&self.text, &self.lower);

        if q_chars.len() > t_lower.len() {
            return None;
        }

        // Fast path: check contiguous substring first for best visual highlight & top ranking.
        if let Some(start) = find_contiguous(t_lower, q_chars) {
            let mut score = 260;
            if start == 0 && q_chars.len() == t_lower.len() {
                score += 900;
            } else if start == 0 {
                score += 420;
            } else if is_word_boundary(t_orig, start) {
                score += 180;
            }
            score -= (start as i32) * 3;
            score -= t_lower.len() as i32;
            let indices = (start..start + q_chars.len()).collect();
            return Some((score, indices));
        }

        // Subsequence greedy pass with lookahead preference for word boundaries.
        let mut indices = Vec::new();
        let mut ti = 0usize;
        let mut score: i32 = 0;
        let mut prev_match: Option<usize> = None;

        for &qc in q_chars {
            let mut chosen: Option<usize> = None;
            let mut scan = ti;
            while scan < t_lower.len() {
                if t_lower[scan] == qc {
                    if chosen.is_none() {
                        chosen = Some(scan);
                    }
                    // Prefer a boundary or consecutive hit when available near the first match.
                    let consecutive = prev_match.is_some_and(|p| p + 1 == scan);
                    if consecutive || is_word_boundary(t_orig, scan) {
                        chosen = Some(scan);
                        break;
                    }
                }
                scan += 1;
            }
            let pos = chosen?;
            if let Some(prev) = prev_match {
                if pos == prev + 1 {
                    score += 42;
                } else {
                    score -= ((pos - prev - 1) as i32) * 4;
                }
            } else {
                score -= (pos as i32) * 2;
            }
            if is_word_boundary(t_orig, pos) {
                score += 36;
            }
            indices.push(pos);
            prev_match = Some(pos);
            ti = pos + 1;
        }

        score -= t_lower.len() as i32;
        Some((score, indices))
    }

    /// Scores an item by its label, or else by the `secondary` text a search also finds it by.
    fn candidate(&mut self, label: &str, secondary: std::fmt::Arguments<'_>) -> Option<(i32, Vec<usize>)> {
        if self.query.is_empty() {
            return Some((0, Vec::new()));
        }
        if let Some((score, matches)) = self.score(label) {
            return Some((score + 120, matches));
        }
        let mut text = std::mem::take(&mut self.secondary);
        text.clear();
        let written = std::fmt::Write::write_fmt(&mut text, secondary);
        let found = if written.is_ok() && !text.is_empty() { self.score(&text) } else { None };
        self.secondary = text;
        found.map(|(score, _)| (score, Vec::new()))
    }
}

fn is_word_boundary_ascii(bytes: &[u8], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = bytes[idx - 1];
    let cur = bytes[idx];
    matches!(prev, b' ' | b'-' | b'_' | b'/' | b':' | b'.' | b'(' | b'[')
        || (prev.is_ascii_lowercase() && cur.is_ascii_uppercase())
}

/// Zero-copy ASCII fast path matching `Matcher::score` identically without `Vec<char>` copies.
fn score_ascii(bytes: &[u8], q_bytes: &[u8]) -> Option<(i32, Vec<usize>)> {
    if q_bytes.len() > bytes.len() {
        return None;
    }
    let first = q_bytes[0];
    let limit = bytes.len() - q_bytes.len();
    // Fast path: contiguous substring check.
    let mut start = None;
    let mut i = 0;
    while i <= limit {
        if bytes[i].to_ascii_lowercase() == first {
            let mut matched = true;
            for k in 1..q_bytes.len() {
                if bytes[i + k].to_ascii_lowercase() != q_bytes[k] {
                    matched = false;
                    break;
                }
            }
            if matched {
                start = Some(i);
                break;
            }
        }
        i += 1;
    }
    if let Some(start) = start {
        let mut score = 260;
        if start == 0 && q_bytes.len() == bytes.len() {
            score += 900;
        } else if start == 0 {
            score += 420;
        } else if is_word_boundary_ascii(bytes, start) {
            score += 180;
        }
        score -= (start as i32) * 3;
        score -= bytes.len() as i32;
        let indices = (start..start + q_bytes.len()).collect();
        return Some((score, indices));
    }

    // Subsequence greedy pass with lookahead preference for word boundaries.
    let mut indices = Vec::with_capacity(q_bytes.len());
    let mut ti = 0usize;
    let mut score: i32 = 0;
    let mut prev_match: Option<usize> = None;

    for &qc in q_bytes {
        let mut chosen: Option<usize> = None;
        let mut scan = ti;
        while scan < bytes.len() {
            if bytes[scan].to_ascii_lowercase() == qc {
                if chosen.is_none() {
                    chosen = Some(scan);
                }
                let consecutive = prev_match.is_some_and(|p| p + 1 == scan);
                if consecutive || is_word_boundary_ascii(bytes, scan) {
                    chosen = Some(scan);
                    break;
                }
            }
            scan += 1;
        }
        let pos = chosen?;
        if let Some(prev) = prev_match {
            if pos == prev + 1 {
                score += 42;
            } else {
                score -= ((pos - prev - 1) as i32) * 4;
            }
        } else {
            score -= (pos as i32) * 2;
        }
        if is_word_boundary_ascii(bytes, pos) {
            score += 36;
        }
        indices.push(pos);
        prev_match = Some(pos);
        ti = pos + 1;
    }

    score -= bytes.len() as i32;
    Some((score, indices))
}

fn find_contiguous(haystack: &[char], needle: &[char]) -> Option<usize> {
    let first = needle.first()?;
    haystack.windows(needle.len()).position(|part| part[0] == *first && part == needle)
}

fn is_word_boundary(chars: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = chars[idx - 1];
    let cur = chars[idx];
    matches!(prev, ' ' | '-' | '_' | '/' | ':' | '.' | '(' | '[')
        || (prev.is_lowercase() && cur.is_uppercase())
}

fn sort_scored(list: &mut [ScoredItem], query_non_empty: bool) {
    if query_non_empty {
        list.sort_by(|a, b| b.score.cmp(&a.score));
    }
}

/// Collects matching sections for `scope` and `query`.
fn matching_sections(
    state: &AppState,
    scope: CommandScope,
    query: &str,
) -> Vec<(&'static str, Vec<ScoredItem>)> {
    let query = query.trim();
    let has_query = !query.is_empty();
    let mut matcher = Matcher::new(query);

    let include_workspaces = matches!(scope, CommandScope::All | CommandScope::Workspaces);
    let include_commands = matches!(scope, CommandScope::All | CommandScope::Commands);
    let include_files =
        scope == CommandScope::Files || (scope == CommandScope::All && has_query);
    let include_themes = matches!(scope, CommandScope::All | CommandScope::Themes);

    // 1. Workspaces & Agents
    let mut workspaces: Vec<ScoredItem> = Vec::new();
    let mut agents: Vec<ScoredItem> = Vec::new();
    if include_workspaces {
        let searched = if has_query || scope == CommandScope::Workspaces {
            &state.sorted_agent_ids
        } else {
            &state.listed_agent_ids
        };
        // Workspaces already lead to every agent when browsing with no query.
        let browses = !has_query && scope == CommandScope::All && !state.workspaces.is_empty();
        for id in searched.iter().filter(|_| !browses) {
            let Some(entry) = state.agents.get(id) else {
                continue;
            };
            let title = entry.snapshot.display_title();
            let secondary = format_args!(
                "{} {} {}",
                entry.project_label,
                entry.snapshot.provider,
                entry.snapshot.model.as_deref().unwrap_or("")
            );
            if let Some((score, matches)) = matcher.candidate(title, secondary) {
                agents.push(ScoredItem {
                    item: Item::Agent(id.clone()),
                    score,
                    matches,
                });
            }
        }
        if state.workspaces.is_empty() {
            workspaces = std::mem::take(&mut agents);
        } else {
            // One row is enough for a workspace and its only agent when they share a title.
            let mut in_rows: HashSet<&str> = HashSet::new();
            for id in &state.sorted_workspace_ids {
                let Some(ws) = state.workspaces.get(id) else {
                    continue;
                };
                let title = ws.title_across_projects();
                let secondary = format_args!(
                    "{} {} {} {}",
                    ws.name_beside_title(),
                    ws.branch.as_deref().unwrap_or(""),
                    ws.project_display_name.as_deref().unwrap_or(""),
                    ws.directory()
                );
                if let Some((score, matches)) = matcher.candidate(title, secondary) {
                    workspaces.push(ScoredItem {
                        item: Item::Workspace(id.clone()),
                        score,
                        matches,
                    });
                    if !agents.is_empty() {
                        in_rows.extend(state.agent_in_row(ws, state.agents_in(id)));
                    }
                }
            }
            agents.retain(|s| !matches!(&s.item, Item::Agent(id) if in_rows.contains(id.as_str())));
        }
        sort_scored(&mut workspaces, has_query);
        sort_scored(&mut agents, has_query);
    }

    // 2. Files & Git Changes
    let mut diff_files: Vec<ScoredItem> = Vec::new();
    let mut files: Vec<ScoredItem> = Vec::new();
    if include_files {
        let mut seen_diff_paths = HashSet::new();
        for df in &state.explorer.diff_files {
            let name = df.path.rsplit('/').next().unwrap_or(&df.path);
            if let Some((score, matches)) = matcher.candidate(name, format_args!("{}", df.path)) {
                seen_diff_paths.insert(df.path.as_str());
                let status = if df.is_new {
                    "A"
                } else if df.is_deleted {
                    "D"
                } else {
                    df.status.as_deref().unwrap_or("M")
                };
                diff_files.push(ScoredItem {
                    item: Item::DiffFile {
                        path: df.path.clone(),
                        status: status.to_owned(),
                        additions: df.additions,
                        deletions: df.deletions,
                    },
                    score: score + 40,
                    matches,
                });
            }
        }
        for fe in &state.explorer.files {
            if seen_diff_paths.contains(fe.path.as_str()) {
                continue;
            }
            if let Some((score, matches)) = matcher.candidate(&fe.name, format_args!("{}", fe.path)) {
                files.push(ScoredItem {
                    item: Item::ExplorerFile {
                        name: fe.name.clone(),
                        path: fe.path.clone(),
                        is_dir: fe.kind == "directory",
                    },
                    score,
                    matches,
                });
            }
        }
        sort_scored(&mut diff_files, has_query);
        sort_scored(&mut files, has_query);
        if scope == CommandScope::All {
            diff_files.truncate(6);
            files.truncate(8);
        }
    }

    // 3. Commands & AOT Plugin Screens/Commands
    let mut commands: Vec<ScoredItem> = Vec::new();
    let mut aot_items: Vec<ScoredItem> = Vec::new();
    if include_commands {
        for cmd in Command::all_commands() {
            if !cmd.is_available(state) {
                continue;
            }
            let label = cmd.label_for(state);
            if let Some((score, matches)) = matcher.candidate(label, format_args!("{}", cmd.keywords())) {
                commands.push(ScoredItem {
                    item: Item::Command(cmd),
                    score,
                    matches,
                });
            }
        }
        sort_scored(&mut commands, has_query);

        if state.config.experimental_aot_plugins {
            for (pid, out) in state
                .aot_plugins
                .loaded_outputs()
                .filter(|(pid, _)| state.lists_compiled(pid))
            {
                let icon = out.nav_icon();
                let plugin_name = state.plugin_name(pid);
                for screen in &out.screens {
                    let title = if screen.title.is_empty() {
                        plugin_name.to_owned()
                    } else {
                        screen.title.clone()
                    };
                    if let Some((score, matches)) = matcher.candidate(&title, format_args!("{plugin_name}")) {
                        aot_items.push(ScoredItem {
                            item: Item::AotScreen {
                                plugin_id: pid.to_owned(),
                                screen_id: screen.id.clone(),
                                title,
                                icon,
                            },
                            score,
                            matches,
                        });
                    }
                }
                for cmd in out.commands.iter().filter(|cmd| !cmd.is_slash()) {
                    let title = if cmd.title.is_empty() {
                        cmd.id.clone()
                    } else {
                        cmd.title.clone()
                    };
                    let secondary = format_args!("{plugin_name} {}", cmd.id);
                    if let Some((score, matches)) = matcher.candidate(&title, secondary) {
                        aot_items.push(ScoredItem {
                            item: Item::AotCommand {
                                plugin_id: pid.to_owned(),
                                command_id: cmd.id.clone(),
                                title,
                                icon,
                            },
                            score,
                            matches,
                        });
                    }
                }
            }
            sort_scored(&mut aot_items, has_query);
        }
    }

    // 4. Themes (built-in + plugin themes)
    let mut themes: Vec<ScoredItem> = Vec::new();
    if include_themes {
        for kind in ThemeKind::ALL {
            let tone = if kind.is_dark() { "dark theme" } else { "light theme" };
            if let Some((score, matches)) = matcher.candidate(kind.name(), format_args!("{tone}")) {
                themes.push(ScoredItem {
                    item: Item::Theme(kind),
                    score,
                    matches,
                });
            }
        }
        for (_, theme) in state
            .aot_plugins
            .all_themes()
            .into_iter()
            .filter(|(pid, _)| state.lists_compiled(pid))
        {
            let pal = Palette::from_plugin_theme(&theme);
            let tone = if pal.dark {
                "dark theme plugin"
            } else {
                "light theme plugin"
            };
            if let Some((score, matches)) = matcher.candidate(&theme.name, format_args!("{tone}")) {
                themes.push(ScoredItem {
                    item: Item::PluginTheme {
                        palette: [pal.surface_sidebar, pal.surface0, pal.accent_bright],
                        dark: pal.dark,
                        id: theme.id,
                        name: theme.name,
                    },
                    score,
                    matches,
                });
            }
        }
        sort_scored(&mut themes, has_query);
    }

    // 5. Recent section when browsing All with empty query
    let mut recent: Vec<ScoredItem> = Vec::new();
    if scope == CommandScope::All && !has_query && !state.command_center.recent.is_empty() {
        let mut claimed: HashSet<String> = HashSet::new();
        for key in &state.command_center.recent {
            let found = workspaces
                .iter()
                .chain(&agents)
                .chain(&commands)
                .chain(&aot_items)
                .chain(&themes)
                .find(|s| s.item.recent_key().as_deref() == Some(key.as_str()));
            if let Some(s) = found {
                claimed.insert(key.clone());
                recent.push(s.clone());
            }
        }
        if !claimed.is_empty() {
            let drop_claimed = |list: &mut Vec<ScoredItem>| {
                list.retain(|s| {
                    s.item
                        .recent_key()
                        .is_none_or(|k| !claimed.contains(&k))
                });
            };
            drop_claimed(&mut workspaces);
            drop_claimed(&mut agents);
            drop_claimed(&mut commands);
            drop_claimed(&mut aot_items);
            drop_claimed(&mut themes);
        }
    }

    let mut sections: Vec<(&'static str, Vec<ScoredItem>)> = [
        ("Recent", recent),
        ("Workspaces", workspaces),
        ("Agents", agents),
        ("Git changes", diff_files),
        ("Files", files),
        ("Commands", commands),
        ("Compiled plugins", aot_items),
        ("Themes", themes),
    ]
    .into_iter()
    .filter(|(_, items)| !items.is_empty())
    .collect();

    // When searching across All, bubble the section containing the single best hit to the top.
    if scope == CommandScope::All && has_query && sections.len() > 1 {
        sections.sort_by(|a, b| {
            let top_a = a.1.first().map_or(i32::MIN, |s| s.score);
            let top_b = b.1.first().map_or(i32::MIN, |s| s.score);
            top_b.cmp(&top_a)
        });
    }

    sections
}

/// Everything that matches `query`, under a heading per kind.
#[cfg(test)]
fn matching_items(state: &AppState, query: &str) -> Vec<(&'static str, Vec<Item>)> {
    let (scope, clean, _) = parse_scope_and_query(state.command_center.scope, query);
    matching_sections(state, scope, clean)
        .into_iter()
        .map(|(title, items)| (title, items.into_iter().map(|s| s.item).collect()))
        .collect()
}

type CachedSections = std::sync::Arc<Vec<(&'static str, Vec<ScoredItem>)>>;

#[derive(Default)]
struct PaletteCache {
    fp: u64,
    scope: Option<CommandScope>,
    query: String,
    sections: CachedSections,
}

thread_local! {
    static PALETTE_CACHE: std::cell::RefCell<PaletteCache> =
        std::cell::RefCell::new(PaletteCache::default());
}

fn palette_state_fingerprint(state: &AppState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    state.agents_version.hash(&mut h);
    state.workspaces_version.hash(&mut h);
    state.sorted_workspace_ids.len().hash(&mut h);
    (state.sorted_workspace_ids.as_ptr() as usize).hash(&mut h);
    state.sorted_agent_ids.len().hash(&mut h);
    (state.sorted_agent_ids.as_ptr() as usize).hash(&mut h);
    state.listed_agent_ids.len().hash(&mut h);
    state.explorer.files.len().hash(&mut h);
    (state.explorer.files.as_ptr() as usize).hash(&mut h);
    state.explorer.diff_files.len().hash(&mut h);
    (state.explorer.diff_files.as_ptr() as usize).hash(&mut h);
    state.command_center.recent.hash(&mut h);
    state.selected_workspace_id.hash(&mut h);
    state.selected_agent_id.hash(&mut h);
    (state.active_view as u8).hash(&mut h);
    state.focus_mode.hash(&mut h);
    state.show_left_sidebar.hash(&mut h);
    state.show_right_explorer.hash(&mut h);
    state.yolo_mode.hash(&mut h);
    state.vibe.active.hash(&mut h);
    state.broadcast.active.hash(&mut h);
    state.is_split().hash(&mut h);
    state.update_ready.hash(&mut h);
    state.config.experimental_aot_plugins.hash(&mut h);
    (state.config.density as u8).hash(&mut h);
    (state.config.content_width as u8).hash(&mut h);
    (state.config.sidebar_sort as u8).hash(&mut h);
    state.open_tabs.len().hash(&mut h);
    state.closed_tabs.len().hash(&mut h);
    state.tab_groups.groups.len().hash(&mut h);
    h.finish()
}

fn cached_matching_sections(
    state: &AppState,
    scope: CommandScope,
    query: &str,
) -> CachedSections {
    let fp = palette_state_fingerprint(state);
    PALETTE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.fp == fp && cache.scope == Some(scope) && cache.query == query {
            return std::sync::Arc::clone(&cache.sections);
        }
        let sections = std::sync::Arc::new(matching_sections(state, scope, query));
        cache.fp = fp;
        cache.scope = Some(scope);
        cache.query.clear();
        cache.query.push_str(query);
        cache.sections = std::sync::Arc::clone(&sections);
        sections
    })
}

/// The Ctrl+K command palette: fuzzy search over workspaces, agents, files, commands and themes.
pub fn show_command_center(ctx: &egui::Context, state: &mut AppState) {
    if !state.command_center.open {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.close_command_center(ctx);
        return;
    }

    let (active_scope, clean_query, from_prefix) =
        parse_scope_and_query(state.command_center.scope, &state.command_center.query);
    let clean_query = clean_query.to_owned();

    // Populate workspace files/diffs automatically when entering Files scope.
    if active_scope == CommandScope::Files
        && (state.command_center.just_opened || !state.command_center.lists_files)
    {
        state.refresh_explorer_for_selected();
    }
    state.command_center.lists_files = active_scope == CommandScope::Files;

    let sections = cached_matching_sections(state, active_scope, &clean_query);
    let total_count: usize = sections.iter().map(|(_, items)| items.len()).sum();
    let item_at = |mut idx: usize| -> Option<&ScoredItem> {
        for (_, items) in sections.iter() {
            if idx < items.len() {
                return Some(&items[idx]);
            }
            idx -= items.len();
        }
        None
    };
    let last = total_count.saturating_sub(1);
    let query_empty = state.command_center.query.is_empty();
    let asked = state
        .command_center
        .confirming
        .then_some(state.command_center.selected_index);
    state.command_center.selected_index = state.command_center.selected_index.min(last);

    // Consume navigation keys, Tab scope switching, and Enter BEFORE TextEdit gets them.
    let mut moved = false;
    let mut chosen: Option<Item> = None;
    let mut switch_scope: Option<CommandScope> = None;
    let mut reset_scope_on_backspace = false;

    ctx.input_mut(|i| {
        if i.consume_key(Modifiers::SHIFT, Key::Tab) {
            switch_scope = Some(active_scope.prev());
        } else if i.consume_key(Modifiers::NONE, Key::Tab) {
            switch_scope = Some(active_scope.next());
        } else if query_empty
            && state.command_center.scope != CommandScope::All
            && i.consume_key(Modifiers::NONE, Key::Backspace)
        {
            reset_scope_on_backspace = true;
        }
        if total_count > 0 {
            let selected = &mut state.command_center.selected_index;
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                *selected = if *selected == last { 0 } else { *selected + 1 };
                moved = true;
            } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                *selected = if *selected == 0 { last } else { *selected - 1 };
                moved = true;
            } else if i.consume_key(Modifiers::NONE, Key::PageDown) {
                *selected = (*selected + PAGE).min(last);
                moved = true;
            } else if i.consume_key(Modifiers::NONE, Key::PageUp) {
                *selected = selected.saturating_sub(PAGE);
                moved = true;
            } else if query_empty && i.consume_key(Modifiers::NONE, Key::Home) {
                *selected = 0;
                moved = true;
            } else if query_empty && i.consume_key(Modifiers::NONE, Key::End) {
                *selected = last;
                moved = true;
            } else if i.consume_key(Modifiers::NONE, Key::Enter)
                && let Some(scored) = item_at(*selected)
            {
                chosen = Some(scored.item.clone());
            }
        }
    });

    if let Some(next_scope) = switch_scope {
        apply_scope_switch(state, next_scope, from_prefix);
        // Recompute on next pass cleanly so UI stays in sync without flicker.
        ctx.request_discard("palette scope switched");
    } else if reset_scope_on_backspace {
        state.command_center.scope = CommandScope::All;
        state.command_center.selected_index = 0;
        ctx.request_discard("palette scope cleared");
    }

    // Live theme preview: when the selected item is a theme, preview it instantly on the app.
    let selected_item = item_at(state.command_center.selected_index).map(|s| &s.item);
    match selected_item {
        Some(Item::Theme(kind)) => state.preview_theme(ctx, *kind),
        Some(Item::PluginTheme { id, .. }) => state.preview_plugin_theme(ctx, id.clone()),
        _ => state.restore_theme_preview(ctx),
    }

    let p = state.palette;
    let screen = ctx.viewport_rect();
    let panel = egui::Id::unique("paseo_cmd_panel");
    if dialog_backdrop(ctx, &p, panel) {
        state.close_command_center(ctx);
        return;
    }

    let enter_hint = match selected_item {
        Some(Item::Command(c)) if state.command_center.confirming && c.asks_first() => "confirm",
        Some(Item::Command(_)) | Some(Item::AotCommand { .. }) => "run",
        Some(Item::Theme(_) | Item::PluginTheme { .. }) => "apply",
        Some(Item::DiffFile { .. }) => "view diff",
        Some(Item::ExplorerFile { is_dir: false, .. }) => "preview",
        _ => "open",
    };
    let footer_context = selected_item.and_then(|item| item.footer_context(state));

    let ppp = ctx.pixels_per_point();
    let search_h = ui_row(SEARCH_HEIGHT);
    let scope_h = ui_row(SCOPE_BAR_HEIGHT);
    let footer_h = ui_row(FOOTER_HEIGHT);
    let row_h = ui_row(34.0);
    let (top_margin, list_max_h) = palette_vertical_budget(screen.height(), search_h, scope_h, footer_h, row_h);
    let width = ((screen.width() - 32.0).max(240.0).min(PANEL_WIDTH)).round_to_pixels(ppp);
    let pos = Pos2::new(
        (screen.center().x - width * 0.5).round_to_pixels(ppp),
        (screen.top() + top_margin).round_to_pixels(ppp),
    );

    let mut clicked_scope: Option<CommandScope> = None;

    egui::Area::new(panel)
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.surface1)
                .stroke(Stroke::new(1.0, p.surface1.blend(p.border_accent)))
                .corner_radius(CornerRadius::same(12))
                .shadow(ui.visuals().window_shadow)
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    show_search(
                        ui,
                        state,
                        &p,
                        search_h,
                        active_scope,
                        from_prefix,
                        total_count,
                        &mut clicked_scope,
                    );
                    hairline(ui, &p);
                    show_scope_bar(ui, &p, scope_h, active_scope, &mut clicked_scope);
                    hairline(ui, &p);
                    let area = egui::ScrollArea::vertical()
                        .max_height(list_max_h)
                        .auto_shrink([false, true]);
                    kept_scroll(ui, "palette", area, |ui, area| {
                        area.show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::same(LIST_PAD as i8))
                                .show(ui, |ui| {
                                    show_sections(
                                        ui,
                                        state,
                                        &p,
                                        active_scope,
                                        &sections,
                                        moved,
                                        &mut chosen,
                                    );
                                });
                        })
                    });
                    hairline(ui, &p);
                    show_footer(ui, &p, footer_h, enter_hint, footer_context.as_deref());
                });
        });

    if let Some(next_scope) = clicked_scope {
        apply_scope_switch(state, next_scope, from_prefix);
        return;
    }

    let Some(item) = chosen else {
        let palette = &mut state.command_center;
        palette.confirming &= !moved && asked == Some(palette.selected_index);
        return;
    };
    let palette = &mut state.command_center;
    if let Some(at) = sections
        .iter()
        .flat_map(|(_, items)| items)
        .position(|other| other.item == item)
    {
        palette.selected_index = at;
    }
    let confirmed = asked == Some(palette.selected_index);
    palette.confirming = matches!(item, Item::Command(c) if c.asks_first()) && !confirmed;
    if !palette.confirming {
        if let Some(key) = item.recent_key() {
            palette.record_recent(key);
        }
        let is_theme = matches!(item, Item::Theme(_) | Item::PluginTheme { .. });
        let takes_own_focus = matches!(
            item,
            Item::Command(Command::AddProject | Command::Stroll | Command::Settings)
        );
        palette.open = false;
        if !is_theme {
            state.restore_theme_preview(ctx);
        }
        if !takes_own_focus {
            state.focus_composer = true;
        }
        run(ctx, state, item);
    }
}

/// Computes `(top_margin, list_max_height)` so the palette fits inside `viewport_height`,
/// including short 300 px windows at the maximum 21 px interface font size.
fn palette_vertical_budget(
    viewport_height: f32,
    search_h: f32,
    scope_h: f32,
    footer_h: f32,
    row_h: f32,
) -> (f32, f32) {
    let chrome_h = search_h + scope_h + footer_h + 3.0;
    let top_margin = (viewport_height * 0.09)
        .clamp(8.0, 92.0)
        .min(((viewport_height - chrome_h - row_h) * 0.5).max(8.0));
    let max_panel_h = (viewport_height - top_margin - 8.0)
        .min(PANEL_MAX_HEIGHT)
        .max(chrome_h + row_h);
    let list_max_h = (max_panel_h - chrome_h).max(row_h);
    (top_margin, list_max_h)
}

fn apply_scope_switch(state: &mut AppState, next_scope: CommandScope, had_prefix: bool) {
    if had_prefix {
        let trimmed = state.command_center.query.trim_start();
        if let Some(first) = trimmed.chars().next() {
            state.command_center.query = trimmed[first.len_utf8()..].trim_start().to_owned();
        }
    }
    state.command_center.scope = next_scope;
    state.command_center.selected_index = 0;
    state.command_center.confirming = false;
}

fn scope_icon(scope: CommandScope) -> Icon {
    match scope {
        CommandScope::All => Icon::Search,
        CommandScope::Workspaces => Icon::FolderGit2,
        CommandScope::Commands => Icon::Zap,
        CommandScope::Files => Icon::File,
        CommandScope::Themes => Icon::Palette,
    }
}

fn scope_placeholder(scope: CommandScope) -> &'static str {
    match scope {
        CommandScope::All => "Search workspaces, files, commands and themes",
        CommandScope::Workspaces => "Search workspaces and agents",
        CommandScope::Commands => "Search commands",
        CommandScope::Files => "Search workspace files and changes",
        CommandScope::Themes => "Search themes",
    }
}

#[allow(clippy::too_many_arguments)]
fn show_search(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    height: f32,
    active_scope: CommandScope,
    from_prefix: bool,
    total_count: usize,
    clicked_scope: &mut Option<CommandScope>,
) {
    let ppp = ui.pixels_per_point();
    let size = Vec2::new(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let cy = rect.center().y;

    let icon_tint = if active_scope == CommandScope::All {
        p.foreground_muted
    } else {
        p.accent_bright
    };
    let icon_at = Pos2::new(rect.left() + 24.0, cy);
    paint_icon(ui, scope_icon(active_scope), icon_at, 16.0, icon_tint);

    let mut left_x = rect.left() + 42.0;

    // Inline active scope chip when an explicit scope pill is active (not prefix-typed).
    if active_scope != CommandScope::All && !from_prefix {
        let label = active_scope.label();
        let galley = cached_no_wrap_galley(
            ui.painter(),
            label,
            ui_font(Weight::Medium, 12.0),
            p.foreground,
        );
        let chip_w = (galley.size().x + 24.0).ceil();
        let chip_h = ui_row(22.0);
        let chip_rect = Rect::from_min_size(
            Pos2::new(left_x, cy - chip_h * 0.5),
            Vec2::new(chip_w, chip_h),
        )
        .round_to_pixels(ppp);
        let chip_resp = ui.interact(
            chip_rect,
            ui.scope_id().with("scope_chip_clear"),
            Sense::click(),
        );
        let bg = if chip_resp.hovered() {
            hover_fill(p).blend(selected_fill(p))
        } else {
            selected_fill(p)
        };
        ui.painter().rect(
            chip_rect,
            CornerRadius::same(6),
            bg,
            Stroke::new(1.0, p.border),
            StrokeKind::Inside,
        );
        let text_top = row_galley_top(ui.painter(), cy, &galley);
        ui.painter()
            .galley(Pos2::new(chip_rect.left() + 7.0, text_top), galley, p.foreground);
        paint_icon(
            ui,
            Icon::X,
            Pos2::new(chip_rect.right() - 9.0, cy),
            11.0,
            p.foreground_muted,
        );
        if chip_resp.clicked() {
            *clicked_scope = Some(CommandScope::All);
        }
        left_x = chip_rect.right() + 8.0;
    }

    // Right side: clear button (when query non-empty) + result count.
    let mut right_x = rect.right() - 14.0;
    if !state.command_center.query.is_empty() {
        let clear_rect =
            Rect::from_center_size(Pos2::new(right_x - 10.0, cy), Vec2::splat(ui_row(22.0)))
                .round_to_pixels(ppp);
        let clear_resp = ui.interact(clear_rect, ui.scope_id().with("cmd_clear"), Sense::click());
        paint_hover(ui, p, clear_resp.id, clear_rect, CornerRadius::same(5), clear_resp.hovered());
        paint_icon(
            ui,
            Icon::X,
            clear_rect.center(),
            13.0,
            if clear_resp.hovered() {
                p.foreground
            } else {
                p.foreground_muted
            },
        );
        if clear_resp.clicked() {
            state.command_center.query.clear();
            state.command_center.selected_index = 0;
            state.command_center.confirming = false;
        }
        right_x = clear_rect.left() - 6.0;
    }

    let count_text = if total_count == 1 {
        "1 match".to_owned()
    } else {
        format!("{total_count} matches")
    };
    let count_galley = cached_no_wrap_galley(
        ui.painter(),
        &count_text,
        ui_font(Weight::Regular, 12.0),
        p.foreground_extra_muted,
    );
    let count_x = right_x - count_galley.size().x;
    if count_x > left_x + 120.0 {
        let top = row_galley_top(ui.painter(), cy, &count_galley);
        ui.painter()
            .galley(Pos2::new(count_x, top), count_galley, p.foreground_extra_muted);
        right_x = count_x - 10.0;
    }

    let line = Rect::from_x_y_ranges(left_x..=right_x.max(left_x + 40.0), rect.y_range());
    let id = egui::Id::unique("paseo_cmd_query");
    let resp = put_line_edit(
        ui,
        p,
        line,
        id,
        &mut state.command_center.query,
        scope_placeholder(active_scope),
        ui_font(Weight::Regular, 15.0),
        false,
    );
    if resp.changed() {
        state.command_center.selected_index = 0;
        state.command_center.confirming = false;
    }
    if !resp.has_focus() {
        resp.request_focus();
    }
    if state.command_center.just_opened {
        state.command_center.confirming = false;
        state.command_center.selected_index = 0;
        state.command_center.just_opened = false;
    }
}

fn show_scope_bar(
    ui: &mut Ui,
    p: &Palette,
    height: f32,
    active_scope: CommandScope,
    clicked_scope: &mut Option<CommandScope>,
) {
    let ppp = ui.pixels_per_point();
    let size = Vec2::new(ui.available_width(), height);
    let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
    let cy = bar.center().y;
    let mut x = bar.left() + 12.0;
    let pill = Pill::new(ui, egui::Id::unique("palette_scope_pill"));

    for scope in CommandScope::ALL {
        let active = scope == active_scope;
        let label = scope.label();
        let text_color = if active {
            p.foreground
        } else {
            p.foreground_muted
        };
        let label_galley = cached_no_wrap_galley(
            ui.painter(),
            label,
            ui_font(if active { Weight::Medium } else { Weight::Regular }, 12.0),
            text_color,
        );
        let prefix_galley = scope.prefix().map(|ch| {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            cached_no_wrap_galley(
                ui.painter(),
                s,
                ui_mono(11.0),
                if active {
                    p.accent_bright
                } else {
                    p.foreground_extra_muted
                },
            )
        });
        let prefix_w = prefix_galley.as_ref().map_or(0.0, |g| g.size().x + 5.0);
        let pill_w = (label_galley.size().x + prefix_w + 16.0).ceil();
        let pill_h = ui_row(22.0);
        let pill_rect = Rect::from_min_size(
            Pos2::new(x, cy - pill_h * 0.5),
            Vec2::new(pill_w, pill_h),
        )
        .round_to_pixels(ppp);
        if pill_rect.right() > bar.right() - 12.0 {
            break;
        }
        let resp = ui.interact(
            pill_rect,
            ui.scope_id().with(("scope_pill", scope as u8)),
            Sense::click(),
        );
        let bare = !active || pill.select(ui, resp.id, pill_rect);
        paint_hover(ui, p, resp.id, pill_rect, CornerRadius::same(6), bare && resp.hovered());
        let mut cx = pill_rect.left() + 8.0;
        if let Some(pg) = prefix_galley {
            let pw = pg.size().x;
            let top = row_galley_top(ui.painter(), cy, &pg);
            ui.painter().galley(
                Pos2::new(cx, top),
                pg,
                if active {
                    p.accent_bright
                } else {
                    p.foreground_extra_muted
                },
            );
            cx += pw + 5.0;
        }
        let top = row_galley_top(ui.painter(), cy, &label_galley);
        ui.painter()
            .galley(Pos2::new(cx, top), label_galley, text_color);
        if resp.clicked() && !active {
            *clicked_scope = Some(scope);
        }
        x = pill_rect.right() + 5.0;
    }
    pill.paint(ui, 6, selected_fill(p));

    let hint_galley = cached_no_wrap_galley(
        ui.painter(),
        "Tab to filter",
        ui_font(Weight::Regular, 11.0),
        p.foreground_extra_muted,
    );
    let hint_x = bar.right() - 14.0 - hint_galley.size().x;
    if hint_x > x + 12.0 {
        let top = row_galley_top(ui.painter(), cy, &hint_galley);
        ui.painter()
            .galley(Pos2::new(hint_x, top), hint_galley, p.foreground_extra_muted);
    }
}

fn show_sections(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    scope: CommandScope,
    sections: &[(&'static str, Vec<ScoredItem>)],
    moved: bool,
    chosen: &mut Option<Item>,
) {
    if sections.is_empty() {
        let size = Vec2::new(ui.available_width(), ui_row(64.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let msg = if scope == CommandScope::Files && state.selected_directory().is_none() {
            "Open a workspace to search files"
        } else {
            "No matches"
        };
        let galley = cached_no_wrap_galley(
            ui.painter(),
            msg,
            ui_font(Weight::Regular, 13.0),
            p.foreground_muted,
        );
        let x = rect.center().x - galley.size().x * 0.5;
        let top = row_galley_top(ui.painter(), rect.center().y, &galley);
        ui.painter().galley(Pos2::new(x, top), galley, p.foreground_muted);
        return;
    }

    let avail_w = ui.available_width();
    let header_h = ui_row(24.0);
    let row_h = ui_row(34.0);
    let clip = ui.clip_rect();
    let selected_idx = state.command_center.selected_index;
    let mut cur_y = ui.cursor().top();
    let mut pending_space = 0.0_f32;
    let mut index = 0usize;
    let pill = Pill::new(ui, egui::Id::unique("palette_pill"));

    for (i, (title, items)) in sections.iter().enumerate() {
        let gap = if i > 0 { 8.0 } else { 0.0 };
        let sec_start = index;
        let sec_end = index + items.len();
        let sec_h = gap + header_h + items.len() as f32 * row_h;
        let has_selected = selected_idx >= sec_start && selected_idx < sec_end;

        // Entire section is off-screen and does not hold the selected row.
        if !has_selected && (cur_y + sec_h < clip.top() || cur_y > clip.bottom()) {
            pending_space += sec_h;
            cur_y += sec_h;
            index = sec_end;
            continue;
        }

        if gap > 0.0 {
            pending_space += gap;
            cur_y += gap;
        }

        // Section header
        if cur_y + header_h < clip.top() || cur_y > clip.bottom() {
            pending_space += header_h;
            cur_y += header_h;
        } else {
            if pending_space > 0.0 {
                ui.allocate_space(Vec2::new(avail_w, pending_space));
                pending_space = 0.0;
            }
            let (hrect, _) = ui.allocate_exact_size(Vec2::new(avail_w, header_h), Sense::hover());
            let hcy = hrect.center().y;
            let title_galley = cached_no_wrap_galley(
                ui.painter(),
                title,
                ui_font(Weight::Medium, 11.0),
                p.foreground_extra_muted,
            );
            let title_top = row_galley_top(ui.painter(), hcy, &title_galley);
            ui.painter().galley(
                Pos2::new(hrect.left() + 8.0, title_top),
                title_galley,
                p.foreground_extra_muted,
            );
            let count_str = items.len().to_string();
            let count_galley = cached_no_wrap_galley(
                ui.painter(),
                &count_str,
                ui_font(Weight::Regular, 11.0),
                p.foreground_extra_muted,
            );
            let count_top = row_galley_top(ui.painter(), hcy, &count_galley);
            ui.painter().galley(
                Pos2::new(hrect.right() - 8.0 - count_galley.size().x, count_top),
                count_galley,
                p.foreground_extra_muted,
            );
            cur_y = ui.cursor().top();
        }

        // Compute visible slice within this section in O(1).
        let first_vis = if cur_y < clip.top() {
            (((clip.top() - cur_y) / row_h).floor() as usize).min(items.len())
        } else {
            0
        };
        let end_vis = if cur_y > clip.bottom() {
            0
        } else {
            (((clip.bottom() - cur_y) / row_h).ceil() as usize + 1).min(items.len())
        };
        let sel_local = has_selected.then(|| selected_idx - sec_start);

        let mut emit_row = |local: usize,
                            cur_y: &mut f32,
                            pending_space: &mut f32| {
            let row_idx = sec_start + local;
            let scored = &items[local];
            let selected = row_idx == selected_idx;
            if *pending_space > 0.0 {
                ui.allocate_space(Vec2::new(avail_w, *pending_space));
                *pending_space = 0.0;
            }
            let (_, rect) = ui.allocate_space(Vec2::new(avail_w, row_h));
            let resp = ui.interact(
                rect,
                ui.scope_id().with(("palette_row", row_idx + i)),
                Sense::click(),
            );
            if selected && moved {
                let above = if row_idx == 0 { ui_row(32.0) } else { 0.0 };
                let target = rect.with_min_y(rect.top() - above);
                ui.scroll_to_rect(target.expand2(Vec2::new(0.0, LIST_PAD)), None);
            }
            let bare =
                !selected || pill.select(ui, egui::Id::unique(("palette_row", row_idx)), rect);
            paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), bare && resp.hovered());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::Button,
                    true,
                    selected,
                    scored.item.label(state),
                )
            });
            if ui.is_rect_visible(rect) {
                let asks = selected && state.command_center.confirming;
                paint_item(ui, state, p, &scored.item, &scored.matches, rect, asks);
            }
            if resp.clicked() {
                *chosen = Some(scored.item.clone());
            }
            *cur_y = ui.cursor().top();
        };

        let mut pos = 0usize;
        if let Some(sel) = sel_local
            && sel < first_vis
        {
            let skip = sel;
            if skip > 0 {
                let h = skip as f32 * row_h;
                pending_space += h;
                cur_y += h;
            }
            emit_row(sel, &mut cur_y, &mut pending_space);
            pos = sel + 1;
        }
        if first_vis > pos {
            let h = (first_vis - pos) as f32 * row_h;
            pending_space += h;
            cur_y += h;
            pos = first_vis;
        }
        let vis_end = end_vis.max(pos);
        for local in pos..vis_end {
            emit_row(local, &mut cur_y, &mut pending_space);
        }
        pos = vis_end;
        if let Some(sel) = sel_local
            && sel >= pos
        {
            if sel > pos {
                let h = (sel - pos) as f32 * row_h;
                pending_space += h;
                cur_y += h;
            }
            emit_row(sel, &mut cur_y, &mut pending_space);
            pos = sel + 1;
        }
        if items.len() > pos {
            let h = (items.len() - pos) as f32 * row_h;
            pending_space += h;
            cur_y += h;
        }
        index = sec_end;
    }
    if pending_space > 0.0 {
        ui.allocate_space(Vec2::new(avail_w, pending_space));
    }
    pill.paint(ui, 6, selected_fill(p));
}

/// Paints `text` on one truncated line with fuzzy-matched character indices highlighted in accent.
fn paint_highlighted_text(
    painter: &egui::Painter,
    left_x: f32,
    center_y: f32,
    max_width: f32,
    text: &str,
    matches: &[usize],
    p: &Palette,
) {
    if max_width <= 8.0 || text.is_empty() {
        return;
    }
    if matches.is_empty() {
        paint_truncated_text(
            painter,
            left_x,
            center_y,
            max_width,
            text,
            ui_font(Weight::Regular, 14.0),
            p.foreground,
        );
        return;
    }
    let normal_fmt = TextFormat {
        font_id: ui_font(Weight::Regular, 14.0),
        color: p.foreground,
        ..Default::default()
    };
    let match_fmt = TextFormat {
        font_id: ui_font(Weight::SemiBold, 14.0),
        color: p.accent_bright,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.wrap = TextWrapping::truncate_at_width(max_width.max(0.0));

    let mut m_idx = 0usize;
    let mut run_start = 0usize;
    let mut run_matched = false;
    let mut has_run = false;

    for (ci, (bi, _)) in text.char_indices().enumerate() {
        while m_idx < matches.len() && matches[m_idx] < ci {
            m_idx += 1;
        }
        let is_match = m_idx < matches.len() && matches[m_idx] == ci;
        if !has_run {
            run_start = bi;
            run_matched = is_match;
            has_run = true;
        } else if is_match != run_matched {
            job.append(
                &text[run_start..bi],
                0.0,
                if run_matched {
                    match_fmt.clone()
                } else {
                    normal_fmt.clone()
                },
            );
            run_start = bi;
            run_matched = is_match;
        }
    }
    if has_run {
        job.append(
            &text[run_start..],
            0.0,
            if run_matched { match_fmt } else { normal_fmt },
        );
    }
    let galley = painter.layout_job(job);
    let top = row_galley_top(painter, center_y, &galley);
    painter.galley(Pos2::new(left_x, top), galley, p.foreground);
}

/// Paints a small tinted pill matching `widgets::badge`, anchored to `right_x`, returning the new left x.
fn paint_inline_pill(
    ui: &Ui,
    p: &Palette,
    right_x: f32,
    center_y: f32,
    tone: Tone,
    text: &str,
) -> f32 {
    let ppp = ui.pixels_per_point();
    let color = tone.color(p);
    let galley = cached_no_wrap_galley(ui.painter(), text, ui_font(Weight::Medium, 11.0), color);
    let w = (galley.size().x + 12.0).ceil();
    let h = ui_row(18.0);
    let rect = Rect::from_min_size(
        Pos2::new(right_x - w, center_y - h * 0.5),
        Vec2::new(w, h),
    )
    .round_to_pixels(ppp);
    let fill = if tone == Tone::Neutral {
        neutral_fill(p)
    } else {
        tone.fill(p).gamma_multiply(0.14)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    let top = row_galley_top(ui.painter(), center_y, &galley);
    ui.painter()
        .galley(Pos2::new(rect.left() + 6.0, top), galley, color);
    rect.left() - 8.0
}

/// Paints a miniature 3-color theme swatch card (`sidebar | surface | accent`) snapped to device pixels.
fn paint_theme_chip(ui: &Ui, p: &Palette, center: Pos2, colors: [Color32; 3]) {
    let ppp = ui.pixels_per_point();
    let rect = Rect::from_center_size(center, Vec2::new(24.0, 14.0)).round_to_pixels(ppp);
    let x1 = (rect.left() + rect.width() / 3.0).round_to_pixels(ppp);
    let x2 = (rect.left() + rect.width() * 2.0 / 3.0).round_to_pixels(ppp);
    let edges = [(rect.left(), x1), (x1, x2), (x2, rect.right())];
    for (i, ((a, b), color)) in edges.into_iter().zip(colors).enumerate() {
        let band = Rect::from_min_max(Pos2::new(a, rect.top()), Pos2::new(b, rect.bottom()));
        let radius = match i {
            0 => CornerRadius {
                nw: 4,
                sw: 4,
                ne: 0,
                se: 0,
            },
            2 => CornerRadius {
                nw: 0,
                sw: 0,
                ne: 4,
                se: 4,
            },
            _ => CornerRadius::ZERO,
        };
        ui.painter().rect_filled(band, radius, color);
    }
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, p.border_focus),
        StrokeKind::Inside,
    );
}

/// `asks` marks a command that waits to be chosen again.
fn paint_item(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    item: &Item,
    matches: &[usize],
    rect: Rect,
    asks: bool,
) {
    let cy = rect.center().y;
    let icon_at = Pos2::new(rect.left() + 16.0, cy);
    let left = rect.left() + 34.0;
    let mut right = rect.right() - 10.0;

    let paint_detail = |ui: &Ui, right_edge: f32, detail: &str, max_frac: f32| -> f32 {
        if detail.is_empty() {
            return right_edge;
        }
        let font = ui_font(Weight::Regular, 12.0);
        let tint = p.foreground_extra_muted;
        let galley = truncated_galley(ui.painter(), detail, font, tint, (right_edge - left) * max_frac);
        let x = right_edge - galley.size().x;
        let top = row_galley_top(ui.painter(), cy, &galley);
        ui.painter().galley(Pos2::new(x, top), galley, tint);
        x - 10.0
    };

    match item {
        Item::Workspace(id) => {
            let Some(ws) = state.workspaces.get(id) else {
                return;
            };
            let status = state.workspace_status(id);
            paint_status_indicator(ui.painter(), icon_at, status, p, state.anim_time());

            if let Some(secs) = state.workspace_updated_secs(id) {
                let rel = relative_time(secs, state.frame_now_secs);
                right = paint_detail(ui, right, &rel, 0.2);
            }
            if state.workspace_is_pinned(id) {
                paint_icon(ui, Icon::Pin, Pos2::new(right - 6.0, cy), 12.0, p.accent_bright);
                right -= 18.0;
            }
            let meta = ws.name_beside_title();
            right = paint_detail(ui, right, meta, 0.36);
            paint_highlighted_text(
                ui.painter(),
                left,
                cy,
                right - left,
                ws.title_across_projects(),
                matches,
                p,
            );
        }
        Item::Agent(id) => {
            let Some(entry) = state.agents.get(id) else {
                return;
            };
            paint_status_indicator(
                ui.painter(),
                icon_at,
                state.agent_status(id),
                p,
                state.anim_time(),
            );
            if let Some(secs) = entry.updated_secs {
                let rel = relative_time(secs, state.frame_now_secs);
                right = paint_detail(ui, right, &rel, 0.18);
            }
            let detail = match entry.snapshot.model.as_deref() {
                Some(m) if !m.is_empty() => format!(
                    "{}, {}",
                    entry.project_label,
                    model_name(&state.providers, &entry.snapshot.provider, m)
                ),
                _ => entry.project_label.clone(),
            };
            right = paint_detail(ui, right, &detail, 0.42);
            paint_highlighted_text(
                ui.painter(),
                left,
                cy,
                right - left,
                entry.snapshot.display_title(),
                matches,
                p,
            );
        }
        Item::DiffFile {
            path,
            status,
            additions,
            deletions,
        } => {
            let name = path.rsplit('/').next().unwrap_or(path);
            let dir = path
                .rsplit_once('/')
                .map_or("", |(parent, _)| parent);
            paint_file_icon(ui, FileIcon::for_name(name), icon_at, 16.0);

            let tone = match status.as_str() {
                "A" => Tone::Success,
                "D" => Tone::Danger,
                _ => Tone::Warning,
            };
            right = paint_inline_pill(ui, p, right, cy, tone, status);
            if *additions > 0 || *deletions > 0 {
                let stats = format!("+{additions} -{deletions}");
                let galley = cached_no_wrap_galley(
                    ui.painter(),
                    &stats,
                    ui_mono(11.0),
                    p.foreground_extra_muted,
                );
                let x = right - galley.size().x;
                let top = row_galley_top(ui.painter(), cy, &galley);
                ui.painter()
                    .galley(Pos2::new(x, top), galley, p.foreground_extra_muted);
                right = x - 10.0;
            }
            if !dir.is_empty() {
                right = paint_detail(ui, right, dir, 0.36);
            }
            paint_highlighted_text(ui.painter(), left, cy, right - left, name, matches, p);
        }
        Item::ExplorerFile { name, path, is_dir } => {
            if *is_dir {
                paint_icon(ui, Icon::Folder, icon_at, 16.0, p.foreground_muted);
            } else {
                paint_file_icon(ui, FileIcon::for_name(name), icon_at, 16.0);
            }
            let dir = path
                .rsplit_once('/')
                .map_or("", |(parent, _)| parent);
            if !dir.is_empty() {
                right = paint_detail(ui, right, dir, 0.42);
            }
            paint_highlighted_text(ui.painter(), left, cy, right - left, name, matches, p);
        }
        Item::Command(command) => {
            let tint = if asks {
                p.status_danger
            } else if command.is_active(state) {
                p.accent_bright
            } else {
                p.foreground_muted
            };
            paint_icon(ui, command.icon(), icon_at, 16.0, tint);
            if asks {
                let galley = cached_no_wrap_galley(
                    ui.painter(),
                    "Once more to confirm",
                    ui_font(Weight::Regular, 12.0),
                    p.status_danger,
                );
                let x = right - galley.size().x;
                let top = row_galley_top(ui.painter(), cy, &galley);
                ui.painter().galley(Pos2::new(x, top), galley, p.status_danger);
                right = x - 10.0;
            } else {
                let shortcut = command.shortcut(state);
                if !shortcut.is_empty() {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.with_max_x(right))
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    key_cap(&mut child, p, shortcut);
                    right = child.cursor().right() - 8.0;
                }
                if let Some((badge_text, accent)) = command.status_badge(state) {
                    let tone = if accent { Tone::Accent } else { Tone::Neutral };
                    right = paint_inline_pill(ui, p, right, cy, tone, &badge_text);
                } else if command.is_active(state) {
                    paint_check(ui, p, right, cy);
                    right -= 22.0;
                }
            }
            paint_highlighted_text(
                ui.painter(),
                left,
                cy,
                right - left,
                command.label_for(state),
                matches,
                p,
            );
        }
        Item::AotScreen {
            title: label, icon, ..
        } => {
            paint_icon(ui, *icon, icon_at, 16.0, p.foreground_muted);
            right = paint_inline_pill(ui, p, right, cy, Tone::Neutral, "Screen");
            paint_highlighted_text(ui.painter(), left, cy, right - left, label, matches, p);
        }
        Item::AotCommand {
            title: label, icon, ..
        } => {
            paint_icon(ui, *icon, icon_at, 16.0, p.foreground_muted);
            right = paint_inline_pill(ui, p, right, cy, Tone::Neutral, "Plugin");
            paint_highlighted_text(ui.painter(), left, cy, right - left, label, matches, p);
        }
        Item::Theme(kind) => {
            let resolved = Palette::for_theme(*kind);
            let colors = if *kind == ThemeKind::Auto {
                [
                    Palette::for_theme(ThemeKind::Light).surface0,
                    Palette::for_theme(ThemeKind::PaseoDark).surface0,
                    Palette::for_theme(ThemeKind::PaseoDark).accent_bright,
                ]
            } else {
                [resolved.surface_sidebar, resolved.surface0, resolved.accent_bright]
            };
            paint_theme_chip(ui, p, Pos2::new(rect.left() + 20.0, cy), colors);
            let title_left = rect.left() + 40.0;
            if state.shows_theme(*kind) {
                paint_check(ui, p, right, cy);
                right -= 22.0;
            }
            let mode_tag = if *kind == ThemeKind::Auto {
                "System"
            } else if kind.is_dark() {
                "Dark"
            } else {
                "Light"
            };
            right = paint_detail(ui, right, mode_tag, 0.2);
            paint_highlighted_text(
                ui.painter(),
                title_left,
                cy,
                right - title_left,
                kind.name(),
                matches,
                p,
            );
        }
        Item::PluginTheme {
            id,
            name,
            palette: colors,
            dark,
        } => {
            paint_theme_chip(ui, p, Pos2::new(rect.left() + 20.0, cy), *colors);
            let title_left = rect.left() + 40.0;
            if state.shows_plugin_theme(id) {
                paint_check(ui, p, right, cy);
                right -= 22.0;
            }
            right = paint_detail(ui, right, if *dark { "Dark" } else { "Light" }, 0.2);
            paint_highlighted_text(
                ui.painter(),
                title_left,
                cy,
                right - title_left,
                name,
                matches,
                p,
            );
        }
    }
}

fn paint_check(ui: &Ui, p: &Palette, right: f32, center_y: f32) {
    let center = Pos2::new(right - 7.0, center_y);
    paint_icon(ui, Icon::Check, center, 14.0, p.accent_bright);
}

/// Footer with keyboard hints on the left and contextual detail on the right.
fn show_footer(ui: &mut Ui, p: &Palette, height: f32, enter: &str, context: Option<&str>) {
    let size = Vec2::new(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let inner = rect.shrink2(Vec2::new(14.0, 0.0));
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 6.0;
    for (keys, label) in [
        ("Up/Down", "select"),
        ("Enter", enter),
        ("Tab", "scope"),
        ("Esc", "close"),
    ] {
        key_cap(&mut row, p, keys);
        key_cap_label(&mut row, label, p.foreground_extra_muted);
        row.add_space(6.0);
    }

    if let Some(ctx_text) = context {
        let used = row.cursor().left() - inner.left();
        let avail = (inner.width() - used - 12.0).max(0.0);
        if avail > 70.0 {
            let galley = truncated_galley(
                ui.painter(),
                ctx_text,
                ui_font(Weight::Regular, 12.0),
                p.foreground_extra_muted,
                avail,
            );
            let x = inner.right() - galley.size().x;
            let top = row_galley_top(ui.painter(), inner.center().y, &galley);
            ui.painter()
                .galley(Pos2::new(x, top), galley, p.foreground_extra_muted);
        }
    }
}

fn is_image_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".svg")
}

fn run(ctx: &egui::Context, state: &mut AppState, item: Item) {
    let command = match item {
        Item::Workspace(id) => return state.select_workspace(id),
        Item::Agent(id) => return state.select_agent(id),
        Item::DiffFile { path, .. } => {
            state.focus_mode = false;
            state.show_right_explorer = true;
            state.explorer.active_tab = ExplorerTab::Changes;
            with_explorer_state(explorer::view_id(), |view| {
                view.folded_later.remove(&path);
            });
            state.refresh_explorer_for_selected();
            return;
        }
        Item::ExplorerFile { path, is_dir, .. } => {
            state.focus_mode = false;
            state.show_right_explorer = true;
            state.explorer.active_tab = ExplorerTab::Files;
            let cwd = state.explorer.current_cwd.clone();
            if is_dir {
                state.send_cmd(UiCommand::ListFiles {
                    cwd,
                    path: Some(path),
                });
            } else if is_image_path(&path) {
                state.explorer.preview_path = Some(path);
                state.explorer.preview_content.clear();
            } else {
                state.send_cmd(UiCommand::ReadFile { cwd, path });
            }
            return;
        }
        Item::AotScreen {
            plugin_id,
            screen_id,
            ..
        } => return state.open_aot_screen(plugin_id, screen_id),
        Item::AotCommand {
            plugin_id,
            command_id,
            ..
        } => {
            let command = crate::plugin_aot::PluginUiEvent::Command {
                id: command_id,
                args: String::new(),
            };
            state.dispatch_aot_event(&plugin_id, &command, ctx);
            return;
        }
        Item::Theme(kind) => {
            state.set_theme(ctx, kind);
            state.show_toast(format!("Theme: {}", kind.name()));
            return;
        }
        Item::PluginTheme { id, name, .. } => {
            state.set_plugin_theme(ctx, id);
            state.show_toast(format!("Theme: {name}"));
            return;
        }
        Item::Command(command) => command,
    };

    match command {
        Command::NewWorkspace => state.open_new_agent_in_workspace(None),
        Command::NewAgentInWorkspace => {
            let ws = state.selected_workspace_id.clone();
            state.open_new_agent_in_workspace(ws);
        }
        Command::AddProject => state.open_add_project(),
        Command::StopAgent => {
            if let Some(id) = state.selected_agent_id.clone() {
                state.stop_agent(id);
                state.show_toast("Stopping agent");
            }
        }
        Command::TogglePinWorkspace => {
            if let Some(id) = state.selected_workspace_id.clone() {
                state.toggle_workspace_pin(id);
                state.sidebar_tree.mark_dirty();
            }
        }
        Command::CloseTab => {
            if let Some(id) = state.selected_agent_id.clone() {
                state.close_tab(&id);
            }
        }
        Command::CloseOtherTabs => {
            if let Some(id) = state.selected_agent_id.clone() {
                state.close_other_tabs(&id);
            }
        }
        Command::ReopenClosedTabs => {
            if let Some(ws_id) = state.selected_workspace_id.clone() {
                state.reopen_tabs(ws_id);
            }
        }
        Command::NewTabGroup => {
            if let Some(id) = state.selected_agent_id.clone() {
                let gid = state.create_tab_group(Some(id), None);
                if let Some(g) = state.tab_groups.get(&gid) {
                    state.show_toast(format!("Added to {} (right-click group to rename)", g.name));
                }
            }
        }
        Command::RemoveTabFromGroup => {
            if let Some(id) = state.selected_agent_id.clone() {
                state.remove_tab_from_group(&id);
            }
        }
        Command::SplitHorizontal => {
            state.split_active(crate::tabs_layout::SplitAxis::Horizontal, None);
        }
        Command::SplitVertical => {
            state.split_active(crate::tabs_layout::SplitAxis::Vertical, None);
        }
        Command::CloseSplitPane => {
            if let Some(pane) = state.split_layout.as_ref().map(|l| l.active_pane) {
                state.close_split_pane(pane);
            }
        }
        Command::UnsplitAll => {
            state.unsplit_all(None);
        }
        Command::NextSplitPane => {
            state.focus_next_split_pane(1);
        }
        Command::PrevSplitPane => {
            state.focus_next_split_pane(-1);
        }
        Command::ToggleBroadcastAll => {
            if state.broadcast.active {
                state.clear_broadcast();
                state.show_toast("Cleared multi-send");
            } else {
                state.broadcast_to_open_tabs();
            }
        }
        Command::BroadcastSplitPanes => {
            state.broadcast_to_split_panes();
        }
        Command::ClearBroadcast => {
            state.clear_broadcast();
            state.show_toast("Cleared multi-send");
        }
        Command::CopyWorkspacePath => {
            if let Some(dir) = state.selected_directory().map(ToOwned::to_owned) {
                write_clipboard_text(ctx, &dir);
                state.show_toast(format!(
                    "Copied {}",
                    crate::state::home_relative(std::path::Path::new(&dir))
                ));
            }
        }
        Command::ArchiveAgent => {
            if let Some(id) = state.selected_agent_id.clone() {
                state.archive_agent(id);
                state.sidebar_tree.mark_dirty();
            }
        }
        Command::ArchiveWorkspace => {
            if let Some(id) = state.selected_workspace_id.clone() {
                state.archive_workspace(id);
                state.sidebar_tree.mark_dirty();
            }
        }
        Command::Open(page) => state.open_view(page.view()),
        Command::ExplorerTab(tab) => {
            state.focus_mode = false;
            state.show_right_explorer = true;
            state.explorer.active_tab = tab;
            state.refresh_explorer_for_selected();
        }
        Command::NextTab => tabs::step_tab(state, 1),
        Command::PrevTab => tabs::step_tab(state, -1),
        Command::FocusComposer => state.focus_composer = true,
        Command::ToggleDictation => state.toggle_dictation(ctx),
        Command::ToggleSidebar => {
            state.show_left_sidebar = !state.show_left_sidebar || state.focus_mode;
            state.focus_mode = false;
        }
        Command::ToggleExplorer => {
            state.show_right_explorer = !state.show_right_explorer || state.focus_mode;
            state.focus_mode = false;
            if state.show_right_explorer {
                state.refresh_explorer_for_selected();
            }
        }
        Command::Find => {
            state.active_view = ActiveView::Conversation;
            state.find.open();
        }
        Command::AnswerRequest { allow } => {
            state.active_view = ActiveView::Conversation;
            state.answer_approval(allow, ctx.input(|i| i.time));
        }
        Command::ToggleFocus => state.focus_mode = !state.focus_mode,
        Command::ToggleOverview => {
            state.config.show_overview = !state.config.show_overview;
            state.config.save();
        }
        Command::CycleTheme => {
            let next = state.theme.next();
            state.set_theme(ctx, next);
            state.show_toast(format!("Theme: {}", next.name()));
        }
        Command::Density(density) => {
            state.config.density = density;
            state.sidebar_tree.mark_dirty();
            state.config.save();
            state.show_toast(format!("Density: {}", density.label()));
        }
        Command::ContentWidth(width) => {
            state.config.content_width = width;
            state.config.save();
            state.show_toast(format!("Content width: {}", width.label()));
        }
        Command::SidebarSort(sort) => {
            state.config.sidebar_sort = sort;
            state.rebuild_sorted_workspaces();
            state.sidebar_tree.mark_dirty();
            state.config.save();
            state.show_toast(format!("Sorted by {}", sort.label()));
        }
        Command::ZoomIn => {
            let next = (ctx.zoom_factor() + 0.1).min(2.0);
            ctx.set_zoom_factor(next);
            state.show_toast(format!("Zoom {}%", (next * 100.0).round() as i32));
        }
        Command::ZoomOut => {
            let next = (ctx.zoom_factor() - 0.1).max(0.6);
            ctx.set_zoom_factor(next);
            state.show_toast(format!("Zoom {}%", (next * 100.0).round() as i32));
        }
        Command::ZoomReset => {
            ctx.set_zoom_factor(1.0);
            state.show_toast("Zoom 100%");
        }
        Command::Refresh => state.refresh(),
        Command::Settings => state.active_view = ActiveView::Settings,
        Command::Restart => state.restart_requested = true,
        Command::ToggleVibeMode => state.toggle_vibe_mode(ctx),
        Command::ToggleYoloMode => state.request_toggle_yolo_mode(),
        Command::Stroll => crate::ui::stroll::open(ctx),
        Command::ToggleHud => {
            state.frame_stats.show_hud = !state.frame_stats.show_hud;
            state.config.show_fps_hud = state.frame_stats.show_hud;
            state.config.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AgentSnapshot, FileEntry, ParsedDiffFile, WorkspaceDescriptor};
    use crate::state::AgentEntry;

    fn test_state() -> AppState {
        let config = crate::config::AppConfig::default();
        let text = fastframe_text::detect();
        let url = "ws://127.0.0.1:6767/ws".to_owned();
        AppState::new(url, None, ThemeKind::PaseoDark, text, None, config)
    }

    #[test]
    fn a_search_finds_workspaces_by_project_and_agents_that_have_no_row_of_their_own() {
        let mut state = test_state();
        for (id, name) in [("main", "Main"), ("login", "Fix login")] {
            let ws = WorkspaceDescriptor {
                id: id.into(),
                name: name.into(),
                project_display_name: Some("Shop".into()),
                ..Default::default()
            };
            state.workspaces.insert(id.into(), ws);
        }
        for (id, title, workspace) in [
            ("a", "Fix login", "login"),
            ("b", "Read the shop code", "main"),
        ] {
            let snap = AgentSnapshot {
                id: id.into(),
                title: Some(title.into()),
                workspace_id: Some(workspace.into()),
                ..Default::default()
            };
            state
                .agents
                .insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.rebuild_sorted_workspaces();
        let found = |query: &str| {
            let sections = matching_items(&state, query).into_iter();
            let rows = sections
                .flat_map(|(_, items)| items)
                .filter_map(|item| match item {
                    Item::Workspace(id) | Item::Agent(id) => Some(id),
                    _ => None,
                });
            let mut rows: Vec<_> = rows.collect();
            rows.sort_unstable();
            rows
        };
        assert_eq!(found(""), ["login", "main"]);
        assert_eq!(found("login"), ["login"]);
        assert_eq!(found("Shop"), ["b", "login", "main"]);
    }

    #[test]
    fn fuzzy_match_scores_word_boundaries_and_returns_highlight_indices() {
        let (s_exact, idx_exact) = Matcher::new("sidebar").score("Toggle sidebar").expect("exact word");
        let (s_fuzzy, idx_fuzzy) = Matcher::new("ts").score("Toggle sidebar").expect("initials");
        assert_eq!(idx_exact, vec![7, 8, 9, 10, 11, 12, 13]);
        assert_eq!(idx_fuzzy, vec![0, 7]);
        assert!(s_exact > s_fuzzy);
        assert!(Matcher::new("zzz").score("Toggle sidebar").is_none());
    }

    #[test]
    fn prefix_syntax_filters_scope_cleanly() {
        assert_eq!(
            parse_scope_and_query(CommandScope::All, "> zoom"),
            (CommandScope::Commands, "zoom", true)
        );
        assert_eq!(
            parse_scope_and_query(CommandScope::All, "@shop"),
            (CommandScope::Workspaces, "shop", true)
        );
        assert_eq!(
            parse_scope_and_query(CommandScope::All, "/main.rs"),
            (CommandScope::Files, "main.rs", true)
        );
        assert_eq!(
            parse_scope_and_query(CommandScope::All, "#midnight"),
            (CommandScope::Themes, "midnight", true)
        );
        assert_eq!(
            parse_scope_and_query(CommandScope::Commands, ">keep"),
            (CommandScope::Commands, ">keep", false)
        );
    }

    #[test]
    fn file_scope_surfaces_git_diffs_and_workspace_files_without_duplicates() {
        let mut state = test_state();
        state.explorer.diff_files.push(ParsedDiffFile {
            path: "src/main.rs".into(),
            status: Some("M".into()),
            additions: 12,
            deletions: 3,
            ..Default::default()
        });
        state.explorer.files.push(FileEntry {
            name: "main.rs".into(),
            path: "src/main.rs".into(),
            kind: "file".into(),
            size: None,
        });
        state.explorer.files.push(FileEntry {
            name: "lib.rs".into(),
            path: "src/lib.rs".into(),
            kind: "file".into(),
            size: None,
        });
        let sections = matching_items(&state, "/rs");
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].0, "Git changes");
        assert_eq!(sections[1].0, "Files");
        assert_eq!(sections[0].1.len(), 1);
        assert_eq!(sections[1].1.len(), 1);
    }

    #[test]
    fn recent_items_bubble_to_top_without_duplicating_lower_sections() {
        let mut state = test_state();
        state
            .command_center
            .record_recent(Command::Settings.recent_key());
        let sections = matching_items(&state, "");
        assert_eq!(sections[0].0, "Recent");
        assert_eq!(sections[0].1, vec![Item::Command(Command::Settings)]);
        let commands = sections
            .iter()
            .find(|(title, _)| *title == "Commands")
            .expect("commands section");
        assert!(!commands.1.contains(&Item::Command(Command::Settings)));
    }

    #[test]
    fn vertical_budget_fits_300px_across_all_ui_font_sizes() {
        for font_size in [10.0_f32, 14.0, 18.0, 21.0] {
            let scale = (font_size / 14.0).max(1.0);
            let search_h = (SEARCH_HEIGHT * scale).round();
            let scope_h = (SCOPE_BAR_HEIGHT * scale).round();
            let footer_h = (FOOTER_HEIGHT * scale).round();
            let row_h = (34.0 * scale).round();
            let (top, list_h) = palette_vertical_budget(300.0, search_h, scope_h, footer_h, row_h);
            let bottom = top + search_h + scope_h + footer_h + 3.0 + list_h;
            assert!(top >= 8.0, "font {font_size}: top {top}");
            assert!(bottom <= 300.0, "font {font_size}: bottom {bottom} > 300");
            assert!(list_h >= row_h, "font {font_size}: list_h {list_h} < row_h {row_h}");
        }
    }
}
