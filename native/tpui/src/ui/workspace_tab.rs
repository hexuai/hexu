use super::tabs::{CLOSE_W, GAP, HEIGHT, MARK_W, PIN_W, WIDEST, fit_widths};
use crate::icons::Icon;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    IconButton, cached_no_wrap_galley, hover_fill, paint_icon, paint_spinner, paint_truncated_text, pointer_in,
    tooltip,
};
use egui::{
    Align, Color32, CornerRadius, Id, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
use fastframe_fonts::Weight;
use std::time::Duration;

/// Tabs shrink to this before the strip scrolls.
const NARROWEST: f32 = 96.0;

pub enum Action {
    Select,
    Close,
}

/// A tab beside those of the agents, for a terminal, a web page or the arena.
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

/// The room that a strip of tabs takes in the tab bar.
#[derive(Default)]
pub struct Rail {
    tabs: Vec<f32>,
    /// With the gap before the first tab, or 0 without tabs.
    pub width: f32,
}

impl Rail {
    /// Sizes the tabs to their titles. The strip takes at most half of `available`.
    pub fn new<T: AsRef<str>>(ui: &Ui, titles: impl Iterator<Item = T>, pinned: bool, available: f32) -> Self {
        let around = MARK_W + CLOSE_W + if pinned { PIN_W } else { 0.0 };
        let mut tabs: Vec<f32> = titles
            .map(|title| {
                (around + title_width(ui, title.as_ref())).ceil().min(ui_row(WIDEST))
            })
            .collect();
        let most = available * 0.5;
        if tabs.is_empty() || most < NARROWEST {
            return Self::default();
        }
        fit_widths(&mut tabs, most - GAP, NARROWEST);
        let width = tabs.iter().map(|width| GAP + width).sum::<f32>().min(most);
        Self { tabs, width }
    }

    /// Draws the strip from `left` on. Returns the place of the tab that was clicked.
    pub fn show<'a>(
        &self,
        ui: &mut Ui,
        palette: &Palette,
        id_salt: &str,
        (left, cy): (f32, f32),
        tabs: impl Iterator<Item = Tab<'a>>,
    ) -> Option<(usize, Action)> {
        if self.width == 0.0 {
            return None;
        }
        let height = ui_row(HEIGHT);
        let strip = Rect::from_min_size(
            Pos2::new(left + GAP, cy - height / 2.0),
            Vec2::new(self.width - GAP, height),
        );
        let layout = Layout::left_to_right(Align::Center);
        let mut row = ui.new_child(UiBuilder::new().max_rect(strip).layout(layout));
        row.set_clip_rect(strip.intersect(ui.clip_rect()));
        egui::ScrollArea::horizontal()
            .id_salt(id_salt)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut row, |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let mut clicked = None;
                for (i, (tab, width)) in tabs.zip(&self.tabs).enumerate() {
                    clicked = tab.show(ui, palette, *width).map(|action| (i, action)).or(clicked);
                }
                clicked
            })
            .inner
    }
}

fn title_font() -> egui::FontId {
    ui_font(Weight::Regular, 13.0)
}

fn title_width(ui: &Ui, title: &str) -> f32 {
    cached_no_wrap_galley(ui.painter(), title, title_font(), Color32::PLACEHOLDER).size().x
}

impl Tab<'_> {
    fn show(&self, ui: &mut Ui, palette: &Palette, width: f32) -> Option<Action> {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(HEIGHT)), Sense::hover());
        let id = ui.scope_id().with(self.id);
        let tab = ui.interact(rect, id, Sense::click());
        tab.widget_info(|| {
            WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), self.selected, self.title)
        });
        crate::render_cache::record_widget(&tab);
        let radius = CornerRadius::same(6);
        let lit = tab.has_focus() || pointer_in(ui, rect);
        let hot = self.selected || lit;
        if self.selected {
            ui.painter().rect_filled(rect, radius, palette.surface_sidebar_selected);
        } else if lit {
            ui.painter().rect_filled(rect, radius, hover_fill(palette));
        }
        if tab.has_focus() {
            let stroke = Stroke::new(1.0, palette.border_focus);
            ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }

        let color = if hot { palette.foreground } else { palette.foreground_muted };
        let cy = rect.center().y;
        let mark = Pos2::new(rect.left() + 16.0, cy);
        if self.loading {
            paint_spinner(ui.painter(), mark, 6.0, color, ui.input(|input| input.time));
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else {
            paint_icon(ui, self.icon, mark, 14.0, color);
        }
        let tail = CLOSE_W + if self.pinned { PIN_W } else { 0.0 };
        let left = rect.left() + MARK_W;
        let room = (rect.right() - tail + 1.0 - left).max(0.0);
        paint_truncated_text(ui.painter(), left, cy, room, self.title, title_font(), color);
        if self.pinned {
            let at = Pos2::new(rect.right() - 31.0, cy);
            paint_icon(ui, Icon::Pin, at, 12.0, palette.accent_bright);
        }

        let mut action = tab.clicked().then_some(Action::Select);
        if hot {
            let at = Pos2::new(rect.right() - 14.0, cy);
            let close = IconButton::new(Icon::X, self.close_label).tiny();
            if close.show_at(ui, palette, at, id.with("close")).clicked() {
                action = Some(Action::Close);
            }
        }
        if tab.middle_clicked() {
            action = Some(Action::Close);
        }
        if self.selected {
            reveal_selection(ui, ui.scope_id().with("revealed_tab"), self.id, rect);
        }
        if self.tooltip != self.title || title_width(ui, self.title) > room {
            tooltip(tab, palette, self.tooltip, None);
        }
        action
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
