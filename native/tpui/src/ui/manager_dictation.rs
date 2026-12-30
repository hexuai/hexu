//! Centered Manager Dictation prompt overlay triggered by holding Cmd+Space (macOS) or
//! Alt+Space (Linux/Windows) from anywhere in the app.

use crate::icons::Icon;
use crate::motion;
use crate::state::AppState;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{ButtonKind, IconButton, TextButton, badge, paint_icon, Tone};
use egui::{
    Align2, Area, CornerRadius, Frame, Id, Key, Modifiers, Order, Pos2, Rect, RichText, Sense,
    Shadow, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use fastframe_fonts::Weight;

/// Hold duration beyond which releasing the shortcut auto-finalizes and sends to Manager.
/// A quick tap shorter than this keeps the overlay open for typing or editing before Enter.
pub const HOLD_TO_SEND_THRESHOLD_SECS: f64 = 0.16;

/// Platform-appropriate shortcut label shown in tooltips, Settings, and the Onboarding Wizard.
pub const fn shortcut_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd+Space"
    } else {
        "Alt+Space"
    }
}

/// Whether `modifiers` match the global Manager dictation shortcut for this platform
/// (`Cmd+Space` on macOS, `Alt+Space` on Linux and Windows).
pub const fn is_shortcut_modifiers(modifiers: Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.mac_cmd && !modifiers.ctrl && !modifiers.alt && !modifiers.shift
    } else {
        modifiers.alt && !modifiers.ctrl && !modifiers.mac_cmd && !modifiers.shift
    }
}

/// Persistent widget ID for the editable Manager dictation prompt field.
pub fn input_id() -> Id {
    Id::unique("manager_dictation_input")
}

/// Renders the centered Manager Dictation prompt overlay when open.
pub fn show(ctx: &egui::Context, state: &mut AppState) {
    if !state.manager.dictation.open {
        return;
    }

    let p = state.palette;
    let display_name = state.manager_display_name().to_owned();
    let viewport = ctx.content_rect();
    let mut should_cancel = false;
    let mut should_submit = false;
    let mut toggle_mic = false;

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        should_cancel = true;
    }

    // Subtle scrim behind the centered prompt.
    let scrim_layer = egui::LayerId::new(Order::Foreground, Id::unique("manager_dictation_scrim"));
    ctx.layer_painter(scrim_layer).rect_filled(
        viewport,
        CornerRadius::ZERO,
        p.surface0.gamma_multiply(0.45),
    );

    let card_width = (viewport.width() - 48.0).clamp(320.0, 520.0).round();
    let animate = motion::is_on() && state.config.animate_interface;
    let recording = state.dictation.is_recording();
    let transcribing = state.dictation.is_transcribing();
    let partial = state.dictation.partial_text.trim().to_owned();
    let bands = state.dictation.bands;
    let energy = state.dictation.energy;

    Area::new(Id::unique("manager_dictation_overlay"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .interactable(true)
        .show(ctx, |ui| {
            let shadow = Shadow {
                offset: [0, 10],
                blur: 28,
                spread: 0,
                color: p.surface0.gamma_multiply(0.65),
            };
            Frame::new()
                .fill(p.surface1)
                .stroke(Stroke::new(1.5, p.accent_bright))
                .corner_radius(CornerRadius::same(12))
                .shadow(shadow)
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(card_width - 32.0);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

                    // Header row: Sparkles + Ask Manager + status badge + close button.
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(ui_row(20.0)), Sense::hover());
                        paint_icon(ui, Icon::Sparkles, icon_rect.center(), 15.0, p.accent_bright);
                        ui.label(
                            RichText::new(format!("Ask {display_name}"))
                                .font(ui_font(Weight::SemiBold, 14.5))
                                .color(p.foreground),
                        );
                        let (tone, status_label) = if recording {
                            (Tone::Accent, "Listening")
                        } else if transcribing {
                            (Tone::Warning, "Transcribing")
                        } else {
                            (Tone::Neutral, shortcut_label())
                        };
                        badge(ui, &p, tone, status_label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if IconButton::new(Icon::X, "Cancel")
                                .shortcut("Esc")
                                .show(ui, &p)
                                .clicked()
                            {
                                should_cancel = true;
                            }
                            let mic_tip = if recording {
                                "Stop recording"
                            } else {
                                "Start voice dictation"
                            };
                            if IconButton::new(Icon::MicVocal, mic_tip)
                                .active(recording)
                                .show(ui, &p)
                                .clicked()
                            {
                                toggle_mic = true;
                            }
                        });
                    });

                    // Live waveform indicator bar.
                    let wave_h = ui_row(36.0);
                    let (wave_rect, wave_resp) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), wave_h), Sense::hover());
                    wave_resp.widget_info(|| {
                        let label = if recording {
                            "Manager voice dictation waveform, listening"
                        } else if transcribing {
                            "Manager voice dictation waveform, transcribing"
                        } else {
                            "Manager voice dictation ready"
                        };
                        egui::WidgetInfo::labeled(egui::Role::Label, true, label)
                    });
                    paint_waveform(
                        ui,
                        &p,
                        wave_rect,
                        &bands,
                        energy,
                        recording,
                        transcribing,
                        animate,
                    );

                    // Live streaming partial transcript preview when speaking.
                    if !partial.is_empty() {
                        Frame::new()
                            .fill(p.surface2)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&partial)
                                        .font(ui_font(Weight::Regular, 12.5))
                                        .color(p.foreground_muted)
                                        .italics(),
                                );
                            });
                    }

                    // Editable transcript / prompt box.
                    let enter_pressed = ui.input(|i| {
                        i.key_pressed(Key::Enter) && !i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.mac_cmd
                    });
                    let mut edit_resp = None;
                    Frame::new()
                        .fill(p.surface0)
                        .stroke(Stroke::new(1.0, p.border_accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            let hint = if recording {
                                format!("Speak your request for {display_name}...")
                            } else {
                                format!("Edit or type a request for {display_name}...")
                            };
                            let resp = ui.add(
                                TextEdit::multiline(&mut state.manager.dictation.text)
                                    .id(input_id())
                                    .desired_rows(2)
                                    .desired_width(ui.available_width())
                                    .frame(Frame::NONE)
                                    .hint_text(hint)
                                    .font(ui_font(Weight::Regular, 13.5))
                                    .text_color(p.foreground),
                            );
                            let input_label = format!("Message for {display_name}");
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::TextInput,
                                    ui.is_enabled(),
                                    input_label.as_str(),
                                )
                            });
                            if std::mem::take(&mut state.manager.dictation.focus_input) {
                                resp.request_focus();
                            }
                            edit_resp = Some(resp);
                        });

                    if enter_pressed && !recording {
                        // Strip trailing newline added by multiline TextEdit on Enter submit.
                        if state.manager.dictation.text.ends_with('\n') {
                            state.manager.dictation.text.pop();
                        }
                        if !state.manager.dictation.text.trim().is_empty() {
                            should_submit = true;
                        }
                    }

                    // Footer: hint + Cancel / Send buttons.
                    ui.horizontal(|ui| {
                        let hint = if recording {
                            format!("Release {} to send · Esc to cancel", shortcut_label())
                        } else {
                            format!("Enter to send to {display_name} · Esc to cancel")
                        };
                        ui.label(
                            RichText::new(hint)
                                .font(ui_font(Weight::Regular, 11.5))
                                .color(p.foreground_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let can_send = !state.manager.dictation.text.trim().is_empty()
                                || (recording && !partial.is_empty());
                            ui.add_enabled_ui(can_send, |ui| {
                                if TextButton::new(ButtonKind::Primary, "Send")
                                    .icon(Icon::Sparkles)
                                    .show(ui, &p)
                                    .clicked()
                                {
                                    should_submit = true;
                                }
                            });
                            if TextButton::new(ButtonKind::Secondary, "Cancel")
                                .show(ui, &p)
                                .clicked()
                            {
                                should_cancel = true;
                            }
                        });
                    });
                    let _ = edit_resp;
                });
        });

    if should_cancel {
        state.cancel_manager_dictation(ctx);
        ctx.request_repaint();
    } else if toggle_mic {
        state.toggle_dictation(ctx);
        ctx.request_repaint();
    } else if should_submit {
        if state.manager.dictation.text.trim().is_empty() && !partial.is_empty() {
            state.manager.dictation.text = partial;
        }
        if state.dictation.is_recording() && state.manager.dictation.text.trim().is_empty() {
            state.manager.dictation.auto_send_on_final = true;
            state.finish_dictation(ctx);
        } else {
            state.submit_manager_dictation(ctx);
        }
        ctx.request_repaint();
    }
}

/// Centered modal dialog to customize the Manager assistant's display name (default `"Manager"`).
pub fn show_rename_dialog(ctx: &egui::Context, state: &mut AppState) {
    if !state.manager.rename_open {
        return;
    }

    let p = state.palette;
    let viewport = ctx.content_rect();
    let mut should_close = false;
    let mut should_save = false;
    let mut should_reset = false;

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        should_close = true;
    }

    let scrim_layer = egui::LayerId::new(Order::Foreground, Id::unique("manager_rename_scrim"));
    ctx.layer_painter(scrim_layer).rect_filled(
        viewport,
        CornerRadius::ZERO,
        p.surface0.gamma_multiply(0.45),
    );

    let card_width = (viewport.width() - 48.0).clamp(300.0, 420.0).round();
    Area::new(Id::unique("manager_rename_dialog"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .interactable(true)
        .show(ctx, |ui| {
            let shadow = Shadow {
                offset: [0, 10],
                blur: 24,
                spread: 0,
                color: p.surface0.gamma_multiply(0.65),
            };
            Frame::new()
                .fill(p.surface1)
                .stroke(Stroke::new(1.5, p.accent_bright))
                .corner_radius(CornerRadius::same(12))
                .shadow(shadow)
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(card_width - 32.0);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(ui_row(20.0)), Sense::hover());
                        paint_icon(ui, Icon::Sparkles, icon_rect.center(), 15.0, p.accent_bright);
                        ui.label(
                            RichText::new("Rename Manager")
                                .font(ui_font(Weight::SemiBold, 14.5))
                                .color(p.foreground),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if IconButton::new(Icon::X, "Cancel")
                                .shortcut("Esc")
                                .show(ui, &p)
                                .clicked()
                            {
                                should_close = true;
                            }
                        });
                    });

                    ui.label(
                        RichText::new(
                            "Shown in the pinned sidebar row, side-tab rail, agent title, and voice prompt. Leave blank to use Manager.",
                        )
                        .font(ui_font(Weight::Regular, 12.0))
                        .color(p.foreground_muted),
                    );

                    Frame::new()
                        .fill(p.surface0)
                        .stroke(Stroke::new(1.0, p.border_accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            let resp = ui.add(
                                TextEdit::singleline(&mut state.manager.rename_draft)
                                    .id(Id::unique("manager_rename_input"))
                                    .desired_width(ui.available_width())
                                    .frame(Frame::NONE)
                                    .hint_text("Manager (e.g. Jarvis, Alfred)")
                                    .font(ui_font(Weight::Regular, 13.5))
                                    .text_color(p.foreground),
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::TextInput,
                                    ui.is_enabled(),
                                    "Manager assistant name",
                                )
                            });
                            if std::mem::take(&mut state.manager.rename_focus) {
                                resp.request_focus();
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                should_save = true;
                            }
                        });

                    ui.horizontal(|ui| {
                        if TextButton::new(ButtonKind::Ghost, "Reset")
                            .show(ui, &p)
                            .clicked()
                        {
                            should_reset = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if TextButton::new(ButtonKind::Primary, "Save")
                                .icon(Icon::Check)
                                .show(ui, &p)
                                .clicked()
                            {
                                should_save = true;
                            }
                            if TextButton::new(ButtonKind::Secondary, "Cancel")
                                .show(ui, &p)
                                .clicked()
                            {
                                should_close = true;
                            }
                        });
                    });
                });
        });

    if should_reset {
        state.set_manager_name("", true);
        state.manager.rename_open = false;
        ctx.request_repaint();
    } else if should_save {
        let next = state.manager.rename_draft.clone();
        state.set_manager_name(&next, true);
        state.manager.rename_open = false;
        ctx.request_repaint();
    } else if should_close {
        state.manager.rename_open = false;
        ctx.request_repaint();
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_waveform(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    bands: &[f32; crate::dictation::BAND_COUNT],
    energy: f32,
    recording: bool,
    transcribing: bool,
    animate: bool,
) {
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(8),
        p.surface0,
        Stroke::new(1.0, if recording { p.accent_bright } else { p.border }),
        StrokeKind::Inside,
    );

    let bar_count: usize = 20;
    let bar_w = 4.0;
    let gap = 5.0;
    let total_w = bar_count as f32 * bar_w + (bar_count - 1) as f32 * gap;
    let start_x = (rect.center().x - total_w * 0.5).round();
    let cy = rect.center().y.round();
    let max_h = (rect.height() - 10.0).max(8.0);

    let now = ui.ctx().input(|i| i.time);
    let start = ui.ctx().data_mut(|d| {
        *d.get_temp_mut_or(Id::unique("manager_dictation_wave_start"), now)
    });
    let t = if animate && (recording || transcribing) {
        ui.ctx().request_repaint();
        ((now - start).max(0.0) % 60.0) as f32
    } else {
        0.0
    };

    for i in 0..bar_count {
        let norm = (i as f32 / (bar_count - 1) as f32) * 2.0 - 1.0;
        let envelope = (1.0 - norm * norm * 0.85).max(0.2);
        let band_val = bands[i % bands.len()];
        let amp = if recording {
            let live = band_val.max(energy * 0.7);
            if animate {
                let idle_breath = 0.24 + 0.16 * (t * 4.5 + i as f32 * 0.55).sin().abs();
                live.max(idle_breath)
            } else {
                live.max(0.35)
            }
        } else if transcribing {
            if animate {
                0.28 + 0.24 * (t * 3.0 + i as f32 * 0.45).cos().abs()
            } else {
                0.32
            }
        } else {
            0.16
        };
        let h = (max_h * envelope * amp.clamp(0.12, 1.0)).max(4.0).round();
        let x = start_x + i as f32 * (bar_w + gap);
        let bar = Rect::from_center_size(Pos2::new(x + bar_w * 0.5, cy), Vec2::new(bar_w, h));
        let fill = if recording {
            if i % 2 == 0 { p.accent } else { p.accent_bright }
        } else if transcribing {
            p.dot_warning
        } else {
            p.foreground_extra_muted
        };
        painter.rect_filled(bar, 2.0, fill);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_modifiers_match_platform_and_reject_bare_space() {
        assert!(!is_shortcut_modifiers(Modifiers::NONE));
        assert!(!is_shortcut_modifiers(Modifiers::CTRL));
        assert!(!is_shortcut_modifiers(Modifiers::SHIFT));

        #[cfg(target_os = "macos")]
        {
            assert!(is_shortcut_modifiers(Modifiers::MAC_CMD));
            assert!(!is_shortcut_modifiers(Modifiers::ALT));
            assert_eq!(shortcut_label(), "Cmd+Space");
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert!(is_shortcut_modifiers(Modifiers::ALT));
            assert!(!is_shortcut_modifiers(Modifiers::MAC_CMD));
            assert_eq!(shortcut_label(), "Alt+Space");
        }
    }
}
