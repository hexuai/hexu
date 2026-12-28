use crate::icons::Icon;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{paint_icon, paint_spinner, paint_truncated_text, tooltip};
use egui::{
    Align, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use fastframe_fonts::Weight;
use std::time::Duration;

pub const WIDTH: f32 = 140.0;
pub const GAP: f32 = 4.0;
pub const HEIGHT: f32 = 28.0;

/// Narrowest tab: icon, a few letters and the close button.
const NARROWEST: f32 = 84.0;

/// Width of each of `tab_count` tabs in a strip. They get narrower before the strip scrolls.
pub fn tab_width(tab_count: usize, strip: f32) -> f32 {
    ((strip + GAP) / tab_count.max(1) as f32 - GAP).floor().clamp(NARROWEST, WIDTH)
}

pub fn rail_width(tab_count: usize, available: f32) -> f32 {
    let width = (tab_count as f32 * (WIDTH + GAP)).min(available * 0.5);
    if width >= 30.0 { width } else { 0.0 }
}

pub enum Action {
    Select,
    Close,
}

pub struct Tab<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub tooltip: &'a str,
    pub icon: Icon,
    pub selected: bool,
    pub loading: bool,
    pub pinned: bool,
    pub close_label: &'a str,
}

impl Tab<'_> {
    pub fn show(&self, ui: &mut Ui, palette: &Palette, width: f32) -> Option<Action> {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(HEIGHT)), Sense::hover());
        let id = ui.scope_id().with(self.id);
        let close_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 12.0, rect.center().y),
            Vec2::splat(20.0),
        );
        let tab = ui.interact(rect.with_max_x(close_rect.left()), id, Sense::click());
        let close = ui.interact(close_rect, id.with("close"), Sense::click());
        let hovered = tab.hovered() || close.hovered();
        let focused = tab.has_focus() || close.has_focus();

        tab.widget_info(|| {
            WidgetInfo::selected(
                egui::Role::RadioButton,
                ui.is_enabled(),
                self.selected,
                self.title,
            )
        });
        close.widget_info(|| {
            WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), self.close_label)
        });
        crate::render_cache::record_widget(&tab);
        crate::render_cache::record_widget(&close);
        if self.selected || hovered || focused {
            let fill = if self.selected {
                palette.surface_sidebar_selected
            } else {
                palette.surface_sidebar_hover
            };
            ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
            if self.selected || focused {
                let border = if focused {
                    palette.border_focus
                } else {
                    palette.border
                };
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );
            }
        }

        let cy = rect.center().y;
        let at = Pos2::new(rect.left() + 13.0, cy);
        let icon_color = if self.selected {
            palette.accent_bright
        } else {
            palette.foreground_muted
        };
        if self.loading {
            paint_spinner(
                ui.painter(),
                at,
                5.5,
                icon_color,
                ui.input(|input| input.time),
            );
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else {
            paint_icon(ui, self.icon, at, 12.0, icon_color);
        }
        let text_left = rect.left() + 25.0;
        let text_right = if self.pinned {
            close_rect.left() - 16.0
        } else {
            close_rect.left() - 3.0
        };
        paint_truncated_text(
            ui.painter(),
            text_left,
            cy,
            (text_right - text_left).max(0.0),
            self.title,
            ui_font(Weight::Medium, 12.0),
            if self.selected || hovered {
                palette.foreground
            } else {
                palette.foreground_muted
            },
        );
        if self.pinned && close_rect.left() - 14.0 >= text_left {
            let pin_at = Pos2::new(close_rect.left() - 7.0, cy);
            paint_icon(ui, Icon::Pin, pin_at, 11.0, palette.accent_bright);
        }

        if self.selected || hovered || focused {
            if close.hovered() {
                ui.painter().rect_filled(
                    close_rect.shrink(1.0),
                    CornerRadius::same(4),
                    palette.surface_hover,
                );
            }
            paint_icon(
                ui,
                Icon::X,
                close_rect.center(),
                10.0,
                if close.hovered() || close.has_focus() {
                    palette.foreground
                } else {
                    palette.foreground_muted
                },
            );
        }

        if self.selected {
            reveal_selection(ui, ui.scope_id().with("revealed_tab"), self.id, rect);
        }
        let tab = tooltip(tab, palette, self.tooltip, None);
        let close = tooltip(close, palette, self.close_label, None);
        if close.clicked() {
            Some(Action::Close)
        } else if tab.clicked() {
            Some(Action::Select)
        } else {
            None
        }
    }
}

fn reveal_selection(ui: &Ui, id: Id, tab_id: &str, rect: Rect) {
    let changed = ui.data_mut(|data| {
        let previous = data.get_temp_mut_or_default::<String>(id);
        if previous == tab_id {
            false
        } else {
            previous.clear();
            previous.push_str(tab_id);
            true
        }
    });
    if changed {
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
}

#[cfg(test)]
mod tests {
    use super::{GAP, NARROWEST, WIDTH, tab_width};

    #[test]
    fn tabs_narrow_down_before_the_strip_scrolls() {
        assert_eq!(tab_width(1, 400.0), WIDTH);
        let width = tab_width(3, 400.0);
        assert!(width < WIDTH && 3.0 * width + 2.0 * GAP <= 400.0);
        assert_eq!(tab_width(9, 400.0), NARROWEST);
    }
}
