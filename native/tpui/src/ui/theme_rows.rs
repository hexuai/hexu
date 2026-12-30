//! What the theme menus share: a row, and a small picture of the app in the colours of a theme.
use super::widgets::{paint_hover, paint_icon, paint_truncated_text};
use crate::icons::Icon;
use crate::theme::{Palette, ui_font, ui_row};
use egui::emath::GuiRounding as _;
use egui::{CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;

/// A row of a theme menu. `paint` draws the picture, and only for a row that is in view.
pub(super) fn theme_row(
    ui: &mut Ui,
    p: &Palette,
    name: &str,
    selected: bool,
    paint: impl FnOnce(&egui::Painter, Rect),
) -> Response {
    let size = Vec2::new(ui.available_width(), ui_row(34.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, name));
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hot = resp.hovered() || resp.has_focus();
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hot);
    let cy = rect.center().y;
    let sample = Rect::from_center_size(Pos2::new(rect.left() + 32.0, cy), Vec2::new(48.0, 26.0))
        .round_to_pixels(ui.pixels_per_point());
    paint(ui.painter(), sample);
    let left = sample.right() + 12.0;
    let weight = if selected { Weight::Medium } else { Weight::Regular };
    let width = rect.right() - left - 29.0;
    paint_truncated_text(ui.painter(), left, cy, width, name, ui_font(weight, 13.0), p.foreground);
    if selected {
        let at = Pos2::new(rect.right() - 15.0, cy);
        paint_icon(ui, Icon::Check, at, 14.0, p.accent_bright);
    }
    resp
}

/// A picture of the app: sidebar, canvas with two lines of text, and a raised card with the accent.
/// Several themes share it side by side.
pub(super) fn paint_sample(painter: &egui::Painter, rect: Rect, colors: &[Palette], outline: egui::Color32) {
    const RADIUS: u8 = 4;
    let share = rect.width() / colors.len() as f32;
    for (index, t) in colors.iter().enumerate() {
        let left = rect.left() + share * index as f32;
        let part = Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(share, rect.height()));
        let painter = painter.with_clip_rect(painter.clip_rect().intersect(part));
        // The whole picture, so that only its outer corners are round.
        let radius = CornerRadius::same(RADIUS);
        if let Some(g) = t.glass {
            super::glass::paint_preview_aurora(&painter, rect, radius, g);
            let [r, g_, b, _] = t.surface0.to_array();
            let canvas = egui::Color32::from_rgba_unmultiplied(r, g_, b, g.card_alpha);
            painter.rect_filled(rect, radius, canvas);
        } else {
            painter.rect_filled(rect, radius, t.surface0);
        }
        let side = (share * 0.24).round();
        let at_edge = if index == 0 { radius } else { CornerRadius::ZERO };
        let sidebar = Rect::from_min_size(part.min, Vec2::new(side, part.height()));
        painter.rect_filled(sidebar, CornerRadius { ne: 0, se: 0, ..at_edge }, t.surface_sidebar);

        let (left, width) = (sidebar.right() + 3.0, share - side - 6.0);
        let block = |x: f32, y: f32, w: f32, h: f32, color| {
            let block = Rect::from_min_size(Pos2::new(left + x, part.top() + y), Vec2::new(w, h));
            painter.rect_filled(block, 1.0, color);
        };
        block(0.0, 4.0, (width * 0.85).round(), 2.0, t.foreground);
        block(0.0, 8.0, (width * 0.55).round(), 2.0, t.foreground_muted);
        let card = part.height() - 16.0;
        block(0.0, 13.0, width, card, t.surface2);
        let accent = (width * 0.45).round();
        block(width - accent - 2.0, 15.0, accent, card - 4.0, t.accent);
    }
    painter.rect_stroke(rect, RADIUS, Stroke::new(1.0, outline), StrokeKind::Inside);
}
