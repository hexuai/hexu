use crate::cua::{
    CuaStatus, CuaTarget, CursorReducedMotion, EffectiveTarget, PrivateDesktopIsolation,
    PrivateDesktopState, TargetScope, WorkspaceShareMode,
};
use crate::icons::Icon;
use crate::pane::Pane;
use crate::state::{AppState, ConnectionState};
use crate::theme::{Palette, ui_font, ui_mono};
use crate::ui::explorer::{MARGIN, tab_scroll};
use crate::ui::widgets::{
    ButtonKind, FieldStyle, TextButton, Tone, badge, card, checkbox, confirm_removal, copy_button,
    empty_state, hairline, muted, notice, paint_icon, segmented_control, text_field,
};
use egui::{Align, Layout, RichText, ScrollArea, Ui, Vec2};
use fastframe_fonts::Weight;
use serde_json::json;

pub fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    if !matches!(state.connection, ConnectionState::Connected(_)) {
        empty_state(
            ui,
            p,
            Icon::Monitor,
            "Computer use (CUA)",
            "Waiting for the daemon to reconnect.",
            None,
        );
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
            ui.ctx().request_repaint();
        }
        return;
    }

    let Some(status) = state.cua.status.clone() else {
        empty_state(ui, p, Icon::Monitor, "Loading CUA status", "", None);
        return;
    };

    let mut commands = Vec::new();
    let busy = state.cua.pending_call.is_some();

    let key = format!(
        "cua/{}/{}",
        status.workspace_id.as_deref().unwrap_or("global"),
        status.agent_id.as_deref().unwrap_or("none"),
    );

    tab_scroll(
        ui,
        &key,
        ScrollArea::vertical().auto_shrink([false, false]),
        |ui, area| {
            area.show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(MARGIN as i8)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(8.0);

                        if status.takeover.paused {
                            show_takeover_banner(ui, state, p, &status, busy, &mut commands);
                        }

                        if let Some(err) = state.cua.action_error.clone() {
                            notice(ui, p, Icon::TriangleAlert, Tone::Danger, &err);
                        } else if let Some(msg) = state.cua.notice.clone() {
                            notice(ui, p, Icon::Info, Tone::Info, &msg);
                        }

                        show_target_card(ui, state, p, &status, busy, &mut commands);
                        show_local_card(ui, state, p, &status, busy, &mut commands);
                        show_private_desktop_card(ui, state, p, &status, busy, &mut commands);
                        show_preview_card(ui, state, p, busy, &mut commands);
                        show_diagnostics_card(ui, state, p, &status, busy, &mut commands);
                    });
            })
        },
    );

    for cmd in commands {
        state.send_cmd(cmd);
        state.changes.pane(Pane::Explorer);
        state.changes.pane(Pane::Composer);
    }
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
        ui.horizontal_wrapped(|ui| {
            let icon_rect = ui.allocate_space(Vec2::splat(16.0)).1;
            paint_icon(ui, Icon::CirclePause, icon_rect.center(), 15.0, p.status_warning);
            ui.label(
                RichText::new("You have control")
                    .font(ui_font(Weight::SemiBold, 13.0))
                    .color(p.foreground),
            );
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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Where this agent works")
                    .font(ui_font(Weight::SemiBold, 13.0))
                    .color(p.foreground),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (tone, text) = if status.takeover.paused {
                    (Tone::Warning, "Paused")
                } else {
                    let tone = match status.resolution.effective {
                        EffectiveTarget::Off | EffectiveTarget::Unknown => Tone::Neutral,
                        EffectiveTarget::ThisComputer | EffectiveTarget::PrivateDesktop => Tone::Success,
                        EffectiveTarget::Unavailable => Tone::Danger,
                    };
                    (tone, status.resolution.effective.label())
                };
                badge(ui, p, tone, text);
            });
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

        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                for (target, icon) in [
                    (CuaTarget::Off, Icon::CircleStop),
                    (CuaTarget::Auto, Icon::Sparkles),
                    (CuaTarget::ThisComputer, Icon::Monitor),
                    (CuaTarget::PrivateDesktop, Icon::Server),
                ] {
                    let active = selected_target == target;
                    let kind = if active {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Secondary
                    };
                    let resp = TextButton::new(kind, target.label())
                        .icon(icon)
                        .show(ui, p);
                    if resp.clicked() && !active {
                        commands.push(state.cua.set_target(scope, Some(target)));
                    }
                }
            });
        });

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
        ui.horizontal(|ui| {
            let icon_rect = ui.allocate_space(Vec2::splat(16.0)).1;
            paint_icon(ui, Icon::Monitor, icon_rect.center(), 15.0, p.foreground);
            ui.label(
                RichText::new("This computer")
                    .font(ui_font(Weight::SemiBold, 13.0))
                    .color(p.foreground),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (tone, text) = if !status.local.available && !status.local.using_custom_socket {
                    (Tone::Danger, "Missing driver")
                } else if status.local.running {
                    (Tone::Success, "Running")
                } else {
                    (Tone::Neutral, "Stopped")
                };
                badge(ui, p, tone, text);
            });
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

        if !status.local.permissions.summary.is_empty() {
            let perm_tone = if status.local.permissions.accessibility == "denied"
                || status.local.permissions.screen_recording == "denied"
            {
                Tone::Warning
            } else {
                Tone::Neutral
            };
            ui.horizontal_wrapped(|ui| {
                badge(ui, p, perm_tone, &status.local.permissions.platform);
                ui.label(muted(p, &status.local.permissions.summary));
            });
        }
        if let Some(hint) = &status.local.permissions.action_hint {
            ui.label(muted(p, hint));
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

            ui.add_enabled_ui(!busy, |ui| {
                if status.takeover.paused {
                    if TextButton::new(ButtonKind::Primary, "Hand back")
                        .icon(Icon::Play)
                        .show(ui, p)
                        .clicked()
                    {
                        commands.push(state.cua.control("release_control"));
                    }
                } else if TextButton::new(ButtonKind::Secondary, "Take control")
                    .icon(Icon::Pause)
                    .show(ui, p)
                    .clicked()
                {
                    commands.push(state.cua.control("take_control"));
                }
            });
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
            ui.horizontal(|ui| {
                ui.label(muted(p, "Cursor motion"));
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
        ui.horizontal(|ui| {
            let icon_rect = ui.allocate_space(Vec2::splat(16.0)).1;
            paint_icon(ui, Icon::Server, icon_rect.center(), 15.0, p.foreground);
            ui.label(
                RichText::new("Its own desktop")
                    .font(ui_font(Weight::SemiBold, 13.0))
                    .color(p.foreground),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
        });

        let runtime = status
            .private_desktop
            .runtime
            .as_deref()
            .unwrap_or("No container runtime");
        ui.label(muted(
            p,
            format!("{runtime}  ·  {}", status.private_desktop.container_name),
        ));

        if let Some(hint) = &status.private_desktop.setup_hint
            && status.private_desktop.state != PrivateDesktopState::Running
        {
            ui.label(muted(p, hint));
        }
        if let Some(err) = &status.private_desktop.error {
            notice(ui, p, Icon::TriangleAlert, Tone::Danger, err);
        }

        ui.horizontal(|ui| {
            ui.label(muted(p, "Isolation"));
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

        ui.horizontal(|ui| {
            ui.label(muted(p, "Workspace folder"));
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
        ui.horizontal(|ui| {
            let icon_rect = ui.allocate_space(Vec2::splat(16.0)).1;
            paint_icon(ui, Icon::Eye, icon_rect.center(), 15.0, p.foreground);
            ui.label(
                RichText::new("Screen preview")
                    .font(ui_font(Weight::SemiBold, 13.0))
                    .color(p.foreground),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy && !state.cua.preview.loading, |ui| {
                    let label = if state.cua.preview.loading {
                        "Capturing..."
                    } else {
                        "Refresh"
                    };
                    if TextButton::new(ButtonKind::Secondary, label)
                        .icon(Icon::RefreshCw)
                        .show(ui, p)
                        .clicked()
                    {
                        commands.push(state.cua.capture_preview());
                    }
                });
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
                ui.add(egui::Image::new((handle.id(), Vec2::new(display_w, display_h))));
            }
            if let (Some(w), Some(h)) = (state.cua.preview.width, state.cua.preview.height) {
                let target = state
                    .cua
                    .preview
                    .target
                    .as_deref()
                    .unwrap_or("active screen");
                ui.label(muted(p, format!("{target}  ·  {w}x{h}")));
            }
        } else {
            ui.label(muted(
                p,
                "Press Refresh to capture an on-demand screenshot of the active computer target.",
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
    commands: &mut Vec<crate::client::UiCommand>,
) {
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            let icon = if state.cua.diagnostics_open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            if TextButton::new(ButtonKind::Ghost, "Diagnostics")
                .icon(icon)
                .show(ui, p)
                .clicked()
            {
                state.cua.diagnostics_open = !state.cua.diagnostics_open;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (tone, label) = match status.local.doctor_ok {
                    Some(true) => (Tone::Success, "Healthy"),
                    Some(false) => (Tone::Warning, "Check warnings"),
                    None => (Tone::Neutral, "Not checked"),
                };
                badge(ui, p, tone, label);
            });
        });

        if !state.cua.diagnostics_open {
            return;
        }

        hairline(ui, p);

        if let Some(bin) = &status.local.binary_path {
            ui.horizontal(|ui| {
                ui.label(muted(p, "Binary:"));
                ui.label(
                    RichText::new(bin)
                        .font(ui_mono(11.5))
                        .color(p.foreground),
                );
                copy_button(ui, p, "Copy binary path", bin);
            });
        }
        ui.horizontal(|ui| {
            ui.label(muted(p, "Socket:"));
            ui.label(
                RichText::new(&status.local.socket_path)
                    .font(ui_mono(11.5))
                    .color(p.foreground),
            );
            copy_button(ui, p, "Copy socket path", &status.local.socket_path);
        });

        if !status.local.features.is_empty() {
            let enabled: Vec<_> = status
                .local
                .features
                .iter()
                .filter(|(_, on)| **on)
                .map(|(k, _)| k.as_str())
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
                let tone = match probe.status.as_str() {
                    "ok" => Tone::Success,
                    "warn" => Tone::Warning,
                    "error" => Tone::Danger,
                    _ => Tone::Neutral,
                };
                badge(ui, p, tone, &probe.status);
                ui.label(
                    RichText::new(&probe.label)
                        .font(ui_font(Weight::Medium, 12.0))
                        .color(p.foreground),
                );
                ui.label(muted(p, &probe.message));
            });
        }

        if !status.hints.is_empty() {
            hairline(ui, p);
            for hint in &status.hints {
                ui.label(muted(p, format!("• {hint}")));
            }
        }

        hairline(ui, p);
        ui.label(muted(p, "Custom cua-driver socket override (optional)"));
        let field = text_field(
            ui,
            p,
            "cua_custom_socket",
            &mut state.cua.custom_socket_draft,
            "e.g. /tmp/remote-cua.sock",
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
