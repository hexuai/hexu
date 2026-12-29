//! Draws the agent graph on the GPU from a short list, with one entry for a light, a ring, a link or a
//! planet. `graph.wgsl` works out their triangles. The glow renderer draws those of [`super::atlas`].

use super::atlas::{self, Cell};
use super::{Dust, Lens, skybox};
use crate::agent_graph::Vec3;
use crate::pane;
use eframe::egui_wgpu::{self, CallbackResources, RenderState, ScreenDescriptor};
use eframe::wgpu;
use egui::{Color32, Pos2, Rect, Vec2};
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

/// How bright the line of a message is, compared with the lights on it.
pub(super) const WROTE: f32 = 0.42;
/// The most lights on a link.
pub(super) const MOST_LIGHTS: u16 = 5;
const STEPS: u16 = 28;
const ROUND_STEPS: u16 = 72;

/// What is drawn: twelve numbers, two colors, the kind, and a number that depends on it.
type Mark = [u32; 16];

const SPRITE: u32 = 0;
/// A straight piece of a line.
const PIECE: u32 = 1;
const RING: u32 = 2;
const LINK: u32 = 3;
const DUST: u32 = 4;
const PLANET: u32 = 5;

fn mark(kind: u32, part: u32, colors: [Color32; 2], numbers: [f32; 12]) -> Mark {
    let mut mark = [0; 16];
    for (to, number) in mark.iter_mut().zip(numbers) {
        *to = number.to_bits();
    }
    let [color, other] = colors.map(|color| u32::from_ne_bytes(color.to_array()));
    mark[12..].copy_from_slice(&[color, other, kind, part]);
    mark
}

/// The triangles that every mark of a draw has. The shader moves their corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Round,
    Strip,
    Lights,
    Quad,
    Face(usize),
}

impl Shape {
    const ALL: [Self; 7] =
        [Self::Round, Self::Strip, Self::Lights, Self::Quad, Self::Face(0), Self::Face(1), Self::Face(2)];

    fn at(self) -> usize {
        match self {
            Self::Round => 0,
            Self::Strip => 1,
            Self::Lights => 2,
            Self::Quad => 3,
            Self::Face(size) => 4 + size,
        }
    }

    /// Adds its corners, eight numbers each, and its triangles.
    fn build(self, corners: &mut Vec<[f32; 8]>, triangles: &mut Vec<u32>) {
        match self {
            Self::Round | Self::Strip => {
                let steps = if self == Self::Round { ROUND_STEPS } else { STEPS };
                for step in 0..=steps {
                    corners.extend([1.0, -1.0].map(|side| [f32::from(step), side, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
                }
                triangles.extend((1..=u32::from(steps)).flat_map(|step| {
                    let at = step * 2;
                    [at - 2, at - 1, at, at - 1, at, at + 1]
                }));
            }
            Self::Lights | Self::Quad => {
                let is_light = self == Self::Lights;
                for light in 0..if is_light { MOST_LIGHTS } else { 1 } {
                    let first = u32::from(light) * 4;
                    let kind = f32::from(u8::from(is_light));
                    for (which, (x, y)) in (0_u8..).zip([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]) {
                        corners.push([x, y, f32::from(which), kind, f32::from(light), 0.0, 0.0, 0.0]);
                    }
                    triangles.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
                }
            }
            Self::Face(size) => {
                let (points, own) = atlas::face(size);
                corners.extend(points);
                triangles.extend(own);
            }
        }
    }
}

/// The lists of a [`Picture`]. What is in one is drawn in its order.
const ROUNDS: usize = 0;
const LINKS: usize = 1;
const RINGS: usize = 2;
const QUADS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Draw {
    shape: Shape,
    list: usize,
    marks: Range<u32>,
}

/// One frame of the graph.
#[derive(Default)]
pub struct Picture {
    lists: [Vec<Mark>; 4],
    draws: Vec<Draw>,
    /// How much of each list `draws` has.
    drawn: [u32; 4],
    /// Something that covers what is behind it is among the last quads.
    covers: bool,
    scene: [f32; 20],
}

impl Picture {
    /// Takes over the memory of `last`, unless that picture is still in use.
    pub fn over(last: Arc<Self>) -> Self {
        let mut picture = Arc::try_unwrap(last).unwrap_or_default();
        picture.lists.iter_mut().for_each(Vec::clear);
        picture.draws.clear();
        (picture.drawn, picture.covers) = ([0; 4], false);
        picture
    }

    /// The camera, the radius of the galaxy, how far its dust has turned, and the height of the sky's map.
    pub(super) fn look(&mut self, lens: &Lens, view: Rect, reach: f32, dust: f32, sky: f32) {
        let Lens { yaw, pitch, target, dist, middle, focal, rise, .. } = *lens;
        self.scene = [
            yaw.0, yaw.1, pitch.0, pitch.1,
            target.x, target.y, target.z, dist,
            middle.x, middle.y, focal, rise,
            view.min.x, view.min.y, view.max.x, view.max.y,
            reach, dust, skybox::corner(view), 0.5 / sky,
        ];
    }

    /// Lines only add light, and so do most quads. The order of light does not matter, so all lines come
    /// first. One that follows a quad that covers something starts a new draw.
    fn line(&mut self, list: usize, mark: Mark) {
        if self.covers {
            self.flush();
        }
        self.lists[list].push(mark);
    }

    fn quad(&mut self, colors: [Color32; 2], mark: Mark) {
        self.covers |= colors.iter().any(|color| color.a() > 0);
        self.lists[QUADS].push(mark);
    }

    fn flush(&mut self) {
        for (shape, list) in [
            (Shape::Round, ROUNDS),
            (Shape::Strip, LINKS),
            (Shape::Lights, LINKS),
            (Shape::Strip, RINGS),
            (Shape::Quad, QUADS),
        ] {
            let marks = self.drawn[list]..self.lists[list].len() as u32;
            if !marks.is_empty() {
                self.draws.push(Draw { shape, list, marks });
            }
        }
        self.drawn = std::array::from_fn(|list| self.lists[list].len() as u32);
        self.covers = false;
    }

    pub fn finish(mut self) -> Self {
        self.flush();
        self
    }

    /// `turn` is the cosine and the sine of its angle.
    pub fn sprite(&mut self, cell: Cell, at: Pos2, half: Vec2, turn: (f32, f32), color: Color32) {
        let numbers = [at.x, at.y, half.x, half.y, turn.0, turn.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        self.quad([color; 2], mark(SPRITE, cell.packed(), [color; 2], numbers));
    }

    /// The part of a line between two points, each given by its two edges and its color.
    pub fn piece(&mut self, from: ([Pos2; 2], Color32), to: ([Pos2; 2], Color32)) {
        let ([a, b], [c, d]) = (from.0, to.0);
        let numbers = [b.x, b.y, a.x, a.y, c.x, c.y, d.x, d.y, 0.0, 0.0, 0.0, 0.0];
        let colors = [from.1, to.1];
        self.quad(colors, mark(PIECE, 0, colors, numbers));
    }

    /// A line on the disc around `center`, between two angles.
    pub(super) fn ring(&mut self, center: Vec3, radius: f32, sweep: &super::Sweep, width: f32, color: Color32) {
        let list = if sweep.steps > STEPS { ROUNDS } else { RINGS };
        let numbers = [center.x, center.y, center.z, radius, sweep.start, sweep.end, width, 0.0, 0.0, 0.0, 0.0, 0.0];
        self.line(list, mark(RING, u32::from(sweep.steps), [color; 2], numbers));
    }

    pub(super) fn link(&mut self, curve: &super::Curve, look: &LinkLook) {
        let super::Curve { from, middle, to } = *curve;
        let numbers = [
            from.x, from.y, from.z, look.width,
            middle.x, middle.y, middle.z, look.strength,
            to.x, to.y, to.z, look.phase,
        ];
        let part = u32::from(look.steps.min(STEPS)) | u32::from(look.lights) << 8;
        self.line(LINKS, mark(LINK, part, look.colors, numbers));
    }

    pub fn planet(&mut self, at: Pos2, radius: f32, look: &atlas::Planet) {
        let (tilt_sin, tilt_cos) = look.tilt.sin_cos();
        let spin = look.spin.rem_euclid(1.0);
        let numbers = [at.x, at.y, radius, spin, tilt_cos, tilt_sin, look.heat, look.presence, 0.0, 0.0, 0.0, 0.0];
        self.flush();
        let at = self.lists[QUADS].len() as u32;
        self.lists[QUADS].push(mark(PLANET, look.surface as u32, [look.color; 2], numbers));
        self.drawn[QUADS] = at + 1;
        self.draws.push(Draw { shape: Shape::Face(atlas::face_for(radius)), list: QUADS, marks: at..at + 1 });
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.draws.is_empty()
    }

    /// Where each list starts when they lie one after the other, and where the last one ends.
    fn starts(&self) -> [u32; 5] {
        let mut starts = [0; 5];
        for (list, marks) in self.lists.iter().enumerate() {
            starts[list + 1] = starts[list] + marks.len() as u32;
        }
        starts
    }
}

pub(super) struct LinkLook {
    pub colors: [Color32; 2],
    pub width: f32,
    pub strength: f32,
    pub steps: u16,
    pub lights: u16,
    /// Where the first light is on the way.
    pub phase: f32,
}

/// What stays on the GPU from frame to frame.
pub struct Press {
    marks: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    corners: wgpu::Buffer,
    triangles: wgpu::Buffer,
    /// Where the corners of each shape start, and its triangles.
    shapes: Vec<(i32, Range<u32>)>,
    dust: wgpu::Buffer,
    scene: wgpu::Buffer,
    binding: wgpu::BindGroup,
    /// The marks of the current frame. A window shows the graph once.
    list: Mutex<wgpu::Buffer>,
}

/// The shader, with the numbers it shares with the rest of the graph.
fn shader() -> String {
    let mut code = include_str!("../../../vendor/egui-wgpu/src/egui.wgsl").to_owned();
    let kinds = [("SPRITE", SPRITE), ("PIECE", PIECE), ("RING", RING), ("LINK", LINK), ("DUST", DUST)];
    for (name, kind) in kinds {
        let _ = writeln!(code, "const {name} = {kind}u;");
    }
    for (name, cell) in [("GLOW", atlas::GLOW), ("BEAM", atlas::BEAM)] {
        let [x, y, size] = cell.pixels();
        let _ = writeln!(code, "const {name} = vec3<f32>({x}.0, {y}.0, {size}.0);");
    }
    let [width, height] = [atlas::WIDTH, atlas::HEIGHT];
    let _ = writeln!(code, "const WIDTH = {width}.0;\nconst HEIGHT = {height}.0;\nconst TURN = {}.0;", atlas::TURN);
    let _ = writeln!(code, "const SURFACE_HEIGHT = {}u;\nconst SKY_STEPS = {}u;", atlas::SURFACE_HEIGHT, skybox::STEPS);
    let _ = writeln!(code, "const WROTE = {WROTE:?};");
    code + include_str!("graph.wgsl")
}

impl Press {
    /// `None` for OpenGL, which may not have all that is used here. Takes some milliseconds.
    pub(super) fn new(render: &RenderState, dust: &[Dust]) -> Option<Self> {
        if render.adapter.get_info().backend == wgpu::Backend::Gl {
            return None;
        }
        let device = &render.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Agent graph"),
            source: wgpu::ShaderSource::Wgsl(shader().into()),
        });
        // The first two are those of egui's renderer, whose bindings are used here.
        let uniform = |size| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(size),
        };
        let group = |entries: &[(wgpu::ShaderStages, wgpu::BindingType)]| {
            let entries: Vec<_> = (0..)
                .zip(entries)
                .map(|(binding, &(visibility, ty))| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None })
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries })
        };
        let texture = wgpu::BindingType::Texture {
            multisampled: false,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let (vertex, fragment) = (wgpu::ShaderStages::VERTEX, wgpu::ShaderStages::FRAGMENT);
        let layouts = [
            group(&[(vertex | fragment, uniform(24))]),
            group(&[(fragment, texture), (fragment, sampler), (fragment, uniform(16))]),
            group(&[(vertex, uniform(size_of::<[f32; 20]>() as u64))]),
        ];
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Agent graph"),
            bind_group_layouts: &layouts.each_ref().map(Some),
            immediate_size: 0,
        });
        let is_linear = render.target_format.is_srgb();
        let pipeline = |entry: &str, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Agent graph"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if is_linear { "fs_main_linear_framebuffer" } else { "fs_main_gamma_framebuffer" }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: render.target_format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent::OVER,
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let corner = wgpu::VertexBufferLayout {
            array_stride: size_of::<[f32; 8]>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
        };
        let entry = wgpu::VertexBufferLayout {
            array_stride: size_of::<Mark>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Unorm8x4, 6 => Unorm8x4, 7 => Uint32x2
            ],
        };
        let (mut corners, mut triangles) = (Vec::new(), Vec::new());
        let shapes = Shape::ALL.map(|shape| {
            let (first, start) = (corners.len() as i32, triangles.len() as u32);
            shape.build(&mut corners, &mut triangles);
            (first, start..triangles.len() as u32)
        });
        let dust: Vec<Mark> = dust
            .iter()
            .map(|dust| {
                let numbers = [dust.turn, dust.way, dust.lift, dust.size, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
                mark(DUST, 0, [dust.color; 2], numbers)
            })
            .collect();
        let filled = |bytes: &[u8], usage| {
            let buffer = buffer(device, bytes.len() as u64, usage);
            render.queue.write_buffer(&buffer, 0, bytes);
            buffer
        };
        let scene = buffer(device, size_of::<[f32; 20]>() as u64, wgpu::BufferUsages::UNIFORM);
        let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Agent graph"),
            layout: &layouts[2],
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: scene.as_entire_binding() }],
        });
        Some(Self {
            marks: pipeline("vs_mark", &[Some(corner), Some(entry)]),
            sky: pipeline("vs_sky", &[]),
            corners: filled(bytemuck::cast_slice(&corners), wgpu::BufferUsages::VERTEX),
            triangles: filled(bytemuck::cast_slice(&triangles), wgpu::BufferUsages::INDEX),
            shapes: shapes.to_vec(),
            dust: filled(bytemuck::cast_slice(&dust), wgpu::BufferUsages::VERTEX),
            scene,
            binding,
            list: Mutex::new(buffer(device, 1024 * size_of::<Mark>() as u64, wgpu::BufferUsages::VERTEX)),
        })
    }
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Agent graph"),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The atlas and the sky as the renderer has them. `None` until it has both.
pub struct Textures {
    atlas: wgpu::BindGroup,
    sky: Option<wgpu::BindGroup>,
}

impl Textures {
    pub fn find(atlas: egui::TextureId, sky: Option<egui::TextureId>) -> Option<Self> {
        let sky = match sky {
            Some(sky) => Some(pane::texture_binding(sky)?),
            None => None,
        };
        Some(Self { atlas: pane::texture_binding(atlas)?, sky })
    }
}

struct Paint {
    press: Arc<Press>,
    picture: Arc<Picture>,
    textures: Textures,
    /// Where the view was when the picture was made. Motion moves the callback.
    home: Pos2,
}

pub fn paint(painter: &egui::Painter, view: Rect, press: Arc<Press>, picture: Arc<Picture>, textures: Textures) {
    let paint = Paint { press, picture, textures, home: view.min };
    painter.add(egui_wgpu::Callback::new_paint_callback(view, paint));
}

impl egui_wgpu::CallbackTrait for Paint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        _: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let press = &self.press;
        queue.write_buffer(&press.scene, 0, bytemuck::cast_slice(&self.picture.scene));
        let size = u64::from(self.picture.starts()[4]) * size_of::<Mark>() as u64;
        let mut list = press.list.lock().unwrap_or_else(PoisonError::into_inner);
        if list.size() < size {
            *list = buffer(device, size.next_power_of_two(), wgpu::BufferUsages::VERTEX);
        }
        let Some(size) = wgpu::BufferSize::new(size) else {
            return Vec::new();
        };
        if let Some(mut room) = queue.write_buffer_with(&list, 0, size) {
            let mut at = 0;
            for marks in &self.picture.lists {
                let bytes: &[u8] = bytemuck::cast_slice(marks);
                room.slice(at..at + bytes.len()).copy_from_slice(bytes);
                at += bytes.len();
            }
        }
        Vec::new()
    }

    fn paint(&self, info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, _: &CallbackResources) {
        let press = &self.press;
        let [width, height] = info.screen_size_px;
        let by = (info.viewport.min - self.home) * info.pixels_per_point;
        pass.set_viewport(by.x.round(), by.y.round(), width as f32, height as f32, 0.0, 1.0);
        // The renderer has bound its own numbers, such as the size of the window, as the first group.
        if let Some(sky) = &self.textures.sky {
            pass.set_pipeline(&press.sky);
            pass.set_bind_group(1, sky, &[]);
            pass.set_bind_group(2, &press.binding, &[]);
            pass.draw(0..6, 0..(skybox::STEPS * skybox::STEPS) as u32);
        }
        pass.set_pipeline(&press.marks);
        pass.set_bind_group(1, &self.textures.atlas, &[]);
        pass.set_bind_group(2, &press.binding, &[]);
        pass.set_vertex_buffer(0, press.corners.slice(..));
        pass.set_index_buffer(press.triangles.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_vertex_buffer(1, press.dust.slice(..));
        let (first, triangles) = &press.shapes[Shape::Quad.at()];
        pass.draw_indexed(triangles.clone(), *first, 0..(press.dust.size() / size_of::<Mark>() as u64) as u32);
        pass.set_vertex_buffer(1, press.list.lock().unwrap_or_else(PoisonError::into_inner).slice(..));
        let starts = self.picture.starts();
        for Draw { shape, list, marks } in &self.picture.draws {
            let (first, triangles) = &press.shapes[shape.at()];
            pass.draw_indexed(triangles.clone(), *first, starts[*list] + marks.start..starts[*list] + marks.end);
        }
    }
}
