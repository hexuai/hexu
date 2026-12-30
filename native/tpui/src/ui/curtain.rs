//! A theme change that opens outward from the pointer. The new theme is live at once; the previous
//! frame stays around the growing opening, edged by a veil of accent light.

use crate::motion;
use crate::render_cache::picture;
use crate::theme::Palette;
use egui::{
    Color32, CornerRadius, Direction, Id, LayerId, Order, Pos2, Rect, Shape, Stroke, StrokeKind,
    TextureHandle, TextureId, TextureOptions,
};
use std::cell::RefCell;
use std::sync::Arc;

#[cfg(feature = "bench")]
mod snapshot;
#[cfg(feature = "bench")]
use crate::bench::render::{CurtainPhase, profile_curtain};

const TIME: f32 = 0.34;
/// Width of the light veil along each edge of the expanding aperture.
const GLOW: f32 = 44.0;

struct Curtain {
    /// The old frame as finished triangles.
    picture: Vec<(Rect, Shape)>,
    screen: Rect,
    glyphs: Glyphs,
    /// A copy of the glyph atlas, when the new theme starts another one.
    atlas: Option<TextureHandle>,
    #[cfg(feature = "bench")]
    snapshot: Option<snapshot::Snapshot>,
    #[cfg(feature = "bench")]
    retained: Option<crate::pane::RetainedPicture>,
    #[cfg(feature = "bench")]
    tried_acceleration: bool,
    origin: Pos2,
    /// When it began to open.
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

/// A copy of the glyph atlas, if the style in effect from the next pass on starts another one.
fn old_atlas(ctx: &egui::Context) -> Option<TextureHandle> {
    let mut next = ctx.global_style().visuals.text_options;
    let image = ctx.fonts(|f| {
        next.max_texture_side = f.options().max_texture_side;
        (next != *f.options()).then(|| f.image())
    })?;
    Some(ctx.load_texture("curtain_glyphs", image, TextureOptions::LINEAR))
}

/// Computes the expanding aperture window and the 4 disjoint outer strips covering `screen \ window`.
pub(crate) fn aperture_strips(screen: Rect, origin: Pos2, open: f32) -> (Rect, [Rect; 4]) {
    let left = egui::lerp(origin.x..=screen.left() - GLOW, open);
    let right = egui::lerp(origin.x..=screen.right() + GLOW, open);
    let top = egui::lerp(origin.y..=screen.top() - GLOW, open);
    let bottom = egui::lerp(origin.y..=screen.bottom() + GLOW, open);
    let window = Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom));

    let mid_top = top.clamp(screen.top(), screen.bottom());
    let mid_bottom = bottom.clamp(mid_top, screen.bottom());
    let strips = [
        // Top band across full width
        Rect::from_min_max(screen.min, Pos2::new(screen.right(), mid_top)),
        // Bottom band across full width
        Rect::from_min_max(Pos2::new(screen.left(), mid_bottom), screen.max),
        // Left band between top and bottom bands
        Rect::from_min_max(
            Pos2::new(screen.left(), mid_top),
            Pos2::new(left.clamp(screen.left(), screen.right()), mid_bottom),
        ),
        // Right band between top and bottom bands
        Rect::from_min_max(
            Pos2::new(right.clamp(screen.left(), screen.right()), mid_top),
            Pos2::new(screen.right(), mid_bottom),
        ),
    ];
    (window, strips)
}

/// Hangs the frame that was just drawn over the ones that follow. Runs once the new theme is applied.
pub fn hang(ctx: &egui::Context) {
    #[cfg(feature = "bench")]
    {
        crate::bench::render::record_curtain_request();
        if crate::bench::render::bypass_curtain() {
            return;
        }
    }
    let screen = ctx.viewport_rect();
    let pointer = ctx.pointer_latest_pos().filter(|at| screen.contains(*at));
    let load_atlas = || old_atlas(ctx);
    let capture = || picture(ctx, screen);
    #[cfg(feature = "bench")]
    let (atlas, mut picture) = (profile_curtain(CurtainPhase::Atlas, load_atlas), profile_curtain(CurtainPhase::Capture, capture));
    #[cfg(not(feature = "bench"))]
    let (atlas, mut picture) = (load_atlas(), capture());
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
        #[cfg(feature = "bench")]
        snapshot: None,
        #[cfg(feature = "bench")]
        retained: None,
        #[cfg(feature = "bench")]
        tried_acceleration: false,
        origin: pointer.unwrap_or_else(|| screen.center()),
        since: motion::now(),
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
        let part = ((motion::now() - curtain.since) as f32 + 1.0 / 60.0) / TIME;
        let same = curtain.screen == ctx.viewport_rect()
            && (curtain.atlas.is_some() || curtain.glyphs.still_holds(&Glyphs::of(ctx)));
        if part >= 1.0 || !same || !motion::effect(motion::Effect::ThemeTransition) {
            *slot = None;
            return;
        }
        motion::keep_moving();
        #[cfg(feature = "bench")]
        crate::bench::render::record_curtain_reveal();
        let open = 1.0 - (1.0 - part).powi(3);
        let screen = curtain.screen;
        let (window, strips) = aperture_strips(screen, curtain.origin, open);
        #[cfg(feature = "bench")]
        let accelerated = {
            let same_scale = curtain.glyphs.scale == ctx.pixels_per_point();
            if same_scale && !curtain.tried_acceleration {
                curtain.tried_acceleration = true;
                profile_curtain(CurtainPhase::Upload, || {
                    if crate::bench::render::retain_curtain_mesh() {
                        curtain.retained = crate::pane::RetainedPicture::upload(ctx, &curtain.picture, screen);
                    } else if snapshot::enabled() {
                        match snapshot::Snapshot::bake(curtain) {
                            Ok(baked) => curtain.snapshot = Some(baked),
                            Err(reason) => eprintln!("Theme snapshot fallback: {reason}"),
                        }
                    }
                });
            }
            if same_scale && let Some(snapshot) = &curtain.snapshot {
                Some(snapshot.strips(screen, strips))
            } else {
                let shape = curtain.retained.as_ref().and_then(|picture| picture.clipped(ctx, strips));
                if shape.is_some() {
                    crate::bench::render::record_retained_curtain();
                }
                shape
            }
        };
        let fade = 1.0 - part;
        let light = p.accent_bright.gamma_multiply(0.32 * fade);
        let frame_stroke = Stroke::new(1.0, p.accent_bright.gamma_multiply(0.65 * fade));
        let layer = LayerId::new(Order::Debug, Id::unique("paseo_curtain"));
        let draw = || ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            #[cfg(feature = "bench")]
            if let Some(shape) = accelerated {
                crate::bench::render::record_opaque_aperture(window, &shape);
                list.add(screen, shape);
            } else {
                replay(list, &curtain.picture, strips);
            }
            #[cfg(not(feature = "bench"))]
            replay(list, &curtain.picture, strips);
            let visible_window = window.intersect(screen);
            if visible_window.is_positive() {
                let gx = GLOW.min(window.width() * 0.5);
                let gy = GLOW.min(window.height() * 0.5);
                let edges = [
                    (
                        Rect::from_min_max(
                            Pos2::new(window.left(), visible_window.top()),
                            Pos2::new(window.left() + gx, visible_window.bottom()),
                        ),
                        Direction::LeftToRight,
                    ),
                    (
                        Rect::from_min_max(
                            Pos2::new(window.right() - gx, visible_window.top()),
                            Pos2::new(window.right(), visible_window.bottom()),
                        ),
                        Direction::RightToLeft,
                    ),
                    (
                        Rect::from_min_max(
                            Pos2::new(visible_window.left(), window.top()),
                            Pos2::new(visible_window.right(), window.top() + gy),
                        ),
                        Direction::TopDown,
                    ),
                    (
                        Rect::from_min_max(
                            Pos2::new(visible_window.left(), window.bottom() - gy),
                            Pos2::new(visible_window.right(), window.bottom()),
                        ),
                        Direction::BottomUp,
                    ),
                ];
                for (edge, direction) in edges {
                    if edge.intersect(screen).is_positive() {
                        list.add(
                            visible_window,
                            Shape::gradient_rect(edge, direction, [light, Color32::TRANSPARENT]),
                        );
                    }
                }
                list.add(
                    screen,
                    Shape::rect_stroke(window, CornerRadius::same(4), frame_stroke, StrokeKind::Inside),
                );
            }
        });
        #[cfg(feature = "bench")]
        profile_curtain(CurtainPhase::Draw, draw);
        #[cfg(not(feature = "bench"))]
        draw();
    });
}

fn replay(list: &mut egui::layers::PaintList, picture: &[(Rect, Shape)], strips: [Rect; 4]) {
    for (clip, shape) in picture {
        for strip in strips {
            let clip = clip.intersect(strip);
            if clip.is_positive() {
                list.add(clip, shape.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aperture_strips_are_disjoint_and_cover_outside_window() {
        let screen = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 800.0));
        let origin = Pos2::new(300.0, 200.0);
        let (window, strips) = aperture_strips(screen, origin, 0.45);
        for i in 0..strips.len() {
            for j in i + 1..strips.len() {
                assert!(
                    !strips[i].intersect(strips[j]).is_positive(),
                    "strips {i} and {j} overlap"
                );
            }
            assert!(!strips[i].intersect(window).is_positive());
        }
        let strip_area: f32 = strips.iter().map(Rect::area).sum();
        let vis_win = window.intersect(screen);
        assert!((strip_area + vis_win.area() - screen.area()).abs() < 1.0);

        let (_, closed) = aperture_strips(screen, origin, 1.0);
        assert!(closed.iter().all(|s| !s.is_positive()));
    }
}
