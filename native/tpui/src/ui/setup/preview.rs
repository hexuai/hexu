//! A small window that shows what the choices of the setup wizard do, while they are made.

use crate::config::{AlertMode, AppConfig, DensityPreset};
use crate::icons::Icon;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{paint_icon, paint_spinner, paint_truncated_text};
use crate::ui::{composer_light, home};
use crate::{flow, motion};
use egui::emath::GuiRounding as _;
use egui::{Align2, Color32, CornerRadius, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;

/// The size of the preview against the window.
const SCALE: f32 = 0.62;
const TEXT: f32 = 8.5;
const RADIUS: u8 = 10;
/// The height of the part that shows, without the scale of the interface font.
pub(super) const HEIGHT: f32 = 252.0;

/// The part of the window that the choices of a step are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scene {
    Conversation,
    /// The new conversation screen, with its animation.
    Home,
    /// A conversation, with what happens when the agent is done or asks.
    Messages,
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
    fn of(d: &AppConfig) -> Self {
        let part = |name: &str, on| flow::presence(Id::unique("setup_preview").with(name), on);
        Self {
            agents: part("agents", d.sidebar_show_agents),
            subagents: part("subagents", d.sidebar_show_agents && d.list_subagents),
            cpu: part("cpu", d.show_cpu_use),
            overview: part("overview", d.show_overview),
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
    let mut parts = vec![format!("{} rows", d.density.label().to_lowercase())];
    for (on, name) in [
        (d.sidebar_show_agents, "agents"),
        (d.sidebar_show_agents && d.list_subagents, "subagents"),
        (d.show_cpu_use, "CPU activity"),
        (d.show_overview, "overview"),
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
    paint(&inside, p, d, scene, rect);
    ui.painter().rect_stroke(rect, RADIUS, Stroke::new(1.0, outer.border_accent), StrokeKind::Inside);
}

fn paint(ui: &Ui, p: &Palette, d: &AppConfig, scene: Scene, rect: Rect) {
    let parts = Parts::of(d);
    let bar = ui_row(20.0);
    let side = (rect.width() * 0.36).clamp(112.0, 176.0).round();
    let split = rect.left() + side;
    paint_sidebar(ui, p, d, &parts, rect.with_max_x(split));

    let room = (rect.width() * 0.26).clamp(84.0, 150.0).round();
    let overview = (room * parts.overview).round_to_pixels(ui.pixels_per_point());
    let main = Rect::from_min_max(Pos2::new(split, rect.top() + bar), rect.max - Vec2::splat(5.0));
    let main = main.with_max_x(main.right() - overview);
    let painter = ui.painter();
    let middle = rect.top() + bar * 0.5 + 1.0;
    let tab = Rect::from_center_size(Pos2::new(split + 41.0, middle), Vec2::new(82.0, ui_row(13.0)));
    painter.rect_filled(tab, 3, p.surface3);
    let is_home = scene == Scene::Home;
    let name = if is_home { "New conversation" } else { "Add dark mode" };
    text(painter, tab.left() + 5.0, middle, tab.width() - 8.0, name, Weight::Medium, p.foreground);
    painter.rect(main, 6, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);

    let composer = Rect::from_min_max(Pos2::new(main.left() + 9.0, main.bottom() - 9.0 - ui_row(32.0)), main.max - Vec2::splat(9.0));
    let above = Rect::from_min_max(main.min + Vec2::new(9.0, 8.0), Pos2::new(composer.right(), composer.top() - 5.0));
    if is_home {
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(main));
        let sky = main.with_max_y(composer.top() - 2.0);
        area.set_clip_rect(sky.shrink(1.0).intersect(ui.clip_rect()));
        let animate = motion::is_on() && d.animate_interface && d.animate_home;
        home::show_hero(&area, p, sky, sky.center(), animate);
    } else {
        paint_conversation(&ui.new_child(egui::UiBuilder::new().max_rect(above)), p, d, &parts, above);
    }
    paint_composer(ui, p, d, scene, composer);
    if parts.overview > 0.0 {
        let area = Rect::from_min_size(Pos2::new(main.right() + 6.0, main.top()), Vec2::new(room - 6.0, main.height()));
        paint_overview(&faded(ui, parts.overview), p, area);
    }
    if scene == Scene::Messages {
        paint_alert(ui, p, d, main);
    }
}

/// `ui` for something of which only the share `part` shows.
fn faded(ui: &Ui, part: f32) -> Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
    child.multiply_opacity(part);
    child
}

fn text(painter: &Painter, x: f32, cy: f32, room: f32, text: &str, weight: Weight, color: Color32) -> f32 {
    paint_truncated_text(painter, x, cy, room, text, ui_font(weight, TEXT), color)
}

fn text_right(painter: &Painter, right: f32, cy: f32, text: &str, color: Color32) -> f32 {
    painter.text(Pos2::new(right, cy), Align2::RIGHT_CENTER, text, ui_font(Weight::Regular, TEXT - 0.5), color).left()
}

#[derive(Clone, Copy)]
enum Mark {
    Project(&'static str, Color32),
    Working,
    Dot(Color32),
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

fn paint_sidebar(ui: &Ui, p: &Palette, d: &AppConfig, parts: &Parts, area: Rect) {
    let painter = ui.painter();
    let left = area.left() + 9.0;
    let right = area.right() - 7.0;
    let mut y = area.top() + ui_row(20.0) * 0.5 + 1.0;
    text(painter, left, y, 60.0, "Paseo", Weight::SemiBold, p.foreground);
    paint_icon(ui, Icon::Search, Pos2::new(right - 4.0, y), 8.0, p.foreground_muted);
    y = area.top() + ui_row(22.0);
    let nav = scaled("nav", d.density.sidebar_nav_row_height());
    for (icon, name, count) in [(Icon::Inbox, "Inbox", "2"), (Icon::Activity, "Working", "1")] {
        let cy = y + nav * 0.5;
        paint_icon(ui, icon, Pos2::new(left + 4.0, cy), 8.0, p.foreground_muted);
        text(painter, left + 13.0, cy, 60.0, name, Weight::Regular, p.foreground_muted);
        text_right(painter, right, cy, count, p.foreground_muted);
        y += nav;
    }
    y += scaled("section", d.density.sidebar_section_gap() + 6.0);

    let [purple, red] = ["acme-web", "api"].map(crate::theme::identity_color);
    let row = |part, level, mark, name, detail, age| Row { part, level, mark, name, detail, age, cpu: None, selected: false };
    let idle = Mark::Dot(p.dot_idle);
    let rows = [
        Row { cpu: Some("120%"), ..row(1.0, 0.0, Mark::Project("A", purple), "acme-web", "2 workspaces", "2") },
        Row { cpu: Some("120%"), selected: true, ..row(1.0, 1.0, Mark::Working, "Add dark mode", "dark-mode", "now") },
        row(parts.agents, 2.0, Mark::Working, "Write the switch", "Working", "now"),
        row(parts.subagents, 3.0, Mark::Working, "Check contrast", "Subagent", "now"),
        row(parts.agents, 2.0, Mark::Dot(p.dot_success), "Pick the colors", "Done", "4m"),
        row(1.0, 1.0, idle, "Redesign", "redesign", "1h"),
        row(1.0, 0.0, Mark::Project("A", red), "api", "1 workspace", "1"),
        row(1.0, 1.0, Mark::Dot(p.dot_warning), "Rate limiting", "limits", "2m"),
        row(parts.agents, 2.0, Mark::Dot(p.dot_warning), "Find the limit", "Asks a question", "2m"),
        row(1.0, 1.0, idle, "Clean up logs", "logs", "3d"),
    ];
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
        let space = Rect::from_min_size(Pos2::new(area.left() + 4.0, y), Vec2::new(area.width() - 8.0, height * row.part));
        y += (height + gap) * row.part;
        if space.top() > area.bottom() {
            break;
        }
        paint_row(&faded(ui, row.part), p, row, space, two_lines, parts.cpu);
    }
}

fn paint_row(ui: &Ui, p: &Palette, row: &Row, space: Rect, two_lines: f32, cpu: f32) {
    let painter = ui.painter();
    if row.selected {
        painter.rect_filled(space, 3, p.surface_sidebar_selected);
    }
    let cy = space.center().y;
    let name_y = cy - ui_row(4.6) * two_lines;
    let x = space.left() + 9.0 + row.level * 7.0;
    match row.mark {
        Mark::Project(initial, color) => {
            painter.rect_filled(Rect::from_center_size(Pos2::new(x, name_y), Vec2::splat(9.0)), 2, color);
            painter.text(Pos2::new(x, name_y), Align2::CENTER_CENTER, initial, ui_font(Weight::SemiBold, 6.5), Color32::WHITE);
        }
        Mark::Working => paint_spinner(painter, Pos2::new(x, name_y), 3.0, p.dot_running, ui.input(|i| i.time)),
        Mark::Dot(color) => {
            painter.circle_filled(Pos2::new(x, name_y), 2.0, color);
        }
    }
    let mut right = text_right(painter, space.right() - 4.0, name_y, row.age, p.foreground_extra_muted);
    if let Some(percent) = row.cpu.filter(|_| cpu > 0.0) {
        let color = p.status_warning.gamma_multiply(cpu);
        right = text_right(painter, right - 4.0, name_y, percent, color) - 9.0;
        paint_icon(ui, Icon::Cpu, Pos2::new(right + 4.0, name_y), 7.0, color);
    }
    let left = x + 8.0;
    let color = if row.selected { p.foreground } else { p.foreground_muted };
    let weight = if row.selected { Weight::Medium } else { Weight::Regular };
    text(painter, left, name_y, right - 4.0 - left, row.name, weight, color);
    if two_lines > 0.0 {
        let color = p.foreground_extra_muted.gamma_multiply(two_lines);
        text(painter, left, cy + ui_row(5.4), space.right() - 4.0 - left, row.detail, Weight::Regular, color);
    }
}

fn paint_conversation(ui: &Ui, p: &Palette, d: &AppConfig, parts: &Parts, area: Rect) {
    let painter = ui.painter().with_clip_rect(area.expand2(Vec2::new(4.0, 1.0)).intersect(ui.clip_rect()));
    let line = ui_row(11.0);
    let gap = scaled("message", d.density.message_gap());
    let width = area.width();
    let sent = "Add a dark theme";
    let galley = painter.layout_no_wrap(sent.to_owned(), ui_font(Weight::Regular, TEXT), p.foreground);
    let bubble = Vec2::new((galley.size().x + 14.0).min(width), line + 5.0);
    let bubble = Rect::from_min_size(Pos2::new(area.right() - bubble.x, area.top()), bubble);
    painter.rect_filled(bubble, 5, p.surface3);
    painter.galley(bubble.center() - galley.size() * 0.5, galley, p.foreground);

    let mut y = bubble.bottom() + gap;
    let row = |y: f32| y + line * 0.5;
    let turn = egui::emath::Rot2::from_angle(std::f32::consts::FRAC_PI_2 * parts.reasoning);
    let tip = Pos2::new(area.left() + 3.0, row(y));
    let chevron = [Vec2::new(-1.2, -2.4), Vec2::new(1.2, 0.0), Vec2::new(-1.2, 2.4)].map(|at| tip + turn * at);
    painter.add(egui::Shape::line(chevron.to_vec(), Stroke::new(1.0, p.foreground_muted)));
    text(&painter, area.left() + 10.0, row(y), width - 10.0, "Thought for 6 s", Weight::Regular, p.foreground_muted);
    y += line;
    if parts.reasoning > 0.0 {
        let faded = faded(ui, parts.reasoning);
        let painter = faded.painter().with_clip_rect(painter.clip_rect());
        let top = y;
        for thought in ["All colors are in one file, so", "one switch can change them."] {
            text(&painter, area.left() + 10.0, row(y), width - 10.0, thought, Weight::Regular, p.foreground_extra_muted);
            y += line * parts.reasoning;
        }
        painter.vline(area.left() + 3.0, top..=y, Stroke::new(1.0, p.border_accent));
    }
    y += gap * 0.6;
    paint_icon(&ui.new_child(egui::UiBuilder::new().max_rect(area)), Icon::FileText, Pos2::new(area.left() + 4.0, row(y)), 8.0, p.foreground_muted);
    let mut x = area.left() + 12.0;
    x += text(&painter, x, row(y), width - 12.0, "Edit theme.css", Weight::Medium, p.foreground) + 6.0;
    x += text(&painter, x, row(y), area.right() - x, "+42", Weight::Regular, p.diff_add_text) + 4.0;
    text(&painter, x, row(y), area.right() - x, "−3", Weight::Regular, p.diff_del_text);
    y += line + gap * 0.6;
    for answer in ["The theme is ready. Next I’ll add", "the switch to the settings."] {
        text(&painter, area.left(), row(y), width, answer, Weight::Regular, p.foreground);
        y += line;
    }
    y += gap * 0.6;
    paint_spinner(&painter, Pos2::new(area.left() + 4.0, row(y)), 3.0, p.dot_running, ui.input(|i| i.time));
    text(&painter, area.left() + 12.0, row(y), width - 12.0, "Working · 12 s", Weight::Regular, p.foreground_muted);
}

fn paint_composer(ui: &Ui, p: &Palette, d: &AppConfig, scene: Scene, area: Rect) {
    let painter = ui.painter();
    painter.rect(area, 6, p.surface1, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    if scene != Scene::Home && d.animate_interface && !motion::is_calm() {
        composer_light::show_sample(ui, p, area, 6);
    }
    let y = area.top() + ui_row(10.0);
    text(painter, area.left() + 7.0, y, area.width() - 14.0, "Message the agent", Weight::Regular, p.foreground_muted);
    let button = Pos2::new(area.right() - 11.0, area.bottom() - 10.0);
    painter.circle_filled(button, 6.0, p.accent);
    paint_icon(ui, Icon::ArrowUp, button, 8.0, p.on_accent(p.accent));
    let how = if scene == Scene::Messages { format!("{} sends", d.send_shortcut.label()) } else { "Opus 5.6 · High".to_owned() };
    text(painter, area.left() + 7.0, button.y, area.width() - 30.0, &how, Weight::Regular, p.foreground_extra_muted);
}

fn paint_overview(ui: &Ui, p: &Palette, area: Rect) {
    let painter = ui.painter();
    painter.rect(area, 6, p.surface0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let (left, room) = (area.left() + 8.0, area.width() - 14.0);
    let line = ui_row(13.0);
    let mut y = area.top() + 8.0 + line * 0.5;
    text(painter, left, y, room, "Overview", Weight::SemiBold, p.foreground);
    let right = area.right() - 7.0;
    let mut row = |name, value, color| {
        y += line + 1.0;
        text(painter, left, y, room, name, Weight::Regular, p.foreground_muted);
        text_right(painter, right, y, value, color);
        y
    };
    row("Changes", "+42 −3", p.diff_add_text);
    let y = row("Context", "38%", p.foreground) + line * 0.5 + 1.0;
    let track = Rect::from_min_size(Pos2::new(left, y), Vec2::new(right - left, 3.0));
    painter.rect_filled(track, 1, p.surface3);
    painter.rect_filled(track.with_max_x(track.left() + (track.width() * 0.38).round()), 1, p.accent);
    let mut y = y + 6.0 + line * 0.5;
    text(painter, left, y, room, "Tasks", Weight::Medium, p.foreground);
    text_right(painter, right, y, "2/3", p.foreground_muted);
    for (task, is_done) in [("Pick the colors", true), ("Edit the theme", true), ("Add the switch", false)] {
        y += line;
        let at = Pos2::new(left + 3.0, y);
        if is_done {
            painter.circle_filled(at, 2.5, p.dot_success);
        } else {
            painter.circle_stroke(at, 2.5, Stroke::new(1.0, p.foreground_muted));
        }
        text(painter, left + 10.0, y, room - 10.0, task, Weight::Regular, p.foreground_muted);
    }
}

/// The message on the desktop that the chosen alerts lead to.
fn paint_alert(ui: &Ui, p: &Palette, d: &AppConfig, area: Rect) {
    let said = match d.alert_mode() {
        AlertMode::Quiet => None,
        AlertMode::NeedsInput => Some("Rate limiting has a question"),
        AlertMode::Standard => Some("Add dark mode is done"),
    };
    let shown = flow::presence(Id::unique("setup_preview").with("alert"), said.is_some());
    let Some(said) = said.filter(|_| shown > 0.0) else { return };
    let ui = &faded(ui, shown);
    let size = Vec2::new((area.width() - 14.0).min(142.0), ui_row(20.0));
    let at = Pos2::new(area.right() - 7.0 - size.x, area.top() + 7.0 - (1.0 - shown) * 12.0);
    let card = Rect::from_min_size(at, size);
    let shadow = egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(60) };
    ui.painter().add(shadow.as_shape(card, CornerRadius::same(5)));
    ui.painter().rect(card, 5, p.surface2, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    paint_icon(ui, Icon::Bell, Pos2::new(card.left() + 10.0, card.center().y), 9.0, p.accent_text());
    text(ui.painter(), card.left() + 19.0, card.center().y, card.width() - 24.0, said, Weight::Medium, p.foreground);
}
