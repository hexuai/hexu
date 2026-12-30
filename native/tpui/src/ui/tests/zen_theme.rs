//! Zen mode shows the E-ink theme and leaves the saved one alone.

use super::{key_press, quiet, raw_input, run_pass, test_ctx_and_state};
use crate::eink::PAPER;
use crate::motion;
use crate::state::{AppState, CommandScope};
use crate::theme::{Palette, ThemeKind};
use crate::ui::render_app;
use egui::{Color32, Key};

const PLUGIN: &str = "sea";
const PLUGIN_SURFACE: Color32 = Color32::from_rgb(0x12, 0x34, 0x56);

fn with_plugin(state: &mut AppState) {
    state.config.experimental_aot_plugins = true;
    let theme = serde_json::json!({
        "id": PLUGIN, "name": "Sea", "appearance": "dark", "colors": { "background": "#123456" },
    });
    state.aot_plugins.show_output("sea-theme", serde_json::json!({ "themes": [theme] }));
    assert!(state.lists_compiled("sea-theme"));
}

/// The fills of large areas in one frame that are among `known`.
fn grounds(ctx: &egui::Context, state: &mut AppState, known: &[Color32]) -> Vec<Color32> {
    let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
    out.textures_delta.clear();
    let mut seen: Vec<Color32> = out.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Rect(r) if r.rect.area() > 1e5 && known.contains(&r.fill) => Some(r.fill),
        _ => None,
    }).collect();
    seen.sort_unstable_by_key(Color32::to_array);
    seen.dedup();
    seen
}

#[test]
fn zen_mode_shows_e_ink_and_gives_back_the_theme_without_a_mixed_frame() {
    for (kind, plugin) in [
        (ThemeKind::Midnight, None),
        (ThemeKind::Light, None),
        (ThemeKind::Auto, None),
        (ThemeKind::EInk, None),
        (ThemeKind::PaseoDark, Some(PLUGIN)),
    ] {
        for animate in [true, false] {
            let (ctx, mut state) = quiet();
            state.config.animate_interface = animate;
            with_plugin(&mut state);
            state.set_theme(&ctx, kind);
            if let Some(id) = plugin {
                state.set_plugin_theme(&ctx, id.into());
            }
            for _ in 0..40 {
                run_pass(&ctx, &mut state, Vec::new());
            }
            let own = state.palette;
            assert_eq!(own.surface0 == PLUGIN_SURFACE, plugin.is_some());
            for zen in [true, false] {
                let (from, to) = if zen { (own.surface0, PAPER) } else { (PAPER, own.surface0) };
                state.toggle_zen_mode(&ctx);
                let passes = ctx.cumulative_pass_nr();
                let frames: Vec<_> = (0..5).map(|_| grounds(&ctx, &mut state, &[from, to])).collect();
                assert_eq!(ctx.cumulative_pass_nr(), passes + 5, "each frame is painted once");
                for frame in &frames {
                    assert_eq!(frame.len(), 1, "{kind:?} {plugin:?}, zen {zen}, animate {animate}: {frames:?}");
                }
                // The old theme has one whole frame to go, since a frame reads what theme it draws before
                // Zen mode takes hold. It never comes back.
                assert_eq!(frames[0], [from], "{kind:?} {plugin:?}, zen {zen}, animate {animate}");
                assert_eq!(frames[1..], vec![vec![to]; 4], "{kind:?} {plugin:?}, zen {zen}, animate {animate}");
                assert_eq!(state.config.theme, kind);
                assert_eq!(state.theme, kind);
                assert_eq!(state.config.active_plugin_theme.as_deref(), plugin);
                for _ in 0..90 {
                    run_pass(&ctx, &mut state, Vec::new());
                }
                assert!(!motion::is_moving() && !state.zen_panels.moving(zen));
            }
            assert_eq!(state.palette, own, "{kind:?} {plugin:?}");
        }
    }
}

#[test]
fn glass_and_classic_themes_come_back_whole() {
    for kind in [ThemeKind::VistaAero, ThemeKind::LiquidGlass, ThemeKind::Windows2000, ThemeKind::WinXp, ThemeKind::MacOs9] {
        let (ctx, mut state) = quiet();
        state.set_theme(&ctx, kind);
        for zen in [false, true, false] {
            state.config.zen_mode = zen;
            for _ in 0..90 {
                run_pass(&ctx, &mut state, Vec::new());
            }
            let shown = if zen { ThemeKind::EInk } else { kind };
            assert_eq!(state.palette, Palette::for_theme(shown), "{kind:?}, zen {zen}");
        }
    }
}

#[test]
fn a_window_that_starts_in_zen_mode_begins_on_paper_and_remembers_its_theme() {
    let (ctx, mut state) = test_ctx_and_state();
    state.config.zen_mode = true;
    state.sync_theme(&ctx);
    let own = Palette::for_theme(ThemeKind::PaseoDark).surface0;
    for _ in 0..3 {
        assert_eq!(grounds(&ctx, &mut state, &[own, PAPER]), [PAPER]);
    }
    // What a crash would leave on disk names the theme, and not E-ink.
    let saved = serde_json::to_value(&state.config).unwrap();
    assert_eq!((&saved["theme"], &saved["zenMode"]), (&"paseoDark".into(), &true.into()));
    state.config.zen_mode = false;
    for _ in 0..3 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    assert_eq!(state.palette.surface0, own);
}

#[test]
fn a_theme_picked_in_zen_mode_is_saved_and_shows_afterwards() {
    let (ctx, mut state) = quiet();
    with_plugin(&mut state);
    state.toggle_zen_mode(&ctx);
    for _ in 0..90 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    state.set_theme(&ctx, ThemeKind::Midnight);
    assert_eq!(state.toast.as_ref().unwrap().0, "Midnight is saved. It shows when you leave Zen mode.");
    assert!(state.shows_theme(ThemeKind::Midnight), "the menu marks what was picked");
    for _ in 0..3 {
        run_pass(&ctx, &mut state, Vec::new());
        assert_eq!(state.palette.surface0, PAPER);
    }
    state.set_plugin_theme(&ctx, PLUGIN.into());
    assert_eq!(state.toast.as_ref().unwrap().0, "Sea is saved. It shows when you leave Zen mode.");
    run_pass(&ctx, &mut state, Vec::new());
    assert_eq!(state.palette.surface0, PAPER);
    state.toast = None;
    state.toggle_zen_mode(&ctx);
    for _ in 0..90 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    assert_eq!(state.palette.surface0, PLUGIN_SURFACE);
    state.set_theme(&ctx, ThemeKind::Light);
    assert!(state.toast.is_none(), "outside Zen mode the theme shows at once");
}

#[test]
fn the_command_center_says_when_a_theme_picked_in_zen_mode_shows() {
    for zen in [true, false] {
        let (ctx, mut state) = quiet();
        with_plugin(&mut state);
        if zen {
            state.toggle_zen_mode(&ctx);
        }
        for (name, id) in [("Midnight", None), ("Sea", Some(PLUGIN))] {
            state.command_center.open_with_scope(CommandScope::Themes);
            state.command_center.query = name.into();
            for _ in 0..4 {
                run_pass(&ctx, &mut state, Vec::new());
            }
            run_pass(&ctx, &mut state, key_press(Key::Enter));
            let said = state.toast.as_ref().unwrap().0.clone();
            let expected = if zen {
                format!("{name} is saved. It shows when you leave Zen mode.")
            } else {
                format!("Theme: {name}")
            };
            assert_eq!(said, expected);
            assert_eq!(state.config.active_plugin_theme.as_deref(), id);
        }
        assert_eq!(state.config.theme, ThemeKind::Midnight);
    }
}

#[test]
fn a_theme_is_tried_out_in_color_in_zen_mode() {
    let (ctx, mut state) = quiet();
    state.toggle_zen_mode(&ctx);
    for _ in 0..90 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    assert_eq!(motion::desaturation(), 1.0);
    state.command_center.open_with_scope(CommandScope::Themes);
    state.command_center.query = "Midnight".into();
    for _ in 0..4 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    assert_eq!(state.palette, Palette::for_theme(ThemeKind::Midnight));
    assert_eq!(motion::desaturation(), 0.0);
    assert!(!motion::is_on() && state.config.zen_mode);
    assert_eq!(state.config.theme, ThemeKind::PaseoDark);
    run_pass(&ctx, &mut state, key_press(Key::Escape));
    for _ in 0..4 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    assert_eq!(state.palette, Palette::for_theme(ThemeKind::EInk));
    assert_eq!(motion::desaturation(), 1.0);
}
