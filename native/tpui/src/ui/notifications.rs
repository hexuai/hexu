use crate::icons::Icon;
use crate::state::AppState;
use crate::theme::{ui_px, ui_row};
use crate::ui::glass;
use crate::ui::widgets::{ButtonKind, CONTROL_HEIGHT, TextButton, paint_icon};
use egui::{Align2, Color32, CornerRadius, Pos2, RichText, Sense, Stroke, Vec2};
use std::time::Duration;

/// Shows the latest toast above `anchor`, fading in and out.
pub(super) fn show_toast(ctx: &egui::Context, state: &mut AppState, anchor: Pos2) {
    const FADE: f32 = 0.15;
    let Some((ref message, created)) = state.toast else {
        return;
    };
    // Long enough to notice a slip and take it back.
    let lifetime = Duration::from_secs(if state.toast_undo.is_some() { 8 } else { 4 });
    let age = created.elapsed();
    if age >= lifetime {
        state.toast = None;
        return;
    }
    let remaining = (lifetime - age).as_secs_f32();
    let opacity = (age.as_secs_f32() / FADE).min(remaining / FADE).min(1.0);
    if opacity < 1.0 {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(Duration::from_secs_f32(remaining - FADE));
    }
    let p = state.palette;
    let mut undo = false;
    // An open menu is in use, so the toast stays behind it.
    let order = if egui::Popup::is_any_open(ctx) { egui::Order::Middle } else { egui::Order::Tooltip };
    egui::Area::new(egui::Id::unique("paseo_toast"))
        .order(order)
        .interactable(state.toast_undo.is_some())
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            ui.set_opacity(opacity);
            // Behind a menu it would lose the look that Windows 2000 gives to the topmost layer.
            let (fill, edge) = if p.win2k {
                (crate::win2k::INFO, Color32::BLACK)
            } else {
                (p.surface2, p.surface2.blend(p.border_accent))
            };
            let toast = egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0, edge))
                .corner_radius(CornerRadius::same(8))
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    let text = RichText::new(message).size(ui_px(13.0)).color(p.foreground);
                    if state.toast_undo.is_none() {
                        ui.add(egui::Label::new(text).selectable(true));
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.set_min_height(ui_row(CONTROL_HEIGHT));
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.add(egui::Label::new(text).selectable(false));
                        undo = TextButton::new(ButtonKind::Secondary, "Undo").show(ui, &p).clicked();
                    });
                });
            if let Some(g) = p.glass {
                glass::paint_glass_overlay_chrome(ui.painter(), toast.response.rect, 8.0, g, 0.9);
            }
        });
    if undo && let Some(workspace_id) = state.toast_undo.take() {
        state.undo_archive(workspace_id);
    }
}

/// Shows a compact status pill while waiting for the second key of a multi-key chord.
pub(super) fn show_chord_indicator(ctx: &egui::Context, state: &AppState, anchor: Pos2) {
    let Some(label) = state.chord_state.pending_label() else {
        return;
    };
    let p = state.palette;
    let pos = if state.toast.is_some() {
        anchor - Vec2::new(0.0, ui_row(44.0))
    } else {
        anchor
    };
    egui::Area::new(egui::Id::unique("paseo_chord_indicator"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0, p.accent.gamma_multiply(0.65)))
                .corner_radius(CornerRadius::same(8))
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let icon_pos = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover()).0.center();
                        paint_icon(ui, Icon::KeyRound, icon_pos, 14.0, p.accent_bright);
                        ui.label(
                            RichText::new(format!("Waiting for next key: {label}"))
                                .size(ui_px(12.5))
                                .color(p.foreground),
                        );
                    });
                });
            if let Some(g) = p.glass {
                glass::paint_glass_overlay_chrome(ui.painter(), frame.response.rect, 8.0, g, 0.9);
            }
        });
}
