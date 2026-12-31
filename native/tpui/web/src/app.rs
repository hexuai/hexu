//! Desktop-parity 3-pane TPUI Web `egui` application shell:
//! left workspace/agent sidebar, top tab bar, centered conversation timeline with cached Markdown,
//! tool cards, inline permission approvals, floating rounded composer card, and toggleable right
//! Explorer rail (Files, Changes, Overview).

use crate::GraphicsBackend;
use crate::demo::{self, DemoServer, demo_diffs_for_workspace, demo_files_for_workspace};
use crate::fonts::{Weight, install_fonts, mono_font, ui_font};
use crate::icons::{
    Icon, paint_agent_status, paint_diffstat_blocks, paint_icon, paint_spinner,
    paint_workspace_badge,
};
use crate::markdown::{MarkdownCache, count_diff_lines, render_code_block, render_diff_block, render_markdown};
use crate::protocol::{
    AgentPermissionRequest, AgentSnapshot, AgentStatus, CreateAgentParams, PermissionAnswer,
    WorkspaceDescriptor, build_hello,
};
use crate::session::{ConnectionState, Session, TimelineRow};
use crate::theme::{Palette, ThemeMode};
use crate::transport::{TransportEvent, WebSocketTransport};
use crate::url_util::normalize_ws_url;
use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Key, Layout, Margin, Pos2, Rect, RichText, Role,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo,
};
use std::collections::BTreeSet;
use std::time::Duration;

const PING_INTERVAL_SECS: f64 = 20.0;
const BAR_HEIGHT: f32 = 40.0;
const SIDEBAR_WIDTH: f32 = 246.0;
const EXPLORER_WIDTH: f32 = 304.0;
const READING_MAX_WIDTH: f32 = 760.0;
const COMPOSER_DISC: f32 = 28.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExplorerTab {
    Files,
    #[default]
    Changes,
    Overview,
}

#[derive(Default)]
struct ConnectionDialog {
    open: bool,
    url_input: String,
    password_input: String,
    validation_error: Option<String>,
}

#[derive(Default)]
struct NewAgentDialog {
    open: bool,
    workspace_id: Option<String>,
    cwd: String,
    provider: String,
    title: String,
    initial_prompt: String,
}

struct ComposerPills {
    provider_idx: usize,
    model_idx: usize,
    thinking_idx: usize,
    permission_idx: usize,
}

impl Default for ComposerPills {
    fn default() -> Self {
        Self {
            provider_idx: 0,
            model_idx: 0,
            thinking_idx: 1,
            permission_idx: 0,
        }
    }
}

const PROVIDER_MODELS: &[(&str, &[&str])] = &[
    ("Claude", &["Sonnet", "Opus 4.6", "Haiku"]),
    ("Codex", &["GPT-5", "o4-mini"]),
    ("OpenCode", &["GLM-4.6", "DeepSeek"]),
];
const THINKING_LEVELS: &[&str] = &["Off", "Medium", "High"];
const PERMISSION_MODES: &[&str] = &["Ask", "Auto-edit", "Full auto"];

/// Top-level TPUI Web application state rendered by `eframe` on WASM and testable on host.
pub struct TpuiWebApp {
    ctx: egui::Context,
    pub backend: GraphicsBackend,
    pub theme: ThemeMode,
    pub daemon_url: String,
    pub same_origin_url: Option<String>,
    password: String,
    pub session: Session,
    pub transport: WebSocketTransport,
    /// Answers in place of `transport` when the page was opened as a demo.
    demo: Option<DemoServer>,
    client_id: String,
    sidebar_filter: String,
    connection_dialog: ConnectionDialog,
    new_agent_dialog: NewAgentDialog,
    last_ping_sec: f64,
    applied_theme: Option<ThemeMode>,
    fonts_installed: bool,
    auto_connected: bool,
    // 3-pane desktop chrome state
    pub show_sidebar: bool,
    pub show_explorer: bool,
    pub explorer_tab: ExplorerTab,
    pub open_tabs: Vec<String>,
    selected_file_preview: Option<String>,
    collapsed_diffs: BTreeSet<String>,
    composer_pills: ComposerPills,
    md_cache: MarkdownCache,
    demo_tabs_seeded: bool,
    focus_sidebar_search: bool,
}

impl TpuiWebApp {
    pub fn new(
        ctx: egui::Context,
        backend: GraphicsBackend,
        initial_url: String,
        same_origin_url: Option<String>,
    ) -> Self {
        let client_id = generate_client_id();
        let connection_dialog = ConnectionDialog {
            open: false,
            url_input: initial_url.clone(),
            password_input: String::new(),
            validation_error: None,
        };
        Self {
            ctx,
            backend,
            theme: ThemeMode::Light,
            daemon_url: initial_url,
            same_origin_url,
            password: String::new(),
            session: Session::default(),
            transport: WebSocketTransport::default(),
            demo: None,
            client_id,
            sidebar_filter: String::new(),
            connection_dialog,
            new_agent_dialog: NewAgentDialog::default(),
            last_ping_sec: 0.0,
            applied_theme: None,
            fonts_installed: false,
            auto_connected: false,
            show_sidebar: true,
            show_explorer: true,
            explorer_tab: ExplorerTab::Changes,
            open_tabs: Vec::new(),
            selected_file_preview: None,
            collapsed_diffs: BTreeSet::new(),
            composer_pills: ComposerPills::default(),
            md_cache: MarkdownCache::default(),
            demo_tabs_seeded: false,
            focus_sidebar_search: false,
        }
    }

    /// Uses the simulated server, so that the app never opens a connection.
    pub fn with_demo(mut self, demo: bool) -> Self {
        self.demo = demo.then(DemoServer::default);
        self
    }

    /// Sets the initial theme mode (`Light` by default).
    pub fn with_theme(mut self, theme: ThemeMode) -> Self {
        self.theme = theme;
        self
    }

    /// Initiates a WebSocket connection to `self.daemon_url`.
    pub fn connect_now(&mut self) {
        self.session.begin_connecting();
        if let Some(demo) = &mut self.demo {
            demo.connect();
            return;
        }
        if let Err(err) = self.transport.connect(&self.daemon_url, &self.ctx) {
            self.session.handle_disconnect(None, &err);
        }
    }

    /// Leaves demo mode (if active) and connects to a real Paseo server URL.
    pub fn connect_to_live_server(&mut self, url: String, password: String) {
        self.demo = None;
        self.demo_tabs_seeded = false;
        self.daemon_url = url;
        self.password = password;
        self.open_tabs.clear();
        self.selected_file_preview = None;
        self.session = Session::default();
        self.connect_now();
    }

    /// Cleanly disconnects from the current Paseo server.
    pub fn disconnect_now(&mut self) {
        self.transport.disconnect();
        self.session.handle_disconnect(Some(1000), "manual");
    }

    fn select_and_open_tab(&mut self, agent_id: &str) {
        if !self.open_tabs.iter().any(|id| id == agent_id) {
            self.open_tabs.push(agent_id.to_owned());
        }
        if self.session.selected_agent_id.as_deref() != Some(agent_id) {
            self.selected_file_preview = None;
            let frames = self.session.select_agent(agent_id);
            self.send_frames(frames);
            self.sync_composer_pills_from_selected();
        }
    }

    fn close_tab(&mut self, agent_id: &str) {
        let Some(pos) = self.open_tabs.iter().position(|id| id == agent_id) else {
            return;
        };
        self.open_tabs.remove(pos);
        if self.session.selected_agent_id.as_deref() == Some(agent_id) {
            let next = self
                .open_tabs
                .get(pos)
                .or_else(|| pos.checked_sub(1).and_then(|i| self.open_tabs.get(i)))
                .cloned();
            if let Some(next_id) = next {
                let frames = self.session.select_agent(&next_id);
                self.send_frames(frames);
                self.sync_composer_pills_from_selected();
            } else {
                self.session.selected_agent_id = None;
                self.session.timeline_rows.clear();
            }
        }
    }

    fn sync_composer_pills_from_selected(&mut self) {
        let Some(agent) = self.session.selected_agent() else {
            return;
        };
        let prov = agent.provider.to_ascii_lowercase();
        if let Some(idx) = PROVIDER_MODELS
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case(&prov))
        {
            self.composer_pills.provider_idx = idx;
            let models = PROVIDER_MODELS[idx].1;
            if let Some(model) = agent.model.as_deref() {
                if let Some(m_idx) = models
                    .iter()
                    .position(|m| m.to_ascii_lowercase().contains(&model.to_ascii_lowercase()))
                {
                    self.composer_pills.model_idx = m_idx;
                } else {
                    self.composer_pills.model_idx = 0;
                }
            }
        }
    }

    fn send_frames(&mut self, frames: Vec<String>) {
        if let Some(demo) = &mut self.demo {
            for frame in &frames {
                demo.receive(frame);
            }
            self.ctx.request_repaint();
            return;
        }
        for frame in frames {
            if let Err(err) = self.transport.send_text(&frame) {
                self.session.handle_disconnect(None, &err);
                self.transport.disconnect();
                break;
            }
        }
    }

    /// Drains pending WebSocket events and runs periodic keepalive pings.
    pub fn poll_transport(&mut self, now_sec: f64) {
        let was_creating = self.session.pending_create.is_some();
        let prev_selected = self.session.selected_agent_id.clone();
        let events = match &mut self.demo {
            Some(demo) => demo.poll(now_sec),
            None => self.transport.drain_events(),
        };
        for event in events {
            match event {
                TransportEvent::Open => {
                    let pw = (!self.password.is_empty()).then_some(self.password.as_str());
                    let hello = build_hello(&self.client_id, pw);
                    self.last_ping_sec = now_sec;
                    self.send_frames(vec![hello]);
                }
                TransportEvent::Message(raw) => {
                    let follow_up = self.session.receive_text(&raw);
                    if !follow_up.is_empty() {
                        self.send_frames(follow_up);
                    }
                }
                TransportEvent::Closed { code, reason } => {
                    self.session.handle_disconnect(Some(code), &reason);
                }
                TransportEvent::Error(err) => {
                    if !matches!(self.session.connection, ConnectionState::Error(_)) {
                        self.session.handle_disconnect(None, &err);
                    }
                }
            }
        }

        // Prune tabs whose agents were archived/removed
        self.open_tabs
            .retain(|id| self.session.agents.iter().any(|a| &a.id == id));

        // If a newly created agent was selected, open its tab automatically
        if self.session.selected_agent_id != prev_selected
            && let Some(new_id) = self.session.selected_agent_id.clone()
        {
            if !self.open_tabs.iter().any(|id| id == &new_id) {
                self.open_tabs.push(new_id);
            }
            self.sync_composer_pills_from_selected();
        }

        if let Some(demo) = &self.demo {
            if self.session.selected_agent_id.is_none() && !self.session.agents.is_empty() {
                if !self.demo_tabs_seeded {
                    self.demo_tabs_seeded = true;
                    self.open_tabs.push(demo::FIRST_AGENT.to_owned());
                    if self
                        .session
                        .agents
                        .iter()
                        .any(|a| a.id == "demo-checkout-copy")
                    {
                        self.open_tabs.push("demo-checkout-copy".to_owned());
                    }
                }
                let frames = self.session.select_agent(demo::FIRST_AGENT);
                self.send_frames(frames);
                self.sync_composer_pills_from_selected();
            } else if let Some(secs) = demo.next_in(now_sec) {
                self.ctx
                    .request_repaint_after(Duration::from_secs_f64(secs.max(0.016)));
            }
        }

        if was_creating
            && self.session.pending_create.is_none()
            && self.session.create_error.is_none()
        {
            self.new_agent_dialog.title.clear();
            self.new_agent_dialog.initial_prompt.clear();
            self.new_agent_dialog.open = false;
        }

        if self.demo.is_none()
            && self.session.connection.is_connected()
            && now_sec - self.last_ping_sec >= PING_INTERVAL_SECS
        {
            self.last_ping_sec = now_sec;
            if let Some(ping) = self.session.build_ping((now_sec * 1000.0) as u64) {
                self.send_frames(vec![ping]);
            }
        }
    }

    fn has_active_spinner(&self) -> bool {
        self.session
            .agents
            .iter()
            .any(|a| self.session.agent_status(a).is_active())
    }

    fn open_connection_dialog(&mut self) {
        self.connection_dialog.open = true;
        self.connection_dialog.url_input = self.daemon_url.clone();
        self.connection_dialog.password_input = self.password.clone();
        self.connection_dialog.validation_error = None;
    }

    /// Renders one complete frame of TPUI Web into `ui`.
    pub fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.fonts_installed {
            install_fonts(&ctx);
            self.fonts_installed = true;
        }
        if !self.auto_connected {
            self.auto_connected = true;
            self.connect_now();
        }

        let now_sec = ctx.input(|i| i.time);
        self.poll_transport(now_sec);

        if self.applied_theme != Some(self.theme) {
            self.theme.palette().apply_visuals(&ctx);
            self.applied_theme = Some(self.theme);
        }

        let palette = self.theme.palette();

        // Repaint ONLY when needed: active spinner (30fps), scheduled demo beat, or live ping.
        if self.has_active_spinner() {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if self.demo.is_none() && self.session.connection.is_connected() {
            let next_ping_in = (PING_INTERVAL_SECS - (now_sec - self.last_ping_sec)).max(1.0);
            ctx.request_repaint_after(Duration::from_secs_f64(next_ping_in));
        }

        let total_width = ui.available_width();
        let show_sidebar = self.show_sidebar && total_width >= 640.0;
        let show_explorer = self.show_explorer && total_width >= 980.0;

        if show_sidebar {
            self.render_sidebar(ui, palette, now_sec);
        }
        if show_explorer {
            self.render_explorer(ui, palette);
        }
        self.render_central_panel(ui, palette, now_sec, show_sidebar, show_explorer);
        self.render_connection_dialog(&ctx, palette);
        self.render_new_agent_dialog(&ctx, palette);
    }

    // -------------------------------------------------------------------------
    // Left Sidebar (~246px)
    // -------------------------------------------------------------------------

    fn render_sidebar(&mut self, ui: &mut Ui, palette: Palette, now_sec: f64) {
        let mut select_agent_id: Option<String> = None;
        let mut new_agent_ws_idx: Option<usize> = None;
        let mut open_new_default = false;
        let mut collapse_sidebar = false;
        let mut open_conn = false;
        let mut toggle_theme = false;

        egui::Panel::left("tpui_web_sidebar")
            .exact_size(SIDEBAR_WIDTH)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(palette.surface_sidebar)
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| {
                let panel_rect = ui.max_rect();
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // 1. Sidebar Top Header (40px, aligned with center tab bar & right explorer)
                let (hdr_rect, _) = ui.allocate_exact_size(
                    Vec2::new(panel_rect.width(), BAR_HEIGHT),
                    Sense::hover(),
                );
                let cy = hdr_rect.center().y;
                if icon_button_at(
                    ui,
                    palette,
                    Pos2::new(hdr_rect.left() + 20.0, cy),
                    Icon::PanelLeft,
                    "Hide sidebar",
                    false,
                    "sb_collapse",
                ) {
                    collapse_sidebar = true;
                }

                // Active workspace badge + name
                let active_ws_name = self.active_workspace_name();
                paint_workspace_badge(
                    ui.painter(),
                    Pos2::new(hdr_rect.left() + 46.0, cy),
                    18.0,
                    active_ws_name,
                );
                let title_left = hdr_rect.left() + 62.0;
                let title_max_w = (hdr_rect.right() - 62.0 - title_left).max(30.0);
                paint_clipped_text(
                    ui.painter(),
                    Pos2::new(title_left, cy),
                    title_max_w,
                    active_ws_name,
                    ui_font(Weight::SemiBold, 13.0),
                    palette.foreground,
                );

                // Search focus & Compose buttons
                if icon_button_at(
                    ui,
                    palette,
                    Pos2::new(hdr_rect.right() - 44.0, cy),
                    Icon::Search,
                    "Filter workspaces",
                    false,
                    "sb_search_btn",
                ) {
                    self.focus_sidebar_search = true;
                }
                if icon_button_at(
                    ui,
                    palette,
                    Pos2::new(hdr_rect.right() - 18.0, cy),
                    Icon::SquarePen,
                    "New agent",
                    false,
                    "sb_new_btn",
                ) && self.session.connection.is_connected()
                {
                    open_new_default = true;
                }

                ui.painter().hline(
                    hdr_rect.x_range(),
                    hdr_rect.bottom() - 0.5,
                    Stroke::new(1.0, palette.border),
                );

                // 2. Search Input Box
                ui.add_space(10.0);
                Frame::new()
                    .inner_margin(Margin::symmetric(10, 0))
                    .show(ui, |ui| {
                        let search_frame = Frame::new()
                            .fill(palette.surface0)
                            .stroke(Stroke::new(1.0, palette.border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin {
                                left: 26,
                                right: 8,
                                top: 5,
                                bottom: 5,
                            });
                        let resp = search_frame.show(ui, |ui| {
                            let id = ui.make_persistent_id("tpui_web_sidebar_search");
                            let te = ui.add(
                                TextEdit::singleline(&mut self.sidebar_filter)
                                    .id(id)
                                    .frame(Frame::NONE)
                                    .font(ui_font(Weight::Regular, 12.5))
                                    .hint_text("Filter workspaces")
                                    .desired_width(f32::INFINITY),
                            );
                            if self.focus_sidebar_search {
                                self.focus_sidebar_search = false;
                                te.request_focus();
                            }
                        });
                        paint_icon(
                            ui.painter(),
                            Icon::Search,
                            Pos2::new(resp.response.rect.left() + 14.0, resp.response.rect.center().y),
                            13.0,
                            palette.foreground_extra_muted,
                        );
                    });

                ui.add_space(10.0);

                // 3. Workspaces Section Header
                let (sec_rect, _) =
                    ui.allocate_exact_size(Vec2::new(panel_rect.width(), 24.0), Sense::hover());
                let sec_cy = sec_rect.center().y;
                ui.painter().text(
                    Pos2::new(sec_rect.left() + 12.0, sec_cy),
                    Align2::LEFT_CENTER,
                    "Workspaces",
                    ui_font(Weight::Medium, 11.5),
                    palette.foreground_muted,
                );
                let total_agents = self.session.agents.len();
                ui.painter().text(
                    Pos2::new(sec_rect.left() + 86.0, sec_cy),
                    Align2::LEFT_CENTER,
                    format!("{total_agents}"),
                    ui_font(Weight::Regular, 11.0),
                    palette.foreground_extra_muted,
                );
                if icon_button_at(
                    ui,
                    palette,
                    Pos2::new(sec_rect.right() - 18.0, sec_cy),
                    Icon::Plus,
                    "New agent",
                    false,
                    "sb_ws_add",
                ) && self.session.connection.is_connected()
                {
                    open_new_default = true;
                }

                ui.add_space(4.0);

                // 4. Scrollable Workspace & Agent Tree (reserve 66px for compact bottom footer)
                let footer_h = 66.0;
                let list_h = (ui.available_height() - footer_h).max(60.0);
                let filter = self.sidebar_filter.trim().to_ascii_lowercase();

                ui.allocate_ui_with_layout(
                    Vec2::new(panel_rect.width(), list_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ScrollArea::vertical()
                            .id_salt("tpui_web_sidebar_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;

                                if self.session.workspaces.is_empty()
                                    && self.session.agents.is_empty()
                                {
                                    Frame::new()
                                        .inner_margin(Margin::symmetric(12, 8))
                                        .show(ui, |ui| {
                                            let msg = if self.session.connection.is_connected() {
                                                "No active workspaces yet."
                                            } else {
                                                "Connect to a Paseo server to browse workspaces."
                                            };
                                            ui.label(
                                                RichText::new(msg)
                                                    .font(ui_font(Weight::Regular, 12.0))
                                                    .color(palette.foreground_muted),
                                            );
                                        });
                                    return;
                                }

                                let ws_count = self.session.workspaces.len();
                                let ag_count = self.session.agents.len();

                                for ws_idx in 0..ws_count {
                                    let ws = &self.session.workspaces[ws_idx];
                                    let ws_name = ws.display_name();
                                    let ws_dir = ws.directory();
                                    let ws_id = ws.id.as_str();

                                    let mut matching_agents = Vec::new();
                                    for a_idx in 0..ag_count {
                                        let a = &self.session.agents[a_idx];
                                        if a.workspace_id.as_deref() == Some(ws_id)
                                            && matches_filter(&filter, ws_name, a)
                                        {
                                            matching_agents.push(a_idx);
                                        }
                                    }

                                    let ws_matches = filter.is_empty()
                                        || ws_name.to_ascii_lowercase().contains(&filter)
                                        || ws_dir.to_ascii_lowercase().contains(&filter);
                                    if !ws_matches && matching_agents.is_empty() {
                                        continue;
                                    }

                                    // Workspace header row
                                    let (ws_rect, ws_resp) = ui.allocate_exact_size(
                                        Vec2::new(panel_rect.width(), 28.0),
                                        Sense::hover(),
                                    );
                                    let row_box = ws_rect.shrink2(Vec2::new(8.0, 0.0));
                                    if ws_resp.hovered() {
                                        ui.painter().rect_filled(
                                            row_box,
                                            CornerRadius::same(6),
                                            palette.surface_sidebar_hover,
                                        );
                                    }
                                    let wcy = ws_rect.center().y;
                                    paint_workspace_badge(
                                        ui.painter(),
                                        Pos2::new(ws_rect.left() + 22.0, wcy),
                                        16.0,
                                        ws_name,
                                    );
                                    paint_clipped_text(
                                        ui.painter(),
                                        Pos2::new(ws_rect.left() + 36.0, wcy),
                                        (ws_rect.width() - 78.0).max(20.0),
                                        ws_name,
                                        ui_font(Weight::Medium, 12.5),
                                        palette.foreground,
                                    );
                                    if ws_resp.hovered() {
                                        if icon_button_at(
                                            ui,
                                            palette,
                                            Pos2::new(ws_rect.right() - 18.0, wcy),
                                            Icon::Plus,
                                            &format!("New agent in {ws_name}"),
                                            false,
                                            ("ws_add", ws_idx),
                                        ) {
                                            new_agent_ws_idx = Some(ws_idx);
                                        }
                                    } else {
                                        ui.painter().text(
                                            Pos2::new(ws_rect.right() - 16.0, wcy),
                                            Align2::RIGHT_CENTER,
                                            format!("{}", matching_agents.len()),
                                            ui_font(Weight::Regular, 11.0),
                                            palette.foreground_extra_muted,
                                        );
                                    }

                                    // Nested agent rows with subtle vertical tree guide
                                    let group_top = ui.cursor().min.y;
                                    for &a_idx in &matching_agents {
                                        let agent = &self.session.agents[a_idx];
                                        let selected = self.session.selected_agent_id.as_deref()
                                            == Some(agent.id.as_str());
                                        let status = self.session.agent_status(agent);
                                        let unread = agent.requires_attention == Some(true)
                                            || (self.demo.is_some()
                                                && agent.id == "demo-checkout-copy");
                                        if paint_sidebar_agent_row(
                                            ui,
                                            palette,
                                            panel_rect.width(),
                                            agent,
                                            status,
                                            selected,
                                            unread,
                                            now_sec,
                                            a_idx,
                                        ) {
                                            select_agent_id = Some(agent.id.clone());
                                        }
                                    }
                                    let group_bottom = ui.cursor().min.y;
                                    if !matching_agents.is_empty() && group_bottom > group_top + 4.0 {
                                        ui.painter().vline(
                                            panel_rect.left() + 22.0,
                                            (group_top + 2.0)..=(group_bottom - 4.0),
                                            Stroke::new(1.0, palette.tree_guide),
                                        );
                                    }
                                    ui.add_space(6.0);
                                }

                                // Orphan agents not bound to a listed workspace
                                let mut orphan_indices = Vec::new();
                                for a_idx in 0..ag_count {
                                    let a = &self.session.agents[a_idx];
                                    let known = a.workspace_id.as_deref().is_some_and(|wid| {
                                        self.session.workspaces.iter().any(|w| w.id == wid)
                                    });
                                    if !known && matches_filter(&filter, "", a) {
                                        orphan_indices.push(a_idx);
                                    }
                                }
                                if !orphan_indices.is_empty() {
                                    if !self.session.workspaces.is_empty() {
                                        let (r, _) = ui.allocate_exact_size(
                                            Vec2::new(panel_rect.width(), 20.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().text(
                                            Pos2::new(r.left() + 14.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            "Other agents",
                                            ui_font(Weight::Medium, 11.0),
                                            palette.foreground_muted,
                                        );
                                    }
                                    for a_idx in orphan_indices {
                                        let agent = &self.session.agents[a_idx];
                                        let selected = self.session.selected_agent_id.as_deref()
                                            == Some(agent.id.as_str());
                                        let status = self.session.agent_status(agent);
                                        if paint_sidebar_agent_row(
                                            ui,
                                            palette,
                                            panel_rect.width(),
                                            agent,
                                            status,
                                            selected,
                                            agent.requires_attention == Some(true),
                                            now_sec,
                                            a_idx + 1000,
                                        ) {
                                            select_agent_id = Some(agent.id.clone());
                                        }
                                    }
                                }
                            });
                    },
                );

                // 5. Compact Bottom Footer (Host/Demo pill + Online status + Connect/Theme)
                let footer_rect = Rect::from_min_max(
                    Pos2::new(panel_rect.left(), panel_rect.bottom() - footer_h),
                    panel_rect.max,
                );
                ui.painter().hline(
                    footer_rect.x_range(),
                    footer_rect.top(),
                    Stroke::new(1.0, palette.border),
                );

                // Host selector / Connect button box
                let host_box = Rect::from_min_size(
                    Pos2::new(footer_rect.left() + 10.0, footer_rect.top() + 8.0),
                    Vec2::new(footer_rect.width() - 20.0, 28.0),
                );
                let host_resp = ui
                    .interact(host_box, ui.scope_id().with("sb_host_connect"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                host_resp.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, "Connect to Paseo server")
                });
                let host_fill = if host_resp.hovered() {
                    palette.surface_hover
                } else {
                    palette.surface0
                };
                ui.painter().rect(
                    host_box,
                    CornerRadius::same(6),
                    host_fill,
                    Stroke::new(1.0, palette.border),
                    StrokeKind::Inside,
                );
                paint_icon(
                    ui.painter(),
                    Icon::Plug,
                    Pos2::new(host_box.left() + 14.0, host_box.center().y),
                    13.0,
                    palette.foreground_muted,
                );
                let host_label = if self.demo.is_some() {
                    "Connect to server"
                } else if let Some(info) = &self.session.server_info
                    && !info.hostname.is_empty()
                {
                    info.hostname.as_str()
                } else {
                    "Paseo server"
                };
                paint_clipped_text(
                    ui.painter(),
                    Pos2::new(host_box.left() + 26.0, host_box.center().y),
                    host_box.width() - 48.0,
                    host_label,
                    ui_font(Weight::Medium, 12.0),
                    palette.foreground,
                );
                paint_icon(
                    ui.painter(),
                    Icon::ChevronDown,
                    Pos2::new(host_box.right() - 12.0, host_box.center().y),
                    12.0,
                    palette.foreground_extra_muted,
                );
                if host_resp.clicked() {
                    open_conn = true;
                }

                // Bottom status strip: status dot + Online/Demo + backend + theme toggle
                let status_y = footer_rect.bottom() - 15.0;
                let (dot_col, status_label) = if self.demo.is_some() {
                    (palette.dot_success, "Demo")
                } else {
                    match &self.session.connection {
                        ConnectionState::Connected => (palette.dot_success, "Online"),
                        ConnectionState::Connecting => (palette.dot_running, "Connecting"),
                        ConnectionState::Disconnected => (palette.dot_idle, "Offline"),
                        ConnectionState::Error(_) => (palette.dot_danger, "Error"),
                    }
                };
                ui.painter()
                    .circle_filled(Pos2::new(footer_rect.left() + 16.0, status_y), 3.5, dot_col);
                ui.painter().text(
                    Pos2::new(footer_rect.left() + 25.0, status_y),
                    Align2::LEFT_CENTER,
                    status_label,
                    ui_font(Weight::Medium, 11.5),
                    palette.foreground,
                );

                // Subtle graphics backend label with detailed tooltip
                let backend_rect = Rect::from_min_size(
                    Pos2::new(footer_rect.left() + 74.0, status_y - 9.0),
                    Vec2::new(62.0, 18.0),
                );
                let backend_resp = ui.interact(
                    backend_rect,
                    ui.scope_id().with("sb_backend_info"),
                    Sense::hover(),
                );
                ui.painter().text(
                    Pos2::new(backend_rect.left(), status_y),
                    Align2::LEFT_CENTER,
                    self.backend.short_label(),
                    ui_font(Weight::Regular, 11.0),
                    palette.foreground_extra_muted,
                );
                backend_resp.on_hover_text(self.backend.detail_text());

                // Theme quick toggle icon at bottom right of sidebar
                let theme_icon = if self.theme == ThemeMode::Light {
                    Icon::Moon
                } else {
                    Icon::Sun
                };
                if icon_button_at(
                    ui,
                    palette,
                    Pos2::new(footer_rect.right() - 18.0, status_y),
                    theme_icon,
                    &format!("Switch to {} theme", self.theme.toggle().label()),
                    false,
                    "sb_theme_btn",
                ) {
                    toggle_theme = true;
                }

                // Right vertical hairline separating sidebar from center pane
                ui.painter().vline(
                    panel_rect.right() - 0.5,
                    panel_rect.y_range(),
                    Stroke::new(1.0, palette.border),
                );
            });

        if collapse_sidebar {
            self.show_sidebar = false;
        }
        if toggle_theme {
            self.theme = self.theme.toggle();
        }
        if open_conn {
            self.open_connection_dialog();
        }
        if let Some(ws_idx) = new_agent_ws_idx {
            let ws = self.session.workspaces.get(ws_idx).cloned();
            self.open_new_agent_dialog(ws);
        } else if open_new_default {
            self.open_new_agent_dialog(None);
        }
        if let Some(id) = select_agent_id {
            self.select_and_open_tab(&id);
        }
    }

    // -------------------------------------------------------------------------
    // Right Explorer Rail (~304px): Files, Changes, Overview
    // -------------------------------------------------------------------------

    fn render_explorer(&mut self, ui: &mut Ui, palette: Palette) {
        let mut open_conn = false;
        let mut reload_timeline = false;
        let active_ws_id = self
            .session
            .selected_agent()
            .and_then(|a| a.workspace_id.clone());
        let active_ws = active_ws_id
            .as_deref()
            .and_then(|id| self.session.workspaces.iter().find(|w| w.id == id))
            .cloned()
            .or_else(|| self.session.workspaces.first().cloned());
        let diffs = demo_diffs_for_workspace(active_ws_id.as_deref());
        let files = demo_files_for_workspace(active_ws_id.as_deref());
        let diff_count = if self.demo.is_some() { diffs.len() } else { 0 };

        egui::Panel::right("tpui_web_explorer")
            .exact_size(EXPLORER_WIDTH)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(palette.surface_sidebar)
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| {
                let panel_rect = ui.max_rect();
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // Left hairline separating center pane from Explorer
                ui.painter().vline(
                    panel_rect.left() + 0.5,
                    panel_rect.y_range(),
                    Stroke::new(1.0, palette.border),
                );

                // Top Explorer Tab Strip (40px, aligned with center tab bar)
                let (hdr_rect, _) = ui.allocate_exact_size(
                    Vec2::new(panel_rect.width(), BAR_HEIGHT),
                    Sense::hover(),
                );
                let cy = hdr_rect.center().y;
                let mut x = hdr_rect.left() + 10.0;
                for (tab, label, count) in [
                    (ExplorerTab::Files, "Files", 0usize),
                    (ExplorerTab::Changes, "Changes", diff_count),
                    (ExplorerTab::Overview, "Overview", 0usize),
                ] {
                    let active = self.explorer_tab == tab;
                    let text = if count > 0 {
                        format!("{label} {count}")
                    } else {
                        label.to_owned()
                    };
                    let font = ui_font(if active { Weight::Medium } else { Weight::Regular }, 12.0);
                    let galley = ui.painter().layout_no_wrap(text.clone(), font, palette.foreground);
                    let w = galley.size().x + 16.0;
                    let pill_rect = Rect::from_min_size(Pos2::new(x, cy - 13.0), Vec2::new(w, 26.0));
                    let resp = ui
                        .interact(pill_rect, ui.scope_id().with(("exp_tab", label)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, label));
                    if active {
                        ui.painter().rect_filled(
                            pill_rect,
                            CornerRadius::same(6),
                            palette.surface_sidebar_selected,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            pill_rect,
                            CornerRadius::same(6),
                            palette.surface_sidebar_hover,
                        );
                    }
                    let fg = if active || resp.hovered() {
                        palette.foreground
                    } else {
                        palette.foreground_muted
                    };
                    ui.painter().text(
                        pill_rect.center(),
                        Align2::CENTER_CENTER,
                        text,
                        ui_font(if active { Weight::Medium } else { Weight::Regular }, 12.0),
                        fg,
                    );
                    if resp.clicked() {
                        self.explorer_tab = tab;
                    }
                    x += w + 4.0;
                }

                if icon_button_at(
                    ui,
                    palette,
                    Pos2::new(hdr_rect.right() - 18.0, cy),
                    Icon::RefreshCw,
                    "Refresh",
                    false,
                    "exp_refresh",
                ) {
                    reload_timeline = true;
                }

                ui.painter().hline(
                    hdr_rect.x_range(),
                    hdr_rect.bottom() - 0.5,
                    Stroke::new(1.0, palette.border),
                );

                // Body content
                ScrollArea::vertical()
                    .id_salt("tpui_web_explorer_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width((panel_rect.width() - 20.0).max(120.0));
                                match self.explorer_tab {
                                    ExplorerTab::Files => {
                                        self.render_explorer_files(ui, palette, files, active_ws.as_ref());
                                    }
                                    ExplorerTab::Changes => {
                                        self.render_explorer_changes(ui, palette, diffs);
                                    }
                                    ExplorerTab::Overview => {
                                        if self.render_explorer_overview(ui, palette, active_ws.as_ref()) {
                                            open_conn = true;
                                        }
                                    }
                                }
                            });
                    });
            });

        if open_conn {
            self.open_connection_dialog();
        }
        if reload_timeline {
            let frames = self.session.reload_selected_timeline();
            self.send_frames(frames);
        }
    }

    fn render_explorer_files(
        &mut self,
        ui: &mut Ui,
        palette: Palette,
        files: &[demo::DemoFile],
        active_ws: Option<&WorkspaceDescriptor>,
    ) {
        if self.demo.is_none() {
            Frame::new()
                .fill(palette.surface0)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Workspace directory")
                            .font(ui_font(Weight::SemiBold, 12.5))
                            .color(palette.foreground),
                    );
                    ui.add_space(4.0);
                    let dir = active_ws.map_or("No workspace selected", WorkspaceDescriptor::directory);
                    ui.label(
                        RichText::new(dir)
                            .font(mono_font(11.5))
                            .color(palette.foreground_muted),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Live remote file browsing connects via desktop TPUI or the Paseo daemon workspace API.")
                            .font(ui_font(Weight::Regular, 11.5))
                            .color(palette.foreground_extra_muted),
                    );
                });
            return;
        }

        if let Some(preview_path) = self.selected_file_preview.clone()
            && let Some(file) = files.iter().find(|f| f.path == preview_path)
        {
            ui.horizontal(|ui| {
                let back = ui
                    .add(
                        egui::Button::new(
                            RichText::new("All files")
                                .font(ui_font(Weight::Medium, 11.5))
                                .color(palette.foreground),
                        )
                        .fill(palette.surface0)
                        .stroke(Stroke::new(1.0, palette.border))
                        .corner_radius(CornerRadius::same(6)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if back.clicked() {
                    self.selected_file_preview = None;
                }
                ui.label(
                    RichText::new(file.path)
                        .font(mono_font(11.5))
                        .color(palette.foreground_muted),
                );
            });
            ui.add_space(8.0);
            render_code_block(ui, palette, file.language, file.content);
            return;
        }

        // Workspace path header
        if let Some(ws) = active_ws {
            ui.horizontal(|ui| {
                let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_icon(ui.painter(), Icon::FolderOpen, icon_r.center(), 14.0, palette.foreground_muted);
                ui.label(
                    RichText::new(ws.display_name())
                        .font(ui_font(Weight::SemiBold, 12.5))
                        .color(palette.foreground),
                );
                if let Some(branch) = ws.branch.as_deref() {
                    ui.label(
                        RichText::new(branch)
                            .font(mono_font(11.0))
                            .color(palette.foreground_extra_muted),
                    );
                }
            });
            ui.add_space(8.0);
        }

        Frame::new()
            .fill(palette.surface0)
            .stroke(Stroke::new(1.0, palette.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                for file in files {
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 28.0),
                        Sense::click(),
                    );
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, file.path));
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(5), palette.surface_hover);
                    }
                    paint_icon(
                        ui.painter(),
                        Icon::File,
                        Pos2::new(rect.left() + 14.0, rect.center().y),
                        14.0,
                        palette.foreground_muted,
                    );
                    paint_clipped_text(
                        ui.painter(),
                        Pos2::new(rect.left() + 28.0, rect.center().y),
                        rect.width() - 36.0,
                        file.path,
                        mono_font(12.0),
                        palette.foreground,
                    );
                    if resp.clicked() {
                        self.selected_file_preview = Some(file.path.to_owned());
                    }
                }
            });
    }

    fn render_explorer_changes(
        &mut self,
        ui: &mut Ui,
        palette: Palette,
        diffs: &[demo::DemoDiff],
    ) {
        if self.demo.is_none() {
            Frame::new()
                .fill(palette.surface0)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("No local diff snapshot")
                            .font(ui_font(Weight::Medium, 12.5))
                            .color(palette.foreground),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Edit tool diffs appear inline in the conversation timeline.")
                            .font(ui_font(Weight::Regular, 11.5))
                            .color(palette.foreground_muted),
                    );
                });
            return;
        }

        let total_add: usize = diffs.iter().map(|d| d.added).sum();
        let total_del: usize = diffs.iter().map(|d| d.removed).sum();

        // Top summary bar matching desktop TPUI Changes tab
        let (sum_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
        let cy = sum_rect.center().y;
        let add_txt = format!("+{total_add}");
        let del_txt = format!("-{total_del}");
        let add_g = ui
            .painter()
            .layout_no_wrap(add_txt, ui_font(Weight::SemiBold, 12.0), palette.diff_add_text);
        let add_w = add_g.size().x;
        ui.painter().galley(
            Pos2::new(sum_rect.left() + 2.0, cy - add_g.size().y * 0.5),
            add_g,
            palette.diff_add_text,
        );
        ui.painter().text(
            Pos2::new(sum_rect.left() + add_w + 8.0, cy),
            Align2::LEFT_CENTER,
            del_txt,
            ui_font(Weight::SemiBold, 12.0),
            palette.diff_del_text,
        );
        ui.painter().text(
            Pos2::new(sum_rect.right() - 2.0, cy),
            Align2::RIGHT_CENTER,
            format!("{} files", diffs.len()),
            ui_font(Weight::Regular, 11.5),
            palette.foreground_muted,
        );

        // Colored progress bar showing add/delete ratio
        let bar_rect = Rect::from_min_size(
            Pos2::new(sum_rect.left(), sum_rect.bottom() + 2.0),
            Vec2::new(sum_rect.width(), 2.5),
        );
        let total = (total_add + total_del).max(1) as f32;
        let add_frac = total_add as f32 / total;
        let split_x = bar_rect.left() + bar_rect.width() * add_frac;
        ui.painter().rect_filled(
            Rect::from_min_max(bar_rect.min, Pos2::new(split_x, bar_rect.max.y)),
            CornerRadius::same(1),
            palette.diff_add_text,
        );
        ui.painter().rect_filled(
            Rect::from_min_max(Pos2::new(split_x, bar_rect.min.y), bar_rect.max),
            CornerRadius::same(1),
            palette.diff_del_text,
        );
        ui.add_space(10.0);

        for diff in diffs {
            let collapsed = self.collapsed_diffs.contains(diff.path);
            Frame::new()
                .fill(palette.surface0)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let (hdr, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 30.0),
                        Sense::click(),
                    );
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, diff.path));
                    if resp.hovered() {
                        ui.painter().rect_filled(
                            hdr,
                            CornerRadius {
                                nw: 8,
                                ne: 8,
                                sw: if collapsed { 8 } else { 0 },
                                se: if collapsed { 8 } else { 0 },
                            },
                            palette.surface_hover,
                        );
                    }
                    let hcy = hdr.center().y;
                    paint_icon(
                        ui.painter(),
                        if collapsed { Icon::ChevronRight } else { Icon::ChevronDown },
                        Pos2::new(hdr.left() + 12.0, hcy),
                        12.0,
                        palette.foreground_muted,
                    );
                    let name_g = ui.painter().layout_no_wrap(
                        diff.path.to_owned(),
                        ui_font(Weight::SemiBold, 12.0),
                        palette.foreground,
                    );
                    let name_w = name_g.size().x;
                    ui.painter().galley(
                        Pos2::new(hdr.left() + 24.0, hcy - name_g.size().y * 0.5),
                        name_g,
                        palette.foreground,
                    );
                    ui.painter().text(
                        Pos2::new(hdr.left() + 24.0 + name_w + 5.0, hcy),
                        Align2::LEFT_CENTER,
                        diff.dir,
                        ui_font(Weight::Regular, 11.0),
                        palette.foreground_extra_muted,
                    );

                    // Right-aligned diffstat blocks + counts
                    let blocks_left = hdr.right() - 32.0;
                    paint_diffstat_blocks(
                        ui.painter(),
                        palette,
                        Pos2::new(blocks_left, hcy),
                        diff.added,
                        diff.removed,
                    );
                    let mut stat_x = blocks_left - 6.0;
                    if diff.removed > 0 {
                        let txt = format!("-{}", diff.removed);
                        let g = ui.painter().layout_no_wrap(
                            txt,
                            ui_font(Weight::Medium, 11.0),
                            palette.diff_del_text,
                        );
                        stat_x -= g.size().x;
                        ui.painter().galley(
                            Pos2::new(stat_x, hcy - g.size().y * 0.5),
                            g,
                            palette.diff_del_text,
                        );
                        stat_x -= 4.0;
                    }
                    if diff.added > 0 {
                        let txt = format!("+{}", diff.added);
                        let g = ui.painter().layout_no_wrap(
                            txt,
                            ui_font(Weight::Medium, 11.0),
                            palette.diff_add_text,
                        );
                        stat_x -= g.size().x;
                        ui.painter().galley(
                            Pos2::new(stat_x, hcy - g.size().y * 0.5),
                            g,
                            palette.diff_add_text,
                        );
                    }

                    if resp.clicked() {
                        if collapsed {
                            self.collapsed_diffs.remove(diff.path);
                        } else {
                            self.collapsed_diffs.insert(diff.path.to_owned());
                        }
                    }

                    if !collapsed {
                        ui.painter().hline(
                            hdr.x_range(),
                            hdr.bottom(),
                            Stroke::new(1.0, palette.border),
                        );
                        let mut old_ln = diff.start_old;
                        let mut new_ln = diff.start_new;
                        let row_w = ui.available_width();
                        for line in diff.lines {
                            let (bg, fg, sign, ln_text) = if let Some(rest) = line.strip_prefix('+') {
                                let ln = new_ln;
                                new_ln += 1;
                                (Some(palette.diff_add_bg), palette.diff_add_text, "+", (format!("{ln:>2}"), rest))
                            } else if let Some(rest) = line.strip_prefix('-') {
                                let ln = old_ln;
                                old_ln += 1;
                                (Some(palette.diff_del_bg), palette.diff_del_text, "-", (format!("{ln:>2}"), rest))
                            } else {
                                let ln = new_ln;
                                old_ln += 1;
                                new_ln += 1;
                                let rest = line.strip_prefix(' ').unwrap_or(line);
                                (None, palette.foreground, " ", (format!("{ln:>2}"), rest))
                            };
                            let (lr, _) =
                                ui.allocate_exact_size(Vec2::new(row_w, 18.0), Sense::hover());
                            if let Some(fill) = bg {
                                ui.painter().rect_filled(lr, CornerRadius::ZERO, fill);
                            }
                            let lcy = lr.center().y;
                            ui.painter().text(
                                Pos2::new(lr.left() + 6.0, lcy),
                                Align2::LEFT_CENTER,
                                ln_text.0,
                                mono_font(10.5),
                                palette.foreground_extra_muted,
                            );
                            ui.painter().text(
                                Pos2::new(lr.left() + 28.0, lcy),
                                Align2::LEFT_CENTER,
                                sign,
                                mono_font(11.0),
                                fg,
                            );
                            paint_clipped_text(
                                ui.painter(),
                                Pos2::new(lr.left() + 40.0, lcy),
                                (lr.width() - 46.0).max(20.0),
                                ln_text.1,
                                mono_font(11.0),
                                fg,
                            );
                        }
                        ui.add_space(4.0);
                    }
                });
            ui.add_space(8.0);
        }
    }

    fn render_explorer_overview(
        &self,
        ui: &mut Ui,
        palette: Palette,
        active_ws: Option<&WorkspaceDescriptor>,
    ) -> bool {
        let mut connect_clicked = false;

        // Active Workspace Card
        Frame::new()
            .fill(palette.surface0)
            .stroke(Stroke::new(1.0, palette.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Workspace")
                        .font(ui_font(Weight::SemiBold, 12.5))
                        .color(palette.foreground),
                );
                ui.add_space(8.0);
                if let Some(ws) = active_ws {
                    overview_kv(ui, palette, "Name", ws.display_name());
                    if let Some(branch) = ws.branch.as_deref() {
                        overview_kv(ui, palette, "Branch", branch);
                    }
                    overview_kv(ui, palette, "Directory", ws.directory());
                } else {
                    ui.label(
                        RichText::new("No active workspace")
                            .font(ui_font(Weight::Regular, 12.0))
                            .color(palette.foreground_muted),
                    );
                }
            });

        ui.add_space(10.0);

        // Active Agent Card
        if let Some(agent) = self.session.selected_agent() {
            let status = self.session.agent_status(agent);
            Frame::new()
                .fill(palette.surface0)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Active agent")
                            .font(ui_font(Weight::SemiBold, 12.5))
                            .color(palette.foreground),
                    );
                    ui.add_space(8.0);
                    overview_kv(ui, palette, "Title", agent.display_title());
                    overview_kv(ui, palette, "Status", status.label());
                    overview_kv(ui, palette, "Provider", &agent.provider);
                    if let Some(model) = agent.model.as_deref() {
                        overview_kv(ui, palette, "Model", model);
                    }
                    overview_kv(
                        ui,
                        palette,
                        "Messages",
                        &self.session.timeline_rows.len().to_string(),
                    );
                });
            ui.add_space(10.0);
        }

        // Session & Graphics Card
        Frame::new()
            .fill(palette.surface0)
            .stroke(Stroke::new(1.0, palette.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Session & Runtime")
                        .font(ui_font(Weight::SemiBold, 12.5))
                        .color(palette.foreground),
                );
                ui.add_space(8.0);
                let mode = if self.demo.is_some() {
                    "Interactive demo"
                } else {
                    self.session.connection.label()
                };
                overview_kv(ui, palette, "Mode", mode);
                overview_kv(ui, palette, "Renderer", self.backend.short_label());
                if self.demo.is_none() {
                    overview_kv(ui, palette, "Server", &self.daemon_url);
                }
                ui.add_space(10.0);
                let btn_label = if self.demo.is_some() {
                    "Connect to a Paseo server"
                } else {
                    "Connection settings"
                };
                let btn = ui
                    .add(
                        egui::Button::new(
                            RichText::new(btn_label)
                                .font(ui_font(Weight::Medium, 12.0))
                                .color(palette.accent_foreground),
                        )
                        .fill(palette.accent)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(ui.available_width(), 28.0)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if btn.clicked() {
                    connect_clicked = true;
                }
            });

        connect_clicked
    }

    // -------------------------------------------------------------------------
    // Center Pane: Top Tab Bar + Conversation Timeline + Floating Composer
    // -------------------------------------------------------------------------

    fn render_central_panel(
        &mut self,
        ui: &mut Ui,
        palette: Palette,
        now_sec: f64,
        sidebar_visible: bool,
        explorer_visible: bool,
    ) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(palette.surface0).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // 1. Unified 40px Top Tab Bar
                self.render_tab_bar(ui, palette, now_sec, sidebar_visible, explorer_visible);

                // 2. Connection Error or Transient Notice banner (inside centered column)
                let error_banner = self
                    .session
                    .connection
                    .error_message()
                    .map(ToOwned::to_owned);
                let notice_banner = self.session.last_notice.clone();

                if error_banner.is_some() || notice_banner.is_some() {
                    ui.add_space(8.0);
                    let avail_w = ui.available_width();
                    let col_w = (avail_w - 48.0).min(READING_MAX_WIDTH).max(260.0);
                    let pad_x = ((avail_w - col_w) * 0.5).max(12.0);
                    Frame::new()
                        .inner_margin(Margin::symmetric(pad_x as i8, 0))
                        .show(ui, |ui| {
                            if let Some(err) = error_banner {
                                Frame::new()
                                    .fill(palette.surface1)
                                    .stroke(Stroke::new(1.0, palette.destructive))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new("Connection error:")
                                                    .font(ui_font(Weight::SemiBold, 12.5))
                                                    .color(palette.status_danger),
                                            );
                                            ui.label(
                                                RichText::new(&err)
                                                    .font(ui_font(Weight::Regular, 12.5))
                                                    .color(palette.foreground),
                                            );
                                            if ui.button("Reconnect").clicked() {
                                                self.connect_now();
                                            }
                                            if ui.button("Settings").clicked() {
                                                self.open_connection_dialog();
                                            }
                                        });
                                    });
                            }
                            if let Some(notice) = notice_banner {
                                Frame::new()
                                    .fill(palette.surface1)
                                    .stroke(Stroke::new(1.0, palette.border_accent))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(12, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(notice)
                                                    .font(ui_font(Weight::Regular, 12.0))
                                                    .color(palette.status_warning),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if ui.small_button("Dismiss").clicked() {
                                                    self.session.last_notice = None;
                                                }
                                            });
                                        });
                                    });
                            }
                        });
                }

                if self.session.selected_agent_id.is_none()
                    || self.session.selected_agent().is_none()
                {
                    self.render_empty_state(ui, palette);
                    return;
                }

                // 3. Conversation Timeline + Floating Rounded Composer Card
                let has_status_strip = self.has_composer_status_pills();
                let composer_reserve = if self.session.send_error.is_some() {
                    156.0
                } else if has_status_strip {
                    138.0
                } else {
                    112.0
                };
                let timeline_h = (ui.available_height() - composer_reserve).max(120.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), timeline_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.render_timeline(ui, palette, now_sec);
                    },
                );

                self.render_composer(ui, palette, now_sec);
            });
    }

    fn render_tab_bar(
        &mut self,
        ui: &mut Ui,
        palette: Palette,
        now_sec: f64,
        sidebar_visible: bool,
        explorer_visible: bool,
    ) {
        let mut select_tab: Option<String> = None;
        let mut close_tab: Option<String> = None;
        let mut open_new = false;
        let mut toggle_theme = false;
        let mut toggle_explorer = false;
        let mut toggle_sidebar = false;
        let mut open_conn = false;

        let width = ui.available_width();
        let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(width, BAR_HEIGHT), Sense::hover());
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::ZERO, palette.surface_sidebar);
        let cy = bar_rect.center().y;

        let mut left_x = bar_rect.left() + 8.0;

        // Show Sidebar open icon when sidebar is hidden
        if !sidebar_visible {
            if icon_button_at(
                ui,
                palette,
                Pos2::new(left_x + 12.0, cy),
                Icon::PanelLeft,
                "Show sidebar",
                false,
                "tb_open_sb",
            ) {
                toggle_sidebar = true;
            }
            left_x += 30.0;
        }

        // Right-side controls (measured right-to-left)
        let mut right_x = bar_rect.right() - 10.0;

        // Toggle Explorer panel icon button
        if icon_button_at(
            ui,
            palette,
            Pos2::new(right_x - 12.0, cy),
            Icon::PanelRight,
            if explorer_visible {
                "Hide Explorer"
            } else {
                "Show Explorer"
            },
            explorer_visible,
            "tb_explorer",
        ) {
            toggle_explorer = true;
        }
        right_x -= 30.0;

        // Light / Dark theme toggle icon button
        let theme_icon = if self.theme == ThemeMode::Light {
            Icon::Moon
        } else {
            Icon::Sun
        };
        if icon_button_at(
            ui,
            palette,
            Pos2::new(right_x - 12.0, cy),
            theme_icon,
            &format!("Switch to {} theme", self.theme.toggle().label()),
            false,
            "tb_theme",
        ) {
            toggle_theme = true;
        }
        right_x -= 30.0;

        // Subtle compact Demo / Server status pill
        let (badge_text, badge_dot, badge_tip) = if self.demo.is_some() {
            (
                "Demo",
                palette.dot_success,
                "Sample data running locally in your browser. Click to connect a Paseo server.",
            )
        } else {
            match &self.session.connection {
                ConnectionState::Connected => (
                    "Connected",
                    palette.dot_success,
                    "Connected to Paseo server. Click for connection settings.",
                ),
                ConnectionState::Connecting => (
                    "Connecting",
                    palette.dot_running,
                    "Connecting to Paseo server...",
                ),
                ConnectionState::Disconnected => (
                    "Offline",
                    palette.dot_idle,
                    "Disconnected. Click to connect.",
                ),
                ConnectionState::Error(_) => (
                    "Error",
                    palette.dot_danger,
                    "Connection error. Click for settings.",
                ),
            }
        };
        let badge_g = ui
            .painter()
            .layout_no_wrap(badge_text.to_owned(), ui_font(Weight::Medium, 11.5), palette.foreground_muted);
        let badge_w = badge_g.size().x + 26.0;
        let badge_rect = Rect::from_min_size(
            Pos2::new(right_x - badge_w - 4.0, cy - 12.0),
            Vec2::new(badge_w, 24.0),
        );
        let badge_resp = ui
            .interact(badge_rect, ui.scope_id().with("tb_conn_badge"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        badge_resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, badge_text));
        ui.painter().rect(
            badge_rect,
            CornerRadius::same(99),
            if badge_resp.hovered() {
                palette.surface_sidebar_hover
            } else {
                palette.surface0
            },
            Stroke::new(1.0, palette.border),
            StrokeKind::Inside,
        );
        ui.painter()
            .circle_filled(Pos2::new(badge_rect.left() + 10.0, cy), 3.0, badge_dot);
        ui.painter().galley(
            Pos2::new(badge_rect.left() + 18.0, cy - badge_g.size().y * 0.5),
            badge_g,
            palette.foreground_muted,
        );
        if badge_resp.on_hover_text(badge_tip).clicked() {
            open_conn = true;
        }
        right_x = badge_rect.left() - 8.0;

        // Open Agent Tabs
        let tabs_limit_x = (right_x - 32.0).max(left_x + 40.0);
        let mut x = left_x;
        let tab_count = self.open_tabs.len();
        for idx in 0..tab_count {
            let tab_id = &self.open_tabs[idx];
            let Some(agent) = self.session.agents.iter().find(|a| &a.id == tab_id) else {
                continue;
            };
            let active = self.session.selected_agent_id.as_deref() == Some(tab_id.as_str());
            let status = self.session.agent_status(agent);
            let title = agent.display_title();
            let font = ui_font(if active { Weight::Medium } else { Weight::Regular }, 12.5);
            let g = ui.painter().layout_no_wrap(title.to_owned(), font.clone(), palette.foreground);
            let tab_w = (g.size().x + 54.0).clamp(110.0, 224.0);
            if x + tab_w > tabs_limit_x && idx > 0 {
                break;
            }
            let tab_rect = Rect::from_min_size(Pos2::new(x, cy - 14.0), Vec2::new(tab_w, 28.0));
            let close_rect = Rect::from_center_size(
                Pos2::new(tab_rect.right() - 14.0, cy),
                Vec2::splat(18.0),
            );
            let tab_resp = ui
                .interact(tab_rect, ui.scope_id().with(("top_tab", idx, tab_id)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let close_resp = ui
                .interact(
                    close_rect,
                    ui.scope_id().with(("top_tab_x", idx, tab_id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);

            tab_resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, title));
            close_resp.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("Close tab {title}"))
            });

            if active {
                ui.painter().rect_filled(
                    tab_rect,
                    CornerRadius::same(6),
                    palette.surface_sidebar_selected,
                );
            } else if tab_resp.hovered() || close_resp.hovered() {
                ui.painter().rect_filled(
                    tab_rect,
                    CornerRadius::same(6),
                    palette.surface_sidebar_hover,
                );
            }

            paint_agent_status(
                ui.painter(),
                palette,
                Pos2::new(tab_rect.left() + 14.0, cy),
                status,
                false,
                now_sec,
            );
            let fg = if active || tab_resp.hovered() {
                palette.foreground
            } else {
                palette.foreground_muted
            };
            paint_clipped_text(
                ui.painter(),
                Pos2::new(tab_rect.left() + 26.0, cy),
                (tab_rect.width() - 50.0).max(20.0),
                title,
                font,
                fg,
            );

            if active || tab_resp.hovered() || close_resp.hovered() {
                if close_resp.hovered() {
                    ui.painter().rect_filled(
                        close_rect,
                        CornerRadius::same(4),
                        palette.hover_fill(),
                    );
                }
                paint_icon(
                    ui.painter(),
                    Icon::X,
                    close_rect.center(),
                    11.0,
                    if close_resp.hovered() {
                        palette.foreground
                    } else {
                        palette.foreground_muted
                    },
                );
            }

            if close_resp.clicked() {
                close_tab = Some(tab_id.clone());
            } else if tab_resp.clicked() {
                select_tab = Some(tab_id.clone());
            }

            x += tab_w + 4.0;
        }

        // `+` New Tab button right beside the last tab
        if icon_button_at(
            ui,
            palette,
            Pos2::new((x + 12.0).min(right_x - 14.0), cy),
            Icon::Plus,
            "New agent tab",
            false,
            "tb_new_tab",
        ) && self.session.connection.is_connected()
        {
            open_new = true;
        }

        // Bottom hairline aligned with left sidebar & right explorer
        ui.painter().hline(
            bar_rect.x_range(),
            bar_rect.bottom() - 0.5,
            Stroke::new(1.0, palette.border),
        );

        if toggle_sidebar {
            self.show_sidebar = true;
        }
        if toggle_explorer {
            self.show_explorer = !self.show_explorer;
        }
        if toggle_theme {
            self.theme = self.theme.toggle();
        }
        if open_conn {
            self.open_connection_dialog();
        }
        if open_new {
            self.open_new_agent_dialog(None);
        }
        if let Some(id) = close_tab {
            self.close_tab(&id);
        } else if let Some(id) = select_tab {
            self.select_and_open_tab(&id);
        }
    }

    fn render_empty_state(&mut self, ui: &mut Ui, palette: Palette) {
        ui.vertical_centered(|ui| {
            ui.add_space(72.0);
            paint_workspace_badge(ui.painter(), ui.cursor().min + Vec2::new(0.0, 14.0), 32.0, "T");
            ui.add_space(40.0);
            ui.label(
                RichText::new("TurboPaseo")
                    .font(ui_font(Weight::SemiBold, 20.0))
                    .color(palette.foreground),
            );
            ui.add_space(6.0);
            let subtitle = if self.session.connection.is_connected() {
                "Pick an agent from the sidebar or start a new one."
            } else {
                "Connect to a Paseo server over WebSocket to start coding."
            };
            ui.label(
                RichText::new(subtitle)
                    .font(ui_font(Weight::Regular, 13.5))
                    .color(palette.foreground_muted),
            );
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 220.0).max(0.0) * 0.5);
                if self.session.connection.is_connected() {
                    let btn = ui.add(
                        egui::Button::new(
                            RichText::new("New agent")
                                .font(ui_font(Weight::Medium, 13.0))
                                .color(palette.accent_foreground),
                        )
                        .fill(palette.accent)
                        .corner_radius(CornerRadius::same(6)),
                    );
                    if btn.clicked() {
                        self.open_new_agent_dialog(None);
                    }
                } else {
                    let btn = ui.add(
                        egui::Button::new(
                            RichText::new("Connect")
                                .font(ui_font(Weight::Medium, 13.0))
                                .color(palette.accent_foreground),
                        )
                        .fill(palette.accent)
                        .corner_radius(CornerRadius::same(6)),
                    );
                    if btn.clicked() {
                        self.connect_now();
                    }
                }
                if ui.button("Connection settings").clicked() {
                    self.open_connection_dialog();
                }
            });
        });
    }

    fn render_timeline(&mut self, ui: &mut Ui, palette: Palette, now_sec: f64) {
        let mut load_older = false;
        let mut permission_decision: Option<(String, String, PermissionAnswer)> = None;

        let agent_id = self.session.selected_agent_id.clone().unwrap_or_default();
        let (agent_provider, agent_model, agent_running) = self
            .session
            .selected_agent()
            .map(|a| {
                (
                    a.provider.clone(),
                    a.model.clone().unwrap_or_default(),
                    self.session.agent_status(a).is_active(),
                )
            })
            .unwrap_or_default();

        ScrollArea::vertical()
            .id_salt("tpui_web_timeline_scroll")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let col_w = (avail_w - 48.0).min(READING_MAX_WIDTH).max(280.0);
                let pad_x = ((avail_w - col_w) * 0.5).floor().max(16.0);

                Frame::new()
                    .inner_margin(Margin {
                        left: pad_x as i8,
                        right: pad_x as i8,
                        top: 20,
                        bottom: 16,
                    })
                    .show(ui, |ui| {
                        ui.set_width(col_w);
                        ui.spacing_mut().item_spacing.y = 0.0;

                        if self.session.timeline_has_older {
                            ui.horizontal(|ui| {
                                if ui.button("Load older messages").clicked() {
                                    load_older = true;
                                }
                            });
                            ui.add_space(12.0);
                        }

                        if let Some(err) = &self.session.timeline_error {
                            Frame::new()
                                .fill(palette.surface1)
                                .stroke(Stroke::new(1.0, palette.destructive))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("Timeline error: {err}"))
                                            .color(palette.status_danger),
                                    );
                                });
                            ui.add_space(12.0);
                        }

                        if self.session.timeline_loading && self.session.timeline_rows.is_empty() {
                            ui.label(
                                RichText::new("Loading conversation...")
                                    .font(ui_font(Weight::Regular, 13.0))
                                    .color(palette.foreground_muted),
                            );
                            return;
                        }

                        if self.session.timeline_rows.is_empty() {
                            ui.label(
                                RichText::new("No messages yet. Send a message below to begin.")
                                    .font(ui_font(Weight::Regular, 13.0))
                                    .color(palette.foreground_muted),
                            );
                            return;
                        }

                        let row_count = self.session.timeline_rows.len();
                        let mut i = 0usize;
                        while i < row_count {
                            if i > 0 {
                                ui.add_space(14.0);
                            }
                            // Group 2+ consecutive ToolCall rows into a sleek collapsible Work Card
                            if matches!(self.session.timeline_rows[i], TimelineRow::ToolCall { .. })
                            {
                                let start = i;
                                while i < row_count
                                    && matches!(
                                        self.session.timeline_rows[i],
                                        TimelineRow::ToolCall { .. }
                                    )
                                {
                                    i += 1;
                                }
                                let slice = &mut self.session.timeline_rows[start..i];
                                if slice.len() == 1 {
                                    render_tool_call_card(ui, palette, start, &mut slice[0], now_sec);
                                } else {
                                    render_work_card(ui, palette, start, slice, now_sec);
                                }
                                continue;
                            }

                            render_timeline_row(
                                ui,
                                palette,
                                &mut self.md_cache,
                                i,
                                &mut self.session.timeline_rows[i],
                                &agent_provider,
                                &agent_model,
                                col_w,
                            );
                            i += 1;
                        }

                        // Subtle live "Working" indicator while streaming
                        let has_perms = !self.session.selected_agent_permissions().is_empty();
                        if agent_running && !has_perms {
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                let (spin_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                paint_spinner(
                                    ui.painter(),
                                    spin_r.center(),
                                    5.0,
                                    palette.dot_running,
                                    now_sec,
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Working...")
                                        .font(ui_font(Weight::Regular, 12.5))
                                        .color(palette.foreground_muted),
                                );
                            });
                        }

                        // Inline Permission Approval Card(s) right at bottom of timeline
                        if has_perms {
                            ui.add_space(16.0);
                            let perms = self.session.selected_agent_permissions();
                            for req in perms {
                                if let Some(answer) = render_permission_card(ui, palette, req) {
                                    permission_decision =
                                        Some((agent_id.clone(), req.id.clone(), answer));
                                }
                                ui.add_space(8.0);
                            }
                        }
                    });
            });

        if load_older {
            let frames = self.session.load_older_timeline();
            self.send_frames(frames);
        }
        if let Some((aid, req_id, answer)) = permission_decision {
            let frames = self.session.respond_permission(&aid, &req_id, answer);
            self.send_frames(frames);
        }
    }

    fn has_composer_status_pills(&self) -> bool {
        let running = self
            .session
            .selected_agent()
            .is_some_and(|a| self.session.agent_status(a).is_active());
        running || self.demo.is_some()
    }

    fn render_composer(&mut self, ui: &mut Ui, palette: Palette, now_sec: f64) {
        let Some(agent) = self.session.selected_agent() else {
            return;
        };
        let is_running = self.session.agent_status(agent).is_active();
        let active_ws_id = agent.workspace_id.clone();
        let can_send = self.session.connection.is_connected()
            && self.session.pending_send.is_none()
            && !self.session.composer_draft.trim().is_empty();

        let composer_id = ui.make_persistent_id("tpui_web_composer_input");
        let focused = ui.ctx().memory(|m| m.has_focus(composer_id));
        let mut submit = false;
        let mut cancel_turn = false;
        let mut open_new_agent = false;

        if focused {
            submit = ui.ctx().input_mut(|i| {
                !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, Key::Enter)
            });
        }

        let avail_w = ui.available_width();
        let col_w = (avail_w - 48.0).min(READING_MAX_WIDTH).max(280.0);
        let pad_x = ((avail_w - col_w) * 0.5).floor().max(16.0);

        Frame::new()
            .inner_margin(Margin {
                left: pad_x as i8,
                right: pad_x as i8,
                top: 4,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.set_width(col_w);

                if let Some(err) = &self.session.send_error {
                    ui.label(
                        RichText::new(format!("Send failed: {err}"))
                            .font(ui_font(Weight::Regular, 11.5))
                            .color(palette.status_danger),
                    );
                    ui.add_space(4.0);
                }

                // Slim status pills strip right above the floating composer card (matching desktop)
                if self.has_composer_status_pills() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if is_running {
                            Frame::new()
                                .fill(palette.badge_fill(palette.dot_warning))
                                .stroke(Stroke::new(1.0, palette.dot_warning.gamma_multiply(0.35)))
                                .corner_radius(CornerRadius::same(99))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (sr, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                                        paint_spinner(ui.painter(), sr.center(), 4.2, palette.status_warning, now_sec);
                                        ui.label(
                                            RichText::new("Agent working")
                                                .font(ui_font(Weight::Medium, 11.5))
                                                .color(palette.status_warning),
                                        );
                                    });
                                });
                        }
                        if self.demo.is_some() {
                            let diffs = demo_diffs_for_workspace(active_ws_id.as_deref());
                            let add: usize = diffs.iter().map(|d| d.added).sum();
                            let del: usize = diffs.iter().map(|d| d.removed).sum();
                            if add > 0 || del > 0 {
                                let chip_resp = Frame::new()
                                    .fill(palette.surface1)
                                    .stroke(Stroke::new(1.0, palette.border))
                                    .corner_radius(CornerRadius::same(99))
                                    .inner_margin(Margin::symmetric(9, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            ui.label(
                                                RichText::new(format!("+{add}"))
                                                    .font(ui_font(Weight::SemiBold, 11.5))
                                                    .color(palette.diff_add_text),
                                            );
                                            ui.label(
                                                RichText::new(format!("-{del}"))
                                                    .font(ui_font(Weight::SemiBold, 11.5))
                                                    .color(palette.diff_del_text),
                                            );
                                        });
                                    })
                                    .response
                                    .interact(Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if chip_resp.on_hover_text("Inspect workspace changes").clicked() {
                                    self.show_explorer = true;
                                    self.explorer_tab = ExplorerTab::Changes;
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                }

                // Floating Rounded Composer Card (18px radius + soft shadow ring)
                let border = if focused {
                    palette.border_focus
                } else {
                    palette.border_accent
                };
                let ring = if focused {
                    palette.accent_bright.gamma_multiply(if palette.dark { 0.20 } else { 0.16 })
                } else {
                    palette.foreground.gamma_multiply(0.035)
                };
                let card_fill = if palette.dark {
                    palette.surface1
                } else {
                    palette.surface0
                };
                Frame::new()
                    .fill(card_fill)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(18))
                    .shadow(egui::Shadow {
                        offset: [0, 2],
                        blur: if focused { 10 } else { 6 },
                        spread: if focused { 2 } else { 0 },
                        color: ring,
                    })
                    .inner_margin(Margin {
                        left: 14,
                        right: 10,
                        top: 10,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        // Borderless multi-line text input
                        ui.add(
                            TextEdit::multiline(&mut self.session.composer_draft)
                                .id(composer_id)
                                .frame(Frame::NONE)
                                .font(ui_font(Weight::Regular, 13.5))
                                .hint_text("Message the agent...")
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .lock_focus(true),
                        );
                        ui.add_space(8.0);

                        // Bottom pill toolbar: +, Provider, Model, Thinking, Permission ... Send/Stop disc
                        let bar_w = ui.available_width();
                        let (bar_rect, _) = ui.allocate_exact_size(
                            Vec2::new(bar_w, COMPOSER_DISC),
                            Sense::hover(),
                        );
                        let cy = bar_rect.center().y;

                        // `+` button (left)
                        if icon_button_at(
                            ui,
                            palette,
                            Pos2::new(bar_rect.left() + 12.0, cy),
                            Icon::Plus,
                            "Start a new agent",
                            false,
                            "comp_plus",
                        ) && self.session.connection.is_connected()
                        {
                            open_new_agent = true;
                        }

                        // Compact interactive pills: Provider, Model, Thinking, Permission
                        let mut px = bar_rect.left() + 30.0;
                        let max_px = bar_rect.right() - COMPOSER_DISC - 12.0;

                        let (prov_name, models) =
                            PROVIDER_MODELS[self.composer_pills.provider_idx % PROVIDER_MODELS.len()];
                        let model_name = models[self.composer_pills.model_idx % models.len()];
                        let think_name =
                            THINKING_LEVELS[self.composer_pills.thinking_idx % THINKING_LEVELS.len()];
                        let perm_name = PERMISSION_MODES
                            [self.composer_pills.permission_idx % PERMISSION_MODES.len()];

                        if let Some((clicked, next_x)) = composer_pill(
                            ui,
                            palette,
                            px,
                            cy,
                            max_px,
                            Some(Icon::Sparkles),
                            prov_name,
                            "Switch provider",
                            "pill_provider",
                        ) {
                            px = next_x;
                            if clicked {
                                self.composer_pills.provider_idx =
                                    (self.composer_pills.provider_idx + 1) % PROVIDER_MODELS.len();
                                self.composer_pills.model_idx = 0;
                            }
                        }

                        if let Some((clicked, next_x)) = composer_pill(
                            ui,
                            palette,
                            px,
                            cy,
                            max_px,
                            None,
                            model_name,
                            "Switch model",
                            "pill_model",
                        ) {
                            px = next_x;
                            if clicked {
                                let len = PROVIDER_MODELS
                                    [self.composer_pills.provider_idx % PROVIDER_MODELS.len()]
                                .1
                                .len();
                                self.composer_pills.model_idx =
                                    (self.composer_pills.model_idx + 1) % len;
                            }
                        }

                        if let Some((clicked, next_x)) = composer_pill(
                            ui,
                            palette,
                            px,
                            cy,
                            max_px,
                            Some(Icon::Brain),
                            think_name,
                            "Thinking effort",
                            "pill_thinking",
                        ) {
                            px = next_x;
                            if clicked {
                                self.composer_pills.thinking_idx =
                                    (self.composer_pills.thinking_idx + 1) % THINKING_LEVELS.len();
                            }
                        }

                        if let Some((clicked, _)) = composer_pill(
                            ui,
                            palette,
                            px,
                            cy,
                            max_px,
                            Some(Icon::Sliders),
                            perm_name,
                            "Permission mode",
                            "pill_perm",
                        ) && clicked
                        {
                            self.composer_pills.permission_idx =
                                (self.composer_pills.permission_idx + 1) % PERMISSION_MODES.len();
                        }

                        // Right circular Send / Stop disc (28px, emerald green when ready)
                        let disc_center = Pos2::new(bar_rect.right() - COMPOSER_DISC * 0.5, cy);
                        let disc_rect =
                            Rect::from_center_size(disc_center, Vec2::splat(COMPOSER_DISC));
                        if is_running && !can_send {
                            let resp = ui
                                .interact(disc_rect, ui.scope_id().with("comp_stop"), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            resp.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, true, "Stop active turn")
                            });
                            let fill = if resp.hovered() {
                                palette.destructive
                            } else {
                                palette.surface3
                            };
                            let icon_col = if resp.hovered() {
                                Color32::WHITE
                            } else {
                                palette.foreground
                            };
                            ui.painter()
                                .circle_filled(disc_center, COMPOSER_DISC * 0.5, fill);
                            paint_icon(ui.painter(), Icon::Square, disc_center, 15.0, icon_col);
                            if resp.on_hover_text("Stop active turn").clicked() {
                                cancel_turn = true;
                            }
                        } else {
                            let resp = ui
                                .interact(disc_rect, ui.scope_id().with("comp_send"), Sense::click())
                                .on_hover_cursor(if can_send {
                                    egui::CursorIcon::PointingHand
                                } else {
                                    egui::CursorIcon::Default
                                });
                            let label = if self.session.pending_send.is_some() {
                                "Sending..."
                            } else if is_running {
                                "Queue message"
                            } else {
                                "Send message"
                            };
                            resp.widget_info(|| WidgetInfo::labeled(Role::Button, can_send, label));
                            let fill = if can_send {
                                if resp.hovered() {
                                    palette.accent_hover
                                } else {
                                    palette.accent
                                }
                            } else {
                                palette.neutral_fill()
                            };
                            let tint = if can_send {
                                palette.accent_foreground
                            } else {
                                palette.foreground_extra_muted
                            };
                            ui.painter()
                                .circle_filled(disc_center, COMPOSER_DISC * 0.5, fill);
                            paint_icon(ui.painter(), Icon::ArrowUp, disc_center, 15.0, tint);
                            if resp.on_hover_text(label).clicked() && can_send {
                                submit = true;
                            }
                        }
                    });
            });

        if open_new_agent {
            self.open_new_agent_dialog(None);
        }
        if cancel_turn {
            let frames = self.session.cancel_selected_agent();
            self.send_frames(frames);
        } else if submit && can_send {
            let frames = self.session.send_composer_message();
            self.send_frames(frames);
        }
    }

    // -------------------------------------------------------------------------
    // Dialogs: Connection Settings & New Agent
    // -------------------------------------------------------------------------

    fn render_connection_dialog(&mut self, ctx: &egui::Context, palette: Palette) {
        if !self.connection_dialog.open {
            return;
        }
        let mut open = self.connection_dialog.open;
        let mut do_connect = false;
        let mut do_disconnect = false;

        egui::Window::new("Connect to Paseo Server")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Daemon WebSocket URL")
                        .font(ui_font(Weight::Medium, 12.5))
                        .color(palette.foreground),
                );
                ui.add_space(4.0);
                ui.add(
                    TextEdit::singleline(&mut self.connection_dialog.url_input)
                        .hint_text("ws://127.0.0.1:6767/ws")
                        .desired_width(f32::INFINITY),
                );
                if let Some(same_origin) = &self.same_origin_url {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Same-origin default: {same_origin}"))
                                .font(ui_font(Weight::Regular, 11.0))
                                .color(palette.foreground_muted),
                        );
                        if ui.small_button("Use default").clicked() {
                            self.connection_dialog.url_input = same_origin.clone();
                        }
                    });
                }

                ui.add_space(10.0);
                ui.label(
                    RichText::new("Daemon password (optional)")
                        .font(ui_font(Weight::Medium, 12.5))
                        .color(palette.foreground),
                );
                ui.add_space(4.0);
                ui.add(
                    TextEdit::singleline(&mut self.connection_dialog.password_input)
                        .password(true)
                        .hint_text("Leave empty if no password is configured")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Kept in memory for this browser tab only; never stored or logged.")
                        .font(ui_font(Weight::Regular, 11.0))
                        .color(palette.foreground_extra_muted),
                );

                if let Some(err) = &self.connection_dialog.validation_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).color(palette.status_danger));
                }

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let connect = ui.add(
                        egui::Button::new(
                            RichText::new("Connect")
                                .font(ui_font(Weight::Medium, 12.5))
                                .color(palette.accent_foreground),
                        )
                        .fill(palette.accent),
                    );
                    if connect.clicked() {
                        do_connect = true;
                    }
                    if self.demo.is_none()
                        && (self.session.connection.is_connected()
                            || matches!(self.session.connection, ConnectionState::Connecting))
                        && ui.button("Disconnect").clicked()
                    {
                        do_disconnect = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.connection_dialog.open = false;
                    }
                });
            });

        if !open {
            self.connection_dialog.open = false;
        }
        if do_connect {
            match normalize_ws_url(&self.connection_dialog.url_input) {
                Ok(normalized) => {
                    let pw = self.connection_dialog.password_input.clone();
                    self.connection_dialog.validation_error = None;
                    self.connection_dialog.open = false;
                    if self.demo.is_some() {
                        self.connect_to_live_server(normalized, pw);
                    } else {
                        self.daemon_url = normalized;
                        self.password = pw;
                        self.connect_now();
                    }
                }
                Err(err) => {
                    self.connection_dialog.validation_error = Some(err);
                }
            }
        }
        if do_disconnect {
            self.connection_dialog.open = false;
            self.disconnect_now();
        }
    }

    fn open_new_agent_dialog(&mut self, workspace: Option<WorkspaceDescriptor>) {
        self.new_agent_dialog.open = true;
        self.session.create_error = None;
        if let Some(ws) = workspace {
            self.new_agent_dialog.workspace_id = Some(ws.id.clone());
            self.new_agent_dialog.cwd = ws.directory().to_owned();
        } else if self.new_agent_dialog.cwd.is_empty()
            && let Some(first_ws) = self.session.workspaces.first()
        {
            self.new_agent_dialog.workspace_id = Some(first_ws.id.clone());
            self.new_agent_dialog.cwd = first_ws.directory().to_owned();
        }
        if self.new_agent_dialog.provider.is_empty() {
            self.new_agent_dialog.provider = self
                .session
                .providers
                .first()
                .map(|p| p.provider.clone())
                .unwrap_or_else(|| "claude".to_owned());
        }
    }

    fn render_new_agent_dialog(&mut self, ctx: &egui::Context, palette: Palette) {
        if !self.new_agent_dialog.open {
            return;
        }
        let mut open = self.new_agent_dialog.open;
        let mut submit = false;
        let creating = self.session.pending_create.is_some();

        egui::Window::new("New Agent")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(460.0)
            .show(ctx, |ui| {
                if !self.session.workspaces.is_empty() {
                    ui.label(
                        RichText::new("Workspace")
                            .font(ui_font(Weight::Medium, 12.5))
                            .color(palette.foreground),
                    );
                    let current_label = self
                        .new_agent_dialog
                        .workspace_id
                        .as_deref()
                        .and_then(|id| self.session.workspaces.iter().find(|w| w.id == id))
                        .map_or("Custom directory", WorkspaceDescriptor::display_name);
                    egui::ComboBox::from_id_salt("tpui_web_new_agent_ws")
                        .selected_text(current_label)
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    self.new_agent_dialog.workspace_id.is_none(),
                                    "Custom directory",
                                )
                                .clicked()
                            {
                                self.new_agent_dialog.workspace_id = None;
                            }
                            for ws in &self.session.workspaces {
                                let selected = self.new_agent_dialog.workspace_id.as_deref()
                                    == Some(ws.id.as_str());
                                if ui.selectable_label(selected, ws.display_name()).clicked() {
                                    self.new_agent_dialog.workspace_id = Some(ws.id.clone());
                                    if !ws.directory().is_empty() {
                                        self.new_agent_dialog.cwd = ws.directory().to_owned();
                                    }
                                }
                            }
                        });
                    ui.add_space(8.0);
                }

                ui.label(
                    RichText::new("Working directory")
                        .font(ui_font(Weight::Medium, 12.5))
                        .color(palette.foreground),
                );
                ui.add(
                    TextEdit::singleline(&mut self.new_agent_dialog.cwd)
                        .hint_text("/path/to/project")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);

                ui.label(
                    RichText::new("Provider")
                        .font(ui_font(Weight::Medium, 12.5))
                        .color(palette.foreground),
                );
                let provider_choices: Vec<(String, String)> = if self.session.providers.is_empty() {
                    vec![
                        ("claude".into(), "Claude".into()),
                        ("codex".into(), "Codex".into()),
                        ("opencode".into(), "OpenCode".into()),
                    ]
                } else {
                    self.session
                        .providers
                        .iter()
                        .map(|p| (p.provider.clone(), p.display_label().to_owned()))
                        .collect()
                };
                let selected_provider_label = provider_choices
                    .iter()
                    .find(|(id, _)| id == &self.new_agent_dialog.provider)
                    .map_or(self.new_agent_dialog.provider.as_str(), |(_, l)| l.as_str());
                egui::ComboBox::from_id_salt("tpui_web_new_agent_provider")
                    .selected_text(selected_provider_label)
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for (id, label) in &provider_choices {
                            ui.selectable_value(
                                &mut self.new_agent_dialog.provider,
                                id.clone(),
                                label,
                            );
                        }
                    });
                ui.add_space(8.0);

                ui.label(
                    RichText::new("Title (optional)")
                        .font(ui_font(Weight::Medium, 12.5))
                        .color(palette.foreground),
                );
                ui.add(
                    TextEdit::singleline(&mut self.new_agent_dialog.title)
                        .hint_text("Short agent title")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);

                ui.label(
                    RichText::new("Initial prompt (optional)")
                        .font(ui_font(Weight::Medium, 12.5))
                        .color(palette.foreground),
                );
                ui.add(
                    TextEdit::multiline(&mut self.new_agent_dialog.initial_prompt)
                        .hint_text("Describe the task for the new agent...")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );

                if let Some(err) = &self.session.create_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).color(palette.status_danger));
                }

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let create_btn = ui.add_enabled(
                        !creating,
                        egui::Button::new(
                            RichText::new(if creating { "Creating..." } else { "Create agent" })
                                .font(ui_font(Weight::Medium, 12.5))
                                .color(palette.accent_foreground),
                        )
                        .fill(palette.accent),
                    );
                    if create_btn.clicked() {
                        submit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.new_agent_dialog.open = false;
                    }
                });
            });

        if !open {
            self.new_agent_dialog.open = false;
        }
        if submit {
            let params = CreateAgentParams {
                provider: self.new_agent_dialog.provider.clone(),
                cwd: self.new_agent_dialog.cwd.clone(),
                workspace_id: self.new_agent_dialog.workspace_id.clone(),
                title: (!self.new_agent_dialog.title.trim().is_empty())
                    .then(|| self.new_agent_dialog.title.clone()),
                initial_prompt: (!self.new_agent_dialog.initial_prompt.trim().is_empty())
                    .then(|| self.new_agent_dialog.initial_prompt.clone()),
            };
            let frames = self.session.create_agent(params);
            if !frames.is_empty() {
                self.send_frames(frames);
            }
        }
    }

    fn active_workspace_name(&self) -> &str {
        if let Some(ws_id) = self
            .session
            .selected_agent()
            .and_then(|a| a.workspace_id.as_deref())
            && let Some(ws) = self.session.workspaces.iter().find(|w| w.id == ws_id)
        {
            return ws.display_name();
        }
        self.session
            .workspaces
            .first()
            .map_or("TurboPaseo", WorkspaceDescriptor::display_name)
    }
}

#[cfg(target_arch = "wasm32")]
impl eframe::App for TpuiWebApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render(ui);
    }

    fn persist_egui_memory(&self) -> bool {
        // Avoid periodic JSON serialization stalls to localStorage on the browser main thread.
        false
    }
}

// =============================================================================
// Reusable Desktop-Parity UI Primitives
// =============================================================================

fn icon_button_at(
    ui: &Ui,
    palette: Palette,
    center: Pos2,
    icon: Icon,
    tooltip: &str,
    active: bool,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(26.0));
    let resp = ui
        .interact(rect, ui.scope_id().with(id_salt), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, tooltip));

    if active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            palette.surface_sidebar_selected,
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), palette.hover_fill());
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.5, palette.border_focus),
            StrokeKind::Inside,
        );
    }
    let tint = if active || resp.hovered() {
        palette.foreground
    } else {
        palette.foreground_muted
    };
    paint_icon(ui.painter(), icon, center, 15.0, tint);
    resp.on_hover_text(tooltip).clicked()
}

#[allow(clippy::too_many_arguments)]
fn composer_pill(
    ui: &Ui,
    palette: Palette,
    left_x: f32,
    cy: f32,
    max_x: f32,
    icon: Option<Icon>,
    label: &str,
    tooltip: &str,
    id_salt: &str,
) -> Option<(bool, f32)> {
    let font = ui_font(Weight::Medium, 12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), palette.foreground_muted);
    let icon_space = if icon.is_some() { 18.0 } else { 0.0 };
    let w = (icon_space + galley.size().x + 24.0).ceil();
    if left_x + w > max_x {
        return None;
    }
    let rect = Rect::from_min_size(Pos2::new(left_x, cy - 12.0), Vec2::new(w, 24.0));
    let resp = ui
        .interact(rect, ui.scope_id().with(id_salt), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{tooltip}: {label}")));

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), palette.hover_fill());
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, palette.border_focus),
            StrokeKind::Inside,
        );
    }
    let tint = if resp.hovered() {
        palette.foreground
    } else {
        palette.foreground_muted
    };
    let mut text_x = rect.left() + 8.0;
    if let Some(ic) = icon {
        paint_icon(ui.painter(), ic, Pos2::new(text_x + 5.0, cy), 13.0, tint);
        text_x += 16.0;
    }
    ui.painter().text(
        Pos2::new(text_x, cy),
        Align2::LEFT_CENTER,
        label,
        font,
        tint,
    );
    paint_icon(
        ui.painter(),
        Icon::ChevronDown,
        Pos2::new(rect.right() - 9.0, cy),
        10.0,
        palette.foreground_extra_muted,
    );
    let clicked = resp.on_hover_text(tooltip).clicked();
    Some((clicked, rect.right() + 4.0))
}

#[allow(clippy::too_many_arguments)]
fn paint_sidebar_agent_row(
    ui: &mut Ui,
    palette: Palette,
    panel_width: f32,
    agent: &AgentSnapshot,
    status: AgentStatus,
    selected: bool,
    unread: bool,
    now_sec: f64,
    salt: usize,
) -> bool {
    let row_h = 28.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(panel_width, row_h), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let title = agent.display_title();
    let accessible = format!("{title}, {}", status.label());
    response.widget_info(move || {
        WidgetInfo::selected(Role::Button, true, selected, accessible.clone())
    });

    let _ = salt;
    if ui.is_rect_visible(rect) {
        let pill = rect.shrink2(Vec2::new(8.0, 0.0));
        let fill = if selected {
            palette.surface_sidebar_selected
        } else if response.hovered() {
            palette.surface_sidebar_hover
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(pill, CornerRadius::same(6), fill);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                pill,
                CornerRadius::same(6),
                Stroke::new(1.5, palette.border_focus),
                StrokeKind::Inside,
            );
        }

        let cy = rect.center().y;
        paint_agent_status(
            ui.painter(),
            palette,
            Pos2::new(rect.left() + 34.0, cy),
            status,
            unread && !selected,
            now_sec,
        );

        let age = compact_age(agent, status);
        let age_g = ui.painter().layout_no_wrap(
            age.to_owned(),
            ui_font(Weight::Regular, 11.0),
            palette.foreground_extra_muted,
        );
        let age_x = rect.right() - 14.0;
        ui.painter().galley(
            Pos2::new(age_x - age_g.size().x, cy - age_g.size().y * 0.5),
            age_g.clone(),
            palette.foreground_extra_muted,
        );

        let text_left = rect.left() + 46.0;
        let text_max = (age_x - age_g.size().x - 8.0 - text_left).max(20.0);
        let weight = if selected || unread || status == AgentStatus::NeedsInput {
            Weight::Medium
        } else {
            Weight::Regular
        };
        let fg = if selected || unread || status == AgentStatus::NeedsInput || response.hovered() {
            palette.foreground
        } else {
            palette.foreground_muted
        };
        paint_clipped_text(
            ui.painter(),
            Pos2::new(text_left, cy),
            text_max,
            title,
            ui_font(weight, 12.5),
            fg,
        );
    }

    response.clicked()
        || (response.has_focus()
            && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)))
}

fn compact_age(agent: &AgentSnapshot, status: AgentStatus) -> &'static str {
    if status.is_active() {
        return "now";
    }
    match agent.id.as_str() {
        "demo-checkout-total" => "now",
        "demo-free-shipping" => "2m",
        "demo-checkout-copy" => "14m",
        "demo-shipping-labels" => "1h",
        _ => "now",
    }
}

fn paint_clipped_text(
    painter: &egui::Painter,
    left_center: Pos2,
    max_width: f32,
    text: &str,
    font: egui::FontId,
    color: Color32,
) {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, color),
    );
    job.wrap.max_width = max_width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let galley = painter.layout_job(job);
    painter.galley(
        Pos2::new(left_center.x, left_center.y - galley.size().y * 0.5),
        galley,
        color,
    );
}

fn overview_kv(ui: &mut Ui, palette: Palette, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(key)
                .font(ui_font(Weight::Regular, 11.5))
                .color(palette.foreground_muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(truncate_preview(value, 28))
                    .font(ui_font(Weight::Medium, 11.5))
                    .color(palette.foreground),
            );
        });
    });
    ui.add_space(4.0);
}

// =============================================================================
// Timeline Rows: User Bubble, Assistant Prose, Reasoning, Work/Tool Cards, Permissions
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn render_timeline_row(
    ui: &mut Ui,
    palette: Palette,
    md_cache: &mut MarkdownCache,
    idx: usize,
    row: &mut TimelineRow,
    provider: &str,
    model: &str,
    column_width: f32,
) {
    match row {
        TimelineRow::User { text, .. } => {
            // Right-aligned desktop TPUI user bubble (surface2, 1px border, 75% max width)
            let max_bubble_w = (column_width * 0.75).max(240.0).min(column_width);
            let pad_x = 14.0;
            let text_w = (max_bubble_w - pad_x * 2.0).max(80.0);
            let mut job = egui::text::LayoutJob::single_section(
                text.clone(),
                egui::TextFormat {
                    font_id: ui_font(Weight::Regular, 13.5),
                    color: palette.foreground,
                    line_height: Some(20.0),
                    ..Default::default()
                },
            );
            job.wrap.max_width = text_w;
            let galley = ui.painter().layout_job(job);
            let bubble_w = (galley.size().x + pad_x * 2.0).min(max_bubble_w);
            let left_pad = (column_width - bubble_w).max(0.0);

            ui.horizontal(|ui| {
                ui.add_space(left_pad);
                Frame::new()
                    .fill(palette.surface2)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(CornerRadius {
                        nw: 16,
                        ne: 5,
                        sw: 16,
                        se: 16,
                    })
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(text_w);
                        ui.add(egui::Label::new(galley).selectable(true));
                    });
            });
        }
        TimelineRow::Assistant {
            text, timestamp, ..
        } => {
            // Clean left-aligned prose directly on surface0 (matching desktop TPUI!)
            let doc = md_cache.get_or_parse(text);
            render_markdown(ui, palette, &doc, palette.foreground, 13.5);

            // Subtle metadata footer row underneath: copy icon + timestamp + model
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (copy_r, copy_resp) =
                    ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                let copy_resp = copy_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                copy_resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Copy reply"));
                if copy_resp.hovered() {
                    ui.painter()
                        .rect_filled(copy_r, CornerRadius::same(4), palette.hover_fill());
                }
                paint_icon(
                    ui.painter(),
                    Icon::Copy,
                    copy_r.center(),
                    12.5,
                    if copy_resp.hovered() {
                        palette.foreground
                    } else {
                        palette.foreground_extra_muted
                    },
                );
                if copy_resp.on_hover_text("Copy message").clicked() {
                    ui.ctx().copy_text(text.clone());
                }

                let mut meta_parts = Vec::new();
                if let Some(short_ts) = format_short_time(timestamp) {
                    meta_parts.push(short_ts);
                }
                if !provider.is_empty() {
                    if !model.is_empty() {
                        meta_parts.push(format!("{provider} · {model}"));
                    } else {
                        meta_parts.push(provider.to_owned());
                    }
                }
                if !meta_parts.is_empty() {
                    ui.label(
                        RichText::new(meta_parts.join(" · "))
                            .font(ui_font(Weight::Regular, 11.0))
                            .color(palette.foreground_extra_muted),
                    );
                }
            });
        }
        TimelineRow::Reasoning { text, expanded, .. } => {
            let (hdr, resp) =
                ui.allocate_exact_size(Vec2::new(column_width, 28.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| {
                WidgetInfo::selected(Role::Button, true, *expanded, "Toggle thinking")
            });
            if resp.hovered() {
                ui.painter()
                    .rect_filled(hdr, CornerRadius::same(6), palette.hover_fill());
            }
            let cy = hdr.center().y;
            paint_icon(
                ui.painter(),
                Icon::Brain,
                Pos2::new(hdr.left() + 10.0, cy),
                14.0,
                palette.foreground_muted,
            );
            ui.painter().text(
                Pos2::new(hdr.left() + 24.0, cy),
                Align2::LEFT_CENTER,
                "Thinking",
                ui_font(Weight::Medium, 12.5),
                palette.foreground_muted,
            );
            if !*expanded {
                let preview = truncate_preview(text.trim(), 72);
                paint_clipped_text(
                    ui.painter(),
                    Pos2::new(hdr.left() + 86.0, cy),
                    (hdr.width() - 114.0).max(20.0),
                    &preview,
                    ui_font(Weight::Regular, 12.0),
                    palette.foreground_extra_muted,
                );
            }
            paint_icon(
                ui.painter(),
                if *expanded {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                Pos2::new(hdr.right() - 12.0, cy),
                12.0,
                palette.foreground_extra_muted,
            );
            if resp.clicked() {
                *expanded = !*expanded;
            }
            if *expanded {
                ui.add_space(4.0);
                Frame::new()
                    .fill(palette.surface1)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(text.as_str())
                                .font(ui_font(Weight::Regular, 12.5))
                                .color(palette.foreground_muted),
                        );
                    });
            }
        }
        TimelineRow::Todo { items } => {
            Frame::new()
                .fill(palette.surface1)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Tasks")
                            .font(ui_font(Weight::SemiBold, 12.5))
                            .color(palette.foreground),
                    );
                    ui.add_space(6.0);
                    for item in items {
                        ui.horizontal(|ui| {
                            let (ir, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            if item.is_done() {
                                paint_icon(ui.painter(), Icon::Check, ir.center(), 13.0, palette.status_success);
                            } else if item.is_active() {
                                ui.painter().circle_filled(ir.center(), 3.5, palette.dot_running);
                            } else {
                                ui.painter().circle_stroke(ir.center(), 4.5, Stroke::new(1.2, palette.border_accent));
                            }
                            ui.label(
                                RichText::new(&item.text)
                                    .font(ui_font(Weight::Regular, 12.5))
                                    .color(if item.is_done() {
                                        palette.foreground_muted
                                    } else {
                                        palette.foreground
                                    }),
                            );
                        });
                        ui.add_space(3.0);
                    }
                });
        }
        TimelineRow::Error { message } => {
            Frame::new()
                .fill(palette.badge_fill(palette.dot_danger))
                .stroke(Stroke::new(1.0, palette.destructive.gamma_multiply(0.5)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        paint_icon(ui.painter(), Icon::AlertTriangle, ir.center(), 14.0, palette.status_danger);
                        ui.label(
                            RichText::new(message.as_str())
                                .font(ui_font(Weight::Regular, 12.5))
                                .color(palette.status_danger),
                        );
                    });
                });
        }
        TimelineRow::Notification { level, message } => {
            let color = match level.as_str() {
                "error" => palette.status_danger,
                "warning" => palette.status_warning,
                _ => palette.foreground_muted,
            };
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                paint_icon(ui.painter(), Icon::Info, ir.center(), 12.5, color);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(message.as_str())
                        .font(ui_font(Weight::Regular, 12.0))
                        .color(color),
                );
            });
        }
        TimelineRow::Compaction {
            status,
            trigger,
            pre_tokens,
        } => {
            let mut text = format!("Context compacted · {status}");
            if let Some(t) = trigger.as_deref() {
                text.push_str(&format!(" ({t})"));
            }
            if let Some(tokens) = pre_tokens {
                text.push_str(&format!(" · {tokens} tokens"));
            }
            ui.label(
                RichText::new(text)
                    .font(ui_font(Weight::Regular, 11.5))
                    .color(palette.foreground_extra_muted),
            );
        }
        TimelineRow::ProviderSwitch {
            from_provider,
            to_provider,
        } => {
            ui.label(
                RichText::new(format!("Switched provider: {from_provider} → {to_provider}"))
                    .font(ui_font(Weight::Medium, 11.5))
                    .color(palette.status_merged),
            );
        }
        TimelineRow::ToolCall { .. } => {}
    }
    let _ = idx;
}

fn tool_icon_and_label(name: &str) -> (Icon, &str) {
    match name.to_ascii_lowercase().as_str() {
        "bash" | "shell" | "terminal" => (Icon::Terminal, "Shell"),
        "edit" | "write" | "patch" => (Icon::FileDiff, "Edit"),
        "read" => (Icon::File, "Read"),
        "grep" | "search" | "glob" => (Icon::Search, "Search"),
        _ => (Icon::Wrench, name),
    }
}

/// Renders a single sleek collapsible desktop-style tool call card.
fn render_tool_call_card(
    ui: &mut Ui,
    palette: Palette,
    idx: usize,
    row: &mut TimelineRow,
    now_sec: f64,
) {
    let TimelineRow::ToolCall {
        name,
        status,
        summary,
        output,
        error,
        expanded,
        ..
    } = row
    else {
        return;
    };

    let is_running = matches!(status.as_str(), "running" | "in_progress");
    let is_failed = matches!(status.as_str(), "failed" | "error") || error.is_some();
    let is_canceled = status == "canceled";
    let (icon, display_name) = tool_icon_and_label(name);
    let can_expand = output.is_some() || error.is_some();
    let diff_counts = output.as_deref().map(count_diff_lines).unwrap_or((0, 0));

    Frame::new()
        .fill(palette.surface1)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (hdr, resp) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 36.0),
                if can_expand { Sense::click() } else { Sense::hover() },
            );
            let resp = if can_expand {
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                resp
            };
            resp.widget_info(|| {
                WidgetInfo::labeled(Role::Button, can_expand, format!("{display_name}, {status}"))
            });
            if can_expand && resp.hovered() {
                ui.painter().rect_filled(
                    hdr,
                    CornerRadius {
                        nw: 8,
                        ne: 8,
                        sw: if *expanded { 0 } else { 8 },
                        se: if *expanded { 0 } else { 8 },
                    },
                    palette.hover_fill(),
                );
            }

            let cy = hdr.center().y;
            let icon_at = Pos2::new(hdr.left() + 18.0, cy);
            if is_running {
                paint_spinner(ui.painter(), icon_at, 5.0, palette.dot_running, now_sec);
            } else {
                let tint = if is_failed {
                    palette.status_danger
                } else {
                    palette.foreground_muted
                };
                paint_icon(ui.painter(), icon, icon_at, 14.5, tint);
            }

            // Tool name + monospace target
            let name_g = ui.painter().layout_no_wrap(
                display_name.to_owned(),
                ui_font(Weight::Medium, 12.5),
                palette.foreground,
            );
            let name_w = name_g.size().x;
            ui.painter().galley(
                Pos2::new(hdr.left() + 34.0, cy - name_g.size().y * 0.5),
                name_g,
                palette.foreground,
            );

            // Right side: chevron + status pill + optional diff stats
            let mut right_x = hdr.right() - 12.0;
            if can_expand {
                paint_icon(
                    ui.painter(),
                    if *expanded {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    Pos2::new(right_x - 4.0, cy),
                    12.0,
                    palette.foreground_extra_muted,
                );
                right_x -= 20.0;
            }

            let (pill_label, pill_tone) = if is_running {
                ("Running", palette.dot_running)
            } else if is_failed {
                ("Failed", palette.dot_danger)
            } else if is_canceled {
                ("Stopped", palette.dot_warning)
            } else {
                ("Done", palette.status_success)
            };
            let pill_g = ui
                .painter()
                .layout_no_wrap(pill_label.to_owned(), ui_font(Weight::Medium, 11.0), pill_tone);
            let pill_w = pill_g.size().x + 14.0;
            let pill_rect = Rect::from_min_size(
                Pos2::new(right_x - pill_w, cy - 9.5),
                Vec2::new(pill_w, 19.0),
            );
            ui.painter()
                .rect_filled(pill_rect, CornerRadius::same(5), palette.badge_fill(pill_tone));
            ui.painter().galley(
                Pos2::new(
                    pill_rect.center().x - pill_g.size().x * 0.5,
                    cy - pill_g.size().y * 0.5,
                ),
                pill_g,
                pill_tone,
            );
            right_x = pill_rect.left() - 8.0;

            if diff_counts.0 > 0 || diff_counts.1 > 0 {
                if diff_counts.1 > 0 {
                    let g = ui.painter().layout_no_wrap(
                        format!("-{}", diff_counts.1),
                        ui_font(Weight::Medium, 11.0),
                        palette.diff_del_text,
                    );
                    right_x -= g.size().x;
                    ui.painter()
                        .galley(Pos2::new(right_x, cy - g.size().y * 0.5), g, palette.diff_del_text);
                    right_x -= 5.0;
                }
                if diff_counts.0 > 0 {
                    let g = ui.painter().layout_no_wrap(
                        format!("+{}", diff_counts.0),
                        ui_font(Weight::Medium, 11.0),
                        palette.diff_add_text,
                    );
                    right_x -= g.size().x;
                    ui.painter()
                        .galley(Pos2::new(right_x, cy - g.size().y * 0.5), g, palette.diff_add_text);
                    right_x -= 8.0;
                }
            }

            if let Some(target) = summary.as_deref() {
                let target_left = hdr.left() + 34.0 + name_w + 8.0;
                let room = (right_x - target_left - 6.0).max(20.0);
                paint_clipped_text(
                    ui.painter(),
                    Pos2::new(target_left, cy),
                    room,
                    target,
                    mono_font(12.0),
                    palette.foreground_muted,
                );
            }

            if can_expand && resp.clicked() {
                *expanded = !*expanded;
            }

            if *expanded && can_expand {
                ui.painter()
                    .hline(hdr.x_range(), hdr.bottom(), Stroke::new(1.0, palette.border));
                if let Some(err) = error.as_deref() {
                    Frame::new()
                        .fill(palette.surface0)
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(truncate_preview(err, 1200))
                                    .font(mono_font(11.5))
                                    .color(palette.status_danger),
                            );
                        });
                }
                if let Some(out) = output.as_deref() {
                    if diff_counts.0 > 0 || diff_counts.1 > 0 {
                        Frame::new()
                            .fill(palette.surface0)
                            .inner_margin(Margin::symmetric(0, 6))
                            .show(ui, |ui| {
                                render_diff_block(ui, palette, out);
                            });
                    } else {
                        Frame::new()
                            .fill(palette.surface0)
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(truncate_preview(out, 1200))
                                        .font(mono_font(11.5))
                                        .color(palette.foreground_muted),
                                );
                            });
                    }
                }
            }
        });
    let _ = idx;
}

/// Renders 2+ consecutive tool calls as a single sleek collapsible TPUI Work Card.
fn render_work_card(
    ui: &mut Ui,
    palette: Palette,
    start_idx: usize,
    group: &mut [TimelineRow],
    now_sec: f64,
) {
    let mut running = 0usize;
    let mut failed = 0usize;
    let mut first_tool = "Tool".to_owned();
    for (idx, row) in group.iter().enumerate() {
        if let TimelineRow::ToolCall {
            name, status, error, ..
        } = row
        {
            if idx == 0 {
                first_tool = tool_icon_and_label(name).1.to_owned();
            }
            if matches!(status.as_str(), "running" | "in_progress") {
                running += 1;
            }
            if matches!(status.as_str(), "failed" | "error") || error.is_some() {
                failed += 1;
            }
        }
    }

    let group_open_id = ui.scope_id().with(("work_card_open", start_idx));
    let mut open = ui.data(|d| d.get_temp::<bool>(group_open_id)).unwrap_or(false);

    Frame::new()
        .fill(palette.surface1)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (hdr, resp) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 36.0),
                Sense::click(),
            );
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                ui.painter().rect_filled(
                    hdr,
                    CornerRadius {
                        nw: 8,
                        ne: 8,
                        sw: if open { 0 } else { 8 },
                        se: if open { 0 } else { 8 },
                    },
                    palette.hover_fill(),
                );
            }
            let cy = hdr.center().y;
            let icon_at = Pos2::new(hdr.left() + 18.0, cy);
            if running > 0 {
                paint_spinner(ui.painter(), icon_at, 5.0, palette.dot_running, now_sec);
            } else {
                paint_icon(ui.painter(), Icon::Wrench, icon_at, 14.5, palette.foreground_muted);
            }

            let title = format!("{} tool calls · {}", group.len(), first_tool);
            ui.painter().text(
                Pos2::new(hdr.left() + 34.0, cy),
                Align2::LEFT_CENTER,
                title,
                ui_font(Weight::Medium, 12.5),
                palette.foreground,
            );

            // Right chevron + status pill
            paint_icon(
                ui.painter(),
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                Pos2::new(hdr.right() - 16.0, cy),
                12.0,
                palette.foreground_extra_muted,
            );
            let (pill_label, pill_tone) = if running > 0 {
                ("Running", palette.dot_running)
            } else if failed > 0 {
                ("Failed", palette.dot_danger)
            } else {
                ("Done", palette.status_success)
            };
            let pill_g = ui
                .painter()
                .layout_no_wrap(pill_label.to_owned(), ui_font(Weight::Medium, 11.0), pill_tone);
            let pill_w = pill_g.size().x + 14.0;
            let pill_rect = Rect::from_min_size(
                Pos2::new(hdr.right() - 32.0 - pill_w, cy - 9.5),
                Vec2::new(pill_w, 19.0),
            );
            ui.painter()
                .rect_filled(pill_rect, CornerRadius::same(5), palette.badge_fill(pill_tone));
            ui.painter().galley(
                Pos2::new(
                    pill_rect.center().x - pill_g.size().x * 0.5,
                    cy - pill_g.size().y * 0.5,
                ),
                pill_g,
                pill_tone,
            );

            if resp.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(group_open_id, open));
            }

            if open {
                ui.painter()
                    .hline(hdr.x_range(), hdr.bottom(), Stroke::new(1.0, palette.border));
                Frame::new()
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for (offset, row) in group.iter_mut().enumerate() {
                            render_tool_call_card(ui, palette, start_idx + offset, row, now_sec);
                        }
                    });
            }
        });
}

/// Renders an inline desktop-style interactive Permission Approval card.
fn render_permission_card(
    ui: &mut Ui,
    palette: Palette,
    req: &AgentPermissionRequest,
) -> Option<PermissionAnswer> {
    let mut decision = None;
    Frame::new()
        .fill(palette.surface1)
        .stroke(Stroke::new(1.0, palette.border_accent))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    Icon::ShieldQuestion,
                    ir.center(),
                    16.0,
                    palette.dot_warning,
                );
                ui.label(
                    RichText::new(req.heading())
                        .font(ui_font(Weight::SemiBold, 13.5))
                        .color(palette.foreground),
                );
                ui.label(
                    RichText::new("· Waiting for approval")
                        .font(ui_font(Weight::Regular, 12.5))
                        .color(palette.foreground_muted),
                );
            });

            if let Some(summary) = req.summary() {
                ui.add_space(10.0);
                Frame::new()
                    .fill(palette.surface0)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("$ {}", truncate_preview(&summary, 320)))
                                .font(mono_font(12.0))
                                .color(palette.foreground),
                        );
                    });
            }

            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(actions) = req.actions.as_deref().filter(|a| !a.is_empty()) {
                    for action in actions {
                        let label = if action.label.trim().is_empty() {
                            action.behavior.as_str()
                        } else {
                            action.label.as_str()
                        };
                        let is_primary = action.variant.as_deref() == Some("primary")
                            || action.behavior == "allow";
                        let is_danger = action.variant.as_deref() == Some("danger");
                        let (fill, stroke, text_col) = if is_danger {
                            (
                                palette.destructive,
                                Stroke::NONE,
                                palette.accent_foreground,
                            )
                        } else if is_primary {
                            (palette.accent, Stroke::NONE, palette.accent_foreground)
                        } else {
                            (
                                palette.surface0,
                                Stroke::new(1.0, palette.border_accent),
                                palette.foreground,
                            )
                        };
                        let btn = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label)
                                        .font(ui_font(Weight::Medium, 12.5))
                                        .color(text_col),
                                )
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(68.0, 28.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        btn.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                        if btn.clicked() {
                            decision = Some(PermissionAnswer::from_behavior(
                                &action.behavior,
                                Some(action.id.clone()),
                            ));
                        }
                    }
                } else {
                    let allow = ui
                        .add(
                            egui::Button::new(
                                RichText::new("Allow")
                                    .font(ui_font(Weight::Medium, 12.5))
                                    .color(palette.accent_foreground),
                            )
                            .fill(palette.accent)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(72.0, 28.0)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    allow.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Allow permission"));
                    if allow.clicked() {
                        decision = Some(PermissionAnswer::Allow { action_id: None });
                    }

                    let deny = ui
                        .add(
                            egui::Button::new(
                                RichText::new("Deny")
                                    .font(ui_font(Weight::Medium, 12.5))
                                    .color(palette.foreground),
                            )
                            .fill(palette.surface0)
                            .stroke(Stroke::new(1.0, palette.border_accent))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(68.0, 28.0)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    deny.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Deny permission"));
                    if deny.clicked() {
                        decision = Some(PermissionAnswer::Deny { action_id: None });
                    }
                }
            });
        });
    decision
}

fn matches_filter(filter: &str, workspace_name: &str, agent: &AgentSnapshot) -> bool {
    if filter.is_empty() {
        return true;
    }
    agent.display_title().to_ascii_lowercase().contains(filter)
        || agent.provider.to_ascii_lowercase().contains(filter)
        || agent.cwd.to_ascii_lowercase().contains(filter)
        || workspace_name.to_ascii_lowercase().contains(filter)
}

fn format_short_time(ts: &str) -> Option<String> {
    let (_, time_part) = ts.split_once('T')?;
    let hm: String = time_part.chars().take(5).collect();
    (hm.len() == 5 && hm.as_bytes()[2] == b':').then_some(hm)
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn generate_client_id() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let rand = (js_sys::Math::random() * 1e16) as u64;
        let now = js_sys::Date::now() as u64;
        format!("tpui-web-{now:x}-{rand:x}")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        "tpui-web-test-client".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_app_frames_on_host_in_light_and_dark_themes() {
        let ctx = egui::Context::default();
        let mut app = TpuiWebApp::new(
            ctx.clone(),
            GraphicsBackend::WebGl2 {
                renderer: Some("Test GL".into()),
                fallback_reason: None,
            },
            "ws://127.0.0.1:19999/ws".into(),
            Some("ws://127.0.0.1:19999/ws".into()),
        );
        // Defaults to Light theme matching desktop TPUI
        assert_eq!(app.theme, ThemeMode::Light);

        let screen = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            ..Default::default()
        };

        // First frame triggers auto-connect; then inbound WebSocket events arrive.
        let mut init_out = ctx.run_ui(screen.clone(), |ui| {
            app.render(ui);
        });
        init_out.textures_delta.clear();
        assert_eq!(app.applied_theme, Some(ThemeMode::Light));
        assert!(app.fonts_installed);

        // Simulate open + server_info + workspace/agent snapshot + timeline
        app.transport.push_event(TransportEvent::Open);
        app.transport.push_event(TransportEvent::Message(
            json!({
                "type": "session",
                "message": {
                    "type": "status",
                    "payload": { "status": "server_info", "hostname": "test-host", "version": "0.23.2" }
                }
            })
            .to_string(),
        ));
        app.transport.push_event(TransportEvent::Message(
            json!({
                "type": "session",
                "message": {
                    "type": "fetch_workspaces_response",
                    "payload": {
                        "entries": [{ "id": "wks-1", "name": "demo", "workspaceDirectory": "/tmp/demo", "branch": "main" }]
                    }
                }
            })
            .to_string(),
        ));
        app.transport.push_event(TransportEvent::Message(
            json!({
                "type": "session",
                "message": {
                    "type": "fetch_agents_response",
                    "payload": {
                        "entries": [{
                            "agent": {
                                "id": "ag-1",
                                "title": "Build Helper",
                                "provider": "claude",
                                "model": "sonnet",
                                "cwd": "/tmp/demo",
                                "workspaceId": "wks-1",
                                "status": "running"
                            }
                        }]
                    }
                }
            })
            .to_string(),
        ));

        let mut out = ctx.run_ui(screen.clone(), |ui| {
            app.render(ui);
        });
        out.textures_delta.clear();
        assert!(app.session.connection.is_connected());
        assert_eq!(app.session.workspaces.len(), 1);
        assert_eq!(app.session.agents.len(), 1);
        assert!(!app.transport.sent_frames.is_empty());
        assert!(app.transport.sent_frames[0].contains("\"type\":\"hello\""));

        // Switch theme to Dark and render with an active agent, timeline, markdown, and permission
        app.theme = ThemeMode::Dark;
        app.select_and_open_tab("ag-1");
        assert_eq!(app.open_tabs, vec!["ag-1"]);
        app.session.timeline_rows.push(TimelineRow::User {
            text: "Check the build".into(),
            timestamp: "2026-01-01T10:00:00Z".into(),
        });
        app.session.timeline_rows.push(TimelineRow::Assistant {
            text: "Updated `src/lib.rs` with **zero** warnings.\n\n```rust\npub fn ok() -> bool { true }\n```".into(),
            message_id: Some("m1".into()),
            timestamp: "2026-01-01T10:01:00Z".into(),
        });
        app.transport.push_event(TransportEvent::Message(
            json!({
                "type": "session",
                "message": {
                    "type": "agent_permission_request",
                    "payload": {
                        "agentId": "ag-1",
                        "request": { "id": "perm-1", "name": "bash", "title": "Run cargo test" }
                    }
                }
            })
            .to_string(),
        ));
        let mut out2 = ctx.run_ui(screen.clone(), |ui| {
            app.render(ui);
        });
        out2.textures_delta.clear();
        assert_eq!(app.applied_theme, Some(ThemeMode::Dark));
        assert_eq!(app.session.selected_agent_permissions().len(), 1);
        assert_eq!(app.md_cache.misses, 1);

        // Second identical frame must hit MarkdownCache rather than re-parsing
        let mut out2b = ctx.run_ui(screen.clone(), |ui| {
            app.render(ui);
        });
        out2b.textures_delta.clear();
        assert_eq!(app.md_cache.misses, 1);
        assert!(app.md_cache.hits >= 1);

        // Explorer tabs and dialogs render cleanly
        for tab in [ExplorerTab::Files, ExplorerTab::Changes, ExplorerTab::Overview] {
            app.explorer_tab = tab;
            ctx.run_ui(screen.clone(), |ui| app.render(ui))
                .textures_delta
                .clear();
        }
        app.connection_dialog.open = true;
        app.open_new_agent_dialog(None);
        ctx.run_ui(screen, |ui| app.render(ui))
            .textures_delta
            .clear();
    }

    #[test]
    fn create_agent_dialog_stays_open_on_error_and_closes_on_success() {
        let ctx = egui::Context::default();
        let mut app = TpuiWebApp::new(
            ctx.clone(),
            GraphicsBackend::WebGl2 {
                renderer: Some("ANGLE".into()),
                fallback_reason: None,
            },
            "ws://127.0.0.1:19999/ws".into(),
            None,
        );
        app.auto_connected = true;
        app.transport.connect("ws://127.0.0.1:19999/ws", &ctx).unwrap();
        app.session.connection = ConnectionState::Connected;
        app.open_new_agent_dialog(None);
        app.new_agent_dialog.cwd = "/tmp/project".into();
        app.new_agent_dialog.title = "Keep Title".into();
        app.new_agent_dialog.initial_prompt = "Keep Prompt".into();

        let frames = app.session.create_agent(CreateAgentParams {
            provider: "claude".into(),
            cwd: app.new_agent_dialog.cwd.clone(),
            workspace_id: None,
            title: Some(app.new_agent_dialog.title.clone()),
            initial_prompt: Some(app.new_agent_dialog.initial_prompt.clone()),
        });
        let req_id = app.session.pending_create.as_ref().unwrap().request_id.clone();
        app.send_frames(frames);

        // Failure keeps dialog open and preserves typed inputs
        app.transport.push_event(TransportEvent::Message(
            json!({
                "type": "session",
                "message": {
                    "type": "agent.create.response",
                    "payload": { "requestId": req_id, "error": "provider unavailable" }
                }
            })
            .to_string(),
        ));
        app.poll_transport(1.0);
        assert!(app.new_agent_dialog.open);
        assert_eq!(app.new_agent_dialog.title, "Keep Title");
        assert_eq!(app.new_agent_dialog.initial_prompt, "Keep Prompt");
        assert_eq!(app.session.create_error.as_deref(), Some("provider unavailable"));

        // Retry succeeds -> closes dialog, clears prompt, selects new agent and opens its tab
        let frames2 = app.session.create_agent(CreateAgentParams {
            provider: "claude".into(),
            cwd: app.new_agent_dialog.cwd.clone(),
            workspace_id: None,
            title: Some(app.new_agent_dialog.title.clone()),
            initial_prompt: Some(app.new_agent_dialog.initial_prompt.clone()),
        });
        let req_id2 = app.session.pending_create.as_ref().unwrap().request_id.clone();
        app.send_frames(frames2);
        app.transport.push_event(TransportEvent::Message(
            json!({
                "type": "session",
                "message": {
                    "type": "agent.create.response",
                    "payload": {
                        "requestId": req_id2,
                        "agent": { "id": "ag-created", "cwd": "/tmp/project", "status": "running" }
                    }
                }
            })
            .to_string(),
        ));
        app.poll_transport(2.0);
        assert!(!app.new_agent_dialog.open);
        assert!(app.new_agent_dialog.title.is_empty());
        assert!(app.new_agent_dialog.initial_prompt.is_empty());
        assert_eq!(app.session.selected_agent_id.as_deref(), Some("ag-created"));
        assert!(app.open_tabs.contains(&"ag-created".to_owned()));
    }

    #[test]
    fn the_demo_opens_its_first_agent_seeds_tabs_and_never_uses_the_socket() {
        let ctx = egui::Context::default();
        let mut app = TpuiWebApp::new(
            ctx.clone(),
            GraphicsBackend::WebGl2 {
                renderer: None,
                fallback_reason: None,
            },
            "ws://127.0.0.1:19999/ws".into(),
            None,
        )
        .with_demo(true);
        for frame in 0..8 {
            let input = egui::RawInput {
                time: Some(f64::from(frame) * 0.1),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.render(ui)).textures_delta.clear();
        }
        assert!(app.session.connection.is_connected());
        assert_eq!(app.session.selected_agent_id.as_deref(), Some(demo::FIRST_AGENT));
        assert!(app.open_tabs.len() >= 2);
        assert!(!app.session.timeline_rows.is_empty());
        assert!(app.transport.connected_url.is_none());
        assert!(app.transport.sent_frames.is_empty());

        // Closing the active tab switches to the remaining open tab cleanly
        app.close_tab(demo::FIRST_AGENT);
        assert_eq!(app.session.selected_agent_id.as_deref(), Some("demo-checkout-copy"));
    }
}
