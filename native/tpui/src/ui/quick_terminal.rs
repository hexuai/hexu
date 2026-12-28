use crate::protocol::{QuickTerminalTarget, TerminalInfo};
use crate::state::AppState;
use std::collections::HashSet;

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
    }

    pub fn closed(&mut self, id: &str) {
        if self.open_id() == Some(id) {
            self.hide();
        }
    }

    pub fn created(&mut self, target: &QuickTerminalTarget, result: &Result<TerminalInfo, String>) {
        self.pending.remove(&target.id);
        if self.open.as_ref() == Some(target) {
            self.error = result.as_ref().err().cloned();
        }
    }
}

pub fn handle_shortcut(ctx: &egui::Context, state: &mut AppState) {
    let usable = cfg!(tpui_ghostty)
        && state
            .config
            .builtin_plugin_uis
            .uses_builtin_for("quick-terminal")
        && state.features().terminal_create_with_id;
    if !usable
        || state
            .quick_terminal
            .open
            .as_ref()
            .is_some_and(|target| state.selected_workspace_id.as_ref() != Some(&target.workspace))
    {
        state.quick_terminal.hide();
    }
    if !usable
        || state.command_center.open
        || state.yolo_confirm_open
        || egui::Popup::is_any_open(ctx)
    {
        return;
    }
    let (Some(workspace), Some(cwd)) = (
        &state.selected_workspace_id,
        state.terminal_tabs.cwd.clone(),
    ) else {
        return;
    };
    // A text field and the shell of a terminal tab keep a plain backtick.
    let typing = ctx.text_edit_focused()
        || (state.quick_terminal.open_id().is_none() && state.terminal_has_focus(ctx));
    let pressed = ctx.input_mut(|input| {
        let mut backtick = false;
        let mut pressed = false;
        input.events.retain(|event| {
            if let egui::Event::Key {
                key: egui::Key::Backtick,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
                && (modifiers.command_only() || (modifiers.is_none() && !typing))
            {
                backtick = true;
                pressed |= !repeat;
                return false;
            }
            true
        });
        if backtick {
            input
                .events
                .retain(|event| !matches!(event, egui::Event::Text(text) if text == "`"));
        }
        pressed
    });
    if !pressed {
        return;
    }

    if state.quick_terminal.open_id().is_some() {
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

    let target = QuickTerminalTarget::new(workspace);
    state.quick_terminal.previous_focus = ctx.memory(|memory| memory.focused());
    state.quick_terminal.open = Some(target.clone());
    if !state
        .terminal_tabs
        .entries
        .iter()
        .any(|terminal| terminal.id == target.id)
        && state.quick_terminal.pending.insert(target.id.clone())
    {
        let colors = crate::protocol::TerminalColors::from(&state.palette);
        state.send_cmd(crate::client::UiCommand::CreateTerminal {
            cwd,
            workspace: Some(target.workspace.clone()),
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
    if state.selected_workspace_id.as_ref() != Some(&target.workspace) {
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
                    if state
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
}
