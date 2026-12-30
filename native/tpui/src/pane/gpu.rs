//! Keeps triangles in GPU buffers between frames, and draws them where they are now.

use eframe::egui_wgpu::damage::{self, Notes, Part, Parts, Pixels, is_empty, overlap, pixels};
use eframe::egui_wgpu::{self, RenderState};
use eframe::wgpu;
use egui::epaint::{Mesh, Primitive, Vertex};
use egui::{ClippedPrimitive, Color32, PaintCallbackInfo, Pos2, Rect, TextureHandle, TextureId, Vec2};
#[cfg(feature = "bench")]
use egui::Shape;
use std::cell::RefCell;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// The smallest room for vertices or indices, as a power of two.
const LEAST: u32 = 6;
/// So many draws are not worth a copy.
const FEW: usize = 6;
/// So many indices more are drawn to save a draw.
const GAP: u32 = 192;

thread_local! {
    static GPU: RefCell<Option<Gpu>> = const { RefCell::new(None) };
}

struct Gpu {
    render: RenderState,
    /// Active allocator (full pools stay alive while referenced).
    chunk: Option<Arc<Chunk>>,
    /// The textures that kept triangles use.
    textures: Vec<(TextureId, wgpu::BindGroup)>,
}

/// Uses the GPU of the window, if it is drawn with wgpu.
pub fn use_gpu(render: Option<RenderState>) {
    GPU.set(render.map(|render| Gpu { render, chunk: None, textures: Vec::new() }));
}

/// The GPU of the window, for a thread that prepares something on it.
pub fn render_state() -> Option<RenderState> {
    GPU.with_borrow(|gpu| gpu.as_ref().map(|gpu| gpu.render.clone()))
}

/// What a shader needs to draw with a texture. `None` while the renderer does not have it.
pub fn texture_binding(id: TextureId) -> Option<wgpu::BindGroup> {
    GPU.with_borrow(|gpu| Some(gpu.as_ref()?.render.renderer.read().texture(&id)?.bind_group.clone()))
}

pub fn is_used() -> bool {
    GPU.with_borrow(Option::is_some)
}

/// Textures replaced since retained draws referenced them.
pub fn replaced_textures() -> Vec<TextureId> {
    GPU.with_borrow_mut(|gpu| {
        let Some(gpu) = gpu else {
            return Vec::new();
        };
        let renderer = gpu.render.renderer.read();
        let is_same = |(id, group): &(TextureId, wgpu::BindGroup)| {
            renderer.texture(id).is_some_and(|t| t.bind_group == *group)
        };
        if gpu.textures.iter().all(is_same) {
            return Vec::new();
        }
        let (kept, mut others): (Vec<_>, Vec<_>) = std::mem::take(&mut gpu.textures).into_iter().partition(is_same);
        gpu.textures = kept;
        // One that is gone was freed after the last triangles that use it, see [`hold`].
        others.retain(|(id, _)| renderer.texture(id).is_some());
        others.into_iter().map(|(id, _)| id).collect()
    })
}

/// Keeps egui from freeing a texture. That destroys it, even while a bind group still points to it, and
/// drawing with it then ends the program. `None` when it is gone already.
pub fn hold(ctx: &egui::Context, id: TextureId) -> Option<TextureHandle> {
    let textures = ctx.tex_manager();
    {
        let mut textures = textures.write();
        textures.meta(id)?;
        textures.retain(id);
    }
    Some(TextureHandle::new(textures, id))
}

struct Chunk {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Of the vertices, and of the indices.
    free: Mutex<[Room; 2]>,
}

/// Power-of-two range allocator.
struct Room {
    next: u32,
    end: u32,
    free: [Vec<u32>; 32],
}

impl Room {
    fn new(end: u32) -> Self {
        Self { next: 0, end, free: Default::default() }
    }

    const fn class(count: u32) -> u32 {
        let class = count.next_power_of_two().trailing_zeros();
        if class < LEAST { LEAST } else { class }
    }

    fn has(&self, class: u32) -> bool {
        !self.free[class as usize].is_empty() || self.next + (1 << class) <= self.end
    }

    fn take(&mut self, class: u32) -> u32 {
        self.free[class as usize].pop().unwrap_or_else(|| {
            self.next += 1 << class;
            self.next - (1 << class)
        })
    }
}

/// The parts of a [`Draw`], with their indices.
type Look = Vec<(Part, Range<u32>)>;

/// GPU-resident triangles freed on drop.
pub struct Baked {
    /// Pixels for each point.
    scale: f32,
    /// What each of `draws` looks like. Made when it is needed first, on the thread that draws.
    looks: OnceLock<Vec<Look>>,
    chunk: Arc<Chunk>,
    /// Vertex/index start offsets and range sizes.
    at: [(u32, u32); 2],
    draws: Vec<Draw>,
    /// The textures of `draws`, which must not be freed before.
    _textures: Vec<TextureHandle>,
    /// What was copied to the GPU, for [`fold`].
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Drop for Baked {
    fn drop(&mut self) {
        let mut free = self.chunk.free.lock().unwrap_or_else(PoisonError::into_inner);
        for (room, (at, class)) in free.iter_mut().zip(self.at) {
            room.free[class as usize].push(at);
        }
    }
}

impl Baked {
    fn looks(&self) -> &[Look] {
        self.looks.get_or_init(|| {
            let look = |draw: &Draw| {
                let mut parts = Vec::new();
                let indices = &self.indices[draw.indices.start as usize..draw.indices.end as usize];
                damage::parts(&self.vertices, indices, draw.texture, self.scale, |part, of| {
                    let [from, to] = [of.start, of.end].map(|i| draw.indices.start + i as u32);
                    parts.push((part, from..to));
                });
                parts
            };
            self.draws.iter().map(look).collect()
        })
    }
}

/// Single-texture triangles clipped to one rect.
struct Draw {
    clip: Pixels,
    /// The triangles are in here.
    area: Pixels,
    texture: TextureId,
    bind_group: wgpu::BindGroup,
    indices: Range<u32>,
}

/// Slice of [`Baked`] triangles with current offset.
#[derive(Clone)]
pub struct Group {
    baked: Arc<Baked>,
    draws: Range<usize>,
    /// Point offset from baked position.
    by: Vec2,
    clip: Rect,
}

impl Group {
    pub fn moved(&self, by: Vec2, clip: Rect) -> Self {
        Self { by: self.by + by, clip: self.clip.translate(by).intersect(clip), ..self.clone() }
    }

    pub fn uses(&self, texture: TextureId) -> bool {
        self.baked.draws[self.draws.clone()].iter().any(|draw| draw.texture == texture)
    }

    #[cfg(feature = "bench")]
    pub fn bindings_match(&self, render: &RenderState) -> bool {
        let renderer = render.renderer.read();
        self.baked.draws[self.draws.clone()].iter().all(|draw| {
            renderer.texture(&draw.texture).is_some_and(|texture| texture.bind_group == draw.bind_group)
        })
    }

    #[cfg(feature = "bench")]
    pub fn prepare_clip_ranges(&self) {
        self.baked.looks();
    }
}

/// Batches compatible triangles (tests omit `BindGroup`).
struct Batches<B = wgpu::BindGroup> {
    vertices: Vec<Vertex>,
    all: Vec<Batch<B>>,
}

struct Batch<B> {
    clip: Pixels,
    texture: TextureId,
    bind_group: B,
    indices: Vec<u32>,
    /// The triangles are in here, with what `clip` cuts off.
    bounds: Pixels,
    /// Where it draws.
    areas: Vec<Pixels>,
}

impl<B> Default for Batches<B> {
    fn default() -> Self {
        Self { vertices: Vec::new(), all: Vec::new() }
    }
}

impl<B: Clone + PartialEq> Batches<B> {
    /// Add triangles to a batch at or after `start`. They can go below earlier triangles only if disjoint.
    fn add(
        &mut self,
        start: usize,
        clip: Pixels,
        area: Pixels,
        (texture, bind_group): (TextureId, &B),
        indices: impl Iterator<Item = u32>,
    ) {
        let seen = overlap(area, clip);
        let mut found = None;
        for (i, batch) in self.all.iter().enumerate().skip(start).rev() {
            if batch.clip == clip && batch.bind_group == *bind_group {
                found = Some(i);
                break;
            }
            if batch.areas.iter().any(|other| !is_empty(overlap(*other, seen))) {
                break;
            }
        }
        let i = found.unwrap_or_else(|| {
            let (bind_group, indices, areas) = (bind_group.clone(), Vec::new(), Vec::new());
            self.all.push(Batch { clip, texture, bind_group, indices, bounds: area, areas });
            self.all.len() - 1
        });
        let batch = &mut self.all[i];
        batch.indices.extend(indices);
        batch.bounds = around(batch.bounds, area);
        batch.areas.push(seen);
    }
}

impl Batches {
    /// `None` when a texture is gone.
    fn upload(self, ctx: &egui::Context, gpu: &mut Gpu, scale: f32) -> Option<Arc<Baked>> {
        let mut textures: Vec<TextureHandle> = Vec::new();
        for batch in &self.all {
            if textures.iter().all(|held| held.id() != batch.texture) {
                textures.push(hold(ctx, batch.texture)?);
            }
        }
        let mut indices = Vec::with_capacity(self.all.iter().map(|batch| batch.indices.len()).sum());
        let mut draws = Vec::with_capacity(self.all.len());
        for Batch { clip, texture, bind_group, indices: own, bounds, .. } in self.all {
            let from = indices.len() as u32;
            indices.extend(own);
            draws.push(Draw { clip, area: bounds, texture, bind_group, indices: from..indices.len() as u32 });
        }
        let classes = [self.vertices.len(), indices.len()].map(|n| Room::class(n as u32));
        let has_room = |chunk: &&mut Arc<Chunk>| {
            let free = chunk.free.lock().unwrap_or_else(PoisonError::into_inner);
            free.iter().zip(classes).all(|(room, class)| room.has(class))
        };
        let chunk = match gpu.chunk.as_mut().filter(has_room) {
            Some(chunk) => Arc::clone(chunk),
            None => Arc::clone(gpu.chunk.insert(Arc::new(Chunk::new(&gpu.render.device, classes)))),
        };
        let at = {
            let mut free = chunk.free.lock().unwrap_or_else(PoisonError::into_inner);
            [(free[0].take(classes[0]), classes[0]), (free[1].take(classes[1]), classes[1])]
        };
        let queue = &gpu.render.queue;
        let start = u64::from(at[0].0) * size_of::<Vertex>() as u64;
        queue.write_buffer(&chunk.vertices, start, bytemuck::cast_slice(&self.vertices));
        queue.write_buffer(&chunk.indices, u64::from(at[1].0) * 4, bytemuck::cast_slice(&indices));
        let looks = OnceLock::new();
        Some(Arc::new(Baked { scale, looks, chunk, at, draws, _textures: textures, vertices: self.vertices, indices }))
    }
}

/// Puts what `groups` draw within `clip` into one group, which takes fewer draws. `None` when they
/// take few already.
pub fn fold(ctx: &egui::Context, groups: &[Group], clip: Rect, scale: f32) -> Option<Group> {
    // A single upload has already batched its draws against this clip.
    if let [group] = groups && group.by == Vec2::ZERO && group.clip == clip {
        return None;
    }
    let count: usize = groups.iter().map(|group| group.draws.len()).sum();
    if count <= FEW {
        return None;
    }
    GPU.with_borrow_mut(|gpu| {
        let gpu = gpu.as_mut()?;
        let page = pixels(clip, scale);
        let mut batches = Batches::default();
        // Start offset for shifted part's vertices.
        let mut copied: Vec<(*const Baked, Vec2, u32)> = Vec::new();
        for group in groups {
            let baked = &group.baked;
            let by = (group.by * scale).round();
            let [dx, dy] = [by.x as i32, by.y as i32];
            let shift = |r: Pixels| [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy];
            let outer = overlap(pixels(group.clip, scale), page);
            for draw in &baked.draws[group.draws.clone()] {
                let (cut, area) = (overlap(shift(draw.clip), outer), shift(draw.area));
                if is_empty(overlap(area, cut)) {
                    continue;
                }
                let key = (Arc::as_ptr(baked), group.by);
                let first = match copied.iter().rev().find(|(baked, by, _)| (*baked, *by) == key) {
                    Some((.., first)) => *first,
                    None => {
                        let first = batches.vertices.len() as u32;
                        let moved = |v: &Vertex| Vertex { pos: v.pos + group.by, ..*v };
                        batches.vertices.extend(baked.vertices.iter().map(moved));
                        copied.push((key.0, key.1, first));
                        first
                    }
                };
                let cut = widest_cut(area, cut, page);
                let indices = &baked.indices[draw.indices.start as usize..draw.indices.end as usize];
                batches.add(0, cut, area, (draw.texture, &draw.bind_group), indices.iter().map(|i| i + first));
            }
        }
        let baked = batches.upload(ctx, gpu, scale)?;
        let draws = 0..baked.draws.len();
        Some(Group { baked, draws, by: Vec2::ZERO, clip })
    })
}

/// How much of a part that covers `area` and was painted within `wide` can be kept, and how far down
/// its triangles have to be stored. The GPU cuts them off at the window, which is `height` high,
/// before it moves them.
pub fn fit(area: Rect, [clip, wide]: [Rect; 2], height: f32, scale: f32) -> (Rect, f32) {
    let mut wide = wide;
    if area.intersect(wide).height() > height {
        let margin = ((height - clip.height()) * 0.5).max(0.0);
        wide = wide.intersect(clip.expand2(Vec2::new(0.0, margin)));
    }
    let kept = area.intersect(wide);
    if !kept.is_positive() || kept.top() >= 0.0 && kept.bottom() <= height {
        return (wide, 0.0);
    }
    (wide, ((height * 0.5 - kept.center().y) * scale).round() / scale)
}

/// Copies the triangles of `runs` to the GPU, `down` from where they are, to be cut off at `clip`.
/// `None` when a texture is not there yet, or gone.
pub fn upload(
    ctx: &egui::Context,
    runs: &[Vec<ClippedPrimitive>],
    clip: Rect,
    down: f32,
    scale: f32,
) -> Option<Vec<Option<Group>>> {
    let meshes = || runs.iter().map(|run| {
        run.iter().filter_map(|job| match &job.primitive {
            Primitive::Mesh(mesh) => Some((job.clip_rect, mesh)),
            _ => None,
        })
    });
    upload_meshes(ctx, meshes, runs.len(), clip, down, scale)
}

#[cfg(feature = "bench")]
pub(super) fn upload_picture(ctx: &egui::Context, picture: &[(Rect, Shape)], clip: Rect, scale: f32) -> Option<Group> {
    if !picture.iter().all(|(_, shape)| matches!(shape, Shape::Mesh(_))) {
        return None;
    }
    let meshes = || std::iter::once(
        picture.iter().filter_map(|(rect, shape)| match shape {
            Shape::Mesh(mesh) => Some((*rect, mesh.as_ref())),
            _ => None,
        }),
    );
    upload_meshes(ctx, meshes, 1, clip, 0.0, scale)?.pop()?
}

fn upload_meshes<'a, Run, Meshes>(
    ctx: &egui::Context,
    runs: impl Fn() -> Run,
    run_count: usize,
    clip: Rect,
    down: f32,
    scale: f32,
) -> Option<Vec<Option<Group>>>
where
    Run: Iterator<Item = Meshes>,
    Meshes: Iterator<Item = (Rect, &'a Mesh)>,
{
    GPU.with_borrow_mut(|gpu| {
        let gpu = gpu.as_mut()?;
        let count = runs().flatten().filter(|(_, mesh)| !mesh.is_empty())
            .fold([0, 0], |[v, i], (_, mesh)| [v + mesh.vertices.len(), i + mesh.indices.len()]);
        if count[1] == 0 {
            return Some(vec![None; run_count]);
        }
        let mut batches = Batches { vertices: Vec::with_capacity(count[0]), all: Vec::new() };
        let mut ranges = Vec::with_capacity(run_count);
        let down = Vec2::new(0.0, down);
        let page = pixels(clip.translate(down), scale);
        let renderer = gpu.render.renderer.read();
        for run in runs() {
            let start = batches.all.len();
            for (clip, mesh) in run {
                if mesh.is_empty() {
                    continue;
                }
                let bind_group = match gpu.textures.iter().find(|(id, _)| *id == mesh.texture_id) {
                    Some((_, group)) => group,
                    None => {
                        gpu.textures.push((mesh.texture_id, renderer.texture(&mesh.texture_id)?.bind_group.clone()));
                        &gpu.textures[gpu.textures.len() - 1].1
                    }
                };
                let area = mesh.calc_bounds().translate(down) * scale;
                let area = [area.min.x.floor(), area.min.y.floor(), area.max.x.ceil(), area.max.y.ceil()];
                let (area, cut) = (area.map(|v| v as i32), pixels(clip.translate(down), scale));
                let cut = widest_cut(area, cut, page);
                let first = batches.vertices.len() as u32;
                batches.vertices.extend(mesh.vertices.iter().map(|v| Vertex { pos: v.pos + down, ..*v }));
                let indices = mesh.indices.iter().map(|i| i + first);
                batches.add(start, cut, area, (mesh.texture_id, bind_group), indices);
            }
            ranges.push(start..batches.all.len());
        }
        drop(renderer);
        let baked = batches.upload(ctx, gpu, scale)?;
        let group = |draws: Range<usize>| {
            (!draws.is_empty()).then(|| Group { baked: Arc::clone(&baked), draws, by: -down, clip })
        };
        Some(ranges.into_iter().map(group).collect())
    })
}

impl Chunk {
    /// Has room for a large window, or for `classes` when that is more.
    fn new(device: &wgpu::Device, classes: [u32; 2]) -> Self {
        let [vertices, indices] = [1 << classes[0].max(17), 1 << classes[1].max(19)];
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let vertex = size_of::<egui::epaint::Vertex>() as u64;
        Self {
            vertices: buffer("kept vertices", u64::from(vertices) * vertex, wgpu::BufferUsages::VERTEX),
            indices: buffer("kept indices", u64::from(indices) * 4, wgpu::BufferUsages::INDEX),
            free: Mutex::new([Room::new(vertices), Room::new(indices)]),
        }
    }
}

/// The glyph atlas, which has the white pixel that triangles without a texture use. `None` when it is
/// not on the GPU yet, or without wgpu.
pub fn white() -> Option<wgpu::BindGroup> {
    const ATLAS: TextureId = TextureId::Managed(0);
    GPU.with_borrow_mut(|gpu| {
        let gpu = gpu.as_mut()?;
        if let Some((_, group)) = gpu.textures.iter().find(|(id, _)| *id == ATLAS) {
            return Some(group.clone());
        }
        let group = gpu.render.renderer.read().texture(&ATLAS)?.bind_group.clone();
        gpu.textures.push((ATLAS, group.clone()));
        Some(group)
    })
}

/// Triangles without a texture that look different in each frame.
pub struct Moved {
    pub mesh: Arc<Mesh>,
    /// The color of what is white in `mesh`.
    pub tint: Option<Color32>,
    pub by: Vec2,
    pub clip: Rect,
}

/// The buffers that [`Moved`] triangles of a frame are put together in, one for each callback that has
/// some. Later frames use them again.
#[derive(Default)]
struct Slots {
    frame: u64,
    used: usize,
    all: Vec<Slot>,
}

struct Slot {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// What to draw in each step, and where it is cut off.
    draws: Vec<Vec<(Range<u32>, Rect)>>,
}

impl Slots {
    /// Puts the triangles of `steps` together. Returns which slot has them.
    fn put(&mut self, steps: &[&[Moved]], frame: u64, device: &wgpu::Device, queue: &wgpu::Queue) -> usize {
        if self.frame != frame {
            (self.frame, self.used) = (frame, 0);
        }
        let Joined { vertices, indices, draws } = join(steps);
        let write = |old: Option<&wgpu::Buffer>, usage, content: &[u8]| {
            let size = content.len() as u64;
            let buffer = old.filter(|buffer| buffer.size() >= size).cloned().unwrap_or_else(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("moved"),
                    size: size.next_power_of_two(),
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });
            queue.write_buffer(&buffer, 0, content);
            buffer
        };
        let at = self.used;
        self.used += 1;
        let old = self.all.get(at);
        let slot = Slot {
            vertices: write(old.map(|s| &s.vertices), wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)),
            indices: write(old.map(|s| &s.indices), wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&indices)),
            draws,
        };
        if at < self.all.len() {
            self.all[at] = slot;
        } else {
            self.all.push(slot);
        }
        at
    }
}

struct Joined {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    draws: Vec<Vec<(Range<u32>, Rect)>>,
}

/// Puts the triangles of all steps into one mesh. In a step, those next to each other that are cut off
/// at the same rectangle take one draw.
fn join(steps: &[&[Moved]]) -> Joined {
    let sum = |of: fn(&Mesh) -> usize| steps.iter().copied().flatten().map(|moved| of(&moved.mesh)).sum();
    let mut vertices = Vec::with_capacity(sum(|mesh| mesh.vertices.len()));
    let mut indices = Vec::with_capacity(sum(|mesh| mesh.indices.len()));
    let mut add = |step: &&[Moved]| {
        let mut draws: Vec<(Range<u32>, Rect)> = Vec::new();
        for Moved { mesh, tint, by, clip } in *step {
            let (first, from) = (vertices.len() as u32, indices.len() as u32);
            let color = |color| tint.filter(|_| color == Color32::WHITE).unwrap_or(color);
            vertices.extend(mesh.vertices.iter().map(|v| Vertex { pos: v.pos + *by, color: color(v.color), ..*v }));
            indices.extend(mesh.indices.iter().map(|i| i + first));
            let to = indices.len() as u32;
            match draws.last_mut() {
                Some((range, same)) if same == clip => range.end = to,
                _ => draws.push((from..to, *clip)),
            }
        }
        draws
    };
    let draws = steps.iter().map(&mut add).collect();
    Joined { vertices, indices, draws }
}

pub enum Step {
    Kept(Arc<[Group]>),
    Moved(Vec<Moved>),
}

/// Draws one step over the other.
pub struct Paint {
    pub steps: Vec<Step>,
    /// How far what is kept is moved.
    pub by: Vec2,
    /// Where the callback was when it was made. Motion moves the callback.
    pub home: Pos2,
    /// From [`white`].
    pub white: Option<wgpu::BindGroup>,
    /// Which of [`Slots`] has what moves.
    pub slot: AtomicUsize,
    /// Changes with each frame.
    pub frame: u64,
}

impl Paint {
    fn moved(&self) -> Vec<&[Moved]> {
        let mut all = Vec::new();
        for step in &self.steps {
            if let Step::Moved(moved) = step {
                all.push(moved.as_slice());
            }
        }
        all
    }
}

impl egui_wgpu::CallbackTrait for Paint {
    fn note(&self, info: &PaintCallbackInfo, notes: &mut Notes<'_>) -> bool {
        let ([width, height], scale) = (info.screen_size_px, info.pixels_per_point);
        let page = overlap(pixels(info.clip_rect, scale), [0, 0, width as i32, height as i32]);
        let away = info.viewport.min - self.home;
        for step in &self.steps {
            match step {
                Step::Kept(groups) => {
                    let away = self.by + away;
                    // The list that was noted is not freed before, so another one has another address.
                    let list = Arc::as_ptr(groups).cast::<()>() as usize;
                    let key = damage::key((list, [away.x, away.y, scale].map(f32::to_bits), page));
                    notes.add_many(Part { key, area: page }, || Kept { groups: Arc::clone(groups), away, scale, page });
                }
                Step::Moved(all) => {
                    // Spinners that look the same share a mesh.
                    let mut last: Option<(&Arc<Mesh>, u64, Rect)> = None;
                    for Moved { mesh, tint, by, clip } in all {
                        let (look, bounds) = match last {
                            Some((same, look, bounds)) if Arc::ptr_eq(same, mesh) => (look, bounds),
                            _ => {
                                let bytes: [&[u8]; 2] =
                                    [bytemuck::cast_slice(&mesh.vertices), bytemuck::cast_slice(&mesh.indices)];
                                (damage::key(bytes), mesh.calc_bounds())
                            }
                        };
                        last = Some((mesh, look, bounds));
                        let by = *by + away;
                        let cut = overlap(pixels(clip.translate(away), scale), page);
                        let area = overlap(damage::cover(bounds.translate(by), scale), cut);
                        notes.add(Part { key: damage::key((look, tint, [by.x, by.y].map(f32::to_bits), area)), area });
                    }
                }
            }
        }
        true
    }

    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let moved = self.moved();
        if !moved.is_empty() {
            let slots = resources.entry::<Slots>().or_insert_with(Slots::default);
            self.slot.store(slots.put(&moved, self.frame, device, queue), Relaxed);
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let [width, height] = info.screen_size_px;
        let page = overlap(pixels(info.clip_rect, info.pixels_per_point), [0, 0, width as i32, height as i32]);
        let away = info.viewport.min - self.home;
        let slot = resources.get::<Slots>().and_then(|slots| slots.all.get(self.slot.load(Relaxed)));
        let mut moved = slot.iter().flat_map(|slot| &slot.draws);
        for step in &self.steps {
            match step {
                Step::Kept(groups) => {
                    #[cfg(feature = "bench")]
                    super::count_draws(groups);
                    draw_kept(groups, self.by + away, &info, page, pass);
                }
                Step::Moved(_) => {
                    if let (Some(white), Some(slot), Some(draws)) = (&self.white, slot, moved.next()) {
                        pass.set_bind_group(1, white, &[]);
                        slot.draw(draws, away, &info, page, pass);
                    }
                }
            }
        }
    }
}

fn draw_kept(groups: &[Group], away: Vec2, info: &PaintCallbackInfo, page: Pixels, pass: &mut wgpu::RenderPass<'static>) {
    let ([width, height], scale) = (info.screen_size_px, info.pixels_per_point);
    let (mut chunk, mut bound) = (None, None);
    let (mut viewport, mut scissor) = (None, None);
    for group in groups {
        let baked = &group.baked;
        for placed in group.placed(away, scale, page) {
            let Placed { draw, at, view, cut, .. } = placed;
            let (whole, draw_is_cut) = (draw.indices.clone(), placed.shown(draw.area) != placed.moved(draw.area));
            if chunk != Some(Arc::as_ptr(&baked.chunk)) {
                chunk = Some(Arc::as_ptr(&baked.chunk));
                pass.set_vertex_buffer(0, baked.chunk.vertices.slice(..));
                pass.set_index_buffer(baked.chunk.indices.slice(..), wgpu::IndexFormat::Uint32);
            }
            if viewport != Some(view) {
                viewport = Some(view);
                pass.set_viewport(view.x, view.y, width as f32, height as f32, 0.0, 1.0);
            }
            if bound != Some(&draw.bind_group) {
                bound = Some(&draw.bind_group);
                pass.set_bind_group(1, &draw.bind_group, &[]);
            }
            if scissor != Some(cut) {
                scissor = Some(cut);
                let [left, top, right, bottom] = cut.map(|v| v as u32);
                pass.set_scissor_rect(left, top, right - left, bottom - top);
            }
            let start = baked.at[1].0;
            let mut draw = |of: Range<u32>| pass.draw_indexed(start + of.start..start + of.end, baked.at[0].0 as i32, 0..1);
            // Where little of a large list is drawn, most of its triangles are not worth a look by the GPU.
            match baked.looks.get().filter(|_| draw_is_cut) {
                Some(looks) => {
                    let mut run: Option<Range<u32>> = None;
                    for (part, of) in &looks[group.draws.start + at] {
                        if is_empty(placed.shown(part.area)) {
                            continue;
                        }
                        match &mut run {
                            Some(run) if of.start - run.end <= GAP => run.end = of.end,
                            _ => run.replace(of.clone()).into_iter().for_each(&mut draw),
                        }
                    }
                    run.into_iter().for_each(draw);
                }
                None => draw(whole),
            }
        }
    }
}

/// What a step draws, see [`Paint::note`](egui_wgpu::CallbackTrait::note).
struct Kept {
    groups: Arc<[Group]>,
    away: Vec2,
    scale: f32,
    page: Pixels,
}

impl Parts for Kept {
    fn add_to(&self, parts: &mut Vec<Part>) {
        for group in &*self.groups {
            let looks = &group.baked.looks()[group.draws.clone()];
            for placed in group.placed(self.away, self.scale, self.page) {
                let view = [placed.view.x, placed.view.y].map(f32::to_bits);
                for (part, _) in &looks[placed.at] {
                    let area = placed.shown(part.area);
                    if !is_empty(area) {
                        parts.push(Part { key: damage::key((part.key, view, area)), area });
                    }
                }
            }
        }
    }
}

/// A draw in the place where it is now.
struct Placed<'a> {
    draw: &'a Draw,
    /// Which one of the group.
    at: usize,
    /// How far the triangles are moved, in pixels.
    view: Vec2,
    cut: Pixels,
    by: [i32; 2],
    /// Triangles that are between two pixels show in both.
    more: i32,
}

impl Placed<'_> {
    /// Where triangles are now that were in `area`.
    const fn moved(&self, area: Pixels) -> Pixels {
        let ([dx, dy], more) = (self.by, self.more);
        [area[0] + dx - more, area[1] + dy - more, area[2] + dx + more, area[3] + dy + more]
    }

    fn shown(&self, area: Pixels) -> Pixels {
        overlap(self.moved(area), self.cut)
    }
}

impl Group {
    /// The draws that show something within `page`.
    fn placed(&self, away: Vec2, scale: f32, page: Pixels) -> impl Iterator<Item = Placed<'_>> {
        let by = (self.by + away) * scale;
        let [dx, dy] = [by.x.round() as i32, by.y.round() as i32];
        // Whole-pixel scroll steps drift by up to 1/64 point, as `round_ui` rounds to that.
        let is_whole = (by.x - dx as f32).abs() < 0.1 && (by.y - dy as f32).abs() < 0.1;
        let view = if is_whole { Vec2::new(dx as f32, dy as f32) } else { by };
        let more = i32::from(!is_whole);
        let outer = overlap(pixels(self.clip.translate(away), scale), page);
        self.baked.draws[self.draws.clone()].iter().enumerate().filter_map(move |(at, draw)| {
            let [left, top, right, bottom] = draw.clip;
            let cut = overlap([left + dx, top + dy, right + dx, bottom + dy], outer);
            let placed = Placed { draw, at, view, cut, by: [dx, dy], more };
            (!is_empty(placed.shown(draw.area))).then_some(placed)
        })
    }
}

impl Slot {
    fn draw(
        &self,
        draws: &[(Range<u32>, Rect)],
        away: Vec2,
        info: &PaintCallbackInfo,
        page: Pixels,
        pass: &mut wgpu::RenderPass<'static>,
    ) {
        let ([width, height], scale) = (info.screen_size_px, info.pixels_per_point);
        pass.set_viewport(away.x * scale, away.y * scale, width as f32, height as f32, 0.0, 1.0);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for (range, clip) in draws {
            let cut = overlap(pixels(clip.translate(away), scale), page);
            if !is_empty(cut) {
                let [left, top, right, bottom] = cut.map(|v| v as u32);
                pass.set_scissor_rect(left, top, right - left, bottom - top);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
    }
}

/// Where to cut off triangles in `area` that belong in `cut`. When `cut` takes nothing from them, all
/// of `page` will do, so that they can be drawn with others.
fn widest_cut(area: Pixels, cut: Pixels, page: Pixels) -> Pixels {
    if overlap(area, cut) == area { page } else { cut }
}

fn around(a: Pixels, b: Pixels) -> Pixels {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

#[cfg(feature = "bench")]
pub fn draw_counts(groups: &[Group]) -> [u32; 3] {
    let (mut draws, mut textures, mut last) = (0, 0, None);
    for draw in groups.iter().flat_map(|group| &group.baked.draws[group.draws.clone()]) {
        draws += 1;
        if last != Some(draw.texture) {
            textures += 1;
            last = Some(draw.texture);
        }
    }
    [groups.len() as u32, draws, textures]
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Align2, FontId, pos2, vec2};

    fn span(top: f32, bottom: f32) -> Rect {
        Rect::from_min_max(pos2(0.0, top), pos2(100.0, bottom))
    }

    const SIZE: [u32; 2] = [480, 240];

    /// A GPU of this computer, or its software driver, with the renderer that windows have.
    fn gpu_of_test() -> Option<RenderState> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::PRIMARY;
        let instance = wgpu::Instance::new(descriptor);
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let adapter = runtime.block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let (device, queue) = runtime.block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let target_format = wgpu::TextureFormat::Rgba8Unorm;
        let renderer = egui_wgpu::Renderer::new(&device, target_format, egui_wgpu::RendererOptions::default());
        let renderer = Arc::new(egui::mutex::RwLock::new(renderer));
        Some(RenderState { adapter, available_adapters: Vec::new(), instance, device, queue, target_format, renderer })
    }

    fn target(render: &RenderState) -> wgpu::Texture {
        render.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: SIZE[0], height: SIZE[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: render.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    /// Draws all of `jobs`, or only `areas` of them over what `target` shows. Returns its pixels.
    fn draw(render: &RenderState, target: &wgpu::Texture, jobs: &[ClippedPrimitive], scale: f32, areas: Option<(&[Pixels], &[Pixels])>) -> Vec<u8> {
        const BACK: [f32; 4] = [0.1, 0.2, 0.3, 1.0];
        let RenderState { device, queue, .. } = render;
        let mut renderer = render.renderer.write();
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: SIZE, pixels_per_point: scale };
        let mut encoder = device.create_command_encoder(&Default::default());
        let extra = renderer.update_buffers(device, queue, &mut encoder, jobs, &screen);
        renderer.prepare_fill(device, queue, render.target_format, BACK);
        let view = target.create_view(&Default::default());
        let [r, g, b, a] = BACK.map(f64::from);
        let load = areas.map_or(wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }), |_| wgpu::LoadOp::Load);
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        match areas {
            Some((places, areas)) => renderer.render_again(&mut pass, jobs, &screen, places, areas),
            None => renderer.render(&mut pass, jobs, &screen),
        }
        drop(pass);
        let row = (SIZE[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let pixels = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * SIZE[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &pixels, layout },
            target.size(),
        );
        queue.submit(extra.into_iter().chain([encoder.finish()]));
        pixels.slice(..).map_async(wgpu::MapMode::Read, |done| done.expect("the picture"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU");
        let bytes = pixels.slice(..).get_mapped_range().expect("the picture");
        bytes.chunks_exact(row as usize).flat_map(|line| &line[..SIZE[0] as usize * 4]).copied().collect()
    }

    /// What a frame shows. Each field is something that the notes have to tell apart.
    #[derive(Clone, Copy, Debug)]
    struct Scene {
        text: u32,
        by: Vec2,
        clip: f32,
        turn: f32,
        tint: Color32,
        rows: usize,
        cover: Option<Pos2>,
    }

    #[test]
    fn the_first_atlas_upload_allows_a_kept_mesh_to_leave_the_frame_upload() {
        use crate::pane::{Picture, Piece, fold_shapes};
        let Some(render) = gpu_of_test() else {
            assert!(std::env::var_os("CI").is_none(), "no graphics driver");
            eprintln!("not run: this computer has no graphics driver");
            return;
        };
        use_gpu(Some(render.clone()));
        let ctx = egui::Context::default();
        let page = Rect::from_min_size(Pos2::ZERO, vec2(SIZE[0] as f32, SIZE[1] as f32));
        let input = egui::RawInput { screen_rect: Some(page), ..Default::default() };
        let mut out = ctx.run_ui(input.clone(), |ui| {
            let painter = ui.painter_at(page.shrink(12.0));
            painter.rect_filled(page.shrink(6.0), 10.0, Color32::BLUE);
            painter.text(pos2(8.0, 18.0), Align2::LEFT_TOP, "Label", FontId::default(), Color32::WHITE);
            for i in 0..=FEW {
                let stripe = Rect::from_min_size(pos2(20.0 + 22.0 * i as f32, 72.0), vec2(16.0, 80.0));
                painter.with_clip_rect(stripe).rect_filled(page, 0.0, Color32::GREEN);
            }
        });
        let jobs = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
        let pieces = crate::render_cache::mesh_shapes(jobs.clone()).map(|s| Piece::Shape(s, None)).collect();
        let picture = Picture { pieces, folded: Default::default() };
        let mut folded = Vec::new();
        assert!(!fold_shapes(&ctx, &picture.pieces, page, 1.0, &mut folded));
        for (id, deltas) in out.textures_delta.set.drain() {
            for delta in deltas {
                render.renderer.write().update_texture(&render.device, &render.queue, id, &delta);
            }
        }
        out.textures_delta.clear();
        assert!(fold_shapes(&ctx, &picture.pieces, page, 1.0, &mut folded));
        let kept = picture.folded.get_or_init(|| folded);
        let [Piece::Gpu(groups)] = kept.as_slice() else { panic!("expected one upload") };
        assert!(groups[0].draws.len() > FEW);
        assert!(fold(&ctx, groups, page, 1.0).is_none(), "the same triangles would be uploaded twice");
        assert!(picture.uses(&[egui::TextureId::default()]));
        let reference = draw(&render, &target(&render), &jobs, 1.0, None);
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| crate::pane::paint(ui, kept, Vec2::ZERO, page));
            out.textures_delta.clear();
            let replay = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
            assert_eq!(replay.len(), 1);
            assert!(matches!(replay[0].primitive, Primitive::Callback(_)));
            assert!(draw(&render, &target(&render), &replay, 1.0, None) == reference);
        }
        use_gpu(None);
    }

    #[test]
    fn drawing_what_changed_gives_the_same_pixels_as_drawing_all() {
        let Some(render) = gpu_of_test() else {
            assert!(std::env::var_os("CI").is_none(), "no graphics driver");
            eprintln!("not run: this computer has no graphics driver");
            return;
        };
        use_gpu(Some(render.clone()));
        for scale in [1.0, 1.25, 2.0] {
            let ctx = egui::Context::default();
            let size = vec2(SIZE[0] as f32, SIZE[1] as f32) / scale;
            let page = Rect::from_min_size(Pos2::ZERO, size);
            // Shapes to triangles, with all their glyphs on the GPU.
            let triangles = |paint: &dyn Fn(&egui::Painter)| {
                let input = egui::RawInput {
                    screen_rect: Some(page),
                    viewports: std::iter::once((
                        egui::ViewportId::ROOT,
                        egui::ViewportInfo { native_pixels_per_point: Some(scale), ..Default::default() },
                    ))
                    .collect(),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| paint(&ui.ctx().debug_painter()));
                assert_eq!(out.pixels_per_point, scale);
                for (id, deltas) in out.textures_delta.set.drain() {
                    for delta in deltas {
                        render.renderer.write().update_texture(&render.device, &render.queue, id, &delta);
                    }
                }
                out.textures_delta.clear();
                ctx.tessellate(std::mem::take(&mut out.shapes), scale)
            };
            let list = |rows: usize| {
                let jobs = triangles(&|painter| {
                    for row in 0..rows {
                        let at = pos2(12.0, 14.0 + 22.0 * row as f32);
                        painter.rect_filled(Rect::from_min_size(at, vec2(90.0, 18.0)), 5.0, Color32::from_gray(60));
                        painter.text(at + vec2(4.0, 2.0), Align2::LEFT_TOP, format!("Row {row}"), FontId::proportional(12.0), Color32::WHITE);
                    }
                });
                let groups = upload(&ctx, &[jobs], page, 0.0, scale).expect("on the GPU");
                Arc::<[Group]>::from(groups.into_iter().flatten().collect::<Vec<_>>())
            };
            let lists = [list(4), list(6)];
            let spinner = triangles(&|painter| {
                painter.rect_filled(Rect::from_min_size(Pos2::ZERO, vec2(14.0, 3.0)), 1.0, Color32::WHITE);
            });
            let Primitive::Mesh(spinner) = &spinner[0].primitive else { panic!("no triangles") };
            let mut frame = 0;
            let mut jobs_of = |scene: &Scene| {
                let mut jobs = triangles(&|painter| {
                    painter.rect_filled(page.shrink(4.0), 9.0, Color32::from_rgba_unmultiplied(20, 24, 40, 200));
                    let at = pos2(130.0, 20.0);
                    let text = format!("Frame {}", scene.text);
                    painter.text(at, Align2::LEFT_TOP, text, FontId::proportional(15.0), Color32::LIGHT_BLUE);
                });
                let mut turned = spinner.clone();
                turned.rotate(egui::emath::Rot2::from_angle(scene.turn), pos2(7.0, 1.5));
                let clip = page.with_max_y(scene.clip);
                let kept: Vec<Group> = lists[scene.rows].iter().map(|group| group.moved(scene.by, clip)).collect();
                let mesh = Arc::new(turned);
                let moved = |by, tint| Moved { mesh: Arc::clone(&mesh), tint, by, clip: page };
                frame += 1;
                let steps = vec![
                    Step::Kept(kept.into()),
                    Step::Moved(vec![moved(vec2(80.0, 21.0), None), moved(vec2(140.5, 90.25), Some(scene.tint))]),
                ];
                let paint = Paint { steps, by: Vec2::ZERO, home: page.min, white: white(), slot: AtomicUsize::new(0), frame };
                let callback = egui_wgpu::Callback::new_paint_callback(page, paint);
                jobs.push(ClippedPrimitive { clip_rect: page, primitive: Primitive::Callback(callback) });
                if let Some(at) = scene.cover {
                    jobs.extend(triangles(&|painter| {
                        let rect = Rect::from_min_size(at, vec2(50.0, 40.0));
                        painter.rect_filled(rect, 8.0, Color32::from_rgba_unmultiplied(200, 40, 40, 120));
                    }));
                }
                jobs
            };
            let first =
                Scene { text: 1, by: Vec2::ZERO, clip: 100.0, turn: 0.0, tint: Color32::RED, rows: 0, cover: None };
            let cover = Some(pos2(70.0, 10.0));
            let scenes = [
                first,
                first,
                Scene { turn: 0.4, ..first },
                Scene { turn: 0.4, text: 2, ..first },
                Scene { turn: 0.4, text: 2, tint: Color32::GREEN, ..first },
                Scene { turn: 0.9, by: vec2(0.0, 6.0), ..first },
                Scene { turn: 0.9, by: vec2(0.3, 6.4), ..first },
                Scene { turn: 0.9, by: vec2(0.3, 6.4), clip: 61.0, ..first },
                Scene { rows: 1, ..first },
                Scene { rows: 1, cover, ..first },
                Scene { rows: 1, cover, turn: 0.4, ..first },
                Scene { rows: 1, cover: Some(pos2(76.0, 13.3)), turn: 0.4, ..first },
                first,
            ];
            let note = |jobs: &[ClippedPrimitive], before: &[damage::Item]| {
                let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: SIZE, pixels_per_point: scale };
                let mut notes = Notes { items: Vec::new(), jobs: Vec::new(), before };
                assert!(egui_wgpu::Renderer::note(jobs, &screen, &mut notes));
                (notes.items, notes.jobs)
            };
            let whole = i64::from(SIZE[0]) * i64::from(SIZE[1]);
            let (kept, fresh) = (target(&render), target(&render));
            // From each scene to itself and to the next one, and from the first one to all.
            for (i, before) in scenes.iter().enumerate() {
                for (_, after) in scenes.iter().enumerate().filter(|(j, _)| i == 0 || *j == i || *j == i + 1) {
                    let jobs = jobs_of(before);
                    let (old, _) = note(&jobs, &[]);
                    draw(&render, &kept, &jobs, scale, None);
                    let jobs = jobs_of(after);
                    let (new, places) = note(&jobs, &old);
                    let areas = damage::between(&old, &new, true).areas;
                    let again = draw(&render, &kept, &jobs, scale, Some((&places, &areas)));
                    // Another test may turn Zen mode on meanwhile.
                    crate::motion::set_calm(true);
                    let all = draw(&render, &fresh, &jobs, scale, None);
                    crate::motion::set_calm(false);
                    assert!(again == all, "{scale}: {before:?} to {after:?} drew {areas:?}");
                    assert!(areas.is_empty() || !std::ptr::eq(before, after), "{scale}: {before:?} drew {areas:?}");
                    assert!(damage::covered(&areas) < whole * 6 / 10, "{scale}: {before:?} to {after:?} drew {areas:?}");
                }
            }
        }
        use_gpu(None);
    }

    #[test]
    fn moved_triangles_take_one_draw_per_clip_and_keep_their_place() {
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(span(0.0, 10.0), Color32::WHITE);
        mesh.vertices[0].color = Color32::TRANSPARENT;
        let mesh = Arc::new(mesh);
        let (list, page) = (span(0.0, 300.0), span(0.0, 900.0));
        let moved = |y, clip, tint| Moved { mesh: Arc::clone(&mesh), tint, by: Vec2::new(5.0, y), clip };
        let below = [moved(20.0, list, None), moved(40.0, list, Some(Color32::RED)), moved(60.0, page, None)];
        let joined = join(&[&below, &[moved(80.0, page, None)]]);
        assert_eq!(joined.draws, [vec![(0..12, list), (12..18, page)], vec![(18..24, page)]]);
        let tops = |indices: &[u32]| {
            let y = |i: &u32| joined.vertices[*i as usize].pos.y;
            indices.iter().map(y).fold(f32::INFINITY, f32::min)
        };
        assert_eq!(joined.indices.chunks(6).map(tops).collect::<Vec<_>>(), [20.0, 40.0, 60.0, 80.0]);
        let colors = |of: usize| joined.vertices[4 * of..][..4].iter().map(|v| v.color).collect::<Vec<_>>();
        assert_eq!(colors(0)[..2], [Color32::TRANSPARENT, Color32::WHITE]);
        assert_eq!(colors(1)[..2], [Color32::TRANSPARENT, Color32::RED]);
    }

    #[test]
    fn a_tinted_fill_is_the_same_as_one_painted_in_the_color() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_max(pos2(8.0, 20.5), pos2(240.0, 48.25));
        let fill = |color| crate::ui::widgets::tessellated(&ctx, egui::Shape::rect_filled(rect, 6.0, color));
        let mesh = Arc::new(fill(Color32::WHITE));
        for color in [Color32::from_white_alpha(1), Color32::from_black_alpha(9), Color32::from_rgb(20, 80, 250)] {
            let moved = Moved { mesh: Arc::clone(&mesh), tint: Some(color), by: Vec2::ZERO, clip: rect };
            let (joined, painted) = (join(&[&[moved]]), fill(color));
            assert_eq!((joined.vertices, joined.indices), (painted.vertices, painted.indices));
        }
    }

    #[test]
    fn a_part_is_stored_where_the_window_does_not_cut_it_off() {
        let (view, wide) = (span(40.0, 300.0), span(-260.0, 600.0));
        for (area, scale) in [
            (span(50.0, 90.0), 1.0),
            (span(-120.0, 30.0), 1.5),
            (span(280.0, 420.0), 1.0),
            (span(290.0, 700.0), 1.25),
            (span(-900.0, 900.0), 2.0),
        ] {
            let (wide, down) = fit(area, [view, wide], 320.0, scale);
            let kept = area.intersect(wide).translate(Vec2::new(0.0, down));
            assert!(kept.top() >= -1.0 && kept.bottom() <= 321.0, "{area} ends up at {kept}");
            assert!(wide.contains_rect(area.intersect(view)), "{area} is cut off at {wide}");
            assert!((down * scale).fract().abs() < 0.001, "{area} moves by {down}");
        }
        assert_eq!(fit(span(50.0, 90.0), [view, wide], 320.0, 1.0).1, 0.0);
    }

    #[test]
    fn what_a_list_cuts_off_stays_cut_off_when_a_panel_becomes_one_mesh() {
        let (page, strip) = ([0, 0, 100, 40], [0, 0, 60, 40]);
        let cut_of = |areas: &[Pixels]| {
            let mut batches = Batches::default();
            for area in areas {
                batches.add(0, strip, *area, (TextureId::default(), &0), [0].into_iter());
            }
            let [batch] = &batches.all[..] else { panic!("one clip and texture take one draw") };
            widest_cut(batch.bounds, batch.clip, page)
        };
        assert_eq!(cut_of(&[[5, 5, 30, 35], [30, 5, 60, 35]]), page);
        assert_eq!(cut_of(&[[5, 5, 30, 35], [40, 5, 90, 35]]), strip, "the last tab runs on past the strip");
    }

    #[test]
    fn triangles_change_places_only_where_they_do_not_touch() {
        let window = [0, 0, 100, 100];
        let order = |parts: &[(u8, Pixels)]| {
            let mut batches = Batches::default();
            for (i, (texture, area)) in (0..).zip(parts) {
                batches.add(0, window, *area, (TextureId::default(), texture), [i].into_iter());
            }
            batches.all.into_iter().map(|b| (b.bind_group, b.indices)).collect::<Vec<_>>()
        };
        let (left, right) = ([0, 0, 40, 40], [60, 0, 100, 40]);
        assert_eq!(order(&[(1, left), (2, left), (1, right), (2, right)]), [(1, vec![0, 2]), (2, vec![1, 3])]);
        assert_eq!(order(&[(1, left), (2, left), (1, left)]), [(1, vec![0]), (2, vec![1]), (1, vec![2])]);
    }
}
