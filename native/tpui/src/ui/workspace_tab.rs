use crate::icons::Icon;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{IconButton, paint_icon, paint_spinner, paint_truncated_text, tooltip};
use egui::{
    Align, CornerRadius, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use fastframe_fonts::Weight;
use std::time::Duration;

pub const WIDTH: f32 = 140.0;
pub const GAP: f32 = 4.0;
pub const NEW_CONTROL_WIDTH: f32 = 36.0;

pub fn new_control(ui: &mut Ui, palette: &Palette, icon: Icon, label: &str) -> Response {
    let response = IconButton::new(icon, label).show(ui, palette);
    let at = response.rect.center() + Vec2::new(7.0, 6.0);
    let tint = if response.hovered() {
        palette.accent_bright
    } else {
        palette.foreground_muted
    };
    ui.painter().circle_filled(at, 5.0, palette.surface_sidebar);
    paint_icon(ui, Icon::Plus, at, 8.0, tint);
    response
}

pub enum Action {
    Select,
    Close,
}

pub struct Tab<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub icon: Icon,
    pub selected: bool,
    pub loading: bool,
    pub close_label: &'a str,
}

impl Tab<'_> {
    pub fn show(&self, ui: &mut Ui, palette: &Palette, width: f32) -> Option<Action> {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(26.0)), Sense::hover());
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
        paint_truncated_text(
            ui.painter(),
            text_left,
            cy,
            (close_rect.left() - text_left - 3.0).max(0.0),
            self.title,
            ui_font(Weight::Medium, 12.0),
            if self.selected || hovered {
                palette.foreground
            } else {
                palette.foreground_muted
            },
        );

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
        let tab = tooltip(tab, palette, self.title, None);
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
