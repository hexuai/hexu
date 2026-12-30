use super::*;
use crate::macos9;

pub(super) const NIGHT: Color32 = Color32::from_rgb(23, 24, 51);
pub(super) const GILT: Color32 = Color32::from_rgb(255, 212, 134);

pub(super) fn trim(p: &Painter, r: Rect, color: Color32) {
    outline(p, r, 3, 1.0, color);
    outline(p, r.shrink(4.0), 2, 1.0, color.gamma_multiply(0.4));
    for corner in [r.left_top(), r.left_bottom(), r.right_top(), r.right_bottom()] {
        let d = r.center() - corner;
        let at = corner + vec2(d.x.signum(), d.y.signum()) * 5.0;
        p.rect_filled(Rect::from_center_size(at, Vec2::splat(5.0)), 0, color);
    }
}

pub(super) fn valley(p: &Painter, r: Rect) {
    let sky = Color32::from_rgb(34, 33, 79);
    let sunset = Color32::from_rgb(216, 120, 119);
    let horizon = r.top() + r.height() * 0.68;
    for i in 0..32 {
        let t = i as f32 / 32.0;
        let y = |k: f32| (r.top() + k * (horizon - r.top())).round();
        p.rect_filled(r.with_min_y(y(t)).with_max_y(y(t + 1.0 / 32.0)), 0, sky.lerp_to_gamma(sunset, t * t));
    }
    p.rect_filled(r.with_min_y(horizon), 0, NIGHT);
    let moon = r.min + vec2(r.width() * 0.14, r.height() * 0.15);
    let size = (r.height() * 0.052).min(42.0);
    for i in [1.65, 1.32, 1.0] {
        p.circle_filled(moon, size * i, GILT.gamma_multiply(if i > 1.0 { 0.09 } else { 1.0 }));
    }
    for i in 0..100 {
        let pos = (r.min + vec2(r.width() * chance(i * 2), (horizon - r.top()) * chance(i * 2 + 1))).round();
        let star = GILT.gamma_multiply(0.3 + chance(i + 54) * 0.6);
        p.rect_filled(Rect::from_center_size(pos, Vec2::splat(2.0)), 0, star);
        if i % 9 == 0 {
            p.line_segment([pos - Vec2::Y * 4.0, pos + Vec2::Y * 4.0], Stroke::new(1.0, star));
            p.line_segment([pos - Vec2::X * 3.0, pos + Vec2::X * 3.0], Stroke::new(1.0, star));
        }
    }
    // Stair-stepped ridges behind the party.
    let mut mesh = Mesh::default();
    for (layer, shade) in
        [Color32::from_rgb(102, 69, 116), Color32::from_rgb(63, 49, 92), NIGHT].into_iter().enumerate()
    {
        let step = (r.width() / 200.0).ceil().max(4.0);
        for i in 0..(r.width() / step).ceil() as u32 {
            let x = i as f32 * step;
            let phase = i as f32 * 0.12 + 5.0 * layer as f32;
            let ridge = phase.sin() * 0.08 + (phase * 2.6).cos() * 0.03 + chance(i) * 0.018;
            let y = horizon + (ridge - 0.10 + layer as f32 * 0.11) * r.height();
            let rect = Rect::from_min_max(pos2(r.left() + x, y.round()), pos2(r.left() + x + step, r.bottom()));
            mesh.add_colored_rect(rect, shade);
        }
    }
    p.add(Shape::mesh(mesh));
}

pub(super) fn finder(p: &Painter, l: &Layout, pal: Palette) {
    let desk = Color32::from_rgb(69, 119, 132);
    p.rect_filled(l.field, 0, desk);
    let frame = l.grid.expand(6.0).with_min_y(l.grid.top() - ui_row(36.0));
    p.rect_filled(frame.translate(vec2(3.0, 4.0)), 0, pal.foreground);
    macos9::frame(p, frame, macos9::FACE, false);
    let bar = frame.shrink(6.0).with_max_y(l.grid.top() - 4.0);
    let title = paint_cached_text(
        p,
        bar.center(),
        Align2::CENTER_CENTER,
        "Agent disks",
        ui_font(Weight::Bold, 14.0),
        pal.foreground,
    );
    macos9::ridges(p, bar, bar.center().x, title.width() * 0.5 + 12.0);
    macos9::frame(p, l.grid.expand(2.0), macos9::PAPER, true);
}

pub(super) fn mac(p: &Painter, at: Pos2, b: &Body, color: Color32, pal: Palette) {
    let rect = |x, y, w, h| Rect::from_min_size(at + vec2(x, y), vec2(w, h));
    let ink = pal.foreground;
    p.rect_filled(rect(-21.0, 26.0, 50.0, 4.0), 0, ink.gamma_multiply(0.2));
    macos9::frame(p, rect(-21.0, 18.0, 42.0, 10.0), macos9::TRACK, false);
    macos9::frame(p, rect(-24.0, -28.0, 48.0, 52.0), macos9::FACE, false);
    outline(p, rect(-24.0, -28.0, 48.0, 52.0), 2, 1.0, ink);
    macos9::frame(p, rect(-19.0, -22.0, 38.0, 31.0), ink, true);
    p.rect_filled(rect(-16.0, -19.0, 32.0, 25.0), 2, color.lerp_to_gamma(macos9::PAPER, 0.64));
    for x in [-7.0, 5.0] {
        p.rect_filled(rect(x, -14.0, 2.0, if b.archived || b.status == AgentStatus::Idle { 2.0 } else { 5.0 }), 0, ink);
    }
    p.rect_filled(rect(-5.0, -2.0, 10.0, 2.0), 0, ink);
    for x in [-7.0, 5.0] {
        let y = if b.status == AgentStatus::Failed { 0.0 } else { -4.0 };
        p.rect_filled(rect(x, y, 2.0, 2.0), 0, ink);
    }
    p.rect_filled(rect(2.0, 14.0, 16.0, 2.0), 0, ink);
    p.rect_filled(rect(-17.0, 13.0, 5.0, 5.0), 0, color);
}

pub(super) fn rack(p: &Painter, l: &Layout, pal: Palette) {
    p.rect_filled(l.field, 0, pal.surface0);
    for x in [l.grid.left() - 12.0, l.grid.right() + 12.0] {
        let rail = Rect::from_center_size(pos2(x, l.grid.center().y), vec2(17.0, l.grid.height()));
        p.rect_filled(rail, 3, pal.surface3);
        outline(p, rail, 3, 1.0, pal.border_accent);
        for row in 0..l.rows {
            let r = l.slot(row).shrink(14.0);
            for y in [r.top(), r.bottom()] {
                let at = pos2(x, y);
                p.circle_filled(at, 5.0, pal.surface0);
                p.circle_filled(at, 3.5, pal.foreground_extra_muted);
                let d = vec2(2.0, -2.0);
                p.line_segment([at - d, at + d], Stroke::new(1.0, pal.surface0));
            }
        }
    }
    for i in 0..l.rows {
        let r = l.slot(i).shrink(2.0);
        outline(p, r, 2, 1.0, pal.border);
    }
}

pub(super) fn vents(p: &Painter, at: Pos2, pal: Palette) {
    for i in 0..11 {
        let c = at + vec2(i as f32 * 6.0, 0.0);
        p.rect_filled(Rect::from_center_size(c, vec2(3.0, 30.0)), 2, pal.surface0);
    }
}

pub(super) fn meter(p: &Painter, r: Rect, value: Option<f32>, pal: Palette) {
    let step = r.width() / 24.0;
    for i in 0..24 {
        let on = value.is_some_and(|v| ((v * 24.0).round() as usize) > i);
        let left = (r.left() + step * i as f32).round();
        let part = r.with_min_x(left).with_max_x(left + step.floor() - 1.0);
        p.rect_filled(part, 1, if on { pal.accent_bright } else { pal.surface0 });
    }
}

pub(super) fn silk(p: &Painter, l: &Layout, pal: Palette) {
    p.rect_filled(l.field, 0, pal.surface0);
    let center = l.field.center();
    let mut mesh = Mesh::default();
    let tint = pal.accent_bright;
    for i in 0..12 {
        let a = i as f32 * TAU / 12.0;
        let dir = Vec2::angled(a);
        let next = Vec2::angled(a + TAU / 12.0);
        let reach = l.field.height().max(l.field.width());
        p.line_segment([center, center + dir * reach], Stroke::new(1.0, tint.gamma_multiply(0.12)));
        for j in 1..=10 {
            let d = j as f32 * reach * 0.07;
            let at = center + dir * d;
            p.line_segment([at, center + next * d], Stroke::new(1.0, tint.gamma_multiply(0.085)));
            mesh.add_colored_rect(Rect::from_center_size(at, Vec2::splat(3.0)), tint.gamma_multiply(0.23));
        }
    }
    p.add(Shape::mesh(mesh));
}

pub(super) fn cable(p: &Painter, a: Pos2, b: Pos2, gap: f32, tint: Color32, running: bool) {
    let toward = if a.x < p.clip_rect().center().x { 1.0 } else { -1.0 };
    let d = Vec2::X * gap * 0.54 * toward;
    let points = [a, a + d, if a.x == b.x { b + d } else { b - d }, b];
    for (w, alpha) in [(8.0, 0.08), (2.0, 0.84)] {
        let line = egui::epaint::CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            Stroke::new(w, tint.gamma_multiply(alpha)),
        );
        p.add(line);
    }
    let back = if b.x < p.clip_rect().center().x { 1.0 } else { -1.0 };
    for dy in [-5.0, 5.0] {
        p.line_segment([b, b + vec2(back * 9.0, dy)], Stroke::new(2.0, tint));
    }
    if running {
        let at = b + vec2(back * 20.0, 0.0);
        p.circle_filled(at, 6.0, tint.gamma_multiply(0.20));
        p.circle_filled(at, 3.0, tint);
    }
}
