use super::{ActiveView, AppState, ConnectionState};
use crate::client::{TerminalSlot, UiCommand};
use crate::protocol::TerminalInfo;
use crate::tabs_layout::PaneContent;
#[cfg(tpui_ghostty)]
use std::collections::HashMap;
use std::collections::HashSet;

#[derive(Default)]
pub struct TerminalTabs {
    pub workspace: Option<String>,
    pub cwd: Option<String>,
    pub listed: bool,
    pub entries: Vec<TerminalInfo>,
    pub selected: Option<String>,
    pub creating: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct TerminalDock {
    pub generation: u64,
    pub observing: Option<String>,
    pub ready: bool,
    pub error: Option<String>,
    pub size: Option<(u16, u16)>,
    pub anchor: Option<(u16, u16)>,
    pub wheel_remainder: f32,
    /// The mouse button that a program in the terminal was told about.
    pub mouse_button: Option<egui::PointerButton>,
    pub mouse_cell: Option<(u16, u16)>,
    pub focus: Option<egui::Id>,
    /// Whether this split terminal pane was active on the previous frame (for focus transitions).
    pub was_active: bool,
    /// The next size and colours that go to the daemon take the terminal over.
    pub claim: bool,
    pub window_focused: bool,
    /// When the last key went to the terminal, in seconds.
    pub typed_at: f64,
    /// The colours that the daemon has from this window.
    pub colors: Option<crate::protocol::TerminalColors>,
    /// Keys whose press was sent to the terminal, so releases match under Kitty report-events.
    pub held_keys: Vec<egui::Key>,
    /// What was typed before the daemon sent the terminal. The shell gets it afterwards.
    pub typed_ahead: Vec<egui::Event>,
    /// The terminal that `grid` shows. It stays there until the daemon has sent it again.
    pub shown: Option<String>,
    #[cfg(tpui_ghostty)]
    pub grid: Option<crate::terminal::Terminal>,
    /// What the daemon has sent so far of a screen that takes the place of `grid`.
    #[cfg(tpui_ghostty)]
    pub incoming: Option<crate::terminal::Terminal>,
    #[cfg(tpui_ghostty)]
    pub kitty_textures: HashMap<(u32, u64), (egui::TextureHandle, [u32; 2])>,
    #[cfg(tpui_ghostty)]
    pub kitty_storage_gen: u64,
}

impl AppState {
    pub fn sync_terminal_tabs(&mut self) {
        if !cfg!(tpui_ghostty) || !matches!(self.connection, ConnectionState::Connected(_)) {
            return;
        }
        let cwd = self.selected_directory().map(str::to_owned);
        let workspace = self.selected_workspace_id.clone();
        if self.terminal_tabs.cwd != cwd || self.terminal_tabs.workspace != workspace {
            self.observe_terminal(false, None, 24, 80);
            let split_ids: Vec<u64> = self.split_terminal_docks.keys().copied().collect();
            for pid in split_ids {
                self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
            }
            self.split_terminal_docks.clear();
            self.pending_terminal_pane = None;
            self.quick_terminal.leave();
            if cwd.is_none() && self.terminal_tabs.listed {
                self.send_cmd(UiCommand::WatchTerminals(None));
            }
            self.terminal_tabs = TerminalTabs {
                workspace,
                cwd: cwd.clone(),
                ..TerminalTabs::default()
            };
        }
        if !self.terminal_tabs.listed && let Some(cwd) = cwd {
            self.terminal_tabs.listed = true;
            self.terminal_tabs.error = None;
            let workspace = self.terminal_tabs.workspace.clone();
            self.send_cmd(UiCommand::WatchTerminals(Some((cwd, workspace))));
        }
        if self.active_view != ActiveView::Terminal && self.terminal_dock.observing.is_some() {
            self.observe_terminal(false, None, 24, 80);
        }
        let active_split_terminal_panes: HashSet<u64> = if self.active_view == ActiveView::Conversation {
            self.split_layout
                .as_ref()
                .map(|layout| {
                    layout
                        .pane_ids()
                        .into_iter()
                        .filter(|pid| layout.content_of_pane(*pid).is_some_and(PaneContent::is_terminal))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        let stale_panes: Vec<u64> = self
            .split_terminal_docks
            .keys()
            .copied()
            .filter(|pid| !active_split_terminal_panes.contains(pid))
            .collect();
        for pid in stale_panes {
            if self
                .split_terminal_docks
                .get(&pid)
                .is_some_and(|d| d.observing.is_some())
            {
                self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
            }
            self.split_terminal_docks.remove(&pid);
        }
        if !self.quick_terminal.is_visible() && self.quick_terminal.dock.observing.is_some() {
            self.observe_terminal(true, None, 24, 80);
        }
    }

    /// The terminals with a tab. The Quick Terminal has a place of its own, unless it is turned off.
    pub fn tab_terminals(&self) -> impl Iterator<Item = &crate::protocol::TerminalInfo> {
        let apart = self.config.builtin_plugin_uis.uses_builtin_for("quick-terminal");
        self.terminal_tabs.entries.iter().filter(move |terminal| !apart || !self.quick_terminal.owns(terminal))
    }

    pub fn open_terminal_tabs(&mut self) {
        self.active_view = ActiveView::Terminal;
        self.sync_terminal_tabs();
    }

    pub(super) fn remove_terminal_tab(&mut self, id: &str) {
        let Some(index) = self.terminal_tabs.entries.iter().position(|terminal| terminal.id == id) else {
            return;
        };
        let tab = self.tab_terminals().position(|terminal| terminal.id == id);
        self.terminal_tabs.entries.remove(index);
        self.quick_terminal.closed(id);
        if self.terminal_tabs.selected.as_deref() == Some(id) {
            let next = tab.and_then(|at| self.tab_terminals().nth(at)).or_else(|| self.tab_terminals().last());
            self.terminal_tabs.selected = next.map(|tab| tab.id.clone());
        }
        for quick in [false, true] {
            if self.dock_mut(quick).observing.as_deref() == Some(id) {
                self.observe_terminal(quick, None, 24, 80);
            }
        }
        let split_panes: Vec<u64> = self
            .split_terminal_docks
            .iter()
            .filter_map(|(pid, dock)| (dock.observing.as_deref() == Some(id)).then_some(*pid))
            .collect();
        for pid in split_panes {
            self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
            self.split_terminal_docks.remove(&pid);
        }
        if let Some(mut layout) = self.split_layout.take() {
            let mut remaining_single = None;
            let mut keep_split = true;
            while let Some(pane_id) = layout.pane_for_terminal(id) {
                if let Some(rem) = layout.close_pane_content(pane_id) {
                    keep_split = false;
                    remaining_single = rem;
                    break;
                }
            }
            if keep_split {
                self.split_layout = Some(layout);
                self.sync_selection_to_active_pane();
            } else if let Some(content) = remaining_single {
                self.open_single_content(content);
            }
        }
    }

    pub fn create_terminal_tab(&mut self) {
        self.sync_terminal_tabs();
        if !self.terminal_tabs.creating
            && let Some(cwd) = self.terminal_tabs.cwd.clone()
        {
            self.quick_terminal.hide();
            self.active_view = ActiveView::Terminal;
            self.terminal_tabs.creating = true;
            self.terminal_tabs.error = None;
            // The daemon rejects unknown workspace IDs and looks up workspaces by folder.
            let workspace = self.terminal_tabs.workspace.clone().filter(|id| self.workspaces.contains_key(id));
            let colors = crate::protocol::TerminalColors::from(&self.terminal_palette());
            self.send_cmd(UiCommand::CreateTerminal { cwd, workspace, rows: 24, cols: 80, colors, quick: None });
        }
    }

    /// Resolves the active terminal color scheme (independent of the app theme unless `MatchApp`).
    pub fn terminal_palette(&self) -> crate::theme::TerminalPalette {
        crate::theme::TerminalPalette::resolve(self.config.terminal_theme, &self.palette)
    }

    pub fn terminal_has_focus(&self, ctx: &egui::Context) -> bool {
        let has_focus = |dock: &TerminalDock| dock.focus.is_some_and(|id| ctx.memory(|memory| memory.has_focus(id)));
        let split_focused = self.is_split_visible()
            && self
                .split_layout
                .as_ref()
                .filter(|layout| layout.active_content().is_some_and(PaneContent::is_terminal))
                .and_then(|layout| self.split_terminal_docks.get(&layout.active_pane))
                .is_some_and(has_focus);
        (self.active_view == ActiveView::Terminal && has_focus(&self.terminal_dock)
            || split_focused
            || self.quick_terminal.open_id().is_some() && has_focus(&self.quick_terminal.dock))
            && !egui::Popup::is_any_open(ctx)
    }

    /// The dock of the Quick Terminal, or of the terminal tabs.
    pub fn dock_mut(&mut self, quick: bool) -> &mut TerminalDock {
        if quick { &mut self.quick_terminal.dock } else { &mut self.terminal_dock }
    }

    /// Returns the mutable `TerminalDock` for any terminal slot (Main, Quick, or SplitPane).
    pub fn dock_for_slot_mut(&mut self, slot: TerminalSlot) -> &mut TerminalDock {
        match slot {
            TerminalSlot::Main => &mut self.terminal_dock,
            TerminalSlot::Quick => &mut self.quick_terminal.dock,
            TerminalSlot::SplitPane(pane_id) => self.split_terminal_docks.entry(pane_id).or_default(),
        }
    }

    pub(super) fn slot_for_terminal_generation(&self, generation: u64) -> Option<TerminalSlot> {
        if generation == 0 {
            return None;
        }
        if self.quick_terminal.dock.generation == generation {
            return Some(TerminalSlot::Quick);
        }
        if self.terminal_dock.generation == generation {
            return Some(TerminalSlot::Main);
        }
        self.split_terminal_docks
            .iter()
            .find_map(|(&pane_id, dock)| {
                (dock.generation == generation).then_some(TerminalSlot::SplitPane(pane_id))
            })
    }

    pub fn observe_terminal_slot(
        &mut self,
        slot: TerminalSlot,
        terminal_id: Option<String>,
        rows: u16,
        cols: u16,
    ) {
        self.next_terminal_generation = self
            .next_terminal_generation
            .max(self.terminal_dock.generation)
            .max(self.quick_terminal.dock.generation)
            .wrapping_add(1)
            .max(1);
        let generation = self.next_terminal_generation;
        let quick = slot == TerminalSlot::Quick;
        let dock = self.dock_for_slot_mut(slot);
        let old = std::mem::take(dock);
        // The Quick Terminal comes down again with what it showed.
        let hides = quick && terminal_id.is_none();
        #[cfg(tpui_ghostty)]
        let known = old.grid.filter(|_| hides || old.shown == terminal_id);
        *dock = TerminalDock {
            generation,
            observing: terminal_id.clone(),
            size: terminal_id.as_ref().map(|_| (rows, cols)),
            // Show empty screen until daemon replies so typing routes here.
            #[cfg(tpui_ghostty)]
            grid: known.or_else(|| terminal_id.as_ref().and_then(|_| crate::terminal::Terminal::new(rows, cols))),
            shown: if hides { old.shown } else { terminal_id.clone() },
            ..TerminalDock::default()
        };
        self.send_cmd(UiCommand::ObserveTerminal { slot, terminal_id, generation, rows, cols });
    }

    pub fn observe_terminal(&mut self, quick: bool, terminal_id: Option<String>, rows: u16, cols: u16) {
        let slot = if quick { TerminalSlot::Quick } else { TerminalSlot::Main };
        self.observe_terminal_slot(slot, terminal_id, rows, cols);
    }

    pub(super) fn apply_terminal_frame(&mut self, generation: u64, frame: crate::protocol::TerminalFrame) {
        #[cfg(not(tpui_ghostty))]
        let _ = (generation, frame);

        #[cfg(tpui_ghostty)]
        {
            use crate::protocol::TerminalFrame::*;
            let Some(slot) = self.slot_for_terminal_generation(generation) else {
                return;
            };
            let is_split = matches!(slot, TerminalSlot::SplitPane(_));
            let dock = self.dock_for_slot_mut(slot);
            if generation != dock.generation {
                return;
            }
            let mut reply_cmd = None;
            match frame {
                ReplayBegin { rows, cols } => {
                    dock.ready = false;
                    dock.error = None;
                    dock.incoming = crate::terminal::Terminal::new(rows, cols);
                    if dock.incoming.is_none() {
                        dock.grid = None;
                        dock.error = Some("Could not initialize Ghostty".into());
                    }
                }
                Restore(data) => {
                    let (rows, cols) = dock.size.unwrap_or((24, 80));
                    dock.anchor = None;
                    dock.held_keys.clear();
                    dock.kitty_textures.clear();
                    dock.kitty_storage_gen = 0;
                    dock.grid = crate::terminal::Terminal::new(rows, cols);
                    if let Some(grid) = &mut dock.grid {
                        grid.write(&data);
                        dock.ready = true;
                    } else {
                        dock.error = Some("Could not initialize Ghostty".into());
                    }
                }
                ReplayData(data) => {
                    if let Some(grid) = &mut dock.incoming {
                        grid.write(&data);
                    }
                }
                Output(data) => {
                    let reply = if let Some(grid) = dock.incoming.as_mut().or(dock.grid.as_mut()) {
                        if dock.ready {
                            grid.write_live(&data)
                        } else {
                            grid.write(&data);
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    if !reply.is_empty()
                        && let Some(terminal_id) = dock.observing.clone()
                    {
                        reply_cmd = Some(UiCommand::SendTerminalInput {
                            terminal_id,
                            data: reply,
                        });
                    }
                }
                ReplayEnd => {
                    if let Some(grid) = dock.incoming.take() {
                        dock.anchor = None;
                        dock.held_keys.clear();
                        dock.kitty_textures.clear();
                        dock.kitty_storage_gen = 0;
                        dock.grid = Some(grid);
                    }
                    dock.ready = dock.grid.is_some();
                }
            }
            if let Some(cmd) = reply_cmd {
                self.send_cmd(cmd);
            }
            if is_split {
                self.changes.pane(crate::pane::Pane::Conversation);
            }
        }
    }
}
