//! The messages that wait for an agent, in a card above the message box.

use crate::icons::Icon;
use crate::queue::{QueuedMessage, SendState};
use crate::state::{AppState, provider_name};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    IconButton, cached_no_wrap_galley, confirm_removal, elided_galley, paint_icon, paint_spinner,
    paint_truncated_text, row_galley_top,
};
use egui::{Align, CornerRadius, Layout, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2};
use fastframe_fonts::Weight;

/// Longest list before it scrolls.
const MAX_HEIGHT: f32 = 240.0;
const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 8.0;
/// Three small buttons and the gap before them.
const BUTTONS_W: f32 = 3.0 * 26.0 + 10.0;

enum Action {
    Send(String),
    Edit(String),
    Remove(String),
}

/// What is known about a message besides its text.
fn details(state: &AppState, item: &QueuedMessage) -> String {
    let mut parts: Vec<String> = state.queued_sender(&item.sender).into_iter().collect();
    match item.attachments.len() {
        0 => {}
        1 => parts.push("1 attachment".to_owned()),
        n => parts.push(format!("{n} attachments")),
    }
    if let Some(switch) = &item.provider_switch {
        parts.push(format!("Switches to {}", provider_name(&state.providers, &switch.provider)));
    }
    parts.join(" · ")
}

fn headline(count: usize, held: bool) -> String {
    let (noun, verb) = if count == 1 { ("message", "waits") } else { ("messages", "wait") };
    let until = if held { "until you send another" } else { "for this turn to end" };
    format!("{count} {noun} {verb} {until}")
}

pub fn show_queue(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let shown = state.selected_agent_id.as_deref() == Some(state.queue.agent_id.as_str());
    if state.queue.items.is_empty() || !shown {
        return;
    }
    let mut action = None;
    egui::Frame::new()
        .fill(p.surface1)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(12))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (head, _) = ui.allocate_exact_size(Vec2::new(width, ui_row(30.0)), Sense::hover());
            let cy = head.center().y;
            paint_icon(ui, Icon::Hourglass, Pos2::new(head.left() + PAD_X + 7.0, cy), 14.0, p.foreground_muted);
            let text = headline(state.queue.items.len(), state.queue.held);
            let left = head.left() + PAD_X + 22.0;
            let font = ui_font(Weight::Medium, 12.0);
            paint_truncated_text(ui.painter(), left, cy, head.right() - PAD_X - left, &text, font, p.foreground_muted);
            egui::ScrollArea::vertical().max_height(MAX_HEIGHT.min(ui.ctx().content_rect().height() * 0.3)).show(ui, |ui| {
                for item in &state.queue.items {
                    let act = show_message(ui, state, p, item);
                    action = action.take().or(act);
                }
            });
        });
    ui.add_space(8.0);
    match action {
        Some(Action::Send(id)) => state.send_queued(&id),
        Some(Action::Edit(id)) => state.withdraw_queued(&id, true),
        Some(Action::Remove(id)) => state.withdraw_queued(&id, false),
        None => {}
    }
}

fn show_message(ui: &mut Ui, state: &AppState, p: &Palette, item: &QueuedMessage) -> Option<Action> {
    let id = ui.scope_id().with(("queued", &item.id));
    let removing = id.with("removing");
    let asks = ui.data(|d| d.get_temp::<bool>(removing)).unwrap_or(false);
    let width = ui.available_width();
    let buttons_w = if asks { 190.0 } else { BUTTONS_W };
    let text_w = (width - 2.0 * PAD_X - buttons_w).max(40.0);

    let font = ui_font(Weight::Regular, 13.0);
    let text = match item.text.trim() {
        "" => "No text",
        text => text,
    };
    let color = if item.text.trim().is_empty() { p.foreground_muted } else { p.foreground };
    let format = egui::TextFormat {
        line_height: Some(crate::markdown::line_height(font.size, 1.4)),
        font_id: font,
        color,
        ..Default::default()
    };
    // Blank lines would use up the preview.
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|line| !line.is_empty()).take(3).collect();
    let mut job = egui::text::LayoutJob::single_section(lines.join("\n"), format);
    job.wrap.max_width = text_w;
    job.wrap.max_rows = 2;
    let galley = elided_galley(ui.painter(), job);
    let details = details(state, item);
    let small = ui_font(Weight::Regular, 12.0);
    let details_h = if details.is_empty() { 0.0 } else { ui_row(18.0) };
    let height = (galley.size().y + details_h).max(ui_row(24.0)) + 2.0 * PAD_Y;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height.ceil()), Sense::hover());
    crate::ui::widgets::paint_hairline(ui, p, rect.with_max_y(rect.top() + 1.0));

    let block = galley.size().y + details_h;
    let top = (rect.center().y - block * 0.5).round();
    let left = rect.left() + PAD_X;
    ui.painter().galley(Pos2::new(left, top), galley.clone(), color);
    if !details.is_empty() {
        let cy = top + galley.size().y + details_h * 0.5 + 1.0;
        paint_truncated_text(ui.painter(), left, cy, text_w, &details, small.clone(), p.foreground_muted);
    }

    let right = rect.right() - PAD_X + 4.0;
    let cy = rect.center().y;
    if item.state == SendState::Dispatching || state.queue.busy.contains(&item.id) {
        paint_spinner(ui.painter(), Pos2::new(right - 12.0, cy), 6.0, p.foreground_muted, ui.input(|i| i.time));
        ui.ctx().request_repaint();
        if item.state == SendState::Dispatching {
            let label = cached_no_wrap_galley(ui.painter(), "Sending", small, p.foreground_muted);
            let at = Pos2::new(right - 26.0 - label.size().x, row_galley_top(ui.painter(), cy, &label));
            ui.painter().galley(at, label, p.foreground_muted);
        }
        return None;
    }
    if asks {
        let area = Rect::from_min_max(Pos2::new(right - buttons_w, rect.top()), Pos2::new(right - 4.0, rect.bottom()));
        let layout = Layout::right_to_left(Align::Center);
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(layout));
        let answer = confirm_removal(&mut child, p, "Remove");
        if answer.is_some() {
            ui.data_mut(|d| d.remove::<bool>(removing));
        }
        return answer.filter(|yes| *yes).map(|_| Action::Remove(item.id.clone()));
    }
    let button = |icon, tip, at: f32, salt: &str| {
        IconButton::new(icon, tip).small().show_at(ui, p, Pos2::new(right - 12.0 - at * 26.0, cy), id.with(salt))
    };
    if IconButton::new(Icon::Trash, "Remove")
        .small()
        .danger()
        .show_at(ui, p, Pos2::new(right - 12.0, cy), id.with("remove"))
        .clicked()
    {
        ui.data_mut(|d| d.insert_temp(removing, true));
    }
    // Its attachments would be lost.
    let editable = item.attachments.is_empty() && state.queued_sender(&item.sender).is_none();
    if editable && button(Icon::Pencil, "Edit in the message box", 1.0, "edit").clicked() {
        return Some(Action::Edit(item.id.clone()));
    }
    let at = if editable { 2.0 } else { 1.0 };
    button(Icon::ArrowUp, "Send now", at, "send").clicked().then(|| Action::Send(item.id.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_headline_counts_and_says_what_is_waited_for() {
        assert_eq!(headline(1, false), "1 message waits for this turn to end");
        assert_eq!(headline(3, true), "3 messages wait until you send another");
    }
}
