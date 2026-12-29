//! Sidebar theme previews share the command palette's temporary theme.
use crate::icons::Icon;
use crate::state::{AppState, PreviewTheme};
use crate::theme::{Palette, ThemeKind, ui_font, ui_row};
use crate::ui::widgets::{paint_hover, paint_icon, paint_truncated_text};
use egui::{Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;
use std::time::Duration;

pub(super) fn show(button: &Response, right: f32, state: &mut AppState, p: &Palette) {
    let ctx = &button.ctx;
    let id = egui::Popup::default_response_id(button);
    let mut picked = None;
    let mut hovered = None;
    let mut focused = None;
    egui::Popup::menu(button)
        .anchor(Pos2::new(right, button.rect.top()))
        .align(egui::RectAlign::TOP_END)
        .align_alternatives(&[])
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(4.0)
        .show(|ui| {
            let screen = ctx.viewport_rect();
            ui.set_width(ui_row(244.0).min((screen.width() - 28.0).max(0.0)));
            ui.set_max_height((button.rect.top() - screen.top() - 24.0).max(80.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut entry = |key, name: &str, palette: Palette, selected| {
                    let auto = key == PreviewTheme::Builtin(ThemeKind::Auto);
                    let resp = theme_row(ui, p, name, &palette, auto, selected);
                    if resp.clicked() {
                        picked = Some(key);
                        ui.close();
                    } else if resp.hovered() {
                        hovered = Some(key);
                    } else if resp.has_focus() {
                        focused = Some(key);
                    }
                    if resp.gained_focus() {
                        resp.scroll_to_me(None);
                    }
                };
                for kind in ThemeKind::ALL {
                    entry(
                        PreviewTheme::Builtin(kind),
                        kind.name(),
                        Palette::for_theme(kind),
                        state.shows_theme(kind),
                    );
                }
                for (pid, output) in state.aot_plugins.loaded_outputs() {
                    if state.lists_compiled(pid) {
                        for theme in &output.themes {
                            entry(
                                PreviewTheme::Plugin(theme.id.clone()),
                                &theme.name,
                                Palette::from_plugin_theme(theme),
                                state.shows_plugin_theme(&theme.id),
                            );
                        }
                    }
                }
            });
        });

    if let Some(choice) = picked {
        match choice {
            PreviewTheme::Builtin(kind) => state.set_theme(ctx, kind),
            PreviewTheme::Plugin(id) => state.set_plugin_theme(ctx, id),
        }
    } else if !state.command_center.open {
        if !egui::Popup::is_id_open(ctx, id) {
            state.restore_theme_preview(ctx);
            return;
        }
        // Let the pointer cross several rows without triggering a theme change for each.
        if hovered.is_some() && ctx.input(|i| i.pointer.time_since_last_movement()) < 0.14 {
            ctx.request_repaint_after(Duration::from_millis(140));
            return;
        }
        match hovered.or(focused) {
            Some(PreviewTheme::Builtin(kind)) => state.preview_theme(ctx, kind),
            Some(PreviewTheme::Plugin(id)) => state.preview_plugin_theme(ctx, id),
            None => state.restore_theme_preview(ctx),
        }
    }
}

fn theme_row(ui: &mut Ui, p: &Palette, name: &str, theme: &Palette, auto: bool, selected: bool) -> Response {
    let size = Vec2::new(ui.available_width(), ui_row(40.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, name));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hot = resp.hovered() || resp.has_focus();
    paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hot);
    let cy = rect.center().y;
    let sample = Rect::from_center_size(Pos2::new(rect.left() + 40.0, cy), Vec2::new(64.0, 28.0));
    let painter = ui.painter();
    landscape(painter, sample, theme);
    if auto {
        let (left, _) = sample.split_left_right_at_fraction(0.5);
        landscape(
            &ui.painter_at(left),
            sample,
            &Palette::for_theme(ThemeKind::Light),
        );
    }
    painter.rect_stroke(sample, 5, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    let left = sample.right() + 12.0;
    paint_truncated_text(
        painter,
        left,
        cy,
        rect.right() - left - 29.0,
        name,
        ui_font(if selected { Weight::Medium } else { Weight::Regular }, 13.0),
        p.foreground,
    );
    if selected {
        paint_icon(
            ui,
            Icon::Check,
            Pos2::new(rect.right() - 15.0, cy),
            14.0,
            p.accent_bright,
        );
    }
    resp
}

/// Sky, sun and two ridges in the theme's surface and accent colours.
fn landscape(painter: &egui::Painter, rect: Rect, t: &Palette) {
    let at = |x, y| rect.min + Vec2::new(x, y);
    if let Some(g) = t.glass {
        crate::ui::glass::paint_preview_aurora(painter, rect, CornerRadius::same(5), g);
    } else {
        painter.rect_filled(rect, 5, t.surface0);
    }
    let sun = at(45.0, 11.0);
    painter.circle_filled(sun, 9.0, t.accent.gamma_multiply(0.16));
    painter.circle_filled(sun, 5.5, t.accent);
    if t.dark {
        for (x, y) in [(8., 8.), (16., 5.), (29., 10.), (56., 5.)] {
            painter.circle_filled(at(x, y), 0.7, t.foreground_muted);
        }
    }
    let mut mesh = egui::Mesh::default();
    let mut ridge = |points: &[(f32, f32)], crest: Color32, foot: Color32| {
        for (index, &(x, y)) in points.iter().enumerate() {
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(at(x, y), crest);
            let inset = (4.0 - x.min(64.0 - x)).max(0.0);
            mesh.colored_vertex(at(x, 28.0 - inset), foot);
            if index > 0 {
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i, i - 1, i + 1);
            }
        }
    };
    ridge(
        &[
            (0., 16.),
            (5., 18.),
            (18., 10.),
            (31., 18.),
            (38., 14.),
            (49., 20.),
            (60., 12.),
            (64., 14.),
        ],
        t.accent_bright,
        t.surface2,
    );
    ridge(
        &[
            (0., 21.),
            (5., 19.),
            (15., 23.),
            (28., 16.),
            (44., 23.),
            (54., 18.),
            (60., 20.),
            (64., 18.),
        ],
        t.surface3,
        t.surface_sidebar,
    );
    painter.add(egui::Shape::mesh(mesh));
    if let Some(g) = t.glass {
        crate::ui::glass::paint_glass_overlay_chrome(painter, rect, 5.0, g, 0.9);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovering_previews_after_a_pause_and_closing_restores_the_saved_theme() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        let saved = state.config.theme;
        let mut frame = |time: f64, pointer: Option<Pos2>, open| {
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(720.0, 700.0))),
                events: pointer.into_iter().map(egui::Event::PointerMoved).collect(),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let rect = Rect::from_center_size(Pos2::new(280.0, 650.0), Vec2::splat(24.0));
                let button = ui.interact(rect, ui.scope_id().with("theme"), Sense::click());
                let id = egui::Popup::default_response_id(&button);
                if open {
                    egui::Popup::open_id(&ctx, id);
                } else {
                    egui::Popup::close_id(&ctx, id);
                }
                let p = state.palette;
                show(&button, rect.right(), &mut state, &p);
            });
            output.textures_delta.clear();
            let at = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Afterburner" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            });
            assert_eq!(state.theme, saved);
            assert_eq!(state.config.theme, saved);
            (at, state.command_center.preview_theme.clone())
        };
        frame(0.0, None, true);
        let at = frame(0.1, None, true).0.expect("Afterburner in theme menu");
        assert_eq!(frame(0.2, Some(at), true).1, None);
        assert_eq!(
            frame(0.4, None, true).1,
            Some(PreviewTheme::Builtin(ThemeKind::Afterburner))
        );
        assert_eq!(frame(0.5, None, false).1, None);
    }
}
