//! The last workspaces as cards, while Alt is held after Alt+Q.

use crate::render_cache::record_widget;
use crate::state::{AppState, relative_time};
use crate::theme::{Palette, identity_color, ui_font, ui_row};
use crate::ui::widgets::{
    muted, paint_cached_text, paint_project_icon, paint_status_badge, paint_truncated_text, wrapped_galley,
};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;

const COLUMNS: usize = 4;
const GAP: f32 = 10.0;
const PAD: f32 = 12.0;

pub fn show(ctx: &egui::Context, state: &mut AppState) {
    let Some(switcher) = &state.switcher else {
        return;
    };
    let p = state.palette;
    let screen = ctx.viewport_rect();
    let columns = switcher.ids.len().min(COLUMNS);
    let room = (screen.width() - 80.0 - GAP * (columns - 1) as f32) / columns as f32;
    let card = Vec2::new(room.clamp(120.0, 230.0).floor(), ui_row(112.0));
    let mut chosen = None;
    egui::Area::new(egui::Id::unique("workspace_switcher"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.surface0)
                .stroke(Stroke::new(1.0, p.border_accent))
                .corner_radius(CornerRadius::same(14))
                .shadow(ui.visuals().window_shadow)
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
                    for (row, ids) in switcher.ids.chunks(COLUMNS).enumerate() {
                        ui.horizontal(|ui| {
                            for (column, id) in ids.iter().enumerate() {
                                let at = row * COLUMNS + column;
                                if show_card(ui, state, &p, id, card, at == switcher.at) {
                                    chosen = Some(id.clone());
                                }
                            }
                        });
                    }
                    ui.label(muted(&p, "Q or an arrow goes on, letting go of Alt opens, Escape cancels"));
                });
        });
    if let Some(id) = chosen {
        state.switcher = None;
        state.select_workspace(id);
    }
}

fn show_card(ui: &mut Ui, state: &AppState, p: &Palette, id: &str, size: Vec2, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    record_widget(&response);
    let Some(ws) = state.workspaces.get(id) else {
        return false;
    };
    let fill = if selected { p.surface_sidebar_selected } else { p.surface1 };
    let edge = if selected { p.border_focus } else { p.border };
    let width = if selected { 2.0 } else { 1.0 };
    ui.painter().rect(rect, CornerRadius::same(10), fill, Stroke::new(width, edge), StrokeKind::Inside);

    let project = ws.effective_project_name();
    let left = rect.left() + PAD;
    let title_y = rect.top() + PAD + ui_row(8.0);
    let icon = Pos2::new(left + 9.0, title_y);
    let image = ws.project_id.as_deref().and_then(|id| state.project_icon_for_project_id(id));
    let fallback = (identity_color(project), crate::sidebar_tree::identity_initial(project));
    paint_project_icon(ui, icon, 18.0, image, fallback);
    let status = state.workspace_status(id);
    paint_status_badge(ui.painter(), icon + Vec2::splat(8.0), status, p, fill, state.anim_time());

    let right = rect.right() - PAD;
    let text_left = left + 28.0;
    let font = ui_font(Weight::Medium, 13.0);
    paint_truncated_text(ui.painter(), text_left, title_y, right - text_left, ws.title_across_projects(), font, p.foreground);
    let second_y = title_y + ui_row(17.0);
    let small = ui_font(Weight::Regular, 11.0);
    let age = state.workspace_updated_secs(id).map(|secs| relative_time(secs, state.frame_now_secs)).unwrap_or_default();
    let age = paint_cached_text(
        ui.painter(), Pos2::new(right, second_y), Align2::RIGHT_CENTER, age, small.clone(), p.foreground_extra_muted,
    );
    let room = age.left() - 8.0 - text_left;
    paint_truncated_text(ui.painter(), text_left, second_y, room, ws.name_beside_title(), small, p.foreground_muted);

    let body = Rect::from_min_max(Pos2::new(left, second_y + ui_row(14.0)), rect.max - Vec2::splat(PAD - 2.0));
    paint_last_message(ui, state, p, id, body, 160);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("{}, {project}", ws.display_name()))
    });
    response.clicked()
}

/// The start of what was last said in a workspace, cut at the bottom of `body`.
pub fn paint_last_message(ui: &Ui, state: &AppState, p: &Palette, id: &str, body: Rect, max_chars: usize) {
    let (text, color) = match state.last_message(id, max_chars) {
        Some(last) if last.from_user => (format!("You: {}", last.text), p.foreground_muted),
        Some(last) => (last.text, p.foreground_muted),
        None => ("No message loaded".to_owned(), p.foreground_extra_muted),
    };
    let galley = wrapped_galley(ui, &text, ui_font(Weight::Regular, 12.0), color, body.width());
    // Whole lines only.
    let bottom = galley
        .rows
        .iter()
        .map(|row| body.top() + row.rect().bottom())
        .take_while(|bottom| *bottom <= body.bottom() + 0.5)
        .last()
        .unwrap_or(body.top());
    ui.painter().with_clip_rect(body.with_max_y(bottom).intersect(ui.clip_rect())).galley(body.min, galley, Color32::PLACEHOLDER);
}
