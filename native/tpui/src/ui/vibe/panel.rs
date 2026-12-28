//! Low-power front panel. Each numbered switch selects the agent whose lamps are above it.

use super::{Colors, Groove, MAX_GROOVES, change_volume, fade_out, grooves, next_mood, set_sound, show_label};
use crate::band::{TURN, Touch};
use crate::motion;
use crate::protocol::AgentStatus;
use crate::state::AppState;
use crate::theme::{ui_font, ui_mono};
use crate::ui::widgets::{tooltip, truncated_galley};
use egui::{Align2, Color32, CursorIcon, Id, Mesh, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use fastframe_fonts::Weight;

const PAPER: Color32 = Color32::from_rgb(238, 232, 213);
const STEEL: Color32 = Color32::from_rgb(166, 172, 165);
const WELL: Color32 = Color32::from_rgb(12, 15, 16);
const AMBER: Color32 = Color32::from_rgb(255, 175, 63);
const INK: Color32 = Color32::from_rgb(22, 21, 22);
const RED: Color32 = Color32::from_rgb(255, 85, 51);
const ACTIVITIES: [(Touch, &str); 8] = [
    (Touch::Look, "READ"),
    (Touch::Edit, "EDIT"),
    (Touch::Run, "RUN"),
    (Touch::Think, "THINK"),
    (Touch::Write, "WRITE"),
    (Touch::Ask, "ASK"),
    (Touch::Done, "DONE"),
    (Touch::Fail, "FAIL"),
];

fn rocker(p: &Painter, at: Pos2, height: f32, on: bool) {
    let h = height.min(19.0);
    let base = Rect::from_center_size(at, vec2(h * 1.9, h));
    p.rect_filled(base.translate(vec2(0.0, 1.0)), 3, Color32::from_gray(91));
    p.rect_filled(base, 3, Color32::from_gray(6));
    let side = if on { 1.0 } else { -1.0 };
    let face = Rect::from_center_size(at + vec2(side * h * 0.38, 0.0), vec2(h * 0.94, h - 5.0));
    p.rect_filled(face, 2, if on { PAPER } else { STEEL });
    fade_out(p, face.shrink(0.5), Color32::from_white_alpha(55), Color32::from_black_alpha(64));
    let notch = at - vec2(side * h * 0.48, 0.0);
    p.rect_filled(
        Rect::from_center_size(notch, vec2(h * 0.28, h * 0.5)),
        1,
        if on { AMBER } else { Color32::from_gray(52) },
    );
    for i in [-1.0, 0.0, 1.0] {
        let x = face.center().x + i * 3.0;
        p.vline(x, face.shrink(2.0).y_range(), Stroke::new(1.0, Color32::from_black_alpha(95)));
    }
}

pub(super) fn toggle(ui: &mut Ui, state: &AppState, rect: Rect, colors: &Colors) -> bool {
    let resp = ui.interact(rect, Id::unique("vibe_potato"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let on = state.vibe.potato;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, "Potato mode"));
    let color = if on || resp.hovered() { colors.text } else { colors.muted };
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, "Potato", ui_font(Weight::Medium, 12.5), color);
    rocker(ui.painter(), rect.right_center() - vec2(23.0, 0.0), 18.0, on);
    let tip =
        if on { "Turn off Potato mode" } else { "Potato mode. Use a low-power front panel instead of the record." };
    tooltip(resp, &state.palette, tip, Some("P")).clicked()
}

pub(super) fn mic(ui: &mut Ui, state: &mut AppState, center: Pos2, colors: &Colors) {
    let p = ui.painter();
    p.circle_filled(center + vec2(0.0, 1.0), 24.0, STEEL);
    p.circle_filled(center, 24.0, WELL);
    let key = Colors { label: if state.dictation.is_recording() { RED } else { AMBER }, ..*colors };
    show_label(ui, state, center, 20.0, false, &key);
}

fn lights(groove: &Groove, clock: f64) -> [f32; ACTIVITIES.len()] {
    let mut levels = ACTIVITIES.map(|(touch, _)| match (groove.status, touch) {
        (AgentStatus::NeedsInput, Touch::Ask) | (AgentStatus::Failed, Touch::Fail) => 1.0,
        _ => 0.0,
    });
    for note in groove.notes.iter().rev() {
        let age = clock - note.at;
        if age >= TURN {
            break;
        }
        if age < 0.0 {
            continue;
        }
        if let Some(i) = ACTIVITIES.iter().position(|c| c.0 == note.touch)
            && levels[i] == 0.0
        {
            levels[i] = if motion::is_on() { 0.38 + 0.62 * (1.0 - age as f32 / 2.0).max(0.0) } else { 0.65 };
        }
    }
    levels
}

/// Eight brightness levels share a texture so the whole lamp bank takes one draw.
fn lenses() -> egui::ColorImage {
    const SIDE: usize = 48;
    let mut pixels = vec![Color32::TRANSPARENT; SIDE * SIDE * 8];
    for (index, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (index % (SIDE * 8), index / (SIDE * 8));
        let power = (x / SIDE) as f32 / 7.0;
        let v = vec2((x % SIDE) as f32 - 23.5, y as f32 - 23.5) / 9.0;
        let r = v.length();
        let rgb = Color32::from_rgb;
        *pixel = if r > 1.3 {
            Color32::from_rgb_additive(255, 36, 4).gamma_multiply(power * (1.0 - r / 2.6).max(0.0).powi(2))
        } else if r > 1.12 {
            Color32::from_gray((42.0 + v.y * 31.0) as u8)
        } else if r > 0.96 {
            Color32::BLACK
        } else {
            let glint = (1.0 - (v + vec2(0.26, 0.46)).length() * 3.0).max(0.0);
            let glass = rgb(46, 13, 11).lerp_to_gamma(rgb(88, 27, 14), (v.y * 0.6).max(0.0));
            let hot = rgb(255, 32, 6).lerp_to_gamma(rgb(255, 244, 154), power * (1.0 - r * r).powi(3));
            glass.lerp_to_gamma(hot, (power * 1.5).min(1.0)).lerp_to_gamma(PAPER, 0.63 * glint)
        };
    }
    egui::ColorImage::new([SIDE * 8, SIDE], pixels)
}

fn lamp(mesh: &mut Mesh, at: Pos2, diameter: f32, level: f32) {
    let frame = (level * 7.0).round().clamp(0.0, 7.0);
    let uv = Rect::from_min_max(pos2(frame / 8.0, 0.0), pos2((frame + 1.0) / 8.0, 1.0));
    mesh.add_rect_with_uv(Rect::from_center_size(at, vec2(1.0, 1.0) * diameter * 2.6), uv, Color32::WHITE);
}

fn chassis(p: &Painter, rect: Rect) -> Rect {
    let rim = (rect.height() * 0.032).clamp(6.0, 16.0);
    let ear = (rect.width() * 0.038).min(42.0);
    p.rect_filled(rect.translate(vec2(0.0, 6.0)), 4, Color32::from_black_alpha(138));
    p.rect_filled(rect, 3, Color32::from_rgb(39, 111, 159));
    fade_out(p, rect.shrink(1.0), Color32::from_white_alpha(28), Color32::from_black_alpha(104));
    let inner = rect.shrink2(vec2(ear, rim));
    p.rect(inner, 1, INK, Stroke::new(2.0, Color32::from_gray(6)), StrokeKind::Outside);
    for x in [rect.left() + ear * 0.5, rect.right() - ear * 0.5] {
        for y in [inner.top() + 7.0, inner.bottom() - 7.0] {
            let at = pos2(x, y);
            p.circle_filled(at, 5.5, WELL);
            p.circle_filled(at, 4.2, STEEL);
            let d = vec2(2.4, -2.4);
            p.line_segment([at + d, at - d], Stroke::new(1.5, INK));
        }
        let bar = Rect::from_center_size(pos2(x, rect.center().y), vec2(ear * 0.32, inner.height() * 0.56));
        p.rect_filled(bar.expand(3.0).translate(vec2(2.0, 3.0)), 3, Color32::from_black_alpha(96));
        p.rect_filled(bar, 2, STEEL);
        p.vline(bar.left() + 2.0, bar.shrink(1.0).y_range(), Stroke::new(2.0, PAPER));
        p.vline(bar.right() - 1.5, bar.shrink(1.0).y_range(), Stroke::new(3.0, Color32::from_gray(90)));
        fade_out(p, bar, Color32::from_white_alpha(50), Color32::from_black_alpha(66));
    }
    inner
}

const RUST: Color32 = Color32::from_rgb(211, 67, 26);
const WINE: Color32 = Color32::from_rgb(140, 25, 50);

fn header(p: &Painter, mesh: &mut Mesh, rect: Rect, state: &AppState, c: &Colors) {
    let y = rect.center().y;
    let cell = (rect.height() * 0.57).min(29.0);
    let left = rect.left() + cell * 0.8;
    let boundary = left + cell * 5.7;
    p.rect_filled(rect, 0, WINE);
    p.rect_filled(rect.with_max_x(boundary + cell * 4.8), 0, RUST);
    p.rect_filled(rect.with_max_x(boundary), 0, WELL);
    for (i, letter) in "paseo".chars().enumerate() {
        let at = pos2(left + cell * (i as f32 + 0.5), y);
        p.rect_stroke(Rect::from_center_size(at, vec2(cell, cell)), 0, Stroke::new(1.0, PAPER), StrokeKind::Middle);
        p.text(at - vec2(0.0, 1.0), Align2::CENTER_CENTER, letter, ui_font(Weight::Medium, cell * 0.85), PAPER);
    }
    p.text(pos2(boundary + 0.5 * cell, y), Align2::LEFT_CENTER, "vibe/11", ui_font(Weight::Bold, cell * 1.03), PAPER);
    let input = state.dictation.is_recording();
    let level = if input { state.dictation.energy } else { state.vibe.band.level() };
    let step = (rect.width() * 0.015).min(16.0);
    let meter = rect.right() - step * 13.0;
    p.text(pos2(meter - step, y), Align2::RIGHT_CENTER, if input { "MIC" } else { "OUT" }, ui_mono(11.0), PAPER);
    for i in 0..12 {
        lamp(mesh, pos2(meter + i as f32 * step, y), step * 0.61, (level.sqrt() * 12.0 - i as f32).clamp(0.0, 1.0));
    }
    let mood = format!("{}   {} BPM", c.mood.label().to_uppercase(), c.mood.key().bpm);
    p.text(pos2(meter - step - 58.0, y), Align2::RIGHT_CENTER, mood, ui_mono(12.0), PAPER);
}

fn registers(ui: &mut Ui, mesh: &mut Mesh, rect: Rect, state: &AppState) {
    let t = state.vibe.band.tally();
    let p = ui.painter();
    let width = rect.width() / 4.0;
    let counts = [("READS", t.looks), ("EDITS", t.edits), ("RUNS", t.runs), ("DONE", t.finished)];
    for (i, (name, n)) in counts.into_iter().enumerate() {
        let area = rect.with_min_x(rect.left() + i as f32 * width).with_max_x(rect.left() + (i + 1) as f32 * width);
        let y = rect.center().y;
        let size = (width / 16.0).clamp(10.0, 13.0);
        p.text(area.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, name, ui_mono(size), PAPER);
        p.text(
            area.right_center() - vec2(8.0, 0.0),
            Align2::RIGHT_CENTER,
            format!("{n:03}"),
            ui_mono(size + 1.0),
            PAPER,
        );
        let step = (width - 7.8 * size) / 8.5;
        for b in 0..8 {
            let x = area.center().x + (b as f32 - 3.5) * step + size * 0.45;
            lamp(mesh, pos2(x, y), (step * 0.62).min(11.0), ((n >> (7 - b)) & 1) as f32);
        }
        if i > 0 {
            p.vline(area.left(), area.shrink(7.0).y_range(), Stroke::new(1.0, STEEL));
        }
        let resp = ui.interact(area, Id::unique(("vibe_register", name)), Sense::hover());
        tooltip(resp, &state.palette, "The lamps show the low eight bits of the count.", None);
    }
    p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, STEEL));
}

fn paddle(p: &Painter, rect: Rect, color: Color32, on: bool) {
    p.rect_filled(rect.expand(1.0), 2, Color32::BLACK);
    let seam = rect.top() + rect.height() * if on { 0.32 } else { 0.69 };
    let top = rect.with_max_y(seam);
    let base = rect.with_min_y(seam);
    p.rect_filled(rect, 2, color);
    fade_out(
        p,
        top,
        Color32::from_black_alpha(if on { 10 } else { 100 }),
        Color32::from_white_alpha(if on { 86 } else { 28 }),
    );
    fade_out(
        p,
        base,
        Color32::from_black_alpha(if on { 30 } else { 48 }),
        Color32::from_black_alpha(if on { 112 } else { 160 }),
    );
    p.hline(rect.x_range(), seam, Stroke::new(1.4, Color32::from_white_alpha(if on { 210 } else { 105 })));
    p.vline(rect.left() + 1.0, rect.y_range(), Stroke::new(1.0, Color32::from_white_alpha(49)));
    for i in 1..=3 {
        let y = seam - i as f32 * 1.8;
        p.hline(rect.shrink(rect.width() * 0.16).x_range(), y, Stroke::new(0.7, Color32::from_black_alpha(75)));
    }
}

fn lever(p: &Painter, at: Pos2, size: f32, on: bool) {
    let d = size * 0.27;
    let end = at + vec2(0.0, if on { -d * 1.45 } else { d * 1.45 });
    p.circle_filled(at, d + 1.5, WELL);
    p.circle_filled(at, d, STEEL);
    p.circle_filled(at, d * 0.76, Color32::from_gray(64));
    p.circle_filled(at, d * 0.58, WELL);
    let middle = at.lerp(end, 0.5);
    p.line_segment([at, end], Stroke::new(d * 0.78, STEEL));
    p.vline(at.x - d * 0.2, middle.y - d * 0.7..=middle.y + d * 0.7, Stroke::new(d * 0.16, PAPER));
    p.circle_filled(end, d * 0.51, Color32::from_gray(76));
    p.circle_filled(end - vec2(0.0, 1.0), d * 0.45, PAPER);
}

fn controls(ui: &mut Ui, state: &mut AppState, area: Rect, c: &Colors, now: f64) {
    let button = area.width() / 5.0;
    let size = (area.height() * 0.57).min(button * 0.73).min(43.0);
    let label = (button * 0.22).clamp(9.0, 11.5);
    let sound = state.vibe.player.is_some();
    let keys = [
        ("VOL−", "Lower volume", "↓"),
        ("VOL+", "Raise volume", "↑"),
        ("SOUND", "Toggle music", "M"),
        ("MOOD", "Change mood", "V"),
    ];
    for (i, (name, tip, key)) in keys.into_iter().enumerate() {
        let x = area.left() + button * (i as f32 + 0.5);
        let hit = Rect::from_center_size(pos2(x, area.center().y), vec2(button, area.height()));
        let resp = ui
            .interact(hit, Id::unique(("vibe_lever", name)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let color = if resp.hovered() { AMBER } else { PAPER };
        ui.painter().text(pos2(x, area.top() + label), Align2::CENTER_CENTER, name, ui_mono(label), color);
        let on = if i == 2 { sound } else { resp.is_pointer_button_down_on() };
        lever(ui.painter(), pos2(x, area.center().y + label * 0.7), size, on);
        if tooltip(resp, &state.palette, tip, Some(key)).clicked() {
            match i {
                0 => change_volume(state, -1, now),
                1 => change_volume(state, 1, now),
                2 => set_sound(state, !sound),
                _ => next_mood(state),
            }
        }
    }
    mic(ui, state, area.right_center() - vec2(button * 0.5, 0.0), c);
}

pub(super) fn show(ui: &mut Ui, state: &mut AppState, stage: Rect, c: &Colors, now: f64) {
    let (channels, extra) = grooves(state);
    let clock = state.vibe.band.now();
    let p = ui.painter().clone();
    let tex = state
        .vibe
        .panel_lamps
        .get_or_insert_with(|| ui.ctx().load_texture("vibe-lamps", lenses(), egui::TextureOptions::LINEAR));
    let mut mesh = Mesh::with_texture(tex.id());
    let size = vec2((stage.width() - 34.0).clamp(390.0, 1090.0), (stage.height() - 18.0).clamp(218.0, 562.0));
    let face = chassis(&p, Rect::from_center_size(stage.center(), size));
    let head = (face.height() * 0.112).clamp(25.0, 54.0);
    let foot = (face.height() * 0.186).clamp(53.0, 99.0);
    let register_h = if face.height() < 298.0 { 0.0 } else { (face.height() * 0.092).min(52.0) };
    let inset = (face.width() * 0.02).min(22.0);
    header(&p, &mut mesh, face.with_max_y(face.top() + head), state, c);
    let inner = face.shrink2(vec2(inset, 0.0)).with_min_y(face.top() + head);
    if register_h > 0.0 {
        registers(ui, &mut mesh, inner.with_max_y(inner.top() + register_h), state);
    }
    let grid = inner.with_min_y(inner.top() + register_h).with_max_y(inner.bottom() - foot);
    let split = grid.left() + grid.width() * 0.635;
    let pitch = (grid.height() - 8.0) / MAX_GROOVES as f32;
    let font = (pitch * 0.63).clamp(9.0, 12.5);
    let start = grid.left() + font * 4.6;
    let step = (split - start - 6.0) / MAX_GROOVES as f32;
    let y = |i: usize| grid.top() + 4.0 + pitch * (i as f32 + 0.5);
    let x = |i: usize| start + step * (i as f32 + 0.5);
    let line = Stroke::new(1.0, STEEL);
    p.vline(split, grid.top()..=inner.bottom() - 5.0, line);
    p.hline(grid.x_range(), grid.bottom(), line);
    for i in [2, 5, 8] {
        p.vline(start + step * i as f32, grid.shrink(6.0).y_range(), Stroke::new(1.0, Color32::from_gray(80)));
    }
    let labels = ["SEL", "BUSY"].into_iter().chain(ACTIVITIES.map(|(_, name)| name));
    for (i, label) in labels.enumerate() {
        p.text(pos2(grid.left() + 5.0, y(i)), Align2::LEFT_CENTER, label, ui_mono(font), PAPER);
    }
    let mut chosen = None;
    for i in 0..MAX_GROOVES {
        let channel = channels.get(i);
        let selected = channel.is_some_and(|g| state.selected_agent_id.as_ref() == Some(&g.id));
        let row = Rect::from_min_max(pos2(split + 5.0, y(i) - pitch * 0.5), pos2(grid.right(), y(i) + pitch * 0.5));
        let col = Rect::from_min_max(pos2(x(i) - step * 0.5, grid.top()), pos2(x(i) + step * 0.5, inner.bottom()));
        let mut hover = false;
        let mut levels = [0.0; ACTIVITIES.len() + 2];
        if let Some(g) = channel {
            let name = ui.interact(row, Id::unique(("vibe_channel", &g.id)), Sense::click());
            let key = ui.interact(col, Id::unique(("vibe_paddle", &g.id)), Sense::click());
            for resp in [name, key] {
                hover |= resp.hovered();
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if tooltip(resp, &state.palette, &g.title, None).clicked() {
                    chosen = Some(g.id.clone());
                }
            }
            levels[0] = f32::from(selected);
            levels[1] = f32::from(g.status == AgentStatus::Running);
            levels[2..].copy_from_slice(&lights(g, clock));
            if selected || hover {
                p.rect_filled(row, 0, if selected { WINE } else { Color32::from_gray(59) });
            }
            let left = row.left() + font * 2.85;
            let ink = if g.status == AgentStatus::NeedsInput { AMBER } else { PAPER };
            let text = truncated_galley(
                &p,
                &g.title,
                g.font((pitch * 0.7).clamp(10.0, 14.0), selected),
                ink,
                row.right() - left - 3.0,
            );
            p.galley(pos2(left, y(i) - text.size().y * 0.5), text, ink);
        }
        let ink = if selected || hover {
            Color32::WHITE
        } else if channel.is_some() {
            PAPER
        } else {
            Color32::from_gray(137)
        };
        let number = format!("{:02}", i + 1);
        p.text(row.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, &number, ui_mono(font), ink);
        p.text(pos2(x(i), grid.bottom() + font), Align2::CENTER_CENTER, number, ui_mono(font), ink);
        for (j, level) in levels.into_iter().enumerate() {
            lamp(&mut mesh, pos2(x(i), y(j)), (pitch * 0.53).min(step * 0.51), level);
        }
        let color = if (i + 1) / 3 % 2 == 0 { RUST } else { WINE };
        let color = if channel.is_none() {
            color.lerp_to_gamma(INK, 0.47)
        } else if hover {
            color.lerp_to_gamma(PAPER, 0.18)
        } else {
            color
        };
        let switch = col.with_min_y(grid.bottom() + font * 1.85).with_max_y(inner.bottom() - foot * 0.14);
        paddle(&p, switch.shrink2(vec2(2.0, 0.0)), color, selected);
    }
    let label = if extra > 0 { format!("+{extra}") } else { "SEL".into() };
    p.text(pos2(grid.left() + 5.0, inner.bottom() - foot * 0.42), Align2::LEFT_CENTER, label, ui_mono(font), PAPER);
    if channels.is_empty() {
        p.text(pos2(split + font * 3.3, y(0)), Align2::LEFT_CENTER, "No agents", ui_mono(font), STEEL);
    }
    p.add(mesh);
    controls(ui, state, inner.with_min_x(split).with_min_y(grid.bottom()), c, now);
    if let Some(id) = chosen {
        state.vibe.pointer_moved = now;
        state.select_agent(id);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::Note;

    #[test]
    fn lamps_follow_the_beat_and_hold_unresolved_status() {
        let mut groove = Groove {
            id: "a".into(),
            title: "Agent".into(),
            color: AMBER,
            status: AgentStatus::Running,
            notes: [Note { at: 4.0, touch: Touch::Edit, weight: 1.0, hz: 440.0, pan: 0.0 }].into(),
        };
        let off = [0.0; ACTIVITIES.len()];
        assert_eq!(lights(&groove, 3.9), off);
        assert!(lights(&groove, 4.0)[1] > 0.0);
        assert_eq!(lights(&groove, 4.0 + TURN), off);
        groove.status = AgentStatus::NeedsInput;
        assert_eq!(lights(&groove, 100.0)[5], 1.0);
        groove.status = AgentStatus::Failed;
        assert_eq!(lights(&groove, 100.0)[7], 1.0);
    }
}
