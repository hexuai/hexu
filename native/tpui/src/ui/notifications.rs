use crate::icons::Icon;
use crate::state::AppState;
use crate::theme::{Palette, ui_font, ui_row};
use crate::toast::Kind;
use crate::ui::glass;
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, IconButton, TextButton, Tone, cached_no_wrap_galley, key_cap, label_at, lines_galley, paint_focus_ring, paint_hover, paint_icon,
    paint_meter, paint_spinner, paint_waiting_ring, row_galley_top,
};
use crate::{motion, win2k, winxp};
use egui::accesskit::{Live, Role};
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use fastframe_fonts::Weight;
use std::time::{Duration, Instant};

/// The widest text of a toast.
const TOAST_WIDTH: f32 = 400.0;
/// The disc of the icon with the space after it.
pub(super) const MARK: f32 = 31.0;
/// The space between two groups of a toast.
const TOAST_GAP: f32 = 12.0;
/// The space above and below the content of a toast.
pub(super) const TOAST_PAD: i8 = 9;
/// The space before the icon of a toast.
pub(super) const TOAST_LEFT: i8 = 10;

fn toast_area() -> egui::Id {
    egui::Id::unique("paseo_toast")
}

/// Where `show_toast` put the toast in this frame.
pub(super) fn toast_rect(ctx: &egui::Context, state: &AppState) -> Option<Rect> {
    state.toast.as_ref().and_then(|_| ctx.memory(|m| m.area_rect(toast_area())))
}

/// Shows the latest toast with its `pivot` at `anchor`. It stays while the pointer rests on it.
pub(super) fn show_toast(ctx: &egui::Context, state: &mut AppState, anchor: Pos2, pivot: Align2) {
    const FADE: f32 = 0.15;
    let undoable = state.toast_undo.is_some();
    // An open menu is in use, so the toast stays behind it.
    let is_behind = egui::Popup::is_any_open(ctx);
    let Some(toast) = &mut state.toast else {
        return;
    };
    let now = Instant::now();
    let place = ctx.memory(|m| m.area_rect(toast_area())).filter(|_| toast.appeared < now);
    let pointed = ctx.pointer_latest_pos().zip(place).is_some_and(|(at, place)| place.contains(at));
    if pointed && !is_behind && (toast.held || now < toast.until) {
        toast.held = true;
    } else if std::mem::take(&mut toast.held) {
        toast.until = toast.until.max(now + Duration::from_secs(2));
    }
    if !toast.held && now >= toast.until {
        state.toast = None;
        return;
    }
    let remaining = if toast.held { f32::INFINITY } else { (toast.until - now).as_secs_f32() };
    let fade_in = |since: Instant| (now.saturating_duration_since(since).as_secs_f32() / FADE).min(1.0);
    let (opacity, content) = if motion::is_on() {
        (fade_in(toast.appeared).min(remaining / FADE).min(1.0), fade_in(toast.since))
    } else {
        (1.0, 1.0)
    };
    if opacity.min(content) < 1.0 {
        ctx.request_repaint();
    } else if !toast.held {
        ctx.request_repaint_after(Duration::from_secs_f32((remaining - FADE).max(0.0)));
    }
    let p = state.palette;
    let anim_time = state.anim_time();
    let Some(toast) = &state.toast else {
        return;
    };
    let is_problem = matches!(toast.kind, Kind::Warning | Kind::Failed);
    let (icon, tone) = look(toast.kind);
    let actionable = toast.open_manager.is_some();
    let (mut undo, mut dismiss, mut open) = (false, false, false);
    egui::Area::new(toast_area())
        .order(if is_behind { egui::Order::Middle } else { egui::Order::Tooltip })
        .interactable(undoable || is_problem || actionable)
        .pivot(pivot)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            ui.set_opacity(opacity);
            let right = if undoable || is_problem { 7 } else { 14 };
            let card = show_card(ui, &p, is_problem.then_some(tone), right, |ui| {
                ui.set_opacity(opacity * (0.3 + 0.7 * content));
                // Its icon, its buttons and the space beside it take the rest.
                let half = anchor.x.min(ctx.content_rect().right() - anchor.x);
                let room = (2.0 * half - 110.0).clamp(160.0, TOAST_WIDTH);
                let title = lines_galley(ui, &toast.title, ui_font(Weight::Medium, 13.0), p.foreground, room, 4);
                let detail = (!toast.detail.is_empty()).then(|| {
                    lines_galley(ui, &toast.detail, ui_font(Weight::Regular, 12.5), p.foreground_muted, room, if actionable { 1 } else { 6 })
                });
                let done = toast.share.map(|share| format!("{}%", (share * 100.0).round()));
                // As wide as the last one, or the toast would grow while it counts.
                let percent = |text: &str| cached_no_wrap_galley(ui.painter(), text, ui_font(Weight::Regular, 12.5), p.foreground_muted);
                let count = done.as_deref().map(|text| (percent(text), percent("100%").size().x));

                let is_classic = p.classic_controls();
                let bar_height = if is_classic { 8.0 } else { 4.0 };

                let row = title.rows.first().map_or(18.0, |row| row.size.y);
                let mut text = title.size();
                if let Some(detail) = &detail {
                    text = Vec2::new(text.x.max(detail.size().x), text.y + 1.0 + detail.size().y);
                }
                if let Some((_, width)) = &count {
                    text = Vec2::new((text.x + TOAST_GAP + width).max(220.0), text.y + 5.0 + bar_height);
                }
                let button = TextButton::new(ButtonKind::Secondary, "Undo");
                let undo_width = if undoable { button.width(ui) } else { 0.0 };
                let buttons = match (undoable, is_problem) {
                    (true, _) => TOAST_GAP + undo_width,
                    (_, true) => 6.0 + 24.0,
                    _ => 0.0,
                };
                let height = if undoable { text.y.max(ui_row(CONTROL_HEIGHT) - 6.0) } else { text.y };
                let (rect, _) = ui.allocate_exact_size(Vec2::new(MARK + text.x + buttons, height), Sense::hover());
                if actionable {
                    let hit = rect + egui::Margin { left: TOAST_LEFT, right, top: TOAST_PAD, bottom: TOAST_PAD };
                    let action = ui.interact(hit, ui.scope_id().with("open_manager"), Sense::click());
                    let action = action.on_hover_cursor(egui::CursorIcon::PointingHand);
                    action.widget_info(|| egui::WidgetInfo::labeled(
                        Role::Button, ui.is_enabled(), format!("Open Manager chat. {}", toast.text()),
                    ));
                    paint_hover(ui, &p, action.id, hit, toast_radius(&p), action.contains_pointer());
                    paint_focus_ring(ui, &p, hit.shrink(3.0), &action);
                    open = action.clicked();
                }
                let left = rect.left() + MARK;
                let mut top = (rect.center().y - text.y * 0.5).round();
                let first = top + row * 0.5;

                paint_mark(ui, &p, Pos2::new(rect.left() + 11.0, first), toast.kind, icon, anim_time);
                let mut show_text = |pos, galley| {
                    if actionable {
                        ui.painter().galley(pos, galley, p.foreground);
                    } else {
                        label_at(ui, pos, galley);
                    }
                };
                let end = title.size().y;
                show_text(Pos2::new(left, top), title);
                top += end;
                if let Some(detail) = detail {
                    show_text(Pos2::new(left, top + 1.0), detail);
                }
                if let Some(((count, width), share)) = count.zip(toast.share) {
                    let at = Pos2::new(left + text.x - width, row_galley_top(ui.painter(), first, &count));
                    ui.painter().galley(at, count, p.foreground_muted);
                    let bar = Rect::from_min_size(Pos2::new(left, top + 5.0), Vec2::new(text.x, bar_height));
                    paint_meter(ui, &p, bar, share, tone.fill(&p));
                }
                if undoable {
                    let at = Rect::from_center_size(
                        Pos2::new(rect.right() - undo_width * 0.5, rect.center().y),
                        Vec2::new(undo_width, ui_row(CONTROL_HEIGHT)),
                    );
                    let mut place = ui.new_child(egui::UiBuilder::new().max_rect(at));
                    undo = button.show(&mut place, &p).clicked();
                } else if is_problem {
                    let at = Pos2::new(rect.right() - 12.0, first);
                    let id = ui.scope_id().with("dismiss");
                    dismiss = IconButton::new(Icon::X, "Dismiss").small().show_at(ui, &p, at, id).clicked();
                }
            });
            // Read out when it appears, a problem at once.
            ctx.accesskit_node_builder(card.id, |node| {
                node.set_role(if is_problem { Role::Alert } else { Role::Status });
                node.set_live(if is_problem { Live::Assertive } else { Live::Polite });
                node.set_label(toast.text());
            });
        });
    if open {
        if let Some(target) = state.toast.take().and_then(|toast| toast.open_manager) {
            state.open_manager_notice(target);
        }
    } else if dismiss {
        state.toast = None;
    }
    if undo && let Some(workspace_id) = state.toast_undo.take() {
        state.undo_archive(workspace_id);
    }
}

pub(super) fn toast_radius(p: &Palette) -> CornerRadius {
    CornerRadius::same(if p.classic_controls() { 6 } else { 10 })
}

fn look(kind: Kind) -> (Icon, Tone) {
    match kind {
        Kind::Note => (Icon::Info, Tone::Info),
        Kind::Done => (Icon::Check, Tone::Success),
        Kind::Working => (Icon::Hourglass, Tone::Info),
        Kind::Warning => (Icon::TriangleAlert, Tone::Warning),
        Kind::Failed => (Icon::CircleAlert, Tone::Danger),
    }
}

/// The edge of a card that tells of a problem.
pub(super) fn problem_tone(kind: Kind) -> Option<Tone> {
    matches!(kind, Kind::Warning | Kind::Failed).then(|| look(kind).1)
}

/// The icon of a toast on its disc, or a spinner while something runs.
pub(super) fn paint_mark(ui: &Ui, p: &Palette, center: Pos2, kind: Kind, icon: Icon, anim_time: f64) {
    let tone = look(kind).1;
    paint_disc(ui, p, center, tone);
    match kind {
        Kind::Working if motion::is_on() => paint_spinner(ui.painter(), center, 5.5, tone.color(p), anim_time),
        Kind::Working => paint_waiting_ring(ui.painter(), center, 5.5, tone.color(p)),
        _ => paint_icon(ui, icon, center, if p.classic_controls() { 16.0 } else { 14.0 }, tone.color(p)),
    }
}

/// The empty card of a toast, its edge in the color of a problem.
pub(super) fn card_frame(ui: &Ui, p: &Palette, problem: Option<Tone>) -> egui::Frame {
    // White on the page of a light theme, and raised above that of a dark one.
    let surface = if p.dark || p.glass.is_some() { p.surface2 } else { p.surface0 };
    let (fill, edge) = if p.win2k {
        // Behind a menu it would lose the look that Windows 2000 gives to the topmost layer.
        (win2k::INFO, Color32::BLACK)
    } else if p.winxp {
        (winxp::INFO, winxp::BORDER_DARK)
    } else if let Some(tone) = problem.filter(|_| !p.macos9) {
        (surface, surface.blend(tone.fill(p).gamma_multiply(0.4)))
    } else {
        (surface, surface.blend(p.border_accent))
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(toast_radius(p))
        .shadow(ui.visuals().popup_shadow)
}

/// The shine of the glass themes on the card of a toast.
pub(super) fn paint_card_glass(ui: &Ui, p: &Palette, rect: Rect) {
    if let Some(g) = p.glass {
        glass::paint_glass_overlay_chrome(ui.painter(), rect, f32::from(toast_radius(p).nw), g, 0.9);
    }
}

/// The card of a toast around `content`.
fn show_card(ui: &mut Ui, p: &Palette, problem: Option<Tone>, right: i8, content: impl FnOnce(&mut Ui)) -> Response {
    let card = card_frame(ui, p, problem)
        .inner_margin(egui::Margin { left: TOAST_LEFT, right, top: TOAST_PAD, bottom: TOAST_PAD })
        .show(ui, content)
        .response;
    paint_card_glass(ui, p, card.rect);
    card
}

/// The disc behind the icon of a toast. The classic themes have none.
fn paint_disc(ui: &Ui, p: &Palette, center: Pos2, tone: Tone) {
    if !p.classic_controls() {
        ui.painter().circle_filled(center, 11.0, tone.badge_fill(p));
    }
}

/// Shows the first keys of a shortcut while it waits for the next ones.
pub(super) fn show_chord_indicator(ctx: &egui::Context, state: &AppState, anchor: Pos2) {
    let Some(keys) = state.chord_state.pending_keys() else {
        return;
    };
    let p = state.palette;
    let toast = ctx.memory(|m| m.area_rect(toast_area())).filter(|_| state.toast.is_some());
    let pos = toast.map_or(anchor, |toast| Pos2::new(anchor.x, toast.top() - 8.0));
    egui::Area::new(egui::Id::unique("paseo_chord_indicator"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            show_card(ui, &p, None, 14, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (mark, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    paint_disc(ui, &p, mark.center(), Tone::Info);
                    let size = if p.classic_controls() { 16.0 } else { 14.0 };
                    paint_icon(ui, Icon::KeyRound, mark.center(), size, Tone::Info.color(&p));
                    key_cap(ui, &p, &keys);
                    ui.label(egui::RichText::new("Waiting for the next key").font(ui_font(Weight::Medium, 13.0)).color(p.foreground));
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toast::Toast;
    use crate::ui::tests::test_ctx_and_state;

    struct Seen {
        texts: Vec<(String, Rect)>,
        spoken: Vec<(Role, Option<Live>, String)>,
    }

    impl Seen {
        fn at(&self, text: &str) -> Rect {
            let found = self.texts.iter().find(|(shown, _)| shown == text);
            found.unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts)).1
        }
    }

    fn frame(ctx: &egui::Context, state: &mut AppState, events: Vec<egui::Event>) -> Seen {
        frame_at(ctx, state, 450.0, events)
    }

    fn frame_at(ctx: &egui::Context, state: &mut AppState, x: f32, events: Vec<egui::Event>) -> Seen {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0)));
        let input = egui::RawInput { screen_rect, events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            show_toast(ui.ctx(), state, Pos2::new(x, 500.0), Align2::CENTER_BOTTOM);
        });
        let texts = out.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.visual_bounding_rect())),
            _ => None,
        });
        let texts = texts.collect();
        let nodes = out.platform_output.accesskit_update.take().map(|update| update.nodes).unwrap_or_default();
        let spoken = nodes.iter().filter_map(|(_, node)| Some((node.role(), node.live(), node.label()?.to_owned())));
        let spoken = spoken.collect();
        out.drop_without_applying_deltas();
        Seen { texts, spoken }
    }

    #[test]
    fn manager_toast_click_opens_the_reply_and_dismisses_the_card() {
        use crate::client::{LiveItem, TurnOutcome};
        use crate::protocol::TimelineItem;
        use crate::state::{ActiveView, AgentTimeline};

        let (ctx, mut state) = test_ctx_and_state();
        ctx.enable_accesskit();
        let agent = "agent-0";
        let stamp = "2026-12-30T05:00:00Z";
        state.config.manager_pinned = true;
        state.config.manager_name = "Office".into();
        state.manager.agent_id = Some(agent.into());
        state.active_view = ActiveView::Settings;
        state.track_manager_prompt(agent, "message");
        let prompt = TimelineItem::UserMessage {
            text: "Send an update".into(),
            message_id: None,
            client_message_id: Some("message".into()),
            images: Vec::new(),
        };
        let reply = TimelineItem::AssistantMessage {
            text: "The report is ready. I checked it twice.".into(),
            message_id: Some("reply".into()),
        };
        for item in [prompt, reply.clone()] {
            state.observe_manager_timeline(agent, &LiveItem::new(item, stamp.into(), None));
        }
        let mut timeline = AgentTimeline::new(agent);
        timeline.loaded = true;
        timeline.push_item(reply, stamp, Some(1));
        let row = timeline.rows[0].id;
        timeline.push_item(TimelineItem::AssistantMessage {
            text: "This later message should stay below the target.".into(),
            message_id: Some("later".into()),
        }, stamp, Some(2));
        state.timelines.insert(agent.into(), timeline);
        let input = egui::RawInput { focused: true, ..Default::default() };
        ctx.run_ui(input, |ui| state.manager_turn_ended(ui.ctx(), agent, TurnOutcome::Completed))
            .drop_without_applying_deltas();

        frame(&ctx, &mut state, vec![]);
        let seen = frame(&ctx, &mut state, vec![]);
        seen.at("Office replied");
        // All of the card reacts, up to its edge.
        let pos = ctx.memory(|m| m.area_rect(toast_area())).unwrap().left_top() + Vec2::new(12.0, 4.0);
        assert!(seen.spoken.iter().any(|(role, _, label)| {
            *role == Role::Button && label == "Open Manager chat. Office replied: The report is ready"
        }));
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut state, vec![egui::Event::PointerMoved(pos), click(true)]);
        frame(&ctx, &mut state, vec![click(false)]);
        assert!(state.toast.is_none());
        assert_eq!(state.active_view, ActiveView::Conversation);
        assert_eq!(state.selected_agent_id.as_deref(), Some(agent));
        assert_eq!(state.pending_timeline_jump, Some((agent.into(), row)));
    }

    fn run_out(state: &mut AppState) {
        state.toast.as_mut().unwrap().until = Instant::now();
    }

    #[test]
    fn a_problem_is_read_out_with_its_reason_and_can_be_dismissed() {
        let (ctx, mut state) = test_ctx_and_state();
        ctx.enable_accesskit();
        state.show_toast(Toast::failed("Project not removed").detail("the folder is busy"));
        frame(&ctx, &mut state, vec![]);
        let seen = frame(&ctx, &mut state, vec![]);
        let (title, detail) = (seen.at("Project not removed"), seen.at("The folder is busy"));
        assert!(title.bottom() <= detail.top() + 3.0 && (title.left() - detail.left()).abs() < 2.0, "{title:?} {detail:?}");
        let text = "Project not removed: The folder is busy".to_owned();
        assert!(seen.spoken.contains(&(Role::Alert, Some(Live::Assertive), text)), "{:?}", seen.spoken);

        let place = ctx.memory(|m| m.area_rect(toast_area())).unwrap();
        let close = Pos2::new(place.right() - 19.0, title.center().y);
        let button = |pressed| egui::Event::PointerButton {
            pos: close,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut state, vec![egui::Event::PointerMoved(close), button(true)]);
        frame(&ctx, &mut state, vec![button(false)]);
        assert!(state.toast.is_none());
    }

    #[test]
    fn a_toast_stays_while_the_pointer_rests_on_it() {
        let (ctx, mut state) = test_ctx_and_state();
        state.show_toast(Toast::done("Copied link"));
        frame(&ctx, &mut state, vec![]);
        let at = frame(&ctx, &mut state, vec![]).at("Copied link").center();
        frame(&ctx, &mut state, vec![egui::Event::PointerMoved(at)]);
        run_out(&mut state);
        frame(&ctx, &mut state, vec![]);
        assert!(state.toast.is_some());

        // It does not go at once when the pointer leaves.
        frame(&ctx, &mut state, vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))]);
        assert!(state.toast.is_some());
        run_out(&mut state);
        frame(&ctx, &mut state, vec![]);
        assert!(state.toast.is_none());
    }

    #[test]
    fn a_toast_keeps_its_width_while_it_counts() {
        let (ctx, mut state) = test_ctx_and_state();
        let mut width = |share| {
            state.show_toast(Toast::working("Uploading a-long-name-of-a-picture.png").share(share));
            frame(&ctx, &mut state, vec![]);
            frame(&ctx, &mut state, vec![]).at(&format!("{}%", share * 100.0));
            ctx.memory(|m| m.area_rect(toast_area())).unwrap().width()
        };
        assert_eq!(width(0.04), width(1.0));
    }

    #[test]
    fn a_long_reason_wraps_and_is_cut() {
        let (ctx, mut state) = test_ctx_and_state();
        state.show_toast(Toast::failed("Workspace not archived").detail("some words of a reason ".repeat(80)));
        frame(&ctx, &mut state, vec![]);
        frame(&ctx, &mut state, vec![]);
        let place = ctx.memory(|m| m.area_rect(toast_area())).unwrap();
        assert!(place.width() <= TOAST_WIDTH + 80.0 && place.height() < 160.0, "{place:?}");
    }

    #[test]
    fn a_toast_keeps_away_from_a_near_edge_of_the_window() {
        let (ctx, mut state) = test_ctx_and_state();
        state.show_toast(Toast::failed("Workspace not archived").detail("some words of a reason ".repeat(80)));
        for x in [160.0, 740.0] {
            frame_at(&ctx, &mut state, x, vec![]);
            frame_at(&ctx, &mut state, x, vec![]);
            let place = ctx.memory(|m| m.area_rect(toast_area())).unwrap();
            assert!(place.left() >= 8.0 && place.right() <= 892.0, "{place:?}");
        }
    }
}
