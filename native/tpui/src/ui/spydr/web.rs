//! The picture of a run. Its tasks hang in a spider web around the root, or stand in a tree, and
//! each agent is a spider that walks down the silk to its task. Light runs along a thread while
//! someone works at its end, and back up to the parent when a result is accepted.

use crate::agent_graph::chance;
use crate::flow;
use crate::icons::Icon;
use crate::motion;
use crate::spydr::{Role, Status, Task, TaskId};
use crate::theme::{Palette, ui_font, ui_mono};
use crate::ui::agent_graph::atlas::{Canvas, GLOW, NEBULAE, RAYS, light};
use crate::ui::widgets::{elided_galley, lines_tooltip, paint_icon, paint_truncated_text};
use egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureId, Ui, Vec2,
    WidgetInfo,
};
use fastframe_fonts::Weight;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::ops::RangeInclusive;

const NIGHT: Color32 = Color32::from_rgb(7, 7, 13);
pub const INK: Color32 = Color32::from_rgb(232, 235, 244);
pub const SOFT_INK: Color32 = Color32::from_rgb(158, 164, 186);
pub const PLATE: Color32 = Color32::from_rgba_premultiplied(13, 14, 23, 236);
const PLATE_LIT: Color32 = Color32::from_rgba_premultiplied(27, 29, 46, 244);
const SILK: Color32 = Color32::from_rgb(150, 160, 205);

pub const DONE: Color32 = Color32::from_rgb(84, 224, 140);
pub const FAILED: Color32 = Color32::from_rgb(255, 107, 107);
pub const ASKS: Color32 = Color32::from_rgb(255, 196, 64);
pub const WAITING: Color32 = Color32::from_rgb(128, 136, 164);

/// The colour of a role: of its spiders, and of the task they are at.
pub const fn tint_of(role: Role) -> Color32 {
    match role {
        Role::Decomposer => Color32::from_rgb(172, 142, 255),
        Role::Worker => Color32::from_rgb(92, 182, 255),
        Role::Synthesizer => Color32::from_rgb(247, 124, 200),
        Role::Reviewer => Color32::from_rgb(58, 219, 200),
        Role::Aggregator => Color32::from_rgb(190, 226, 84),
    }
}

/// The size of a task at full size, in points.
pub const NODE: Vec2 = Vec2::new(208.0, 74.0);
/// Free space around each task of a web.
const AIR: Vec2 = Vec2::new(16.0, 22.0);
/// The distance of the rings, before the web grows to make room.
const RING: f32 = 120.0;
const GAP: Vec2 = Vec2::new(COLUMN_GAP, 56.0);
/// More subtasks than this that are not split stand in a column below their parent.
const ROW_OF_LEAVES: usize = 2;
const COLUMN_INDENT: f32 = 26.0;
/// Wide enough for a spider on the edge of one task of a tree to stay off the next, down to
/// zoom 0.6.
const COLUMN_GAP: f32 = 26.0;
const ZOOM: RangeInclusive<f32> = 0.12..=2.0;
/// Below this size a task shows its title and an icon only, in letters that can still be read.
const READABLE: f32 = 0.82;
const SMALLEST: f32 = 10.5;
/// Seconds that a result takes to its parent, and that a flash takes to fade.
const COMET: f64 = 1.1;
const FLASH: f64 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Web,
    Tree,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The point of the picture in the middle of the free space.
    pub target: Pos2,
    pub zoom: f32,
}

impl Camera {
    pub fn see(self, free: Rect, at: Pos2) -> Pos2 {
        free.center() + (at - self.target) * self.zoom
    }

    fn node(self, free: Rect, at: Pos2) -> Rect {
        Rect::from_center_size(self.see(free, at), NODE * self.zoom)
    }

    /// Zooms and keeps the point under `at` where it is.
    pub fn zoom_at(&mut self, free: Rect, at: Pos2, by: f32) {
        let zoom = (self.zoom * by).clamp(*ZOOM.start(), *ZOOM.end());
        let off = at - free.center();
        self.target += off / self.zoom - off / zoom;
        self.zoom = zoom;
    }

    /// Has all of `bounds` in view, at full size at most.
    fn fitting(free: Rect, bounds: Rect) -> Self {
        let zoom = (free.size() / bounds.size().max(Vec2::splat(1.0))).min_elem();
        Self { target: bounds.center(), zoom: zoom.clamp(*ZOOM.start(), 1.0) }
    }
}

/// What the picture says about a task.
pub struct Card {
    pub title: String,
    pub icon: Icon,
    pub tint: Color32,
    pub text: String,
    /// How long it has taken, such as "2m 4s".
    pub time: String,
    pub status: Status,
    /// The share of the subtasks that are done.
    pub done: Option<f32>,
    /// Tasks below it that are folded away.
    pub hidden: usize,
    pub is_paused: bool,
    pub spiders: Vec<Spider>,
}

pub struct Spider {
    pub role: Role,
    /// Its place among the workers on the task.
    pub seat: usize,
    /// It waits for an answer from the user.
    pub asks: bool,
    /// It set out just now, so that it is seen to arrive.
    pub is_new: bool,
}

#[derive(Default)]
struct Places {
    key: u64,
    at: BTreeMap<TaskId, Pos2>,
    bounds: Option<Rect>,
}

/// What the picture remembers from one frame to the next.
#[derive(Default)]
pub struct Stage {
    /// Where the user moved it. Without it the whole run is in view.
    pub camera: Option<Camera>,
    /// It keeps the tasks that agents work on in view.
    pub follows: bool,
    places: Places,
    now: Option<Camera>,
    selected: Option<TaskId>,
    /// The task that stays in view until the user moves the picture.
    reveal: Option<TaskId>,
    /// The status each task had, and when it changed.
    seen: HashMap<TaskId, (Status, f64)>,
    /// When each spider set out.
    spiders: HashMap<(TaskId, Role, usize), f64>,
}

pub struct Clicked {
    /// `None` is a click beside the tasks.
    pub task: Option<TaskId>,
    pub is_double: bool,
}

pub struct Scene<'a> {
    pub tasks: &'a BTreeMap<TaskId, Task>,
    pub root: TaskId,
    pub cards: &'a BTreeMap<TaskId, Card>,
    pub selected: Option<TaskId>,
    pub mode: Mode,
    /// How much wider than tall a web is.
    pub stretch: f32,
    /// The colours of tooltips.
    pub menu: &'a Palette,
    pub texture: Option<TextureId>,
    /// The whole picture, and the part of it that nothing covers.
    pub view: Rect,
    pub free: Rect,
}

impl Stage {
    /// Forgets where it was, for another run.
    pub fn reset(&mut self) {
        let follows = self.follows;
        *self = Self { follows, ..Self::default() };
    }

    /// Moves the picture to a task that is out of view.
    pub fn go_to(&mut self, id: TaskId) {
        self.reveal = Some(id);
    }

    /// The user moves the picture.
    fn hold(&mut self, camera: Camera) {
        self.camera = Some(camera);
        self.follows = false;
        self.reveal = None;
    }

    pub fn zoom_by(&mut self, free: Rect, by: f32) {
        if let Some(mut camera) = self.now {
            camera.zoom_at(free, free.center(), by);
            self.hold(camera);
        }
    }

    /// Paints the run. Returns what was clicked.
    pub fn show(&mut self, ui: &mut Ui, scene: &Scene<'_>, folded: &HashSet<TaskId>) -> Option<Clicked> {
        let (time, focused) = ui.input(|i| (i.time, i.focused));
        let moves = motion::is_on();
        let resp = ui.interact(scene.view, ui.scope_id().with("web"), Sense::click_and_drag());
        self.place(scene, folded);
        if self.selected != scene.selected {
            self.selected = scene.selected;
            self.reveal = scene.selected;
        }
        let camera = self.steer(ui, &resp, scene);
        self.now = Some(camera);

        // A subtask comes out of its parent.
        let mut at = BTreeMap::new();
        for (id, goal) in &self.places.at {
            let from = scene.tasks[id].parent.and_then(|parent| at.get(&parent)).copied().unwrap_or(*goal);
            let key = ui.scope_id().with(("node", *id));
            let glide = |axis: &str, from, to| flow::toward_from(key.with(axis), from, to, 0.5);
            at.insert(*id, Pos2::new(glide("x", from.x, goal.x), glide("y", from.y, goal.y)));
        }
        let rects: BTreeMap<TaskId, Rect> =
            at.iter().map(|(id, at)| (*id, camera.node(scene.free, *at))).collect();

        let mut clicked = resp.clicked().then_some(Clicked { task: None, is_double: false });
        let mut hovered = None;
        let mut responses = BTreeMap::new();
        for (id, rect) in &rects {
            let card = &scene.cards[id];
            let node = ui.interact(*rect, ui.scope_id().with(("click", *id)), Sense::click());
            node.widget_info(|| {
                let label = format!("{}, {}", card.title, card.text);
                WidgetInfo::selected(egui::Role::Button, true, scene.selected == Some(*id), label)
            });
            if node.gained_focus() && !scene.free.contains_rect(*rect) {
                self.go_to(*id);
            }
            if node.hovered() {
                hovered = Some(*id);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if node.clicked() {
                clicked = Some(Clicked { task: Some(*id), is_double: node.double_clicked() });
            }
            let node = if camera.zoom < READABLE && !resp.dragged() {
                let more = [&card.text, &card.time].map(String::as_str).join("  ");
                lines_tooltip(node, scene.menu, &[(card.title.clone(), true), (more.trim_end().to_owned(), false)])
            } else {
                node
            };
            responses.insert(*id, node);
        }
        let near = near(scene, hovered);
        let clear = |id: &TaskId| {
            let is_near = near.as_ref().is_none_or(|near| near.contains(id));
            flow::toward(ui.scope_id().with(("clear", *id)), if is_near { 1.0 } else { 0.3 }, 0.01)
        };
        let clear: BTreeMap<TaskId, f32> = rects.keys().map(|id| (*id, clear(id))).collect();

        let is_alive = self.watch(scene, time);
        let painter = ui.painter().clone();
        painter.rect_filled(scene.view, crate::ui::CARD_RADIUS, NIGHT);
        let sight = Sight {
            scene,
            rects: &rects,
            clear: &clear,
            focus: hovered.or(scene.selected),
            zoom: camera.zoom,
            // Without motion the lights stand still.
            time: if moves { time } else { 0.0 },
            moves,
        };
        if let Some(texture) = scene.texture {
            let mut canvas = Canvas::new(texture);
            sight.draw_night(&mut canvas, camera, self.places.bounds);
            sight.draw_silk(&mut canvas);
            sight.draw_threads(&mut canvas, &self.seen);
            sight.draw_glows(&mut canvas, &self.seen);
            painter.add(Shape::mesh(canvas.mesh));
        } else {
            sight.draw_lines(&painter);
        }
        for (id, rect) in rects.iter().filter(|(_, rect)| scene.view.intersects(**rect)) {
            sight.draw_card(ui, &painter, *id, *rect, &responses[id]);
        }
        let mut lights = scene.texture.map(Canvas::new);
        for (id, rect) in &rects {
            for spider in &scene.cards[id].spiders {
                let since = self.spiders.get(&(*id, spider.role, spider.seat)).copied().unwrap_or(time);
                sight.draw_spider(&painter, lights.as_mut(), *id, *rect, spider, (time - since) as f32);
            }
        }
        if let Some(lights) = lights {
            painter.add(Shape::mesh(lights.mesh));
        }
        if is_alive && moves {
            let pause = if focused { 16 } else { 66 };
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(pause));
        }
        let label = format!("The tasks of {}", scene.cards[&scene.root].title);
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, label.as_str()));
        clicked
    }

    /// Lays the run out again when it changed.
    fn place(&mut self, scene: &Scene<'_>, folded: &HashSet<TaskId>) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        (scene.root, scene.mode, scene.stretch.to_bits()).hash(&mut hasher);
        for id in scene.cards.keys() {
            (id, folded.contains(id), &scene.tasks[id].children).hash(&mut hasher);
        }
        let key = hasher.finish();
        if self.places.key != key || self.places.at.is_empty() {
            let at = layout(scene.tasks, scene.root, folded, scene.mode, scene.stretch);
            let bounds = bounds_of(at.values());
            self.places = Places { key, at, bounds: Some(bounds) };
        }
    }

    /// Turns pointer and wheel into moves of the picture, and returns where it is now.
    fn steer(&mut self, ui: &Ui, resp: &Response, scene: &Scene<'_>) -> Camera {
        let key = |axis: &str| ui.scope_id().with(("camera", axis));
        let free = scene.free;
        let whole = self.places.bounds.unwrap_or(Rect::from_center_size(Pos2::ZERO, NODE));
        let goal = if self.follows {
            let is_busy = |id: &&TaskId| {
                let card = &scene.cards[id];
                !card.spiders.is_empty()
                    || card.status == Status::AwaitingApproval
                    || scene.selected == Some(**id)
            };
            let busy: Vec<_> = self.places.at.keys().filter(is_busy).map(|id| &self.places.at[id]).collect();
            let near = if busy.is_empty() { whole } else { bounds_of(busy.into_iter()).expand(90.0) };
            Camera::fitting(free, near)
        } else if let Some(camera) = &mut self.camera {
            // The panel covers more and more of the picture as it opens.
            if let Some(at) = self.reveal.and_then(|id| self.places.at.get(&id))
                && !free.contains_rect(camera.node(free, *at))
            {
                camera.target = *at;
            }
            *camera
        } else {
            Camera::fitting(free, whole)
        };
        let glide = |axis: &str, to, grain| flow::toward(key(axis), to, grain);
        let mut camera = Camera {
            target: Pos2::new(glide("x", goal.target.x, 0.5), glide("y", goal.target.y, 0.5)),
            zoom: glide("zoom", goal.zoom, 0.0005),
        };
        let before = camera;
        if resp.dragged() {
            camera.target -= resp.drag_delta() / camera.zoom;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        // A task under the pointer must not stop the wheel, but a panel on top does.
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|at| free.contains(*at));
        if let Some(at) = pointer.filter(|_| resp.contains_pointer()) {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            camera.zoom_at(free, at, pinch * (scroll * 0.0024).exp());
        }
        if camera != before {
            // The hand holds the picture, so it does not lag behind.
            flow::pin(key("x"), camera.target.x);
            flow::pin(key("y"), camera.target.y);
            flow::pin(key("zoom"), camera.zoom);
            self.hold(camera);
        }
        camera
    }

    /// Notes what changed since the last frame. Returns whether something moves.
    fn watch(&mut self, scene: &Scene<'_>, time: f64) -> bool {
        // What is there when the page opens did not just happen.
        let is_first = self.seen.is_empty();
        let long_ago = time - 1_000.0;
        for (id, card) in scene.cards {
            let new = (card.status, if is_first { long_ago } else { time });
            let seen = self.seen.entry(*id).or_insert(new);
            if seen.0 != card.status {
                *seen = (card.status, time);
            }
        }
        let spiders = scene.cards.iter().flat_map(|(id, card)| {
            card.spiders.iter().map(|spider| ((*id, spider.role, spider.seat), spider.is_new))
        });
        let spiders: HashMap<_, _> = spiders.collect();
        self.spiders.retain(|spider, _| spiders.contains_key(spider));
        for (spider, is_new) in &spiders {
            self.spiders.entry(*spider).or_insert(if is_first && !is_new { long_ago } else { time });
        }
        !spiders.is_empty() || self.seen.values().any(|(_, since)| time - since < COMET + FLASH)
    }

    /// The run in small with a frame around what is in view. A click moves there.
    pub fn show_map(&mut self, ui: &Ui, scene: &Scene<'_>, map: Rect) {
        let (Some(camera), Some(bounds)) = (self.now, self.places.bounds) else { return };
        let seen = Rect::from_center_size(camera.target, scene.free.size() / camera.zoom);
        if (self.camera.is_none() && !self.follows) || seen.expand(8.0).contains_rect(bounds) {
            return;
        }
        let inner = map.shrink(8.0);
        let scale = (inner.size() / bounds.size()).min_elem();
        let on_map = |at: Pos2| inner.center() + (at - bounds.center()) * scale;
        let painter = ui.painter();
        plate(painter, map, INK.gamma_multiply(0.12));
        for (id, at) in &self.places.at {
            if let Some(parent) = scene.tasks[id].parent.and_then(|parent| self.places.at.get(&parent)) {
                painter.line_segment([on_map(*parent), on_map(*at)], Stroke::new(1.0, SILK.gamma_multiply(0.25)));
            }
        }
        for (id, at) in &self.places.at {
            let dot = Rect::from_center_size(on_map(*at), (NODE * scale).max(Vec2::new(4.0, 3.0)));
            painter.rect_filled(dot, 1.0, scene.cards[id].tint);
        }
        let frame = Rect::from_min_max(on_map(seen.min), on_map(seen.max)).intersect(map.shrink(2.0));
        painter.rect_stroke(frame, 3.0, Stroke::new(1.0, INK.gamma_multiply(0.7)), StrokeKind::Inside);
        let resp = ui.interact(map, ui.scope_id().with("map"), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Map of the tasks"));
        if let Some(at) = resp.interact_pointer_pos() {
            let target = bounds.center() + (at - inner.center()) / scale;
            self.hold(Camera { target, zoom: camera.zoom });
        }
    }
}

/// The task under the pointer with all above and below it. `None` without one.
fn near(scene: &Scene<'_>, hovered: Option<TaskId>) -> Option<HashSet<TaskId>> {
    let mut near: Vec<TaskId> = vec![hovered?];
    let mut at = 0;
    while let Some(id) = near.get(at) {
        near.extend(&scene.tasks[id].children);
        at += 1;
    }
    let mut above = hovered;
    while let Some(id) = above {
        near.push(id);
        above = scene.tasks[&id].parent;
    }
    Some(near.into_iter().collect())
}

fn bounds_of<'a>(places: impl Iterator<Item = &'a Pos2>) -> Rect {
    places.fold(Rect::NOTHING, |all, at| all.union(Rect::from_center_size(*at, NODE)))
}

// -- Where the tasks stand -----------------------------------------------------------------------

/// The middle of each task in view.
pub fn layout(
    tasks: &BTreeMap<TaskId, Task>,
    root: TaskId,
    folded: &HashSet<TaskId>,
    mode: Mode,
    stretch: f32,
) -> BTreeMap<TaskId, Pos2> {
    let children = |id: TaskId| -> &[TaskId] {
        if folded.contains(&id) { &[] } else { &tasks[&id].children }
    };
    // Parents before their children, so that one pass from the back measures the run.
    let mut order = vec![root];
    let mut at = 0;
    while let Some(id) = order.get(at) {
        order.extend(children(*id));
        at += 1;
    }
    match mode {
        Mode::Web => web(&order, children, stretch),
        Mode::Tree => tree(&order, children),
    }
}

/// Each task on the ring of its depth, in the middle of the part of the circle its subtasks take.
fn web<'a>(
    order: &[TaskId],
    children: impl Fn(TaskId) -> &'a [TaskId],
    stretch: f32,
) -> BTreeMap<TaskId, Pos2> {
    let mut leaves = BTreeMap::new();
    for id in order.iter().rev() {
        let below: f32 = children(*id).iter().map(|child| leaves[child]).sum();
        leaves.insert(*id, below.max(1.0));
    }
    let root = order[0];
    // Turned so that the subtasks of the root stand left and right of the vertical alike.
    let first = children(root).first().map_or(0.0, |child| TAU * leaves[child] / leaves[&root]);
    let mut parts = BTreeMap::from([(root, (-FRAC_PI_2 - first, TAU, 0.0_f32))]);
    let mut polar = Vec::with_capacity(order.len());
    for id in order {
        let (mut from, wide, depth) = parts[id];
        polar.push((*id, from + wide * 0.5, depth));
        for child in children(*id) {
            let part = wide * leaves[child] / leaves[id];
            parts.insert(*child, (from, part, depth + 1.0));
            from += part;
        }
    }
    let mut ring = RING;
    loop {
        let on_ring = |(id, angle, depth): &(TaskId, f32, f32)| {
            (*id, Pos2::new(angle.cos() * stretch, angle.sin()) * (depth * ring))
        };
        let places: BTreeMap<_, _> = polar.iter().map(on_ring).collect();
        if !is_crowded(&places) {
            return places;
        }
        ring *= 1.08;
    }
}

fn is_crowded(places: &BTreeMap<TaskId, Pos2>) -> bool {
    let room = NODE + AIR;
    let at: Vec<_> = places.values().collect();
    at.iter().enumerate().any(|(i, a)| {
        at[i + 1..].iter().any(|b| (a.x - b.x).abs() < room.x && (a.y - b.y).abs() < room.y)
    })
}

/// Parents above their children, in the middle of the room these take.
fn tree<'a>(order: &[TaskId], children: impl Fn(TaskId) -> &'a [TaskId]) -> BTreeMap<TaskId, Pos2> {
    let is_column = |id: TaskId| {
        let below = children(id);
        below.len() > ROW_OF_LEAVES && below.iter().all(|child| children(*child).is_empty())
    };
    let row_width = |id: TaskId, widths: &BTreeMap<TaskId, f32>| {
        let below = children(id);
        below.iter().map(|child| widths[child]).sum::<f32>() + GAP.x * below.len().saturating_sub(1) as f32
    };
    let mut widths = BTreeMap::new();
    for id in order.iter().rev() {
        let width = if is_column(*id) { NODE.x + COLUMN_INDENT } else { row_width(*id, &widths).max(NODE.x) };
        widths.insert(*id, width);
    }
    // The left edge and the top of the room each task has.
    let mut rooms = BTreeMap::from([(order[0], Pos2::ZERO)]);
    let mut places = BTreeMap::new();
    for id in order {
        let room = rooms[id];
        if is_column(*id) {
            places.insert(*id, room + NODE * 0.5);
            for (row, child) in children(*id).iter().enumerate() {
                let y = (NODE.y + COLUMN_GAP) * (row + 1) as f32;
                rooms.insert(*child, room + Vec2::new(COLUMN_INDENT, y));
            }
            continue;
        }
        let middle = room.x + widths[id] * 0.5;
        places.insert(*id, Pos2::new(middle, room.y + NODE.y * 0.5));
        let mut x = middle - row_width(*id, &widths) * 0.5;
        for child in children(*id) {
            rooms.insert(*child, Pos2::new(x, room.y + NODE.y + GAP.y));
            x += widths[child] + GAP.x;
        }
    }
    places
}

// -- Painting ------------------------------------------------------------------------------------

/// A thread of silk, as the four points of a curve.
#[derive(Clone, Copy)]
struct Thread([Pos2; 4]);

impl Thread {
    fn at(&self, way: f32) -> Pos2 {
        let [a, b, c, d] = self.0;
        let back = 1.0 - way;
        let sum = a.to_vec2() * (back * back * back)
            + b.to_vec2() * (3.0 * back * back * way)
            + c.to_vec2() * (3.0 * back * way * way)
            + d.to_vec2() * (way * way * way);
        sum.to_pos2()
    }
}

/// One frame of the picture.
struct Sight<'a> {
    scene: &'a Scene<'a>,
    rects: &'a BTreeMap<TaskId, Rect>,
    /// How clear each task is, from 0 to 1.
    clear: &'a BTreeMap<TaskId, f32>,
    /// The task whose way to the root is lit.
    focus: Option<TaskId>,
    zoom: f32,
    time: f64,
    moves: bool,
}

impl Sight<'_> {
    fn thread(&self, id: TaskId) -> Option<Thread> {
        let parent = self.rects.get(&self.scene.tasks[&id].parent?)?;
        let child = self.rects[&id];
        Some(Thread(match self.scene.mode {
            Mode::Web => {
                let (from, to) = (parent.center(), child.center());
                let gap = to - from;
                let side = if id % 2 == 0 { 0.07 } else { -0.07 };
                // Silk trembles while someone is on it.
                let is_busy = self.moves && !self.scene.cards[&id].spiders.is_empty();
                let tremble = if is_busy { ((self.time * 8.0).sin() * 0.012) as f32 } else { 0.0 };
                let bend = gap.rot90() * (side + tremble);
                [from, from + gap / 3.0 + bend, from + gap * 2.0 / 3.0 + bend, to]
            }
            Mode::Tree if self.has_column(self.scene.tasks[&id].parent?) => {
                let from = Pos2::new(parent.left() + COLUMN_INDENT * 0.5 * self.zoom, parent.bottom());
                let to = child.left_center();
                let corner = Pos2::new(from.x, to.y);
                [from, corner, corner, to]
            }
            Mode::Tree => {
                let (from, to) = (parent.center_bottom(), child.center_top());
                let half = Vec2::new(0.0, (to.y - from.y) * 0.55);
                [from, from + half, to - half, to]
            }
        }))
    }

    /// Whether the subtasks stand in a column, as [`tree`] has it.
    fn has_column(&self, id: TaskId) -> bool {
        let below = |id: &TaskId| self.scene.tasks[id].children.iter().filter(|id| self.rects.contains_key(id));
        below(&id).count() > ROW_OF_LEAVES && below(&id).all(|child| below(child).next().is_none())
    }

    /// The dark behind everything, with a web that hangs in it.
    fn draw_night(&self, canvas: &mut Canvas, camera: Camera, bounds: Option<Rect>) {
        let view = self.scene.view;
        let wide = view.size().max_elem();
        let middle = self.rects.get(&self.scene.root).map_or(view.center(), Rect::center);
        canvas.sprite(NEBULAE[0], middle, Vec2::splat(wide * 0.62), 0.4, light(Color32::from_rgb(74, 58, 168), 0.34));
        canvas.sprite(NEBULAE[1], view.right_bottom(), Vec2::splat(wide * 0.5), 1.9, light(Color32::from_rgb(20, 104, 128), 0.32));
        canvas.glow(middle, wide * 0.5, light(Color32::from_rgb(58, 60, 150), 0.5));
        for i in 0..150_u32 {
            // Dust far behind moves less than the web.
            let drift = camera.target.to_vec2() * camera.zoom * (0.05 + 0.1 * chance(i + 900));
            let x = (chance(i * 3 + 1) * view.width() - drift.x).rem_euclid(view.width());
            let y = (chance(i * 3 + 2) * view.height() - drift.y).rem_euclid(view.height());
            let size = 1.2 + 1.8 * chance(i * 3 + 3).powi(3);
            canvas.glow(view.min + Vec2::new(x, y), size, light(SILK, 0.2 + 0.5 * chance(i + 500)));
        }
        match self.scene.mode {
            Mode::Web => {
                let reach = bounds.map_or(RING, |bounds| bounds.height() * 0.5);
                let ring = RING * 0.5 * self.zoom;
                let rings = ((reach / (RING * 0.5)).ceil() as u16 + 3).min(14);
                let shape = Cobweb { middle, ring, stretch: self.scene.stretch, rings, spokes: 22, from: 0.0, wide: TAU };
                shape.draw(canvas, view, 0.13);
            }
            // The web of a tree hangs in the corner.
            Mode::Tree => {
                let ring = view.size().min_elem() * 0.075;
                let shape = Cobweb {
                    middle: view.right_top(),
                    ring,
                    stretch: 1.0,
                    rings: 7,
                    spokes: 7,
                    from: FRAC_PI_2,
                    wide: FRAC_PI_2,
                };
                shape.draw(canvas, view, 0.2);
            }
        }
    }

    /// The silk between neighbours. It shines where both are done.
    fn draw_silk(&self, canvas: &mut Canvas) {
        if self.scene.mode != Mode::Web {
            return;
        }
        for (parent, rect) in self.rects {
            let below: Vec<_> =
                self.scene.tasks[parent].children.iter().filter(|id| self.rects.contains_key(id)).collect();
            let is_round = *parent == self.scene.root && below.len() > 2;
            let pairs = below.windows(2).map(|pair| (pair[0], pair[1]));
            let last = is_round.then(|| (below[below.len() - 1], below[0]));
            for (a, b) in pairs.chain(last) {
                let (Some(left), Some(right)) = (self.thread(*a), self.thread(*b)) else { continue };
                let is_done = [a, b].iter().all(|id| self.scene.cards[id].status == Status::Closed);
                let (tint, strength) = if is_done { (DONE, 0.42) } else { (SILK, 0.22) };
                let strength = strength * self.clear[a].min(self.clear[b]);
                for part in [0.5, 0.72, 0.96] {
                    let (from, to) = (left.at(part), right.at(part));
                    let middle = from + (to - from) * 0.5;
                    // It sags towards the middle of the web.
                    let pull = middle + (rect.center() - middle) * 0.24;
                    let line: Vec<_> = (0..=10_u16)
                        .map(|step| {
                            let way = f32::from(step) / 10.0;
                            let at = from.lerp(pull, way).lerp(pull.lerp(to, way), way);
                            (at, 1.0, light(tint, strength))
                        })
                        .collect();
                    canvas.beam(&line);
                    canvas.glow(from, 3.2, light(tint, strength * 1.8));
                }
            }
        }
    }

    fn is_lit(&self, id: TaskId) -> bool {
        let mut at = self.focus;
        while let Some(task) = at {
            if task == id {
                return true;
            }
            at = self.scene.tasks[&task].parent;
        }
        false
    }

    fn draw_threads(&self, canvas: &mut Canvas, seen: &HashMap<TaskId, (Status, f64)>) {
        for id in self.rects.keys() {
            let Some(thread) = self.thread(*id) else { continue };
            let card = &self.scene.cards[id];
            let is_lit = self.is_lit(*id);
            let is_busy = !card.spiders.is_empty();
            let clear = self.clear[id];
            let strength = clear * if is_lit { 1.0 } else if is_busy || card.status.is_terminal() { 0.75 } else { 0.42 };
            let width = if is_lit { 3.0 } else { 2.0 } * self.zoom.clamp(0.6, 1.3);
            let tint = if is_lit && !is_busy && !card.status.is_terminal() { INK } else { card.tint };
            let line: Vec<_> = (0..=22_u16)
                .map(|step| {
                    let way = f32::from(step) / 22.0;
                    (thread.at(way), width, light(SILK.lerp_to_gamma(tint, 0.35 + 0.65 * way), strength))
                })
                .collect();
            canvas.beam(&line);
            if !self.moves {
                continue;
            }
            let size = self.zoom.clamp(0.6, 1.4);
            // Work goes down.
            if is_busy {
                for i in 0..3_u16 {
                    let way = ((self.time * 0.42) as f32 + f32::from(i) / 3.0 + chance(*id)).fract();
                    let fade = (PI * way).sin().max(0.0).sqrt() * clear;
                    canvas.glow(thread.at(way), 9.0 * size, light(card.tint, fade * 0.9));
                    canvas.glow(thread.at(way), 3.6 * size, light(Color32::WHITE, fade * 0.8));
                }
            }
            // The result goes back up.
            let since = seen.get(id).map_or(f64::INFINITY, |(_, since)| self.time - since);
            if card.status == Status::Closed && since < COMET {
                let head = 1.0 - ease((since / COMET) as f32);
                let tail: Vec<_> = (0..=14_u16)
                    .map(|i| {
                        let part = f32::from(i) / 14.0;
                        let way = (head + 0.34 * (1.0 - part)).min(1.0);
                        (thread.at(way), (1.0 + 5.0 * part) * size, light(DONE, part * part))
                    })
                    .collect();
                canvas.beam(&tail);
                canvas.glow(thread.at(head), 30.0 * size, light(DONE, 0.9));
                canvas.glow(thread.at(head), 10.0 * size, light(Color32::WHITE, 1.0));
            }
        }
    }

    /// The light around tasks at which something happens.
    fn draw_glows(&self, canvas: &mut Canvas, seen: &HashMap<TaskId, (Status, f64)>) {
        for (id, rect) in self.rects {
            let card = &self.scene.cards[id];
            let clear = self.clear[id];
            let asks = card.status == Status::AwaitingApproval || card.spiders.iter().any(|spider| spider.asks);
            let beat = if self.moves { 0.5 + 0.5 * (self.time * 2.6).sin() as f32 } else { 0.5 };
            let strength = if asks {
                0.55 + 0.25 * beat
            } else if !card.spiders.is_empty() {
                0.42 + 0.14 * beat
            } else if card.status == Status::Failed {
                0.4
            } else if card.status == Status::Closed {
                0.2
            } else {
                0.0
            };
            let half = Vec2::new(rect.width() * 0.86, rect.height() * 1.45);
            canvas.sprite(GLOW, rect.center(), half, 0.0, light(card.tint, strength * clear));
            if *id == self.scene.root && matches!(card.status, Status::AwaitingApproval | Status::Closed) {
                let half = Vec2::new(rect.width() * 1.25, rect.width() * 0.8);
                canvas.sprite(RAYS, rect.center(), half, 0.0, light(card.tint, 0.85 * clear));
            }
            if !self.moves {
                continue;
            }
            let since = seen.get(id).map_or(f64::INFINITY, |(_, since)| self.time - since);
            if card.status.is_terminal() || card.status == Status::AwaitingApproval {
                self.draw_flash(canvas, *id, *rect, card.tint, since / FLASH);
            }
            // A parent flashes as the result of a subtask arrives.
            for child in &self.scene.tasks[id].children {
                if let Some((Status::Closed, since)) = seen.get(child) {
                    let part = (self.time - since - COMET + 0.1) / (FLASH * 0.7);
                    self.draw_flash(canvas, *child, *rect, DONE, part);
                }
            }
        }
    }

    /// A ring and sparks that fly out of a task. `part` goes from 0 to 1.
    fn draw_flash(&self, canvas: &mut Canvas, seed: TaskId, rect: Rect, tint: Color32, part: f64) {
        if !(0.0..1.0).contains(&part) {
            return;
        }
        let part = part as f32;
        let out = 1.0 - (1.0 - part).powi(3);
        let fade = (1.0 - part).powi(2);
        let half = rect.size() * 0.5 + Vec2::splat(rect.height() * (0.15 + 1.1 * out));
        let ring: Vec<_> = (0..=56_u16)
            .map(|step| {
                let way = Vec2::angled(TAU * f32::from(step) / 56.0);
                (rect.center() + way * half, 1.0 + 3.0 * fade, light(tint, fade))
            })
            .collect();
        canvas.beam(&ring);
        canvas.glow(rect.center(), rect.width() * 0.9, light(tint, fade * 0.8));
        for i in 0..18_u32 {
            let turn = TAU * (i as f32 + chance(seed * 31 + i)) / 18.0;
            let far = 0.5 + (0.3 + 0.7 * chance(seed * 17 + i)) * out;
            let at = rect.center() + Vec2::new(turn.cos() * rect.width() * far, turn.sin() * rect.height() * 1.6 * far);
            canvas.glow(at, 6.0 * self.zoom.max(0.6), light(tint.lerp_to_gamma(Color32::WHITE, 0.5), fade));
        }
    }

    /// Plain threads for as long as the texture of the lights is not there.
    fn draw_lines(&self, painter: &Painter) {
        for id in self.rects.keys() {
            if let Some(Thread(points)) = self.thread(*id) {
                let stroke = Stroke::new(1.0, self.scene.cards[id].tint.gamma_multiply(0.6));
                let curve = egui::epaint::CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke);
                painter.add(curve);
            }
        }
    }

    fn draw_card(&self, ui: &Ui, painter: &Painter, id: TaskId, rect: Rect, resp: &Response) {
        let card = &self.scene.cards[&id];
        let zoom = self.zoom;
        let mut painter = painter.clone();
        painter.set_opacity(self.clear[&id]);
        let radius = CornerRadius::same((11.0 * zoom).round().clamp(2.0, 20.0) as u8);
        let is_quiet = card.spiders.is_empty() && card.tint == WAITING;
        let fill = if resp.hovered() { PLATE_LIT } else { PLATE };
        let edge = card.tint.gamma_multiply(if is_quiet { 0.45 } else { 0.85 });
        painter.rect(rect, radius, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
        if !is_quiet {
            painter.rect_filled(rect.shrink(1.0), radius, card.tint.gamma_multiply(0.07));
        }
        if self.scene.selected == Some(id) || resp.has_focus() {
            let ring = CornerRadius::same((14.0 * zoom).round().clamp(3.0, 24.0) as u8);
            painter.rect_stroke(rect.expand(3.5), ring, Stroke::new(1.5, INK), StrokeKind::Inside);
        }
        let ink = if card.status == Status::Closed || card.is_paused { SOFT_INK } else { INK };
        if zoom < READABLE {
            // A title needs room for a few letters.
            let has_title = rect.width() > 84.0;
            let icon = if has_title { Pos2::new(rect.left() + 13.0, rect.center().y) } else { rect.center() };
            if rect.height() > 9.0 {
                paint_icon(ui, card.icon, icon, 13.0, card.tint.gamma_multiply(self.clear[&id]));
            }
            if has_title {
                let font = ui_font(Weight::Medium, (13.5 * zoom).max(SMALLEST));
                let mut job = egui::text::LayoutJob::simple(card.title.clone(), font, ink, rect.width() - 31.0);
                job.wrap.max_rows = if rect.height() > 32.0 { 2 } else { 1 };
                let title = elided_galley(&painter, job);
                let at = Pos2::new(rect.left() + 24.0, rect.center().y - title.size().y * 0.5);
                painter.galley(at, title, ink);
            }
            self.draw_done(ui, &painter, id, rect);
            return;
        }
        // Whole half points, so that a zoom does not fill the font atlas with sizes.
        let size = |points: f32| (points * zoom * 2.0).round() * 0.5;
        let pad = 13.0 * zoom;
        let font = ui_font(Weight::Medium, size(13.5));
        let mut job = egui::text::LayoutJob::simple(card.title.clone(), font, ink, rect.width() - 2.0 * pad);
        job.wrap.max_rows = 2;
        painter.galley(rect.min + Vec2::new(pad, 10.0 * zoom), elided_galley(&painter, job), ink);

        let y = rect.bottom() - 17.0 * zoom;
        let mark = Pos2::new(rect.left() + pad + 6.0 * zoom, y);
        paint_icon(ui, card.icon, mark, 13.0 * zoom, card.tint.gamma_multiply(self.clear[&id]));
        let left = mark.x + 12.0 * zoom;
        let mut right = rect.right() - pad;
        let hidden = if card.hidden > 0 { format!("+{}", card.hidden) } else { String::new() };
        for text in [&hidden, &card.time] {
            if !text.is_empty() {
                let galley = painter.layout_no_wrap(text.clone(), ui_mono(size(10.5)), SOFT_INK);
                right -= galley.size().x;
                painter.galley(Pos2::new(right, y - galley.size().y * 0.5), galley, SOFT_INK);
                right -= 8.0 * zoom;
            }
        }
        let font = ui_font(Weight::Regular, size(12.0));
        let tint = if is_quiet { SOFT_INK } else { card.tint };
        paint_truncated_text(&painter, left, y, right - left, &card.text, font, tint);
        self.draw_done(ui, &painter, id, rect);
    }

    /// The share of the subtasks that are done, along the lower edge.
    fn draw_done(&self, ui: &Ui, painter: &Painter, id: TaskId, rect: Rect) {
        let Some(done) = self.scene.cards[&id].done else { return };
        let pad = 11.0 * self.zoom;
        let y = rect.bottom() - 4.0..=rect.bottom() - 2.0;
        let track = Rect::from_x_y_ranges(rect.left() + pad..=rect.right() - pad, y);
        painter.rect_filled(track, 1.0, INK.gamma_multiply(0.12));
        let done = flow::toward(ui.scope_id().with(("done", id)), done, 0.002);
        painter.rect_filled(track.with_max_x(egui::lerp(track.x_range(), done)), 1.0, DONE);
    }

    /// A spider on its way down the thread, and then around the task.
    fn draw_spider(
        &self,
        painter: &Painter,
        lights: Option<&mut Canvas>,
        id: TaskId,
        rect: Rect,
        spider: &Spider,
        age: f32,
    ) {
        let size = 1.25 * self.zoom.clamp(0.8, 1.3);
        let tint = if spider.asks { ASKS } else { tint_of(spider.role) };
        let edge = rect.expand(2.0 * size);
        let mut painter = painter.clone();
        painter.set_opacity(self.clear[&id].max(0.5));
        let way_in = self.thread(id).unwrap_or_else(|| {
            // The first one lets itself down from above.
            let to = rect.center();
            let from = Pos2::new(to.x, self.scene.view.top() - 10.0);
            Thread([from, from.lerp(to, 0.33), from.lerp(to, 0.67), to])
        });
        // Where the thread meets the task.
        let steps = 40_u16;
        let entry = (0..=steps).map(|step| f32::from(step) / f32::from(steps));
        let entry = entry.into_iter().find(|way| edge.contains(way_in.at(*way))).unwrap_or(1.0);
        let door = way_in.at(entry);
        let long = way_in.0[0].distance(door);
        let trip = (long / 260.0).clamp(0.5, 2.0);
        let walk = age.max(0.0) - trip - 0.35 * spider.seat as f32;
        let (at, heading, gait) = if spider.asks {
            let at = Pos2::new(edge.right() - 26.0 * size, edge.top());
            (at, -FRAC_PI_2, (self.time * 7.0) as f32)
        } else if !self.moves {
            let at = Pos2::new(edge.right() - (22.0 + 26.0 * spider.seat as f32) * size, edge.top());
            (at, PI, 0.0)
        } else if walk < 0.0 {
            let part = ease((1.0 + walk / trip).clamp(0.0, 1.0)) * entry;
            let at = way_in.at(part);
            let ahead = way_in.at((part + 0.02).min(1.0)) - way_in.at((part - 0.02).max(0.0));
            if self.scene.tasks[&id].parent.is_none() {
                painter.line_segment([way_in.at(0.0), at], Stroke::new(1.0, SILK.gamma_multiply(0.7)));
            }
            (at, ahead.angle(), part * long * 0.22)
        } else {
            // It hurries and dawdles, and reviewers go the other way round.
            let walk = walk + 0.45 * (walk * 0.9).sin();
            let turn = if matches!(spider.role, Role::Reviewer | Role::Synthesizer) { -1.0 } else { 1.0 };
            let pace = 30.0 * self.zoom.max(0.5);
            let start = where_on(edge, door) + spider.seat as f32 * 31.0 * size;
            let (at, heading) = around(edge, start + turn * walk * pace);
            (at, if turn < 0.0 { heading + PI } else { heading }, walk * 9.0)
        };
        if let Some(lights) = lights {
            lights.glow(at, 24.0 * size, light(tint, 0.5));
        }
        paint_spider(&painter, at, heading, size, gait, tint);
    }
}

/// Decoration: a web of straight spokes and sagging rings.
struct Cobweb {
    middle: Pos2,
    ring: f32,
    stretch: f32,
    rings: u16,
    spokes: u16,
    from: f32,
    wide: f32,
}

impl Cobweb {
    fn at(&self, spoke: u16, ring: f32) -> Pos2 {
        let turn = self.from + self.wide * f32::from(spoke) / f32::from(self.spokes);
        self.middle + Vec2::new(turn.cos() * self.stretch, turn.sin()) * (ring * self.ring)
    }

    fn draw(&self, canvas: &mut Canvas, view: Rect, strength: f32) {
        let most = f32::from(self.rings);
        for spoke in 0..=self.spokes {
            let line = [(0.0, strength), (most * 0.6, strength * 0.8), (most, 0.0)];
            canvas.beam(&line.map(|(ring, strength)| (self.at(spoke, ring), 1.0, light(SILK, strength))));
        }
        for ring in 1..self.rings {
            // No web is even.
            let ring = f32::from(ring);
            let strength = strength * (1.0 - ring / most).sqrt();
            for spoke in 0..self.spokes {
                let uneven = |spoke: u16| {
                    let same = u32::from(spoke % if self.wide == TAU { self.spokes } else { u16::MAX });
                    ring + 0.3 * (chance(same * 7 + ring as u32 * 131) - 0.5)
                };
                let (from, to) = (self.at(spoke, uneven(spoke)), self.at(spoke + 1, uneven(spoke + 1)));
                if !view.expand(20.0).intersects(Rect::from_two_pos(from, to)) {
                    continue;
                }
                let middle = from + (to - from) * 0.5;
                let pull = middle + (self.middle - middle) * 0.09;
                let line: Vec<_> = (0..=5_u16)
                    .map(|step| {
                        let way = f32::from(step) / 5.0;
                        (from.lerp(pull, way).lerp(pull.lerp(to, way), way), 0.9, light(SILK, strength))
                    })
                    .collect();
                canvas.beam(&line);
            }
        }
    }
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The point after `way` points along the edge of `rect` from its left top corner, clockwise, and
/// the direction there.
fn around(rect: Rect, way: f32) -> (Pos2, f32) {
    let (wide, tall) = (rect.width(), rect.height());
    let mut way = way.rem_euclid(2.0 * (wide + tall));
    for (from, along, long) in [
        (rect.left_top(), Vec2::RIGHT, wide),
        (rect.right_top(), Vec2::DOWN, tall),
        (rect.right_bottom(), Vec2::LEFT, wide),
        (rect.left_bottom(), Vec2::UP, tall),
    ] {
        if way <= long {
            return (from + along * way, along.angle());
        }
        way -= long;
    }
    (rect.left_top(), 0.0)
}

/// How far along the edge of `rect` the point nearest to `at` is.
fn where_on(rect: Rect, at: Pos2) -> f32 {
    let x = (at.x - rect.left()).clamp(0.0, rect.width());
    let y = (at.y - rect.top()).clamp(0.0, rect.height());
    let (wide, tall) = (rect.width(), rect.height());
    let sides = [
        (y, x),
        (wide - x, wide + y),
        (tall - y, wide + tall + (wide - x)),
        (x, 2.0 * wide + tall + (tall - y)),
    ];
    sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |(_, way)| way)
}

/// A spider that looks towards `heading`. Its legs move with `gait`.
pub fn paint_spider(painter: &Painter, at: Pos2, heading: f32, size: f32, gait: f32, tint: Color32) {
    let ahead = Vec2::angled(heading);
    let leg = Stroke::new((1.25 * size).max(0.8), tint);
    for side in [-1.0_f32, 1.0] {
        // How far each leg points away from the head, and how its lower half bends.
        let legs = [(0.72_f32, -0.42_f32), (1.24, -0.12), (1.86, 0.22), (2.38, 0.46)];
        for (i, (spread, bend)) in legs.into_iter().enumerate() {
            // Neighbouring legs, and those across from each other, take turns.
            let turn = if (i % 2 == 0) == (side > 0.0) { 0.0 } else { PI };
            let swing = (gait + turn).sin();
            let hip = at + ahead * size * (2.6 - 1.5 * i as f32);
            let knee = hip + Vec2::angled(heading + side * (spread + 0.10 * swing)) * 7.0 * size;
            let foot = knee + Vec2::angled(heading + side * (spread + 0.22 * swing + bend)) * 7.5 * size;
            painter.add(Shape::line(vec![hip, knee, foot], leg));
        }
    }
    let body = Color32::from_rgb(16, 16, 27);
    let line = Stroke::new((1.4 * size).max(0.9), tint);
    painter.circle(at - ahead * 5.0 * size, 5.4 * size, body, line);
    painter.circle(at + ahead * 2.0 * size, 3.4 * size, body, line);
    painter.circle_filled(at - ahead * 5.0 * size, 2.1 * size, tint);
    for side in [-1.0, 1.0] {
        let eye = at + ahead * 3.6 * size + ahead.rot90() * side * 1.3 * size;
        painter.circle_filled(eye, 0.8 * size, Color32::WHITE);
    }
}

/// The backdrop of the form: a web in the corner of the night, and a spider that waits on its
/// thread. It climbs up as `ready` goes to 1.
pub fn paint_empty(ui: &Ui, view: Rect, texture: Option<TextureId>, spider: Pos2, ready: f32) {
    let painter = ui.painter();
    painter.rect_filled(view, crate::ui::CARD_RADIUS, NIGHT);
    let time = if motion::is_on() { ui.input(|i| i.time) } else { 0.0 };
    let sway = Vec2::new((time * 0.9).sin() as f32 * 7.0, (time * 1.7).sin() as f32 * 3.0 - 26.0 * ready);
    let at = spider + sway;
    let tint = SILK.lerp_to_gamma(DONE, ready);
    if let Some(texture) = texture {
        let mut canvas = Canvas::new(texture);
        let wide = view.size().max_elem();
        canvas.sprite(NEBULAE[0], view.center_top(), Vec2::splat(wide * 0.6), 0.7, light(Color32::from_rgb(84, 62, 190), 0.42));
        canvas.sprite(NEBULAE[1], view.left_bottom(), Vec2::splat(wide * 0.5), 1.2, light(Color32::from_rgb(20, 110, 134), 0.36));
        for i in 0..130_u32 {
            let place = Vec2::new(chance(i * 3 + 1) * view.width(), chance(i * 3 + 2) * view.height());
            let size = 1.2 + 1.8 * chance(i * 3 + 3).powi(3);
            canvas.glow(view.min + place, size, light(SILK, 0.2 + 0.5 * chance(i + 500)));
        }
        let ring = view.size().min_elem() * 0.085;
        for (middle, from) in [(view.right_top(), FRAC_PI_2), (view.left_top(), 0.0)] {
            let shape = Cobweb { middle, ring, stretch: 1.0, rings: 8, spokes: 7, from, wide: FRAC_PI_2 };
            shape.draw(&mut canvas, view, 0.3);
        }
        canvas.glow(at, 90.0, light(tint, 0.35));
        painter.add(Shape::mesh(canvas.mesh));
    }
    painter.line_segment([Pos2::new(spider.x, view.top()), at], Stroke::new(1.0, SILK.gamma_multiply(0.6)));
    paint_spider(painter, at, FRAC_PI_2 + (time * 0.7).sin() as f32 * 0.12, 1.9, (time * 1.3) as f32, tint);
    if motion::is_on() {
        let pause = if ui.input(|i| i.focused) { 33 } else { 100 };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(pause));
    }
}

pub fn plate(painter: &Painter, rect: Rect, border: Color32) {
    painter.rect(rect, CornerRadius::same(12), PLATE.to_opaque(), Stroke::new(1.0, border), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spydr::{Draft, Place, Spydr};
    use egui::{pos2, vec2};

    fn run() -> (Spydr, TaskId, Vec<TaskId>) {
        let mut spydr = Spydr::default();
        let place = Place { workspace: "ws".into(), cwd: "/repo".into() };
        let root = spydr.submit(&Draft { title: "t".into(), ..Default::default() }, place);
        let first = spydr.grow(root, &["a", "b", "c", "d"]);
        let second = spydr.grow(first[1], &["e", "f", "g"]);
        spydr.grow(second[0], &["h", "i"]);
        spydr.grow(first[3], &["j", "k", "l", "m"]);
        (spydr, root, first)
    }

    #[test]
    fn tasks_never_overlap_and_folding_hides_what_is_below() {
        let (spydr, root, first) = run();
        for mode in [Mode::Web, Mode::Tree] {
            let places = layout(spydr.tasks(), root, &HashSet::new(), mode, 1.6);
            assert_eq!(places.len(), spydr.tasks().len());
            let rects: Vec<_> = places.values().map(|at| Rect::from_center_size(*at, NODE)).collect();
            for (at, rect) in rects.iter().enumerate() {
                assert!(rects[at + 1..].iter().all(|other| !rect.intersects(other.shrink(0.1))), "{mode:?} {rects:?}");
                let room = rect.expand(if mode == Mode::Tree { COLUMN_GAP - 0.1 } else { 0.0 });
                assert!(rects[at + 1..].iter().all(|other| !room.intersects(other.shrink(0.1))), "{mode:?} {rects:?}");
            }
            let folded = layout(spydr.tasks(), root, &HashSet::from([first[1], first[3]]), mode, 1.6);
            assert_eq!(folded.keys().copied().collect::<Vec<_>>(), [vec![root], first.clone()].concat());
        }
    }

    #[test]
    fn the_first_ring_of_a_web_is_even_around_the_root() {
        let mut spydr = Spydr::default();
        let place = Place { workspace: "ws".into(), cwd: "/repo".into() };
        let root = spydr.submit(&Draft { title: "t".into(), ..Default::default() }, place);
        let below = spydr.grow(root, &["a", "b", "c", "d"]);
        let places = layout(spydr.tasks(), root, &HashSet::new(), Mode::Web, 1.6);
        assert_eq!(places[&root], Pos2::ZERO);
        let sum = below.iter().fold(Vec2::ZERO, |sum, id| sum + places[id].to_vec2());
        assert!(sum.length() < 0.1, "{places:?}");
    }

    #[test]
    fn everything_fits_and_zoom_keeps_the_point_under_the_pointer() {
        let free = Rect::from_min_size(pos2(40.0, 60.0), vec2(700.0, 500.0));
        let places = [Pos2::ZERO, pos2(2000.0, 300.0)];
        let mut camera = Camera::fitting(free, bounds_of(places.iter()));
        for at in places {
            assert!(free.expand(0.1).contains_rect(camera.node(free, at)));
        }
        let pointer = pos2(200.0, 150.0);
        let under = camera.target + (pointer - free.center()) / camera.zoom;
        camera.zoom_at(free, pointer, 1.7);
        assert!((camera.see(free, under) - pointer).length() < 0.1);
    }

    #[test]
    fn a_spider_stays_on_the_edge_and_starts_where_it_came_in() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 80.0));
        for i in 0..60 {
            let (at, _) = around(rect, i as f32 * 23.0 - 500.0);
            assert!(rect.expand(0.1).contains(at) && !rect.shrink(0.1).contains(at), "{at:?}");
            assert!((around(rect, where_on(rect, at)).0 - at).length() < 0.1, "{at:?}");
        }
    }
}
