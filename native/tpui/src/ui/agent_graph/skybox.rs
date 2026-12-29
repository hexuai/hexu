use super::{Camera, focal};
use egui::epaint::Vertex;
use egui::{Color32, ColorImage, Mesh, Painter, Pos2, Rect, Shape, TextureHandle};
use std::f32::consts::{PI, TAU};

// NASA Goddard Scientific Visualization Studio, Ernie Wright.
// https://science.nasa.gov/svs/deep-star-maps-2020/
const MAP: &[u8] = include_bytes!("../../../assets/milky-way.jpg");

pub(super) fn image(limit: u32) -> Option<ColorImage> {
    let map = image::load_from_memory_with_format(MAP, image::ImageFormat::Jpeg).ok()?;
    let map = if map.width() > limit {
        map.resize(limit, limit, image::imageops::FilterType::Triangle)
    } else {
        map
    };
    let rgb = map.into_rgb8();
    Some(ColorImage::from_rgb(
        [rgb.width() as usize, rgb.height() as usize],
        rgb.as_raw(),
    ))
}

pub(super) fn paint(painter: &Painter, view: Rect, camera: Camera, texture: &TextureHandle) {
    const STEPS: usize = 32;
    if !view.is_positive() {
        return;
    }
    let (yaw, pitch) = camera.angles();
    let (yaw_sin, yaw_cos) = yaw.sin_cos();
    let (pitch_sin, pitch_cos) = pitch.sin_cos();
    let middle = camera.middle(view);
    let focal = focal(view);
    let radius = crate::ui::CARD_RADIUS.min(view.width().min(view.height()) * 0.5);
    let half_texel = 0.5 / texture.resolution()[1] as f32;

    let vertex = |column: usize, row: usize| {
        let y = egui::lerp(view.y_range(), row as f32 / STEPS as f32);
        let edge = (radius - (y - view.top()).min(view.bottom() - y)).max(0.0);
        let inset = radius - (radius * radius - edge * edge).max(0.0).sqrt();
        let x = egui::lerp(
            view.left() + inset..=view.right() - inset,
            column as f32 / STEPS as f32,
        );
        let pos = Pos2::new(x, y);
        let ray = (pos - middle) / focal;
        let z = pitch_cos - ray.y * pitch_sin;
        let sky_x = ray.x * yaw_cos + z * yaw_sin;
        let sky_y = -pitch_sin - ray.y * pitch_cos;
        let sky_z = z * yaw_cos - ray.x * yaw_sin;
        let longitude = (0.65 + sky_x.atan2(sky_z) / TAU).rem_euclid(1.0);
        let latitude = sky_y.atan2(super::atlas::length(egui::Vec2::new(sky_x, sky_z)));
        let v = (0.5 - latitude / PI).clamp(half_texel, 1.0 - half_texel);
        // Dim the edges so the graph controls stay readable over bright star fields.
        let across = (x - view.center().x) / (view.width() * 0.5);
        let down = (y - view.center().y) / (view.height() * 0.5);
        let shade = 1.0 - 0.18 * across.powi(2) - 0.30 * down.powi(4);
        Vertex {
            pos,
            uv: Pos2::new(longitude, v),
            color: Color32::WHITE.gamma_multiply(shade),
        }
    };

    let mut mesh = Mesh::with_texture(texture.id());
    mesh.reserve_vertices(STEPS * STEPS * 4);
    mesh.reserve_triangles(STEPS * STEPS * 2);
    let mut top: [_; STEPS + 1] = std::array::from_fn(|column| vertex(column, 0));
    for row in 1..=STEPS {
        let bottom = std::array::from_fn(|column| vertex(column, row));
        for column in 0..STEPS {
            let mut quad = [
                top[column],
                top[column + 1],
                bottom[column],
                bottom[column + 1],
            ];
            let anchor = quad[0].uv.x;
            // Keep interpolation local when the quad crosses the longitude seam.
            for corner in &mut quad[1..] {
                corner.uv.x -= (corner.uv.x - anchor).round();
            }
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend(quad);
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
        top = bottom;
    }
    painter.add(Shape::mesh(mesh));
}
