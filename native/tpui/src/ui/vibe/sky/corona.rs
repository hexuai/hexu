//! The corona behind the record, rendered by the desktop wgpu backend.

use super::Scene;
use eframe::{egui_wgpu, wgpu};
use egui::{Id, Painter};

pub fn set_target_format(ctx: &egui::Context, format: wgpu::TextureFormat) {
    ctx.data_mut(|data| data.insert_temp(Id::unique("vibe_target"), format));
}

struct Corona {
    format: wgpu::TextureFormat,
    params: [f32; 20],
}

pub(super) fn paint(painter: &Painter, scene: &Scene) {
    let Some(format) = painter.ctx().data(|d| d.get_temp::<wgpu::TextureFormat>(Id::unique("vibe_target"))) else {
        return;
    };
    let rect = painter.clip_rect();
    let span = rect.size() / scene.record.radius;
    let center = (scene.record.center - rect.min) / scene.record.radius;
    let [r, g, b, _] = scene.near.to_normalized_gamma_f32();
    let [x, y, z, _] = scene.far.to_normalized_gamma_f32();
    let focus = (scene.lens.focus - scene.record.center) / scene.record.radius;
    let params = [
        span.x,
        span.y,
        center.x,
        center.y,
        scene.time,
        scene.travel,
        scene.energy,
        scene.burst,
        r,
        g,
        b,
        f32::from(scene.record.dark),
        x,
        y,
        z,
        f32::from(format.is_srgb()),
        focus.x,
        focus.y,
        scene.lens.strength,
        scene.record.radius,
    ];
    painter.add(egui_wgpu::Callback::new_paint_callback(rect, Corona { format, params }));
}

struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    binding: wgpu::BindGroup,
}

impl Pipeline {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("corona.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Vibe corona"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Vibe parameters"),
            size: size_of::<[f32; 20]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        Self { pipeline, uniform, binding }
    }
}

impl egui_wgpu::CallbackTrait for Corona {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let gpu = resources.entry::<Pipeline>().or_insert_with(|| Pipeline::new(device, self.format));
        queue.write_buffer(&gpu.uniform, 0, self.params.map(f32::to_ne_bytes).as_flattened());
        Vec::new()
    }

    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(gpu) = resources.get::<Pipeline>() {
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, &gpu.binding, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
