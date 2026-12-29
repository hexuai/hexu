use super::*;
use egui::{TextureHandle, TextureOptions};
use std::sync::{Arc, OnceLock};

pub(super) struct Sheet {
    texture: TextureHandle,
    cols: usize,
    rows: usize,
}

impl Sheet {
    /// `cell` without the half texel at its rim, where the filter blends in the picture next to it.
    fn inside(&self, cell: Rect) -> Rect {
        cell.shrink2(Vec2::splat(0.5) / self.texture.resolution_vec2())
    }

    fn load(ctx: &egui::Context, name: &str, bytes: &[u8], cols: usize, rows: usize) -> Self {
        let image = image::load_from_memory(bytes).expect("embedded stroll artwork").into_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image);
        Self { texture: ctx.load_texture(name, pixels, TextureOptions::LINEAR), cols, rows }
    }

    pub(super) fn draw(&self, painter: &Painter, rect: Rect, dark: f32, frame: usize, flip: bool, tint: Color32) {
        let lighting = dark * 2.0;
        let cell = Vec2::new(1.0 / self.cols as f32, 1.0 / (3 * self.rows) as f32);
        let x = (frame % self.cols) as f32 * cell.x;
        // All three exposures share a mask. Apply it once, then add the second exposure's RGB.
        for (i, weight) in [1.0 - lighting.fract(), lighting.fract()].into_iter().enumerate() {
            if weight == 0.0 {
                continue;
            }
            let y = (frame / self.cols) as f32 * cell.y + (lighting.floor() + i as f32) / 3.0;
            let mut uv = self.inside(Rect::from_min_size(Pos2::new(x, y), cell));
            if flip {
                std::mem::swap(&mut uv.min.x, &mut uv.max.x);
            }
            let [r, g, b, _] = tint.gamma_multiply(weight).to_array();
            let color = Color32::from_rgba_premultiplied(r, g, b, if i == 0 { tint.a() } else { 0 });
            painter.image(self.texture.id(), rect, uv, color);
        }
    }
}

pub(super) struct Art {
    pub coast: Sheet,
    pub promenade: Sheet,
    pub palms: Sheet,
    pub clouds: Sheet,
    pub boat: Sheet,
    pub coats: Sheet,
    pub limbs: Sheet,
    pub heads: Sheet,
}

pub(super) fn load(ctx: &egui::Context) -> Arc<OnceLock<Art>> {
    let cache = Arc::new(OnceLock::new());
    let result = cache.clone();
    let ctx = ctx.clone();
    let decode = move || {
        macro_rules! sheet {
            ($name:literal, $cols:literal, $rows:literal) => {
                Sheet::load(&ctx, $name, include_bytes!(concat!("../../../assets/stroll/", $name, ".webp")), $cols, $rows)
            };
        }
        let art = Art {
            coast: sheet!("coast", 1, 1),
            promenade: sheet!("promenade", 1, 1),
            palms: sheet!("palms", 2, 1),
            clouds: sheet!("clouds", 1, 4),
            boat: sheet!("boat", 1, 1),
            coats: sheet!("coats", 9, 3),
            limbs: sheet!("limbs", 9, 3),
            heads: sheet!("heads", 6, 1),
        };
        let _ = result.set(art);
        ctx.request_repaint();
    };
    // Headless tests dispatch clicks without waiting for a repaint.
    if cfg!(test) {
        decode();
    } else {
        std::thread::spawn(decode);
    }
    cache
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_does_not_blend_with_its_neighbour_in_the_sheet() {
        let ctx = egui::Context::default();
        let pixels = egui::ColorImage::filled([20, 60], Color32::WHITE);
        let sheet = Sheet { texture: ctx.load_texture("sheet", pixels, TextureOptions::LINEAR), cols: 2, rows: 1 };
        let cell = Rect::from_min_size(Pos2::new(0.5, 1.0 / 3.0), Vec2::new(0.5, 1.0 / 3.0));
        let uv = sheet.inside(cell);
        // The outermost samples hit the middle of the first and the last texel.
        for (at, texel) in [(uv.left() * 20.0, 10.5), (uv.right() * 20.0, 19.5), (uv.top() * 60.0, 20.5), (uv.bottom() * 60.0, 39.5)] {
            assert!((at - texel).abs() < 1e-3, "{at} instead of {texel}");
        }
    }
}
