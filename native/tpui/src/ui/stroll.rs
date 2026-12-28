//! The agents out for an evening stroll. Running ones walk along the promenade, the others stand or
//! sit where their state puts them, and a click on one opens it.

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
const BENCH_GAP: f32 = 250.0;
const SEATS: usize = 3;
const MOST: usize = 60;

#[derive(Clone, Default)]
struct Scene {
    opened: f64,
    last: f64,
    walkers: HashMap<String, Walker>,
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
    ctx.data_mut(|d| d.insert_temp(scene_id(), Scene { opened, last: opened, ..Default::default() }));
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
        Self {
            view,
            horizon: y(0.5),
            wall: y(0.64),
            benches: y(0.72),
            stand: y(0.86),
            walk: y(0.95),
            dark,
        }
    }

    /// `color` as it looks at this hour.
    fn lit(&self, color: Color32) -> Color32 {
        color.lerp_to_gamma(Color32::from_rgb(22, 24, 62), self.dark * 0.42)
    }

    fn benches(&self) -> impl Iterator<Item = f32> {
        let count = (self.view.width() / BENCH_GAP).floor().max(1.0);
        let gap = self.view.width() / count;
        let left = self.view.left();
        (0..count as usize).map(move |i| left + gap * (i as f32 + 0.5))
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
        .map(|(x, seat)| Pos2::new(x + (seat as f32 - (SEATS - 1) as f32 * 0.5) * 38.0, stage.benches))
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
    for (at, color) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.left_bottom(), bottom),
        (rect.right_bottom(), bottom),
    ] {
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

/// A band through `points`, each with the width there. Its edges are smooth, which those of a mesh
/// are not by themselves.
fn band(painter: &Painter, points: &[(Pos2, f32)], color: Color32) {
    let soft = 0.5 / painter.ctx().pixels_per_point();
    let mut mesh = Mesh::default();
    for (i, (at, width)) in points.iter().enumerate() {
        let (before, after) = (points[i.saturating_sub(1)].0, points[(i + 1).min(points.len() - 1)].0);
        let side = (after - before).normalized().rot90();
        let (inner, outer) = ((width * 0.5 - soft).max(0.0), width * 0.5 + soft);
        for (out, color) in [
            (outer, Color32::TRANSPARENT),
            (inner, color),
            (-inner, color),
            (-outer, Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(*at + side * out, color);
        }
        if i > 0 {
            for a in (i as u32 - 1) * 4..i as u32 * 4 - 1 {
                mesh.add_triangle(a, a + 1, a + 4);
                mesh.add_triangle(a + 1, a + 4, a + 5);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_sky(painter: &Painter, stage: &Stage, colors: (Color32, Color32), hour: f32, t: f32) {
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
    // The sun is up from 6 to 19, the moon for the rest of the day.
    let by_day = (6.0..19.0).contains(&hour);
    let way = if by_day { (hour - 6.0) / 13.0 } else { ((hour + 5.0) % 24.0) / 11.0 };
    let high = (stage.horizon - view.top()) * 0.74;
    let at = Pos2::new(
        egui::lerp(view.left() + 90.0..=view.right() - 90.0, way),
        stage.horizon + 14.0 - high * (PI * way).sin(),
    );
    let light = if by_day { Color32::from_rgb(255, 232, 170) } else { Color32::from_rgb(236, 238, 255) };
    glow(painter, at, Vec2::splat(130.0), light.gamma_multiply(0.42));
    painter.circle_filled(at, 24.0, light);
    if !by_day {
        for (x, y, r) in [(-8.0, -5.0, 5.0), (7.0, 4.0, 4.0), (-2.0, 11.0, 3.0), (9.0, -9.0, 2.5)] {
            painter.circle_filled(at + Vec2::new(x, y), r, Color32::from_rgb(208, 212, 236));
        }
    }
    // Hills across the bay.
    for (height, stretch, shade) in [(46.0, 0.006, 0.28), (26.0, 0.011, 0.5)] {
        let color = low.lerp_to_gamma(stage.lit(Color32::from_rgb(46, 62, 104)), shade + 0.3);
        let ridge = |x: f32| height * (0.62 + 0.26 * (x * stretch + shade * 9.0).sin() + 0.12 * (x * stretch * 2.7).sin());
        let mut mesh = Mesh::default();
        let steps = (view.width() / 12.0).ceil() as u32;
        let mut top = Vec::new();
        for i in 0..=steps {
            let x = view.left() + i as f32 * 12.0;
            top.push((Pos2::new(x, stage.horizon - ridge(x)), 2.0));
            mesh.colored_vertex(top[i as usize].0, color);
            mesh.colored_vertex(Pos2::new(x, stage.horizon), color);
            if i > 0 {
                mesh.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
                mesh.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
            }
        }
        painter.add(Shape::mesh(mesh));
        band(painter, &top, color);
    }
    // Windows in the town below them.
    if stars > 0.0 {
        for i in 0..70_u32 {
            let spot = Vec2::new(chance(i + 900) * view.width(), -2.0 - chance(i + 700) * 12.0);
            let lamp = Color32::from_rgb(255, 205, 120).gamma_multiply(stars * (0.4 + 0.6 * chance(i + 500)));
            painter.circle_filled(Pos2::new(view.left(), stage.horizon) + spot, 1.0, lamp);
        }
    }
    let sea = Rect::from_x_y_ranges(view.x_range(), stage.horizon..=stage.wall);
    let deep = stage.lit(Color32::from_rgb(24, 92, 138));
    gradient(painter, sea, low.lerp_to_gamma(deep, 0.55), deep);
    // Light on the water, below the sun or the moon and anywhere on the waves.
    for i in 0..110_u32 {
        let depth = chance(i + 50);
        let below = i % 2 == 0;
        let x = if below {
            at.x + (chance(i + 90) - 0.5) * (40.0 + 150.0 * depth)
        } else {
            view.left() + chance(i + 90) * view.width()
        };
        let y = sea.top() + 3.0 + depth * (sea.height() - 6.0);
        let shine = (t * (0.7 + chance(i)) + i as f32 * 1.7).sin().max(0.0);
        let half = 3.0 + 9.0 * depth;
        let color = light.gamma_multiply(shine * if below { 0.6 } else { 0.16 });
        painter.hline(x - half..=x + half, y, Stroke::new(1.4, color));
    }
}

fn paint_boat(painter: &Painter, stage: &Stage, t: f32) {
    let span = stage.view.width() + 200.0;
    let x = stage.view.left() - 100.0 + (t * 5.0 + span * 0.3) % span;
    let at = Pos2::new(x, stage.horizon + 20.0 + (t * 0.9).sin() * 1.2);
    let tilt = (t * 0.7).sin() * 1.5;
    let sail = stage.lit(Color32::from_rgb(250, 246, 236));
    let hull = stage.lit(Color32::from_rgb(140, 58, 52));
    let mast = at + Vec2::new(tilt, -34.0);
    painter.line_segment([at, mast], Stroke::new(1.5, hull));
    let shape = |points: Vec<Pos2>, fill| Shape::convex_polygon(points, fill, Stroke::NONE);
    painter.add(shape(vec![mast + Vec2::new(1.5, 1.0), at + Vec2::new(17.0, -5.0), at + Vec2::new(1.5, -5.0)], sail));
    painter.add(shape(vec![mast + Vec2::new(-1.5, 5.0), at + Vec2::new(-1.5, -5.0), at + Vec2::new(-11.0, -5.0)], sail));
    let deck = [(-17.0, -3.0), (19.0, -3.0), (12.0, 4.0), (-11.0, 4.0)];
    painter.add(shape(deck.map(|(x, y)| at + Vec2::new(x, y)).to_vec(), hull));
}

fn paint_promenade(painter: &Painter, stage: &Stage) {
    let view = stage.view;
    let ground = Rect::from_x_y_ranges(view.x_range(), stage.wall..=view.bottom());
    let (far, near) = (Color32::from_rgb(196, 178, 158), Color32::from_rgb(226, 208, 184));
    gradient(painter, ground, stage.lit(far), stage.lit(near));
    // Waves laid into the paving, wider towards the front.
    let tile = stage.lit(Color32::from_rgb(142, 122, 110)).gamma_multiply(0.5);
    for (part, high) in [(0.36, 3.0), (0.52, 4.5), (0.72, 6.5), (0.96, 9.0)] {
        let y = egui::lerp(ground.y_range().min..=ground.y_range().max, part);
        let points = (0..=(view.width() / 8.0) as usize + 1)
            .map(|i| {
                let x = i as f32 * 8.0;
                Pos2::new(view.left() + x, y + (x / (high * 6.0)).sin() * high)
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(high, tile)));
    }
    let stone = stage.lit(Color32::from_rgb(238, 226, 208));
    let wall = Rect::from_x_y_ranges(view.x_range(), stage.wall - 12.0..=stage.wall + 6.0);
    painter.rect_filled(wall, 0.0, stage.lit(Color32::from_rgb(204, 188, 168)));
    painter.rect_filled(wall.with_max_y(wall.top() + 5.0), 0.0, stone);
}

fn paint_palm(painter: &Painter, stage: &Stage, x: f32, t: f32) {
    let foot = Pos2::new(x, stage.wall + 14.0);
    let lean = (chance(x as u32) - 0.5) * 36.0;
    let sway = (t * 0.6 + x).sin() * 3.0;
    let height = stage.view.height() * 0.3;
    let on_trunk = |part: f32| foot + Vec2::new((lean + sway) * part * part, -height * part);
    let bark = stage.lit(Color32::from_rgb(120, 88, 66));
    let trunk: Vec<_> = (0..=10_u16)
        .map(|i| f32::from(i) / 10.0)
        .map(|part| (on_trunk(part), 8.5 - 3.5 * part))
        .collect();
    band(painter, &trunk, bark);
    let crown = on_trunk(1.0);
    for i in 0..9_u16 {
        let turn = f32::from(i) / 8.0;
        let reach = Vec2::new((turn - 0.5) * 150.0 + sway, -78.0 * (PI * turn).sin() - 14.0);
        let green = if i % 2 == 0 { Color32::from_rgb(58, 122, 84) } else { Color32::from_rgb(42, 100, 72) };
        let green = stage.lit(green);
        let frond: Vec<_> = (0..=16_u16)
            .map(|k| {
                let k = f32::from(k) / 16.0;
                let at = crown + Vec2::new(reach.x * k, reach.y * k + 66.0 * k * k);
                (at, 1.5 + 11.5 * (0.35 + 3.0 * k).min(1.0) * (1.0 - k))
            })
            .collect();
        band(painter, &frond, green);
    }
    for (x, y, r) in [(-4.0, 4.0, 4.0), (4.5, 3.5, 3.5), (0.5, 7.0, 4.0)] {
        painter.circle_filled(crown + Vec2::new(x, y), r, stage.lit(Color32::from_rgb(92, 64, 48)));
    }
}

fn paint_lamp(painter: &Painter, stage: &Stage, x: f32) {
    let foot = Pos2::new(x, stage.benches + 8.0);
    let head = foot - Vec2::new(0.0, stage.view.height() * 0.2);
    let iron = stage.lit(Color32::from_rgb(48, 54, 66));
    painter.line_segment([foot, head], Stroke::new(4.0, iron));
    painter.line_segment([foot, foot - Vec2::new(0.0, 14.0)], Stroke::new(8.0, iron));
    let bulb = head - Vec2::new(0.0, 8.0);
    let warm = Color32::from_rgb(255, 214, 140);
    if stage.dark > 0.2 {
        glow(painter, bulb, Vec2::splat(120.0), warm.gamma_multiply(0.6 * stage.dark));
        glow(painter, foot + Vec2::new(0.0, 14.0), Vec2::new(130.0, 34.0), warm.gamma_multiply(0.5 * stage.dark));
    }
    let glass = Color32::from_rgb(240, 240, 234).lerp_to_gamma(Color32::from_rgb(255, 238, 196), stage.dark);
    painter.circle_filled(bulb, 9.0, glass);
    painter.rect_filled(Rect::from_center_size(bulb - Vec2::new(0.0, 9.0), Vec2::new(12.0, 3.0)), 1.0, iron);
}

fn paint_bench(painter: &Painter, stage: &Stage, x: f32) {
    let wood = stage.lit(Color32::from_rgb(150, 96, 62));
    let iron = stage.lit(Color32::from_rgb(48, 54, 66));
    let seat = Pos2::new(x, stage.benches - 13.0);
    for side in [-52.0, 52.0] {
        let leg = seat + Vec2::new(side, 0.0);
        painter.line_segment([leg - Vec2::new(0.0, 26.0), leg + Vec2::new(0.0, 14.0)], Stroke::new(3.0, iron));
    }
    for up in [24.0, 15.0, 0.0] {
        let slat = Rect::from_center_size(seat - Vec2::new(0.0, up), Vec2::new(124.0, 5.0));
        painter.rect_filled(slat, 2.0, wood);
    }
}

/// A cat on the sea wall. It watches the pointer.
fn paint_cat(painter: &Painter, stage: &Stage, pointer: Option<Pos2>, t: f32) {
    let at = Pos2::new(stage.view.left() + stage.view.width() * 0.34, stage.wall - 12.0);
    let fur = stage.lit(Color32::from_rgb(52, 48, 60));
    let tail: Vec<Pos2> = (0..=8_u16)
        .map(|i| {
            let k = f32::from(i) / 8.0;
            at + Vec2::new(-9.0 - 9.0 * k + (t * 1.3 + k * 2.0).sin() * 5.0 * k, -3.0 + 19.0 * k)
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
        if awake {
            painter.circle_filled(eye, 2.2, Color32::from_rgb(236, 214, 98));
            painter.circle_filled(eye + look * 1.0, 1.1, Color32::BLACK);
        } else {
            painter.hline(eye.x - 2.0..=eye.x + 2.0, eye.y, Stroke::new(1.0, Color32::from_rgb(150, 140, 110)));
        }
    }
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
fn paint_person(ui: &Ui, stage: &Stage, walker: &Walker, look: &Look, t: f32) -> Rect {
    let painter = ui.painter();
    let s = look.size;
    let v = |x: f32, y: f32| Vec2::new(x, y) * s;
    let foot = walker.at;
    let coat = stage.lit(look.color);
    let dark = coat.lerp_to_gamma(Color32::from_rgb(18, 18, 34), 0.5);
    let mut hip = foot - v(0.0, 13.0);
    if look.seated {
        for x in [-5.0, 5.0] {
            painter.line_segment([hip + v(x, 0.0), hip + v(x, 11.0)], Stroke::new(5.0 * s, dark));
        }
    } else {
        painter.add(Shape::ellipse_filled(foot + v(0.0, 1.0), v(15.0, 4.0), Color32::from_black_alpha(60)));
        let swing = if look.moves { walker.step.sin() * 7.5 } else { 0.0 };
        if look.moves {
            hip.y -= walker.step.cos().abs() * 2.0 * s;
        }
        for (x, way) in [(-4.5, swing), (4.5, -swing)] {
            let lift = if look.moves { (way * walker.dir).max(0.0) * 0.35 } else { 0.0 };
            painter.line_segment([hip + v(x, -2.0), foot + v(x + way, -2.0 - lift)], Stroke::new(5.0 * s, dark));
        }
    }
    let breath = if look.moves { 0.0 } else { (t * 1.6 + look.seed as f32 % 7.0).sin() * 0.6 };
    let body = Rect::from_min_max(hip + v(-13.0, -26.0 - breath), hip + v(13.0, 1.0));
    let shoulder = body.top() + 9.0 * s;
    let arm = |side: f32, hand: Vec2| {
        let from = Pos2::new(body.center().x + side * 11.5 * s, shoulder);
        painter.line_segment([from, from + hand * s], Stroke::new(5.0 * s, dark));
        from + hand * s
    };
    let swing = if look.moves { walker.step.sin() * 5.0 } else { 0.0 };
    arm(-1.0, Vec2::new(-3.0 - swing, 13.0));
    let hand = match look.status {
        AgentStatus::NeedsInput if !look.moves => arm(1.0, Vec2::new(8.0 + (t * 7.0).sin() * 4.0, -19.0)),
        AgentStatus::Unread if !look.moves => arm(1.0, Vec2::new(7.0, -8.0)),
        _ => arm(1.0, Vec2::new(3.0 + swing, 13.0)),
    };
    painter.rect_filled(body, CornerRadius::same((9.0 * s) as u8), coat);
    paint_icon(ui, look.icon, body.center() + v(0.0, 1.0), 13.0 * s, Color32::WHITE);

    let nod = if look.seated { v(0.0, 2.0 + (t * 0.8 + look.seed as f32 % 5.0).sin()) } else { Vec2::ZERO };
    let head = Pos2::new(body.center().x, body.top() - 8.0 * s) + nod;
    // Faces catch what light there is.
    let skin = Color32::from_rgb(250, 232, 208);
    painter.circle_filled(head, 11.5 * s, skin.lerp_to_gamma(stage.lit(skin), 0.4));
    let straw = stage.lit(Color32::from_rgb(232, 200, 128));
    let hair = stage.lit([Color32::from_rgb(74, 52, 44), Color32::from_rgb(38, 34, 42), Color32::from_rgb(176, 112, 62)][(look.seed / 5 % 3) as usize]);
    match look.seed % 3 {
        0 => {
            let crown = Rect::from_center_size(head - v(0.0, 11.0), v(15.0, 9.0));
            painter.rect_filled(crown, CornerRadius::same((4.0 * s) as u8), straw);
            painter.add(Shape::ellipse_filled(head - v(0.0, 7.0), v(15.0, 3.0), straw));
            let band = Rect::from_center_size(head - v(0.0, 9.0), v(15.0, 2.5));
            painter.rect_filled(band, 0.0, coat);
        }
        1 => {
            painter.add(Shape::ellipse_filled(head - v(0.0, 8.5), v(9.5, 4.5), hair));
            painter.circle_filled(head - v(0.0, 14.0), 4.0 * s, hair);
        }
        _ => {
            painter.add(Shape::ellipse_filled(head - v(1.0, 8.5), v(10.0, 4.5), hair));
        }
    }
    let turn = if look.moves { walker.dir * 3.5 } else { 0.0 };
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

    let mut space = Rect::from_min_max(head - v(16.0, 13.0), foot + v(16.0, 3.0));
    if look.moves {
        return space;
    }
    let above = head - v(0.0, 13.0);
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
    let rows: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(i, (text, size, color))| truncated_galley(painter, text, font(i, *size), *color, most))
        .collect();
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
    let now = ctx.input(|i| i.time);
    let dt = (now - scene.last).clamp(0.0, 0.1) as f32;
    let t = (now - scene.opened) as f32;
    scene.last = now;
    let screen = ctx.viewport_rect();
    let hour = hour_now();
    let (top, low, dark) = sky(hour);
    let stage = Stage::new(screen, dark);
    let (people, home) = cast(state, &stage);
    scene.advance(&people, &stage, dt);

    let mut chosen = None;
    egui::Area::new(Id::unique("stroll_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_opacity((t / 0.35).clamp(0.0, 1.0));
            // Nothing behind the scene takes the focus or a click.
            ctx.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            ui.allocate_response(screen.size(), Sense::hover());
            let painter = ui.painter().clone();
            paint_sky(&painter, &stage, (top, low), hour, t);
            paint_boat(&painter, &stage, t);
            paint_promenade(&painter, &stage);
            paint_cat(&painter, &stage, ctx.pointer_hover_pos(), t);
            let gap = screen.width() / stage.benches().count() as f32;
            for (i, x) in stage.benches().enumerate() {
                if i % 2 == 0 {
                    paint_palm(&painter, &stage, x - gap * 0.36, t);
                }
                if x + gap < screen.right() {
                    paint_lamp(&painter, &stage, x + gap * 0.5);
                }
                paint_bench(&painter, &stage, x);
            }
            // Those in front cover those behind them.
            let mut order: Vec<&Person> = people.iter().collect();
            order.sort_by(|a, b| scene.walkers[&a.id].at.y.total_cmp(&scene.walkers[&b.id].at.y));
            let mut note = None;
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
                let space = paint_person(ui, &stage, walker, &look, t);
                let resp = ui.interact(space, ui.scope_id().with(&person.id), Sense::click());
                let title = entry.snapshot.display_title();
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
                if resp.hovered() || resp.has_focus() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    note = Some((&person.id, space));
                }
                if resp.clicked() {
                    chosen = Some(person.id.clone());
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
            }
            let greeting = match hour {
                5.0..12.0 => "A morning paseo",
                12.0..18.0 => "An afternoon paseo",
                _ => "An evening paseo",
            };
            let text = summary(&people, home);
            let lines = [(greeting, 17.0, Color32::WHITE), (text.as_str(), 13.0, soft)];
            paint_note(&painter, screen.left_top(), screen.shrink(8.0), screen.width() - 190.0, &lines);
            let hint = [("Esc to go back", 12.0, soft)];
            paint_note(&painter, screen.right_top(), screen.shrink(8.0), 160.0, &hint);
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
}
