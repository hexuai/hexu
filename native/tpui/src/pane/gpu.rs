//! Keeps triangles in GPU buffers between frames, and draws them where they are now.

use eframe::egui_wgpu::{self, RenderState};
use eframe::wgpu;
use egui::epaint::{Mesh, Primitive, Vertex};
use egui::{ClippedPrimitive, Color32, PaintCallbackInfo, Pos2, Rect, TextureHandle, TextureId, Vec2};
use std::cell::RefCell;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

/// The smallest room for vertices or indices, as a power of two.
const LEAST: u32 = 6;
/// So many draws are not worth a copy.
const FEW: usize = 6;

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

/// GPU-resident triangles freed on drop.
pub struct Baked {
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

/// In pixels: left, top, right, bottom.
type Pixels = [i32; 4];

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
    fn upload(self, ctx: &egui::Context, gpu: &mut Gpu) -> Option<Arc<Baked>> {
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
        Some(Arc::new(Baked { chunk, at, draws, _textures: textures, vertices: self.vertices, indices }))
    }
}

/// Puts what `groups` draw within `clip` into one group, which takes fewer draws. `None` when they
/// take few already.
pub fn fold(ctx: &egui::Context, groups: &[Group], clip: Rect, scale: f32) -> Option<Group> {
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
        let baked = batches.upload(ctx, gpu)?;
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
    GPU.with_borrow_mut(|gpu| {
        let gpu = gpu.as_mut()?;
        let meshes = || {
            runs.iter().flatten().filter_map(|p| match &p.primitive {
                Primitive::Mesh(mesh) if !mesh.is_empty() => Some((p, mesh)),
                _ => None,
            })
        };
        let count = meshes().fold([0, 0], |[v, i], (_, m)| [v + m.vertices.len(), i + m.indices.len()]);
        if count[1] == 0 {
            return Some(vec![None; runs.len()]);
        }
        let mut batches = Batches { vertices: Vec::with_capacity(count[0]), all: Vec::new() };
        let mut ranges = Vec::with_capacity(runs.len());
        let down = Vec2::new(0.0, down);
        let page = pixels(clip.translate(down), scale);
        let renderer = gpu.render.renderer.read();
        for run in runs {
            let start = batches.all.len();
            for primitive in run {
                let Primitive::Mesh(mesh) = &primitive.primitive else {
                    continue;
                };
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
                let (area, cut) = (area.map(|v| v as i32), pixels(primitive.clip_rect.translate(down), scale));
                let cut = widest_cut(area, cut, page);
                let first = batches.vertices.len() as u32;
                batches.vertices.extend(mesh.vertices.iter().map(|v| Vertex { pos: v.pos + down, ..*v }));
                let indices = mesh.indices.iter().map(|i| i + first);
                batches.add(start, cut, area, (mesh.texture_id, bind_group), indices);
            }
            ranges.push(start..batches.all.len());
        }
        drop(renderer);
        let baked = batches.upload(ctx, gpu)?;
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
                Step::Kept(groups) => draw_kept(groups, self.by + away, &info, page, pass),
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
    #[cfg(feature = "bench")]
    super::count_draws(groups);
    for group in groups {
        let by = (group.by + away) * scale;
        let outer = pixels(group.clip.translate(away), scale);
        let [dx, dy] = [by.x.round() as i32, by.y.round() as i32];
        // Whole-pixel scroll steps drift by up to 1/64 point, as `round_ui` rounds to that.
        let view = if (by.x - dx as f32).abs() < 0.1 && (by.y - dy as f32).abs() < 0.1 {
            Vec2::new(dx as f32, dy as f32)
        } else {
            by
        };
        let baked = &group.baked;
        let shift = |r: Pixels| [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy];
        let outer = overlap(outer, page);
        for draw in &baked.draws[group.draws.clone()] {
            let cut = overlap(shift(draw.clip), outer);
            if is_empty(overlap(shift(draw.area), cut)) {
                continue;
            }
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
            pass.draw_indexed(start + draw.indices.start..start + draw.indices.end, baked.at[0].0 as i32, 0..1);
        }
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

/// Rounds like `egui_wgpu` does for its scissor rectangles.
fn pixels(rect: Rect, scale: f32) -> Pixels {
    [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|v| (v * scale).round() as i32)
}

fn overlap(a: Pixels, b: Pixels) -> Pixels {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

fn around(a: Pixels, b: Pixels) -> Pixels {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

const fn is_empty(r: Pixels) -> bool {
    r[2] <= r[0] || r[3] <= r[1]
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
    use egui::pos2;

    fn span(top: f32, bottom: f32) -> Rect {
        Rect::from_min_max(pos2(0.0, top), pos2(100.0, bottom))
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
