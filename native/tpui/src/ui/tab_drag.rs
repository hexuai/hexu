//! Drag-and-drop state and overlays for reordering tabs and dropping tabs or panes into split view.

use crate::icons::Icon;
use crate::protocol::AgentStatus;
use crate::state::AppState;
use crate::tabs_layout::{SplitDropZone, TabGroupsState};
use crate::theme::{Palette, ui_font};
use crate::ui::widgets::{paint_icon_at, paint_status_indicator, paint_truncated_text};
use egui::{Color32, CornerRadius, CursorIcon, Id, Key, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Vec2};
use fastframe_fonts::Weight;

/// Minimum pointer travel in logical pixels before a press turns into a drag.
const DRAG_THRESHOLD: f32 = 5.0;
/// Vertical leeway above the tab bar before a drag leaves the strip for split view.
const BAR_TOP_SLACK: f32 = 28.0;
/// Vertical leeway below the tab bar before a drag tears off into split view.
const BAR_BOTTOM_SLACK: f32 = 24.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragSource {
    Tab {
        id: String,
    },
    Group {
        group_id: String,
    },
    SplitPane {
        pane_id: u64,
        agent_id: Option<String>,
    },
}

impl Default for DragSource {
    fn default() -> Self {
        Self::Tab { id: String::new() }
    }
}

#[derive(Clone, Debug, Default)]
struct DragSnapshot {
    workspace_id: Option<String>,
    tab_order: Option<Vec<String>>,
    open_tabs: Vec<String>,
    tab_groups: TabGroupsState,
}

impl DragSnapshot {
    fn capture(state: &AppState) -> Self {
        let workspace_id = state.selected_workspace_id.clone();
        let tab_order = workspace_id
            .as_deref()
            .and_then(|ws| state.tab_order.get(ws).cloned());
        Self {
            workspace_id,
            tab_order,
            open_tabs: state.open_tabs.clone(),
            tab_groups: state.tab_groups.clone(),
        }
    }

    fn restore(&self, state: &mut AppState) {
        if let Some(ws) = &self.workspace_id {
            match &self.tab_order {
                Some(order) => {
                    state.tab_order.insert(ws.clone(), order.clone());
                }
                None => {
                    state.tab_order.remove(ws);
                }
            }
        } else {
            state.open_tabs = self.open_tabs.clone();
        }
        state.tab_groups = self.tab_groups.clone();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitDropTarget {
    pub pane_id: Option<u64>,
    pub pane_rect: Rect,
    pub zone: SplitDropZone,
}

#[derive(Clone, Debug)]
pub struct TabBarDrag {
    pub source: DragSource,
    pub pointer_x: f32,
    pub grab_offset_x: f32,
}

#[derive(Clone, Debug, Default)]
struct DragState {
    source: DragSource,
    origin: Pos2,
    last_pointer: Pos2,
    grab_offset_x: f32,
    active: bool,
    in_tab_bar: bool,
    snapshot: DragSnapshot,
    reordered_in_bar: bool,
    hovered_collapsed_group: Option<String>,
    drop_target: Option<SplitDropTarget>,
}

fn state_id() -> Id {
    Id::unique("tpui_tab_drag_state")
}

/// Starts tracking a potential tab drag on primary press.
pub fn begin_tab_press(
    ctx: &egui::Context,
    state: &AppState,
    tab_id: String,
    origin: Pos2,
    grab_offset_x: f32,
) {
    begin_press(
        ctx,
        state,
        DragSource::Tab { id: tab_id },
        origin,
        grab_offset_x,
        true,
    );
}

/// Starts tracking a potential tab-group chip drag on primary press.
pub fn begin_group_press(
    ctx: &egui::Context,
    state: &AppState,
    group_id: String,
    origin: Pos2,
    grab_offset_x: f32,
) {
    begin_press(
        ctx,
        state,
        DragSource::Group { group_id },
        origin,
        grab_offset_x,
        true,
    );
}

/// Starts tracking a potential split-pane header drag on primary press.
pub fn begin_pane_press(
    ctx: &egui::Context,
    state: &AppState,
    pane_id: u64,
    agent_id: Option<String>,
    origin: Pos2,
    grab_offset_x: f32,
) {
    begin_press(
        ctx,
        state,
        DragSource::SplitPane { pane_id, agent_id },
        origin,
        grab_offset_x,
        false,
    );
}

fn begin_press(
    ctx: &egui::Context,
    state: &AppState,
    source: DragSource,
    origin: Pos2,
    grab_offset_x: f32,
    in_tab_bar: bool,
) {
    let existing = ctx.data(|d| d.get_temp::<DragState>(state_id()));
    if existing.is_some_and(|d| d.active) {
        return;
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            state_id(),
            DragState {
                source,
                origin,
                last_pointer: origin,
                grab_offset_x,
                active: false,
                in_tab_bar,
                snapshot: DragSnapshot::capture(state),
                reordered_in_bar: false,
                hovered_collapsed_group: None,
                drop_target: None,
            },
        );
    });
}

/// Updates active drag state at the start of each UI frame (threshold check, Escape cancel).
pub fn begin_frame(ctx: &egui::Context, state: &mut AppState) {
    let Some(mut drag) = ctx.data(|d| d.get_temp::<DragState>(state_id())) else {
        return;
    };
    let escape = if drag.active {
        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    } else {
        false
    };
    if escape {
        if drag.reordered_in_bar {
            drag.snapshot.restore(state);
        }
        ctx.data_mut(|d| d.remove_temp::<DragState>(state_id()));
        ctx.request_repaint();
        return;
    }
    let (primary_down, pointer_pos) = ctx.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()),
        )
    });
    if let Some(pos) = pointer_pos {
        drag.last_pointer = pos;
    }
    if !drag.active {
        if (drag.last_pointer - drag.origin).length() >= DRAG_THRESHOLD {
            drag.active = true;
        } else if !primary_down {
            ctx.data_mut(|d| d.remove_temp::<DragState>(state_id()));
            return;
        }
    }
    drag.drop_target = None;
    drag.hovered_collapsed_group = None;
    if drag.active {
        crate::render_cache::mark_dynamic_animation();
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    }
    ctx.data_mut(|d| d.insert_temp(state_id(), drag));
}

/// Returns whether any tab, group, or pane drag is currently active.
pub fn is_active(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<DragState>(state_id()).is_some_and(|s| s.active))
}

/// Returns the pane ID currently being dragged, if any.
pub fn dragged_pane(ctx: &egui::Context) -> Option<u64> {
    ctx.data(|d| {
        d.get_temp::<DragState>(state_id()).and_then(|s| {
            s.active.then_some(()).and_then(|()| match s.source {
                DragSource::SplitPane { pane_id, .. } => Some(pane_id),
                _ => None,
            })
        })
    })
}

/// Evaluates whether the active drag is currently inside the tab bar for horizontal reordering.
/// When a tab or group leaves the tab bar vertically, restores its pre-drag order so tearing off
/// into a split pane never scrambles the tab strip.
pub fn tab_bar_drag(ctx: &egui::Context, state: &mut AppState, bar: Rect) -> Option<TabBarDrag> {
    let mut drag = ctx.data(|d| d.get_temp::<DragState>(state_id()))?;
    if !drag.active || matches!(drag.source, DragSource::SplitPane { .. }) {
        return None;
    }
    let y = drag.last_pointer.y;
    let in_band = y >= bar.top() - BAR_TOP_SLACK && y <= bar.bottom() + BAR_BOTTOM_SLACK;
    if in_band {
        drag.in_tab_bar = true;
        let info = TabBarDrag {
            source: drag.source.clone(),
            pointer_x: drag.last_pointer.x,
            grab_offset_x: drag.grab_offset_x,
        };
        ctx.data_mut(|d| d.insert_temp(state_id(), drag));
        Some(info)
    } else {
        if drag.in_tab_bar {
            drag.in_tab_bar = false;
            if drag.reordered_in_bar {
                drag.snapshot.restore(state);
                drag.reordered_in_bar = false;
            }
            ctx.data_mut(|d| d.insert_temp(state_id(), drag));
        }
        None
    }
}

/// Notes that the active drag mutated tab order inside the tab bar.
pub fn mark_reordered_in_bar(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        if let Some(mut drag) = d.get_temp::<DragState>(state_id()) {
            drag.reordered_in_bar = true;
            d.insert_temp(state_id(), drag);
        }
    });
}

/// Records a collapsed group chip hovered during a tab-bar drag (to add the tab on release).
pub fn set_hovered_collapsed_group(ctx: &egui::Context, group_id: Option<String>) {
    ctx.data_mut(|d| {
        if let Some(mut drag) = d.get_temp::<DragState>(state_id()) {
            drag.hovered_collapsed_group = group_id;
            d.insert_temp(state_id(), drag);
        }
    });
}

/// Registers a candidate split-view drop area (`pane_id == None` for the single-pane view).
pub fn register_drop_zone(ctx: &egui::Context, pane_id: Option<u64>, pane_rect: Rect) {
    let Some(mut drag) = ctx.data(|d| d.get_temp::<DragState>(state_id())) else {
        return;
    };
    if !drag.active || (drag.in_tab_bar && !matches!(drag.source, DragSource::SplitPane { .. })) {
        return;
    }
    if let DragSource::SplitPane { pane_id: src, .. } = drag.source
        && pane_id == Some(src)
    {
        return;
    }
    if let Some(zone) = SplitDropZone::from_rect_and_pos(pane_rect, drag.last_pointer) {
        drag.drop_target = Some(SplitDropTarget {
            pane_id,
            pane_rect,
            zone,
        });
        ctx.data_mut(|d| d.insert_temp(state_id(), drag));
    }
}

/// Paints active split drop overlays and floating drag ghost, and commits the drop on release.
pub fn finish_frame(ctx: &egui::Context, state: &mut AppState) {
    let Some(drag) = ctx.data(|d| d.get_temp::<DragState>(state_id())) else {
        return;
    };
    if !drag.active {
        return;
    }

    let p = state.palette;
    if let Some(target) = drag.drop_target {
        paint_drop_preview(ctx, &p, &drag.source, target, state.is_split());
    }
    if !drag.in_tab_bar || matches!(drag.source, DragSource::SplitPane { .. }) {
        paint_drag_ghost(ctx, state, &p, &drag.source, drag.last_pointer);
    }

    let primary_down = ctx.input(|i| i.pointer.primary_down());
    if !primary_down {
        ctx.data_mut(|d| d.remove_temp::<DragState>(state_id()));
        if drag.in_tab_bar {
            if let (DragSource::Tab { id }, Some(gid)) =
                (&drag.source, &drag.hovered_collapsed_group)
            {
                state.add_tab_to_group(id, gid);
            }
        } else if let Some(target) = drag.drop_target {
            match drag.source {
                DragSource::Tab { id } => {
                    state.drop_tab_into_split(id, target.pane_id, target.zone);
                }
                DragSource::Group { group_id } => {
                    state.drop_group_into_split(&group_id, target.pane_id, target.zone);
                }
                DragSource::SplitPane { pane_id, .. } => {
                    if let Some(target_pane) = target.pane_id {
                        state.drop_pane_into_split(pane_id, target_pane, target.zone);
                    }
                }
            }
        }
        ctx.request_repaint();
    }
}

fn paint_drop_preview(
    ctx: &egui::Context,
    p: &Palette,
    source: &DragSource,
    target: SplitDropTarget,
    is_split: bool,
) {
    let preview = target.zone.preview_rect(target.pane_rect).shrink(4.0);
    if preview.width() < 8.0 || preview.height() < 8.0 {
        return;
    }
    let layer = LayerId::new(Order::Foreground, Id::unique("tpui_split_drop_preview"));
    let painter = ctx.layer_painter(layer);
    let fill_alpha = if p.dark { 0.16 } else { 0.13 };
    painter.rect_filled(
        preview,
        CornerRadius::same(8),
        p.accent.gamma_multiply(fill_alpha),
    );
    painter.rect_stroke(
        preview,
        CornerRadius::same(8),
        Stroke::new(2.0, p.accent_bright.gamma_multiply(0.9)),
        StrokeKind::Inside,
    );

    let (icon, label) = match (source, target.zone, is_split) {
        (_, SplitDropZone::Left, _) => (Icon::Columns2, "Split left"),
        (_, SplitDropZone::Right, _) => (Icon::Columns2, "Split right"),
        (_, SplitDropZone::Top, _) => (Icon::Rows2, "Split top"),
        (_, SplitDropZone::Bottom, _) => (Icon::Rows2, "Split bottom"),
        (DragSource::SplitPane { .. }, SplitDropZone::Center, _) => {
            (Icon::ArrowLeftRight, "Swap panes")
        }
        (DragSource::Group { .. }, SplitDropZone::Center, _) => (Icon::Columns2, "Split group"),
        (_, SplitDropZone::Center, true) => (Icon::ArrowLeftRight, "Replace pane"),
        (_, SplitDropZone::Center, false) => (Icon::Maximize2, "Open tab"),
    };

    let font = ui_font(Weight::Medium, 12.5);
    let galley = painter.layout_no_wrap(label.to_owned(), font, p.foreground);
    let pill_w = (12.0 + 14.0 + 6.0 + galley.size().x + 12.0).min(preview.width() - 12.0);
    if pill_w < 36.0 {
        return;
    }
    let pill = Rect::from_center_size(preview.center(), Vec2::new(pill_w, 28.0));
    painter.rect_filled(pill, CornerRadius::same(8), p.surface1.gamma_multiply(0.96));
    painter.rect_stroke(
        pill,
        CornerRadius::same(8),
        Stroke::new(1.0, p.accent_bright.gamma_multiply(0.8)),
        StrokeKind::Inside,
    );
    let cy = pill.center().y;
    let icon_pos = Pos2::new(pill.left() + 18.0, cy);
    paint_icon_at(ctx, &painter, icon, icon_pos, 14.0, p.accent_bright);
    painter.galley(
        Pos2::new(pill.left() + 31.0, (cy - galley.size().y * 0.5).round()),
        galley,
        p.foreground,
    );
}

fn paint_drag_ghost(
    ctx: &egui::Context,
    state: &AppState,
    p: &Palette,
    source: &DragSource,
    pointer: Pos2,
) {
    let (title, agent_id, group_color): (String, Option<&str>, Option<Color32>) = match source {
        DragSource::Tab { id } => {
            let title = state
                .agents
                .get(id)
                .map_or_else(|| id.clone(), |a| a.snapshot.display_title().to_owned());
            let gc = state
                .tab_groups
                .group_of(id)
                .map(|g| g.color.color(p.dark));
            (title, Some(id.as_str()), gc)
        }
        DragSource::Group { group_id } => {
            let Some(g) = state.tab_groups.get(group_id) else {
                return;
            };
            let label = if g.name.trim().is_empty() {
                format!("Group ({})", g.members.len())
            } else {
                format!("{} · {}", g.name.trim(), g.members.len())
            };
            (label, None, Some(g.color.color(p.dark)))
        }
        DragSource::SplitPane { agent_id, .. } => {
            let title = agent_id
                .as_deref()
                .and_then(|id| state.agents.get(id))
                .map_or_else(|| "Pane".to_owned(), |a| a.snapshot.display_title().to_owned());
            let gc = agent_id
                .as_deref()
                .and_then(|id| state.tab_groups.group_of(id))
                .map(|g| g.color.color(p.dark));
            (title, agent_id.as_deref(), gc)
        }
    };

    let layer = LayerId::new(Order::Tooltip, Id::unique("tpui_tab_drag_ghost"));
    let painter = ctx.layer_painter(layer);
    let font = ui_font(Weight::Medium, 12.5);
    let text_w = painter
        .layout_no_wrap(title.clone(), font.clone(), p.foreground)
        .size()
        .x
        .min(180.0);
    let pill_w = (32.0 + text_w + 14.0).clamp(90.0, 226.0);
    let pill_h = 28.0;
    let rect = Rect::from_min_size(pointer + Vec2::new(12.0, 10.0), Vec2::new(pill_w, pill_h));
    let shadow = rect.translate(Vec2::new(0.0, 3.0));
    painter.rect_filled(shadow, CornerRadius::same(7), Color32::from_black_alpha(48));
    painter.rect_filled(rect, CornerRadius::same(7), p.surface1.gamma_multiply(0.97));
    let border = group_color.unwrap_or(p.accent_bright).gamma_multiply(0.85);
    painter.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let cy = rect.center().y;
    let mark_pos = Pos2::new(rect.left() + 15.0, cy);
    if let Some(aid) = agent_id
        && let Some(entry) = state.agents.get(aid)
    {
        let status = entry.snapshot.agent_status();
        if status != AgentStatus::Idle {
            paint_status_indicator(&painter, mark_pos, status, p, state.anim_time());
        } else {
            let icon = if state.subagents.owner(aid).is_some() {
                Icon::Bot
            } else {
                Icon::for_provider(&entry.snapshot.provider)
            };
            paint_icon_at(ctx, &painter, icon, mark_pos, 14.0, p.foreground_muted);
        }
    } else if let Some(color) = group_color {
        painter.circle_filled(mark_pos, 4.0, color);
    } else {
        paint_icon_at(ctx, &painter, Icon::Columns2, mark_pos, 14.0, p.foreground_muted);
    }
    paint_truncated_text(
        &painter,
        rect.left() + 28.0,
        cy,
        rect.width() - 38.0,
        &title,
        font,
        p.foreground,
    );
}
