//! A theme change that opens like a curtain. The new theme is live at once. The old one hangs over
//! it as a picture of the last frame, and parts from where the pointer is.

use crate::motion;
use crate::render_cache::picture;
use crate::theme::Palette;
use egui::{Color32, Direction, Id, LayerId, Order, Rect, Shape, TextureHandle, TextureId, TextureOptions};
use std::cell::RefCell;
use std::sync::Arc;

const TIME: f32 = 0.32;
/// Width of the light at the edge of the curtain.
const GLOW: f32 = 40.0;

struct Curtain {
    /// The old frame as finished triangles.
    picture: Vec<(Rect, Shape)>,
    screen: Rect,
    glyphs: Glyphs,
    /// A copy of the glyph atlas, when the new theme starts another one.
    atlas: Option<TextureHandle>,
    from_x: f32,
    /// Seconds since the app started when it began to open.
    since: f64,
}

/// The glyph atlas that text in the picture points into. More glyphs may join it, but once it grows
/// or starts over the picture shows the wrong ones.
struct Glyphs {
    scale: f32,
    size: [usize; 2],
    filled: f32,
}

impl Glyphs {
    fn of(ctx: &egui::Context) -> Self {
        let scale = ctx.pixels_per_point();
        ctx.fonts(|f| Self {
            scale,
            size: f.font_image_resolution(),
            filled: f.font_atlas_fill_ratio(),
        })
    }

    fn still_holds(&self, now: &Self) -> bool {
        self.scale == now.scale && self.size == now.size && self.filled <= now.filled
    }
}

thread_local! {
    static CURTAIN: RefCell<Option<Curtain>> = const { RefCell::new(None) };
}

fn seconds(ctx: &egui::Context) -> f64 {
    ctx.input(|i| i.time)
}

/// A copy of the glyph atlas, if the style in effect from the next pass on starts another one.
fn old_atlas(ctx: &egui::Context) -> Option<TextureHandle> {
    let mut next = ctx.global_style().visuals.text_options;
    let image = ctx.fonts(|f| {
        next.max_texture_side = f.options().max_texture_side;
        (next != *f.options()).then(|| f.image())
    })?;
    Some(ctx.load_texture("curtain_glyphs", image, TextureOptions::LINEAR))
}

/// Hangs the frame that was just drawn over the ones that follow. Runs once the new theme is applied.
pub fn hang(ctx: &egui::Context) {
    let screen = ctx.viewport_rect();
    let pointer = ctx.pointer_latest_pos().filter(|at| screen.contains(*at));
    let atlas = old_atlas(ctx);
    let mut picture = picture(ctx, screen);
    if let Some(atlas) = &atlas {
        for (_, shape) in &mut picture {
            if let Shape::Mesh(mesh) = shape
                && mesh.texture_id == TextureId::default()
            {
                Arc::make_mut(mesh).texture_id = atlas.id();
            }
        }
    }
    let curtain = Curtain {
        picture,
        screen,
        glyphs: Glyphs::of(ctx),
        atlas,
        from_x: pointer.map_or(screen.center().x, |at| at.x),
        since: seconds(ctx),
    };
    CURTAIN.set(Some(curtain));
}

/// Paints what is left of the curtain over everything else.
pub fn show(ctx: &egui::Context, p: &Palette) {
    CURTAIN.with_borrow_mut(|slot| {
        let Some(curtain) = slot else {
            return;
        };
        // The first frame already shows it open a little.
        let part = ((seconds(ctx) - curtain.since) as f32 + 1.0 / 60.0) / TIME;
        let same = curtain.screen == ctx.viewport_rect()
            && (curtain.atlas.is_some() || curtain.glyphs.still_holds(&Glyphs::of(ctx)));
        if part >= 1.0 || !same || !motion::is_on() {
            *slot = None;
            return;
        }
        motion::keep_moving();
        let open = 1.0 - (1.0 - part).powi(3);
        let screen = curtain.screen;
        let left = egui::lerp(curtain.from_x..=screen.left() - GLOW, open);
        let right = egui::lerp(curtain.from_x..=screen.right() + GLOW, open);
        let halves = [screen.with_max_x(left), screen.with_min_x(right)];
        let light = p.accent_bright.gamma_multiply(0.38 * (1.0 - part));
        let layer = LayerId::new(Order::Debug, Id::unique("paseo_curtain"));
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            for (clip, shape) in &curtain.picture {
                for half in halves {
                    let clip = clip.intersect(half);
                    if clip.is_positive() {
                        list.add(clip, shape.clone());
                    }
                }
            }
            let glow = GLOW.min((right - left) * 0.5);
            let edges = [
                (screen.with_min_x(left).with_max_x(left + glow), Direction::LeftToRight),
                (screen.with_max_x(right).with_min_x(right - glow), Direction::RightToLeft),
            ];
            for (edge, direction) in edges {
                let colors = [light, Color32::TRANSPARENT];
                list.add(screen, Shape::gradient_rect(edge, direction, colors));
            }
        });
    });
}
