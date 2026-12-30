//! A light on the border of the message box. It leaves from under the send button, circles the box
//! while the agent works, and closes into a ring in the color of how the turn ended.

use crate::protocol::AgentStatus;
use crate::theme::Palette;
use crate::{flow, motion, pane};
use egui::epaint::Vertex;
use egui::{Color32, Id, Mesh, Pos2, Rect, Shape, Ui, Vec2};
use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Seconds for one lap.
const LAP: f64 = 4.5;
/// The longest tail, as a share of the border.
const TAIL: f32 = 0.26;
/// Max vertex-row spacing for smooth rounded corners.
const STEP: f32 = 4.0;
/// The distance over which the head comes up.
const HEAD: f32 = 10.0;
/// The distance over which the ends of a ring fade until they meet.
const ENDS: f32 = 48.0;
/// Ring close duration fraction (remainder fades out).
const CLOSING: f32 = 0.45;
/// How far outside the border each vertex of a row is, and how much of the light shows there.
const ACROSS: [(f32, f32); 6] =
    [(8.0, 0.0), (1.25, 0.3), (0.5, 1.0), (-0.5, 1.0), (-1.25, 0.3), (-8.0, 0.0)];
/// The least share of the light that still shows without a glow, which leaves the line on the border.
const LINE: f32 = 1.0;

/// Rounded border centerline, clockwise from the send button at bottom right.
#[derive(Clone, Copy)]
struct Track {
    rect: Rect,
    radius: f32,
}

impl Track {
    fn length(&self) -> f32 {
        let size = self.rect.size();
        2.0 * (size.x + size.y) - (8.0 - TAU) * self.radius
    }

    /// Position and outward normal at `along` perimeter distance.
    fn at(&self, along: f32) -> (Pos2, Vec2) {
        let radius = self.radius;
        let inner = self.rect.shrink(radius);
        let quarter = radius * FRAC_PI_2;
        let mut left = along.rem_euclid(self.length());
        let sides = [
            (inner.width(), inner.right_bottom(), Vec2::LEFT, Vec2::DOWN),
            (inner.height(), inner.left_bottom(), Vec2::UP, Vec2::LEFT),
            (inner.width(), inner.left_top(), Vec2::RIGHT, Vec2::UP),
            (inner.height(), inner.right_top(), Vec2::DOWN, Vec2::RIGHT),
        ];
        for (side, from, toward, out) in sides {
            if left < side {
                return (from + toward * left + out * radius, out);
            }
            left -= side;
            if left < quarter {
                let (sin, cos) = (left / radius).sin_cos();
                let out = out * cos + toward * sin;
                return (from + toward * side + out * radius, out);
            }
            left -= quarter;
        }
        (inner.right_bottom() + Vec2::DOWN * radius, Vec2::DOWN)
    }

    /// Puts rows of vertices on the last `tail` points of the way to `head`.
    fn place(&self, rows: &mut [Vertex], head: f32, tail: f32) {
        let last = (rows.len() / ACROSS.len()).saturating_sub(1).max(1) as f32;
        for (i, row) in rows.as_chunks_mut::<{ ACROSS.len() }>().0.iter_mut().enumerate() {
            let (at, out) = self.at(head - tail * i as f32 / last);
            for (vertex, (offset, _)) in row.iter_mut().zip(ACROSS) {
                vertex.pos = at + out * offset;
            }
        }
    }

    /// A light with its head at `head`. `shade` gives its color from the head, 0, to the end, 1.
    fn light(&self, head: f32, tail: f32, steps: u32, glows: bool, shade: impl Fn(f32) -> Color32) -> Mesh {
        let across = ACROSS.len() as u32;
        let mut mesh = Mesh::default();
        mesh.reserve_vertices(((steps + 1) * across) as usize);
        mesh.reserve_triangles((steps * (across - 1) * 2) as usize);
        for i in 0..=steps {
            let color = shade(i as f32 / steps as f32);
            for (_, share) in ACROSS {
                let share = if glows || share >= LINE { share } else { 0.0 };
                mesh.colored_vertex(Pos2::ZERO, color.gamma_multiply(share));
            }
        }
        for a in (0..steps * across).filter(|a| a % across != across - 1) {
            mesh.add_triangle(a, a + 1, a + across);
            mesh.add_triangle(a + 1, a + across, a + across + 1);
        }
        self.place(&mut mesh.vertices, head, tail);
        mesh
    }
}

fn steps(length: f32) -> u32 {
    (length / STEP).ceil().max(1.0) as u32
}

/// Orbiting halo (only vertex positions update per frame).
#[derive(Clone, Copy)]
pub struct Circling {
    track: Track,
    color: Color32,
    /// When it left the send button.
    since: f64,
    glows: bool,
}

impl Circling {
    /// Head perimeter position and tail length (pt).
    fn run(&self, now: f64) -> (f32, f32) {
        let laps = (now - self.since).max(0.0) / LAP;
        let length = self.track.length();
        (laps.fract() as f32 * length, (laps as f32).min(TAIL) * length)
    }

    pub fn mesh(&self, now: f64) -> Mesh {
        let (head, tail) = self.run(now);
        let longest = TAIL * self.track.length();
        self.track.light(head, tail, steps(longest), self.glows, |part| {
            let rise = (part * longest / HEAD).min(1.0);
            self.color.gamma_multiply(rise * (1.0 - part).powi(2))
        })
    }

    /// Moves a mesh made by [`Self::mesh`] to where it is at `now`.
    pub fn advance(&self, mesh: &mut Mesh, now: f64) {
        let (head, tail) = self.run(now);
        self.track.place(&mut mesh.vertices, head, tail);
    }

    /// The ring it closes into in `color`. `part` runs from 0 to 1.
    fn ring(&self, now: f64, color: Color32, part: f32) -> Mesh {
        let (head, tail) = self.run(now);
        let closed = 1.0 - (1.0 - (part / CLOSING).min(1.0)).powi(3);
        let left = 1.0 - ((part - CLOSING) / (1.0 - CLOSING)).clamp(0.0, 1.0);
        let length = self.track.length();
        let tail = egui::lerp(tail..=length, closed);
        let met = 1.0 - ((length - tail) / ENDS).min(1.0);
        let color = self.color.lerp_to_gamma(color, closed).gamma_multiply(left);
        self.track.light(head, tail, steps(tail), self.glows, |part| {
            let rise = (part * tail / HEAD).min(1.0);
            let ends = (part.min(1.0 - part) * tail / ENDS).min(1.0);
            let ring = egui::lerp(ends..=1.0, met);
            color.gamma_multiply(egui::lerp(rise * (1.0 - part).powi(2)..=ring, closed))
        })
    }

    /// The box around everything it can paint.
    pub fn bounds(&self) -> Rect {
        self.track.rect.expand(ACROSS[0].0)
    }
}

struct Shown {
    agent: String,
    works: bool,
    since: f64,
}

/// When the light of `agent` left the send button. One that already worked when it came into view
/// has been circling since the clock started.
fn left_at(agent: &str, works: bool, now: f64) -> f64 {
    thread_local! {
        static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    }
    SHOWN.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|shown| shown.agent != agent) {
            *slot = Some(Shown { agent: agent.to_owned(), works, since: 0.0 });
        }
        slot.as_mut().map_or(0.0, |shown| {
            if works && !shown.works {
                shown.since = now;
            }
            shown.works = works;
            shown.since
        })
    })
}

/// Paints the light of `agent` on the 1 point border of its message box `rect`. `now` is the clock
/// that spinners share.
pub fn show(ui: &Ui, p: &Palette, agent: &str, status: AgentStatus, rect: Rect, radius: u8, now: f64) {
    let works = status == AgentStatus::Running;
    let since = left_at(agent, works, now);
    let shown = flow::presence(Id::unique("composer_light").with(agent), works);
    if !motion::is_on() {
        return;
    }
    let track = Track { rect: rect.shrink(0.5), radius: f32::from(radius) - 0.5 };
    let light = Circling { track, color: p.dot_running.gamma_multiply(shown), since, glows: !p.eink };
    let painter = ui.painter();
    if let Some((color, part)) = motion::outcome(p, agent).filter(|_| !works) {
        let light = Circling { color: p.dot_running, ..light };
        painter.add(Shape::mesh(light.ring(now, color, part)));
    } else if shown > 0.0 {
        let mesh = RefCell::new(light.mesh(now));
        pane::moving(painter, light.bounds(), now, move |painter, now| {
            light.advance(&mut mesh.borrow_mut(), now);
            let at = painter.add(Shape::mesh(mesh.borrow().clone()));
            crate::render_cache::record_composer_light(painter, at, light);
        });
    }
}

/// The light of an agent that works, on the message box of a picture of the window.
pub fn show_sample(painter: &egui::Painter, p: &Palette, rect: Rect, radius: u8) {
    let track = Track { rect: rect.shrink(0.5), radius: f32::from(radius) - 0.5 };
    let light = Circling { track, color: p.dot_running, since: 0.0, glows: !p.eink };
    let now = painter.ctx().input(|i| i.time);
    let mesh = RefCell::new(light.mesh(now));
    pane::moving(painter, light.bounds(), now, move |painter, now| {
        light.advance(&mut mesh.borrow_mut(), now);
        painter.add(Shape::mesh(mesh.borrow().clone()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: Track =
        Track { rect: Rect { min: Pos2::new(100.0, 50.0), max: Pos2::new(900.0, 150.0) }, radius: 17.5 };

    fn circling(since: f64) -> Circling {
        Circling { track: TRACK, color: Color32::WHITE, since, glows: true }
    }

    #[test]
    fn the_track_follows_the_border_without_a_gap() {
        let length = TRACK.length();
        let count = 4000;
        let step = length / count as f32;
        let mut before = TRACK.at(0.0).0;
        assert_eq!(before, Pos2::new(900.0 - 17.5, 150.0), "it starts below the send button");
        for i in 1..=count {
            let (at, out) = TRACK.at(step * i as f32);
            assert!(at.distance(before) <= step * 1.02, "a gap at {i}: {before:?} to {at:?}");
            assert!(TRACK.rect.expand(0.01).contains(at), "{at:?}");
            assert!((out.length() - 1.0).abs() < 1e-3);
            let nearest = TRACK.rect.shrink(TRACK.radius).clamp(at);
            assert!((nearest + out * TRACK.radius).distance(at) < 0.01, "{out:?} does not lead out at {at:?}");
            before = at;
        }
        assert!(before.distance(TRACK.at(0.0).0) < 0.05, "it ends where it starts");
    }

    #[test]
    fn the_light_grows_out_of_the_send_button() {
        let light = circling(10.0);
        assert_eq!(light.run(10.0), (0.0, 0.0));
        let (head, tail) = light.run(10.0 + LAP * 0.1);
        assert!((head - tail).abs() < 0.01, "the end has not left yet");
        let (_, tail) = light.run(10.0 + LAP * 7.5);
        assert_eq!(tail, TAIL * TRACK.length());
    }

    #[test]
    fn a_moved_light_is_the_one_drawn_anew() {
        let light = circling(1.0);
        let mut moved = light.mesh(1.2);
        assert!(moved.is_valid());
        for now in [1.3, 2.9, 5.6, 300.0] {
            light.advance(&mut moved, now);
            assert!(moved == light.mesh(now), "at {now}");
            assert!(moved.vertices.iter().all(|v| light.bounds().expand(0.01).contains(v.pos)));
        }
    }

    #[test]
    fn without_a_glow_only_the_line_on_the_border_shows() {
        let light = Circling { glows: false, ..circling(0.0) };
        for mesh in [light.mesh(20.0), light.ring(20.0, Color32::GREEN, CLOSING)] {
            assert!(mesh.vertices.iter().any(|v| v.color.a() > 200));
            for row in mesh.vertices.chunks(ACROSS.len()) {
                assert!([0, 1, 4, 5].iter().all(|&i| row[i].color == Color32::TRANSPARENT), "{row:?}");
            }
        }
    }

    #[test]
    fn a_ring_closes_and_then_goes_out() {
        let light = circling(0.0);
        let shown = |mesh: &Mesh| mesh.vertices.iter().map(|v| v.color.a()).max();
        let closed = light.ring(20.0, Color32::GREEN, CLOSING);
        let mut line = closed.vertices.iter().skip(2).step_by(ACROSS.len());
        assert!(line.clone().all(|v| v.color == Color32::GREEN), "even all around");
        let (first, last) = (line.next().unwrap().pos, line.next_back().unwrap().pos);
        assert!(first.distance(last) < 0.05, "{first:?} {last:?}");
        assert_eq!(shown(&light.ring(20.0, Color32::GREEN, 1.0)), Some(0));
        let open = light.ring(20.0, Color32::GREEN, CLOSING * 0.5);
        let line = |row: usize| open.vertices[row * ACROSS.len() + 2].color.a();
        let rows = open.vertices.len() / ACROSS.len();
        assert_eq!((line(0), line(rows - 1)), (0, 0), "the ends are soft until they meet");
        assert!(line(rows / 2) > 200);
    }

    #[test]
    fn only_work_that_begins_in_view_leaves_from_the_button() {
        assert_eq!(left_at("a", true, 5.0), 0.0, "it already worked");
        assert_eq!(left_at("a", false, 6.0), 0.0);
        assert_eq!(left_at("a", true, 7.0), 7.0);
        assert_eq!(left_at("a", true, 8.0), 7.0);
        assert_eq!(left_at("b", true, 9.0), 0.0);
    }

    #[test]
    fn a_turn_that_ends_closes_the_light_and_leaves_nothing_behind() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.frame_stats.show_hud = false;
        state.config.show_cpu_use = false;
        let frame = |state: &mut crate::state::AppState| -> Vec<Color32> {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0))),
                ..Default::default()
            };
            state.render_cache.invalidate();
            let mut out = ctx.run_ui(input, |ui| crate::ui::render_app(ui, state));
            out.textures_delta.clear();
            let rows = |mesh: &Mesh| mesh.vertices.len().is_multiple_of(ACROSS.len()) && mesh.vertices.len() > 300;
            let brightest = |mesh: &Mesh| mesh.vertices.iter().map(|v| v.color).max_by_key(|c| c.a());
            let lights = out.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Mesh(mesh) if rows(mesh) => brightest(mesh),
                _ => None,
            });
            lights.collect()
        };
        for _ in 0..3 {
            frame(&mut state);
        }
        let idle = {
            state.config.animate_interface = false;
            let idle = frame(&mut state).len();
            state.config.animate_interface = true;
            idle
        };
        assert_eq!(frame(&mut state).len(), idle + 1, "it circles");
        state.agents.get_mut("agent-0").unwrap().snapshot.status = "idle".into();
        motion::status_changed("agent-0", None, AgentStatus::Running, AgentStatus::Idle);
        let done = state.palette.dot_success;
        // Fade starts immediately on close.
        let near = |c: &Color32| c.to_array().iter().zip(done.to_array()).all(|(a, b)| a.abs_diff(b) < 16);
        let mut closed = false;
        let frames = (0..200).position(|_| {
            closed |= frame(&mut state).iter().any(near);
            !motion::is_moving()
        });
        assert!(closed, "a ring in the color of success");
        assert!((10..90).contains(&frames.expect("the ring goes out")), "{frames:?} frames");
        assert_eq!(frame(&mut state).len(), idle);
    }
}
