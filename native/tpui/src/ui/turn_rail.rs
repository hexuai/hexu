//! Interactive conversation turn rail and live scrubber.
//!
//! Draws proportional tick marks for each user turn along the margin of a scrollable
//! conversation, highlighting active, error, and running turns. Hovering magnifies nearby
//! ticks in a cosine wave and shows a floating turn preview card; clicking springs smoothly
//! to that turn and dragging scrubs live.

use crate::markdown::CachedMarkdown;
use crate::motion;
use crate::pane::{self, Pane};
use crate::state::{TimelineRow, TimelineRowKind, plural};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    FxHasher, cached_no_wrap_galley, paint_cached_text, paint_truncated_text, single_line_summary,
};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, LayerId, Order, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};
use fastframe_fonts::Weight;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};

const RAIL_HIT_W: f32 = 28.0;
/// The empty space beside the conversation that the rail needs.
pub const MARGIN: f32 = RAIL_HIT_W + 12.0;
const TICK_IDLE_W: f32 = 8.0;
const TICK_ACTIVE_W: f32 = 15.0;
const TICK_MAX_W: f32 = 21.0;
const TICK_H: f32 = 2.0;
const WAVE_RADIUS: f32 = 42.0;
const MIN_RAIL_H: f32 = 96.0;
const MAX_RAIL_H: f32 = 400.0;
const PREVIEW_W: f32 = 256.0;
const PREVIEW_GAP: f32 = 14.0;
const PREVIEW_TEXT_LIMIT: usize = 256;
const SPRING_TAU: f32 = 0.052;
const SPRING_STOP: f32 = 0.4;

/// Which side of the conversation viewport the rail sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailSide {
    Right,
    Left,
}

#[derive(Clone, Debug)]
struct TurnMark<'a> {
    number: usize,
    y_start: f32,
    frac: f32,
    prompt: &'a str,
    answer: Option<&'a CachedMarkdown>,
    time: &'a str,
    tools: usize,
    has_error: bool,
    running: bool,
}

/// What is painted of a turn.
#[derive(Clone, Copy, Debug)]
struct Tick {
    rect: Rect,
    radius: u8,
    color: Color32,
    pulses: bool,
}

impl Tick {
    fn paint(self, painter: &egui::Painter, anim_time: f64) {
        let Self { rect, radius, color, pulses } = self;
        let radius = CornerRadius::same(radius);
        if pulses {
            pane::moving(painter, rect, anim_time, move |painter, time| {
                let strength = 0.65 + 0.35 * ((time * 3.0) as f32).sin();
                painter.rect_filled(rect, radius, color.gamma_multiply(strength));
            });
        } else {
            painter.rect_filled(rect, radius, color);
        }
    }
}

fn look_of(ticks: &[Tick]) -> u64 {
    let mut look = FxHasher::default();
    for Tick { rect, radius, color, pulses } in ticks {
        let sides = [rect.left(), rect.top(), rect.right(), rect.bottom()].map(f32::to_bits);
        (sides, radius, color, pulses).hash(&mut look);
    }
    look.finish()
}

#[derive(Default)]
struct RailState {
    /// Active smooth spring jump: `(scroll_id, target_y, vel, last_time)`.
    jump: Option<(Id, f32, f32, f64)>,
    /// Smoothed hover expansion (0..1) per rail id.
    hover_t: Vec<(Id, f32, f64)>,
}

thread_local! {
    static RAIL_STATE: RefCell<RailState> = RefCell::default();
}

/// Extracts user turns with their proportional vertical positions and summary metadata.
fn collect_turns<'a>(rows: &'a [TimelineRow], running: bool, content_h: f32) -> Vec<TurnMark<'a>> {
    let mut turns: Vec<TurnMark<'a>> = Vec::new();
    let mut y = 20.0_f32;
    for row in rows {
        let h = if row.last_height > 4.0 {
            row.last_height
        } else {
            estimated_height(&row.kind)
        };
        match &row.kind {
            TimelineRowKind::User { text, .. } => {
                turns.push(TurnMark {
                    number: turns.len() + 1,
                    y_start: y,
                    frac: 0.0,
                    prompt: text,
                    answer: None,
                    time: row.time.as_str(),
                    tools: 0,
                    has_error: false,
                    running: false,
                });
            }
            TimelineRowKind::Assistant { md, .. } => {
                if let Some(last) = turns.last_mut()
                    && !md.source.trim_start().is_empty()
                {
                    last.answer = Some(md);
                }
            }
            TimelineRowKind::ToolCall { status, error, .. } => {
                if let Some(last) = turns.last_mut() {
                    last.tools += 1;
                    if status == "failed" || error.is_some() {
                        last.has_error = true;
                    }
                }
            }
            TimelineRowKind::Error { .. } => {
                if let Some(last) = turns.last_mut() {
                    last.has_error = true;
                }
            }
            _ => {}
        }
        y += h + 10.0;
    }
    if running && let Some(last) = turns.last_mut() {
        last.running = true;
    }
    let scale_h = y.max(content_h).max(1.0);
    let denom = (scale_h - 40.0).max(1.0);
    for t in &mut turns {
        t.frac = ((t.y_start - 20.0) / denom).clamp(0.0, 1.0);
    }
    turns
}

fn estimated_height(kind: &TimelineRowKind) -> f32 {
    match kind {
        TimelineRowKind::User { .. } => 56.0,
        TimelineRowKind::Assistant { .. } => 96.0,
        TimelineRowKind::ToolCall { .. } => 28.0,
        TimelineRowKind::Reasoning { .. } => 36.0,
        TimelineRowKind::Todo { .. } => 64.0,
        _ => 32.0,
    }
}

fn first_preview_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Message")
}

fn answer_preview(md: &CachedMarkdown) -> String {
    let excerpt = md.excerpt(PREVIEW_TEXT_LIMIT);
    if !excerpt.trim().is_empty() {
        return single_line_summary(&excerpt, PREVIEW_TEXT_LIMIT);
    }
    md.source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("```") && !line.starts_with("~~~"))
        .map_or_else(
            || "Answer".into(),
            |line| single_line_summary(line, PREVIEW_TEXT_LIMIT),
        )
}

/// Returns the index of the turn currently anchored near the top of the viewport.
fn active_turn_index(turns: &[TurnMark<'_>], scroll_y: f32, view_h: f32, content_h: f32) -> usize {
    if turns.is_empty() {
        return 0;
    }
    let max_scroll = (content_h - view_h).max(1.0);
    // At the very bottom of the conversation, highlight the final turn.
    if max_scroll - scroll_y <= 36.0 {
        return turns.len() - 1;
    }
    let anchor_frac = ((scroll_y + view_h * 0.18) / content_h.max(1.0)).clamp(0.0, 1.0);
    let mut best = 0;
    for (i, t) in turns.iter().enumerate() {
        if t.frac <= anchor_frac + 0.015 {
            best = i;
        } else {
            break;
        }
    }
    best
}

/// Smooth cosine magnification factor in `0..=1` based on vertical distance from pointer.
#[inline]
fn wave_boost(dy: f32) -> f32 {
    let d = dy.abs();
    if d >= WAVE_RADIUS {
        return 0.0;
    }
    0.5 * (1.0 + (std::f32::consts::PI * d / WAVE_RADIUS).cos())
}

/// Renders the conversation turn rail and applies click/drag/spring scroll navigation.
/// Returns `Some(new_offset_y)` when the rail updated the scroll offset this frame.
#[allow(clippy::too_many_arguments)]
pub fn show_turn_rail(
    ui: &mut Ui,
    p: &Palette,
    scroll_id: Id,
    rows: &[TimelineRow],
    view: Rect,
    content_h: f32,
    scroll_y: f32,
    running: bool,
    side: RailSide,
    anim_time: f64,
) -> Option<f32> {
    let max_scroll = content_h - view.height();
    if max_scroll <= 48.0 || view.height() < 180.0 {
        clear_jump(scroll_id);
        return None;
    }

    let turns = collect_turns(rows, running, content_h);
    if turns.len() < 2 {
        clear_jump(scroll_id);
        return None;
    }

    // Advance any in-flight click spring unless user scrolled manually.
    let mut applied_offset = step_spring_jump(ui, scroll_id, scroll_y, max_scroll);

    let rail_h = (view.height() - 72.0).clamp(MIN_RAIL_H, MAX_RAIL_H);
    let rail_top = (view.center().y - rail_h * 0.5).round();
    let rail_bottom = rail_top + rail_h;
    let rail_rect = match side {
        RailSide::Right => Rect::from_min_max(
            Pos2::new(view.right() - RAIL_HIT_W - 8.0, rail_top),
            Pos2::new(view.right() - 8.0, rail_bottom),
        ),
        RailSide::Left => Rect::from_min_max(
            Pos2::new(view.left() + 8.0, rail_top),
            Pos2::new(view.left() + 8.0 + RAIL_HIT_W, rail_bottom),
        ),
    };

    let rail_id = scroll_id.with("turn_rail");
    let resp = ui.interact(rail_rect, rail_id, Sense::click_and_drag());
    crate::render_cache::record_widget(&resp);

    let interacting = resp.hovered() || resp.dragged();
    if interacting {
        // The preview is on a layer of its own, and the ticks follow the pointer.
        pane::stays_live();
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    // Smooth hover expansion factor (0 at rest -> 1 when hovered/dragged).
    let now = motion::now();
    let hover_t = step_hover(rail_id, interacting, now);
    if hover_t > 0.0 && hover_t < 1.0 {
        motion::keep_moving();
    }

    // Compute tick Y coordinates with clean minimum spacing.
    let tick_ys = layout_tick_ys(&turns, rail_top + 6.0, rail_bottom - 6.0);
    let current_y = applied_offset.unwrap_or(scroll_y);
    let active_idx = active_turn_index(&turns, current_y, view.height(), content_h);

    let pointer_y = resp
        .interact_pointer_pos()
        .or_else(|| resp.hover_pos())
        .map(|pos| pos.y.clamp(rail_top, rail_bottom));

    // Find closest turn to pointer when hovering or dragging.
    let hovered_idx = pointer_y.map(|py| {
        tick_ys
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (**a - py).abs().total_cmp(&(**b - py).abs()))
            .map_or(active_idx, |(i, _)| i)
    });

    // Click springs to the hovered turn; drag scrubs live 1:1.
    if resp.dragged()
        && let Some(py) = pointer_y
    {
        clear_jump(scroll_id);
        let frac = ((py - (rail_top + 6.0)) / (rail_h - 12.0).max(1.0)).clamp(0.0, 1.0);
        let target = (frac * max_scroll).clamp(0.0, max_scroll);
        applied_offset = Some(target);
    } else if resp.clicked()
        && let Some(idx) = hovered_idx
    {
        let target = turn_target_scroll(&turns[idx], content_h, max_scroll);
        if motion::is_on() {
            start_jump(scroll_id, target, now);
            motion::keep_moving();
            ui.ctx().request_repaint();
        } else {
            applied_offset = Some(target);
        }
    }

    let anchor_x = match side {
        RailSide::Right => rail_rect.right() - 2.0,
        RailSide::Left => rail_rect.left() + 2.0,
    };

    // Each turn tick, with smooth cosine-wave magnification around pointer_y.
    let mut ticks = Vec::new();
    let mut last_drawn_y = f32::NEG_INFINITY;
    for (i, turn) in turns.iter().enumerate() {
        let ty = tick_ys[i];
        let is_active = i == active_idx;
        let is_hovered = hovered_idx == Some(i) && interacting;
        let must_draw = is_active || is_hovered || turn.has_error || i == 0 || i + 1 == turns.len();
        if !must_draw && (ty - last_drawn_y).abs() < 4.0 {
            continue;
        }
        last_drawn_y = ty;

        let boost = pointer_y.map_or(0.0, |py| wave_boost(ty - py)) * hover_t;
        let base_w = if is_active { TICK_ACTIVE_W } else { TICK_IDLE_W };
        let w = (base_w + (TICK_MAX_W - base_w) * boost).round();
        let h = if is_hovered {
            TICK_H + 1.0
        } else if is_active {
            TICK_H + 0.5
        } else {
            TICK_H
        };

        let color = if is_hovered {
            p.accent_bright
        } else if turn.has_error {
            p.status_danger.gamma_multiply(if is_active { 0.95 } else { 0.72 + 0.23 * hover_t })
        } else if turn.running {
            p.dot_running
        } else if is_active {
            p.accent_bright.gamma_multiply(0.92)
        } else {
            p.foreground_extra_muted.gamma_multiply(0.42 + 0.36 * boost + 0.14 * hover_t)
        };

        let tick_rect = match side {
            RailSide::Right => Rect::from_min_max(
                Pos2::new(anchor_x - w, ty - h * 0.5),
                Pos2::new(anchor_x, ty + h * 0.5),
            ),
            RailSide::Left => Rect::from_min_max(
                Pos2::new(anchor_x, ty - h * 0.5),
                Pos2::new(anchor_x + w, ty + h * 0.5),
            ),
        };
        let pulses = turn.running && !turn.has_error && !is_hovered;
        if is_active || is_hovered {
            let glow = color.gamma_multiply(if is_hovered { 0.22 } else { 0.14 });
            ticks.push(Tick { rect: tick_rect.expand(1.5), radius: 3, color: glow, pulses });
        }
        ticks.push(Tick { rect: tick_rect, radius: 2, color, pulses });
    }
    // Scrolling moves the active tick at most, and the conversation around them is painted anew.
    let part = pane::Part {
        place: rail_rect,
        live: interacting || hover_t > 0.0,
        key: look_of(&ticks),
        ..pane::Part::new(Pane::Conversation, rail_id.with("ticks"))
    };
    pane::slot(ui, part, || ticks.iter().for_each(|tick| tick.paint(ui.painter(), anim_time)));

    // Floating turn preview popover on hover/drag.
    if interacting
        && let Some(idx) = hovered_idx
        && let Some(turn) = turns.get(idx)
    {
        paint_turn_preview(
            ui.ctx(),
            p,
            turn,
            turns.len(),
            tick_ys[idx],
            rail_rect,
            view,
            side,
        );
    }

    applied_offset
}

fn layout_tick_ys(turns: &[TurnMark<'_>], top: f32, bottom: f32) -> Vec<f32> {
    let span = (bottom - top).max(1.0);
    turns
        .iter()
        .map(|t| (top + t.frac * span).round())
        .collect()
}

fn turn_target_scroll(turn: &TurnMark<'_>, content_h: f32, max_scroll: f32) -> f32 {
    let raw = (turn.frac * content_h - 16.0).max(0.0);
    raw.clamp(0.0, max_scroll)
}

#[allow(clippy::too_many_arguments)]
fn paint_turn_preview(
    ctx: &egui::Context,
    p: &Palette,
    turn: &TurnMark<'_>,
    total: usize,
    tick_y: f32,
    rail_rect: Rect,
    view: Rect,
    side: RailSide,
) {
    let card_h = ui_row(if turn.answer.is_some() { 76.0 } else { 56.0 });
    let card_w = PREVIEW_W.min((view.width() - 64.0).max(160.0));
    let y0 = (tick_y - card_h * 0.5).clamp(view.top() + 10.0, (view.bottom() - card_h - 10.0).max(view.top() + 10.0));
    let x0 = match side {
        RailSide::Right => (rail_rect.left() - PREVIEW_GAP - card_w).max(view.left() + 10.0),
        RailSide::Left => (rail_rect.right() + PREVIEW_GAP).min(view.right() - card_w - 10.0),
    };
    let card = Rect::from_min_size(Pos2::new(x0.round(), y0.round()), Vec2::new(card_w, card_h));

    let layer = LayerId::new(Order::Tooltip, Id::unique("paseo_turn_rail_preview"));
    let painter = ctx.layer_painter(layer);

    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 96 } else { 24 }),
    };
    painter.add(Shape::from(shadow.as_shape(card, CornerRadius::same(10))));
    painter.rect(
        card,
        CornerRadius::same(10),
        p.surface1,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );

    let pad_x = 12.0;
    let header_y = card.top() + ui_row(18.0);
    let body_y = card.top() + ui_row(38.0);

    // Header: "Turn N of M" + optional time + status/tool badge on the right.
    let turn_label = format!("Turn {} of {total}", turn.number);
    let head_font = ui_font(Weight::Medium, 11.0);
    let label_g = cached_no_wrap_galley(&painter, &turn_label, head_font.clone(), p.foreground_muted);
    let label_w = label_g.size().x;
    paint_cached_text(
        &painter,
        Pos2::new(card.left() + pad_x, header_y),
        Align2::LEFT_CENTER,
        &turn_label,
        head_font,
        p.foreground_muted,
    );

    let meta_x = card.left() + pad_x + label_w + 8.0;
    if !turn.time.is_empty() {
        let time_g = cached_no_wrap_galley(&painter, turn.time, ui_font(Weight::Regular, 11.0), p.foreground_extra_muted);
        if meta_x + time_g.size().x < card.right() - 72.0 {
            paint_cached_text(
                &painter,
                Pos2::new(meta_x, header_y),
                Align2::LEFT_CENTER,
                turn.time,
                ui_font(Weight::Regular, 11.0),
                p.foreground_extra_muted,
            );
        }
    }

    // Right-aligned status: failed > running > tool count.
    let (badge_text, badge_color) = if turn.has_error {
        ("Failed".to_owned(), p.status_danger)
    } else if turn.running {
        ("Running".to_owned(), p.dot_running)
    } else if turn.tools > 0 {
        (plural(turn.tools, "tool"), p.foreground_muted)
    } else {
        (String::new(), p.foreground_extra_muted)
    };
    if !badge_text.is_empty() {
        paint_cached_text(
            &painter,
            Pos2::new(card.right() - pad_x, header_y),
            Align2::RIGHT_CENTER,
            &badge_text,
            ui_font(Weight::Medium, 11.0),
            badge_color,
        );
    }

    let prompt = single_line_summary(first_preview_line(turn.prompt), PREVIEW_TEXT_LIMIT);
    paint_truncated_text(
        &painter,
        card.left() + pad_x,
        body_y,
        card.width() - pad_x * 2.0,
        &prompt,
        ui_font(Weight::Regular, 12.5),
        p.foreground,
    );
    if let Some(md) = turn.answer {
        paint_truncated_text(
            &painter,
            card.left() + pad_x,
            body_y + ui_row(20.0),
            card.width() - pad_x * 2.0,
            &answer_preview(md),
            ui_font(Weight::Regular, 12.5),
            p.foreground_muted,
        );
    }
}

fn start_jump(scroll_id: Id, target_y: f32, now: f64) {
    RAIL_STATE.with_borrow_mut(|s| {
        s.jump = Some((scroll_id, target_y, 0.0, now));
    });
}

fn clear_jump(scroll_id: Id) {
    RAIL_STATE.with_borrow_mut(|s| {
        if s.jump.is_some_and(|(id, ..)| id == scroll_id) {
            s.jump = None;
        }
    });
}

fn step_spring_jump(ui: &Ui, scroll_id: Id, current_y: f32, max_scroll: f32) -> Option<f32> {
    // Cancel smooth jump immediately if user manually wheels or drags.
    if ui.input(|i| i.smooth_scroll_delta.y != 0.0 || i.pointer.any_down()) {
        clear_jump(scroll_id);
        return None;
    }
    let now = motion::now();
    let next = RAIL_STATE.with_borrow_mut(|s| {
        let (id, target, vel, last) = s.jump?;
        if id != scroll_id {
            return None;
        }
        let target = target.clamp(0.0, max_scroll);
        let dt = (now - last).clamp(1.0 / 240.0, 0.05) as f32;
        let x = current_y - target;
        let w = 1.0 / SPRING_TAU;
        let e = (-w * dt).exp();
        let a = vel + w * x;
        let new_x = (x + a * dt) * e;
        let new_v = (vel - a * w * dt) * e;
        if new_x.abs() < SPRING_STOP && (new_v * SPRING_TAU).abs() < SPRING_STOP {
            s.jump = None;
            Some((target, false))
        } else {
            s.jump = Some((id, target, new_v, now));
            Some(((target + new_x).clamp(0.0, max_scroll), true))
        }
    });
    let (new_y, keep_going) = next?;
    if keep_going {
        motion::keep_moving();
    }
    Some(new_y)
}

fn step_hover(rail_id: Id, hot: bool, now: f64) -> f32 {
    let target = if hot { 1.0_f32 } else { 0.0_f32 };
    if !motion::is_on() {
        return target;
    }
    RAIL_STATE.with_borrow_mut(|s| {
        if let Some(entry) = s.hover_t.iter_mut().find(|(id, ..)| *id == rail_id) {
            let dt = (now - entry.2).clamp(0.0, 0.05) as f32;
            entry.2 = now;
            let rate = if hot { 18.0 } else { 11.0 };
            entry.1 += (target - entry.1) * (1.0 - (-dt * rate).exp());
            if (target - entry.1).abs() < 0.005 {
                entry.1 = target;
            }
            entry.1
        } else {
            if s.hover_t.len() >= 16 {
                s.hover_t.clear();
            }
            s.hover_t.push((rail_id, target, now));
            target
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_row(id: u64, height: f32, kind: TimelineRowKind) -> TimelineRow {
        TimelineRow {
            id,
            time: "12:00".into(),
            ts_secs: None,
            last_height: height,
            kind,
            turn_id: None,
            turn_metrics: Vec::new(),
        }
    }

    #[test]
    fn each_thing_painted_of_a_tick_changes_the_look() {
        let rect = Rect::from_min_size(Pos2::new(1.0, 2.0), Vec2::new(8.0, 2.0));
        let tick = Tick { rect, radius: 2, color: Color32::RED, pulses: false };
        let others = [
            Tick { rect: rect.translate(Vec2::new(0.0, 1.0)), ..tick },
            Tick { rect: rect.expand(1.0), ..tick },
            Tick { radius: 3, ..tick },
            Tick { color: Color32::BLUE, ..tick },
            Tick { pulses: true, ..tick },
        ];
        assert_eq!(look_of(&[tick]), look_of(&[tick]));
        for other in others {
            assert_ne!(look_of(&[tick]), look_of(&[other]), "{other:?}");
        }
        assert_ne!(look_of(&[tick]), look_of(&[tick, tick]));
    }

    #[test]
    fn collects_turns_with_tool_counts_error_flags_and_monotonic_fractions() {
        let rows = vec![
            make_row(
                1,
                60.0,
                TimelineRowKind::User {
                    text: "\n  First prompt line\nSecond line".into(),
                    images: Vec::new(),
                    sent: None,
                },
            ),
            make_row(
                2,
                30.0,
                TimelineRowKind::ToolCall {
                    name: "Bash".into(),
                    call_id: "c1".into(),
                    status: "completed".into(),
                    summary: String::new(),
                    detail: None,
                    error: None,
                    timing: crate::state::ToolTiming::default(),
                    diff_stats: (0, 0),
                    expanded: false,
                },
            ),
            make_row(
                3,
                80.0,
                TimelineRowKind::User {
                    text: "Second prompt".into(),
                    images: Vec::new(),
                    sent: None,
                },
            ),
            make_row(
                4,
                40.0,
                TimelineRowKind::Error {
                    message: "boom".into(),
                },
            ),
        ];
        let turns = collect_turns(&rows, true, 300.0);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].number, 1);
        assert_eq!(first_preview_line(turns[0].prompt), "First prompt line");
        assert_eq!(turns[0].tools, 1);
        assert!(!turns[0].has_error);
        assert!(!turns[0].running);
        assert_eq!(turns[1].number, 2);
        assert_eq!(first_preview_line(turns[1].prompt), "Second prompt");
        assert!(turns[1].has_error);
        assert!(turns[1].running);
        assert!(turns[0].frac < turns[1].frac);
    }

    #[test]
    fn previews_the_latest_nonempty_answer_in_the_user_turn() {
        let assistant = |id, text: &str| {
            make_row(
                id,
                90.0,
                TimelineRowKind::Assistant {
                    md: CachedMarkdown::from_text(text.into()),
                    message_id: None,
                },
            )
        };
        let user = |id| {
            make_row(
                id,
                60.0,
                TimelineRowKind::User {
                    text: "Prompt".into(),
                    images: Vec::new(),
                    sent: None,
                },
            )
        };
        let rows = [
            assistant(1, "Earlier answer"),
            user(2),
            assistant(3, "I'll check."),
            assistant(4, "**Done.**\n\nSee [the report](https://example.com)."),
            assistant(5, "\n  "),
            user(6),
        ];
        let turns = collect_turns(&rows, true, 600.0);
        assert_eq!(
            turns[0].answer.map(answer_preview).as_deref(),
            Some("Done. See the report.")
        );
        assert!(turns[1].answer.is_none());
    }

    #[test]
    fn previews_an_answer_with_only_a_code_block() {
        let md = CachedMarkdown::from_text("```rust\nfn main() {}\n```".into());
        assert_eq!(answer_preview(&md), "fn main() {}");
    }

    #[test]
    fn wave_boost_peaks_at_zero_and_vanishes_outside_radius() {
        assert!((wave_boost(0.0) - 1.0).abs() < 1e-5);
        assert!(wave_boost(WAVE_RADIUS * 0.5) > 0.45 && wave_boost(WAVE_RADIUS * 0.5) < 0.55);
        assert_eq!(wave_boost(WAVE_RADIUS), 0.0);
        assert_eq!(wave_boost(WAVE_RADIUS + 20.0), 0.0);
    }

    #[test]
    fn active_turn_tracks_viewport_and_sticks_to_last_at_bottom() {
        let turns = vec![
            TurnMark {
                number: 1,
                y_start: 20.0,
                frac: 0.0,
                prompt: "a",
                answer: None,
                time: "",
                tools: 0,
                has_error: false,
                running: false,
            },
            TurnMark {
                number: 2,
                y_start: 520.0,
                frac: 0.5,
                prompt: "b",
                answer: None,
                time: "",
                tools: 0,
                has_error: false,
                running: false,
            },
            TurnMark {
                number: 3,
                y_start: 920.0,
                frac: 0.9,
                prompt: "c",
                answer: None,
                time: "",
                tools: 0,
                has_error: false,
                running: false,
            },
        ];
        assert_eq!(active_turn_index(&turns, 0.0, 300.0, 1000.0), 0);
        assert_eq!(active_turn_index(&turns, 480.0, 300.0, 1000.0), 1);
        assert_eq!(active_turn_index(&turns, 700.0, 300.0, 1000.0), 2);
    }
}
