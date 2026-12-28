//! Recursive horizontal and vertical split panes for viewing multiple agent tabs at once.

use crate::icons::Icon;
use crate::protocol::AgentStatus;
use crate::state::AppState;
use crate::tabs_layout::{MAX_SPLIT_RATIO, MIN_SPLIT_RATIO, SplitAxis, SplitNode};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::tab_drag;
use crate::ui::timeline::{self, TimelineOpts};
use crate::ui::widgets::{
    ButtonKind, IconButton, MENU_ROW_HEIGHT, MenuRow, TextButton, context_menu, hover_fill,
    menu_row, menu_separator, muted, paint_icon, paint_status_indicator, paint_truncated_text,
    pointer_in, selected_fill,
};
use egui::{CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use fastframe_fonts::Weight;

const PANE_HEADER_H: f32 = 30.0;
const DIVIDER_HIT: f32 = 6.0;
const PICKER_WIDTH: f32 = 280.0;

enum SplitAction {
    Focus(u64),
    SplitPane(u64, SplitAxis),
    ClosePane(u64),
    MaximizePane(Option<String>),
    SwapPane(u64),
    AssignAgent(u64, String),
    ToggleBroadcast(String),
    StopAgent(String),
    SetRatio(Vec<bool>, f32),
    NewAgent,
}

/// Renders the active split layout inside `ui.max_rect()`.
pub fn show_split_view(ui: &mut Ui, state: &mut AppState, opts: TimelineOpts) {
    let Some(layout) = state.split_layout.clone() else {
        timeline::show_timeline(ui, state, opts);
        return;
    };
    let bounds = ui.max_rect();
    let mut actions: Vec<SplitAction> = Vec::new();
    let mut path = Vec::new();
    render_node(
        ui,
        state,
        opts,
        &layout.root,
        layout.active_pane,
        bounds,
        &mut path,
        &mut actions,
    );

    for action in actions {
        match action {
            SplitAction::Focus(pane_id) => state.focus_split_pane(pane_id),
            SplitAction::SplitPane(pane_id, axis) => state.split_pane(pane_id, axis, None),
            SplitAction::ClosePane(pane_id) => state.close_split_pane(pane_id),
            SplitAction::MaximizePane(agent_id) => state.unsplit_all(agent_id),
            SplitAction::SwapPane(pane_id) => {
                if let Some(layout) = &mut state.split_layout {
                    layout.swap_with_next(pane_id);
                }
                state.focus_split_pane(pane_id);
            }
            SplitAction::AssignAgent(pane_id, agent_id) => {
                state.set_split_pane_agent(pane_id, agent_id);
            }
            SplitAction::ToggleBroadcast(agent_id) => {
                state.toggle_broadcast_target(&agent_id);
            }
            SplitAction::StopAgent(agent_id) => {
                state.stop_agent(agent_id);
            }
            SplitAction::SetRatio(node_path, ratio) => {
                if let Some(layout) = &mut state.split_layout {
                    layout.set_ratio_at_path(&node_path, ratio);
                }
            }
            SplitAction::NewAgent => {
                let ws = state.selected_workspace_id.clone();
                state.open_new_agent_in_workspace(ws);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_node(
    ui: &mut Ui,
    state: &mut AppState,
    opts: TimelineOpts,
    node: &SplitNode,
    active_pane: u64,
    rect: Rect,
    path: &mut Vec<bool>,
    actions: &mut Vec<SplitAction>,
) {
    match node {
        SplitNode::Leaf { pane_id, agent_id } => {
            render_leaf(
                ui,
                state,
                opts,
                *pane_id,
                agent_id.as_deref(),
                *pane_id == active_pane,
                rect,
                actions,
            );
        }
        SplitNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let p = state.palette;
            let (first_rect, second_rect, divider_hit, line_start, line_end) = match axis {
                SplitAxis::Horizontal => {
                    let split_x = (rect.left() + rect.width() * *ratio).round();
                    let r1 = Rect::from_min_max(rect.min, Pos2::new(split_x, rect.max.y));
                    let r2 = Rect::from_min_max(Pos2::new(split_x + 1.0, rect.min.y), rect.max);
                    let hit = Rect::from_x_y_ranges(
                        split_x - DIVIDER_HIT * 0.5..=split_x + DIVIDER_HIT * 0.5,
                        rect.y_range(),
                    );
                    (r1, r2, hit, Pos2::new(split_x, rect.top()), Pos2::new(split_x, rect.bottom()))
                }
                SplitAxis::Vertical => {
                    let split_y = (rect.top() + rect.height() * *ratio).round();
                    let r1 = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, split_y));
                    let r2 = Rect::from_min_max(Pos2::new(rect.min.x, split_y + 1.0), rect.max);
                    let hit = Rect::from_x_y_ranges(
                        rect.x_range(),
                        split_y - DIVIDER_HIT * 0.5..=split_y + DIVIDER_HIT * 0.5,
                    );
                    (r1, r2, hit, Pos2::new(rect.left(), split_y), Pos2::new(rect.right(), split_y))
                }
            };

            path.push(false);
            render_node(ui, state, opts, first, active_pane, first_rect, path, actions);
            path.pop();

            path.push(true);
            render_node(ui, state, opts, second, active_pane, second_rect, path, actions);
            path.pop();

            // Interactive resize divider
            let div_id = ui.scope_id().with(("split_divider", path.clone()));
            let resp = ui.interact(divider_hit, div_id, Sense::click_and_drag());
            let cursor = match axis {
                SplitAxis::Horizontal => CursorIcon::ResizeHorizontal,
                SplitAxis::Vertical => CursorIcon::ResizeVertical,
            };
            let resp = resp.on_hover_cursor(cursor);
            if resp.double_clicked() {
                actions.push(SplitAction::SetRatio(path.clone(), 0.5));
            } else if resp.dragged()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let next_ratio = match axis {
                    SplitAxis::Horizontal if rect.width() > 1.0 => {
                        (pos.x - rect.left()) / rect.width()
                    }
                    SplitAxis::Vertical if rect.height() > 1.0 => {
                        (pos.y - rect.top()) / rect.height()
                    }
                    _ => *ratio,
                }
                .clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
                if (next_ratio - *ratio).abs() > 0.001 {
                    actions.push(SplitAction::SetRatio(path.clone(), next_ratio));
                }
            }
            let stroke_color = if resp.dragged() {
                p.accent_bright
            } else if resp.hovered() {
                p.border_accent
            } else {
                p.border
            };
            let stroke_w = if resp.dragged() || resp.hovered() { 2.0 } else { 1.0 };
            ui.painter()
                .line_segment([line_start, line_end], Stroke::new(stroke_w, stroke_color));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_leaf(
    ui: &mut Ui,
    state: &mut AppState,
    opts: TimelineOpts,
    pane_id: u64,
    agent_id: Option<&str>,
    is_active: bool,
    rect: Rect,
    actions: &mut Vec<SplitAction>,
) {
    if rect.width() < 20.0 || rect.height() < PANE_HEADER_H + 10.0 {
        return;
    }
    let p = state.palette;
    let header_h = ui_row(PANE_HEADER_H);
    let header_rect = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + header_h));
    let body_rect = Rect::from_min_max(Pos2::new(rect.min.x, header_rect.max.y), rect.max);

    // Register this pane as a drop target when dragging a tab or another pane.
    tab_drag::register_drop_zone(ui.ctx(), Some(pane_id), rect);

    // Clicking anywhere inside an inactive pane activates it without blocking inner widgets.
    if !is_active && !tab_drag::is_active(ui.ctx()) {
        let clicked_inside = ui.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| rect.contains(pos))
        });
        if clicked_inside {
            actions.push(SplitAction::Focus(pane_id));
        }
    }

    ui.push_id(("split_pane", pane_id), |ui| {
        render_pane_header(ui, state, &p, pane_id, agent_id, is_active, header_rect, actions);

        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
        body_ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
        if let Some(id) = agent_id.filter(|id| state.agents.contains_key(*id)) {
            timeline::show_timeline_for(
                &mut body_ui,
                state,
                opts,
                id.to_owned(),
                Some(pane_id),
                is_active,
            );
        } else {
            render_empty_pane(&mut body_ui, state, &p, pane_id, actions);
        }

        if tab_drag::dragged_pane(ui.ctx()) == Some(pane_id) {
            ui.painter().rect_filled(
                rect,
                CornerRadius::ZERO,
                p.surface0.gamma_multiply(0.35),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_pane_header(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    pane_id: u64,
    agent_id: Option<&str>,
    is_active: bool,
    rect: Rect,
    actions: &mut Vec<SplitAction>,
) {
    let fill = if is_active {
        p.surface1
    } else {
        p.surface0.blend(p.surface1.gamma_multiply(0.45))
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
    if is_active {
        let bar = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + 2.0));
        ui.painter().rect_filled(bar, CornerRadius::ZERO, p.accent);
    }
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom())],
        Stroke::new(1.0, p.border),
    );

    let cy = rect.center().y;
    let id = ui.scope_id().with(("pane_hdr", pane_id));

    // Right-side pane action buttons
    let mut right = rect.right() - 14.0;
    let close = IconButton::new(Icon::X, "Close pane")
        .tiny()
        .shortcut(if is_active { "Ctrl+Shift+W" } else { "" });
    if close.show_at(ui, p, Pos2::new(right, cy), id.with("close")).clicked() {
        actions.push(SplitAction::ClosePane(pane_id));
    }
    right -= 24.0;

    let max_btn = IconButton::new(Icon::Maximize2, "Unsplit (keep this pane)")
        .tiny()
        .shortcut("Ctrl+Alt+\\");
    if max_btn.show_at(ui, p, Pos2::new(right, cy), id.with("max")).clicked() {
        actions.push(SplitAction::MaximizePane(agent_id.map(ToOwned::to_owned)));
    }
    right -= 24.0;

    let split_v = IconButton::new(Icon::Rows2, "Split pane vertically (stacked)").tiny();
    if split_v.show_at(ui, p, Pos2::new(right, cy), id.with("split_v")).clicked() {
        actions.push(SplitAction::SplitPane(pane_id, SplitAxis::Vertical));
    }
    right -= 24.0;

    let split_h = IconButton::new(Icon::Columns2, "Split pane horizontally (side-by-side)").tiny();
    if split_h.show_at(ui, p, Pos2::new(right, cy), id.with("split_h")).clicked() {
        actions.push(SplitAction::SplitPane(pane_id, SplitAxis::Horizontal));
    }
    right -= 24.0;

    let swap = IconButton::new(Icon::ArrowLeftRight, "Swap with next pane").tiny();
    if swap.show_at(ui, p, Pos2::new(right, cy), id.with("swap")).clicked() {
        actions.push(SplitAction::SwapPane(pane_id));
    }
    right -= 24.0;

    if let Some(aid) = agent_id
        && let Some(entry) = state.agents.get(aid)
    {
        if entry.snapshot.is_running() {
            let stop = IconButton::new(Icon::CircleStop, "Stop agent").tiny();
            if stop.show_at(ui, p, Pos2::new(right, cy), id.with("stop")).clicked() {
                actions.push(SplitAction::StopAgent(aid.to_owned()));
            }
            right -= 24.0;
        }
        let targeted = state.broadcast.is_targeted(aid);
        let bc_tip = if targeted {
            "Included in multi-send (click to remove)"
        } else {
            "Include pane in multi-send"
        };
        let bc = IconButton::new(Icon::Users, bc_tip).tiny().active(targeted);
        if bc.show_at(ui, p, Pos2::new(right, cy), id.with("bc")).clicked() {
            actions.push(SplitAction::ToggleBroadcast(aid.to_owned()));
        }
        right -= 22.0;
    }

    // Left side: clickable agent selector trigger (also draggable to move/swap/re-split pane)
    let picker_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, rect.top() + 3.0),
        Pos2::new((right - 4.0).max(rect.left() + 32.0), rect.bottom() - 3.0),
    );
    let picker_resp = ui.interact(picker_rect, id.with("picker"), Sense::click_and_drag());
    let popup_id = id.with("picker_popup");
    if picker_resp.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_pressed())
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
    {
        tab_drag::begin_pane_press(
            ui.ctx(),
            state,
            pane_id,
            agent_id.map(ToOwned::to_owned),
            pos,
            (pos.x - picker_rect.left()).clamp(0.0, picker_rect.width()),
        );
    }
    if tab_drag::dragged_pane(ui.ctx()) == Some(pane_id) {
        egui::Popup::close_id(ui.ctx(), popup_id);
    }
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    if picker_resp.hovered() || open {
        ui.painter()
            .rect_filled(picker_rect, CornerRadius::same(5), hover_fill(p));
    }

    let mut x = picker_rect.left() + 10.0;
    if let Some(aid) = agent_id
        && let Some(entry) = state.agents.get(aid)
    {
        let status = entry.snapshot.agent_status();
        if status != AgentStatus::Idle {
            paint_status_indicator(ui.painter(), Pos2::new(x, cy), status, p, state.anim_time());
        } else {
            paint_icon(
                ui,
                Icon::for_provider(&entry.snapshot.provider),
                Pos2::new(x, cy),
                14.0,
                if is_active { p.foreground } else { p.foreground_muted },
            );
        }
        x += 14.0;
        if let Some(group) = state.tab_groups.group_of(aid) {
            ui.painter()
                .circle_filled(Pos2::new(x, cy), 3.0, group.color.color(p.dark));
            x += 9.0;
        }
        let title = entry.snapshot.display_title();
        let text_w = (picker_rect.right() - x - 16.0).max(0.0);
        paint_truncated_text(
            ui.painter(),
            x,
            cy,
            text_w,
            title,
            ui_font(if is_active { Weight::Medium } else { Weight::Regular }, 12.5),
            if is_active { p.foreground } else { p.foreground_muted },
        );
    } else {
        paint_icon(ui, Icon::Plus, Pos2::new(x, cy), 13.0, p.foreground_muted);
        x += 14.0;
        let text_w = (picker_rect.right() - x - 16.0).max(0.0);
        paint_truncated_text(
            ui.painter(),
            x,
            cy,
            text_w,
            "Select tab",
            ui_font(Weight::Regular, 12.5),
            p.foreground_muted,
        );
    }
    paint_icon(
        ui,
        Icon::ChevronDown,
        Pos2::new(picker_rect.right() - 8.0, cy),
        12.0,
        p.foreground_muted,
    );

    if picker_resp.clicked() && !is_active && !tab_drag::is_active(ui.ctx()) {
        actions.push(SplitAction::Focus(pane_id));
    }

    context_menu(&picker_resp, |ui| {
        let row = |ui: &mut Ui, icon: Icon, label: &str, shortcut: &str| {
            menu_row(
                ui,
                p,
                MenuRow {
                    icon: Some(icon),
                    label,
                    shortcut,
                    ..Default::default()
                },
            )
            .clicked()
        };
        if row(ui, Icon::Maximize2, "Unsplit (keep this pane)", "Ctrl+Alt+\\") {
            actions.push(SplitAction::MaximizePane(agent_id.map(ToOwned::to_owned)));
        }
        if row(
            ui,
            Icon::X,
            "Close pane",
            if is_active { "Ctrl+Shift+W" } else { "" },
        ) {
            actions.push(SplitAction::ClosePane(pane_id));
        }
        menu_separator(ui, p);
        if row(ui, Icon::Columns2, "Split horizontally (side-by-side)", "Ctrl+\\") {
            actions.push(SplitAction::SplitPane(pane_id, SplitAxis::Horizontal));
        }
        if row(ui, Icon::Rows2, "Split vertically (stacked)", "Ctrl+Shift+\\") {
            actions.push(SplitAction::SplitPane(pane_id, SplitAxis::Vertical));
        }
        if row(ui, Icon::ArrowLeftRight, "Swap with next pane", "") {
            actions.push(SplitAction::SwapPane(pane_id));
        }
    });

    egui::Popup::menu(&picker_resp)
        .id(popup_id)
        .gap(4.0)
        .align(egui::RectAlign::BOTTOM_START)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(PICKER_WIDTH);
            ui.spacing_mut().item_spacing.y = 0.0;
            show_pane_agent_picker(ui, state, p, pane_id, agent_id, actions);
        });
}

fn show_pane_agent_picker(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    pane_id: u64,
    current: Option<&str>,
    actions: &mut Vec<SplitAction>,
) {
    let workspace_tabs = state.visual_workspace_tabs();
    let other_agents: Vec<String> = state
        .listed_agent_ids
        .iter()
        .filter(|id| !workspace_tabs.contains(id) && state.agents.contains_key(*id))
        .take(30)
        .cloned()
        .collect();

    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for id in &workspace_tabs {
            if let Some(entry) = state.agents.get(id)
                && picker_agent_row(ui, state, p, id, entry.snapshot.display_title(), current == Some(id.as_str()))
            {
                actions.push(SplitAction::AssignAgent(pane_id, id.clone()));
                ui.close();
            }
        }
        if !other_agents.is_empty() {
            if !workspace_tabs.is_empty() {
                menu_separator(ui, p);
            }
            for id in &other_agents {
                if let Some(entry) = state.agents.get(id)
                    && picker_agent_row(ui, state, p, id, entry.snapshot.display_title(), current == Some(id.as_str()))
                {
                    actions.push(SplitAction::AssignAgent(pane_id, id.clone()));
                    ui.close();
                }
            }
        }
        if workspace_tabs.is_empty() && other_agents.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(muted(p, "No agents available"));
            });
            ui.add_space(6.0);
        }
    });
}

fn picker_agent_row(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    id: &str,
    title: &str,
    selected: bool,
) -> bool {
    let size = Vec2::new(ui.available_width(), ui_row(MENU_ROW_HEIGHT));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hot = resp.has_focus() || pointer_in(ui, rect);
    if hot || selected {
        let fill = if selected { selected_fill(p) } else { hover_fill(p) };
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    }
    let cy = rect.center().y;
    if let Some(entry) = state.agents.get(id) {
        let status = entry.snapshot.agent_status();
        if status != AgentStatus::Idle {
            paint_status_indicator(ui.painter(), Pos2::new(rect.left() + 14.0, cy), status, p, state.anim_time());
        } else {
            paint_icon(
                ui,
                Icon::for_provider(&entry.snapshot.provider),
                Pos2::new(rect.left() + 14.0, cy),
                14.0,
                p.foreground_muted,
            );
        }
    }
    let mut left = rect.left() + 28.0;
    if let Some(group) = state.tab_groups.group_of(id) {
        ui.painter()
            .circle_filled(Pos2::new(left + 2.0, cy), 3.0, group.color.color(p.dark));
        left += 10.0;
    }
    paint_truncated_text(
        ui.painter(),
        left,
        cy,
        rect.right() - left - 12.0,
        title,
        ui_font(Weight::Regular, 13.0),
        p.foreground,
    );
    resp.clicked()
}

fn render_empty_pane(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    pane_id: u64,
    actions: &mut Vec<SplitAction>,
) {
    let avail = ui.available_rect_before_wrap();
    let box_w = (avail.width() - 32.0).clamp(180.0, 320.0);
    let top = avail.top() + (avail.height() * 0.18).min(80.0);
    let area = Rect::from_min_size(
        Pos2::new((avail.center().x - box_w * 0.5).round(), top.round()),
        Vec2::new(box_w, (avail.bottom() - top - 16.0).max(100.0)),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new("Pick a tab for this pane")
                    .font(ui_font(Weight::Medium, 14.0))
                    .color(p.foreground),
            );
            ui.add_space(4.0);
            ui.label(muted(p, "Choose an open agent or start a new one."));
            ui.add_space(10.0);

            let candidates: Vec<String> = state
                .visual_workspace_tabs()
                .into_iter()
                .chain(state.listed_agent_ids.iter().cloned())
                .filter(|id| state.agents.contains_key(id))
                .fold(Vec::new(), |mut acc, id| {
                    if !acc.contains(&id) {
                        acc.push(id);
                    }
                    acc
                });

            if !candidates.is_empty() {
                egui::Frame::new()
                    .fill(p.surface1)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for id in candidates.iter().take(20) {
                                if let Some(entry) = state.agents.get(id)
                                    && picker_agent_row(
                                        ui,
                                        state,
                                        p,
                                        id,
                                        entry.snapshot.display_title(),
                                        false,
                                    )
                                {
                                    actions.push(SplitAction::AssignAgent(pane_id, id.clone()));
                                }
                            }
                        });
                    });
                ui.add_space(10.0);
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if TextButton::new(ButtonKind::Primary, "New agent")
                    .icon(Icon::Plus)
                    .show(ui, p)
                    .clicked()
                {
                    actions.push(SplitAction::NewAgent);
                }
                if TextButton::new(ButtonKind::Secondary, "Close pane")
                    .show(ui, p)
                    .clicked()
                {
                    actions.push(SplitAction::ClosePane(pane_id));
                }
            });
        });
    });
}
