//! A small window that shows what the choices of the setup wizard do, while they are made.

use crate::config::{AlertMode, AppConfig, DensityPreset};
use crate::icons::Icon;
use crate::protocol::AgentStatus;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{paint_icon_at, paint_spinner, paint_status_indicator, paint_win2k_icon, truncated_galley};
use crate::ui::{composer_light, home};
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
