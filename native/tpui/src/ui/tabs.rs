//! Open agent tabs above or to the left of the content. Tabs can be grouped into collapsible colored
//! chips, split into side-by-side or stacked panes, or selected together for multi-tab messaging.
//! Top tabs shrink to share the strip, and once they are at their narrowest it scrolls, with an arrow
//! at each end and a menu of every tab.

use crate::flow;
use crate::icons::Icon;
use crate::motion::{self, Pill};
use crate::protocol::AgentStatus;
use crate::session::{kept_scroll, recall, remember};
use crate::state::{ActiveView, AgentEntry, AppState};
use crate::tabs_layout::{SplitAxis, StripEntry, TabGroup, TabGroupColor};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::paint_fade;
use crate::ui::tab_drag::{self, DragSource, TabBarDrag};
use crate::ui::widgets::{
    FieldStyle, IconButton, MENU_ROW_HEIGHT, MenuRow, cached_no_wrap_galley, context_menu,
    has_open_menu, hover_fill, menu_row, menu_separator, paint_icon, paint_icon_at,
    paint_status_indicator, paint_truncated_text, pointer_in, selected_fill, text_field, tooltip,
};
use egui::emath::TSTransform;
use egui::{
    Color32, CornerRadius, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use fastframe_fonts::Weight;
use std::collections::HashSet;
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
const GROUP_CHIP_MAX_W: f32 = 148.0;

/// What a click in the strip or one of its menus asks for.
enum Action {
    Select(String),
    Close(String),
    CloseOthers(String),
    CloseRight(String),
    Archive(String),
    CopyDirectory(String),
    SplitWith(String, SplitAxis),
    CloseSplitPane(u64),
    UnsplitAll,
    ToggleBroadcast(String),
    NewGroup(String),
    AddToGroup(String, String),
    RemoveFromGroup(String),
    ToggleGroupCollapsed(String),
    RenameGroup(String, String),
    SetGroupColor(String, TabGroupColor),
    SplitGroup(String, SplitAxis),
    BroadcastGroup(String),
    Ungroup(String),
    CloseGroup(String),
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
    let tabs = state.tab_groups.visual_tabs(&state.displayed_workspace_tabs());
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
    let tabs = state.tab_groups.visual_tabs(&state.displayed_workspace_tabs());
    let tab = if number == 9 {
        tabs.last()
    } else {
        tabs.get(number - 1)
    };
    if let Some(id) = tab {
        state.select_agent(id.clone());
    }
}

/// The most urgent state in need of a look among tabs that are out of sight.
fn urgent(statuses: impl Iterator<Item = AgentStatus>) -> Option<AgentStatus> {
    let calls = |status: &AgentStatus| {
        matches!(
            status,
            AgentStatus::NeedsInput | AgentStatus::Failed | AgentStatus::RateLimited | AgentStatus::Unread
        )
    };
    statuses.filter(calls).min()
}

/// Display text of a group chip (adds member count when collapsed).
fn group_chip_label(group: &TabGroup, visible_count: usize) -> String {
    let name = group.name.trim();
    if group.collapsed {
        if name.is_empty() {
            visible_count.to_string()
        } else {
            format!("{name} · {visible_count}")
        }
    } else {
        name.to_owned()
    }
}

fn measure_group_chip(ui: &Ui, p: &Palette, group: &TabGroup, visible_count: usize) -> f32 {
    let label = group_chip_label(group, visible_count);
    if label.is_empty() {
        return 26.0;
    }
    let font = ui_font(Weight::Medium, 12.0);
    let text = cached_no_wrap_galley(ui.painter(), &label, font, p.foreground);
    // Left pad + dot + gap + text + right pad
    (22.0 + text.size().x + 10.0).ceil().min(ui_row(GROUP_CHIP_MAX_W))
}

/// One flat rendered item in the horizontal strip (either a group chip or a visible tab).
enum StripSlot {
    GroupChip {
        group_id: String,
        members: Vec<String>,
        width: f32,
        collapsed: bool,
    },
    Tab {
        id: String,
        group_id: Option<String>,
        group_color: Option<Color32>,
        tab_idx: usize,
    },
}

pub fn show_left_tabs(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let raw_tabs = state.displayed_workspace_tabs();
    let entries = state.tab_groups.ordered_strip(&raw_tabs);
    let visual_tabs = state.tab_groups.visual_tabs(&raw_tabs);
    let split_visible: HashSet<_> = state.split_visible_agents().into_iter().collect();
    let selected = state
        .selected_agent_id
        .as_deref()
        .filter(|_| state.active_view == ActiveView::Conversation);

    let mut action = None;
    egui::Panel::left("paseo_left_tabs")
        .resizable(true)
        .default_size(240.0)
        .size_range(160.0..=440.0)
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(p.surface_sidebar).inner_margin(8))
        .show(ui, |ui| {
            ui.add_space(super::sidebar::BAR_HEIGHT - 8.0);
            if entries.is_empty() {
                let label = if state.tab_filter_query().is_some() && !state.workspace_tabs().is_empty() {
                    "No matching tabs"
                } else {
                    "No open tabs"
                };
                ui.colored_label(p.foreground_muted, label);
                return;
            }
            let reveal_id = ui.scope_id().with("revealed_tab");
            let previous = ui.data_mut(|data| {
                let previous = data.remove_temp::<String>(reveal_id);
                if let Some(id) = selected {
                    data.insert_temp(reveal_id, id.to_owned());
                }
                previous
            });
            let reveal = previous.as_deref() != selected;
            ui.spacing_mut().item_spacing.y = GAP;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let pill = Pill::new(ui, Id::unique("left_tabs_pill"));
                let render_tab = |ui: &mut Ui, id: &str, group: Option<&TabGroup>| {
                    let active = selected == Some(id);
                    let entry = &state.agents[id];
                    let width = ui.available_width();
                    let title = cached_no_wrap_galley(
                        ui.painter(),
                        entry.snapshot.display_title(),
                        ui_font(Weight::Regular, 13.0),
                        p.foreground,
                    );
                    let tab = Tab {
                        id,
                        entry,
                        width,
                        cut: width < MARK_W + title.size().x + CLOSE_W,
                        active,
                        in_split: split_visible.contains(id),
                        in_broadcast: state.broadcast.is_targeted(id),
                        group_id: group.map(|group| group.id.as_str()),
                        group_color: group.map(|group| group.color.color(p.dark)),
                        reveal,
                        is_last: visual_tabs.last().is_some_and(|last| last == id),
                        is_only: visual_tabs.len() == 1,
                        vertical: true,
                    };
                    show_tab(ui, state, &p, &pill, &tab).1
                };

                for entry in &entries {
                    match entry {
                        StripEntry::Tab(id) => {
                            action = render_tab(ui, id, None).or(action.take());
                        }
                        StripEntry::Group { group_id, members } => {
                            let Some(group) = state.tab_groups.get(group_id) else {
                                continue;
                            };
                            let width = ui.available_width();
                            let (rect, asked) = show_group_chip(
                                ui, state, &p, group, members, width, false, true,
                            );
                            action = asked.or(action.take());
                            if group.collapsed {
                                if reveal && members.iter().any(|id| selected == Some(id.as_str())) {
                                    ui.scroll_to_rect(rect, None);
                                }
                            } else {
                                ui.indent(group_id, |ui| {
                                    for id in members {
                                        action = render_tab(ui, id, Some(group)).or(action.take());
                                    }
                                });
                            }
                        }
                    }
                }
                pill.paint(ui, 6, p.surface_sidebar.blend(p.surface_sidebar_selected));
            });
        });
    apply_action(ui, state, action);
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
    let bar_drag = tab_drag::tab_bar_drag(ui.ctx(), state, bar);
    let raw_tabs = state.displayed_workspace_tabs();
    if raw_tabs.is_empty() || right - left < 40.0 {
        return left;
    }
    let selected = (state.active_view == ActiveView::Conversation)
        .then(|| state.selected_agent_id.clone())
        .flatten();
    let split_visible: HashSet<String> = state.split_visible_agents().into_iter().collect();

    let entries = state.tab_groups.ordered_strip(&raw_tabs);
    let visual_tabs = state.tab_groups.visual_tabs(&raw_tabs);

    // Flatten visible slots so group chips keep their exact width and visible tabs share the rest.
    let font = ui_font(Weight::Regular, 13.0);
    let mut slots: Vec<StripSlot> = Vec::with_capacity(raw_tabs.len() + state.tab_groups.groups.len());
    let mut tab_widths: Vec<f32> = Vec::with_capacity(raw_tabs.len());
    let mut chip_total_w = 0.0f32;
    for entry in &entries {
        match entry {
            StripEntry::Tab(id) => {
                let title = state.agents[id].snapshot.display_title();
                let text = cached_no_wrap_galley(ui.painter(), title, font.clone(), p.foreground);
                let w = (MARK_W + text.size().x + CLOSE_W).ceil().min(ui_row(WIDEST));
                let tab_idx = tab_widths.len();
                tab_widths.push(w);
                slots.push(StripSlot::Tab {
                    id: id.clone(),
                    group_id: None,
                    group_color: None,
                    tab_idx,
                });
            }
            StripEntry::Group { group_id, members } => {
                let Some(group) = state.tab_groups.get(group_id) else {
                    continue;
                };
                let chip_w = measure_group_chip(ui, p, group, members.len());
                chip_total_w += chip_w;
                let collapsed = group.collapsed;
                let gcolor = group.color.color(p.dark);
                slots.push(StripSlot::GroupChip {
                    group_id: group_id.clone(),
                    members: members.clone(),
                    width: chip_w,
                    collapsed,
                });
                if !collapsed {
                    for id in members {
                        let title = state.agents[id].snapshot.display_title();
                        let text =
                            cached_no_wrap_galley(ui.painter(), title, font.clone(), p.foreground);
                        let w = (MARK_W + text.size().x + CLOSE_W).ceil().min(ui_row(WIDEST));
                        let tab_idx = tab_widths.len();
                        tab_widths.push(w);
                        slots.push(StripSlot::Tab {
                            id: id.clone(),
                            group_id: Some(group_id.clone()),
                            group_color: Some(gcolor),
                            tab_idx,
                        });
                    }
                }
            }
        }
    }
    let natural = tab_widths.clone();
    let total_gaps = GAP * slots.len().saturating_sub(1) as f32;
    let tab_only_gaps = GAP * tab_widths.len().saturating_sub(1) as f32;
    let extra_fixed = chip_total_w + (total_gaps - tab_only_gaps).max(0.0);
    let room_for_tabs = (right - left - extra_fixed).max(0.0);
    let scrolls = if tab_widths.is_empty() {
        chip_total_w + total_gaps > right - left
    } else {
        !fit_widths(&mut tab_widths, room_for_tabs)
    };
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
    let mut slot_rects: Vec<Rect> = Vec::with_capacity(slots.len());
    let mut floating_tab: Option<(Rect, String, bool, bool, bool, Option<Color32>)> = None;
    let mut hovered_collapsed_group: Option<String> = None;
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
        let area = if wheel == 0.0 && bar_drag.is_none() {
            area
        } else {
            area.animated(false)
        };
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
                let strip = Id::unique(("tabs", &state.selected_workspace_id));
                let stays = flow::stays(strip);
                let content_left = ui.min_rect().left();
                // Track bounding X spans of expanded groups to paint a continuous colored underline.
                let mut group_spans: Vec<(Color32, f32, f32, f32)> = Vec::new();
                let mut active_span: Option<(String, Color32, f32, f32, f32)> = None;

                for slot in &slots {
                    match slot {
                        StripSlot::GroupChip {
                            group_id,
                            members,
                            width,
                            collapsed,
                        } => {
                            if let Some((_, c, x0, x1, y)) = active_span.take() {
                                group_spans.push((c, x0, x1, y));
                            }
                            if let Some(group) = state.tab_groups.get(group_id) {
                                let is_dragged_group = bar_drag.as_ref().is_some_and(|bd| {
                                    matches!(&bd.source, DragSource::Group { group_id: gid } if gid == group_id)
                                });
                                let drop_target_chip = *collapsed
                                    && bar_drag.as_ref().is_some_and(|bd| {
                                        matches!(&bd.source, DragSource::Tab { .. })
                                            && {
                                                let x = ui.cursor().left();
                                                let margin = (*width * 0.2).min(12.0);
                                                bd.pointer_x >= x + margin
                                                    && bd.pointer_x <= x + *width - margin
                                            }
                                    });
                                if drop_target_chip {
                                    hovered_collapsed_group = Some(group_id.clone());
                                }
                                let (rect, asked) = show_group_chip(
                                    ui,
                                    state,
                                    p,
                                    group,
                                    members,
                                    *width,
                                    is_dragged_group || drop_target_chip,
                                    false,
                                );
                                slot_rects.push(rect);
                                if asked.is_some() {
                                    action = asked;
                                }
                                if !*collapsed {
                                    active_span = Some((
                                        group_id.clone(),
                                        group.color.color(p.dark),
                                        rect.left(),
                                        rect.right(),
                                        rect.bottom(),
                                    ));
                                }
                            } else {
                                slot_rects.push(Rect::NOTHING);
                            }
                        }
                        StripSlot::Tab {
                            id,
                            group_id,
                            group_color,
                            tab_idx,
                        } => {
                            let is_active = selected.as_deref() == Some(id.as_str());
                            let in_split = state.is_split() && split_visible.contains(id);
                            let in_broadcast = state.broadcast.is_targeted(id);
                            let is_last = visual_tabs.last().is_some_and(|t| t == id)
                                || visual_tabs.len() == 1;
                            let dragged_in_bar = bar_drag.as_ref().filter(|bd| {
                                matches!(&bd.source, DragSource::Tab { id: did } if did == id)
                            });
                            let tab = Tab {
                                id,
                                entry: &state.agents[id],
                                width: tab_widths[*tab_idx],
                                cut: tab_widths[*tab_idx] < natural[*tab_idx]
                                    || natural[*tab_idx] >= ui_row(WIDEST),
                                active: is_active,
                                in_split,
                                in_broadcast,
                                group_id: group_id.as_deref(),
                                group_color: *group_color,
                                reveal: reveal && bar_drag.is_none(),
                                is_last,
                                is_only: visual_tabs.len() == 1,
                                vertical: false,
                            };
                            let (from, before, left) = (motion::mark(ui), pill.place(), ui.cursor().left());
                            let (key, place) = (strip.with(id), left - content_left);
                            let (rect, asked) = if let Some(bd) = dragged_in_bar {
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::new(tab.width, HEIGHT),
                                    Sense::click_and_drag(),
                                );
                                ui.painter().rect_stroke(
                                    rect.shrink(1.0),
                                    CornerRadius::same(6),
                                    Stroke::new(1.0, p.border.gamma_multiply(0.55)),
                                    StrokeKind::Inside,
                                );
                                let drag_left = (bd.pointer_x - bd.grab_offset_x)
                                    .clamp(row.left(), (row.right() - tab.width).max(row.left()));
                                let drag_rect = Rect::from_min_size(
                                    Pos2::new(drag_left, rect.top()),
                                    Vec2::new(tab.width, HEIGHT),
                                );
                                flow::pin(key, drag_left - content_left);
                                if is_active {
                                    pill.select(ui, Id::unique(("tab", id)), drag_rect);
                                }
                                floating_tab = Some((
                                    drag_rect,
                                    id.clone(),
                                    is_active,
                                    in_split,
                                    in_broadcast,
                                    *group_color,
                                ));
                                (rect, None)
                            } else {
                                let (rect, asked) = show_tab(ui, state, p, &pill, &tab);
                                let by = Vec2::new(flow::toward(key, place, 0.3) - place, 0.0);
                                let start = if stays { 0.0 } else { tab.width };
                                let width = flow::toward_from(key.with("width"), start, tab.width, 0.3);
                                if by.x != 0.0 || width != tab.width {
                                    let clip = ui
                                        .clip_rect()
                                        .with_min_x(left + by.x)
                                        .with_max_x(left + by.x + width);
                                    let clip = clip.intersect(ui.clip_rect());
                                    motion::shift(ui, from, TSTransform::from_translation(by), clip);
                                    if pill.place() != before {
                                        pill.carry(by, Rect::EVERYTHING);
                                    }
                                }
                                (rect, asked)
                            };
                            slot_rects.push(rect);
                            if asked.is_some() {
                                action = asked;
                            }
                            if let Some((ref cur_gid, _, _, ref mut x1, _)) = active_span {
                                if group_id.as_deref() == Some(cur_gid.as_str()) {
                                    *x1 = rect.right();
                                } else if let Some((_, c, x0, prev_x1, y)) = active_span.take() {
                                    group_spans.push((c, x0, prev_x1, y));
                                }
                            }
                        }
                    }
                }
                pill.paint(ui, 6, p.surface_sidebar.blend(p.surface_sidebar_selected));
                if let Some((_, c, x0, x1, y)) = active_span.take() {
                    group_spans.push((c, x0, x1, y));
                }
                for (color, x0, x1, bottom) in group_spans {
                    let bar = Rect::from_min_max(
                        Pos2::new(x0 + 2.0, bottom - 2.0),
                        Pos2::new(x1 - 2.0, bottom),
                    );
                    ui.painter().rect_filled(
                        bar,
                        CornerRadius::same(1),
                        color.gamma_multiply(0.85),
                    );
                }
            });
        })
    });

    if let Some((drag_rect, drag_id, is_active, in_split, in_broadcast, group_color)) = floating_tab
        && let Some(entry) = state.agents.get(&drag_id)
    {
        paint_floating_tab(
            ui.ctx(),
            state,
            p,
            drag_rect,
            row,
            entry,
            is_active,
            in_split,
            in_broadcast,
            group_color,
        );
    }

    let view = output.inner_rect;
    let hidden_left = output.state.clamped_offset().x;
    let hidden_right = output.content_size.x - view.width() - hidden_left;

    if let Some(bd) = bar_drag {
        tab_drag::set_hovered_collapsed_group(ui.ctx(), hovered_collapsed_group.clone());
        if scrolls {
            const EDGE_ZONE: f32 = 28.0;
            const SCROLL_STEP: f32 = 8.0;
            if bd.pointer_x < row.left() + EDGE_ZONE && hidden_left > 0.5 {
                ui.data_mut(|d| d.insert_temp(page_id, -SCROLL_STEP));
                ui.ctx().request_repaint();
            } else if bd.pointer_x > row.right() - EDGE_ZONE && hidden_right > 0.5 {
                ui.data_mut(|d| d.insert_temp(page_id, SCROLL_STEP));
                ui.ctx().request_repaint();
            }
        }
        // Reordering the strip needs every open tab to preserve the full order.
        if (state.tab_filter_query().is_none() || raw_tabs.len() == state.workspace_tabs().len())
            && apply_bar_reorder(
                state,
                &bd,
                &entries,
                &visual_tabs,
                &slots,
                &slot_rects,
                row,
                hovered_collapsed_group.is_some(),
            )
        {
            tab_drag::mark_reordered_in_bar(ui.ctx());
            ui.ctx().request_repaint();
        }
    }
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
        for slot in &slots {
            let w = match slot {
                StripSlot::GroupChip { width, .. } => *width,
                StripSlot::Tab { tab_idx, .. } => tab_widths[*tab_idx],
            };
            let middle = x + w * 0.5;
            match slot {
                StripSlot::Tab { id, .. } => {
                    let st = state.agents[id].snapshot.agent_status();
                    if middle < 0.0 {
                        before.push(st);
                    } else if middle > view.width() {
                        after.push(st);
                    }
                }
                StripSlot::GroupChip {
                    members,
                    collapsed: true,
                    ..
                } => {
                    for id in members {
                        let st = state.agents[id].snapshot.agent_status();
                        if middle < 0.0 {
                            before.push(st);
                        } else if middle > view.width() {
                            after.push(st);
                        }
                    }
                }
                StripSlot::GroupChip { .. } => {}
            }
            x += w + GAP;
        }
        let step = (view.width() * 0.8).max(NARROWEST);
        let sides = [
            (
                Icon::ChevronLeft,
                "Earlier tabs",
                row.left() - CONTROL * 0.5,
                hidden_left,
                before,
                -step,
            ),
            (
                Icon::ChevronRight,
                "Later tabs",
                row.right() + CONTROL * 0.5,
                hidden_right,
                after,
                step,
            ),
        ];
        for (icon, tip, x, hidden, statuses, step) in sides {
            let center = Pos2::new(x, cy);
            if hidden <= 1.0 {
                let faint = p.foreground_extra_muted.gamma_multiply(0.45);
                paint_icon(ui, icon, center, 14.0, faint);
                continue;
            }
            let button = IconButton::new(icon, tip).small();
            if button
                .show_at(ui, p, center, ui.scope_id().with(tip))
                .clicked()
            {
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
        if let Some(asked) =
            show_all_tabs(ui, state, p, center, &entries, visual_tabs.len(), selected.as_deref())
        {
            action = Some(asked);
        }
    }

    apply_action(ui, state, action);
    if scrolls {
        right
    } else {
        left + output.content_size.x
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_floating_tab(
    ctx: &egui::Context,
    state: &AppState,
    p: &Palette,
    rect: Rect,
    clip_row: Rect,
    entry: &AgentEntry,
    active: bool,
    in_split: bool,
    in_broadcast: bool,
    group_color: Option<Color32>,
) {
    let layer = LayerId::new(Order::Foreground, Id::unique("tpui_dragged_tab"));
    let painter = ctx.layer_painter(layer).with_clip_rect(clip_row.expand2(Vec2::new(2.0, 2.0)));
    let shadow = rect.translate(Vec2::new(0.0, 2.0));
    painter.rect_filled(shadow, CornerRadius::same(6), Color32::from_black_alpha(40));
    let fill = p.surface_sidebar.blend(p.surface_sidebar_selected);
    painter.rect_filled(rect, CornerRadius::same(6), fill);
    let border = if in_broadcast {
        p.accent_bright
    } else {
        group_color.unwrap_or(if active { p.accent_bright } else { p.border_accent })
    };
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, border.gamma_multiply(0.85)),
        StrokeKind::Inside,
    );
    let cy = rect.center().y;
    let mark_pos = Pos2::new(rect.left() + 16.0, cy);
    let status = entry.snapshot.agent_status();
    if status != AgentStatus::Idle {
        paint_status_indicator(&painter, mark_pos, status, p, state.anim_time());
    } else {
        let icon = if state.subagents.owner(&entry.snapshot.id).is_some() {
            Icon::Bot
        } else {
            Icon::for_provider(&entry.snapshot.provider)
        };
        paint_icon_at(ctx, &painter, icon, mark_pos, 14.0, p.foreground_muted);
    }
    let title = entry.snapshot.display_title();
    let tail = if in_broadcast || in_split { 18.0 } else { 10.0 };
    paint_truncated_text(
        &painter,
        rect.left() + MARK_W,
        cy,
        (rect.width() - MARK_W - tail).max(0.0),
        title,
        ui_font(Weight::Regular, 13.0),
        p.foreground,
    );
    if in_broadcast {
        painter.circle_filled(Pos2::new(rect.right() - 10.0, cy), 3.0, p.accent_bright);
    }
}

fn move_in_list(list: &[String], item: &str, anchor: &str, after: bool) -> Vec<String> {
    let mut out: Vec<String> = list.iter().filter(|id| id.as_str() != item).cloned().collect();
    if let Some(pos) = out.iter().position(|id| id == anchor) {
        let idx = if after { pos + 1 } else { pos };
        out.insert(idx, item.to_owned());
    } else {
        out.push(item.to_owned());
    }
    out
}

fn member_pos_without(state: &AppState, group_id: &str, anchor: &str, exclude: &str) -> usize {
    state
        .tab_groups
        .get(group_id)
        .and_then(|g| {
            g.members
                .iter()
                .filter(|m| m.as_str() != exclude)
                .position(|m| m == anchor)
        })
        .unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
fn apply_bar_reorder(
    state: &mut AppState,
    bd: &TabBarDrag,
    entries: &[StripEntry],
    visual_tabs: &[String],
    slots: &[StripSlot],
    slot_rects: &[Rect],
    row: Rect,
    hovering_collapsed: bool,
) -> bool {
    if slots.len() != slot_rects.len() {
        return false;
    }
    match &bd.source {
        DragSource::Tab { id: drag_id } => {
            let Some(cur_idx) = slots
                .iter()
                .position(|s| matches!(s, StripSlot::Tab { id, .. } if id == drag_id))
            else {
                return false;
            };
            let cur_gid = match &slots[cur_idx] {
                StripSlot::Tab { group_id, .. } => group_id.as_deref(),
                StripSlot::GroupChip { .. } => None,
            };
            let cur_rect = slot_rects[cur_idx];
            let drag_w = cur_rect.width();
            let raw_left = bd.pointer_x - bd.grab_offset_x;
            let drag_left = raw_left.clamp(row.left(), (row.right() - drag_w).max(row.left()));
            let drag_center_x = drag_left + drag_w * 0.5;

            // Check moving right
            if let Some(next_slot) = slots.get(cur_idx + 1) {
                let next_rect = slot_rects[cur_idx + 1];
                match next_slot {
                    StripSlot::Tab {
                        id: next_id,
                        group_id: next_gid,
                        ..
                    } if drag_center_x > next_rect.center().x => {
                        let new_visual = move_in_list(visual_tabs, drag_id, next_id, true);
                        let target_group = next_gid.as_deref().map(|gid| {
                            let idx = member_pos_without(state, gid, next_id, drag_id) + 1;
                            (gid, idx)
                        });
                        state.reorder_tab(drag_id, new_visual, target_group);
                        return true;
                    }
                    StripSlot::GroupChip {
                        group_id: next_gid,
                        members,
                        collapsed,
                        ..
                    } => {
                        if !*collapsed && drag_center_x > next_rect.center().x {
                            let new_visual = members.first().map_or_else(
                                || visual_tabs.to_vec(),
                                |first| move_in_list(visual_tabs, drag_id, first, false),
                            );
                            state.reorder_tab(drag_id, new_visual, Some((next_gid.as_str(), 0)));
                            return true;
                        }
                        if *collapsed
                            && !hovering_collapsed
                            && drag_center_x > next_rect.right()
                            && let Some(last) = members.last()
                        {
                            let new_visual = move_in_list(visual_tabs, drag_id, last, true);
                            state.reorder_tab(drag_id, new_visual, None);
                            return true;
                        }
                    }
                    _ => {}
                }
            } else if cur_gid.is_some() && raw_left + drag_w > cur_rect.right() + 18.0 {
                // Pulled a grouped tab past the right edge of the strip to leave its group.
                state.reorder_tab(drag_id, visual_tabs.to_vec(), None);
                return true;
            }

            // Check moving left
            if let Some(prev_idx) = cur_idx.checked_sub(1) {
                let prev_rect = slot_rects[prev_idx];
                match &slots[prev_idx] {
                    StripSlot::Tab {
                        id: prev_id,
                        group_id: prev_gid,
                        ..
                    } if drag_center_x < prev_rect.center().x => {
                        let new_visual = move_in_list(visual_tabs, drag_id, prev_id, false);
                        let target_group = prev_gid.as_deref().map(|gid| {
                            let idx = member_pos_without(state, gid, prev_id, drag_id);
                            (gid, idx)
                        });
                        state.reorder_tab(drag_id, new_visual, target_group);
                        return true;
                    }
                    StripSlot::GroupChip {
                        members,
                        collapsed,
                        ..
                    } => {
                        if !*collapsed && drag_center_x < prev_rect.center().x {
                            let anchor = members.iter().find(|m| m.as_str() != drag_id);
                            let new_visual = anchor.map_or_else(
                                || visual_tabs.to_vec(),
                                |a| move_in_list(visual_tabs, drag_id, a, false),
                            );
                            state.reorder_tab(drag_id, new_visual, None);
                            return true;
                        }
                        if *collapsed
                            && !hovering_collapsed
                            && drag_center_x < prev_rect.left()
                            && let Some(first) = members.first()
                        {
                            let new_visual = move_in_list(visual_tabs, drag_id, first, false);
                            state.reorder_tab(drag_id, new_visual, None);
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        DragSource::Group { group_id: drag_gid } => {
            // Compute each StripEntry's bounding horizontal span in slot_rects.
            let mut spans: Vec<(f32, f32)> = Vec::with_capacity(entries.len());
            let mut slot_i = 0usize;
            for entry in entries {
                match entry {
                    StripEntry::Tab(_) => {
                        let r = slot_rects.get(slot_i).copied().unwrap_or(Rect::NOTHING);
                        spans.push((r.left(), r.right()));
                        slot_i += 1;
                    }
                    StripEntry::Group { group_id, members } => {
                        let collapsed = state
                            .tab_groups
                            .get(group_id)
                            .is_some_and(|g| g.collapsed);
                        let count = if collapsed { 1 } else { 1 + members.len() };
                        let first = slot_rects.get(slot_i).copied().unwrap_or(Rect::NOTHING);
                        let last = slot_rects
                            .get(slot_i + count.saturating_sub(1))
                            .copied()
                            .unwrap_or(first);
                        spans.push((first.left(), last.right()));
                        slot_i += count;
                    }
                }
            }
            let Some(e_idx) = entries
                .iter()
                .position(|e| matches!(e, StripEntry::Group { group_id, .. } if group_id == drag_gid))
            else {
                return false;
            };
            let swap_with = if e_idx + 1 < spans.len()
                && bd.pointer_x > (spans[e_idx + 1].0 + spans[e_idx + 1].1) * 0.5
            {
                Some(e_idx + 1)
            } else if e_idx > 0
                && bd.pointer_x < (spans[e_idx - 1].0 + spans[e_idx - 1].1) * 0.5
            {
                Some(e_idx - 1)
            } else {
                None
            };
            if let Some(other) = swap_with {
                let mut reordered = entries.to_vec();
                reordered.swap(e_idx, other);
                let mut flat = Vec::with_capacity(visual_tabs.len());
                for entry in reordered {
                    match entry {
                        StripEntry::Tab(id) => flat.push(id),
                        StripEntry::Group { members, .. } => flat.extend(members),
                    }
                }
                state.set_workspace_tab_order(flat);
                return true;
            }
            false
        }
        DragSource::SplitPane { .. } => false,
    }
}

fn apply_action(ui: &Ui, state: &mut AppState, action: Option<Action>) {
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
        Some(Action::SplitWith(id, axis)) => {
            if state.selected_agent_id.as_deref() == Some(id.as_str()) {
                state.split_active(axis, None);
            } else {
                state.split_active(axis, Some(id));
            }
        }
        Some(Action::CloseSplitPane(pane_id)) => {
            state.close_split_pane(pane_id);
        }
        Some(Action::UnsplitAll) => {
            state.unsplit_all(None);
        }
        Some(Action::ToggleBroadcast(id)) => {
            state.toggle_broadcast_target(&id);
        }
        Some(Action::NewGroup(id)) => {
            let gid = state.create_tab_group(Some(id), None);
            let name = state
                .tab_groups
                .get(&gid)
                .map(|g| g.name.clone())
                .unwrap_or_default();
            state.show_toast(format!("Added to {name} (right-click group to rename)"));
        }
        Some(Action::AddToGroup(id, gid)) => {
            state.add_tab_to_group(&id, &gid);
        }
        Some(Action::RemoveFromGroup(id)) => {
            state.remove_tab_from_group(&id);
        }
        Some(Action::ToggleGroupCollapsed(gid)) => {
            state.toggle_tab_group_collapsed(&gid);
        }
        Some(Action::RenameGroup(gid, name)) => {
            state.rename_tab_group(&gid, name);
        }
        Some(Action::SetGroupColor(gid, color)) => {
            state.set_tab_group_color(&gid, color);
        }
        Some(Action::SplitGroup(gid, axis)) => {
            let members = state
                .tab_groups
                .get(&gid)
                .map(|g| g.members.clone())
                .unwrap_or_default();
            state.split_agents(members, axis);
        }
        Some(Action::BroadcastGroup(gid)) => {
            state.broadcast_to_group(&gid);
        }
        Some(Action::Ungroup(gid)) => {
            state.ungroup_tabs(&gid);
        }
        Some(Action::CloseGroup(gid)) => {
            state.close_tab_group(&gid);
        }
        None => {}
    }
}

fn show_group_chip(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    group: &TabGroup,
    visible_members: &[String],
    width: f32,
    highlighted: bool,
    vertical: bool,
) -> (Rect, Option<Action>) {
    let sense = if vertical { Sense::click() } else { Sense::click_and_drag() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), sense);
    crate::render_cache::record_widget(&resp);
    if !vertical && resp.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_pressed())
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
    {
        tab_drag::begin_group_press(
            ui.ctx(),
            state,
            group.id.clone(),
            pos,
            (pos.x - rect.left()).clamp(0.0, width),
        );
    }
    let color = group.color.color(p.dark);
    let hot = highlighted || resp.hovered() || resp.has_focus() || has_open_menu(ui, &resp);
    let pill_rect = rect.shrink2(Vec2::new(0.0, 2.0));
    let bg_alpha = if highlighted {
        if p.dark { 0.34 } else { 0.26 }
    } else if hot {
        if p.dark { 0.28 } else { 0.20 }
    } else if group.collapsed {
        if p.dark { 0.20 } else { 0.14 }
    } else if p.dark {
        0.15
    } else {
        0.11
    };
    ui.painter()
        .rect_filled(pill_rect, CornerRadius::same(6), color.gamma_multiply(bg_alpha));
    if highlighted || group.collapsed || hot {
        let stroke_w = if highlighted { 1.5 } else { 1.0 };
        let alpha = if highlighted {
            0.95
        } else if hot {
            0.75
        } else {
            0.45
        };
        ui.painter().rect_stroke(
            pill_rect,
            CornerRadius::same(6),
            Stroke::new(stroke_w, color.gamma_multiply(alpha)),
            StrokeKind::Inside,
        );
    }
    let cy = pill_rect.center().y;
    let label = group_chip_label(group, visible_members.len());
    let dot_x = if label.is_empty() {
        pill_rect.center().x
    } else {
        pill_rect.left() + 11.0
    };
    ui.painter().circle_filled(Pos2::new(dot_x, cy), 3.5, color);
    if !label.is_empty() {
        paint_truncated_text(
            ui.painter(),
            pill_rect.left() + 20.0,
            cy,
            pill_rect.width() - 26.0,
            &label,
            ui_font(Weight::Medium, 12.0),
            if p.dark { color } else { p.foreground },
        );
    }
    if group.collapsed {
        let statuses = visible_members
            .iter()
            .filter_map(|id| state.agents.get(id))
            .map(|a| a.snapshot.agent_status());
        if let Some(status) = urgent(statuses) {
            let badge = Pos2::new(pill_rect.right() - 3.0, pill_rect.top() + 3.0);
            ui.painter()
                .circle(badge, 3.5, dot_color(p, status), (1.5, p.surface_sidebar));
        }
    }

    let mut action = None;
    context_menu(&resp, |ui| {
        let member_count = if state.tab_filter_query().is_some() {
            group.members.iter().filter(|id| state.agents.contains_key(*id)).count()
        } else {
            visible_members.len()
        };
        if let Some(asked) = show_group_menu(ui, p, group, member_count) {
            action = Some(asked);
        }
    });
    if resp.clicked() && action.is_none() && !tab_drag::is_active(ui.ctx()) {
        action = Some(Action::ToggleGroupCollapsed(group.id.clone()));
    }
    let tip_state = if group.collapsed { "Click to expand" } else { "Click to collapse" };
    let tip = format!(
        "{} ({}) — {tip_state}, right-click to edit",
        if group.name.trim().is_empty() {
            "Tab group"
        } else {
            group.name.trim()
        },
        crate::state::plural(visible_members.len(), "tab")
    );
    tooltip(resp, p, &tip, None);
    (rect, action)
}

fn show_group_menu(
    ui: &mut Ui,
    p: &Palette,
    group: &TabGroup,
    visible_count: usize,
) -> Option<Action> {
    let mut action = None;
    ui.set_min_width(220.0);

    // Inline group rename input
    let mut draft = group.name.clone();
    let edit_resp = text_field(
        ui,
        p,
        ("group_rename", &group.id),
        &mut draft,
        "Group name",
        ui.available_width(),
        FieldStyle::default(),
    );
    if edit_resp.changed() {
        action = Some(Action::RenameGroup(group.id.clone(), draft));
    }
    if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        ui.close();
    }

    // Color swatch picker
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(4.0);
        for color in TabGroupColor::ALL {
            let selected = group.color == color;
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
            let fill = color.color(p.dark);
            let center = rect.center();
            ui.painter().circle_filled(center, 6.5, fill);
            if selected {
                ui.painter()
                    .circle_stroke(center, 8.5, Stroke::new(1.5, p.foreground));
            } else if resp.hovered() {
                ui.painter()
                    .circle_stroke(center, 8.5, Stroke::new(1.0, p.border_accent));
            }
            if tooltip(resp, p, color.label(), None).clicked() {
                action = Some(Action::SetGroupColor(group.id.clone(), color));
            }
        }
    });
    ui.add_space(4.0);
    menu_separator(ui, p);

    let row = |ui: &mut Ui, icon: Icon, label: &str, danger: bool| {
        menu_row(
            ui,
            p,
            MenuRow {
                icon: Some(icon),
                label,
                danger,
                ..Default::default()
            },
        )
        .clicked()
    };

    let collapse_label = if group.collapsed {
        "Expand group"
    } else {
        "Collapse group"
    };
    let collapse_icon = if group.collapsed {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    if row(ui, collapse_icon, collapse_label, false) {
        action = Some(Action::ToggleGroupCollapsed(group.id.clone()));
    }
    if visible_count >= 2 {
        if row(ui, Icon::Columns2, "Split group horizontally", false) {
            action = Some(Action::SplitGroup(group.id.clone(), SplitAxis::Horizontal));
        }
        if row(ui, Icon::Rows2, "Split group vertically", false) {
            action = Some(Action::SplitGroup(group.id.clone(), SplitAxis::Vertical));
        }
    }
    let send_label = format!("Send to group ({visible_count})");
    if row(ui, Icon::Users, &send_label, false) {
        action = Some(Action::BroadcastGroup(group.id.clone()));
    }
    menu_separator(ui, p);
    if row(ui, Icon::Unlink, "Ungroup tabs", false) {
        action = Some(Action::Ungroup(group.id.clone()));
    }
    if row(ui, Icon::X, "Close group tabs", true) {
        action = Some(Action::CloseGroup(group.id.clone()));
    }
    action
}

const fn dot_color(p: &Palette, status: AgentStatus) -> Color32 {
    match status {
        AgentStatus::NeedsInput => p.dot_warning,
        AgentStatus::Running => p.dot_running,
        AgentStatus::Failed => p.dot_danger,
        AgentStatus::RateLimited => p.dot_rate_limit,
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
    /// Whether the tab is currently displayed in any split pane.
    in_split: bool,
    /// Whether the tab is selected for multi-tab broadcast.
    in_broadcast: bool,
    group_id: Option<&'a str>,
    group_color: Option<Color32>,
    /// Whether to scroll to the active tab.
    reveal: bool,
    is_last: bool,
    is_only: bool,
    vertical: bool,
}

fn show_tab(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    pill: &Pill,
    tab: &Tab<'_>,
) -> (Rect, Option<Action>) {
    let Tab { id, entry, active, .. } = *tab;
    let mut action = None;
    let title = entry.snapshot.display_title();
    let sense = if tab.vertical { Sense::click() } else { Sense::click_and_drag() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tab.width, HEIGHT), sense);
    crate::render_cache::record_widget(&resp);
    let cy = rect.center().y;
    let close_rect = Rect::from_center_size(Pos2::new(rect.right() - 14.0, cy), Vec2::splat(20.0));
    if !tab.vertical && resp.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_pressed())
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
        && !close_rect.contains(pos)
    {
        tab_drag::begin_tab_press(
            ui.ctx(),
            state,
            id.to_owned(),
            pos,
            (pos.x - rect.left()).clamp(0.0, tab.width),
        );
    }
    if active && tab.reveal {
        let peek = if tab.vertical { Vec2::new(0.0, PEEK) } else { Vec2::new(PEEK, 0.0) };
        ui.scroll_to_rect(rect.expand2(peek), None);
    }
    let lit = resp.has_focus() || has_open_menu(ui, &resp) || pointer_in(ui, rect);
    let hot = active || lit;
    // Until the pill is there, the tab under the pointer stays lit.
    let bare = !active || pill.select(ui, Id::unique(("tab", id)), rect);
    let glow = motion::hover(resp.id, lit && bare);
    let marked = if tab.in_broadcast {
        p.accent.gamma_multiply(0.14)
    } else {
        tab.group_color.map_or(Color32::TRANSPARENT, |gc| gc.gamma_multiply(if p.dark { 0.07 } else { 0.06 }))
    };
    if !active && marked != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(6), marked);
    }
    let glow = if tab.in_broadcast && !active { 0.0 } else { glow };
    if glow > 0.0 {
        let fill = hover_fill(p).gamma_multiply(glow);
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    }
    let fill = p.surface_sidebar.blend(if active {
        p.surface_sidebar_selected
    } else if tab.in_broadcast {
        marked
    } else {
        marked.blend(hover_fill(p))
    });
    if tab.in_broadcast {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.accent_bright.gamma_multiply(0.75)),
            StrokeKind::Inside,
        );
    } else if tab.in_split && !active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.border_accent),
            StrokeKind::Inside,
        );
    }
    paint_mark(ui, state, p, entry, Pos2::new(rect.left() + 16.0, cy));
    // A clipped title extends under the close button so it stays fixed when the button appears.
    let tail = if tab.cut { 8.0 } else { CLOSE_W };
    paint_truncated_text(
        ui.painter(),
        rect.left() + MARK_W,
        cy,
        tab.width - MARK_W - tail + 1.0,
        title,
        ui_font(Weight::Regular, 13.0),
        if hot || tab.in_broadcast || tab.in_split {
            p.foreground
        } else {
            p.foreground_muted
        },
    );
    if hot && tab.cut && !(active && bare) {
        let solid = rect.with_min_x(rect.right() - CLOSE_W + 3.0);
        let radius = CornerRadius {
            ne: 6,
            se: 6,
            ..CornerRadius::ZERO
        };
        let fade = Rect::from_x_y_ranges(solid.left() - 14.0..=solid.left(), rect.y_range());
        paint_fade(ui, fade, fill.gamma_multiply(0.0), fill);
        ui.painter().rect_filled(solid, radius, fill);
    }
    if hot {
        let center = Pos2::new(rect.right() - 14.0, cy);
        let close = IconButton::new(Icon::X, "Close tab").tiny();
        let close = if active { close.shortcut("Ctrl+W") } else { close };
        if close
            .show_at(ui, p, center, ui.scope_id().with(("close_tab", id)))
            .clicked()
        {
            action = Some(Action::Close(id.to_owned()));
        }
    } else if tab.in_broadcast {
        let dot = Pos2::new(rect.right() - 10.0, cy);
        ui.painter().circle_filled(dot, 3.0, p.accent_bright);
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
    } else if resp.clicked() && action.is_none() && !tab_drag::is_active(ui.ctx()) {
        let ctrl = ui.input(|i| i.modifiers.command);
        if ctrl {
            action = Some(Action::ToggleBroadcast(id.to_owned()));
        } else {
            action = Some(Action::Select(id.to_owned()));
        }
    }
    if tab.cut || tab.in_broadcast || tab.in_split {
        let mut tip = title.to_owned();
        if tab.in_broadcast {
            tip.push_str(" (in multi-send; Ctrl+Click to toggle)");
        } else if tab.in_split && !active {
            tip.push_str(" (visible in split pane)");
        }
        tooltip(resp, p, &tip, None);
    }
    (rect, action)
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

    // Split actions
    if row(ui, Icon::Columns2, "Split horizontally (side-by-side)", "Ctrl+\\", false) {
        action = Some(Action::SplitWith(id.clone(), SplitAxis::Horizontal));
    }
    if row(ui, Icon::Rows2, "Split vertically (stacked)", "Ctrl+Shift+\\", false) {
        action = Some(Action::SplitWith(id.clone(), SplitAxis::Vertical));
    }
    if state.is_split() {
        if let Some(pane_id) = state
            .split_layout
            .as_ref()
            .and_then(|l| l.pane_for_agent(&id))
            && row(
                ui,
                Icon::X,
                "Close split pane",
                if tab.active { "Ctrl+Shift+W" } else { "" },
                false,
            )
        {
            action = Some(Action::CloseSplitPane(pane_id));
        }
        if row(ui, Icon::SquareMinus, "Unsplit (exit split view)", "Ctrl+Alt+\\", false) {
            action = Some(Action::UnsplitAll);
        }
    }
    let bc_label = if tab.in_broadcast {
        "Remove from multi-send"
    } else {
        "Include in multi-send"
    };
    if row(ui, Icon::Users, bc_label, "Ctrl+Click", false) {
        action = Some(Action::ToggleBroadcast(id.clone()));
    }

    menu_separator(ui, p);

    // Tab group actions
    if row(ui, Icon::Blocks, "Add tab to new group", "", false) {
        action = Some(Action::NewGroup(id.clone()));
    }
    for group in &state.tab_groups.groups {
        if tab.group_id == Some(group.id.as_str()) {
            continue;
        }
        let gname = if group.name.trim().is_empty() {
            "Unnamed group"
        } else {
            group.name.trim()
        };
        let label = format!("Add to {gname}");
        let color = group.color.color(p.dark);
        let r = MenuRow {
            swatch: Some([color, color]),
            label: &label,
            ..Default::default()
        };
        if menu_row(ui, p, r).clicked() {
            action = Some(Action::AddToGroup(id.clone(), group.id.clone()));
        }
    }
    if tab.group_id.is_some() && row(ui, Icon::Unlink, "Remove from group", "", false) {
        action = Some(Action::RemoveFromGroup(id.clone()));
    }

    menu_separator(ui, p);

    if row(
        ui,
        Icon::X,
        "Close tab",
        if tab.active { "Ctrl+W" } else { "" },
        false,
    ) {
        action = Some(Action::Close(id.clone()));
    }
    if !tab.is_only && row(ui, Icon::X, "Close other tabs", "", false) {
        action = Some(Action::CloseOthers(id.clone()));
    }
    let (icon, label) = if tab.vertical {
        (Icon::ArrowDown, "Close tabs below")
    } else {
        (Icon::ArrowRight, "Close tabs to the right")
    };
    if !tab.is_last && row(ui, icon, label, "", false) {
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
    let archive = if is_subagent {
        "Archive subagent"
    } else {
        "Archive agent"
    };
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
    entries: &[StripEntry],
    tab_count: usize,
    selected: Option<&str>,
) -> Option<Action> {
    let popup_id = ui.scope_id().with("all_tabs");
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let tip = format!("All {tab_count} tabs");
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
                for entry in entries {
                    match entry {
                        StripEntry::Tab(id) => {
                            let asked =
                                menu_tab(ui, state, p, id, selected == Some(id.as_str()), !open, false);
                            if matches!(asked, Some(Action::Select(_))) {
                                ui.close();
                            }
                            action = asked.or(action.take());
                        }
                        StripEntry::Group { group_id, members } => {
                            if let Some(group) = state.tab_groups.get(group_id) {
                                let (hrect, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), ui_row(22.0)),
                                    Sense::hover(),
                                );
                                let color = group.color.color(p.dark);
                                let cy = hrect.center().y;
                                ui.painter()
                                    .circle_filled(Pos2::new(hrect.left() + 12.0, cy), 3.5, color);
                                let label = if group.name.trim().is_empty() {
                                    "Tab group"
                                } else {
                                    group.name.trim()
                                };
                                paint_truncated_text(
                                    ui.painter(),
                                    hrect.left() + 22.0,
                                    cy,
                                    hrect.width() - 30.0,
                                    label,
                                    ui_font(Weight::Medium, 11.5),
                                    color,
                                );
                            }
                            for id in members {
                                let asked = menu_tab(
                                    ui,
                                    state,
                                    p,
                                    id,
                                    selected == Some(id.as_str()),
                                    !open,
                                    true,
                                );
                                if matches!(asked, Some(Action::Select(_))) {
                                    ui.close();
                                }
                                action = asked.or(action.take());
                            }
                        }
                    }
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
    indented: bool,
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
        let fill = if selected {
            selected_fill(p)
        } else {
            hover_fill(p)
        };
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    }
    let indent = if indented { 12.0 } else { 0.0 };
    let cy = rect.center().y;
    paint_mark(ui, state, p, entry, Pos2::new(rect.left() + 15.0 + indent, cy));
    let mut action = None;
    if hot {
        let at = Pos2::new(rect.right() - 14.0, cy);
        let close = IconButton::new(Icon::X, "Close tab").tiny();
        if close.show_at(ui, p, at, resp.id.with("close")).clicked() {
            action = Some(Action::Close(id.to_owned()));
        }
    } else if state.broadcast.is_targeted(id) {
        ui.painter()
            .circle_filled(Pos2::new(rect.right() - 14.0, cy), 3.0, p.accent_bright);
    }
    let width = rect.width() - 30.0 - 28.0 - indent;
    let font = ui_font(Weight::Regular, 13.0);
    paint_truncated_text(
        ui.painter(),
        rect.left() + 30.0 + indent,
        cy,
        width,
        title,
        font,
        p.foreground,
    );
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, title)
    });
    if resp.middle_clicked() {
        action = Some(Action::Close(id.to_owned()));
    } else if resp.clicked() && action.is_none() && !tab_drag::is_active(ui.ctx()) {
        let ctrl = ui.input(|i| i.modifiers.command);
        if ctrl {
            action = Some(Action::ToggleBroadcast(id.to_owned()));
        } else {
            action = Some(Action::Select(id.to_owned()));
        }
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
