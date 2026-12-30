use crate::cua::{
    CuaStatus, CuaTarget, CursorReducedMotion, EffectiveTarget, PrivateDesktopIsolation,
    PrivateDesktopState, TargetScope, WorkspaceShareMode,
};
use crate::icons::Icon;
use crate::pane::Pane;
use crate::session::kept_scroll;
use crate::state::{AppState, ConnectionState};
use crate::theme::{Palette, ui_font, ui_mono, ui_row};
use crate::ui::explorer::{MARGIN, show_waiting, tab_scroll};
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, MenuRow, TextButton, Tone, badge, card, checkbox, command_box,
    confirm_removal, copy_button, empty_state, fold_row, hairline, menu_row, menu_row_height, middle_elided_galley, muted,
    notice, paint_cached_text, paint_icon, paint_truncated_text, segmented_control, text_field, tooltip,
};
use egui::{
    Align, Align2, Layout, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2,
};
use fastframe_fonts::Weight;
use serde_json::json;

/// Short label describing the CUA state for split pane headers and drag ghosts.
pub(crate) fn cua_pane_title(state: &AppState) -> String {
    match state.cua.status.as_ref() {
        Some(status) if status.takeover.paused => "CUA · Paused".to_owned(),
        Some(status) => match status.resolution.effective {
            EffectiveTarget::ThisComputer => "CUA · Local".to_owned(),
            EffectiveTarget::PrivateDesktop => "CUA · Desktop".to_owned(),
            EffectiveTarget::Off | EffectiveTarget::Unavailable | EffectiveTarget::Unknown => {
                "CUA".to_owned()
            }
        },
        None => "CUA".to_owned(),
    }
}

pub fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    show_in_pane(ui, state, p, None);
}

pub fn show_in_pane(ui: &mut Ui, state: &mut AppState, p: &Palette, pane_id: Option<u64>) {
    if !matches!(state.connection, ConnectionState::Connected(_)) {
        show_waiting(ui, p, &state.connection, "Loading CUA status");
        return;
    }
    if !state.cua_available() {
        empty_state(
            ui,
            p,
            Icon::Monitor,
            "CUA driver plugin unavailable",
            "Install and enable the cua-driver plugin on the connected daemon.",
            None,
        );
        return;
    }

    if let Some(reason) = state.cua.error.clone() {
        if empty_state(
            ui,
            p,
            Icon::CircleAlert,
            "CUA unavailable",
            &reason,
            Some(TextButton::new(ButtonKind::Secondary, "Retry")),
        ) {
            state.cua.refresh = true;
            state.changes.pane(Pane::Explorer);
            if pane_id.is_some() {
                state.changes.pane(Pane::Conversation);
            }
            ui.ctx().request_repaint();
        }
        return;
    }

    let Some(status) = state.cua.status.clone() else {
        show_waiting(ui, p, &state.connection, "Loading CUA status");
        return;
    };

    let mut commands = Vec::new();
    let busy = state.cua.pending_call.is_some();

    let key = match pane_id {
        Some(pid) => format!(
            "cua/pane/{pid}/{}/{}",
            status.workspace_id.as_deref().unwrap_or("global"),
            status.agent_id.as_deref().unwrap_or("none"),
        ),
        None => format!(
            "cua/{}/{}",
            status.workspace_id.as_deref().unwrap_or("global"),
            status.agent_id.as_deref().unwrap_or("none"),
        ),
    };

    let mut render_body = |ui: &mut Ui| {
        egui::Frame::new()
            .inner_margin(MARGIN as i8)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);

                if status.takeover.paused {
                    show_takeover_banner(ui, state, p, &status, busy, &mut commands);
                }

                if let Some(err) = state.cua.action_error.clone() {
                    notice(ui, p, Icon::CircleAlert, Tone::Danger, &err);
                } else if let Some(msg) = state.cua.notice.clone() {
                    notice(ui, p, Icon::Info, Tone::Info, &msg);
                }

                show_target_card(ui, state, p, &status, busy, &mut commands);
                show_local_card(ui, state, p, &status, busy, &mut commands);
                show_private_desktop_card(ui, state, p, &status, busy, &mut commands);
                show_preview_card(ui, state, p, busy, &mut commands);
                show_diagnostics_card(ui, state, p, &status, busy, pane_id, &mut commands);
            });
    };

    let area = ScrollArea::vertical().auto_shrink([false, false]);
    if pane_id.is_some() {
        kept_scroll(ui, &key, area, |ui, area| area.show(ui, &mut render_body));
    } else {
        tab_scroll(ui, &key, area, |ui, area| area.show(ui, &mut render_body));
    }

    for cmd in commands {
        state.send_cmd(cmd);
        state.changes.pane(Pane::Explorer);
        state.changes.pane(Pane::Composer);
        if pane_id.is_some() || state.is_split_showing_cua() {
            state.changes.pane(Pane::Conversation);
        }
    }
}

/// The title of a card, with `end` at its right.
fn heading(ui: &mut Ui, p: &Palette, icon: Option<Icon>, title: &str, end: impl FnOnce(&mut Ui)) {
    let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), ui_row(24.0)));
    let mut slot = ui.new_child(
        UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)),
    );
    end(&mut slot);
    // A button is higher than the row and makes it grow.
    let rect = rect.union(slot.min_rect());
    ui.advance_cursor_after_rect(rect);
    let cy = rect.center().y;
    let mut left = rect.left();
    if let Some(icon) = icon {
        paint_icon(ui, icon, Pos2::new(left + 8.0, cy), 16.0, p.foreground);
        left += 24.0;
    }
    let room = slot.min_rect().left() - 8.0 - left;
    paint_truncated_text(ui.painter(), left, cy, room, title, ui_font(Weight::SemiBold, 13.0), p.foreground);
}

/// A row with `label` at its left and `control` at its right.
fn option_row(ui: &mut Ui, p: &Palette, label: &str, control: impl FnOnce(&mut Ui)) {
    let size = Vec2::new(ui.available_width(), ui_row(CONTROL_HEIGHT));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let font = ui_font(Weight::Regular, 13.0);
    let text = paint_cached_text(
        ui.painter(), rect.left_center(), Align2::LEFT_CENTER, label, font, p.foreground_muted,
    );
    let area = rect.with_min_x(text.right() + 8.0);
    let mut slot = ui.new_child(
        UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)),
    );
    control(&mut slot);
}

/// Shows a hint of the daemon, with a button that copies the command which it ends with.
fn show_hint(ui: &mut Ui, p: &Palette, hint: &str) {
    match command_at_end(hint) {
        Some((text, command)) => {
            ui.label(muted(p, text));
            command_box(ui, p, command);
        }
        None => show_note(ui, p, hint),
    }
}

/// Splits "Pull the image first: `podman pull image`." into its text and its command.
fn command_at_end(hint: &str) -> Option<(&str, &str)> {
    let (text, rest) = hint.split_once('`')?;
    let command = rest.trim_end_matches('.').strip_suffix('`')?;
    let is_command = command.contains(' ') && !command.contains('`');
    is_command.then(|| (text.trim_end().trim_end_matches(':'), command))
}

/// Shows a text of the daemon, which puts names and commands in backticks.
fn show_note(ui: &mut Ui, p: &Palette, text: &str) {
    let style = crate::markdown::MdStyle { font_size: 13.0, code_font_size: 12.0, muted: true };
    let doc = super::detail_render::cached_markdown_doc(text);
    let mut doc = doc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    ui.push_id(text, |ui| doc.render(ui, p, style, None));
}

/// A path on one line, cut in its middle, with a button that copies it.
fn path_row(ui: &mut Ui, p: &Palette, label: &str, copy: &str, path: &str) {
    option_row(ui, p, label, |ui| {
        copy_button(ui, p, copy, path);
        let room = ui.available_width();
        let text = middle_elided_galley(ui.painter(), path, ui_mono(11.5), p.foreground, room);
        let shown = ui.add(egui::Label::new(text).selectable(true));
        tooltip(shown, p, path, None);
    });
}

fn show_takeover_banner(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    status: &CuaStatus,
    busy: bool,
    commands: &mut Vec<crate::client::UiCommand>,
) {
    card(ui, p, |ui| {
        heading(ui, p, Some(Icon::CirclePause), "You have control", |ui| {
            badge(ui, p, Tone::Warning, "Paused");
        });
        let detail = match &status.takeover.paused_by {
            Some(who) => format!("Paused by {who}. Agent screen actions are blocked until you hand control back."),
            None => "Agent screen actions are paused until you hand control back.".to_owned(),
        };
        ui.label(muted(p, detail));
        ui.add_enabled_ui(!busy, |ui| {
            if TextButton::new(ButtonKind::Primary, "Hand back")
                .icon(Icon::Play)
                .show(ui, p)
                .clicked()
            {
                commands.push(state.cua.control("release_control"));
            }
        });
    });
}

fn show_target_card(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    status: &CuaStatus,
    busy: bool,
    commands: &mut Vec<crate::client::UiCommand>,
) {
    card(ui, p, |ui| {
        heading(ui, p, None, "Where this agent works", |ui| {
            let effective = status.resolution.effective;
            let tone = match effective {
                EffectiveTarget::Off | EffectiveTarget::Unknown => Tone::Neutral,
                EffectiveTarget::ThisComputer | EffectiveTarget::PrivateDesktop => Tone::Success,
                EffectiveTarget::Unavailable => Tone::Danger,
            };
            // The marked row below says the same, unless the choice is left to the driver.
            if effective.label() != status.resolution.requested.label() {
                badge(ui, p, tone, effective.label());
            }
        });

        let has_agent = status.agent_id.is_some();
        let has_workspace = status.workspace_id.is_some();
        if has_agent && has_workspace {
            let current = match state.cua.edit_scope {
                TargetScope::Agent => TargetScope::Agent,
                _ => TargetScope::Workspace,
            };
            if let Some(next) = segmented_control(
                ui,
                p,
                &[
                    (TargetScope::Agent, "This agent"),
                    (TargetScope::Workspace, "Workspace default"),
                ],
                current,
            ) {
                state.cua.edit_scope = next;
            }
        } else if has_workspace {
            state.cua.edit_scope = TargetScope::Workspace;
            ui.label(muted(p, "Scope: Workspace default"));
        } else {
            state.cua.edit_scope = TargetScope::Global;
            ui.label(muted(p, "Scope: Global default"));
        }

        let scope = state.cua.edit_scope;
        let selected_target = match scope {
            TargetScope::Agent => status
                .resolution
                .agent_override
                .unwrap_or(status.resolution.requested),
            TargetScope::Workspace => status
                .resolution
                .workspace_default
                .unwrap_or(status.resolution.global_default),
            _ => status.resolution.global_default,
        };

        // The rows reach out of the card's text by the room around their own.
        const TARGETS: [(CuaTarget, Icon); 4] = [
            (CuaTarget::Off, Icon::CircleStop),
            (CuaTarget::Auto, Icon::Sparkles),
            (CuaTarget::ThisComputer, Icon::Monitor),
            (CuaTarget::PrivateDesktop, Icon::Server),
        ];
        let size = Vec2::new(ui.available_width(), TARGETS.len() as f32 * menu_row_height());
        let (rows, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut rows = ui.new_child(UiBuilder::new().max_rect(rows.expand2(Vec2::new(8.0, 0.0))));
        rows.spacing_mut().item_spacing.y = 0.0;
        if busy {
            rows.disable();
        }
        for (target, icon) in TARGETS {
            let selected = selected_target == target;
            let row = MenuRow { icon: Some(icon), label: target.label(), selected, ..Default::default() };
            if menu_row(&mut rows, p, row).clicked() && !selected {
                commands.push(state.cua.set_target(scope, Some(target)));
            }
        }

        if scope == TargetScope::Agent && status.resolution.agent_override.is_some() {
            ui.horizontal(|ui| {
                ui.label(muted(p, "Agent override is active."));
                ui.add_enabled_ui(!busy, |ui| {
                    if TextButton::new(ButtonKind::Ghost, "Use workspace default")
                        .show(ui, p)
                        .clicked()
                    {
                        commands.push(state.cua.set_target(TargetScope::Agent, None));
                    }
                });
            });
        }

        if let Some(reason) = &status.resolution.reason {
            notice(ui, p, Icon::Info, Tone::Warning, reason);
        }
    });
}

fn show_local_card(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    status: &CuaStatus,
    busy: bool,
    commands: &mut Vec<crate::client::UiCommand>,
) {
    card(ui, p, |ui| {
        heading(ui, p, Some(Icon::Monitor), "This computer", |ui| {
            let (tone, text) = if !status.local.available && !status.local.using_custom_socket {
                (Tone::Danger, "Missing driver")
            } else if status.local.running {
                (Tone::Success, "Running")
            } else {
                (Tone::Neutral, "Stopped")
            };
            badge(ui, p, tone, text);
        });

        let version_line = match &status.local.version {
            Some(ver) => format!("cua-driver {ver}"),
            None => "cua-driver not detected".to_owned(),
        };
        ui.label(muted(p, version_line));

        let mut local_enabled = status.config.local_control_enabled;
        ui.add_enabled_ui(!busy, |ui| {
            checkbox(ui, p, &mut local_enabled, "Enable local control");
        });
        if local_enabled != status.config.local_control_enabled {
            commands.push(state.cua.set_config(json!({ "localControlEnabled": local_enabled })));
        }

        let permissions = &status.local.permissions;
        let hint = permissions.action_hint.as_deref();
        let text = [permissions.summary.as_str(), hint.unwrap_or("")].into_iter().filter(|text| !text.is_empty());
        let text = text.collect::<Vec<_>>().join("\n");
        if permissions.accessibility == "denied" || permissions.screen_recording == "denied" {
            notice(ui, p, Icon::TriangleAlert, Tone::Warning, &text);
        } else if !text.is_empty() {
            ui.label(muted(p, text));
        }

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            if status.local.running && !status.local.using_custom_socket {
                if state.cua.confirm_stop_local {
                    if let Some(yes) = confirm_removal(ui, p, "Stop driver") {
                        state.cua.confirm_stop_local = false;
                        if yes {
                            commands.push(state.cua.control("stop_local"));
                        }
                    }
                } else {
                    ui.add_enabled_ui(!busy, |ui| {
                        if TextButton::new(ButtonKind::Secondary, "Stop driver")
                            .icon(Icon::CircleStop)
                            .show(ui, p)
                            .clicked()
                        {
                            state.cua.confirm_stop_local = true;
                        }
                    });
                }
            } else if !status.local.using_custom_socket {
                let can_start = !busy && status.config.local_control_enabled && status.local.available;
                ui.add_enabled_ui(can_start, |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Start driver")
                        .icon(Icon::CirclePlay)
                        .show(ui, p)
                        .clicked()
                    {
                        commands.push(state.cua.control("start_local"));
                    }
                });
            }

            // While it is paused, the card at the top hands the control back.
            if !status.takeover.paused {
                ui.add_enabled_ui(!busy, |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Take control")
                        .icon(Icon::Pause)
                        .show(ui, p)
                        .clicked()
                    {
                        commands.push(state.cua.control("take_control"));
                    }
                });
            }
        });

        hairline(ui, p);

        let mut overlay = status.config.cursor_overlay;
        ui.add_enabled_ui(!busy, |ui| {
            checkbox(ui, p, &mut overlay, "Show agent cursor overlay");
        });
        if overlay != status.config.cursor_overlay {
            commands.push(state.cua.set_config(json!({ "cursorOverlay": overlay })));
        }

        if overlay {
            option_row(ui, p, "Cursor motion", |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if let Some(motion) = segmented_control(
                        ui,
                        p,
                        &[
                            (CursorReducedMotion::Auto, "Auto"),
                            (CursorReducedMotion::On, "Reduced"),
                            (CursorReducedMotion::Off, "Full"),
                        ],
                        status.config.cursor_reduced_motion,
                    ) {
                        commands.push(
                            state
                                .cua
                                .set_config(json!({ "cursorReducedMotion": motion.as_str() })),
                        );
                    }
                });
            });
        }
    });
}

fn show_private_desktop_card(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    status: &CuaStatus,
    busy: bool,
    commands: &mut Vec<crate::client::UiCommand>,
) {
    card(ui, p, |ui| {
        heading(ui, p, Some(Icon::Server), "Its own desktop", |ui| {
            let tone = match status.private_desktop.state {
                PrivateDesktopState::Running => Tone::Success,
                PrivateDesktopState::Stopped => Tone::Neutral,
                PrivateDesktopState::ImageMissing | PrivateDesktopState::RuntimeStopped => {
                    Tone::Warning
                }
                PrivateDesktopState::NotInstalled | PrivateDesktopState::Error => Tone::Danger,
                PrivateDesktopState::Unknown => Tone::Neutral,
            };
            badge(ui, p, tone, status.private_desktop.state.label());
        });

        let runtime = status
            .private_desktop
            .runtime
            .as_deref()
            .unwrap_or("No container runtime");
        ui.label(muted(
            p,
            format!("{runtime} · {}", status.private_desktop.container_name),
        ));

        if let Some(hint) = &status.private_desktop.setup_hint
            && status.private_desktop.state != PrivateDesktopState::Running
        {
            show_hint(ui, p, hint);
        }
        if let Some(err) = &status.private_desktop.error {
            notice(ui, p, Icon::CircleAlert, Tone::Danger, err);
        }

        option_row(ui, p, "Isolation", |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if let Some(iso) = segmented_control(
                    ui,
                    p,
                    &[
                        (PrivateDesktopIsolation::Shared, "Shared"),
                        (PrivateDesktopIsolation::PerAgent, "Per-agent"),
                    ],
                    status.config.private_desktop_isolation,
                ) {
                    commands.push(
                        state
                            .cua
                            .set_config(json!({ "privateDesktopIsolation": iso.as_str() })),
                    );
                }
            });
        });

        option_row(ui, p, "Workspace folder", |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if let Some(share) = segmented_control(
                    ui,
                    p,
                    &[
                        (WorkspaceShareMode::Off, "Off"),
                        (WorkspaceShareMode::Ro, "Read-only"),
                        (WorkspaceShareMode::Rw, "Read-write"),
                    ],
                    status.config.private_desktop_share_workspace,
                ) {
                    commands.push(
                        state
                            .cua
                            .set_config(json!({ "privateDesktopShareWorkspace": share.as_str() })),
                    );
                }
            });
        });

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            if status.private_desktop.state == PrivateDesktopState::Running {
                if state.cua.confirm_stop_private {
                    if let Some(yes) = confirm_removal(ui, p, "Stop desktop") {
                        state.cua.confirm_stop_private = false;
                        if yes {
                            commands.push(state.cua.control("stop_private"));
                        }
                    }
                } else {
                    ui.add_enabled_ui(!busy, |ui| {
                        if TextButton::new(ButtonKind::Secondary, "Stop desktop")
                            .icon(Icon::CircleStop)
                            .show(ui, p)
                            .clicked()
                        {
                            state.cua.confirm_stop_private = true;
                        }
                    });
                }
            } else {
                let can_start = !busy
                    && status.private_desktop.runtime_ready
                    && status.private_desktop.image_ready;
                ui.add_enabled_ui(can_start, |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Start desktop")
                        .icon(Icon::CirclePlay)
                        .show(ui, p)
                        .clicked()
                    {
                        commands.push(state.cua.control("start_private"));
                    }
                });
            }

            if state.cua.confirm_reset_private {
                if let Some(yes) = confirm_removal(ui, p, "Reset desktop") {
                    state.cua.confirm_reset_private = false;
                    if yes {
                        commands.push(state.cua.control("reset_private"));
                    }
                }
            } else {
                ui.add_enabled_ui(!busy && status.private_desktop.runtime_ready, |ui| {
                    if TextButton::new(ButtonKind::Danger, "Reset desktop")
                        .icon(Icon::RotateCcw)
                        .show(ui, p)
                        .clicked()
                    {
                        state.cua.confirm_reset_private = true;
                    }
                });
            }
        });
    });
}

fn show_preview_card(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    busy: bool,
    commands: &mut Vec<crate::client::UiCommand>,
) {
    card(ui, p, |ui| {
        heading(ui, p, Some(Icon::Eye), "Screen preview", |ui| {
            ui.add_enabled_ui(!busy && !state.cua.preview.loading, |ui| {
                let button = if state.cua.preview.loading {
                    TextButton::new(ButtonKind::Secondary, "Capturing").busy()
                } else {
                    TextButton::new(ButtonKind::Secondary, "Capture").icon(Icon::RefreshCw)
                };
                if button.show(ui, p).clicked() {
                    commands.push(state.cua.capture_preview());
                }
            });
        });

        if let Some(err) = &state.cua.preview.error {
            notice(ui, p, Icon::TriangleAlert, Tone::Warning, err);
        }

        let ctx = ui.ctx().clone();
        if let Some(handle) = state.cua.preview.ensure_texture(&ctx) {
            let tex_size = handle.resolution_vec2();
            if tex_size.x > 0.0 && tex_size.y > 0.0 {
                let avail_w = ui.available_width().max(120.0).floor();
                let aspect = tex_size.y / tex_size.x;
                let display_h = (avail_w * aspect).min(240.0).floor();
                let display_w = (display_h / aspect).min(avail_w).floor();
                let radius = if p.win2k { 0 } else { 6 };
                let picture = egui::Image::new((handle.id(), Vec2::new(display_w, display_h)));
                let shown = ui.add(picture.corner_radius(radius).alt_text("Screen preview"));
                let edge = Stroke::new(1.0, p.border);
                ui.painter().rect_stroke(shown.rect, radius, edge, StrokeKind::Inside);
            }
            if let (Some(w), Some(h)) = (state.cua.preview.width, state.cua.preview.height) {
                let target = match state.cua.preview.target.as_deref() {
                    Some("this-computer") => "This computer",
                    Some("private-desktop") => "Its own desktop",
                    Some(other) => other,
                    None => "Active screen",
                };
                ui.label(muted(p, format!("{target}, {w} × {h}")));
            }
        } else {
            ui.label(muted(
                p,
                "Capture takes a picture of the screen that the agent works on.",
            ));
        }
    });
}

fn show_diagnostics_card(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    status: &CuaStatus,
    busy: bool,
    pane_id: Option<u64>,
    commands: &mut Vec<crate::client::UiCommand>,
) {
    card(ui, p, |ui| {
        fold_row(ui, p, "Diagnostics", &mut state.cua.diagnostics_open, |ui| {
            let (tone, label) = match status.local.doctor_ok {
                Some(true) => (Tone::Success, "Healthy"),
                Some(false) => (Tone::Warning, "Warnings"),
                None => (Tone::Neutral, "Not checked"),
            };
            badge(ui, p, tone, label);
        });

        if !state.cua.diagnostics_open {
            return;
        }

        hairline(ui, p);

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(bin) = &status.local.binary_path {
                path_row(ui, p, "Binary", "Copy binary path", bin);
            }
            path_row(ui, p, "Socket", "Copy socket path", &status.local.socket_path);
        });

        if !status.local.features.is_empty() {
            let enabled: Vec<_> = status
                .local
                .features
                .iter()
                .filter(|(_, on)| **on)
                .map(|(k, _)| k.replace('_', " "))
                .collect();
            let list = if enabled.is_empty() {
                "none".to_owned()
            } else {
                enabled.join(", ")
            };
            ui.label(muted(p, format!("Features: {list}")));
        }

        for probe in &status.local.probes {
            ui.horizontal_wrapped(|ui| {
                let (tone, label) = match probe.status.as_str() {
                    "ok" => (Tone::Success, "OK"),
                    "warn" => (Tone::Warning, "Warning"),
                    "error" => (Tone::Danger, "Error"),
                    other => (Tone::Neutral, other),
                };
                badge(ui, p, tone, label);
                ui.label(
                    RichText::new(&probe.label)
                        .font(ui_font(Weight::Medium, 13.0))
                        .color(p.foreground),
                );
                ui.label(muted(p, &probe.message));
            });
        }

        if !status.hints.is_empty() {
            hairline(ui, p);
            for hint in &status.hints {
                show_note(ui, p, &format!("- {hint}"));
            }
        }

        hairline(ui, p);
        ui.label(muted(p, "Custom cua-driver socket override (optional)"));
        let field = text_field(
            ui,
            p,
            ("cua_custom_socket", pane_id),
            &mut state.cua.custom_socket_draft,
            "Such as /tmp/remote-cua.sock",
            ui.available_width(),
            FieldStyle::default(),
        );
        if field.changed() {
            state.cua.custom_socket_dirty = true;
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if TextButton::new(ButtonKind::Secondary, "Apply socket")
                    .show(ui, p)
                    .clicked()
                {
                    let val = state.cua.custom_socket_draft.trim();
                    let next = if val.is_empty() {
                        serde_json::Value::Null
                    } else {
                        json!(val)
                    };
                    commands.push(state.cua.set_config(json!({ "customSocketPath": next })));
                }
                if status.config.custom_socket_path.is_some()
                    && TextButton::new(ButtonKind::Ghost, "Clear")
                        .show(ui, p)
                        .clicked()
                {
                    state.cua.custom_socket_draft.clear();
                    state.cua.custom_socket_dirty = false;
                    commands.push(state.cua.set_config(json!({ "customSocketPath": null })));
                }
                if TextButton::new(ButtonKind::Secondary, "Run diagnostics")
                    .icon(Icon::RefreshCw)
                    .show(ui, p)
                    .clicked()
                {
                    commands.push(state.cua.control("refresh_diagnostics"));
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::PluginListItem;
    use crate::state::ExplorerTab;
    use crate::ui::explorer::show_right_explorer;
    use egui::Pos2;

    #[test]
    fn a_hint_that_ends_with_a_command_offers_it() {
        let hint = "Pull the desktop image first: `podman pull ghcr.io/desktop:latest`.";
        assert_eq!(command_at_end(hint), Some(("Pull the desktop image first", "podman pull ghcr.io/desktop:latest")));
        let hints = ["Place `cua-driver` in `~/.local/bin`.", "Try Reset desktop to recreate a clean container.", "Run `it`"];
        for hint in hints {
            assert_eq!(command_at_end(hint), None, "{hint}");
        }
    }

    #[test]
    fn the_row_after_a_command_starts_below_it() {
        let ctx = egui::Context::default();
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let output = ctx.run_ui(Default::default(), |ui| {
            let top = ui.cursor().top();
            command_box(ui, &p, "one\ntwo\nthree");
            let height = ui.min_rect().bottom() - top;
            assert!(ui.cursor().top() >= top + height, "{} is inside of the box", ui.cursor().top());
        });
        output.drop_without_applying_deltas();
    }

    fn make_state(has_plugin: bool) -> AppState {
        let mut state = AppState::new(
            String::new(),
            None,
            crate::theme::ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            Default::default(),
        );
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("agent-1".into());
        state.show_right_explorer = true;
        state.right_explorer_width = 360.0;
        state.explorer.active_tab = ExplorerTab::Cua;
        state.connection = ConnectionState::Connected(Default::default());
        if has_plugin {
            state.plugins.push(PluginListItem {
                id: crate::cua::PLUGIN.into(),
                name: Some("CUA Driver".into()),
                enabled: true,
                status: "running".into(),
                ..Default::default()
            });
        }
        state
    }

    fn render_texts(ctx: &egui::Context, state: &mut AppState) -> Vec<String> {
        let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(820.0, 900.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| show_right_explorer(ui, state));
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn gates_cua_tab_when_plugin_missing_and_renders_off_local_private_and_missing_driver_states() {
        let ctx = egui::Context::default();

        // Missing plugin on older daemon -> unavailable empty state, cua_available() false.
        let mut no_plugin = make_state(false);
        assert!(!no_plugin.cua_available());
        let texts = render_texts(&ctx, &mut no_plugin);
        assert!(texts.iter().any(|t| t.contains("CUA driver plugin unavailable")));

        // Plugin present -> renders across off / this-computer / private-desktop / missing-driver.
        let mut state = make_state(true);
        assert!(state.cua_available());
        state.sync_cua(true);
        assert!(render_texts(&ctx, &mut state).iter().any(|t| t == "Loading CUA status"));
        let connected = std::mem::replace(&mut state.connection, ConnectionState::Disconnected("gone".into()));
        let texts = render_texts(&ctx, &mut state);
        assert!(texts.iter().any(|t| t == "Not connected") && texts.iter().any(|t| t == "gone"), "{texts:?}");
        state.connection = connected;
        state.sync_cua(true);

        // 1. Off + missing driver
        state.cua.receive(
            state.cua.watch(),
            Ok(serde_json::from_value(json!({
                "agentId": "agent-1",
                "workspaceId": "ws-1",
                "config": { "defaultTarget": "off", "localControlEnabled": false, "cursorOverlay": true },
                "resolution": { "requested": "off", "source": "global", "effective": "off", "ready": true },
                "local": { "available": false, "running": false, "socketPath": "/tmp/cua.sock" },
                "privateDesktop": { "state": "not-installed", "containerName": "paseo-cua-ws-1" },
                "takeover": { "paused": false }
            }))
            .unwrap()),
        );
        let texts_off = render_texts(&ctx, &mut state);
        assert!(texts_off.iter().any(|t| t.contains("Where this agent works")));
        assert!(texts_off.iter().any(|t| t.contains("Missing driver")));
        assert!(texts_off.iter().any(|t| t.contains("Enable local control")));

        // 2. This computer running + paused takeover banner
        state.cua.receive(
            state.cua.watch(),
            Ok(serde_json::from_value(json!({
                "agentId": "agent-1",
                "workspaceId": "ws-1",
                "config": { "defaultTarget": "this-computer", "localControlEnabled": true, "cursorOverlay": true },
                "resolution": { "requested": "this-computer", "source": "agent", "effective": "this-computer", "ready": true },
                "local": { "available": true, "version": "0.73.0", "running": true, "socketPath": "/tmp/cua.sock" },
                "privateDesktop": { "state": "stopped", "containerName": "paseo-cua-ws-1" },
                "takeover": { "paused": true, "pausedBy": "maci" }
            }))
            .unwrap()),
        );
        let texts_local = render_texts(&ctx, &mut state);
        assert!(texts_local.iter().any(|t| t.contains("You have control")));
        assert!(texts_local.iter().any(|t| t.contains("cua-driver 0.73.0")));

        // 3. Private desktop running
        state.cua.receive(
            state.cua.watch(),
            Ok(serde_json::from_value(json!({
                "agentId": "agent-1",
                "workspaceId": "ws-1",
                "config": {
                    "defaultTarget": "private-desktop",
                    "localControlEnabled": false,
                    "cursorOverlay": true,
                    "privateDesktopIsolation": "per-agent",
                    "privateDesktopShareWorkspace": "ro"
                },
                "resolution": { "requested": "private-desktop", "source": "agent", "effective": "private-desktop", "ready": true },
                "local": { "available": true, "version": "0.73.0", "running": false, "socketPath": "/tmp/cua.sock" },
                "privateDesktop": {
                    "runtime": "podman",
                    "runtimeAvailable": true,
                    "runtimeReady": true,
                    "imageReady": true,
                    "state": "running",
                    "containerName": "paseo-cua-agent-abc"
                },
                "takeover": { "paused": false }
            }))
            .unwrap()),
        );
        let texts_private = render_texts(&ctx, &mut state);
        assert!(texts_private.iter().any(|t| t.contains("Its own desktop")));
        assert!(texts_private.iter().any(|t| t.contains("paseo-cua-agent-abc")));
    }
}
