//! A small window that shows what the choices of the setup wizard do, while they are made.

use crate::config::{AlertMode, AppConfig, DensityPreset};
use crate::icons::Icon;
use crate::protocol::AgentStatus;
use crate::theme::{GlassKind, Palette, ThemeKind, ui_font, ui_mono, ui_row};
use crate::ui::widgets::{paint_icon_at, paint_spinner, paint_status_indicator, paint_win2k_icon, truncated_galley};
use crate::ui::{composer_light, glass, home};
use crate::win2k::{self, Edge, Win2kIcon};
use crate::winxp;
use crate::{flow, motion};
use egui::emath::GuiRounding as _;
use egui::{Align2, Color32, CornerRadius, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;

/// The size of the preview against the window.
const SCALE: f32 = 0.76;
const TEXT: f32 = 10.5;
const RADIUS: u8 = 10;
/// The height of the part that shows, without the scale of the interface font: beside the options, and
/// above them where it takes room from them.
pub(super) const HEIGHT: f32 = 316.0;
pub(super) const HEIGHT_ABOVE: f32 = 260.0;

/// Standout capabilities highlighted in the onboarding feature showcase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Feature {
    #[default]
    Themes,
    SplitPanes,
    Orchestration,
    ComputerUse,
    VoiceVibe,
    Observability,
    Manager,
}

impl Feature {
    pub(super) const ALL: [Self; 7] = [
        Self::Themes,
        Self::SplitPanes,
        Self::Orchestration,
        Self::ComputerUse,
        Self::VoiceVibe,
        Self::Observability,
        Self::Manager,
    ];

    pub(super) const fn index(self) -> usize {
        match self {
            Self::Themes => 0,
            Self::SplitPanes => 1,
            Self::Orchestration => 2,
            Self::ComputerUse => 3,
            Self::VoiceVibe => 4,
            Self::Observability => 5,
            Self::Manager => 6,
        }
    }

    pub(super) const fn step(self, delta: isize) -> Self {
        let count = Self::ALL.len() as isize;
        let next = (self.index() as isize + delta).rem_euclid(count) as usize;
        Self::ALL[next]
    }

    pub(super) const fn icon(self) -> Icon {
        match self {
            Self::Themes => Icon::Palette,
            Self::SplitPanes => Icon::Columns2,
            Self::Orchestration => Icon::Waypoints,
            Self::ComputerUse => Icon::Monitor,
            Self::VoiceVibe => Icon::MicVocal,
            Self::Observability => Icon::Gauge,
            Self::Manager => Icon::Sparkles,
        }
    }

    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Themes => "Signature themes",
            Self::SplitPanes => "Unified split panes",
            Self::Orchestration => "Multi-agent orchestration",
            Self::ComputerUse => "Computer Use & Sortie VMs",
            Self::VoiceVibe => "Vibe Mode & local voice",
            Self::Observability => "Observability & native speed",
            Self::Manager => "Manager assistant",
        }
    }

    pub(super) const fn subtitle(self) -> &'static str {
        match self {
            Self::Themes => "Vista Aero, Liquid Glass, Win2k & more",
            Self::SplitPanes => "Agents, terminals, browser & Computer Use side by side",
            Self::Orchestration => "Spydr, Agent Graph, Arena & Workspace Board",
            Self::ComputerUse => "Sandboxed desktops & cloud VMs with takeover",
            Self::VoiceVibe => "Hold-Space local STT & ambient Vibe Mode",
            Self::Observability => "Resources, Statistics, diffs & <1 ms UI",
            Self::Manager => "Pinned chat, radar pings, Sortie & memory",
        }
    }

    pub(super) const fn description(self) -> &'static str {
        match self {
            Self::Themes => "Preview procedural Windows Vista Aero aurora glass, luminous macOS Liquid Glass, classic Windows 2000 bevels, and crisp Light or Dark palettes.",
            Self::SplitPanes => "Drag tabs or split with Ctrl+\\ and Ctrl+Shift+\\ to combine Agent conversations, native Terminals, the built-in Browser, and Computer Use in any layout.",
            Self::Orchestration => "Break work down in Spydr, follow live messages on the orbital Agent Graph, compare answers head-to-head in Agent Arena, and coordinate on the Workspace Board.",
            Self::ComputerUse => "Give agents their own isolated desktop or Sortie cloud VM with a live visual preview, scoped controls, and instant one-click takeover.",
            Self::VoiceVibe => "Hold Space for private on-device dictation via transcribe.cpp or sherpa-onnx, or switch to fullscreen Vibe Mode (Ctrl+Shift+J) for hands-free flow.",
            Self::Observability => "Inspect live CPU, GPU, VRAM, and database load in Resources, track usage in Statistics, review syntax-highlighted diffs, and hot-reload the daemon without losing state.",
            Self::Manager => "A persistent assistant pinned at the top of your left sidebar and side-tab rail. It remembers your preferences, navigates settings with live radar pings, finds past chats, toggles plugins, and helps operate Sortie.",
        }
    }

    pub(super) const fn highlights(self) -> &'static [&'static str] {
        match self {
            Self::Themes => &[
                "Windows Vista Aero: deep sapphire aurora ribbons, diagonal glass streaks, glossy gel controls",
                "macOS Liquid Glass: luminous frosted crystal mist, iridescent rims, capsule chrome",
                "Windows 2000, Light & Paseo Dark: switch live below and keep your pick on Finish",
            ],
            Self::SplitPanes => &[
                "Split horizontally (Ctrl+\\) or vertically (Ctrl+Shift+\\) across chats, shells, browser, and Computer Use",
                "Broadcast one prompt across multiple tabs or split panes with Ctrl+Shift+M",
            ],
            Self::Orchestration => &[
                "Spydr decomposes goals into tracked subtasks and reviews",
                "Agent Graph maps live agents and message hops; Agent Arena judges proposals head-to-head",
            ],
            Self::ComputerUse => &[
                "Watch agents operate isolated desktops or Sortie VMs in real time",
                "Click Take over at any moment to drive the session yourself",
            ],
            Self::VoiceVibe => &[
                "Local speech-to-text keeps audio on your machine with transcribe.cpp or sherpa-onnx",
                "Ambient Vibe Mode pairs fullscreen focus with live voice control",
            ],
            Self::Observability => &[
                "Real-time Resources (CPU, GPU, VRAM, database) and Statistics token tracking",
                "Sub-millisecond native UI rendering with zero-interruption daemon hot-reload",
            ],
            Self::Manager => &[
                "Always pinned at the top of the left sidebar and side-tab rail (Shift-click to open beside)",
                "Hold Cmd+Space (macOS) or Alt+Space (Linux/Windows) anywhere to dictate straight to Manager",
                "Jumps to settings with live radar pings, finds past chats, toggles plugins, and remembers preferences",
            ],
        }
    }
}

/// The part of the window that the choices of a step are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scene {
    Conversation,
    /// The new conversation screen, with its animation.
    Home,
    /// A conversation, with what happens when the agent is done or asks.
    Messages,
    /// Interactive showcase preview for a standout TurboPaseo feature.
    Feature(Feature),
}

/// The parts that come and go, from 0 to 1.
struct Parts {
    agents: f32,
    subagents: f32,
    cpu: f32,
    overview: f32,
    reasoning: f32,
}

impl Parts {
    fn of(d: &AppConfig, scene: Scene) -> Self {
        let part = |name: &str, on| flow::presence(Id::unique("setup_preview").with(name), on);
        Self {
            agents: part("agents", d.sidebar_show_agents),
            subagents: part("subagents", d.sidebar_show_agents && d.list_subagents),
            cpu: part("cpu", d.show_cpu_use),
            overview: part("overview", d.show_overview && scene != Scene::Home),
            reasoning: part("reasoning", d.auto_expand_reasoning),
        }
    }
}

/// `height` of the window in the preview. It glides when it changes.
fn scaled(name: &str, height: f32) -> f32 {
    flow::toward(Id::unique("setup_preview").with(name), ui_row(height * SCALE), 0.1)
}

/// What a screen reader says of the preview.
fn description(d: &AppConfig, scene: Scene) -> String {
    if let Scene::Feature(feature) = scene {
        return match feature {
            Feature::Themes => format!(
                "Live preview of {} theme and signature theme gallery",
                d.active_plugin_theme.as_deref().unwrap_or(d.theme.name())
            ),
            other => format!("Live preview of {}: {}", other.title(), other.subtitle()),
        };
    }
    let mut parts = vec![format!("{} rows", d.density.label().to_lowercase())];
    for (on, name) in [
        (d.sidebar_show_agents, "agents"),
        (d.sidebar_show_agents && d.list_subagents, "subagents"),
        (d.show_cpu_use, "CPU activity"),
        (d.show_overview && scene != Scene::Home, "overview"),
        (scene == Scene::Messages && d.auto_expand_reasoning, "reasoning"),
    ] {
        if on {
            parts.push(name.to_owned());
        }
    }
    format!("Preview of the window with {}", parts.join(", "))
}

/// Paints the window of `d` into `rect`. `p` are the colors of the theme it chose, `outer` those of
/// the wizard around it.
pub(super) fn show(ui: &mut Ui, outer: &Palette, p: &Palette, d: &AppConfig, scene: Scene, rect: Rect) {
    let resp = ui.interact(rect, Id::unique("setup_preview"), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, description(d, scene)));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let shadow = egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if outer.dark { 90 } else { 34 }) };
    ui.painter().add(shadow.as_shape(rect, CornerRadius::same(RADIUS)));
    ui.painter().rect_filled(rect, RADIUS, p.surface_sidebar);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    inside.set_clip_rect(rect.shrink(1.0).intersect(ui.clip_rect()));
    paint(&mut inside, p, d, scene, rect);
    ui.painter().rect_stroke(rect, RADIUS, Stroke::new(1.0, outer.border_accent), StrokeKind::Inside);
}

fn paint(ui: &mut Ui, p: &Palette, d: &AppConfig, scene: Scene, rect: Rect) {
    if let Scene::Feature(feature) = scene {
        paint_feature(ui, p, d, feature, rect);
        return;
    }
    let parts = Parts::of(d, scene);
    let is_home = scene == Scene::Home;
    let painter = &ui.painter().clone();
    let mut rect = rect;
    if p.winxp {
        let title_h = ui_row(18.0);
        let titlebar = rect.with_max_y(rect.top() + title_h);
        winxp::paint_titlebar(painter, titlebar, true, true);
        let btn_s = 11.0;
        let close = Rect::from_min_size(
            Pos2::new(titlebar.right() - btn_s - 5.0, (titlebar.center().y - btn_s * 0.5).round()),
            Vec2::splat(btn_s),
        );
        let max = close.translate(Vec2::new(-(btn_s + 2.0), 0.0));
        let min = max.translate(Vec2::new(-(btn_s + 2.0), 0.0));
        for (btn, kind) in [
            (min, winxp::CaptionKind::Minimize),
            (max, winxp::CaptionKind::Maximize),
            (close, winxp::CaptionKind::Close),
        ] {
            winxp::paint_caption_button(painter, btn, kind, true, false, false, false);
        }
        text(painter, titlebar.left() + 9.0, titlebar.center().y, (min.left() - titlebar.left() - 14.0).max(20.0), "TurboPaseo", Weight::Bold, Color32::WHITE);
        rect.min.y = titlebar.bottom();
    }
    let bar = ui_row(26.0);
    let side = (rect.width() * 0.35).clamp(172.0, 184.0).min(rect.width() * 0.4).round();
    let split = rect.left() + side;
    paint_sidebar(painter, p, d, &parts, !is_home, rect.with_max_x(split));

    let room = (rect.width() * 0.26).clamp(104.0, 142.0).round();
    let overview = (room * parts.overview).round_to_pixels(ui.pixels_per_point());
    let main = Rect::from_min_max(Pos2::new(split, rect.top() + bar), rect.max - Vec2::splat(6.0));
    let main = main.with_max_x(main.right() - overview);
    let middle = rect.top() + bar * 0.5 + 1.0;
    let name = if is_home { "New conversation" } else { "Dark mode" };
    let behind = painter.add(egui::Shape::Noop);
    let width = text(painter, split + 7.0, middle, main.width() - 14.0, name, Weight::Medium, p.foreground);
    let tab = Rect::from_center_size(Pos2::new(split + 7.0 + width * 0.5, middle), Vec2::new(width + 14.0, ui_row(18.0)));
    if p.winxp {
        winxp::paint_tab(painter, tab.with_max_y(main.top()), true, false);
        text(painter, split + 7.0, middle, main.width() - 14.0, name, Weight::Medium, p.foreground);
    } else {
        painter.set(behind, egui::Shape::rect_filled(tab.round_to_pixels(ui.pixels_per_point()), 4, p.surface3));
    }
    // Classic Windows themes put the message box below the conversation instead of inside it.
    let below = if p.win2k || p.winxp { 0.0 } else { 10.0 };
    let composer = Rect::from_min_max(
        Pos2::new(main.left() + 10.0, main.bottom() - below - ui_row(42.0)),
        main.max - Vec2::new(10.0, below),
    );
    let page = if p.win2k || p.winxp { main.with_max_y(composer.top() - 5.0) } else { main };
    if !(p.win2k && is_home) {
        let radius = if p.winxp { 2 } else { 7 };
        painter.rect(page, radius, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    }
    let above = Rect::from_min_max(main.min + Vec2::new(10.0, 10.0), Pos2::new(composer.right(), page.bottom().min(composer.top()) - 6.0));
    if is_home {
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(main));
        let sky = main.with_max_y(composer.top() - 2.0);
        area.set_clip_rect(sky.shrink(1.0).intersect(ui.clip_rect()));
        let animate = motion::is_on() && d.animate_interface && d.animate_home;
        home::show_hero(&area, p, sky, sky.center(), animate);
    } else {
        paint_conversation(painter, p, d, &parts, above);
    }
    paint_composer(painter, p, d, scene, composer);
    if parts.overview > 0.0 {
        let area = Rect::from_min_size(Pos2::new(main.right() + 6.0, main.top()), Vec2::new(room - 6.0, main.height()));
        paint_overview(&faded(painter, parts.overview), p, area);
    }
    if scene == Scene::Messages {
        paint_alert(painter, p, d, main.with_max_x(rect.right() - 6.0).with_max_y(composer.top()));
    }
}

/// `painter` for something of which only the share `part` shows.
fn faded(painter: &Painter, part: f32) -> Painter {
    let mut faded = painter.clone();
    faded.multiply_opacity(part);
    faded
}

fn icon(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    paint_icon_at(painter.ctx(), painter, icon, center, size, color);
}

fn spinner(painter: &Painter, center: Pos2, p: &Palette) {
    let time = painter.ctx().input(|i| i.time);
    paint_spinner(painter, center, 3.75, p.dot_running, time);
}

fn text(painter: &Painter, x: f32, cy: f32, room: f32, text: &str, weight: Weight, color: Color32) -> f32 {
    let galley = truncated_galley(painter, text, ui_font(weight, TEXT), color, room.max(1.0));
    let size = galley.size();
    painter.galley(top_left(painter, x, cy, size.y), galley, color);
    size.x
}

/// Where text `height` tall starts that is centred on `cy`. Rows of the window put it on a baseline
/// that is too low for text this small.
fn top_left(painter: &Painter, x: f32, cy: f32, height: f32) -> Pos2 {
    Pos2::new(x, (cy - height * 0.5).round_to_pixels(painter.pixels_per_point()))
}

/// Text that wraps at `width`. Returns its height.
fn wrapped(painter: &Painter, at: Pos2, width: f32, text: &str, color: Color32) -> f32 {
    let galley = painter.layout(text.to_owned(), ui_font(Weight::Regular, TEXT), color, width);
    let height = galley.size().y;
    painter.galley(at.round_to_pixels(painter.pixels_per_point()), galley, color);
    height
}

fn text_right(painter: &Painter, right: f32, cy: f32, text: &str, color: Color32) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), ui_font(Weight::Regular, TEXT), color);
    let size = galley.size();
    painter.galley(top_left(painter, right - size.x, cy, size.y), galley, color);
    right - size.x
}

#[derive(Clone, Copy)]
enum Mark {
    Project(&'static str, Color32),
    Working,
    /// One that does not work.
    Agent(AgentStatus),
}

struct Row {
    /// How much of it shows.
    part: f32,
    level: f32,
    mark: Mark,
    name: &'static str,
    detail: &'static str,
    age: &'static str,
    cpu: Option<&'static str>,
    selected: bool,
}

fn paint_sidebar(painter: &Painter, p: &Palette, d: &AppConfig, parts: &Parts, selected: bool, area: Rect) {
    let [purple, red] = ["acme-web", "api"].map(crate::theme::identity_color);
    let left = area.left() + 11.0;
    let right = area.right() - 9.0;
    let mut y = area.top() + ui_row(26.0) * 0.5 + 1.0;
    painter.rect_filled(Rect::from_center_size(Pos2::new(left + 5.0, y), Vec2::splat(11.0)), 3, purple);
    painter.text(Pos2::new(left + 5.0, y), Align2::CENTER_CENTER, "A", ui_font(Weight::SemiBold, 7.5), Color32::WHITE);
    text(painter, left + 14.0, y, (right - 16.0 - (left + 14.0)).max(24.0), "Dark mode", Weight::SemiBold, p.foreground);
    icon(painter, Icon::Search, Pos2::new(right - 5.0, y), 10.0, p.foreground_muted);
    y = area.top() + ui_row(28.0);
    let nav = scaled("nav", d.density.sidebar_nav_row_height());
    for (name, count) in [("Inbox", "2"), ("Working", "1")] {
        let cy = y + nav * 0.5;
        icon(painter, Icon::ChevronRight, Pos2::new(left + 5.0, cy), 9.0, p.foreground_muted);
        text(painter, left + 16.0, cy, 80.0, name, Weight::Regular, p.foreground_muted);
        text_right(painter, right, cy, count, p.foreground_muted);
        y += nav;
    }
    y += scaled("section", d.density.sidebar_section_gap() + 6.0);

    let row = |part, level, mark, name, detail, age| Row { part, level, mark, name, detail, age, cpu: None, selected: false };
    let rows = [
        Row { cpu: Some("120%"), ..row(1.0, 0.0, Mark::Project("A", purple), "acme-web", "2 workspaces", "2") },
        Row { cpu: Some("120%"), selected, ..row(1.0, 1.0, Mark::Working, "Dark mode", "dark-mode", "now") },
        row(parts.agents, 2.0, Mark::Working, "Write the switch", "Working", "now"),
        row(parts.subagents, 3.0, Mark::Working, "Check contrast", "Subagent", "now"),
        row(parts.agents, 2.0, Mark::Agent(AgentStatus::Unread), "Pick the colors", "Done", "4m"),
        row(1.0, 1.0, Mark::Agent(AgentStatus::Unread), "Redesign", "redesign", "1m"),
        row(1.0, 0.0, Mark::Project("A", red), "api", "2 workspaces", "2"),
        row(1.0, 1.0, Mark::Agent(AgentStatus::NeedsInput), "Rate limiting", "limits", "2m"),
        row(parts.agents, 2.0, Mark::Agent(AgentStatus::NeedsInput), "Find the limit", "Asks a question", "2m"),
        row(1.0, 1.0, Mark::Agent(AgentStatus::Idle), "Clean up logs", "logs", "3d"),
    ];
    if p.win2k {
        let tree = Rect::from_min_max(Pos2::new(area.left() + 5.0, y - 3.0), area.max - Vec2::new(5.0, 6.0));
        win2k::paint_bevel(painter, tree, win2k::WINDOW, Edge::Sunken);
    } else if p.winxp {
        let tree = Rect::from_min_max(Pos2::new(area.left() + 5.0, y - 3.0), area.max - Vec2::new(5.0, 6.0));
        winxp::paint_well(painter, tree);
    }
    let inset = if p.win2k || p.winxp { 7.0 } else { 5.0 };
    let height = scaled("row", d.density.sidebar_row_height());
    let gap = scaled("gap", d.density.sidebar_row_spacing());
    let group = scaled("group", d.density.sidebar_group_gap());
    // The details come once there is room for two lines.
    let compact = ui_row(DensityPreset::Default.sidebar_row_height() * SCALE);
    let tall = ui_row(DensityPreset::Comfortable.sidebar_row_height() * SCALE);
    let two_lines = ((height - compact) / (tall - compact)).clamp(0.0, 1.0);
    for (index, row) in rows.iter().enumerate().filter(|(_, row)| row.part > 0.0) {
        if index > 0 && matches!(row.mark, Mark::Project(..)) {
            y += group;
        }
        let space = Rect::from_min_size(Pos2::new(area.left() + inset, y), Vec2::new(area.width() - 2.0 * inset, height * row.part));
        y += (height + gap) * row.part;
        if space.top() > area.bottom() {
            break;
        }
        paint_row(&faded(painter, row.part), p, row, space, two_lines, parts.cpu);
    }
}

fn paint_row(painter: &Painter, p: &Palette, row: &Row, space: Rect, two_lines: f32, cpu: f32) {
    if row.selected {
        painter.rect_filled(space, 4, p.surface_sidebar_selected);
    }
    let p = &p.when_selected(row.selected);
    let cy = space.center().y;
    let name_y = cy - ui_row(5.8) * two_lines;
    let x = space.left() + 11.0 + row.level * 9.0;
    match row.mark {
        Mark::Project(..) if p.win2k => paint_win2k_icon(painter, Win2kIcon::Folder, Pos2::new(x, name_y), 16.0, 255),
        Mark::Agent(status) if p.win2k => paint_status_indicator(painter, Pos2::new(x, name_y), status, p, 0.0),
        Mark::Project(initial, color) => {
            painter.rect_filled(Rect::from_center_size(Pos2::new(x, name_y), Vec2::splat(12.0)), 3, color);
            painter.text(Pos2::new(x, name_y), Align2::CENTER_CENTER, initial, ui_font(Weight::SemiBold, 8.0), Color32::WHITE);
        }
        Mark::Working => spinner(painter, Pos2::new(x, name_y), p),
        Mark::Agent(status) => {
            let color = match status {
                AgentStatus::NeedsInput => p.dot_warning,
                AgentStatus::Unread => p.dot_success,
                _ => p.dot_idle,
            };
            painter.circle_filled(Pos2::new(x, name_y), 2.5, color);
        }
    }
    let mut right = text_right(painter, space.right() - 5.0, name_y, row.age, p.foreground_extra_muted);
    if let Some(percent) = row.cpu.filter(|_| cpu > 0.0) {
        let color = p.status_warning.gamma_multiply(cpu);
        right = text_right(painter, right - 5.0, name_y, percent, color) - 12.0;
        icon(painter, Icon::Cpu, Pos2::new(right + 5.0, name_y), 9.0, color);
    }
    let left = x + 11.0;
    let color = if row.selected { p.foreground } else { p.foreground_muted };
    let weight = if row.selected { Weight::Medium } else { Weight::Regular };
    text(painter, left, name_y, right - 5.0 - left, row.name, weight, color);
    if two_lines > 0.0 {
        let color = p.foreground_extra_muted.gamma_multiply(two_lines);
        text(painter, left, cy + ui_row(6.8), space.right() - 5.0 - left, row.detail, Weight::Regular, color);
    }
}

fn paint_conversation(painter: &Painter, p: &Palette, d: &AppConfig, parts: &Parts, area: Rect) {
    let painter = &painter.with_clip_rect(area.expand2(Vec2::new(4.0, 1.0)).intersect(painter.clip_rect()));
    let line = ui_row(14.0);
    let gap = scaled("message", d.density.message_gap());
    let width = area.width();
    let sent = "Add a dark theme";
    let galley = painter.layout_no_wrap(sent.to_owned(), ui_font(Weight::Regular, TEXT), p.foreground);
    let bubble = Vec2::new((galley.size().x + 16.0).min(width).ceil(), line + 7.0);
    let bubble = Rect::from_min_size(Pos2::new(area.right() - bubble.x, area.top()), bubble);
    painter.rect_filled(bubble, 6, p.surface3);
    painter.galley(top_left(painter, bubble.center().x - galley.size().x * 0.5, bubble.center().y, galley.size().y), galley, p.foreground);

    let mut y = bubble.bottom() + gap;
    let row = |y: f32| y + line * 0.5;
    let turn = egui::emath::Rot2::from_angle(std::f32::consts::FRAC_PI_2 * parts.reasoning);
    let tip = Pos2::new(area.left() + 5.0, row(y));
    let chevron = [Vec2::new(-1.5, -3.0), Vec2::new(1.5, 0.0), Vec2::new(-1.5, 3.0)].map(|at| tip + turn * at);
    painter.add(egui::Shape::line(chevron.to_vec(), Stroke::new(1.0, p.foreground_muted)));
    text(painter, area.left() + 14.0, row(y), width - 14.0, "Thought for 6 s", Weight::Regular, p.foreground_muted);
    y += line;
    if parts.reasoning > 0.0 {
        let painter = &faded(painter, parts.reasoning);
        let top = y;
        let thought = "All colors are in one file, so one switch can change them.";
        y += wrapped(painter, Pos2::new(area.left() + 14.0, y), width - 14.0, thought, p.foreground_extra_muted) * parts.reasoning;
        let rule = Rect::from_min_max(Pos2::new(area.left() + 4.0, top), Pos2::new(area.left() + 5.0, y));
        painter.rect_filled(rule, 0, p.border_accent);
    }
    y += gap * 0.6;
    icon(painter, Icon::FileText, Pos2::new(area.left() + 5.0, row(y)), 10.0, p.foreground_muted);
    let mut x = area.left() + 14.0;
    x += text(painter, x, row(y), width - 14.0, "Edit theme.css", Weight::Medium, p.foreground) + 6.0;
    x += text(painter, x, row(y), area.right() - x, "+42", Weight::Regular, p.diff_add_text) + 4.0;
    text(painter, x, row(y), area.right() - x, "−3", Weight::Regular, p.diff_del_text);
    y += line + gap * 0.6;
    let answer = "The theme is ready. Next I’ll add the switch to the settings.";
    y += wrapped(painter, Pos2::new(area.left(), y), width, answer, p.foreground) + gap * 0.6;
    spinner(painter, Pos2::new(area.left() + 5.0, row(y)), p);
    text(painter, area.left() + 14.0, row(y), width - 14.0, "Working · 12 s", Weight::Regular, p.foreground_muted);
}

fn paint_composer(painter: &Painter, p: &Palette, d: &AppConfig, scene: Scene, area: Rect) {
    let how = if scene == Scene::Messages { format!("{} sends", d.send_shortcut.label()) } else { "Opus 5.6 · High".to_owned() };
    if p.win2k {
        let field = area.with_max_y(area.top() + ui_row(20.0));
        win2k::paint_bevel(painter, field, win2k::WINDOW, Edge::Sunken);
        text(painter, field.left() + 7.0, field.center().y, field.width() - 14.0, "Message the agent", Weight::Regular, p.foreground_muted);
        let button = Rect::from_min_size(area.max - Vec2::splat(20.0), Vec2::splat(20.0));
        win2k::paint_bevel(painter, button, win2k::FACE, Edge::Raised);
        paint_win2k_icon(painter, Win2kIcon::Send, button.center(), 16.0, 255);
        text(painter, area.left() + 2.0, button.center().y, area.width() - 28.0, &how, Weight::Regular, p.foreground);
        return;
    }
    if p.winxp {
        let field = area.with_max_y(area.top() + ui_row(20.0));
        winxp::paint_field_frame(painter, field, false, false);
        text(painter, field.left() + 7.0, field.center().y, field.width() - 14.0, "Message the agent", Weight::Regular, p.foreground_muted);
        let button = Rect::from_min_size(area.max - Vec2::new(26.0, 19.0), Vec2::new(26.0, 19.0));
        winxp::paint_button(painter, button, winxp::XpButtonKind::Primary, false, false, false, false);
        icon(painter, Icon::ArrowUp, button.center(), 10.0, Color32::WHITE);
        text(painter, area.left() + 2.0, button.center().y, area.width() - 32.0, &how, Weight::Regular, p.foreground);
        return;
    }
    painter.rect(area, 7, p.surface1, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    if scene != Scene::Home && d.animate_interface && !motion::is_calm() {
        composer_light::show_sample(painter, p, area, 7);
    }
    let y = area.top() + ui_row(13.0);
    text(painter, area.left() + 9.0, y, area.width() - 18.0, "Message the agent", Weight::Regular, p.foreground_muted);
    let button = Pos2::new(area.right() - 14.0, area.bottom() - ui_row(13.0));
    painter.circle_filled(button, 7.5, p.accent);
    icon(painter, Icon::ArrowUp, button, 10.0, p.on_accent(p.accent));
    text(painter, area.left() + 9.0, button.y, area.width() - 36.0, &how, Weight::Regular, p.foreground_extra_muted);
}

fn paint_overview(painter: &Painter, p: &Palette, area: Rect) {
    painter.rect(area, 7, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let (left, room) = (area.left() + 10.0, area.width() - 20.0);
    let line = ui_row(17.0);
    let mut y = area.top() + 7.0 + line * 0.5;
    text(painter, left, y, room, "Overview", Weight::SemiBold, p.foreground);
    let right = area.right() - 10.0;
    let mut row = |name, value, color| {
        y += line;
        text(painter, left, y, room, name, Weight::Regular, p.foreground_muted);
        (y, text_right(painter, right, y, value, color))
    };
    let (y, removed) = row("Changes", "−3", p.diff_del_text);
    text_right(painter, removed - 5.0, y, "+42", p.diff_add_text);
    let y = row("Context", "38%", p.foreground).0 + (line * 0.5).round();
    let track = Rect::from_min_size(Pos2::new(left, y), Vec2::new(right - left, 3.0));
    painter.rect_filled(track, 1, p.surface3);
    painter.rect_filled(track.with_max_x(track.left() + (track.width() * 0.38).round()), 1, p.accent);
    let mut y = y + 9.0 + line * 0.5;
    text(painter, left, y, room, "Tasks", Weight::Medium, p.foreground);
    text_right(painter, right, y, "2/3", p.foreground_muted);
    for (task, is_done) in [("Pick the colors", true), ("Edit the theme", true), ("Add the switch", false)] {
        y += line;
        let at = Pos2::new(left + 4.0, y);
        if is_done {
            painter.circle_filled(at, 3.0, p.dot_success);
        } else {
            painter.circle_stroke(at, 3.0, Stroke::new(1.0, p.foreground_muted));
        }
        text(painter, left + 13.0, y, room - 13.0, task, Weight::Regular, p.foreground_muted);
    }
}

/// The message on the desktop that the chosen alerts lead to, at the bottom right of `area`.
fn paint_alert(painter: &Painter, p: &Palette, d: &AppConfig, area: Rect) {
    let said = match d.alert_mode() {
        AlertMode::Quiet => None,
        AlertMode::NeedsInput => Some("Rate limiting has a question"),
        AlertMode::Standard => Some("Redesign is done"),
    };
    let shown = flow::presence(Id::unique("setup_preview").with("alert"), said.is_some());
    let Some(said) = said.filter(|_| shown > 0.0) else { return };
    let painter = &faded(painter, shown);
    let size = Vec2::new((area.width() - 16.0).min(188.0), ui_row(28.0));
    let at = Pos2::new(area.right() - 8.0 - size.x, area.bottom() - 10.0 - size.y + (1.0 - shown) * 12.0);
    let card = Rect::from_min_size(at, size);
    let shadow = egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(60) };
    painter.add(shadow.as_shape(card, CornerRadius::same(6)));
    painter.rect(card, 6, p.surface2, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    icon(painter, Icon::Bell, Pos2::new(card.left() + 14.0, card.center().y), 11.0, p.accent_text());
    text(painter, card.left() + 25.0, card.center().y, card.width() - 32.0, said, Weight::Medium, p.foreground);
}

fn feature_animate(d: &AppConfig) -> bool {
    motion::is_on() && d.animate_interface && !motion::is_calm()
}

fn paint_feature(ui: &mut Ui, p: &Palette, d: &AppConfig, feature: Feature, rect: Rect) {
    let painter = &ui.painter().clone();
    let animate = feature_animate(d);
    match feature {
        Feature::Themes => paint_feature_themes(painter, p, d, rect),
        Feature::SplitPanes => paint_feature_split_panes(painter, p, rect),
        Feature::Orchestration => paint_feature_orchestration(ui, painter, p, rect, animate),
        Feature::ComputerUse => paint_feature_computer_use(ui, painter, p, rect, animate),
        Feature::VoiceVibe => paint_feature_voice_vibe(ui, painter, p, rect, animate),
        Feature::Observability => paint_feature_observability(painter, p, rect),
        Feature::Manager => paint_feature_manager(ui, painter, p, rect, animate),
    }
}

/// Paints a small rounded tag pill and returns its occupied width.
fn paint_chip(painter: &Painter, pos: Pos2, label: &str, fill: Color32, stroke: Color32, fg: Color32) -> f32 {
    let galley = painter.layout_no_wrap(label.to_owned(), ui_font(Weight::Medium, 9.5), fg);
    let size = Vec2::new((galley.size().x + 12.0).ceil(), ui_row(18.0));
    let rect = Rect::from_min_size(pos.round_to_pixels(painter.pixels_per_point()), size);
    painter.rect(rect, 9, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    painter.galley(top_left(painter, rect.left() + 6.0, rect.center().y, galley.size().y), galley, fg);
    size.x
}

fn paint_feature_themes(painter: &Painter, p: &Palette, d: &AppConfig, rect: Rect) {
    let pad = 10.0;
    let strip_h = ui_row(58.0);
    let stage = Rect::from_min_max(
        rect.min + Vec2::splat(pad),
        Pos2::new(rect.right() - pad, (rect.bottom() - strip_h - pad - 8.0).max(rect.top() + 80.0)),
    );
    paint_theme_stage(painter, p, d, stage);

    // Bottom comparison strip showing Vista Aero, Liquid Glass, and Windows 2000 side by side.
    let strip = Rect::from_min_max(
        Pos2::new(rect.left() + pad, stage.bottom() + 8.0),
        Pos2::new(rect.right() - pad, rect.bottom() - pad),
    );
    let gap = 8.0;
    let tile_w = ((strip.width() - gap * 2.0) / 3.0).floor();
    let showcase = [
        (ThemeKind::VistaAero, "Vista Aero"),
        (ThemeKind::LiquidGlass, "Liquid Glass"),
        (ThemeKind::Windows2000, "Win2k"),
    ];
    for (idx, (kind, label)) in showcase.into_iter().enumerate() {
        let tile = Rect::from_min_size(
            Pos2::new(strip.left() + idx as f32 * (tile_w + gap), strip.top()),
            Vec2::new(tile_w, strip.height()),
        );
        let sample = Palette::for_theme(kind);
        let active = d.active_plugin_theme.is_none() && d.theme == kind;
        paint_mini_theme_tile(painter, tile, &sample, label, active, p);
    }
}

fn paint_theme_stage(painter: &Painter, p: &Palette, d: &AppConfig, stage: Rect) {
    let cr = CornerRadius::same(8);
    if p.win2k {
        painter.rect_filled(stage, 0.0, win2k::DESKTOP);
        let win = stage.shrink(7.0);
        win2k::paint_bevel(painter, win, win2k::FACE, Edge::Window);
        let bar = Rect::from_min_size(win.min + Vec2::splat(3.0), Vec2::new(win.width() - 6.0, ui_row(18.0)));
        win2k::paint_caption(painter, bar, win2k::CAPTION);
        text(painter, bar.left() + 6.0, bar.center().y, bar.width() - 38.0, "TurboPaseo - Windows 2000", Weight::SemiBold, Color32::WHITE);
        for i in 0..3 {
            let btn = Rect::from_min_size(Pos2::new(bar.right() - 14.0 - i as f32 * 13.0, bar.top() + 3.0), Vec2::splat(11.0));
            win2k::paint_bevel(painter, btn, win2k::FACE, Edge::RaisedThin);
        }
        let body_top = bar.bottom() + 4.0;
        let side_w = (win.width() * 0.30).round();
        let list = Rect::from_min_max(Pos2::new(win.left() + 4.0, body_top), Pos2::new(win.left() + 4.0 + side_w, win.bottom() - 5.0));
        let main = Rect::from_min_max(Pos2::new(list.right() + 4.0, body_top), Pos2::new(win.right() - 4.0, win.bottom() - 5.0));
        win2k::paint_bevel(painter, list, win2k::WINDOW, Edge::Sunken);
        win2k::paint_bevel(painter, main, win2k::WINDOW, Edge::Sunken);
        let sel = Rect::from_min_size(Pos2::new(list.left() + 3.0, list.top() + 20.0), Vec2::new(list.width() - 6.0, ui_row(16.0)));
        painter.rect_filled(sel, 0.0, win2k::SELECTION);
        text(painter, list.left() + 7.0, list.top() + 10.0, list.width() - 12.0, "workspaces", Weight::Regular, win2k::DK_SHADOW);
        text(painter, sel.left() + 4.0, sel.center().y, sel.width() - 8.0, "dark-mode", Weight::Medium, Color32::WHITE);
        text(painter, main.left() + 8.0, main.top() + 14.0, main.width() - 16.0, "Pixel-sharp bevels & classic chrome", Weight::Medium, Color32::BLACK);
        text(painter, main.left() + 8.0, main.top() + 32.0, main.width() - 16.0, "High contrast with zero visual clutter.", Weight::Regular, win2k::DK_SHADOW);
        let ok = Rect::from_min_size(Pos2::new(main.right() - 54.0, main.bottom() - 24.0), Vec2::new(46.0, 18.0));
        win2k::paint_bevel(painter, ok, win2k::FACE, Edge::Raised);
        text(painter, ok.left() + 10.0, ok.center().y, ok.width() - 12.0, "Send", Weight::Regular, Color32::BLACK);
        return;
    }

    if let Some(g) = p.glass {
        glass::paint_preview_aurora(painter, stage, cr, g);
    } else {
        painter.rect_filled(stage, cr, p.surface0);
    }

    let side_w = (stage.width() * 0.30).round();
    let header_h = ui_row(24.0);
    let side = Rect::from_min_max(stage.min, Pos2::new(stage.left() + side_w, stage.bottom()));
    let content = Rect::from_min_max(Pos2::new(side.right(), stage.top() + header_h), stage.max);
    if let Some(g) = p.glass {
        let card_fill = Color32::from_rgba_unmultiplied(p.surface0.r(), p.surface0.g(), p.surface0.b(), g.card_alpha);
        painter.rect_filled(content.shrink(5.0), CornerRadius::same(7), card_fill);
        let rim = if g.kind == GlassKind::LiquidGlass { g.rim_top } else { g.rim_top.gamma_multiply(0.6) };
        painter.rect_stroke(content.shrink(5.0), CornerRadius::same(7), Stroke::new(1.0, rim), StrokeKind::Inside);
    } else {
        painter.rect_filled(side, CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 }, p.surface_sidebar);
        painter.vline(side.right(), stage.y_range(), Stroke::new(1.0, p.border));
        painter.rect(content.shrink(5.0), 6, p.surface1, Stroke::new(1.0, p.border), StrokeKind::Inside);
    }

    let theme_label = match p.glass.map(|g| g.kind) {
        Some(GlassKind::VistaAero) => "Windows Vista Aero · Sapphire aurora & glossy gel",
        Some(GlassKind::LiquidGlass) => "macOS Liquid Glass · Frosted crystal & capsules",
        None => d.active_plugin_theme.as_deref().unwrap_or(d.theme.name()),
    };
    text(painter, side.right() + 9.0, stage.top() + header_h * 0.5, stage.right() - side.right() - 18.0, theme_label, Weight::SemiBold, p.foreground);

    // Sidebar mock rows with theme-specific selection pill.
    let sel_rect = Rect::from_min_size(Pos2::new(side.left() + 8.0, side.top() + header_h + 22.0), Vec2::new(side.width() - 16.0, ui_row(18.0)));
    if let Some(g) = p.glass {
        let pill_r = if g.kind == GlassKind::LiquidGlass { 9.0 } else { 4.0 };
        painter.add(glass::glass_pill_shape(sel_rect, pill_r, p.surface_sidebar_selected, g));
    } else {
        painter.rect_filled(sel_rect, 4, p.surface_sidebar_selected);
    }
    text(painter, side.left() + 12.0, side.top() + header_h + 10.0, side.width() - 20.0, "Workspaces", Weight::Medium, p.foreground_muted);
    text(painter, sel_rect.left() + 6.0, sel_rect.center().y, sel_rect.width() - 10.0, "turbopaseo", Weight::Medium, p.foreground);
    text(painter, side.left() + 12.0, sel_rect.bottom() + 10.0, side.width() - 20.0, "agents · 3 live", Weight::Regular, p.foreground_muted);

    // Main pane message + action button showcasing glass vs flat chrome.
    let inner = content.shrink(12.0);
    let bubble = Rect::from_min_size(Pos2::new(inner.right() - 122.0, inner.top() + 2.0), Vec2::new(122.0, ui_row(20.0)));
    let bubble_r = if p.glass.is_some_and(|g| g.kind == GlassKind::LiquidGlass) { 10 } else { 6 };
    painter.rect_filled(bubble, bubble_r, p.surface3);
    text(painter, bubble.left() + 8.0, bubble.center().y, bubble.width() - 16.0, "Switch to glass theme", Weight::Regular, p.foreground);

    let line_y = bubble.bottom() + 14.0;
    let desc = match p.glass.map(|g| g.kind) {
        Some(GlassKind::VistaAero) => "Deep sapphire aurora sky, diagonal reflection streaks, glossy gel chrome.",
        Some(GlassKind::LiquidGlass) => "Daylight frosted crystal mist, iridescent white rim, smooth capsule controls.",
        None => "Clean high-contrast surfaces with native font rendering and crisp borders.",
    };
    wrapped(painter, Pos2::new(inner.left(), line_y), inner.width(), desc, p.foreground_muted);

    let composer = Rect::from_min_max(Pos2::new(inner.left(), inner.bottom() - ui_row(24.0)), inner.max);
    let comp_r = if p.glass.is_some_and(|g| g.kind == GlassKind::LiquidGlass) { 12 } else { 6 };
    painter.rect(composer, comp_r, p.surface1, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    text(painter, composer.left() + 10.0, composer.center().y, composer.width() - 36.0, "Try another theme below...", Weight::Regular, p.foreground_muted);
    let send = Pos2::new(composer.right() - 12.0, composer.center().y);
    painter.circle_filled(send, 7.0, p.accent);
    icon(painter, Icon::ArrowUp, send, 9.0, p.on_accent(p.accent));

    painter.rect_stroke(stage, cr, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
}

fn paint_mini_theme_tile(painter: &Painter, tile: Rect, sample: &Palette, label: &str, active: bool, outer: &Palette) {
    let cr = CornerRadius::same(6);
    let preview_h = (tile.height() - ui_row(18.0)).max(20.0);
    let top = Rect::from_min_size(tile.min, Vec2::new(tile.width(), preview_h));
    let top_cr = CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
    if sample.win2k {
        painter.rect_filled(top, 0.0, win2k::DESKTOP);
        let mini = top.shrink(4.0);
        win2k::paint_bevel(painter, mini, win2k::FACE, Edge::Window);
        let cap = Rect::from_min_size(mini.min + Vec2::splat(2.0), Vec2::new(mini.width() - 4.0, 6.0));
        win2k::paint_caption(painter, cap, win2k::CAPTION);
    } else if let Some(g) = sample.glass {
        glass::paint_preview_aurora(painter, top, top_cr, g);
        let pill = Rect::from_min_size(top.min + Vec2::new(8.0, preview_h * 0.42), Vec2::new(top.width() * 0.55, 10.0));
        let pill_r = if g.kind == GlassKind::LiquidGlass { 5.0 } else { 2.5 };
        painter.add(glass::glass_pill_shape(pill, pill_r, sample.surface_sidebar_selected, g));
    } else {
        painter.rect_filled(top, top_cr, sample.surface0);
    }
    let footer = Rect::from_min_max(Pos2::new(tile.left(), top.bottom()), tile.max);
    painter.rect_filled(footer, CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }, outer.surface1);
    text(painter, footer.left() + 7.0, footer.center().y, footer.width() - 22.0, label, Weight::Medium, if active { outer.foreground } else { outer.foreground_muted });
    if active {
        icon(painter, Icon::Check, Pos2::new(footer.right() - 10.0, footer.center().y), 10.0, outer.accent_text());
    }
    let stroke = if active { Stroke::new(1.5, outer.accent_bright) } else { Stroke::new(1.0, outer.border) };
    painter.rect_stroke(tile, cr, stroke, StrokeKind::Inside);
}

fn paint_feature_split_panes(painter: &Painter, p: &Palette, rect: Rect) {
    let inner = rect.shrink(10.0);
    let gap = 6.0;
    let left_w = ((inner.width() - gap) * 0.48).round();
    let left = Rect::from_min_size(inner.min, Vec2::new(left_w, inner.height()));
    let right_x = left.right() + gap;
    let right_w = inner.right() - right_x;
    let top_h = ((inner.height() - gap) * 0.48).round();
    let top_right = Rect::from_min_size(Pos2::new(right_x, inner.top()), Vec2::new(right_w, top_h));
    let bot_right = Rect::from_min_max(Pos2::new(right_x, top_right.bottom() + gap), inner.max);

    // Split divider grip dots between panes.
    let v_mid = left.right() + gap * 0.5;
    for dy in [-6.0, 0.0, 6.0] {
        painter.circle_filled(Pos2::new(v_mid, inner.center().y + dy), 1.3, p.foreground_extra_muted);
    }
    let h_mid = top_right.bottom() + gap * 0.5;
    for dx in [-6.0, 0.0, 6.0] {
        painter.circle_filled(Pos2::new(top_right.center().x + dx, h_mid), 1.3, p.foreground_extra_muted);
    }

    // Left pane: Agent conversation
    paint_pane_shell(painter, p, left, Icon::MessageSquare, "Agent · refactor", true);
    let body = left.shrink2(Vec2::new(10.0, 0.0)).with_min_y(left.top() + ui_row(28.0));
    let bubble = Rect::from_min_size(Pos2::new(body.right() - 104.0, body.top() + 4.0), Vec2::new(104.0, ui_row(18.0)));
    painter.rect_filled(bubble, 5, p.surface3);
    text(painter, bubble.left() + 7.0, bubble.center().y, bubble.width() - 14.0, "Split browser & logs", Weight::Regular, p.foreground);
    let mut y = bubble.bottom() + 12.0;
    y += wrapped(painter, Pos2::new(body.left(), y), body.width(), "Updated router.ts and ran checks in the terminal pane.", p.foreground_muted) + 10.0;
    let diff_w = paint_chip(painter, Pos2::new(body.left(), y), "+28", p.diff_add_bg, p.border, p.diff_add_text);
    paint_chip(painter, Pos2::new(body.left() + diff_w + 5.0, y), "-6", p.diff_del_bg, p.border, p.diff_del_text);
    paint_chip(painter, Pos2::new(body.left(), left.bottom() - ui_row(26.0)), "Ctrl+\\ split", p.surface2, p.border_accent, p.foreground_muted);

    // Top-right pane: Native Terminal
    paint_pane_shell(painter, p, top_right, Icon::SquareTerminal, "Terminal · zsh", false);
    let term_y = top_right.top() + ui_row(30.0);
    painter.text(Pos2::new(top_right.left() + 10.0, term_y), Align2::LEFT_TOP, "$ cargo test --locked", ui_mono(9.5), p.foreground);
    painter.text(Pos2::new(top_right.left() + 10.0, term_y + ui_row(16.0)), Align2::LEFT_TOP, "test ui::setup ... ok", ui_mono(9.5), p.status_success);
    painter.text(Pos2::new(top_right.left() + 10.0, term_y + ui_row(32.0)), Align2::LEFT_TOP, "142 passed; 0 failed", ui_mono(9.5), p.foreground_muted);

    // Bottom-right pane: Built-in Browser
    paint_pane_shell(painter, p, bot_right, Icon::Globe, "Browser · localhost:3000", false);
    let url = Rect::from_min_size(Pos2::new(bot_right.left() + 9.0, bot_right.top() + ui_row(28.0)), Vec2::new(bot_right.width() - 18.0, ui_row(17.0)));
    painter.rect(url, 4, p.surface1, Stroke::new(1.0, p.border), StrokeKind::Inside);
    painter.circle_filled(Pos2::new(url.left() + 8.0, url.center().y), 2.5, p.dot_success);
    text(painter, url.left() + 15.0, url.center().y, url.width() - 20.0, "http://localhost:3000/app", Weight::Regular, p.foreground_muted);
    let card_r = Rect::from_min_max(Pos2::new(url.left(), url.bottom() + 8.0), bot_right.max - Vec2::splat(9.0));
    painter.rect_filled(card_r, 5, p.surface2);
    text(painter, card_r.left() + 8.0, card_r.center().y - 5.0, card_r.width() - 16.0, "Live web preview", Weight::Medium, p.foreground);
    text(painter, card_r.left() + 8.0, card_r.center().y + 9.0, card_r.width() - 16.0, "Inspect DOM & console", Weight::Regular, p.foreground_extra_muted);
}

fn paint_pane_shell(painter: &Painter, p: &Palette, rect: Rect, pane_icon: Icon, title: &str, focused: bool) {
    let border = if focused { p.accent_bright } else { p.border };
    painter.rect(rect, 7, p.surface0, Stroke::new(1.0, border), StrokeKind::Inside);
    let bar_h = ui_row(22.0);
    let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), bar_h));
    painter.rect_filled(bar, CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, p.surface1);
    painter.hline(rect.x_range().shrink(1.0), bar.bottom(), Stroke::new(1.0, p.border));
    icon(painter, pane_icon, Pos2::new(bar.left() + 12.0, bar.center().y), 10.0, if focused { p.accent_text() } else { p.foreground_muted });
    text(painter, bar.left() + 22.0, bar.center().y, bar.width() - 30.0, title, Weight::Medium, p.foreground);
}

fn paint_feature_orchestration(ui: &mut Ui, painter: &Painter, p: &Palette, rect: Rect, animate: bool) {
    let inner = rect.shrink(10.0);
    let footer_h = ui_row(40.0);
    let stage = Rect::from_min_max(inner.min, Pos2::new(inner.right(), inner.bottom() - footer_h - 8.0));
    painter.rect(stage, 8, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    text(painter, stage.left() + 10.0, stage.top() + 13.0, stage.width() - 20.0, "Agent Graph · Live orbital topology", Weight::SemiBold, p.foreground);

    let center = Pos2::new(stage.center().x, stage.center().y + 8.0);
    let rx = (stage.width() * 0.32).min(126.0);
    let ry = (stage.height() * 0.31).min(64.0);
    painter.circle_stroke(center, ry.min(rx) * 0.92, Stroke::new(1.0, p.border));

    let t = if animate {
        ui.ctx().request_repaint();
        (ui.ctx().input(|i| i.time) % 60.0) as f32
    } else {
        0.0
    };

    let nodes = [
        ("Spydr", -0.68 * std::f32::consts::PI, p.accent_bright),
        ("Coder", -0.18 * std::f32::consts::PI, p.dot_running),
        ("Review", 0.25 * std::f32::consts::PI, p.dot_success),
        ("Arena", 0.80 * std::f32::consts::PI, p.dot_warning),
    ];

    for (idx, (label, angle, dot)) in nodes.into_iter().enumerate() {
        let theta = angle + if animate { t * 0.14 } else { 0.0 };
        let node = Pos2::new(center.x + rx * theta.cos(), center.y + ry * theta.sin()).round_to_pixels(painter.pixels_per_point());
        painter.line_segment([center, node], Stroke::new(1.25, p.border_accent));
        let phase = if animate { (t * 0.45 + idx as f32 * 0.27).fract() } else { 0.52 };
        let packet = center.lerp(node, phase);
        painter.circle_filled(packet, 2.8, dot);

        let pill = Rect::from_center_size(node, Vec2::new(66.0, ui_row(22.0)));
        painter.rect(pill, 11, p.surface2, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
        painter.circle_filled(Pos2::new(pill.left() + 10.0, pill.center().y), 3.0, dot);
        text(painter, pill.left() + 17.0, pill.center().y, pill.width() - 22.0, label, Weight::Medium, p.foreground);
    }

    // Central coordinator hub
    let hub = Rect::from_center_size(center, Vec2::new(82.0, ui_row(26.0)));
    painter.rect(hub, 13, p.accent, Stroke::NONE, StrokeKind::Inside);
    let hub_fg = p.on_accent(p.accent);
    icon(painter, Icon::Waypoints, Pos2::new(hub.left() + 13.0, hub.center().y), 11.0, hub_fg);
    text(painter, hub.left() + 23.0, hub.center().y, hub.width() - 28.0, "Orchestrator", Weight::SemiBold, hub_fg);

    // Bottom orchestration summary cards
    let strip = Rect::from_min_max(Pos2::new(inner.left(), stage.bottom() + 8.0), inner.max);
    let gap = 6.0;
    let w = ((strip.width() - gap * 2.0) / 3.0).floor();
    for (idx, (ic, title, detail)) in [
        (Icon::GitFork, "Spydr", "4/6 tasks done"),
        (Icon::Swords, "Arena", "Verdict ready"),
        (Icon::MessageSquare, "Board", "3 agent posts"),
    ]
    .into_iter()
    .enumerate()
    {
        let card = Rect::from_min_size(Pos2::new(strip.left() + idx as f32 * (w + gap), strip.top()), Vec2::new(w, strip.height()));
        painter.rect(card, 6, p.surface1, Stroke::new(1.0, p.border), StrokeKind::Inside);
        icon(painter, ic, Pos2::new(card.left() + 12.0, card.top() + 13.0), 10.5, p.accent_text());
        text(painter, card.left() + 22.0, card.top() + 13.0, card.width() - 28.0, title, Weight::SemiBold, p.foreground);
        text(painter, card.left() + 10.0, card.bottom() - 11.0, card.width() - 16.0, detail, Weight::Regular, p.foreground_muted);
    }
}

fn paint_feature_computer_use(ui: &mut Ui, painter: &Painter, p: &Palette, rect: Rect, animate: bool) {
    let inner = rect.shrink(10.0);
    painter.rect(inner, 8, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);

    // Top VM toolbar with status dot and one-click Take over pill
    let bar_h = ui_row(28.0);
    let bar = Rect::from_min_size(inner.min, Vec2::new(inner.width(), bar_h));
    painter.rect_filled(bar, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, p.surface1);
    painter.hline(inner.x_range().shrink(1.0), bar.bottom(), Stroke::new(1.0, p.border));
    painter.circle_filled(Pos2::new(bar.left() + 13.0, bar.center().y), 3.5, p.dot_success);
    text(painter, bar.left() + 23.0, bar.center().y, bar.width() - 110.0, "sortie-vm-01 · Isolated desktop", Weight::SemiBold, p.foreground);
    let takeover = Rect::from_min_size(Pos2::new(bar.right() - 78.0, bar.center().y - ui_row(9.0)), Vec2::new(70.0, ui_row(18.0)));
    painter.rect_filled(takeover, 9, p.accent);
    text(painter, takeover.left() + 10.0, takeover.center().y, takeover.width() - 16.0, "Take over", Weight::SemiBold, p.on_accent(p.accent));

    // Virtual desktop screen frame
    let screen = Rect::from_min_max(Pos2::new(inner.left() + 10.0, bar.bottom() + 10.0), Pos2::new(inner.right() - 10.0, inner.bottom() - ui_row(30.0)));
    painter.rect(screen, 6, p.surface_sidebar, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);

    // Simulated app window inside the sandbox desktop
    let app = screen.shrink2(Vec2::new(22.0, 16.0));
    painter.rect(app, 6, p.surface1, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let app_bar = Rect::from_min_size(app.min, Vec2::new(app.width(), ui_row(18.0)));
    painter.rect_filled(app_bar, CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, p.surface2);
    for (i, dot) in [p.dot_danger, p.dot_warning, p.dot_success].into_iter().enumerate() {
        painter.circle_filled(Pos2::new(app_bar.left() + 9.0 + i as f32 * 8.0, app_bar.center().y), 2.3, dot);
    }
    text(painter, app_bar.left() + 34.0, app_bar.center().y, app_bar.width() - 42.0, "Checkout flow · E2E test", Weight::Medium, p.foreground_muted);

    let field = Rect::from_min_size(Pos2::new(app.left() + 14.0, app_bar.bottom() + 12.0), Vec2::new(app.width() * 0.56, ui_row(20.0)));
    painter.rect(field, 4, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    text(painter, field.left() + 8.0, field.center().y, field.width() - 14.0, "https://staging.app/login", Weight::Regular, p.foreground_muted);

    let target = Rect::from_min_size(Pos2::new(app.left() + 14.0, field.bottom() + 10.0), Vec2::new(88.0, ui_row(20.0)));
    painter.rect(target, 5, p.surface3, Stroke::new(1.0, p.accent_bright), StrokeKind::Inside);
    text(painter, target.left() + 10.0, target.center().y, target.width() - 16.0, "Verify build", Weight::Medium, p.foreground);

    // Agent pointer path and cursor
    let p0 = Pos2::new(field.right() - 18.0, field.center().y);
    let p1 = target.center();
    painter.line_segment([p0, p1], Stroke::new(1.0, p.accent_bright.gamma_multiply(0.6)));
    let phase = if animate {
        ui.ctx().request_repaint();
        let t = (ui.ctx().input(|i| i.time) % 60.0) as f32;
        0.5 - 0.5 * (t * 1.4).cos()
    } else {
        1.0
    };
    let tip = p0.lerp(p1, phase);
    let arrow = vec![tip, tip + Vec2::new(0.0, 13.0), tip + Vec2::new(4.0, 10.0), tip + Vec2::new(9.5, 10.0)];
    painter.add(egui::Shape::convex_polygon(arrow, p.accent, Stroke::new(1.0, p.on_accent(p.accent))));

    // Footer badges
    let fy = inner.bottom() - ui_row(22.0);
    let mut fx = inner.left() + 10.0;
    fx += paint_chip(painter, Pos2::new(fx, fy), "Live stream", p.surface2, p.border, p.foreground_muted) + 6.0;
    fx += paint_chip(painter, Pos2::new(fx, fy), "Scoped sandbox", p.surface2, p.border, p.foreground_muted) + 6.0;
    paint_chip(painter, Pos2::new(fx, fy), "Sortie VM", p.surface2, p.border, p.foreground_muted);
}

fn paint_feature_voice_vibe(ui: &mut Ui, painter: &Painter, p: &Palette, rect: Rect, animate: bool) {
    let inner = rect.shrink(10.0);
    painter.rect(inner, 8, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);

    // Top Vibe Mode header
    icon(painter, Icon::Disc3, Pos2::new(inner.left() + 16.0, inner.top() + 16.0), 12.0, p.accent_text());
    text(painter, inner.left() + 28.0, inner.top() + 16.0, inner.width() - 120.0, "Vibe Mode · Local Voice", Weight::SemiBold, p.foreground);
    paint_chip(painter, Pos2::new(inner.right() - 88.0, inner.top() + 7.0), "On-device", p.surface2, p.border_accent, p.status_success);

    // Ambient waveform center
    let wave_cy = inner.top() + inner.height() * 0.43;
    let bars: usize = 19;
    let bar_w = 5.0;
    let bar_gap = 5.0;
    let total_w = bars as f32 * bar_w + (bars - 1) as f32 * bar_gap;
    let start_x = (inner.center().x - total_w * 0.5).round();
    let t = if animate {
        ui.ctx().request_repaint();
        (ui.ctx().input(|i| i.time) % 60.0) as f32
    } else {
        0.0
    };
    let max_h = (inner.height() * 0.30).clamp(32.0, 74.0);
    for i in 0..bars {
        let norm = (i as f32 / (bars - 1) as f32) * 2.0 - 1.0;
        let envelope = (1.0 - norm * norm).max(0.18);
        let wave = if animate {
            0.55 + 0.45 * (t * 3.4 + i as f32 * 0.55).sin().abs()
        } else {
            0.45 + 0.45 * ((i as f32 * 0.85).cos().abs())
        };
        let h = (max_h * envelope * wave).max(8.0).round();
        let x = start_x + i as f32 * (bar_w + bar_gap);
        let bar_rect = Rect::from_center_size(Pos2::new(x + bar_w * 0.5, wave_cy), Vec2::new(bar_w, h));
        let color = if i % 2 == 0 { p.accent } else { p.accent_bright };
        painter.rect_filled(bar_rect, 2.5, color);
    }

    // Live transcript box
    let quote_box = Rect::from_min_max(
        Pos2::new(inner.left() + 14.0, wave_cy + max_h * 0.5 + 14.0),
        Pos2::new(inner.right() - 14.0, inner.bottom() - ui_row(34.0)),
    );
    painter.rect(quote_box, 6, p.surface1, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    icon(painter, Icon::MicVocal, Pos2::new(quote_box.left() + 14.0, quote_box.center().y), 12.0, p.accent_text());
    text(
        painter,
        quote_box.left() + 26.0,
        quote_box.center().y,
        quote_box.width() - 36.0,
        "\"Refactor the auth middleware and run tests\"",
        Weight::Medium,
        p.foreground,
    );

    // Bottom shortcut & engine badges
    let fy = inner.bottom() - ui_row(24.0);
    let mut fx = inner.left() + 14.0;
    fx += paint_chip(painter, Pos2::new(fx, fy), "Hold Space · Dictate", p.surface2, p.border, p.foreground_muted) + 6.0;
    fx += paint_chip(painter, Pos2::new(fx, fy), "transcribe.cpp / sherpa-onnx", p.surface2, p.border, p.foreground_muted) + 6.0;
    if fx + 72.0 < inner.right() {
        paint_chip(painter, Pos2::new(fx, fy), "Ctrl+Shift+J", p.surface2, p.border, p.foreground_muted);
    }
}

fn paint_feature_observability(painter: &Painter, p: &Palette, rect: Rect) {
    let inner = rect.shrink(10.0);
    let gap = 6.0;
    let tile_h = ui_row(52.0);
    let tile_w = ((inner.width() - gap * 2.0) / 3.0).floor();

    // Top metric tiles: CPU, GPU/VRAM, Native UI frame budget
    for (idx, (ic, title, value, fill_frac, bar_color)) in [
        (Icon::Cpu, "CPU", "18%", 0.28_f32, p.accent),
        (Icon::Gpu, "GPU / VRAM", "4.2 GB", 0.54_f32, p.dot_warning),
        (Icon::Gauge, "UI Frame", "0.42 ms", 0.42_f32, p.dot_success),
    ]
    .into_iter()
    .enumerate()
    {
        let tile = Rect::from_min_size(Pos2::new(inner.left() + idx as f32 * (tile_w + gap), inner.top()), Vec2::new(tile_w, tile_h));
        painter.rect(tile, 7, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
        icon(painter, ic, Pos2::new(tile.left() + 12.0, tile.top() + 13.0), 10.0, p.foreground_muted);
        text(painter, tile.left() + 22.0, tile.top() + 13.0, tile.width() - 28.0, title, Weight::Regular, p.foreground_muted);
        text(painter, tile.left() + 10.0, tile.top() + 30.0, tile.width() - 18.0, value, Weight::SemiBold, p.foreground);
        let track = Rect::from_min_size(Pos2::new(tile.left() + 10.0, tile.bottom() - 9.0), Vec2::new(tile.width() - 20.0, 3.0));
        painter.rect_filled(track, 1.5, p.surface3);
        painter.rect_filled(track.with_max_x(track.left() + (track.width() * fill_frac).round()), 1.5, bar_color);
    }

    // Middle strip: Statistics sparkline + Daemon hot-reload status
    let mid_h = ui_row(58.0);
    let mid = Rect::from_min_size(Pos2::new(inner.left(), inner.top() + tile_h + gap), Vec2::new(inner.width(), mid_h));
    painter.rect(mid, 7, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    icon(painter, Icon::ChartColumn, Pos2::new(mid.left() + 12.0, mid.top() + 13.0), 10.5, p.accent_text());
    text(painter, mid.left() + 23.0, mid.top() + 13.0, mid.width() - 150.0, "Statistics & DB health", Weight::SemiBold, p.foreground);
    paint_chip(painter, Pos2::new(mid.right() - 126.0, mid.top() + 5.0), "Hot-reload · 0 dropped", p.surface2, p.border, p.status_success);

    let spark_samples: [f32; 16] = [0.22, 0.35, 0.28, 0.46, 0.58, 0.40, 0.65, 0.72, 0.55, 0.80, 0.68, 0.75, 0.90, 0.64, 0.78, 0.86];
    let chart = Rect::from_min_max(Pos2::new(mid.left() + 10.0, mid.top() + 26.0), Pos2::new(mid.right() - 10.0, mid.bottom() - 8.0));
    let step = chart.width() / spark_samples.len() as f32;
    for (i, sample) in spark_samples.into_iter().enumerate() {
        let bh = (chart.height() * sample).max(3.0).round();
        let bx = chart.left() + i as f32 * step;
        let bar = Rect::from_min_max(Pos2::new(bx + 1.0, chart.bottom() - bh), Pos2::new((bx + step - 2.0).max(bx + 2.0), chart.bottom()));
        let col = if i >= 13 { p.accent } else { p.accent.gamma_multiply(0.55) };
        painter.rect_filled(bar, 1.5, col);
    }

    // Bottom panel: Syntax-highlighted diff preview
    let diff = Rect::from_min_max(Pos2::new(inner.left(), mid.bottom() + gap), inner.max);
    painter.rect(diff, 7, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    icon(painter, Icon::FileDiff, Pos2::new(diff.left() + 12.0, diff.top() + 13.0), 10.0, p.foreground_muted);
    text(painter, diff.left() + 23.0, diff.top() + 13.0, diff.width() - 32.0, "src/render.rs · Syntax diff", Weight::Medium, p.foreground);
    let line_h = ui_row(15.0);
    let rows = [
        (p.diff_del_bg, p.diff_del_text, "- let frame = rebuild_full_tree(state);"),
        (p.diff_add_bg, p.diff_add_text, "+ let frame = replay_retained_pane(state);"),
        (Color32::TRANSPARENT, p.foreground_muted, "  debug_assert!(frame.layout_us < 1000.0);"),
    ];
    for (idx, (bg, fg, code)) in rows.into_iter().enumerate() {
        let ry = diff.top() + ui_row(24.0) + idx as f32 * line_h;
        if ry + line_h > diff.bottom() - 2.0 {
            break;
        }
        let row_r = Rect::from_min_size(Pos2::new(diff.left() + 6.0, ry), Vec2::new(diff.width() - 12.0, line_h));
        if bg != Color32::TRANSPARENT {
            painter.rect_filled(row_r, 3, bg);
        }
        let galley = truncated_galley(painter, code, ui_mono(9.0), fg, row_r.width() - 10.0);
        painter.galley(top_left(painter, row_r.left() + 5.0, row_r.center().y, galley.size().y), galley, fg);
    }
}

fn paint_feature_manager(ui: &mut Ui, painter: &Painter, p: &Palette, rect: Rect, animate: bool) {
    let inner = rect.shrink(10.0);
    painter.rect(inner, 8, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);

    const SCENE_SECS: f64 = 4.0;
    const TOTAL_SECS: f64 = SCENE_SECS * 4.0;
    let now = ui.ctx().input(|i| i.time);
    let start = ui
        .ctx()
        .data_mut(|data| *data.get_temp_mut_or(Id::unique("setup_preview_manager_start"), now));
    let elapsed_f64 = if animate {
        ui.ctx().request_repaint();
        (now - start).max(0.0) % TOTAL_SECS
    } else {
        1.8
    };
    let scene_idx = ((elapsed_f64 / SCENE_SECS).floor() as usize).min(3);
    let scene_t = (elapsed_f64 - scene_idx as f64 * SCENE_SECS) as f32;

    let footer_h = ui_row(26.0);
    let body = Rect::from_min_max(
        inner.min,
        Pos2::new(inner.right(), (inner.bottom() - footer_h).max(inner.top() + 80.0)),
    );

    // Mini sticky left sidebar showing Manager pinned at the very top.
    let side_w = (body.width() * 0.28).clamp(84.0, 118.0).round();
    let side = Rect::from_min_max(body.min, Pos2::new(body.left() + side_w, body.bottom()));
    painter.rect_filled(
        side,
        CornerRadius { nw: 8, ne: 0, sw: 0, se: 0 },
        p.surface_sidebar,
    );
    painter.vline(side.right(), side.y_range(), Stroke::new(1.0, p.border));

    let mgr_row = Rect::from_min_size(
        Pos2::new(side.left() + 6.0, side.top() + 8.0),
        Vec2::new(side.width() - 12.0, ui_row(22.0)),
    );
    painter.rect(
        mgr_row,
        5,
        p.surface_sidebar_selected,
        Stroke::new(1.0, p.accent_bright.gamma_multiply(0.75)),
        StrokeKind::Inside,
    );
    icon(
        painter,
        Icon::Sparkles,
        Pos2::new(mgr_row.left() + 10.0, mgr_row.center().y),
        10.5,
        p.accent_bright,
    );
    text(
        painter,
        mgr_row.left() + 20.0,
        mgr_row.center().y,
        mgr_row.width() - 34.0,
        "Manager",
        Weight::SemiBold,
        p.foreground,
    );
    icon(
        painter,
        Icon::Pin,
        Pos2::new(mgr_row.right() - 8.0, mgr_row.center().y),
        9.0,
        p.foreground_muted,
    );
    painter.hline(
        (side.left() + 6.0)..=(side.right() - 6.0),
        mgr_row.bottom() + 6.0,
        Stroke::new(1.0, p.border),
    );
    for (idx, name) in ["Inbox", "Tools", "turbopaseo", "sortie-vm"].into_iter().enumerate() {
        let ry = mgr_row.bottom() + 16.0 + idx as f32 * ui_row(17.0);
        if ry + 8.0 > side.bottom() {
            break;
        }
        text(
            painter,
            side.left() + 10.0,
            ry,
            side.width() - 18.0,
            name,
            if idx < 2 { Weight::Medium } else { Weight::Regular },
            p.foreground_muted,
        );
    }

    // Right pane: Manager prompt banner + live action demonstration stage.
    let main = Rect::from_min_max(Pos2::new(side.right() + 8.0, body.top() + 8.0), body.max - Vec2::new(8.0, 6.0));
    let prompt_h = ui_row(24.0);
    let prompt_box = Rect::from_min_size(main.min, Vec2::new(main.width(), prompt_h));
    painter.rect(prompt_box, 6, p.surface2, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    icon(
        painter,
        Icon::Sparkles,
        Pos2::new(prompt_box.left() + 11.0, prompt_box.center().y),
        10.5,
        p.accent_text(),
    );
    let shortcut = crate::ui::manager_dictation::shortcut_label();
    let prompt_text = match scene_idx {
        0 => "\"Show me where to configure terminal font size\"".to_owned(),
        1 => "\"Open the chat about sortie cargo...\"".to_owned(),
        2 => "\"Enable the Sortie plugin\"".to_owned(),
        _ => format!("Hold {shortcut} anywhere -> Ask Manager"),
    };
    text(
        painter,
        prompt_box.left() + 22.0,
        prompt_box.center().y,
        prompt_box.width() - 28.0,
        &prompt_text,
        Weight::Medium,
        p.foreground,
    );

    let stage = Rect::from_min_max(Pos2::new(main.left(), prompt_box.bottom() + 8.0), main.max);
    painter.rect(stage, 6, p.surface1, Stroke::new(1.0, p.border), StrokeKind::Inside);

    match scene_idx {
        0 => {
            // Scene 1: Settings -> Text and layout with live RTS radar ping on Terminal font size.
            text(
                painter,
                stage.left() + 10.0,
                stage.top() + 13.0,
                stage.width() - 20.0,
                "Settings · Text and layout",
                Weight::SemiBold,
                p.foreground,
            );
            let row_h = ui_row(22.0);
            let mut target_rect = Rect::NOTHING;
            for (idx, (label, value, is_target)) in [
                ("Interface font", "14 px", false),
                ("Code font", "12 px", false),
                ("Terminal font size", "13 px", true),
            ]
            .into_iter()
            .enumerate()
            {
                let ry = stage.top() + ui_row(26.0) + idx as f32 * (row_h + 5.0);
                let row = Rect::from_min_size(
                    Pos2::new(stage.left() + 8.0, ry),
                    Vec2::new(stage.width() - 16.0, row_h),
                );
                painter.rect(
                    row,
                    5,
                    if is_target { p.surface2 } else { p.surface0 },
                    Stroke::new(1.0, p.border),
                    StrokeKind::Inside,
                );
                text(
                    painter,
                    row.left() + 8.0,
                    row.center().y,
                    row.width() * 0.56,
                    label,
                    if is_target { Weight::SemiBold } else { Weight::Regular },
                    if is_target { p.foreground } else { p.foreground_muted },
                );
                let track_w = (row.width() * 0.24).clamp(32.0, 56.0);
                let track = Rect::from_min_size(
                    Pos2::new(row.right() - track_w - 36.0, row.center().y - 1.5),
                    Vec2::new(track_w, 3.0),
                );
                painter.rect_filled(track, 1.5, p.surface3);
                painter.rect_filled(track.with_max_x(track.left() + track.width() * 0.55), 1.5, p.accent);
                text(
                    painter,
                    row.right() - 30.0,
                    row.center().y,
                    28.0,
                    value,
                    Weight::Medium,
                    p.foreground,
                );
                if is_target {
                    target_rect = row;
                }
            }
            if target_rect.is_positive() && (!animate || scene_t >= 0.55) {
                let ping_t = if animate { (scene_t - 0.55).max(0.0) } else { 0.8 };
                crate::ui::ping::paint_radar_ping(
                    painter,
                    p,
                    target_rect,
                    ping_t,
                    Some("Terminal font size"),
                    animate,
                );
            }
        }
        1 => {
            // Scene 2: Command Center searches past chats and jumps into the match.
            let opened = animate && scene_t >= 2.8;
            if !opened {
                text(
                    painter,
                    stage.left() + 10.0,
                    stage.top() + 13.0,
                    stage.width() - 20.0,
                    "Command Center · Conversations",
                    Weight::SemiBold,
                    p.foreground,
                );
                let query_full = "sortie cargo";
                let shown_chars = if animate {
                    ((scene_t / 1.4).clamp(0.0, 1.0) * query_full.len() as f32).round() as usize
                } else {
                    query_full.len()
                };
                let typed = &query_full[..shown_chars.min(query_full.len())];
                let search_r = Rect::from_min_size(
                    Pos2::new(stage.left() + 8.0, stage.top() + ui_row(25.0)),
                    Vec2::new(stage.width() - 16.0, ui_row(20.0)),
                );
                painter.rect(search_r, 5, p.surface0, Stroke::new(1.0, p.accent_bright), StrokeKind::Inside);
                icon(painter, Icon::Search, Pos2::new(search_r.left() + 10.0, search_r.center().y), 10.0, p.accent_text());
                text(painter, search_r.left() + 20.0, search_r.center().y, search_r.width() - 26.0, typed, Weight::Medium, p.foreground);

                let hit = Rect::from_min_size(
                    Pos2::new(stage.left() + 8.0, search_r.bottom() + 8.0),
                    Vec2::new(stage.width() - 16.0, ui_row(26.0)),
                );
                painter.rect(hit, 5, p.surface_sidebar_selected, Stroke::new(1.0, p.accent_bright), StrokeKind::Inside);
                icon(painter, Icon::MessageSquare, Pos2::new(hit.left() + 10.0, hit.center().y), 10.5, p.accent_text());
                text(painter, hit.left() + 21.0, hit.center().y - 5.0, hit.width() - 28.0, "Sortie cargo test runner", Weight::SemiBold, p.foreground);
                text(painter, hit.left() + 21.0, hit.center().y + 6.0, hit.width() - 28.0, "turbopaseo · 2 days ago", Weight::Regular, p.foreground_muted);
            } else {
                let header = Rect::from_min_size(
                    Pos2::new(stage.left() + 8.0, stage.top() + 8.0),
                    Vec2::new(stage.width() - 16.0, ui_row(22.0)),
                );
                painter.rect(header, 5, p.surface2, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
                icon(painter, Icon::MessageSquare, Pos2::new(header.left() + 10.0, header.center().y), 10.5, p.dot_success);
                text(painter, header.left() + 21.0, header.center().y, header.width() - 28.0, "Sortie cargo test runner", Weight::SemiBold, p.foreground);
                text(painter, stage.left() + 10.0, header.bottom() + 14.0, stage.width() - 20.0, "Resumed conversation from 2 days ago.", Weight::Regular, p.foreground_muted);
                crate::ui::ping::paint_radar_ping(painter, p, header, (scene_t - 2.8).max(0.0), Some("Chat opened"), animate);
            }
        }
        2 => {
            // Scene 3: Settings -> Plugins where Manager flips Sortie plugin toggle On.
            text(
                painter,
                stage.left() + 10.0,
                stage.top() + 13.0,
                stage.width() - 20.0,
                "Settings · Plugins",
                Weight::SemiBold,
                p.foreground,
            );
            let card_r = Rect::from_min_size(
                Pos2::new(stage.left() + 8.0, stage.top() + ui_row(28.0)),
                Vec2::new(stage.width() - 16.0, ui_row(38.0)),
            );
            painter.rect(card_r, 6, p.surface2, Stroke::new(1.0, p.border), StrokeKind::Inside);
            icon(painter, Icon::Server, Pos2::new(card_r.left() + 14.0, card_r.center().y), 12.0, p.accent_text());
            text(painter, card_r.left() + 26.0, card_r.center().y - 6.0, card_r.width() - 80.0, "Sortie", Weight::SemiBold, p.foreground);
            let on = !animate || scene_t >= 1.35;
            text(
                painter,
                card_r.left() + 26.0,
                card_r.center().y + 7.0,
                card_r.width() - 80.0,
                if on { "Enabled · VMs ready" } else { "Disabled" },
                Weight::Regular,
                if on { p.status_success } else { p.foreground_muted },
            );

            // Toggle switch pill on the right edge of the plugin row.
            let toggle = Rect::from_min_size(
                Pos2::new(card_r.right() - 36.0, card_r.center().y - 8.0),
                Vec2::new(28.0, 16.0),
            );
            let slide = if animate {
                ((scene_t - 1.25) / 0.25).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let track_fill = if slide > 0.5 { p.accent } else { p.surface3 };
            painter.rect_filled(toggle, 8, track_fill);
            let knob_x = toggle.left() + 8.0 + slide * 12.0;
            painter.circle_filled(Pos2::new(knob_x, toggle.center().y), 5.5, p.on_accent(p.accent));

            if on {
                let ping_t = if animate { (scene_t - 1.35).max(0.0) } else { 0.8 };
                crate::ui::ping::paint_radar_ping(painter, p, card_r, ping_t, Some("Sortie enabled"), animate);
            }
        }
        _ => {
            // Scene 4: Hold Cmd+Space (macOS) / Alt+Space (Linux & Windows) anywhere -> centered
            // Manager Dictation prompt with live waveform -> send straight to Manager.
            let sent = animate && scene_t >= 2.85;
            let key_label = format!("Hold {shortcut}");
            let held = !sent && (!animate || scene_t >= 0.35);
            let key_fill = if held { p.accent } else { p.surface2 };
            let key_fg = if held { p.on_accent(p.accent) } else { p.foreground_muted };
            paint_chip(painter, Pos2::new(stage.left() + 8.0, stage.top() + 7.0), &key_label, key_fill, p.accent_bright, key_fg);

            // Centered floating dictation modal inside stage.
            let modal = Rect::from_center_size(
                Pos2::new(stage.center().x, stage.center().y + 10.0),
                Vec2::new((stage.width() - 24.0).max(120.0), (stage.height() - 36.0).clamp(58.0, 92.0)),
            );
            painter.rect(
                modal,
                8,
                p.surface0,
                Stroke::new(1.5, if sent { p.status_success } else { p.accent_bright }),
                StrokeKind::Inside,
            );
            icon(
                painter,
                Icon::MicVocal,
                Pos2::new(modal.left() + 13.0, modal.top() + 13.0),
                11.0,
                if sent { p.status_success } else { p.accent_bright },
            );
            text(
                painter,
                modal.left() + 24.0,
                modal.top() + 13.0,
                modal.width() - 32.0,
                if sent { "Sent to Manager" } else { "Ask Manager · Listening" },
                Weight::SemiBold,
                p.foreground,
            );

            // Animated voice waveform bars inside the modal.
            let wave_cy = modal.top() + modal.height() * 0.50;
            let bars: usize = 15;
            let bar_w = 3.0;
            let gap = 4.0;
            let total_w = bars as f32 * bar_w + (bars - 1) as f32 * gap;
            let start_x = (modal.center().x - total_w * 0.5).round();
            for i in 0..bars {
                let norm = (i as f32 / (bars - 1) as f32) * 2.0 - 1.0;
                let env = (1.0 - norm * norm * 0.8).max(0.2);
                let amp = if sent {
                    0.22
                } else if animate {
                    0.35 + 0.65 * (scene_t * 5.0 + i as f32 * 0.6).sin().abs()
                } else {
                    0.55 + 0.35 * ((i as f32 * 0.9).cos().abs())
                };
                let bh = (18.0 * env * amp).max(4.0).round();
                let bx = start_x + i as f32 * (bar_w + gap);
                let bar = Rect::from_center_size(Pos2::new(bx + bar_w * 0.5, wave_cy), Vec2::new(bar_w, bh));
                painter.rect_filled(bar, 1.5, if sent { p.status_success } else { p.accent_bright });
            }

            let transcript = "\"Pin turbopaseo and open Sortie\"";
            let shown_len = if animate && !sent {
                ((scene_t / 2.2).clamp(0.15, 1.0) * transcript.len() as f32).round() as usize
            } else {
                transcript.len()
            };
            text(
                painter,
                modal.left() + 10.0,
                modal.bottom() - 12.0,
                modal.width() - 20.0,
                &transcript[..shown_len.min(transcript.len())],
                Weight::Regular,
                p.foreground_muted,
            );
            if sent {
                crate::ui::ping::paint_radar_ping(painter, p, mgr_row, (scene_t - 2.85).max(0.0), None, animate);
            }
        }
    }

    // Bottom 4-step showcase indicator strip.
    painter.hline(inner.x_range().shrink(1.0), body.bottom(), Stroke::new(1.0, p.border));
    let fy = body.bottom() + (footer_h - ui_row(18.0)) * 0.5;
    let mut fx = inner.left() + 8.0;
    for (idx, chip_label) in [
        "1 Ping".to_owned(),
        "2 Find".to_owned(),
        "3 Plugin".to_owned(),
        format!("4 {shortcut}"),
    ]
    .into_iter()
    .enumerate()
    {
        let active_chip = idx == scene_idx;
        let fill = if active_chip { p.surface2 } else { p.surface0 };
        let stroke = if active_chip { p.accent_bright } else { p.border };
        let fg = if active_chip { p.foreground } else { p.foreground_muted };
        fx += paint_chip(painter, Pos2::new(fx, fy), &chip_label, fill, stroke, fg) + 5.0;
    }
}
