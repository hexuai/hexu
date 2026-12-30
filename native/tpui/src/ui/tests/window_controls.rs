use super::{
    click_at, press_with, quiet, raw_input, run_pass, shapes_and_page, test_ctx_and_state,
};
use crate::motion;
use crate::state::{ActiveView, AppState};
use crate::theme;
use crate::ui::sidebar::BAR_HEIGHT;
use crate::ui::{render_app, titlebar};
use egui::{Color32, Key, Modifiers, Pos2, Rect, Vec2};
use std::time::Duration;

#[test]
fn zen_mode_holds_a_busy_window_still_and_leaves_the_settings_alone() {
    type Drawn = Vec<(Rect, Vec<(Pos2, Color32)>)>;
    let (ctx, mut state) = test_ctx_and_state();
    state.config.show_cpu_use = false;
    state.frame_stats.show_hud = false;
    assert!(state.has_any_running_agent());
    let mut time = 100.0;
    let mut frame = |state: &mut AppState| -> (Drawn, Duration) {
        time += 0.1;
        let input = egui::RawInput { time: Some(time), ..raw_input(Vec::new()) };
        let mut out = ctx.run_ui(input, |ui| render_app(ui, state));
        out.textures_delta.clear();
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        let drawn = ctx.tessellate(out.shapes, out.pixels_per_point).into_iter().filter_map(|p| match p.primitive {
            egui::epaint::Primitive::Mesh(m) => {
                Some((p.clip_rect, m.vertices.iter().map(|v| (v.pos, v.color)).collect()))
            }
            _ => None,
        });
        (drawn.collect(), delay)
    };
    // A second that passes on the wall clock changes how long the agent has been at it, which slow
    // frames meet often. What moves differs in every pair.
    let mut is_still = |state: &mut AppState| {
        for _ in 0..40 {
            frame(state);
        }
        (0..20).any(|_| {
            let ((before, _), (after, delay)) = (frame(state), frame(state));
            before == after && delay > Duration::from_millis(33)
        })
    };
    assert!(!is_still(&mut state), "a spinner turns");
    state.config.zen_mode = true;
    assert!(is_still(&mut state));
    assert!(!motion::is_on() && state.config.animate_interface);
    assert!(state.vibe.is_potato());
    assert!(!ctx.global_style().visuals.text_cursor.blink);
    // A theme sets the style anew.
    state.set_theme(&ctx, theme::ThemeKind::Midnight);
    assert!(is_still(&mut state));
    assert!(!ctx.global_style().visuals.text_cursor.blink);
    state.config.zen_mode = false;
    assert!(!is_still(&mut state));
    assert!(motion::is_on() && !state.vibe.is_potato());
    assert!(ctx.global_style().visuals.text_cursor.blink);
}

#[test]
fn a_key_and_a_button_turn_zen_mode_on_and_off() {
    let (ctx, mut state) = quiet();
    ctx.enable_accesskit();
    let button = |state: &mut AppState, name: &str| {
        state.changes.everything();
        let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.take().expect("accessible names");
        let at = update.nodes.iter().find(|(_, node)| node.label().is_some_and(|label| label.starts_with(name)));
        let rect = at.unwrap_or_else(|| panic!("no button {name}")).1.bounds().expect("its place");
        Pos2::new((rect.x0 + rect.x1) as f32 * 0.5, (rect.y0 + rect.y1) as f32 * 0.5)
    };
    let on = button(&mut state, "Zen mode");
    click_at(&ctx, &mut state, on);
    assert!(state.config.zen_mode);
    let off = button(&mut state, "Leave Zen mode");
    assert_eq!(on, off, "the button stays in its place");
    click_at(&ctx, &mut state, off);
    assert!(!state.config.zen_mode);

    let keys = || press_with(Key::H, Modifiers::COMMAND | Modifiers::SHIFT);
    run_pass(&ctx, &mut state, keys());
    assert!(state.config.zen_mode);
    state.enter_vibe_mode(&ctx);
    run_pass(&ctx, &mut state, keys());
    assert!(!state.config.zen_mode && state.vibe.active, "it works in Vibe mode too");
}

#[test]
fn zen_and_vibe_buttons_render_in_sidebar_footer_and_morph_vibe_in_place() {
    let (ctx, mut state) = quiet();
    state.config.animate_interface = false;
    ctx.enable_accesskit();

    let buttons_matching = |state: &mut AppState, prefix: &str| -> Vec<(String, Rect)> {
        state.changes.everything();
        let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.take().expect("accessible names");
        update
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                let label = node.label()?;
                let rect = node.bounds()?;
                label.starts_with(prefix).then(|| {
                    (
                        label.to_owned(),
                        Rect::from_min_max(
                            Pos2::new(rect.x0 as f32, rect.y0 as f32),
                            Pos2::new(rect.x1 as f32, rect.y1 as f32),
                        ),
                    )
                })
            })
            .collect()
    };

    let bar_top = titlebar::top_offset(&state);
    let inset = if titlebar::is_active(&state) { titlebar::RESIZE_BORDER } else { 0.0 };
    let sidebar_right = inset + state.left_sidebar_width;

    // With sidebar visible, both Zen and Vibe sit in the bottom-left sidebar footer, not the top bar.
    let zen_btns = buttons_matching(&mut state, "Zen mode");
    assert_eq!(zen_btns.len(), 1, "expected exactly one Zen button: {zen_btns:?}");
    let zen_rect = zen_btns[0].1;
    assert!(
        zen_rect.right() <= sidebar_right && zen_rect.top() > 750.0,
        "Zen button should be in bottom-left sidebar footer: {zen_rect:?}"
    );
    assert!(zen_rect.top() > bar_top + BAR_HEIGHT, "Zen button must not be in top bar");

    let vibe_btns = buttons_matching(&mut state, "Vibe mode");
    assert_eq!(vibe_btns.len(), 1, "expected exactly one Vibe button: {vibe_btns:?}");
    let vibe_rect = vibe_btns[0].1;
    assert!(
        vibe_rect.right() <= sidebar_right && vibe_rect.top() > 750.0,
        "Vibe button should be in bottom-left sidebar footer: {vibe_rect:?}"
    );
    assert!(vibe_rect.top() > bar_top + BAR_HEIGHT, "Vibe button must not be in top bar");

    // Clicking the footer Vibe button enters Vibe mode; minimizing morphs it in-place without duplication.
    click_at(&ctx, &mut state, vibe_rect.center());
    assert!(state.vibe.active);
    state.minimize_vibe_mode(&ctx);
    assert!(state.vibe.minimized);

    let min_vibe_btns = buttons_matching(&mut state, "Vibe mode");
    assert_eq!(
        min_vibe_btns.len(),
        1,
        "minimized Vibe orb must replace the static footer Vibe button without duplication: {min_vibe_btns:?}"
    );
    assert!(
        min_vibe_btns[0].0.starts_with("Vibe mode minimized"),
        "expected minimized dock orb label, got {:?}",
        min_vibe_btns[0].0
    );
    assert_eq!(
        min_vibe_btns[0].1.center(),
        vibe_rect.center(),
        "minimized Vibe orb should occupy the exact same footer slot"
    );

    // Exiting Vibe mode restores the static footer Vibe button in the same slot.
    state.exit_vibe_mode(&ctx);
    let restored_vibe_btns = buttons_matching(&mut state, "Vibe mode");
    assert_eq!(restored_vibe_btns.len(), 1);
    assert_eq!(restored_vibe_btns[0].1.center(), vibe_rect.center());

    // At minimum sidebar width (220 pt) with YOLO on, all 8 footer controls stay non-overlapping.
    state.left_sidebar_width = 220.0;
    let prefixes = [
        "Help and diagnostics",
        "Zen mode",
        "Vibe mode",
        "YOLO mode",
        "Restart",
        "Refresh",
        "Theme",
        "Settings",
    ];
    let rects: Vec<(&str, Rect)> = prefixes
        .iter()
        .map(|prefix| {
            let found = buttons_matching(&mut state, prefix);
            assert_eq!(found.len(), 1, "expected one footer button for {prefix}: {found:?}");
            (*prefix, found[0].1)
        })
        .collect();
    for pair in rects.windows(2) {
        assert!(
            pair[0].1.right() <= pair[1].1.left() + 0.5,
            "footer button {} ({:?}) overlaps {} ({:?}) at 220 pt sidebar width",
            pair[0].0,
            pair[0].1,
            pair[1].0,
            pair[1].1,
        );
    }
}

#[test]
fn zen_and_vibe_fall_back_to_top_bar_when_sidebar_is_hidden() {
    let (ctx, mut state) = quiet();
    state.config.animate_interface = false;
    state.show_left_sidebar = false;
    ctx.enable_accesskit();

    let buttons_matching = |state: &mut AppState, prefix: &str| -> Vec<(String, Rect)> {
        state.changes.everything();
        let mut out = ctx.run_ui(raw_input(Vec::new()), |ui| render_app(ui, state));
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.take().expect("accessible names");
        update
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                let label = node.label()?;
                let rect = node.bounds()?;
                label.starts_with(prefix).then(|| {
                    (
                        label.to_owned(),
                        Rect::from_min_max(
                            Pos2::new(rect.x0 as f32, rect.y0 as f32),
                            Pos2::new(rect.x1 as f32, rect.y1 as f32),
                        ),
                    )
                })
            })
            .collect()
    };

    let bar_top = titlebar::top_offset(&state);

    let zen_btns = buttons_matching(&mut state, "Zen mode");
    assert_eq!(zen_btns.len(), 1, "expected fallback Zen button in top bar: {zen_btns:?}");
    assert!(
        zen_btns[0].1.top() >= bar_top && zen_btns[0].1.bottom() <= bar_top + BAR_HEIGHT + 4.0,
        "fallback Zen button should be in top bar: {:?}",
        zen_btns[0].1
    );
    click_at(&ctx, &mut state, zen_btns[0].1.center());
    assert!(state.config.zen_mode);
    click_at(&ctx, &mut state, zen_btns[0].1.center());
    assert!(!state.config.zen_mode);

    let vibe_btns = buttons_matching(&mut state, "Vibe mode");
    assert_eq!(vibe_btns.len(), 1, "expected fallback Vibe button in top bar: {vibe_btns:?}");
    let vibe_rect = vibe_btns[0].1;
    assert!(
        vibe_rect.top() >= bar_top && vibe_rect.bottom() <= bar_top + BAR_HEIGHT + 4.0,
        "fallback Vibe button should be in top bar: {vibe_rect:?}"
    );

    // Minimizing Vibe while sidebar is hidden replaces the top-bar Vibe button with the dock orb in-place.
    state.enter_vibe_mode(&ctx);
    state.minimize_vibe_mode(&ctx);
    let min_vibe_btns = buttons_matching(&mut state, "Vibe mode");
    assert_eq!(
        min_vibe_btns.len(),
        1,
        "minimized Vibe orb must replace fallback top-bar Vibe button without duplication: {min_vibe_btns:?}"
    );
    assert!(min_vibe_btns[0].0.starts_with("Vibe mode minimized"));
    assert_eq!(min_vibe_btns[0].1.center(), vibe_rect.center());
}

#[test]
fn top_bar_overview_toggle_works_with_wide_content_width() {
    let (ctx, mut state) = quiet();
    state.config.content_width = crate::config::ContentWidthPreset::Wide;
    state.config.show_overview = true;
    ctx.enable_accesskit();

    let find_top_bar_button = |state: &mut AppState, width: f32, name: &str| {
        state.changes.everything();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 820.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| render_app(ui, state));
        out.textures_delta.clear();
        let bar_top = titlebar::top_offset(state);
        let update = out.platform_output.accesskit_update.take().expect("accessible names");
        update.nodes.iter().find_map(|(_, node)| {
            let matches = node.label().is_some_and(|label| label == name);
            let rect = node.bounds()?;
            (matches && rect.y0 as f32 >= bar_top && rect.y1 as f32 <= bar_top + BAR_HEIGHT + 4.0)
                .then(|| Pos2::new((rect.x0 + rect.x1) as f32 * 0.5, (rect.y0 + rect.y1) as f32 * 0.5))
        })
    };

    let hide_pos = find_top_bar_button(&mut state, 1280.0, "Hide overview")
        .expect("top-bar Hide overview button should render with Wide content width");
    click_at(&ctx, &mut state, hide_pos);
    assert!(!state.config.show_overview, "clicking Hide overview should disable show_overview");

    let show_pos = find_top_bar_button(&mut state, 1280.0, "Show overview")
        .expect("top-bar Show overview button should render when overview is hidden");
    assert_eq!(hide_pos, show_pos, "overview toggle button should stay in place");
    click_at(&ctx, &mut state, show_pos);
    assert!(state.config.show_overview, "clicking Show overview should re-enable show_overview");

    // Beside the explorer there is no room, so it opens over the conversation when asked.
    state.show_right_explorer = true;
    for _ in 0..40 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    let over_pos = find_top_bar_button(&mut state, 1280.0, "Show overview")
        .expect("the card waits in a narrow view");
    click_at(&ctx, &mut state, over_pos);
    assert!(state.overview_over && state.config.show_overview);
    let close_pos = find_top_bar_button(&mut state, 1280.0, "Hide overview").expect("it closes again");
    click_at(&ctx, &mut state, close_pos);
    assert!(!state.overview_over && state.config.show_overview, "the setting stays");

    // On tiny viewports below the minimum width, the top-bar button hides cleanly.
    state.show_left_sidebar = false;
    state.show_right_explorer = false;
    assert!(
        find_top_bar_button(&mut state, 340.0, "Hide overview").is_none(),
        "overview toggle button should hide below minimum viewport width"
    );
}

fn tasks_position(ctx: &egui::Context, state: &mut AppState) -> Pos2 {
    let (shapes, _) = shapes_and_page(state, ctx);
    shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(t) if t.galley.text() == "Tasks" => Some(t.pos + Vec2::new(8.0, 6.0)),
        _ => None,
    }).expect("Tasks in expanded Tools")
}

#[test]
fn click_without_prior_move_lands_after_idle_passes() {
    let (ctx, mut state) = test_ctx_and_state();
    state.tools_open = true;
    // Run several idle passes while an agent is running.
    for _ in 0..4 {
        run_pass(&ctx, &mut state, Vec::new());
    }
    assert_eq!(state.active_view, ActiveView::Conversation);

    // Press and release directly on the sidebar "Tasks" nav row (no PointerMoved first).
    let tasks_pos = tasks_position(&ctx, &mut state);
    run_pass(
        &ctx,
        &mut state,
        vec![egui::Event::PointerButton {
            pos: tasks_pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
    );
    run_pass(
        &ctx,
        &mut state,
        vec![egui::Event::PointerButton {
            pos: tasks_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert_eq!(
        state.active_view,
        ActiveView::BetterPaseoTasks,
        "click without prior move must land after idle passes"
    );
}

#[test]
fn a_slow_frame_between_press_and_release_keeps_the_click() {
    let (ctx, mut state) = test_ctx_and_state();
    state.tools_open = true;
    run_pass(&ctx, &mut state, Vec::new());
    let tasks_pos = tasks_position(&ctx, &mut state);
    for (time, pressed) in [(1.0, true), (4.0, false)] {
        let mut input = raw_input(vec![egui::Event::PointerButton {
            pos: tasks_pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
        input.time = Some(time);
        let mut out = ctx.run_ui(input, |ui| render_app(ui, &mut state));
        out.textures_delta.clear();
    }
    assert_eq!(state.active_view, ActiveView::BetterPaseoTasks);
}
