//! The strip of open agents above the content. Tabs shrink to share the strip, and once they are
//! at their narrowest it scrolls, with an arrow at each end and a menu of every tab.

use crate::flow;
use crate::icons::Icon;
use crate::motion::{self, Pill};
use crate::protocol::AgentStatus;
use crate::session::{kept_scroll, recall, remember};
use crate::state::{ActiveView, AgentEntry, AppState};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::paint_fade;
use crate::ui::widgets::{
    IconButton, MENU_ROW_HEIGHT, MenuRow, cached_no_wrap_galley, context_menu, has_open_menu, hover_fill,
    menu_row, menu_separator, paint_hover, paint_icon, paint_status_indicator, paint_truncated_text,
    pointer_in, selected_fill, tooltip,
};
use egui::emath::TSTransform;
use egui::{Color32, CornerRadius, Id, Pos2, Rect, Sense, Ui, Vec2};
use fastframe_fonts::Weight;
use std::ops::RangeInclusive;

const HEIGHT: f32 = 28.0;
const GAP: f32 = 4.0;
const WIDEST: f32 = 220.0;
/// Tabs shrink to this before the strip scrolls.
const NARROWEST: f32 = 140.0;
/// Room for the mark before the title and the close button after it.
const MARK_W: f32 = 30.0;
const CLOSE_W: f32 = 29.0;
/// Width of the fade where tabs continue past an edge.
const FADE: f32 = 24.0;
/// How much of the next tab shows beside the selected one.
const PEEK: f32 = 36.0;
/// Width of an arrow or the menu button beside a strip that scrolls.
const CONTROL: f32 = 26.0;
const MENU_WIDTH: f32 = 320.0;

/// What a click in the strip or one of its menus asks for.
enum Action {
    Select(String),
    Close(String),
    CloseOthers(String),
    CloseRight(String),
    Archive(String),
    CopyDirectory(String),
}

/// Narrows the widest tabs until all fit into `room`, but none below `NARROWEST`. Returns whether
/// they fit.
fn fit_widths(widths: &mut [f32], room: f32) -> bool {
    let gaps = GAP * widths.len().saturating_sub(1) as f32;
    let room = room - gaps;
    if widths.iter().sum::<f32>() <= room {
        return true;
    }
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    // Tabs narrower than their share leave the rest of it to the others.
    let (mut left, mut cap) = (room, NARROWEST);
    for (i, width) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - i) as f32;
        if *width > share {
            cap = share.floor();
            break;
        }
        left -= width;
    }
    let cap = cap.max(NARROWEST);
    for width in &mut *widths {
        *width = width.min(cap);
    }
    widths.iter().sum::<f32>() <= room
}

/// Selects the tab `by` places from the current one, around the ends.
pub fn step_tab(state: &mut AppState, by: isize) {
    let tabs = state.workspace_tabs();
    if tabs.is_empty() {
        return;
    }
    let current = state.selected_agent_id.as_deref();
    let next = match current.and_then(|id| tabs.iter().position(|tab| tab == id)) {
        Some(at) => (at as isize + by).rem_euclid(tabs.len() as isize) as usize,
        None => 0,
    };
    state.select_agent(tabs[next].clone());
}

/// Selects the tab with this number, counted from 1. The number 9 stands for the last one.
pub fn jump_to_tab(state: &mut AppState, number: usize) {
    let tabs = state.workspace_tabs();
    let tab = if number == 9 { tabs.last() } else { tabs.get(number - 1) };
    if let Some(id) = tab {
        state.select_agent(id.clone());
    }
}

/// The most urgent state in need of a look among tabs that are out of sight.
fn urgent(statuses: impl Iterator<Item = AgentStatus>) -> Option<AgentStatus> {
    let calls = |status: &AgentStatus| {
        matches!(status, AgentStatus::NeedsInput | AgentStatus::Failed | AgentStatus::Unread)
    };
    statuses.filter(calls).min()
}

/// Draws the open tabs within `span` and returns the right edge of what it took. A wheel anywhere
/// over `bar` scrolls them.
pub fn show_tabs(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    bar: Rect,
    span: RangeInclusive<f32>,
    cy: f32,
) -> f32 {
    let (left, right) = (*span.start(), *span.end());
    let mut tabs = state.workspace_tabs();
    tabs.retain(|id| state.agents.contains_key(id));
    if tabs.is_empty() || right - left < 40.0 {
        return left;
    }
    let selected = (state.active_view == ActiveView::Conversation)
        .then(|| state.selected_agent_id.clone())
        .flatten();
    let font = ui_font(Weight::Regular, 13.0);
    let mut widths: Vec<f32> = tabs
        .iter()
        .map(|id| {
            let title = state.agents[id].snapshot.display_title();
            let text = cached_no_wrap_galley(ui.painter(), title, font.clone(), p.foreground);
            (MARK_W + text.size().x + CLOSE_W).ceil().min(ui_row(WIDEST))
        })
        .collect();
    let natural = widths.clone();
    let scrolls = !fit_widths(&mut widths, right - left);
    // A strip too short for the arrows keeps the menu.
    let arrows = scrolls && right - left >= 240.0;
    let mut strip = left..=right;
    if scrolls {
        let before = if arrows { CONTROL } else { 0.0 };
        let after = if arrows { 2.0 * CONTROL } else { CONTROL };
        strip = left + before..=right - after;
    }
    let row = Rect::from_x_y_ranges(
        strip,
        (cy - HEIGHT * 0.5).round()..=(cy + HEIGHT * 0.5).round(),
    );

    // Bring the selected tab into view when it changes or the strip shrinks, not while the user scrolls.
    let reveal_id = Id::unique("tabs_revealed_mem");
    let last = ui
        .data(|d| d.get_temp::<(Option<String>, f32)>(reveal_id))
        .or_else(|| recall::<(Option<String>, f32)>("tabs/revealed"));
    let reveal = last
        .as_ref()
        .is_none_or(|(tab, width)| *tab != selected || row.width() < *width);
    if last
        .as_ref()
        .is_none_or(|(tab, width)| *tab != selected || (*width - row.width()).abs() > 0.01)
    {
        ui.data_mut(|d| d.insert_temp(reveal_id, (selected.clone(), row.width())));
        remember("tabs/revealed", (&selected, row.width()));
    }

    let mut action = None;
    let page_id = Id::unique("tabs_page");
    let page: Option<f32> = ui.data_mut(|d| d.remove_temp(page_id));
    // The scroll area takes the wheel over the tabs only, not beside them or at the screen's edge.
    let beside = scrolls && ui.rect_contains_pointer(bar) && !ui.rect_contains_pointer(row);
    let wheel = if beside {
        ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta))
    } else {
        Vec2::ZERO
    };
    let wheel = wheel.x + wheel.y;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row));
    // A wheel turns the strip sideways.
    child.style_mut().always_scroll_the_only_direction = true;
    // The strip paints its own fades. Those of the area flash when a tab at an end is revealed.
    child.spacing_mut().scroll.fade.strength = 0.0;
    let area = egui::ScrollArea::horizontal()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    let output = kept_scroll(&mut child, "tabs", area, |ui, area| {
        // The wheel is smooth already.
        let area = if wheel == 0.0 { area } else { area.animated(false) };
        area.show(ui, |ui| {
            if wheel != 0.0 {
                ui.scroll_with_delta(Vec2::new(wheel, 0.0));
            }
            if let Some(page) = page {
                ui.scroll_with_delta(Vec2::new(-page, 0.0));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let pill = Pill::new(ui, Id::unique("tabs_pill"));
                // The tabs of another workspace are there at once.
                let strip = Id::unique(("tabs", &state.selected_workspace_id));
                let stays = flow::stays(strip);
                for (at, id) in tabs.iter().enumerate() {
                    let tab = Tab {
                        id,
                        entry: &state.agents[id],
                        width: widths[at],
                        cut: widths[at] < natural[at] || natural[at] >= ui_row(WIDEST),
                        active: selected.as_deref() == Some(id.as_str()),
                        reveal,
                        is_last: at + 1 == tabs.len(),
                        is_only: tabs.len() == 1,
                    };
                    let (from, before, left) = (motion::mark(ui), pill.place(), ui.cursor().left());
                    if let Some(asked) = show_tab(ui, state, p, &pill, &tab) {
                        action = Some(asked);
                    }
                    // A new tab opens to the right, and moves those after it out of the way.
                    let (key, place) = (strip.with(id), left - ui.min_rect().left());
                    let by = Vec2::new(flow::toward(key, place, 0.3) - place, 0.0);
                    let start = if stays { 0.0 } else { widths[at] };
                    let width = flow::toward_from(key.with("width"), start, widths[at], 0.3);
                    if by.x != 0.0 || width != widths[at] {
                        let clip = ui.clip_rect().with_min_x(left + by.x).with_max_x(left + by.x + width);
                        let clip = clip.intersect(ui.clip_rect());
                        motion::shift(ui, from, TSTransform::from_translation(by), clip);
                        if pill.place() != before {
                            pill.carry(by, Rect::EVERYTHING);
                        }
                    }
                }
                pill.paint(ui, 6, p.surface_sidebar.blend(p.surface_sidebar_selected));
            });
        })
    });

    let view = output.inner_rect;
    let hidden_left = output.state.clamped_offset().x;
    let hidden_right = output.content_size.x - view.width() - hidden_left;
    let shell = p.surface_sidebar;
    let clear = shell.gamma_multiply(0.0);
    if hidden_left > 1.0 {
        paint_fade(ui, view.with_max_x(view.left() + FADE), shell, clear);
    }
    if hidden_right > 1.0 {
        paint_fade(ui, view.with_min_x(view.right() - FADE), clear, shell);
    }
    if arrows {
        let mut x = -hidden_left;
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for (id, width) in tabs.iter().zip(&widths) {
            let middle = x + width * 0.5;
            if middle < 0.0 {
                before.push(state.agents[id].snapshot.agent_status());
            } else if middle > view.width() {
                after.push(state.agents[id].snapshot.agent_status());
            }
            x += width + GAP;
        }
        let step = (view.width() * 0.8).max(NARROWEST);
        let sides = [
            (Icon::ChevronLeft, "Earlier tabs", row.left() - CONTROL * 0.5, hidden_left, before, -step),
            (Icon::ChevronRight, "Later tabs", row.right() + CONTROL * 0.5, hidden_right, after, step),
        ];
        for (icon, tip, x, hidden, statuses, step) in sides {
            let center = Pos2::new(x, cy);
            if hidden <= 1.0 {
                let faint = p.foreground_extra_muted.gamma_multiply(0.45);
                paint_icon(ui, icon, center, 14.0, faint);
                continue;
            }
            let button = IconButton::new(icon, tip).small();
            if button.show_at(ui, p, center, ui.scope_id().with(tip)).clicked() {
                ui.data_mut(|d| d.insert_temp(page_id, step));
                ui.ctx().request_repaint();
            }
            if let Some(status) = urgent(statuses.into_iter()) {
                let at = center + Vec2::new(8.0, -8.0);
                ui.painter().circle(at, 3.5, dot_color(p, status), (1.5, shell));
            }
        }
    }
    if scrolls {
        let center = Pos2::new(right - CONTROL * 0.5, cy);
        if let Some(asked) = show_all_tabs(ui, state, p, center, &tabs, selected.as_deref()) {
            action = Some(asked);
        }
    }

    match action {
        Some(Action::Archive(id)) => {
            state.archive_agent(id);
            state.sidebar_tree.mark_dirty();
        }
        Some(Action::CloseOthers(id)) => state.close_other_tabs(&id),
        Some(Action::CloseRight(id)) => state.close_tabs_to_right(&id),
        Some(Action::Close(id)) => state.close_tab(&id),
        Some(Action::Select(id)) => state.select_agent(id),
        Some(Action::CopyDirectory(dir)) => {
            crate::clipboard::write_clipboard_text(ui.ctx(), &dir);
            state.show_toast("Copied directory");
        }
        None => {}
    }
    if scrolls { right } else { left + output.content_size.x }
}

const fn dot_color(p: &Palette, status: AgentStatus) -> Color32 {
    match status {
        AgentStatus::NeedsInput => p.dot_warning,
        AgentStatus::Running => p.dot_running,
        AgentStatus::Failed => p.dot_danger,
        AgentStatus::Unread => p.dot_success,
        AgentStatus::Idle => p.dot_idle,
    }
}

/// The state of an agent, or what it is while there is nothing to report.
fn paint_mark(ui: &Ui, state: &AppState, p: &Palette, entry: &AgentEntry, at: Pos2) {
    let status = entry.snapshot.agent_status();
    let at = at + motion::paint_moment(ui.painter(), p, at, &entry.snapshot.id);
    if status != AgentStatus::Idle {
        paint_status_indicator(ui.painter(), at, status, p, state.anim_time());
        return;
    }
    let icon = if state.subagents.owner(&entry.snapshot.id).is_some() {
        Icon::Bot
    } else {
        Icon::for_provider(&entry.snapshot.provider)
    };
    paint_icon(ui, icon, at, 14.0, p.foreground_muted);
}

struct Tab<'a> {
    id: &'a str,
    entry: &'a AgentEntry,
    width: f32,
    /// Whether the title may be cut short.
    cut: bool,
    active: bool,
    /// Whether to scroll to the active tab.
    reveal: bool,
    is_last: bool,
    is_only: bool,
}

fn show_tab(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    pill: &Pill,
    tab: &Tab<'_>,
) -> Option<Action> {
    let Tab { id, entry, active, .. } = *tab;
    let mut action = None;
    let title = entry.snapshot.display_title();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tab.width, HEIGHT), Sense::click());
    crate::render_cache::record_widget(&resp);
    if active && tab.reveal {
        ui.scroll_to_rect(rect.expand2(Vec2::new(PEEK, 0.0)), None);
    }
    let lit = resp.has_focus() || has_open_menu(ui, &resp) || pointer_in(ui, rect);
    let hot = active || lit;
    // Until the pill is there, the tab under the pointer stays lit.
    let bare = !active || pill.select(ui, Id::unique(("tab", id)), rect);
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), lit && bare);
    let fill = p.surface_sidebar.blend(if active { p.surface_sidebar_selected } else { hover_fill(p) });
    let cy = rect.center().y;
    paint_mark(ui, state, p, entry, Pos2::new(rect.left() + 16.0, cy));
    // A cut title runs on below the close button, so that it does not change when that shows.
    let tail = if tab.cut { 8.0 } else { CLOSE_W };
    paint_truncated_text(
        ui.painter(),
        rect.left() + MARK_W,
        cy,
        tab.width - MARK_W - tail + 1.0,
        title,
        ui_font(Weight::Regular, 13.0),
        if hot { p.foreground } else { p.foreground_muted },
    );
    if hot && tab.cut && !(active && bare) {
        let solid = rect.with_min_x(rect.right() - CLOSE_W + 3.0);
        let radius = CornerRadius { ne: 6, se: 6, ..CornerRadius::ZERO };
        let fade = Rect::from_x_y_ranges(solid.left() - 14.0..=solid.left(), rect.y_range());
        paint_fade(ui, fade, fill.gamma_multiply(0.0), fill);
        ui.painter().rect_filled(solid, radius, fill);
    }
    if hot {
        let center = Pos2::new(rect.right() - 14.0, cy);
        let close = IconButton::new(Icon::X, "Close tab").tiny();
        let close = if active { close.shortcut("Ctrl+W") } else { close };
        if close.show_at(ui, p, center, ui.scope_id().with(("close_tab", id))).clicked() {
            action = Some(Action::Close(id.to_owned()));
        }
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, title)
    });
    context_menu(&resp, |ui| {
        if let Some(asked) = show_tab_menu(ui, state, p, tab) {
            action = Some(asked);
        }
    });
    if resp.middle_clicked() {
        action = Some(Action::Close(id.to_owned()));
    } else if resp.clicked() && action.is_none() {
        action = Some(Action::Select(id.to_owned()));
    }
    if tab.cut {
        tooltip(resp, p, title, None);
    }
    action
}

fn show_tab_menu(ui: &mut Ui, state: &AppState, p: &Palette, tab: &Tab<'_>) -> Option<Action> {
    let id = tab.id.to_owned();
    let row = |ui: &mut Ui, icon: Icon, label: &str, shortcut: &str, danger: bool| {
        let row = MenuRow {
            icon: Some(icon),
            label,
            shortcut,
            danger,
            ..Default::default()
        };
        menu_row(ui, p, row).clicked()
    };
    let mut action = None;
    if row(ui, Icon::X, "Close tab", if tab.active { "Ctrl+W" } else { "" }, false) {
        action = Some(Action::Close(id.clone()));
    }
    if !tab.is_only && row(ui, Icon::X, "Close other tabs", "", false) {
        action = Some(Action::CloseOthers(id.clone()));
    }
    if !tab.is_last && row(ui, Icon::ArrowRight, "Close tabs to the right", "", false) {
        action = Some(Action::CloseRight(id.clone()));
    }
    let cwd = &tab.entry.snapshot.cwd;
    if !cwd.is_empty() {
        menu_separator(ui, p);
        if row(ui, Icon::Copy, "Copy directory", "", false) {
            action = Some(Action::CopyDirectory(cwd.clone()));
        }
    }
    menu_separator(ui, p);
    let is_subagent = state.subagents.owner(tab.id).is_some();
    let archive = if is_subagent { "Archive subagent" } else { "Archive agent" };
    if row(ui, Icon::Archive, archive, "", true) {
        action = Some(Action::Archive(id));
    }
    action
}

/// A button with a menu of every tab, for a strip that cannot show them all.
fn show_all_tabs(
    ui: &Ui,
    state: &AppState,
    p: &Palette,
    center: Pos2,
    tabs: &[String],
    selected: Option<&str>,
) -> Option<Action> {
    let popup_id = ui.scope_id().with("all_tabs");
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let tip = format!("All {} tabs", tabs.len());
    let button = IconButton::new(Icon::ChevronDown, &tip).small().active(open);
    let resp = button.show_at(ui, p, center, ui.scope_id().with("all_tabs_button"));
    let mut action = None;
    egui::Popup::menu(&resp)
        .id(popup_id)
        .gap(4.0)
        .align(egui::RectAlign::BOTTOM_END)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(MENU_WIDTH);
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for id in tabs {
                    let asked = menu_tab(ui, state, p, id, selected == Some(id.as_str()), !open);
                    if matches!(asked, Some(Action::Select(_))) {
                        ui.close();
                    }
                    action = asked.or(action.take());
                }
            });
        });
    action
}

fn menu_tab(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    id: &str,
    selected: bool,
    just_opened: bool,
) -> Option<Action> {
    let entry = &state.agents[id];
    let title = entry.snapshot.display_title();
    let size = Vec2::new(ui.available_width(), ui_row(MENU_ROW_HEIGHT));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if selected && just_opened {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
    }
    let hot = resp.has_focus() || pointer_in(ui, rect);
    if hot || selected {
        let fill = if selected { selected_fill(p) } else { hover_fill(p) };
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    }
    let cy = rect.center().y;
    paint_mark(ui, state, p, entry, Pos2::new(rect.left() + 15.0, cy));
    let mut action = None;
    if hot {
        let at = Pos2::new(rect.right() - 14.0, cy);
        let close = IconButton::new(Icon::X, "Close tab").tiny();
        if close.show_at(ui, p, at, resp.id.with("close")).clicked() {
            action = Some(Action::Close(id.to_owned()));
        }
    }
    let width = rect.width() - 30.0 - 28.0;
    let font = ui_font(Weight::Regular, 13.0);
    paint_truncated_text(ui.painter(), rect.left() + 30.0, cy, width, title, font, p.foreground);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, title)
    });
    if resp.middle_clicked() {
        action = Some(Action::Close(id.to_owned()));
    } else if resp.clicked() && action.is_none() {
        action = Some(Action::Select(id.to_owned()));
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_shrink_from_the_widest_before_the_strip_scrolls() {
        let mut widths = [120.0, 200.0, 220.0];
        assert!(fit_widths(&mut widths, 600.0));
        assert_eq!(widths, [120.0, 200.0, 220.0]);

        assert!(fit_widths(&mut widths, 448.0));
        assert_eq!(widths, [120.0, 160.0, 160.0]);

        assert!(!fit_widths(&mut widths, 300.0));
        assert_eq!(widths, [120.0, NARROWEST, NARROWEST]);
    }

    #[test]
    fn a_tab_narrower_than_the_minimum_keeps_its_width() {
        let mut widths = [80.0, 220.0, 220.0];
        assert!(!fit_widths(&mut widths, 200.0));
        assert_eq!(widths, [80.0, NARROWEST, NARROWEST]);
    }

    #[test]
    fn an_arrow_reports_only_tabs_that_want_a_look() {
        use AgentStatus::{Failed, Idle, NeedsInput, Running, Unread};
        assert_eq!(urgent([Idle, Running].into_iter()), None);
        assert_eq!(urgent([Unread, Failed, Running].into_iter()), Some(Failed));
        assert_eq!(urgent([Unread, NeedsInput].into_iter()), Some(NeedsInput));
    }
}
