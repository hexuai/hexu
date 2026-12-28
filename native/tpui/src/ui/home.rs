//! The empty canvas of a new conversation: the Paseo mark in a slow orbit of dust, a greeting, and
//! starter prompts. The pointer bends the mark and the dust like a lens.

use crate::motion;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::paseo_mark;
use crate::ui::widgets::{
    hover_fill, muted, paint_icon,
};
use crate::icons::Icon;
use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;
use std::f32::consts::TAU;
use std::time::Duration;

const MARK: f32 = 104.0;
/// Room the mark and its orbit take in the layout.
const HERO_H: f32 = 176.0;
const LENS_RADIUS: f32 = 240.0;
/// How far the lens may push a point of the mark.
const MAX_BEND: f32 = 13.0;
const DUST: usize = 34;
const STARS: usize = 56;
/// Turns successive points away from each other, so they never line up.
const GOLDEN_ANGLE: f32 = 2.399_963;
/// The dust comes to rest this long after the pointer last moved, so an idle window draws nothing.
const REST_AFTER: f64 = 12.0;
const FRAME: Duration = Duration::from_millis(33);

/// A prompt offered on the empty canvas.
pub const STARTERS: [(Icon, &str, &str); 3] = [
    (Icon::Eye, "Review my changes", "Review my uncommitted changes. List bugs and risks first, then smaller issues."),
    (Icon::Wrench, "Find and fix a bug", "Find a bug in this project, explain its cause, and fix it with a regression test."),
    (Icon::Sparkles, "Explain this project", "Explain how this project is structured, what its main parts do, and where to start reading."),
];

#[derive(Clone, Copy, Default)]
struct Motion {
    /// Time of the last step.
    at: f64,
    moved_at: f64,
    /// Where the pointer was last.
    seen: Pos2,
    /// Where the lens is, on its way to the pointer.
    pointer: Pos2,
    /// How strongly the lens bends, 0 to 1.
    lens: f32,
    /// How far the dust has travelled, in seconds.
    phase: f32,
    speed: f32,
}

impl Motion {
    fn step(&mut self, now: f64, pointer: Option<Pos2>, center: Pos2, animate: bool) {
        // After a pause the dust goes on from where it stopped.
        let dt = (now - self.at).clamp(0.0, 0.1) as f32;
        self.at = now;
        if self.moved_at == 0.0 {
            self.moved_at = now;
        }
        let near = pointer.map_or(0.0, |at| lens_strength(at.distance(center)));
        if let Some(at) = pointer {
            if at != self.seen {
                self.seen = at;
                self.moved_at = now;
            }
            // A lens that was gone appears under the pointer instead of flying there.
            let follow = if self.lens < 0.01 { 1.0 } else { ease(dt, 14.0) };
            self.pointer += (at - self.pointer) * follow;
        }
        let awake = animate && now - self.moved_at < REST_AFTER;
        self.speed += (f32::from(u8::from(awake)) - self.speed) * ease(dt, 2.0);
        if !awake && self.speed < 0.01 {
            self.speed = 0.0;
        }
        self.phase += dt * self.speed;
        let target = if animate { near } else { 0.0 };
        self.lens += (target - self.lens) * ease(dt, 10.0);
        if (target - self.lens).abs() < 0.002 {
            self.lens = target;
        }
    }

    fn is_moving(&self, pointer: Option<Pos2>, center: Pos2, animate: bool) -> bool {
        let near = pointer.map_or(0.0, |at| lens_strength(at.distance(center)));
        let settled = self.lens == if animate { near } else { 0.0 };
        let follows = self.lens > 0.0 && pointer.is_some_and(|at| at.distance(self.pointer) > 0.5);
        self.speed > 0.0 || !settled || follows
    }
}

/// The share of a distance covered in `dt` when approaching at `rate` per second.
fn ease(dt: f32, rate: f32) -> f32 {
    1.0 - (-dt * rate).exp()
}

/// Full at the centre of the mark and nothing from `LENS_RADIUS` on.
fn lens_strength(distance: f32) -> f32 {
    const CORE: f32 = 72.0 * 72.0;
    if distance >= LENS_RADIUS {
        return 0.0;
    }
    let edge = CORE / (CORE + LENS_RADIUS * LENS_RADIUS);
    ((CORE / (CORE + distance * distance) - edge) / (1.0 - edge)).clamp(0.0, 1.0)
}

/// Pushes `at` away from the pointer, by at most `MAX_BEND`.
fn bend(at: Pos2, pointer: Pos2, strength: f32) -> Pos2 {
    let away = at - pointer;
    let r2 = away.length_sq();
    let falloff = (1.0 - r2 / (120.0 * 120.0)).max(0.0);
    let push = away * (520.0 / (r2 + 260.0)) * falloff * falloff * strength;
    let length = push.length();
    if length > MAX_BEND {
        at + push * (MAX_BEND / length)
    } else {
        at + push
    }
}

/// Fills the space left with the hero, centred. Returns the starter prompt that was clicked.
pub fn show_home(
    ui: &mut Ui,
    p: &Palette,
    greeting: &str,
    detail: &str,
    starters: bool,
    animate: bool,
) -> Option<&'static str> {
    let area = ui.available_rect_before_wrap();
    // Reserved even without them, so nothing moves when typing hides them.
    let chips_h = 24.0 + ui_row(32.0);
    let text_h = ui_row(34.0) + ui_row(20.0) + 8.0;
    let hero_h = if area.height() > HERO_H + text_h + chips_h + 32.0 { HERO_H } else { 0.0 };
    let block = hero_h + text_h + chips_h;
    let top = area.top() + ((area.height() - block) * 0.44).max(12.0);
    if hero_h > 0.0 {
        let center = Pos2::new(area.center().x, top + HERO_H * 0.5).round();
        show_hero(ui, p, area, center, animate);
    }
    let mut picked = None;
    let body = Rect::from_min_max(Pos2::new(area.left(), top + hero_h), area.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(
                egui::RichText::new(greeting)
                    .font(ui_font(Weight::Medium, 25.0))
                    .color(p.foreground),
            );
            ui.add_space(8.0);
            ui.scope(|ui| {
                ui.set_max_width(ui.available_width().min(520.0));
                ui.add(egui::Label::new(muted(p, detail)).selectable(true));
            });
            if starters {
                ui.add_space(24.0);
                picked = show_starters(ui, p);
            }
        });
    });
    picked
}

fn show_starters(ui: &mut Ui, p: &Palette) -> Option<&'static str> {
    const GAP: f32 = 8.0;
    const PAD: f32 = 12.0;
    let font = ui_font(Weight::Regular, 13.0);
    let chips = STARTERS.map(|(icon, label, prompt)| {
        let color = Color32::PLACEHOLDER;
        (icon, label, prompt, ui.painter().layout_no_wrap(label.to_owned(), font.clone(), color))
    });
    let widths = chips.each_ref().map(|(.., text)| (2.0 * PAD + 20.0 + text.size().x).ceil());
    let total = widths.iter().sum::<f32>() + GAP * 2.0;
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ui_row(32.0)),
        Sense::hover(),
    );
    if total > row.width() - 24.0 {
        return None;
    }
    let mut left = (row.center().x - total * 0.5).round();
    let mut picked = None;
    for ((icon, label, prompt, text), width) in chips.into_iter().zip(widths) {
        let rect = Rect::from_min_size(Pos2::new(left, row.top()), Vec2::new(width, row.height()));
        left += width + GAP;
        let resp = ui.interact(rect, ui.scope_id().with(label), Sense::click());
        let hot = resp.hovered() || resp.has_focus();
        let fill = p.surface1.blend(hover_fill(p).gamma_multiply(motion::hover(resp.id, hot)));
        let radius = CornerRadius::same((rect.height() * 0.5) as u8);
        let border = if hot { p.border_focus } else { p.border_accent };
        ui.painter().rect(rect, radius, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let color = if hot { p.foreground } else { p.foreground_muted };
        let cy = rect.center().y;
        paint_icon(ui, icon, Pos2::new(rect.left() + PAD + 7.0, cy), 14.0, color);
        let at = Pos2::new(rect.left() + PAD + 20.0, cy - text.size().y * 0.5);
        ui.painter().galley_with_override_text_color(at, text, color);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if resp.clicked() {
            picked = Some(prompt);
        }
    }
    picked
}

fn show_hero(ui: &Ui, p: &Palette, area: Rect, center: Pos2, animate: bool) {
    let id = egui::Id::unique("home_motion");
    let ctx = ui.ctx();
    let focused = ctx.input(|i| i.focused);
    let animate = animate && focused;
    let pointer = ctx.pointer_latest_pos().filter(|at| area.contains(*at));
    let mut motion = ctx.data(|d| d.get_temp::<Motion>(id)).unwrap_or_default();
    motion.step(ctx.input(|i| i.time), pointer, center, animate);
    ctx.data_mut(|d| d.insert_temp(id, motion));
    if motion.is_moving(pointer, center, animate) {
        ctx.request_repaint_after(FRAME);
    }

    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint_halo(&painter, p, center);
    paint_stars(&painter, p, center);
    let (behind, before): (Vec<_>, Vec<_>) =
        (0..DUST).map(|i| dust(i, &motion, center)).partition(|d| d.behind);
    let paint = |grains: Vec<Grain>| {
        for grain in grains {
            let color = p.foreground_muted.gamma_multiply(grain.opacity);
            painter.circle_filled(grain.at, grain.radius, color);
        }
    };
    paint(behind);
    paint_mark(&painter, p, center, &motion);
    paint(before);
}

/// A soft glow in the accent colour behind the mark.
fn paint_halo(painter: &egui::Painter, p: &Palette, center: Pos2) {
    const RADIUS: f32 = 190.0;
    const STEPS: u32 = 48;
    let opacity = if p.dark { 0.17 } else { 0.10 };
    let rings = [(0.0, opacity), (0.35, opacity * 0.55), (0.65, opacity * 0.16), (1.0, 0.0)];
    let mut mesh = egui::Mesh::default();
    for (radius, opacity) in rings {
        let color = p.accent_bright.gamma_multiply(opacity);
        for step in 0..STEPS {
            let angle = step as f32 / STEPS as f32 * TAU;
            mesh.colored_vertex(center + Vec2::angled(angle) * RADIUS * radius, color);
        }
    }
    for ring in 0..rings.len() as u32 - 1 {
        for step in 0..STEPS {
            let next = (step + 1) % STEPS;
            let (inner, outer) = (ring * STEPS, (ring + 1) * STEPS);
            mesh.add_triangle(inner + step, outer + step, outer + next);
            mesh.add_triangle(inner + step, outer + next, inner + next);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_stars(painter: &egui::Painter, p: &Palette, center: Pos2) {
    for i in 0..STARS {
        let out = (i as f32 / (STARS - 1) as f32).sqrt();
        let at = center + Vec2::angled(i as f32 * GOLDEN_ANGLE) * (48.0 + out * 210.0);
        let radius = if i % 6 == 0 { 1.0 } else { 0.6 };
        let color = p.foreground_muted.gamma_multiply(0.42 * (1.0 - out * 0.7));
        painter.circle_filled(at, radius, color);
    }
}

struct Grain {
    at: Pos2,
    radius: f32,
    opacity: f32,
    behind: bool,
}

/// One grain on a tilted orbit. Closer ones are faster.
fn dust(i: usize, motion: &Motion, center: Pos2) -> Grain {
    const TILT: f32 = -0.244;
    let seed = ((i * 17) % DUST) as f32 / (DUST - 1) as f32;
    let orbit = 70.0 + seed * 46.0;
    let speed = 0.42 / (orbit / 80.0).powf(1.5);
    let angle = i as f32 * GOLDEN_ANGLE + motion.phase * speed;
    let flat = Vec2::new(angle.cos() * orbit, angle.sin() * orbit * 0.32);
    let (sin, cos) = TILT.sin_cos();
    let at = center + Vec2::new(cos * flat.x - sin * flat.y, sin * flat.x + cos * flat.y);
    let to = motion.pointer - at;
    let pull = motion.lens * (520.0 / (to.length_sq() + 300.0)).min(0.34);
    Grain {
        at: at + to * pull,
        radius: if i.is_multiple_of(5) { 1.5 } else { 0.9 },
        opacity: 0.35 + seed * 0.4,
        behind: angle.sin() < 0.0,
    }
}

fn paint_mark(painter: &egui::Painter, p: &Palette, center: Pos2, motion: &Motion) {
    let scale = MARK / paseo_mark::VIEW;
    let half = Vec2::splat(MARK * 0.5);
    let points: Vec<Pos2> = paseo_mark::POINTS
        .iter()
        .map(|&(x, y)| center - half + Vec2::new(f32::from(x), f32::from(y)) * scale)
        .map(|at| bend(at, motion.pointer, motion.lens))
        .collect();
    let (top, bottom) = (p.foreground, p.foreground.lerp_to_gamma(p.accent_bright, 0.85));
    let shade = move |y: f32| {
        top.lerp_to_gamma(bottom, ((y - center.y + half.y) / MARK).clamp(0.0, 1.0))
    };
    let width = paseo_mark::STROKE * scale;
    // The line has square ends; the mark has round ones.
    for end in [points[0], points[points.len() - 1]] {
        painter.circle_filled(end, width * 0.5, shade(end.y));
    }
    let stroke = egui::epaint::PathStroke::new_uv(width, move |_, at| shade(at.y));
    painter.add(Shape::line(points, stroke));
}

#[cfg(test)]
mod tests {
    use super::*;

    const CENTER: Pos2 = Pos2::new(400.0, 300.0);

    #[test]
    fn the_lens_bends_nearby_points_away_and_leaves_far_ones() {
        let near = CENTER + Vec2::new(10.0, 0.0);
        assert!(bend(near, CENTER, 1.0).x > near.x);
        for x in 1..200 {
            let at = CENTER + Vec2::new(x as f32, 0.0);
            assert!(bend(at, CENTER, 1.0).distance(at) <= MAX_BEND + 0.01);
        }
        let far = CENTER + Vec2::new(150.0, 0.0);
        assert_eq!(bend(far, CENTER, 1.0), far);
        assert_eq!(bend(near, CENTER, 0.0), near);
        assert_eq!(bend(CENTER, CENTER, 1.0), CENTER);
    }

    #[test]
    fn motion_comes_to_rest_when_the_pointer_does() {
        let mut motion = Motion::default();
        let pointer = Some(CENTER + Vec2::new(30.0, 0.0));
        let mut now = 1.0;
        let mut run = |motion: &mut Motion, seconds: f64| {
            let end = now + seconds;
            while now < end {
                now += 0.033;
                motion.step(now, pointer, CENTER, true);
            }
        };
        run(&mut motion, 2.0);
        assert!(motion.is_moving(pointer, CENTER, true));
        assert!(motion.phase > 0.5);
        run(&mut motion, REST_AFTER + 6.0);
        assert!(!motion.is_moving(pointer, CENTER, true));
    }

    #[test]
    fn nothing_moves_when_animation_is_off() {
        let mut motion = Motion::default();
        for step in 1..60 {
            motion.step(f64::from(step) * 0.033, Some(CENTER), CENTER, false);
        }
        assert!(!motion.is_moving(Some(CENTER), CENTER, false));
        assert_eq!((motion.phase, motion.lens), (0.0, 0.0));
    }
}
