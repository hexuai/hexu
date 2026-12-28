use crate::config::{AgentStepsLevel, ChatDisplay};
use crate::flow;
use crate::motion;
use crate::icons::{FileIcon, Icon};
use crate::markdown::{CachedMarkdown, MdStyle};
use crate::protocol::{
    AgentPermissionRequest, AgentStatus, AgentUsage, PermissionAction, PermissionAnswer, TodoItem, ToolCallDetail,
    WorkspaceDescriptor,
};
use crate::session::{forget, kept_scroll, recall, recall_turn_open, remember, remember_flag};
use crate::state::{
    ActiveView, AgentEntry, AppState, ApprovalKey, ConnectionState, Reading, TimelineRow, TimelineRowKind,
    format_duration_secs, home_relative, model_name, open_key, plural, reading_key,
};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::better_paseo::{
    BlockDetailsTarget, WorkFilter, format_cost, format_tokens, insert_quote_into_composer,
    resolve_tool_icon, thinking_name, tool_copy_text,
};
use crate::ui::composer::SIDE_MARGIN;
use crate::ui::find;
use crate::ui::question::{show_question, title};
use crate::ui::settings;
use crate::ui::widgets::paint_shimmer_text;
use crate::ui::widgets::{
    ButtonKind, IconButton, MenuRow, SUMMARY_LENGTH, ScrollKey, TextButton, Tone, cached_no_wrap_galley,
    context_menu, copy_button, diff_sign_width, empty_state, hairline, has_open_menu, hover_fill, label_at,
    menu_row, muted, notice, paint_cached_text, paint_file_icon, paint_hairline, paint_hover, paint_icon,
    paint_spinner, paint_status_indicator, paint_text_fades, paint_truncated_text, painted_fill, pointer_in,
    row_galley_top, scroll_with_key, shimmer_color, single_line_summary, tooltip, wrapped_galley,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rangef, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, text::LayoutJob,
};
use fastframe_fonts::Weight;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

/// The hover fill of a tool row reaches this far past the text column, so its icon lines up with
/// the text.
const ROW_OUTSET: f32 = 8.0;
/// Where a row header has the centre of its icon, and where its label starts.
const ICON_X: f32 = 8.0;
const LABEL_X: f32 = 24.0;
/// Width of the hovered scroll bar and its margin.
const SCROLL_BAR_SPACE: f32 = 13.0;
/// Space between a card's edge and its content.
const CARD_PAD: f32 = 12.0;
/// Extra space above and below an open tool card.
const OPEN_CARD_GAP: f32 = 4.0;
const TOOL_ROW_HEIGHT: f32 = 28.0;
/// Height of the copy and time row under a message.
const FOOTER_HEIGHT: f32 = 24.0;
/// Lines of tool output or diff laid out before the rest is left out.
const MAX_DETAIL_LINES: usize = 400;

#[derive(Clone, Copy, Debug)]
pub struct TimelineOpts {
    pub content_width: f32,
    pub content_font_size: f32,
    pub code_font_size: f32,
    pub auto_expand_reasoning: bool,
    pub display: ChatDisplay,
    pub message_gap: f32,
    pub tool_gap: f32,
    pub agent_steps: Option<AgentStepsLevel>,
    pub tool_icons: bool,
    pub open_failed_calls: bool,
    pub block_details_panel: bool,
    pub rich_turn_footer: bool,
    pub quote_actions: bool,
}

enum TimelineAction {
    OpenDetails(BlockDetailsTarget),
    OpenProviderSubagent(String),
    Quote(String),
    Toast(String),
}

/// What rows need to draw themselves.
#[derive(Clone)]
struct RowContext<'a> {
    p: &'a Palette,
    agent_id: &'a str,
    agents: &'a HashMap<String, AgentEntry>,
    cwd: Option<&'a str>,
    provider: Option<&'a str>,
    model: Option<String>,
    thinking: Option<String>,
    usage: Option<&'a AgentUsage>,
    anim_time: f64,
    opts: TimelineOpts,
    /// The last turn has not ended: the agent works or waits for an answer.
    live: bool,
    /// Set when a click opens or closes a row.
    toggled: &'a Cell<bool>,
    /// The row to scroll back to, and where its top is.
    wanted: Option<u64>,
    wanted_top: &'a Cell<Option<f32>>,
    /// The first row in view and its top.
    first: &'a Cell<Option<(u64, f32)>>,
    /// Side-effect emitted by a Better Paseo control (open details, quote, copy toast).
    action: &'a RefCell<Option<TimelineAction>>,
    /// True only when the active Find bar has a non-empty query.
    find_active: bool,
}

impl<'a> RowContext<'a> {
    /// The title of the agent with this id, or the project and name of a workspace.
    fn title_of(&self, id: &str) -> Option<Cow<'a, str>> {
        if !id.starts_with("wks_") {
            return Some(self.agents.get(id)?.snapshot.display_title().into());
        }
        let inside = |agent: &&AgentEntry| agent.snapshot.workspace_id.as_deref() == Some(id);
        let agent = self.agents.values().find(inside)?;
        let name = agent.project.as_ref().and_then(|p| p.workspace_name.as_deref());
        Some(match name.filter(|name| !matches!(*name, "" | "Main")) {
            Some(name) => format!("{} · {name}", agent.project_label).into(),
            None => agent.project_label.as_str().into(),
        })
    }

    const fn detail_style(&self) -> DetailStyle<'a> {
        DetailStyle {
            p: self.p,
            cwd: self.cwd,
            font_size: self.opts.content_font_size,
            code_font_size: self.opts.code_font_size,
            wrap: true,
        }
    }

    const fn md_style(&self) -> MdStyle {
        MdStyle {
            font_size: self.opts.content_font_size,
            code_font_size: self.opts.code_font_size,
            muted: false,
        }
    }
}

/// The id of a permission request and its answer.
type PermissionDecision = (String, PermissionAnswer);

/// Fills the conversation area when there is no conversation to show.
fn show_no_selection(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    match &state.connection {
        ConnectionState::Connected(_) => {
            if let Some(ws_id) = state.selected_workspace_id.clone() {
                let ws_name = state
                    .workspaces
                    .get(&ws_id)
                    .map_or("this workspace", WorkspaceDescriptor::title_across_projects);
                let agents = state.workspace_agents(&ws_id).len();
                if agents > 0 {
                    let hint = format!("{ws_name} still has {}. Press / to search.", plural(agents, "agent"));
                    let label = if agents == 1 { "Reopen tab" } else { "Reopen tabs" };
                    let reopen = TextButton::new(ButtonKind::Primary, label);
                    if empty_state(ui, p, Icon::MessageSquare, "No open tabs", &hint, Some(reopen)) {
                        state.reopen_tabs(ws_id);
                    }
                    return;
                }
                let new = TextButton::new(ButtonKind::Primary, "New agent").icon(Icon::Plus);
                let hint = format!("Start an agent in {ws_name}, or press / to search.");
                if empty_state(ui, p, Icon::MessageSquare, "No agents in workspace", &hint, Some(new)) {
                    state.open_new_agent_in_workspace(Some(ws_id));
                }
            } else {
                let hint = if state.agents.is_empty() && state.workspaces.is_empty() {
                    "Start one to give an agent its first task."
                } else {
                    "Pick one from the sidebar, press / to search, or start a new one."
                };
                let new = TextButton::new(ButtonKind::Primary, "New workspace").icon(Icon::Plus);
                let icon = Icon::MessageSquare;
                if empty_state(ui, p, icon, "No workspace open", hint, Some(new)) {
                    state.open_new_agent_in_workspace(None);
                }
            }
        }
        _ => show_unconnected(ui, state, p),
    }
}

/// Stands in for what the daemon has not sent yet.
pub fn show_unconnected(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    match &state.connection {
        ConnectionState::Connected(_) => {}
        ConnectionState::Connecting(url) => {
            empty_state(ui, p, Icon::Plug, "Connecting", url, None);
        }
        ConnectionState::Disconnected(reason) => {
            let settings = TextButton::new(ButtonKind::Secondary, "Connection settings");
            if empty_state(ui, p, Icon::Plug, "Not connected", reason, Some(settings)) {
                settings::open_connection_section();
                state.active_view = ActiveView::Settings;
            }
        }
    }
}

pub fn show_timeline(ui: &mut Ui, state: &mut AppState, opts: TimelineOpts) {
    if let Some((parent_id, subagent_id)) = state.viewing_provider_subagent.clone() {
        show_provider_subagent_timeline(ui, state, opts, &parent_id, &subagent_id);
        return;
    }
    let p = state.palette;
    let Some(agent_id) = state.selected_agent_id.clone() else {
        show_no_selection(ui, state, &p);
        return;
    };
    show_timeline_for(ui, state, opts, agent_id, None, true);
}

/// Renders the timeline of a specific `agent_id`, optionally inside a split pane (`pane_id`).
pub fn show_timeline_for(
    ui: &mut Ui,
    state: &mut AppState,
    opts: TimelineOpts,
    agent_id: String,
    pane_id: Option<u64>,
    is_active_pane: bool,
) {
    if is_active_pane
        && let Some((parent_id, subagent_id)) = state.viewing_provider_subagent.clone()
        && parent_id == agent_id
    {
        show_provider_subagent_timeline(ui, state, opts, &parent_id, &subagent_id);
        return;
    }
    let p = state.palette;
    let anim_time = state.anim_time();
    find::prepare(state, &agent_id);
    let agent = state.agents.get(&agent_id).map(|a| &a.snapshot);
    let permissions = agent
        .and_then(|a| a.pending_permissions.as_deref())
        .unwrap_or_default();
    // An agent that waits for an answer is not working.
    let running = agent.is_some_and(|a| a.is_running()) && permissions.is_empty();
    let timeline = state.timelines.get_mut(&agent_id);
    if let Some(tl) = &timeline
        && tl.rows.is_empty()
        && let Some(reason) = &tl.error
    {
        let retry = TextButton::new(ButtonKind::Secondary, "Try again");
        if empty_state(ui, &p, Icon::CircleAlert, "Conversation not loaded", reason, Some(retry)) {
            state.fetch_timeline(&agent_id);
        }
        return;
    }
    let Some(tl) = timeline.filter(|tl| tl.loaded || !tl.rows.is_empty()) else {
        if matches!(state.connection, ConnectionState::Connected(_)) {
            let center = ui.max_rect().center();
            paint_spinner(ui.painter(), center, 8.0, p.foreground_muted, anim_time);
            ui.ctx().request_repaint();
        } else {
            show_no_selection(ui, state, &p);
        }
        return;
    };

    if tl.rows.is_empty() && permissions.is_empty() && !running {
        let hint = "Write the first one below.";
        empty_state(ui, &p, Icon::MessageSquare, "No messages yet", hint, None);
        return;
    }

    let avail_w = ui.available_width();
    let content_w = (avail_w - 2.0 * SIDE_MARGIN)
        .max(200.0)
        .min(opts.content_width)
        .floor();
    let side_pad = ((avail_w - content_w) * 0.5).floor();
    let (toggled, wanted_top, first) = (Cell::new(false), Cell::new(None), Cell::new(None));
    let timeline_action = RefCell::new(None);
    let ctx = RowContext {
        p: &p,
        agent_id: &agent_id,
        agents: &state.agents,
        cwd: agent.map(|a| a.cwd.as_str()),
        provider: agent.map(|a| a.provider.as_str()),
        model: agent.and_then(|a| {
            Some(model_name(&state.providers, &a.provider, a.model.as_deref()?).to_owned())
        }),
        thinking: agent.and_then(|a| thinking_name(&state.providers, a)),
        usage: agent.and_then(|a| a.last_usage.as_ref()),
        anim_time,
        opts,
        live: running || !permissions.is_empty(),
        toggled: &toggled,
        wanted: tl.restoring.as_ref().map(|r| r.reading.row),
        wanted_top: &wanted_top,
        first: &first,
        action: &timeline_action,
        find_active: is_active_pane && state.find.open && !state.find.query.trim().is_empty(),
    };
    let mut decision = None;
    let now = ui.input(|i| i.time);
    let for_this = |key: &mut ApprovalKey| key.agent_id == agent_id;
    let approval_key = is_active_pane
        .then(|| {
            state
                .approval_key
                .take_if(for_this)
                .filter(|key| now - key.pressed < 1.0)
                .map(|key| key.allow)
        })
        .flatten();
    if is_active_pane {
        find::begin(&state.find, &p);
    }

    // In split mode, each pane keeps its own stick_to_bottom and scroll-to-end state so two panes
    // showing the same agent scroll independently.
    let pane_state_id = pane_id.map(|pid| ui.scope_id().with(("pane_scroll_state", pid, &agent_id)));
    let (mut pane_stick, seen_end_seq, mut jump_to_end) = if let Some(id) = pane_state_id {
        let (mut stick, mut seen_seq, mut jump) = ui
            .data(|d| d.get_temp::<(bool, u64, bool)>(id))
            .unwrap_or((tl.stick_to_bottom, tl.to_end_seq, false));
        if seen_seq != tl.to_end_seq {
            seen_seq = tl.to_end_seq;
            stick = true;
            jump = true;
        }
        if is_active_pane && std::mem::take(&mut tl.to_end) {
            stick = true;
            jump = true;
        }
        (stick, seen_seq, jump)
    } else {
        (tl.stick_to_bottom, tl.to_end_seq, std::mem::take(&mut tl.to_end))
    };

    let list = egui::Id::unique(("timeline_flow", pane_id, &agent_id));
    if jump_to_end && flow::go_to_end(list) {
        jump_to_end = false;
    }
    if jump_to_end && is_active_pane {
        ScrollKey::End(1.0).set(ui.ctx());
    }
    let mut area = match pane_id {
        Some(pid) => egui::ScrollArea::vertical().id_salt(("timeline_scroll", pid, &agent_id)),
        None => egui::ScrollArea::vertical().id_salt(("timeline_scroll", &agent_id)),
    }
    .stick_to_bottom(pane_stick)
    .animated(!ScrollKey::jumps(ui.ctx()))
    .auto_shrink([false, false]);
    let can_restore = pane_id.is_none() || is_active_pane;
    let restored = can_restore.then(|| tl.restoring.as_mut().and_then(|r| r.offset.take())).flatten();
    if let Some(offset) = restored.or_else(|| flow::trail(ui, list).filter(|_| pane_stick)) {
        area = area.vertical_scroll_offset(offset);
    }
    let from = motion::mark(ui);
    let wheel_before = can_restore
        && tl.restoring.is_some()
        && ui.input(|i| i.smooth_scroll_delta.y != 0.0);
    let scroll = area.show(ui, |ui| {
            if jump_to_end && !is_active_pane {
                ui.scroll_with_delta(Vec2::new(0.0, -1e6));
            }
            let room = if is_active_pane { find::make_room(ui, &mut state.find) } else { 0.0 };
            let top = ui.max_rect().min + Vec2::new(side_pad, 20.0 + room);
            let column = Rect::from_min_size(top, Vec2::new(content_w, f32::INFINITY));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(column)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_width(content_w);
                    let shown = rows_before_requests(&tl.rows, permissions);
                    let last_user = tl.last_user_index(shown);
                    show_rows(ui, &mut tl.rows[..shown], last_user, &ctx, running);
                    if is_active_pane {
                        find::follow(ui, &mut state.find, find::end());
                    }
                    // The keyboard answers the first request that takes a yes or a no.
                    let mut key = is_active_pane.then_some(approval_key);
                    for request in permissions {
                        ui.add_space(opts.message_gap);
                        if let Some(answer) = show_permission(ui, request, &ctx, &mut key) {
                            decision = Some(answer);
                        }
                    }
                },
            );
            ui.add_space(20.0);
            if is_active_pane {
                let height = ui.clip_rect().height();
                scroll_with_key(ui, height, ui.min_rect().height() > height);
            }
        });

    let view = scroll.inner_rect;
    let column_center = view.left() + side_pad + content_w * 0.5;
    let below = scroll.content_size.y - scroll.state.clamped_offset().y - view.height();
    let offset = scroll.state.clamped_offset().y;
    let end = scroll.content_size.y - view.height();
    flow::list(ui, list, from, &scroll);
    // What is still to go to the end counts as gone.
    let below = below - flow::trailed(ui, list, &scroll, pane_stick && !toggled.get());
    let wanted_top = wanted_top.get().map(|top| top - view.top());
    let wheeled = wheel_before && ui.rect_contains_pointer(view);
    let mut wants_older = false;
    let restoring = can_restore && tl.restore_reading(ui, wanted_top, offset, end, wheeled);
    if !restoring {
        // Asked for early, so that scrolling up seldom has to wait.
        wants_older = offset < 2.0 * view.height();
        // Following the end would move a row that opens there away from the pointer.
        pane_stick = below <= 40.0 && !toggled.get();
        if can_restore {
            tl.stick_to_bottom = pane_stick;
            let key = reading_key(&agent_id);
            match first.get() {
                Some((row, top)) if !tl.stick_to_bottom => {
                    let rows = tl.rows.len();
                    let top = top - view.top();
                    remember(&key, Reading { row, top, rows });
                }
                _ => forget(&key),
            }
        }
    }
    jump_to_end = false;
    let fade_left = view.left() + side_pad - ROW_OUTSET;
    let fade_right = (view.left() + side_pad + content_w + ROW_OUTSET)
        .min(view.right() - SCROLL_BAR_SPACE);
    let fade_x = fade_left..=fade_right;
    paint_bottom_fade(ui, &p, Rect::from_x_y_ranges(fade_x, view.y_range()));
    let button_at = Pos2::new(column_center.round(), view.bottom().round() - 28.0);
    if scroll_to_bottom_button(ui, &p, button_at, below > 80.0) {
        if pane_state_id.is_some() {
            pane_stick = true;
            jump_to_end = true;
        } else {
            tl.go_to_end();
        }
        ui.ctx().request_repaint();
    }
    if let Some(id) = pane_state_id {
        ui.data_mut(|d| d.insert_temp(id, (pane_stick, seen_end_seq, jump_to_end)));
    }

    if tl.is_fetching_older() && offset < 24.0 {
        let at = Pos2::new(column_center.round(), view.top() + 12.0);
        paint_spinner(ui.painter(), at, 5.0, p.foreground_muted, anim_time);
        ui.ctx().request_repaint();
    }
    if is_active_pane {
        state.find.first_row = first.get().map(|(row, _)| row);
        find::show_bar(ui, state, &p, view);
    }
    if wants_older {
        state.fetch_older(&agent_id);
    }

    if let Some((request_id, answer)) = decision {
        state.respond_permission(&agent_id, &request_id, answer);
    }
    match timeline_action.into_inner() {
        Some(TimelineAction::OpenDetails(target)) => {
            state.block_details = Some(target);
        }
        Some(TimelineAction::OpenProviderSubagent(subagent_id)) => {
            state.open_provider_subagent(agent_id, subagent_id);
        }
        Some(TimelineAction::Quote(text)) => {
            insert_quote_into_composer(state, &text);
        }
        Some(TimelineAction::Toast(msg)) => {
            state.show_toast(msg);
        }
        None => {}
    }
}

/// The bar above the conversation of a subagent that its provider runs: what it is called and does,
/// over the text `column`. True when the user goes back to the main agent.
fn show_subagent_bar(
    ui: &mut Ui,
    p: &Palette,
    parent_title: &str,
    status: AgentStatus,
    [title, about]: [&str; 2],
    anim_time: f64,
    column: Rangef,
) -> bool {
    let size = Vec2::new(ui.available_width(), ui_row(28.0) + 12.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    hairline(ui, p);
    let cy = rect.center().y;
    let tip = format!("Back to {parent_title}");
    // Its icon starts where the texts below do.
    let back = IconButton::new(Icon::ArrowLeft, &tip)
        .show_at(ui, p, Pos2::new(column.min + 8.0, cy), resp.id.with("back"));
    paint_status_indicator(ui.painter(), Pos2::new(column.min + 35.0, cy), status, p, anim_time);
    let left = column.min + 50.0;
    let font = ui_font(Weight::Medium, 13.0);
    let width = paint_truncated_text(ui.painter(), left, cy, column.max - left, title, font, p.foreground);
    let left = left + width + 10.0;
    let font = ui_font(Weight::Regular, 13.0);
    paint_truncated_text(ui.painter(), left, cy, column.max - left, about, font, p.foreground_muted);
    back.clicked()
}

fn show_provider_subagent_timeline(
    ui: &mut Ui,
    state: &mut AppState,
    opts: TimelineOpts,
    parent_id: &str,
    subagent_id: &str,
) {
    let p = state.palette;
    let anim_time = state.anim_time();
    let desc = state
        .provider_subagents_of(parent_id)
        .iter()
        .find(|d| d.id == subagent_id)
        .cloned();
    let parent_title = state
        .agents
        .get(parent_id)
        .map_or(parent_id, |a| a.snapshot.display_title())
        .to_owned();
    let running = desc.as_ref().is_some_and(|d| d.status == "running");
    let sub_title = desc
        .as_ref()
        .map_or(subagent_id, |d| d.display_title())
        .to_owned();
    let sub_status = desc
        .as_ref()
        .map_or(AgentStatus::Idle, |d| d.agent_status());
    let sub_cwd = desc
        .as_ref()
        .and_then(|d| d.cwd.as_deref())
        .or_else(|| state.agents.get(parent_id).map(|a| a.snapshot.cwd.as_str()))
        .map(str::to_owned);
    let sub_provider = desc
        .as_ref()
        .map(|d| d.provider.clone())
        .or_else(|| state.agents.get(parent_id).map(|a| a.snapshot.provider.clone()));

    let avail_w = ui.available_width();
    let content_w = (avail_w - 2.0 * SIDE_MARGIN)
        .max(200.0)
        .min(opts.content_width)
        .floor();
    let side_pad = ((avail_w - content_w) * 0.5).floor();

    let about = desc.as_ref().and_then(|d| d.subtitle.as_deref().or(d.description.as_deref()));
    let about = about.map(|about| single_line_summary(about, SUMMARY_LENGTH)).unwrap_or_default();
    // A subagent without a title is called by its description.
    let about = if about.starts_with(&sub_title) { String::new() } else { about.into() };
    ui.spacing_mut().item_spacing.y = 0.0;
    let column = Rangef::new(ui.cursor().left() + side_pad, ui.cursor().left() + side_pad + content_w);
    if show_subagent_bar(ui, &p, &parent_title, sub_status, [&sub_title, &about], anim_time, column) {
        state.close_provider_subagent();
        return;
    }

    let key = (parent_id.to_owned(), subagent_id.to_owned());
    let timeline = state.provider_subagent_timelines.get_mut(&key);
    if let Some(tl) = &timeline
        && tl.rows.is_empty()
        && let Some(reason) = &tl.error
    {
        let retry = TextButton::new(ButtonKind::Secondary, "Try again");
        if empty_state(ui, &p, Icon::CircleAlert, "Subagent not loaded", reason, Some(retry)) {
            state.fetch_provider_subagent_timeline(parent_id, subagent_id);
        }
        return;
    }
    let Some(tl) = timeline.filter(|tl| tl.loaded || !tl.rows.is_empty()) else {
        let center = ui.available_rect_before_wrap().center();
        paint_spinner(ui.painter(), center, 8.0, p.foreground_muted, anim_time);
        ui.ctx().request_repaint();
        return;
    };
    if tl.rows.is_empty() && !running {
        empty_state(ui, &p, Icon::Bot, "No messages", "This subagent has not written anything.", None);
        return;
    }

    let (toggled, wanted_top, first) = (Cell::new(false), Cell::new(None), Cell::new(None));
    let timeline_action = RefCell::new(None);
    let ctx = RowContext {
        p: &p,
        agent_id: subagent_id,
        agents: &state.agents,
        cwd: sub_cwd.as_deref(),
        provider: sub_provider.as_deref(),
        model: None,
        thinking: None,
        usage: None,
        anim_time,
        opts,
        live: running,
        toggled: &toggled,
        wanted: None,
        wanted_top: &wanted_top,
        first: &first,
        action: &timeline_action,
        find_active: false,
    };
    let list = egui::Id::unique(("timeline_flow", parent_id, subagent_id));
    if std::mem::take(&mut tl.to_end) && !flow::go_to_end(list) {
        ScrollKey::End(1.0).set(ui.ctx());
    }
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("provider_subagent_scroll", parent_id, subagent_id))
        .stick_to_bottom(tl.stick_to_bottom)
        .animated(!ScrollKey::jumps(ui.ctx()))
        .auto_shrink([false, false]);
    if let Some(offset) = flow::trail(ui, list).filter(|_| tl.stick_to_bottom) {
        area = area.vertical_scroll_offset(offset);
    }
    let from = motion::mark(ui);
    let scroll = area.show(ui, |ui| {
        let top = ui.max_rect().min + Vec2::new(side_pad, 16.0);
        let column = Rect::from_min_size(top, Vec2::new(content_w, f32::INFINITY));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(column)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_width(content_w);
                let last_user = tl.last_user_index(tl.rows.len());
                show_rows(ui, &mut tl.rows, last_user, &ctx, running);
            },
        );
        ui.add_space(20.0);
        let height = ui.clip_rect().height();
        scroll_with_key(ui, height, ui.min_rect().height() > height);
    });
    let view = scroll.inner_rect;
    let column_center = view.left() + side_pad + content_w * 0.5;
    let below = scroll.content_size.y - scroll.state.clamped_offset().y - view.height();
    flow::list(ui, list, from, &scroll);
    let below = below - flow::trailed(ui, list, &scroll, tl.stick_to_bottom && !toggled.get());
    tl.stick_to_bottom = below <= 40.0 && !toggled.get();
    let fade_left = view.left() + side_pad - ROW_OUTSET;
    let fade_right = (view.left() + side_pad + content_w + ROW_OUTSET)
        .min(view.right() - SCROLL_BAR_SPACE);
    let fade_x = fade_left..=fade_right;
    paint_bottom_fade(ui, &p, Rect::from_x_y_ranges(fade_x, view.y_range()));
    let button_at = Pos2::new(column_center.round(), view.bottom().round() - 28.0);
    if scroll_to_bottom_button(ui, &p, button_at, below > 80.0) {
        tl.go_to_end();
        ui.ctx().request_repaint();
    }

    match timeline_action.into_inner() {
        Some(TimelineAction::OpenDetails(target)) => {
            state.block_details = Some(target);
        }
        Some(TimelineAction::OpenProviderSubagent(nested_id)) => {
            state.open_provider_subagent(parent_id.to_owned(), nested_id);
        }
        Some(TimelineAction::Quote(text)) => {
            insert_quote_into_composer(state, &text);
        }
        Some(TimelineAction::Toast(msg)) => {
            state.show_toast(msg);
        }
        None => {}
    }
}

/// Fades rows out above the composer, which they would otherwise be cut off at.
fn paint_bottom_fade(ui: &Ui, p: &Palette, view: Rect) {
    const HEIGHT: f32 = 16.0;
    let clear = p.surface0.gamma_multiply(0.0);
    let top = view.bottom() - HEIGHT;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(Pos2::new(view.left(), top), clear);
    mesh.colored_vertex(Pos2::new(view.right(), top), clear);
    mesh.colored_vertex(view.left_bottom(), p.surface0);
    mesh.colored_vertex(view.right_bottom(), p.surface0);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

fn scroll_to_bottom_button(ui: &Ui, p: &Palette, center: Pos2, shown: bool) -> bool {
    let id = ui.scope_id().with("scroll_to_bottom");
    let opacity = flow::presence(id.with("shown"), shown);
    if opacity == 0.0 {
        return false;
    }
    let from = motion::mark(ui);
    let rect = Rect::from_center_size(center, Vec2::splat(32.0));
    let resp = ui.interact(rect, id, if shown { Sense::click() } else { Sense::empty() });
    let painter = ui.painter();
    painter.circle(
        center,
        15.5,
        p.surface2,
        Stroke::new(1.0, p.border_accent),
    );
    let glow = motion::hover(id, resp.hovered());
    painter.circle_filled(center, 15.0, hover_fill(p).gamma_multiply(glow));
    let tint = p.foreground_muted.lerp_to_gamma(p.foreground, glow);
    paint_icon(ui, Icon::ArrowDown, center, 16.0, tint);
    flow::fade_since(ui, from, opacity);
    let clicked = resp.clicked();
    let tip = "Scroll to the latest message";
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    tooltip(resp, p, tip, None);
    clicked
}

/// What a row is to the space around it.
#[derive(Clone, Copy, PartialEq)]
enum Spacing {
    User,
    /// Reports what the agent is doing. Such rows sit closer together than messages.
    Activity,
    Other,
}

impl Spacing {
    const fn of(kind: &TimelineRowKind) -> Self {
        match kind {
            TimelineRowKind::User { .. } => Self::User,
            TimelineRowKind::ToolCall { .. } | TimelineRowKind::Reasoning { .. } => Self::Activity,
            _ => Self::Other,
        }
    }

    fn gap_to(self, next: Self, opts: &TimelineOpts) -> f32 {
        match (self, next) {
            (Self::Activity, Self::Activity) => opts.tool_gap,
            // The hidden footer of the bubble is most of the gap already.
            (Self::User, _) => (opts.message_gap - 10.0).max(2.0),
            _ => opts.message_gap,
        }
    }
}

/// Where the reply that ends the turn at `start` begins, if the agent did or said anything before
/// it. The last turn has no reply yet while it is `live`.
fn folded_until(rows: &[TimelineRow], start: usize, live: bool) -> Option<usize> {
    let is_user = |row: &TimelineRow| matches!(row.kind, TimelineRowKind::User { .. });
    if start == 0 || !is_user(&rows[start - 1]) {
        return None;
    }
    let end = rows[start..].iter().position(is_user);
    if end.is_none() && live {
        return None;
    }
    let turn = &rows[start..end.map_or(rows.len(), |n| start + n)];
    let is_reply = |row: &TimelineRow| matches!(row.kind, TimelineRowKind::Assistant { .. });
    let last = turn.iter().rposition(is_reply)?;
    let reply = turn[..last].iter().rposition(|row| !is_reply(row)).map_or(0, |n| n + 1);
    let has_work = turn[..reply]
        .iter()
        .any(|row| is_reply(row) || matches!(row.kind, TimelineRowKind::ToolCall { .. }));
    has_work.then_some(start + reply)
}

/// Opens the turn that `row` is folded into.
pub fn unfold_turn_of(rows: &[TimelineRow], row: u64) {
    let Some(at) = rows.iter().position(|r| r.id == row) else {
        return;
    };
    let is_user = |row: &TimelineRow| matches!(row.kind, TimelineRowKind::User { .. });
    if let Some(user) = rows[..at].iter().rposition(is_user)
        && folded_until(rows, user + 1, false).is_some_and(|reply| at < reply)
    {
        remember(&turn_key(rows[user].id), true);
    }
}

fn turn_key(user_row: u64) -> String {
    format!("turn/{user_row:016x}")
}

fn show_rows(
    ui: &mut Ui,
    rows: &mut [TimelineRow],
    last_user: Option<usize>,
    ctx: &RowContext<'_>,
    running: bool,
) {
    let mut i = 0;
    let mut previous: Option<Spacing> = None;
    // Rows before these indices belong to a turn whose header is closed or open.
    let (mut hidden_until, mut nested_until) = (0, 0);
    let mut rail_top = 0.0;
    let mut turn_start_secs: Option<i64> = None;
    let mut last = None;
    let sent = last_user.filter(|_| motion::has_sent(ctx.agent_id));
    let clip = ui.clip_rect();
    let origin_x = ui.cursor().left();
    let avail_w = ui.available_width();
    let mut cur_y = ui.cursor().top();
    let mut skipped_space = 0.0_f32;
    let turn_header_h = ui_row(TOOL_ROW_HEIGHT);

    while i < rows.len() {
        if matches!(rows[i].kind, TimelineRowKind::User { .. }) {
            turn_start_secs = rows[i].ts_secs;
        } else if turn_start_secs.is_none() {
            turn_start_secs = rows[i].ts_secs;
        }
        let spacing = Spacing::of(&rows[i].kind);
        let is_marker = matches!(rows[i].kind, TimelineRowKind::Marker { .. });
        if i < hidden_until && !is_marker {
            i += 1;
            continue;
        }
        if ctx.opts.display == ChatDisplay::CollapseTurns
            && i >= hidden_until
            && let Some(reply) = folded_until(rows, i, ctx.live)
        {
            let gap = Spacing::User.gap_to(Spacing::Activity, &ctx.opts);
            let header_top = cur_y + gap;
            let offscreen = header_top + turn_header_h < clip.top() - 160.0
                || header_top > clip.bottom() + 160.0;
            let open = if offscreen {
                let open_now = match recall_turn_open(rows[i - 1].id) {
                    Some(v) => v,
                    None => rows[i..reply].iter().any(|row| {
                        matches!(row.kind, TimelineRowKind::ToolCall { expanded: true, .. })
                    }),
                };
                if !open_now {
                    skipped_space += gap + turn_header_h;
                    cur_y = header_top + turn_header_h;
                    hidden_until = reply;
                    if ctx.wanted.is_some_and(|id| rows[i..reply].iter().any(|row| row.id == id)) {
                        ctx.wanted_top.set(Some(header_top));
                    }
                    previous = Some(Spacing::Activity);
                    continue;
                }
                if skipped_space + gap > 0.0 {
                    ui.add_space(skipped_space + gap);
                    skipped_space = 0.0;
                }
                show_turn_header(ui, rows[i - 1].id, &rows[i..reply], ctx)
            } else {
                if skipped_space + gap > 0.0 {
                    ui.add_space(skipped_space + gap);
                    skipped_space = 0.0;
                }
                show_turn_header(ui, rows[i - 1].id, &rows[i..reply], ctx)
            };
            cur_y = ui.cursor().top();
            if open {
                nested_until = reply;
                rail_top = cur_y;
            } else {
                hidden_until = reply;
                if ctx.wanted.is_some_and(|id| rows[i..reply].iter().any(|row| row.id == id)) {
                    ctx.wanted_top.set(Some(header_top));
                }
            }
            previous = Some(Spacing::Activity);
            if i < hidden_until {
                continue;
            }
        }
        if hidden_by_steps(&rows[i].kind, ctx.opts.agent_steps) {
            i += 1;
            continue;
        }
        let gap = previous.map_or(0.0, |prev| prev.gap_to(spacing, &ctx.opts));
        previous = Some(spacing);

        let nested = i < nested_until;
        let last_h = rows[i].last_height;
        let row_top = cur_y + gap;
        if !nested
            && sent != Some(i)
            && last_h > 4.0
            && (row_top + last_h < clip.top() - 160.0 || row_top > clip.bottom() + 160.0)
        {
            let shown = grouped_row_count(rows, i, ctx);
            if ctx.find_active && shown == 1 {
                let area = Rect::from_min_size(Pos2::new(origin_x, row_top), Vec2::new(avail_w, last_h));
                find::skip_row(rows[i].id, area);
            }
            last = Some((rows[i].id, row_top));
            if ctx.first.get().is_none() && row_top + last_h > clip.top() {
                ctx.first.set(last);
            }
            if ctx.wanted.is_some_and(|id| rows[i..i + shown].iter().any(|row| row.id == id)) {
                ctx.wanted_top.set(Some(row_top));
            }
            skipped_space += gap + last_h;
            cur_y = row_top + last_h;
            i += shown;
            continue;
        }

        if skipped_space + gap > 0.0 {
            ui.add_space(skipped_space + gap);
            skipped_space = 0.0;
        }
        let top = ui.cursor().top();
        let flying = (sent == Some(i)).then(|| motion::mark(ui));
        let turn = Turn {
            start_secs: turn_start_secs,
            is_latest: last_user.is_none_or(|user| i >= user),
        };
        let shown = if nested {
            let area = ui.available_rect_before_wrap();
            let area = area.with_min_x(area.left() + LABEL_X);
            let nested = egui::UiBuilder::new().max_rect(area);
            ui.scope_builder(nested, |ui| {
                show_next_row(ui, rows, i, ctx, running, true, turn)
            })
            .inner
        } else {
            show_next_row(ui, rows, i, ctx, running, false, turn)
        };
        if let Some(from) = flying
            && let Some(transform) = motion::sent_transform(ctx.agent_id, Pos2::new(ui.max_rect().right(), top))
        {
            motion::shift(ui, from, transform, ui.clip_rect());
        }
        cur_y = ui.cursor().top();
        last = Some((rows[i].id, top));
        if ctx.first.get().is_none() && cur_y > clip.top() {
            ctx.first.set(last);
        }
        if ctx.wanted.is_some_and(|id| rows[i..i + shown].iter().any(|row| row.id == id)) {
            ctx.wanted_top.set(Some(top));
        }
        i += shown;
        if nested && i >= nested_until {
            let x = (ui.max_rect().left() + ICON_X).floor() + 0.5;
            let rail = Stroke::new(1.0, ctx.p.tree_guide);
            ui.painter().vline(x, rail_top..=cur_y, rail);
        }
    }
    if skipped_space > 0.0 {
        ui.add_space(skipped_space);
    }
    // With all rows above the view, someone reads the request below them.
    if ctx.first.get().is_none() {
        ctx.first.set(last);
    }

    if running {
        if !rows.is_empty() {
            ui.add_space(ctx.opts.message_gap);
        }
        let elapsed_secs = turn_start_secs.map(|start| {
            jiff::Timestamp::now().as_second().saturating_sub(start).max(0)
        });
        show_working(ui, ctx, elapsed_secs);
    }
}

/// Number of consecutive rows consumed by a non-nested row at `i` (matches `show_next_row`).
fn grouped_row_count(rows: &[TimelineRow], i: usize, ctx: &RowContext<'_>) -> usize {
    match ctx.opts.agent_steps {
        Some(AgentStepsLevel::Simple) => 1,
        Some(AgentStepsLevel::Standard) => {
            if is_work_card_tool(&rows[i]) {
                rows[i..].iter().take_while(|r| is_work_card_tool(r)).count().max(1)
            } else {
                1
            }
        }
        Some(AgentStepsLevel::Detailed) | None => {
            if ctx.opts.display != ChatDisplay::Full
                && matches!(rows[i].kind, TimelineRowKind::ToolCall { .. })
            {
                rows[i..]
                    .iter()
                    .take_while(|row| matches!(row.kind, TimelineRowKind::ToolCall { .. }))
                    .count()
                    .max(1)
            } else {
                1
            }
        }
    }
}

/// Whether the agent steps level leaves a row out of the conversation.
fn hidden_by_steps(kind: &TimelineRowKind, level: Option<AgentStepsLevel>) -> bool {
    match level {
        Some(AgentStepsLevel::Simple) => matches!(
            kind,
            TimelineRowKind::ToolCall { .. }
                | TimelineRowKind::Reasoning { .. }
                | TimelineRowKind::Todo { .. }
        ),
        Some(AgentStepsLevel::Standard) => matches!(kind, TimelineRowKind::Reasoning { .. }),
        Some(AgentStepsLevel::Detailed) | None => false,
    }
}

/// The turn a row is part of.
#[derive(Clone, Copy)]
struct Turn {
    start_secs: Option<i64>,
    /// No message from the user comes after it.
    is_latest: bool,
}

/// Shows the row at `i`, or the run of tool calls that starts there. Returns how many rows that was.
fn show_next_row(
    ui: &mut Ui,
    rows: &mut [TimelineRow],
    i: usize,
    ctx: &RowContext<'_>,
    running: bool,
    nested: bool,
    turn: Turn,
) -> usize {
    match ctx.opts.agent_steps {
        // Its tool calls are hidden.
        Some(AgentStepsLevel::Simple) => {}
        Some(AgentStepsLevel::Standard) => {
            if !nested && is_work_card_tool(&rows[i]) {
                let count = rows[i..].iter().take_while(|r| is_work_card_tool(r)).count();
                if count > 1 {
                    let top = ui.cursor().top();
                    let clip = ui.clip_rect();
                    let last_h = rows[i].last_height;
                    if last_h > 4.0
                        && (top + last_h < clip.top() - 160.0 || top > clip.bottom() + 160.0)
                    {
                        ui.add_space(last_h);
                    } else {
                        show_work_card(ui, &mut rows[i..i + count], ctx);
                        rows[i].last_height = (ui.cursor().top() - top).max(0.0);
                    }
                    return count;
                }
            }
        }
        Some(AgentStepsLevel::Detailed) | None => {
            if ctx.opts.display != ChatDisplay::Full && !nested {
                let is_tool =
                    |row: &&TimelineRow| matches!(row.kind, TimelineRowKind::ToolCall { .. });
                let count = rows[i..].iter().take_while(is_tool).count();
                if count > 1 {
                    let top = ui.cursor().top();
                    let clip = ui.clip_rect();
                    let last_h = rows[i].last_height;
                    if last_h > 4.0
                        && (top + last_h < clip.top() - 160.0 || top > clip.bottom() + 160.0)
                    {
                        ui.add_space(last_h);
                    } else {
                        show_tool_group(ui, &mut rows[i..i + count], ctx);
                        rows[i].last_height = (ui.cursor().top() - top).max(0.0);
                    }
                    return count;
                }
            }
        }
    }
    let ends_turn = !rows.get(i + 1).is_some_and(|next| {
        matches!(
            next.kind,
            TimelineRowKind::Assistant { .. }
                | TimelineRowKind::Todo { .. }
                | TimelineRowKind::ToolCall { .. }
                | TimelineRowKind::Reasoning { .. }
        )
    });
    let last = i + 1 == rows.len();
    let row = &mut rows[i];
    let top = ui.cursor().top();
    let clip = ui.clip_rect();
    if row.last_height > 4.0
        && (top + row.last_height < clip.top() - 160.0 || top > clip.bottom() + 160.0)
    {
        if ctx.find_active {
            let area = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), row.last_height));
            find::skip_row(row.id, area);
        }
        ui.add_space(row.last_height);
    } else {
        let worked_secs = match (turn.start_secs, row.ts_secs) {
            (Some(start), Some(end)) if end > start => Some(end - start),
            _ => None,
        };
        show_row(ui, row, ctx, ends_turn && !(last && running), worked_secs, turn.is_latest);
        row.last_height = (ui.cursor().top() - top).max(0.0);
    }
    1
}

/// The row a finished turn folds into. Returns whether the turn is open.
fn show_turn_header(
    ui: &mut Ui,
    user_row: u64,
    folded: &[TimelineRow],
    ctx: &RowContext<'_>,
) -> bool {
    let key = turn_key(user_row);
    let (mut calls, mut failed, mut messages) = (0, 0, 0);
    let mut reading = false;
    for row in folded {
        match &row.kind {
            TimelineRowKind::ToolCall {
                status,
                error,
                expanded,
                ..
            } => {
                calls += 1;
                failed += usize::from(status == "failed" || error.is_some());
                reading |= expanded;
            }
            TimelineRowKind::Assistant { .. } => messages += 1,
            _ => {}
        }
    }
    // A turn that ends while one of its calls is open stays open.
    let mut open = recall(&key).unwrap_or(reading);
    let label = match (calls, messages) {
        (0, _) => plural(messages, "message"),
        (_, 0) => plural(calls, "tool call"),
        _ => format!("{}, {}", plural(calls, "tool call"), plural(messages, "message")),
    };
    let header = RowHeader {
        icon: Icon::Summary,
        label: &label,
        note: &tool_counts(0, failed),
        summary: "",
        is_path: false,
        diff_stats: (0, 0),
        running: false,
        failed: false,
    };
    if row_header(ui, ctx, &header, open, false, false).clicked() {
        open = !open;
        remember(&key, open);
        ctx.toggled.set(true);
    }
    open
}

/// How many tool calls of a group are running or failed, or nothing when all are done.
fn tool_counts(running: usize, failed: usize) -> String {
    match (running, failed) {
        (0, 0) => String::new(),
        (0, failed) => format!("{failed} failed"),
        (running, 0) => format!("{running} running"),
        (running, failed) => format!("{running} running, {failed} failed"),
    }
}

fn show_working(ui: &mut Ui, ctx: &RowContext<'_>, elapsed_secs: Option<i64>) {
    let p = ctx.p;
    let size = Vec2::new(ui.available_width(), ui_row(20.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let cy = rect.center().y;
    let spinner = Pos2::new(rect.left() + ICON_X, cy);
    paint_spinner(ui.painter(), spinner, 5.5, p.dot_running, ctx.anim_time);
    let label = match elapsed_secs.filter(|&s| s > 0) {
        Some(secs) => format!("Working · {}", format_duration_secs(secs)),
        None => "Working".to_owned(),
    };
    let at = Pos2::new(rect.left() + LABEL_X, cy);
    let font = ui_font(Weight::Regular, 13.0);
    let (base, bright) = (p.foreground_extra_muted, p.foreground);
    paint_shimmer_text(ui.painter(), at, label, font, base, bright, ctx.anim_time);
}

fn show_row(
    ui: &mut Ui,
    row: &mut TimelineRow,
    ctx: &RowContext<'_>,
    with_footer: bool,
    worked_secs: Option<i64>,
    latest: bool,
) {
    let p = ctx.p;
    match &mut row.kind {
        TimelineRowKind::User { text, image_count, .. } => {
            find::enter_row(Some(row.id));
            show_user_message(ui, text, *image_count, &row.time, ctx);
            find::enter_row(None);
        }
        TimelineRowKind::Assistant { md, .. } => {
            find::enter_row(Some(row.id));
            md.render(ui, p, ctx.md_style(), ctx.cwd);
            find::enter_row(None);
            if with_footer {
                ui.add_space(6.0);
                show_message_footer(ui, ctx, &md.source, &row.time, worked_secs, latest);
            }
        }
        TimelineRowKind::Reasoning { md, expanded } => {
            show_reasoning(ui, row.id, md, expanded, ctx);
        }
        TimelineRowKind::ToolCall { .. } => show_tool_call(ui, row, ctx),
        TimelineRowKind::Todo { items } => show_todo(ui, items, ctx),
        TimelineRowKind::Error { message } => {
            notice(ui, p, Icon::CircleAlert, Tone::Danger, message);
        }
        TimelineRowKind::Notification { level, message } => {
            let (icon, tone) = match level.as_str() {
                "error" => (Icon::CircleAlert, Tone::Danger),
                "warning" => (Icon::TriangleAlert, Tone::Warning),
                "success" => (Icon::CircleCheck, Tone::Success),
                _ => (Icon::Info, Tone::Info),
            };
            notice(ui, p, icon, tone, message);
        }
        TimelineRowKind::Marker { icon, text } => show_marker(ui, p, *icon, text),
    }
}

/// A bubble on the right, no wider than its text needs.
fn show_user_message(
    ui: &mut Ui,
    text: &str,
    image_count: usize,
    time: &str,
    ctx: &RowContext<'_>,
) {
    const PAD_X: f32 = 14.0;
    const PAD_Y: f32 = 10.0;
    let p = ctx.p;
    let column = ui.available_width();
    let max_text = (column * 0.82).clamp(120.0, 640.0) - 2.0 * PAD_X;
    let body = Weight::Regular.font_id(ctx.opts.content_font_size);
    let galley = wrapped_galley(ui, text, body, p.foreground, max_text);
    let images = (image_count > 0).then(|| {
        let label = plural(image_count, "image");
        ui.painter()
            .layout_no_wrap(label, ui_font(Weight::Regular, 12.0), p.foreground_muted)
    });
    let text_h = if text.is_empty() { 0.0 } else { galley.size().y };
    let images_h = match (&images, text.is_empty()) {
        (None, _) => 0.0,
        (Some(_), true) => 18.0,
        (Some(_), false) => 24.0,
    };
    let inner_w = images
        .as_ref()
        .map_or(0.0, |g| g.size().x + 20.0)
        .max(galley.size().x);
    let size = Vec2::new(inner_w + 2.0 * PAD_X, text_h + images_h + 2.0 * PAD_Y).ceil();

    let row_h = size.y + 4.0 + FOOTER_HEIGHT;
    let (row, _) = ui.allocate_exact_size(Vec2::new(column, row_h), Sense::hover());
    let bubble = Rect::from_min_size(Pos2::new(row.right() - size.x, row.top()), size);
    ui.painter().rect(
        bubble,
        CornerRadius {
            nw: 16,
            ne: 5,
            sw: 16,
            se: 16,
        },
        p.surface2,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    let inner = bubble.shrink2(Vec2::new(PAD_X, PAD_Y));
    if !text.is_empty() {
        let slot = find::slot(ui);
        label_at(ui, inner.min, Arc::clone(&galley));
        find::mark(ui, slot, inner.min, &galley);
    }
    if let Some(label) = images {
        let cy = inner.bottom() - 9.0;
        let icon_at = Pos2::new(inner.left() + 7.0, cy);
        paint_icon(ui, Icon::Image, icon_at, 14.0, p.foreground_muted);
        let at = Pos2::new(inner.left() + 20.0, row_galley_top(ui.painter(), cy, &label));
        ui.painter().galley(at, label, p.foreground_muted);
    }

    if pointer_in(ui, row) {
        let footer = Rect::from_min_max(
            Pos2::new(row.left(), row.bottom() - FOOTER_HEIGHT),
            row.max,
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer)
                .layout(Layout::right_to_left(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 4.0;
        copy_button(&mut child, p, "Copy message", text);
        child.label(time_text(p, time));
    }
}

fn time_text(p: &Palette, time: &str) -> egui::RichText {
    egui::RichText::new(time)
        .font(ui_font(Weight::Regular, 12.0))
        .color(p.foreground_extra_muted)
}

fn show_message_footer(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    source: &str,
    time: &str,
    worked_secs: Option<i64>,
    latest: bool,
) {
    let p = ctx.p;
    let size = Vec2::new(ui.available_width(), FOOTER_HEIGHT);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    // The button's padding hangs out so its icon starts at the text column.
    // It is laid out in a child that leaves the column's own bounds alone.
    let bounds = row.with_min_x(row.left() - 5.0);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bounds)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 2.0;
    copy_button(&mut child, p, "Copy message", source);
    if ctx.opts.quote_actions
        && IconButton::new(Icon::Quote, "Quote in the message box")
            .small()
            .show(&mut child, p)
            .clicked()
    {
        *ctx.action.borrow_mut() = Some(TimelineAction::Quote(source.to_owned()));
    }
    child.add_space(4.0);

    let mut parts = vec![(None, time.to_owned())];
    if let Some(secs) = worked_secs.filter(|secs| *secs > 0) {
        parts.push((None, format!("Worked for {}", format_duration_secs(secs))));
    }
    // The daemon only tells the model and usage an agent has now.
    let details = ctx.opts.rich_turn_footer && latest;
    if details && let Some(model) = &ctx.model {
        parts.push((ctx.provider.map(Icon::for_provider), model.clone()));
        parts.extend(ctx.thinking.clone().map(|thinking| (None, thinking)));
    }
    let tokens = ctx.usage.map_or(0, |u| u.input_tokens.unwrap_or(0) + u.output_tokens.unwrap_or(0));
    if details && tokens > 0 {
        parts.push((None, format!("{} tokens", format_tokens(tokens))));
    }
    if details && let Some(cost) = ctx.usage.and_then(|u| u.total_cost_usd).filter(|c| *c > 0.0) {
        parts.push((None, format_cost(cost)));
    }
    let color = p.foreground_extra_muted;
    let mut x = child.cursor().left();
    let line = Rect::from_x_y_ranges(x..=row.right(), row.y_range());
    for (i, (icon, text)) in parts.into_iter().enumerate() {
        let font = ui_font(Weight::Regular, 12.0);
        let dot = if i > 0 { 12.0 } else { 0.0 };
        let galley = cached_no_wrap_galley(ui.painter(), &text, font, color);
        let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
        if x + dot + icon_w + galley.size().x > row.right() {
            break;
        }
        if i > 0 {
            ui.painter().circle_filled(Pos2::new(x + 1.0, row.center().y), 1.0, color);
            x += dot - 2.0;
        }
        if let Some(icon) = icon {
            paint_icon(ui, icon, Pos2::new(x + 7.0, row.center().y), 12.0, color);
            x += icon_w;
        }
        let at = Pos2::new(x, row_galley_top(ui.painter(), row.center().y, &galley));
        x += galley.size().x + 9.0;
        ui.painter().galley(at, galley, color);
    }
    if details && let Some(usage) = ctx.usage {
        let tokens = [
            ("Input", usage.input_tokens),
            ("Cached", usage.cache_read_input_tokens),
            ("Output", usage.output_tokens),
        ];
        let tip: Vec<_> = tokens
            .into_iter()
            .filter_map(|(name, count)| Some(format!("{name} {}", format_tokens(count?))))
            .collect();
        if !tip.is_empty() {
            let id = ui.scope_id().with(("footer_usage", row.top() as i64));
            let resp = ui.interact(line.with_max_x(x), id, Sense::hover());
            tooltip(resp, p, &format!("Tokens: {}", tip.join(", ")), None);
        }
    }
}

/// Whether a row joins its neighbours in a work card.
fn is_work_card_tool(row: &TimelineRow) -> bool {
    let TimelineRowKind::ToolCall { detail, .. } = &row.kind else {
        return false;
    };
    let kind = detail.as_ref().map_or("", |d| d.kind.as_str());
    !matches!(kind, "sub_agent" | "plan")
}

/// What the calls of a work card did, such as "2 reads, 1 edit, 3 commands".
fn work_summary(group: &[TimelineRow]) -> String {
    let mut counts = [("read", 0), ("edit", 0), ("search", 0), ("command", 0), ("other", 0)];
    for row in group {
        let TimelineRowKind::ToolCall { detail, .. } = &row.kind else {
            continue;
        };
        let at = match detail.as_ref().map_or("", |d| d.kind.as_str()) {
            "read" => 0,
            "edit" | "write" => 1,
            "search" | "fetch" => 2,
            "shell" | "worktree_setup" => 3,
            _ => 4,
        };
        counts[at].1 += 1;
    }
    let told = |(name, count): (&str, usize)| match (name, count) {
        (_, 0) => None,
        ("search", count) if count > 1 => Some(format!("{count} searches")),
        ("other", count) => Some(format!("{count} other")),
        (name, count) => Some(plural(count, name)),
    };
    // On its own "other" says nothing.
    let known = counts[..4].iter().any(|(_, count)| *count > 0);
    let parts: Vec<_> = counts.into_iter().filter_map(told).collect();
    if known { parts.join(", ") } else { String::new() }
}

/// What a work card collects about a file its calls edited.
#[derive(Default)]
struct EditedFile {
    edits: usize,
    stats: (usize, usize),
    row_ids: Vec<u64>,
}

/// A run of tool calls as one card: what they did, and the files they edited. A click opens the
/// calls in the details panel, or under the header when the panel is off.
fn show_work_card(ui: &mut Ui, group: &mut [TimelineRow], ctx: &RowContext<'_>) {
    const FEW_FILES: usize = 4;
    let p = ctx.p;
    let id = group[0].id;
    let row_ids: Vec<u64> = group.iter().map(|row| row.id).collect();
    let (mut running, mut failed) = (None, 0);
    let mut files: BTreeMap<String, EditedFile> = BTreeMap::new();
    for row in &*group {
        let TimelineRowKind::ToolCall {
            name,
            status,
            summary,
            detail,
            error,
            diff_stats,
            ..
        } = &row.kind
        else {
            continue;
        };
        if status == "running" {
            let (target, _) = tool_target(summary, detail.as_ref(), ctx.cwd);
            running = Some(format!("{name}  {target}"));
        }
        failed += usize::from(status == "failed" || error.is_some());
        let edited = detail
            .as_ref()
            .filter(|d| matches!(d.kind.as_str(), "edit" | "write"))
            .and_then(|d| d.file_path.as_ref().or(d.path.as_ref()));
        if let Some(path) = edited {
            let file = files.entry(path.clone()).or_default();
            file.edits += 1;
            file.stats.0 += diff_stats.0;
            file.stats.1 += diff_stats.1;
            file.row_ids.push(row.id);
        }
    }

    let open_calls = |filter| {
        let agent_id = ctx.agent_id.to_owned();
        let row_ids = row_ids.clone();
        let target = BlockDetailsTarget::WorkCard { agent_id, row_ids, filter };
        *ctx.action.borrow_mut() = Some(TimelineAction::OpenDetails(target));
    };
    let key = format!("bp/work/{id:016x}");
    let inline = !ctx.opts.block_details_panel;
    let mut open = inline && recall::<bool>(&key).unwrap_or(false);

    ui.add_space(OPEN_CARD_GAP);
    let frame = ui.painter().add(Shape::Noop);
    let top = ui.cursor().min;
    let width = ui.available_width();
    let widget = ui.scope_id().with(("work_card", id));

    let (row, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(36.0)), Sense::hover());
    let resp = ui
        .interact(row, widget, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = resp.hovered() || resp.has_focus();
    let below = !files.is_empty() || open;
    let radius = CornerRadius {
        nw: 8,
        ne: 8,
        sw: if below { 0 } else { 8 },
        se: if below { 0 } else { 8 },
    };
    paint_hover(ui, p, resp.id, row, radius, hovered);
    let cy = row.center().y;
    let slot = Pos2::new(row.left() + CARD_PAD + ICON_X, cy);
    if running.is_some() {
        paint_spinner(ui.painter(), slot, 5.5, p.dot_running, ctx.anim_time);
    } else {
        paint_icon(ui, Icon::Summary, slot, 16.0, p.foreground_muted);
    }
    let mark = Pos2::new(row.right() - CARD_PAD - 8.0, cy);
    let mark_icon = match (inline, open) {
        (false, _) => Icon::PanelRight,
        (true, false) => Icon::ChevronRight,
        (true, true) => Icon::ChevronDown,
    };
    let mark_tint = if hovered { p.foreground } else { p.foreground_extra_muted };
    paint_icon(ui, mark_icon, mark, 14.0, mark_tint);

    let mut right = mark.x - 16.0;
    let mut show_failed = false;
    if failed > 0 {
        let font = ui_font(Weight::Medium, 11.0);
        let text = format!("{failed} failed");
        let text = cached_no_wrap_galley(ui.painter(), &text, font, p.status_danger);
        let size = Vec2::new((text.size().x + 12.0).ceil(), ui_row(18.0));
        let badge = Rect::from_min_size(Pos2::new(right - size.x, cy - size.y * 0.5), size);
        let resp = ui.interact(badge, widget.with("failed"), Sense::click());
        let strength = if resp.hovered() || resp.has_focus() { 0.24 } else { 0.14 };
        let fill = p.dot_danger.gamma_multiply(strength);
        ui.painter().rect_filled(badge, CornerRadius::same(5), fill);
        let at = badge.center() - text.size() * 0.5;
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text.text()));
        ui.painter().galley(at, text, p.status_danger);
        right = badge.left() - 10.0;
        show_failed = !inline && resp.clicked();
        if !inline {
            tooltip(resp, p, "Show failed calls", None);
        }
    }
    let left = row.left() + CARD_PAD + LABEL_X;
    let label = plural(group.len(), "tool call");
    let label_color = if running.is_some() {
        shimmer_color(p.foreground_muted, p.foreground, ctx.anim_time)
    } else {
        p.foreground
    };
    let font = ui_font(Weight::Medium, 13.0);
    let label_w = paint_truncated_text(ui.painter(), left, cy, right - left, &label, font, label_color);
    let after = left + label_w + 10.0;
    let note = running.unwrap_or_else(|| work_summary(group));
    let font = ui_font(Weight::Regular, 13.0);
    let color = p.foreground_extra_muted;
    paint_truncated_text(ui.painter(), after, cy, right - after, &note, font, color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
    if show_failed {
        open_calls(WorkFilter::Failed);
    } else if resp.clicked() {
        if inline {
            open = !open;
            remember_flag(&key, open);
            ctx.toggled.set(true);
        } else {
            open_calls(WorkFilter::All);
        }
    }

    if !files.is_empty() {
        hairline(ui, p);
        ui.add_space(4.0);
        let files_key = format!("bp/work/files/{id:016x}");
        let mut listed = files.len() <= FEW_FILES || recall::<bool>(&files_key).unwrap_or(false);
        if files.len() > FEW_FILES {
            let stats = files.values().fold((0, 0), |sum, f| (sum.0 + f.stats.0, sum.1 + f.stats.1));
            let title = format!("{} edited", plural(files.len(), "file"));
            let chevron = if listed { Icon::ChevronDown } else { Icon::ChevronRight };
            let resp = work_card_row(ui, p, widget.with("files"), &title, |ui, inner, hot| {
                let cy = inner.center().y;
                let slot = Pos2::new(inner.left() + ICON_X, cy);
                let color = if hot { p.foreground } else { p.foreground_muted };
                paint_icon(ui, chevron, slot, 14.0, color);
                let right = inner.right() - paint_diff_stats(ui, p, inner.right(), cy, stats);
                let left = inner.left() + LABEL_X;
                let font = ui_font(Weight::Regular, 13.0);
                paint_truncated_text(ui.painter(), left, cy, right - left, &title, font, color);
            });
            if resp.clicked() {
                listed = !listed;
                remember_flag(&files_key, listed);
                ctx.toggled.set(true);
            }
            flow::opens(&resp);
        }
        for (path, file) in files.iter().filter(|_| listed) {
            let shown = home_relative(Path::new(relative_path(path, ctx.cwd)));
            let resp = work_card_row(ui, p, widget.with(path), &shown, |ui, inner, hot| {
                let cy = inner.center().y;
                let name = path.rsplit('/').next().unwrap_or(path);
                let slot = Pos2::new(inner.left() + ICON_X, cy);
                paint_file_icon(ui, FileIcon::for_name(name), slot, 16.0);
                let mut right = inner.right() - paint_diff_stats(ui, p, inner.right(), cy, file.stats);
                if file.edits > 1 {
                    let at = Pos2::new(right, cy);
                    let font = ui_font(Weight::Regular, 12.0);
                    let text = plural(file.edits, "edit");
                    let color = p.foreground_extra_muted;
                    let painted = paint_cached_text(
                        ui.painter(),
                        at,
                        Align2::RIGHT_CENTER,
                        text,
                        font,
                        color,
                    );
                    right = painted.left() - 12.0;
                }
                let left = inner.left() + LABEL_X;
                let font = FontId::monospace(ctx.opts.code_font_size);
                let column = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
                let shown = shorten_path(&shown, ((right - left) / column).max(0.0) as usize);
                let color = if hot { p.foreground } else { p.foreground_muted };
                paint_truncated_text(ui.painter(), left, cy, right - left, &shown, font, color);
            });
            if !inline && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                let target = BlockDetailsTarget::EditedFile {
                    agent_id: ctx.agent_id.to_owned(),
                    path: path.clone(),
                    row_ids: file.row_ids.clone(),
                    show_full_file: false,
                };
                *ctx.action.borrow_mut() = Some(TimelineAction::OpenDetails(target));
            }
        }
        ui.add_space(4.0);
    }

    if inline {
        // The calls come below the files.
        flow::opens_below(row.with_max_y(ui.cursor().top()), &resp);
    }
    if open {
        hairline(ui, p);
        egui::Frame::new()
            .inner_margin(Margin::symmetric(CARD_PAD as i8, 6))
            .show(ui, |ui| {
                for (i, row) in group.iter_mut().enumerate() {
                    if i > 0 {
                        ui.add_space(ctx.opts.tool_gap);
                    }
                    show_tool_call(ui, row, ctx);
                }
            });
    }
    let card = Rect::from_min_max(top, Pos2::new(top.x + width, ui.cursor().top()));
    let stroke = Stroke::new(1.0, p.border);
    let shape =
        egui::epaint::RectShape::new(card, CornerRadius::same(8), p.surface1, stroke, StrokeKind::Inside);
    ui.painter().set(frame, shape);
    ui.add_space(OPEN_CARD_GAP);
}

/// A row inside a work card. `content` paints between the card's paddings and is told whether the
/// pointer is on the row.
fn work_card_row(
    ui: &mut Ui,
    p: &Palette,
    id: egui::Id,
    name: &str,
    content: impl FnOnce(&Ui, Rect, bool),
) -> Response {
    let size = Vec2::new(ui.available_width(), ui_row(26.0));
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(row, id, Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    paint_hover(ui, p, id, row.shrink2(Vec2::new(4.0, 0.0)), CornerRadius::same(6), hot);
    content(ui, row.shrink2(Vec2::new(CARD_PAD, 0.0)), hot);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    resp
}

/// The parts of a [`row_header`].
struct RowHeader<'a> {
    icon: Icon,
    label: &'a str,
    /// Monospaced text after the label, such as a command or a path.
    summary: &'a str,
    /// The summary is a path, which keeps its end when it is too long.
    is_path: bool,
    /// Plain text after the label.
    note: &'a str,
    diff_stats: (usize, usize),
    running: bool,
    failed: bool,
}

/// A row that opens a bordered card under itself.
fn expandable(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    header: &RowHeader<'_>,
    open: bool,
    body: impl FnOnce(&mut Ui),
) -> bool {
    if open {
        ui.add_space(OPEN_CARD_GAP);
    }
    let frame_shape = ui.painter().add(Shape::Noop);
    let resp = row_header(ui, ctx, header, open, open, false);
    if open {
        show_open_card(ui, ctx.p, frame_shape, resp.rect, body);
    }
    let clicked = resp.clicked();
    if clicked {
        ctx.toggled.set(true);
    }
    clicked
}

/// Shows `body` under the header `row` of an open card and fills in the card's `frame`.
fn show_open_card(ui: &mut Ui, p: &Palette, frame: egui::layers::ShapeIdx, row: Rect, body: impl FnOnce(&mut Ui)) {
    // Inside the border, so the rules end at it.
    let inner = row.shrink2(Vec2::new(1.0, 0.0));
    let area = Rect::from_min_size(inner.left_bottom(), Vec2::new(inner.width(), f32::INFINITY));
    let builder = egui::UiBuilder::new()
        .max_rect(area)
        .layout(Layout::top_down(Align::Min))
        .ui_stack_info(painted_fill(p.surface1));
    let mut child = ui.new_child(builder);
    child.set_width(inner.width());
    hairline(&mut child, p);
    body(&mut child);
    let card = row.with_max_y(child.min_rect().bottom());
    ui.add_space(card.bottom() - row.bottom() + OPEN_CARD_GAP);
    let radius = CornerRadius::same(8);
    let stroke = Stroke::new(1.0, p.border);
    let shape = egui::epaint::RectShape::new(card, radius, p.surface1, stroke, StrokeKind::Inside);
    ui.painter().set(frame, shape);
}

/// Like [`expandable`], with a button for the details panel on hover and a right-click menu.
fn expandable_with_menu(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    header: &RowHeader<'_>,
    open: bool,
    row_id: u64,
    copy_payload: &str,
    body: impl FnOnce(&mut Ui),
) -> bool {
    let p = ctx.p;
    if open {
        ui.add_space(OPEN_CARD_GAP);
    }
    let frame_shape = ui.painter().add(Shape::Noop);
    let has_button = ctx.opts.block_details_panel;
    let resp = row_header(ui, ctx, header, open, open, has_button);
    let open_details = || {
        TimelineAction::OpenDetails(BlockDetailsTarget::Row {
            agent_id: ctx.agent_id.to_owned(),
            row_id,
            from: None,
        })
    };

    let mut opened_panel = false;
    let mut copied = false;
    if has_button && pointer_in(ui, resp.rect) {
        let at = Pos2::new(resp.rect.right() - 14.0, resp.rect.center().y);
        let id = ui.scope_id().with(("bp_row_details_btn", row_id));
        let button = IconButton::new(Icon::PanelRight, "Open in the details panel").small();
        if button.show_at(ui, p, at, id).clicked() {
            opened_panel = true;
            *ctx.action.borrow_mut() = Some(open_details());
        }
    }

    let has_text = !copy_payload.is_empty();
    if has_button || has_text {
        context_menu(&resp, |ui| {
            let mut row = |icon, label: &str| {
                let row = MenuRow { icon: Some(icon), label, ..Default::default() };
                menu_row(ui, p, row).clicked()
            };
            let picked = if has_button && row(Icon::PanelRight, "Open in the details panel") {
                Some(open_details())
            } else if has_text && row(Icon::Copy, "Copy output") {
                copied = true;
                Some(TimelineAction::Toast("Copied".to_owned()))
            } else if has_text && ctx.opts.quote_actions && row(Icon::Quote, "Quote in the message box") {
                Some(TimelineAction::Quote(copy_payload.to_owned()))
            } else {
                None
            };
            if picked.is_some() {
                *ctx.action.borrow_mut() = picked;
            }
        });
        if copied {
            ui.ctx().copy_text(copy_payload.to_owned());
        }
    }

    if open {
        show_open_card(ui, p, frame_shape, resp.rect, body);
    }
    let clicked = resp.clicked() && !opened_panel;
    if clicked {
        ctx.toggled.set(true);
    }
    clicked
}

/// A row that shows or hides something on click. `in_card` makes it the top of an open card. With
/// `has_button` a hovered row leaves its right end to a button.
fn row_header(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    header: &RowHeader<'_>,
    open: bool,
    in_card: bool,
    has_button: bool,
) -> Response {
    let size = Vec2::new(ui.available_width(), ui_row(TOOL_ROW_HEIGHT));
    let (slot_rect, slot) = ui.allocate_exact_size(size, Sense::hover());
    // An open card spans the column like every other card.
    let (row, inner) = if in_card {
        (slot_rect, slot_rect.shrink2(Vec2::new(CARD_PAD, 0.0)))
    } else {
        (slot_rect.expand2(Vec2::new(ROW_OUTSET, 0.0)), slot_rect)
    };
    let resp = ui
        .interact(row, slot.id.with("header"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = resp.hovered() || resp.has_focus() || has_open_menu(ui, &resp);
    let bottom = if in_card { 0 } else { 8 };
    let radius = CornerRadius { nw: 8, ne: 8, sw: bottom, se: bottom };
    paint_hover(ui, ctx.p, resp.id, row, radius, hovered || in_card);
    let show_tail = !(has_button && pointer_in(ui, row));
    paint_row_header(ui, ctx, header, inner, hovered, open, show_tail);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::DisclosureTriangle,
            ui.is_enabled(),
            open,
            header.label,
        )
    });
    flow::opens(&resp);
    resp
}

fn paint_row_header(
    ui: &Ui,
    ctx: &RowContext<'_>,
    header: &RowHeader<'_>,
    rect: Rect,
    hovered: bool,
    open: bool,
    show_tail: bool,
) {
    let p = ctx.p;
    let cy = rect.center().y;
    let quiet = if hovered || open {
        p.foreground
    } else {
        p.foreground_muted
    };
    let slot = Pos2::new(rect.left() + ICON_X, cy);
    if hovered || open {
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        paint_icon(ui, chevron, slot, 16.0, quiet);
    } else {
        paint_call_icon(ui, p, slot, header.icon, (header.running, header.failed), ctx.anim_time);
    }

    let label_color = if header.running {
        shimmer_color(p.foreground_muted, p.foreground, ctx.anim_time)
    } else {
        quiet
    };
    let mut right = rect.right();
    let small = ui_font(Weight::Medium, 12.0);
    if !show_tail {
        right -= 28.0;
    } else if header.failed {
        let at = Pos2::new(right, cy);
        right -= paint_cached_text(
            ui.painter(),
            at,
            Align2::RIGHT_CENTER,
            "Failed",
            small,
            p.status_danger,
        )
            .width()
            + 12.0;
    } else {
        right -= paint_diff_stats(ui, p, right, cy, header.diff_stats);
    }
    let left = rect.left() + LABEL_X;
    let font = ui_font(Weight::Medium, 13.0);
    let label_w = paint_truncated_text(
        ui.painter(),
        left,
        cy,
        right - left,
        header.label,
        font,
        label_color,
    );
    let after = left + label_w + 10.0;
    let (text, font) = if header.note.is_empty() {
        (header.summary, FontId::monospace(ctx.opts.code_font_size))
    } else {
        (header.note, ui_font(Weight::Regular, 13.0))
    };
    let shortened;
    let text = if header.is_path {
        let column = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        shortened = shorten_path(text, ((right - after) / column).max(0.0) as usize);
        &*shortened
    } else {
        text
    };
    let color = p.foreground_extra_muted;
    paint_truncated_text(ui.painter(), after, cy, right - after, text, font, color);
}

/// Paints the added and removed lines so that they end at `right`. Returns the width they need with
/// the space before them, or zero when nothing changed.
pub fn paint_diff_stats(ui: &Ui, p: &Palette, right: f32, cy: f32, stats: (usize, usize)) -> f32 {
    let mut left = right;
    for (sign, count, color) in [('−', stats.1, p.diff_del_text), ('+', stats.0, p.diff_add_text)] {
        if count > 0 {
            let at = Pos2::new(left, cy);
            let font = ui_font(Weight::Medium, 12.0);
            let text = format!("{sign}{count}");
            let painted = paint_cached_text(
                ui.painter(),
                at,
                Align2::RIGHT_CENTER,
                text,
                font,
                color,
            );
            left -= painted.width() + 6.0;
        }
    }
    if left < right { right - left + 6.0 } else { 0.0 }
}

fn show_tool_group(ui: &mut Ui, group: &mut [TimelineRow], ctx: &RowContext<'_>) {
    let key = format!("group/{:016x}", group[0].id);
    let open = recall(&key).unwrap_or(false);
    let (mut running, mut failed) = (0, 0);
    for row in &*group {
        if let TimelineRowKind::ToolCall { status, error, .. } = &row.kind {
            running += usize::from(status == "running");
            failed += usize::from(status == "failed" || error.is_some());
        }
    }
    let label = format!("{} tool calls", group.len());
    let header = RowHeader {
        icon: Icon::Wrench,
        label: &label,
        note: &tool_counts(running, failed),
        summary: "",
        is_path: false,
        diff_stats: (0, 0),
        running: running > 0,
        failed: false,
    };
    let clicked = expandable(ui, ctx, &header, open, |ui| {
        egui::Frame::new()
            .inner_margin(Margin::symmetric(CARD_PAD as i8, 6))
            .show(ui, |ui| {
                for (i, row) in group.iter_mut().enumerate() {
                    if i > 0 {
                        ui.add_space(ctx.opts.tool_gap);
                    }
                    show_tool_call(ui, row, ctx);
                }
            });
    });
    if clicked {
        remember_flag(&key, !open);
    }
}

fn show_reasoning(
    ui: &mut Ui,
    row_id: u64,
    md: &mut CachedMarkdown,
    expanded: &mut bool,
    ctx: &RowContext<'_>,
) {
    let header = RowHeader {
        icon: Icon::Brain,
        label: "Thinking",
        note: "",
        summary: "",
        is_path: false,
        diff_stats: (0, 0),
        running: false,
        failed: false,
    };
    let open = *expanded ^ ctx.opts.auto_expand_reasoning;
    let source_copy = md.source.clone();
    let clicked = expandable_with_menu(ui, ctx, &header, open, row_id, &source_copy, |ui| {
        scrolling_body(ui, &format!("thinking/{row_id:016x}"), |ui| {
            let style = MdStyle {
                font_size: ctx.opts.content_font_size - 1.0,
                code_font_size: ctx.opts.code_font_size,
                muted: true,
            };
            egui::Frame::new()
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| md.render(ui, ctx.p, style, ctx.cwd));
        });
    });
    if clicked {
        *expanded = !*expanded;
        remember_flag(&open_key(row_id), *expanded);
    }
}

fn scrolling_body(ui: &mut Ui, key: &str, content: impl FnOnce(&mut Ui)) {
    let area = egui::ScrollArea::vertical()
        .max_height(360.0)
        .auto_shrink([false, true]);
    let shown = kept_scroll(ui, key, area, |ui, area| area.show(ui, content));
    if shown.content_size.y > shown.inner_rect.height() {
        // Keeps the fade off the card's border and round corners.
        ui.add_space(6.0);
    }
}

/// Paints the icon of a call, or a spinner or a cross for one that is running or has failed.
pub fn paint_call_icon(
    ui: &Ui,
    p: &Palette,
    at: Pos2,
    icon: Icon,
    (running, failed): (bool, bool),
    anim_time: f64,
) {
    if running {
        paint_spinner(ui.painter(), at, 5.5, p.dot_running, anim_time);
    } else if failed {
        paint_icon(ui, Icon::CircleX, at, 16.0, p.status_danger);
    } else {
        paint_icon(ui, icon, at, 16.0, p.foreground_muted);
    }
}

/// The icon of a tool call. With `by_program` a shell or MCP call shows what it runs.
pub fn tool_row_icon(label: &str, detail: Option<&ToolCallDetail>, by_program: bool) -> Icon {
    let program = by_program.then(|| resolve_tool_icon(label, detail)).flatten();
    program.unwrap_or_else(|| tool_icon(label, detail))
}

/// What a tool call worked on as one line, and whether that is a path.
pub fn tool_target<'a>(
    summary: &'a str,
    detail: Option<&ToolCallDetail>,
    cwd: Option<&str>,
) -> (Cow<'a, str>, bool) {
    match detail.map_or("", |d| d.kind.as_str()) {
        "shell" => (short_command(summary, cwd), false),
        "read" | "edit" | "write" => (home_relative(Path::new(relative_path(summary, cwd))).into(), true),
        _ => (summary.into(), false),
    }
}

fn tool_icon(label: &str, detail: Option<&ToolCallDetail>) -> Icon {
    // The daemon has no icon of its own for these.
    match label {
        "Task notification" => return Icon::Bell,
        "Sleep" => return Icon::Clock,
        "Task" => return Icon::Bot,
        "Task stop" => return Icon::CircleStop,
        _ => {}
    }
    match detail.map_or("", |d| d.kind.as_str()) {
        "shell" | "worktree_setup" => Icon::SquareTerminal,
        "read" => Icon::Eye,
        "edit" | "write" => Icon::Pencil,
        "search" => Icon::Search,
        "fetch" => Icon::Globe,
        "sub_agent" => Icon::Bot,
        "plan" => Icon::ListChecks,
        _ => match detail.and_then(|d| d.icon.as_deref()).unwrap_or_default() {
            "square_terminal" => Icon::SquareTerminal,
            "eye" => Icon::Eye,
            "pencil" => Icon::Pencil,
            "search" => Icon::Search,
            "bot" => Icon::Bot,
            "sparkles" => Icon::Sparkles,
            "brain" => Icon::Brain,
            "mic_vocal" => Icon::MicVocal,
            _ => named_tool_icon(label),
        },
    }
}

/// An icon for a tool known only by its name.
fn named_tool_icon(label: &str) -> Icon {
    let label = label.to_lowercase();
    label
        .split(|c: char| !c.is_alphanumeric())
        .find_map(|word| {
            Some(match word {
                "agent" | "agents" => Icon::Bot,
                "message" => Icon::MessageSquare,
                "browser" | "web" => Icon::Globe,
                "terminal" | "terminals" | "script" | "scripts" | "execute" => Icon::SquareTerminal,
                "schedule" | "schedules" | "heartbeat" => Icon::Clock,
                "workspace" | "workspaces" => Icon::Folder,
                "search" => Icon::Search,
                "monitor" => Icon::Eye,
                "task" | "todo" => Icon::ListChecks,
                "question" | "questions" => Icon::MessageCircleQuestionMark,
                _ => return None,
            })
        })
        .unwrap_or(Icon::Wrench)
}

/// `path` in at most `columns` characters where its last part allows it: folders are left out from
/// the start, so the file name stays.
pub fn shorten_path(path: &str, columns: usize) -> Cow<'_, str> {
    let length = path.chars().count();
    if length <= columns {
        return Cow::Borrowed(path);
    }
    let mut parts = path.match_indices('/').map(|(at, _)| &path[at..]);
    let end = parts.clone().find(|end| end.chars().count() < columns);
    match end.or_else(|| parts.next_back()) {
        Some(end) => Cow::Owned(format!("…{end}")),
        None => Cow::Borrowed(path),
    }
}

/// `path` relative to the workspace when it is inside it.
pub fn relative_path<'a>(path: &'a str, cwd: Option<&str>) -> &'a str {
    cwd.filter(|cwd| !cwd.is_empty())
        .and_then(|cwd| path.strip_prefix(cwd.trim_end_matches('/')))
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path)
}

/// `command` without the step into the workspace that agents put before it, or with a shorter one
/// when it goes to a folder inside.
fn short_command<'a>(command: &'a str, cwd: Option<&str>) -> Cow<'a, str> {
    let step = || {
        let cwd = cwd.filter(|cwd| !cwd.is_empty())?;
        let rest = command.strip_prefix("cd ")?.strip_prefix(cwd.trim_end_matches('/'))?;
        let inside = rest.strip_prefix('/').unwrap_or(rest);
        let next = inside.trim_start();
        match next.strip_prefix("&&").or_else(|| next.strip_prefix(';')) {
            Some(next) => Some(Cow::Borrowed(next.trim_start())).filter(|next| !next.is_empty()),
            None if inside.len() < rest.len() && !next.is_empty() => {
                Some(Cow::Owned(format!("cd {inside}")))
            }
            None => None,
        }
    };
    step().unwrap_or(Cow::Borrowed(command))
}

/// Whether the open card shows `summary` again under its header.
fn detail_repeats(detail: &ToolCallDetail, summary: &str) -> bool {
    [
        &detail.command,
        &detail.file_path,
        &detail.path,
        &detail.pattern,
        &detail.query,
        &detail.url,
    ]
    .into_iter()
    .flatten()
    .any(|text| single_line_summary(text, SUMMARY_LENGTH) == summary)
}

fn show_tool_call(ui: &mut Ui, row: &mut TimelineRow, ctx: &RowContext<'_>) {
    let TimelineRowKind::ToolCall {
        name,
        status,
        summary,
        detail,
        error,
        diff_stats,
        expanded,
        ..
    } = &mut row.kind
    else {
        return;
    };
    let kind = detail.as_ref().map_or("", |d| d.kind.as_str());
    let is_path = matches!(kind, "read" | "edit" | "write");
    let failed = status == "failed" || error.is_some();
    let effective_open = if failed && ctx.opts.open_failed_calls && recall::<bool>(&open_key(row.id)).is_none() {
        true
    } else {
        *expanded
    };
    let repeats = |d: &ToolCallDetail| d.plan().is_some() || detail_repeats(d, summary);
    let repeated = effective_open && detail.as_ref().is_some_and(repeats);
    let (summary_text, note) = match kind {
        _ if repeated => (Cow::Borrowed(""), Cow::Borrowed("")),
        "plain_text" | "unknown" | "sub_agent" | "plan" => {
            let title = ctx.title_of(summary);
            (Cow::Borrowed(""), title.unwrap_or(Cow::Borrowed(summary.as_str())))
        }
        _ => (tool_target(summary, detail.as_ref(), ctx.cwd).0, Cow::Borrowed("")),
    };
    let icon = tool_row_icon(name, detail.as_ref(), ctx.opts.tool_icons);
    let header = RowHeader {
        icon,
        label: name,
        note: &note,
        summary: &summary_text,
        is_path,
        diff_stats: *diff_stats,
        running: status == "running",
        failed,
    };
    let row_id = row.id;
    let copy_payload = tool_copy_text(detail.as_ref(), error.as_deref());
    let child_session_id = detail
        .as_ref()
        .and_then(|d| d.child_session_id.as_deref())
        .filter(|id| !id.is_empty());
    let clicked = expandable_with_menu(
        ui,
        ctx,
        &header,
        effective_open,
        row_id,
        &copy_payload,
        |ui| {
            if let Some(child_id) = child_session_id {
                egui::Frame::new()
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        if TextButton::new(ButtonKind::Secondary, "Open subagent")
                            .show(ui, ctx.p)
                            .clicked()
                        {
                            *ctx.action.borrow_mut() =
                                Some(TimelineAction::OpenProviderSubagent(child_id.to_owned()));
                        }
                    });
            }
            scrolling_body(ui, &format!("tool/{:016x}", row_id), |ui| {
                let drew = show_known_detail(ui, detail.as_ref(), error.as_deref(), ctx.detail_style());
                if !drew && child_session_id.is_none() {
                    show_no_details(ui, ctx.p);
                }
            });
        },
    );
    if clicked {
        *expanded = !effective_open;
        // Without a choice a failed call opens by itself.
        if failed {
            remember(&open_key(row_id), *expanded);
        } else {
            remember_flag(&open_key(row_id), *expanded);
        }
    }
}

/// The first `max` lines of `text`, and whether any were left out.
fn first_lines(text: &str, max: usize) -> (&str, bool) {
    match text.match_indices('\n').nth(max - 1) {
        Some((at, _)) if at + 1 < text.len() => (&text[..at], true),
        _ => (text.trim_end_matches('\n'), false),
    }
}

/// How [`show_tool_detail`] lays out its text.
#[derive(Clone, Copy)]
pub struct DetailStyle<'a> {
    pub p: &'a Palette,
    /// Paths inside it are shown relative to it.
    pub cwd: Option<&'a str>,
    /// Size of the text of a plan.
    pub font_size: f32,
    pub code_font_size: f32,
    /// Breaks long lines. Otherwise the caller has to scroll sideways.
    pub wrap: bool,
}

impl DetailStyle<'_> {
    /// Where the fill or rule of a row at `rect` goes: all across the view when lines go on
    /// sideways, since shorter rows would end in the middle of it.
    fn band(&self, ui: &Ui, rect: Rect) -> Rect {
        if self.wrap {
            return rect;
        }
        Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.y_range())
    }
}

/// Shows `text` as markdown, which is parsed the first time.
fn show_markdown(ui: &mut Ui, p: &Palette, text: &str, style: MdStyle, cwd: Option<&str>) {
    let id = ui.scope_id().with(("markdown", text));
    let parse = || Arc::new(Mutex::new(CachedMarkdown::from_text(text.to_owned())));
    let parsed = ui.data_mut(|data| data.get_temp_mut_or_insert_with(id, parse).clone());
    let mut parsed = parsed.lock().unwrap_or_else(PoisonError::into_inner);
    ui.scope(|ui| parsed.render(ui, p, style, cwd));
}

/// Everything a tool call was given and returned, edge to edge with rules in between.
pub fn show_tool_detail(
    ui: &mut Ui,
    detail: Option<&ToolCallDetail>,
    error: Option<&str>,
    style: DetailStyle<'_>,
) {
    if !show_known_detail(ui, detail, error, style) {
        show_no_details(ui, style.p);
    }
}

fn show_no_details(ui: &mut Ui, p: &Palette) {
    egui::Frame::new()
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| ui.label(muted(p, "No details")));
}

/// As [`show_tool_detail`]. False when there was nothing to show.
fn show_known_detail(
    ui: &mut Ui,
    detail: Option<&ToolCallDetail>,
    error: Option<&str>,
    style: DetailStyle<'_>,
) -> bool {
    let p = style.p;
    ui.spacing_mut().item_spacing.y = 0.0;
    if let (Some(plan), None) = (detail.and_then(ToolCallDetail::plan), error) {
        let DetailStyle { cwd, font_size, code_font_size, .. } = style;
        egui::Frame::new()
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| show_markdown(ui, p, plan, MdStyle { font_size, code_font_size, muted: false }, cwd));
        return true;
    }
    let mono = FontId::monospace(style.code_font_size);
    let mut drew = false;
    let mut block = |ui: &mut Ui, text: &str, color: Color32| {
        if text.trim().is_empty() {
            return;
        }
        if std::mem::replace(&mut drew, true) {
            show_rule(ui, style);
        }
        let (text, cut) = first_lines(text, MAX_DETAIL_LINES);
        egui::Frame::new()
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let width = if style.wrap { ui.available_width() } else { f32::INFINITY };
                let galley = wrapped_galley(ui, text, mono.clone(), color, width);
                let text_width = galley.size().x;
                let at = ui.add(egui::Label::new(galley).selectable(true)).rect;
                if !style.wrap {
                    let text = Rangef::new(at.left(), at.left() + text_width);
                    paint_text_fades(ui, style.band(ui, at), text, Color32::TRANSPARENT);
                }
                if cut {
                    ui.add_space(6.0);
                    ui.label(muted(p, format!("First {MAX_DETAIL_LINES} lines shown")));
                }
            });
    };
    if let Some(d) = detail {
        if let Some(command) = &d.command {
            // Does not wrap after the prompt.
            block(ui, &format!("$\u{a0}{command}"), p.foreground);
        }
        if let Some(path) = d.file_path.as_deref().or(d.path.as_deref()) {
            block(ui, relative_path(path, style.cwd), p.foreground_muted);
        }
        if let Some(query) = d.pattern.as_deref().or(d.query.as_deref()) {
            block(ui, query, p.foreground);
        }
        if let Some(url) = &d.url {
            block(ui, url, p.foreground);
        }
        if let Some(input) = d.input.as_ref().map(|input| input.text.as_str()) {
            block(ui, input, p.foreground);
        }
        if d.unified_diff.is_some() || d.old_string.is_some() || d.new_string.is_some() {
            block(ui, "", p.foreground);
            show_rule(ui, style);
            show_diff(ui, d, style);
        }
        if let Some(body) = detail_body(d) {
            block(ui, body, p.foreground_muted);
        }
        if let Some(code) = d.exit_code.filter(|code| *code != 0) {
            block(ui, &format!("Exit code {code}"), p.status_danger);
        }
    }
    if let Some(error) = error.filter(|error| !detail.is_some_and(|d| error_repeats(d, error))) {
        block(ui, error, p.status_danger);
    }
    drew
}

/// What a tool call returned.
fn detail_body(detail: &ToolCallDetail) -> Option<&String> {
    [&detail.output, &detail.content, &detail.result, &detail.text]
        .into_iter()
        .flatten()
        .find(|text| !text.is_empty())
}

/// Whether `error` only says what the output or exit code of `detail` already do.
fn error_repeats(detail: &ToolCallDetail, error: &str) -> bool {
    let error = error.trim();
    detail_body(detail).is_some_and(|text| text.trim() == error)
        || detail.exit_code.is_some_and(|code| code != 0 && error == format!("Exit code {code}"))
}

/// The lines a tool call removed and added.
pub fn show_diff(ui: &mut Ui, detail: &ToolCallDetail, style: DetailStyle<'_>) {
    ui.add_space(4.0);
    let mut shown = 0;
    let mut line = |ui: &mut Ui, sign: char, text: &str| {
        shown += 1;
        if shown <= MAX_DETAIL_LINES {
            show_diff_line(ui, sign, text, style);
        }
    };
    if let Some(diff) = detail.unified_diff.as_deref().filter(|d| !d.is_empty()) {
        let multi_file = diff.lines().filter(|l| l.starts_with("diff --git ")).count() > 1;
        let mut in_hunk = false;
        for text in diff.lines() {
            if text.starts_with("diff --git ") {
                in_hunk = false;
                if multi_file {
                    line(ui, '@', text);
                }
                continue;
            }
            if !in_hunk
                && (text.starts_with("+++")
                    || text.starts_with("---")
                    || text.starts_with("index "))
            {
                continue;
            }
            if text.starts_with("@@") {
                in_hunk = true;
                line(ui, '@', text);
                continue;
            }
            if text.starts_with("\\ No newline") {
                line(ui, '@', text);
                continue;
            }
            match text.chars().next() {
                Some(sign @ ('+' | '-' | ' ')) => line(ui, sign, &text[1..]),
                Some('@') => line(ui, '@', text),
                _ => line(ui, ' ', text),
            }
        }
    } else {
        match (detail.old_string.as_deref(), detail.new_string.as_deref()) {
            (Some(old), Some(new)) if !old.is_empty() && !new.is_empty() => {
                crate::diff_cache::with_unified_diff(old, new, |lines| {
                    for diff_line in lines {
                        line(ui, diff_line.sign, &diff_line.text);
                    }
                });
            }
            (old, new) => {
                for text in old.into_iter().flat_map(str::lines) {
                    line(ui, '-', text);
                }
                for text in new.into_iter().flat_map(str::lines) {
                    line(ui, '+', text);
                }
            }
        }
    }
    if shown > MAX_DETAIL_LINES {
        egui::Frame::new()
            .inner_margin(Margin::symmetric(12, 4))
            .show(ui, |ui| {
                let hidden = shown - MAX_DETAIL_LINES;
                ui.label(muted(style.p, format!("{hidden} more lines")));
            });
    }
    ui.add_space(4.0);
}

/// A rule between two parts of a tool call.
pub fn show_rule(ui: &mut Ui, style: DetailStyle<'_>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    paint_hairline(ui, style.p, style.band(ui, rect));
}

fn show_diff_line(ui: &mut Ui, sign: char, text: &str, style: DetailStyle<'_>) {
    let p = style.p;
    let (fill, sign_color, color) = match sign {
        '+' => (p.diff_add_bg, p.diff_add_text, p.foreground),
        '-' => (p.diff_del_bg, p.diff_del_text, p.foreground),
        '@' => (Color32::TRANSPARENT, Color32::TRANSPARENT, p.foreground_extra_muted),
        _ => (Color32::TRANSPARENT, Color32::TRANSPARENT, p.foreground_muted),
    };
    let mono = FontId::monospace(style.code_font_size);
    let sign_width = diff_sign_width(style.code_font_size);
    let indent = if sign == '@' { 0.0 } else { sign_width };
    let mut column = ui.available_width();
    let width = if style.wrap { column - 24.0 - indent } else { f32::INFINITY };
    let galley = wrapped_galley(ui, text, mono.clone(), color, width);
    column = column.max(galley.size().x + 24.0 + indent);
    let height = galley.size().y;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(column, height), Sense::hover());
    let band = style.band(ui, rect);
    if !ui.is_rect_visible(band) {
        return;
    }
    ui.painter().rect_filled(band, CornerRadius::ZERO, fill);
    if matches!(sign, '+' | '-') {
        let marker = if sign == '-' { "−" } else { "+" };
        let marker = wrapped_galley(ui, marker, mono, sign_color, sign_width);
        ui.painter()
            .galley(rect.min + Vec2::new(12.0, 0.0), marker, sign_color);
    }
    let left = rect.left() + 12.0;
    let text = Rangef::new(left, left + indent + galley.size().x);
    label_at(ui, rect.min + Vec2::new(12.0 + indent, 0.0), galley);
    if !style.wrap {
        paint_text_fades(ui, band, text, fill);
    }
}

fn show_todo(ui: &mut Ui, items: &[TodoItem], ctx: &RowContext<'_>) {
    let p = ctx.p;
    egui::Frame::new()
        .fill(p.surface1)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    egui::RichText::new("Tasks")
                        .font(ui_font(Weight::Medium, 13.0))
                        .color(p.foreground),
                );
                let finished = items.iter().filter(|item| item.is_done()).count();
                ui.label(muted(p, format!("{finished} of {} done", items.len())));
            });
            ui.add_space(4.0);
            show_todo_items(ui, p, items, 16.0);
        });
}

/// The items of an agent's task list, each behind a mark for its state, `mark` wide like the icons
/// of the rows around the list.
pub fn show_todo_items(ui: &mut Ui, p: &Palette, items: &[TodoItem], mark: f32) {
    let label_x = mark + 8.0;
    for item in items {
        let (icon, tint, color) = if item.is_done() {
            (Icon::CircleCheck, p.status_success, p.foreground_muted)
        } else if item.is_active() {
            (Icon::CircleDot, p.dot_running, p.foreground)
        } else {
            (Icon::Circle, p.foreground_extra_muted, p.foreground)
        };
        let font = ui_font(Weight::Regular, 13.0);
        let width = ui.available_width();
        let galley = wrapped_galley(ui, &item.text, font, color, width - label_x);
        let first_row = galley.rows.first().map_or(18.0, |row| row.size.y);
        let size = Vec2::new(width, galley.size().y + 6.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let at = rect.min + Vec2::new(0.0, 3.0);
        let icon_at = Pos2::new(at.x + mark * 0.5, at.y + first_row * 0.5);
        paint_icon(ui, icon, icon_at, mark, tint);
        label_at(ui, at + Vec2::new(label_x, 0.0), galley);
    }
}

/// A centred note between two rules.
fn show_marker(ui: &mut Ui, p: &Palette, icon: Icon, text: &str) {
    let width = ui.available_width();
    let mut job = LayoutJob::simple_singleline(
        text.to_owned(),
        ui_font(Weight::Regular, 12.0),
        p.foreground_muted,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 80.0);
    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(24.0)), Sense::hover());
    let cy = rect.center().y;
    let label_w = 20.0 + galley.size().x;
    let left = (rect.center().x - label_w * 0.5).round();
    let stroke = Stroke::new(1.0, p.border);
    let rule_y = cy.floor() + 0.5;
    ui.painter()
        .hline(rect.left()..=left - 12.0, rule_y, stroke);
    ui.painter()
        .hline(left + label_w + 12.0..=rect.right(), rule_y, stroke);
    paint_icon(ui, icon, Pos2::new(left + 7.0, cy), 14.0, p.foreground_muted);
    let at = Pos2::new(left + 20.0, row_galley_top(ui.painter(), cy, &galley));
    ui.painter().galley(at, galley, p.foreground_muted);
}

/// How an action's button looks. Only one action is the obvious answer; other ways to allow stay
/// outlined.
fn action_kind(actions: &[PermissionAction], index: usize) -> ButtonKind {
    let action = &actions[index];
    if action.behavior == "deny" || action.variant.as_deref() == Some("danger") {
        return ButtonKind::Danger;
    }
    let has_primary = actions
        .iter()
        .any(|a| a.variant.as_deref() == Some("primary"));
    let is_primary = if has_primary {
        action.variant.as_deref() == Some("primary")
    } else {
        actions.iter().position(|a| a.behavior == "allow") == Some(index)
    };
    if is_primary {
        ButtonKind::Primary
    } else {
        ButtonKind::Secondary
    }
}

/// The title of `request` without the command or path at its end, which the card shows below it.
fn short_title(request: &AgentPermissionRequest) -> String {
    let title = title(request);
    let below = request.detail.as_ref().and_then(ToolCallDetail::primary_summary);
    let short = below.and_then(|below| title.strip_suffix(below)?.strip_suffix(": "));
    short.unwrap_or(&title).to_owned()
}

/// How many of `rows` to show. The calls at the end that wait for one of `requests` are in its card.
fn rows_before_requests(rows: &[TimelineRow], requests: &[AgentPermissionRequest]) -> usize {
    let waits = |row: &&TimelineRow| match &row.kind {
        TimelineRowKind::ToolCall { call_id, status, .. } => {
            status == "running" && requests.iter().any(|request| request.call_id() == Some(call_id.as_str()))
        }
        _ => false,
    };
    rows.len() - rows.iter().rev().take_while(waits).count()
}

/// The actions with their looks: the obvious answer first, and the ones that deny last.
fn ordered_actions(actions: &[PermissionAction]) -> Vec<(ButtonKind, &PermissionAction)> {
    let mut ordered: Vec<_> = (0..actions.len()).map(|i| (action_kind(actions, i), &actions[i])).collect();
    ordered.sort_by_key(|(kind, _)| match kind {
        ButtonKind::Primary => 0,
        ButtonKind::Danger => 2,
        _ => 1,
    });
    ordered
}

/// How long a request has to be on screen before the keyboard answers it, so that a key meant for
/// something else does not.
const LEAST_SEEN: f64 = 0.5;

/// Shows a request with its answers. The first card that takes a yes or a no takes `key`, which
/// holds the answer when one was given from the keyboard.
fn show_permission(
    ui: &mut Ui,
    request: &AgentPermissionRequest,
    ctx: &RowContext<'_>,
    key: &mut Option<Option<bool>>,
) -> Option<PermissionDecision> {
    let p = ctx.p;
    if let Some(answer) = show_question(ui, p, request, ctx.md_style()) {
        return answer.map(|answer| (request.id.clone(), answer));
    }
    let mut decision = None;
    egui::Frame::new()
        .fill(p.surface1)
        .stroke(Stroke::new(1.0, p.border_accent))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            let (icon, title) = match request.plan() {
                Some(_) => (Icon::ListChecks, "Plan".to_owned()),
                None => (Icon::ShieldQuestionMark, short_title(request)),
            };
            let font = ui_font(Weight::SemiBold, 14.0);
            let galley = wrapped_galley(ui, &title, font, p.foreground, width - 24.0);
            let first_row = galley.rows.first().map_or(20.0, |row| row.size.y);
            let size = Vec2::new(width, galley.size().y);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let icon_at = Pos2::new(rect.left() + 8.0, rect.top() + first_row * 0.5);
            paint_icon(
                ui,
                icon,
                icon_at,
                16.0,
                p.status_warning,
            );
            ui.painter()
                .galley(rect.min + Vec2::new(24.0, 0.0), galley, p.foreground);

            if let Some(text) = request.description.as_deref().filter(|s| !s.is_empty()) {
                ui.add_space(4.0);
                let font = ui_font(Weight::Regular, 13.0);
                let galley = wrapped_galley(ui, text, font, p.foreground_muted, width);
                ui.add(egui::Label::new(galley).selectable(true));
            }
            if let Some(plan) = request.plan() {
                ui.add_space(8.0);
                show_markdown(ui, p, plan, ctx.md_style(), ctx.cwd);
            } else if request.detail.is_some() {
                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(p.surface0)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        scrolling_body(ui, &format!("permission/{}", request.id), |ui| {
                            show_tool_detail(ui, request.detail.as_ref(), None, ctx.detail_style());
                        });
                    });
            }
            ui.add_space(12.0);
            let choices = choices(request);
            let first = key.take();
            let allow = choices.iter().position(|c| c.kind == ButtonKind::Primary && c.behavior == "allow");
            let deny = choices.iter().position(|c| c.behavior == "deny");
            let row = ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for (index, choice) in choices.iter().enumerate() {
                    let mut resp = TextButton::new(choice.kind, choice.label).show(ui, p);
                    if first.is_some() && allow == Some(index) {
                        resp = tooltip(resp, p, choice.label, Some("Alt+Enter"));
                    } else if first.is_some() && deny == Some(index) {
                        resp = tooltip(resp, p, choice.label, Some("Alt+Shift+Backspace"));
                    }
                    if resp.clicked() {
                        decision = Some((request.id.clone(), choice.answer()));
                    }
                }
            });
            let on_screen = ui.clip_rect().contains(row.response.rect.left_center());
            let now = ui.input(|i| i.time);
            let seen = ui.scope_id().with(("permission_seen", &request.id));
            let since = if on_screen { ui.data_mut(|data| *data.get_temp_mut_or(seen, now)) } else { now };
            if let Some(allows) = first.flatten() {
                match if allows { allow } else { deny }.map(|index| &choices[index]) {
                    Some(choice) if now - since >= LEAST_SEEN => decision = Some((request.id.clone(), choice.answer())),
                    _ => row.response.scroll_to_me(None),
                }
            }
        });
    decision
}

/// One answer a request offers.
struct Choice<'a> {
    kind: ButtonKind,
    label: &'a str,
    behavior: &'a str,
    action_id: Option<&'a str>,
}

impl Choice<'_> {
    fn answer(&self) -> PermissionAnswer {
        PermissionAnswer::from_behavior(self.behavior, self.action_id.map(ToOwned::to_owned))
    }
}

fn choices(request: &AgentPermissionRequest) -> Vec<Choice<'_>> {
    let Some(actions) = request.actions.as_deref().filter(|actions| !actions.is_empty()) else {
        let plain = |kind, label, behavior| Choice { kind, label, behavior, action_id: None };
        return vec![plain(ButtonKind::Primary, "Allow", "allow"), plain(ButtonKind::Danger, "Deny", "deny")];
    };
    ordered_actions(actions)
        .into_iter()
        .map(|(kind, action)| Choice {
            kind,
            label: &action.label,
            behavior: &action.behavior,
            action_id: Some(&action.id),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::widgets::show_with_end_fades;
    use serde_json::json;

    fn action(behavior: &str, variant: Option<&str>) -> PermissionAction {
        PermissionAction {
            behavior: behavior.to_owned(),
            variant: variant.map(ToOwned::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn a_folded_turn_shows_all_messages_it_ended_with() {
        let rows = |items: &[serde_json::Value]| {
            let mut tl = crate::state::AgentTimeline::new("agent");
            for item in items {
                tl.push_item(serde_json::from_value(item.clone()).expect("item"), "", None);
            }
            tl.rows
        };
        let user = json!({"type": "user_message", "text": "Go"});
        let call = json!({"type": "tool_call", "callId": "c", "name": "Bash", "status": "completed"});
        let says = |id: &str| json!({"type": "assistant_message", "text": id, "messageId": id});
        let fold = |items: &[serde_json::Value]| folded_until(&rows(items), 1, false);
        assert_eq!(fold(&[user.clone(), says("a"), call.clone(), says("b"), says("c")]), Some(3));
        assert_eq!(fold(&[user.clone(), says("a"), call.clone(), says("b"), call]), Some(3));
        assert_eq!(fold(&[user, says("a"), says("b")]), None);
    }

    #[test]
    fn a_changed_line_keeps_its_fill_across_the_view_when_lines_do_not_wrap() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 200.0));
        let p = Palette::for_theme(crate::theme::ThemeKind::Light);
        let detail = ToolCallDetail {
            new_string: Some(format!("short\n{}", "x".repeat(200))),
            ..Default::default()
        };
        let style = DetailStyle { p: &p, cwd: None, font_size: 15.0, code_font_size: 12.0, wrap: false };
        for scroll in [0.0, 150.0, 1000.0] {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                let area = egui::ScrollArea::both().horizontal_scroll_offset(scroll);
                show_with_end_fades(ui, area.auto_shrink([false, false]), |ui, _| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    show_diff(ui, &detail, style);
                });
            });
            output.textures_delta.clear();
            let fills = output.shapes.iter().filter_map(|shape| match &shape.shape {
                Shape::Rect(rect) if rect.fill == p.diff_add_bg => Some(rect.rect.x_range()),
                _ => None,
            });
            assert_eq!(fills.collect::<Vec<_>>(), [screen.x_range(); 2], "{scroll}");
        }
    }

    #[test]
    fn show_diff_renders_unified_hunks_for_old_and_new_file_snapshots() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0));
        let p = Palette::for_theme(crate::theme::ThemeKind::Light);
        let old: String = (1..=20).map(|i| format!("line {i}\n")).collect();
        let new = old.replace("line 10\n", "line 10 updated\n");
        let detail = ToolCallDetail {
            old_string: Some(old),
            new_string: Some(new),
            ..Default::default()
        };
        assert_eq!(detail.diff_stats(), (1, 1));

        let style = DetailStyle { p: &p, cwd: None, font_size: 15.0, code_font_size: 12.0, wrap: false };
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            show_diff(ui, &detail, style);
        });
        output.textures_delta.clear();
        let added = output
            .shapes
            .iter()
            .filter(|shape| matches!(&shape.shape, Shape::Rect(rect) if rect.fill == p.diff_add_bg))
            .count();
        let removed = output
            .shapes
            .iter()
            .filter(|shape| matches!(&shape.shape, Shape::Rect(rect) if rect.fill == p.diff_del_bg))
            .count();
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert_eq!((added, removed), (1, 1));
        assert!(texts.contains(&"@@ -7,7 +7,7 @@"), "texts={texts:?}");
        assert!(texts.contains(&"line 7") && texts.contains(&"line 13"));
        assert!(!texts.contains(&"line 1") && !texts.contains(&"line 20"));
    }

    fn tool_row(kind: &str) -> TimelineRow {
        TimelineRow {
            id: 0,
            time: String::new(),
            ts_secs: None,
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: String::new(),
                name: String::new(),
                status: "completed".to_owned(),
                summary: String::new(),
                detail: Some(ToolCallDetail { kind: kind.to_owned(), ..Default::default() }),
                error: None,
                diff_stats: (0, 0),
                expanded: false,
            },
        }
    }

    #[test]
    fn a_work_card_counts_its_calls_by_kind() {
        let summary = |kinds: &[&str]| {
            let rows: Vec<_> = kinds.iter().map(|kind| tool_row(kind)).collect();
            work_summary(&rows)
        };
        assert_eq!(
            summary(&["read", "write", "edit", "search", "search", "shell", "unknown"]),
            "1 read, 2 edits, 2 searches, 1 command, 1 other"
        );
        assert_eq!(summary(&["unknown", "unknown"]), "");
    }

    #[test]
    fn agent_steps_hide_what_their_level_leaves_out() {
        let call = tool_row("read").kind;
        let todo = TimelineRowKind::Todo { items: Vec::new() };
        let error = TimelineRowKind::Error { message: String::new() };
        let hidden = |level| [&call, &todo, &error].map(|kind| hidden_by_steps(kind, level));
        assert_eq!(hidden(Some(AgentStepsLevel::Simple)), [true, true, false]);
        assert_eq!(hidden(Some(AgentStepsLevel::Standard)), [false; 3]);
        assert_eq!(hidden(Some(AgentStepsLevel::Detailed)), [false; 3]);
        assert_eq!(hidden(None), [false; 3]);
    }

    #[test]
    fn a_long_path_keeps_its_file_name() {
        assert_eq!(shorten_path("src/ui/mod.rs", 13), "src/ui/mod.rs");
        assert_eq!(shorten_path("src/ui/mod.rs", 11), "…/ui/mod.rs");
        assert_eq!(shorten_path("src/ui/mod.rs", 10), "…/mod.rs");
        // The painter cuts what is still too long.
        assert_eq!(shorten_path("src/ui/mod.rs", 4), "…/mod.rs");
        assert_eq!(shorten_path("mod.rs", 4), "mod.rs");
    }

    #[test]
    fn a_command_is_shown_without_the_step_into_the_workspace() {
        let short = |command| short_command(command, Some("/home/dev/app"));
        assert_eq!(short("cd /home/dev/app && bun test"), "bun test");
        assert_eq!(short("cd /home/dev/app/; ls"), "ls");
        assert_eq!(short("cd /home/dev/app/web && ls"), "cd web && ls");
        assert_eq!(short("cd /home/dev/apple && ls"), "cd /home/dev/apple && ls");
        assert_eq!(short("cd /home/dev/app"), "cd /home/dev/app");
        assert_eq!(short_command("cd / && ls", None), "cd / && ls");
    }

    #[test]
    fn one_permission_action_is_primary() {
        let kinds = |actions: &[PermissionAction]| -> Vec<ButtonKind> {
            (0..actions.len()).map(|i| action_kind(actions, i)).collect()
        };
        use ButtonKind::{Danger, Primary, Secondary};
        assert_eq!(
            kinds(&[
                action("allow", Some("primary")),
                action("allow", Some("secondary")),
                action("deny", Some("danger")),
            ]),
            [Primary, Secondary, Danger]
        );
        assert_eq!(
            kinds(&[action("deny", None), action("allow", None), action("allow", None)]),
            [Danger, Primary, Secondary]
        );
    }

    fn request(value: serde_json::Value) -> AgentPermissionRequest {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_call_that_waits_for_an_answer_is_only_in_the_card() {
        let row = |call_id: &str, status: &str| TimelineRow {
            id: 0,
            time: String::new(),
            ts_secs: None,
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: call_id.to_owned(),
                name: String::new(),
                status: status.to_owned(),
                summary: String::new(),
                detail: None,
                error: None,
                diff_stats: (0, 0),
                expanded: false,
            },
        };
        let asks = [
            request(json!({ "id": "1", "metadata": { "toolUseId": "b" } })),
            request(json!({ "id": "2", "metadata": { "itemId": "c" } })),
            request(json!({ "id": "3" })),
        ];
        let rows = [row("a", "completed"), row("b", "running"), row("c", "running")];
        assert_eq!(rows_before_requests(&rows, &asks), 1);
        assert_eq!(rows_before_requests(&rows, &[]), 3);
        assert_eq!(rows_before_requests(&[row("b", "completed")], &asks), 1);
        assert_eq!(rows_before_requests(&[row("b", "running"), row("d", "running")], &asks), 2);
        assert_eq!(rows_before_requests(&[row("", "running")], &asks), 1);
    }

    #[test]
    fn the_title_of_a_card_leaves_out_what_is_below_it() {
        let command = json!({ "type": "shell", "command": "cargo test" });
        let long = json!({ "name": "CodexBash", "title": "Run command: cargo test", "detail": command });
        assert_eq!(short_title(&request(long)), "Run command");
        let named = json!({ "name": "Bash", "title": "Test the parser", "detail": command });
        assert_eq!(short_title(&request(named)), "Test the parser");
        assert_eq!(short_title(&request(json!({ "name": "Bash", "detail": command }))), "Shell");
    }

    #[test]
    fn permission_actions_start_with_the_obvious_answer_and_end_with_a_denial() {
        let actions = [action("deny", Some("danger")), action("allow", Some("primary")), action("allow", None)];
        let kinds: Vec<_> = ordered_actions(&actions).into_iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, [ButtonKind::Primary, ButtonKind::Secondary, ButtonKind::Danger]);
    }

    #[test]
    fn an_error_that_repeats_the_output_or_exit_code_is_left_out() {
        let detail = ToolCallDetail {
            output: Some("2 failed\n".into()),
            exit_code: Some(1),
            ..Default::default()
        };
        assert!(error_repeats(&detail, "2 failed"));
        assert!(error_repeats(&detail, "Exit code 1"));
        assert!(!error_repeats(&detail, "Exit code 2"));
        assert!(!error_repeats(&ToolCallDetail::default(), "Denied"));
    }

    #[test]
    fn first_lines_reports_a_cut() {
        assert_eq!(first_lines("a\nb\nc", 2), ("a\nb", true));
        assert_eq!(first_lines("a\nb\n", 2), ("a\nb", false));
        assert_eq!(first_lines("a", 2), ("a", false));
    }

    #[test]
    fn paths_inside_the_workspace_are_relative() {
        assert_eq!(relative_path("/w/app/src/a.rs", Some("/w/app")), "src/a.rs");
        assert_eq!(relative_path("/w/app/src/a.rs", Some("/w/app/")), "src/a.rs");
        assert_eq!(relative_path("/w/apple/a.rs", Some("/w/app")), "/w/apple/a.rs");
        assert_eq!(relative_path("src/a.rs", None), "src/a.rs");
    }
}
