mod accounts;
pub mod add_project;
pub mod agent_data;
pub mod agent_graph;
mod arena;
pub mod better_paseo;
pub mod browser;
#[cfg(tpui_ghostty)]
mod cell_lines;
pub mod command_center;
pub mod completions;
pub mod daemon_settings;
pub mod composer;
pub mod composer_light;
pub mod cua;
pub mod curtain;
pub(crate) mod detail_render;
pub mod disk;
pub mod explorer;
mod execution_timeline;
pub mod find;
mod fit;
pub mod frame_stats;
pub mod fs_stats;
pub mod glass;
pub mod help;
pub mod home;
pub(crate) mod link_card;
pub(crate) mod link_menu;
pub mod manager_dictation;
mod mode_rates;
pub mod new_workspace;
pub mod overview;
pub mod ping;
mod plugin_settings;
pub mod plugins;
#[cfg(target_os = "ios")]
mod phone;
mod skills;
pub mod processes;
pub mod question;
pub mod pull_request;
pub mod queue;
pub mod schedules;
pub mod scratch;
pub mod session_import;
pub mod settings;
mod shader;
pub(crate) mod setup;
pub mod sidebar;
pub mod split;
pub mod spydr;
pub mod bug_reports;
pub mod statistics;
mod storage;
pub mod stale;
pub mod stroll;
pub mod subagents;
pub mod sweep;
pub mod switcher;
pub mod suggestions;
pub mod tab_drag;
pub mod tabs;
mod terminal;
pub(crate) mod quick_terminal;
pub mod workspace_map;
mod workspace_picker;
mod workspace_tab;
pub mod timeline;
pub mod titlebar;
pub mod turn_rail;
pub mod units;
pub mod vibe;
pub mod voice_settings;
pub mod widgets;
pub mod yolo;
pub mod win2k_window;
pub mod winxp_window;

use crate::client::UiCommand;
use crate::display::single_line_summary;
use crate::icons::Icon;
use crate::keybindings::{ChordMatch, KeyStroke, ShortcutAction, is_function_key, is_modifier_key};
use crate::media;
use crate::mermaid;
use crate::flow;
use crate::motion::{self, PageAt};
use crate::pane::{self, Pane};
use crate::sidebar_tree::SidebarRowKind;
use crate::state::{ActiveView, AppState, CommandScope, ConnectionState};
use crate::theme::{self, Palette, ui_font, ui_mono, ui_px, ui_row};
use crate::win2k::{self, Edge};
use crate::winxp;
use crate::ui::settings::ConnectionTone;
use crate::ui::sidebar::{BAR_HEIGHT, ICON_COLUMN_X, bar_center};
use crate::ui::timeline::TimelineOpts;
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, IconButton, ScrollKey, TextButton, Tone, confirm_dialog, muted, notice, paint_icon, pulse_phase, segmented_control,
    tooltip,
};
use egui::{
    Align2, Color32, CornerRadius, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use fastframe_fonts::Weight;
use std::time::{Duration, Instant};

/// Space between the content card and the window's edge.
const CARD_MARGIN: f32 = 8.0;
const CARD_RADIUS: f32 = 12.0;

/// Default OS window title and brand fallback when no workspace or view is active.
pub const APP_TITLE: &str = "TurboPaseo";

/// Maximum character count for the agent prefix in the OS window title.
const MAX_WINDOW_TITLE_AGENT_CHARS: usize = 48;

/// Human-readable label for a non-conversation view.
pub(crate) fn view_label(state: &AppState) -> Option<&str> {
    match state.active_view {
        ActiveView::Conversation => None,
        ActiveView::NewWorkspace => Some(if state.starts_agent_in().is_some() {
            "New agent"
        } else {
            "New workspace"
        }),
        ActiveView::Terminal => Some("Terminal"),
        ActiveView::Browser => Some("Browser"),
        ActiveView::AotPlugin => state
            .selected_aot_screen
            .as_ref()
            .map(|(plugin, _)| state.plugin_name(plugin)),
        ActiveView::Settings => Some("Settings"),
        view => command_center::Page::ordered()
            .find(|page| page.view() == view)
            .map(|page| page.label()),
    }
}

/// Resolves the active workspace from `selected_workspace_id`, falling back to
/// `selected_agent_id`'s workspace (by `workspace_id` or matching directory).
pub(crate) fn active_workspace(state: &AppState) -> Option<&crate::protocol::WorkspaceDescriptor> {
    if let Some(ws) = state
        .selected_workspace_id
        .as_deref()
        .and_then(|id| state.workspaces.get(id))
    {
        return Some(ws);
    }
    let agent = state
        .selected_agent_id
        .as_deref()
        .and_then(|id| state.agents.get(id))?;
    if let Some(ws) = agent
        .snapshot
        .workspace_id
        .as_deref()
        .and_then(|id| state.workspaces.get(id))
    {
        return Some(ws);
    }
    let cwd = agent.snapshot.cwd.trim_end_matches(['/', '\\']);
    if !cwd.is_empty() {
        return state.workspaces.values().find(|ws| {
            let dir = ws.directory().trim_end_matches(['/', '\\']);
            !dir.is_empty() && dir == cwd
        });
    }
    None
}

/// Canonical project name for `ws`, preferring the `projects` registry when present.
pub(crate) fn workspace_project_name<'a>(
    state: &'a AppState,
    ws: &'a crate::protocol::WorkspaceDescriptor,
) -> &'a str {
    ws.project_id
        .as_deref()
        .and_then(|pid| state.projects.get(pid))
        .map_or_else(|| ws.effective_project_name(), |project| project.effective_name())
}

/// Resolves the cached `(uri, bytes)` project icon for `ws` using the same lookup as sidebar rows.
pub(crate) fn workspace_project_icon<'a>(
    state: &'a AppState,
    ws: &crate::protocol::WorkspaceDescriptor,
) -> Option<&'a (String, std::sync::Arc<[u8]>)> {
    ws.project_id
        .as_deref()
        .and_then(|pid| state.project_icon_for_project_id(pid))
        .or_else(|| state.project_icon_for_cwd(ws.directory()))
        .or_else(|| {
            ws.project_root_path
                .as_deref()
                .and_then(|root| state.project_icon_for_cwd(root))
        })
}

fn push_truncated_chars(out: &mut String, text: &str, max_chars: usize) {
    let mut chars = text.chars();
    for _ in 0..max_chars {
        let Some(ch) = chars.next() else {
            return;
        };
        out.push(ch);
    }
    if chars.next().is_some() {
        if let Some((idx, _)) = out.char_indices().next_back() {
            out.truncate(idx);
        }
        out.push('…');
    }
}

fn write_workspace_short_label(
    state: &AppState,
    ws: &crate::protocol::WorkspaceDescriptor,
    out: &mut String,
) {
    let project = workspace_project_name(state, ws).trim();
    let ws_name = ws.sidebar_name(state.config.workspace_names).trim();
    let branch = ws.branch.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let slug = ws.worktree_slug.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if ws.is_worktree() {
        let wt_name = if !ws_name.is_empty() && !ws_name.eq_ignore_ascii_case(project) {
            ws_name
        } else {
            branch.or(slug).unwrap_or(ws_name)
        };
        if !project.is_empty() && !wt_name.is_empty() && !wt_name.eq_ignore_ascii_case(project) {
            out.push_str(project);
            out.push('/');
            out.push_str(wt_name);
        } else if !wt_name.is_empty() {
            out.push_str(wt_name);
        } else {
            out.push_str(project);
        }
    } else if crate::protocol::is_main_name(ws_name) {
        if !project.is_empty() {
            out.push_str(project);
            if let Some(b) = ws.telling_branch() {
                out.push('/');
                out.push_str(b);
            }
        } else {
            out.push_str(ws_name);
        }
    } else if !project.is_empty() && !ws_name.is_empty() && !ws_name.eq_ignore_ascii_case(project) {
        out.push_str(project);
        out.push('/');
        out.push_str(ws_name);
    } else if !ws_name.is_empty() {
        out.push_str(ws_name);
    } else {
        out.push_str(project);
    }
}

/// Formats the current OS window title into `out` without intermediate allocations on hot frames.
pub fn write_window_title(state: &AppState, out: &mut String) {
    if state.vibe.active {
        out.push_str("Vibe mode - ");
        out.push_str(APP_TITLE);
        return;
    }
    if state.setup.is_some() {
        out.push_str("Setup - ");
        out.push_str(APP_TITLE);
        return;
    }
    let start_len = out.len();
    match state.active_view {
        ActiveView::Conversation => {
            let ws = active_workspace(state);
            let agent = state
                .selected_agent_id
                .as_deref()
                .and_then(|id| state.agents.get(id));
            let agent_title = agent
                .map(|a| a.snapshot.display_title().trim())
                .filter(|s| !s.is_empty());
            let ws_matches_agent = |title: &str| {
                if let Some(ws) = ws {
                    title.eq_ignore_ascii_case(ws.display_name().trim())
                        || title.eq_ignore_ascii_case(ws.sidebar_name(state.config.workspace_names).trim())
                        || title.eq_ignore_ascii_case(workspace_project_name(state, ws).trim())
                } else if let Some(a) = agent {
                    let project = a.project_label.trim();
                    !project.is_empty() && title.eq_ignore_ascii_case(project)
                } else {
                    false
                }
            };
            let fallback_project = if ws.is_none() {
                agent
                    .filter(|a| a.project.is_some() || !a.snapshot.cwd.trim().is_empty())
                    .and_then(|a| {
                        let label = a.project_label.trim();
                        if !label.is_empty() {
                            Some(label)
                        } else {
                            a.snapshot
                                .cwd
                                .trim_end_matches(['/', '\\'])
                                .rsplit(['/', '\\'])
                                .find(|s| !s.is_empty())
                        }
                    })
            } else {
                None
            };
            let has_ws_part = ws.is_some() || fallback_project.is_some();
            if let Some(title) = agent_title
                && (!has_ws_part || !ws_matches_agent(title))
            {
                push_truncated_chars(out, title, MAX_WINDOW_TITLE_AGENT_CHARS);
                if has_ws_part {
                    out.push_str(" · ");
                }
            }
            if let Some(ws) = ws {
                write_workspace_short_label(state, ws, out);
            } else if let Some(project) = fallback_project {
                out.push_str(project);
            }
        }
        ActiveView::Terminal | ActiveView::Browser => {
            if let Some(label) = view_label(state) {
                out.push_str(label);
            }
            if let Some(ws) = active_workspace(state) {
                out.push_str(" · ");
                write_workspace_short_label(state, ws, out);
            }
        }
        ActiveView::NewWorkspace => {
            if let Some(label) = view_label(state) {
                out.push_str(label);
            }
            if state.starts_agent_in().is_some()
                && let Some(ws) = active_workspace(state)
            {
                out.push_str(" · ");
                write_workspace_short_label(state, ws, out);
            }
        }
        _ => {
            if let Some(label) = view_label(state)
                && !label.is_empty()
            {
                out.push_str(label);
            }
        }
    }
    if out.len() > start_len {
        out.push_str(" - ");
    }
    out.push_str(APP_TITLE);
}

/// Computes the current OS window title.
pub fn window_title(state: &AppState) -> String {
    let mut out = String::with_capacity(64);
    write_window_title(state, &mut out);
    out
}

/// Sends `ViewportCommand::Title` only when the computed window title changes.
pub fn sync_window_title(ctx: &egui::Context, state: &mut AppState) {
    let mut buf = std::mem::take(&mut state.window_title_buf);
    buf.clear();
    write_window_title(state, &mut buf);
    if buf != state.last_window_title {
        state.last_window_title.clear();
        state.last_window_title.push_str(&buf);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(state.last_window_title.clone()));
    }
    state.window_title_buf = buf;
}

/// Counts a press and release as a click however long they are apart. With egui's limit of 0.8 s, a
/// slow frame between the two loses the click.
pub fn accept_slow_clicks(ctx: &egui::Context) {
    ctx.options_mut(|options| options.input_options.max_click_duration = f64::INFINITY);
}

pub fn render_app(ui: &mut Ui, state: &mut AppState) {
    let frame_start = Instant::now();
    link_card::set_local(crate::local_diff::is_local_daemon(&state.daemon_url));
    let ctx = ui.ctx().clone();
    crate::browser::set_link_open_target(&ctx, state.config.link_open_target);
    let phone = cfg!(target_os = "ios");
    theme::set_ui_font_size(state.config.ui_font_size);
    let win2k = state.palette.win2k;
    let winxp = state.palette.winxp;
    if !win2k && win2k::is_active() {
        win2k::undress(&ctx);
        win2k_window::hide();
    }
    if !winxp && winxp::is_active() {
        win2k::undress(&ctx);
        winxp_window::hide();
    }
    win2k::set_active(win2k);
    winxp::set_active(winxp);
    glass::set_active(state.palette.glass.is_some());
    if titlebar::sync(&ctx, state) {
        state.changes.everything();
    }
    let is_classic = state.palette.has_classic_font();
    if state.mono_font.follow(&ctx, &state.config.mono_font, &state.text_rendering, is_classic) {
        state.changes.everything();
        ctx.request_repaint();
    }

    if motion::set_calm(state.config.zen_mode) {
        theme::apply_calm(&ctx);
        state.changes.everything();
    }

    // 1. Read input snapshot in one lock and apply smooth scroll physics on init, active motion, or wheel input.
    let input_snap = crate::render_cache::snapshot_input(&ctx);
    if !state.scrolling.initialized() || state.scrolling.is_active() || input_snap.has_wheel {
        state.scrolling.apply(&ctx);
    }
    state.frame_now_secs = jiff::Timestamp::now().as_second();
    state.expire_yolo_mode(state.frame_now_secs);
    if let Some(until) = state.yolo_until {
        let left = u64::try_from(until - state.frame_now_secs).unwrap_or_default();
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(left));
    }
    if let Some(wait) = state.expire_timed_out_control_requests(std::time::Instant::now()) {
        ui.ctx().request_repaint_after(wait);
    }
    state.tick_animations(input_snap.now_time);
    motion::tick(input_snap.now_time, state.config.animates_interface() && !win2k);
    ping::begin_frame(&ctx, input_snap.now_time);

    // 2. Drain pre-parsed daemon events (tighter budget on input frames so typing/scroll/clicks win)
    let mut had_events = if input_snap.has_user_input {
        state.drain_daemon_events_budgeted(&ctx, Duration::from_micros(250), 4)
    } else {
        state.drain_daemon_events(&ctx)
    };
    if std::mem::take(&mut state.changed_while_hidden) {
        had_events = true;
        state.changes.everything();
    }
    state.sync_manager(&ctx);
    crate::arena::tick(state, &ctx);
    crate::spydr::tick(state, &ctx);
    crate::bug_reports::tick(state, &ctx);
    state.watch_import(&ctx);
    state.poll_browser_events(&ctx);
    state.report_presence(ctx.input(|i| i.focused), input_snap.has_user_input);
    let pending_procs = state.processes.has_pending() || state.fs_stats.has_pending();
    handle_space_hold(&ctx, state, input_snap.now_time);

    if state.vibe.tick_audio(input_snap.now_time) {
        state.changes.pane(Pane::Sidebar);
    }
    if state.vibe.is_fading_audio() {
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    // 2a. Vibe Mode has the window to itself, and moves in every frame.
    if state.vibe.active {
        arena::release(&ctx);
        let _frame_guard = widgets::begin_frame_guard(&ctx);
        state.apply_next_look(&ctx);
        let p = state.palette;
        if win2k {
            vibe::render_vibe_mode(&mut win2k_window::show(ui, state), state);
        } else if winxp {
            vibe::render_vibe_mode(&mut winxp_window::show(ui, state), state);
        } else if titlebar::is_active(state) {
            vibe::render_vibe_mode(&mut titlebar::show(ui, state), state);
        } else {
            vibe::render_vibe_mode(ui, state);
        }
        show_yolo_confirm_modal(&ctx, state);
        show_detach_confirm_modal(&ctx, state);
        media::show_lightbox_if_open(&ctx, &p);
        mermaid::show_fullscreen_if_open(&ctx, &p);
        // Below the controls and the YOLO badge.
        let toast_anchor = ctx.content_rect().center_top() + Vec2::new(0.0, vibe::HUD_HEIGHT + ui_row(40.0));
        manager_dictation::show(&ctx, state);
        manager_dictation::show_rename_dialog(&ctx, state);
        show_toast(&ctx, state, toast_anchor);
        ping::paint_overlay(&ctx, &state.palette);
        if win2k || winxp {
            win2k::dress(&ctx);
        }
        vibe::paint_overlay(&ctx, state, input_snap.now_time);
        let first_pass = ctx.current_pass_index() == 0;
        if !ctx.will_discard() {
            sync_window_title(&ctx, state);
        }
        state.frame_stats.record_pass(frame_start.elapsed(), first_pass);
        return;
    }

    if state.vibe.minimized {
        vibe::tick_minimized(&ctx, state, input_snap.now_time);
    }

    // 2b. Poll regular voice dictation when active (no-op when idle).
    if state.dictation.is_active() {
        state.poll_dictation(&ctx);
    }

    if let Some(mut wizard) = state.setup.take() {
        let _frame_guard = widgets::begin_frame_guard(&ctx);
        state.apply_next_look(&ctx);
        let mut client;
        let ui = if win2k {
            client = win2k_window::show(ui, state);
            &mut client
        } else if winxp {
            client = winxp_window::show(ui, state);
            &mut client
        } else if titlebar::is_active(state) {
            if let Some(g) = state.palette.glass {
                let window = ui.ctx().viewport_rect();
                let shape = glass::shell_backdrop_shape(&ctx, window, g, input_snap.pointer_pos, motion::is_on());
                ui.painter().add(shape);
            }
            client = titlebar::show(ui, state);
            &mut client
        } else {
            ui
        };
        if !wizard.show(ui, state) {
            state.setup = Some(wizard);
            accounts::show_account_dialog(&ctx, state);
        }
        show_toast(&ctx, state, ctx.content_rect().center_bottom() - Vec2::new(0.0, 24.0));
        if win2k || winxp {
            win2k::dress(&ctx);
        }
        if !ctx.will_discard() {
            sync_window_title(&ctx, state);
        }
        return;
    }

    if state.show_left_sidebar
        && (phone || !state.focus_mode)
        && matches!(state.connection, crate::state::ConnectionState::Connected(_))
    {
        ctx.request_repaint_after(Duration::from_secs(1));
    }


    // 2c. Fast retained pre-tessellated replay when state, layout, and hover target are unchanged.
    if !phone
        && !pending_procs
        && !state.config.experimental_aot_plugins
        && state.theme != theme::ThemeKind::Auto
        && let Some(has_any_running) =
            crate::render_cache::try_replay(ui, state, input_snap, had_events)
    {
        state.frame_stats.record_pass(frame_start.elapsed(), true);
        if has_any_running {
            motion::next_frame(&ctx);
        }
        return;
    }

    #[cfg(target_os = "linux")]
    if let Some(update) = state.processes.io_throttler.poll() {
        if let Some(message) = update {
            state.show_toast(message);
        }
        state.processes.revision += 1;
        had_events = true;
        state.changes.everything();
    }
    if let Some(message) = state.processes.poll_cpu_limit() {
        state.show_toast(message);
        had_events = true;
        state.changes.everything();
    }

    // Frames with new input defer process and plugin polling, so that it does not delay typing,
    // navigation or scrolling.
    let defer_bg = input_snap.has_user_input || state.scrolling.is_active();
    if matches!(state.active_view, ActiveView::Processes | ActiveView::Cleanup)
        || (!phone && state.explorer_shows_processes())
        || state.fs_stats.is_active()
        || state.processes.controls_io()
        || (!defer_bg
            && (state.config.show_cpu_use || state.processes.is_active() || state.shows_disk_tab())
            && ctx.cumulative_pass_nr() > 0)
    {
        if state.poll_processes(&ctx) {
            had_events = true;
            state.changes.everything();
        }
    }
    state.poll_worktrees(&ctx);
    if !defer_bg {
        state.poll_statistics(&ctx, true);
    }
    if state.config.experimental_aot_plugins
        && (!defer_bg || state.active_view == ActiveView::AotPlugin)
    {
        state.poll_aot_plugins(&ctx, had_events);
    }
    if !defer_bg && state.theme == theme::ThemeKind::Auto {
        state.sync_theme(&ctx);
    }
    if state.show_left_sidebar && state.config.use_better_paseo_sidebar_tasks_card() {
        state.ensure_archived_agents_listed(&ctx);
    }

    flow::begin_pass(ctx.input(|i| i.smooth_scroll_delta().y != 0.0));
    motion::begin_pass();
    widgets::take_animated();
    let _frame_guard = widgets::begin_frame_guard(&ctx);
    let (ppp_bits, atlas_bits) = widgets::frame_render_metrics(&ctx);
    let ctx_uid = widgets::frame_ctx_uid();
    let mut panes = std::mem::take(&mut state.panes);
    let changes = std::mem::take(&mut state.changes);
    panes.begin(&ctx, state, changes);
    state.panes = panes;
    let replay_active =
        crate::render_cache::is_replay_enabled() || crate::render_cache::is_recording();
    let (eligible, frame_key) = if replay_active {
        let eligible = !phone
            && crate::render_cache::check_cache_eligibility(&ctx, state, input_snap, had_events);
        let frame_key = crate::render_cache::compute_frame_key(
            ctx_uid,
            input_snap.screen_rect,
            ppp_bits,
            atlas_bits,
            state,
        );
        crate::render_cache::prepare_full_frame(&ctx, state, input_snap);
        if eligible && crate::render_cache::should_record_next(state, frame_key) {
            crate::render_cache::begin_recording();
        }
        (eligible, frame_key)
    } else {
        (false, 0)
    };

    // 3. Clipboard shortcuts (image + text paste), active tab drag, and global keyboard shortcuts
    tab_drag::begin_frame(&ctx, state);
    state.sync_terminal_tabs();
    quick_terminal::handle_shortcut(&ctx, state);
    handle_clipboard_events(&ctx, state);
    handle_shortcuts(&ctx, state);
    navigate_frame(&ctx, state);

    let shown = (
        state.active_view,
        state.selected_workspace_id.clone(),
        state.selected_agent_id.clone(),
    );

    // 4. 3-region horizontal shell: Left Sidebar | Center Workspace | Right Explorer
    let trace_frame0 = crate::startup_perf::is_enabled() && ctx.cumulative_pass_nr() == 0;
    if trace_frame0 {
        crate::startup_perf::mark("ui_before_sidebar");
    }
    let ground = ui.painter().add(egui::Shape::Noop);
    if !win2k
        && !winxp
        && let Some(g) = state.palette.glass
    {
        let window = ui.ctx().viewport_rect();
        let shape = glass::shell_backdrop_shape(&ctx, window, g, input_snap.pointer_pos, motion::is_on());
        ui.painter().set(ground, shape);
    }
    let mut client;
    let ui = if win2k {
        winxp_window::hide();
        client = win2k_window::show(ui, state);
        &mut client
    } else if winxp {
        win2k_window::hide();
        client = winxp_window::show(ui, state);
        &mut client
    } else if titlebar::is_active(state) {
        win2k_window::hide();
        winxp_window::hide();
        client = titlebar::show(ui, state);
        &mut client
    } else {
        win2k_window::hide();
        winxp_window::hide();
        ui
    };
    let sidebar_open = !phone && state.show_left_sidebar && !state.focus_mode;
    if !state.command_center.open && (!state.show_left_sidebar || (!phone && state.focus_mode)) {
        state.restore_theme_preview(&ctx);
    }
    let tabs_on_left = !phone && !sidebar_open && !state.focus_mode && state.config.tabs_on_left;
    let explorer_open = !phone && state.show_right_explorer && !state.focus_mode;
    let sidebar_from = motion::mark(ui);
    if sidebar_open {
        let mut tree = std::mem::take(&mut state.sidebar_tree);
        sidebar::show_left_sidebar(ui, state, &mut tree);
        state.sidebar_tree = tree;
    } else if tabs_on_left {
        tabs::show_left_tabs(ui, state);
    }
    if trace_frame0 {
        crate::startup_perf::mark("ui_after_sidebar");
    }
    let explorer_from = motion::mark(ui);
    if explorer_open {
        explorer::show_right_explorer(ui, state);
    } else {
        state.sync_board(false);
        state.sync_cua(false);
    }
    let explorer_to = motion::mark(ui);

    let p = state.palette;
    let center = egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(if p.glass.is_some() { Color32::TRANSPARENT } else { p.surface_sidebar }))
        .show(ui, |ui| {
            if (win2k || winxp) && !phone {
                return show_sheet(ui, state, &p, tabs_on_left);
            }
            let spacing = ui.spacing().item_spacing;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let rail_from = motion::mark(ui);
            let tabs_from = if phone {
                #[cfg(target_os = "ios")]
                phone::show(ui, state, &p);
                if state.show_left_sidebar {
                    let mut tree = std::mem::take(&mut state.sidebar_tree);
                    sidebar::show_sidebar(ui, state, &mut tree, true);
                    state.sidebar_tree = tree;
                    return ui.max_rect().center_top() + Vec2::new(0.0, 48.0);
                }
                rail_from
            } else {
                show_tab_rail(ui, state, &p, tabs_on_left)
            };
            let rail_to = motion::mark(ui);
            ui.spacing_mut().item_spacing = spacing;
            if trace_frame0 {
                crate::startup_perf::mark("ui_after_tab_rail");
            }
            let mut card = ui.available_rect_before_wrap();
            card.max -= Vec2::splat(CARD_MARGIN);
            if !sidebar_open && !tabs_on_left {
                card.min.x += CARD_MARGIN;
            }
            // Where the card is on its way after a panel at its side opened or closed.
            let panels = u64::from(sidebar_open || tabs_on_left) | u64::from(explorer_open) << 1;
            let shown = motion::settle(egui::Id::unique("paseo_card"), panels, card);
            let window = ui.ctx().viewport_rect();
            let mut painter = ui.painter().clone();
            if shown != card {
                painter.set_clip_rect(window);
            }
            if let Some(g) = p.glass {
                glass::paint_frosted_card_bg(&painter, shown, CARD_RADIUS, &p, g);
            } else {
                painter.rect_filled(shown, CARD_RADIUS, p.surface0);
            }
            let page_from = motion::mark(ui);
            let mut page = card;
            // The message boxes and the graph leave room for the frame counter themselves.
            let leaves_room = matches!(
                state.active_view,
                ActiveView::Conversation | ActiveView::NewWorkspace | ActiveView::AgentGraph
            );
            if !leaves_room {
                page.max.y -= frame_stats::strip(state);
            }
            let mut content = ui.new_child(
                egui::UiBuilder::new().max_rect(page).ui_stack_info(widgets::painted_fill(p.surface0)),
            );
            // The border is see-through, so what scrolls stays inside it.
            content.set_clip_rect(page.intersect(card.shrink(1.0)).intersect(ui.clip_rect()));
            let toast_anchor = show_active_view(&mut content, state, &p, card);
            if trace_frame0 {
                crate::startup_perf::mark("ui_after_active_view");
            }
            if shown != card {
                // Anchor panels/tabs to card edge, page to center.
                if p.glass.is_none() {
                // The panels and tabs stay with the edge of the card that they are next to, and the
                // page with its middle.
                    painter.set(ground, egui::Shape::rect_filled(window, 0.0, p.surface_sidebar));
                }
                let left = across(shown.left() - card.left());
                let right = across(shown.right() - card.right());
                let middle = across(shown.center().x - card.center().x);
                motion::shift(ui, page_from, middle, shown.shrink(1.0));
                motion::shift_range(ui, sidebar_from, explorer_from, left, window);
                motion::shift_range(ui, explorer_from, explorer_to, right, window);
                motion::shift_range(ui, rail_from, tabs_from, right, window);
                motion::shift_range(ui, tabs_from, rail_to, left, window);
            }
            if let Some(g) = p.glass {
                glass::paint_card_edge(
                    &painter,
                    window,
                    shown,
                    CARD_RADIUS,
                    g,
                    input_snap.pointer_pos,
                    motion::is_on(),
                );
            } else {
                paint_card_edge(&painter, shown, p.surface_sidebar, p.border);
            }
            quick_terminal::show(ui.ctx(), state, card, shown);
            toast_anchor
        });
    let toast_anchor = center.inner;

    // 5. Overlays: Command Center (Ctrl+K), Add Project, YOLO Warning, Image/Mermaid Lightbox, Drag-and-Drop Zone, Toast, Bottom-Right FPS HUD
    stroll::show(&ctx, state);
    explorer::show_diff_popup(&ctx, state);
    command_center::show_command_center(&ctx, state);
    switcher::show(&ctx, state);
    add_project::show_add_project(&ctx, state);
    show_yolo_confirm_modal(&ctx, state);
    show_detach_confirm_modal(&ctx, state);
    show_loss_question(&ctx, state);
    accounts::show_account_dialog(&ctx, state);
    let is_covered = state.loss_question.is_some()
        || state.account_dialog.is_some()
        || state.yolo_confirm_open
        || state.detach_confirm_agent.is_some()
        || state.command_center.open
        || state.daemon_control.has_modal()
        || browser::is_dialog_open(state);
    bug_reports::show_question(&ctx, state, is_covered);
    bug_reports::show_stop_question(&ctx, state, is_covered);
    show_remove_host_confirm_modal(&ctx, state);
    show_lan_pairing_incoming(&ctx, state);
    crate::markdown::show_file_preview(
        &ctx,
        &p,
        crate::markdown::MdStyle {
            font_size: state.config.ui_font_size,
            code_font_size: state.config.code_font_size,
            muted: false,
        },
    );
    media::show_lightbox_if_open(&ctx, &p);
    mermaid::show_fullscreen_if_open(&ctx, &p);
    handle_file_drag_drop(&ctx, state);
    tab_drag::finish_frame(&ctx, state);
    if let Some(notice) = media::take_notice(&ctx) {
        state.show_toast(notice);
    }
    if let Some(notice) = crate::browser::take_pending_toast(&ctx) {
        state.show_toast(notice);
    }
    if settings::take_open_links_settings(&ctx) {
        state.open_view(ActiveView::Settings);
    }
    let toast_anchor = if media::is_lightbox_open(&ctx) || mermaid::is_fullscreen_open(&ctx) {
        ctx.content_rect().center_bottom() - Vec2::new(0.0, 24.0)
    } else {
        timeline::above_jump_button(&ctx, toast_anchor)
    };
    manager_dictation::show(&ctx, state);
    manager_dictation::show_rename_dialog(&ctx, state);
    show_toast(&ctx, state, toast_anchor);
    show_chord_indicator(&ctx, state, toast_anchor);
    ping::paint_overlay(&ctx, &state.palette);
    if motion::is_moving() {
        crate::render_cache::mark_dynamic_animation();
    }

    // A click that changed the view or active workspace came after parts of this frame were drawn for the old one.
    if shown
        != (
            state.active_view,
            state.selected_workspace_id.clone(),
            state.selected_agent_id.clone(),
        )
    {
        state.changes.pane(Pane::Sidebar);
        ctx.request_discard("the view changed");
    }
    state.panes.end(&ctx);

    if win2k || winxp {
        win2k::dress(&ctx);
    }
    if state.palette.win2k != win2k || state.palette.winxp != winxp {
        ctx.request_discard("the theme draws its controls differently");
    }
    if !ctx.will_discard() {
        sync_window_title(&ctx, state);
        let copied_from_widgets: Vec<String> = ctx.output(|o| {
            o.commands
                .iter()
                .filter_map(|cmd| match cmd {
                    egui::OutputCommand::CopyText(text) if !text.is_empty() => Some(text.clone()),
                    _ => None,
                })
                .collect()
        });
        for text in copied_from_widgets {
            state.on_local_clipboard_copy(&text);
        }
        let focused = ctx.input(|i| i.focused);
        state.poll_clipboard_sync_frame(&ctx, focused);
    }

    if replay_active {
        crate::render_cache::finish_full_frame(
            &ctx,
            state,
            frame_key,
            ctx_uid,
            input_snap.screen_rect,
            f32::from_bits(ppp_bits),
            atlas_bits,
            input_snap.pointer_pos,
            eligible,
        );
    }
    frame_stats::show_frame_counter(&ctx, state);
    let own_motion = [crate::render_cache::hud_layer_id(), quick_terminal::layer_id()];
    motion::pop_in(&ctx, &own_motion);
    flow::end_pass(&ctx, &own_motion);
    if state.next_look.is_some() {
        motion::keep_moving();
    }
    // The next frame is the first in the new colours. To draw both in this one takes too long.
    if pane::paints_whole() && state.apply_next_look(&ctx) {
        curtain::hang(&ctx);
    } else {
        curtain::show(&ctx, &state.palette);
    }
    vibe::paint_overlay(&ctx, state, input_snap.now_time);
    if motion::is_moving() {
        ctx.request_repaint();
    }

    // 6. Record CPU frame time (VSync caps presentation to desktop refresh rate)
    let first_pass = ctx.current_pass_index() == 0;
    state.frame_stats.record_pass(frame_start.elapsed(), first_pass);

    if widgets::take_animated() || state.dictation.is_active() {
        motion::next_frame(&ctx);
    } else if state.has_any_running_agent() {
        // Only how long it has been at it changes.
        ctx.request_repaint_after(widgets::until_next_second());
    }
}

/// Draws the tabs and the page of a property sheet with the current view on it. Returns where a
/// toast sits.
fn show_sheet(ui: &mut Ui, state: &mut AppState, p: &Palette, tabs_on_left: bool) -> Pos2 {
    /// Space between the edge of the sheet and what is on it.
    const PAD: f32 = 6.0;
    let mut sheet = ui.available_rect_before_wrap();
    sheet.min.y += BAR_HEIGHT;
    sheet.max.x -= 2.0;
    if !state.show_left_sidebar || state.focus_mode {
        sheet.min.x += 2.0;
    }
    paint_sheet(ui.painter(), p, sheet, winxp::WINDOW);
    let spacing = ui.spacing().item_spacing;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    show_tab_rail(ui, state, p, tabs_on_left);
    ui.spacing_mut().item_spacing = spacing;

    let page = sheet.shrink(PAD);
    // A page of controls is grey. The conversation is white in a well of its own.
    let on_page = if state.active_view == ActiveView::Conversation { *p } else { p.on_face() };
    let stack = widgets::painted_fill(on_page.surface0);
    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(page).ui_stack_info(stack));
    content.set_clip_rect(page.intersect(ui.clip_rect()));
    state.palette = on_page;
    let toast_anchor = show_active_view(&mut content, state, &on_page, page);
    // The settings can pick another theme meanwhile.
    if state.palette == on_page {
        state.palette = *p;
    }
    quick_terminal::show(ui.ctx(), state, page, page);
    toast_anchor
}

/// Paints the sheet that the tabs of a classic Windows theme stand on. The active tab covers its
/// edge, so it comes first. In Windows XP it fades from `top` to the color of the window.
fn paint_sheet(painter: &egui::Painter, p: &Palette, sheet: Rect, top: Color32) {
    if p.win2k {
        win2k::paint_bevel(painter, sheet, win2k::FACE, Edge::Raised);
    } else if p.winxp {
        let soft = if top == winxp::WINDOW { winxp::SURFACE_SOFT } else { top };
        let stops = [(0.0, top), (0.04, soft), (1.0, winxp::FACE)];
        painter.add(egui::Shape::mesh(winxp::vgrad_rounded_mesh(sheet, 0.0, 2.0, &stops)));
        painter.rect_stroke(
            sheet,
            CornerRadius { nw: 0, ne: 2, sw: 2, se: 2 },
            Stroke::new(1.0, winxp::BORDER),
            StrokeKind::Inside,
        );
    }
}

fn across(x: f32) -> egui::emath::TSTransform {
    egui::emath::TSTransform::from_translation(Vec2::new(x, 0.0))
}

/// Rounds the corners of what was drawn in `card` by covering them with `outside`, and outlines it.
fn paint_card_edge(painter: &egui::Painter, card: Rect, outside: Color32, border: Color32) {
    type Key = ([u32; 4], Color32);
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(Key, std::sync::Arc<egui::Mesh>)>> =
            const { std::cell::RefCell::new(None) };
    }
    let key: Key = (
        [
            card.min.x.to_bits(),
            card.min.y.to_bits(),
            card.max.x.to_bits(),
            card.max.y.to_bits(),
        ],
        outside,
    );
    let mesh = CACHE.with(|c| {
        let mut guard = c.borrow_mut();
        if let Some((k, m)) = guard.as_ref()
            && *k == key
        {
            return std::sync::Arc::clone(m);
        }
        const STEPS: u32 = 8;
        let mut mesh = egui::Mesh::default();
        for (i, corner) in [card.right_bottom(), card.left_bottom(), card.left_top(), card.right_top()]
            .into_iter()
            .enumerate()
        {
            let center = corner
                + Vec2::new(
                    (card.center().x - corner.x).signum(),
                    (card.center().y - corner.y).signum(),
                ) * CARD_RADIUS;
            let first = mesh.vertices.len() as u32;
            mesh.colored_vertex(corner, outside);
            for step in 0..=STEPS {
                let quarter = i as f32 + step as f32 / STEPS as f32;
                let on_arc = Vec2::angled(quarter * std::f32::consts::FRAC_PI_2) * CARD_RADIUS;
                mesh.colored_vertex(center + on_arc, outside);
            }
            for step in 1..=STEPS {
                mesh.add_triangle(first, first + step, first + step + 1);
            }
        }
        let arc = std::sync::Arc::new(mesh);
        *guard = Some((key, std::sync::Arc::clone(&arc)));
        arc
    });
    painter.add(egui::Shape::Mesh(mesh));
    let stroke = Stroke::new(1.0, border);
    painter.rect_stroke(card, CARD_RADIUS, stroke, StrokeKind::Inside);
}

/// From where the page now open slides in: from the side of its tab, else from the side of its row in
/// the sidebar, else from below.
fn page_direction(state: &AppState, before: &PageAt) -> Vec2 {
    let below = Vec2::new(0.0, 1.0);
    let conversation = ActiveView::Conversation;
    if before.view != conversation || state.active_view != conversation {
        return below;
    }
    let side = |from: Option<usize>, to: Option<usize>| {
        let (from, to) = (from?, to?);
        (from != to).then_some(if to > from { 1.0 } else { -1.0 })
    };
    let tabs = state.visual_workspace_tabs();
    let tab = |id: Option<&str>| tabs.iter().position(|tab| Some(tab.as_str()) == id);
    if let Some(x) = side(tab(before.agent.as_deref()), tab(state.selected_agent_id.as_deref())) {
        return Vec2::new(x, 0.0);
    }
    let row = |workspace: Option<&str>, agent: Option<&str>| {
        state.sidebar_tree.rows().iter().position(|row| match &row.kind {
            SidebarRowKind::Workspace { workspace_id, .. } => Some(workspace_id.as_str()) == workspace,
            SidebarRowKind::Agent { agent_id, .. } => Some(agent_id.as_str()) == agent,
            SidebarRowKind::ProviderSubagent { parent_agent_id, .. } => {
                Some(parent_agent_id.as_str()) == agent
            }
            SidebarRowKind::GroupHeader { .. } => false,
            SidebarRowKind::Bundle { members, collapsed, .. } => {
                *collapsed && workspace.is_some_and(|id| members.iter().any(|member| member == id))
            }
        })
    };
    let from = row(before.workspace.as_deref(), before.agent.as_deref());
    let to = row(state.selected_workspace_id.as_deref(), state.selected_agent_id.as_deref());
    side(from, to).map_or(below, |y| Vec2::new(0.0, y))
}

/// Draws the current view into `bounds` and returns where a toast sits: the middle of the content,
/// above the composer when there is one.
fn show_active_view(ui: &mut Ui, state: &mut AppState, p: &Palette, bounds: Rect) -> Pos2 {
    let mut toast_anchor = Pos2::new(bounds.center().x, bounds.bottom() - 24.0);
    state.enforce_active_view_enabled();
    // Split panes stay put when focus switches between them.
    let agent = state.selected_agent_id.as_deref().filter(|_| !state.is_split());
    let slide = motion::page_offset(
        state.active_view,
        state.selected_workspace_id.as_deref(),
        agent,
        |before| page_direction(state, before),
    );
    let slide = (slide != Vec2::ZERO).then(|| egui::emath::TSTransform::from_translation(slide));
    let page_from = motion::mark(ui);
    let keeps_browser_screencast = state.active_view == ActiveView::Browser
        || (state.active_view == ActiveView::Conversation && state.is_split_showing_browser());
    if !keeps_browser_screencast {
        state.sync_browser_screencast(false);
    }
    if state.active_view != ActiveView::Arena {
        arena::release(ui.ctx());
    }
    match state.active_view {
        ActiveView::Browser => browser::show_browser_tab(ui, state),
        ActiveView::NewWorkspace => {
            toast_anchor.y = new_workspace::show_new_workspace(ui, state) - 12.0;
        }
        ActiveView::BetterPaseoTasks => {
            if state.config.use_better_paseo_kanban() {
                better_paseo::show_kanban_tasks_board(ui, state);
            } else {
                plugins::show_better_paseo_tasks_board(ui, state);
            }
        }
        ActiveView::Schedules => schedules::show_schedules_screen(ui, state),
        ActiveView::AgentGraph => agent_graph::show_agent_graph(ui, state),
        ActiveView::Arena => arena::show(ui, state),
        ActiveView::Spydr => spydr::show(ui, state),
        ActiveView::Terminal => terminal::show(ui, state),
        ActiveView::Processes => processes::show_processes_screen(ui, state),
        ActiveView::Skills => skills::show(ui, state),
        ActiveView::Subscriptions => plugins::show_subscriptions_screen(ui, state),
        ActiveView::Aliases => plugins::show_aliases_screen(ui, state),
        ActiveView::Cleanup => plugins::show_cleanup_screen(ui, state),
        ActiveView::Yolo => plugins::show_yolo_screen(ui, state),
        ActiveView::Statistics => statistics::show(ui, state),
        ActiveView::Map => workspace_map::show(ui, state),
        ActiveView::Sweep => sweep::show(ui, state),
        ActiveView::ImportSessions => session_import::show(ui, state),
        ActiveView::BugReports => bug_reports::show(ui, state),
        ActiveView::AotPlugin => plugins::show_aot_plugin_screen(ui, state),
        ActiveView::Settings => show_settings(ui, state, p),
        ActiveView::Conversation => {
            let (from, right) = (motion::mark(ui), ui.available_rect_before_wrap().right());
            better_paseo::show_block_details_panel(ui, state);
            let to = motion::mark(ui);
            let details = (to.0 > from.0).then_some(from..to);
            let page = ui.available_rect_before_wrap();
            let column = composer::composer_column(ui, state).with_min_y(0.0).with_max_y(0.0);
            let page_fill = if p.glass.is_some() { Color32::TRANSPARENT } else { p.surface0 };
            let show_composer = !state.is_split() || state.split_has_agent_pane();
            if show_composer {
                let composer_fill = if p.win2k {
                    win2k::FACE
                } else if p.winxp {
                    winxp::FACE
                } else {
                    page_fill
                };
                let composer = egui::Panel::bottom("paseo_composer_panel")
                    .frame(egui::Frame::new().fill(composer_fill))
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        pane::show(ui, Pane::Composer, ui.max_rect(), |ui| {
                            composer::show_composer(ui, state);
                            0.0
                        })
                    });
                let rect = composer.response.rect;
                // The panel was laid out with the previous height.
                let id = egui::Id::unique("composer_height");
                let height = rect.height();
                if ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(id, 0.0), height)) != height {
                    ui.ctx().request_discard("the composer changed its height");
                }
                toast_anchor.y = rect.top() - 12.0;
            }

            let bp_builtin = state.use_builtin_better_paseo();
            let bp = &state.config.better_paseo;
            let opts = TimelineOpts {
                content_width: state.config.content_width,
                user_bubble_percent: state.config.user_bubble_percent,
                content_font_size: state.config.content_font_size,
                code_font_size: state.config.code_font_size,
                auto_expand_reasoning: state.config.auto_expand_reasoning,
                display: state.config.chat_display,
                message_gap: state.config.density.message_gap(),
                tool_gap: state.config.density.tool_gap(),
                agent_steps: bp_builtin.then(|| bp.use_agent_steps()).flatten(),
                tool_icons: bp_builtin && bp.use_tool_icons(),
                open_failed_calls: bp_builtin && bp.use_open_failed(),
                block_details_panel: bp_builtin && bp.use_block_details(),
                rich_turn_footer: bp_builtin && bp.use_rich_footer(),
                quote_actions: bp_builtin && bp.use_quote_actions(),
            };
            let mut well = egui::Frame::new().fill(page_fill);
            if p.win2k || p.winxp {
                well = well.stroke(Stroke::new(1.0, p.border)).inner_margin(1.0);
            }
            egui::CentralPanel::default()
                .frame(well)
                .show(ui, |ui| {
                    let from = motion::mark(ui);
                    if !state.is_split() {
                        tab_drag::register_drop_zone(ui.ctx(), None, ui.max_rect());
                    }
                    pane::show(ui, Pane::Conversation, ui.max_rect(), |ui| {
                        if state.is_split() {
                            split::show_split_view(ui, state, opts);
                            return 0.0;
                        }
                        let view = ui.max_rect();
                        overview::fit(state, view.width());
                        let overview = overview::is_shown(state, view.width());
                        let wheel = if overview { overview::hold_wheel(ui, view) } else { Vec2::ZERO };
                        timeline::show_timeline(ui, state, opts);
                        let card_from = motion::mark(ui);
                        if overview {
                            ui.input_mut(|i| i.smooth_scroll_delta += wheel);
                            overview::show_overview(ui, state, view);
                        }
                        let card = overview.then(|| card_from..motion::mark(ui));
                        flow::drawer(ui, egui::Id::unique("overview_drawer"), card, Vec2::new(24.0, 0.0), true);
                        0.0
                    });
                    if let Some(slide) = slide {
                        motion::shift(ui, from, slide, ui.clip_rect());
                    }
                });
            // The details panel slides in from the right, shifting the page.
            let key = u64::from(details.is_some());
            let shown = motion::settle(egui::Id::unique("conversation_column"), key, column);
            let by = shown.left() - column.left();
            if by != 0.0 {
                motion::shift(ui, to, across(by), ui.clip_rect());
            }
            let travel = Vec2::new(right - page.right(), 0.0);
            flow::drawer(ui, egui::Id::unique("details_drawer"), details, travel, false);
        }
    }
    // Between conversations the message box stays where it is.
    if state.active_view != ActiveView::Conversation {
        tab_drag::register_drop_zone(ui.ctx(), None, bounds);
        if let Some(slide) = slide {
            motion::shift(ui, page_from, slide, ui.clip_rect());
        }
    }
    toast_anchor
}

fn dispatch_settings(state: &mut AppState, patch: Option<serde_json::Value>, voice: Option<voice_settings::VoiceAction>) {
    if let Some(patch) = patch {
        state.submit_daemon_config_patch(patch);
    }
    if let Some(va) = voice {
        match va {
            voice_settings::VoiceAction::RefreshModels => {
                state.send_cmd(UiCommand::ListLocalSpeechModels);
            }
            voice_settings::VoiceAction::DownloadModel(model_id) => {
                state.send_cmd(UiCommand::DownloadLocalSpeechModel { model_id });
            }
            voice_settings::VoiceAction::DeleteModel(model_id) => {
                state.send_cmd(UiCommand::DeleteLocalSpeechModel { model_id });
            }
        }
    }
}

fn show_settings(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let (tone, status) = match &state.connection {
        ConnectionState::Connected(info) => {
            let proto = match crate::turbopaseo::negotiate_protocol_version(info.features.turbopaseo) {
                3 => " · TP3",
                1 => " · TP1",
                _ => "",
            };
            (
                ConnectionTone::Connected,
                format!("{}, version {}{}", info.hostname, info.version, proto),
            )
        }
        ConnectionState::Connecting(url) => (ConnectionTone::Connecting, url.clone()),
        ConnectionState::Disconnected(reason) => (ConnectionTone::Offline, reason.clone()),
    };
    let previous_budgets = state.config.budgets;
    let previous_alert_mode = state.config.alert_mode();
    let previous_terminal_theme = state.config.terminal_theme;
    let previous_experimental = settings::experimental_state_fingerprint(&state.config);
    let previous_vsync = state.config.vsync;
    let previous_max_fps = state.config.effective_max_fps();
    let paseo_skills_host = match &state.connection {
        ConnectionState::Connected(info) if info.features.skill_management => {
            Some(if info.hostname.is_empty() {
                "Connected daemon"
            } else {
                info.hostname.as_str()
            })
        }
        _ => None,
    };
    let speech_supported = matches!(
        &state.connection,
        ConnectionState::Connected(info) if info.features.speech_settings
    );
    let bug_obstacle = crate::bug_reports::obstacle(state);
    let features = state.features();
    let is_local_daemon = crate::local_diff::is_local_daemon(&state.daemon_url);
    let connected_local_runtime = if is_local_daemon {
        match &state.connection {
            ConnectionState::Connected(info) => Some(if info.is_turbopaseo_daemon() {
                crate::tp::DaemonRuntime::TurboPaseo
            } else {
                crate::tp::DaemonRuntime::StandardPaseo
            }),
            _ => None,
        }
    } else {
        None
    };
    state.daemon_control.set_connected_local_runtime(connected_local_runtime);
    let local_agents = if is_local_daemon {
        settings::LocalAgents {
            working: state.agents.values().filter(|agent| !agent.snapshot.is_finished()).count(),
            survive_restart: features.agents_survive_restart,
        }
    } else {
        settings::LocalAgents::default()
    };
    let clipboard_sync_summary = state
        .clipboard_sync
        .summary_text(&state.config.clipboard_sync, features.clipboard_sync);
    let action = settings::show_settings_screen(
        ui,
        &mut state.config,
        p,
        (tone, &status),
        &mut state.settings_url_draft,
        &mut state.settings_password_draft,
        settings::Build {
            time: state.build_time.as_deref(),
            update_ready: state.update_ready,
            updates_itself: state.updates_itself,
            managed_by_tp: crate::releases::is_managed_by_tp(),
            package_label: crate::releases::package_label(),
            status: &state.update_status,
        },
        &mut state.tp_updates,
        daemon_settings::DaemonView {
            connected: tone == ConnectionTone::Connected,
            config: state.daemon_config.as_mut().filter(|_| tone == ConnectionTone::Connected),
            providers: &mut state.providers,
            drafts: &mut state.daemon_drafts,
        },
        settings::VoiceParams {
            supported: speech_supported,
            models: &mut state.voice_models,
            drafts: &mut state.voice_drafts,
        },
        settings::PluginsView {
            gallery: &state.gallery,
            features,
            plugins: &state.plugins,
            catalog: &state.plugin_catalog,
            logs: &state.plugin_logs,
            aot: &state.aot_plugins,
        },
        settings::LanConnectionView {
            supported: features.lan_pairing,
            current_daemon_url: &state.daemon_url,
            relay_status: state
                .daemon_status
                .as_ref()
                .and_then(|st| st.relay.as_ref()),
            state: &mut state.lan,
            clipboard_sync_supported: features.clipboard_sync,
            clipboard_sync_paused: state.clipboard_sync.paused,
            clipboard_sync_summary,
        },
        paseo_skills_host,
        bug_reports::SettingsView { reports: &state.bug_reports, obstacle: bug_obstacle.as_deref(), features },
        &mut state.daemon_control,
        local_agents,
        &mut state.keybinding_recorder,
    );
    if let Some(action) = action.bug_report {
        state.bug_reports.act(action);
        ui.ctx().request_repaint();
    }
    if action.start_setup {
        setup::open(state);
        ui.ctx().request_repaint();
    }
    if action.start_tour {
        setup::open_tour(state);
        ui.ctx().request_repaint();
    }
    state.restart_requested |= action.restart;
    state.check_updates_requested |= action.check_updates;
    state.install_update_requested |= action.install_tpui_update;
    dispatch_settings(state, action.daemon_patch, action.voice_action);
    if action.test_alert {
        state.test_alert();
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if action.install_tpui_skills {
        match crate::tabbar::install_local_skills() {
            Ok(()) => state.show_toast("The TPUI skills are installed. Reload your agent’s skills."),
            Err(error) => state.show_toast(format!("Could not install all TPUI skills. {error}")),
        }
        if !state.skills.busy() {
            state.skills.refresh(ui.ctx(), false);
        }
    }
    if action.install_paseo_skills {
        state.send_cmd(UiCommand::ReconcileAgentSkills);
    }
    if let Some(pa) = action.plugin_action {
        match pa {
            settings::PluginAction::Browse => {
                state.gallery.loading = true;
                state.gallery.error = None;
                state.ask(crate::ask::Ask::PluginRegistry);
            }
            settings::PluginAction::Install(source) => {
                state.gallery.installing = Some(source.clone());
                state.gallery.error = None;
                state.ask(crate::ask::Ask::InstallPlugin(source));
            }
            settings::PluginAction::CheckUpdates => {
                state.send_cmd(UiCommand::PluginList);
                state.gallery.error = None;
                if features.plugin_registry && !state.gallery.loading {
                    state.gallery.loading = true;
                    state.ask(crate::ask::Ask::PluginRegistry);
                }
                if features.plugin_source_updates && !state.gallery.checking {
                    state.gallery.checking = true;
                    state.ask(crate::ask::Ask::CheckPluginUpdates);
                }
            }
            settings::PluginAction::Update(id) => {
                if features.plugin_source_updates && !state.gallery.busy()
                    && let Some(proposal) = state.gallery.proposal(&id).cloned()
                {
                    state.gallery.updating = Some(id.clone());
                    state.gallery.error = None;
                    state.ask(crate::ask::Ask::UpdatePlugin { id, proposal });
                }
            }
            settings::PluginAction::SetEnabled(plugin_id, enabled) => {
                if enabled {
                    state.send_cmd(UiCommand::PluginEnable { plugin_id });
                } else {
                    state.send_cmd(UiCommand::PluginDisable { plugin_id });
                }
            }
            settings::PluginAction::Reload(plugin_id) => {
                state.send_cmd(UiCommand::PluginReload { plugin_id });
            }
            settings::PluginAction::Remove(plugin_id) => {
                state.send_cmd(UiCommand::PluginRemove { plugin_id });
            }
            settings::PluginAction::FetchLogs(plugin_id) => {
                state.send_cmd(UiCommand::PluginLogsGet { plugin_id });
            }
            settings::PluginAction::FetchCatalog => state.send_cmd(UiCommand::PluginCatalogGet),
            settings::PluginAction::CompileAot(plugin_id) => {
                let ctx = ui.ctx().clone();
                state.compile_aot_plugin(&plugin_id, &ctx);
            }
            settings::PluginAction::CompileAllAot => {
                let ctx = ui.ctx().clone();
                state.compile_all_aot_plugins(&ctx);
            }
            settings::PluginAction::OpenAotScreen(plugin_id, screen_id) => {
                state.open_aot_screen(plugin_id, screen_id);
            }
            settings::PluginAction::ConfigureComputerUse => {
                if state.cua_available() {
                    state.open_view(ActiveView::Conversation);
                    state.open_cua_explorer();
                }
            }
            settings::PluginAction::OpenPage(view) => state.open_view(view),
            settings::PluginAction::ApplyPluginTheme(theme) => {
                state.set_plugin_theme(ui.ctx(), theme.id);
            }
        }
    }
    if let Some(kind) = action.theme_changed {
        state.set_theme(ui.ctx(), kind);
    }
    if let Some(theme) = action.plugin_theme_changed {
        state.set_plugin_theme(ui.ctx(), theme.id);
    }
    if action.manager_name_changed {
        let next_name = state.config.manager_name.clone();
        state.set_manager_name(&next_name, true);
    }
    if action.config_changed {
        if previous_budgets != state.config.budgets {
            state.refresh_agent_budgets();
        }
        if previous_terminal_theme != state.config.terminal_theme
            || previous_experimental != settings::experimental_state_fingerprint(&state.config)
        {
            state.changes.everything();
            ui.ctx().request_repaint();
        }
        if previous_max_fps != state.config.effective_max_fps() {
            state.sync_max_fps(ui.ctx());
        }
        if previous_vsync != state.config.vsync {
            state.on_vsync_changed(ui.ctx());
        }
        state.sync_compiled_plugin_uis();
        state.enforce_active_view_enabled();
        state.sync_theme(ui.ctx());
        state.frame_stats.show_hud = state.config.show_fps_hud;
        state
            .dictation
            .set_mute_output_while_dictating(state.config.mute_output_while_dictating);
        state.rebuild_sorted_agents();
        state.rebuild_sorted_workspaces();
        state.sidebar_tree.mark_dirty();
        state.config.save();
        if previous_alert_mode != state.config.alert_mode() {
            crate::config::AppConfig::flush_saves();
        }
    }
    if action.clipboard_sync_changed {
        if state.config.clipboard_sync.enabled {
            state.clipboard_sync.paused = false;
        }
        state.sync_clipboard_subscription();
    }
    if action.clipboard_sync_toggle_pause {
        state.toggle_clipboard_sync_paused();
    }
    if action.clipboard_sync_push_now {
        state.request_local_clipboard_sync_read(ui.ctx());
    }
    if let Some((url, password)) = action.reconnect {
        state.connect_to(url, password);
        state.show_toast("Reconnecting");
    }
    if let Some(host) = action.connect_host {
        let name = host.label.clone();
        state.connect_to_saved_host(&host);
        state.show_toast(format!("Switching to {name}"));
    }
    if let Some(lan_action) = action.lan_action {
        match lan_action {
            settings::LanSettingsAction::RefreshDiscovery => {
                state.send_cmd(UiCommand::LanDiscoveryRefresh);
            }
            settings::LanSettingsAction::StartPairing {
                discovery_id,
                include_relay,
            } => {
                state.send_cmd(UiCommand::LanPairingStart {
                    discovery_id,
                    include_relay,
                });
            }
            settings::LanSettingsAction::SubmitPin {
                pairing_id,
                pin,
                include_relay,
            } => {
                state.send_cmd(UiCommand::LanPairingSubmitPin {
                    pairing_id,
                    pin,
                    include_relay,
                });
            }
            settings::LanSettingsAction::CancelPairing { pairing_id } => {
                state.send_cmd(UiCommand::LanPairingCancel { pairing_id });
            }
            settings::LanSettingsAction::AddRelayToRemote { host_id } => {
                if let Some(host) = state.config.hosts.iter().find(|h| h.id == host_id).cloned() {
                    state.send_cmd(UiCommand::AddRelayToRemote {
                        host_id: host.id,
                        target_url: host.ws_url,
                        password: host.password,
                        expected_server_id: host.server_id,
                    });
                }
            }
        }
    }
}

/// Paints a fade over `rect`, from `left` to `right`.
fn paint_fade(ui: &Ui, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Paint-order index where tabs start (after buttons).
fn show_tab_rail(
    ui: &mut Ui,
    state: &mut AppState,
    p: &Palette,
    tabs_on_left: bool,
) -> egui::layers::ShapeIdx {
    let size = Vec2::new(ui.available_width(), BAR_HEIGHT);
    let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
    let cy = bar_center(ui, bar);
    let id = ui.scope_id();
    let mut left = bar.left() + 8.0;
    let sidebar_hidden = !state.show_left_sidebar || state.focus_mode;
    if sidebar_hidden {
        let sidebar_key = state.config.keybindings.display_for(ShortcutAction::ToggleSidebar);
        let show = IconButton::new(Icon::PanelLeft, "Show sidebar").shortcut(&sidebar_key);
        let center = Pos2::new(bar.left() + ICON_COLUMN_X, cy);
        if show
            .show_at(ui, p, center, id.with("show_sidebar"))
            .clicked()
        {
            state.focus_mode = false;
            state.show_left_sidebar = true;
        }
        left += 36.0;
    }
    if !state.show_left_sidebar && !state.focus_mode {
        let (icon, label) = if tabs_on_left {
            (Icon::Rows2, "Move tabs to top")
        } else {
            (Icon::Columns2, "Move tabs to left sidebar")
        };
        if IconButton::new(icon, label)
            .active(tabs_on_left)
            .show_at(ui, p, Pos2::new(left + 14.0, cy), id.with("tab_placement"))
            .clicked()
        {
            state.config.tabs_on_left = !tabs_on_left;
            state.config.save();
            ui.ctx().request_discard("tab placement changed");
        }
        left += 30.0;
    }

    let mut right = bar.right() - 8.0 - 14.0;
    let explorer_open = state.show_right_explorer && !state.focus_mode;
    let explorer_tip = if explorer_open {
        "Hide explorer"
    } else {
        "Show explorer"
    };
    let explorer_key = state.config.keybindings.display_for(ShortcutAction::ToggleExplorer);
    let explorer = IconButton::new(Icon::PanelRight, explorer_tip)
        .shortcut(&explorer_key)
        .active(explorer_open);
    if explorer
        .show_at(ui, p, Pos2::new(right, cy), id.with("explorer"))
        .clicked()
    {
        state.focus_mode = false;
        state.show_right_explorer = !explorer_open;
        if state.show_right_explorer {
            state.sync_explorer_for_selected();
        }
    }
    right -= 30.0;
    let focus = if state.focus_mode {
        IconButton::new(Icon::Minimize2, "Leave focus mode").active(true)
    } else {
        IconButton::new(Icon::Maximize2, "Focus mode")
    };
    let focus_key = state.config.keybindings.display_for(ShortcutAction::FocusMode);
    if focus
        .shortcut(&focus_key)
        .show_at(ui, p, Pos2::new(right, cy), id.with("focus"))
        .clicked()
    {
        state.focus_mode = !state.focus_mode;
    }
    if sidebar_hidden {
        right -= 30.0;
        if state.vibe.shows_dock_orb() {
            vibe::show_dock_orb(ui, state, p, Pos2::new(right, cy), id.with("vibe"));
        } else {
            let vibe_key = state.config.keybindings.display_for(ShortcutAction::VibeMode);
            let vibe_resp = IconButton::new(Icon::Disc3, "Vibe mode. Play music.")
                .shortcut(&vibe_key)
                .active(state.vibe.is_running())
                .show_at(ui, p, Pos2::new(right, cy), id.with("vibe"));
            state.vibe.set_dock_rect(vibe_resp.rect);
            if vibe_resp.clicked() {
                let ctx = ui.ctx().clone();
                state.toggle_vibe_mode(&ctx);
            }
        }
        right -= 30.0;
        let zen = if state.config.zen_mode {
            IconButton::new(Icon::Leaf, "Leave Zen mode").active(true)
        } else {
            IconButton::new(Icon::Leaf, "Zen mode. Shades of grey, no animations.")
        };
        let zen_key = state.config.keybindings.display_for(ShortcutAction::ZenMode);
        if zen
            .shortcut(&zen_key)
            .show_at(ui, p, Pos2::new(right, cy), id.with("zen"))
            .clicked()
        {
            let ctx = ui.ctx().clone();
            state.toggle_zen_mode(&ctx);
        }
        right -= 30.0;
        let pal_key = palette_keys(state);
        let palette_btn = IconButton::new(Icon::Search, "Command palette")
            .shortcut(&pal_key)
            .active(state.command_center.open);
        if palette_btn
            .show_at(ui, p, Pos2::new(right, cy), id.with("palette"))
            .clicked()
        {
            state.command_center.open_with_scope(CommandScope::All);
        }
    }

    let in_conversation =
        state.active_view == ActiveView::Conversation && state.selected_agent_id.is_some();
    let can_split = (state.active_view == ActiveView::Conversation
        && (state.selected_agent_id.is_some() || state.is_split()))
        || matches!(state.active_view, ActiveView::Terminal | ActiveView::Browser);
    // A narrow bar has room for these or for the tabs of terminals.
    if can_split && bar.width() >= ui_row(470.0) {
        right -= 30.0;
        let split_v_key = state.config.keybindings.display_for(ShortcutAction::SplitDown);
        let split_v = IconButton::new(Icon::Rows2, "Split down")
            .shortcut(&split_v_key);
        if split_v
            .show_at(ui, p, Pos2::new(right, cy), id.with("split_v"))
            .clicked()
        {
            state.split_active(crate::tabs_layout::SplitAxis::Vertical, None);
        }
        right -= 30.0;
        let split_h_key = state.config.keybindings.display_for(ShortcutAction::SplitRight);
        let split_h = IconButton::new(Icon::Columns2, "Split right")
            .shortcut(&split_h_key);
        if split_h
            .show_at(ui, p, Pos2::new(right, cy), id.with("split_h"))
            .clicked()
        {
            state.split_active(crate::tabs_layout::SplitAxis::Horizontal, None);
        }
    }
    let overview_view_width =
        bar.width() - if sidebar_hidden && !tabs_on_left { 2.0 * CARD_MARGIN } else { CARD_MARGIN };
    if in_conversation
        && !state.is_split()
        && state.block_details.is_none()
        && overview::fits(overview_view_width)
    {
        right -= 30.0;
        let shown = overview::is_open(state);
        let tip = if shown { "Hide overview" } else { "Show overview" };
        let button = IconButton::new(Icon::Summary, tip).active(shown);
        if button.show_at(ui, p, Pos2::new(right, cy), id.with("overview")).clicked() {
            overview::set_open(state, !shown);
        }
    }

    right -= 14.0 + 8.0;
    if state.active_view == ActiveView::Conversation && state.is_split() {
        let area = Rect::from_min_max(bar.min, Pos2::new(right, bar.bottom() - 1.0));
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
        let button = TextButton::new(ButtonKind::Secondary, "Unsplit").icon(Icon::SquareMinus);
        let resp = button.show(&mut child, p);
        right -= resp.rect.width() + 8.0;
        let unsplit_key = state.config.keybindings.display_for(ShortcutAction::UnsplitAll);
        let tip_key = (!unsplit_key.is_empty()).then_some(unsplit_key.as_str());
        if tooltip(resp, p, "Return to a single pane", tip_key).clicked() {
            state.unsplit_all(None);
        }
    }
    // The sidebar has a button for it too.
    if state.update_ready && sidebar_hidden {
        let area = Rect::from_min_max(bar.min, Pos2::new(right, bar.bottom() - 1.0));
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
        let button = TextButton::new(ButtonKind::Primary, "Restart to update");
        let resp = button.icon(Icon::CircleArrowUp).show(&mut child, p);
        right -= resp.rect.width() + 8.0;
        let tip = "A new build is installed. You come back to this view.";
        state.restart_requested |= tooltip(resp, p, tip, None).clicked();
    }
    if state.yolo_mode && sidebar_hidden {
        crate::render_cache::mark_dynamic_animation();
        let phase = pulse_phase(ui.input(|i| i.time));
        let area = Rect::from_min_max(bar.min, Pos2::new(right, bar.bottom() - 1.0));
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
        let button = TextButton::new(ButtonKind::Danger, "YOLO");
        let resp = button.icon(Icon::Zap).show(&mut child, p);
        child.painter().rect_filled(
            resp.rect,
            CornerRadius::same(6),
            p.dot_warning.gamma_multiply(0.08 + 0.22 * phase),
        );
        child.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.dot_warning.gamma_multiply(0.15 + 0.45 * phase)),
            StrokeKind::Inside,
        );
        right -= resp.rect.width() + 8.0;
        let tip = "YOLO mode is on. Auto-approves agent approval requests. Click to turn off.";
        if tooltip(resp, p, tip, None).clicked() {
            state.disable_yolo_mode();
        }
    }

    let tabs_from = motion::mark(ui);
    const NEW_TAB_WIDTH: f32 = 32.0;
    let room = (right - left - NEW_TAB_WIDTH).max(0.0);
    let arenas = arena::rail(ui, state, room);
    let agents = || if tabs_on_left { 0.0 } else { tabs::whole_width(ui, state, p) };
    let agents_and_terminals = || agents() + terminal::rail(ui, state, f32::INFINITY, || 0.0).width;
    let browsers = browser::rail(ui, state, room - arenas.width, agents_and_terminals);
    let terminals = terminal::rail(ui, state, room - arenas.width - browsers.width, agents);
    let reserve = terminals.width + browsers.width;
    let arena_right = arena::show_rail(ui, state, p, left, &arenas, cy);
    let agent_right = if tabs_on_left {
        arena_right
    } else {
        let span = arena_right..=right - NEW_TAB_WIDTH - reserve;
        let place = Rect::from_x_y_ranges(span.clone(), bar.y_range());
        pane::show(ui, Pane::Tabs, place, |ui| tabs::show_tabs(ui, state, p, bar, span, cy))
    };
    let terminal_right = terminal::show_rail(ui, state, p, agent_right, &terminals, cy);
    let tabs_right = browser::show_rail(ui, state, p, terminal_right, &browsers, cy);
    let (agent_icon, agent_label, agent_shortcut) = if state.selected_workspace_id.is_some() {
        (Icon::Bot, "New agent", "Ctrl+T")
    } else {
        (Icon::FolderPlus, "New workspace", "Ctrl+N")
    };
    let new_x = tabs_right + 18.0;
    let from = motion::mark(ui);
    let menu_id = id.with("new_tab_menu");
    let menu = IconButton::new(Icon::Plus, "New tab")
        .active(egui::Popup::is_id_open(ui.ctx(), menu_id))
        .show_at(ui, p, Pos2::new(new_x, cy), id.with("new"));
    let glide = id.with(("new", &state.selected_workspace_id));
    let by = flow::toward(glide, new_x - left, 0.3) - (new_x - left);
    if by != 0.0 {
        motion::shift(ui, from, across(by), ui.clip_rect());
    }
    let can_create_terminal = cfg!(tpui_ghostty)
        && matches!(state.connection, ConnectionState::Connected(_))
        && state.selected_directory().is_some()
        && !state.terminal_tabs.creating;
    egui::Popup::menu(&menu)
        .id(menu_id)
        .gap(4.0)
        .show(|ui| {
            ui.set_width(192.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let agent = widgets::menu_row(
                ui,
                p,
                widgets::MenuRow {
                    icon: Some(agent_icon),
                    label: agent_label,
                    shortcut: agent_shortcut,
                    ..Default::default()
                },
            );
            let browser = ui.add_enabled_ui(state.browser.handle.is_some(), |ui| {
                widgets::menu_row(
                    ui,
                    p,
                    widgets::MenuRow {
                        icon: Some(Icon::Globe),
                        label: "New browser tab",
                        ..Default::default()
                    },
                )
            });
            let terminal = ui.add_enabled_ui(can_create_terminal, |ui| {
                widgets::menu_row(
                    ui,
                    p,
                    widgets::MenuRow {
                        icon: Some(Icon::SquareTerminal),
                        label: "New terminal",
                        ..Default::default()
                    },
                )
            });
            if agent.clicked() {
                ui.close();
                let ws = state.selected_workspace_id.clone();
                state.open_new_agent_in_workspace(ws);
            } else if browser.inner.clicked() {
                ui.close();
                browser::open_blank_tab(state);
            } else if terminal.inner.clicked() {
                ui.close();
                state.create_terminal_tab();
            }
        });
    tabs_from
}

fn show_detach_confirm_modal(ctx: &egui::Context, state: &mut AppState) {
    let Some(agent_id) = state.detach_confirm_agent.clone() else {
        return;
    };
    if !state.can_detach_subagent(&agent_id) {
        state.detach_confirm_agent = None;
        return;
    }
    let p = state.palette;
    let name = state.agents.get(&agent_id).map_or("", |agent| agent.snapshot.display_title());
    let title = format!("Detach “{name}”?");
    let about = "It leaves its parent and goes on in its own tab.";
    let answer = confirm_dialog(
        ctx,
        &p,
        "detach_subagent",
        420.0,
        &title,
        |ui| {
            ui.add(egui::Label::new(muted(&p, about)).wrap());
        },
        TextButton::new(ButtonKind::Primary, "Detach"),
    );
    if answer.is_some() {
        state.detach_confirm_agent = None;
    }
    if answer == Some(true) {
        state.detach_subagent(agent_id);
    }
}

/// Asks before something that stops work or deletes files.
fn show_loss_question(ctx: &egui::Context, state: &mut AppState) {
    /// Delay dialog so fast checks don't flash.
    const PATIENCE: Duration = Duration::from_millis(300);
    state.poll_terminal_check();
    let Some(question) = &state.loss_question else {
        return;
    };
    let checking = question.checking.is_some();
    if let Some(wait) = question.checking.and_then(|since| PATIENCE.checked_sub(since.elapsed())) {
        ctx.request_repaint_after(wait);
        return;
    }
    let p = state.palette;
    let verb = question.removal.verb();
    let title = format!("{verb} “{}”?", question.name);
    let content = |ui: &mut egui::Ui| {
        if checking {
            ui.label(muted(&p, "Checking what would be lost"));
        }
        ui.spacing_mut().item_spacing.y = 8.0;
        // Keep dialog title and buttons inside window when many workspaces are listed.
        let room = ui.ctx().viewport_rect().height() - ui_row(240.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
            let mut workspace = None;
            for loss in &question.losses {
                if loss.workspace.as_deref() != workspace {
                    workspace = loss.workspace.as_deref();
                    ui.add_space(4.0);
                    let name = egui::RichText::new(workspace.unwrap_or_default());
                    let name = name.font(ui_font(Weight::Medium, 13.0)).color(p.foreground);
                    ui.add(egui::Label::new(name).truncate());
                }
                let mut colors = p;
                let mut tint = p.status_warning;
                if loss.icon == Icon::Trash {
                    tint = p.status_danger;
                    colors.foreground = tint;
                }
                widgets::icon_line(ui, &colors, loss.icon, tint, &loss.text);
            }
        });
        if let Some(kept) = question.kept {
            ui.add_space(4.0);
            ui.label(muted(&p, kept));
        }
    };
    let confirm = TextButton::new(ButtonKind::Danger, question.confirm_label());
    let confirm = if checking { confirm.busy() } else { confirm };
    if let Some(answer) = confirm_dialog(ctx, &p, "loss_question", 420.0, &title, content, confirm) {
        state.answer_loss_question(answer);
    }
}

/// Confirms removing a saved remote host before deleting it from local settings.
fn show_remove_host_confirm_modal(ctx: &egui::Context, state: &mut AppState) {
    let Some((host_id, label)) = state.lan.confirm_remove_host.clone() else {
        return;
    };
    let p = state.palette;
    let title = format!("Remove “{label}”?");
    let content = |ui: &mut egui::Ui| {
        ui.add(
            egui::Label::new(muted(
                &p,
                "This removes the saved remote from this window’s list. You can pair it again anytime.",
            ))
            .wrap(),
        );
    };
    let confirm = TextButton::new(ButtonKind::Danger, "Remove");
    if let Some(answer) = confirm_dialog(ctx, &p, "remove_saved_host", 400.0, &title, content, confirm) {
        state.lan.confirm_remove_host = None;
        if answer {
            if state.config.remove_saved_host(&host_id) {
                state.config.save();
                state.show_toast(format!("Removed {label}"));
            }
        }
    }
}

/// Shows the PIN for another daemon on the network that asks to pair. It stays in a corner, as a
/// request from outside must not interrupt what is being typed.
fn show_lan_pairing_incoming(ctx: &egui::Context, state: &mut AppState) {
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    state.lan.incoming.retain(|req| {
        crate::display::parse_iso_secs(&req.expires_at).is_none_or(|exp| exp > now_secs)
    });
    let Some(req) = state.lan.incoming.first().cloned() else {
        return;
    };
    let remaining_secs = crate::display::parse_iso_secs(&req.expires_at)
        .map(|exp| (exp - now_secs).max(0))
        .unwrap_or(120);
    ctx.request_repaint_after(std::time::Duration::from_secs(1));

    let p = state.palette;
    let mut deny_clicked = false;
    let area = egui::Area::new(egui::Id::unique("lan_pairing_incoming_modal"))
        .order(egui::Order::Foreground)
        .anchor(
            egui::Align2::RIGHT_TOP,
            Vec2::new(-16.0, titlebar::top_offset(state) + sidebar::BAR_HEIGHT + 16.0),
        );
    area.show(ctx, |ui| {
        egui::Frame::NONE
            .fill(p.surface1)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(12))
            .shadow(ui.visuals().window_shadow)
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_width(320.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(
                    egui::RichText::new("Pairing request")
                        .font(ui_font(Weight::SemiBold, 15.0))
                        .color(p.foreground),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{} wants to pair with this daemon.",
                            req.requester_label
                        ))
                        .font(ui_font(Weight::Regular, 13.0))
                        .color(p.foreground),
                    )
                    .wrap(),
                );
                ui.label(muted(
                    &p,
                    format!("{} · key {}", req.requester_address, req.requester_fingerprint),
                ));
                if req.include_relay {
                    ui.label(muted(&p, "It will also be able to connect through the relay."));
                }
                egui::Frame::NONE
                    .fill(p.surface0)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(muted(&p, "Enter this PIN on the other device"));
                            ui.add_space(4.0);
                            let half = req.pin.len() / 2;
                            let (a, b) = req.pin.split_at_checked(half).unwrap_or((&req.pin, ""));
                            ui.label(
                                egui::RichText::new(format!("{a} {b}"))
                                    .font(crate::theme::ui_mono(28.0))
                                    .color(p.foreground),
                            );
                        });
                    });
                let mins = remaining_secs / 60;
                let secs = remaining_secs % 60;
                ui.label(muted(
                    &p,
                    format!("Expires in {mins}:{secs:02}. Deny it if it is not yours."),
                ));
                ui.horizontal(|ui| {
                    deny_clicked = TextButton::new(ButtonKind::Danger, "Deny")
                        .show(ui, &p)
                        .clicked();
                });
            });
    });

    if deny_clicked {
        let pid = req.pairing_id.clone();
        state.lan.incoming.retain(|item| item.pairing_id != pid);
        state.send_cmd(UiCommand::LanPairingCancel { pairing_id: pid });
        state.show_toast("Pairing request denied");
    }
}

/// Warns the user before enabling YOLO mode.
fn show_yolo_confirm_modal(ctx: &egui::Context, state: &mut AppState) {
    if !state.yolo_confirm_open {
        return;
    }
    let p = state.palette;
    const WARNING: &str = "Commands, file edits, tool calls and plans of every agent are approved without asking you. Agents can change or delete any of your files while this is on.";
    let mut waiting = state
        .sorted_agent_ids
        .iter()
        .filter_map(|id| state.agents.get(id)?.snapshot.pending_permissions.as_deref())
        .flatten()
        .filter(|request| request.auto_approve_answer().is_some());
    let first = waiting.next().map(|first| {
        let title = single_line_summary(&question::short_title(first), 120);
        let command = question::subject(first).map(|subject| single_line_summary(subject, 120));
        (title, command, waiting.count())
    });
    const MINUTES: [(Option<u32>, &str); 4] =
        [(Some(15), "15 min"), (Some(30), "30 min"), (Some(60), "1 hour"), (None, "Until turned off")];
    let mut minutes: Option<u32> = crate::session::recall("yolo/minutes").unwrap_or_default();
    let content = |ui: &mut egui::Ui| {
        notice(ui, &p, Icon::TriangleAlert, Tone::Warning, WARNING);
        ui.add_space(8.0);
        if let Some((title, command, more)) = &first {
            let more = if *more > 0 { format!(" and {more} more") } else { String::new() };
            ui.add(egui::Label::new(muted(&p, format!("Approves now: {title}{more}"))).wrap());
            ui.add_space(4.0);
            if let Some(command) = command {
                egui::Frame::new()
                    .fill(if p.win2k { win2k::WINDOW } else if p.winxp { winxp::WINDOW } else { p.surface2 })
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let text = RichText::new(command).font(ui_mono(12.0)).color(p.foreground);
                        ui.add(egui::Label::new(text).wrap());
                    });
                ui.add_space(8.0);
            }
        }
        ui.add(egui::Label::new(muted(&p, "Questions still wait for your answer.")).wrap());
        ui.add_space(12.0);
        ui.label(muted(&p, "Stays on for"));
        ui.add_space(4.0);
        if let Some(picked) = segmented_control(ui, &p, &MINUTES, minutes) {
            minutes = picked;
            crate::session::remember("yolo/minutes", picked);
        }
    };
    let enable = TextButton::new(ButtonKind::Danger, "Enable YOLO mode").icon(Icon::Zap);
    match confirm_dialog(ctx, &p, "paseo_yolo_confirm_panel", 460.0, "Enable YOLO mode?", content, enable) {
        Some(true) => state.enable_yolo_mode_for(minutes),
        Some(false) => state.yolo_confirm_open = false,
        None => {}
    }
}

fn is_cut_command(modifiers: Modifiers, key: Key) -> bool {
    key == Key::Cut
        || (modifiers.command_only() && key == Key::X)
        || (cfg!(target_os = "windows") && modifiers.shift && key == Key::Delete)
}

fn is_copy_command(modifiers: Modifiers, key: Key) -> bool {
    key == Key::Copy
        || (modifiers.command_only() && key == Key::C)
        || (cfg!(target_os = "windows") && modifiers.ctrl && key == Key::Insert)
}

pub(crate) enum SpaceHold {
    Waiting { deadline: f64, field: egui::Id, agent: Option<String> },
    Held { stream: Option<String> },
    ManagerHeld { started_at: f64 },
}

fn handle_space_hold(ctx: &egui::Context, state: &mut AppState, now: f64) {
    use egui::Event;

    // 1. Global Manager dictation shortcut: Cmd+Space (macOS) / Alt+Space (Linux & Windows)
    // works from anywhere in the app (including focused inputs/views) without touching bare Space.
    if let Some(SpaceHold::ManagerHeld { started_at }) = state.space_hold {
        let still_held = (ctx.current_pass_index() > 0 && now == started_at)
            || ctx.input(|i| i.focused && i.key_down(Key::Space) && !i.key_released(Key::Space));
        if !still_held {
            state.space_hold = None;
            let held_to_talk = (now - started_at) >= manager_dictation::HOLD_TO_SEND_THRESHOLD_SECS;
            state.release_manager_dictation_hold(ctx, held_to_talk);
            return;
        }
        ctx.input_mut(|i| {
            i.events.retain(|event| match event {
                Event::Key { key: Key::Space, .. } => false,
                Event::Text(text) => text != " ",
                _ => true,
            });
        });
        return;
    }

    let manager_shortcut_pressed = !state.vibe.active
        && state.setup.is_none()
        && state.manager_available()
        && !state.manager.dictation.open
        && ctx.input(|i| {
            i.focused
                && i.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::Key {
                            key: Key::Space,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } if manager_dictation::is_shortcut_modifiers(*modifiers)
                    )
                })
        });
    if manager_shortcut_pressed {
        state.open_manager_dictation(ctx);
        state.space_hold = Some(SpaceHold::ManagerHeld { started_at: now });
        ctx.input_mut(|i| {
            i.events.retain(|event| match event {
                Event::Key { key: Key::Space, .. } => false,
                Event::Text(text) => text != " ",
                _ => true,
            });
        });
        return;
    }

    // 2. Existing empty-composer bare Space hold-to-dictate behavior (unchanged).
    if !ctx.input(|i| i.focused && i.key_down(Key::Space) && !i.key_released(Key::Space)) {
        if let Some(SpaceHold::Held { stream: Some(id) }) = state.space_hold.take()
            && state.dictation.stream_id() == Some(&id)
        {
            state.finish_dictation(ctx);
            state.changes.everything();
        }
        return;
    }

    if !matches!(state.space_hold, Some(SpaceHold::Held { .. })) {
        let pending = state.space_hold.take();
        let Some(field) = chat_input_field(ctx, state) else { return };
        if !ctx.memory(|m| m.has_focus(field)) || state.vibe.active || state.setup.is_some()
            || state.dictation.is_active()
            || ctx.input(|i| i.events.iter().any(|event| match event {
                Event::Text(text) => text != " ",
                Event::Paste(_) | Event::Cut => true,
                Event::Key { key, pressed: true, .. } => *key != Key::Space,
                _ => false,
            }))
        {
            return;
        }
        let draft = if field == composer::composer_id() {
            &mut state.composer_text
        } else {
            &mut state.new_workspace.prompt
        };
        let Some(SpaceHold::Waiting { deadline, field: original, ref agent }) = pending else {
            if draft.is_empty() && ctx.input(|i| i.events.iter().any(|event| matches!(event,
                Event::Key { key: Key::Space, pressed: true, repeat: false, modifiers, .. }
                if modifiers.is_none()
            ))) {
                let delay = state.config.space_hold_dictation_delay();
                state.space_hold = Some(SpaceHold::Waiting {
                    deadline: now + delay.as_secs_f64(), field, agent: state.selected_agent_id.clone(),
                });
                ctx.request_repaint_after(delay);
            }
            return;
        };
        if original != field || agent != &state.selected_agent_id || !draft.bytes().all(|b| b == b' ') {
            return;
        }
        if now < deadline {
            state.space_hold = pending;
            ctx.request_repaint_after(Duration::from_secs_f64(deadline - now));
            return;
        }
        draft.clear();
        state.toggle_dictation(ctx);
        state.space_hold = Some(SpaceHold::Held {
            stream: state.dictation.stream_id().map(str::to_owned),
        });
        state.changes.everything();
    }

    // Key repeat delivers separate key and text events.
    ctx.input_mut(|i| i.events.retain(|event| match event {
        Event::Key { key: Key::Space, .. } => false,
        Event::Text(text) => text != " ",
        _ => true,
    }));
}

fn is_paste_command(modifiers: Modifiers, key: Key) -> bool {
    key == Key::Paste
        || (modifiers.command_only() && key == Key::V)
        || (cfg!(target_os = "windows") && modifiers.shift && key == Key::Insert)
}

fn chat_input_field(ctx: &egui::Context, state: &AppState) -> Option<egui::Id> {
    let field = match state.active_view {
        ActiveView::Conversation if state.selected_agent_id.is_some() => composer::composer_id(),
        ActiveView::NewWorkspace if !state.creating => new_workspace::prompt_id(),
        ActiveView::BugReports if state.bug_reports.form.open => bug_reports::report_field(),
        _ => return None,
    };
    if state.command_center.open
        || state.add_project.open
        || state.yolo_confirm_open
        || state.detach_confirm_agent.is_some()
        || state.loss_question.is_some()
        || state.account_dialog.is_some()
        || bug_reports::is_question_open(state)
        || explorer::is_diff_open(state)
        || media::is_lightbox_open(ctx)
        || mermaid::is_fullscreen_open(ctx)
        || crate::markdown::is_file_preview_open(ctx)
        || crate::plugin_aot::is_dialog_open(ctx)
        || stroll::is_open(ctx)
        || egui::Popup::is_any_open(ctx)
    {
        return None;
    }
    Some(field)
}

fn can_paste_image_to_chat(ctx: &egui::Context, state: &AppState) -> bool {
    let Some(field) = chat_input_field(ctx, state) else { return false };
    ctx.memory(|m| m.focused() == Some(field)) || !ctx.text_edit_focused()
}

/// Translates clipboard shortcuts (Cut/Copy/Paste) and `Event::PasteImage` before widgets run.
///
/// With `eframe::NativeOptions::clipboard_shortcuts = false` Ctrl+V/Cmd+V come here, so that images
/// copied from browsers (`image/png` + `text/html`) or Spectacle (`image/png` + `text/uri-list`),
/// non-PNG formats and copied image files attach to the chat instead of being swallowed or pasted
/// as HTML/URIs.
fn handle_clipboard_events(ctx: &egui::Context, state: &mut AppState) {
    handle_clipboard_events_full(
        ctx,
        state,
        crate::clipboard::read_clipboard_for_chat,
        crate::clipboard::read_clipboard_for_terminal,
        crate::clipboard::read_clipboard_text,
    );
}

fn handle_clipboard_events_with(
    ctx: &egui::Context,
    state: &mut AppState,
    read_chat: impl FnMut(u64) -> Option<crate::clipboard::ClipboardPaste>,
    read_text: impl FnMut() -> Option<String>,
) {
    let read_text = std::cell::RefCell::new(read_text);
    handle_clipboard_events_full(
        ctx,
        state,
        read_chat,
        |_| (read_text.borrow_mut())().map(crate::clipboard::ClipboardTerminalPaste::Text),
        || (read_text.borrow_mut())(),
    );
}

fn handle_clipboard_events_full(
    ctx: &egui::Context,
    state: &mut AppState,
    mut read_chat: impl FnMut(u64) -> Option<crate::clipboard::ClipboardPaste>,
    mut read_terminal: impl FnMut(u64) -> Option<crate::clipboard::ClipboardTerminalPaste>,
    mut read_text: impl FnMut() -> Option<String>,
) {
    let has_relevant = ctx.input(|i| {
        i.events.iter().any(|ev| match ev {
            egui::Event::PasteImage(_) => true,
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                is_cut_command(*modifiers, *key)
                    || is_copy_command(*modifiers, *key)
                    || is_paste_command(*modifiers, *key)
            }
            _ => false,
        })
    });
    if !has_relevant {
        return;
    }

    let terminal_focused = state.terminal_has_focus(ctx);
    let active_terminal = terminal_focused
        .then(|| state.active_terminal_id(Some(ctx)))
        .flatten();
    let chat_image_target = !terminal_focused && can_paste_image_to_chat(ctx, state);
    let mut paste_count = 0usize;
    let mut pasted_color_images = Vec::new();

    ctx.input_mut(|i| {
        let old = std::mem::take(&mut i.events);
        i.events.reserve(old.len());
        for ev in old {
            match ev {
                egui::Event::PasteImage(img) if chat_image_target || active_terminal.is_some() => {
                    pasted_color_images.push(img);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if is_cut_command(modifiers, key) => {
                    i.events.push(egui::Event::Cut);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if is_copy_command(modifiers, key) => {
                    i.events.push(egui::Event::Copy);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if is_paste_command(modifiers, key) => {
                    paste_count += 1;
                }
                other => i.events.push(other),
            }
        }
    });

    for color_img in pasted_color_images {
        let next_id = state.next_pasted_image_id;
        if let Some(img) = crate::clipboard::pasted_image_from_color_image(next_id, &color_img) {
            if let Some(tid) = active_terminal.clone() {
                state.next_pasted_image_id += 1;
                state.handle_terminal_paste(
                    tid,
                    crate::clipboard::ClipboardTerminalPaste::Image(img),
                );
            } else {
                state.paste_images([img]);
            }
        }
    }

    let mut pasted_texts = Vec::new();
    for _ in 0..paste_count {
        if chat_image_target {
            match read_chat(state.next_pasted_image_id) {
                Some(crate::clipboard::ClipboardPaste::Images(imgs)) => {
                    state.paste_images(imgs);
                }
                Some(crate::clipboard::ClipboardPaste::Files(paths)) => {
                    state.handle_dropped_paths_for_target(&paths, None);
                }
                Some(crate::clipboard::ClipboardPaste::Text(text)) if !text.is_empty() => {
                    pasted_texts.push(text);
                }
                _ => {}
            }
        } else if let Some(tid) = active_terminal.clone() {
            match read_terminal(state.next_pasted_image_id) {
                Some(crate::clipboard::ClipboardTerminalPaste::Text(text)) if !text.is_empty() => {
                    pasted_texts.push(text);
                }
                Some(other @ (crate::clipboard::ClipboardTerminalPaste::Image(_)
                | crate::clipboard::ClipboardTerminalPaste::Files(_))) => {
                    if matches!(other, crate::clipboard::ClipboardTerminalPaste::Image(_)) {
                        state.next_pasted_image_id += 1;
                    }
                    state.handle_terminal_paste(tid, other);
                }
                _ => {}
            }
        } else if let Some(text) = read_text()
            && !text.is_empty()
        {
            pasted_texts.push(text);
        }
    }

    if !pasted_texts.is_empty() {
        ctx.input_mut(|i| {
            for text in pasted_texts {
                i.events.push(egui::Event::Paste(text));
            }
        });
    }
}

fn on_board(state: &AppState) -> bool {
    state.active_view == ActiveView::BetterPaseoTasks && state.config.use_better_paseo_kanban()
}

/// The keys that open the palette. On the board `/` goes to its filter.
fn palette_keys(state: &AppState) -> String {
    let key = state
        .config
        .keybindings
        .display_for(ShortcutAction::CommandCenter);
    if key.is_empty() {
        if on_board(state) {
            String::new()
        } else {
            "/".to_owned()
        }
    } else if on_board(state) {
        key
    } else {
        format!("{key} or /")
    }
}

/// The part of moving between workspaces that is not one press of a key: what was visited, the side
/// buttons of the mouse, and what shows while Cmd/Ctrl or Alt is held.
fn navigate_frame(ctx: &egui::Context, state: &mut AppState) {
    state.note_visit();
    let (cmd_held, alt, has_keys, blurred, now) = ctx.input(|i| {
        let blurred = !i.focused
            || i.events
                .iter()
                .any(|event| matches!(event, egui::Event::WindowFocused(false)));
        let has_keys = i.events.iter().any(|event| match event {
            egui::Event::Key {
                pressed: true, key, ..
            } => !is_modifier_key(*key),
            egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => true,
            _ => false,
        });
        (
            !blurred && i.modifiers.command_only(),
            !blurred && i.modifiers.alt,
            has_keys,
            blurred,
            i.time,
        )
    });
    if blurred || state.keybinding_recorder.is_some() {
        state.chord_state.clear();
    } else if let Some(wait) = state.chord_state.tick(now) {
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
    }
    if !state.command_center.open && ctx.memory(|m| m.top_modal_layer().is_none()) {
        for (button, by) in [(egui::PointerButton::Extra1, -1), (egui::PointerButton::Extra2, 1)] {
            if state.active_view != ActiveView::Browser
                && !state.active_split_is_browser()
                && ctx.input(|i| i.pointer.button_pressed(button))
            {
                state.step_workspace(by);
            }
        }
    }
    let show_hints_held = if blurred || state.keybinding_recorder.is_some() {
        false
    } else if state.jump_hints.shown {
        cmd_held
    } else {
        cmd_held && !has_keys
    };
    let (changed, wait) = state.jump_hints.update(show_hints_held, now);
    if changed {
        state.changes.pane(pane::Pane::Sidebar);
        ctx.request_repaint();
    }
    if let Some(wait) = wait {
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
    }
    // Letting go of Alt opens the chosen workspace. A window that lost the focus chooses nothing.
    if !alt && let Some(switcher) = state.switcher.take()
        && !blurred
        && let Some(id) = switcher.ids.get(switcher.at)
        && state.workspaces.contains_key(id)
    {
        state.select_workspace(id.clone());
    }
}

/// Takes Alt+Q, and the letter that some systems send with it.
fn take_switcher_key(input: &mut egui::InputState, modifiers: Modifiers) -> bool {
    let pressed = input.consume_key(modifiers, Key::Q);
    if pressed {
        let is_letter = |event: &egui::Event| matches!(event, egui::Event::Text(text) if ["q", "Q", "œ", "Œ"].contains(&text.as_str()));
        input.events.retain(|event| !is_letter(event));
    }
    pressed
}

/// Consumes key events matching user-configured shortcuts or multi-key chords.
fn consume_keybinding_events(
    input: &mut egui::InputState,
    state: &mut AppState,
    terminal_focused: bool,
    allowed: impl Fn(ShortcutAction) -> bool,
) -> (Vec<ShortcutAction>, bool, bool) {
    let now = input.time;
    let mut triggered = Vec::new();
    let mut armed_prefix = false;
    let mut consumed_any = false;
    let old = std::mem::take(&mut input.events);
    input.events.reserve(old.len());
    let mut idx = 0;
    while idx < old.len() {
        let mut matched_event = false;
        if let egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            modifiers,
            ..
        } = &old[idx]
        {
            let relevant = state.chord_state.is_pending()
                || modifiers.command
                || modifiers.alt
                || is_function_key(*key);
            if relevant
                && let Some(stroke) = KeyStroke::from_egui_event(*key, *physical_key, *modifiers)
            {
                let can_try = !terminal_focused
                    || state.config.keybindings.claims_terminal_stroke(
                        &state.chord_state,
                        stroke,
                        now,
                        &allowed,
                    );
                if can_try {
                    match state.config.keybindings.match_stroke(
                        &mut state.chord_state,
                        stroke,
                        now,
                        &allowed,
                    ) {
                        ChordMatch::Triggered(action) => {
                            triggered.push(action);
                            matched_event = true;
                            consumed_any = true;
                        }
                        ChordMatch::Prefix(_) => {
                            armed_prefix = true;
                            matched_event = true;
                            consumed_any = true;
                        }
                        ChordMatch::Cancelled => {
                            matched_event = true;
                            consumed_any = true;
                        }
                        ChordMatch::None => {}
                    }
                }
            }
        }
        if matched_event {
            // Drop immediately following Event::Text emitted for the consumed key press.
            if matches!(old.get(idx + 1), Some(egui::Event::Text(_))) {
                idx += 2;
            } else {
                idx += 1;
            }
            continue;
        }
        input.events.push(old[idx].clone());
        idx += 1;
    }
    (triggered, armed_prefix, consumed_any)
}

fn execute_shortcut_action(
    ctx: &egui::Context,
    state: &mut AppState,
    action: ShortcutAction,
    palette_toggle: &mut Option<CommandScope>,
) {
    match action {
        ShortcutAction::CommandCenter => *palette_toggle = Some(CommandScope::All),
        ShortcutAction::CommandCenterCommands => *palette_toggle = Some(CommandScope::Commands),
        ShortcutAction::CommandCenterFiles => *palette_toggle = Some(CommandScope::Files),
        ShortcutAction::NextAttention => sidebar::next_attention(state),
        ShortcutAction::NewWorkspace => state.open_new_agent_in_workspace(None),
        ShortcutAction::NewAgent => {
            let ws = state.selected_workspace_id.clone();
            state.open_new_agent_in_workspace(ws);
        }
        ShortcutAction::CloseTab => {
            if state.active_view == ActiveView::Browser {
                browser::close_active_tab(state);
            } else if let Some(cur) = state.selected_agent_id.clone() {
                state.ask_to_close_tab(&cur);
            }
        }
        ShortcutAction::SplitRight => {
            state.split_active(crate::tabs_layout::SplitAxis::Horizontal, None);
        }
        ShortcutAction::SplitDown => {
            state.split_active(crate::tabs_layout::SplitAxis::Vertical, None);
        }
        ShortcutAction::CloseSplitPane => {
            if let Some(pane) = state.split_layout.as_ref().map(|l| l.active_pane) {
                state.close_split_pane(pane);
            }
        }
        ShortcutAction::ToggleMaximizePane => {
            state.toggle_maximize_split_pane(None);
        }
        ShortcutAction::UnsplitAll => {
            state.unsplit_all(None);
        }
        ShortcutAction::NextSplitPane => {
            state.focus_next_split_pane(1);
        }
        ShortcutAction::PrevSplitPane => {
            state.focus_next_split_pane(-1);
        }
        ShortcutAction::ToggleBroadcast => {
            if state.broadcast.active {
                state.clear_broadcast();
                state.show_toast("Cleared multi-send");
            } else if state.is_split() {
                state.broadcast_to_split_panes();
            } else {
                state.broadcast_to_open_tabs();
            }
        }
        ShortcutAction::NewTabGroup => {
            if let Some(cur) = state.selected_agent_id.clone() {
                let gid = state.create_tab_group(Some(cur), None);
                if let Some(g) = state.tab_groups.get(&gid) {
                    state.show_toast(format!(
                        "Added to {}. Right-click the group to rename it.",
                        g.name
                    ));
                }
            }
        }
        ShortcutAction::FocusMode => {
            state.focus_mode = !state.focus_mode;
        }
        ShortcutAction::ZenMode => {
            state.toggle_zen_mode(ctx);
        }
        ShortcutAction::VibeMode => {
            state.toggle_vibe_mode(ctx);
        }
        ShortcutAction::QuickTerminal => {
            if quick_terminal::is_usable(state) {
                quick_terminal::toggle(ctx, state);
            }
        }
        ShortcutAction::ToggleSidebar => {
            state.focus_mode = false;
            state.show_left_sidebar = !state.show_left_sidebar;
        }
        ShortcutAction::ToggleExplorer => {
            state.focus_mode = false;
            state.show_right_explorer = !state.show_right_explorer;
            if state.show_right_explorer {
                state.sync_explorer_for_selected();
            }
        }
        ShortcutAction::FocusComposer => {
            state.focus_composer = true;
        }
        ShortcutAction::ToggleDictation => {
            state.toggle_dictation(ctx);
        }
        ShortcutAction::CycleTheme => {
            let next = state.theme.next();
            state.set_theme(ctx, next);
        }
        ShortcutAction::Stroll => {
            if motion::is_calm() {
                state.show_toast("No paseo in Zen mode");
            } else {
                stroll::open(ctx);
            }
        }
        ShortcutAction::OpenTasks => {
            if state.config.use_better_paseo_kanban() {
                if state.active_view == ActiveView::BetterPaseoTasks {
                    state.active_view = ActiveView::Conversation;
                } else {
                    state.open_view(ActiveView::BetterPaseoTasks);
                }
            }
        }
        ShortcutAction::OpenSettings => {
            if state.active_view == ActiveView::Settings {
                state.active_view = ActiveView::Conversation;
            } else {
                state.open_view(ActiveView::Settings);
            }
        }
    }
}

fn handle_shortcuts(ctx: &egui::Context, state: &mut AppState) {
    // Let the Settings Keyboard shortcuts recorder capture raw keys without firing app actions.
    if state.keybinding_recorder.is_some() {
        return;
    }
    if state.terminal_has_focus(ctx) {
        // Intercept terminal-safe split/zoom shortcuts and any user-remapped app shortcuts,
        // leaving unmapped shell chords (Ctrl+C, Ctrl+D, Ctrl+W, Ctrl+K, Ctrl+[, etc.) untouched.
        let modal_open = state.command_center.open
            || state.add_project.open
            || state.yolo_confirm_open
            || state.detach_confirm_agent.is_some()
            || state.loss_question.is_some()
            || state.account_dialog.is_some()
            || bug_reports::is_question_open(state)
            || browser::is_dialog_open(state)
            || explorer::is_diff_open(state)
            || media::is_lightbox_open(ctx)
            || mermaid::is_fullscreen_open(ctx)
            || crate::markdown::is_file_preview_open(ctx)
            || crate::plugin_aot::is_dialog_open(ctx)
            || stroll::is_open(ctx)
            || egui::Popup::is_any_open(ctx);
        if !modal_open {
            ctx.input_mut(|i| {
                if i.consume_key(Modifiers::COMMAND, Key::F) {
                    state.open_terminal_find_for_focused(ctx);
                } else if i.consume_key(Modifiers::SHIFT, Key::F3)
                    || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G)
                {
                    state.step_terminal_find_for_focused(ctx, false);
                } else if i.consume_key(Modifiers::NONE, Key::F3)
                    || i.consume_key(Modifiers::COMMAND, Key::G)
                {
                    state.step_terminal_find_for_focused(ctx, true);
                }
            });
        }
        if !modal_open && state.quick_terminal.open_id().is_none() {
            let split_visible = state.is_split_visible();
            let kanban_on = state.config.use_better_paseo_kanban();
            let qt_usable = quick_terminal::is_usable(state);
            let qt_overridden = state
                .config
                .keybindings
                .is_overridden(ShortcutAction::QuickTerminal);
            let close_split_default = !state
                .config
                .keybindings
                .is_overridden(ShortcutAction::CloseSplitPane);
            let has_selected_agent = state.selected_agent_id.is_some();
            let allowed = |action: ShortcutAction| match action {
                ShortcutAction::CloseSplitPane
                | ShortcutAction::ToggleMaximizePane
                | ShortcutAction::UnsplitAll
                | ShortcutAction::NextSplitPane
                | ShortcutAction::PrevSplitPane => split_visible,
                ShortcutAction::OpenTasks => kanban_on,
                ShortcutAction::QuickTerminal => qt_usable && qt_overridden,
                ShortcutAction::NewTabGroup => has_selected_agent,
                _ => true,
            };
            let (triggered, armed_prefix, _) =
                ctx.input_mut(|i| consume_keybinding_events(i, state, true, allowed));
            if armed_prefix {
                ctx.request_repaint_after(Duration::from_secs_f64(
                    crate::keybindings::CHORD_TIMEOUT_SECS,
                ));
            }
            let mut palette_toggle = None;
            for action in triggered {
                execute_shortcut_action(ctx, state, action, &mut palette_toggle);
            }
            if let Some(scope) = palette_toggle {
                state.restore_theme_preview(ctx);
                state.command_center.open_with_scope(scope);
            }
            // Keep legacy Ctrl+Alt+W alias for CloseSplitPane when default binding is active.
            if split_visible && close_split_default {
                ctx.input_mut(|i| {
                    if i.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::W)
                        && let Some(pane) = state.split_layout.as_ref().map(|l| l.active_pane)
                    {
                        state.close_split_pane(pane);
                    }
                });
            }
        }
        return;
    }
    if state.terminal_find_focused_slot(ctx).is_some() {
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                state.close_terminal_find_if_focused(ctx);
            } else if i.consume_key(Modifiers::COMMAND, Key::F) {
                state.open_terminal_find_for_focused(ctx);
            } else if i.consume_key(Modifiers::SHIFT, Key::F3)
                || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G)
            {
                state.step_terminal_find_for_focused(ctx, false);
            } else if i.consume_key(Modifiers::NONE, Key::F3)
                || i.consume_key(Modifiers::COMMAND, Key::G)
            {
                state.step_terminal_find_for_focused(ctx, true);
            }
        });
        return;
    }
    let editing = ctx.text_edit_focused();
    // egui has taken the focus by the time that Escape gets here.
    let was_editing = std::mem::replace(&mut state.was_editing, editing);
    let chord_pending = state.chord_state.is_pending();
    let has_shortcut_or_nav_key = ctx.input(|i| {
        i.events.iter().any(|ev| {
            matches!(
                ev,
                egui::Event::Key {
                    pressed: true,
                    modifiers,
                    key,
                    ..
                } if chord_pending
                    || modifiers.ctrl
                    || modifiers.command
                    || modifiers.alt
                    || is_function_key(*key)
                    || (state.dictation.is_recording() && *key == Key::Enter)
                    || matches!(
                        key,
                        Key::Escape
                            | Key::PageUp
                            | Key::PageDown
                            | Key::Home
                            | Key::End
                            | Key::ArrowUp
                            | Key::ArrowDown
                            | Key::Slash
                    )
            )
        })
    });
    if !has_shortcut_or_nav_key {
        ScrollKey::clear(ctx);
        return;
    }
    let mut finish_dictation = false;
    let mut cancel_dictation = false;
    let mut palette_toggle: Option<CommandScope> = None;
    let mut close_palette = false;
    let on_stroll = stroll::is_open(ctx);
    // A page can ask a question of its own.
    let has_dialog = !state.command_center.open && !on_stroll && ctx.memory(|m| m.top_modal_layer().is_some());
    // An open menu closes itself on Escape.
    let covered = has_dialog
        || state.add_project.open
        || state.manager.dictation.open
        || state.manager.rename_open
        || state.yolo_confirm_open
        || state.detach_confirm_agent.is_some()
        || state.loss_question.is_some()
        || state.account_dialog.is_some()
        || bug_reports::is_question_open(state)
        || browser::is_dialog_open(state)
        || (state.active_view == ActiveView::Settings && bug_reports::is_confirming(ctx))
        || (state.active_view == ActiveView::Skills && state.skills.pending.is_some())
        || explorer::is_diff_open(state)
        || media::is_lightbox_open(ctx)
        || mermaid::is_fullscreen_open(ctx)
        || crate::markdown::is_file_preview_open(ctx)
        || crate::plugin_aot::is_dialog_open(ctx)
        || (state.active_view == ActiveView::Processes && state.process_page.has_prompt());
    let overlay_open = covered
        || on_stroll
        || completions::is_open(ctx)
        || egui::Popup::is_any_open(ctx);
    let on_board = on_board(state);
    let slash_searches = !on_board && !editing;
    let search_escape = state.active_view == ActiveView::Settings
        && !state.dictation.is_recording()
        && !state.dictation.is_transcribing()
        && settings::search_wants_escape(ctx);
    // Its form goes from one question to the next with the keys for Back and Forward.
    let asks_questions = state.pending_permissions_for_selected().iter().any(|request| request.questions().is_some());

    let split_visible = state.is_split_visible();
    let kanban_on = state.config.use_better_paseo_kanban();
    let qt_usable = quick_terminal::is_usable(state);
    let qt_overridden = state
        .config
        .keybindings
        .is_overridden(ShortcutAction::QuickTerminal);
    let close_split_default = !state
        .config
        .keybindings
        .is_overridden(ShortcutAction::CloseSplitPane);
    let has_selected_agent = state.selected_agent_id.is_some();

    let allowed = |action: ShortcutAction| {
        if covered {
            return action == ShortcutAction::CycleTheme;
        }
        if on_stroll {
            return matches!(
                action,
                ShortcutAction::CycleTheme
                    | ShortcutAction::NextAttention
                    | ShortcutAction::CommandCenter
                    | ShortcutAction::CommandCenterCommands
            );
        }
        match action {
            ShortcutAction::CloseSplitPane
            | ShortcutAction::ToggleMaximizePane
            | ShortcutAction::UnsplitAll
            | ShortcutAction::NextSplitPane
            | ShortcutAction::PrevSplitPane => split_visible,
            ShortcutAction::OpenTasks => kanban_on,
            ShortcutAction::QuickTerminal => qt_usable && qt_overridden,
            ShortcutAction::NewTabGroup => has_selected_agent,
            _ => true,
        }
    };

    let mut triggered_actions = Vec::new();
    let mut armed_prefix = false;

    ctx.input_mut(|i| {
        let (matched, prefix, consumed) = consume_keybinding_events(i, state, false, allowed);
        if prefix {
            armed_prefix = true;
        }
        if consumed && !matched.iter().any(|a| {
            matches!(
                a,
                ShortcutAction::CommandCenter
                    | ShortcutAction::CommandCenterCommands
                    | ShortcutAction::CommandCenterFiles
            )
        }) {
            close_palette = true;
        }
        triggered_actions = matched;

        // The rest acts on what the dialog or the picture covers.
        if covered {
            return;
        }
        if slash_searches && take_slash(i) {
            palette_toggle = Some(CommandScope::All);
        }
        if on_stroll {
            return;
        }
        let events = i.events.len();
        if take_switcher_key(i, Modifiers::ALT | Modifiers::SHIFT) {
            state.step_switcher(-1);
        } else if take_switcher_key(i, Modifiers::ALT) {
            state.step_switcher(1);
        }
        if let Some(switcher) = &mut state.switcher {
            for (key, by) in [(Key::ArrowRight, 1), (Key::ArrowLeft, -1), (Key::ArrowDown, 4), (Key::ArrowUp, -4)] {
                if i.consume_key(Modifiers::ALT, key) {
                    switcher.step(by);
                }
            }
            if i.consume_key(Modifiers::ALT, Key::Escape) {
                state.switcher = None;
            }
        } else if state.active_view != ActiveView::Browser
            && !state.active_split_is_browser()
            && !state.command_center.open
            && (editing || !asks_questions)
        {
            // On a Mac, Option and an arrow move by a word.
            let modifiers = if cfg!(target_os = "macos") { Modifiers::MAC_CMD | Modifiers::CTRL } else { Modifiers::ALT };
            if i.consume_key(modifiers, Key::ArrowLeft) {
                state.step_workspace(-1);
            } else if i.consume_key(modifiers, Key::ArrowRight) {
                state.step_workspace(1);
            }
        }
        if state.dictation.is_recording()
            && !state.command_center.open
            && !overlay_open
            && i.consume_key(Modifiers::NONE, Key::Enter)
        {
            finish_dictation = true;
        }
        if state.active_view == ActiveView::Conversation && !state.command_center.open {
            find::take_keys(i, state);
        }
        // The first of each pair has more modifiers, so it goes first.
        if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab)
            || i.consume_key(Modifiers::CTRL, Key::PageUp)
        {
            tabs::step_tab(state, -1);
        }
        if i.consume_key(Modifiers::CTRL, Key::Tab) || i.consume_key(Modifiers::CTRL, Key::PageDown)
        {
            tabs::step_tab(state, 1);
        }
        // Legacy Ctrl+Alt+W alias for closing the active split pane when default binding is active.
        if state.is_split_visible()
            && close_split_default
            && i.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::W)
            && let Some(pane) = state.split_layout.as_ref().map(|l| l.active_pane)
        {
            state.close_split_pane(pane);
        }
        // Escape: topmost overlay first. It cancels a running agent only in Conversation with
        // nothing open.
        if !state.command_center.open
            && !overlay_open
            && !search_escape
            && i.consume_key(Modifiers::NONE, Key::Escape)
        {
            if state.dictation.is_recording() || state.dictation.is_transcribing() {
                cancel_dictation = true;
            } else if state.active_view == ActiveView::Conversation && find::close_bar(state) {
                // Only the bar closed.
            } else if state.block_details.is_some() {
                state.block_details = None;
            } else if !state.sidebar_filter.is_empty() {
                state.sidebar_filter.clear();
                state.sidebar_tree.mark_dirty();
            } else if on_board && better_paseo::deselect_task() {
                // Only the details closed.
            } else if state.active_view == ActiveView::AgentGraph && state.graph.view.step_back() {
                // Back from the past, or from the chosen agent.
            } else if state.active_view == ActiveView::Processes && state.process_page.step_back() {
                // Only the details of a figure closed.
            } else if state.active_view == ActiveView::Schedules && state.schedules.editor.is_some() {
                if !was_editing {
                    state.schedules.editor = None;
                }
            } else if state.active_view == ActiveView::Spydr && state.spydr.view.step_back() {
                // Back to the tree.
            } else if state.active_view != ActiveView::Conversation {
                if !was_editing {
                    state.active_view = ActiveView::Conversation;
                }
            } else if let Some(id) = state.selected_agent_id.clone()
                && state.agents.get(&id).is_some_and(|a| a.snapshot.is_running())
            {
                state.stop_agent(id);
            }
        }
        // The message box would take these as a new line and a deleted word.
        if state.active_view == ActiveView::Conversation
            && !state.command_center.open
            && !overlay_open
            && state.waits_for_approval()
        {
            let keys = [(Modifiers::ALT, Key::Enter, true), (Modifiers::ALT | Modifiers::SHIFT, Key::Backspace, false)];
            for (modifiers, key, allow) in keys {
                // A key held down must not answer the next request too.
                let fresh = |e: &egui::Event| {
                    matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key)
                };
                let fresh = i.events.iter().any(fresh);
                if i.consume_key(modifiers, key) && fresh {
                    state.answer_approval(allow, i.time);
                }
            }
        }
        // Cmd/Ctrl+1..9 opens a visible workspace as the sidebar lists them, Alt+1..9 a tab
        let num_keys = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (idx, key) in num_keys.into_iter().enumerate() {
            if i.consume_key(Modifiers::ALT, key) {
                tabs::jump_to_tab(state, idx + 1);
            }
            if i.consume_key(Modifiers::COMMAND, key) {
                let mut tree = std::mem::take(&mut state.sidebar_tree);
                tree.ensure_fresh(state, state.use_builtin_nested_workspaces());
                let id = tree.jump_targets().nth(idx).map(ToOwned::to_owned);
                state.sidebar_tree = tree;
                match id {
                    Some(id) if state.workspaces.contains_key(&id) => state.select_workspace(id),
                    Some(id) => state.select_agent(id),
                    None => {}
                }
            }
        }
        // Keys listed in palette mirror its actions.
        if i.events.len() < events && palette_toggle.is_none() {
            close_palette = true;
        }
    });

    if armed_prefix {
        ctx.request_repaint_after(Duration::from_secs_f64(
            crate::keybindings::CHORD_TIMEOUT_SECS,
        ));
    }
    for action in triggered_actions {
        execute_shortcut_action(ctx, state, action, &mut palette_toggle);
    }

    if let Some(scope) = palette_toggle {
        if state.command_center.open && state.command_center.scope == scope {
            state.close_command_center(ctx);
        } else {
            state.restore_theme_preview(ctx);
            // A menu would stay open below the palette.
            egui::Popup::close_all(ctx);
            state.command_center.open_with_scope(scope);
        }
    } else if close_palette {
        state.close_command_center(ctx);
    }

    // A key that nothing on screen could use must not scroll what comes next.
    ScrollKey::clear(ctx);
    if !state.command_center.open
        && !overlay_open
        // The board moves its selection with the same keys.
        && !on_board
        && let Some(key) = ScrollKey::take(ctx)
    {
        key.set(ctx);
    }

    if cancel_dictation {
        state.cancel_dictation(ctx);
    } else if finish_dictation {
        state.finish_dictation(ctx);
    }
}

/// Takes the slash key and its text. What is typed after it goes to the palette in the same frame.
fn take_slash(input: &mut egui::InputState) -> bool {
    let pressed = input.consume_key(egui::Modifiers::NONE, egui::Key::Slash);
    if pressed && let Some(at) = input.events.iter().position(|e| matches!(e, egui::Event::Text(t) if t == "/")) {
        input.events.remove(at);
    }
    pressed
}

fn handle_file_drag_drop(ctx: &egui::Context, state: &mut AppState) {
    let terminal_target = state.active_terminal_id(Some(ctx));
    state.drain_wayland_dnd_events(terminal_target.clone());
    let hovering = state.wayland_dnd_hovering || ctx.input(|i| !i.raw.hovered_files.is_empty());
    if hovering {
        let p = state.palette;
        let is_remote = state.is_remote_host();
        let (icon, title, subtitle) = match (terminal_target.is_some(), is_remote) {
            (true, true) => (
                Icon::SquareTerminal,
                "Drop to upload to terminal",
                "Files upload to the remote host and insert their path",
            ),
            (true, false) => (
                Icon::SquareTerminal,
                "Drop to insert path",
                "Shell-escaped paths go into the active terminal",
            ),
            (false, true) => (
                Icon::Image,
                "Drop to upload and attach",
                "Files upload to the remote host for this conversation",
            ),
            (false, false) => (
                Icon::Image,
                "Drop to attach",
                "Images and files go to the message box",
            ),
        };
        let screen = ctx.viewport_rect();
        egui::Area::new(egui::Id::unique("paseo_drop_overlay"))
            .order(egui::Order::Tooltip)
            .fixed_pos(screen.min)
            .interactable(false)
            .show(ctx, |ui| {
                ui.painter()
                    .rect_filled(screen, 0.0, Color32::from_black_alpha(140));
                let center = screen.center().round();
                let rect = Rect::from_center_size(center, Vec2::new(360.0, 132.0));
                ui.painter().rect(
                    rect,
                    CornerRadius::same(12),
                    p.surface1,
                    Stroke::new(1.0, p.border_accent),
                    StrokeKind::Inside,
                );
                let icon_at = Pos2::new(center.x, rect.top() + 40.0);
                paint_icon(ui, icon, icon_at, 24.0, p.accent_bright);
                ui.painter().text(
                    Pos2::new(center.x, rect.top() + 76.0),
                    Align2::CENTER_CENTER,
                    title,
                    ui_font(Weight::Medium, 14.0),
                    p.foreground,
                );
                ui.painter().text(
                    Pos2::new(center.x, rect.top() + 98.0),
                    Align2::CENTER_CENTER,
                    subtitle,
                    ui_font(Weight::Regular, 12.0),
                    p.foreground_muted,
                );
            });
    }

    let dropped: Vec<_> = ctx.input(|i| {
        let files = i.raw.dropped_files.iter();
        files.map(|f| f.path().to_owned()).collect()
    });
    state.handle_dropped_paths_for_target(&dropped, terminal_target);
}

/// Shows the latest toast above `anchor`, fading in and out.
fn show_toast(ctx: &egui::Context, state: &mut AppState, anchor: Pos2) {
    const FADE: f32 = 0.15;
    let Some((ref message, created)) = state.toast else {
        return;
    };
    // Long enough to notice a slip and take it back.
    let lifetime = Duration::from_secs(if state.toast_undo.is_some() { 8 } else { 4 });
    let age = created.elapsed();
    if age >= lifetime {
        state.toast = None;
        return;
    }
    let remaining = (lifetime - age).as_secs_f32();
    let opacity = (age.as_secs_f32() / FADE).min(remaining / FADE).min(1.0);
    if opacity < 1.0 {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(Duration::from_secs_f32(remaining - FADE));
    }
    let p = state.palette;
    let mut undo = false;
    egui::Area::new(egui::Id::unique("paseo_toast"))
        .order(egui::Order::Tooltip)
        .interactable(state.toast_undo.is_some())
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            ui.set_opacity(opacity);
            let toast = egui::Frame::new()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0, p.surface2.blend(p.border_accent)))
                .corner_radius(CornerRadius::same(8))
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    let text = RichText::new(message).size(ui_px(13.0)).color(p.foreground);
                    if state.toast_undo.is_none() {
                        ui.add(egui::Label::new(text).selectable(true));
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.set_min_height(ui_row(CONTROL_HEIGHT));
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.add(egui::Label::new(text).selectable(false));
                        undo = TextButton::new(ButtonKind::Secondary, "Undo").show(ui, &p).clicked();
                    });
                });
            if let Some(g) = p.glass {
                glass::paint_glass_overlay_chrome(ui.painter(), toast.response.rect, 8.0, g, 0.9);
            }
        });
    if undo && let Some(workspace_id) = state.toast_undo.take() {
        state.undo_archive(workspace_id);
    }
}

/// Shows a compact status pill while waiting for the second key of a multi-key chord.
fn show_chord_indicator(ctx: &egui::Context, state: &AppState, anchor: Pos2) {
    let Some(label) = state.chord_state.pending_label() else {
        return;
    };
    let p = state.palette;
    let pos = if state.toast.is_some() {
        anchor - Vec2::new(0.0, ui_row(44.0))
    } else {
        anchor
    };
    egui::Area::new(egui::Id::unique("paseo_chord_indicator"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0, p.accent.gamma_multiply(0.65)))
                .corner_radius(CornerRadius::same(8))
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let icon_pos = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover()).0.center();
                        paint_icon(ui, Icon::KeyRound, icon_pos, 14.0, p.accent_bright);
                        ui.label(
                            RichText::new(format!("Waiting for next key: {label}"))
                                .size(ui_px(12.5))
                                .color(p.foreground),
                        );
                    });
                });
            if let Some(g) = p.glass {
                glass::paint_glass_overlay_chrome(ui.painter(), frame.response.rect, 8.0, g, 0.9);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::protocol::{AgentSnapshot, TimelineItem};
    use crate::state::{AgentEntry, AgentTimeline};
    use crate::theme::ThemeKind;

    pub fn test_ctx_and_state() -> (egui::Context, AppState) {
        let ctx = egui::Context::default();
        accept_slow_clicks(&ctx);
        let tr = fastframe_text::detect();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            tr,
            None,
            AppConfig::default(),
        );
        let snap = AgentSnapshot {
            id: "agent-0".into(),
            provider: "claude".into(),
            cwd: "/tmp/repo".into(),
            status: "running".into(),
            title: Some("Running task".into()),
            ..Default::default()
        };
        state
            .agents
            .insert(snap.id.clone(), AgentEntry::from_snapshot(snap, None));
        state.rebuild_sorted_agents();
        state.select_agent("agent-0".into());
        (ctx, state)
    }

    #[test]
    fn attention_preview_shows_only_the_first_error_line() {
        let (ctx, mut state) = test_ctx_and_state();
        let snap = AgentSnapshot {
            id: "failure".into(),
            cwd: "/tmp/repo".into(),
            title: Some("Lint".into()),
            status: "error".into(),
            last_error: Some("\n  Missing config\nstack trace".into()),
            ..Default::default()
        };
        state.agents.insert(snap.id.clone(), AgentEntry::from_snapshot(snap, None));
        state.rebuild_sorted_agents();
        state.inbox_open = true;
        run_pass(&ctx, &mut state, Vec::new());
        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let labels: Vec<_> = shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        }).collect();
        assert!(labels.contains(&"Missing config"));
        assert!(!labels.iter().any(|label| label.contains("stack trace")));
    }

    #[test]
    fn attention_shortcut_keeps_the_previous_draft() {
        let (ctx, mut state) = test_ctx_and_state();
        state.composer_text = "unsent".into();
        for (id, status) in [("done", "idle"), ("failure", "error")] {
            let snap = AgentSnapshot {
                id: id.into(),
                cwd: "/tmp/repo".into(),
                status: status.into(),
                requires_attention: Some(true),
                ..Default::default()
            };
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.inbox_open = true;
        state.working_open = true;
        run_pass(&ctx, &mut state, press_with(Key::I, Modifiers::COMMAND | Modifiers::SHIFT));
        assert_eq!(state.selected_agent_id.as_deref(), Some("failure"));
        state.select_agent("agent-0".into());
        assert_eq!(state.composer_text, "unsent");
    }

    #[test]
    fn workspace_restores_the_panel_and_preview() {
        let (_, mut state) = test_ctx_and_state();
        state.sync_explorer_for_selected();
        state.explorer.active_tab = crate::state::ExplorerTab::Files;
        state.explorer.preview_path = Some("notes.txt".into());
        state.agents.get_mut("agent-0").unwrap().snapshot.cwd = "/tmp/other".into();
        state.sync_explorer_for_selected();
        assert!(state.explorer.preview_path.is_none());
        state.explorer.active_tab = crate::state::ExplorerTab::Changes;
        state.agents.get_mut("agent-0").unwrap().snapshot.cwd = "/tmp/repo".into();
        state.sync_explorer_for_selected();
        assert_eq!(state.explorer.active_tab, crate::state::ExplorerTab::Files);
        assert_eq!(state.explorer.preview_path.as_deref(), Some("notes.txt"));
    }

    #[test]
    fn browser_automation_tabs_preserve_workspace_view_and_browser_selection() {
        use crate::browser::{BrowserEvent, BrowserTabSummary};

        let (ctx, mut state) = test_ctx_and_state();
        let (events, receiver) = crossbeam_channel::unbounded();
        state.attach_browser(None, Some(receiver));
        let tab = |id: &str| BrowserTabSummary {
            browser_id: id.into(),
            ..BrowserTabSummary::default()
        };

        events.send(BrowserEvent::TabsChanged(vec![tab("first")])).unwrap();
        state.poll_browser_events(&ctx);
        assert_eq!(state.active_view, ActiveView::Conversation);

        state.open_browser_view();
        events.send(BrowserEvent::TabsChanged(vec![tab("first"), tab("background")])).unwrap();
        state.poll_browser_events(&ctx);
        assert_eq!(state.browser.selected_tab_id.as_deref(), Some("first"));
        assert_eq!(state.browser.tabs.len(), 2);

        events.send(BrowserEvent::TabActivated("background".into())).unwrap();
        state.poll_browser_events(&ctx);
        assert_eq!(state.browser.selected_tab_id.as_deref(), Some("background"));
    }

    fn raw_input(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn space_hold_requires_an_empty_draft_and_continuous_press() {
        let (ctx, mut state) = test_ctx_and_state();
        state.focus_composer = true;
        run_pass(&ctx, &mut state, vec![]);
        let space = |pressed| egui::Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let frame = |now, events, state: &mut AppState| {
            let mut input = raw_input(events);
            input.time = Some(now);
            ctx.run_ui(input, |ui| render_app(ui, state)).textures_delta.clear();
        };
        frame(1.0, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        frame(1.2, vec![space(false)], &mut state);
        assert_eq!(state.composer_text, " ");
        frame(2.0, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        frame(4.1, vec![], &mut state);
        assert_eq!(state.composer_text, "  ");
        frame(4.2, vec![space(false)], &mut state);
        state.composer_text.clear();
        frame(5.0, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        frame(6.99, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        assert_eq!(state.composer_text, "  ");
        state.connection = ConnectionState::Connected(Default::default());
        frame(7.0, vec![], &mut state);
        assert!(state.composer_text.is_empty());
        assert!(matches!(state.space_hold, Some(SpaceHold::Held { .. })));
        frame(7.1, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        assert!(state.composer_text.is_empty());
        assert!(state.dictation.is_recording());
        frame(7.2, vec![space(false)], &mut state);
        assert!(!state.dictation.is_recording());
        assert!(state.space_hold.is_none());
    }

    #[test]
    fn space_hold_uses_the_configured_delay() {
        let (ctx, mut state) = test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.focus_composer = true;
        run_pass(&ctx, &mut state, vec![]);
        let space = |pressed| egui::Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let frame = |now, events, state: &mut AppState| {
            let mut input = raw_input(events);
            input.time = Some(now);
            ctx.run_ui(input, |ui| render_app(ui, state)).textures_delta.clear();
        };

        // Shorter configured delay (0.5 s).
        state.config.space_hold_dictation_delay_ms = 500;
        frame(1.0, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        frame(1.49, vec![], &mut state);
        assert!(matches!(state.space_hold, Some(SpaceHold::Waiting { .. })));
        assert!(!state.dictation.is_recording());
        frame(1.5, vec![], &mut state);
        assert!(state.composer_text.is_empty());
        assert!(matches!(state.space_hold, Some(SpaceHold::Held { .. })));
        assert!(state.dictation.is_recording());
        frame(1.6, vec![space(false)], &mut state);
        assert!(!state.dictation.is_recording());
        assert!(state.space_hold.is_none());

        // Longer configured delay (3.5 s).
        state.composer_text.clear();
        state.config.space_hold_dictation_delay_ms = 3500;
        frame(5.0, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        frame(7.5, vec![], &mut state);
        assert!(matches!(state.space_hold, Some(SpaceHold::Waiting { .. })));
        assert!(!state.dictation.is_recording());
        frame(8.49, vec![], &mut state);
        assert!(matches!(state.space_hold, Some(SpaceHold::Waiting { .. })));
        frame(8.5, vec![], &mut state);
        assert!(state.composer_text.is_empty());
        assert!(matches!(state.space_hold, Some(SpaceHold::Held { .. })));
        assert!(state.dictation.is_recording());
        frame(8.6, vec![space(false)], &mut state);
        assert!(!state.dictation.is_recording());
        assert!(state.space_hold.is_none());

        // Out-of-range configured delay (0 ms) clamps to the 0.2 s minimum.
        state.composer_text.clear();
        state.config.space_hold_dictation_delay_ms = 0;
        frame(12.0, vec![space(true), egui::Event::Text(" ".into())], &mut state);
        frame(12.19, vec![], &mut state);
        assert!(matches!(state.space_hold, Some(SpaceHold::Waiting { .. })));
        frame(12.2, vec![], &mut state);
        assert!(matches!(state.space_hold, Some(SpaceHold::Held { .. })));
        frame(12.3, vec![space(false)], &mut state);
        assert!(state.space_hold.is_none());
    }

    pub fn run_pass(ctx: &egui::Context, state: &mut AppState, events: Vec<egui::Event>) {
        let mut out = ctx.run_ui(raw_input(events), |ui| render_app(ui, state));
        out.textures_delta.clear();
    }

    #[test]
    fn settings_paints_only_visible_previews_and_reuses_them() {
        let (ctx, mut state) = test_ctx_and_state();
        state.open_view(ActiveView::Settings);
        let mut show = |height| {
            crate::pane::take_counts();
            let mut input = raw_input(Vec::new());
            input.screen_rect = Some(input.screen_rect.unwrap().with_max_y(height));
            let mut out = ctx.run_ui(input, |ui| render_app(ui, &mut state));
            out.textures_delta.clear();
            crate::pane::take_counts().get("Appearance painted").copied().unwrap_or(0)
        };
        for height in [460.0, 600.0, 460.0] {
            let count = show(height);
            assert!(count > 0 && count < ThemeKind::ALL.len() as u32, "{count} previews at height {height}");
            for _ in 0..6 {
                show(height);
            }
            assert_eq!(show(height), 0);
        }
    }

    #[test]
    fn a_preview_matches_fresh_paint_after_scrolling_or_changing_the_grid() {
        use crate::pane::{Changes, Panes, take_counts};
        let (ctx, state) = test_ctx_and_state();
        let mut panes = Panes::for_renderer();
        let mut paint = |x, y, width, bottom, theme, fresh: bool| {
            let mut changes = Changes::default();
            if fresh {
                changes.everything();
            }
            take_counts();
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| {
                flow::begin_pass(false);
                motion::begin_pass();
                panes.begin(&ctx, &state, std::mem::take(&mut changes));
                let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, 160.0));
                let mut grid = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                grid.set_clip_rect(ui.clip_rect().with_max_y(bottom));
                settings::theme_grid(&mut grid, &state.palette, &[theme], None);
                panes.end(&ctx);
            });
            out.textures_delta.clear();
            let paints = take_counts().get("Appearance painted").copied().unwrap_or(0);
            let triangles = ctx.tessellate(out.shapes, out.pixels_per_point).into_iter().map(|job| {
                let egui::epaint::Primitive::Mesh(mesh) = job.primitive else { panic!("expected a mesh") };
                (job.clip_rect, mesh)
            }).collect::<Vec<_>>();
            (paints, triangles)
        };
        let dark = ThemeKind::PaseoDark;
        for (x, y, width, bottom, theme) in [
            (10.0, 20.0, 420.0, 300.0, dark),
            (11.0, 20.0, 420.0, 300.0, dark),
            (11.0, 28.0, 420.0, 300.0, dark),
            (11.0, 28.0, 404.0, 300.0, dark),
            (11.0, 28.0, 404.0, 300.0, ThemeKind::Light),
            (11.0, 28.0, 404.0, 56.0, ThemeKind::Light),
        ] {
            let mut draw = |fresh| paint(x, y, width, bottom, theme, fresh);
            let (painted, first) = draw(false);
            assert_eq!(painted, u32::from(bottom == 300.0));
            let (_, fresh) = draw(true);
            assert!(first == fresh);
            for _ in 0..8 {
                draw(false);
            }
            let (painted, replay) = draw(false);
            assert_eq!(painted, 0);
            assert!(replay == fresh);
        }
    }

    #[test]
    fn composer_keeps_focus_across_idle_passes_while_agent_runs() {
        let (ctx, mut state) = test_ctx_and_state();
        state.focus_composer = true;
        run_pass(&ctx, &mut state, Vec::new());
        let focused = ctx.memory(|m| m.focused());
        assert!(focused.is_some(), "composer should gain focus");

        // Three idle passes with no input events while an agent is running.
        for _ in 0..3 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        assert_eq!(
            ctx.memory(|m| m.focused()),
            focused,
            "composer must retain focus across idle passes"
        );
    }

    #[test]
    fn dragging_a_sidebar_session_appends_its_reference_to_the_composer() {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.sidebar_show_agents = true;
        state.sidebar_grouping = crate::state::SidebarGrouping::Flat;
        let source = AgentSnapshot {
            id: "sidebar-source".into(),
            provider: "claude".into(),
            cwd: "/tmp/repo".into(),
            status: "idle".into(),
            title: Some("Source session".into()),
            ..Default::default()
        };
        state.agents.insert(source.id.clone(), AgentEntry::from_snapshot(source, None));
        state.rebuild_sorted_agents();
        state.sidebar_tree.mark_dirty();
        let row_top = tops_until_rest(&ctx, &mut state, "Source session")[0];
        let from = Pos2::new(80.0, row_top + 6.0);
        let to = ctx.read_response(composer::composer_id()).unwrap().rect.center();
        state.composer_text = "Compare with this".into();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for event in [
            egui::Event::PointerMoved(from),
            button(from, true),
            egui::Event::PointerMoved(to),
        ] {
            run_pass(&ctx, &mut state, vec![event]);
        }
        assert!(egui::DragAndDrop::has_payload_of_type::<composer::DraggedSession>(&ctx));
        assert_eq!(state.composer_text, "Compare with this");
        run_pass(&ctx, &mut state, vec![button(to, false)]);
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.selected_agent_id.as_deref(), Some("agent-0"));
        assert_eq!(
            state.composer_text,
            "Compare with this Paseo session \"Source session\" (agent ID: sidebar-source) "
        );
        assert!(ctx.memory(|m| m.has_focus(composer::composer_id())));

        for event in [
            egui::Event::PointerMoved(from),
            button(from, true),
            button(from, false),
        ] {
            run_pass(&ctx, &mut state, vec![event]);
        }
        assert_eq!(state.selected_agent_id.as_deref(), Some("sidebar-source"));
    }

    pub fn key_press(key: Key) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    }

    #[test]
    fn escape_clears_settings_search_and_keeps_it_ready_for_typing() {
        use crate::config::SettingsLevel;
        let (ctx, mut state) = test_ctx_and_state();
        state.active_view = ActiveView::Settings;
        state.config.settings_level = SettingsLevel::Simple;
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, press_with(Key::F, Modifiers::COMMAND));
        run_pass(&ctx, &mut state, vec![egui::Event::Text("sidebar".into())]);
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::Settings);
        run_pass(&ctx, &mut state, vec![egui::Event::Text("bubble".into())]);
        run_pass(&ctx, &mut state, key_press(Key::Enter));
        assert_eq!(state.config.settings_level, SettingsLevel::Standard);
    }

    #[test]
    fn escape_on_the_board_closes_the_details_first() {
        let (ctx, mut state) = test_ctx_and_state();
        state.active_view = ActiveView::BetterPaseoTasks;
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, key_press(Key::ArrowDown));
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::BetterPaseoTasks);
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::Conversation);
    }

    #[test]
    fn escape_leaves_the_schedule_form_before_the_page() {
        let (ctx, mut state) = test_ctx_and_state();
        state.active_view = ActiveView::Schedules;
        state.schedules.editor = Some(crate::state::ScheduleDraft { wants_focus: true, ..Default::default() });
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, Vec::new());
        assert!(ctx.text_edit_focused(), "the cursor starts in the task");

        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(state.schedules.editor.is_some(), "the first press only leaves the field");
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(state.schedules.editor.is_none());
        assert_eq!(state.active_view, ActiveView::Schedules);
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::Conversation);
    }

    #[test]
    fn escape_answers_the_question_of_a_page_and_keeps_the_page() {
        let (ctx, mut state) = test_ctx_and_state();
        settings::open_local_daemon_section();
        state.active_view = ActiveView::Settings;
        run_pass(&ctx, &mut state, Vec::new());
        state.daemon_control.ask_confirm(settings::daemon_control::ConfirmAction::Stop);
        run_pass(&ctx, &mut state, Vec::new());

        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(!state.daemon_control.has_modal());
        assert_eq!(state.active_view, ActiveView::Settings);
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::Conversation);
    }

    #[test]
    fn escape_closes_a_linked_document_and_nothing_behind_it() {
        let (ctx, mut state) = test_ctx_and_state();
        state.active_view = ActiveView::BetterPaseoTasks;
        let missing = std::env::temp_dir().join("tpui-no-such-document.md");
        crate::markdown::request_file_preview(&ctx, missing);
        run_pass(&ctx, &mut state, Vec::new());
        assert!(crate::markdown::is_file_preview_open(&ctx), "a missing file says so in the document");

        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(!crate::markdown::is_file_preview_open(&ctx));
        assert_eq!(state.active_view, ActiveView::BetterPaseoTasks);
    }

    #[test]
    fn the_palette_closes_an_open_menu() {
        let (ctx, mut state) = test_ctx_and_state();
        egui::Popup::open_id(&ctx, egui::Id::new("a menu"));
        let ctrl_k = egui::Event::Key {
            key: Key::K,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let raw = raw_input(vec![egui::Event::ModifiersChanged(Modifiers::COMMAND), ctrl_k]);
        let output = ctx.run_ui(raw, |ui| handle_shortcuts(ui.ctx(), &mut state));
        output.drop_without_applying_deltas();
        assert!(state.command_center.open);
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn slash_opens_the_palette_only_outside_text_fields() {
        let slash = || {
            let mut events = key_press(Key::Slash);
            events.push(egui::Event::Text("/".into()));
            events
        };
        let (ctx, mut state) = test_ctx_and_state();
        state.focus_composer = true;
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, slash());
        assert!(!state.command_center.open);
        assert_eq!(state.composer_text, "/");

        ctx.memory_mut(|m| m.surrender_focus(composer::composer_id()));
        run_pass(&ctx, &mut state, slash());
        run_pass(&ctx, &mut state, Vec::new());
        assert!(state.command_center.open);
        assert_eq!(state.command_center.scope, CommandScope::All);
        assert_eq!(state.command_center.query, "", "the key itself is not searched for");
        state.close_command_center(&ctx);
        run_pass(&ctx, &mut state, Vec::new());
        ctx.memory_mut(|m| m.surrender_focus(composer::composer_id()));
        run_pass(&ctx, &mut state, [slash(), vec![egui::Event::Text("re".into())]].concat());
        assert_eq!(state.command_center.query, "re", "letters typed right after it are kept");
        state.command_center.query.clear();
        assert_eq!(state.composer_text, "/");

        run_pass(&ctx, &mut state, slash());
        assert!(state.command_center.open);
        assert_eq!(state.command_center.query, "/");

        let (ctx, mut state) = test_ctx_and_state();
        state.active_view = ActiveView::BetterPaseoTasks;
        state.focus_composer = false;
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, slash());
        assert!(!state.command_center.open);
        assert!(ctx.text_edit_focused(), "the board's filter has the focus");
    }

    #[test]
    fn the_board_shows_its_slash_key_only_while_the_filter_waits() {
        let (ctx, mut state) = test_ctx_and_state();
        assert_eq!(palette_keys(&state), "Ctrl+K or /");
        state.active_view = ActiveView::BetterPaseoTasks;
        state.focus_composer = false;
        assert_eq!(palette_keys(&state), "Ctrl+K", "`/` goes to the filter here");
        run_pass(&ctx, &mut state, Vec::new());
        // The list of shortcuts names it as well.
        let shows_key = |state: &mut AppState| {
            let (shapes, _) = shapes_and_page(state, &ctx);
            let is_key = |s: &&egui::epaint::ClippedShape| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "/");
            shapes.iter().filter(is_key).count() == 2
        };
        assert!(shows_key(&mut state));
        run_pass(&ctx, &mut state, key_press(Key::Slash));
        assert!(ctx.text_edit_focused());
        assert!(!shows_key(&mut state));
    }

    #[test]
    fn pages_start_at_the_same_left_edge() {
        type Show = fn(&mut Ui, &mut AppState);
        let pages: [(&str, Show); 9] = [
            ("Resources", processes::show_processes_screen),
            ("Statistics", statistics::show),
            ("Skills", skills::show),
            ("Cleanup", plugins::show_cleanup_screen),
            ("Subscriptions", plugins::show_subscriptions_screen),
            ("Aliases", plugins::show_aliases_screen),
            ("Schedules", schedules::show_schedules_screen),
            ("YOLO mode", plugins::show_yolo_screen),
            ("Agent arena", arena::show),
        ];
        let (ctx, mut state) = test_ctx_and_state();
        let lefts = pages.map(|(title, show)| {
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| show(ui, &mut state));
            out.textures_delta.clear();
            let left = out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == title => Some(text.pos.x.round()),
                _ => None,
            });
            left.unwrap_or_else(|| panic!("no title on {title}"))
        });
        assert_eq!(lefts, [lefts[0]; 9]);
    }

    #[test]
    fn escape_leaves_a_text_field_before_it_leaves_the_page() {
        let (ctx, mut state) = test_ctx_and_state();
        state.connection = ConnectionState::Connected(serde_json::from_str("{}").unwrap());
        state.active_view = ActiveView::Schedules;
        state.focus_composer = false;
        run_pass(&ctx, &mut state, Vec::new());
        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let hint = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Filter") => Some(t.visual_bounding_rect().center()),
            _ => None,
        });
        let pos = hint.expect("a filter");
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let modifiers = Modifiers::NONE;
            let click = egui::Event::PointerButton { pos, button, pressed, modifiers };
            run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(pos), click]);
        }
        run_pass(&ctx, &mut state, Vec::new());
        assert!(ctx.text_edit_focused());
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(!ctx.text_edit_focused());
        assert_eq!(state.active_view, ActiveView::Schedules);
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert_eq!(state.active_view, ActiveView::Conversation);
    }

    #[test]
    fn slash_works_on_the_empty_page_that_names_it() {
        let (ctx, mut state) = test_ctx_and_state();
        state.connection = ConnectionState::Connected(serde_json::from_str("{}").unwrap());
        state.selected_agent_id = None;
        state.focus_composer = false;
        run_pass(&ctx, &mut state, Vec::new());
        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let rows = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("press / to search") => Some(t.galley.rows.len()),
            _ => None,
        });
        assert_eq!(rows, Some(1), "the hint fits on one line");
        run_pass(&ctx, &mut state, key_press(Key::Slash));
        assert!(state.command_center.open);
    }

    #[test]
    fn a_tooltip_gives_each_of_its_keys_a_cap() {
        let ctx = egui::Context::default();
        let p = Palette::for_theme(ThemeKind::PaseoDark);
        let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| {
            widgets::tooltip_text(ui, &p, "Command palette", Some("Ctrl+K or /"));
        });
        out.textures_delta.clear();
        let texts: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        }).collect();
        assert_eq!(texts, ["Command palette", "Ctrl+K", "/"]);
    }

    #[test]
    fn a_click_that_opens_the_new_agent_page_leaves_the_focus_in_its_message() {
        let (ctx, mut state) = test_ctx_and_state();
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let button = |pressed| {
            vec![egui::Event::PointerButton {
                pos: Pos2::new(700.0, 300.0),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]
        };
        run_pass(&ctx, &mut state, button(true));
        state.active_view = ActiveView::NewWorkspace;
        run_pass(&ctx, &mut state, button(false));
        run_pass(&ctx, &mut state, vec![egui::Event::Text("Fix it".into())]);
        assert_eq!(state.new_workspace.prompt, "Fix it");
    }

    #[test]
    fn the_keys_pick_an_alias_from_the_list() {
        let (ctx, mut state) = test_ctx_and_state();
        for name in ["fix", "fmt", "ship"] {
            state.aliases.aliases.insert(name.into(), "Do it".into());
        }
        state.active_view = ActiveView::NewWorkspace;
        state.focus_composer = true;
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        run_pass(&ctx, &mut state, vec![egui::Event::Text("/f".into())]);
        run_pass(&ctx, &mut state, key_press(Key::ArrowDown));
        run_pass(&ctx, &mut state, key_press(Key::Enter));
        run_pass(&ctx, &mut state, vec![egui::Event::Text("it".into())]);
        assert_eq!(state.new_workspace.prompt, "/fmt it");
        assert_eq!(state.active_view, ActiveView::NewWorkspace);
    }

    fn press_with(key: Key, modifiers: Modifiers) -> Vec<egui::Event> {
        vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
    }

    /// Three projects with a workspace each, "w0" to "w2", in the order of their names.
    fn state_with_workspaces() -> (egui::Context, AppState) {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.animate_interface = false;
        for n in 0..3 {
            let ws = crate::protocol::WorkspaceDescriptor {
                id: format!("w{n}"),
                project_id: Some(format!("p{n}")),
                project_display_name: Some(format!("Project {n}")),
                name: "Main".into(),
                // Sorted by age, the last project would come first.
                updated_at: Some(format!("2026-01-0{}T00:00:00Z", n + 1)),
                ..Default::default()
            };
            state.workspaces.insert(ws.id.clone(), ws);
        }
        state.rebuild_sorted_workspaces();
        run_pass(&ctx, &mut state, Vec::new());
        (ctx, state)
    }

    #[test]
    fn keys_and_mouse_buttons_go_through_the_visited_workspaces() {
        let (ctx, mut state) = state_with_workspaces();
        for key in [Key::Num1, Key::Num2, Key::Num3] {
            run_pass(&ctx, &mut state, press_with(key, Modifiers::COMMAND));
        }
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w2"), "Ctrl+3 opens the third row");
        run_pass(&ctx, &mut state, press_with(Key::ArrowLeft, Modifiers::ALT));
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w1"));
        let press = |button| {
            let pos = Pos2::new(600.0, 300.0);
            vec![egui::Event::PointerButton { pos, button, pressed: true, modifiers: Modifiers::NONE }]
        };
        run_pass(&ctx, &mut state, press(egui::PointerButton::Extra1));
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w0"));
        run_pass(&ctx, &mut state, press(egui::PointerButton::Extra2));
        run_pass(&ctx, &mut state, press_with(Key::ArrowRight, Modifiers::ALT));
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w2"));
    }

    #[test]
    fn letting_go_of_alt_opens_the_chosen_card() {
        let (ctx, mut state) = state_with_workspaces();
        for id in ["w0", "w1", "w2"] {
            state.select_workspace(id.into());
            run_pass(&ctx, &mut state, Vec::new());
        }
        let hold = |state: &mut AppState, mut events: Vec<egui::Event>, modifiers: Modifiers| {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let input = egui::RawInput { focused: true, ..raw_input(events) };
            ctx.run_ui(input, |ui| render_app(ui, state)).textures_delta.clear();
        };
        let text = state.composer_text.clone();
        let mut press = press_with(Key::Q, Modifiers::ALT);
        press.push(egui::Event::Text("q".into()));
        hold(&mut state, press.clone(), Modifiers::ALT);
        assert_eq!(state.switcher.as_ref().map(|s| (s.ids.join(" "), s.at)), Some(("w2 w1 w0".into(), 1)));
        hold(&mut state, press, Modifiers::ALT);
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w2"), "it waits for Alt");
        hold(&mut state, Vec::new(), Modifiers::NONE);
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w0"));
        assert!(state.switcher.is_none());
        assert_eq!(state.composer_text, text);

        hold(&mut state, press_with(Key::Q, Modifiers::ALT), Modifiers::ALT);
        hold(&mut state, press_with(Key::Escape, Modifiers::ALT), Modifiers::ALT);
        hold(&mut state, Vec::new(), Modifiers::NONE);
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w0"), "Escape cancels");
    }

    #[test]
    fn the_sweep_puts_off_what_is_kept() {
        let (ctx, mut state) = state_with_workspaces();
        state.open_view(ActiveView::Sweep);
        run_pass(&ctx, &mut state, Vec::new());
        ctx.memory_mut(|m| m.stop_text_input());
        assert_eq!(state.quiet_workspaces().len(), 3);
        run_pass(&ctx, &mut state, press_with(Key::K, Modifiers::NONE));
        assert_eq!(state.quiet_workspaces().len(), 2);
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, press_with(Key::S, Modifiers::NONE));
        assert_eq!((state.quiet_workspaces().len(), state.workspaces.len()), (1, 3));
    }

    #[test]
    fn enter_on_the_map_opens_the_first_match() {
        let (ctx, mut state) = state_with_workspaces();
        state.open_view(ActiveView::Map);
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, vec![egui::Event::Text("project 1".into())]);
        run_pass(&ctx, &mut state, press_with(Key::Enter, Modifiers::NONE));
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w1"));
        assert_eq!(state.active_view, ActiveView::Conversation);
    }

    #[test]
    fn the_keyboard_answers_a_request_once_it_was_on_screen_for_a_moment() {
        let (ctx, mut state) = state_with_tabs(1);
        let id = state.selected_agent_id.clone().unwrap();
        let requests = serde_json::from_value(serde_json::json!([
            { "id": "r1", "name": "Bash", "kind": "tool", "title": "One" },
            { "id": "r2", "name": "Bash", "kind": "tool", "title": "Two" },
            { "id": "r3", "name": "Bash", "kind": "tool", "title": "Three" }
        ]));
        state.agents.get_mut(&id).unwrap().snapshot.pending_permissions = requests.unwrap();
        state.timelines.entry(id.clone()).or_insert_with(|| AgentTimeline::new(&id)).loaded = true;
        let mut time = 1.0;
        let mut pass = |state: &mut AppState, wait: f64, events: Vec<egui::Event>| {
            time += wait;
            let input = egui::RawInput { time: Some(time), ..raw_input(events) };
            let mut out = ctx.run_ui(input, |ui| render_app(ui, state));
            out.textures_delta.clear();
            state.pending_permissions_for_selected().iter().map(|r| r.id.clone()).collect::<Vec<_>>()
        };
        let allow = || press_with(Key::Enter, Modifiers::ALT);
        let release = || {
            vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::ALT,
            }]
        };
        pass(&mut state, 0.1, Vec::new());
        assert_eq!(["r1", "r2", "r3"], pass(&mut state, 0.1, allow()).as_slice(), "it only just appeared");
        pass(&mut state, 1.0, release());
        assert_eq!(["r2", "r3"], pass(&mut state, 0.1, allow()).as_slice());
        assert_eq!(["r2", "r3"], pass(&mut state, 1.0, allow()).as_slice(), "the key was held down");
        pass(&mut state, 0.1, release());
        let deny = press_with(Key::Backspace, Modifiers::ALT | Modifiers::SHIFT);
        assert_eq!(["r3"], pass(&mut state, 1.0, deny).as_slice());
        state.open_view(ActiveView::Settings);
        pass(&mut state, 1.0, allow());
        state.active_view = ActiveView::Conversation;
        assert_eq!(["r3"], pass(&mut state, 1.0, Vec::new()).as_slice(), "the card was not on screen");
    }

    #[test]
    fn a_dialog_keeps_the_keys_of_the_window_behind_it() {
        let (ctx, mut state) = state_with_tabs(3);
        let before = state.selected_agent_id.clone();
        state.open_add_project();
        run_pass(&ctx, &mut state, press_with(Key::Num2, Modifiers::COMMAND));
        assert_eq!(state.add_project.tab, crate::state::AddProjectTab::Clone);
        run_pass(&ctx, &mut state, press_with(Key::Num2, Modifiers::ALT));
        run_pass(&ctx, &mut state, press_with(Key::N, Modifiers::COMMAND));
        assert_eq!((&state.selected_agent_id, state.active_view), (&before, ActiveView::Conversation));
        state.add_project.open = false;

        state.command_center.open = true;
        run_pass(&ctx, &mut state, press_with(Key::N, Modifiers::COMMAND));
        assert!(!state.command_center.open, "the palette closes on a key it lists");
        assert_eq!(state.active_view, ActiveView::NewWorkspace);
    }

    #[test]
    fn a_changed_file_opens_over_the_window_and_keeps_its_keys() {
        use crate::diff_cache::with_explorer_state;
        let (ctx, mut state) = state_with_tabs(2);
        state.config.animate_interface = false;
        state.show_right_explorer = true;
        state.explorer.active_tab = crate::state::ExplorerTab::Changes;
        state.explorer.diff_loaded = true;
        let lines: Vec<_> = (0..200)
            .map(|n| serde_json::json!({ "type": "add", "content": format!("line {n}") }))
            .collect();
        let file = serde_json::json!({
            "path": "src/alpha.rs", "additions": 200, "deletions": 0,
            "hunks": [{ "oldStart": 1, "newStart": 1, "header": "@@ -1,0 +1,200 @@", "lines": lines }]
        });
        state.explorer.diff_files = vec![serde_json::from_value(file).unwrap()];
        state.explorer.rebuild_diff_index();
        let open = |state: &mut AppState| {
            with_explorer_state(explorer::view_id(), |view| view.selected_diff_file = Some("src/alpha.rs".into()));
            assert!(explorer::is_diff_open(state));
            for _ in 0..3 {
                run_pass(&ctx, state, Vec::new());
            }
        };
        let left_of = |state: &mut AppState, text: &str| {
            let (shapes, _) = shapes_and_page(state, &ctx);
            shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos.x),
                _ => None,
            })
        };
        state.focus_composer = true;
        run_pass(&ctx, &mut state, Vec::new());
        assert!(ctx.text_edit_focused());

        open(&mut state);
        let panel = 1280.0 - state.right_explorer_width;
        assert!(left_of(&mut state, "line 0").is_some_and(|x| x < panel), "the diff is wider than the panel");
        assert!(left_of(&mut state, "alpha.rs").is_some(), "the tree stays");
        let before = (state.selected_agent_id.clone(), state.composer_text.clone());
        let mut typed = key_press(Key::V);
        typed.push(egui::Event::Text("v".into()));
        run_pass(&ctx, &mut state, typed);
        run_pass(&ctx, &mut state, press_with(Key::N, Modifiers::COMMAND));
        assert_eq!((state.selected_agent_id.clone(), state.composer_text.clone()), before);
        assert_eq!(state.active_view, ActiveView::Conversation);
        assert!(with_explorer_state(explorer::view_id(), |view| view.reviewed_files.contains("src/alpha.rs")));

        run_pass(&ctx, &mut state, key_press(Key::End));
        run_pass(&ctx, &mut state, Vec::new());
        assert!(left_of(&mut state, "line 199").is_some(), "End scrolls the diff");

        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(!explorer::is_diff_open(&state));

        open(&mut state);
        let outside = Pos2::new(4.0, 4.0);
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(outside)]);
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let click = egui::Event::PointerButton { pos: outside, button, pressed, modifiers: Modifiers::NONE };
            run_pass(&ctx, &mut state, vec![click]);
        }
        assert!(!explorer::is_diff_open(&state), "a click outside closes it");
    }

    #[test]
    fn yolo_confirm_modal_blocks_shortcuts_and_closes_on_escape() {
        let (ctx, mut state) = state_with_tabs(2);
        let before = state.selected_agent_id.clone();
        state.request_toggle_yolo_mode();
        assert!(state.yolo_confirm_open);
        assert!(!state.yolo_mode);

        // Shortcuts behind the modal must not fire.
        run_pass(&ctx, &mut state, press_with(Key::N, Modifiers::COMMAND));
        assert_eq!((&state.selected_agent_id, state.active_view), (&before, ActiveView::Conversation));
        assert!(state.yolo_confirm_open);
        assert!(!state.yolo_mode);

        // Escape dismisses the warning without enabling YOLO mode.
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(!state.yolo_confirm_open);
        assert!(!state.yolo_mode);
    }

    #[test]
    fn setup_wizard_click_through_and_discard() {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.animate_interface = false;
        let original = state.config.clone();
        let click = |label: &str, state: &mut AppState| {
            let mut output = ctx.run_ui(raw_input(vec![]), |ui| render_app(ui, state));
            let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            }).unwrap_or_else(|| panic!("missing {label}"));
            output.textures_delta.clear();
            click_at(&ctx, state, pos);
        };
        state.config.setup_pending = true;
        state.setup = Some(Box::new(setup::Wizard::new(&state.config)));
        for name in ["Simple", "Continue", "Skip for now", "Skip for now", "Discard preferences"] {
            click(name, &mut state);
        }
        assert!(state.setup.is_none());
        assert_eq!(state.config, original);
        state.setup = Some(Box::new(setup::Wizard::new(&state.config)));
        for name in ["Expert", "Continue", "Skip for now", "Skip for now", "Workspace presets", "Multi-agent preset", "Continue", "Continue", "Review", "Edit", "Review", "Finish"] {
            click(name, &mut state);
        }
        assert!(state.setup.is_none());
        assert!(state.config.sidebar_show_agents && state.config.list_subagents);
        assert_eq!(state.config.settings_level, crate::config::SettingsLevel::Expert);
        assert_ne!(state.active_view, ActiveView::ImportSessions);

        let (mut state, mut sent) = crate::session_import::tests::connected(&["claude"]);
        state.active_view = ActiveView::Settings;
        state.config.builtin_plugin_uis.import_sessions = false;
        state.setup = Some(Box::new(setup::Wizard::new(&state.config)));
        for name in ["Continue", "Continue", "Skip for now", "Continue", "Continue", "Choose sessions", "Review"] {
            click(name, &mut state);
        }
        assert!(crate::session_import::tests::asks(&mut sent).is_empty());
        assert!(!state.config.builtin_plugin_uis.import_sessions);
        click("Finish", &mut state);
        assert_eq!(state.active_view, ActiveView::ImportSessions);
        run_pass(&ctx, &mut state, vec![]);
        let asks = crate::session_import::tests::asks(&mut sent);
        assert!(matches!(asks.as_slice(), [crate::ask::Ask::ImportableSessions { .. }]));
    }

    #[test]
    fn feature_tour_click_through_live_themes_and_relaunch() {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.animate_interface = false;
        state.config.theme = crate::theme::ThemeKind::PaseoDark;
        state.active_view = ActiveView::Settings;
        let click = |label: &str, state: &mut AppState| {
            let mut output = ctx.run_ui(raw_input(vec![]), |ui| render_app(ui, state));
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            output.textures_delta.clear();
            click_at(&ctx, state, pos);
        };

        // Re-open Feature tour from Settings header button, try Vista Aero, then discard.
        click("Feature tour", &mut state);
        assert!(state.setup.is_some());
        click("Windows Vista Aero", &mut state);
        click("Discard theme", &mut state);
        assert!(state.setup.is_none());
        assert_eq!(state.config.theme, crate::theme::ThemeKind::PaseoDark);

        // Re-open, switch to Liquid Glass, click another feature card, and save via Done.
        click("Feature tour", &mut state);
        click("macOS Liquid Glass", &mut state);
        click("Several agents", &mut state);
        click("Done", &mut state);
        assert!(state.setup.is_none());
        assert_eq!(state.config.theme, crate::theme::ThemeKind::LiquidGlass);

        // Re-open and transition into the full setup wizard, then skip cleanly.
        click("Feature tour", &mut state);
        click("Full setup wizard", &mut state);
        click("Skip setup", &mut state);
        assert!(state.setup.is_none());
    }

    fn click_at(ctx: &egui::Context, state: &mut AppState, pos: Pos2) {
        click_button(ctx, state, pos, egui::PointerButton::Primary);
    }

    fn click_button(ctx: &egui::Context, state: &mut AppState, pos: Pos2, button: egui::PointerButton) {
        run_pass(ctx, state, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            run_pass(ctx, state, vec![egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }]);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn notification_settings_select_each_mode() {
        use crate::config::AlertMode;

        let (ctx, mut state) = test_ctx_and_state();
        state.config.animate_interface = false;
        state.active_view = ActiveView::Settings;
        state.show_right_explorer = false;
        let choose = |label: &str, state: &mut AppState| {
            let (shapes, _) = shapes_and_page(state, &ctx);
            // The last one: "Standard" is also a level of the settings, further up.
            let pos = shapes.iter().rev().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            }).unwrap_or_else(|| panic!("missing {label}"));
            click_at(&ctx, state, pos);
        };
        choose("Notifications", &mut state);
        for mode in [AlertMode::Quiet, AlertMode::NeedsInput, AlertMode::Standard] {
            choose(mode.label(), &mut state);
            assert_eq!(state.config.alert_mode(), mode);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sidebar_bell_cycles_notification_modes() {
        use crate::config::AlertMode;

        let (ctx, mut state) = test_ctx_and_state();
        run_pass(&ctx, &mut state, Vec::new());
        let bell = Pos2::new(state.left_sidebar_width - 23.0, 820.0 - 78.0);
        for mode in [AlertMode::NeedsInput, AlertMode::Quiet, AlertMode::Standard] {
            click_at(&ctx, &mut state, bell);
            assert_eq!(state.config.alert_mode(), mode);
        }
    }

    #[test]
    fn sidebar_yolo_button_opens_warning_and_disables_directly_when_on() {
        let (ctx, mut state) = test_ctx_and_state();
        run_pass(&ctx, &mut state, Vec::new());

        // Bottom-left footer button next to restart/self-update (fifth from right edge of sidebar).
        let sidebar_w = state.left_sidebar_width - 1.0;
        let yolo_center = Pos2::new(sidebar_w - 8.0 - 12.0 - 4.0 * 25.0, 820.0 - 20.0);

        click_at(&ctx, &mut state, yolo_center);
        assert!(state.yolo_confirm_open, "clicking the bottom-left YOLO button should show the warning");
        assert!(!state.yolo_mode);

        // Confirm enabling, then clicking the footer button again turns YOLO mode off directly.
        state.enable_yolo_mode();
        run_pass(&ctx, &mut state, Vec::new());
        assert!(state.yolo_mode);

        click_at(&ctx, &mut state, yolo_center);
        assert!(!state.yolo_mode);
        assert!(!state.yolo_confirm_open);
    }

    #[test]
    fn the_foot_of_the_sidebar_shows_the_icons_of_compiled_plugins() {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.experimental_aot_plugins = true;
        let icon = |id: &str, badge: &str| {
            serde_json::json!({ "id": id, "tree": {
                "kind": "pill", "icon": "Zap", "label": id, "actionId": "p_0", "active": true,
                "badge": badge, "tone": "warning",
            } })
        };
        let yolo = serde_json::json!({ "footerIcons": [icon("yolo", "29m")] });
        state.aot_plugins.show_output("paseo-yolo", yolo.clone());
        let badge = |state: &mut AppState, text: &str| {
            run_pass(&ctx, state, Vec::new());
            shapes_and_page(state, &ctx).0.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos),
                _ => None,
            })
        };
        assert_eq!(badge(&mut state, "29m"), None, "the built-in switch is there instead");
        // The built-in switch unloaded the plugin.
        state.config.builtin_plugin_uis.yolo = false;
        state.aot_plugins.show_output("paseo-yolo", yolo);
        let at = badge(&mut state, "29m").expect("the plugin's icon");
        let inset = if titlebar::is_active(&state) { titlebar::RESIZE_BORDER } else { 0.0 };
        assert!(
            at.x < inset + state.left_sidebar_width - 100.0 && at.y > 780.0 - inset,
            "{at:?}"
        );

        // Icons without room stay away from the app's own buttons.
        let many: Vec<_> = (0..30).map(|n| icon(&format!("i{n}"), &format!("n{n}"))).collect();
        state.aot_plugins.show_output("many", serde_json::json!({ "footerIcons": many }));
        assert!(badge(&mut state, "n0").is_some());
        assert_eq!(badge(&mut state, "n29"), None);
        state.config.disabled_plugin_uis.insert("paseo-yolo".into());
        assert_eq!(badge(&mut state, "29m"), None);
    }

    #[test]
    fn the_sortie_pill_opens_the_workspace_tab_and_rejects_other_workspaces() {
        let (ctx, mut state) = test_ctx_and_state();
        state.show_right_explorer = false;
        state.config.experimental_aot_plugins = true;
        state.connection = ConnectionState::Connected(Default::default());
        state.selected_workspace_id = Some("selected".into());
        state.plugins.push(crate::plugins::PluginListItem {
            id: "sortie".into(),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });
        state.composer_text = "Keep this draft".into();
        let screen = |workspace, label| serde_json::json!({"screens": [{
            "id": "sessions", "workspaceScoped": true, "workspaceId": workspace,
            "tree": {"kind": "text", "text": label}
        }]});
        state.aot_plugins.show_output("sortie", screen("different", "Wrong sessions"));
        run_pass(&ctx, &mut state, Vec::new());
        let texts = |state: &mut AppState, name: &str| {
            shapes_and_page(state, &ctx).0.into_iter().find_map(|shape| match shape.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        assert!(state.sortie_available());
        assert!(
            texts(&mut state, "Sortie").is_none(),
            "idle Sortie must not render a composer pill"
        );
        state.handle_plugin_rpc_response(
            "sortie",
            "sessions.list",
            false,
            serde_json::json!({
                "workspace": { "id": "selected" },
                "pending": false,
                "snapshot": { "sessions": [{ "id": "s-1", "machine": "running" }] }
            }),
        );
        run_pass(&ctx, &mut state, Vec::new());
        let pill = texts(&mut state, "Sortie · 1 running").expect("the active Sortie composer pill");
        assert!(pill.x > state.left_sidebar_width && pill.y > 410.0, "{pill:?}");
        click_at(&ctx, &mut state, pill);
        assert!(state.show_right_explorer);
        assert_eq!(state.explorer.active_tab, crate::state::ExplorerTab::Sortie);
        assert_eq!(state.active_view, ActiveView::Conversation);
        assert_eq!(state.composer_text, "Keep this draft");
        assert_eq!(state.sortie_explorer_workspace(), Some("selected"));
        assert!(texts(&mut state, "Loading workspace sessions").is_some());
        assert!(texts(&mut state, "Wrong sessions").is_none());
        state.aot_plugins.show_output("sortie", screen("selected", "Workspace sessions"));
        state.changes.pane(crate::pane::Pane::Explorer);
        run_pass(&ctx, &mut state, Vec::new());
        assert!(texts(&mut state, "Workspace sessions").is_some());
    }

    #[test]
    fn the_yolo_warning_names_what_it_approves_at_once() {
        let (ctx, mut state) = test_ctx_and_state();
        let request = |id: &str, command: &str| {
            serde_json::from_value(serde_json::json!({
                "id": id, "name": "Bash", "kind": "tool", "title": "Run database migration",
                "detail": { "type": "shell", "command": command },
            }))
            .expect("request")
        };
        let entry = state.agents.get_mut("agent-0").expect("agent");
        entry.snapshot.pending_permissions = Some(vec![request("a", "psql -f 042.sql"), request("b", "rm -r old")]);
        state.yolo_confirm_open = true;
        let mut texts = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| show_yolo_confirm_modal(ui.ctx(), &mut state));
            out.textures_delta.clear();
            texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
        }
        for text in ["Approves now: Run database migration and 1 more", "psql -f 042.sql"] {
            assert!(texts.iter().any(|shown| shown == text), "{text} is missing in {texts:?}");
        }
    }

    #[test]
    fn a_palette_closed_by_a_click_opens_above_its_backdrop() {
        let (ctx, mut state) = test_ctx_and_state();
        let beside = Pos2::new(40.0, 500.0);
        state.command_center.open = true;
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(beside)]);
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let modifiers = Modifiers::NONE;
            let click = egui::Event::PointerButton { pos: beside, button, pressed, modifiers };
            run_pass(&ctx, &mut state, vec![click]);
        }
        assert!(!state.command_center.open);
        run_pass(&ctx, &mut state, Vec::new());
        state.command_center.open = true;
        for _ in 0..3 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let panel = egui::Id::unique("paseo_cmd_panel");
        let at = ctx.memory(|m| m.area_rect(panel)).expect("the palette").center();
        let top = ctx.memory(|m| m.layer_id_at(at));
        assert_eq!(top, Some(egui::LayerId::new(egui::Order::Foreground, panel)));
    }

    #[test]
    fn archiving_from_the_palette_takes_a_second_enter() {
        let (ctx, mut state) = test_ctx_and_state();
        state.command_center.open = true;
        state.command_center.query = "archive current agent".into();
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, key_press(Key::Enter));
        assert!(state.command_center.open && state.command_center.confirming);
        run_pass(&ctx, &mut state, key_press(Key::Enter));
        assert!(!state.command_center.open);
    }

    #[test]
    fn palette_live_previews_theme_and_reverts_on_escape() {
        let (ctx, mut state) = test_ctx_and_state();
        let original = state.theme;
        let original_surface = state.palette.surface0;
        let midnight_surface = crate::theme::Palette::for_theme(crate::theme::ThemeKind::Midnight).surface0;
        state.command_center.open_with_scope(CommandScope::Themes);
        state.command_center.query = "Midnight".into();
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.palette.surface0, midnight_surface);
        assert_eq!(state.theme, original, "preview must not alter saved theme");
        assert_eq!(state.config.theme, original, "preview must not alter config");
        assert!(state.shows_theme(original));
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(!state.command_center.open);
        assert_eq!(state.palette.surface0, original_surface);
        assert_eq!(state.theme, original);
        run_pass(&ctx, &mut state, Vec::new());
        let focused = ctx.memory(|m| m.focused());
        assert_eq!(focused, Some(composer::composer_id()), "closing returns focus to the message box");
    }

    #[test]
    fn a_panel_that_slides_in_leaves_no_gap_in_the_ground() {
        let (ctx, mut state) = test_ctx_and_state();
        run_pass(&ctx, &mut state, Vec::new());
        frames_until_rest(&ctx, &mut state);
        state.show_right_explorer = !state.show_right_explorer;
        let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, &mut state));
        out.textures_delta.clear();
        assert!(motion::is_moving());
        let window = ctx.viewport_rect();
        let covers = |s: &egui::epaint::ClippedShape| {
            matches!(&s.shape, egui::Shape::Rect(r) if r.fill == state.palette.surface_sidebar && r.rect == window)
                && s.clip_rect.contains_rect(window)
        };
        assert!(out.shapes.iter().any(covers));
    }

    #[test]
    fn a_running_agent_out_of_view_does_not_keep_the_window_busy() {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.show_cpu_use = false;
        let delay = |state: &mut AppState| {
            let mut delay = Duration::ZERO;
            for _ in 0..40 {
                let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
                out.textures_delta.clear();
                delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            delay
        };
        // The slowest pace of what moves, in a window that the user is not at.
        let pace = Duration::from_millis(45);
        assert!(delay(&mut state) <= pace, "its spinner is in view");
        state.open_view(ActiveView::Settings);
        state.show_left_sidebar = false;
        assert!(delay(&mut state) <= pace, "the one on its tab is");
        state.open_tabs.clear();
        pane::changed();
        // The second can be about to change.
        let longest = (0..5).map(|_| delay(&mut state)).max().expect("five");
        assert!(longest > pace && longest <= Duration::from_secs(1), "{longest:?}");
    }

    /// A state in which nothing but motion asks for frames.
    fn quiet() -> (egui::Context, AppState) {
        let (ctx, mut state) = test_ctx_and_state();
        for agent in state.agents.values_mut() {
            agent.snapshot.status = "idle".into();
        }
        state.frame_stats.show_hud = false;
        assert!(!state.has_any_running_agent());
        state.sync_theme(&ctx);
        run_pass(&ctx, &mut state, Vec::new());
        frames_until_rest(&ctx, &mut state);
        (ctx, state)
    }

    #[test]
    fn zen_mode_holds_a_busy_window_still_and_leaves_the_settings_alone() {
        type Drawn = Vec<(Rect, Vec<(Pos2, Color32)>)>;
        let (ctx, mut state) = test_ctx_and_state();
        state.config.show_cpu_use = false;
        state.frame_stats.show_hud = false;
        assert!(state.has_any_running_agent());
        let mut time = 100.0;
        let mut frame = |state: &mut AppState| -> (Drawn, Duration) {
            time += 0.1;
            let input = egui::RawInput { time: Some(time), ..raw_input(Vec::new()) };
            let mut out = ctx.run_ui(input, |ui| render_app(ui, state));
            out.textures_delta.clear();
            let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let drawn = ctx.tessellate(out.shapes, out.pixels_per_point).into_iter().filter_map(|p| match p.primitive {
                egui::epaint::Primitive::Mesh(m) => {
                    Some((p.clip_rect, m.vertices.iter().map(|v| (v.pos, v.color)).collect()))
                }
                _ => None,
            });
            (drawn.collect(), delay)
        };
        // A second that passes on the wall clock changes how long the agent has been at it, which slow
        // frames meet often. What moves differs in every pair.
        let mut is_still = |state: &mut AppState| {
            for _ in 0..40 {
                frame(state);
            }
            (0..20).any(|_| {
                let ((before, _), (after, delay)) = (frame(state), frame(state));
                before == after && delay > Duration::from_millis(33)
            })
        };
        assert!(!is_still(&mut state), "a spinner turns");
        state.config.zen_mode = true;
        assert!(is_still(&mut state));
        assert!(!motion::is_on() && state.config.animate_interface);
        assert!(state.vibe.is_potato());
        assert!(!ctx.global_style().visuals.text_cursor.blink);
        // A theme sets the style anew.
        state.set_theme(&ctx, theme::ThemeKind::Midnight);
        assert!(is_still(&mut state));
        assert!(!ctx.global_style().visuals.text_cursor.blink);
        state.config.zen_mode = false;
        assert!(!is_still(&mut state));
        assert!(motion::is_on() && !state.vibe.is_potato());
        assert!(ctx.global_style().visuals.text_cursor.blink);
    }

    #[test]
    fn a_key_and_a_button_turn_zen_mode_on_and_off() {
        let (ctx, mut state) = quiet();
        ctx.enable_accesskit();
        let button = |state: &mut AppState, name: &str| {
            state.changes.everything();
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
            out.textures_delta.clear();
            let update = out.platform_output.accesskit_update.take().expect("accessible names");
            let at = update.nodes.iter().find(|(_, node)| node.label().is_some_and(|label| label.starts_with(name)));
            let rect = at.unwrap_or_else(|| panic!("no button {name}")).1.bounds().expect("its place");
            Pos2::new((rect.x0 + rect.x1) as f32 * 0.5, (rect.y0 + rect.y1) as f32 * 0.5)
        };
        let on = button(&mut state, "Zen mode");
        click_at(&ctx, &mut state, on);
        assert!(state.config.zen_mode);
        let off = button(&mut state, "Leave Zen mode");
        assert_eq!(on, off, "the button stays in its place");
        click_at(&ctx, &mut state, off);
        assert!(!state.config.zen_mode);

        let keys = || press_with(Key::H, Modifiers::COMMAND | Modifiers::SHIFT);
        run_pass(&ctx, &mut state, keys());
        assert!(state.config.zen_mode);
        state.enter_vibe_mode(&ctx);
        run_pass(&ctx, &mut state, keys());
        assert!(!state.config.zen_mode && state.vibe.active, "it works in Vibe mode too");
    }

    #[test]
    fn zen_and_vibe_buttons_render_in_sidebar_footer_and_morph_vibe_in_place() {
        let (ctx, mut state) = quiet();
        state.config.animate_interface = false;
        ctx.enable_accesskit();

        let buttons_matching = |state: &mut AppState, prefix: &str| -> Vec<(String, Rect)> {
            state.changes.everything();
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
            out.textures_delta.clear();
            let update = out.platform_output.accesskit_update.take().expect("accessible names");
            update
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    let label = node.label()?;
                    let rect = node.bounds()?;
                    label.starts_with(prefix).then(|| {
                        (
                            label.to_owned(),
                            Rect::from_min_max(
                                Pos2::new(rect.x0 as f32, rect.y0 as f32),
                                Pos2::new(rect.x1 as f32, rect.y1 as f32),
                            ),
                        )
                    })
                })
                .collect()
        };

        let bar_top = titlebar::top_offset(&state);
        let inset = if titlebar::is_active(&state) { titlebar::RESIZE_BORDER } else { 0.0 };
        let sidebar_right = inset + state.left_sidebar_width;

        // With sidebar visible, both Zen and Vibe sit in the bottom-left sidebar footer, not the top bar.
        let zen_btns = buttons_matching(&mut state, "Zen mode");
        assert_eq!(zen_btns.len(), 1, "expected exactly one Zen button: {zen_btns:?}");
        let zen_rect = zen_btns[0].1;
        assert!(
            zen_rect.right() <= sidebar_right && zen_rect.top() > 750.0,
            "Zen button should be in bottom-left sidebar footer: {zen_rect:?}"
        );
        assert!(zen_rect.top() > bar_top + BAR_HEIGHT, "Zen button must not be in top bar");

        let vibe_btns = buttons_matching(&mut state, "Vibe mode");
        assert_eq!(vibe_btns.len(), 1, "expected exactly one Vibe button: {vibe_btns:?}");
        let vibe_rect = vibe_btns[0].1;
        assert!(
            vibe_rect.right() <= sidebar_right && vibe_rect.top() > 750.0,
            "Vibe button should be in bottom-left sidebar footer: {vibe_rect:?}"
        );
        assert!(vibe_rect.top() > bar_top + BAR_HEIGHT, "Vibe button must not be in top bar");

        // Clicking the footer Vibe button enters Vibe mode; minimizing morphs it in-place without duplication.
        click_at(&ctx, &mut state, vibe_rect.center());
        assert!(state.vibe.active);
        state.minimize_vibe_mode(&ctx);
        assert!(state.vibe.minimized);

        let min_vibe_btns = buttons_matching(&mut state, "Vibe mode");
        assert_eq!(
            min_vibe_btns.len(),
            1,
            "minimized Vibe orb must replace the static footer Vibe button without duplication: {min_vibe_btns:?}"
        );
        assert!(
            min_vibe_btns[0].0.starts_with("Vibe mode minimized"),
            "expected minimized dock orb label, got {:?}",
            min_vibe_btns[0].0
        );
        assert_eq!(
            min_vibe_btns[0].1.center(),
            vibe_rect.center(),
            "minimized Vibe orb should occupy the exact same footer slot"
        );

        // Exiting Vibe mode restores the static footer Vibe button in the same slot.
        state.exit_vibe_mode(&ctx);
        let restored_vibe_btns = buttons_matching(&mut state, "Vibe mode");
        assert_eq!(restored_vibe_btns.len(), 1);
        assert_eq!(restored_vibe_btns[0].1.center(), vibe_rect.center());

        // At minimum sidebar width (220 pt) with YOLO on, all 8 footer controls stay non-overlapping.
        state.left_sidebar_width = 220.0;
        let prefixes = [
            "Help and diagnostics",
            "Zen mode",
            "Vibe mode",
            "YOLO mode",
            "Restart",
            "Refresh",
            "Theme",
            "Settings",
        ];
        let rects: Vec<(&str, Rect)> = prefixes
            .iter()
            .map(|prefix| {
                let found = buttons_matching(&mut state, prefix);
                assert_eq!(found.len(), 1, "expected one footer button for {prefix}: {found:?}");
                (*prefix, found[0].1)
            })
            .collect();
        for pair in rects.windows(2) {
            assert!(
                pair[0].1.right() <= pair[1].1.left() + 0.5,
                "footer button {} ({:?}) overlaps {} ({:?}) at 220 pt sidebar width",
                pair[0].0,
                pair[0].1,
                pair[1].0,
                pair[1].1,
            );
        }
    }

    #[test]
    fn zen_and_vibe_fall_back_to_top_bar_when_sidebar_is_hidden() {
        let (ctx, mut state) = quiet();
        state.config.animate_interface = false;
        state.show_left_sidebar = false;
        ctx.enable_accesskit();

        let buttons_matching = |state: &mut AppState, prefix: &str| -> Vec<(String, Rect)> {
            state.changes.everything();
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
            out.textures_delta.clear();
            let update = out.platform_output.accesskit_update.take().expect("accessible names");
            update
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    let label = node.label()?;
                    let rect = node.bounds()?;
                    label.starts_with(prefix).then(|| {
                        (
                            label.to_owned(),
                            Rect::from_min_max(
                                Pos2::new(rect.x0 as f32, rect.y0 as f32),
                                Pos2::new(rect.x1 as f32, rect.y1 as f32),
                            ),
                        )
                    })
                })
                .collect()
        };

        let bar_top = titlebar::top_offset(&state);

        let zen_btns = buttons_matching(&mut state, "Zen mode");
        assert_eq!(zen_btns.len(), 1, "expected fallback Zen button in top bar: {zen_btns:?}");
        assert!(
            zen_btns[0].1.top() >= bar_top && zen_btns[0].1.bottom() <= bar_top + BAR_HEIGHT + 4.0,
            "fallback Zen button should be in top bar: {:?}",
            zen_btns[0].1
        );
        click_at(&ctx, &mut state, zen_btns[0].1.center());
        assert!(state.config.zen_mode);
        click_at(&ctx, &mut state, zen_btns[0].1.center());
        assert!(!state.config.zen_mode);

        let vibe_btns = buttons_matching(&mut state, "Vibe mode");
        assert_eq!(vibe_btns.len(), 1, "expected fallback Vibe button in top bar: {vibe_btns:?}");
        let vibe_rect = vibe_btns[0].1;
        assert!(
            vibe_rect.top() >= bar_top && vibe_rect.bottom() <= bar_top + BAR_HEIGHT + 4.0,
            "fallback Vibe button should be in top bar: {vibe_rect:?}"
        );

        // Minimizing Vibe while sidebar is hidden replaces the top-bar Vibe button with the dock orb in-place.
        state.enter_vibe_mode(&ctx);
        state.minimize_vibe_mode(&ctx);
        let min_vibe_btns = buttons_matching(&mut state, "Vibe mode");
        assert_eq!(
            min_vibe_btns.len(),
            1,
            "minimized Vibe orb must replace fallback top-bar Vibe button without duplication: {min_vibe_btns:?}"
        );
        assert!(min_vibe_btns[0].0.starts_with("Vibe mode minimized"));
        assert_eq!(min_vibe_btns[0].1.center(), vibe_rect.center());
    }

    #[test]
    fn top_bar_overview_toggle_works_with_wide_content_width() {
        let (ctx, mut state) = quiet();
        state.config.content_width = crate::config::ContentWidthPreset::Wide;
        state.config.show_overview = true;
        ctx.enable_accesskit();

        let find_top_bar_button = |state: &mut AppState, width: f32, name: &str| {
            state.changes.everything();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 820.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| render_app(ui, state));
            out.textures_delta.clear();
            let bar_top = titlebar::top_offset(state);
            let update = out.platform_output.accesskit_update.take().expect("accessible names");
            update.nodes.iter().find_map(|(_, node)| {
                let matches = node.label().is_some_and(|label| label == name);
                let rect = node.bounds()?;
                (matches && rect.y0 as f32 >= bar_top && rect.y1 as f32 <= bar_top + BAR_HEIGHT + 4.0)
                    .then(|| Pos2::new((rect.x0 + rect.x1) as f32 * 0.5, (rect.y0 + rect.y1) as f32 * 0.5))
            })
        };

        let hide_pos = find_top_bar_button(&mut state, 1280.0, "Hide overview")
            .expect("top-bar Hide overview button should render with Wide content width");
        click_at(&ctx, &mut state, hide_pos);
        assert!(!state.config.show_overview, "clicking Hide overview should disable show_overview");

        let show_pos = find_top_bar_button(&mut state, 1280.0, "Show overview")
            .expect("top-bar Show overview button should render when overview is hidden");
        assert_eq!(hide_pos, show_pos, "overview toggle button should stay in place");
        click_at(&ctx, &mut state, show_pos);
        assert!(state.config.show_overview, "clicking Show overview should re-enable show_overview");

        // Beside the explorer there is no room, so it opens over the conversation when asked.
        state.show_right_explorer = true;
        for _ in 0..40 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let over_pos = find_top_bar_button(&mut state, 1280.0, "Show overview")
            .expect("the card waits in a narrow view");
        click_at(&ctx, &mut state, over_pos);
        assert!(state.overview_over && state.config.show_overview);
        let close_pos = find_top_bar_button(&mut state, 1280.0, "Hide overview").expect("it closes again");
        click_at(&ctx, &mut state, close_pos);
        assert!(!state.overview_over && state.config.show_overview, "the setting stays");

        // On tiny viewports below the minimum width, the top-bar button hides cleanly.
        state.show_left_sidebar = false;
        state.show_right_explorer = false;
        assert!(
            find_top_bar_button(&mut state, 340.0, "Hide overview").is_none(),
            "overview toggle button should hide below minimum viewport width"
        );
    }

    fn card_left(out: &egui::FullOutput, state: &AppState) -> f32 {
        let card = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Rect(r) if r.fill == state.palette.surface0 && r.rect.area() > 1e5 => Some(r.rect.left()),
            _ => None,
        };
        out.shapes.iter().find_map(card).expect("the card is drawn")
    }

    #[test]
    fn a_panel_that_is_reversed_on_its_way_never_jumps() {
        let (ctx, mut state) = quiet();
        let frame = |state: &mut AppState| {
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
            out.textures_delta.clear();
            card_left(&out, state)
        };
        let open = frame(&mut state);
        state.show_left_sidebar = false;
        let mut at = frame(&mut state);
        assert!(at < open);
        let closed = CARD_MARGIN;
        let mut seen = vec![open, at];
        let mut step = at - open;
        for round in 0..12 {
            state.show_left_sidebar = round % 2 == 0;
            for _ in 0..1 + round % 3 {
                let next = frame(&mut state);
                seen.push(next);
                assert!((closed - 1.0..=open + 1.0).contains(&next), "past an end: {seen:?}");
                assert!((next - at - step).abs() < (open - closed) * 0.35, "a jerk: {seen:?}");
                (step, at) = (next - at, next);
            }
        }
        for theme in [ThemeKind::Light, ThemeKind::Midnight, ThemeKind::Light, ThemeKind::PaseoDark] {
            state.set_theme(&ctx, theme);
            run_pass(&ctx, &mut state, Vec::new());
            frame(&mut state);
            assert_eq!(state.palette.surface0, crate::theme::Palette::for_theme(theme).surface0);
        }
        assert!(frames_until_rest(&ctx, &mut state) < 40);
    }

    #[test]
    fn the_last_frame_of_motion_is_the_one_at_rest() {
        let steps: [fn(&egui::Context, &mut AppState); 4] = [
            |_, s| s.show_left_sidebar = false,
            |c, s| s.set_theme(c, ThemeKind::Light),
            |_, s| s.open_view(ActiveView::Schedules),
            |_, s| s.show_left_sidebar = true,
        ];
        let shapes = |ctx: &egui::Context, state: &mut AppState| {
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
            out.textures_delta.clear();
            let delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap();
            (out.shapes, delay)
        };
        let (ctx, mut state) = quiet();
        for (at, step) in steps.iter().enumerate() {
            step(&ctx, &mut state);
            let mut frames = 0;
            let last = loop {
                let (drawn, delay) = shapes(&ctx, &mut state);
                frames += 1;
                if !motion::is_moving() {
                    break drawn;
                }
                assert_eq!(delay, Duration::ZERO, "step {at}: a moving frame asks for the next");
            };
            assert!((3..60).contains(&frames), "step {at}: {frames} frames");
            state.config.animate_interface = false;
            shapes(&ctx, &mut state);
            let (still, delay) = shapes(&ctx, &mut state);
            assert!(delay > Duration::ZERO, "step {at}: rest asks for no frame");
            state.config.animate_interface = true;
            shapes(&ctx, &mut state);
            assert_eq!(last.len(), still.len(), "step {at}");
            for (a, b) in last.iter().zip(&still) {
                assert!(a == b, "step {at}: the last frame differs from rest");
            }
        }
    }

    #[test]
    fn replay_never_serves_a_moving_frame() {
        use crate::render_cache::render_frame;
        if std::env::var_os("TPUI_REPLAY").is_none() {
            return;
        }
        type Drawn = Vec<(Rect, Vec<(Pos2, Color32)>)>;
        let run = |animate: bool| -> Drawn {
            let (ctx, mut state) = quiet();
            state.config.animate_interface = animate;
            let mut time = 100.0;
            let mut frame = |state: &mut AppState| -> (bool, Drawn) {
                time += 1.0 / 120.0;
                let input = egui::RawInput { time: Some(time), ..raw_input(Vec::new()) };
                let out = render_frame(&ctx, input, state);
                let drawn = out.primitives.iter().filter_map(|p| match &p.primitive {
                    egui::epaint::Primitive::Mesh(m) => {
                        Some((p.clip_rect, m.vertices.iter().map(|v| (v.pos, v.color)).collect()))
                    }
                    _ => None,
                });
                (out.retained_hit, drawn.collect())
            };
            assert!((0..60).any(|_| frame(&mut state).0), "replay starts");
            state.show_left_sidebar = false;
            let mut moved = 0;
            let mut settled = None;
            for _ in 0..200 {
                let (hit, drawn) = frame(&mut state);
                assert!(!(hit && motion::is_moving()), "a moving frame was replayed");
                moved += usize::from(motion::is_moving());
                if hit {
                    settled = Some(drawn);
                    break;
                }
            }
            let drawn = settled.expect("replay comes back");
            assert_eq!(moved > 0, animate);
            drawn
        };
        assert!(run(true) == run(false), "the replayed frame is the one at rest");
    }

    /// Frames until UI stops requesting repaints.
    fn frames_until_rest(ctx: &egui::Context, state: &mut AppState) -> usize {
        (0..200).find(|_| {
            run_pass(ctx, state, Vec::new());
            !motion::is_moving()
        })
        .expect("motion ends")
    }

    #[test]
    fn a_theme_change_is_live_in_the_next_frame_and_its_curtain_ends() {
        let (ctx, mut state) = test_ctx_and_state();
        state.sync_theme(&ctx);
        run_pass(&ctx, &mut state, Vec::new());
        frames_until_rest(&ctx, &mut state);
        let paints = |out: &egui::FullOutput, fill: Color32| {
            let filled = |s: &egui::epaint::ClippedShape| {
                matches!(&s.shape, egui::Shape::Rect(r) if r.fill == fill && r.rect.area() > 1e5)
            };
            out.shapes.iter().any(filled)
        };
        // From dark to light the glyph atlas starts over.
        for theme in [ThemeKind::Midnight, ThemeKind::Light] {
            let old = state.palette.surface0;
            let card = crate::theme::Palette::for_theme(theme).surface0;
            state.set_theme(&ctx, theme);
            for (shown, other) in [(old, card), (card, old)] {
                let passes = ctx.cumulative_pass_nr();
                let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, &mut state));
                out.textures_delta.clear();
                assert_eq!(ctx.cumulative_pass_nr(), passes + 1, "the window is painted once per frame");
                assert!(paints(&out, shown) && !paints(&out, other), "a frame of {theme:?} mixes two themes");
                assert_eq!(out.viewport_output[&egui::ViewportId::ROOT].repaint_delay, Duration::ZERO);
            }
            assert_eq!(state.palette.surface0, card);
            assert!(motion::is_moving(), "the curtain of {theme:?} hangs");
            let frames = frames_until_rest(&ctx, &mut state);
            assert!((5..30).contains(&frames), "{frames} frames");
        }
    }

    #[test]
    fn a_theme_that_comes_without_input_waits_for_a_whole_frame() {
        let (ctx, mut state) = quiet();
        let old = state.palette.surface0;
        state.command_center.open_with_scope(CommandScope::Themes);
        state.command_center.query = "midnight".into();
        state.command_center.typed_at = Some(ctx.input(|i| i.time) + 1.0);
        let mut frame_until = |frames: usize, is: &dyn Fn(&AppState) -> bool| {
            let reached = (0..frames).any(|_| {
                run_pass(&ctx, &mut state, Vec::new());
                is(&state)
            });
            assert!(reached, "not within {frames} frames");
            state.command_center.typed_at = None;
        };
        frame_until(200, &|_| !pane::paints_whole() && !motion::is_moving());
        frame_until(3, &|state| state.palette.surface0 != old);
        assert!(pane::paints_whole(), "the curtain has holes where a panel was kept");
    }

    #[test]
    fn without_motion_every_change_is_done_in_one_frame() {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.animate_interface = false;
        run_pass(&ctx, &mut state, Vec::new());
        state.show_left_sidebar = false;
        state.set_theme(&ctx, ThemeKind::Midnight);
        state.open_view(ActiveView::Schedules);
        run_pass(&ctx, &mut state, Vec::new());
        assert!(!motion::is_moving());
    }

    #[test]
    fn a_click_lands_where_a_page_belongs_while_it_slides_in() {
        let (ctx, mut state) = test_ctx_and_state();
        for _ in 0..3 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        frames_until_rest(&ctx, &mut state);
        state.show_left_sidebar = false;
        run_pass(&ctx, &mut state, Vec::new());
        assert!(motion::is_moving());
        // The button that brings the sidebar back is at its place, whatever still moves.
        let left_inset = if titlebar::is_active(&state) { titlebar::RESIZE_BORDER } else { 0.0 };
        let at = Pos2::new(
            left_inset + ICON_COLUMN_X,
            titlebar::top_offset(&state) + (BAR_HEIGHT - 1.0) * 0.5,
        );
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let click = egui::Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
            run_pass(&ctx, &mut state, vec![click]);
        }
        assert!(state.show_left_sidebar);
    }

    #[test]
    fn palette_fits_a_300px_window() {
        let (ctx, mut state) = test_ctx_and_state();
        state.command_center.open_with_scope(CommandScope::All);
        let short = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 300.0))),
            ..Default::default()
        };
        for _ in 0..3 {
            let mut out = ctx.run_ui(short.clone(), |ui| render_app(ui, &mut state));
            out.textures_delta.clear();
        }
        let panel = egui::Id::unique("paseo_cmd_panel");
        let rect = ctx.memory(|m| m.area_rect(panel)).expect("the palette");
        assert!(rect.top() >= 0.0 && rect.bottom() <= 300.0, "palette rect {rect:?} overflows 300px");
    }

    #[test]
    fn palette_scope_shortcuts_open_directly_to_commands_and_files() {
        let (ctx, mut state) = test_ctx_and_state();
        run_pass(&ctx, &mut state, press_with(Key::K, Modifiers::COMMAND | Modifiers::SHIFT));
        assert!(state.command_center.open);
        assert_eq!(state.command_center.scope, CommandScope::Commands);
        run_pass(&ctx, &mut state, press_with(Key::P, Modifiers::COMMAND));
        assert!(state.command_center.open);
        assert_eq!(state.command_center.scope, CommandScope::Files);
        run_pass(&ctx, &mut state, press_with(Key::P, Modifiers::COMMAND));
        assert!(!state.command_center.open);
    }

    #[test]
    fn typing_after_a_starter_goes_on_behind_its_text() {
        let (ctx, mut state) = test_ctx_and_state();
        state.active_view = ActiveView::NewWorkspace;
        state.focus_composer = true;
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, &mut state));
        out.textures_delta.clear();
        let starter = out.shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == "Review my changes" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        });
        let pos = starter.expect("the page offers starters");
        for pressed in [true, false] {
            let click = egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(pos), click]);
        }
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, vec![egui::Event::Text(" Thanks".into())]);
        let prompt = &state.new_workspace.prompt;
        assert!(prompt.starts_with("Review my") && prompt.ends_with(" Thanks"), "{prompt}");
    }

    #[test]
    fn typing_after_a_quote_goes_on_behind_it() {
        let (ctx, mut state) = test_ctx_and_state();
        state.focus_composer = true;
        for _ in 0..3 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        better_paseo::insert_quote_into_composer(&mut state, "One line");
        run_pass(&ctx, &mut state, Vec::new());
        run_pass(&ctx, &mut state, vec![egui::Event::Text("Why?".into())]);
        assert_eq!(state.composer_text, "> One line\n\nWhy?");
    }

    fn state_with_tabs(count: usize) -> (egui::Context, AppState) {
        let (ctx, mut state) = test_ctx_and_state();
        for i in 0..count {
            let snap = AgentSnapshot {
                id: format!("tab-{i}"),
                provider: "claude".into(),
                title: Some(format!("A tab with a long title, number {i}")),
                ..Default::default()
            };
            state.agents.insert(snap.id.clone(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        for i in 0..count {
            state.select_agent(format!("tab-{i}"));
        }
        let first = state.workspace_tabs()[0].clone();
        state.select_agent(first);
        for _ in 0..30 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        (ctx, state)
    }

    #[test]
    fn rename_workspace_from_the_sidebar() {
        use crate::ask::RenameTarget;

        let (ctx, mut state) = state_with_workspaces();
        let top = tops_until_rest(&ctx, &mut state, "Project 1")[0];
        click_button(&ctx, &mut state, Pos2::new(80.0, top + 6.0), egui::PointerButton::Secondary);
        run_pass(&ctx, &mut state, vec![]);
        run_pass(&ctx, &mut state, vec![egui::Event::Text("Planning".into())]);
        run_pass(&ctx, &mut state, key_press(Key::Enter));
        assert_eq!(state.rename_drafts[&RenameTarget::Workspace("w1".into())], "Planning");
        assert_eq!(state.workspaces["w1"].display_name(), "Main");
    }

    #[test]
    fn rename_agent_from_an_inactive_tab_menu() {
        use crate::ask::{Ask, RenameTarget};
        use crate::client::{DaemonClientHandle, UiCommand};

        for vertical in [false, true] {
            let (ctx, mut state) = state_with_tabs(2);
            state.config.animate_interface = false;
            state.config.tabs_on_left = vertical;
            state.show_left_sidebar = false;
            let active = state.selected_agent_id.clone();
            let id = state.workspace_tabs()[1].clone();
            state.agents.get_mut(&id).unwrap().snapshot.title = Some("Original".into());
            let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
            let (_events, event_rx) = crossbeam_channel::unbounded();
            state.client = Some(DaemonClientHandle { cmd_tx, event_rx });
            let position = |state: &mut AppState, label: &str| {
                shapes_and_page(state, &ctx).0.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
                    _ => None,
                }).unwrap_or_else(|| panic!("missing {label} (vertical={vertical})"))
            };
            let open = |state: &mut AppState| {
                let pos = position(state, "Original");
                click_button(&ctx, state, pos, egui::PointerButton::Secondary);
                run_pass(&ctx, state, vec![]);
            };
            open(&mut state);
            run_pass(&ctx, &mut state, vec![egui::Event::Text("Discard".into())]);
            run_pass(&ctx, &mut state, key_press(Key::Escape));
            assert!(state.rename_drafts.is_empty());
            open(&mut state);
            run_pass(&ctx, &mut state, vec![egui::Event::Text("  Review  ".into())]);
            if vertical {
                let pos = position(&mut state, "Rename");
                click_at(&ctx, &mut state, pos);
            } else {
                run_pass(&ctx, &mut state, key_press(Key::Enter));
            }
            assert_eq!(state.selected_agent_id, active);
            assert_eq!(state.agents[&id].snapshot.display_title(), "Original");
            let asks: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok()).filter_map(|cmd| match cmd {
                UiCommand::Ask(ask @ Ask::Rename { .. }) => Some(ask),
                _ => None,
            }).collect();
            assert_eq!(asks, [Ask::Rename { target: RenameTarget::Agent(id), name: "Review".into() }]);
            state.take_answer(asks[0].clone(), Err("Denied".into()));
            assert!(state.toast.as_ref().unwrap().0.contains("Denied"));
            open(&mut state);
            position(&mut state, "Review");
        }
    }

    #[test]
    fn left_tab_layout_replaces_the_top_strip_only_when_the_workspace_sidebar_is_hidden() {
        let (ctx, mut state) = state_with_tabs(2);
        state.config.animate_interface = false;
        state.config.tabs_on_left = true;
        let tabs = state.workspace_tabs();
        for (i, id) in tabs.iter().enumerate() {
            state.agents.get_mut(id).unwrap().snapshot.title = Some(format!("Test tab {i}"));
        }

        let mut tab_positions = |sidebar_open| {
            state.show_left_sidebar = sidebar_open;
            let (shapes, page) = shapes_and_page(&mut state, &ctx);
            let positions = ["Test tab 0", "Test tab 1"].map(|label| {
                shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos),
                        _ => None,
                    })
                    .expect("tab title is visible")
            });
            (positions, page)
        };

        let ([first, second], page) = tab_positions(false);
        assert!(first.x < page.left() && second.x < page.left());
        assert!(first.y >= page.top() && second.y > first.y);

        let ([first, second], page) = tab_positions(true);
        let top = page.top() - BAR_HEIGHT;
        assert!(first.y >= top && first.y < page.top() && second.y >= top && second.y < page.top());
        assert!(second.x > first.x);
    }

    #[test]
    fn opening_the_only_tab_paints_no_fade_over_it() {
        let (ctx, mut state) = test_ctx_and_state();
        for _ in 0..12 {
            state.render_cache.invalidate();
            let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, &mut state));
            out.textures_delta.clear();
            let top = titlebar::top_offset(&state);
            let is_fade = |shape: &&egui::epaint::ClippedShape| match &shape.shape {
                egui::Shape::Mesh(mesh) => {
                    // A spinner is lower.
                    let bounds = mesh.calc_bounds();
                    bounds.top() >= top
                        && bounds.bottom() < top + BAR_HEIGHT
                        && bounds.height() > 20.0
                        && mesh.vertices.iter().any(|v| v.color != mesh.vertices[0].color)
                }
                _ => false,
            };
            assert_eq!(out.shapes.iter().filter(is_fade).count(), 0);
        }
    }

    /// Frame shapes and page outline rect.
    fn shapes_and_page(state: &mut AppState, ctx: &egui::Context) -> (Vec<egui::epaint::ClippedShape>, Rect) {
        state.render_cache.invalidate();
        let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
        out.textures_delta.clear();
        let expected_top = titlebar::top_offset(state) + BAR_HEIGHT;
        let page = out.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.corner_radius == CARD_RADIUS.into() && r.rect.top() == expected_top => {
                Some(r.rect)
            }
            _ => None,
        });
        (out.shapes, page.expect("the page has an outline"))
    }

    /// Y positions of `text` each frame until settled.
    fn tops_until_rest(ctx: &egui::Context, state: &mut AppState, text: &str) -> Vec<f32> {
        let mut tops = Vec::new();
        for _ in 0..200 {
            let (shapes, _) = shapes_and_page(state, ctx);
            tops.extend(shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    let at = shape.transform_after_tessellation * t.pos;
                    shape.clip_rect.contains(at + Vec2::splat(1.0)).then_some(at.y)
                }
                _ => None,
            }));
            if !motion::is_moving() {
                return tops;
            }
        }
        panic!("motion ends");
    }

    fn assert_glides(tops: &[f32]) {
        let way = tops[tops.len() - 1] - tops[0];
        assert!(way.abs() > 10.0 && tops.len() > 8, "{tops:?}");
        for step in tops.windows(2).map(|w| (w[1] - w[0]) / way) {
            assert!((-0.01..0.35).contains(&step), "a step of {step} of the way: {tops:?}");
        }
    }

    fn message(text: &str) -> TimelineItem {
        TimelineItem::UserMessage { text: text.into(), message_id: None, client_message_id: None, images: Vec::new() }
    }

    #[test]
    fn what_streams_in_moves_the_conversation_without_a_jump() {
        let (ctx, mut state) = test_ctx_and_state();
        let tl = state.timelines.entry("agent-0".into()).or_insert_with(|| AgentTimeline::new("agent-0"));
        for i in 0..60 {
            tl.push_item(message(&format!("Message {i}")), "2026-12-27T10:00:00Z", Some(i));
        }
        for _ in 0..20 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        tops_until_rest(&ctx, &mut state, "Message 59");
        for i in 60..63 {
            let before = format!("Message {}", i - 1);
            let tl = state.timelines.get_mut("agent-0").expect("the timeline");
            tl.push_item(message(&format!("Message {i}")), "2026-12-27T10:00:00Z", Some(i));
            assert_glides(&tops_until_rest(&ctx, &mut state, &before));
            assert!(state.timelines["agent-0"].stick_to_bottom);
        }
        let (shapes, page) = shapes_and_page(&mut state, &ctx);
        let last = shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(t) => t.galley.text() == "Message 62" && page.contains(t.pos),
            _ => false,
        });
        assert!(last, "the end is in view");
    }

    #[test]
    fn a_tall_message_that_arrives_during_the_glide_keeps_the_end_in_view() {
        let (ctx, mut state) = test_ctx_and_state();
        let tl = state.timelines.entry("agent-0".into()).or_insert_with(|| AgentTimeline::new("agent-0"));
        for i in 0..60 {
            tl.push_item(message(&format!("Message {i}")), "2026-12-27T10:00:00Z", Some(i));
        }
        for _ in 0..20 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        tops_until_rest(&ctx, &mut state, "Message 59");
        let tall = "A line\n".repeat(40);
        for (i, text) in [(60, "Message 60"), (61, &tall), (62, "Message 62")] {
            let tl = state.timelines.get_mut("agent-0").expect("the timeline");
            tl.push_item(message(text), "2026-12-27T10:00:00Z", Some(i));
            for _ in 0..3 {
                shapes_and_page(&mut state, &ctx);
                assert!(state.timelines["agent-0"].stick_to_bottom, "message {i} arrived");
            }
            assert!(motion::is_moving(), "the list still glides after message {i}");
        }
        assert!(!tops_until_rest(&ctx, &mut state, "Message 62").is_empty(), "the end is in view");
    }

    #[test]
    fn switching_to_a_conversation_with_new_history_keeps_the_latest_message_in_place() {
        let (ctx, mut state) = test_ctx_and_state();
        let other = AgentSnapshot {
            id: "other-agent".into(),
            provider: "claude".into(),
            cwd: "/tmp/repo".into(),
            ..Default::default()
        };
        state.agents.insert(other.id.clone(), AgentEntry::from_snapshot(other, None));
        state.rebuild_sorted_agents();
        state.select_agent("other-agent".into());
        run_pass(&ctx, &mut state, Vec::new());
        state.select_agent("agent-0".into());
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }

        let tl = state.timelines.get_mut("agent-0").unwrap();
        for i in 0..100 {
            tl.push_item(message(&format!("Message {i}")), "2026-12-27T10:00:00Z", Some(i));
        }

        let mut first_top = None;
        for _ in 0..8 {
            let (shapes, _) = shapes_and_page(&mut state, &ctx);
            let top = shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == "Message 99" => {
                    let pos = shape.transform_after_tessellation * t.pos;
                    shape.clip_rect.contains(pos + Vec2::splat(1.0)).then_some(pos.y)
                }
                _ => None,
            }).expect("the latest message is visible");
            let expected = *first_top.get_or_insert(top);
            assert!((top - expected).abs() <= 2.0, "latest message moved from {expected} to {top}");
        }
    }

    #[test]
    fn measuring_history_takes_one_pass_a_frame_and_keeps_the_text_in_place() {
        for pages_up in [0, 3] {
            let (ctx, mut state) = test_ctx_and_state();
            state.config.animate_interface = false;
            state.select_agent("agent-0".into());
            let tl = state.timelines.get_mut("agent-0").expect("the timeline");
            for i in 0..600 {
                let list = "- an entry\n".repeat(i as usize % 7);
                let text = format!("Entry {i}\n\n### Heading\n\n{list}\n```rust\nlet a = 1;\n```");
                tl.push_item(message(&text), "2026-12-27T10:00:00Z", Some(i));
            }
            run_pass(&ctx, &mut state, Vec::new());
            for _ in 0..pages_up {
                run_pass(&ctx, &mut state, key_press(Key::PageUp));
            }
            // Until the keys have scrolled the list.
            for _ in 0..20 {
                run_pass(&ctx, &mut state, Vec::new());
            }
            let unmeasured = |state: &AppState| {
                state.timelines["agent-0"].rows.iter().filter(|row| row.last_height == 0.0).count()
            };
            assert!(unmeasured(&state) > 200);
            let mut seen: Option<(String, f32)> = None;
            let mut frames = 0;
            while unmeasured(&state) > 0 {
                let pass = ctx.cumulative_pass_nr();
                let (shapes, page) = shapes_and_page(&mut state, &ctx);
                assert_eq!(ctx.cumulative_pass_nr(), pass + 1, "frame {frames}, {pages_up} pages up");
                let tops: Vec<_> = shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with("Entry ") => {
                        let pos = shape.transform_after_tessellation * t.pos;
                        page.shrink(60.0).contains(pos).then(|| (t.galley.text().to_owned(), pos.y))
                    }
                    _ => None,
                }).collect();
                let (text, top) = seen.get_or_insert_with(|| tops.first().expect("a message in view").clone());
                assert_eq!(tops.iter().any(|(text, _)| text == "Entry 599"), pages_up == 0);
                let now = tops.iter().find(|(other, _)| other == text).expect("it stays in view").1;
                assert!((now - *top).abs() <= 1.0, "{text} went from {top} to {now}, {pages_up} pages up");
                frames += 1;
                assert!(frames < 200);
            }
        }
    }

    #[test]
    fn the_wheel_moves_the_text_as_far_while_history_is_measured() {
        let mut runs = Vec::new();
        for measured in [true, false] {
            let (ctx, mut state) = test_ctx_and_state();
            state.config.animate_interface = false;
            state.select_agent("agent-0".into());
            let tl = state.timelines.get_mut("agent-0").expect("the timeline");
            for i in 0..600 {
                let list = "- an entry\n".repeat(i as usize % 7);
                let text = format!("Entry {i}\n\n### Heading\n\n{list}\n```rust\nlet a = 1;\n```");
                tl.push_item(message(&text), "2026-12-27T10:00:00Z", Some(i));
            }
            run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(Pos2::new(700.0, 400.0))]);
            while measured && state.timelines["agent-0"].rows.iter().any(|row| row.last_height == 0.0) {
                run_pass(&ctx, &mut state, Vec::new());
            }
            let mut before: Vec<(String, f32)> = Vec::new();
            let mut moves = Vec::new();
            for frame in 0..60 {
                let pass = ctx.cumulative_pass_nr();
                let wheel = egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, 160.0),
                    source: egui::MouseWheelSource::Wheel,
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                };
                let events = if frame < 30 { vec![wheel] } else { Vec::new() };
                state.render_cache.invalidate();
                let mut out = ctx.run_ui(raw_input(events), |ui| render_app(ui, &mut state));
                out.textures_delta.clear();
                assert_eq!(ctx.cumulative_pass_nr(), pass + 1, "frame {frame}, measured: {measured}");
                let tops: Vec<_> = out.shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with("Entry ") => {
                        Some((t.galley.text().to_owned(), (shape.transform_after_tessellation * t.pos).y))
                    }
                    _ => None,
                }).collect();
                let by = tops.iter().rev().find_map(|(text, top)| {
                    before.iter().find(|(other, _)| other == text).map(|(_, old)| top - old)
                });
                moves.push(by);
                before = tops;
            }
            runs.push(moves);
        }
        // The end settles in the first frame.
        for (frame, (measured, not)) in runs[0].iter().zip(&runs[1]).enumerate().skip(2) {
            let alike = measured.unwrap_or(0.0) - not.unwrap_or(0.0);
            assert!(measured.is_some() == not.is_some() && alike.abs() <= 1.0, "frame {frame}: {measured:?}, {not:?}");
        }
    }

    #[test]
    fn a_group_that_folds_moves_the_rows_below_it() {
        let (ctx, mut state) = test_ctx_and_state();
        for (id, cwd) in [("a1", "/tmp/aaa"), ("a2", "/tmp/aaa"), ("b1", "/tmp/bbb"), ("b2", "/tmp/bbb")] {
            let snap = AgentSnapshot {
                id: id.into(),
                provider: "claude".into(),
                cwd: cwd.into(),
                title: Some(format!("Task {id}")),
                ..Default::default()
            };
            state.agents.insert(snap.id.clone(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.sidebar_tree.mark_dirty();
        frames_until_rest(&ctx, &mut state);
        let mut top = |text: &str| tops_until_rest(&ctx, &mut state, text)[0];
        let (first, second) = (top("aaa"), top("bbb"));
        let row = if first < second { "Task b1" } else { "Task a1" };
        let at_rest = top(row);
        let pos = Pos2::new(80.0, first.min(second) + 6.0);
        let click = |state: &mut AppState| {
            run_pass(&ctx, state, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let button = egui::PointerButton::Primary;
                let click = egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
                run_pass(&ctx, state, vec![click]);
            }
            tops_until_rest(&ctx, state, row)
        };
        let closing = click(&mut state);
        assert_glides(&closing);
        assert!(closing[closing.len() - 1] < at_rest - 40.0);
        let opening = click(&mut state);
        assert_glides(&opening);
        assert_eq!(opening[opening.len() - 1], at_rest, "it ends where it began");
        state.config.animate_interface = false;
        assert!(click(&mut state).len() <= 2, "without motion it is there at once");
    }

    #[test]
    fn a_dialog_that_closed_fades_but_takes_no_clicks() {
        let (ctx, mut state) = test_ctx_and_state();
        state.yolo_confirm_open = true;
        frames_until_rest(&ctx, &mut state);
        let layer = |ctx: &egui::Context| ctx.layer_id_at(Pos2::new(640.0, 410.0)).map(|layer| layer.order);
        assert_eq!(layer(&ctx), Some(egui::Order::Foreground));
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        run_pass(&ctx, &mut state, Vec::new());
        assert!(motion::is_moving());
        assert_eq!(layer(&ctx), Some(egui::Order::Background));
        assert!(frames_until_rest(&ctx, &mut state) < 20);
    }

    #[test]
    fn what_scrolls_on_a_page_stays_inside_its_border() {
        let (ctx, mut state) = test_ctx_and_state();
        state.active_view = ActiveView::Settings;
        run_pass(&ctx, &mut state, Vec::new());
        let (shapes, page) = shapes_and_page(&mut state, &ctx);
        let mut count = 0;
        for shape in &shapes {
            if matches!(shape.shape, egui::Shape::Text(_)) && page.contains_rect(shape.clip_rect) {
                count += 1;
                assert!(page.shrink(1.0).contains_rect(shape.clip_rect), "{:?} in {page:?}", shape.clip_rect);
            }
        }
        assert!(count > 5, "{count}");
    }

    #[test]
    fn the_rule_under_the_side_tabs_continues_the_edge_of_the_page() {
        let (ctx, mut state) = test_ctx_and_state();
        state.show_right_explorer = true;
        run_pass(&ctx, &mut state, Vec::new());
        let (shapes, page) = shapes_and_page(&mut state, &ctx);
        let rule = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.height() == 1.0 && r.rect.left() >= page.right() => Some(r.rect),
            _ => None,
        });
        assert_eq!(rule.map(|r| r.top()), Some(page.top()));
    }

    #[test]
    fn a_page_without_a_connection_does_not_claim_to_be_empty() {
        let (ctx, mut state) = test_ctx_and_state();
        state.agents.clear();
        state.rebuild_sorted_agents();
        let pages = [
            (ActiveView::BetterPaseoTasks, "No tasks yet"),
            (ActiveView::Map, "No workspaces yet"),
            (ActiveView::Sweep, "Nothing to sweep"),
            (ActiveView::Subscriptions, "No accounts"),
            (ActiveView::Processes, "Resources not available"),
        ];
        state.remote_resources.unsupported = Some("not on this daemon".into());
        for (view, empty) in pages {
            for connected in [false, true] {
                state.connection = match connected {
                    true => ConnectionState::Connected(Default::default()),
                    false => ConnectionState::Disconnected("Connection refused".into()),
                };
                state.active_view = view;
                run_pass(&ctx, &mut state, Vec::new());
                let (shapes, _) = shapes_and_page(&mut state, &ctx);
                let shows = |wanted: &str| {
                    shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == wanted))
                };
                assert_eq!(shows(empty), connected, "{empty}");
                assert_eq!(shows("Connection settings"), !connected, "{empty}");
            }
        }
    }

    #[test]
    fn the_empty_states_of_pages_are_at_the_same_height() {
        let (ctx, mut state) = test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.agents.clear();
        state.rebuild_sorted_agents();
        let pages = [
            (ActiveView::BetterPaseoTasks, "No tasks yet"),
            (ActiveView::Subscriptions, "No accounts"),
        ];
        let tops = pages.map(|(view, title)| {
            state.active_view = view;
            run_pass(&ctx, &mut state, Vec::new());
            let (shapes, _) = shapes_and_page(&mut state, &ctx);
            let top = shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == title => Some(text.pos.y),
                _ => None,
            });
            top.unwrap_or_else(|| panic!("{title}"))
        });
        assert_eq!(tops[0], tops[1]);
    }

    #[test]
    fn the_button_and_a_sent_message_lead_to_the_end_of_the_conversation() {
        let (ctx, mut state) = test_ctx_and_state();
        let tl = state.timelines.entry("agent-0".into()).or_insert_with(|| AgentTimeline::new("agent-0"));
        for i in 0..60 {
            let text = format!("Message {i}");
            let item = TimelineItem::UserMessage { text, message_id: None, client_message_id: None, images: Vec::new() };
            tl.push_item(item, "2026-12-27T10:00:00Z", Some(i));
        }
        let shows = |state: &mut AppState, message: &str| {
            for _ in 0..20 {
                run_pass(&ctx, state, Vec::new());
            }
            let (shapes, page) = shapes_and_page(state, &ctx);
            shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Text(text) => text.galley.text() == message && page.contains(text.pos),
                _ => false,
            })
        };
        assert!(shows(&mut state, "Message 59"));

        let to_start = |state: &mut AppState| {
            run_pass(&ctx, state, key_press(Key::Home));
            assert!(shows(state, "Message 0"), "Home leads to the start");
        };
        to_start(&mut state);
        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let button = shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Jump to latest" => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        });
        let pos = button.expect("a button leads to the end");
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let click = egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
            run_pass(&ctx, &mut state, vec![click]);
        }
        assert!(shows(&mut state, "Message 59"), "the button leads to the end");

        to_start(&mut state);
        state.composer_text = "One more".into();
        state.send_composer_message();
        assert!(shows(&mut state, "One more"), "a message that was sent is in view");
    }

    #[test]
    fn a_wheel_over_the_tabs_scrolls_them() {
        let (ctx, mut state) = state_with_tabs(20);
        let offset = || crate::session::recall::<[f32; 2]>("scroll/tabs").map_or(0.0, |at| at[0]);
        assert_eq!(offset(), 0.0);
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, -2.0),
            source: egui::MouseWheelSource::Wheel,
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        };
        let (_, page) = shapes_and_page(&mut state, &ctx);
        let top = page.top() - BAR_HEIGHT;
        let over = egui::Event::PointerMoved(Pos2::new(600.0, top + 20.0));
        run_pass(&ctx, &mut state, vec![over]);
        run_pass(&ctx, &mut state, vec![wheel]);
        for _ in 0..30 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        assert!(offset() > 50.0, "{}", offset());
    }

    #[test]
    fn a_wheel_over_the_tabs_works_on_the_whole_bar() {
        let (ctx, mut state) = state_with_tabs(20);
        let (_, page) = shapes_and_page(&mut state, &ctx);
        let top = page.top() - BAR_HEIGHT;
        let spots = [
            ("top edge", Pos2::new(600.0, top + 1.0)),
            ("under the tabs", Pos2::new(600.0, top + BAR_HEIGHT - 2.0)),
            ("arrow", Pos2::new(page.left() + 21.0, top + 20.0)),
            ("buttons after the tabs", Pos2::new(page.right() - 20.0, top + 20.0)),
        ];
        let offset = || crate::session::recall::<[f32; 2]>("scroll/tabs").map_or(0.0, |at| at[0]);
        let mut wheel_at = |pos, lines| {
            let before = offset();
            run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(pos)]);
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: Vec2::new(0.0, lines),
                source: egui::MouseWheelSource::Wheel,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            };
            run_pass(&ctx, &mut state, vec![wheel]);
            for _ in 0..30 {
                run_pass(&ctx, &mut state, Vec::new());
            }
            offset() - before
        };
        let over_tabs = wheel_at(Pos2::new(600.0, top + 20.0), -2.0);
        assert!(over_tabs > 50.0, "{over_tabs}");
        let moved = spots.map(|(spot, pos)| (spot, wheel_at(pos, -2.0), wheel_at(pos, 2.0)));
        for (spot, down, up) in moved {
            assert!((down - over_tabs).abs() < 1.0 && (up + over_tabs).abs() < 1.0, "{spot} of {moved:?}");
        }
        let below = wheel_at(Pos2::new(600.0, page.top() + 60.0), -2.0);
        assert_eq!(below, 0.0, "a wheel over the page leaves the tabs alone");
    }

    #[test]
    fn keys_step_through_the_tabs_and_jump_to_one() {
        let (ctx, mut state) = state_with_tabs(4);
        let tabs = state.workspace_tabs();
        let mut press = |key, modifiers| {
            let key = egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            run_pass(&ctx, &mut state, vec![key]);
            state.selected_agent_id.clone().unwrap()
        };
        assert_eq!(press(Key::PageDown, Modifiers::CTRL), tabs[1]);
        assert_eq!(press(Key::PageUp, Modifiers::CTRL), tabs[0]);
        assert_eq!(press(Key::Tab, Modifiers::CTRL | Modifiers::SHIFT), tabs[tabs.len() - 1]);
        assert_eq!(press(Key::Tab, Modifiers::CTRL), tabs[0]);
        assert_eq!(press(Key::Num3, Modifiers::ALT), tabs[2]);
        assert_eq!(press(Key::Num9, Modifiers::ALT), tabs[tabs.len() - 1]);
    }

    #[test]
    fn a_click_on_an_agent_out_for_a_stroll_opens_it() {
        let (ctx, mut state) = state_with_tabs(3);
        stroll::open(&ctx);
        run_pass(&ctx, &mut state, Vec::new());
        assert!(stroll::is_open(&ctx));
        run_pass(&ctx, &mut state, key_press(Key::Escape));
        assert!(!stroll::is_open(&ctx));
        assert_eq!(state.active_view, ActiveView::Conversation);

        stroll::open(&ctx);
        run_pass(&ctx, &mut state, Vec::new());
        state.command_center.open = true;
        state.command_center.just_opened = true;
        run_pass(&ctx, &mut state, Vec::new());
        assert!(!stroll::is_open(&ctx));
        run_pass(&ctx, &mut state, vec![egui::Event::Text("paseo".into())]);
        assert_eq!(state.command_center.query, "paseo");
        state.command_center.open = false;

        stroll::open(&ctx);
        run_pass(&ctx, &mut state, Vec::new());
        let before = state.selected_agent_id.clone();
        let seats = ["tab-0", "tab-1", "tab-2"].map(|id| stroll::where_is(&ctx, id).unwrap());
        for (seat, id) in seats.into_iter().zip(["tab-0", "tab-1", "tab-2"]) {
            if before.as_deref() == Some(id) {
                continue;
            }
            let pos = seat - Vec2::new(0.0, 24.0);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(pos)]);
            run_pass(&ctx, &mut state, vec![button(true)]);
            run_pass(&ctx, &mut state, vec![button(false)]);
            assert_eq!(state.selected_agent_id.as_deref(), Some(id));
            assert!(!stroll::is_open(&ctx));
            break;
        }
    }

    fn tasks_position(ctx: &egui::Context, state: &mut AppState) -> Pos2 {
        let (shapes, _) = shapes_and_page(state, ctx);
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.text() == "Tasks" => Some(t.pos + Vec2::new(8.0, 6.0)),
            _ => None,
        }).expect("Tasks in expanded Tools")
    }

    #[test]
    fn click_without_prior_move_lands_after_idle_passes() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = true;
        // Run several idle passes while an agent is running.
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        assert_eq!(state.active_view, ActiveView::Conversation);

        // Press and release directly on the sidebar "Tasks" nav row (no PointerMoved first).
        let tasks_pos = tasks_position(&ctx, &mut state);
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: tasks_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: tasks_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(
            state.active_view,
            ActiveView::BetterPaseoTasks,
            "click without prior move must land after idle passes"
        );
    }

    #[test]
    fn a_slow_frame_between_press_and_release_keeps_the_click() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = true;
        run_pass(&ctx, &mut state, Vec::new());
        let tasks_pos = tasks_position(&ctx, &mut state);
        for (time, pressed) in [(1.0, true), (4.0, false)] {
            let mut input = raw_input(vec![egui::Event::PointerButton {
                pos: tasks_pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
            input.time = Some(time);
            let mut out = ctx.run_ui(input, |ui| render_app(ui, &mut state));
            out.textures_delta.clear();
        }
        assert_eq!(state.active_view, ActiveView::BetterPaseoTasks);
    }

    #[test]
    fn disabling_builtin_plugin_uis_leaves_disabled_views_and_blocks_alias_completion() {
        let (ctx, mut state) = test_ctx_and_state();
        for name in ["fix", "fmt"] {
            state.aliases.aliases.insert(name.into(), "Do it".into());
        }

        // Disabling individual built-in plugin UIs exits those views immediately.
        state.active_view = ActiveView::Subscriptions;
        state.config.builtin_plugin_uis.subscriptions = false;
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.active_view, ActiveView::Conversation);

        state.active_view = ActiveView::Cleanup;
        state.config.builtin_plugin_uis.cleanup = false;
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.active_view, ActiveView::Conversation);

        state.active_view = ActiveView::BetterPaseoTasks;
        state.config.builtin_plugin_uis.better_paseo = false;
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.active_view, ActiveView::Conversation);

        // Disabling built-in Aliases leaves the Aliases view and disables slash autocomplete.
        state.active_view = ActiveView::Aliases;
        state.config.builtin_plugin_uis.aliases = false;
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.active_view, ActiveView::Conversation);

        state.active_view = ActiveView::NewWorkspace;
        state.new_workspace.cwd.clear();
        state.focus_composer = true;
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        run_pass(&ctx, &mut state, vec![egui::Event::Text("/f".into())]);
        run_pass(&ctx, &mut state, key_press(Key::ArrowDown));
        run_pass(&ctx, &mut state, key_press(Key::Enter));
        assert_eq!(state.new_workspace.prompt, "/f");
    }

    #[test]
    fn builtin_plugin_uis_master_switch_gates_all_plugins() {
        let mut cfg = crate::config::BuiltinPluginUisConfig::default();
        assert!(cfg.use_subscriptions());
        assert!(cfg.use_aliases());
        assert!(cfg.use_cleanup());
        assert!(cfg.use_better_paseo());
        assert!(cfg.use_daybreak());
        assert!(cfg.use_nested_workspaces());

        cfg.enabled = false;
        assert!(!cfg.use_subscriptions());
        assert!(!cfg.use_aliases());
        assert!(!cfg.use_cleanup());
        assert!(!cfg.use_better_paseo());
        assert!(!cfg.use_daybreak());
        assert!(!cfg.use_nested_workspaces());
    }

    #[test]
    fn tool_categories_fold_independently_without_closing_the_page() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = true;
        state.active_view = ActiveView::Skills;
        let position = |state: &mut AppState, label: &str| {
            let (shapes, _) = shapes_and_page(state, &ctx);
            shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label && t.pos.x < state.left_sidebar_width => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        run_pass(&ctx, &mut state, Vec::new());
        let title = position(&mut state, "Skills & shortcuts").unwrap();
        click_at(&ctx, &mut state, title);
        assert!(position(&mut state, "Skills").is_none());
        assert!(position(&mut state, "Schedules").is_some());
        assert_eq!(state.active_view, ActiveView::Skills);
        let work = position(&mut state, "Tasks & runs").unwrap();
        click_at(&ctx, &mut state, work);
        assert!(position(&mut state, "Schedules").is_none());
        let title = position(&mut state, "Skills & shortcuts").unwrap();
        click_at(&ctx, &mut state, title);
        assert!(position(&mut state, "Skills").is_some());
        assert!(position(&mut state, "Schedules").is_none());
        click_at(&ctx, &mut state, work);
        assert!(position(&mut state, "Schedules").is_some());
    }

    #[test]
    fn tool_groups_keep_one_gap_when_the_middle_group_is_hidden() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = true;
        let positions = |state: &mut AppState| {
            run_pass(&ctx, state, Vec::new());
            let (shapes, _) = shapes_and_page(state, &ctx);
            ["Tasks", "Schedules", "Agent arena", "Skills", "Agent graph"].map(|label| {
                shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos.y.round()),
                    _ => None,
                })
            })
        };
        let [tasks, schedules, arena, skills, _] = positions(&mut state);
        let pitch = schedules.unwrap() - tasks.unwrap();
        let boundary = skills.unwrap() - arena.unwrap();
        assert!(boundary > pitch && pitch > 0.0);
        for id in ["tpui-skills", "paseo-alias"] {
            state.config.builtin_plugin_uis.set_builtin_for(id, false);
        }
        state.changes.everything();
        let [_, _, arena, skills, graph] = positions(&mut state);
        assert!(skills.is_none());
        assert_eq!(graph.unwrap() - arena.unwrap(), boundary);
    }

    #[test]
    fn skills_appears_once_under_skills_and_shortcuts_without_moving_tools() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = false;
        let position = |state: &mut AppState, label: &str| {
            let (shapes, _) = shapes_and_page(state, &ctx);
            let mut matches = shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label && t.pos.x < state.left_sidebar_width => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            });
            let first = matches.next();
            assert!(matches.next().is_none(), "duplicate sidebar row {label}");
            first
        };
        run_pass(&ctx, &mut state, Vec::new());
        let tools = position(&mut state, "Tools").expect("Tools");
        assert!(position(&mut state, "Skills").is_none());
        click_at(&ctx, &mut state, tools);
        assert_eq!(position(&mut state, "Tools"), Some(tools));
        let group = position(&mut state, "Skills & shortcuts").unwrap();
        let skills = position(&mut state, "Skills").unwrap();
        assert!(tools.y < group.y && group.y < skills.y);
        click_at(&ctx, &mut state, skills);
        assert_eq!(state.active_view, ActiveView::Skills);
        click_at(&ctx, &mut state, tools);
        assert_eq!(position(&mut state, "Tools"), Some(tools));
        assert!(position(&mut state, "Skills").is_none());
    }

    #[test]
    fn a_built_in_page_has_a_sidebar_row_until_it_is_turned_off() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = true;
        let has_row = |state: &mut AppState, label: &str| {
            run_pass(&ctx, state, Vec::new());
            let (shapes, _) = shapes_and_page(state, &ctx);
            shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label)
            })
        };
        for (id, label, view) in [
            ("tpui-skills", "Skills", ActiveView::Skills),
            ("tpui-schedules", "Schedules", ActiveView::Schedules),
            ("tpui-agent-graph", "Agent graph", ActiveView::AgentGraph),
            ("tpui-agent-arena", "Agent arena", ActiveView::Arena),
            ("tpui-resources", "Resources", ActiveView::Processes),
            ("tpui-map", "Map", ActiveView::Map),
            ("tpui-sweep", "Sweep", ActiveView::Sweep),
            ("tpui-import-sessions", "Import sessions", ActiveView::ImportSessions),
        ] {
            assert!(has_row(&mut state, label), "{label}");
            state.active_view = view;
            state.config.builtin_plugin_uis.set_builtin_for(id, false);
            state.changes.everything();
            assert!(!has_row(&mut state, label), "{label}");
            assert_eq!(state.active_view, ActiveView::Conversation, "{label}");
        }
    }

    #[test]
    fn sidebar_schedules_entrance_opens_standing_schedules_view() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = true;
        state.schedules.loaded = true;
        state.schedules.items = vec![
            crate::protocol::ScheduleSummary {
                id: "sched-1".into(),
                name: Some("Watch CI".into()),
                prompt: "Check the PR status".into(),
                cadence: crate::protocol::ScheduleCadence::Every { every_ms: 300_000 },
                target: crate::protocol::ScheduleTarget::Agent {
                    agent_id: "agent-0".into(),
                },
                status: "active".into(),
                created_at: "2026-12-28T00:00:00Z".into(),
                updated_at: "2026-12-28T00:00:00Z".into(),
                next_run_at: Some("2026-12-28T10:05:00Z".into()),
                last_run_at: None,
                paused_at: None,
                expires_at: None,
                max_runs: None,
            },
            crate::protocol::ScheduleSummary {
                id: "sched-2".into(),
                name: Some("Daily review".into()),
                prompt: "Summarize open issues".into(),
                cadence: crate::protocol::ScheduleCadence::Cron {
                    expression: "0 9 * * 1-5".into(),
                    timezone: Some("UTC".into()),
                },
                target: crate::protocol::ScheduleTarget::NewAgent {
                    config: crate::protocol::ScheduleNewAgentConfig {
                        provider: "claude".into(),
                        cwd: "/tmp/repo".into(),
                        ..Default::default()
                    },
                },
                status: "paused".into(),
                created_at: "2026-12-27T00:00:00Z".into(),
                updated_at: "2026-12-28T00:00:00Z".into(),
                next_run_at: None,
                last_run_at: Some("2026-12-27T09:00:00Z".into()),
                paused_at: Some("2026-12-28T00:00:00Z".into()),
                expires_at: None,
                max_runs: None,
            },
        ];

        run_pass(&ctx, &mut state, Vec::new());
        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let schedules_pos = shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Schedules" => {
                    Some(text.pos + Vec2::new(20.0, 6.0))
                }
                _ => None,
            })
            .expect("left sidebar should show a Schedules entrance");

        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: schedules_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: schedules_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(state.active_view, ActiveView::Schedules);

        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let texts: Vec<&str> = shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| *t == "Watch CI"), "should render heartbeat title");
        assert!(texts.iter().any(|t| *t == "Daily review"), "should render schedule title");
    }

    #[test]
    fn builtin_schedule_view_runs_with_plugin_ui_disabled_and_failed_pause_restores_state() {
        use crate::client::{DaemonClientHandle, DaemonEvent, UiCommand};
        use crate::config::PluginUiMode;
        use crate::plugins::PluginListItem;
        use crate::state::ScheduleDerivedState;

        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        accept_slow_clicks(&ctx);
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig {
                experimental_aot_plugins: true,
                ..AppConfig::default()
            },
        );
        state.plugins.push(PluginListItem {
            id: "paseo-subscriptions".into(),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });
        state.plugins.push(PluginListItem {
            id: "custom-timer-plugin".into(),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });
        // Disable plugin UI components only while keeping both daemon plugin backends running.
        state
            .config
            .set_plugin_ui_mode("paseo-subscriptions", PluginUiMode::BuiltIn);
        state
            .config
            .set_plugin_ui_mode("custom-timer-plugin", PluginUiMode::Off);
        assert!(state.has_plugin("paseo-subscriptions"));
        assert!(state.has_plugin("custom-timer-plugin"));
        assert!(!state.lists_compiled("paseo-subscriptions"));
        assert!(!state.lists_compiled("custom-timer-plugin"));

        state.schedules.loaded = true;
        state.schedules.items = vec![crate::protocol::ScheduleSummary {
            id: "sched-1".into(),
            name: Some("Watch CI".into()),
            prompt: "Check the PR status".into(),
            cadence: crate::protocol::ScheduleCadence::Every { every_ms: 300_000 },
            target: crate::protocol::ScheduleTarget::NewAgent {
                config: crate::protocol::ScheduleNewAgentConfig {
                    provider: "claude".into(),
                    cwd: "/tmp/repo".into(),
                    ..Default::default()
                },
            },
            status: "active".into(),
            created_at: "2026-12-28T00:00:00Z".into(),
            updated_at: "2026-12-28T00:00:00Z".into(),
            next_run_at: Some("2026-12-28T10:05:00Z".into()),
            last_run_at: None,
            paused_at: None,
            expires_at: None,
            max_runs: None,
        }];
        state.open_view(ActiveView::Schedules);
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.active_view, ActiveView::Schedules);

        // Initiate pause -> enters pending state and sends PauseSchedule RPC.
        state.pause_schedule("sched-1".into());
        assert!(state.schedules.pending_actions.contains("sched-1"));
        let sent_pause = std::iter::from_fn(|| cmd_rx.try_recv().ok())
            .any(|cmd| matches!(cmd, UiCommand::PauseSchedule { schedule_id } if schedule_id == "sched-1"));
        assert!(sent_pause, "pause_schedule should send PauseSchedule RPC");
        run_pass(&ctx, &mut state, Vec::new());

        // Daemon rejects the pause -> pending clears and displayed Active state is restored.
        event_tx
            .send(DaemonEvent::ScheduleActionFailed {
                schedule_id: "sched-1".into(),
                reason: "Pause rejected by daemon".into(),
            })
            .unwrap();
        run_pass(&ctx, &mut state, Vec::new());
        assert!(
            !state.schedules.pending_actions.contains("sched-1"),
            "failed pause must clear pending state"
        );
        assert_eq!(
            state.schedule_derived_state(&state.schedules.items[0]),
            ScheduleDerivedState::Active
        );
        assert_eq!(
            state.toast.as_ref().map(|(msg, _)| msg.as_str()),
            Some("Pause rejected by daemon")
        );

        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let texts: Vec<&str> = shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| *t == "Watch CI"));
        assert!(
            !texts.iter().any(|t| *t == "Paused"),
            "failed pause must not leave Paused displayed"
        );
        assert!(
            texts.iter().any(|t| t.contains("Next run")),
            "failed pause must restore active Next run display"
        );
    }

    #[test]
    fn ctrl_v_and_paste_image_attach_to_chat_and_focus_composer() {
        let (ctx, mut state) = test_ctx_and_state();
        run_pass(&ctx, &mut state, Vec::new());
        assert!(state.pasted_images.is_empty());

        // 1. Event::PasteImage attaches even when the composer is not focused and focuses it.
        let color_img = std::sync::Arc::new(egui::ColorImage::new(
            [2, 2],
            vec![egui::Color32::from_rgb(10, 20, 30); 4],
        ));
        run_pass(&ctx, &mut state, vec![egui::Event::PasteImage(color_img)]);
        assert_eq!(state.pasted_images.len(), 1);
        assert_eq!((state.pasted_images[0].width, state.pasted_images[0].height), (2, 2));
        assert!(ctx.memory(|m| m.has_focus(composer::composer_id())));

        // 2. Ctrl+V key press attaches clipboard image via handle_clipboard_events_with.
        let ctrl_v = egui::Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0))),
            events: vec![ctrl_v],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            handle_clipboard_events_with(
                ui.ctx(),
                &mut state,
                |id| {
                    let img = egui::ColorImage::new([3, 2], vec![egui::Color32::RED; 6]);
                    let pasted = crate::clipboard::pasted_image_from_color_image(id, &img)?;
                    Some(crate::clipboard::ClipboardPaste::Images(vec![pasted]))
                },
                || None,
            );
            // Event::Key(V) was consumed and did not leak into events.
            assert!(ui.input(|i| i.events.is_empty()));
        });
        out.textures_delta.clear();
        assert_eq!(state.pasted_images.len(), 2);
        assert_eq!((state.pasted_images[1].width, state.pasted_images[1].height), (3, 2));

        // 3. When Command Center is open, Ctrl+V routes to text paste rather than chat image attach.
        state.command_center.open = true;
        let ctrl_v = egui::Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0))),
            events: vec![ctrl_v],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            handle_clipboard_events_with(
                ui.ctx(),
                &mut state,
                |_| panic!("should not call chat image reader while command center is open"),
                || Some("query".to_owned()),
            );
            assert!(ui.input(|i| {
                i.events
                    .iter()
                    .any(|ev| matches!(ev, egui::Event::Paste(s) if s == "query"))
            }));
        });
        out.textures_delta.clear();
        assert_eq!(state.pasted_images.len(), 2);
    }

    #[test]
    fn new_agent_paste_keeps_images_out_of_the_previous_chat() {
        let (ctx, mut state) = test_ctx_and_state();
        state.open_new_agent_in_workspace(None);
        state.focus_composer = true;
        run_pass(&ctx, &mut state, Vec::new());
        assert!(ctx.memory(|m| m.has_focus(new_workspace::prompt_id())));
        let image = egui::ColorImage::new([2, 1], vec![egui::Color32::RED; 2]);
        let input = raw_input(press_with(Key::V, Modifiers::COMMAND));
        let _ = ctx.run_ui(input, |ui| {
            handle_clipboard_events_with(
                ui.ctx(),
                &mut state,
                |id| {
                    let img = crate::clipboard::pasted_image_from_color_image(id, &image)?;
                    Some(crate::clipboard::ClipboardPaste::Images(vec![img]))
                },
                || panic!("expected a message paste"),
            );
        });
        assert_eq!(state.new_workspace_images.len(), 1);
        state.selected_agent_id = None;
        run_pass(&ctx, &mut state, vec![egui::Event::PasteImage(image.into())]);
        assert_eq!(state.new_workspace_images.len(), 2);
        assert_ne!(state.new_workspace_images[0].id, state.new_workspace_images[1].id);
        assert!(state.pasted_images.is_empty());
        assert!(ctx.memory(|m| m.has_focus(new_workspace::prompt_id())));
        state.creating = true;
        assert!(!can_paste_image_to_chat(&ctx, &state));
    }

    #[test]
    fn ctrl_c_and_ctrl_x_translate_to_copy_and_cut_events() {
        let (ctx, mut state) = test_ctx_and_state();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0))),
            events: vec![
                egui::Event::Key {
                    key: Key::C,
                    physical_key: Some(Key::C),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
                egui::Event::Key {
                    key: Key::X,
                    physical_key: Some(Key::X),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            handle_clipboard_events_with(ui.ctx(), &mut state, |_| None, || None);
            ui.input(|i| {
                assert!(matches!(
                    i.events.as_slice(),
                    [egui::Event::Copy, egui::Event::Cut]
                ));
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn compact_sidebar_density_tightens_nav_rows_and_project_gaps() {
        let (ctx, mut state) = test_ctx_and_state();
        state.tools_open = true;
        let snap2 = AgentSnapshot {
            id: "agent-1".into(),
            provider: "claude".into(),
            cwd: "/tmp/other".into(),
            status: "idle".into(),
            title: Some("Other task".into()),
            ..Default::default()
        };
        state
            .agents
            .insert(snap2.id.clone(), AgentEntry::from_snapshot(snap2, None));
        state.rebuild_sorted_agents();
        state.sidebar_tree.mark_dirty();

        let text_y = |shapes: &[egui::epaint::ClippedShape], min_y: f32, label: &str| -> f32 {
            shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.pos.y >= min_y && text.galley.text() == label => {
                        Some(text.pos.y)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("sidebar text `{label}` not found"))
        };

        state.config.density = crate::config::DensityPreset::Compact;
        run_pass(&ctx, &mut state, Vec::new());
        let (compact_shapes, _) = shapes_and_page(&mut state, &ctx);
        let compact_nav_pitch =
            text_y(&compact_shapes, BAR_HEIGHT, "Schedules") - text_y(&compact_shapes, BAR_HEIGHT, "Tasks");
        let compact_list_top = text_y(&compact_shapes, BAR_HEIGHT, "Workspaces");
        let compact_row_pitch =
            text_y(&compact_shapes, compact_list_top, "Running task") - text_y(&compact_shapes, compact_list_top, "repo");
        let compact_group_step =
            text_y(&compact_shapes, compact_list_top, "repo") - text_y(&compact_shapes, compact_list_top, "Other task");

        state.config.density = crate::config::DensityPreset::Default;
        run_pass(&ctx, &mut state, Vec::new());
        let (default_shapes, _) = shapes_and_page(&mut state, &ctx);
        let default_nav_pitch =
            text_y(&default_shapes, BAR_HEIGHT, "Schedules") - text_y(&default_shapes, BAR_HEIGHT, "Tasks");
        let default_list_top = text_y(&default_shapes, BAR_HEIGHT, "Workspaces");
        let default_row_pitch =
            text_y(&default_shapes, default_list_top, "Running task") - text_y(&default_shapes, default_list_top, "repo");
        let default_group_step =
            text_y(&default_shapes, default_list_top, "repo") - text_y(&default_shapes, default_list_top, "Other task");

        assert!(
            compact_nav_pitch < default_nav_pitch,
            "compact nav pitch {compact_nav_pitch} should be smaller than default {default_nav_pitch}"
        );
        assert!(
            compact_list_top < default_list_top,
            "compact workspace list top {compact_list_top} should sit higher than default {default_list_top}"
        );
        assert!(
            compact_row_pitch < default_row_pitch,
            "compact row pitch {compact_row_pitch} should be smaller than default {default_row_pitch}"
        );
        assert!(
            compact_group_step < default_group_step,
            "compact group step {compact_group_step} should be smaller than default {default_group_step}"
        );
        assert!((compact_nav_pitch - 22.0).abs() <= 1.0, "compact_nav_pitch={compact_nav_pitch}");
        assert!((compact_row_pitch - 22.0).abs() <= 1.0, "compact_row_pitch={compact_row_pitch}");
        assert!((compact_group_step - 24.0).abs() <= 1.0, "compact_group_step={compact_group_step}");
    }

    #[test]
    fn wheel_over_conversation_scrolls_up_and_down_including_during_restore_and_start_phase() {
        let (ctx, mut state) = test_ctx_and_state();
        let tl = state
            .timelines
            .entry("agent-0".into())
            .or_insert_with(|| AgentTimeline::new("agent-0"));
        tl.loaded = true;
        for i in 0..60 {
            tl.push_item(
                TimelineItem::UserMessage {
                    text: format!("Message {i}"),
                    message_id: None,
                    client_message_id: None,
                    images: Vec::new(),
                },
                "2026-12-27T10:00:00Z",
                Some(i),
            );
        }
        let target_row_id = tl.rows[30].id;
        for _ in 0..10 {
            run_pass(&ctx, &mut state, Vec::new());
        }

        let text_y = |state: &mut AppState, label: &str| -> Option<f32> {
            let (shapes, _) = shapes_and_page(state, &ctx);
            shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos.y),
                _ => None,
            })
        };

        let over_conv = Pos2::new(700.0, 300.0);
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(over_conv)]);

        // 1. Very first wheel notch uses platform WHEEL_STEP (120pt on Linux), not egui's 40pt default.
        let y0 = text_y(&mut state, "Message 55").expect("Message 55 visible near middle");
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: Vec2::new(0.0, 1.0),
                source: egui::MouseWheelSource::Unknown,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }],
        );
        for _ in 0..20 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let y1 = text_y(&mut state, "Message 55").expect("Message 55 still laid out");
        assert!(
            (y1 - y0 - fastframe_scroll::WHEEL_STEP).abs() < 2.0,
            "first wheel notch moved {} instead of {}",
            y1 - y0,
            fastframe_scroll::WHEEL_STEP
        );

        // 2. TouchPhase::Start carrying a non-zero Point delta (Wayland) scrolls up and down.
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 100.0),
                source: egui::MouseWheelSource::Unknown,
                phase: egui::TouchPhase::Start,
                modifiers: Modifiers::NONE,
            }],
        );
        let y2 = text_y(&mut state, "Message 55").expect("Message 55 laid out after Start up");
        assert!(y2 > y1 + 50.0, "TouchPhase::Start up should scroll: y1={y1} y2={y2}");

        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -100.0),
                source: egui::MouseWheelSource::Unknown,
                phase: egui::TouchPhase::Start,
                modifiers: Modifiers::NONE,
            }],
        );
        let y3 = text_y(&mut state, "Message 55").expect("Message 55 laid out after Start down");
        assert!(y3 < y2 - 50.0, "TouchPhase::Start down should scroll: y2={y2} y3={y3}");

        // 3. Wheel scrolling during active reading restoration cancels restore instead of snapping back.
        crate::session::remember(
            &crate::state::reading_key("agent-0"),
            crate::state::Reading {
                row: target_row_id,
                top: 100.0,
                rows: 60,
            },
        );
        state.timelines.get_mut("agent-0").unwrap().restoring = Some(crate::state::Restoring::for_test(
            crate::state::Reading {
                row: target_row_id,
                top: 100.0,
                rows: 60,
            },
        ));
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        assert!(
            state.timelines["agent-0"].restoring.is_some(),
            "restoring should still be active during FOLLOW window"
        );
        let restored_y = text_y(&mut state, "Message 30").expect("Message 30 visible after restore");
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: Vec2::new(0.0, -2.0),
                source: egui::MouseWheelSource::Unknown,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }],
        );
        for _ in 0..20 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        assert!(
            state.timelines["agent-0"].restoring.is_none(),
            "wheel over conversation must cancel restoring"
        );
        let scrolled_y = text_y(&mut state, "Message 30").unwrap_or(f32::NEG_INFINITY);
        assert!(
            scrolled_y < restored_y - 2.0 * fastframe_scroll::WHEEL_STEP + 2.0,
            "wheel down during restore should stick: restored_y={restored_y} scrolled_y={scrolled_y}"
        );
    }

    #[test]
    fn a_closed_browser_tab_is_gone_before_the_engine_answers() {
        use crate::browser::{BrowserEvent, BrowserFrame, BrowserTabSummary};

        let (ctx, mut state) = test_ctx_and_state();
        let (events, receiver) = crossbeam_channel::unbounded();
        state.attach_browser(None, Some(receiver));
        let tab = |id: &str| BrowserTabSummary {
            browser_id: id.into(),
            url: format!("https://{id}.test/"),
            title: format!("Page {id}"),
            ..BrowserTabSummary::default()
        };
        let all = || BrowserEvent::TabsChanged(["one", "two", "three"].map(tab).into());
        let frame = |id: &str| {
            BrowserEvent::Frame(BrowserFrame { browser_id: id.into(), width: 1, height: 1, rgba: vec![0; 4] })
        };
        let open = |state: &AppState| -> Vec<String> {
            state.browser.tabs.iter().map(|tab| tab.browser_id.clone()).collect()
        };
        events.send(all()).unwrap();
        events.send(BrowserEvent::TabActivated("two".into())).unwrap();
        events.send(frame("two")).unwrap();
        state.open_browser_view();
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(open(&state), ["one", "two", "three"]);

        run_pass(&ctx, &mut state, press_with(Key::W, Modifiers::COMMAND));
        assert_eq!(open(&state), ["one", "three"]);
        assert_eq!(state.browser.selected_tab_id.as_deref(), Some("three"));
        assert!(state.browser.textures.is_empty());

        // The engine was busy and still reports the tab.
        events.send(all()).unwrap();
        events.send(BrowserEvent::TabActivated("two".into())).unwrap();
        events.send(frame("two")).unwrap();
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(open(&state), ["one", "three"]);
        assert_eq!(state.browser.selected_tab_id.as_deref(), Some("three"));
        assert!(state.browser.textures.is_empty());

        // A click in the strip closes as well, and another tab than the shown one leaves that open.
        let (shapes, _) = shapes_and_page(&mut state, &ctx);
        let title = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Page one" => Some(t.visual_bounding_rect().center()),
            _ => None,
        });
        let pos = title.expect("the tab in the strip");
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let (button, modifiers) = (egui::PointerButton::Middle, Modifiers::NONE);
            run_pass(&ctx, &mut state, vec![egui::Event::PointerButton { pos, button, pressed, modifiers }]);
        }
        assert_eq!(open(&state), ["three"]);
        assert_eq!(state.browser.selected_tab_id.as_deref(), Some("three"));

        // Once the engine has closed them nothing is remembered.
        events.send(BrowserEvent::TabsChanged(vec![tab("three")])).unwrap();
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(open(&state), ["three"]);
        assert!(state.browser.closing.is_empty());
    }

    #[test]
    fn close_shortcut_in_browser_preserves_the_agent_tab() {
        let (ctx, mut state) = state_with_tabs(1);
        state.select_agent("tab-0".into());
        state.open_browser_view();

        run_pass(&ctx, &mut state, press_with(Key::W, Modifiers::COMMAND));

        assert!(state.workspace_tabs().iter().any(|id| id == "tab-0"));
    }

    #[test]
    fn close_shortcut_asks_about_background_work() {
        let (ctx, mut state) = state_with_tabs(1);
        state.select_agent("tab-0".into());
        let work = crate::protocol::BackgroundWorkSummary { count: 1, running_count: None };
        state.agents.get_mut("tab-0").expect("the agent").snapshot.background_work = Some(work);

        run_pass(&ctx, &mut state, press_with(Key::W, Modifiers::COMMAND));

        assert!(state.loss_question.is_some() && !state.closed_tabs.contains("tab-0"));
    }

    #[test]
    fn tab_grouping_split_panes_and_broadcast_shortcuts_work_end_to_end() {
        let (ctx, mut state) = state_with_tabs(3);
        for i in 0..3 {
            let id = format!("tab-{i}");
            let tl = state
                .timelines
                .entry(id.clone())
                .or_insert_with(|| AgentTimeline::new(&id));
            tl.loaded = true;
            tl.push_item(
                TimelineItem::UserMessage {
                    text: format!("Hello from {id}"),
                    message_id: None,
                    client_message_id: None,
                    images: Vec::new(),
                },
                "2026-12-28T10:00:00Z",
                Some(1),
            );
        }
        state.select_agent("tab-0".into());
        run_pass(&ctx, &mut state, Vec::new());

        // Ctrl+Shift+G creates a tab group for the active tab.
        run_pass(&ctx, &mut state, press_with(Key::G, Modifiers::COMMAND | Modifiers::SHIFT));
        assert_eq!(state.tab_groups.groups.len(), 1);
        assert!(state.tab_groups.group_of("tab-0").is_some());

        // Ctrl+\ splits horizontally and shows both panes simultaneously.
        run_pass(&ctx, &mut state, press_with(Key::Backslash, Modifiers::COMMAND));
        assert!(state.is_split());
        assert_eq!(state.split_visible_agents().len(), 2);
        run_pass(&ctx, &mut state, Vec::new());

        // Ctrl+Shift+\ splits vertically into 3 panes.
        run_pass(
            &ctx,
            &mut state,
            press_with(Key::Pipe, Modifiers::COMMAND | Modifiers::SHIFT),
        );
        assert_eq!(state.split_visible_agents().len(), 3);
        run_pass(&ctx, &mut state, Vec::new());

        // Ctrl+] cycles active split pane.
        let before = state.split_layout.as_ref().unwrap().active_pane;
        run_pass(&ctx, &mut state, press_with(Key::CloseBracket, Modifiers::COMMAND));
        assert_ne!(state.split_layout.as_ref().unwrap().active_pane, before);

        // Ctrl+Shift+M toggles multi-send to all split panes.
        run_pass(&ctx, &mut state, press_with(Key::M, Modifiers::COMMAND | Modifiers::SHIFT));
        assert!(state.broadcast.active);
        assert_eq!(state.broadcast_valid_targets().len(), 3);
        run_pass(&ctx, &mut state, Vec::new());

        // Pressing Ctrl+Shift+M again clears multi-send.
        run_pass(&ctx, &mut state, press_with(Key::M, Modifiers::COMMAND | Modifiers::SHIFT));
        assert!(!state.broadcast.active);

        // Closing split panes with Ctrl+Shift+W / Ctrl+Alt+W collapses back to single-pane mode.
        run_pass(&ctx, &mut state, press_with(Key::W, Modifiers::COMMAND | Modifiers::SHIFT));
        assert!(state.is_split());
        run_pass(&ctx, &mut state, press_with(Key::W, Modifiers::COMMAND | Modifiers::ALT));
        assert!(!state.is_split());
        run_pass(&ctx, &mut state, Vec::new());

        // Ctrl+Alt+\ exits multi-pane split view immediately.
        run_pass(&ctx, &mut state, press_with(Key::Backslash, Modifiers::COMMAND));
        run_pass(
            &ctx,
            &mut state,
            press_with(Key::Backslash, Modifiers::COMMAND | Modifiers::SHIFT),
        );
        assert_eq!(state.split_visible_agents().len(), 3);
        run_pass(
            &ctx,
            &mut state,
            press_with(Key::Backslash, Modifiers::COMMAND | Modifiers::ALT),
        );
        assert!(!state.is_split());
        run_pass(&ctx, &mut state, Vec::new());
    }

    #[test]
    fn two_split_panes_showing_same_agent_scroll_independently_with_distinct_ids_and_composer_focus() {
        let (ctx, mut state) = test_ctx_and_state();
        let tl = state
            .timelines
            .entry("agent-0".into())
            .or_insert_with(|| AgentTimeline::new("agent-0"));
        tl.loaded = true;
        for i in 0..60 {
            tl.push_item(
                TimelineItem::UserMessage {
                    text: format!("Duplicate-pane msg {i}"),
                    message_id: None,
                    client_message_id: None,
                    images: Vec::new(),
                },
                "2026-12-28T10:00:00Z",
                Some(i),
            );
        }

        // Open two horizontal panes both showing "agent-0".
        state.split_active(crate::tabs_layout::SplitAxis::Horizontal, Some("agent-0".into()));
        assert!(state.is_split());
        let panes = state.split_layout.as_ref().unwrap().pane_ids();
        assert_eq!(panes.len(), 2);
        assert_eq!(state.split_layout.as_ref().unwrap().agent_of_pane(panes[0]), Some("agent-0"));
        assert_eq!(state.split_layout.as_ref().unwrap().agent_of_pane(panes[1]), Some("agent-0"));

        // Focus composer and settle layout.
        state.focus_composer = true;
        for _ in 0..30 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let focused = ctx.memory(|m| m.focused());
        assert_eq!(focused, Some(composer::composer_id()), "composer should be focused");

        // Locate each pane's horizontal center from the rendered page bounds.
        let (_, page) = shapes_and_page(&mut state, &ctx);
        let mid_x = page.center().x;
        let left_pane_pt = Pos2::new((page.left() + mid_x) * 0.5, page.top() + 200.0);
        let right_pane_pt = Pos2::new((mid_x + page.right()) * 0.5, page.top() + 200.0);

        let visible_y_in = |state: &mut AppState, label: &str, x_min: f32, x_max: f32| -> Option<f32> {
            let (shapes, _) = shapes_and_page(state, &ctx);
            shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text() == label && t.pos.x >= x_min && t.pos.x <= x_max =>
                {
                    Some(t.pos.y)
                }
                _ => None,
            })
        };

        let left_y0 = visible_y_in(&mut state, "Duplicate-pane msg 55", page.left(), mid_x)
            .expect("msg 55 visible in left pane");
        let right_y0 = visible_y_in(&mut state, "Duplicate-pane msg 55", mid_x, page.right())
            .expect("msg 55 visible in right pane");

        // Wheel up over ONLY the left pane: left pane scrolls up while right pane stays pinned at bottom.
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(left_pane_pt)]);
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: Vec2::new(0.0, 2.0),
                source: egui::MouseWheelSource::Unknown,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }],
        );
        for _ in 0..20 {
            run_pass(&ctx, &mut state, Vec::new());
        }

        let left_y1 = visible_y_in(&mut state, "Duplicate-pane msg 55", page.left(), mid_x)
            .unwrap_or(f32::INFINITY);
        let right_y1 = visible_y_in(&mut state, "Duplicate-pane msg 55", mid_x, page.right())
            .expect("msg 55 still visible in right pane");
        assert!(
            left_y1 > left_y0 + 2.0 * fastframe_scroll::WHEEL_STEP - 2.0,
            "left pane should scroll independently: left_y0={left_y0} left_y1={left_y1}"
        );
        assert!(
            (right_y1 - right_y0).abs() < 2.0,
            "right pane must stay unaffected: right_y0={right_y0} right_y1={right_y1}"
        );

        // Appending a new live message keeps left pane scrolled up (independent stick_to_bottom)
        // while right pane stays at the bottom.
        state
            .timelines
            .get_mut("agent-0")
            .unwrap()
            .push_item(
                TimelineItem::UserMessage {
                    text: "Duplicate-pane msg 60".into(),
                    message_id: None,
                    client_message_id: None,
                    images: Vec::new(),
                },
                "2026-12-28T10:01:00Z",
                Some(60),
            );
        for _ in 0..6 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        assert!(
            visible_y_in(&mut state, "Duplicate-pane msg 60", mid_x, page.right()).is_some(),
            "right pane should stick to bottom on new message"
        );
        assert!(
            visible_y_in(&mut state, "Duplicate-pane msg 60", page.left(), mid_x).is_none(),
            "left pane scrolled up must not snap to bottom when right pane is at bottom"
        );

        // Composer keeps focus and accepts typed text while two panes show the same agent.
        assert_eq!(ctx.memory(|m| m.focused()), Some(composer::composer_id()));
        run_pass(&ctx, &mut state, vec![egui::Event::Text("Same agent test".into())]);
        assert_eq!(state.composer_text, "Same agent test");

        // Clicking left pane activates pane 0; clicking right pane activates pane 1;
        // re-selecting agent-0 via tab bar preserves active_pane instead of jumping back to pane 0.
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: left_pane_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(state.split_layout.as_ref().unwrap().active_pane, panes[0]);
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: right_pane_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(state.split_layout.as_ref().unwrap().active_pane, panes[1]);
        state.select_agent("agent-0".into());
        assert_eq!(state.split_layout.as_ref().unwrap().active_pane, panes[1]);
    }

    #[test]
    fn a_press_of_the_mouse_shows_a_tab_before_the_release() {
        let (ctx, mut state) = state_with_tabs(2);
        for (id, title) in [("tab-0", "Alpha"), ("tab-1", "Beta")] {
            state.agents.get_mut(id).unwrap().snapshot.title = Some(title.into());
        }
        // Tabs that glide are painted beside the place that takes the press.
        state.config.animate_interface = false;
        state.select_agent("agent-0".into());
        for _ in 0..6 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let place = |state: &mut AppState, title: &str| -> Pos2 {
            let (shapes, page) = shapes_and_page(state, &ctx);
            let top = page.top() - BAR_HEIGHT;
            let at = shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t)
                    if t.galley.text().contains(title) && t.pos.y >= top && t.pos.y < page.top() =>
                {
                    Some(shape.transform_after_tessellation * t.pos)
                }
                _ => None,
            });
            Pos2::new(at.expect("the tab is painted").x + 12.0, top + BAR_HEIGHT * 0.5)
        };
        let button = |pos, pressed, modifiers| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };

        let beta = place(&mut state, "Beta");
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(beta)]);
        run_pass(&ctx, &mut state, vec![button(beta, true, Modifiers::NONE)]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("tab-1"));
        // Selecting again would clear this.
        state.history_cursor = Some(0);
        run_pass(&ctx, &mut state, vec![button(beta, false, Modifiers::NONE)]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("tab-1"));
        assert_eq!(state.history_cursor, Some(0));

        // A finger selects when it lifts, as it may scroll the tabs instead.
        let alpha = place(&mut state, "Alpha");
        let touch = |phase| egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(0),
            phase,
            pos: alpha,
            force: None,
        };
        let down = vec![
            touch(egui::TouchPhase::Start),
            egui::Event::PointerMoved(alpha),
            button(alpha, true, Modifiers::NONE),
        ];
        run_pass(&ctx, &mut state, down);
        assert_eq!(state.selected_agent_id.as_deref(), Some("tab-1"));
        run_pass(&ctx, &mut state, vec![touch(egui::TouchPhase::End), button(alpha, false, Modifiers::NONE)]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("tab-0"));

        // Ctrl+Click takes the tab into multi-send and leaves the page alone.
        let beta = place(&mut state, "Beta");
        let ctrl = egui::Event::ModifiersChanged(Modifiers::COMMAND);
        run_pass(&ctx, &mut state, vec![ctrl, egui::Event::PointerMoved(beta)]);
        for pressed in [true, false] {
            run_pass(&ctx, &mut state, vec![button(beta, pressed, Modifiers::COMMAND)]);
            assert_eq!(state.selected_agent_id.as_deref(), Some("tab-0"));
        }
        assert!(state.broadcast.is_targeted("tab-1"));
    }

    #[test]
    fn dragging_tabs_reorders_in_bar_and_drops_into_split_view() {
        let (ctx, mut state) = state_with_tabs(3);
        for (id, title) in [("tab-0", "Alpha"), ("tab-1", "Beta"), ("tab-2", "Gamma")] {
            if let Some(entry) = state.agents.get_mut(id) {
                entry.snapshot.title = Some(title.into());
            }
        }
        for _ in 0..6 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let tab_pos = |state: &mut AppState, ctx: &egui::Context, needle: &str| -> Pos2 {
            let sidebar_right = state.left_sidebar_width;
            let (shapes, page) = shapes_and_page(state, ctx);
            let top = page.top() - BAR_HEIGHT;
            shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t)
                        if t.galley.text().contains(needle)
                            && t.pos.y >= top
                            && t.pos.y < page.top() =>
                    {
                        let p = shape.transform_after_tessellation * t.pos;
                        (p.x >= sidebar_right).then(|| Pos2::new(p.x + 12.0, top + BAR_HEIGHT * 0.5))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("tab containing {needle:?} not painted"))
        };
        let drag = |ctx: &egui::Context, state: &mut AppState, from: Pos2, steps: &[Pos2]| {
            run_pass(ctx, state, vec![egui::Event::PointerMoved(from)]);
            run_pass(
                ctx,
                state,
                vec![egui::Event::PointerButton {
                    pos: from,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
            );
            for &pt in steps {
                run_pass(ctx, state, vec![egui::Event::PointerMoved(pt)]);
            }
            let end = *steps.last().unwrap_or(&from);
            run_pass(
                ctx,
                state,
                vec![egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            );
            for _ in 0..4 {
                run_pass(ctx, state, Vec::new());
            }
        };

        assert_eq!(
            state.visual_workspace_tabs(),
            vec!["agent-0", "tab-0", "tab-1", "tab-2"]
        );

        // 1. Drag tab-0 ("Alpha") past tab-1 ("Beta") and tab-2 ("Gamma") in the tab bar.
        let p0 = tab_pos(&mut state, &ctx, "Alpha");
        let p1 = tab_pos(&mut state, &ctx, "Beta");
        let p2 = tab_pos(&mut state, &ctx, "Gamma");
        drag(
            &ctx,
            &mut state,
            p0,
            &[
                Pos2::new(p0.x + 12.0, p0.y),
                Pos2::new(p1.x + 40.0, p0.y),
                Pos2::new(p2.x + 60.0, p0.y),
            ],
        );
        assert_eq!(
            state.visual_workspace_tabs(),
            vec!["agent-0", "tab-1", "tab-2", "tab-0"]
        );

        // 2. Pressing Escape mid-drag cancels and restores the pre-drag tab order.
        let p_tab1_esc = tab_pos(&mut state, &ctx, "Beta");
        let p_tab2_esc = tab_pos(&mut state, &ctx, "Gamma");
        run_pass(&ctx, &mut state, vec![egui::Event::PointerMoved(p_tab1_esc)]);
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: p_tab1_esc,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerMoved(Pos2::new(
                p_tab2_esc.x + 40.0,
                p_tab1_esc.y,
            ))],
        );
        run_pass(&ctx, &mut state, press_with(Key::Escape, Modifiers::NONE));
        run_pass(
            &ctx,
            &mut state,
            vec![egui::Event::PointerButton {
                pos: Pos2::new(p_tab2_esc.x + 40.0, p_tab1_esc.y),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(
            state.visual_workspace_tabs(),
            vec!["agent-0", "tab-1", "tab-2", "tab-0"]
        );

        // 3. Drag tab-1 ("Beta") down to the right edge of the conversation area to split horizontally.
        state.select_agent("tab-0".into());
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let (_, page) = shapes_and_page(&mut state, &ctx);
        let p_tab1 = tab_pos(&mut state, &ctx, "Beta");
        let split_right = Pos2::new(page.right() - 40.0, page.top() + 140.0);
        drag(
            &ctx,
            &mut state,
            p_tab1,
            &[
                Pos2::new(p_tab1.x, p_tab1.y + 12.0),
                Pos2::new(split_right.x, split_right.y),
            ],
        );
        assert!(state.is_split(), "dropping a tab on the right side must open split view");
        assert_eq!(state.split_visible_agents(), vec!["tab-0", "tab-1"]);
        // Tearing off into split view must preserve the tab bar order.
        assert_eq!(
            state.visual_workspace_tabs(),
            vec!["agent-0", "tab-1", "tab-2", "tab-0"]
        );

        // 4. Drag tab-2 ("Gamma") down to the bottom of the right pane to create a 3rd pane.
        let p_tab2 = tab_pos(&mut state, &ctx, "Gamma");
        let right_pane_bottom = Pos2::new(page.left() + page.width() * 0.75, page.top() + 520.0);
        drag(
            &ctx,
            &mut state,
            p_tab2,
            &[
                Pos2::new(p_tab2.x, p_tab2.y + 12.0),
                right_pane_bottom,
            ],
        );
        assert_eq!(state.split_visible_agents(), vec!["tab-0", "tab-1", "tab-2"]);

        // 5. Dragging a split pane header onto the center of another pane swaps them.
        let left_pane_center = Pos2::new(page.left() + page.width() * 0.25, page.top() + 300.0);
        let right_top_header = Pos2::new(page.left() + page.width() * 0.65, page.top() + 15.0);
        drag(
            &ctx,
            &mut state,
            right_top_header,
            &[
                Pos2::new(right_top_header.x - 20.0, right_top_header.y + 20.0),
                left_pane_center,
            ],
        );
        let agents_after_swap = state.split_visible_agents();
        assert_eq!(agents_after_swap.len(), 3);
        assert_eq!(agents_after_swap[0], "tab-1");
        assert_eq!(agents_after_swap[1], "tab-0");

        // 6. Dragging a tab into an expanded tab group adds it to that group, and dragging it
        // back left past the group chip removes it from the group.
        state.unsplit_all(Some("tab-0".into()));
        let gid = state.create_tab_group(Some("tab-2".into()), Some("Work".into()));
        for _ in 0..4 {
            run_pass(&ctx, &mut state, Vec::new());
        }
        let p_beta = tab_pos(&mut state, &ctx, "Beta");
        let p_chip = tab_pos(&mut state, &ctx, "Work");
        drag(
            &ctx,
            &mut state,
            p_beta,
            &[
                Pos2::new(p_beta.x + 12.0, p_beta.y),
                Pos2::new(p_chip.x + 50.0, p_beta.y),
            ],
        );
        assert_eq!(
            state.tab_groups.group_of("tab-1").map(|g| g.id.as_str()),
            Some(gid.as_str())
        );

        let p_beta_in = tab_pos(&mut state, &ctx, "Beta");
        let p_chip_after = tab_pos(&mut state, &ctx, "Work");
        drag(
            &ctx,
            &mut state,
            p_beta_in,
            &[
                Pos2::new(p_beta_in.x - 12.0, p_beta_in.y),
                Pos2::new(p_chip_after.x - 50.0, p_beta_in.y),
            ],
        );
        assert!(state.tab_groups.group_of("tab-1").is_none());
    }

    #[test]
    fn window_title_formats_workspaces_worktrees_agents_and_views() {
        let (_, mut state) = test_ctx_and_state();
        state.agents.clear();
        state.workspaces.clear();
        state.selected_agent_id = None;
        state.selected_workspace_id = None;

        // Empty fallback.
        assert_eq!(window_title(&state), "TurboPaseo");

        // Regular main workspace + agent.
        let main_ws: crate::protocol::WorkspaceDescriptor = serde_json::from_value(serde_json::json!({
            "id": "ws-main",
            "projectDisplayName": "turbopaseo",
            "workspaceDirectory": "/tmp/turbopaseo",
            "workspaceKind": "main",
            "name": "main",
            "branch": "main"
        }))
        .expect("main workspace");
        state.workspaces.insert("ws-main".into(), main_ws);
        state.selected_workspace_id = Some("ws-main".into());
        assert_eq!(window_title(&state), "turbopaseo - TurboPaseo");

        let agent = AgentEntry::from_snapshot(
            AgentSnapshot {
                id: "a-main".into(),
                workspace_id: Some("ws-main".into()),
                cwd: "/tmp/turbopaseo".into(),
                title: Some("Investigate bug".into()),
                ..Default::default()
            },
            None,
        );
        state.agents.insert("a-main".into(), agent);
        state.selected_agent_id = Some("a-main".into());
        assert_eq!(window_title(&state), "Investigate bug · turbopaseo - TurboPaseo");

        // Git worktree + distinct agent.
        let wt_ws: crate::protocol::WorkspaceDescriptor = serde_json::from_value(serde_json::json!({
            "id": "ws-wt",
            "projectDisplayName": "turbopaseo",
            "workspaceDirectory": "/tmp/worktrees/fix-inbox",
            "workspaceKind": "worktree",
            "name": "fix-inbox",
            "branch": "fix-inbox"
        }))
        .expect("worktree workspace");
        state.workspaces.insert("ws-wt".into(), wt_ws);
        let wt_agent = AgentEntry::from_snapshot(
            AgentSnapshot {
                id: "a-wt".into(),
                workspace_id: Some("ws-wt".into()),
                cwd: "/tmp/worktrees/fix-inbox".into(),
                title: Some("Check red inbox item".into()),
                ..Default::default()
            },
            None,
        );
        state.agents.insert("a-wt".into(), wt_agent);
        state.selected_workspace_id = Some("ws-wt".into());
        state.selected_agent_id = Some("a-wt".into());
        assert_eq!(
            window_title(&state),
            "Check red inbox item · turbopaseo/fix-inbox - TurboPaseo"
        );

        // Agent title matching workspace name avoids duplicating it.
        state.agents.get_mut("a-wt").unwrap().snapshot.title = Some("fix-inbox".into());
        assert_eq!(window_title(&state), "turbopaseo/fix-inbox - TurboPaseo");

        // Long agent title is truncated cleanly while keeping workspace and app name intact.
        state.agents.get_mut("a-wt").unwrap().snapshot.title =
            Some("This is an extraordinarily verbose agent session title that exceeds the limit".into());
        let long_title = window_title(&state);
        assert!(long_title.contains('…'));
        assert!(long_title.ends_with(" · turbopaseo/fix-inbox - TurboPaseo"));

        // Workspace-scoped Terminal & Browser views include active worktree.
        state.active_view = ActiveView::Terminal;
        assert_eq!(window_title(&state), "Terminal · turbopaseo/fix-inbox - TurboPaseo");
        state.active_view = ActiveView::Browser;
        assert_eq!(window_title(&state), "Browser · turbopaseo/fix-inbox - TurboPaseo");

        // Non-workspace views show view name.
        state.active_view = ActiveView::Settings;
        assert_eq!(window_title(&state), "Settings - TurboPaseo");
        state.active_view = ActiveView::Processes;
        assert_eq!(window_title(&state), "Resources - TurboPaseo");
        state.active_view = ActiveView::Sweep;
        assert_eq!(window_title(&state), "Sweep - TurboPaseo");
        state.active_view = ActiveView::NewWorkspace;
        state.new_workspace.workspace_id = None;
        assert_eq!(window_title(&state), "New workspace - TurboPaseo");

        // Vibe mode takes precedence.
        state.vibe.active = true;
        assert_eq!(window_title(&state), "Vibe mode - TurboPaseo");
    }

    #[test]
    fn window_title_emits_viewport_command_only_when_title_changes() {
        let (ctx, mut state) = test_ctx_and_state();
        state.agents.clear();
        state.workspaces.clear();
        state.selected_agent_id = None;
        state.selected_workspace_id = None;
        state.last_window_title = APP_TITLE.to_owned();

        let mut time = 0.0;
        let mut run_titles = |state: &mut AppState| -> Vec<String> {
            time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| render_app(ui, state));
            out.textures_delta.clear();
            out.viewport_output
                .values()
                .flat_map(|vp| vp.commands.iter())
                .filter_map(|cmd| match cmd {
                    egui::ViewportCommand::Title(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        };

        // Initial state matches APP_TITLE ("TurboPaseo"), so no redundant ViewportCommand::Title is sent.
        assert!(run_titles(&mut state).is_empty());

        // Switching to a worktree + agent emits exactly one Title command.
        let wt_ws: crate::protocol::WorkspaceDescriptor = serde_json::from_value(serde_json::json!({
            "id": "ws-wt",
            "projectDisplayName": "turbopaseo",
            "workspaceDirectory": "/tmp/worktrees/fix-inbox",
            "workspaceKind": "worktree",
            "name": "fix-inbox",
            "branch": "fix-inbox"
        }))
        .expect("worktree");
        state.workspaces.insert("ws-wt".into(), wt_ws);
        let agent = AgentEntry::from_snapshot(
            AgentSnapshot {
                id: "a1".into(),
                workspace_id: Some("ws-wt".into()),
                cwd: "/tmp/worktrees/fix-inbox".into(),
                title: Some("Fix header".into()),
                ..Default::default()
            },
            None,
        );
        state.agents.insert("a1".into(), agent);
        state.select_agent("a1".into());
        assert_eq!(
            run_titles(&mut state),
            vec!["Fix header · turbopaseo/fix-inbox - TurboPaseo".to_owned()]
        );

        // Subsequent unchanged frames emit zero Title commands.
        assert!(run_titles(&mut state).is_empty());
        assert!(run_titles(&mut state).is_empty());

        // Switching to Settings emits one Title command, then stays quiet.
        state.open_view(ActiveView::Settings);
        assert_eq!(run_titles(&mut state), vec!["Settings - TurboPaseo".to_owned()]);
        assert!(run_titles(&mut state).is_empty());
    }

    #[test]
    fn toggling_experimental_setting_in_settings_view_invalidates_panes() {
        let (ctx, mut state) = test_ctx_and_state();
        ctx.enable_accesskit();
        state.config.settings_level = crate::config::SettingsLevel::Experimental;
        state.active_view = ActiveView::Settings;
        settings::open_experimental_section();
        let p = Palette::for_theme(ThemeKind::Light);
        let mut time = 0.0;

        let run_settings = |ctx: &egui::Context,
                            state: &mut AppState,
                            time: &mut f64,
                            events: Vec<egui::Event>|
         -> Vec<(String, Pos2)> {
            *time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 900.0))),
                time: Some(*time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_settings(ui, state, &p);
                });
            });
            let update = out
                .platform_output
                .accesskit_update
                .take()
                .expect("accesskit nodes");
            out.textures_delta.clear();
            update
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    let bounds = node.bounds()?;
                    let center = Pos2::new(
                        (bounds.x0 + bounds.x1) as f32 * 0.5,
                        (bounds.y0 + bounds.y1) as f32 * 0.5,
                    );
                    Some((node.label()?.to_owned(), center))
                })
                .collect()
        };

        let controls = run_settings(&ctx, &mut state, &mut time, Vec::new());
        let toggle_pos = controls
            .iter()
            .find(|(name, _)| name == "Porffor AOT compiled plugins")
            .unwrap_or_else(|| panic!("missing Experimental toggle in {controls:?}"))
            .1;
        state.changes = crate::pane::Changes::default();
        assert!(!state.config.experimental_aot_plugins);

        time += 1.0;
        run_settings(
            &ctx,
            &mut state,
            &mut time,
            vec![egui::Event::PointerMoved(toggle_pos)],
        );
        run_settings(
            &ctx,
            &mut state,
            &mut time,
            vec![egui::Event::PointerButton {
                pos: toggle_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run_settings(
            &ctx,
            &mut state,
            &mut time,
            vec![egui::Event::PointerButton {
                pos: toggle_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );

        assert!(state.config.experimental_aot_plugins);
        assert!(
            state.changes != crate::pane::Changes::default(),
            "toggling an experimental flag must invalidate panes"
        );
    }

    #[test]
    fn manager_dictation_shortcut_opens_anywhere_leaves_bare_space_alone_and_submits_or_cancels() {
        let (ctx, mut state) = test_ctx_and_state();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (_ev_tx, ev_rx) = crossbeam_channel::unbounded();
        state.client = Some(crate::client::DaemonClientHandle {
            cmd_tx: tx,
            event_rx: ev_rx,
        });
        state.connection = ConnectionState::Connected(Default::default());
        state.plugins.push(crate::plugins::PluginListItem {
            id: crate::manager::PLUGIN.into(),
            name: Some("Paseo Manager".into()),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });
        state.manager.agent_id = Some("mgr-agent-1".into());
        state.composer_text = "draft text".into();
        state.focus_composer = true;
        run_pass(&ctx, &mut state, vec![]);

        let shortcut_mod = if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD
        } else {
            Modifiers::ALT
        };

        let run_frame = |now: f64, events: Vec<egui::Event>, state: &mut AppState| {
            let mut input = raw_input(events);
            input.time = Some(now);
            input.focused = true;
            ctx.run_ui(input, |ui| render_app(ui, state))
                .textures_delta
                .clear();
        };

        // 1. Bare Space does NOT trigger Manager dictation and keeps normal typing intact.
        run_frame(
            1.0,
            vec![
                egui::Event::Key {
                    key: Key::Space,
                    physical_key: Some(Key::Space),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::Text(" ".into()),
            ],
            &mut state,
        );
        run_frame(
            1.1,
            vec![egui::Event::Key {
                key: Key::Space,
                physical_key: Some(Key::Space),
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            &mut state,
        );
        assert!(!state.manager.dictation.open);
        assert_eq!(state.composer_text, "draft text ");

        // 2. Platform shortcut (Cmd+Space on macOS, Alt+Space on Linux/Windows) opens the
        //    centered Manager dictation overlay even while focused in a non-empty composer,
        //    without inserting a space into the composer.
        run_frame(
            2.0,
            vec![
                egui::Event::Key {
                    key: Key::Space,
                    physical_key: Some(Key::Space),
                    pressed: true,
                    repeat: false,
                    modifiers: shortcut_mod,
                },
                egui::Event::Text(" ".into()),
            ],
            &mut state,
        );
        assert!(state.manager.dictation.open);
        assert!(matches!(state.space_hold, Some(SpaceHold::ManagerHeld { .. })));
        assert_eq!(state.composer_text, "draft text ");

        // 3. Releasing after hold threshold finalizes dictation and auto-sends to Manager agent.
        run_frame(
            2.35,
            vec![egui::Event::Key {
                key: Key::Space,
                physical_key: Some(Key::Space),
                pressed: false,
                repeat: false,
                modifiers: shortcut_mod,
            }],
            &mut state,
        );
        assert!(state.manager.dictation.auto_send_on_final);
        state.handle_manager_dictation_final(&ctx, "pin workspace api to top".into());
        assert!(!state.manager.dictation.open);
        let mut cmds = Vec::new();
        while let Ok(cmd) = rx.try_recv() {
            cmds.push(cmd);
        }
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                UiCommand::SendMessage { agent_id, text, .. }
                    if agent_id == "mgr-agent-1" && text == "pin workspace api to top"
            )),
            "expected SendMessage directly to Manager agent, got {cmds:?}"
        );

        // 4. Re-opening and pressing Escape cancels cleanly without sending.
        run_frame(
            3.0,
            vec![egui::Event::Key {
                key: Key::Space,
                physical_key: Some(Key::Space),
                pressed: true,
                repeat: false,
                modifiers: shortcut_mod,
            }],
            &mut state,
        );
        assert!(state.manager.dictation.open);
        run_frame(
            3.05,
            vec![
                egui::Event::Key {
                    key: Key::Space,
                    physical_key: Some(Key::Space),
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            &mut state,
        );
        assert!(!state.manager.dictation.open);
        while let Ok(cmd) = rx.try_recv() {
            assert!(
                !matches!(cmd, UiCommand::SendMessage { .. }),
                "Escape cancel must not send a message: {cmd:?}"
            );
        }
    }

    #[test]
    fn split_pane_maximize_shortcut_toggles_non_destructively_and_preserves_ratios() {
        let (ctx, mut state) = test_ctx_and_state();
        for id in ["agent-1", "agent-2"] {
            let snap = AgentSnapshot {
                id: id.into(),
                provider: "claude".into(),
                cwd: "/tmp/repo".into(),
                status: "idle".into(),
                title: Some(format!("Task {id}")),
                ..Default::default()
            };
            state
                .agents
                .insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.open_tabs = vec!["agent-0".into(), "agent-1".into(), "agent-2".into()];

        state.split_active(crate::tabs_layout::SplitAxis::Horizontal, Some("agent-1".into()));
        let active = state.split_layout.as_ref().unwrap().active_pane;
        state.split_pane(active, crate::tabs_layout::SplitAxis::Vertical, Some("agent-2".into()));
        state
            .split_layout
            .as_mut()
            .unwrap()
            .set_ratio_at_path(&[], 0.35);
        state
            .split_layout
            .as_mut()
            .unwrap()
            .set_ratio_at_path(&[true], 0.65);
        let original_root = state.split_layout.as_ref().unwrap().root.clone();

        // Ctrl+Shift+Enter maximizes the active split pane without mutating the split tree.
        run_pass(
            &ctx,
            &mut state,
            press_with(Key::Enter, Modifiers::COMMAND | Modifiers::SHIFT),
        );
        assert!(state.is_split_pane_maximized());
        assert_eq!(state.split_layout.as_ref().unwrap().root, original_root);

        // Pressing Ctrl+Shift+Enter again restores the exact previous split tree and ratios.
        run_pass(
            &ctx,
            &mut state,
            press_with(Key::Enter, Modifiers::COMMAND | Modifiers::SHIFT),
        );
        assert!(!state.is_split_pane_maximized());
        assert_eq!(state.split_layout.as_ref().unwrap().root, original_root);

        // Closing the maximized pane clears maximized state cleanly.
        run_pass(
            &ctx,
            &mut state,
            press_with(Key::Enter, Modifiers::COMMAND | Modifiers::SHIFT),
        );
        assert!(state.is_split_pane_maximized());
        let max_pane = state
            .split_layout
            .as_ref()
            .unwrap()
            .maximized_pane()
            .unwrap();
        state.close_split_pane(max_pane);
        assert!(!state.is_split_pane_maximized());
        assert!(state.is_split());
    }

    #[test]
    fn modifier_hold_shows_workspace_badges_after_150ms_and_clears_on_blur() {
        let (ctx, mut state) = test_ctx_and_state();
        for (i, id) in ["ws-1", "ws-2"].into_iter().enumerate() {
            let ws: crate::protocol::WorkspaceDescriptor = serde_json::from_value(serde_json::json!({
                "id": id,
                "projectDisplayName": "repo",
                "workspaceDirectory": format!("/tmp/repo-{i}"),
                "name": format!("Workspace {}", i + 1),
                "branch": format!("branch-{}", i + 1)
            }))
            .unwrap();
            state.workspaces.insert(id.into(), ws);
        }
        state.rebuild_sorted_workspaces();
        state.sidebar_tree.mark_dirty();

        let step = |time: f64, focused: bool, modifiers: Modifiers, mut events: Vec<egui::Event>, st: &mut AppState| {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let input = egui::RawInput {
                time: Some(time),
                focused,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| render_app(ui, st));
            out.textures_delta.clear();
        };

        // Hold Command/Ctrl at t=1.0 -> not shown yet at t=1.10 (100 ms).
        step(1.0, true, Modifiers::COMMAND, Vec::new(), &mut state);
        assert!(!state.jump_hints.shown);
        step(1.10, true, Modifiers::COMMAND, Vec::new(), &mut state);
        assert!(!state.jump_hints.shown);

        // At t=1.16 (160 ms >= 150 ms) -> badges are shown.
        step(1.16, true, Modifiers::COMMAND, Vec::new(), &mut state);
        assert!(state.jump_hints.shown);

        // Window blur immediately clears badges.
        step(
            1.20,
            false,
            Modifiers::COMMAND,
            vec![egui::Event::WindowFocused(false)],
            &mut state,
        );
        assert!(!state.jump_hints.shown);
    }

    #[test]
    fn custom_multi_key_chord_triggers_within_timeout_and_expires_after() {
        let (ctx, mut state) = test_ctx_and_state();
        state.config.keybindings.set_binding(
            ShortcutAction::CommandCenter,
            crate::keybindings::KeyChord::parse("Ctrl+Shift+O").unwrap(),
        );
        state.config.keybindings.set_binding(
            ShortcutAction::OpenSettings,
            crate::keybindings::KeyChord::parse("Ctrl+K, Ctrl+S").unwrap(),
        );

        let press_at = |time: f64, key: Key, modifiers: Modifiers, st: &mut AppState| {
            let input = egui::RawInput {
                time: Some(time),
                focused: true,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
                events: vec![
                    egui::Event::ModifiersChanged(modifiers),
                    egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers,
                    },
                ],
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| render_app(ui, st));
            out.textures_delta.clear();
        };

        // First key arms the chord without opening Settings yet.
        press_at(5.0, Key::K, Modifiers::COMMAND, &mut state);
        assert!(state.chord_state.is_pending());
        assert_ne!(state.active_view, ActiveView::Settings);

        // Second key within 1.2s triggers OpenSettings.
        press_at(5.6, Key::S, Modifiers::COMMAND, &mut state);
        assert!(!state.chord_state.is_pending());
        assert_eq!(state.active_view, ActiveView::Settings);

        // Toggle back, arm again, and let 1.2s expire -> Ctrl+S no longer triggers.
        state.active_view = ActiveView::Conversation;
        press_at(10.0, Key::K, Modifiers::COMMAND, &mut state);
        assert!(state.chord_state.is_pending());
        press_at(11.5, Key::S, Modifiers::COMMAND, &mut state);
        assert!(!state.chord_state.is_pending());
        assert_ne!(state.active_view, ActiveView::Settings);
    }

    #[test]
    fn settings_max_fps_change_updates_frame_pacer_and_reschedules_same_frame() {
        let (ctx, mut state) = test_ctx_and_state();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Duration>::new()));
        {
            let seen = std::sync::Arc::clone(&seen);
            ctx.set_request_repaint_callback(move |info| {
                seen.lock().unwrap().push(info.delay);
            });
        }
        {
            let pacer = state.frame_pacer.clone();
            ctx.map_request_repaint_callback(move |mut info| {
                info.delay = pacer.pace_delay(info.delay);
                info
            });
        }

        // Start at 15 FPS on Settings -> Appearance.
        state.config.max_fps = Some(15);
        state.sync_max_fps(&ctx);
        assert_eq!(state.frame_pacer.max_fps(), Some(15));
        state.active_view = ActiveView::Settings;
        state.focus_composer = false;

        let run_settings = |state: &mut AppState, events: Vec<egui::Event>| {
            state.frame_pacer.begin_frame();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 3600.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| render_app(ui, state));
            out.textures_delta.clear();
            out.shapes
        };

        let find_text = |shapes: &[egui::epaint::ClippedShape], needle: &str| -> Option<Pos2> {
            fn walk(shape: &egui::Shape, needle: &str) -> Option<Pos2> {
                match shape {
                    egui::Shape::Text(text) if text.galley.text() == needle => {
                        Some(text.visual_bounding_rect().center())
                    }
                    egui::Shape::Vec(items) => items.iter().find_map(|s| walk(s, needle)),
                    _ => None,
                }
            }
            shapes.iter().find_map(|c| walk(&c.shape, needle))
        };

        // Ensure Appearance section is open and find the "Uncapped" preset button.
        let shapes = run_settings(&mut state, Vec::new());
        let uncapped = find_text(&shapes, "Uncapped").expect("Uncapped preset in Appearance");

        // Simulate an active animation requesting an immediate repaint at 15 FPS (~66.7ms),
        // then clicking "Uncapped" during the next frame: render_app must update SharedFramePacer
        // and re-dispatch a 0ms repaint on that same frame without waiting for main.rs.
        seen.lock().unwrap().clear();
        let press = egui::Event::PointerButton {
            pos: uncapped,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        let release = egui::Event::PointerButton {
            pos: uncapped,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        };
        let _ = run_settings(&mut state, vec![egui::Event::PointerMoved(uncapped), press]);
        ctx.request_repaint();
        seen.lock().unwrap().clear();
        let _ = run_settings(&mut state, vec![egui::Event::PointerMoved(uncapped), release]);

        assert_eq!(state.config.max_fps, None);
        assert_eq!(state.frame_pacer.max_fps(), None);
        let delays = seen.lock().unwrap().clone();
        assert!(
            delays.contains(&Duration::ZERO),
            "expected immediate 0ms reschedule on same frame when raising cap to Uncapped, got {delays:?}"
        );
    }
}
