use crate::protocol::{QuickTerminalTarget, TerminalInfo};
use crate::state::{AppState, ConnectionState};
use std::collections::{HashMap, HashSet};

impl QuickTerminalTarget {
    pub fn new(workspace: &str) -> Self {
        // Stable FNV-1a ID so the daemon can find the same shell after a UI restart.
        let hash = workspace
            .bytes()
            .fold(0xcbf29ce484222325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
        Self {
            workspace: workspace.to_owned(),
            id: format!("tpui-quick-{hash:016x}"),
        }
    }

    pub fn allows_tab(&self, id: &str) -> bool {
        !id.starts_with("tpui-quick-") || id == self.id
    }
}

#[derive(Default)]
pub struct QuickTerminal {
    open: Option<QuickTerminalTarget>,
    pending: HashSet<String>,
    /// Daemon-assigned Quick Terminal IDs per workspace/folder for daemons without `terminalCreateWithId`.
    known_ids: HashMap<String, String>,
    error: Option<String>,
    previous_focus: Option<egui::Id>,
}

impl QuickTerminal {
    pub fn open_id(&self) -> Option<&str> {
        self.open.as_ref().map(|target| target.id.as_str())
    }

    pub fn hide(&mut self) {
        self.open = None;
        self.error = None;
        self.previous_focus = None;
    }

    pub fn disconnect(&mut self) {
        self.hide();
        self.pending.clear();
        self.known_ids.clear();
    }

    pub fn closed(&mut self, id: &str) {
        self.known_ids.retain(|_, known| known != id);
        if self.open_id() == Some(id) {
            self.hide();
        }
    }

    pub fn created(&mut self, target: &QuickTerminalTarget, result: &Result<TerminalInfo, String>) {
        self.pending.remove(&target.workspace);
        if let Ok(terminal) = result {
            self.known_ids
                .insert(target.workspace.clone(), terminal.id.clone());
            if let Some(open) = &mut self.open
                && open.workspace == target.workspace
            {
                if open.id.is_empty() {
                    open.id = terminal.id.clone();
                }
                self.error = None;
            }
        } else if let Err(error) = result
            && self.open.as_ref().is_some_and(|open| open.workspace == target.workspace)
        {
            self.error = (error != "terminal_id_in_use").then(|| error.clone());
        }
    }
}

fn current_scope(state: &AppState) -> Option<(String, String)> {
    let cwd = state
        .terminal_tabs
        .cwd
        .clone()
        .or_else(|| state.selected_directory().map(str::to_owned))?;
    let scope = state
        .selected_workspace_id
        .clone()
        .unwrap_or_else(|| cwd.clone());
    Some((scope, cwd))
}

fn is_backtick_key(key: egui::Key, physical_key: Option<egui::Key>) -> bool {
    key == egui::Key::Backtick || physical_key == Some(egui::Key::Backtick)
}

pub fn handle_shortcut(ctx: &egui::Context, state: &mut AppState) {
    let usable = cfg!(tpui_ghostty)
        && matches!(state.connection, ConnectionState::Connected(_))
        && state
            .config
            .builtin_plugin_uis
            .uses_builtin_for("quick-terminal");
    let scope_cwd = current_scope(state);
    if !usable
        || state
            .quick_terminal
            .open
            .as_ref()
            .is_some_and(|target| scope_cwd.as_ref().map(|(s, _)| s) != Some(&target.workspace))
    {
        state.quick_terminal.hide();
    }
    if !usable
        || state.command_center.open
        || state.yolo_confirm_open
        || state.archive_question.is_some()
        || egui::Popup::is_any_open(ctx)
    {
        return;
    }
    let Some((scope, cwd)) = scope_cwd else {
        return;
    };
    let is_open = state.quick_terminal.open.is_some();
    // A text field and the shell of a terminal tab keep plain backtick/tilde.
    let typing = ctx.text_edit_focused()
        || (!is_open && state.terminal_has_focus(ctx));
    let pressed = ctx.input_mut(|input| {
        let mut pressed = false;
        let old = std::mem::take(&mut input.events);
        input.events.reserve(old.len());
        let mut i = 0;
        while i < old.len() {
            match &old[i] {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat,
                    modifiers,
                } if is_backtick_key(*key, *physical_key) => {
                    let chord = modifiers.command_only()
                        || (modifiers.command && modifiers.shift && !modifiers.alt);
                    // Plain ` toggles open/closed; Shift+` (~) opens when closed while staying
                    // available for paths like `cd ~` inside an open Quick Terminal.
                    let plain = !typing
                        && (modifiers.is_none() || (!is_open && modifiers.shift_only()));
                    if chord || plain {
                        pressed |= !repeat;
                        // Drop the paired Event::Text emitted immediately after this key press.
                        if matches!(old.get(i + 1), Some(egui::Event::Text(_))) {
                            i += 2;
                        } else {
                            i += 1;
                        }
                        continue;
                    }
                }
                egui::Event::Text(text)
                    if !typing && (text == "`" || (!is_open && text == "~")) =>
                {
                    pressed = true;
                    i += 1;
                    continue;
                }
                _ => {}
            }
            input.events.push(old[i].clone());
            i += 1;
        }
        pressed
    });
    if !pressed {
        return;
    }

    if is_open {
        let focus = state.quick_terminal.previous_focus;
        state.quick_terminal.hide();
        ctx.memory_mut(|memory| {
            if let Some(id) = state.terminal_dock.focus {
                memory.surrender_focus(id);
            }
            if let Some(id) = focus {
                memory.request_focus(id);
            }
        });
        return;
    }

    let target = if state.features().terminal_create_with_id {
        QuickTerminalTarget::new(&scope)
    } else {
        let existing_id = state
            .quick_terminal
            .known_ids
            .get(&scope)
            .filter(|id| state.terminal_tabs.entries.iter().any(|t| &t.id == *id))
            .cloned()
            .or_else(|| {
                state
                    .terminal_tabs
                    .entries
                    .iter()
                    .find(|t| t.name == "Quick Terminal")
                    .map(|t| t.id.clone())
            })
            .unwrap_or_default();
        QuickTerminalTarget {
            workspace: scope.clone(),
            id: existing_id,
        }
    };
    state.quick_terminal.previous_focus = ctx.memory(|memory| memory.focused());
    state.quick_terminal.open = Some(target.clone());
    let exists = !target.id.is_empty()
        && state
            .terminal_tabs
            .entries
            .iter()
            .any(|terminal| terminal.id == target.id);
    if !exists && state.quick_terminal.pending.insert(target.workspace.clone()) {
        let colors = crate::protocol::TerminalColors::from(&state.palette);
        let workspace = state
            .selected_workspace_id
            .clone()
            .filter(|id| state.workspaces.contains_key(id));
        state.send_cmd(crate::client::UiCommand::CreateTerminal {
            cwd,
            workspace,
            rows: 24,
            cols: 80,
            colors,
            quick: Some(target),
        });
    }
}

#[cfg(tpui_ghostty)]
pub fn show(ctx: &egui::Context, state: &mut AppState, card: egui::Rect) {
    let Some(target) = state.quick_terminal.open.clone() else {
        return;
    };
    if current_scope(state).as_ref().map(|(s, _)| s) != Some(&target.workspace) {
        state.quick_terminal.hide();
        return;
    }
    let size = egui::vec2(card.width(), card.height() * 0.55);
    if size.x < 20.0 || size.y < 20.0 {
        return;
    }
    let palette = state.palette;
    egui::Area::new(egui::Id::unique("quick_terminal"))
        .order(egui::Order::Foreground)
        .fixed_pos(card.min)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.surface0)
                .stroke(egui::Stroke::new(1.0, palette.border))
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.set_min_size(size - egui::Vec2::splat(2.0));
                    ui.set_max_size(size - egui::Vec2::splat(2.0));
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                    if !target.id.is_empty()
                        && state
                            .terminal_tabs
                            .entries
                            .iter()
                            .any(|terminal| terminal.id == target.id)
                    {
                        super::terminal::show_session(ui, state, target.id);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                state
                                    .quick_terminal
                                    .error
                                    .as_deref()
                                    .unwrap_or("Opening the Quick Terminal"),
                            );
                        });
                    }
                });
        });
}

#[cfg(not(tpui_ghostty))]
pub fn show(_: &egui::Context, _: &mut AppState, _: egui::Rect) {}

#[cfg(all(test, tpui_ghostty))]
mod tests {
    use super::*;
    use crate::client::{DaemonClientHandle, DaemonEvent, UiCommand};
    use crate::protocol::{ServerFeatures, ServerInfo};
    use crate::state::{ConnectionState, TerminalTabs};

    #[test]
    fn quick_terminal_docks_and_reopens_the_same_workspace_shell() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let (cmd_tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        state.client = Some(DaemonClientHandle { cmd_tx, event_rx });
        state.connection = ConnectionState::Connected(ServerInfo {
            features: ServerFeatures {
                terminal_create_with_id: true,
                ..Default::default()
            },
            ..Default::default()
        });
        let select = |state: &mut AppState, workspace: &str| {
            state.selected_workspace_id = Some(workspace.into());
            state.terminal_tabs = TerminalTabs {
                workspace: Some(workspace.into()),
                cwd: Some("/tmp/repo".into()),
                ..Default::default()
            };
        };
        let press = |state: &mut AppState| {
            let raw = egui::RawInput {
                events: vec![
                    egui::Event::Key {
                        key: egui::Key::Backtick,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::Text("`".into()),
                ],
                ..Default::default()
            };
            ctx.run_pass(raw, |ctx| {
                handle_shortcut(ctx, state);
                assert!(ctx.input(|input| input.events.is_empty()));
            })
            .textures_delta
            .clear();
            ctx.run_pass(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Backtick,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |_| {},
            )
            .textures_delta
            .clear();
        };
        select(&mut state, "first");
        press(&mut state);
        let UiCommand::CreateTerminal {
            cwd,
            quick: Some(target),
            ..
        } = commands.try_recv().unwrap()
        else {
            panic!("expected a Quick Terminal creation request");
        };
        assert_eq!(cwd, "/tmp/repo");
        assert_eq!(target.workspace, "first");

        // Dock while the daemon is still starting the PTY.
        press(&mut state);
        assert_eq!(state.quick_terminal.open_id(), None);
        events
            .send(DaemonEvent::TerminalCreated {
                cwd,
                quick: Some(target.clone()),
                result: Ok(TerminalInfo {
                    id: target.id.clone(),
                    ..Default::default()
                }),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.terminal_tabs.entries[0].id, target.id);
        press(&mut state);
        assert_eq!(state.quick_terminal.open_id(), Some(target.id.as_str()));
        assert!(commands.try_recv().is_err());

        select(&mut state, "second");
        press(&mut state);
        let UiCommand::CreateTerminal {
            quick: Some(second),
            ..
        } = commands.try_recv().unwrap()
        else {
            panic!("expected a separate workspace terminal");
        };
        assert_eq!(second.workspace, "second");
        assert_ne!(second.id, target.id);
    }

    #[test]
    fn tilde_opens_quick_terminal_without_workspace_or_create_with_id_and_stays_usable_inside() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let (cmd_tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        state.client = Some(DaemonClientHandle { cmd_tx, event_rx });
        state.connection = ConnectionState::Connected(ServerInfo {
            features: ServerFeatures {
                terminal_create_with_id: false,
                ..Default::default()
            },
            ..Default::default()
        });
        state.selected_workspace_id = None;
        state.terminal_tabs = TerminalTabs {
            workspace: None,
            cwd: Some("/tmp/standalone".into()),
            ..Default::default()
        };

        // Shift+Backtick (~) opens the Quake terminal when no textbox is focused.
        let tilde = egui::RawInput {
            events: vec![
                egui::Event::Key {
                    key: egui::Key::Backtick,
                    physical_key: Some(egui::Key::Backtick),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::SHIFT,
                },
                egui::Event::Text("~".into()),
            ],
            ..Default::default()
        };
        ctx.run_pass(tilde.clone(), |ctx| {
            handle_shortcut(ctx, &mut state);
            assert!(ctx.input(|input| input.events.is_empty()));
        })
        .textures_delta
        .clear();
        let UiCommand::CreateTerminal {
            cwd,
            workspace,
            quick: Some(target),
            ..
        } = commands.try_recv().unwrap()
        else {
            panic!("expected CreateTerminal for quick terminal");
        };
        assert_eq!(cwd, "/tmp/standalone");
        assert_eq!(workspace, None);
        assert!(target.id.is_empty());

        events
            .send(DaemonEvent::TerminalCreated {
                cwd,
                quick: Some(target),
                result: Ok(TerminalInfo {
                    id: "term_daemon_1".into(),
                    name: "Quick Terminal".into(),
                    ..Default::default()
                }),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.quick_terminal.open_id(), Some("term_daemon_1"));

        // While open, Shift+Backtick (~) is passed through so the user can type `cd ~`.
        ctx.run_pass(tilde, |ctx| {
            handle_shortcut(ctx, &mut state);
            assert_eq!(ctx.input(|input| input.events.len()), 2);
        })
        .textures_delta
        .clear();
        assert_eq!(state.quick_terminal.open_id(), Some("term_daemon_1"));
    }
}
