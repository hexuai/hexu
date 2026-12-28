//! The agents out for an evening stroll. Running ones walk along the promenade, the others stand or
//! sit where their state puts them, and a click on one opens it.

mod art;

use crate::icons::Icon;
use crate::protocol::AgentStatus;
use crate::state::{AppState, relative_time};
use crate::theme::ui_font;
use crate::ui::question::asked;
use crate::ui::widgets::{paint_icon, truncated_galley};
use egui::{Align2, Color32, CornerRadius, Id, Key, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use fastframe_fonts::Weight;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::time::Duration;

/// How often the scene moves.
const FRAME: Duration = Duration::from_millis(33);
/// Points a second at full size.
const PACE: f32 = 46.0;
/// How far outside the view a walker turns up again on the other side.
const OFFSTAGE: f32 = 60.0;
const SEATS: usize = 3;
const MOST: usize = 60;
const RIPPLE_LIFE: f32 = 1.6;
const METEOR_LIFE: f32 = 0.85;
const PURR_LIFE: f32 = 2.8;
const MAX_RIPPLES: usize = 12;
const MAX_METEORS: usize = 8;

#[derive(Clone, Default)]
struct Scene {
    art: std::sync::Arc<std::sync::OnceLock<art::Art>>,
    opened: f64,
    last: f64,
    walkers: HashMap<String, Walker>,
    /// Optional user-controlled hour of day (0..24); `None` follows local clock.
    hour_override: Option<f32>,
    /// Expanding water ripples from clicking the sea.
    ripples: Vec<Ripple>,
    /// Shooting stars from clicking the night sky.
    meteors: Vec<Meteor>,
    /// Last scene time the cat was petted, and total pets this visit.
    cat_purr_at: Option<f32>,
    cat_pets: u32,
    /// Accumulated boat travel offset (allows gentle breeze boosts when clicked).
    boat_phase: f32,
    boat_boost_until: f32,
}

#[derive(Clone, Copy)]
struct Ripple {
    at: Pos2,
    born: f32,
}

#[derive(Clone, Copy)]
struct Meteor {
    start: Pos2,
    vel: Vec2,
    born: f32,
}

impl Scene {
    fn nudge_hour(&mut self, base_hour: f32, delta: f32) {
        let cur = self.hour_override.unwrap_or(base_hour);
        self.hour_override = Some((cur + delta).rem_euclid(24.0));
    }

    fn cycle_time_preset(&mut self) {
        // Dawn -> Noon -> Sunset -> Midnight -> Live
        const PRESETS: [f32; 4] = [6.35, 12.5, 18.65, 22.5];
        self.hour_override = match self.hour_override {
            None => Some(PRESETS[0]),
            Some(h) => PRESETS.into_iter().find(|&p| p > h + 0.4),
        };
    }

    fn add_ripple(&mut self, at: Pos2, t: f32) {
        if self.ripples.len() >= MAX_RIPPLES {
            self.ripples.remove(0);
        }
        self.ripples.push(Ripple { at, born: t });
    }

    fn add_meteor(&mut self, start: Pos2, t: f32) {
        if self.meteors.len() >= MAX_METEORS {
            self.meteors.remove(0);
        }
        let seed = ((start.x as u32).wrapping_mul(31)) ^ (start.y as u32);
        let dir_x = if chance(seed) < 0.35 { -1.0 } else { 1.0 };
        let speed = 260.0 + 120.0 * chance(seed ^ 19);
        let vel = Vec2::new(dir_x * speed, 95.0 + 55.0 * chance(seed ^ 37));
        self.meteors.push(Meteor { start, vel, born: t });
    }

    fn pet_cat(&mut self, t: f32) {
        self.cat_purr_at = Some(t);
        self.cat_pets = self.cat_pets.saturating_add(1);
    }

    fn prune_effects(&mut self, t: f32) {
        self.ripples.retain(|r| t - r.born < RIPPLE_LIFE);
        self.meteors.retain(|m| t - m.born < METEOR_LIFE);
    }
}

#[derive(Clone, Copy)]
struct Walker {
    at: Pos2,
    /// 1 to the right, -1 to the left.
    dir: f32,
    /// How far its legs have come.
    step: f32,
}

fn scene_id() -> Id {
    Id::unique("stroll")
}

pub fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Scene>(scene_id()).is_some())
}

pub fn open(ctx: &egui::Context) {
    let opened = ctx.input(|i| i.time);
    let art = art::load(ctx);
    ctx.data_mut(|d| d.insert_temp(scene_id(), Scene { art, opened, last: opened, ..Default::default() }));
    // Keys must not reach the message box behind the scene.
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
}

/// Where an agent stands or walks.
#[cfg(test)]
pub fn where_is(ctx: &egui::Context, id: &str) -> Option<Pos2> {
    let scene = ctx.data(|d| d.get_temp::<Scene>(scene_id()))?;
    scene.walkers.get(id).map(|walker| walker.at)
}

fn close(ctx: &egui::Context, state: &mut AppState) {
    ctx.data_mut(|d| d.remove_temp::<Scene>(scene_id()));
    state.focus_composer = true;
}

/// A number from 0 to 1 that is always the same for `seed`.
fn chance(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    (x % 10_007) as f32 / 10_006.0
}

fn seed_of(id: &str) -> u32 {
    id.bytes().fold(2_166_136_261, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(16_777_619))
}

/// The colour at the top of the sky, the one at the horizon, and how dark it is, by the hour.
fn sky(hour: f32) -> (Color32, Color32, f32) {
    const NIGHT: (Color32, Color32) = (Color32::from_rgb(9, 11, 32), Color32::from_rgb(44, 42, 86));
    const DAWN: (Color32, Color32) = (Color32::from_rgb(66, 74, 138), Color32::from_rgb(255, 176, 138));
    const DAY: (Color32, Color32) = (Color32::from_rgb(70, 146, 220), Color32::from_rgb(196, 228, 244));
    const DUSK: (Color32, Color32) = (Color32::from_rgb(58, 40, 108), Color32::from_rgb(255, 138, 92));
    let keys = [
        (0.0, NIGHT, 1.0),
        (5.3, NIGHT, 1.0),
        (6.5, DAWN, 0.45),
        (8.5, DAY, 0.0),
        (16.8, DAY, 0.0),
        (18.7, DUSK, 0.5),
        (20.5, NIGHT, 1.0),
        (24.0, NIGHT, 1.0),
    ];
    let at = keys.windows(2).find(|pair| hour <= pair[1].0).unwrap_or(&keys[6..]);
    let (from, to) = (at[0], at[1]);
    let t = ((hour - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
    let mix = |a: Color32, b: Color32| a.lerp_to_gamma(b, t);
    (mix(from.1.0, to.1.0), mix(from.1.1, to.1.1), egui::lerp(from.2..=to.2, t))
}

/// Where the parts of the scene lie.
struct Stage {
    view: Rect,
    horizon: f32,
    wall: f32,
    benches: f32,
    stand: f32,
    walk: f32,
    dark: f32,
}

impl Stage {
    fn new(view: Rect, dark: f32) -> Self {
        let y = |part: f32| (view.top() + view.height() * part).round();
        Self { view, horizon: y(0.47), wall: y(0.64), benches: y(0.695) + 18.0, stand: y(0.86), walk: y(0.95), dark }
    }

    /// `color` as it looks at this hour.
    fn lit(&self, color: Color32) -> Color32 {
        color.lerp_to_gamma(Color32::from_rgb(22, 24, 62), self.dark * 0.42)
    }

    fn benches(&self) -> impl Iterator<Item = f32> {
        let gap = self.width() * 7.4 * 1.5 / (38.0 * 2.4);
        let view = self.view;
        (-4..=4)
            .map(move |i| view.center().x + gap * i as f32)
            .filter(move |x| (x - view.center().x).abs() + 50.0 < view.width() * 0.5 || *x == view.center().x)
    }

    fn width(&self) -> f32 {
        self.view.width().max(self.view.height() * 1.65)
    }

    fn layer(&self, top: f32, bottom: f32) -> Rect {
        let center = self.view.center().x;
        let y = |v| self.view.top() + self.view.height() * v;
        Rect::from_x_y_ranges(center - self.width() * 0.5..=center + self.width() * 0.5, y(top)..=y(bottom))
    }
}

/// Someone on the promenade.
struct Person {
    id: String,
    status: AgentStatus,
    /// Where it wants to be, unless it is out walking.
    place: Option<Pos2>,
    size: f32,
    /// The walker it stays behind, and how far.
    follows: Option<(String, f32)>,
}

/// Gives everyone a place. Also returns how many found no seat.
fn cast(state: &AppState, stage: &Stage) -> (Vec<Person>, usize) {
    let listed = |id: &String| Some((id.clone(), state.agents.get(id)?.snapshot.agent_status()));
    let everyone: Vec<_> = state.sorted_agent_ids.iter().filter_map(listed).collect();
    let leader = |id: &str| state.subagents.owner(id).map(str::to_owned);
    let seats: Vec<Pos2> = (0..SEATS)
        .flat_map(|seat| stage.benches().map(move |x| (x, seat)))
        .map(|(x, seat)| Pos2::new(x + (seat as f32 - (SEATS - 1) as f32 * 0.5) * (stage.width() * 0.021).clamp(26.0, 44.0), stage.benches))
        .collect();
    let stands = |status: AgentStatus| {
        matches!(status, AgentStatus::NeedsInput | AgentStatus::Failed | AgentStatus::RateLimited | AgentStatus::Unread)
    };
    let standing = everyone.iter().filter(|(_, status)| stands(*status)).count().min(MOST);
    let (mut people, mut seated, mut stood, mut home) = (Vec::new(), 0, 0, 0);
    let mut behind: HashMap<String, usize> = HashMap::new();
    for (id, status) in everyone {
        let leader = leader(&id);
        let (mut place, mut follows, mut size) = (None, None, 1.2);
        if status == AgentStatus::Running {
            if let Some(leader) = leader {
                size = 0.78;
                let runs = |a: &crate::state::AgentEntry| a.snapshot.agent_status() == AgentStatus::Running;
                if state.agents.get(&leader).is_some_and(runs) {
                    let line = behind.entry(leader.clone()).or_default();
                    *line += 1;
                    follows = Some((leader, 12.0 + 32.0 * *line as f32));
                }
            }
        } else if stands(status) {
            let x = stage.view.width() * (stood as f32 + 0.5) / standing as f32;
            place = Some(Pos2::new(stage.view.left() + x, stage.stand));
            stood += 1;
        } else if leader.is_some() {
            // Children who are done have gone to bed.
            continue;
        } else if let Some(seat) = seats.get(seated) {
            (place, size) = (Some(*seat), 1.0);
            seated += 1;
        } else {
            home += 1;
            continue;
        }
        if people.len() < MOST {
            people.push(Person { id, status, place, size, follows });
        } else {
            home += 1;
        }
    }
    // Leaders go first, so that those behind them know where they went.
    people.sort_by_key(|person| person.follows.is_some());
    (people, home)
}

impl Scene {
    /// Lets everyone take the steps of the last `dt` seconds.
    fn advance(&mut self, people: &[Person], stage: &Stage, dt: f32) {
        let (left, right) = (stage.view.left() - OFFSTAGE, stage.view.right() + OFFSTAGE);
        self.walkers.retain(|id, _| people.iter().any(|person| person.id == *id));
        for person in people {
            let seed = seed_of(&person.id);
            let lead = person.follows.as_ref().and_then(|(id, gap)| Some((*self.walkers.get(id)?, *gap)));
            let lane = stage.walk + (chance(seed ^ 7) - 0.5) * stage.view.height() * 0.06;
            let walker = self.walkers.entry(person.id.clone()).or_insert_with(|| Walker {
                at: person.place.unwrap_or(Pos2::new(egui::lerp(left..=right, chance(seed)), lane)),
                dir: if chance(seed ^ 3) < 0.5 { -1.0 } else { 1.0 },
                step: chance(seed ^ 5) * TAU,
            });
            let pace = PACE * (0.8 + 0.4 * chance(seed ^ 11));
            let before = walker.at;
            if let Some((lead, gap)) = lead {
                walker.dir = lead.dir;
                let mut x = lead.at.x - lead.dir * gap;
                if x < left {
                    x += right - left;
                } else if x > right {
                    x -= right - left;
                }
                walker.at = Pos2::new(x, lead.at.y);
            } else if let Some(place) = person.place {
                let way = place - walker.at;
                let far = way.length();
                if far > 0.5 {
                    walker.at += way * (3.0 * pace * dt / far).min(1.0);
                    if way.x.abs() > 1.0 {
                        walker.dir = way.x.signum();
                    }
                }
            } else {
                walker.at.x += walker.dir * pace * dt;
                walker.at.y += (lane - walker.at.y) * (dt * 1.5).min(1.0);
                if walker.at.x > right {
                    walker.at.x = left;
                } else if walker.at.x < left {
                    walker.at.x = right;
                }
            }
            let moved = (walker.at - before).length().min(3.0 * pace * dt);
            walker.step = (walker.step + moved * 0.17 / person.size) % TAU;
        }
    }
}

fn gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    for (at, color) in [(rect.left_top(), top), (rect.right_top(), top), (rect.left_bottom(), bottom), (rect.right_bottom(), bottom)] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Light that fades out from `center`, slower towards its rim.
fn glow(painter: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    const SIDES: u32 = 48;
    const RINGS: u32 = 6;
    let mut mesh = Mesh::default();
    for ring in 0..=RINGS {
        let out = ring as f32 / RINGS as f32;
        let color = color.gamma_multiply((1.0 - out) * (1.0 - out));
        for side in 0..SIDES {
            let way = Vec2::angled(TAU * side as f32 / SIDES as f32);
            mesh.colored_vertex(center + way * radius * out, color);
            if ring > 0 {
                let [a, b] = [side, (side + 1) % SIDES].map(|side| (ring - 1) * SIDES + side);
                mesh.add_triangle(a, b, a + SIDES);
                mesh.add_triangle(b, a + SIDES, b + SIDES);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn celestial_pos(stage: &Stage, hour: f32) -> (Pos2, bool) {
    let view = stage.view;
    let by_day = (6.0..19.0).contains(&hour);
    let way = if by_day { (hour - 6.0) / 13.0 } else { ((hour + 5.0) % 24.0) / 11.0 };
    let high = (stage.horizon - view.top()) * 0.74;
    let at = Pos2::new(egui::lerp(view.left() + 90.0..=view.right() - 90.0, way), stage.horizon + 14.0 - high * (PI * way).sin());
    (at, by_day)
}

fn paint_clouds(painter: &Painter, stage: &Stage, art: &art::Art, t: f32) {
    let view = stage.view;
    let span = view.width() + 480.0;
    for i in 0..5_u32 {
        let speed = 3.0 + chance(i * 11 + 3) * 4.0;
        let x = view.left() - 240.0 + (chance(i * 13 + 7) * span + t * speed) % span;
        let y = view.top() + view.height() * (0.08 + 0.19 * chance(i * 17 + 5));
        let size = Vec2::new(360.0, 105.0) * (0.75 + 0.55 * chance(i * 23 + 9));
        art.clouds.draw(
            painter,
            Rect::from_center_size(Pos2::new(x, y), size),
            stage.dark,
            i as usize % 4,
            false,
            Color32::from_white_alpha(185),
        );
    }
}

fn paint_meteors(painter: &Painter, stage: &Stage, meteors: &[Meteor], t: f32) {
    let stars = ((stage.dark - 0.35) / 0.65).clamp(0.0, 1.0);
    if stars <= 0.0 {
        return;
    }
    let draw = |start: Pos2, vel: Vec2, age: f32| {
        if !(0.0..1.0).contains(&age) {
            return;
        }
        let fade = (PI * age).sin() * stars;
        let head = start + vel * (age * METEOR_LIFE);
        let tail = head - vel * 0.22;
        let steps = 6_u32;
        for s in 0..steps {
            let a = s as f32 / steps as f32;
            let b = (s + 1) as f32 / steps as f32;
            let p0 = tail.lerp(head, a);
            let p1 = tail.lerp(head, b);
            let c = Color32::from_rgb(236, 244, 255).gamma_multiply(fade * b * 0.9);
            painter.line_segment([p0, p1], Stroke::new(0.6 + 1.6 * b, c));
        }
        painter.circle_filled(head, 2.0, Color32::WHITE.gamma_multiply(fade));
    };

    // Occasional ambient shooting star every ~9 seconds at night.
    let cycle = (t / 9.0).floor() as u32;
    let phase = (t % 9.0) / METEOR_LIFE;
    if phase < 1.0 {
        let view = stage.view;
        let sx = view.left() + view.width() * (0.15 + 0.7 * chance(cycle * 29 + 1));
        let sy = view.top() + (stage.horizon - view.top()) * (0.08 + 0.35 * chance(cycle * 31 + 2));
        let dir = if chance(cycle * 37) < 0.45 { -1.0 } else { 1.0 };
        draw(Pos2::new(sx, sy), Vec2::new(dir * 300.0, 110.0), phase);
    }

    for meteor in meteors {
        draw(meteor.start, meteor.vel, (t - meteor.born) / METEOR_LIFE);
    }
}

fn paint_lighthouse(painter: &Painter, stage: &Stage, t: f32) {
    let view = stage.view;
    let lantern = Pos2::new(view.center().x + stage.width() * 0.209, view.top() + view.height() * 0.406);

    // Sweeping golden lighthouse beam at dusk and night.
    if stage.dark > 0.22 {
        let sweep = (t * 0.55).sin();
        let dir = Vec2::new(sweep * 0.92, 0.22 + (1.0 - sweep.abs()) * 0.12).normalized();
        let perp = dir.rot90();
        let reach = (view.width() * 0.36).clamp(160.0, 380.0);
        let spread = 34.0;
        let tip = lantern + dir * reach;
        let near_c = Color32::from_rgb(255, 232, 168).gamma_multiply(0.28 * stage.dark);
        let far_c = Color32::TRANSPARENT;
        let mut mesh = Mesh::default();
        mesh.colored_vertex(lantern, near_c);
        mesh.colored_vertex(tip + perp * spread, far_c);
        mesh.colored_vertex(tip - perp * spread, far_c);
        mesh.add_triangle(0, 1, 2);
        painter.add(Shape::mesh(mesh));
    }

    let pulse = 0.65 + 0.35 * (t * 1.1).cos().abs();
    let lamp = Color32::from_rgb(255, 236, 172).gamma_multiply(0.45 + 0.55 * stage.dark * pulse);
    if stage.dark > 0.22 {
        glow(painter, lantern, Vec2::splat(22.0), lamp.gamma_multiply(0.45));
    }
    painter.circle_filled(lantern, 2.2, lamp);
}

fn paint_gulls(painter: &Painter, stage: &Stage, t: f32) {
    let day = (1.0 - stage.dark * 1.25).clamp(0.0, 1.0);
    if day <= 0.01 {
        return;
    }
    let view = stage.view;
    let span = view.width() + 180.0;
    let color = stage.lit(Color32::from_rgb(244, 246, 250)).gamma_multiply(0.82 * day);
    for i in 0..4_u32 {
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let speed = 18.0 + 10.0 * chance(i * 19 + 4);
        let raw = (chance(i * 23 + 11) * span + t * speed * dir).rem_euclid(span);
        let x = view.left() - 90.0 + raw;
        let y = stage.horizon - 34.0 - 90.0 * chance(i * 29 + 7) + (t * 0.9 + i as f32 * 2.1).sin() * 8.0;
        let flap = (t * (3.6 + chance(i + 5) * 1.4) + i as f32 * 1.7).sin() * 4.2;
        let wing = 7.5 + 2.5 * chance(i + 13);
        let pts = [
            Pos2::new(x - wing, y - 1.5 - flap),
            Pos2::new(x - wing * 0.4, y - 3.0 - flap * 0.35),
            Pos2::new(x, y),
            Pos2::new(x + wing * 0.4, y - 3.0 - flap * 0.35),
            Pos2::new(x + wing, y - 1.5 - flap),
        ];
        painter.add(Shape::line(pts.to_vec(), Stroke::new(1.4, color)));
    }
}

fn paint_ripples(painter: &Painter, ripples: &[Ripple], light: Color32, t: f32) {
    for ripple in ripples {
        let age = ((t - ripple.born) / RIPPLE_LIFE).clamp(0.0, 1.0);
        let fade = (1.0 - age).powi(2);
        for ring in 0..2 {
            let k = (age - ring as f32 * 0.16).clamp(0.0, 1.0);
            if k <= 0.0 {
                continue;
            }
            let rx = 6.0 + k * 54.0;
            let ry = 2.0 + k * 14.0;
            let color = light.gamma_multiply(fade * (1.0 - k * 0.4) * 0.72);
            painter.add(Shape::ellipse_stroke(ripple.at, Vec2::new(rx, ry), Stroke::new(1.3 - 0.5 * k, color)));
        }
    }
}

fn paint_fireflies(painter: &Painter, stage: &Stage, t: f32) {
    let night = ((stage.dark - 0.42) / 0.58).clamp(0.0, 1.0);
    if night <= 0.01 {
        return;
    }
    let view = stage.view;
    let warm = Color32::from_rgb(255, 232, 134);
    for i in 0..18_u32 {
        let bx = view.left() + view.width() * (0.04 + 0.92 * chance(i * 41 + 3));
        let by = egui::lerp(stage.wall - 24.0..=stage.benches + 18.0, chance(i * 43 + 7));
        let x = bx + (t * (0.35 + 0.3 * chance(i + 1)) + i as f32 * 1.9).sin() * 24.0;
        let y = by + (t * (0.55 + 0.35 * chance(i + 9)) + i as f32 * 2.7).cos() * 14.0;
        let pulse = (0.5 + 0.5 * (t * (1.4 + 1.2 * chance(i + 17)) + i as f32 * 3.1).sin()).powi(2);
        let alpha = night * (0.12 + 0.88 * pulse);
        let at = Pos2::new(x, y);
        painter.circle_filled(at, 5.5, warm.gamma_multiply(alpha * 0.24));
        painter.circle_filled(at, 1.6, Color32::from_rgb(255, 248, 200).gamma_multiply(alpha));
    }
}

fn paint_sky(
    art: &art::Art,
    painter: &Painter,
    stage: &Stage,
    colors: (Color32, Color32),
    hour: f32,
    t: f32,
    scene: &Scene,
) -> (Rect, Rect) {
    let view = stage.view;
    let (top, low) = colors;
    gradient(painter, view.with_max_y(stage.horizon), top, low);
    let stars = ((stage.dark - 0.4) / 0.6).max(0.0);
    if stars > 0.0 {
        for i in 0..150_u32 {
            let y = chance(i * 3 + 1).powf(1.4);
            let at = view.min + Vec2::new(chance(i * 3) * view.width(), y * (stage.horizon - view.top()) * 0.9);
            let twinkle = 0.65 + 0.35 * (t * (0.6 + chance(i) * 1.8) + i as f32).sin();
            let shine = stars * twinkle * (1.0 - y * 0.7);
            painter.circle_filled(at, 0.6 + chance(i * 3 + 2) * 0.9, Color32::from_white_alpha((shine * 230.0) as u8));
        }
    }
    paint_meteors(painter, stage, &scene.meteors, t);
    // The sun is up from 6 to 19, the moon for the rest of the day.
    let (at, by_day) = celestial_pos(stage, hour);
    let light = if by_day { Color32::from_rgb(255, 232, 170) } else { Color32::from_rgb(236, 238, 255) };
    glow(painter, at, Vec2::splat(130.0), light.gamma_multiply(0.42));
    painter.circle_filled(at, 24.0, light);
    if !by_day {
        for (x, y, r) in [(-8.0, -5.0, 5.0), (7.0, 4.0, 4.0), (-2.0, 11.0, 3.0), (9.0, -9.0, 2.5)] {
            painter.circle_filled(at + Vec2::new(x, y), r, Color32::from_rgb(208, 212, 236));
        }
    }
    paint_clouds(painter, stage, art, t);
    paint_gulls(painter, stage, t);
    let sea = Rect::from_x_y_ranges(view.x_range(), stage.horizon..=stage.wall);
    let deep = stage.lit(Color32::from_rgb(24, 92, 138));
    gradient(painter, sea, low.lerp_to_gamma(deep, 0.55), deep);
    art.coast.draw(painter, stage.layer(0.27, 0.50), stage.dark, 0, false, Color32::WHITE);
    paint_lighthouse(painter, stage, t);
    // Light on the water, below the sun or the moon and anywhere on the waves.
    for i in 0..110_u32 {
        let depth = chance(i + 50);
        let below = i % 2 == 0;
        let x = if below { at.x + (chance(i + 90) - 0.5) * (40.0 + 150.0 * depth) } else { view.left() + chance(i + 90) * view.width() };
        let y = sea.top() + 3.0 + depth * (sea.height() - 6.0);
        let shine = (t * (0.7 + chance(i)) + i as f32 * 1.7).sin().max(0.0);
        let half = 3.0 + 9.0 * depth;
        let color = light.gamma_multiply(shine * if below { 0.6 } else { 0.16 });
        painter.hline(x - half..=x + half, y, Stroke::new(1.4, color));
    }
    paint_ripples(painter, &scene.ripples, light, t);
    (Rect::from_center_size(at, Vec2::splat(64.0)), sea)
}

fn paint_boat(art: &art::Art, painter: &Painter, stage: &Stage, phase: f32, boosting: bool, t: f32) -> Rect {
    let span = stage.view.width() + 200.0;
    let x = stage.view.left() - 100.0 + (phase + span * 0.3).rem_euclid(span);
    let at = Pos2::new(x, stage.horizon + stage.view.height() * 0.068 + (t * 0.9).sin() * 1.2);
    let tilt = (t * 0.7).sin() * 1.5 + if boosting { 3.5 } else { 0.0 };
    // Gentle wake trailing behind the hull.
    let wake_len = if boosting { 44.0 } else { 24.0 };
    let wake_alpha = if boosting { 0.45 } else { 0.24 };
    let wake_color = Color32::WHITE.gamma_multiply(wake_alpha * (1.0 - stage.dark * 0.4));
    for (dy, scale) in [(3.0, 1.0), (5.5, 0.7)] {
        painter.hline(at.x - 14.0 - wake_len * scale..=at.x - 11.0, at.y + dy, Stroke::new(1.2, wake_color));
    }
    let rect = Rect::from_center_size(at + Vec2::new(tilt, -32.0), Vec2::new(76.0, 91.2));
    art.boat.draw(painter, rect, stage.dark, 0, false, Color32::WHITE);
    rect
}

fn paint_promenade(painter: &Painter, stage: &Stage, art: &art::Art, t: f32) {
    for (i, x) in [-24.6, -11.1, 11.1, 24.6].into_iter().enumerate() {
        let scale = stage.view.height() / 30.0;
        let lean = if i % 2 == 0 { 0.78 } else { -0.48 };
        let center = Pos2::new(
            stage.view.center().x + stage.width() * x / 72.0 + scale * lean + (t * 0.6 + i as f32).sin() * 1.5,
            stage.horizon - scale * 0.8,
        );
        art.palms.draw(painter, Rect::from_center_size(center, Vec2::new(13.5, 15.0) * scale), stage.dark, i % 2, false, Color32::WHITE);
    }
    art.promenade.draw(painter, stage.layer(0.42, 1.0), stage.dark, 0, false, Color32::WHITE);
}

fn paint_cat(painter: &Painter, stage: &Stage, pointer: Option<Pos2>, purr_at: Option<f32>, t: f32) -> Rect {
    let at = Pos2::new(stage.view.left() + stage.view.width() * 0.34, stage.wall - stage.view.height() * 0.025);
    let purring = purr_at.is_some_and(|p| t - p < PURR_LIFE);
    let fur = stage.lit(Color32::from_rgb(52, 48, 60));
    let tail_speed = if purring { 3.8 } else { 1.3 };
    let tail_amp = if purring { 8.0 } else { 5.0 };
    let tail: Vec<Pos2> = (0..=8_u16)
        .map(|i| {
            let k = f32::from(i) / 8.0;
            at + Vec2::new(-9.0 - 9.0 * k + (t * tail_speed + k * 2.0).sin() * tail_amp * k, -3.0 + 19.0 * k)
        })
        .collect();
    painter.add(Shape::line(tail, Stroke::new(3.5, fur)));
    painter.add(Shape::ellipse_filled(at - Vec2::new(0.0, 9.0), Vec2::new(9.5, 11.0), fur));
    let head = at - Vec2::new(-3.0, 23.0);
    painter.circle_filled(head, 7.5, fur);
    for side in [-1.0, 1.0] {
        let ear = [(2.0, -5.0), (7.0, -3.0), (6.5, -11.5)].map(|(x, y)| head + Vec2::new(x * side, y));
        painter.add(Shape::convex_polygon(ear.to_vec(), fur, Stroke::NONE));
    }
    let look = pointer.map_or(Vec2::ZERO, |to| (to - head).normalized());
    let awake = (t * 0.37).sin() > -0.93;
    for side in [-3.0, 3.0] {
        let eye = head + Vec2::new(side, -0.5);
        if purring {
            let arc = [eye + Vec2::new(-2.0, 0.8), eye + Vec2::new(0.0, -1.2), eye + Vec2::new(2.0, 0.8)];
            painter.add(Shape::line(arc.to_vec(), Stroke::new(1.3, Color32::from_rgb(246, 224, 132))));
        } else if awake {
            painter.circle_filled(eye, 2.2, Color32::from_rgb(236, 214, 98));
            painter.circle_filled(eye + look * 1.0, 1.1, Color32::BLACK);
        } else {
            painter.hline(eye.x - 2.0..=eye.x + 2.0, eye.y, Stroke::new(1.0, Color32::from_rgb(150, 140, 110)));
        }
    }
    if let Some(born) = purr_at
        && t - born < PURR_LIFE
    {
        let age = (t - born) / PURR_LIFE;
        let rose = Color32::from_rgb(255, 152, 168);
        for i in 0..3_u32 {
            let k = (age * 1.3 - i as f32 * 0.18).clamp(0.0, 1.0);
            if k <= 0.0 || k >= 1.0 {
                continue;
            }
            let fade = (PI * k).sin();
            let drift = (k * 5.0 + i as f32 * 1.6).sin() * 5.0;
            let pos = head + Vec2::new(drift + (i as f32 - 1.0) * 7.0, -12.0 - k * 28.0);
            let font = ui_font(Weight::Medium, 11.0 + k * 2.0);
            let glyph = if i == 1 { "purr" } else { "♥" };
            painter.text(pos, Align2::CENTER_CENTER, glyph, font, rose.gamma_multiply(fade));
        }
    }
    Rect::from_min_max(head + Vec2::new(-18.0, -16.0), at + Vec2::new(16.0, 10.0))
}

struct Look {
    status: AgentStatus,
    color: Color32,
    icon: Icon,
    size: f32,
    /// Whether it is on its way somewhere.
    moves: bool,
    seated: bool,
    seed: u32,
}

/// Draws someone standing at `walker.at` and returns the space that takes.
fn paint_person(art: &art::Art, ui: &Ui, stage: &Stage, walker: &Walker, look: &Look, t: f32) -> Rect {
    let painter = ui.painter();
    let s = look.size;
    let v = |x: f32, y: f32| Vec2::new(x, y) * s;
    let foot = walker.at;
    let flip = look.moves && walker.dir < 0.0;
    let pose = if look.moves {
        // The walk frames are stored in reverse stride order.
        15 - (walker.step / TAU * 16.0) as usize % 16
    } else {
        match look.status {
            AgentStatus::NeedsInput => 16 + (t * 8.0) as usize % 6,
            AgentStatus::Unread => 23,
            AgentStatus::Idle => 24,
            AgentStatus::Failed => 25,
            _ => 22,
        }
    };
    if !look.seated {
        painter.add(Shape::ellipse_filled(foot, v(16.0, 4.0), Color32::from_black_alpha(72)));
    }
    let body = Rect::from_center_size(foot - v(0.0, 21.0), v(55.0, 65.0));
    art.coats.draw(painter, body, stage.dark, pose, flip, look.color);
    art.limbs.draw(painter, body, stage.dark, pose, flip, Color32::WHITE);
    let turn = if look.moves { walker.dir * 4.0 } else { 0.0 };
    let bob = if look.moves { (walker.step * 2.0).cos() } else { (t * 1.6 + chance(look.seed) * TAU).sin() * 0.6 };
    let hand = foot + v(19.0, -40.0);
    paint_icon(ui, look.icon, foot + v(turn, -27.0), 12.0 * s, Color32::WHITE);
    let head = foot + v(turn * 0.6, -44.0 - bob);
    let kind = (look.seed % 3) as usize + if look.moves { 3 } else { 0 };
    art.heads.draw(painter, Rect::from_center_size(head - v(0.0, 4.0), v(44.0, 44.0)), stage.dark, kind, flip, Color32::WHITE);
    let ink = Color32::from_rgb(38, 32, 46);
    let blinks = (t * 0.9 + chance(look.seed) * 20.0) % 4.0 < 0.12;
    for side in [-4.0, 4.0] {
        let eye = head + v(side + turn, -0.5);
        if look.seated || blinks {
            painter.hline(eye.x - 2.0 * s..=eye.x + 2.0 * s, eye.y, Stroke::new(1.3 * s, ink));
        } else {
            painter.circle_filled(eye, 1.7 * s, ink);
        }
    }
    let curve = match look.status {
        AgentStatus::Failed => -2.0,
        AgentStatus::NeedsInput | AgentStatus::RateLimited | AgentStatus::Idle => 0.0,
        _ => 2.2,
    };
    let mouth = [-3.0, 0.0, 3.0].map(|x: f32| head + v(x + turn, 4.5 + if x == 0.0 { curve } else { 0.0 }));
    painter.add(Shape::line(mouth.to_vec(), Stroke::new(1.3 * s, ink)));

    let mut space = Rect::from_min_max(head - v(17.0, 20.0), foot + v(16.0, 3.0));
    if look.moves {
        return space;
    }
    let above = head - v(0.0, 19.0);
    match look.status {
        AgentStatus::NeedsInput => {
            let bubble = Rect::from_center_size(above + v(-20.0, -16.0 + (t * 3.0).sin() * 1.5), v(26.0, 24.0));
            let amber = Color32::from_rgb(255, 196, 64);
            painter.rect_filled(bubble, CornerRadius::same((8.0 * s) as u8), amber);
            let tip = [(4.0, 0.0), (10.0, 0.0), (13.0, 8.0)].map(|(x, y)| bubble.center_bottom() + v(x, y - 1.0));
            painter.add(Shape::convex_polygon(tip.to_vec(), amber, Stroke::NONE));
            let font = egui::FontId::new(17.0 * s, Weight::Bold.font_id(17.0).family);
            painter.text(bubble.center(), Align2::CENTER_CENTER, "!", font, Color32::BLACK);
            space = space.union(bubble);
        }
        AgentStatus::Failed => {
            let cloud = above + v((t * 0.7).sin() * 3.0, -22.0);
            for i in 0..7_u32 {
                let fall = (t * 1.5 + chance(i + look.seed) * 3.0).fract();
                let drop = cloud + v(i as f32 * 6.0 - 18.0, 8.0 + fall * 44.0);
                let blue = Color32::from_rgb(120, 176, 240).gamma_multiply(1.0 - fall);
                painter.line_segment([drop, drop + v(-1.0, 6.0)], Stroke::new(1.5 * s, blue));
            }
            for (x, y, r) in [(-13.0, 2.0, 8.0), (-2.0, -4.0, 11.0), (11.0, 1.0, 9.0), (0.0, 4.0, 8.0)] {
                painter.circle_filled(cloud + v(x, y), r * s, stage.lit(Color32::from_rgb(134, 140, 160)));
            }
            space = space.union(Rect::from_center_size(cloud, v(44.0, 26.0)));
        }
        AgentStatus::Unread => {
            let balloon = hand + v(6.0 + (t * 0.9 + look.seed as f32 % 3.0).sin() * 4.0, -52.0);
            painter.line_segment([hand, balloon + v(0.0, 14.0)], Stroke::new(1.0, Color32::from_white_alpha(170)));
            let green = Color32::from_rgb(64, 200, 118);
            painter.add(Shape::ellipse_filled(balloon, v(12.0, 15.0), green));
            painter.add(Shape::ellipse_filled(balloon - v(4.0, 5.0), v(2.5, 4.0), Color32::from_white_alpha(120)));
            space = space.union(Rect::from_center_size(balloon, v(26.0, 32.0)));
        }
        AgentStatus::Idle => {
            for i in 0..2_u32 {
                let rise = (t * 0.28 + chance(look.seed) + i as f32 * 0.5).fract();
                let fade = (PI * rise).sin() * 0.8;
                let at = head + v(9.0 + rise * 10.0, -10.0 - rise * 24.0);
                let font = ui_font(Weight::SemiBold, 9.0 + rise * 5.0);
                painter.text(at, Align2::CENTER_CENTER, "z", font, Color32::WHITE.gamma_multiply(fade));
            }
        }
        AgentStatus::RateLimited | AgentStatus::Running => {}
    }
    space
}

/// What an agent is up to, for the note above it.
fn doing(state: &AppState, id: &str) -> String {
    let snap = &state.agents[id].snapshot;
    let first = |text: &str| text.lines().next().unwrap_or_default().to_owned();
    match snap.agent_status() {
        AgentStatus::NeedsInput => {
            let request = snap.pending_permissions.iter().flatten().next();
            format!("Waiting for you: {}", first(&request.map(asked).unwrap_or_default()))
        }
        AgentStatus::Running => "Walking and working".to_owned(),
        AgentStatus::RateLimited => "Waiting for quota".to_owned(),
        AgentStatus::Failed => first(snap.last_error.as_deref().unwrap_or("Failed")),
        AgentStatus::Unread => "Finished, and has something to show you".to_owned(),
        AgentStatus::Idle => match state.agents[id].updated_secs {
            Some(secs) => match relative_time(secs, jiff::Timestamp::now().as_second()).as_str() {
                "now" => "Just sat down".to_owned(),
                ago => format!("Dozing since {ago} ago"),
            },
            None => "Dozing".to_owned(),
        },
    }
}

/// A dark label above `bottom` with lines up to `most` wide, kept inside `within`.
fn paint_note(painter: &Painter, bottom: Pos2, within: Rect, most: f32, lines: &[(&str, f32, Color32)]) {
    let font = |i: usize, size| ui_font(if i == 0 { Weight::SemiBold } else { Weight::Regular }, size);
    let rows: Vec<_> =
        lines.iter().enumerate().map(|(i, (text, size, color))| truncated_galley(painter, text, font(i, *size), *color, most)).collect();
    let width = rows.iter().map(|row| row.size().x).fold(0.0, f32::max) + 24.0;
    let height = rows.iter().map(|row| row.size().y + 2.0).sum::<f32>() + 14.0;
    let within = within.shrink(8.0);
    let left = (bottom.x - width * 0.5).min(within.right() - width).max(within.left());
    let top = (bottom.y - height).max(within.top());
    let rect = Rect::from_min_size(Pos2::new(left, top).round(), Vec2::new(width, height));
    painter.rect_filled(rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(14, 15, 26, 225));
    let mut y = rect.top() + 8.0;
    for (row, (_, _, color)) in rows.into_iter().zip(lines) {
        let next = y + row.size().y + 2.0;
        painter.galley(Pos2::new(rect.left() + 12.0, y), row, *color);
        y = next;
    }
}

fn summary(people: &[Person], home: usize) -> String {
    let count = |status| people.iter().filter(|person| person.status == status).count();
    let parts = [
        (count(AgentStatus::Running), "walking"),
        (count(AgentStatus::NeedsInput), "waving at you"),
        (count(AgentStatus::Failed), "in the rain"),
        (count(AgentStatus::Unread), "with a balloon for you"),
        (count(AgentStatus::Idle), "dozing"),
        (home, "at home"),
    ];
    let some = parts.into_iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{n} {what}"));
    let text = some.collect::<Vec<_>>().join(", ");
    if text.is_empty() { "Nobody is out but the cat".to_owned() } else { text }
}

fn hour_now() -> f32 {
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    f32::from(now.hour()) + f32::from(now.minute()) / 60.0
}

fn format_clock(hour: f32) -> String {
    let total_mins = ((hour.rem_euclid(24.0)) * 60.0).round() as u32 % (24 * 60);
    format!("{:02}:{:02}", total_mins / 60, total_mins % 60)
}

/// Draws the promenade over the whole window while it is open.
pub fn show(ctx: &egui::Context, state: &mut AppState) {
    let Some(mut scene) = ctx.data(|d| d.get_temp::<Scene>(scene_id())) else {
        return;
    };
    if state.command_center.open {
        // The palette takes the focus.
        ctx.data_mut(|d| d.remove_temp::<Scene>(scene_id()));
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        close(ctx, state);
        return;
    }
    let live_hour = hour_now();
    ctx.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, Key::ArrowRight) {
            scene.nudge_hour(live_hour, 0.5);
        }
        if i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft) {
            scene.nudge_hour(live_hour, -0.5);
        }
        if i.consume_key(egui::Modifiers::NONE, Key::T) {
            scene.cycle_time_preset();
        }
        if i.consume_key(egui::Modifiers::NONE, Key::R) {
            scene.hour_override = None;
        }
        let wheel = i.smooth_scroll_delta.y;
        if wheel.abs() > 0.5 {
            scene.nudge_hour(live_hour, -wheel * 0.008);
        }
    });
    let now = ctx.input(|i| i.time);
    let dt = (now - scene.last).clamp(0.0, 0.1) as f32;
    let t = (now - scene.opened) as f32;
    scene.last = now;
    scene.prune_effects(t);
    let boosting = t < scene.boat_boost_until;
    scene.boat_phase += dt * if boosting { 24.0 } else { 5.0 };

    let screen = ctx.viewport_rect();
    let hour = scene.hour_override.unwrap_or(live_hour);
    let (top, low, dark) = sky(hour);
    let stage = Stage::new(screen, dark);
    let (people, home) = cast(state, &stage);
    scene.advance(&people, &stage, dt);

    let mut chosen = None;
    egui::Area::new(Id::unique("stroll_area")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.set_opacity((t / 0.35).clamp(0.0, 1.0));
        // Nothing behind the scene takes the focus or a click.
        ctx.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
        let bg_resp = ui.allocate_response(screen.size(), Sense::click());
        let painter = ui.painter().clone();
        let Some(art) = scene.art.get() else {
            gradient(&painter, screen, top, low);
            ui.put(Rect::from_center_size(screen.center(), Vec2::splat(30.0)), egui::Spinner::new());
            return;
        };
        let (orb_rect, sea_rect) = paint_sky(art, &painter, &stage, (top, low), hour, t, &scene);
        let boat_rect = paint_boat(art, &painter, &stage, scene.boat_phase, boosting, t);
        paint_promenade(&painter, &stage, art, t);
        let cat_rect = paint_cat(&painter, &stage, ctx.pointer_hover_pos(), scene.cat_purr_at, t);
        paint_fireflies(&painter, &stage, t);

        // Interactive background objects registered in visual depth order (behind people):
        // 1. Sun/moon orb: drag horizontally across the sky to scrub time of day.
        let orb_resp = ui.interact(orb_rect, ui.scope_id().with("stroll_orb"), Sense::drag());
        // 2. Sailboat: click for a cheerful breeze gust.
        let boat_resp = ui.interact(boat_rect, ui.scope_id().with("stroll_boat"), Sense::click());
        // 3. Sea-wall cat: click to pet and make it purr.
        let cat_resp = ui.interact(cat_rect, ui.scope_id().with("stroll_cat"), Sense::click());

        // Those in front cover those behind them (people always take top click priority).
        let mut order: Vec<&Person> = people.iter().collect();
        order.sort_by(|a, b| scene.walkers[&a.id].at.y.total_cmp(&scene.walkers[&b.id].at.y));
        let mut note = None;
        let mut hovered_any_person = false;
        for person in order {
            let walker = &scene.walkers[&person.id];
            let entry = &state.agents[&person.id];
            let arrived = person.place.is_some_and(|place| place.distance(walker.at) < 1.0);
            let look = Look {
                status: person.status,
                color: entry.identity().0,
                icon: Icon::for_provider(&entry.snapshot.provider),
                size: person.size,
                moves: !arrived,
                seated: arrived && person.status == AgentStatus::Idle,
                seed: seed_of(&person.id),
            };
            let space = paint_person(art, ui, &stage, walker, &look, t);
            let resp = ui.interact(space, ui.scope_id().with(&person.id), Sense::click());
            let title = entry.snapshot.display_title();
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
            if resp.hovered() || resp.has_focus() {
                hovered_any_person = true;
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                note = Some((&person.id, space));
            }
            if resp.clicked() {
                chosen = Some(person.id.clone());
            }
        }

        if !hovered_any_person && (orb_resp.hovered() || orb_resp.dragged()) {
            ctx.set_cursor_icon(if orb_resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        if orb_resp.dragged() {
            let dx = orb_resp.drag_delta().x;
            let span = (screen.width() - 180.0).max(1.0);
            scene.nudge_hour(live_hour, dx / span * 13.0);
        }
        if cat_resp.clicked() && chosen.is_none() {
            scene.pet_cat(t);
        }
        if boat_resp.clicked() && chosen.is_none() {
            scene.boat_boost_until = t + 2.4;
            scene.add_ripple(boat_rect.center_bottom(), t);
        }

        // Click water for ripples, or dark sky for a shooting star.
        if bg_resp.clicked()
            && chosen.is_none()
            && !cat_resp.clicked()
            && !boat_resp.clicked()
            && !orb_resp.dragged()
            && let Some(pos) = bg_resp.interact_pointer_pos()
        {
            if sea_rect.contains(pos) {
                scene.add_ripple(pos, t);
            } else if pos.y < stage.horizon && stage.dark > 0.35 {
                scene.add_meteor(pos, t);
            }
        }

        let soft = Color32::from_rgb(196, 198, 214);
        if let Some((id, space)) = note {
            let entry = &state.agents[id];
            let lines = [
                (entry.snapshot.display_title(), 14.0, Color32::WHITE),
                (&doing(state, id), 12.5, soft),
                (&entry.project_label, 12.0, entry.identity().0.lerp_to_gamma(Color32::WHITE, 0.45)),
            ];
            paint_note(&painter, space.center_top() - Vec2::new(0.0, 8.0), screen, 340.0, &lines);
        } else if !hovered_any_person && cat_resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            let mood = if scene.cat_pets == 0 {
                "Watching the pointer · click to pet".to_owned()
            } else if scene.cat_purr_at.is_some_and(|p| t - p < PURR_LIFE) {
                format!("Purring happily (petted {})", scene.cat_pets)
            } else {
                format!("Content on the wall (petted {}) · click to pet", scene.cat_pets)
            };
            let lines = [("The sea-wall cat", 13.5, Color32::WHITE), (mood.as_str(), 12.0, soft)];
            paint_note(&painter, cat_rect.center_top() - Vec2::new(0.0, 8.0), screen, 280.0, &lines);
        } else if !hovered_any_person && orb_resp.hovered() && !orb_resp.dragged() {
            let label = if (6.0..19.0).contains(&hour) { "The sun" } else { "The moon" };
            let lines = [(label, 13.0, Color32::WHITE), ("Drag across the sky to change the hour", 12.0, soft)];
            paint_note(&painter, orb_rect.center_top() - Vec2::new(0.0, 6.0), screen, 260.0, &lines);
        } else if !hovered_any_person && boat_resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            let lines = [("Bay sloop", 13.0, Color32::WHITE), ("Click for a gust of wind", 12.0, soft)];
            paint_note(&painter, boat_rect.center_top() - Vec2::new(0.0, 6.0), screen, 220.0, &lines);
        }
        let greeting = match hour {
            5.0..12.0 => "A morning paseo",
            12.0..18.0 => "An afternoon paseo",
            _ => "An evening paseo",
        };
        let text = summary(&people, home);
        let lines = [(greeting, 17.0, Color32::WHITE), (text.as_str(), 13.0, soft)];
        paint_note(&painter, screen.left_top(), screen.shrink(8.0), screen.width() - 250.0, &lines);
        let clock = format_clock(hour);
        let time_line =
            if scene.hour_override.is_some() { format!("{clock} · T cycle · R live") } else { format!("{clock} · T / ← → time") };
        let hint = [(time_line.as_str(), 12.0, Color32::WHITE), ("Esc to go back", 11.5, soft)];
        paint_note(&painter, screen.right_top(), screen.shrink(8.0), 210.0, &hint);
    });
    ctx.data_mut(|d| d.insert_temp(scene_id(), scene));
    ctx.request_repaint_after(FRAME);
    if let Some(id) = chosen {
        close(ctx, state);
        state.select_agent(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> Stage {
        Stage::new(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0)), 1.0)
    }

    fn person(id: &str, place: Option<Pos2>, follows: Option<(String, f32)>) -> Person {
        Person { id: id.into(), status: AgentStatus::Running, place, size: 1.0, follows }
    }

    #[test]
    fn the_sky_is_dark_at_night_and_changes_without_a_jump() {
        assert_eq!(sky(23.9).2, 1.0);
        assert_eq!(sky(12.0).2, 0.0);
        let mut last = sky(0.0).2;
        for i in 1..=2400_u16 {
            let dark = sky(f32::from(i) / 100.0).2;
            assert!((dark - last).abs() < 0.02, "at {i}");
            last = dark;
        }
    }

    #[test]
    fn someone_who_stops_working_walks_to_a_place_and_stays() {
        let (mut scene, stage) = (Scene::default(), stage());
        scene.advance(&[person("a", None, None)], &stage, 0.03);
        let place = Pos2::new(640.0, stage.benches);
        let start = scene.walkers["a"].at;
        let rests = [person("a", Some(place), None)];
        scene.advance(&rests, &stage, 0.03);
        assert!(scene.walkers["a"].at.distance(start) < 6.0);
        for _ in 0..600 {
            scene.advance(&rests, &stage, 0.03);
        }
        assert!(scene.walkers["a"].at.distance(place) < 1.0);
    }

    #[test]
    fn walkers_stay_around_the_view_and_children_keep_behind() {
        let (mut scene, stage) = (Scene::default(), stage());
        let people = [person("a", None, None), person("b", None, Some(("a".into(), 44.0)))];
        for _ in 0..5000 {
            scene.advance(&people, &stage, 0.05);
            let (a, b) = (scene.walkers["a"], scene.walkers["b"]);
            for x in [a.at.x, b.at.x] {
                assert!((-OFFSTAGE - 4.0..=1280.0 + OFFSTAGE + 4.0).contains(&x), "{x}");
            }
            let gap = (a.at.x - b.at.x).abs();
            assert!((gap - 44.0).abs() < 1.0 || gap > 1280.0, "{gap}");
        }
        scene.advance(&[], &stage, 0.05);
        assert!(scene.walkers.is_empty());
    }

    #[test]
    fn time_scrubbing_presets_and_effects_behave_cleanly() {
        let mut scene = Scene::default();
        scene.nudge_hour(23.75, 0.5);
        assert!((scene.hour_override.unwrap() - 0.25).abs() < 1e-4);
        assert_eq!(format_clock(scene.hour_override.unwrap()), "00:15");

        scene.hour_override = None;
        scene.cycle_time_preset();
        assert!(scene.hour_override.is_some());
        for _ in 0..4 {
            scene.cycle_time_preset();
        }
        assert!(scene.hour_override.is_none());

        scene.pet_cat(1.0);
        assert_eq!(scene.cat_pets, 1);
        assert_eq!(scene.cat_purr_at, Some(1.0));

        scene.add_ripple(Pos2::new(100.0, 200.0), 1.0);
        scene.add_meteor(Pos2::new(300.0, 80.0), 1.0);
        scene.prune_effects(1.5);
        assert_eq!(scene.ripples.len(), 1);
        assert_eq!(scene.meteors.len(), 1);
        scene.prune_effects(3.0);
        assert!(scene.ripples.is_empty());
        assert!(scene.meteors.is_empty());
    }
}
