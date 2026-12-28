mod agent_data;
mod agent_graph;
mod alerts;
mod answers;
mod ask;
mod band;
mod client;
mod clipboard;
mod config;
mod dictation;
mod diff_cache;
mod diff_stream;
mod folder_sizes;
mod frame_stats;
mod fs_stats;
mod highlight;
mod icon_atlas;
mod icon_data;
mod icons;
#[cfg(target_os = "macos")]
mod mac_menu;
mod markdown;
mod media;
mod mermaid;
mod motion;
mod perf;
mod places;
mod plugin_aot;
mod plugin_facts;
mod plugins;
mod processes;
mod protocol;
mod queue;
mod render_cache;
mod scratch;
mod search;
mod session;
mod sidebar_tree;
mod smooth_scroll;
mod sound;
mod startup_perf;
mod state;
mod subagents;
mod tabs_layout;
mod theme;
mod ui;
mod units;
mod update;
mod wayland_dnd;

use crate::client::spawn_daemon_client;
use crate::config::{AppConfig, SavedHost};
use crate::icons::{FileIcon, Icon};
use crate::session::{Session, SessionKeeper};
use crate::state::AppState;
use crate::theme::ThemeKind;
use crate::update::Updater;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

struct StartupMeta {
    text_rendering: fastframe_text::TextRendering,
    build_time: Option<String>,
    discovered_hosts: Vec<SavedHost>,
}

struct StartupPreload {
    fonts_rx: crossbeam_channel::Receiver<egui::FontDefinitions>,
    meta_rx: crossbeam_channel::Receiver<StartupMeta>,
}

impl StartupPreload {
    /// Spawns font discovery, desktop text-rendering detection, TZ build-time lookup,
    /// external host discovery, and startup shell icon pre-rasterization in parallel with
    /// `eframe`'s window and GPU initialization.
    fn spawn(daemon_url: String, ui_font_size: f32) -> Self {
        let (fonts_tx, fonts_rx) = crossbeam_channel::bounded(1);
        let _ = std::thread::Builder::new()
            .name("tpui-init-fonts".into())
            .spawn(move || {
                perf::lower_worker_thread_priority();
                let fonts = fastframe_fonts::FontSetup::default().definitions();
                let _ = fonts_tx.send(fonts);
            });

        let (meta_tx, meta_rx) = crossbeam_channel::bounded(1);
        let _ = std::thread::Builder::new()
            .name("tpui-init-meta".into())
            .spawn(move || {
                perf::lower_worker_thread_priority();
                let text_rendering = fastframe_text::detect();
                let build_time = update::build_time();
                let discovered_hosts = AppConfig::discover_hosts(&daemon_url);
                let _ = meta_tx.send(StartupMeta {
                    text_rendering,
                    build_time,
                    discovered_hosts,
                });
                // Reuse this worker to pre-rasterize initial shell icons while GPU init finishes.
                icon_atlas::preload_startup_icons(ui_font_size);
            });

        Self { fonts_rx, meta_rx }
    }
}

struct WgpuDrawProbe {
    bench_startup: bool,
}

impl eframe::egui_wgpu::CallbackTrait for WgpuDrawProbe {
    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        _render_pass: &mut eframe::wgpu::RenderPass<'static>,
        _callback_resources: &eframe::egui_wgpu::CallbackResources,
    ) {
        startup_perf::mark("first_gpu_draw_end");
        if !self.bench_startup {
            startup_perf::report_once();
        }
    }
}

struct PaseoApp {
    state: AppState,
    ctx: egui::Context,
    /// `None` when there is no place to keep the session.
    session: Option<SessionKeeper>,
    updater: Option<Updater>,
    updater_started: bool,
    pending_wayland_ptrs: Option<wayland_dnd::WaylandPtrs>,
    wayland_dnd_guard: Option<wayland_dnd::WaylandDndGuard>,
    bench_startup: bool,
    uses_wgpu: bool,
    first_ui_started: bool,
    /// The time of the last frame that was shown.
    shown_at: Option<f64>,
    first_ui_finished: bool,
}

impl PaseoApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        daemon_url: String,
        password: Option<String>,
        theme_kind: ThemeKind,
        mut config: AppConfig,
        session: Option<(PathBuf, Session)>,
        preload: StartupPreload,
        bench_startup: bool,
    ) -> Self {
        startup_perf::mark("app_new_start");

        // 1. Install raster + lazy-font SVG image loaders and the embedded icons
        media::install_fast_image_loaders(&cc.egui_ctx);
        fastframe_icons::install::<Icon>(&cc.egui_ctx);
        fastframe_icons::install::<FileIcon>(&cc.egui_ctx);
        startup_perf::mark("after_image_loaders");

        // 2. Receive final desktop text rendering, build time, and discovered hosts
        //    (typically already finished during GPU init; waits if still running so frame 0
        //    always renders with final hinting and gamma).
        let (text_rendering, build_time) = match preload.meta_rx.recv() {
            Ok(meta) => {
                config.merge_hosts(meta.discovered_hosts);
                (meta.text_rendering, meta.build_time)
            }
            Err(_) => (fastframe_text::detect(), update::build_time()),
        };
        startup_perf::mark("after_text_detect");

        // 3. Receive final font definitions (typically already finished during GPU init; waits
        //    if still running so frame 0 never draws with a fallback font or shifts text).
        let mut fonts = preload
            .fonts_rx
            .recv()
            .unwrap_or_else(|_| fastframe_fonts::FontSetup::default().definitions());
        startup_perf::mark("after_font_definitions");
        text_rendering.apply_to(&mut fonts);
        cc.egui_ctx.set_fonts(fonts);
        startup_perf::mark("after_set_fonts");

        ui::accept_slow_clicks(&cc.egui_ctx);

        // 4. Spawn background Tokio WebSocket daemon client (zero UI thread blocking)
        let client = spawn_daemon_client(daemon_url.clone(), password.clone(), cc.egui_ctx.clone());
        startup_perf::mark("after_daemon_spawn");

        let mut state = AppState::new(
            daemon_url,
            password,
            theme_kind,
            text_rendering,
            Some(client),
            config,
        );
        state.build_time = build_time;
        // 5. Apply exact Paseo theme palette + fastframe-ui look
        state.sync_theme(&cc.egui_ctx);
        startup_perf::mark("after_app_state_new");

        let pending_wayland_ptrs = wayland_dnd::wayland_ptrs(cc);
        startup_perf::mark("after_wayland_dnd");

        let session = session.map(|(dir, session)| {
            let window = session.window;
            session.restore(&cc.egui_ctx, &mut state, &dir);
            SessionKeeper::new(dir, window)
        });
        startup_perf::mark("after_session_restore");
        if update::takeover() == Some(true) {
            state.show_toast("Updated");
        }
        let uses_wgpu = cc.wgpu_render_state.is_some();
        state.frame_stats.gpu = cc
            .wgpu_render_state
            .as_ref()
            .map(|render| {
                ui::vibe::set_target_format(&cc.egui_ctx, render.target_format);
                let card = render.adapter.get_info();
                format!("{}, {:?}", card.name, card.backend)
            })
            .or_else(|| {
                cc.gl.as_ref().map(|gl| {
                    use eframe::glow::HasContext as _;
                    let renderer = unsafe { gl.get_parameter_string(eframe::glow::RENDERER) };
                    format!("{renderer}, OpenGL")
                })
            });
        // Promote ONLY the UI thread to SCHED_RR after eframe/GPU driver threads have spawned
        // so typing, navigation, and scrolling preempt normal workloads even under load 500+.
        perf::promote_ui_thread_realtime();
        startup_perf::mark("app_new_end");
        Self {
            state,
            ctx: cc.egui_ctx.clone(),
            session,
            updater: None,
            updater_started: false,
            pending_wayland_ptrs,
            wayland_dnd_guard: None,
            bench_startup,
            uses_wgpu,
            first_ui_started: false,
            shown_at: None,
            first_ui_finished: false,
        }
    }

    fn poll_deferred_startup(&mut self) {
        if self.first_ui_finished && !self.bench_startup {
            if let Some(ptrs) = self.pending_wayland_ptrs.take()
                && let Some((rx, guard)) =
                    wayland_dnd::spawn_wayland_dnd_from_ptrs(ptrs, self.ctx.clone())
            {
                self.state.wayland_dnd_rx = Some(rx);
                self.wayland_dnd_guard = Some(guard);
            }
            if !self.updater_started {
                self.updater_started = true;
                icon_atlas::clear_preloaded_icons();
                self.updater = Updater::spawn(&self.ctx);
            }
        }
    }

    fn save_session(&mut self) {
        if let Some(session) = &mut self.session {
            session.save(&self.ctx, &self.state);
        }
    }

    /// Restarts into a new build when the user asked for it or has paused.
    fn poll_update(&mut self) {
        let Some(updater) = &mut self.updater else {
            return;
        };
        let paused = updater.poll(&self.ctx);
        self.state.update_ready = updater.available;
        let requested = std::mem::take(&mut self.state.restart_requested);
        if !(requested || paused && self.state.config.restart_on_update) {
            return;
        }
        self.save_session();
        let state = &mut self.state;
        let theme = state.theme.name().replace(' ', "-");
        let password = state.daemon_password.as_deref();
        if let Some(updater) = &mut self.updater {
            let err = updater.restart(&state.daemon_url, password, &theme);
            log::warn!("could not restart: {err}");
            state.show_toast("Could not restart. The old build keeps running.");
        }
    }
}

impl eframe::App for PaseoApp {
    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        mac_menu::drain(ctx, input);
    }

    /// `eframe` calls only this one while the window is minimised or covered. Notifications are due
    /// then most of all.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The clock of the input stands still while nothing is shown.
        let hidden = self.shown_at == Some(ctx.input(|i| i.time)) && ctx.current_pass_index() == 0;
        if hidden {
            self.state.work_while_hidden(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if !self.first_ui_started {
            self.first_ui_started = true;
            startup_perf::mark("first_ui_start");
        }
        self.shown_at = Some(ui.input(|i| i.time));
        self.poll_deferred_startup();
        if self.ctx.current_pass_index() == 0 {
            let now = self.state.start_instant.elapsed().as_secs_f64();
            let previous = frame.info().cpu_usage;
            let stats = &mut self.state.frame_stats;
            stats.begin_frame(now, perf::cpu_time(), previous);
        }
        ui::render_app(ui, &mut self.state);
        self.poll_update();
        if let Some(session) = &mut self.session
            && !self.state.scrolling.is_active()
        {
            session.tick(&self.ctx, &self.state);
        }
        if !self.first_ui_finished && !self.ctx.will_discard() {
            self.first_ui_finished = true;
            startup_perf::mark("first_ui_end");
            if startup_perf::is_enabled() {
                let bench_startup = self.bench_startup;
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0));
                let cb = if self.uses_wgpu {
                    eframe::egui_wgpu::Callback::new_paint_callback(
                        rect,
                        WgpuDrawProbe { bench_startup },
                    )
                } else {
                    egui::PaintCallback {
                        rect,
                        callback: Arc::new(eframe::egui_glow::CallbackFn::new(
                            move |_info, _painter| {
                                startup_perf::mark("first_gpu_draw_end");
                                if !bench_startup {
                                    startup_perf::report_once();
                                }
                            },
                        )),
                    }
                };
                self.ctx.debug_painter().add(cb);
            }
            if self.bench_startup {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                // Trigger deferred startup (Wayland DnD, updater, process monitor) on frame 1.
                self.ctx.request_repaint();
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.wayland_dnd_guard = None;
        if self.bench_startup {
            startup_perf::mark("first_frame_swapped_exit");
            startup_perf::report_once();
            return;
        }
        self.save_session();
    }
}

struct CliArgs {
    url: Option<String>,
    password: Option<String>,
    theme: Option<ThemeKind>,
    size: Option<[f32; 2]>,
    bench: bool,
    bench_scale: bool,
    bench_startup: bool,
    renderer: Option<eframe::Renderer>,
    test_daemon: bool,
    no_builtin_plugins: bool,
    aot_plugins: bool,
}

fn parse_args() -> CliArgs {
    let mut url = std::env::var("PASEO_DAEMON_URL").ok();
    let mut password = std::env::var("PASEO_DAEMON_PASSWORD").ok();
    let mut theme = None;
    let mut size = None;
    let mut bench = false;
    let mut bench_scale = false;
    let mut bench_startup = false;
    let mut renderer = None;
    let mut test_daemon = false;
    let mut no_builtin_plugins = std::env::var("TPUI_NO_BUILTIN_PLUGINS")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes"));
    let mut aot_plugins = std::env::var("TPUI_AOT_PLUGINS")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes"));

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--url" => {
                if let Some(v) = args.next() {
                    url = Some(v);
                }
            }
            "--password" => {
                password = args.next();
            }
            "--theme" => {
                if let Some(v) = args.next()
                    && let Some(t) = ThemeKind::from_name(&v)
                {
                    theme = Some(t);
                }
            }
            "--size" => {
                if let Some(v) = args.next()
                    && let Some((w, h)) = v.split_once('x')
                    && let (Ok(wf), Ok(hf)) = (w.parse::<f32>(), h.parse::<f32>())
                {
                    size = Some([wf, hf]);
                }
            }
            "--bench" => bench = true,
            "--bench-scale" => bench_scale = true,
            "--bench-startup" | "--bench-startup-json" => bench_startup = true,
            "--renderer" => {
                if let Some(v) = args.next() {
                    renderer = match v.to_ascii_lowercase().as_str() {
                        "glow" | "gl" | "opengl" => Some(eframe::Renderer::Glow),
                        "wgpu" | "vulkan" => Some(eframe::Renderer::Wgpu),
                        _ => None,
                    };
                }
            }
            "--test-daemon" => test_daemon = true,
            "--no-builtin-plugins" | "--disable-builtin-plugins" => no_builtin_plugins = true,
            "--aot-plugins" => aot_plugins = true,
            "--version" => {
                println!("tpui {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            _ => {}
        }
    }

    CliArgs {
        url,
        password,
        theme,
        size,
        bench,
        bench_scale,
        bench_startup,
        renderer,
        test_daemon,
        no_builtin_plugins,
        aot_plugins,
    }
}

/// Smoke-tests the live Paseo daemon WebSocket handshake, agent listing, and provider snapshot.
fn run_daemon_smoke_test(url: String, password: Option<String>) {
    let ctx = egui::Context::default();
    let handle = spawn_daemon_client(url.clone(), password, ctx);
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    let mut connected = None;
    let mut agents_count = None;
    let mut providers_count = None;
    let mut plugins_count = None;
    let mut subs_count = None;
    let mut aliases_count = None;

    while Instant::now() < deadline {
        if let Ok(ev) = handle.event_rx.recv_timeout(std::time::Duration::from_millis(100)) {
            match ev {
                client::DaemonEvent::Connected(info) => {
                    println!(
                        "Connected: host={} version={} serverId={}",
                        info.hostname, info.version, info.server_id
                    );
                    connected = Some(info);
                }
                client::DaemonEvent::AgentsSnapshot(list) => {
                    println!("Agents received: {}", list.len());
                    agents_count = Some(list.len());
                }
                client::DaemonEvent::ProvidersSnapshot(list) => {
                    println!("Providers received: {}", list.len());
                    providers_count = Some(list.len());
                }
                client::DaemonEvent::PluginsListed(list) => {
                    let names: Vec<_> = list
                        .iter()
                        .filter(|p| p.status == "running")
                        .map(|p| p.id.as_str())
                        .collect();
                    println!("Running plugins ({}): {}", names.len(), names.join(", "));
                    plugins_count = Some(list.len());
                }
                client::DaemonEvent::PluginRpcResponse {
                    plugin_id,
                    method,
                    output,
                } => {
                    if plugin_id == "paseo-subscriptions" && method == "subscriptions.state" {
                        let n = output
                            .get("accounts")
                            .and_then(|a| a.as_array())
                            .map_or(0, Vec::len);
                        println!("paseo-subscriptions accounts loaded: {n}");
                        subs_count = Some(n);
                    } else if plugin_id == "paseo-alias" && method == "settings.aliases.read" {
                        let n = output
                            .get("values")
                            .and_then(|v| v.get("aliases"))
                            .and_then(|a| a.as_object())
                            .map_or(0, serde_json::Map::len);
                        println!("paseo-alias aliases loaded: {n}");
                        aliases_count = Some(n);
                    }
                }
                client::DaemonEvent::Disconnected { reason } => {
                    eprintln!("Disconnected: {reason}");
                    std::process::exit(1);
                }
                _ => {}
            }
            if connected.is_some()
                && agents_count.is_some()
                && providers_count.is_some()
                && plugins_count.is_some()
                && subs_count.is_some()
                && aliases_count.is_some()
            {
                println!("Live Paseo daemon + plugins smoke test PASSED.");
                return;
            }
        }
    }
    println!(
        "Smoke test summary: connected={} agents={:?} providers={:?} plugins={:?} subs={:?} aliases={:?}",
        connected.is_some(),
        agents_count,
        providers_count,
        plugins_count,
        subs_count,
        aliases_count
    );
    if connected.is_none() {
        std::process::exit(1);
    }
}

/// Runs a headless UI frame-time microbenchmark (measuring raw CPU throughput before VSync cap).
fn run_headless_bench() {
    let ctx = egui::Context::default();
    egui_extras::install_image_loaders(&ctx);
    fastframe_icons::install::<Icon>(&ctx);
    fastframe_icons::install::<FileIcon>(&ctx);
    let mut fonts = fastframe_fonts::FontSetup::default()
        .primary(fastframe_fonts::Primary::Inter)
        .system_fallbacks(false)
        .definitions();
    let text_rendering = fastframe_text::detect();
    text_rendering.apply_to(&mut fonts);
    ctx.set_fonts(fonts);
    theme::apply_theme(&ctx, ThemeKind::PaseoDark, &text_rendering);

    let mut state = AppState::new(
        "ws://127.0.0.1:6767/ws".into(),
        None,
        ThemeKind::PaseoDark,
        text_rendering,
        None,
        AppConfig::default(),
    );
    // Seed realistic synthetic workspace + conversation for benchmarking
    for i in 0..12 {
        let snap = protocol::AgentSnapshot {
            id: format!("agent-{i}"),
            provider: "claude".into(),
            cwd: format!("/home/user/projects/repo-{}", i % 3),
            model: Some("claude-sonnet-4-5".into()),
            status: if i == 0 { "running".into() } else { "idle".into() },
            title: Some(format!("Refactor native UI pipeline #{i}")),
            updated_at: Some("2026-12-27T02:50:00Z".into()),
            ..Default::default()
        };
        state.agents.insert(
            snap.id.clone(),
            state::AgentEntry::from_snapshot(snap, None),
        );
    }
    state.rebuild_sorted_agents();
    state.select_agent("agent-0".into());
    if let Some(tl) = state.timelines.get_mut("agent-0") {
        tl.loaded = true;
        tl.push_item(
            protocol::TimelineItem::UserMessage {
                text: "Optimize the renderer for sub-millisecond frame times.".into(),
                message_id: None,
                client_message_id: None,
                images: Vec::new(),
            },
            "2026-12-27T02:50:00Z",
            None,
        );
        tl.push_item(
            protocol::TimelineItem::AssistantMessage {
                text: "## Optimization Summary\n\n- Pre-parsed **cached markdown** blocks\n- Lock-free `crossbeam-channel` event queue\n- VSync capped at desktop refresh rate\n\n```rust\nlet fps = 1_000_000.0 / frame_us;\n```"
                    .into(),
                message_id: None,
            },
            "2026-12-27T02:50:05Z",
            None,
        );
    }

    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 820.0),
        )),
        ..Default::default()
    };

    // Warmup
    for _ in 0..50 {
        let mut frame = render_cache::render_frame(&ctx, raw_input.clone(), &mut state);
        frame.textures_delta.clear();
    }

    let iters = 10_000;
    let mut prims_count = 0usize;
    let mut retained_hits = 0usize;
    let start = Instant::now();
    for _ in 0..iters {
        let mut frame = render_cache::render_frame(&ctx, raw_input.clone(), &mut state);
        prims_count = frame.primitives.len();
        retained_hits += usize::from(frame.retained_hit);
        frame.textures_delta.clear();
    }
    let elapsed = start.elapsed();
    let per_frame_us = (elapsed.as_secs_f64() * 1e6) / iters as f64;
    let theoretical_fps = 1_000_000.0 / per_frame_us;
    println!("tpui headless full-frame benchmark (layout + paint + tessellate -> &[ClippedPrimitive]):");
    println!("  default (12 agents, 1 running, markdown+code):");
    println!("    retained path: {per_frame_us:.3} µs/frame ({theoretical_fps:.0} FPS, {prims_count} prims, {retained_hits}/{iters} retained)");
    println!("    hud ema_cpu:   {:.3} µs/frame ({:.0} HUD FPS)", state.frame_stats.ema_cpu_us, state.frame_stats.theoretical_fps());

    // Also measure via ctx.run_ui + ctx.tessellate (eframe immediate-mode integration path)
    let eframe_iters = 1000;
    let mut ui_total = std::time::Duration::ZERO;
    let mut tess_total = std::time::Duration::ZERO;
    let mut shapes_count = 0usize;
    let mut eframe_prims = 0usize;
    for _ in 0..eframe_iters {
        let t0 = Instant::now();
        let mut out = ctx.run_ui(raw_input.clone(), |ui| ui::render_app(ui, &mut state));
        let t1 = Instant::now();
        let shapes = std::mem::take(&mut out.shapes);
        shapes_count = shapes.len();
        let prims = ctx.tessellate(shapes, out.pixels_per_point);
        eframe_prims = prims.len();
        let t2 = Instant::now();
        out.textures_delta.clear();
        ui_total += t1 - t0;
        tess_total += t2 - t1;
    }
    let ui_us = (ui_total.as_secs_f64() * 1e6) / eframe_iters as f64;
    let tess_us = (tess_total.as_secs_f64() * 1e6) / eframe_iters as f64;
    println!("    eframe path:   {:.2} µs/frame ({:.0} FPS; run_ui={ui_us:.2} µs [{shapes_count} shapes], tess={tess_us:.2} µs [{eframe_prims} prims], app_ema={:.2} µs)",
        ui_us + tess_us, 1e6 / (ui_us + tess_us), state.frame_stats.ema_cpu_us);

    // Measure empty egui frame floor on the same Context
    let empty_start = Instant::now();
    for _ in 0..eframe_iters {
        let mut out = ctx.run_ui(raw_input.clone(), |_ui| {});
        let shapes = std::mem::take(&mut out.shapes);
        let _ = ctx.tessellate(shapes, out.pixels_per_point);
        out.textures_delta.clear();
    }
    let empty_us = (empty_start.elapsed().as_secs_f64() * 1e6) / eframe_iters as f64;
    println!("    egui empty floor: {empty_us:.2} µs/frame");

    // Heavy realistic workload: 120 agents + 80 timeline rows (markdown, code, tool calls)
    let mut heavy = AppState::new(
        "ws://127.0.0.1:6767/ws".into(),
        None,
        ThemeKind::PaseoDark,
        text_rendering,
        None,
        AppConfig::default(),
    );
    for i in 0..120 {
        let snap = protocol::AgentSnapshot {
            id: format!("agent-{i}"),
            provider: match i % 4 {
                0 => "claude",
                1 => "codex",
                2 => "antigravity",
                _ => "opencode",
            }
            .into(),
            cwd: format!("/home/user/projects/repo-{}", i % 12),
            model: Some("claude-sonnet-4-5".into()),
            status: if i < 3 { "running".into() } else { "idle".into() },
            title: Some(format!("Implement subsystem optimization pass #{i}")),
            updated_at: Some("2026-12-27T02:50:00Z".into()),
            ..Default::default()
        };
        heavy.agents.insert(
            snap.id.clone(),
            state::AgentEntry::from_snapshot(snap, None),
        );
    }
    heavy.rebuild_sorted_agents();
    heavy.select_agent("agent-0".into());
    if let Some(tl) = heavy.timelines.get_mut("agent-0") {
        tl.loaded = true;
        for turn in 0..20 {
            tl.push_item(
                protocol::TimelineItem::UserMessage {
                    text: format!("Turn {turn}: investigate performance bottlenecks across sidebar, timeline, and tessellation."),
                    message_id: None,
                    client_message_id: None,
                    images: Vec::new(),
                },
                "2026-12-27T02:50:00Z",
                None,
            );
            for call in 0..3 {
                tl.push_item(
                    protocol::TimelineItem::ToolCall {
                        name: if call == 0 { "Bash".into() } else { "Edit".into() },
                        call_id: format!("call-{turn}-{call}"),
                        status: "completed".into(),
                        mcp: None,
                        detail: Some(protocol::ToolCallDetail {
                            kind: if call == 0 { "shell".into() } else { "edit".into() },
                            command: (call == 0).then(|| "cargo test --release".into()),
                            file_path: (call != 0).then(|| format!("/home/user/projects/repo-0/src/mod_{call}.rs")),
                            unified_diff: (call != 0).then(|| "@@ -1,2 +1,3 @@\n-let old = 1;\n+let new = 2;\n+let fast = true;\n".into()),
                            ..Default::default()
                        }),
                        error: None,
                        metadata: None,
                    },
                    "2026-12-27T02:50:02Z",
                    None,
                );
            }
            tl.push_item(
                protocol::TimelineItem::AssistantMessage {
                    text: format!("### Turn {turn} Findings\n\n- Cached **galley** layouts and `TextureId` lookups\n- Reduced per-frame allocations in sidebar and timeline\n\n```rust\npub fn fast_path(n: usize) -> usize {{ n * 2 }}\n```"),
                    message_id: None,
                },
                "2026-12-27T02:50:05Z",
                None,
            );
        }
    }
    for _ in 0..20 {
        let mut frame = render_cache::render_frame(&ctx, raw_input.clone(), &mut heavy);
        frame.textures_delta.clear();
    }
    let heavy_ret_iters = 10_000;
    let mut h_ret_hits = 0usize;
    let mut h_prims = 0usize;
    let h_ret_start = Instant::now();
    for _ in 0..heavy_ret_iters {
        let mut frame = render_cache::render_frame(&ctx, raw_input.clone(), &mut heavy);
        h_prims = frame.primitives.len();
        h_ret_hits += usize::from(frame.retained_hit);
        frame.textures_delta.clear();
    }
    let h_ret_us = (h_ret_start.elapsed().as_secs_f64() * 1e6) / heavy_ret_iters as f64;
    let heavy_iters = 500;
    let mut h_ui = std::time::Duration::ZERO;
    let mut h_tess = std::time::Duration::ZERO;
    for _ in 0..heavy_iters {
        let t0 = Instant::now();
        let mut out = ctx.run_ui(raw_input.clone(), |ui| ui::render_app(ui, &mut heavy));
        let t1 = Instant::now();
        let shapes = std::mem::take(&mut out.shapes);
        let _ = ctx.tessellate(shapes, out.pixels_per_point);
        let t2 = Instant::now();
        out.textures_delta.clear();
        h_ui += t1 - t0;
        h_tess += t2 - t1;
    }
    let h_ui_us = (h_ui.as_secs_f64() * 1e6) / heavy_iters as f64;
    let h_tess_us = (h_tess.as_secs_f64() * 1e6) / heavy_iters as f64;
    println!("  heavy workload (120 agents, 100 timeline rows):");
    println!("    retained path: {h_ret_us:.3} µs/frame ({:.0} FPS, {h_prims} prims, {h_ret_hits}/{heavy_ret_iters} retained)", 1e6 / h_ret_us);
    println!("    eframe path:   {:.2} µs/frame ({:.0} FPS; run_ui={h_ui_us:.2} µs, tess={h_tess_us:.2} µs)", h_ui_us + h_tess_us, 1e6 / (h_ui_us + h_tess_us));

    // Heavy Kanban board workload (120 agents across 4 lanes + details sidebar)
    heavy.open_view(state::ActiveView::BetterPaseoTasks);
    for _ in 0..20 {
        let mut frame = render_cache::render_frame(&ctx, raw_input.clone(), &mut heavy);
        frame.textures_delta.clear();
    }
    let mut k_ret_hits = 0usize;
    let mut k_prims = 0usize;
    let k_ret_start = Instant::now();
    for _ in 0..heavy_ret_iters {
        let mut frame = render_cache::render_frame(&ctx, raw_input.clone(), &mut heavy);
        k_prims = frame.primitives.len();
        k_ret_hits += usize::from(frame.retained_hit);
        frame.textures_delta.clear();
    }
    let k_ret_us = (k_ret_start.elapsed().as_secs_f64() * 1e6) / heavy_ret_iters as f64;
    let mut k_ui = std::time::Duration::ZERO;
    let mut k_tess = std::time::Duration::ZERO;
    for _ in 0..heavy_iters {
        let t0 = Instant::now();
        let mut out = ctx.run_ui(raw_input.clone(), |ui| ui::render_app(ui, &mut heavy));
        let t1 = Instant::now();
        let shapes = std::mem::take(&mut out.shapes);
        let _ = ctx.tessellate(shapes, out.pixels_per_point);
        let t2 = Instant::now();
        out.textures_delta.clear();
        k_ui += t1 - t0;
        k_tess += t2 - t1;
    }
    let k_ui_us = (k_ui.as_secs_f64() * 1e6) / heavy_iters as f64;
    let k_tess_us = (k_tess.as_secs_f64() * 1e6) / heavy_iters as f64;
    println!("  heavy Kanban board (120 agents, 4 lanes + details):");
    println!("    retained path: {k_ret_us:.3} µs/frame ({:.0} FPS, {k_prims} prims, {k_ret_hits}/{heavy_ret_iters} retained)", 1e6 / k_ret_us);
    println!("    eframe path:   {:.2} µs/frame ({:.0} FPS; run_ui={k_ui_us:.2} µs, tess={k_tess_us:.2} µs)", k_ui_us + k_tess_us, 1e6 / (k_ui_us + k_tess_us));

    // Interactive/dirty frames (pointer moves every frame)
    heavy.open_view(state::ActiveView::Conversation);
    let mut i_ui = std::time::Duration::ZERO;
    let mut i_tess = std::time::Duration::ZERO;
    for step in 0..heavy_iters {
        let mut inp = raw_input.clone();
        inp.events.push(egui::Event::PointerMoved(egui::pos2(
            400.0 + (step % 200) as f32,
            300.0,
        )));
        let t0 = Instant::now();
        let mut out = ctx.run_ui(inp, |ui| ui::render_app(ui, &mut heavy));
        let t1 = Instant::now();
        let shapes = std::mem::take(&mut out.shapes);
        let _ = ctx.tessellate(shapes, out.pixels_per_point);
        let t2 = Instant::now();
        out.textures_delta.clear();
        i_ui += t1 - t0;
        i_tess += t2 - t1;
    }
    let i_ui_us = (i_ui.as_secs_f64() * 1e6) / heavy_iters as f64;
    let i_tess_us = (i_tess.as_secs_f64() * 1e6) / heavy_iters as f64;
    println!("  interactive heavy timeline (pointer moves every frame):");
    println!("    cache-bypassed: {:.2} µs/frame ({:.0} FPS; run_ui={i_ui_us:.2} µs, tess={i_tess_us:.2} µs)", i_ui_us + i_tess_us, 1e6 / (i_ui_us + i_tess_us));

    // Frames in which everything moves, against the same frames without motion
    for (what, animate) in [("still", false), ("moving", true)] {
        heavy.config.animate_interface = animate;
        let mut time = 5.0;
        let mut run = |heavy: &mut AppState| {
            time += 1.0 / 240.0;
            let input = egui::RawInput { time: Some(time), ..raw_input.clone() };
            let start = Instant::now();
            let mut out = ctx.run_ui(input, |ui| ui::render_app(ui, heavy));
            let _ = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
            out.textures_delta.clear();
            (start.elapsed(), motion::is_moving())
        };
        let mut slide = (std::time::Duration::ZERO, 0);
        let mut curtain = (std::time::Duration::ZERO, 0);
        for round in 0..20 {
            heavy.show_left_sidebar = round % 2 == 1;
            for _ in 0..24 {
                let (took, moves) = run(&mut heavy);
                assert!(animate || !moves);
                slide = (slide.0 + took, slide.1 + 1);
            }
        }
        for round in 0..20 {
            let theme = if round % 2 == 0 { ThemeKind::Midnight } else { ThemeKind::PaseoDark };
            heavy.preview_theme(&ctx, theme);
            for _ in 0..24 {
                curtain = (curtain.0 + run(&mut heavy).0, curtain.1 + 1);
            }
            for _ in 0..80 {
                run(&mut heavy);
            }
        }
        let each = |(total, frames): (std::time::Duration, u32)| (total / frames).as_secs_f64() * 1e6;
        println!("    {what}: panel slide {:.2} µs/frame, theme change {:.2} µs/frame", each(slide), each(curtain));
    }
    heavy.restore_theme_preview(&ctx);
    heavy.config.animate_interface = true;

    // Settled interactive pointer movement across timeline canvas (non-hover transitions)
    for w in 0..25 {
        let mut inp = raw_input.clone();
        inp.time = Some(10.0 + w as f64 * 0.1);
        inp.events.push(egui::Event::PointerMoved(egui::pos2(400.0, 300.0)));
        let mut frame = render_cache::render_frame(&ctx, inp, &mut heavy);
        frame.textures_delta.clear();
    }
    let mut i_ret_hits = 0usize;
    let i_ret_start = Instant::now();
    for step in 0..heavy_ret_iters {
        let mut inp = raw_input.clone();
        inp.time = Some(12.5 + step as f64 * 0.0001);
        inp.events.push(egui::Event::PointerMoved(egui::pos2(
            400.0 + (step % 200) as f32,
            300.0,
        )));
        let mut frame = render_cache::render_frame(&ctx, inp, &mut heavy);
        i_ret_hits += usize::from(frame.retained_hit);
        frame.textures_delta.clear();
    }
    let i_ret_us = (i_ret_start.elapsed().as_secs_f64() * 1e6) / heavy_ret_iters as f64;
    println!("    retained move:  {i_ret_us:.3} µs/frame ({:.0} FPS, {i_ret_hits}/{heavy_ret_iters} retained)", 1e6 / i_ret_us);
}

/// Machine-readable JSON benchmark for 12-decade scaling sweeps and latency percentiles.
fn run_scale_bench() {
    let ctx = egui::Context::default();
    egui_extras::install_image_loaders(&ctx);
    fastframe_icons::install::<Icon>(&ctx);
    fastframe_icons::install::<FileIcon>(&ctx);
    let mut fonts = fastframe_fonts::FontSetup::default()
        .primary(fastframe_fonts::Primary::Inter)
        .system_fallbacks(false)
        .definitions();
    let text_rendering = fastframe_text::detect();
    text_rendering.apply_to(&mut fonts);
    ctx.set_fonts(fonts);
    theme::apply_theme(&ctx, ThemeKind::PaseoDark, &text_rendering);

    // 1. Workspace index + rebuild_sorted_workspaces + SidebarTree::ensure_fresh sweep
    let mut ws_sweep = Vec::new();
    for &n in &[1usize, 10, 100, 1_000, 10_000] {
        let mut st = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            text_rendering,
            None,
            AppConfig::default(),
        );
        for i in 0..n {
            let ws_id = format!("wks_{i}");
            st.workspaces.insert(
                ws_id.clone(),
                protocol::WorkspaceDescriptor {
                    id: ws_id.clone(),
                    name: format!("ws-{i}"),
                    project_id: Some(format!("proj-{}", i % 16)),
                    project_display_name: Some(format!("Project {}", i % 16)),
                    project_root_path: Some(format!("/home/user/projects/repo-{}", i % 16)),
                    workspace_directory: Some(format!("/home/user/projects/repo-{}/ws-{i}", i % 16)),
                    updated_at: Some("2026-12-27T02:50:00Z".into()),
                    ..Default::default()
                },
            );
            let snap = protocol::AgentSnapshot {
                id: format!("ag-{i}"),
                provider: "claude".into(),
                cwd: format!("/home/user/projects/repo-{}/ws-{i}", i % 16),
                workspace_id: Some(ws_id),
                status: if i % 10 == 0 { "running".into() } else { "idle".into() },
                title: Some(format!("Task #{i}")),
                updated_at: Some("2026-12-27T02:50:00Z".into()),
                ..Default::default()
            };
            st.agents
                .insert(snap.id.clone(), state::AgentEntry::from_snapshot(snap, None));
        }
        let runs = if n <= 100 { 20 } else if n <= 1_000 { 7 } else { 3 };
        let mut samples = Vec::with_capacity(runs);
        for _ in 0..runs {
            let t0 = Instant::now();
            st.rebuild_sorted_agents();
            st.rebuild_sorted_workspaces();
            let mut tree = std::mem::take(&mut st.sidebar_tree);
            tree.mark_dirty();
            tree.ensure_fresh(&st, true);
            st.sidebar_tree = tree;
            // Also exercise O(1) per-workspace status & updated_secs lookups across all W workspaces
            let mut sink = 0i64;
            for ws_id in &st.sorted_workspace_ids {
                sink = sink.wrapping_add(st.workspace_status(ws_id) as i64);
                sink = sink.wrapping_add(st.workspace_updated_secs(ws_id).unwrap_or(0));
            }
            std::hint::black_box(sink);
            samples.push(t0.elapsed().as_secs_f64() * 1e6);
        }
        samples.sort_by(f64::total_cmp);
        ws_sweep.push(serde_json::json!({
            "n": n,
            "samples": runs,
            "p50_us": samples[samples.len() / 2],
            "min_us": samples[0],
            "max_us": samples[samples.len() - 1],
        }));
    }

    // 2. Streaming markdown block-cache preservation sweep (stream N bytes in 64-byte chunks)
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 820.0),
        )),
        ..Default::default()
    };
    let mut md_sweep = Vec::new();
    let sample_block = "## Section\n\nParagraph with **bold** and `inline_code` tokens.\n\n```rust\nfn sum(xs: &[u64]) -> u64 { xs.iter().sum() }\n```\n\n";
    let palette = theme::Palette::for_theme(ThemeKind::PaseoDark);
    let md_style = markdown::MdStyle {
        font_size: 15.0,
        code_font_size: 12.0,
        muted: false,
    };
    for &n in &[10usize, 100, 1_000, 10_000] {
        let mut doc = String::with_capacity(n + sample_block.len());
        while doc.len() < n {
            doc.push_str(sample_block);
        }
        doc.truncate(n);
        let t0 = Instant::now();
        let mut md = markdown::CachedMarkdown::default();
        let chunk_sz = (n / 16).max(16);
        let mut offset = 0;
        while offset < doc.len() {
            let end = (offset + chunk_sz).min(doc.len());
            md.append(&doc[offset..end]);
            offset = end;
            let mut out = ctx.run_ui(raw_input.clone(), |ui| {
                ui::widgets::begin_frame(ui.ctx());
                egui::CentralPanel::default().show(ui, |ui| {
                    md.render(ui, &palette, md_style, None);
                });
            });
            out.textures_delta.clear();
        }
        let elapsed_us = t0.elapsed().as_secs_f64() * 1e6;
        md_sweep.push(serde_json::json!({
            "n": n,
            "samples": 1,
            "p50_us": elapsed_us,
        }));
    }

    // 3. Galley cache lookup sweep (FxHash + per-frame metrics)
    let mut galley_sweep = Vec::new();
    // Warm up 64 distinct labels
    let labels: Vec<String> = (0..64).map(|i| format!("Workspace label #{i:02}")).collect();
    let mut out = ctx.run_ui(raw_input.clone(), |ui| {
        ui::widgets::begin_frame(ui.ctx());
        let p = ui.painter();
        let font = theme::ui_font(fastframe_fonts::Weight::Regular, 13.0);
        for l in &labels {
            let _ = ui::widgets::cached_no_wrap_galley(p, l, font.clone(), palette.foreground);
        }
    });
    out.textures_delta.clear();

    for &n in &[1usize, 10, 100, 1_000, 10_000, 100_000, 1_000_000] {
        let mut elapsed_us = 0.0;
        let mut out = ctx.run_ui(raw_input.clone(), |ui| {
            ui::widgets::begin_frame(ui.ctx());
            let p = ui.painter();
            let font = theme::ui_font(fastframe_fonts::Weight::Regular, 13.0);
            let t0 = Instant::now();
            let mut width_acc = 0.0f32;
            for i in 0..n {
                let g = ui::widgets::cached_no_wrap_galley(
                    p,
                    &labels[i & 63],
                    font.clone(),
                    palette.foreground,
                );
                width_acc += g.size().x;
            }
            std::hint::black_box(width_acc);
            elapsed_us = t0.elapsed().as_secs_f64() * 1e6;
        });
        out.textures_delta.clear();
        galley_sweep.push(serde_json::json!({
            "n": n,
            "samples": 1,
            "p50_us": elapsed_us,
        }));
    }

    let report = serde_json::json!({
        "workspace_index_rebuild": ws_sweep,
        "streaming_markdown": md_sweep,
        "galley_cache_lookup": galley_sweep,
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}

fn main() -> eframe::Result {
    startup_perf::init_at_main();
    env_logger::init();
    perf::boost_ui_thread_priority();
    startup_perf::mark("after_env_logger");
    let mut config = AppConfig::load_fast();
    let args = parse_args();
    startup_perf::mark("after_config_and_args");
    if args.no_builtin_plugins {
        config.builtin_plugin_uis.enabled = false;
    }
    if args.aot_plugins {
        config.experimental_aot_plugins = true;
    }
    let url = args.url.unwrap_or_else(|| config.daemon_url.clone());
    let theme = args.theme.unwrap_or(config.theme);

    if args.bench {
        run_headless_bench();
        return Ok(());
    }
    if args.bench_scale {
        run_scale_bench();
        return Ok(());
    }
    if args.test_daemon {
        run_daemon_smoke_test(url, args.password);
        return Ok(());
    }

    // Start slow font/text/TZ/host discovery and startup icon pre-rasterization in parallel
    // with window + GPU creation.
    let preload = StartupPreload::spawn(url.clone(), config.ui_font_size);

    let session = session::state_dir().map(|dir| {
        let session = Session::load(&dir);
        (dir, session)
    });
    startup_perf::mark("after_session_load");
    let window = session.as_ref().map(|(_, s)| s.window).unwrap_or_default();
    let inner = args.size.or(window.size).unwrap_or([1280.0, 820.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("tpui")
        .with_title("Paseo")
        .with_inner_size(inner)
        .with_min_inner_size([640.0, 440.0])
        .with_maximized(args.size.is_none() && window.maximized)
        .with_fullscreen(args.size.is_none() && window.fullscreen)
        // A restart does not take the keyboard from another window.
        .with_active(update::takeover().is_none() || window.focused);
    // Wayland ignores client-supplied window icons (`winit` uses `.desktop` `app_id`).
    let is_wayland = cfg!(target_os = "linux")
        && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    if !is_wayland {
        viewport = viewport.with_icon(Arc::new(icon_data::app_icon()));
    }
    startup_perf::mark("after_app_icon");

    // Default wgpu setup probes both PRIMARY (Vulkan/Metal/DX12) and GL, dlopening EGL/Mesa
    // unnecessarily. Prefer PRIMARY directly unless `WGPU_BACKEND` overrides it.
    let mut wgpu_setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    wgpu_setup.instance_descriptor.backends =
        eframe::wgpu::Backends::from_env().unwrap_or(eframe::wgpu::Backends::PRIMARY);
    let wgpu_options = eframe::egui_wgpu::WgpuConfiguration {
        wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(wgpu_setup),
        ..Default::default()
    };

    let options = eframe::NativeOptions {
        renderer: args.renderer.unwrap_or_default(),
        wgpu_options,
        viewport,
        clipboard_shortcuts: false,
        ..Default::default()
    };

    let bench_startup = args.bench_startup;
    eframe::run_native(
        "Paseo",
        options,
        Box::new(move |cc| {
            Ok(Box::new(PaseoApp::new(
                cc,
                url,
                args.password,
                theme,
                config,
                session,
                preload,
                bench_startup,
            )))
        }),
    )
}
