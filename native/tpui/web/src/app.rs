//! TPUI Web `egui` application shell, sidebar, timeline view, composer, and dialogs.

use crate::GraphicsBackend;
use crate::demo::{self, DemoServer};
use crate::protocol::{
    AgentPermissionRequest, AgentSnapshot, AgentStatus, CreateAgentParams, PermissionAnswer,
    WorkspaceDescriptor, build_hello,
};
use crate::session::{ConnectionState, Session, TimelineRow};
use crate::theme::{Palette, ThemeMode};
use crate::transport::{TransportEvent, WebSocketTransport};
use crate::url_util::normalize_ws_url;
use egui::{
    Align, Color32, CornerRadius, Frame, Key, Layout, Margin, RichText, Role, ScrollArea, Sense,
    Stroke, TextEdit, TextStyle, Ui, Vec2, WidgetInfo,
};

const PING_INTERVAL_SECS: f64 = 20.0;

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
    auto_connected: bool,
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
            theme: ThemeMode::Dark,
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
            auto_connected: false,
        }
    }

    /// Uses the simulated server, so that the app never opens a connection.
    pub fn with_demo(mut self, demo: bool) -> Self {
        self.demo = demo.then(DemoServer::default);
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

    /// Cleanly disconnects from the current Paseo server.
    pub fn disconnect_now(&mut self) {
        self.transport.disconnect();
        self.session.handle_disconnect(Some(1000), "manual");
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
        if let Some(demo) = &self.demo {
            if self.session.selected_agent_id.is_none() && !self.session.agents.is_empty() {
                let frames = self.session.select_agent(demo::FIRST_AGENT);
                self.send_frames(frames);
            } else if let Some(secs) = demo.next_in(now_sec) {
                self.ctx
                    .request_repaint_after(std::time::Duration::from_secs_f64(secs));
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

        if self.session.connection.is_connected() && now_sec - self.last_ping_sec >= PING_INTERVAL_SECS
        {
            self.last_ping_sec = now_sec;
            if let Some(ping) = self.session.build_ping((now_sec * 1000.0) as u64) {
                self.send_frames(vec![ping]);
            }
        }
    }

    /// Renders one complete frame of TPUI Web into `ui`.
    pub fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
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

        if self.session.connection.is_connected() {
            let next_ping_in = (PING_INTERVAL_SECS - (now_sec - self.last_ping_sec)).max(1.0);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next_ping_in));
        }

        self.render_top_bar(ui, palette);
        self.render_sidebar(ui, palette);
        self.render_central_panel(ui, palette);
        self.render_connection_dialog(&ctx, palette);
        self.render_new_agent_dialog(&ctx, palette);
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui, palette: Palette) {
        egui::Panel::top("tpui_web_top_bar")
            .exact_size(42.0)
            .frame(
                Frame::new()
                    .fill(palette.surface_sidebar)
                    .inner_margin(Margin::symmetric(12, 6))
                    .stroke(Stroke::new(1.0, palette.border)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let (badge, tooltip) = if self.demo.is_some() {
                        (
                            "Demo with sample data",
                            "The agents follow a script. Nothing you type leaves this page.",
                        )
                    } else {
                        (
                            "Experimental: TPUI Web (WASM)",
                            "Experimental WebAssembly browser target for TPUI",
                        )
                    };
                    pill_badge(
                        ui,
                        badge,
                        palette.accent,
                        palette.accent_foreground,
                        palette.accent,
                        tooltip,
                    );

                    // Active graphics backend indicator (WebGPU or WebGL2)
                    let backend_fill = match self.backend {
                        GraphicsBackend::WebGpu { .. } => palette.surface2,
                        GraphicsBackend::WebGl2 { .. } => palette.surface2,
                    };
                    let backend_text = match self.backend {
                        GraphicsBackend::WebGpu { .. } => palette.accent_bright,
                        GraphicsBackend::WebGl2 { .. } => palette.status_warning,
                    };
                    pill_badge(
                        ui,
                        self.backend.short_label(),
                        backend_fill,
                        backend_text,
                        palette.border_accent,
                        &self.backend.detail_text(),
                    );

                    ui.separator();

                    // Connection status dot + text label (never color alone)
                    let (conn_dot, conn_text_color) = match &self.session.connection {
                        ConnectionState::Connected => (palette.dot_success, palette.status_success),
                        ConnectionState::Connecting => (palette.dot_running, palette.foreground_muted),
                        ConnectionState::Disconnected => (palette.dot_idle, palette.foreground_muted),
                        ConnectionState::Error(_) => (palette.dot_danger, palette.status_danger),
                    };
                    status_dot(ui, conn_dot);
                    ui.label(
                        RichText::new(self.session.connection.label())
                            .color(conn_text_color)
                            .strong(),
                    );

                    if let Some(info) = &self.session.server_info {
                        let host_text = if info.hostname.is_empty() {
                            info.version.clone()
                        } else if info.version.is_empty() {
                            info.hostname.clone()
                        } else {
                            format!("{} (v{})", info.hostname, info.version)
                        };
                        if !host_text.is_empty() {
                            ui.label(
                                RichText::new(host_text)
                                    .color(palette.foreground_muted)
                                    .small(),
                            );
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let next_theme = self.theme.toggle();
                        let theme_btn = ui
                            .button(format!("Theme: {}", self.theme.label()))
                            .on_hover_text(format!("Switch to {} theme", next_theme.label()));
                        theme_btn.widget_info(|| {
                            WidgetInfo::labeled(
                                Role::Button,
                                ui.is_enabled(),
                                format!("Switch theme to {}", next_theme.label()),
                            )
                        });
                        if theme_btn.clicked() {
                            self.theme = next_theme;
                        }

                        // The demo has no server to choose.
                        if self.demo.is_some() {
                            return;
                        }

                        let reconnect_btn = ui
                            .button("Reconnect")
                            .on_hover_text("Reconnect to the configured Paseo server");
                        reconnect_btn.widget_info(|| {
                            WidgetInfo::labeled(
                                Role::Button,
                                ui.is_enabled(),
                                "Reconnect to Paseo server",
                            )
                        });
                        if reconnect_btn.clicked() {
                            self.connect_now();
                        }

                        let conn_btn = ui
                            .button("Connection")
                            .on_hover_text("Configure Paseo server URL and optional password");
                        conn_btn.widget_info(|| {
                            WidgetInfo::labeled(
                                Role::Button,
                                ui.is_enabled(),
                                "Open connection settings",
                            )
                        });
                        if conn_btn.clicked() {
                            self.connection_dialog.open = true;
                            self.connection_dialog.url_input = self.daemon_url.clone();
                            self.connection_dialog.password_input = self.password.clone();
                            self.connection_dialog.validation_error = None;
                        }
                    });
                });
            });
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui, palette: Palette) {
        egui::Panel::left("tpui_web_sidebar")
            .default_size(276.0)
            .min_size(210.0)
            .max_size(420.0)
            .frame(
                Frame::new()
                    .fill(palette.surface_sidebar)
                    .inner_margin(Margin::same(10))
                    .stroke(Stroke::new(1.0, palette.border)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Workspaces & Agents")
                            .color(palette.foreground)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let new_btn = ui
                            .add_enabled(
                                self.session.connection.is_connected(),
                                egui::Button::new("+ New agent"),
                            )
                            .on_hover_text("Start a new agent in a workspace");
                        new_btn.widget_info(|| {
                            WidgetInfo::labeled(
                                Role::Button,
                                self.session.connection.is_connected(),
                                "Create new agent",
                            )
                        });
                        if new_btn.clicked() {
                            self.open_new_agent_dialog(None);
                        }
                    });
                });

                ui.add_space(6.0);
                ui.add(
                    TextEdit::singleline(&mut self.sidebar_filter)
                        .hint_text("Filter workspaces or agents...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);

                let filter = self.sidebar_filter.trim().to_ascii_lowercase();
                let mut select_agent_id: Option<String> = None;
                let mut new_agent_for_ws: Option<WorkspaceDescriptor> = None;

                ScrollArea::vertical()
                    .id_salt("tpui_web_sidebar_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.session.workspaces.is_empty() && self.session.agents.is_empty() {
                            let empty_msg = if self.session.connection.is_connected() {
                                "No active workspaces or agents yet."
                            } else {
                                "Connect to a Paseo server to list workspaces and agents."
                            };
                            ui.label(RichText::new(empty_msg).color(palette.foreground_muted));
                            return;
                        }

                        let workspaces = self.session.workspaces.clone();
                        let agents = self.session.agents.clone();

                        for ws in &workspaces {
                            let ws_agents: Vec<&AgentSnapshot> = agents
                                .iter()
                                .filter(|a| a.workspace_id.as_deref() == Some(ws.id.as_str()))
                                .filter(|a| matches_filter(&filter, ws.display_name(), a))
                                .collect();
                            let ws_matches = filter.is_empty()
                                || ws.display_name().to_ascii_lowercase().contains(&filter)
                                || ws.directory().to_ascii_lowercase().contains(&filter);
                            if !ws_matches && ws_agents.is_empty() {
                                continue;
                            }

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(ws.display_name())
                                        .color(palette.foreground)
                                        .strong(),
                                );
                                if let Some(project) = ws.project_label()
                                    && project != ws.display_name()
                                {
                                    ui.label(
                                        RichText::new(project)
                                            .color(palette.foreground_extra_muted)
                                            .small(),
                                    );
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let add = ui
                                        .small_button("+")
                                        .on_hover_text(format!(
                                            "New agent in {}",
                                            ws.display_name()
                                        ));
                                    add.widget_info(|| {
                                        WidgetInfo::labeled(
                                            Role::Button,
                                            ui.is_enabled(),
                                            format!("New agent in {}", ws.display_name()),
                                        )
                                    });
                                    if add.clicked() {
                                        new_agent_for_ws = Some(ws.clone());
                                    }
                                });
                            });

                            if ws_agents.is_empty() {
                                ui.indent(("ws_empty", &ws.id), |ui| {
                                    ui.label(
                                        RichText::new("No active agents")
                                            .color(palette.foreground_extra_muted)
                                            .small(),
                                    );
                                });
                            } else {
                                for agent in ws_agents {
                                    let selected = self.session.selected_agent_id.as_deref()
                                        == Some(agent.id.as_str());
                                    let status = self.session.agent_status(agent);
                                    if agent_sidebar_row(ui, palette, agent, status, selected) {
                                        select_agent_id = Some(agent.id.clone());
                                    }
                                }
                            }
                            ui.add_space(8.0);
                        }

                        // Agents not matched to a listed workspace
                        let orphans: Vec<&AgentSnapshot> = agents
                            .iter()
                            .filter(|a| {
                                a.workspace_id.as_deref().is_none_or(|ws_id| {
                                    !workspaces.iter().any(|w| w.id == ws_id)
                                })
                            })
                            .filter(|a| matches_filter(&filter, "", a))
                            .collect();

                        if !orphans.is_empty() {
                            if !workspaces.is_empty() {
                                ui.label(
                                    RichText::new("Other agents")
                                        .color(palette.foreground_muted)
                                        .strong()
                                        .small(),
                                );
                                ui.add_space(2.0);
                            }
                            for agent in orphans {
                                let selected = self.session.selected_agent_id.as_deref()
                                    == Some(agent.id.as_str());
                                let status = self.session.agent_status(agent);
                                if agent_sidebar_row(ui, palette, agent, status, selected) {
                                    select_agent_id = Some(agent.id.clone());
                                }
                            }
                        }
                    });

                if let Some(ws) = new_agent_for_ws {
                    self.open_new_agent_dialog(Some(ws));
                }
                if let Some(id) = select_agent_id {
                    let frames = self.session.select_agent(&id);
                    self.send_frames(frames);
                }
            });
    }

    fn render_central_panel(&mut self, ui: &mut egui::Ui, palette: Palette) {
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.surface0)
                    .inner_margin(Margin::same(12)),
            )
            .show(ui, |ui| {
                // Connection error banner
                if let Some(err) = self.session.connection.error_message().map(ToOwned::to_owned) {
                    Frame::new()
                        .fill(palette.surface1)
                        .stroke(Stroke::new(1.0, palette.destructive))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Connection error:")
                                        .color(palette.status_danger)
                                        .strong(),
                                );
                                ui.label(RichText::new(&err).color(palette.foreground));
                                if ui.button("Reconnect").clicked() {
                                    self.connect_now();
                                }
                                if ui.button("Connection settings").clicked() {
                                    self.connection_dialog.open = true;
                                    self.connection_dialog.url_input = self.daemon_url.clone();
                                    self.connection_dialog.password_input = self.password.clone();
                                    self.connection_dialog.validation_error = None;
                                }
                            });
                        });
                    ui.add_space(8.0);
                }

                // Transient notice banner
                if let Some(notice) = self.session.last_notice.clone() {
                    Frame::new()
                        .fill(palette.surface1)
                        .stroke(Stroke::new(1.0, palette.status_warning))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(notice).color(palette.status_warning));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Dismiss").clicked() {
                                        self.session.last_notice = None;
                                    }
                                });
                            });
                        });
                    ui.add_space(8.0);
                }

                let Some(agent) = self.session.selected_agent().cloned() else {
                    self.render_empty_state(ui, palette);
                    return;
                };

                self.render_agent_header(ui, palette, &agent);
                ui.add_space(8.0);

                // Pending permission requests
                let permissions = self.session.selected_agent_permissions().to_vec();
                if !permissions.is_empty() {
                    self.render_permissions(ui, palette, &agent.id, &permissions);
                    ui.add_space(8.0);
                }

                // Reserve space at bottom for the composer
                let composer_height = if self.session.send_error.is_some() {
                    124.0
                } else {
                    100.0
                };
                let timeline_height = (ui.available_height() - composer_height).max(120.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), timeline_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.render_timeline(ui, palette);
                    },
                );

                ui.separator();
                ui.add_space(6.0);
                self.render_composer(ui, palette, &agent);
            });
    }

    fn render_empty_state(&mut self, ui: &mut Ui, palette: Palette) {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.label(
                RichText::new("TPUI Web (Experimental)")
                    .size(20.0)
                    .color(palette.foreground)
                    .strong(),
            );
            ui.add_space(8.0);
            let subtitle = if self.session.connection.is_connected() {
                "Select an agent from the sidebar or start a new agent in a workspace."
            } else {
                "Connect to a same-origin or remote Paseo daemon over WebSocket."
            };
            ui.label(RichText::new(subtitle).color(palette.foreground_muted));
            ui.add_space(6.0);
            if self.demo.is_none() {
                ui.label(
                    RichText::new(format!("Target server: {}", self.daemon_url))
                        .color(palette.foreground_extra_muted)
                        .small()
                        .monospace(),
                );
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 260.0).max(0.0) * 0.5);
                if self.session.connection.is_connected() {
                    if ui.button("New agent").clicked() {
                        self.open_new_agent_dialog(None);
                    }
                } else if ui.button("Connect").clicked() {
                    self.connect_now();
                }
                if self.demo.is_none() && ui.button("Connection settings").clicked() {
                    self.connection_dialog.open = true;
                    self.connection_dialog.url_input = self.daemon_url.clone();
                    self.connection_dialog.password_input = self.password.clone();
                    self.connection_dialog.validation_error = None;
                }
            });
        });
    }

    fn render_agent_header(&mut self, ui: &mut Ui, palette: Palette, agent: &AgentSnapshot) {
        let status = self.session.agent_status(agent);
        Frame::new()
            .fill(palette.surface1)
            .stroke(Stroke::new(1.0, palette.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(agent.display_title())
                                    .size(16.0)
                                    .color(palette.foreground)
                                    .strong(),
                            );
                            status_badge(ui, palette, status);
                        });
                        let mut meta = Vec::new();
                        if !agent.provider.is_empty() {
                            meta.push(agent.provider.clone());
                        }
                        if let Some(model) = agent.model.as_deref().filter(|m| !m.is_empty()) {
                            meta.push(model.to_owned());
                        }
                        if !agent.cwd.is_empty() {
                            meta.push(agent.cwd.clone());
                        }
                        if !meta.is_empty() {
                            ui.label(
                                RichText::new(meta.join(" · "))
                                    .color(palette.foreground_muted)
                                    .small(),
                            );
                        }
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if status.is_active() {
                            let stop = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Stop").color(palette.accent_foreground),
                                    )
                                    .fill(palette.destructive),
                                )
                                .on_hover_text("Cancel the active agent turn");
                            stop.widget_info(|| {
                                WidgetInfo::labeled(
                                    Role::Button,
                                    ui.is_enabled(),
                                    "Cancel active turn",
                                )
                            });
                            if stop.clicked() {
                                let frames = self.session.cancel_selected_agent();
                                self.send_frames(frames);
                            }
                        }
                        let reload = ui
                            .button("Reload")
                            .on_hover_text("Reload conversation history");
                        if reload.clicked() {
                            let frames = self.session.reload_selected_timeline();
                            self.send_frames(frames);
                        }
                    });
                });
            });
    }

    fn render_permissions(
        &mut self,
        ui: &mut Ui,
        palette: Palette,
        agent_id: &str,
        permissions: &[AgentPermissionRequest],
    ) {
        for req in permissions {
            Frame::new()
                .fill(palette.surface1)
                .stroke(Stroke::new(1.5, palette.status_warning))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        status_dot(ui, palette.dot_warning);
                        ui.label(
                            RichText::new(format!("Permission required: {}", req.heading()))
                                .color(palette.status_warning)
                                .strong(),
                        );
                    });
                    if let Some(summary) = req.summary() {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(truncate_preview(&summary, 400))
                                .color(palette.foreground_muted)
                                .monospace()
                                .small(),
                        );
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(actions) = req.actions.as_deref().filter(|a| !a.is_empty()) {
                            for action in actions {
                                let label = if action.label.trim().is_empty() {
                                    action.behavior.as_str()
                                } else {
                                    action.label.as_str()
                                };
                                let fill = match action.variant.as_deref() {
                                    Some("danger") => palette.destructive,
                                    Some("primary") => palette.accent,
                                    _ if action.behavior == "allow" => palette.accent,
                                    _ => palette.surface2,
                                };
                                let text_color = if fill == palette.surface2 {
                                    palette.foreground
                                } else {
                                    palette.accent_foreground
                                };
                                let btn = ui.add(
                                    egui::Button::new(RichText::new(label).color(text_color))
                                        .fill(fill),
                                );
                                btn.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, true, label)
                                });
                                if btn.clicked() {
                                    let answer = PermissionAnswer::from_behavior(
                                        &action.behavior,
                                        Some(action.id.clone()),
                                    );
                                    let frames =
                                        self.session.respond_permission(agent_id, &req.id, answer);
                                    self.send_frames(frames);
                                }
                            }
                        } else {
                            let allow = ui.add(
                                egui::Button::new(
                                    RichText::new("Allow").color(palette.accent_foreground),
                                )
                                .fill(palette.accent),
                            );
                            allow.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, true, "Allow permission")
                            });
                            if allow.clicked() {
                                let frames = self.session.respond_permission(
                                    agent_id,
                                    &req.id,
                                    PermissionAnswer::Allow { action_id: None },
                                );
                                self.send_frames(frames);
                            }

                            let deny = ui.add(
                                egui::Button::new(
                                    RichText::new("Deny").color(palette.accent_foreground),
                                )
                                .fill(palette.destructive),
                            );
                            deny.widget_info(|| {
                                WidgetInfo::labeled(Role::Button, true, "Deny permission")
                            });
                            if deny.clicked() {
                                let frames = self.session.respond_permission(
                                    agent_id,
                                    &req.id,
                                    PermissionAnswer::Deny { action_id: None },
                                );
                                self.send_frames(frames);
                            }
                        }
                    });
                });
        }
    }

    fn render_timeline(&mut self, ui: &mut Ui, palette: Palette) {
        let mut load_older = false;
        ScrollArea::vertical()
            .id_salt("tpui_web_timeline_scroll")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());

                if self.session.timeline_has_older {
                    ui.horizontal(|ui| {
                        if ui.button("Load older messages").clicked() {
                            load_older = true;
                        }
                    });
                    ui.add_space(6.0);
                }

                if let Some(err) = &self.session.timeline_error {
                    ui.label(RichText::new(format!("Timeline error: {err}")).color(palette.status_danger));
                    ui.add_space(6.0);
                }

                if self.session.timeline_loading && self.session.timeline_rows.is_empty() {
                    ui.label(RichText::new("Loading conversation...").color(palette.foreground_muted));
                    return;
                }

                if self.session.timeline_rows.is_empty() {
                    ui.label(
                        RichText::new("No messages in this conversation yet. Send a prompt below.")
                            .color(palette.foreground_muted),
                    );
                    return;
                }

                for (idx, row) in self.session.timeline_rows.iter_mut().enumerate() {
                    render_timeline_row(ui, palette, idx, row);
                    ui.add_space(8.0);
                }
            });

        if load_older {
            let frames = self.session.load_older_timeline();
            self.send_frames(frames);
        }
    }

    fn render_composer(&mut self, ui: &mut Ui, palette: Palette, agent: &AgentSnapshot) {
        if let Some(err) = &self.session.send_error {
            ui.label(
                RichText::new(format!("Send failed: {err}"))
                    .color(palette.status_danger)
                    .small(),
            );
            ui.add_space(4.0);
        }

        let is_running = self.session.agent_status(agent).is_active();
        let can_send = self.session.connection.is_connected()
            && self.session.pending_send.is_none()
            && !self.session.composer_draft.trim().is_empty();

        // Intercept Enter (without Shift) before TextEdit inserts a newline.
        let mut submit = false;
        let composer_id = ui.make_persistent_id("tpui_web_composer_input");
        let focused = ui.ctx().memory(|m| m.has_focus(composer_id));
        if focused {
            submit = ui.ctx().input_mut(|i| {
                if !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                    true
                } else {
                    false
                }
            });
        }

        ui.horizontal_top(|ui| {
            let input_width = (ui.available_width() - 108.0).max(160.0);
            ui.add_sized(
                Vec2::new(input_width, 68.0),
                TextEdit::multiline(&mut self.session.composer_draft)
                    .id(composer_id)
                    .hint_text("Message agent... (Enter to send, Shift+Enter for newline)")
                    .desired_rows(3)
                    .lock_focus(true),
            );

            ui.vertical(|ui| {
                let send_label = if self.session.pending_send.is_some() {
                    "Sending..."
                } else if is_running {
                    "Queue"
                } else {
                    "Send"
                };
                let send_btn = ui.add_enabled(
                    can_send,
                    egui::Button::new(RichText::new(send_label).color(palette.accent_foreground))
                        .fill(palette.accent)
                        .min_size(Vec2::new(92.0, 32.0)),
                );
                send_btn.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, can_send, send_label)
                });
                if send_btn.clicked() {
                    submit = true;
                }

                if is_running {
                    ui.add_space(4.0);
                    let stop_btn = ui.add(
                        egui::Button::new(RichText::new("Stop").color(palette.accent_foreground))
                            .fill(palette.destructive)
                            .min_size(Vec2::new(92.0, 28.0)),
                    );
                    if stop_btn.clicked() {
                        let frames = self.session.cancel_selected_agent();
                        self.send_frames(frames);
                    }
                }
            });
        });

        if submit && can_send {
            let frames = self.session.send_composer_message();
            self.send_frames(frames);
        }
    }

    fn render_connection_dialog(&mut self, ctx: &egui::Context, palette: Palette) {
        if !self.connection_dialog.open {
            return;
        }
        let mut open = self.connection_dialog.open;
        let mut do_connect = false;
        let mut do_disconnect = false;

        egui::Window::new("Paseo Server Connection")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Daemon WebSocket URL")
                        .color(palette.foreground)
                        .strong(),
                );
                ui.add(
                    TextEdit::singleline(&mut self.connection_dialog.url_input)
                        .hint_text("ws://127.0.0.1:6767/ws")
                        .desired_width(f32::INFINITY),
                );
                if let Some(same_origin) = &self.same_origin_url {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Same-origin default: {same_origin}"))
                                .color(palette.foreground_muted)
                                .small(),
                        );
                        if ui.small_button("Reset").clicked() {
                            self.connection_dialog.url_input = same_origin.clone();
                        }
                    });
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Daemon password (optional)")
                        .color(palette.foreground)
                        .strong(),
                );
                ui.add(
                    TextEdit::singleline(&mut self.connection_dialog.password_input)
                        .password(true)
                        .hint_text("Leave empty if no password is configured")
                        .desired_width(f32::INFINITY),
                );
                ui.label(
                    RichText::new("Kept in memory for this browser tab only; never logged.")
                        .color(palette.foreground_extra_muted)
                        .small(),
                );

                if let Some(err) = &self.connection_dialog.validation_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).color(palette.status_danger));
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let connect = ui.add(
                        egui::Button::new(
                            RichText::new("Connect").color(palette.accent_foreground),
                        )
                        .fill(palette.accent),
                    );
                    if connect.clicked() {
                        do_connect = true;
                    }
                    if self.session.connection.is_connected()
                        || matches!(self.session.connection, ConnectionState::Connecting)
                    {
                        if ui.button("Disconnect").clicked() {
                            do_disconnect = true;
                        }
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
                    self.daemon_url = normalized;
                    self.password = self.connection_dialog.password_input.clone();
                    self.connection_dialog.validation_error = None;
                    self.connection_dialog.open = false;
                    self.connect_now();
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
        let workspaces = self.session.workspaces.clone();
        let providers = self.session.providers.clone();
        let creating = self.session.pending_create.is_some();

        egui::Window::new("New Agent")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(460.0)
            .show(ctx, |ui| {
                if !workspaces.is_empty() {
                    ui.label(RichText::new("Workspace").color(palette.foreground).strong());
                    let current_label = self
                        .new_agent_dialog
                        .workspace_id
                        .as_deref()
                        .and_then(|id| workspaces.iter().find(|w| w.id == id))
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
                            for ws in &workspaces {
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
                    ui.add_space(6.0);
                }

                ui.label(
                    RichText::new("Working directory")
                        .color(palette.foreground)
                        .strong(),
                );
                ui.add(
                    TextEdit::singleline(&mut self.new_agent_dialog.cwd)
                        .hint_text("/path/to/project")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                ui.label(RichText::new("Provider").color(palette.foreground).strong());
                let provider_choices: Vec<(String, String)> = if providers.is_empty() {
                    vec![
                        ("claude".into(), "Claude".into()),
                        ("codex".into(), "Codex".into()),
                        ("opencode".into(), "OpenCode".into()),
                    ]
                } else {
                    providers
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
                            ui.selectable_value(&mut self.new_agent_dialog.provider, id.clone(), label);
                        }
                    });
                ui.add_space(6.0);

                ui.label(
                    RichText::new("Title (optional)")
                        .color(palette.foreground)
                        .strong(),
                );
                ui.add(
                    TextEdit::singleline(&mut self.new_agent_dialog.title)
                        .hint_text("Short agent title")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                ui.label(
                    RichText::new("Initial prompt (optional)")
                        .color(palette.foreground)
                        .strong(),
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

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let create_btn = ui.add_enabled(
                        !creating,
                        egui::Button::new(
                            RichText::new(if creating { "Creating..." } else { "Create agent" })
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
}

#[cfg(target_arch = "wasm32")]
impl eframe::App for TpuiWebApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render(ui);
    }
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

fn status_color(palette: Palette, status: AgentStatus) -> Color32 {
    match status {
        AgentStatus::Initializing | AgentStatus::Running => palette.dot_running,
        AgentStatus::NeedsInput => palette.dot_warning,
        AgentStatus::Error => palette.dot_danger,
        AgentStatus::Idle | AgentStatus::Closed => palette.dot_idle,
    }
}

fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

fn status_badge(ui: &mut Ui, palette: Palette, status: AgentStatus) {
    let dot = status_color(palette, status);
    Frame::new()
        .fill(palette.surface2)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                status_dot(ui, dot);
                ui.label(
                    RichText::new(status.label())
                        .color(palette.foreground_muted)
                        .small(),
                );
            });
        });
}

fn pill_badge(
    ui: &mut Ui,
    label: &str,
    fill: Color32,
    text_color: Color32,
    border: Color32,
    tooltip: &str,
) {
    let response = Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(label).color(text_color).small().strong());
        })
        .response;
    response.on_hover_text(tooltip);
}

fn agent_sidebar_row(
    ui: &mut Ui,
    palette: Palette,
    agent: &AgentSnapshot,
    status: AgentStatus,
    selected: bool,
) -> bool {
    let row_height = 44.0;
    let desired = Vec2::new(ui.available_width(), row_height);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());

    let label_text = format!("{}, status: {}", agent.display_title(), status.label());
    response.widget_info(move || {
        WidgetInfo::selected(Role::Button, true, selected, label_text.clone())
    });

    if ui.is_rect_visible(rect) {
        let fill = if selected {
            palette.surface_sidebar_selected
        } else if response.hovered() {
            palette.surface_sidebar_hover
        } else {
            Color32::TRANSPARENT
        };
        let stroke = if response.has_focus() {
            Stroke::new(1.5, palette.border_focus)
        } else if selected {
            Stroke::new(1.0, palette.border_accent)
        } else {
            Stroke::NONE
        };
        ui.painter()
            .rect(rect, CornerRadius::same(6), fill, stroke, egui::StrokeKind::Inside);

        let content_rect = rect.shrink2(Vec2::new(8.0, 5.0));
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child_ui.horizontal(|ui| {
            status_dot(ui, status_color(palette, status));
            ui.label(
                RichText::new(agent.display_title())
                    .color(palette.foreground)
                    .strong(),
            );
        });
        child_ui.horizontal(|ui| {
            let status_text = status.label();
            let sub = if agent.provider.is_empty() {
                status_text.to_owned()
            } else {
                format!("{status_text} · {}", agent.provider)
            };
            ui.label(
                RichText::new(sub)
                    .color(palette.foreground_muted)
                    .small(),
            );
        });
    }

    response.clicked()
        || (response.has_focus()
            && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)))
}

fn render_timeline_row(ui: &mut Ui, palette: Palette, idx: usize, row: &mut TimelineRow) {
    match row {
        TimelineRow::User { text, .. } => {
            Frame::new()
                .fill(palette.surface2)
                .stroke(Stroke::new(1.0, palette.border_accent))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(RichText::new("You").color(palette.accent_bright).small().strong());
                    ui.add_space(2.0);
                    ui.label(RichText::new(text.as_str()).color(palette.foreground));
                });
        }
        TimelineRow::Assistant { text, .. } => {
            Frame::new()
                .fill(palette.surface1)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Assistant")
                            .color(palette.foreground_muted)
                            .small()
                            .strong(),
                    );
                    ui.add_space(2.0);
                    ui.label(RichText::new(text.as_str()).color(palette.foreground));
                });
        }
        TimelineRow::Reasoning { text, expanded, .. } => {
            Frame::new()
                .fill(palette.surface1)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    let toggle_label = if *expanded {
                        "Hide reasoning"
                    } else {
                        "Show reasoning"
                    };
                    let btn = ui.small_button(toggle_label);
                    btn.widget_info(|| {
                        WidgetInfo::labeled(Role::Button, true, toggle_label)
                    });
                    if btn.clicked() {
                        *expanded = !*expanded;
                    }
                    if *expanded {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(text.as_str())
                                .color(palette.foreground_muted)
                                .small(),
                        );
                    }
                });
        }
        TimelineRow::ToolCall {
            name,
            status,
            summary,
            output,
            error,
            expanded,
            ..
        } => {
            let status_col = match status.as_str() {
                "completed" | "success" => palette.status_success,
                "failed" | "error" => palette.status_danger,
                "running" | "in_progress" => palette.dot_running,
                _ => palette.foreground_muted,
            };
            Frame::new()
                .fill(palette.surface1)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("Tool: {name}"))
                                .color(palette.foreground)
                                .monospace()
                                .strong(),
                        );
                        ui.label(RichText::new(format!("[{status}]")).color(status_col).small());
                        if let Some(summary) = summary.as_deref() {
                            ui.label(
                                RichText::new(truncate_preview(summary, 140))
                                    .color(palette.foreground_muted)
                                    .small(),
                            );
                        }
                        if output.is_some() || error.is_some() {
                            let label = if *expanded { "Hide output" } else { "Show output" };
                            if ui.small_button(label).clicked() {
                                *expanded = !*expanded;
                            }
                        }
                    });
                    if *expanded {
                        if let Some(err) = error.as_deref() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(truncate_preview(err, 1200))
                                    .color(palette.status_danger)
                                    .monospace()
                                    .small(),
                            );
                        }
                        if let Some(out) = output.as_deref() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(truncate_preview(out, 1200))
                                    .color(palette.foreground_muted)
                                    .monospace()
                                    .small(),
                            );
                        }
                    }
                });
        }
        TimelineRow::Todo { items } => {
            Frame::new()
                .fill(palette.surface1)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Tasks")
                            .color(palette.foreground_muted)
                            .small()
                            .strong(),
                    );
                    for item in items {
                        let marker = if item.is_done() {
                            "[x]"
                        } else if item.is_active() {
                            "[~]"
                        } else {
                            "[ ]"
                        };
                        let col = if item.is_done() {
                            palette.status_success
                        } else if item.is_active() {
                            palette.dot_running
                        } else {
                            palette.foreground
                        };
                        ui.label(
                            RichText::new(format!("{marker} {}", item.text))
                                .color(col)
                                .small(),
                        );
                    }
                });
        }
        TimelineRow::Error { message } => {
            Frame::new()
                .fill(palette.surface1)
                .stroke(Stroke::new(1.0, palette.destructive))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("Error: {message}"))
                            .color(palette.status_danger),
                    );
                });
        }
        TimelineRow::Notification { level, message } => {
            let color = match level.as_str() {
                "error" => palette.status_danger,
                "warning" => palette.status_warning,
                _ => palette.foreground_muted,
            };
            ui.label(RichText::new(format!("Notice: {message}")).color(color).small());
        }
        TimelineRow::Compaction {
            status,
            trigger,
            pre_tokens,
        } => {
            let mut text = format!("Context compaction: {status}");
            if let Some(t) = trigger.as_deref() {
                text.push_str(&format!(" ({t})"));
            }
            if let Some(tokens) = pre_tokens {
                text.push_str(&format!(", {tokens} tokens"));
            }
            ui.label(
                RichText::new(text)
                    .color(palette.foreground_extra_muted)
                    .small(),
            );
        }
        TimelineRow::ProviderSwitch {
            from_provider,
            to_provider,
        } => {
            ui.label(
                RichText::new(format!("Switched provider: {from_provider} -> {to_provider}"))
                    .color(palette.status_merged)
                    .small(),
            );
        }
    }
    let _ = (idx, TextStyle::Body);
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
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
    fn renders_app_frames_on_host_in_dark_and_light_themes() {
        let ctx = egui::Context::default();
        let mut app = TpuiWebApp::new(
            ctx.clone(),
            GraphicsBackend::WebGpu {
                adapter: Some("Test GPU".into()),
            },
            "ws://127.0.0.1:19999/ws".into(),
            Some("ws://127.0.0.1:19999/ws".into()),
        );

        // First frame triggers auto-connect; then inbound WebSocket events arrive.
        let mut init_out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.render(ui);
        });
        init_out.textures_delta.clear();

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
                        "entries": [{ "id": "wks-1", "name": "demo", "workspaceDirectory": "/tmp/demo" }]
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

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.render(ui);
        });
        out.textures_delta.clear();
        assert!(app.session.connection.is_connected());
        assert_eq!(app.session.workspaces.len(), 1);
        assert_eq!(app.session.agents.len(), 1);
        assert!(!app.transport.sent_frames.is_empty());
        assert!(app.transport.sent_frames[0].contains("\"type\":\"hello\""));

        // Switch theme to Light and render with an active agent, timeline, and permission
        app.theme = ThemeMode::Light;
        let frames = app.session.select_agent("ag-1");
        assert!(!frames.is_empty());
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
        let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.render(ui);
        });
        out2.textures_delta.clear();
        assert_eq!(app.applied_theme, Some(ThemeMode::Light));
        assert_eq!(app.session.selected_agent_permissions().len(), 1);

        // Connection and New Agent dialogs render cleanly
        app.connection_dialog.open = true;
        app.open_new_agent_dialog(None);
        let mut out3 = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.render(ui);
        });
        out3.textures_delta.clear();
    }

    #[test]
    fn create_agent_dialog_stays_open_on_error_and_closes_on_success() {
        let ctx = egui::Context::default();
        let mut app = TpuiWebApp::new(
            ctx.clone(),
            GraphicsBackend::WebGl2 {
                renderer: Some("ANGLE".into()),
                fallback_reason: Some("no webgpu".into()),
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

        // Retry succeeds -> closes dialog, clears prompt, selects new agent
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
    }

    #[test]
    fn the_demo_opens_its_first_agent_and_never_uses_the_socket() {
        let ctx = egui::Context::default();
        let mut app = TpuiWebApp::new(
            ctx.clone(),
            GraphicsBackend::WebGpu { adapter: None },
            "ws://127.0.0.1:19999/ws".into(),
            None,
        )
        .with_demo(true);
        for frame in 0..8 {
            let input = egui::RawInput {
                time: Some(f64::from(frame) * 0.1),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.render(ui)).textures_delta.clear();
        }
        assert!(app.session.connection.is_connected());
        assert_eq!(app.session.selected_agent_id.as_deref(), Some(demo::FIRST_AGENT));
        assert!(!app.session.timeline_rows.is_empty());
        assert!(app.transport.connected_url.is_none());
        assert!(app.transport.sent_frames.is_empty());
    }
}
