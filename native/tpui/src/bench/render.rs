//! Offscreen whole frames. Keep the render pass timestamps separate from CPU time through submit.

use super::{ALLOCS, ActiveView, App, Relaxed, alone, counters, file, history, json};
use crate::frame_stats::percentiles;
use crate::state::ExplorerTab;
use eframe::{egui_wgpu, wgpu};
use egui::epaint::Primitive;
use std::sync::Arc;
use std::time::Instant;

const SIZE: [u32; 2] = [1280, 820];

pub(super) fn scene(name: &str) -> App {
    if matches!(name, "GroupedTabs" | "OpenTabs") {
        let mut app = App::with_tabs(if name == "GroupedTabs" { 2_000 } else { 500 });
        if name == "OpenTabs" {
            app.state.tab_groups.groups.clear();
        }
        app.state.config.show_cpu_use = false;
        app.state.config.show_fps_hud = false;
        return app;
    }
    let mut app = App::new();
    if matches!(name, "GraphOrbit" | "GraphNear") {
        app.add_workspaces(320);
        super::populate_graph(&mut app.state, 320);
        app.state.config.show_cpu_use = false;
        app.state.config.show_fps_hud = false;
        return app;
    }
    app.add_workspaces(if name == "LargeBoard" { 10_000 } else { 40 });
    let state = &mut app.state;
    state.config.show_cpu_use = false;
    state.config.show_fps_hud = false;
    state.show_left_sidebar = true;
    state.show_right_explorer = false;
    if matches!(name, "Home" | "Sidebar") {
        return app;
    }
    state.select_agent("ag-0".into());
    state.timelines.insert("ag-0".into(), history(203));
    match name {
        "Conversation" => {}
        "LongChat" | "LongFind" => {
            state.timelines.insert("ag-0".into(), history(10_000));
            if name == "LongFind" {
                state.find.open();
                state.find.query = "turn".into();
            }
        }
        "StreamTable" => {
            let mut timeline = history(1);
            let text = format!("| a | b | c |\n|---|---|---|\n{}", super::TABLE.repeat(200));
            timeline.push_item(super::item(json!({
                "type": "assistant_message", "messageId": "live", "text": text,
            })), super::STAMP, Some(1));
            state.timelines.insert("ag-0".into(), timeline);
        }
        "LargeBoard" => state.open_view(ActiveView::BetterPaseoTasks),
        "ToolOutput" => {
            state.timelines.insert("ag-0".into(), super::tool_history(4 << 20));
            state.find.open();
        }
        "DenseFind" => {
            let mut timeline = history(1);
            let reply = super::item(json!({
                "type": "assistant_message", "text": "test ".repeat(2_000),
            }));
            timeline.push_item(reply, super::STAMP, Some(1));
            state.timelines.insert("ag-0".into(), timeline);
            state.find.open();
            state.find.query = "t".into();
        }
        "VistaAero" | "LiquidGlass" => {
            state.theme = crate::theme::ThemeKind::from_name(name).unwrap();
            state.config.theme = state.theme;
            state.sync_theme(&app.ctx);
        }
        "Split" => {
            state.timelines.insert("ag-1".into(), history(203));
            state.split_active(crate::tabs_layout::SplitAxis::Horizontal, Some("ag-1".into()));
        }
        "Spydr.Loaded" => {
            state.open_view(ActiveView::Spydr);
            assert_eq!(state.active_view, ActiveView::Spydr);
            state.spydr.populate_bench(&state.daemon_url);
            state.graph.view.prepare_bench_texture(&app.ctx);
        }
        "Vibe" => state.vibe.active = true,
        "Diff" => {
            state.show_right_explorer = true;
            state.explorer.active_tab = ExplorerTab::Changes;
            state.explorer.diff_loaded = true;
            let lines: Vec<_> = (0..200)
                .map(|i| {
                    json!({
                        "type": "add", "content": format!("let value = {i};")
                    })
                })
                .collect();
            state.explorer.diff_files = vec![
                serde_json::from_value(json!({
                    "path": "src/alpha.rs", "additions": lines.len(), "deletions": 0,
                    "hunks": [{"oldStart": 1, "newStart": 1, "header": "@@ -1,0 +1,200 @@", "lines": lines}]
                }))
                .unwrap(),
            ];
            state.explorer.diff_version = 1;
            crate::diff_cache::with_explorer_state(crate::ui::explorer::view_id(), |view| {
                view.selected_diff_file = Some("src/alpha.rs".into());
            });
        }
        _ => {
            if let Some(tab) = name.strip_prefix("Explorer.") {
                state.show_right_explorer = true;
                state.explorer.active_tab = serde_json::from_value(json!(tab)).unwrap();
                state.explorer.files = (0..200).map(|i| file(&format!("file{i}.rs"))).collect();
            } else {
                let view: ActiveView = serde_json::from_value(json!(name)).unwrap();
                state.open_view(view);
                assert_eq!(state.active_view, view, "disabled view");
            }
        }
    }
    app
}

pub fn run() {
    let frames = std::env::var("TPUI_FRAMES").map_or(120, |n| n.parse::<usize>().expect("frame count"));
    assert!(frames > 0);
    let only = std::env::var("TPUI_SCENES").unwrap_or_default();
    let scenes = [
        "Home",
        "Sidebar",
        "Conversation",
        "LongChat",
        "LongFind",
        "GroupedTabs",
        "OpenTabs",
        "StreamTable",
        "ToolOutput",
        "DenseFind",
        "LargeBoard",
        "Split",
        "Explorer.Files",
        "Explorer.Changes",
        "Explorer.Board",
        "Explorer.Tasks",
        "Explorer.Subagents",
        "Explorer.Processes",
        "Explorer.Memory",
        "Explorer.Disk",
        "Explorer.Cua",
        "Explorer.Sortie",
        "Diff",
        "Terminal",
        "Browser",
        "Settings",
        "Processes",
        "Statistics",
        "AgentGraph",
        "GraphOrbit",
        "GraphNear",
        "Arena",
        "Spydr",
        "Spydr.Loaded",
        "Schedules",
        "Vibe",
        "BetterPaseoTasks",
        "NewWorkspace",
        "Skills",
        "VistaAero",
        "LiquidGlass",
        "Map",
        "Sweep",
        "ImportSessions",
        "BugReports",
        "Aliases",
        "Subscriptions",
        "Yolo",
    ];
    super::load_grammar();
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::PRIMARY;
    let instance = wgpu::Instance::new(descriptor);
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let adapter = runtime
        .block_on(instance.request_adapter(&Default::default()))
        .expect("adapter");
    let info = adapter.get_info();
    eprintln!("{} {:?} {}", info.name, info.device_type, info.driver_info);
    let descriptor = wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..Default::default()
    };
    let (device, queue) = runtime
        .block_on(adapter.request_device(&descriptor))
        .expect("timestamp queries");
    let target_format = wgpu::TextureFormat::Rgba8Unorm;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count: 2,
    });
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage,
            mapped_at_creation: false,
        })
    };
    use wgpu::BufferUsages as Usage;
    let resolve = buffer(Usage::QUERY_RESOLVE | Usage::COPY_SRC);
    let read = buffer(Usage::MAP_READ | Usage::COPY_DST);
    let shapes = std::env::var_os("TPUI_BENCH_SHAPES").is_some();
    let mut ran = false;
    for name in scenes {
        if !only.is_empty() && !only.split(',').any(|s| s == name) {
            continue;
        }
        ran = true;
        alone(|| {
            let mut renderer = egui_wgpu::Renderer::new(&device, target_format, Default::default());
            if info.device_type == wgpu::DeviceType::Cpu {
                renderer.set_software_rasterizer(true);
            }
            let render = egui_wgpu::RenderState {
                adapter: adapter.clone(),
                available_adapters: Vec::new(),
                instance: instance.clone(),
                device: device.clone(),
                queue: queue.clone(),
                target_format,
                renderer: Arc::new(egui::mutex::RwLock::new(renderer)),
            };
            if !shapes {
                crate::pane::use_gpu(Some(render.clone()));
            }
            let mut app = scene(name);
            if !shapes {
                crate::ui::vibe::set_target_format(&app.ctx, target_format);
                crate::ui::glass::set_target_format(&app.ctx, target_format);
            }
            let counters = counters::Counters::open();
            let mut samples = Vec::with_capacity(frames);
            let warm = if matches!(name, "GraphOrbit" | "GraphNear") { 360 } else { 40 };
            let mut loading = matches!(name, "GraphOrbit" | "GraphNear");
            let mut i = 0;
            let began = Instant::now();
            while i < warm + frames {
                let x = if name == "Sidebar" { 120.0 } else { 576.0 };
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(SIZE[0] as f32, SIZE[1] as f32),
                    )),
                    time: Some(1.0 + i as f64 * 0.016),
                    events: vec![egui::Event::PointerMoved(egui::pos2(x, 110.0 + (i % 120) as f32 * 4.0))],
                    ..Default::default()
                };
                if name == "GraphNear" && i == 240 {
                    input.events = vec![
                        egui::Event::PointerMoved(egui::pos2(700.0, 400.0)),
                        egui::Event::Zoom(1.9),
                    ];
                }
                if i == warm {
                    crate::pane::take_counts();
                }
                let allocs = ALLOCS.load(Relaxed);
                if let Some(c) = &counters {
                    c.start();
                }
                let start = Instant::now();
                if matches!(name, "GroupedTabs" | "OpenTabs") {
                    app.state.changes.pane(crate::pane::Pane::Tabs);
                }
                if name == "StreamTable" {
                    let timeline = app.state().timelines.get_mut("ag-0").unwrap();
                    timeline.push_item(super::item(json!({
                        "type": "assistant_message", "messageId": "live", "text": super::TABLE,
                    })), super::STAMP, None);
                }
                let mut out = app.ctx.run_ui(input, |ui| crate::ui::render_app(ui, &mut app.state));
                let layout = start.elapsed();
                let count = out.shapes.len();
                let jobs = app.ctx.tessellate(out.shapes, out.pixels_per_point);
                let tessellated = start.elapsed();
                let screen = egui_wgpu::ScreenDescriptor {
                    size_in_pixels: SIZE,
                    pixels_per_point: out.pixels_per_point,
                };
                let mut renderer = render.renderer.write();
                for (id, deltas) in &out.textures_delta.set {
                    for delta in deltas {
                        renderer.update_texture(&device, &queue, *id, delta);
                    }
                }
                let mut encoder = device.create_command_encoder(&Default::default());
                let extra = renderer.update_buffers(&device, &queue, &mut encoder, &jobs, &screen);
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                            query_set: &query_set,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: Some(1),
                        }),
                        ..Default::default()
                    })
                    .forget_lifetime();
                renderer.render(&mut pass, &jobs, &screen);
                drop(pass);
                encoder.resolve_query_set(&query_set, 0..2, &resolve, 0);
                encoder.copy_buffer_to_buffer(&resolve, 0, &read, 0, 16);
                queue.submit(extra.into_iter().chain([encoder.finish()]));
                let cpu = start.elapsed();
                let events = counters.as_ref().map(counters::Counters::stop);
                let allocations = ALLOCS.load(Relaxed) - allocs;
                for id in &out.textures_delta.free {
                    renderer.free_texture(id);
                }
                out.textures_delta.clear();
                drop(renderer);
                read.slice(..)
                    .map_async(wgpu::MapMode::Read, |done| done.expect("timestamps"));
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let bytes = read.slice(..).get_mapped_range().unwrap();
                let ticks: &[u64] = bytemuck::cast_slice(&bytes);
                let pass_us = (ticks[1] - ticks[0]) as f32 * queue.get_timestamp_period() / 1000.0;
                drop(bytes);
                read.unmap();
                if loading {
                    if !app.state.graph.view.is_ready() {
                        assert!(began.elapsed().as_secs() < 60, "graph textures failed to load");
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    app.state.graph.galaxy.measure_activity(1_796_200_000);
                    loading = false;
                }
                if i >= warm {
                    let upload: usize = jobs
                        .iter()
                        .map(|job| match &job.primitive {
                            Primitive::Mesh(m) => {
                                std::mem::size_of_val(&m.vertices[..]) + std::mem::size_of_val(&m.indices[..])
                            }
                            _ => 0,
                        })
                        .sum();
                    samples.push([
                        cpu.as_secs_f32() * 1e6,
                        layout.as_secs_f32() * 1e6,
                        (tessellated - layout).as_secs_f32() * 1e6,
                        pass_us,
                        count as f32,
                        jobs.len() as f32,
                        upload as f32,
                        allocations as f32,
                        events.map_or(0, |e| e[0]) as f32,
                        events.map_or(0, |e| e[1]) as f32,
                    ]);
                }
                i += 1;
            }
            if name == "Spydr.Loaded" {
                assert_eq!((app.state.spydr.tasks().len(), app.state.spydr.all_calls().len()), (341, 256));
            }
            let of = |i: usize| percentiles(samples.iter().map(|s| s[i]));
            println!(
                "{}",
                json!({
                    "scene": name, "view": format!("{:?}", app.state.active_view), "frames": frames,
                    "cpu_us": of(0), "layout_us": of(1), "tess_us": of(2), "pass_us": of(3),
                    "shapes": of(4), "jobs": of(5), "mesh_bytes": of(6), "allocs": of(7),
                    "instructions": counters.as_ref().map(|_| of(8)), "cycles": counters.as_ref().map(|_| of(9)),
                    "why": crate::pane::take_counts(),
                })
            );
        });
    }
    assert!(ran, "no matching TPUI_SCENES");
}
