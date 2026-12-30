use crate::config::{AgentStepsLevel, ChatDisplay, ContentWidthPreset};
use crate::display::{
    SUMMARY_LENGTH, format_duration_secs, home_relative, model_name, plural, single_line_summary,
};
use crate::flow;
use crate::motion;
use crate::pane::{self, Pane, Part};
use crate::icons::{FileIcon, Icon};
use crate::markdown::{CachedMarkdown, MdStyle};
use crate::protocol::{
    AgentMetric, AgentPermissionRequest, AgentStatus, AgentUsage, PermissionAction, PermissionAnswer,
    ProviderSnapshotEntry, ProviderSubagentDescriptor, TodoItem, ToolCallDetail, WorkspaceDescriptor,
};
use crate::session::{forget, kept_scroll, recall, recall_turn_open, remember, remember_flag};
use crate::state::{
    ActiveView, AgentEntry, AppState, ApprovalKey, ConnectionState, FOREGROUND_WAIT_WARNING_SECS,
    QUIET_WORKING_THRESHOLD_SECS, Reading, RemoteImageState, TimelineRow, TimelineRowKind,
    UserImage, is_shell_tool_call, is_tool_running_status, open_key, reading_key,
};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::better_paseo::{
    BlockDetailsTarget, WorkFilter, format_cost, format_tokens, insert_quote_into_composer,
    resolve_tool_icon, thinking_name, tool_copy_text,
};
use crate::ui::composer::conversation_column;
use crate::ui::execution_timeline;
use crate::ui::find;
use crate::ui::fit;
use crate::ui::question::{short_title, show_question};
use crate::ui::settings;
use crate::ui::subagents::state_color;
use crate::ui::widgets::paint_shimmer_text;
use crate::ui::widgets::{
    CONTROL_HEIGHT, ButtonKind, IconButton, MenuRow, ScrollKey, TextButton, Tone, cached_no_wrap_galley,
    confirm_removal, context_menu, copy_button, diff_sign_width, empty_state, hairline, has_open_menu, hover_fill, label_at,
    menu_row, muted, notice, paint_cached_text, paint_file_icon, paint_hairline, paint_hover, paint_icon,
    paint_spinner, paint_status_indicator, paint_text_fades, paint_truncated_text, painted_fill, pointer_in,
    row_galley_top, scroll_with_key, tooltip, wrapped_galley, paint_pulsing_text,
    menu_caption, menu_separator, truncated_galley,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rangef, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, text::LayoutJob,
};
use fastframe_fonts::Weight;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

/// The hover fill of a tool row reaches this far past the text column, so its icon lines up with
/// the text.
const ROW_OUTSET: f32 = 8.0;
/// Row header icon center X and label start X.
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
/// Maximum lines of tool output or diff before truncation.
const MAX_DETAIL_LINES: usize = 400;

#[derive(Clone, Copy, Debug)]
pub struct TimelineOpts {
    pub content_width: ContentWidthPreset,
    pub user_bubble_percent: u8,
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
    OpenAttachedFile(PathBuf),
    Quote(String),
    Toast(String),
    StopAgent,
}

#[derive(Clone, Default)]
struct AssistantQuote {
    row: Option<egui::Id>,
    text: Option<Arc<str>>,
    press: Option<Pos2>,
    made_selection: bool,
    pointer_row: Option<egui::Id>,
    row_rendered: bool,
    quote_held: bool,
}

impl AssistantQuote {
    fn id(ctx: &egui::Context) -> egui::Id {
        egui::Id::unique(("assistant_quote", ctx.viewport_id()))
    }

    fn row_id(ui: &Ui, agent_id: &str, row_id: u64) -> egui::Id {
        ui.make_persistent_id(("assistant_quote", agent_id, row_id))
    }

    fn observe_row(ui: &Ui, row: egui::Id, body: Rect) {
        let ctx = ui.ctx();
        let id = Self::id(ctx);
        // Only counts in a frame with a click, which paints everything.
        let under_pointer = crate::pane::aside(|| ui.rect_contains_pointer(body));
        let active = ui.data_mut(|data| {
            let selection = data.get_temp_mut_or_default::<Self>(id);
            if under_pointer {
                selection.pointer_row = Some(row);
            }
            let active = selection.row == Some(row);
            selection.row_rendered |= active;
            active
        });
        if active {
            crate::render_cache::mark_dynamic_animation();
        }
    }

    fn set_markdown_selection(ui: &Ui, row: egui::Id, text: Arc<str>) {
        if text.trim().is_empty() {
            return;
        }
        let id = Self::id(ui.ctx());
        ui.data_mut(|data| {
            let selection = data.get_temp_mut_or_default::<Self>(id);
            if selection.quote_held {
                return;
            }
            selection.row = Some(row);
            selection.text = Some(text);
            selection.made_selection = true;
            selection.row_rendered = true;
        });
    }

    fn show_button(
        ui: &mut Ui,
        p: &Palette,
        row: egui::Id,
        source: &str,
    ) -> (Response, Option<String>) {
        let id = Self::id(ui.ctx());
        let selected = ui.data(|data| {
            data.get_temp::<Self>(id)
                .filter(|selection| selection.row == Some(row))
                .and_then(|selection| selection.text)
        });
        let label = if selected.is_some() {
            "Quote selection in the message box"
        } else {
            "Quote in the message box"
        };
        let quote = IconButton::new(Icon::Quote, label).small().show(ui, p);
        if selected.is_some() && quote.is_pointer_button_down_on() {
            ui.data_mut(|data| {
                data.get_temp_mut_or_default::<Self>(id).quote_held = true;
            });
        }
        let text = quote
            .clicked()
            .then(|| selected.as_deref().unwrap_or(source).to_owned());
        (quote, text)
    }
}

#[derive(Default)]
struct AssistantQuoteSelection;

impl egui::Plugin for AssistantQuoteSelection {
    fn debug_name(&self) -> &'static str {
        "AssistantQuoteSelection"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        let id = AssistantQuote::id(ctx);
        let mac = ctx.os() == egui::os::OperatingSystem::Mac;
        let (pressed, released, down, shift, pos, multi_click, keyboard_selection) =
            ui.input(|input| {
                let pointer = &input.pointer;
                let primary = egui::PointerButton::Primary;
                let keyboard_selection = input.events.iter().rev().find_map(|event| match event {
                    egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        ..
                    } => match key {
                        egui::Key::A if modifiers.command => Some(true),
                        egui::Key::ArrowLeft
                        | egui::Key::ArrowRight
                        | egui::Key::ArrowUp
                        | egui::Key::ArrowDown
                        | egui::Key::Home
                        | egui::Key::End => Some(modifiers.shift),
                        egui::Key::P
                        | egui::Key::N
                        | egui::Key::B
                        | egui::Key::F
                        | egui::Key::A
                        | egui::Key::E
                            if mac && modifiers.ctrl && !modifiers.shift =>
                        {
                            Some(false)
                        }
                        _ => None,
                    },
                    _ => None,
                });
                (
                    pointer.any_pressed(),
                    pointer.button_released(primary),
                    pointer.primary_down(),
                    input.modifiers.shift,
                    pointer.interact_pos(),
                    pointer.button_double_clicked(primary)
                        || pointer.button_triple_clicked(primary),
                    keyboard_selection,
                )
            });
        let has_selection = ctx
            .with_plugin(|state: &mut egui::text_selection::LabelSelectionState| {
                state.has_selection()
            })
            .unwrap_or(false)
            || crate::markdown::has_active_selection(ctx);
        // The label selection plugin runs first and publishes the rendered selection here.
        let settled = if has_selection {
            ctx.output(|output| {
                output
                    .commands
                    .iter()
                    .rev()
                    .find_map(|command| match command {
                        egui::OutputCommand::TextSelectionSettled(text) => {
                            Some(Arc::<str>::from(text.as_str()))
                        }
                        _ => None,
                    })
            })
        } else {
            None
        };
        let waiting_for_selection = ui.data_mut(|data| {
            let selection = data.get_temp_mut_or_default::<AssistantQuote>(id);
            let pointer_row = selection.pointer_row.take();
            let row_rendered = std::mem::take(&mut selection.row_rendered);
            // Pressing quote deselects the label before release.
            if std::mem::take(&mut selection.quote_held) {
                return false;
            }
            if pressed {
                selection.text = None;
                selection.row = if shift && selection.row != pointer_row {
                    None
                } else {
                    pointer_row
                };
                selection.press = pos.filter(|_| down);
                selection.made_selection = shift && down;
            } else if !row_rendered {
                selection.row = None;
            }
            if released {
                // egui publishes the entire label when the caret has an empty range after a click.
                selection.made_selection |= multi_click
                    || selection
                        .press
                        .take()
                        .zip(pos)
                        .is_some_and(|(start, end)| start != end);
            }
            if released && selection.row != pointer_row {
                selection.row = None;
            }
            if let Some(selecting) = keyboard_selection {
                selection.made_selection = selecting;
                selection.text = None;
            }
            if selection.row.is_none() || (!has_selection && !down) {
                selection.row = None;
                selection.text = None;
            } else if selection.made_selection
                && let Some(text) = settled
            {
                selection.text = (!text.trim().is_empty()).then_some(text);
            }
            (released || keyboard_selection == Some(true))
                && selection.row.is_some()
                && selection.made_selection
                && selection.text.is_none()
        });
        if waiting_for_selection {
            ctx.request_repaint();
        }
    }
}

/// What rows need to draw themselves.
#[derive(Clone)]
pub(super) struct RowContext<'a> {
    pub(super) p: &'a Palette,
    agent_id: &'a str,
    agents: &'a HashMap<String, AgentEntry>,
    provider_subagents: &'a [ProviderSubagentDescriptor],
    cwd: Option<&'a str>,
    providers: &'a [ProviderSnapshotEntry],
    provider: Option<&'a str>,
    model: Option<String>,
    thinking: Option<String>,
    usage: Option<&'a AgentUsage>,
    session_metrics: &'a [AgentMetric],
    anim_time: f64,
    /// Cached wall-clock Unix seconds for the current frame.
    now_secs: i64,
    opts: TimelineOpts,
    /// Last turn still active (working or awaiting reply).
    live: bool,
    /// Seconds since the last observed activity for a running agent, if known.
    quiet_secs: Option<i64>,
    /// Set when a click opens or closes a row.
    toggled: &'a Cell<bool>,
    /// The row to scroll back to, and where its top is.
    wanted: Option<u64>,
    wanted_top: &'a Cell<Option<f32>>,
    /// The first row in view and its top.
    first: &'a Cell<Option<(u64, f32)>>,
    anchor: &'a Anchor,
    /// Side-effect emitted by a Better Paseo control (open details, quote, copy toast).
    action: &'a RefCell<Option<TimelineAction>>,
    remote_images: &'a HashMap<String, RemoteImageState>,
    remote_image_requests: &'a RefCell<Vec<String>>,
    /// True only when the active Find bar has a non-empty query.
    find_active: bool,
    execution_selection: &'a Cell<Option<u64>>,
    execution_jump: &'a Cell<Option<u64>>,
}

/// Keeps what is in view in place. Rows out of sight get their real height when they come near the
/// view, or change while nobody sees them.
struct Anchor {
    /// First visible row ID and its Y offset from list start.
    before: Option<(u64, f32)>,
    /// Where its top is now.
    top: Cell<Option<f32>>,
    rows_top: Cell<f32>,
    /// Where the scrolled content starts.
    content_top: Cell<f32>,
    /// Rows out of sight are measured aside, and get their height in the next pass.
    aside: Cell<bool>,
    /// By how much those above the view are taller then.
    later: Cell<f32>,
    /// A key or a click moves the list to a place fixed before, so rows keep their heights.
    glides: bool,
}

impl Anchor {
    fn of(ui: &Ui, list: egui::Id) -> Self {
        let before = ui.data(|d| d.get_temp(list.with("anchor")));
        let [rows_top, content_top, later] = [0.0; 3].map(Cell::new);
        let key = ScrollKey::pending(ui.ctx());
        if matches!(key, Some(ScrollKey::Line(_) | ScrollKey::Page(_))) {
            Self::glide(ui, list);
        }
        let until = ui.data(|d| d.get_temp::<f64>(list.with("glides_until")));
        let glides = key.is_some() || until.is_some_and(|until| ui.input(|i| i.time) <= until);
        Self { before, top: Cell::new(None), rows_top, content_top, aside: Cell::new(false), later, glides }
    }

    /// Notes that the list starts to scroll with an animation.
    fn glide(ui: &Ui, list: egui::Id) {
        let longest = f64::from(ui.style().scroll_animation.duration.max);
        let until = ui.input(|i| i.time) + longest;
        ui.data_mut(|d| d.insert_temp(list.with("glides_until"), until));
    }

    fn note(&self, row: u64, top: f32) {
        if self.before.is_some_and(|(id, _)| id == row) {
            self.top.set(Some(top));
        }
    }

    /// Scrolls back to where a click opened or closed a row. The end that the view followed is
    /// somewhere else since.
    fn stay(&self, ui: &Ui, list: egui::Id, scroll: &egui::scroll_area::ScrollAreaOutput<()>) {
        let offset = scroll.inner_rect.top() - self.content_top.get();
        if (scroll.state.clamped_offset().y - offset).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(list.with("offset"), offset.max(0.0)));
            ui.ctx().request_discard("a row opened at the end");
        }
    }

    /// Scrolls by what the rows above the view have grown, unless it is not `steady`. A view that
    /// `follows` the end is there already.
    fn hold(
        &self,
        ui: &Ui,
        list: egui::Id,
        scroll: &egui::scroll_area::ScrollAreaOutput<()>,
        first: Option<(u64, f32)>,
        steady: bool,
        follows: bool,
    ) {
        if let Some(((_, before), top)) = self.before.zip(self.top.get()).filter(|_| steady) {
            let grown = top - self.rows_top.get() - before;
            if grown.abs() > 0.5 {
                flow::grown_above(list, grown);
                if !follows {
                    let offset = (scroll.state.clamped_offset().y + grown).max(0.0);
                    ui.data_mut(|d| d.insert_temp(list.with("offset"), offset));
                }
                ui.ctx().request_discard("rows above the view changed their height");
            }
        }
        let id = list.with("anchor");
        ui.data_mut(|d| match first {
            Some((row, top)) => {
                d.insert_temp(id, (row, top - self.rows_top.get() + self.later.get()));
            }
            None => d.remove::<(u64, f32)>(id),
        });
    }

    /// Has the next pass scroll along with the rows that get their height then.
    fn follow(&self, ui: &Ui, list: egui::Id, scroll: &egui::scroll_area::ScrollAreaOutput<()>) {
        let later = self.later.get();
        if later != 0.0 {
            let id = list.with("offset");
            ui.data_mut(|d| {
                let offset = d.get_temp::<f32>(id).unwrap_or(scroll.state.clamped_offset().y);
                d.insert_temp(id, (offset + later).max(0.0));
                d.insert_temp(list.with("grown"), later);
            });
        }
    }
}

/// Where a list was told to scroll to in the last pass, and whether [`Anchor::follow`] had a part in it.
fn given_offset(ui: &Ui, list: egui::Id) -> (Option<f32>, bool) {
    let (offset, grown) =
        ui.data_mut(|d| (d.remove_temp(list.with("offset")), d.remove_temp::<f32>(list.with("grown"))));
    if let Some(grown) = grown {
        flow::grown_above(list, grown);
    }
    (offset, grown.is_some())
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
            raw: false,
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

fn recent_agents(ui: &mut Ui, state: &mut AppState, p: &Palette, workspace: &str) {
    let mut ids = state.workspace_agents(workspace);
    let count = ids.len();
    ids.sort_by_key(|id| std::cmp::Reverse(state.agents[id].updated_secs));
    ids.truncate(4);
    let width = (ui.available_width() - 40.0).min(420.0);
    let height = ui_row(108.0 + 38.0 * ids.len() as f32);
    ui.add_space(((ui.available_height() - height) * 0.45).max(0.0));
    ui.vertical_centered(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(width, height), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(egui::RichText::new("Recent agents")
                .font(ui_font(Weight::Medium, 16.0)).color(p.foreground));
            ui.add_space(10.0);
            for id in ids {
                let title = state.agents[&id].snapshot.display_title();
                let (rect, response) = ui.allocate_exact_size(
                    Vec2::new(width, ui_row(38.0)), Sense::click(),
                );
                let hot = response.hovered() || response.has_focus();
                paint_hover(ui, p, response.id, rect, CornerRadius::same(6), hot);
                let cy = rect.center().y;
                paint_status_indicator(ui.painter(), Pos2::new(rect.left() + 14.0, cy),
                    state.agent_status(&id), p, ui.input(|i| i.time));
                paint_truncated_text(ui.painter(), rect.left() + 30.0, cy, width - 62.0,
                    title, ui_font(Weight::Medium, 13.0), p.foreground);
                paint_icon(ui, Icon::ChevronRight, Pos2::new(rect.right() - 15.0, cy),
                    14.0, if hot { p.foreground } else { p.foreground_muted });
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
                if tooltip(response, p, title, None).clicked() {
                    state.select_agent(id);
                    return;
                }
            }
            ui.add_space(8.0);
            hairline(ui, p);
            ui.add_space(12.0);
            let label = format!("Reopen all {count} tabs");
            if TextButton::new(ButtonKind::Secondary, &label).show(ui, p).clicked() {
                state.reopen_tabs(workspace.to_owned());
            }
        });
    });
}

/// Fills the conversation area when there is no conversation to show.
fn show_no_selection(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    match &state.connection {
        ConnectionState::Connected(_) => {
            if let Some(ws_id) = state.selected_workspace_id.clone() {
                let ws_name = state
                    .workspaces
                    .get(&ws_id)
                    .map_or("this workspace", WorkspaceDescriptor::title_across_projects);
                let agents = state.agents_in(&ws_id).len();
                if agents > 1 && ui.available_width() >= 340.0 && ui.available_height() >= ui_row(300.0) {
                    recent_agents(ui, state, p, &ws_id);
                    return;
                }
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
                if state.config.builtin_plugin_uis.use_import_sessions() {
                    ui.add_space(8.0);
                    ui.vertical_centered(|ui| super::session_import::entrance(ui, state, p));
                }
            }
        }
        _ => {
            show_unconnected(ui, state, p);
        }
    }
}

/// Placeholder before daemon data arrives. Returns false, and shows nothing, while connected.
pub fn show_unconnected(ui: &mut Ui, state: &mut AppState, p: &Palette) -> bool {
    let clicked = unconnected_note(ui, p, &state.connection);
    if clicked == Some(true) {
        open_connection_settings(state);
    }
    clicked.is_some()
}

pub fn open_connection_settings(state: &mut AppState) {
    settings::open_connection_section();
    state.active_view = ActiveView::Settings;
}

/// Says that there is no connection, and why. Returns whether its button was clicked, or `None`
/// while connected.
pub fn unconnected_note(ui: &mut Ui, p: &Palette, connection: &ConnectionState) -> Option<bool> {
    match connection {
        ConnectionState::Connected(_) => None,
        ConnectionState::Connecting(url) => Some(empty_state(ui, p, Icon::Plug, "Connecting", url, None)),
        ConnectionState::Disconnected(reason) => {
            let settings = TextButton::new(ButtonKind::Secondary, "Connection settings");
            Some(empty_state(ui, p, Icon::Plug, "Not connected", reason, Some(settings)))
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

/// Renders `agent_id`'s timeline, optionally in split `pane_id`.
pub fn show_timeline_for(
    ui: &mut Ui,
    state: &mut AppState,
    opts: TimelineOpts,
    agent_id: String,
    pane_id: Option<u64>,
    is_active_pane: bool,
) {
    if opts.quote_actions {
        ui.ctx().plugin_or_default::<AssistantQuoteSelection>();
    }
    if is_active_pane
        && let Some((parent_id, subagent_id)) = state.viewing_provider_subagent.clone()
        && parent_id == agent_id
    {
        show_provider_subagent_timeline(ui, state, opts, &parent_id, &subagent_id);
        return;
    }
    let p = state.palette;
    let anim_time = state.anim_time();
    let now_secs = state.frame_now_secs;
    find::prepare(state, &agent_id);
    let agent = state.agents.get(&agent_id).map(|a| &a.snapshot);
    let permissions = agent
        .and_then(|a| a.pending_permissions.as_deref())
        .unwrap_or_default();
    // An agent that waits for an answer is not working.
    let running = agent.is_some_and(|a| a.is_running()) && permissions.is_empty();
    let quiet_secs = running
        .then(|| state.agent_quiet_secs(&agent_id, state.frame_now_secs))
        .flatten();
    let overview_shown =
        pane_id.is_none() && crate::ui::overview::is_shown(state, ui.available_width());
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
    let (side_pad, content_w) = conversation_column(opts.content_width, avail_w, overview_shown);
    let (toggled, wanted_top, first) = (Cell::new(false), Cell::new(None), Cell::new(None));
    let list = egui::Id::unique(("timeline_flow", pane_id, &agent_id));
    let anchor = Anchor::of(ui, list);
    let profile_id = ui.make_persistent_id(("execution_selection", pane_id, &agent_id));
    let selected_execution_row = ui.data(|data| data.get_temp(profile_id));
    let execution_selection = Cell::new(selected_execution_row);
    let execution_jump = Cell::new(None);
    let pending_jump = is_active_pane
        .then(|| {
            state
                .pending_timeline_jump
                .take_if(|(aid, _)| aid == &agent_id)
                .map(|(_, row_id)| row_id)
        })
        .flatten();
    if let Some(row_id) = pending_jump {
        execution_selection.set(Some(row_id));
        execution_jump.set(Some(row_id));
        toggled.set(true);
        if let Some(idx) = tl.rows.iter().position(|r| r.id == row_id)
            && let Some(user_idx) = tl.last_user_index(idx)
        {
            remember(&turn_key(tl.rows[user_idx].id), true);
        }
    }
    let timeline_action = RefCell::new(None);
    let remote_image_requests = RefCell::new(Vec::new());
    let provider_subagents = state
        .provider_subagents
        .get(&agent_id)
        .map_or(&[][..], Vec::as_slice);
    let ctx = RowContext {
        p: &p,
        agent_id: &agent_id,
        agents: &state.agents,
        provider_subagents,
        cwd: agent.map(|a| a.cwd.as_str()),
        providers: &state.providers,
        provider: agent.map(|a| a.provider.as_str()),
        model: agent.and_then(|a| {
            Some(model_name(&state.providers, &a.provider, a.model.as_deref()?).into_owned())
        }),
        thinking: agent.and_then(|a| thinking_name(&state.providers, a)),
        usage: agent.and_then(|a| a.last_usage.as_ref()),
        session_metrics: agent.map_or(&[], |a| &a.session_metrics),
        anim_time,
        now_secs,
        opts,
        live: running || !permissions.is_empty(),
        quiet_secs,
        toggled: &toggled,
        wanted: tl.restoring.as_ref().map(|r| r.reading.row),
        wanted_top: &wanted_top,
        first: &first,
        anchor: &anchor,
        action: &timeline_action,
        remote_images: &state.remote_images,
        remote_image_requests: &remote_image_requests,
        find_active: is_active_pane && state.find.open && !state.find.query.trim().is_empty(),
        execution_selection: &execution_selection,
        execution_jump: &execution_jump,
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
    if pending_jump.is_some() {
        pane_stick = false;
        jump_to_end = false;
    }

    let was_visible = flow::stays(list.with("visible"));
    let estimated_rows_id = list.with("estimated_rows");
    let had_estimated_rows = ui.data(|d| d.get_temp::<bool>(estimated_rows_id)).unwrap_or(false);
    if jump_to_end && was_visible && !had_estimated_rows && flow::go_to_end(list) {
        jump_to_end = false;
    }
    if jump_to_end && is_active_pane {
        ScrollKey::End(1.0).set(ui.ctx());
    }
    let can_restore = pane_id.is_none() || is_active_pane;
    let restored = can_restore.then(|| tl.restoring.as_mut().and_then(|r| r.offset.take())).flatten();
    let (given, is_moved) = given_offset(ui, list);
    // Output may have grown while the pane was hidden, even if egui stopped sticking mid-scroll.
    let resume_at_end = !was_visible
        && pane_stick
        && !(can_restore && tl.restoring.is_some())
        && (given.is_none() || is_moved);
    let given = given.filter(|_| !resume_at_end);
    let finds = is_active_pane && find::moves(&state.find);
    anchor.aside.set(tl.restoring.is_none() && !resume_at_end && !jump_to_end && !finds);
    let offset = restored.or(given).or_else(|| {
        if pane_stick && !resume_at_end && !had_estimated_rows {
            flow::trail(ui, list)
        } else {
            None
        }
    });
    let mut area = match pane_id {
        Some(pid) => egui::ScrollArea::vertical().id_salt(("timeline_scroll", pid, &agent_id)),
        None => egui::ScrollArea::vertical().id_salt(("timeline_scroll", &agent_id)),
    }
    .stick_to_bottom(pane_stick && (offset.is_none() || is_moved && restored.is_none()))
    .animated(!resume_at_end && !jump_to_end && !ScrollKey::jumps(ui.ctx()))
    .auto_shrink([false, false]);
    if let Some(offset) = offset {
        area = area.vertical_scroll_offset(offset);
    }
    let from = motion::mark(ui);
    let wheel_before = can_restore
        && tl.restoring.is_some()
        && ui.input(|i| i.smooth_scroll_delta.y != 0.0);
    let has_estimated_rows = Cell::new(false);
    let scroll = area.show(ui, |ui| {
            if resume_at_end || (jump_to_end && !is_active_pane) {
                ui.scroll_with_delta(Vec2::new(0.0, -1e6));
            }
            let room = if is_active_pane { find::make_room(ui, &mut state.find) } else { 0.0 };
            let top = ui.max_rect().min + Vec2::new(side_pad, 20.0 + room);
            anchor.rows_top.set(top.y);
            anchor.content_top.set(ui.max_rect().top());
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
                    let rows = &mut tl.rows[..shown];
                    let cold_tail = rows.len() >= 8 && rows.iter().rev().take(8).all(|row| row.last_height == 0.0);
                    let measure_tail = pane_stick && offset.is_none() && (resume_at_end || cold_tail);
                    has_estimated_rows.set(show_rows(ui, rows, last_user, &ctx, running, measure_tail));
                    if is_active_pane {
                        find::follow(ui, &mut state.find, find::end());
                    }
                    // Keyboard answers first yes/no request.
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
    let has_estimated_rows = has_estimated_rows.get();
    ui.data_mut(|d| d.insert_temp(estimated_rows_id, has_estimated_rows));

    let steady = tl.restoring.is_none() && !toggled.get();
    anchor.hold(ui, list, &scroll, first.get(), steady, pane_stick);
    if toggled.get() && pane_stick {
        anchor.stay(ui, list, &scroll);
    }
    if execution_jump.get().is_some() {
        Anchor::glide(ui, list);
    }
    anchor.follow(ui, list, &scroll);
    let view = scroll.inner_rect;
    let column_center = view.left() + side_pad + content_w * 0.5;
    let below = scroll.content_size.y - scroll.state.clamped_offset().y - view.height();
    let offset = scroll.state.clamped_offset().y;
    let settling_at_end = resume_at_end || jump_to_end || had_estimated_rows || has_estimated_rows;
    let painted_offset = view.top() - anchor.content_top.get();
    if pane_stick && settling_at_end && below <= 0.5 && (painted_offset - offset).abs() > 0.5 {
        ui.ctx().request_discard("pinning the timeline end while measuring rows");
    }
    let end = scroll.content_size.y - view.height();
    flow::list(ui, list, from, &scroll);
    // Estimated row heights can change every pass until the history is measured.
    let animate_follow = pane_stick && !toggled.get() && !settling_at_end;
    // Exclude the remaining animation distance from the bottom gap.
    let below = below - flow::trailed(ui, list, &scroll, animate_follow);
    let wanted_top = wanted_top.get().map(|top| top - view.top());
    let wheeled = wheel_before && ui.rect_contains_pointer(view);
    let mut wants_older = false;
    if execution_jump.get().is_some() {
        tl.restoring = None;
    }
    let restoring = can_restore && tl.restore_reading(ui, wanted_top, offset, end, wheeled);
    if !restoring {
        // Prefetch so scrolling up seldom waits.
        wants_older = offset < 2.0 * view.height();
        // Following the bottom would shift a newly opened row away from the pointer.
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
    let range = scroll.content_size.y - view.height();
    let activity = if !permissions.is_empty() {
        Some(("Approval needed", p.dot_warning))
    } else {
        running.then_some(("Working", p.dot_running))
    };
    if scroll_to_bottom_button(ui, &p, list, view, below, range, &tl.rows, activity) {
        if pane_state_id.is_some() {
            pane_stick = true;
            jump_to_end = true;
        } else {
            tl.go_to_end();
        }
        ui.ctx().request_repaint();
    }
    let rail_side = if overview_shown {
        crate::ui::turn_rail::RailSide::Left
    } else {
        crate::ui::turn_rail::RailSide::Right
    };
    // Omit turn rail when margin is too narrow.
    if side_pad >= crate::ui::turn_rail::MARGIN
        && let Some(new_offset) = crate::ui::turn_rail::show_turn_rail(
            ui,
            &p,
            scroll.id,
            &tl.rows,
            view,
            scroll.content_size.y,
            offset,
            running,
            rail_side,
            anim_time,
        )
    {
        tl.restoring = None;
        ui.data_mut(|d| d.insert_temp(list.with("offset"), new_offset + anchor.later.get()));
        ui.ctx().request_repaint();
        pane_stick = (scroll.content_size.y - view.height() - new_offset) <= 40.0;
        if can_restore {
            tl.stick_to_bottom = pane_stick;
        }
    }
    if let Some(id) = pane_state_id {
        ui.data_mut(|d| d.insert_temp(id, (pane_stick, seen_end_seq, jump_to_end)));
    }
    if execution_selection.get() != selected_execution_row {
        save_execution_selection(ui, profile_id, execution_selection.get());
    }

    if tl.is_fetching_older() && offset < 24.0 {
        let at = Pos2::new(column_center.round(), view.top() + 12.0);
        paint_spinner(ui.painter(), at, 5.0, p.foreground_muted, anim_time);
        ui.ctx().request_repaint();
    }
    if is_active_pane {
        state.find.first_row = first.get().map(|(row, _)| row);
        find::show_bar(ui, state, &p, view, overview_shown);
    }
    if wants_older {
        state.fetch_older(&agent_id);
    }

    if let Some((request_id, answer)) = decision {
        state.respond_permission(&agent_id, &request_id, answer);
    }
    for path in remote_image_requests.into_inner() {
        state.request_remote_image(&path);
    }
    match timeline_action.into_inner() {
        Some(TimelineAction::OpenDetails(target)) => {
            state.block_details = Some(target);
        }
        Some(TimelineAction::OpenProviderSubagent(subagent_id)) => {
            state.open_provider_subagent(agent_id, subagent_id);
        }
        Some(TimelineAction::OpenAttachedFile(path)) => {
            open_attached_file(ui.ctx(), state, path);
        }
        Some(TimelineAction::Quote(text)) => {
            insert_quote_into_composer(state, &text);
        }
        Some(TimelineAction::Toast(msg)) => {
            state.show_toast(msg);
        }
        Some(TimelineAction::StopAgent) => {
            state.stop_agent(agent_id);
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
    let overview_shown = crate::ui::overview::is_shown(state, avail_w);
    let (side_pad, content_w) = conversation_column(opts.content_width, avail_w, overview_shown);

    let provider_tag = if desc.as_ref().is_some_and(ProviderSubagentDescriptor::is_swarm) {
        let d = desc.as_ref().unwrap();
        let mut parts = Vec::new();
        if let Some(title) = d.swarm_title() {
            parts.push(format!("Swarm: {title}"));
        } else {
            parts.push("Swarm worker".to_owned());
        }
        parts.push(d.state_label().to_owned());
        if let Some(model) = d.swarm_model() {
            parts.push(model.to_owned());
        }
        parts.join(" · ")
    } else {
        sub_provider
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|id| format!("{} subagent", crate::display::provider_label_cow(id)))
            .unwrap_or_else(|| "Internal subagent".to_owned())
    };
    let about = if desc.as_ref().is_some_and(ProviderSubagentDescriptor::is_swarm) {
        desc.as_ref().and_then(|d| d.description.as_deref())
    } else {
        desc.as_ref().and_then(|d| d.subtitle.as_deref().or(d.description.as_deref()))
    };
    let about = about.map(|about| single_line_summary(about, SUMMARY_LENGTH)).unwrap_or_default();
    // Untitled subagents use description as title.
    let about = if about.starts_with(&sub_title) || about.is_empty() {
        provider_tag
    } else {
        format!("{provider_tag} · {about}")
    };
    let parent_bar_title = desc
        .as_ref()
        .and_then(|d| d.parent_subagent_id.as_deref())
        .and_then(|pid| {
            state
                .provider_subagents_of(parent_id)
                .iter()
                .find(|d| d.id == pid)
                .map(|d| d.display_title().to_owned())
        })
        .unwrap_or_else(|| parent_title.clone());
    ui.spacing_mut().item_spacing.y = 0.0;
    let column = Rangef::new(ui.cursor().left() + side_pad, ui.cursor().left() + side_pad + content_w);
    if show_subagent_bar(ui, &p, &parent_bar_title, sub_status, [&sub_title, &about], anim_time, column) {
        if let Some(pid) = desc.as_ref().and_then(|d| d.parent_subagent_id.clone()) {
            state.open_provider_subagent(parent_id.to_owned(), pid);
        } else {
            state.close_provider_subagent();
        }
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
    let list = egui::Id::unique(("timeline_flow", parent_id, subagent_id));
    let anchor = Anchor::of(ui, list);
    let profile_id = ui.make_persistent_id(("execution_selection", parent_id, subagent_id));
    let selected_execution_row = ui.data(|data| data.get_temp(profile_id));
    let execution_selection = Cell::new(selected_execution_row);
    let execution_jump = Cell::new(None);
    let timeline_action = RefCell::new(None);
    let remote_image_requests = RefCell::new(Vec::new());
    let provider_subagents = state
        .provider_subagents
        .get(parent_id)
        .map_or(&[][..], Vec::as_slice);
    let ctx = RowContext {
        p: &p,
        agent_id: subagent_id,
        agents: &state.agents,
        provider_subagents,
        cwd: sub_cwd.as_deref(),
        providers: &state.providers,
        provider: sub_provider.as_deref(),
        model: None,
        thinking: None,
        usage: None,
        session_metrics: &[],
        anim_time,
        now_secs: state.frame_now_secs,
        opts,
        live: running,
        quiet_secs: None,
        toggled: &toggled,
        wanted: None,
        wanted_top: &wanted_top,
        first: &first,
        anchor: &anchor,
        action: &timeline_action,
        remote_images: &state.remote_images,
        remote_image_requests: &remote_image_requests,
        find_active: false,
        execution_selection: &execution_selection,
        execution_jump: &execution_jump,
    };
    let to_end = std::mem::take(&mut tl.to_end) && !flow::go_to_end(list);
    if to_end {
        ScrollKey::End(1.0).set(ui.ctx());
    }
    anchor.aside.set(!to_end);
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("provider_subagent_scroll", parent_id, subagent_id))
        .stick_to_bottom(tl.stick_to_bottom)
        .animated(!ScrollKey::jumps(ui.ctx()))
        .auto_shrink([false, false]);
    let trail = || flow::trail(ui, list).filter(|_| tl.stick_to_bottom);
    if let Some(offset) = given_offset(ui, list).0.or_else(trail) {
        area = area.vertical_scroll_offset(offset);
    }
    let from = motion::mark(ui);
    let scroll = area.show(ui, |ui| {
        let top = ui.max_rect().min + Vec2::new(side_pad, 16.0);
        anchor.rows_top.set(top.y);
        anchor.content_top.set(ui.max_rect().top());
        let column = Rect::from_min_size(top, Vec2::new(content_w, f32::INFINITY));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(column)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_width(content_w);
                let last_user = tl.last_user_index(tl.rows.len());
                show_rows(ui, &mut tl.rows, last_user, &ctx, running, false);
            },
        );
        ui.add_space(20.0);
        let height = ui.clip_rect().height();
        scroll_with_key(ui, height, ui.min_rect().height() > height);
    });
    anchor.hold(ui, list, &scroll, first.get(), !toggled.get(), tl.stick_to_bottom);
    if toggled.get() && tl.stick_to_bottom {
        anchor.stay(ui, list, &scroll);
    }
    if execution_jump.get().is_some() {
        Anchor::glide(ui, list);
    }
    anchor.follow(ui, list, &scroll);
    let view = scroll.inner_rect;
    let below = scroll.content_size.y - scroll.state.clamped_offset().y - view.height();
    flow::list(ui, list, from, &scroll);
    let below = below - flow::trailed(ui, list, &scroll, tl.stick_to_bottom && !toggled.get());
    tl.stick_to_bottom = below <= 40.0 && !toggled.get();
    if execution_selection.get() != selected_execution_row {
        save_execution_selection(ui, profile_id, execution_selection.get());
    }
    let fade_left = view.left() + side_pad - ROW_OUTSET;
    let fade_right = (view.left() + side_pad + content_w + ROW_OUTSET)
        .min(view.right() - SCROLL_BAR_SPACE);
    let fade_x = fade_left..=fade_right;
    paint_bottom_fade(ui, &p, Rect::from_x_y_ranges(fade_x, view.y_range()));
    let range = scroll.content_size.y - view.height();
    let activity = running.then_some(("Working", p.dot_running));
    if scroll_to_bottom_button(ui, &p, list, view, below, range, &tl.rows, activity) {
        tl.go_to_end();
        ui.ctx().request_repaint();
    }

    for path in remote_image_requests.into_inner() {
        state.request_remote_image(&path);
    }
    match timeline_action.into_inner() {
        Some(TimelineAction::OpenDetails(target)) => {
            state.block_details = Some(target);
        }
        Some(TimelineAction::OpenProviderSubagent(nested_id)) => {
            state.open_provider_subagent(parent_id.to_owned(), nested_id);
        }
        Some(TimelineAction::OpenAttachedFile(path)) => {
            open_attached_file(ui.ctx(), state, path);
        }
        Some(TimelineAction::Quote(text)) => {
            insert_quote_into_composer(state, &text);
        }
        Some(TimelineAction::Toast(msg)) => {
            state.show_toast(msg);
        }
        Some(TimelineAction::StopAgent) => {}
        None => {}
    }
}

fn save_execution_selection(ui: &Ui, id: egui::Id, row: Option<u64>) {
    ui.data_mut(|data| {
        if let Some(row) = row {
            data.insert_temp(id, row);
        } else {
            data.remove_temp::<u64>(id);
        }
    });
}

/// Fades rows out above the composer, which they would otherwise be cut off at.
fn paint_bottom_fade(ui: &Ui, p: &Palette, view: Rect) {
    const HEIGHT: f32 = 16.0;
    let screen = ui.ctx().content_rect();
    let page = |at| p.glass.map_or(p.surface0, |g| super::glass::card_color(screen, at, p, g));
    let top = view.bottom() - HEIGHT;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(Pos2::new(view.left(), top), Color32::TRANSPARENT);
    mesh.colored_vertex(Pos2::new(view.right(), top), Color32::TRANSPARENT);
    mesh.colored_vertex(view.left_bottom(), page(view.left_bottom()));
    mesh.colored_vertex(view.right_bottom(), page(view.right_bottom()));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

#[derive(Clone, Copy, Default)]
struct LatestReply {
    tail: Option<u64>,
    reply: Option<u64>,
    unseen: bool,
}

impl LatestReply {
    fn observe(&mut self, rows: &[TimelineRow], at_latest: bool) {
        let tail = rows.last().map(|row| row.id);
        if self.tail != tail {
            let reply = rows.iter().rev().find_map(|row| {
                if Some(row.id) == self.tail {
                    Some(self.reply)
                } else if matches!(row.kind, TimelineRowKind::Assistant { .. }) {
                    Some(Some(row.id))
                } else {
                    None
                }
            }).flatten();
            self.unseen |= self.tail.is_some() && reply.is_some() && self.reply != reply;
            self.tail = tail;
            self.reply = reply;
        }
        if at_latest {
            self.unseen = false;
        }
    }
}

fn scroll_to_bottom_button(
    ui: &Ui,
    p: &Palette,
    list: egui::Id,
    view: Rect,
    below: f32,
    scroll_range: f32,
    rows: &[TimelineRow],
    activity: Option<(&str, Color32)>,
) -> bool {
    let id = list.with("scroll_to_bottom");
    let unseen = ui.data_mut(|data| {
        let latest = data.get_temp_mut_or_default::<LatestReply>(id);
        latest.observe(rows, below <= 40.0);
        latest.unseen
    });
    let shown = below > 80.0 || (unseen && below > 40.0);
    let opacity = flow::presence(id.with("shown"), shown);
    if opacity == 0.0 {
        return false;
    }
    let from = motion::mark(ui);
    let painter = ui.painter();
    let label = if unseen { "New reply" } else { "Jump to latest" };
    let tint = if unseen { p.on_accent(p.accent) } else { p.foreground };
    let galley = cached_no_wrap_galley(painter, label, ui_font(Weight::Medium, 12.0), tint);
    let action_width = galley.size().x + 48.0;
    let status = activity
        .map(|(label, dot)| {
            let text = cached_no_wrap_galley(painter, label, ui_font(Weight::Regular, 12.0), tint);
            (text, dot)
        })
        .filter(|(text, _)| action_width + text.size().x + 34.0 <= view.width() - 24.0);
    let status_width = status.as_ref().map_or(0.0, |(text, _)| text.size().x + 34.0);
    let center = Pos2::new(view.center().x.round(), view.bottom().round() - 28.0);
    let rect = Rect::from_center_size(center, Vec2::new(action_width + status_width, 32.0));
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|data| data.insert_temp(egui::Id::unique(JUMP_BUTTON), (pass, rect)));
    let resp = ui
        .interact(rect, id, if shown { Sense::click() } else { Sense::empty() })
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if unseen { p.accent } else { p.surface2 };
    let stroke = if resp.has_focus() { p.border_focus } else { p.border_accent };
    let radius = CornerRadius::same(16);
    painter.rect(rect, radius, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let glow = motion::hover(id, resp.hovered());
    painter.rect_filled(rect.shrink(1.0), radius, hover_fill(p).gamma_multiply(glow));
    let arrow = Pos2::new(rect.left() + 17.0, center.y);
    let progress = (1.0 - below / scroll_range.max(1.0)).clamp(0.0, 1.0);
    let ring = if unseen { tint } else { p.accent_text() };
    // The Windows 2000 theme has a scroll bar that says the same.
    if !p.win2k {
        painter.circle_stroke(arrow, 9.5, Stroke::new(1.5, ring.gamma_multiply(0.22)));
    }
    if progress > 0.0 && !p.win2k {
        let steps = (32.0 * progress).ceil() as usize;
        let arc = (0..=steps)
            .map(|i| {
                let turns = progress * i as f32 / steps as f32 - 0.25;
                arrow + Vec2::angled(turns * std::f32::consts::TAU) * 9.5
            })
            .collect();
        painter.add(egui::Shape::line(arc, Stroke::new(1.5, ring)));
    }
    paint_icon(ui, Icon::ArrowDown, arrow, 13.0, tint);
    let text_top = center.y - galley.size().y * 0.5;
    painter.galley(Pos2::new(rect.left() + 34.0, text_top), galley, tint);
    if let Some((text, dot)) = status {
        let divider = rect.left() + action_width;
        painter.vline(divider, center.y - 7.0..=center.y + 7.0, Stroke::new(1.0, tint.gamma_multiply(0.24)));
        painter.circle_filled(Pos2::new(divider + 11.0, center.y), 3.0, if unseen { tint } else { dot });
        let text_top = center.y - text.size().y * 0.5;
        painter.galley(Pos2::new(divider + 20.0, text_top), text, tint);
    }
    flow::fade_since(ui, from, opacity);
    let clicked = resp.clicked();
    let tip = if unseen { "New reply. Jump to latest" } else { "Jump to latest" };
    let tip = activity.map_or_else(|| tip.to_owned(), |(label, _)| format!("{tip} · {label}"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, shown, &tip));
    if shown {
        let percent = (progress * 100.0).floor();
        tooltip(resp, p, &format!("{tip} · {percent:.0}% through conversation"), None);
    }
    clicked
}

/// Where the latest [`scroll_to_bottom_button`] is.
const JUMP_BUTTON: &str = "timeline_jump_button";

/// The bottom of a message that would end at `anchor`, moved up where it would cover the button that
/// jumps to the latest row.
pub(super) fn above_jump_button(ctx: &egui::Context, anchor: Pos2) -> Pos2 {
    let button = ctx.data(|data| data.get_temp::<(u64, Rect)>(egui::Id::unique(JUMP_BUTTON)));
    let shown = button.filter(|(pass, _)| *pass == ctx.cumulative_pass_nr());
    let covered = shown.map(|(_, rect)| rect).filter(|rect| {
        rect.x_range().contains(anchor.x) && rect.top() < anchor.y && rect.bottom() > anchor.y - rect.height()
    });
    covered.map_or(anchor, |rect| Pos2::new(anchor.x, rect.top() - 8.0))
}

/// What a row is to the space around it.
#[derive(Clone, Copy, PartialEq)]
enum Spacing {
    User,
    /// Agent activity row (tighter spacing than messages).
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

/// What the row that sums up a turn needs below it besides the gap below a user message. That gap
/// is right for tool calls and too small for text.
fn gap_below_steps(turn: &[TimelineRow], opts: &TimelineOpts) -> f32 {
    let next = turn.iter().find(|row| !hidden_by_steps(&row.kind, opts.agent_steps));
    match next.map(|row| Spacing::of(&row.kind)) {
        Some(Spacing::Other) => opts.message_gap - Spacing::User.gap_to(Spacing::Other, opts),
        _ => 0.0,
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
    measure_tail: bool,
) -> bool {
    let mut i = 0;
    let mut previous: Option<Spacing> = None;
    // Rows before these indices belong to a turn whose header is closed or open.
    let (mut hidden_until, mut nested_until) = (0, 0);
    let mut rail_top = 0.0;
    let mut turn_start_secs: Option<i64> = None;
    let mut last = None;
    let sent = last_user.filter(|_| motion::has_sent(ctx.agent_id));
    let latest_footer = if ctx.opts.rich_turn_footer {
        let start = last_user.unwrap_or(0);
        rows[start..]
            .iter()
            .rposition(|row| matches!(row.kind, TimelineRowKind::Assistant { .. }) || !row.turn_metrics.is_empty())
            .map(|index| start + index)
    } else {
        None
    };
    let clip = ui.clip_rect();
    let origin_x = ui.cursor().left();
    let avail_w = ui.available_width();
    let mut cur_y = ui.cursor().top();
    let mut skipped_space = 0.0_f32;
    let turn_header_h = ui_row(TOOL_ROW_HEIGHT);
    const COLD_ROWS_PER_FRAME: usize = if cfg!(test) { 16 } else { 8 };
    const COLD_ROW_BUDGET: std::time::Duration = std::time::Duration::from_micros(500);
    let cold_start = std::time::Instant::now();
    // A corrective layout pass reuses offscreen estimates to keep its scroll offset valid.
    let measure_offscreen = ui.ctx().current_pass_index() == 0 && !ctx.anchor.glides;
    let aside = measure_offscreen && ctx.anchor.aside.get();
    // The rows to measure aside that are next to the view, and the estimates of those above it.
    let mut cold = VecDeque::new();
    // Measure the rows the first jump to the bottom will bring into view.
    let tail_start = if measure_offscreen && measure_tail {
        let count = ((clip.height() + 320.0) / turn_header_h).ceil() as usize;
        rows.len().saturating_sub(count)
    } else {
        rows.len()
    };
    // The first row that events changed, and the message that its turn starts with.
    let changed = pane::first_changed_row(ctx.agent_id);
    let turn_start = (changed != usize::MAX).then(|| {
        let is_user = |row: &TimelineRow| matches!(row.kind, TimelineRowKind::User { .. });
        rows[..rows.len().min(changed.saturating_add(1))].iter().rposition(is_user)
    }).flatten();
    let mut cold_measured = 0usize;
    let mut cold_skipped = false;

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
        let jumping = ctx.execution_jump.get() == Some(rows[i].id);
        let selected = ctx.execution_selection.get() == Some(rows[i].id);
        let measured = ctx.opts.rich_turn_footer && !rows[i].turn_metrics.is_empty();
        if !selected && !measured && hidden_by_steps(&rows[i].kind, ctx.opts.agent_steps) {
            i += 1;
            continue;
        }
        let gap = previous.map_or(0.0, |prev| prev.gap_to(spacing, &ctx.opts));
        previous = Some(spacing);

        let nested = i < nested_until;
        let last_h = rows[i].last_height;
        let row_top = cur_y + gap;
        let can_cull_cold = !nested && !jumping && sent != Some(i) && !ctx.find_active;
        let cold_offscreen = last_h == 0.0
            && can_cull_cold
            && (row_top > clip.bottom() + 160.0 || row_top < clip.top() - 160.0);
        let cold_budget_left = i >= tail_start
            || (measure_offscreen
                && !aside
                && cold_measured < COLD_ROWS_PER_FRAME
                && (is_untimed() || cold_start.elapsed() < COLD_ROW_BUDGET));
        let (cull_h, precomputed_shown, is_cold_skip) = if last_h > 4.0 {
            (last_h, None, false)
        } else if cold_offscreen && !cold_budget_left {
            let shown = grouped_row_count(rows, i, ctx);
            let height = estimated_row_height(rows, i, shown, avail_w, &ctx.opts);
            let is_above = row_top + height < clip.top() - 160.0;
            if aside && (is_above || row_top > clip.bottom() + 160.0) {
                if is_above && cold.len() == COLD_ROWS_PER_FRAME {
                    cold.pop_front();
                }
                if cold.len() < COLD_ROWS_PER_FRAME {
                    let turn = Turn { start_secs: turn_start_secs, is_latest: latest_footer == Some(i) };
                    cold.push_back((i, turn, is_above.then_some(height)));
                }
            }
            (height, Some(shown), true)
        } else {
            if cold_offscreen {
                cold_measured += 1;
            }
            (0.0, None, false)
        };
        if !nested && !jumping
            && sent != Some(i)
            && cull_h > 4.0
            && (row_top + cull_h < clip.top() - 160.0 || row_top > clip.bottom() + 160.0)
        {
            if is_cold_skip {
                cold_skipped = true;
            }
            let shown = precomputed_shown.unwrap_or_else(|| grouped_row_count(rows, i, ctx));
            if ctx.find_active && shown == 1 {
                let area = Rect::from_min_size(Pos2::new(origin_x, row_top), Vec2::new(avail_w, cull_h));
                find::skip_row(rows[i].id, area);
            }
            if row_top + cull_h >= clip.top() - 900.0
                && row_top <= clip.bottom() + 900.0
                && let TimelineRowKind::Assistant { md, .. } = &rows[i].kind
                && md.has_image_blocks()
            {
                crate::media::prefetch_markdown_images(
                    ui.ctx(),
                    md,
                    ctx.cwd,
                    avail_w,
                    ui.pixels_per_point(),
                );
            }
            last = Some((rows[i].id, row_top));
            if ctx.first.get().is_none() && row_top + cull_h > clip.top() {
                ctx.first.set(last);
            }
            if ctx.wanted.is_some_and(|id| rows[i..i + shown].iter().any(|row| row.id == id)) {
                ctx.wanted_top.set(Some(row_top));
            }
            ctx.anchor.note(rows[i].id, row_top);
            skipped_space += gap + cull_h;
            cur_y = row_top + cull_h;
            i += shown;
            continue;
        }

        if skipped_space + gap > 0.0 {
            ui.add_space(skipped_space + gap);
            skipped_space = 0.0;
        }
        let top = ui.cursor().top();
        if jumping {
            let row = &mut rows[i];
            if let TimelineRowKind::ToolCall { expanded, .. } | TimelineRowKind::Reasoning { expanded, .. } = &mut row.kind {
                *expanded = true;
                remember_flag(&open_key(row.id), true);
            }
            ui.scroll_to_rect(Rect::from_min_size(Pos2::new(origin_x, top), Vec2::splat(1.0)), Some(Align::Center));
        }
        let flying = (sent == Some(i)).then(|| motion::mark(ui));
        let turn = Turn {
            start_secs: turn_start_secs,
            is_latest: latest_footer == Some(i),
        };
        // What flies or is only measured is not kept.
        let live = jumping || flying.is_some() || cold_offscreen;
        let has_images = match &rows[i].kind {
            TimelineRowKind::Assistant { md, .. } => md.has_image_blocks(),
            TimelineRowKind::User { text, .. } => text.contains("!["),
            _ => false,
        };
        let img_gen = if has_images { crate::media::inline_preview_generation() } else { 0 };
        let part = Part {
            live,
            key: u64::from(turn.is_latest)
                | (u64::from(nested) << 1)
                | (u64::from(ctx.live) << 2)
                | (img_gen << 3),
            // The first row of a turn also shows a summary of those below it.
            fresh_below: if turn_start == Some(i) { f32::NEG_INFINITY } else { changed.saturating_sub(i) as f32 },
            ..Part::new(Pane::Conversation, ui.scope_id().with(("row", rows[i].id)))
        };
        let next_row = |ui: &mut Ui| {
            pane::row(ui, part, |ui| {
                show_next_row(ui, rows, i, ctx, running, nested, turn) as f32
            }) as usize
        };
        let shown = if nested {
            let area = ui.available_rect_before_wrap();
            let area = area.with_min_x(area.left() + LABEL_X);
            let nested = egui::UiBuilder::new().max_rect(area);
            ui.scope_builder(nested, next_row).inner
        } else {
            next_row(ui)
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
        ctx.anchor.note(rows[i].id, top);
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
    // From the view outwards, so that scrolling meets known heights.
    let above = cold.iter().rev().filter(|(.., estimate)| estimate.is_some());
    let below = cold.iter().filter(|(.., estimate)| estimate.is_none());
    let start = std::time::Instant::now();
    for &(i, turn, estimate) in above.chain(below) {
        let is_late = !is_untimed() && start.elapsed() >= COLD_ROW_BUDGET;
        if is_late || ctx.execution_jump.get().is_some() {
            break;
        }
        // Below the view, so that nothing of it shows.
        let at = Pos2::new(origin_x, clip.bottom() + 320.0);
        let room = Rect::from_min_size(at, Vec2::new(avail_w, f32::INFINITY));
        let builder = egui::UiBuilder::new().id_salt(("aside", rows[i].id)).max_rect(room);
        let mut hidden = ui.new_child(builder);
        show_next_row(&mut hidden, rows, i, ctx, running, false, turn);
        if let Some(estimate) = estimate {
            let grown = hidden.cursor().top() - at.y - estimate;
            ctx.anchor.later.set(ctx.anchor.later.get() + grown);
        }
    }
    if cold_skipped {
        crate::render_cache::mark_dynamic_animation();
        ui.ctx().request_repaint();
    }
    // With all rows above the view, someone reads the request below them.
    if ctx.first.get().is_none() {
        ctx.first.set(last);
    }

    if running {
        if !rows.is_empty() {
            ui.add_space(ctx.opts.message_gap);
        }
        let now_secs = jiff::Timestamp::now().as_second();
        let elapsed_secs = turn_start_secs.map(|start| now_secs.saturating_sub(start).max(0));
        let quiet_secs = ctx.quiet_secs.or_else(|| {
            let last_ts = rows.last().and_then(|r| r.ts_secs).or(turn_start_secs)?;
            Some(now_secs.saturating_sub(last_ts).max(0))
        });
        show_working(ui, ctx, elapsed_secs, quiet_secs);
    }
    cold_skipped
}

/// Whether frames must not depend on how fast the computer is.
fn is_untimed() -> bool {
    #[cfg(feature = "bench")]
    if crate::bench::is_digest() {
        return true;
    }
    cfg!(test)
}

/// O(1) height estimate for an unmeasured offscreen row, so that the first frame of a large cached
/// conversation shapes only the rows in view.
fn estimated_row_height(
    rows: &[TimelineRow],
    i: usize,
    shown: usize,
    avail_w: f32,
    opts: &TimelineOpts,
) -> f32 {
    let row_h = ui_row(TOOL_ROW_HEIGHT);
    if shown > 1 {
        let expanded = rows[i..i + shown]
            .iter()
            .filter(|r| matches!(r.kind, TimelineRowKind::ToolCall { expanded: true, .. }))
            .count();
        return row_h + expanded as f32 * 96.0;
    }
    let line_h = (opts.content_font_size * 1.45).max(16.0);
    let chars_per_line = (avail_w / (opts.content_font_size * 0.56).max(6.0)).max(20.0);
    let estimate_text = |text: &str, width_ratio: f32| -> f32 {
        let cpl = (chars_per_line * width_ratio).max(16.0);
        let mut lines = 0usize;
        for line in text.split('\n') {
            lines += (line.len() as f32 / cpl).ceil().max(1.0) as usize;
            if lines >= 120 {
                break;
            }
        }
        lines.max(1) as f32 * line_h
    };
    match &rows[i].kind {
        TimelineRowKind::User { text, images, .. } => {
            let bubble_w = user_bubble_width(avail_w, opts.user_bubble_percent);
            let body = if text.is_empty() { 0.0 } else { estimate_text(text, bubble_w / avail_w.max(1.0)) };
            let img_h = if images.is_empty() {
                0.0
            } else if images.len() == 1 {
                160.0 + if text.is_empty() { 0.0 } else { 8.0 }
            } else {
                let per_row = (bubble_w / 140.0).floor().max(1.0) as usize;
                let img_rows = images.len().div_ceil(per_row);
                img_rows as f32 * 96.0 + if text.is_empty() { 0.0 } else { 8.0 }
            };
            body + img_h + 26.0 + FOOTER_HEIGHT
        }
        TimelineRowKind::Assistant { md, .. } => {
            let img_h = md.image_block_count().min(4) as f32 * 360.0;
            (estimate_text(&md.source, 1.0) + img_h + FOOTER_HEIGHT + 8.0).max(44.0)
        }
        TimelineRowKind::Reasoning { md, expanded } => {
            if *expanded || opts.auto_expand_reasoning {
                row_h + estimate_text(&md.source, 0.95) + 12.0
            } else {
                row_h
            }
        }
        TimelineRowKind::ToolCall { expanded, .. } => {
            if *expanded { row_h + 120.0 } else { row_h }
        }
        TimelineRowKind::Todo { items } => (36.0 + items.len() as f32 * 24.0).max(48.0),
        TimelineRowKind::Error { message } | TimelineRowKind::Notification { message, .. } => {
            (estimate_text(message, 0.9) + 24.0).max(40.0)
        }
        TimelineRowKind::Marker { .. } => 28.0,
    }
}

/// Number of consecutive rows consumed by a non-nested row at `i` (matches `show_next_row`).
fn grouped_row_count(rows: &[TimelineRow], i: usize, ctx: &RowContext<'_>) -> usize {
    let selected = ctx.execution_selection.get();
    let groupable = |row: &&TimelineRow| {
        selected != Some(row.id) && (!ctx.opts.rich_turn_footer || row.turn_metrics.is_empty())
    };
    let count = match ctx.opts.agent_steps {
        Some(AgentStepsLevel::Simple) => return 1,
        Some(AgentStepsLevel::Standard) => {
            rows[i..].iter().take_while(groupable).take_while(|r| is_work_card_tool(r)).count()
        }
        Some(AgentStepsLevel::Detailed) | None => {
            if ctx.opts.display != ChatDisplay::Full {
                rows[i..]
                    .iter()
                    .take_while(groupable)
                    .take_while(|row| matches!(row.kind, TimelineRowKind::ToolCall { .. }))
                    .count()
            } else {
                1
            }
        }
    };
    count.max(1)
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
    /// This row hosts the latest reply details.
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
                let count = grouped_row_count(rows, i, ctx);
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
                        rows[i].last_height = (ui.cursor().top() - top).max(0.5);
                    }
                    return count;
                }
            }
        }
        Some(AgentStepsLevel::Detailed) | None => {
            if ctx.opts.display != ChatDisplay::Full && !nested {
                let count = grouped_row_count(rows, i, ctx);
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
                        rows[i].last_height = (ui.cursor().top() - top).max(0.5);
                    }
                    return count;
                }
            }
        }
    }
    let measured = ctx.opts.rich_turn_footer && !rows[i].turn_metrics.is_empty();
    let ends_turn = measured || !rows.get(i + 1).is_some_and(|next| {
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
    if ctx.execution_jump.get() != Some(row.id)
        && row.last_height > 4.0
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
        show_row(ui, row, ctx, measured || (ends_turn && !(last && running)), worked_secs, turn.is_latest);
        if matches!(row.kind, TimelineRowKind::User { .. }) {
            let downstream = &rows[i + 1..];
            let end = downstream.iter().position(|row| matches!(row.kind, TimelineRowKind::User { .. }));
            let turn_rows = &downstream[..end.unwrap_or(downstream.len())];
            let active = end.is_none() && ctx.live;
            let folds = ctx.opts.display == ChatDisplay::CollapseTurns && folded_until(rows, i + 1, ctx.live).is_some();
            let above = ui.cursor().top();
            match execution_timeline::show(ui, ctx.p, &rows[i], turn_rows, active, ctx.opts.tool_icons) {
                execution_timeline::Action::Jump(row) => {
                    remember(&turn_key(rows[i].id), true);
                    ctx.execution_selection.set(Some(row));
                    ctx.execution_jump.set(Some(row));
                    ctx.toggled.set(true);
                }
                execution_timeline::Action::Close => {
                    if ctx.execution_selection.get().is_some_and(|id| turn_rows.iter().any(|row| row.id == id)) {
                        ctx.execution_selection.set(None);
                    }
                    ctx.toggled.set(true);
                }
                execution_timeline::Action::Open => ctx.toggled.set(true),
                execution_timeline::Action::None => {}
            }
            if ui.cursor().top() > above && !folds {
                ui.add_space(gap_below_steps(turn_rows, &ctx.opts));
            }
        }
        rows[i].last_height = (ui.cursor().top() - top).max(0.5);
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
        note: &tool_counts(0, failed, 0),
        summary: "",
        is_path: false,
        diff_stats: (0, 0),
        running: false,
        running_badge: None,
        failed: false,
        interrupted: false,
    };
    if row_header(ui, ctx, &header, open, false, false).clicked() {
        open = !open;
        remember(&key, open);
        ctx.toggled.set(true);
    }
    open
}

/// Formats the live elapsed badge for an in-progress shell tool call card.
pub(crate) fn format_running_tool_badge(elapsed_secs: Option<i64>) -> String {
    match elapsed_secs.filter(|&s| s > 0) {
        Some(secs) => format!("Running · {}", format_duration_secs(secs)),
        None => "Running".to_owned(),
    }
}

/// Running/unfinished/failed counts for a tool group (empty when all done).
fn tool_counts(running: usize, failed: usize, unfinished: usize) -> String {
    let mut parts = Vec::new();
    if running > 0 {
        parts.push(format!("{running} running"));
    }
    if unfinished > 0 {
        parts.push(format!("{unfinished} unfinished"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    parts.join(", ")
}

fn format_working_label(elapsed_secs: Option<i64>, quiet_secs: Option<i64>) -> (String, Option<String>) {
    let base = match elapsed_secs.filter(|&s| s > 0) {
        Some(secs) => format!("Working · {}", format_duration_secs(secs)),
        None => "Working".to_owned(),
    };
    let quiet = quiet_secs
        .filter(|&s| s >= QUIET_WORKING_THRESHOLD_SECS)
        .map(|s| format!("quiet {}", format_duration_secs(s)));
    (base, quiet)
}

fn show_working(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    elapsed_secs: Option<i64>,
    quiet_secs: Option<i64>,
) {
    let p = ctx.p;
    if elapsed_secs.is_some() || quiet_secs.is_some() {
        pane::changes_every_second();
    }
    let (base_label, quiet_tag) = format_working_label(elapsed_secs, quiet_secs);
    let is_quiet = quiet_tag.is_some();
    let row_h = if is_quiet { ui_row(26.0) } else { ui_row(20.0) };
    let size = Vec2::new(ui.available_width(), row_h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let cy = rect.center().y;
    let icon_pos = Pos2::new(rect.left() + ICON_X, cy);
    if is_quiet {
        paint_icon(ui, Icon::TriangleAlert, icon_pos, 15.0, p.status_warning);
    } else {
        paint_spinner(ui.painter(), icon_pos, 5.5, p.dot_running, ctx.anim_time);
    }
    let at = Pos2::new(rect.left() + LABEL_X, cy);
    let font = ui_font(Weight::Regular, 13.0);
    if let Some(ref quiet_text) = quiet_tag {
        let base_rect = paint_cached_text(
            ui.painter(),
            at,
            Align2::LEFT_CENTER,
            format!("{base_label} ·"),
            font,
            p.foreground_muted,
        );
        let quiet_rect = paint_cached_text(
            ui.painter(),
            Pos2::new(base_rect.right(), cy),
            Align2::LEFT_CENTER,
            format!(" {quiet_text}"),
            ui_font(Weight::Medium, 13.0),
            p.status_warning,
        );
        let confirm_id = ui.scope_id().with(("quiet_stop_confirm", ctx.agent_id));
        let mut asking_stop = ui.data(|d| d.get_temp::<bool>(confirm_id)).unwrap_or(false);
        let btn_left = quiet_rect.right() + 10.0;
        if btn_left + 44.0 < rect.right() {
            let btn_area = Rect::from_min_max(
                Pos2::new(btn_left, rect.top()),
                Pos2::new(rect.right(), rect.bottom()),
            );
            let mut btn_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(btn_area)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            if asking_stop {
                if let Some(confirmed) = confirm_removal(&mut btn_ui, p, "Stop") {
                    asking_stop = false;
                    if confirmed {
                        *ctx.action.borrow_mut() = Some(TimelineAction::StopAgent);
                    }
                }
            } else if TextButton::new(ButtonKind::Secondary, "Stop").show(&mut btn_ui, p).clicked() {
                asking_stop = true;
            }
            ui.data_mut(|d| d.insert_temp(confirm_id, asking_stop));
        }
        if let Some(secs) = quiet_secs {
            let tip = format!(
                "No activity for {}. The agent may be waiting for a slow command, or it has stalled.",
                format_duration_secs(secs)
            );
            tooltip(resp, p, &tip, None);
        }
    } else {
        let (base, bright) = (p.foreground_extra_muted, p.foreground);
        paint_shimmer_text(ui.painter(), at, base_label, font, base, bright, ctx.anim_time);
    }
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
        TimelineRowKind::User { text, images, .. } => {
            find::enter_row(Some(row.id));
            show_user_message(ui, row.id, text, images, &row.time, ctx);
            find::enter_row(None);
        }
        TimelineRowKind::Assistant { md, .. } => {
            let top = ui.cursor().left_top();
            let width = ui.available_width();
            find::enter_row(Some(row.id));
            md.render(ui, p, ctx.md_style(), ctx.cwd);
            find::enter_row(None);
            if ctx.opts.quote_actions {
                let body = Rect::from_min_max(top, Pos2::new(top.x + width, ui.cursor().top()));
                let row_quote = AssistantQuote::row_id(ui, ctx.agent_id, row.id);
                AssistantQuote::observe_row(ui, row_quote, body);
                if let Some(selected) = md.active_selection_text(ui) {
                    AssistantQuote::set_markdown_selection(ui, row_quote, selected);
                }
            }
            if with_footer {
                ui.add_space(6.0);
                show_message_footer(ui, ctx, row.id, &md.source, &row.time, worked_secs, latest, &row.turn_metrics);
            }
        }
        TimelineRowKind::Reasoning { md, expanded } => {
            show_reasoning(ui, row.id, md, expanded, ctx);
        }
        TimelineRowKind::ToolCall { .. } => {
            if ctx.execution_selection.get() == Some(row.id) || !hidden_by_steps(&row.kind, ctx.opts.agent_steps) {
                show_tool_call(ui, row, ctx);
            }
        }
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
    if ctx.opts.rich_turn_footer && !row.turn_metrics.is_empty()
        && !matches!(row.kind, TimelineRowKind::Assistant { .. })
    {
        ui.horizontal(|ui| {
            show_metrics_button(ui, ctx, row.id, &row.turn_metrics, latest && !ctx.live);
            ui.label(time_text(ctx.p, &metric_summary(ctx, &row.turn_metrics)));
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AttachedFile {
    name: String,
    path: PathBuf,
    display_path: String,
}

fn is_previewable_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg"
            )
        })
}

fn is_probably_text_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut sample = [0u8; 4096];
    let Ok(n) = file.read(&mut sample) else {
        return false;
    };
    !sample[..n].contains(&0) && std::str::from_utf8(&sample[..n]).is_ok()
}

fn open_attached_file(ctx: &egui::Context, state: &mut AppState, path: PathBuf) {
    if !path.is_file() {
        state.show_toast(format!("File not found: {}", path.display()));
        return;
    }
    if is_previewable_image_path(&path) {
        crate::media::open_image_file(ctx, &path);
        return;
    }
    if is_probably_text_file(&path) {
        crate::markdown::request_file_preview(ctx, path);
        return;
    }
    if let Err(err) = crate::browser::open_external_file(&path) {
        state.show_toast(err);
    }
}

fn resolve_candidate_file(raw: &str, cwd: Option<&str>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    let resolved = if let Some(rest) = trimmed.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME")?).join(rest)
    } else if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else if let Some(base) = cwd.filter(|c| !c.trim().is_empty()) {
        Path::new(base.trim()).join(trimmed)
    } else {
        return None;
    };
    resolved.is_file().then_some(resolved)
}

/// Finds `@path` and quoted `"path"` file attachments in a user message that exist on disk.
fn extract_attached_files(text: &str, cwd: Option<&str>, images: &[UserImage]) -> Vec<AttachedFile> {
    if text.is_empty() || (!text.contains('@') && !text.contains('"')) {
        return Vec::new();
    }
    let mut out: Vec<AttachedFile> = Vec::new();
    let mut seen: Vec<PathBuf> = images
        .iter()
        .filter(|im| !im.path.is_empty())
        .map(|im| PathBuf::from(&im.path))
        .collect();

    let mut try_push = |candidate: &str| {
        let path = resolve_candidate_file(candidate, cwd).or_else(|| {
            let trimmed = candidate.trim_end_matches(|c: char| matches!(c, ',' | ';' | ')' | ']' | '.' | ':'));
            (trimmed != candidate).then(|| resolve_candidate_file(trimmed, cwd)).flatten()
        });
        let Some(path) = path else {
            return;
        };
        if seen.iter().any(|existing| existing == &path) {
            return;
        }
        seen.push(path.clone());
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(candidate)
            .to_owned();
        let display_path = home_relative(&path);
        out.push(AttachedFile { name, path, display_path });
    };

    // 1. `@path` tokens (inserted by drag-and-drop).
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let prev_ok = i == 0
                || text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{'));
            if prev_ok {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() {
                    let ch = text[end..].chars().next().unwrap_or(' ');
                    if ch.is_whitespace() {
                        break;
                    }
                    end += ch.len_utf8();
                }
                if end > start {
                    try_push(&text[start..end]);
                }
                i = end;
                continue;
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }

    // 2. Quoted `"path"` tokens (inserted by `@` file completion).
    let mut chars = text.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut buf = String::new();
        let mut closed = false;
        while let Some((_, c)) = chars.next() {
            if c == '\\'
                && let Some(&(_, next_c)) = chars.peek()
                && (next_c == '"' || next_c == '\\')
            {
                chars.next();
                buf.push(next_c);
                continue;
            }
            if c == '"' {
                closed = true;
                break;
            }
            if c == '\n' || c == '\r' {
                break;
            }
            buf.push(c);
        }
        let _ = idx;
        if closed && !buf.is_empty() && (buf.contains('/') || buf.contains('.')) {
            try_push(&buf);
        }
    }

    out
}

fn cached_attached_files(
    ui: &Ui,
    row_id: u64,
    text: &str,
    cwd: Option<&str>,
    images: &[UserImage],
) -> Vec<AttachedFile> {
    if text.is_empty() || (!text.contains('@') && !text.contains('"')) {
        return Vec::new();
    }
    let key = ui.scope_id().with(("user_attached_files", row_id, text.len(), images.len(), cwd));
    if let Some(cached) = ui.data(|d| d.get_temp::<Vec<AttachedFile>>(key)) {
        return cached;
    }
    let parsed = extract_attached_files(text, cwd, images);
    ui.data_mut(|d| d.insert_temp(key, parsed.clone()));
    parsed
}

/// The widest the bubble of a user message gets in a conversation `column` wide.
fn user_bubble_width(column: f32, percent: u8) -> f32 {
    /// Keeps the text readable where the share of a narrow column is only a few words wide.
    const LEAST: f32 = 320.0;
    (column * f32::from(percent) / 100.0).max(LEAST).min(column)
}

fn show_user_message(
    ui: &mut Ui,
    row_id: u64,
    text: &str,
    images: &[UserImage],
    time: &str,
    ctx: &RowContext<'_>,
) {
    const PAD_X: i8 = 14;
    const PAD_Y: i8 = 10;
    let p = ctx.p;
    let column = ui.available_width();
    let markdown = crate::markdown::may_have_code_markup(text);
    let frame = egui::Frame::new()
        .inner_margin(Margin::symmetric(PAD_X, PAD_Y))
        .corner_radius(CornerRadius {
            nw: 16,
            ne: 5,
            sw: 16,
            se: 16,
        })
        .fill(if markdown { p.surface1 } else { p.surface2 })
        .stroke(Stroke::new(1.0, p.border));
    let margins = frame.total_margin().sum().x;
    let max_text = (user_bubble_width(column, ctx.opts.user_bubble_percent) - margins).max(1.0);
    let style = ctx.md_style();
    let parsed = markdown.then(|| crate::ui::detail_render::cached_markdown_doc(text));
    let mut parsed = parsed
        .as_ref()
        .map(|parsed| parsed.lock().unwrap_or_else(PoisonError::into_inner));
    let text_palette = p.on_card();
    let paragraph = parsed
        .as_mut()
        .and_then(|md| md.single_paragraph_galley(ui, &text_palette, style.font_size, max_text));
    let galley = (!markdown && !text.is_empty()).then(|| {
        let body = Weight::Regular.font_id(ctx.opts.content_font_size);
        wrapped_galley(ui, text, body, p.foreground, max_text)
    });
    let attached_files = cached_attached_files(ui, row_id, text, ctx.cwd, images);
    let file_galleys: Vec<_> = attached_files
        .iter()
        .map(|file| {
            ui.painter().layout_no_wrap(
                file.name.clone(),
                ui_font(Weight::Regular, 12.0),
                p.foreground,
            )
        })
        .collect();
    let files_width = if file_galleys.is_empty() {
        0.0
    } else {
        let mut total = 0.0f32;
        for (idx, g) in file_galleys.iter().enumerate() {
            if idx > 0 {
                total += 6.0;
            }
            total += (g.size().x + 34.0).min(max_text);
        }
        total.min(max_text)
    };
    let images_width = crate::media::user_images_width(ui, images, ctx.remote_images, max_text);
    let text_width = match (&paragraph, &galley) {
        (Some(g), _) | (_, Some(g)) => g.size().x,
        _ if markdown => max_text,
        _ => 0.0,
    };
    let inner_w = text_width.max(images_width).max(files_width).min(max_text);
    let top = ui.cursor().top();
    let right = ui.cursor().left() + column;
    let bubble_left = right - inner_w - margins;
    let mut bubble = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("user_message", row_id))
            .max_rect(Rect::from_min_max(
                Pos2::new(bubble_left, top),
                Pos2::new(right, f32::INFINITY),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    let shown = frame.show(&mut bubble, |ui| {
        ui.set_min_width(inner_w);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut has_above = false;
        if let Some(md) = parsed.as_mut() {
            if let Some(galley) = paragraph {
                md.render_single_paragraph(ui, &text_palette, galley, ctx.cwd);
            } else {
                md.render(ui, &text_palette, style, ctx.cwd);
            }
            has_above = true;
        } else if let Some(galley) = galley {
            let slot = find::slot(ui);
            let label = ui.add(egui::Label::new(Arc::clone(&galley)).selectable(true));
            find::mark(ui, slot, label.rect.min, &galley);
            has_above = true;
        }
        if !images.is_empty() {
            if has_above {
                ui.add_space(8.0);
            }
            let needed = crate::media::show_user_images(ui, p, images, ctx.remote_images, inner_w);
            if !needed.is_empty() {
                ctx.remote_image_requests.borrow_mut().extend(needed);
            }
            has_above = true;
        }
        if !attached_files.is_empty() {
            if has_above {
                ui.add_space(8.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                for (file, label) in attached_files.iter().zip(file_galleys) {
                    let chip_w = (label.size().x + 34.0).min(inner_w);
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(chip_w, 26.0),
                        Sense::click(),
                    );
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let active = resp.hovered() || resp.has_focus();
                    let fill = if active { hover_fill(p) } else { p.surface3 };
                    let stroke = if active {
                        Stroke::new(1.0, p.accent_bright)
                    } else {
                        Stroke::new(1.0, p.border)
                    };
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(8),
                        fill,
                        stroke,
                        StrokeKind::Inside,
                    );
                    let cy = rect.center().y;
                    let icon_at = Pos2::new(rect.left() + 13.0, cy);
                    paint_file_icon(ui, FileIcon::for_name(&file.name), icon_at, 14.0);
                    paint_truncated_text(
                        ui.painter(),
                        rect.left() + 25.0,
                        cy,
                        (rect.width() - 33.0).max(1.0),
                        &file.name,
                        ui_font(Weight::Regular, 12.0),
                        p.foreground,
                    );
                    let tip = format!("{} · Click to view", file.display_path);
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &tip)
                    });
                    if resp.clicked() {
                        *ctx.action.borrow_mut() =
                            Some(TimelineAction::OpenAttachedFile(file.path.clone()));
                    }
                    tooltip(resp, p, &tip, None);
                }
            });
        }
    });
    if let Some(g) = p.glass {
        super::glass::paint_glass_overlay_chrome(bubble.painter(), shown.response.rect, 14.0, g, 0.72);
    }

    let row_h = shown.response.rect.bottom() - top + 4.0 + FOOTER_HEIGHT;
    let (row, _) = ui.allocate_exact_size(Vec2::new(column, row_h), Sense::hover());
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
        if !text.is_empty() {
            quote_button(&mut child, ctx, text);
        }
        child.label(time_text(p, time));
    }
}

fn quote_button(ui: &mut Ui, ctx: &RowContext<'_>, source: &str) {
    if ctx.opts.quote_actions
        && IconButton::new(Icon::Quote, "Quote in the message box")
            .small()
            .show(ui, ctx.p)
            .clicked()
    {
        *ctx.action.borrow_mut() = Some(TimelineAction::Quote(source.to_owned()));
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
    row_id: u64,
    source: &str,
    time: &str,
    worked_secs: Option<i64>,
    latest: bool,
    metrics: &[AgentMetric],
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
    let quote_row = AssistantQuote::row_id(ui, ctx.agent_id, row_id);
    if ctx.opts.quote_actions
        && let (_, Some(text)) = AssistantQuote::show_button(&mut child, p, quote_row, source)
    {
        *ctx.action.borrow_mut() = Some(TimelineAction::Quote(text));
    }
    let measured = ctx.opts.rich_turn_footer && !metrics.is_empty();
    if measured {
        show_metrics_button(&mut child, ctx, row_id, metrics, latest && !ctx.live);
    }
    child.add_space(4.0);

    let mut parts = vec![(None, time.to_owned())];
    if let Some(secs) = worked_secs.filter(|secs| *secs > 0)
        && !(measured && metrics.iter().any(|metric| metric.label.eq_ignore_ascii_case("Elapsed")))
    {
        parts.push((None, format!("Worked for {}", format_duration_secs(secs))));
    }
    if measured {
        parts.extend(summary_metrics(ctx, metrics).filter(|(_, text)| !text.is_empty()));
    }
    let details = ctx.opts.rich_turn_footer && latest && !ctx.live
        && (!measured || metrics.iter().all(|m| m.label.eq_ignore_ascii_case("Model")));
    if details && !measured && let Some(model) = &ctx.model {
        parts.push((ctx.provider.map(Icon::for_provider), model.clone()));
        parts.extend(ctx.thinking.clone().map(|thinking| (None, thinking)));
    }
    let tokens = ctx.usage.map_or(0, |u| u.input_tokens.unwrap_or(0).saturating_add(u.output_tokens.unwrap_or(0)));
    if details && tokens > 0 {
        parts.push((None, format!("{} tokens", format_tokens(tokens))));
    }
    if details && let Some(cost) = ctx.usage.and_then(|u| u.total_cost_usd).filter(|c| *c > 0.0) {
        parts.push((None, format!("{} reported", format_cost(cost))));
    }
    let color = p.foreground_extra_muted;
    // The icons of Windows 2000 have 16 pixels.
    let mark = if p.win2k { 16.0 } else { 12.0 };
    let mut x = child.cursor().left();
    let line = Rect::from_x_y_ranges(x..=row.right(), row.y_range());
    for (i, (icon, text)) in parts.into_iter().enumerate() {
        let font = ui_font(Weight::Regular, 12.0);
        let dot = if i > 0 { 12.0 } else { 0.0 };
        let galley = cached_no_wrap_galley(ui.painter(), &text, font, color);
        let icon_w = if icon.is_some() { mark + 6.0 } else { 0.0 };
        if x + dot + icon_w + galley.size().x > row.right() {
            break;
        }
        if i > 0 {
            ui.painter().circle_filled(Pos2::new(x + 1.0, row.center().y), 1.0, color);
            x += dot - 2.0;
        }
        if let Some(icon) = icon {
            paint_icon(ui, icon, Pos2::new(x + 1.0 + mark / 2.0, row.center().y), mark, color);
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
            tooltip(resp, p, &format!("Latest reported usage · {}", tip.join(", ")), None);
        }
    }
}

fn summary_metrics<'a>(
    ctx: &'a RowContext<'_>,
    metrics: &'a [AgentMetric],
) -> impl Iterator<Item = (Option<Icon>, String)> + 'a {
    ["Elapsed", "Tokens", "Speed", "Cache", "Cost", "Model"]
        .into_iter()
        .filter_map(|label| {
            let metric = metrics.iter().find(|m| m.label.eq_ignore_ascii_case(label))?;
            let value = metric_value(ctx.providers, ctx.provider, metric);
            Some((None, if label == "Cache" { format!("{value} cached") } else { value.into_owned() }))
        })
}

/// What a figure says. The daemon gives models by their id.
fn metric_value<'a>(
    providers: &'a [ProviderSnapshotEntry],
    provider: Option<&str>,
    metric: &'a AgentMetric,
) -> std::borrow::Cow<'a, str> {
    if metric.label.eq_ignore_ascii_case("Model") {
        model_name(providers, provider.unwrap_or_default(), &metric.value)
    } else {
        metric.value.as_str().into()
    }
}

fn metric_summary(ctx: &RowContext<'_>, metrics: &[AgentMetric]) -> String {
    summary_metrics(ctx, metrics).map(|(_, value)| value).collect::<Vec<_>>().join(" · ")
}

fn show_metrics_button(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    row_id: u64,
    metrics: &[AgentMetric],
    show_last_usage: bool,
) {
    let response = IconButton::new(Icon::Gauge, "Turn statistics").small().show(ui, ctx.p);
    egui::Popup::menu(&response).id(ui.make_persistent_id(("turn_metrics", row_id))).show(|ui| {
        ui.set_width(260.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        menu_caption(ui, ctx.p, "Turn statistics");
        show_metric_table(ui, ctx, metrics);
        if show_last_usage && let Some(usage) = ctx.usage {
            let context = match (usage.context_window_used_tokens, usage.context_window_max_tokens) {
                (Some(used), Some(max)) => Some(format!("{} of {} tokens", format_tokens(used), format_tokens(max))),
                (Some(used), None) => Some(format!("{} tokens", format_tokens(used))),
                _ => None,
            };
            if let Some(context) = context {
                show_metric(ui, ctx.p, "Context window", &context, None);
            }
        }
        if !ctx.session_metrics.is_empty() {
            menu_separator(ui, ctx.p);
            menu_caption(ui, ctx.p, "Session totals");
            show_metric_table(ui, ctx, ctx.session_metrics);
        }
    });
}

fn show_metric_table(ui: &mut Ui, ctx: &RowContext<'_>, metrics: &[AgentMetric]) {
    for metric in metrics {
        let tone = match metric.tone.as_deref() {
            Some("ok") => Some(Tone::Success),
            Some("warning") => Some(Tone::Warning),
            Some("danger") => Some(Tone::Danger),
            _ => None,
        };
        let value = metric_value(ctx.providers, ctx.provider, metric);
        show_metric(ui, ctx.p, &metric.label, &value, tone);
    }
}

/// A figure with its name at the left and its value at the right.
fn show_metric(ui: &mut Ui, p: &Palette, name: &str, value: &str, tone: Option<Tone>) {
    let size = Vec2::new(ui.available_width(), ui_row(22.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let rect = rect.shrink2(Vec2::new(8.0, 0.0));
    let cy = rect.center().y;
    let font = ui_font(Weight::Regular, 12.5);
    let name_width =
        paint_truncated_text(ui.painter(), rect.left(), cy, rect.width() * 0.6, name, font, p.foreground_muted);
    let color = tone.map_or(p.foreground, |tone| p.status_text(tone.color(p), p.surface1));
    let room = rect.width() - name_width - 12.0;
    let value = truncated_galley(ui.painter(), value, ui_font(Weight::Medium, 12.5), color, room);
    let at = Pos2::new(rect.right() - value.size().x, row_galley_top(ui.painter(), cy, &value));
    ui.painter().galley(at, value, color);
}

/// Whether a row joins its neighbours in a work card.
fn is_work_card_tool(row: &TimelineRow) -> bool {
    let TimelineRowKind::ToolCall { detail, .. } = &row.kind else {
        return false;
    };
    let kind = detail.as_ref().map_or("", |d| d.kind.as_str());
    !matches!(kind, "sub_agent" | "plan")
}

/// Work-card summary, e.g. "2 reads, 1 edit, 3 commands".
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

/// A run of tool calls as one card: what they did, and the files they edited. Clicking the header
/// opens the calls in the details panel (or inline when the panel is off); clicking a file row
/// expands its diff inline beneath that file.
fn show_work_card(ui: &mut Ui, group: &mut [TimelineRow], ctx: &RowContext<'_>) {
    const FEW_FILES: usize = 4;
    let p = ctx.p;
    let id = group[0].id;
    let row_ids: Vec<u64> = group.iter().map(|row| row.id).collect();
    let (mut running, mut running_shell_badge, mut failed, mut unfinished) = (None, None, 0, 0);
    let mut files: BTreeMap<String, EditedFile> = BTreeMap::new();
    for row in &*group {
        let TimelineRowKind::ToolCall {
            name,
            status,
            summary,
            detail,
            error,
            timing,
            diff_stats,
            ..
        } = &row.kind
        else {
            continue;
        };
        if is_tool_running_status(status) {
            if ctx.live {
                let (target, _) = tool_target(summary, detail.as_ref(), ctx.cwd);
                running = Some(format!("{name}  {target}"));
                if is_shell_tool_call(name, detail.as_ref()) {
                    let started_secs = timing
                        .start_ms
                        .map(|ms| ms.div_euclid(1000))
                        .or(row.ts_secs);
                    let last_output_secs = timing
                        .last_update_ms
                        .map(|ms| ms.div_euclid(1000))
                        .or(started_secs);
                    let elapsed = started_secs
                        .map(|s| ctx.now_secs.saturating_sub(s).max(0));
                    let quiet = last_output_secs
                        .map(|s| ctx.now_secs.saturating_sub(s).max(0))
                        .or(elapsed);
                    let warn = quiet.is_some_and(|s| s >= FOREGROUND_WAIT_WARNING_SECS);
                    running_shell_badge = Some((format_running_tool_badge(elapsed), warn));
                }
            } else {
                unfinished += 1;
            }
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
    let mark_tint = if hovered { p.foreground } else { p.foreground_muted };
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
    if let Some((badge_text, warn)) = &running_shell_badge {
        pane::changes_in(1);
        let tone = if *warn { Tone::Warning } else { Tone::Info };
        let font = ui_font(Weight::Medium, 11.0);
        let text = cached_no_wrap_galley(ui.painter(), badge_text, font, tone.color(p));
        let size = Vec2::new((text.size().x + 12.0).ceil(), ui_row(18.0));
        let badge = Rect::from_min_size(Pos2::new(right - size.x, cy - size.y * 0.5), size);
        ui.painter()
            .rect_filled(badge, CornerRadius::same(5), tone.badge_fill(p));
        let at = Pos2::new(
            badge.center().x - text.size().x * 0.5,
            row_galley_top(ui.painter(), badge.center().y, &text),
        );
        ui.painter().galley(at, text, tone.color(p));
        right = badge.left() - 10.0;
    }
    if unfinished > 0 && running.is_none() {
        let font = ui_font(Weight::Medium, 11.0);
        let text = format!("{unfinished} unfinished");
        let text = cached_no_wrap_galley(ui.painter(), &text, font, p.status_warning);
        let size = Vec2::new((text.size().x + 12.0).ceil(), ui_row(18.0));
        let badge = Rect::from_min_size(Pos2::new(right - size.x, cy - size.y * 0.5), size);
        ui.painter()
            .rect_filled(badge, CornerRadius::same(5), p.dot_warning.gamma_multiply(0.14));
        let at = badge.center() - text.size() * 0.5;
        ui.painter().galley(at, text, p.status_warning);
        right = badge.left() - 10.0;
    }
    let left = row.left() + CARD_PAD + LABEL_X;
    let label = plural(group.len(), "tool call");
    let font = ui_font(Weight::Medium, 13.0);
    let label_w = if running.is_some() {
        let (base, bright) = (p.foreground_muted, p.foreground);
        paint_pulsing_text(ui.painter(), left, cy, right - left, &label, font, base, bright, ctx.anim_time)
    } else {
        paint_truncated_text(ui.painter(), left, cy, right - left, &label, font, p.foreground)
    };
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
            let resp = work_card_row(ui, p, widget.with("files"), &title, listed, |ui, inner, hot| {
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
            let file_key = work_card_file_key(id, path);
            let mut file_open = recall::<bool>(&file_key).unwrap_or(false);
            let mut to_panel = false;
            let resp = work_card_row(ui, p, widget.with(path), &shown, file_open, |ui, inner, hot| {
                let cy = inner.center().y;
                let name = path.rsplit('/').next().unwrap_or(path);
                let slot = Pos2::new(inner.left() + ICON_X, cy);
                if hot || file_open {
                    let chevron = if file_open { Icon::ChevronDown } else { Icon::ChevronRight };
                    paint_icon(ui, chevron, slot, 14.0, p.foreground);
                } else {
                    paint_file_icon(ui, FileIcon::for_name(name), slot, 16.0);
                }
                let mut right = inner.right();
                if file_open && !inline {
                    let button = IconButton::new(Icon::PanelRight, "Open in the details panel").small();
                    let at = Pos2::new(right - 8.0, cy);
                    to_panel = button.show_at(ui, p, at, widget.with((path, "panel"))).clicked();
                    right -= 24.0;
                }
                right -= paint_diff_stats(ui, p, right, cy, file.stats);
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
                let color = if hot || file_open { p.foreground } else { p.foreground_muted };
                paint_truncated_text(ui.painter(), left, cy, right - left, &shown, font, color);
            });
            if resp.clicked() {
                file_open = !file_open;
                remember_flag(&file_key, file_open);
                ctx.toggled.set(true);
            }
            flow::opens(&resp);
            let mut copied_path = false;
            context_menu(&resp, |ui| {
                let mut item = |icon, label: &str| {
                    let row = MenuRow { icon: Some(icon), label, ..Default::default() };
                    menu_row(ui, p, row).clicked()
                };
                if !inline && item(Icon::PanelRight, "Open in the details panel") {
                    to_panel = true;
                } else if item(Icon::Copy, "Copy path") {
                    copied_path = true;
                    *ctx.action.borrow_mut() = Some(TimelineAction::Toast("Copied".to_owned()));
                }
            });
            if copied_path {
                ui.ctx().copy_text(path.clone());
            }
            if to_panel {
                let target = BlockDetailsTarget::EditedFile {
                    agent_id: ctx.agent_id.to_owned(),
                    path: path.clone(),
                    row_ids: file.row_ids.clone(),
                    show_full_file: false,
                };
                *ctx.action.borrow_mut() = Some(TimelineAction::OpenDetails(target));
            }
            if file_open {
                show_work_card_file_diff(ui, group, ctx, id, path, &file.row_ids);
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

fn work_card_file_key(card_id: u64, path: &str) -> String {
    format!("bp/work/file/{card_id:016x}/{path}")
}

fn has_diff(detail: &ToolCallDetail) -> bool {
    detail.unified_diff.as_deref().is_some_and(|d| !d.is_empty())
        || detail.old_string.is_some()
        || detail.new_string.is_some()
}

/// Inline diff expanded directly beneath a single edited file row inside a work card.
fn show_work_card_file_diff(
    ui: &mut Ui,
    group: &[TimelineRow],
    ctx: &RowContext<'_>,
    card_id: u64,
    path: &str,
    row_ids: &[u64],
) {
    let p = ctx.p;
    let style = ctx.detail_style();
    egui::Frame::new()
        .outer_margin(Margin { left: 8, right: 8, top: 2, bottom: 6 })
        .fill(p.surface0)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            scrolling_body(ui, &format!("work_file/{card_id:016x}/{path}"), |ui| {
                let edits = group.iter().filter(|row| row_ids.contains(&row.id));
                for (i, row) in edits.enumerate() {
                    if i > 0 {
                        show_rule(ui, style);
                    }
                    if let TimelineRowKind::ToolCall { detail, error, .. } = &row.kind {
                        match (detail, error) {
                            (Some(detail), None) if has_diff(detail) => show_diff(ui, detail, style),
                            _ => show_tool_detail(ui, detail.as_ref(), error.as_deref(), style),
                        }
                    }
                }
            });
        });
}

/// A row inside a work card. `content` paints between the card's paddings and is told whether the
/// pointer is on the row.
fn work_card_row(
    ui: &mut Ui,
    p: &Palette,
    id: egui::Id,
    name: &str,
    open: bool,
    content: impl FnOnce(&Ui, Rect, bool),
) -> Response {
    let size = Vec2::new(ui.available_width(), ui_row(26.0));
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui
        .interact(row, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = resp.hovered() || resp.has_focus();
    let fill_rect = row.shrink2(Vec2::new(4.0, 0.0));
    paint_hover(ui, p, id, fill_rect, CornerRadius::same(6), hot);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            fill_rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.border_focus),
            StrokeKind::Inside,
        );
    }
    content(ui, row.shrink2(Vec2::new(CARD_PAD, 0.0)), hot);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, ui.is_enabled(), open, name)
    });
    resp
}

/// The parts of a [`row_header`].
pub(super) struct RowHeader<'a> {
    pub(super) icon: Icon,
    pub(super) label: &'a str,
    /// Monospaced text after the label, such as a command or a path.
    pub(super) summary: &'a str,
    /// The summary is a path, which keeps its end when it is too long.
    pub(super) is_path: bool,
    /// Plain text after the label.
    pub(super) note: &'a str,
    pub(super) diff_stats: (usize, usize),
    pub(super) running: bool,
    /// Live right-aligned elapsed badge `(text, warning)` for running shell tool calls.
    pub(super) running_badge: Option<(String, bool)>,
    pub(super) failed: bool,
    pub(super) interrupted: bool,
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

/// Shows `body` under open card header `row` and fills `frame`.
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
pub(super) fn row_header(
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
    paint_row_header(ui, ctx, header, inner, hovered, open, show_tail, true);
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

/// A tool row with nothing to expand.
fn static_row_header(ui: &mut Ui, ctx: &RowContext<'_>, header: &RowHeader<'_>) {
    let size = Vec2::new(ui.available_width(), ui_row(TOOL_ROW_HEIGHT));
    let (slot_rect, _) = ui.allocate_exact_size(size, Sense::hover());
    paint_row_header(ui, ctx, header, slot_rect, false, false, true, false);
}

fn paint_row_header(
    ui: &Ui,
    ctx: &RowContext<'_>,
    header: &RowHeader<'_>,
    rect: Rect,
    hovered: bool,
    open: bool,
    show_tail: bool,
    expandable: bool,
) {
    let p = ctx.p;
    let cy = rect.center().y;
    let quiet = if hovered || open {
        p.foreground
    } else {
        p.foreground_muted
    };
    let slot = Pos2::new(rect.left() + ICON_X, cy);
    if expandable && (hovered || open) {
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        paint_icon(ui, chevron, slot, 16.0, quiet);
    } else {
        paint_call_icon(ui, p, slot, header.icon, (header.running, header.failed), ctx.anim_time);
    }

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
    } else if header.interrupted {
        let at = Pos2::new(right, cy);
        right -= paint_cached_text(
            ui.painter(),
            at,
            Align2::RIGHT_CENTER,
            "Unfinished",
            small,
            p.status_warning,
        )
            .width()
            + 12.0;
    } else if let Some((badge_text, warn)) = &header.running_badge {
        let tone = if *warn { Tone::Warning } else { Tone::Info };
        let font = ui_font(Weight::Medium, 11.0);
        let text = cached_no_wrap_galley(ui.painter(), badge_text, font, tone.color(p));
        let size = Vec2::new((text.size().x + 12.0).ceil(), ui_row(18.0));
        let badge = Rect::from_min_size(Pos2::new(right - size.x, cy - size.y * 0.5), size);
        ui.painter()
            .rect_filled(badge, CornerRadius::same(5), tone.badge_fill(p));
        let at = Pos2::new(
            badge.center().x - text.size().x * 0.5,
            row_galley_top(ui.painter(), badge.center().y, &text),
        );
        ui.painter().galley(at, text, tone.color(p));
        right = badge.left() - 10.0;
    } else {
        right -= paint_diff_stats(ui, p, right, cy, header.diff_stats);
    }
    let left = rect.left() + LABEL_X;
    let font = ui_font(Weight::Medium, 13.0);
    let label_w = if header.running {
        let (base, bright) = (p.foreground_muted, p.foreground);
        paint_pulsing_text(ui.painter(), left, cy, right - left, header.label, font, base, bright, ctx.anim_time)
    } else {
        paint_truncated_text(ui.painter(), left, cy, right - left, header.label, font, quiet)
    };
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
    let (mut running, mut failed, mut unfinished) = (0, 0, 0);
    for row in &*group {
        if let TimelineRowKind::ToolCall { status, error, .. } = &row.kind {
            if is_tool_running_status(status) {
                if ctx.live {
                    running += 1;
                } else {
                    unfinished += 1;
                }
            }
            failed += usize::from(status == "failed" || error.is_some());
        }
    }
    let label = format!("{} tool calls", group.len());
    let header = RowHeader {
        icon: Icon::Wrench,
        label: &label,
        note: &tool_counts(running, failed, unfinished),
        summary: "",
        is_path: false,
        diff_stats: (0, 0),
        running: running > 0,
        running_badge: None,
        failed: false,
        interrupted: false,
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
        running_badge: None,
        failed: false,
        interrupted: false,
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
                .show(ui, |ui| md.render(ui, &ctx.p.on_card(), style, ctx.cwd));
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

/// Single-line tool target and whether it is a path.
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
    // No daemon-supplied icon for these.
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
        "sub_agent" => match crate::subagents::classify_internal_subagent_call(label, detail)
            .map(|call| call.action)
        {
            Some(crate::subagents::InternalSubagentAction::Message) => Icon::MessageSquare,
            Some(crate::subagents::InternalSubagentAction::Wait) => Icon::Clock,
            Some(crate::subagents::InternalSubagentAction::Stop) => Icon::CircleStop,
            _ => Icon::Bot,
        },
        "plan" => Icon::ListChecks,
        _ => {
            if let Some(call) = crate::subagents::classify_internal_subagent_call(label, detail) {
                return match call.action {
                    crate::subagents::InternalSubagentAction::Message => Icon::MessageSquare,
                    crate::subagents::InternalSubagentAction::Wait => Icon::Clock,
                    crate::subagents::InternalSubagentAction::Stop => Icon::CircleStop,
                    _ => Icon::Bot,
                };
            }
            match detail.and_then(|d| d.icon.as_deref()).unwrap_or_default() {
                "square_terminal" => Icon::SquareTerminal,
                "eye" => Icon::Eye,
                "pencil" => Icon::Pencil,
                "search" => Icon::Search,
                "bot" => Icon::Bot,
                "sparkles" => Icon::Sparkles,
                "brain" => Icon::Brain,
                "mic_vocal" => Icon::MicVocal,
                _ => named_tool_icon(label),
            }
        }
    }
}

/// An icon for a tool known only by its name.
fn named_tool_icon(label: &str) -> Icon {
    let label = label.to_lowercase();
    label
        .split(|c: char| !c.is_alphanumeric())
        .find_map(|word| {
            Some(match word {
                "agent" | "agents" | "subagent" | "subagents" | "swarm" | "delegate" => Icon::Bot,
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
        &detail.description,
    ]
    .into_iter()
    .flatten()
    .any(|text| single_line_summary(text, SUMMARY_LENGTH) == summary)
}

/// A provider subagent linked to a tool call, either from the live subagent list or from a child
/// session ID recorded on the call itself.
pub(super) enum LinkedSubagent<'a> {
    Descriptor(&'a ProviderSubagentDescriptor),
    SessionId(&'a str),
}

impl<'a> LinkedSubagent<'a> {
    pub(super) fn id(&self) -> &'a str {
        match self {
            Self::Descriptor(desc) => &desc.id,
            Self::SessionId(id) => id,
        }
    }
}

/// Provider subagents started by `call_id` or referenced by `detail.child_session_id` or internal
/// subagent tool arguments/outputs (e.g. `send_message`, `SendMessage`, `send_input`, `wait_agent`,
/// `close_agent`, `TaskOutput`, `manage_subagents`).
pub(super) fn linked_subagents<'a>(
    provider_subagents: &'a [ProviderSubagentDescriptor],
    call_id: &str,
    name: &str,
    detail: Option<&'a ToolCallDetail>,
) -> Vec<LinkedSubagent<'a>> {
    let is_sub_agent = detail.is_some_and(|d| d.kind == "sub_agent")
        || crate::subagents::classify_internal_subagent_call(name, detail).is_some();
    let child_session_id = detail
        .and_then(|d| d.child_session_id.as_deref())
        .filter(|id| !id.is_empty());
    let referenced_ids = crate::subagents::referenced_subagent_ids(name, detail);
    let referenced_names = crate::subagents::referenced_swarm_names(name, detail);
    let mut found = Vec::new();
    for desc in provider_subagents {
        let matches_session = child_session_id == Some(desc.id.as_str())
            || referenced_ids.iter().any(|id| *id == desc.id);
        let matches_call = !call_id.is_empty()
            && (desc.tool_call_id.as_deref() == Some(call_id)
                || (is_sub_agent && desc.id == call_id));
        let matches_swarm_name = !referenced_names.is_empty()
            && desc.title.as_deref().map(str::trim).is_some_and(|title| {
                referenced_names.iter().any(|wanted| {
                    title.eq_ignore_ascii_case(wanted)
                        || title
                            .strip_prefix(wanted)
                            .and_then(|rest| rest.strip_prefix('-'))
                            .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
                })
            });
        if (matches_session || matches_call || matches_swarm_name)
            && !found.iter().any(|item: &LinkedSubagent<'_>| item.id() == desc.id)
        {
            found.push(LinkedSubagent::Descriptor(desc));
        }
    }
    if let Some(child_id) = child_session_id
        && !found.iter().any(|item| item.id() == child_id)
    {
        found.push(LinkedSubagent::SessionId(child_id));
    }
    found
}

/// Fallback prompt/subtitle taken from a single linked subagent when the tool call has none.
pub(super) fn linked_subagent_description<'a>(
    linked: &'a [LinkedSubagent<'a>],
    detail: Option<&ToolCallDetail>,
) -> Option<&'a str> {
    if detail
        .and_then(|d| d.description.as_deref())
        .is_some_and(|s| !s.trim().is_empty())
    {
        return None;
    }
    match linked {
        [LinkedSubagent::Descriptor(desc)] => desc
            .description
            .as_deref()
            .or(desc.subtitle.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        _ => None,
    }
}

/// Shows buttons to open the provider subagents linked to a tool call. Returns the clicked ID.
pub(super) fn show_linked_subagents(
    ui: &mut Ui,
    p: &Palette,
    anim_time: f64,
    linked: &[LinkedSubagent<'_>],
    row_label: &str,
) -> Option<String> {
    let mut open_id = None;
    egui::Frame::new()
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for item in linked {
                ui.horizontal(|ui| {
                    ui.set_min_height(ui_row(CONTROL_HEIGHT));
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let mut button_label = "Open subagent";
                    if let LinkedSubagent::Descriptor(desc) = item {
                        let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        paint_status_indicator(
                            ui.painter(),
                            dot_rect.center(),
                            desc.agent_status(),
                            p,
                            anim_time,
                        );
                        let title = desc.display_title();
                        let explicit_title = desc
                            .title
                            .as_deref()
                            .map(str::trim)
                            .is_some_and(|t| !t.is_empty());
                        let show_title = linked.len() > 1
                            || desc.is_swarm()
                            || (explicit_title && title != row_label && title != desc.id);
                        if show_title {
                            let label = single_line_summary(title, SUMMARY_LENGTH);
                            ui.label(
                                egui::RichText::new(label)
                                    .font(ui_font(Weight::Medium, 13.0))
                                    .color(p.foreground),
                            );
                        }
                        if desc.is_swarm() {
                            button_label = "Open worker";
                            let meta = match desc.swarm_model() {
                                Some(model) => format!("{} · {}", desc.state_label(), model),
                                None => desc.state_label().to_owned(),
                            };
                            let meta_color = state_color(p, desc.agent_status(), p.surface1);
                            ui.label(
                                egui::RichText::new(meta)
                                    .font(ui_font(Weight::Regular, 12.0))
                                    .color(meta_color),
                            );
                        }
                    }
                    if TextButton::new(ButtonKind::Secondary, button_label)
                        .show(ui, p)
                        .clicked()
                    {
                        open_id = Some(item.id().to_owned());
                    }
                });
            }
        });
    open_id
}

fn show_tool_call(ui: &mut Ui, row: &mut TimelineRow, ctx: &RowContext<'_>) {
    let TimelineRowKind::ToolCall {
        call_id,
        name,
        status,
        summary,
        detail,
        error,
        timing,
        diff_stats,
        expanded,
    } = &mut row.kind
    else {
        return;
    };
    let kind = detail.as_ref().map_or("", |d| d.kind.as_str());
    let is_path = matches!(kind, "read" | "edit" | "write");
    let failed = status == "failed" || error.is_some();
    let linked = linked_subagents(ctx.provider_subagents, call_id, name, detail.as_ref());
    let single_desc = match linked.as_slice() {
        [LinkedSubagent::Descriptor(desc)] => Some(*desc),
        _ => None,
    };
    let extra_description = linked_subagent_description(&linked, detail.as_ref());
    let has_detail =
        has_known_detail(detail.as_ref(), error.as_deref()) || extra_description.is_some();
    let can_open = !linked.is_empty() || has_detail;
    let effective_open = if !can_open {
        false
    } else if failed && ctx.opts.open_failed_calls && recall::<bool>(&open_key(row.id)).is_none() {
        true
    } else {
        *expanded
    };
    let is_internal_subagent = kind == "sub_agent"
        || crate::subagents::classify_internal_subagent_call(name, detail.as_ref()).is_some();
    let effective_label = if is_internal_subagent
        && crate::subagents::is_generic_subagent_label(name)
        && let Some(title) = single_desc
            .and_then(|d| d.title.as_deref())
            .map(str::trim)
            .filter(|t| !t.is_empty() && !crate::subagents::is_generic_subagent_label(t))
    {
        title
    } else {
        name.as_str()
    };
    let repeats = |d: &ToolCallDetail| d.plan().is_some() || detail_repeats(d, summary);
    let repeated = effective_open
        && (detail.as_ref().is_some_and(repeats)
            || (summary.is_empty() && extra_description.is_some()));
    let (summary_text, note) = match kind {
        _ if repeated => (Cow::Borrowed(""), Cow::Borrowed("")),
        "plain_text" | "unknown" | "sub_agent" | "plan" => {
            if !summary.is_empty() {
                let title = ctx.title_of(summary);
                (Cow::Borrowed(""), title.unwrap_or(Cow::Borrowed(summary.as_str())))
            } else if let Some(desc) = extra_description {
                (Cow::Borrowed(""), Cow::Owned(single_line_summary(desc, SUMMARY_LENGTH)))
            } else if linked.len() > 1 {
                (Cow::Borrowed(""), Cow::Owned(plural(linked.len(), "subagent")))
            } else {
                (Cow::Borrowed(""), Cow::Borrowed(""))
            }
        }
        _ => (tool_target(summary, detail.as_ref(), ctx.cwd).0, Cow::Borrowed("")),
    };
    let icon = tool_row_icon(effective_label, detail.as_ref(), ctx.opts.tool_icons);
    let is_running = ctx.live && is_tool_running_status(status);
    let interrupted = !ctx.live && is_tool_running_status(status);
    let running_badge = if is_running && is_shell_tool_call(name, detail.as_ref()) {
        pane::changes_in(1);
        let started_secs = timing
            .start_ms
            .map(|ms| ms.div_euclid(1000))
            .or(row.ts_secs);
        let last_output_secs = timing
            .last_update_ms
            .map(|ms| ms.div_euclid(1000))
            .or(started_secs);
        let elapsed = started_secs.map(|s| ctx.now_secs.saturating_sub(s).max(0));
        let quiet = last_output_secs
            .map(|s| ctx.now_secs.saturating_sub(s).max(0))
            .or(elapsed);
        let warn = quiet.is_some_and(|s| s >= FOREGROUND_WAIT_WARNING_SECS);
        Some((format_running_tool_badge(elapsed), warn))
    } else {
        None
    };
    let header = RowHeader {
        icon,
        label: effective_label,
        note: &note,
        summary: &summary_text,
        is_path,
        diff_stats: *diff_stats,
        running: is_running,
        running_badge,
        failed,
        interrupted,
    };
    if !can_open {
        static_row_header(ui, ctx, &header);
        return;
    }
    let row_id = row.id;
    let mut copy_payload = tool_copy_text(detail.as_ref(), error.as_deref());
    if copy_payload.is_empty()
        && let Some(desc) = extra_description
    {
        copy_payload = desc.to_owned();
    }
    let clicked = expandable_with_menu(
        ui,
        ctx,
        &header,
        effective_open,
        row_id,
        &copy_payload,
        |ui| {
            let style = ctx.detail_style();
            if !linked.is_empty() {
                if let Some(child_id) =
                    show_linked_subagents(ui, ctx.p, ctx.anim_time, &linked, header.label)
                {
                    *ctx.action.borrow_mut() = Some(TimelineAction::OpenProviderSubagent(child_id));
                }
                if has_detail {
                    show_rule(ui, style);
                }
            }
            if has_detail {
                scrolling_body(ui, &format!("tool/{:016x}", row_id), |ui| {
                    show_known_detail(
                        ui,
                        detail.as_ref(),
                        error.as_deref(),
                        extra_description,
                        style,
                    );
                });
            }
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

/// How [`show_tool_detail`] lays out its text.
#[derive(Clone, Copy)]
pub struct DetailStyle<'a> {
    pub p: &'a Palette,
    /// Paths inside it are shown relative to it.
    pub cwd: Option<&'a str>,
    /// Size of the text of a plan or Markdown detail.
    pub font_size: f32,
    pub code_font_size: f32,
    /// Breaks long lines. Otherwise the caller has to scroll sideways.
    pub wrap: bool,
    /// Shows exact unformatted text/JSON instead of formatted JSON/Markdown/fields.
    pub raw: bool,
}

impl DetailStyle<'_> {
    /// Where the fill or rule of a row at `rect` goes: all across the view when lines go on
    /// sideways, since shorter rows would end in the middle of it.
    pub(super) fn band(&self, ui: &Ui, rect: Rect) -> Rect {
        if self.wrap {
            return rect;
        }
        Rect::from_x_y_ranges(ui.clip_rect().x_range(), rect.y_range())
    }
}

pub(super) fn show_markdown(ui: &mut Ui, p: &Palette, text: &str, style: MdStyle, cwd: Option<&str>) {
    let detail_style = DetailStyle {
        p,
        cwd,
        font_size: style.font_size,
        code_font_size: style.code_font_size,
        wrap: true,
        raw: false,
    };
    crate::ui::detail_render::show_markdown_block(ui, text, detail_style);
}

/// Edge-to-edge tool inputs and outputs separated by rules.
pub fn show_tool_detail(
    ui: &mut Ui,
    detail: Option<&ToolCallDetail>,
    error: Option<&str>,
    style: DetailStyle<'_>,
) {
    if !show_known_detail(ui, detail, error, None, style) {
        show_no_details(ui, style.p);
    }
}

fn show_no_details(ui: &mut Ui, p: &Palette) {
    egui::Frame::new()
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| ui.label(muted(p, "No details")));
}

/// Whether [`show_known_detail`] has anything to draw for `detail` and `error`.
pub(super) fn has_known_detail(detail: Option<&ToolCallDetail>, error: Option<&str>) -> bool {
    let non_empty = |text: Option<&str>| text.is_some_and(|s| !s.trim().is_empty());
    if let Some(d) = detail {
        if d.plan().is_some() && error.is_none() {
            return true;
        }
        if non_empty(d.command.as_deref())
            || non_empty(d.file_path.as_deref().or(d.path.as_deref()))
            || non_empty(d.pattern.as_deref().or(d.query.as_deref()))
            || non_empty(d.url.as_deref())
            || non_empty(d.description.as_deref())
            || non_empty(d.input.as_ref().map(|input| input.text.as_str()))
            || d.unified_diff.is_some()
            || d.old_string.is_some()
            || d.new_string.is_some()
            || non_empty(detail_body(d).map(String::as_str))
            || d.exit_code.is_some_and(|code| code != 0)
        {
            return true;
        }
    }
    non_empty(error)
}

/// True for tool kinds whose plain text outputs are code, terminal output, or search listings
/// rather than natural-language Markdown prose.
fn is_code_or_shell_tool(detail: &ToolCallDetail) -> bool {
    matches!(
        detail.kind.as_str(),
        "shell" | "read" | "write" | "edit" | "search" | "git" | "worktree_setup"
    )
}

/// As [`show_tool_detail`]. False when there was nothing to show.
pub(super) fn show_known_detail(
    ui: &mut Ui,
    detail: Option<&ToolCallDetail>,
    error: Option<&str>,
    extra_description: Option<&str>,
    style: DetailStyle<'_>,
) -> bool {
    use crate::ui::detail_render::{
        BlockFormat, classify_block, looks_like_markdown, show_code_well, show_command_well,
        show_formatted_block, show_markdown_block, show_raw_block, show_section_header,
    };

    let p = style.p;
    ui.spacing_mut().item_spacing.y = 0.0;
    if let (Some(plan), None) = (detail.and_then(ToolCallDetail::plan), error) {
        if style.raw {
            show_section_header(ui, p, "Plan", None, false);
            show_raw_block(ui, plan, p.foreground, style, MAX_DETAIL_LINES);
        } else {
            egui::Frame::new()
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| show_markdown_block(ui, plan, style));
        }
        return true;
    }

    let drew = Cell::new(false);
    let start_section = |ui: &mut Ui, label: &str, format: Option<&str>, failed: bool| {
        if drew.replace(true) {
            show_rule(ui, style);
        }
        show_section_header(ui, p, label, format, failed);
    };

    let danger = p.status_text(p.status_danger, p.surface1);
    let has_failure = error.is_some()
        || detail.is_some_and(|d| d.exit_code.is_some_and(|code| code != 0));

    if let Some(d) = detail {
        if let Some(command) = d.command.as_deref().filter(|s| !s.trim().is_empty()) {
            start_section(ui, "Command", None, false);
            if style.raw {
                show_raw_block(ui, &format!("$\u{a0}{command}"), p.foreground, style, MAX_DETAIL_LINES);
            } else {
                show_command_well(ui, command, style, MAX_DETAIL_LINES);
            }
        }
        if let Some(path) = d.file_path.as_deref().or(d.path.as_deref()).filter(|s| !s.trim().is_empty()) {
            let rel = relative_path(path, style.cwd);
            start_section(ui, "Path", None, false);
            if style.raw {
                show_raw_block(ui, rel, p.foreground, style, MAX_DETAIL_LINES);
            } else {
                show_code_well(ui, rel, p.foreground, style, MAX_DETAIL_LINES);
            }
        }
        if let Some(query) = d.pattern.as_deref().or(d.query.as_deref()).filter(|s| !s.trim().is_empty()) {
            start_section(ui, "Query", None, false);
            if style.raw {
                show_raw_block(ui, query, p.foreground, style, MAX_DETAIL_LINES);
            } else {
                show_code_well(ui, query, p.foreground, style, MAX_DETAIL_LINES);
            }
        }
        if let Some(url) = d.url.as_deref().filter(|s| !s.trim().is_empty()) {
            start_section(ui, "URL", None, false);
            if style.raw {
                show_raw_block(ui, url, p.foreground, style, MAX_DETAIL_LINES);
            } else {
                show_code_well(ui, url, p.status_text(p.accent_bright, p.surface2), style, MAX_DETAIL_LINES);
            }
        }
        if let Some(description) = d.description.as_deref().filter(|s| !s.trim().is_empty()) {
            if style.raw {
                start_section(ui, "Description", None, false);
                show_raw_block(ui, description, p.foreground, style, MAX_DETAIL_LINES);
            } else if looks_like_markdown(description) {
                start_section(ui, "Description", Some("Markdown"), false);
                show_formatted_block(ui, description, BlockFormat::Markdown, false, p.foreground, style, MAX_DETAIL_LINES);
            } else {
                start_section(ui, "Description", None, false);
                show_raw_block(ui, description, p.foreground, style, MAX_DETAIL_LINES);
            }
        }
        if let Some(input) = d
            .input
            .as_ref()
            .map(|input| input.text.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            let fmt = classify_block(input, true, true, style.raw, MAX_DETAIL_LINES);
            start_section(ui, "Input", fmt.badge(), false);
            show_formatted_block(ui, input, fmt, true, p.foreground, style, MAX_DETAIL_LINES);
        }
        if d.unified_diff.is_some() || d.old_string.is_some() || d.new_string.is_some() {
            if drew.replace(true) {
                show_rule(ui, style);
            }
            if p.win2k && style.wrap {
                // A sunken field, like the code in the other parts of the card.
                egui::Frame::new()
                    .outer_margin(Margin { left: 12, right: 12, top: 10, bottom: 10 })
                    .fill(p.on_card().surface2)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(1))
                    .show(ui, |ui| show_diff(ui, d, style));
            } else {
                show_diff(ui, d, style);
            }
        }
        if let Some(body) = detail_body(d).filter(|s| !s.trim().is_empty()) {
            let allow_md = !is_code_or_shell_tool(d);
            let fmt = classify_block(body, allow_md, false, style.raw, MAX_DETAIL_LINES);
            start_section(ui, "Output", fmt.badge(), has_failure);
            show_formatted_block(ui, body, fmt, false, p.foreground, style, MAX_DETAIL_LINES);
        }
        if let Some(code) = d.exit_code.filter(|code| *code != 0) {
            start_section(ui, &format!("Exit code {code}"), None, true);
            ui.add_space(4.0);
        }
    }
    if detail
        .and_then(|d| d.description.as_deref())
        .is_none_or(|s| s.trim().is_empty())
        && let Some(description) = extra_description.filter(|s| !s.trim().is_empty())
    {
        if style.raw {
            start_section(ui, "Description", None, false);
            show_raw_block(ui, description, p.foreground, style, MAX_DETAIL_LINES);
        } else if looks_like_markdown(description) {
            start_section(ui, "Description", Some("Markdown"), false);
            show_formatted_block(ui, description, BlockFormat::Markdown, false, p.foreground, style, MAX_DETAIL_LINES);
        } else {
            start_section(ui, "Description", None, false);
            show_raw_block(ui, description, p.foreground, style, MAX_DETAIL_LINES);
        }
    }
    if let Some(error) = error
        .filter(|s| !s.trim().is_empty())
        .filter(|error| !detail.is_some_and(|d| error_repeats(d, error)))
    {
        start_section(ui, "Error", None, true);
        if style.raw {
            show_raw_block(ui, error, danger, style, MAX_DETAIL_LINES);
        } else {
            show_code_well(ui, error, p.status_text(p.status_danger, p.surface2), style, MAX_DETAIL_LINES);
        }
    }
    drew.get()
}

/// What a tool call returned.
fn detail_body(detail: &ToolCallDetail) -> Option<&String> {
    [&detail.output, &detail.content, &detail.result, &detail.text]
        .into_iter()
        .flatten()
        .find(|text| !text.trim().is_empty())
}

/// True if `error` duplicates `detail`'s output or exit code.
fn error_repeats(detail: &ToolCallDetail, error: &str) -> bool {
    let error = error.trim();
    detail_body(detail).is_some_and(|text| text.trim() == error)
        || detail.exit_code.is_some_and(|code| code != 0 && error == format!("Exit code {code}"))
}

/// The lines a tool call removed and added.
pub fn show_diff(ui: &mut Ui, detail: &ToolCallDetail, style: DetailStyle<'_>) {
    ui.add_space(4.0);
    let surface = crate::diff_highlight::active_diff_surface(ui, style.p);
    let mono = FontId::monospace(style.code_font_size);
    let column_width = ui.fonts_mut(|f| f.glyph_width(&mono, '0'));
    let ctx = ui.ctx().clone();
    let hidden = crate::diff_highlight::with_prepared_detail_diff(
        &ctx,
        detail,
        MAX_DETAIL_LINES,
        |prepared| {
            let gutter = if prepared.max_line_number > 0 {
                let digits = prepared.max_line_number.max(1).ilog10() + 1;
                (digits.max(2) as f32 * column_width + 12.0).ceil()
            } else {
                0.0
            };
            for (idx, row) in prepared.rows.iter().enumerate() {
                show_diff_line(
                    ui,
                    row,
                    prepared.spans_for(idx),
                    surface,
                    &mono,
                    gutter,
                    style,
                );
            }
            prepared.hidden
        },
    );
    if hidden > 0 {
        egui::Frame::new()
            .inner_margin(Margin::symmetric(12, 4))
            .show(ui, |ui| {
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

#[inline]
fn format_line_number(mut n: u32, buf: &mut [u8; 10]) -> &str {
    let mut i = buf.len();
    if n == 0 {
        i -= 1;
        buf[i] = b'0';
    } else {
        while n > 0 {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
        }
    }
    // SAFETY: `buf[i..]` contains only ASCII digits.
    unsafe { std::str::from_utf8_unchecked(&buf[i..]) }
}

fn show_diff_line(
    ui: &mut Ui,
    row: &crate::diff_highlight::DetailDiffRow,
    spans: &[crate::highlight::Span],
    surface: Color32,
    mono: &FontId,
    gutter: f32,
    style: DetailStyle<'_>,
) {
    let p = style.p;
    let sign = row.sign;
    let text = row.text.as_str();
    let (fill, sign_color) = match sign {
        '+' => (p.diff_add_bg, p.diff_add_text),
        '-' => (p.diff_del_bg, p.diff_del_text),
        _ => (Color32::TRANSPARENT, Color32::TRANSPARENT),
    };
    let sign_width = diff_sign_width(style.code_font_size);
    let indent = if sign == '@' { 0.0 } else { gutter + sign_width };
    let mut column = ui.available_width();
    let width = if style.wrap {
        (column - 24.0 - indent).floor().max(1.0)
    } else {
        f32::INFINITY
    };
    let first_line = ui.available_rect_before_wrap();
    let first_line = style.band(ui, first_line.with_max_y(first_line.top() + style.code_font_size));
    if ui.is_rect_visible(first_line) {
        fit::lacks(ui.painter(), |width| width(text, mono) + 24.0 + indent - first_line.width());
    }
    let galley = if sign == '@' {
        wrapped_galley(ui, text, mono.clone(), p.foreground_extra_muted, width)
    } else {
        let kind = match sign {
            '+' => crate::diff_cache::DiffLineKind::Add,
            '-' => crate::diff_cache::DiffLineKind::Remove,
            _ => crate::diff_cache::DiffLineKind::Context,
        };
        crate::diff_highlight::cached_diff_galley(
            ui,
            p,
            surface,
            kind,
            text,
            spans,
            row.word_highlight,
            mono,
            width,
        )
    };
    column = column.max(galley.size().x + 24.0 + indent);
    let height = galley.size().y;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(column, height), Sense::hover());
    let band = style.band(ui, rect);
    if !ui.is_rect_visible(band) {
        return;
    }
    ui.painter().rect_filled(band, CornerRadius::ZERO, fill);
    if matches!(sign, '+' | '-') {
        let accent_bar = Rect::from_min_max(
            band.min,
            Pos2::new((band.left() + 2.0).min(band.right()), band.bottom()),
        );
        ui.painter().rect_filled(
            accent_bar,
            CornerRadius::ZERO,
            sign_color.gamma_multiply(0.85),
        );
    }
    if sign != '@'
        && gutter > 0.0
        && let Some(num) = row.new_line.or(row.old_line)
    {
        let mut buf = [0u8; 10];
        let num_text = format_line_number(num, &mut buf);
        let num_galley =
            cached_no_wrap_galley(ui.painter(), num_text, mono.clone(), p.foreground_extra_muted);
        let num_x = rect.left() + 12.0 + gutter - 6.0 - num_galley.size().x;
        ui.painter().galley(
            Pos2::new(num_x, rect.top()),
            num_galley,
            p.foreground_extra_muted,
        );
    }
    if matches!(sign, '+' | '-') {
        let marker = if sign == '-' { "−" } else { "+" };
        let marker = cached_no_wrap_galley(ui.painter(), marker, mono.clone(), sign_color);
        ui.painter()
            .galley(rect.min + Vec2::new(12.0 + gutter, 0.0), marker, sign_color);
    }
    let left = rect.left() + 12.0;
    let text_range = Rangef::new(left, left + indent + galley.size().x);
    label_at(ui, rect.min + Vec2::new(12.0 + indent, 0.0), galley);
    if !style.wrap {
        paint_text_fades(ui, band, text_range, fill);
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

/// Prefix of `rows` before trailing calls awaiting `requests` (shown inside request cards).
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

/// Minimum time on screen before keyboard input can answer a request, to prevent stray keypresses.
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
            let galley = if request.plan().is_some() {
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = (width - 24.0).max(1.0);
                job.append(&title, 0.0, egui::TextFormat::simple(font, p.foreground));
                job.append(
                    " · Waiting for approval",
                    0.0,
                    egui::TextFormat::simple(ui_font(Weight::Regular, 13.0), p.foreground_muted),
                );
                ui.painter().layout_job(job)
            } else {
                wrapped_galley(ui, &title, font, p.foreground, width - 24.0)
            };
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
            } else if let Some(detail) = request.detail.as_ref().filter(|detail| !has_diff(detail))
                && has_known_detail(Some(detail), None)
            {
                // The sections bring a margin of 12 px, which the card has already.
                ui.add_space(4.0);
                let area = ui.available_rect_before_wrap();
                let mut body = ui.new_child(egui::UiBuilder::new().max_rect(area.expand2(Vec2::new(12.0, 0.0))));
                scrolling_body(&mut body, &format!("permission/{}", request.id), |ui| {
                    show_tool_detail(ui, Some(detail), None, ctx.detail_style());
                });
                ui.advance_cursor_after_rect(body.min_rect().intersect(area));
                ui.add_space(-6.0);
            } else if request.detail.as_ref().is_some_and(has_diff) {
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
        return vec![plain(ButtonKind::Primary, "Allow once", "allow"), plain(ButtonKind::Danger, "Deny", "deny")];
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

    #[test]
    fn figures_name_the_model_as_the_message_box_does() {
        let providers: Vec<ProviderSnapshotEntry> = serde_json::from_value(serde_json::json!([{
            "provider": "codex", "status": "ready",
            "models": [{ "provider": "codex", "id": "gpt-9-sol", "label": "GPT-9 Sol" }],
        }]))
        .expect("providers");
        let metric = |label: &str, value: &str| AgentMetric { label: label.into(), value: value.into(), tone: None };
        let told = |metric: &AgentMetric| metric_value(&providers, Some("codex"), metric).into_owned();
        assert_eq!(told(&metric("Model", "gpt-9-sol")), "GPT-9 Sol");
        assert_eq!(told(&metric("Model", "older-model")), "older-model");
        assert_eq!(told(&metric("Tokens", "gpt-9-sol")), "gpt-9-sol");
    }

    #[test]
    fn assistant_quote_uses_the_dragged_text_and_falls_back_to_the_row_source() {
        let ctx = egui::Context::default();
        ctx.add_plugin(AssistantQuoteSelection);
        let palette = Palette::for_theme(crate::theme::ThemeKind::Light);
        let mut time = 0.0;
        let mut frame = |events| {
            time += 0.05;
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut result = (Pos2::ZERO, Pos2::ZERO, Pos2::ZERO, Pos2::ZERO, None);
            ctx.run_ui(input, |ui| {
                for (i, (display, source)) in [
                    ("First selected tail", "First **selected** tail"),
                    ("Second reply", "**Second reply**"),
                ]
                .into_iter()
                .enumerate()
                {
                    let row = AssistantQuote::row_id(ui, "assistant_quote_test", i as u64);
                    let galley = ui.painter().layout_no_wrap(
                        display.to_owned(),
                        egui::TextStyle::Body.resolve(ui.style()),
                        palette.foreground,
                    );
                    let body = ui
                        .add(egui::Label::new(Arc::clone(&galley)).selectable(true))
                        .rect;
                    AssistantQuote::observe_row(ui, row, body);
                    let (button, quote) = AssistantQuote::show_button(ui, &palette, row, source);
                    if i == 0 {
                        let at = |index| {
                            body.min
                                + galley
                                    .pos_from_cursor(egui::text::CCursor::new(index))
                                    .center()
                                    .to_vec2()
                        };
                        result.0 = at("First ".len());
                        result.1 = at("First selected".len());
                        result.2 = button.rect.center();
                    } else {
                        result.3 = button.rect.center();
                    }
                    if quote.is_some() {
                        result.4 = quote;
                    }
                }
            })
            .drop_without_applying_deltas();
            result
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let (start, end, first_quote, second_quote, _) = frame(vec![]);
        frame(vec![egui::Event::PointerMoved(start), button(start, true)]);
        frame(vec![egui::Event::PointerMoved(end)]);
        frame(vec![button(end, false)]);
        frame(vec![
            egui::Event::PointerMoved(first_quote),
            button(first_quote, true),
        ]);
        assert_eq!(
            frame(vec![button(first_quote, false)]).4.as_deref(),
            Some("selected")
        );

        frame(vec![egui::Event::PointerMoved(start), button(start, true)]);
        frame(vec![egui::Event::PointerMoved(end)]);
        frame(vec![button(end, false)]);
        frame(vec![
            egui::Event::PointerMoved(second_quote),
            button(second_quote, true),
        ]);
        assert_eq!(
            frame(vec![button(second_quote, false)]).4.as_deref(),
            Some("**Second reply**")
        );

        frame(vec![egui::Event::PointerMoved(start), button(start, true)]);
        frame(vec![button(start, false)]);
        frame(vec![]);
        frame(vec![
            egui::Event::PointerMoved(first_quote),
            button(first_quote, true),
        ]);
        assert_eq!(
            frame(vec![button(first_quote, false)]).4.as_deref(),
            Some("First **selected** tail")
        );
    }

    #[test]
    fn assistant_quote_uses_cross_block_markdown_selection() {
        let ctx = egui::Context::default();
        ctx.add_plugin(AssistantQuoteSelection);
        let palette = Palette::for_theme(crate::theme::ThemeKind::Light);
        let style = MdStyle {
            font_size: 14.0,
            code_font_size: 13.0,
            muted: false,
        };
        let mut md = CachedMarkdown::from_text("First block alpha.\n\nSecond block beta.\n".into());
        let mut time = 0.0;
        let find_edge = |out: &egui::FullOutput, needle: &str, at_end: bool| -> Option<Pos2> {
            fn in_shape(shape: &Shape, needle: &str, at_end: bool) -> Option<Pos2> {
                match shape {
                    Shape::Text(text) => {
                        let full = text.galley.text();
                        let byte_idx = full.find(needle)?;
                        let target = if at_end { byte_idx + needle.len() } else { byte_idx };
                        let char_idx = full[..target].chars().count();
                        let pos = text
                            .galley
                            .pos_from_cursor(egui::text::CCursor::new(char_idx));
                        Some(text.pos + pos.center().to_vec2())
                    }
                    Shape::Vec(shapes) => shapes.iter().find_map(|s| in_shape(s, needle, at_end)),
                    _ => None,
                }
            }
            out.shapes.iter().find_map(|c| in_shape(&c.shape, needle, at_end))
        };
        let mut frame = |events| {
            time += 0.05;
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 300.0))),
                events,
                ..Default::default()
            };
            let mut quote_btn = Pos2::ZERO;
            let mut quoted = None;
            let mut out = ctx.run_ui(input, |ui| {
                let top = ui.cursor().left_top();
                let width = ui.available_width();
                md.render(ui, &palette, style, None);
                let body = Rect::from_min_max(top, Pos2::new(top.x + width, ui.cursor().top()));
                let row = AssistantQuote::row_id(ui, "md_quote_test", 1);
                AssistantQuote::observe_row(ui, row, body);
                if let Some(selected) = md.active_selection_text(ui) {
                    AssistantQuote::set_markdown_selection(ui, row, selected);
                }
                let (button, text) = AssistantQuote::show_button(ui, &palette, row, &md.source);
                quote_btn = button.rect.center();
                quoted = text;
            });
            out.textures_delta.clear();
            (out, quote_btn, quoted)
        };
        let btn = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let (out, quote_btn, _) = frame(vec![]);
        let start = find_edge(&out, "alpha.", false).expect("alpha");
        let end = find_edge(&out, "Second", true).expect("Second");
        frame(vec![egui::Event::PointerMoved(start), btn(start, true)]);
        frame(vec![egui::Event::PointerMoved(end)]);
        frame(vec![egui::Event::PointerMoved(end), btn(end, false)]);
        frame(vec![egui::Event::PointerMoved(quote_btn), btn(quote_btn, true)]);
        let (_, _, quoted) = frame(vec![egui::Event::PointerMoved(quote_btn), btn(quote_btn, false)]);
        assert_eq!(quoted.as_deref(), Some("alpha.\nSecond"));
    }

    #[test]
    fn recent_agents_show_the_four_latest_in_order() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        for i in 1..=5 {
            let snapshot = crate::protocol::AgentSnapshot {
                id: format!("recent-{i}"),
                title: Some(format!("Task {i}")),
                workspace_id: Some("recent".into()),
                ..Default::default()
            };
            let mut entry = AgentEntry::from_snapshot(snapshot, None);
            entry.updated_secs = Some(i);
            state.agents.insert(entry.snapshot.id.clone(), entry);
        }
        state.rebuild_sorted_agents();
        for theme in [crate::theme::ThemeKind::Light, crate::theme::ThemeKind::PaseoDark] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 320.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                recent_agents(ui, &mut state, &Palette::for_theme(theme), "recent");
            });
            output.textures_delta.clear();
            let titles = output.shapes.iter().filter_map(|shape| match &shape.shape {
                Shape::Text(t) if t.galley.text().starts_with("Task ") => Some(t.galley.text()),
                _ => None,
            });
            assert_eq!(titles.collect::<Vec<_>>(), ["Task 5", "Task 4", "Task 3", "Task 2"]);
        }
    }

    fn action(behavior: &str, variant: Option<&str>) -> PermissionAction {
        PermissionAction {
            behavior: behavior.to_owned(),
            variant: variant.map(ToOwned::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn latest_button_marks_only_replies_that_arrive_while_reading_history() {
        let mut timeline = crate::state::AgentTimeline::new("agent");
        let mut push = |item: serde_json::Value| {
            timeline.push_item(serde_json::from_value(item).expect("item"), "", None);
            timeline.rows.clone()
        };
        let mut latest = LatestReply::default();
        let first = push(json!({"type": "assistant_message", "text": "First", "messageId": "a"}));
        latest.observe(&first, false);
        assert!(!latest.unseen);

        let tool = push(json!({"type": "tool_call", "callId": "c", "name": "Bash", "status": "completed"}));
        latest.observe(&tool, false);
        assert!(!latest.unseen);

        let second = push(json!({"type": "assistant_message", "text": "Second", "messageId": "b"}));
        latest.observe(&second, false);
        assert!(latest.unseen);
        latest.observe(&second, true);
        assert!(!latest.unseen);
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
        let style = DetailStyle { p: &p, cwd: None, font_size: 15.0, code_font_size: 12.0, wrap: false, raw: false };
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

        let style = DetailStyle { p: &p, cwd: None, font_size: 15.0, code_font_size: 12.0, wrap: false, raw: false };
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

    #[test]
    fn show_diff_renders_syntax_colors_and_word_diff_on_html_style_diff() {
        let ctx = egui::Context::default();
        while !crate::highlight::is_ready("html", "<html><style>:root{}</style></html>", &ctx) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0));
        let p = Palette::for_theme(crate::theme::ThemeKind::Light);
        let diff = [
            "diff --git a/docs/index.html b/docs/index.html",
            "--- a/docs/index.html",
            "+++ b/docs/index.html",
            "@@ -1,6 +1,6 @@",
            " <html lang=\"en\">",
            " <style>",
            " :root {",
            "-  --bg: #0d1117;",
            "+  --bg: #0a0d12;",
            " }",
        ]
        .join("\n");
        let detail = ToolCallDetail {
            file_path: Some("docs/index.html".into()),
            unified_diff: Some(diff),
            ..Default::default()
        };
        let style = DetailStyle {
            p: &p,
            cwd: None,
            font_size: 15.0,
            code_font_size: 12.0,
            wrap: false,
            raw: false,
        };
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            show_diff(ui, &detail, style);
        });
        output.textures_delta.clear();

        let find_galley = |needle: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text().contains(needle) => Some(&t.galley),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing text shape for {needle:?}"))
        };

        let ctx_galley = find_galley("<html lang=\"en\">");
        let ctx_colors: std::collections::HashSet<_> =
            ctx_galley.job.sections.iter().map(|s| s.format.color).collect();
        assert!(ctx_colors.len() >= 3, "expected syntax-highlighted HTML context line");

        let rem_galley = find_galley("--bg: #0d1117;");
        let rem_colors: std::collections::HashSet<_> =
            rem_galley.job.sections.iter().map(|s| s.format.color).collect();
        assert!(rem_colors.len() >= 2, "expected syntax-highlighted CSS removed line");
        assert!(
            rem_galley.job.sections.iter().any(|s| s.format.background != Color32::TRANSPARENT),
            "expected inline word-diff background on removed line"
        );

        let add_galley = find_galley("--bg: #0a0d12;");
        let add_colors: std::collections::HashSet<_> =
            add_galley.job.sections.iter().map(|s| s.format.color).collect();
        assert!(add_colors.len() >= 2, "expected syntax-highlighted CSS added line");
        assert!(
            add_galley.job.sections.iter().any(|s| s.format.background != Color32::TRANSPARENT),
            "expected inline word-diff background on added line"
        );
    }

    fn tool_row(kind: &str) -> TimelineRow {
        TimelineRow {
            id: 0,
            time: String::new(),
            ts_secs: None,
            turn_id: None,
            turn_metrics: Vec::new(),
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: String::new(),
                name: String::new(),
                status: "completed".to_owned(),
                summary: String::new(),
                detail: Some(ToolCallDetail { kind: kind.to_owned(), ..Default::default() }),
                error: None,
                timing: Default::default(),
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
    fn a_user_bubble_takes_its_share_of_the_column() {
        assert_eq!(user_bubble_width(1000.0, 60), 600.0);
        assert_eq!(user_bubble_width(2000.0, 60), 1200.0);
        assert_eq!(user_bubble_width(1000.0, 100), 1000.0);
        assert_eq!(user_bubble_width(400.0, 60), 320.0);
        assert_eq!(user_bubble_width(240.0, 60), 240.0);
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
    fn text_below_the_steps_of_a_turn_gets_the_gap_of_a_message() {
        let mut opts = TimelineOpts {
            content_width: ContentWidthPreset::Default,
            user_bubble_percent: 60,
            content_font_size: 15.0,
            code_font_size: 12.0,
            auto_expand_reasoning: false,
            display: ChatDisplay::Full,
            message_gap: 12.0,
            tool_gap: 2.0,
            agent_steps: None,
            tool_icons: true,
            open_failed_calls: false,
            block_details_panel: false,
            rich_turn_footer: false,
            quote_actions: false,
        };
        let error = TimelineRow { kind: TimelineRowKind::Error { message: String::new() }, ..tool_row("read") };
        let rows = [tool_row("read"), error];
        assert_eq!(gap_below_steps(&rows, &opts), 0.0);
        assert_eq!(gap_below_steps(&rows[1..], &opts), 10.0);
        // The call is hidden, so the text is next.
        opts.agent_steps = Some(AgentStepsLevel::Simple);
        assert_eq!(gap_below_steps(&rows, &opts), 10.0);
        assert_eq!(gap_below_steps(&[], &opts), 0.0);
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
            turn_id: None,
            turn_metrics: Vec::new(),
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: call_id.to_owned(),
                name: String::new(),
                status: status.to_owned(),
                summary: String::new(),
                detail: None,
                error: None,
                timing: Default::default(),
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
        use crate::ui::detail_render::first_lines;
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

    #[test]
    fn linked_subagents_match_by_tool_call_id_and_child_session_id() {
        let codex = ProviderSubagentDescriptor {
            id: "thread-1".into(),
            tool_call_id: Some("call-1".into()),
            title: Some("Sub-agent".into()),
            ..Default::default()
        };
        let second = ProviderSubagentDescriptor {
            id: "thread-2".into(),
            tool_call_id: Some("call-1".into()),
            title: Some("Explorer".into()),
            ..Default::default()
        };
        let opencode = ProviderSubagentDescriptor {
            id: "ses-child".into(),
            tool_call_id: Some("call-oc".into()),
            ..Default::default()
        };
        let list = [codex, second, opencode];

        let detail = ToolCallDetail { kind: "sub_agent".into(), ..Default::default() };
        let ids: Vec<_> = linked_subagents(&list, "call-1", "Sub-agent", Some(&detail))
            .into_iter()
            .map(|item| item.id())
            .collect();
        assert_eq!(ids, ["thread-1", "thread-2"]);

        let oc_detail = ToolCallDetail {
            kind: "sub_agent".into(),
            child_session_id: Some("ses-child".into()),
            ..Default::default()
        };
        let ids: Vec<_> = linked_subagents(&list, "call-oc", "Task", Some(&oc_detail))
            .into_iter()
            .map(|item| item.id())
            .collect();
        assert_eq!(ids, ["ses-child"]);

        let fallback_detail = ToolCallDetail {
            kind: "sub_agent".into(),
            child_session_id: Some("ses-unlisted".into()),
            ..Default::default()
        };
        let ids: Vec<_> = linked_subagents(&list, "call-other", "Task", Some(&fallback_detail))
            .into_iter()
            .map(|item| item.id())
            .collect();
        assert_eq!(ids, ["ses-unlisted"]);

        // Follow-up message and control calls link to active descriptors by referenced ID.
        let agy_send = ToolCallDetail {
            kind: "plain_text".into(),
            label: Some("To thread-2".into()),
            ..Default::default()
        };
        let ids: Vec<_> = linked_subagents(&list, "call-msg", "send_message", Some(&agy_send))
            .into_iter()
            .map(|item| item.id())
            .collect();
        assert_eq!(ids, ["thread-2"]);

        let codex_send = ToolCallDetail {
            kind: "unknown".into(),
            input: Some(serde_json::json!({ "thread_id": "thread-1", "message": "Status?" }).into()),
            ..Default::default()
        };
        let ids: Vec<_> = linked_subagents(&list, "call-inp", "send_input", Some(&codex_send))
            .into_iter()
            .map(|item| item.id())
            .collect();
        assert_eq!(ids, ["thread-1"]);
    }

    #[test]
    fn internal_subagent_tool_icons_cover_all_providers() {
        assert_eq!(tool_icon("Agent", None), Icon::Bot);
        assert_eq!(tool_icon("spawn_agent", None), Icon::Bot);
        assert_eq!(tool_icon("invoke_subagent", None), Icon::Bot);
        assert_eq!(tool_icon("subagent", None), Icon::Bot);
        assert_eq!(tool_icon("delegate_to_agent", None), Icon::Bot);
        assert_eq!(tool_icon("run_workflow", None), Icon::Bot);
        assert_eq!(tool_icon("swarm", None), Icon::Bot);
        assert_eq!(tool_icon("SendMessage", None), Icon::MessageSquare);
        assert_eq!(tool_icon("send_input", None), Icon::MessageSquare);
        assert_eq!(tool_icon("send_message", None), Icon::MessageSquare);
        assert_eq!(tool_icon("post_message", None), Icon::MessageSquare);
        assert_eq!(tool_icon("Board post", None), Icon::MessageSquare);
        assert_eq!(tool_icon("Read board", None), Icon::MessageSquare);
        assert_eq!(tool_icon("wait_agent", None), Icon::Clock);
        assert_eq!(tool_icon("close_agent", None), Icon::CircleStop);
        assert_eq!(tool_icon("TaskStop", None), Icon::CircleStop);
    }

    #[test]
    fn sub_agent_detail_renders_description_and_skips_empty_details() {
        let empty = ToolCallDetail {
            kind: "sub_agent".into(),
            sub_agent_type: Some("Sub-agent".into()),
            ..Default::default()
        };
        assert!(!has_known_detail(Some(&empty), None));
        assert!(has_known_detail(Some(&empty), Some("Sub-agent failed")));

        let with_desc = ToolCallDetail {
            kind: "sub_agent".into(),
            sub_agent_type: Some("Sub-agent".into()),
            description: Some("Inspect the tax binaries.".into()),
            ..Default::default()
        };
        assert!(has_known_detail(Some(&with_desc), None));
        assert!(detail_repeats(&with_desc, "Inspect the tax binaries."));

        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0));
        let p = Palette::for_theme(crate::theme::ThemeKind::Light);
        let style = DetailStyle { p: &p, cwd: None, font_size: 14.0, code_font_size: 12.0, wrap: true, raw: false };
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut drew = false;
        let mut output = ctx.run_ui(input, |ui| {
            drew = show_known_detail(ui, Some(&with_desc), None, None, style);
        });
        output.textures_delta.clear();
        assert!(drew);
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"Inspect the tax binaries."), "texts={texts:?}");
    }

    #[test]
    fn sub_agent_row_shows_linked_subagent_and_never_expands_no_details() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 300.0));
        let p = Palette::for_theme(crate::theme::ThemeKind::Light);
        let agents = HashMap::new();
        let opts = TimelineOpts {
            content_width: ContentWidthPreset::Default,
            user_bubble_percent: 60,
            content_font_size: 14.0,
            code_font_size: 12.0,
            auto_expand_reasoning: false,
            display: ChatDisplay::default(),
            message_gap: 12.0,
            tool_gap: 4.0,
            agent_steps: None,
            tool_icons: true,
            open_failed_calls: true,
            block_details_panel: false,
            rich_turn_footer: false,
            quote_actions: false,
        };

        let run = |row: &mut TimelineRow, subagents: &[ProviderSubagentDescriptor]| -> Vec<String> {
            let toggled = Cell::new(false);
            let wanted_top = Cell::new(None);
            let first = Cell::new(None);
            let action = RefCell::new(None);
            let remote_images = HashMap::new();
            let remote_image_requests = RefCell::new(Vec::new());
            let exec_sel = Cell::new(None);
            let exec_jump = Cell::new(None);
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let anchor = Anchor::of(ui, egui::Id::unique("test_anchor"));
                let row_ctx = RowContext {
                    p: &p,
                    agent_id: "parent",
                    agents: &agents,
                    provider_subagents: subagents,
                    cwd: None,
                    providers: &[],
                    provider: Some("codex"),
                    model: None,
                    thinking: None,
                    usage: None,
                    session_metrics: &[],
                    anim_time: 0.0,
                    now_secs: 0,
                    opts,
                    live: false,
                    quiet_secs: None,
                    toggled: &toggled,
                    wanted: None,
                    wanted_top: &wanted_top,
                    first: &first,
                    anchor: &anchor,
                    action: &action,
                    remote_images: &remote_images,
                    remote_image_requests: &remote_image_requests,
                    find_active: false,
                    execution_selection: &exec_sel,
                    execution_jump: &exec_jump,
                };
                show_tool_call(ui, row, &row_ctx);
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };

        // An empty sub_agent row with no linked subagent must never show "No details", even if
        // `expanded` was previously set.
        let mut empty_row = TimelineRow {
            id: 1,
            time: String::new(),
            ts_secs: None,
            turn_id: None,
            turn_metrics: Vec::new(),
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: "orphan-call".into(),
                name: "Sub-agent".into(),
                status: "completed".into(),
                summary: String::new(),
                detail: Some(ToolCallDetail {
                    kind: "sub_agent".into(),
                    sub_agent_type: Some("Sub-agent".into()),
                    ..Default::default()
                }),
                error: None,
                timing: Default::default(),
                diff_stats: (0, 0),
                expanded: true,
            },
        };
        let texts = run(&mut empty_row, &[]);
        assert!(!texts.iter().any(|t| t == "No details"), "texts={texts:?}");

        // A Codex sub_agent row linked via tool_call_id shows "Open subagent" and its description.
        let mut linked_row = TimelineRow {
            id: 2,
            time: String::new(),
            ts_secs: None,
            turn_id: None,
            turn_metrics: Vec::new(),
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: "codex-call-1".into(),
                name: "Sub-agent".into(),
                status: "completed".into(),
                summary: String::new(),
                detail: Some(ToolCallDetail {
                    kind: "sub_agent".into(),
                    sub_agent_type: Some("Sub-agent".into()),
                    ..Default::default()
                }),
                error: None,
                timing: Default::default(),
                diff_stats: (0, 0),
                expanded: true,
            },
        };
        let subagents = [ProviderSubagentDescriptor {
            id: "codex-thread-1".into(),
            parent_agent_id: "parent".into(),
            provider: "codex".into(),
            title: Some("Sub-agent".into()),
            description: Some("Check atlas build metadata".into()),
            status: "completed".into(),
            tool_call_id: Some("codex-call-1".into()),
            ..Default::default()
        }];
        let texts = run(&mut linked_row, &subagents);
        assert!(texts.iter().any(|t| t == "Open subagent"), "texts={texts:?}");
        assert!(
            texts.iter().any(|t| t.contains("Check atlas build metadata")),
            "texts={texts:?}"
        );
        assert!(!texts.iter().any(|t| t == "No details"), "texts={texts:?}");
    }

    #[test]
    fn extract_attached_files_finds_dropped_and_quoted_files_only() {
        let dir = std::env::temp_dir().join(format!(
            "tpui-attached-files-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(dir.join("src"));
        let drop_file = dir.join("report.md");
        let rel_file = dir.join("src/main.rs");
        let img_file = dir.join("shot.png");
        std::fs::write(&drop_file, "# Report").unwrap();
        std::fs::write(&rel_file, "fn main() {}").unwrap();
        std::fs::write(&img_file, [0u8; 4]).unwrap();

        let text = format!(
            "Email user@example.com about @{} and \"src/main.rs\" and @{} and @/nonexistent/file.txt and @{}",
            drop_file.display(),
            drop_file.display(),
            img_file.display(),
        );
        let already_images = vec![UserImage::from_uploaded(crate::protocol::UploadedImage {
            id: "u1".into(),
            file_name: "shot.png".into(),
            mime_type: "image/png".into(),
            size: 4,
            path: img_file.to_string_lossy().into_owned(),
        })];

        let files = extract_attached_files(&text, dir.to_str(), &already_images);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "report.md");
        assert_eq!(files[0].path, drop_file);
        assert_eq!(files[1].name, "main.rs");
        assert_eq!(files[1].path, rel_file);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clicking_work_card_file_toggles_only_that_files_inline_diff() {
        let card_id = 0x574f_524b_4341_5244;
        let alpha_path = "src/alpha.rs";
        let beta_path = "src/beta.rs";
        let alpha_key = work_card_file_key(card_id, alpha_path);
        let beta_key = work_card_file_key(card_id, beta_path);
        forget(&alpha_key);
        forget(&beta_key);

        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 600.0));
        let p = Palette::for_theme(crate::theme::ThemeKind::Light);
        let agents = HashMap::new();
        let opts = TimelineOpts {
            content_width: ContentWidthPreset::Default,
            user_bubble_percent: 60,
            content_font_size: 14.0,
            code_font_size: 12.0,
            auto_expand_reasoning: false,
            display: ChatDisplay::default(),
            message_gap: 12.0,
            tool_gap: 4.0,
            agent_steps: Some(AgentStepsLevel::Standard),
            tool_icons: true,
            open_failed_calls: true,
            block_details_panel: true,
            rich_turn_footer: false,
            quote_actions: false,
        };

        let make_edit = |id: u64, path: &str, old: &str, new: &str| TimelineRow {
            id,
            time: String::new(),
            ts_secs: None,
            turn_id: None,
            turn_metrics: Vec::new(),
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: format!("call-{id}"),
                name: "Edit".into(),
                status: "completed".into(),
                summary: path.into(),
                detail: Some(ToolCallDetail {
                    kind: "edit".into(),
                    file_path: Some(path.into()),
                    old_string: Some(old.into()),
                    new_string: Some(new.into()),
                    ..Default::default()
                }),
                error: None,
                timing: Default::default(),
                diff_stats: (1, 1),
                expanded: false,
            },
        };
        let mut group = vec![
            make_edit(card_id, alpha_path, "alpha_old\n", "alpha_new\n"),
            make_edit(card_id + 1, beta_path, "beta_old\n", "beta_new\n"),
            TimelineRow {
                id: card_id + 2,
                time: String::new(),
                ts_secs: None,
                turn_id: None,
                turn_metrics: Vec::new(),
                last_height: 0.0,
                kind: TimelineRowKind::ToolCall {
                    call_id: "call-cmd".into(),
                    name: "Bash".into(),
                    status: "completed".into(),
                    summary: "cargo test".into(),
                    detail: Some(ToolCallDetail {
                        kind: "shell".into(),
                        command: Some("cargo test".into()),
                        ..Default::default()
                    }),
                    error: None,
                    timing: Default::default(),
                    diff_stats: (0, 0),
                    expanded: false,
                },
            },
        ];

        struct FrameOut {
            texts: Vec<(String, Pos2)>,
            toggled: bool,
            opened_panel: bool,
        }

        let run_frame = |group: &mut [TimelineRow], events: Vec<egui::Event>| -> FrameOut {
            let toggled = Cell::new(false);
            let wanted_top = Cell::new(None);
            let first = Cell::new(None);
            let action = RefCell::new(None);
            let remote_images = HashMap::new();
            let remote_image_requests = RefCell::new(Vec::new());
            let exec_sel = Cell::new(None);
            let exec_jump = Cell::new(None);
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let anchor = Anchor::of(ui, egui::Id::unique("work_card_test_anchor"));
                let row_ctx = RowContext {
                    p: &p,
                    agent_id: "agent-1",
                    agents: &agents,
                    provider_subagents: &[],
                    cwd: None,
                    providers: &[],
                    provider: None,
                    model: None,
                    thinking: None,
                    usage: None,
                    session_metrics: &[],
                    anim_time: 0.0,
                    now_secs: 0,
                    opts,
                    live: false,
                    quiet_secs: None,
                    toggled: &toggled,
                    wanted: None,
                    wanted_top: &wanted_top,
                    first: &first,
                    anchor: &anchor,
                    action: &action,
                    remote_images: &remote_images,
                    remote_image_requests: &remote_image_requests,
                    find_active: false,
                    execution_selection: &exec_sel,
                    execution_jump: &exec_jump,
                };
                show_work_card(ui, group, &row_ctx);
            });
            out.textures_delta.clear();
            let texts = out
                .shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                    _ => None,
                })
                .collect();
            let opened_panel = matches!(
                action.into_inner(),
                Some(TimelineAction::OpenDetails(_))
            );
            FrameOut { texts, toggled: toggled.get(), opened_panel }
        };

        let click_at = |group: &mut [TimelineRow], pos: Pos2| -> FrameOut {
            let _ = run_frame(
                group,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            run_frame(
                group,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
        };

        let find_y = |frame: &FrameOut, needle: &str| -> Option<f32> {
            frame.texts.iter().find(|(t, _)| t.contains(needle)).map(|(_, pos)| pos.y)
        };

        // Initial render: both files are listed, neither diff is expanded.
        let initial = run_frame(&mut group, Vec::new());
        assert!(!initial.opened_panel);
        let alpha_pos = initial
            .texts
            .iter()
            .find(|(t, _)| t.contains(alpha_path))
            .map(|(_, pos)| *pos + Vec2::new(10.0, 6.0))
            .expect("alpha file row should be rendered");
        assert!(find_y(&initial, "alpha_new").is_none());
        assert!(find_y(&initial, "beta_new").is_none());

        // Clicking alpha expands ONLY alpha's diff inline between alpha and beta, without opening
        // the side panel.
        let after_expand = click_at(&mut group, alpha_pos);
        assert!(after_expand.toggled);
        assert!(!after_expand.opened_panel);
        assert_eq!(recall::<bool>(&alpha_key), Some(true));
        assert_eq!(recall::<bool>(&beta_key), None);

        let expanded_view = run_frame(&mut group, Vec::new());
        let alpha_y = find_y(&expanded_view, alpha_path).expect("alpha row");
        let diff_y = find_y(&expanded_view, "alpha_new").expect("alpha inline diff");
        let beta_y = find_y(&expanded_view, beta_path).expect("beta row");
        assert!(
            alpha_y < diff_y && diff_y < beta_y,
            "expected inline diff between alpha ({alpha_y}) and beta ({beta_y}), got {diff_y}"
        );
        assert!(
            find_y(&expanded_view, "beta_new").is_none(),
            "sibling file diff must remain collapsed"
        );

        // Clicking alpha again collapses its inline diff without opening the side panel.
        let after_collapse = click_at(&mut group, alpha_pos);
        assert!(after_collapse.toggled);
        assert!(!after_collapse.opened_panel);
        assert_eq!(recall::<bool>(&alpha_key), None);

        let collapsed_view = run_frame(&mut group, Vec::new());
        assert!(find_y(&collapsed_view, "alpha_new").is_none());
        assert!(find_y(&collapsed_view, "beta_new").is_none());

        forget(&alpha_key);
        forget(&beta_key);
    }

    #[test]
    fn format_working_label_flags_quiet_working_agent_after_threshold() {
        assert_eq!(
            format_working_label(Some(120), Some(QUIET_WORKING_THRESHOLD_SECS - 1)),
            ("Working · 2m".to_owned(), None),
        );
        assert_eq!(
            format_working_label(Some(720), Some(QUIET_WORKING_THRESHOLD_SECS)),
            ("Working · 12m".to_owned(), Some("quiet 3m".to_owned())),
        );
        assert_eq!(
            format_working_label(None, Some(300)),
            ("Working".to_owned(), Some("quiet 5m".to_owned())),
        );
    }

    #[test]
    fn tool_counts_distinguishes_live_running_from_unfinished_stale_tools() {
        assert_eq!(tool_counts(0, 0, 0), "");
        assert_eq!(tool_counts(2, 0, 0), "2 running");
        assert_eq!(tool_counts(0, 0, 2), "2 unfinished");
        assert_eq!(tool_counts(0, 1, 2), "2 unfinished, 1 failed");
    }

    #[test]
    fn idle_work_card_shows_unfinished_badge_instead_of_running_spinner() {
        let ctx = egui::Context::default();
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let agents: HashMap<String, AgentEntry> = HashMap::new();
        let remote_images: HashMap<String, RemoteImageState> = HashMap::new();
        let opts = TimelineOpts {
            content_width: ContentWidthPreset::Default,
            user_bubble_percent: 60,
            content_font_size: 14.0,
            code_font_size: 12.0,
            auto_expand_reasoning: false,
            display: ChatDisplay::default(),
            message_gap: 12.0,
            tool_gap: 4.0,
            agent_steps: Some(AgentStepsLevel::Standard),
            tool_icons: true,
            open_failed_calls: true,
            block_details_panel: false,
            rich_turn_footer: false,
            quote_actions: false,
        };

        let mut group = vec![TimelineRow {
            id: 901,
            time: "12:00".into(),
            ts_secs: None,
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: "stale-running-1".into(),
                name: "shell".into(),
                status: "running".into(),
                summary: "cargo test".into(),
                detail: None,
                error: None,
                timing: Default::default(),
                diff_stats: (0, 0),
                expanded: false,
            },
            turn_id: None,
            turn_metrics: Vec::new(),
        }];

        let render_texts = |group: &mut [TimelineRow], live: bool| -> Vec<String> {
            let toggled = Cell::new(false);
            let wanted_top = Cell::new(None);
            let first = Cell::new(None);
            let action = RefCell::new(None);
            let remote_image_requests = RefCell::new(Vec::new());
            let exec_sel = Cell::new(None);
            let exec_jump = Cell::new(None);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 240.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let anchor = Anchor::of(ui, egui::Id::unique(("stale_card_test", live)));
                let row_ctx = RowContext {
                    p: &p,
                    agent_id: "agent-stale",
                    agents: &agents,
                    provider_subagents: &[],
                    cwd: None,
                    providers: &[],
                    provider: None,
                    model: None,
                    thinking: None,
                    usage: None,
                    session_metrics: &[],
                    anim_time: 0.0,
                    now_secs: 0,
                    opts,
                    live,
                    quiet_secs: None,
                    toggled: &toggled,
                    wanted: None,
                    wanted_top: &wanted_top,
                    first: &first,
                    anchor: &anchor,
                    action: &action,
                    remote_images: &remote_images,
                    remote_image_requests: &remote_image_requests,
                    find_active: false,
                    execution_selection: &exec_sel,
                    execution_jump: &exec_jump,
                };
                show_work_card(ui, group, &row_ctx);
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };

        let idle_texts = render_texts(&mut group, false);
        assert!(
            idle_texts.iter().any(|t| t.contains("1 unfinished")),
            "idle work card must mark stale running tool unfinished, got: {idle_texts:?}"
        );
        assert!(
            !idle_texts.iter().any(|t| t.contains("shell  cargo test")),
            "idle work card must not render live running tool subtitle, got: {idle_texts:?}"
        );

        let live_texts = render_texts(&mut group, true);
        assert!(
            live_texts.iter().any(|t| t.contains("shell  cargo test")),
            "live work card should render active running tool subtitle, got: {live_texts:?}"
        );
        assert!(
            !live_texts.iter().any(|t| t.contains("unfinished")),
            "live work card must not mark active tool unfinished, got: {live_texts:?}"
        );
    }

    #[test]
    fn running_shell_tool_card_displays_live_elapsed_badge_and_hides_when_completed() {
        assert_eq!(format_running_tool_badge(None), "Running");
        assert_eq!(format_running_tool_badge(Some(0)), "Running");
        assert_eq!(format_running_tool_badge(Some(42)), "Running · 42s");
        assert_eq!(format_running_tool_badge(Some(125)), "Running · 2m 5s");

        let ctx = egui::Context::default();
        let p = crate::theme::Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let opts = TimelineOpts {
            content_width: ContentWidthPreset::default(),
            user_bubble_percent: 82,
            content_font_size: 14.0,
            code_font_size: 13.0,
            auto_expand_reasoning: false,
            display: ChatDisplay::Full,
            message_gap: 16.0,
            tool_gap: 4.0,
            agent_steps: Some(AgentStepsLevel::Detailed),
            tool_icons: true,
            open_failed_calls: false,
            block_details_panel: false,
            rich_turn_footer: false,
            quote_actions: false,
        };
        let agents = HashMap::new();
        let remote_images = HashMap::new();

        let render_row = |row: &mut TimelineRow, live: bool, now_secs: i64| -> Vec<(String, Option<Color32>)> {
            let toggled = Cell::new(false);
            let wanted_top = Cell::new(None);
            let first = Cell::new(None);
            let action = RefCell::new(None);
            let remote_image_requests = RefCell::new(Vec::new());
            let exec_sel = Cell::new(None);
            let exec_jump = Cell::new(None);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 200.0))),
                    ..Default::default()
                },
                |ui| {
                    let anchor = Anchor::of(ui, egui::Id::unique(("shell_badge_test", live, now_secs)));
                    let row_ctx = RowContext {
                        p: &p,
                        agent_id: "agent-shell",
                        agents: &agents,
                        provider_subagents: &[],
                        cwd: Some("/repo"),
                        providers: &[],
                        provider: None,
                        model: None,
                        thinking: None,
                        usage: None,
                        session_metrics: &[],
                        anim_time: 0.0,
                        now_secs,
                        opts,
                        live,
                        quiet_secs: None,
                        toggled: &toggled,
                        wanted: None,
                        wanted_top: &wanted_top,
                        first: &first,
                        anchor: &anchor,
                        action: &action,
                        remote_images: &remote_images,
                        remote_image_requests: &remote_image_requests,
                        find_active: false,
                        execution_selection: &exec_sel,
                        execution_jump: &exec_jump,
                    };
                    show_tool_call(ui, row, &row_ctx);
                },
            );
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        text.galley.job.sections.first().map(|s| s.format.color),
                    )),
                    _ => None,
                })
                .collect()
        };

        let mut row = TimelineRow {
            id: 42,
            time: "10:00".into(),
            ts_secs: Some(1_000),
            last_height: 0.0,
            kind: TimelineRowKind::ToolCall {
                call_id: "sh-1".into(),
                name: "Shell".into(),
                status: "running".into(),
                summary: "cargo test --locked".into(),
                detail: Some(ToolCallDetail {
                    kind: "shell".into(),
                    command: Some("cargo test --locked".into()),
                    ..Default::default()
                }),
                error: None,
                timing: crate::state::ToolTiming {
                    start_ms: Some(1_000_000),
                    last_update_ms: Some(1_000_000),
                    finish_ms: None,
                },
                diff_stats: (0, 0),
                expanded: false,
            },
            turn_id: None,
            turn_metrics: Vec::new(),
        };

        // 18s live -> Running · 18s in Tone::Info color.
        let at_18s = render_row(&mut row, true, 1_018);
        assert!(
            at_18s.iter().any(|(t, c)| t == "Running · 18s" && *c == Some(Tone::Info.color(&p))),
            "expected info-tinted Running · 18s badge, got {at_18s:?}"
        );

        // 42s live -> Running · 42s in Tone::Warning color.
        let at_42s = render_row(&mut row, true, 1_042);
        assert!(
            at_42s.iter().any(|(t, c)| t == "Running · 42s" && *c == Some(Tone::Warning.color(&p))),
            "expected warning-tinted Running · 42s badge, got {at_42s:?}"
        );

        // Not live -> shows Unfinished, not Running badge.
        let idle = render_row(&mut row, false, 1_042);
        assert!(idle.iter().any(|(t, _)| t == "Unfinished"));
        assert!(!idle.iter().any(|(t, _)| t.starts_with("Running")));

        // Completed -> no Running badge.
        if let TimelineRowKind::ToolCall { status, .. } = &mut row.kind {
            *status = "completed".into();
        }
        let completed = render_row(&mut row, true, 1_045);
        assert!(!completed.iter().any(|(t, _)| t.starts_with("Running")));
    }

    #[test]
    fn pending_timeline_jump_consumes_request_and_expands_running_tool_row() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.agents.get_mut("agent-0").unwrap().snapshot.status = "running".into();
        let mut tl = crate::state::AgentTimeline::new("agent-0");
        tl.loaded = true;
        tl.push_item(
            crate::protocol::TimelineItem::ToolCall {
                call_id: "jump-sh-1".into(),
                name: "Bash".into(),
                mcp: None,
                status: "running".into(),
                error: None,
                detail: Some(ToolCallDetail {
                    kind: "shell".into(),
                    command: Some("cargo test --locked".into()),
                    ..Default::default()
                }),
                metadata: None,
            },
            "2026-12-30T10:00:00Z",
            Some(1),
        );
        let row_id = tl.rows[0].id;
        state.timelines.insert("agent-0".into(), tl);
        state.pending_timeline_jump = Some(("agent-0".into(), row_id));

        let opts = TimelineOpts {
            content_width: ContentWidthPreset::default(),
            user_bubble_percent: 82,
            content_font_size: 14.0,
            code_font_size: 13.0,
            auto_expand_reasoning: false,
            display: ChatDisplay::Full,
            message_gap: 16.0,
            tool_gap: 4.0,
            agent_steps: Some(AgentStepsLevel::Detailed),
            tool_icons: true,
            open_failed_calls: false,
            block_details_panel: false,
            rich_turn_footer: false,
            quote_actions: false,
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0))),
                ..Default::default()
            },
            |ui| {
                show_timeline_for(ui, &mut state, opts, "agent-0".into(), None, true);
            },
        );
        out.textures_delta.clear();
        assert!(
            state.pending_timeline_jump.is_none(),
            "show_timeline_for must consume pending_timeline_jump"
        );
        assert!(matches!(
            state.timelines["agent-0"].rows[0].kind,
            TimelineRowKind::ToolCall { expanded: true, .. }
        ));
    }
}
