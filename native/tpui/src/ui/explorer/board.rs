use super::{MARGIN, sub_bar, sub_bar_height, tab_scroll};
use crate::board::{Board, Draft, Feed, KEPT_POSTS, Post};
use crate::icons::Icon;
use crate::state::{self, AppState, ConnectionState, plural};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::composer::take_enter;
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, IconButton, TextButton, copy_button, elided_galley, empty_state, growing_field_with_id,
    Tone, muted, notice, paint_hover, paint_icon, paint_truncated_text, search_field, segmented_control,
};
use egui::{
    Align, Align2, Color32, Key, Layout, Pos2, Rect, RichText, ScrollArea, Sense, Ui, Vec2, text::LayoutJob,
};
use fastframe_fonts::Weight;

pub(super) fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let Some(workspace) = state.board.workspace.clone() else {
        if !matches!(state.connection, ConnectionState::Connected(_)) {
            super::show_waiting(ui, p, &state.connection, "Loading board");
            return;
        }
        let hint = if state.features().workspace_board {
            "Select a workspace to see its posts."
        } else {
            "Update the daemon to use the board."
        };
        empty_state(ui, p, Icon::MessageSquare, "Messaging board", hint, None);
        return;
    };
    let now = jiff::Timestamp::from_second(state.frame_now_secs).unwrap_or_default();
    let now = now.to_zoned_datetime(jiff::tz::TimeZone::system());
    let today = now.date();
    // "Today" is another day after midnight.
    let midnight = today.tomorrow().ok().and_then(|day| day.to_zoned_datetime(now.time_zone().clone()).ok());
    crate::pane::changes_in(midnight.map_or(3600, |at| at.timestamp().as_second() - now.timestamp().as_second()));
    let is_focused = ui.input(|i| i.focused);
    let board = &mut state.board;
    // The post stays open in Members, so Escape is for the page on screen.
    if board.detail.is_some()
        && ui.memory(|m| m.focused().is_none())
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        board.detail = None;
    }
    if let Some(reason) = &board.error {
        if empty_state(
            ui,
            p,
            Icon::CircleAlert,
            "Board unavailable",
            reason,
            Some(TextButton::new(ButtonKind::Secondary, "Retry")),
        ) {
            board.refresh = true;
            state.changes.pane(crate::pane::Pane::Explorer);
            ui.ctx().request_repaint();
        }
        return;
    }
    let Some(feed) = &board.feed else {
        super::show_waiting(ui, p, &state.connection, "Loading board");
        return;
    };

    sub_bar(ui, p, sub_bar_height(), |ui| {
        if let Some(members) = segmented_control(
            ui,
            p,
            &[(false, "Posts"), (true, "Members")],
            board.members_open,
        ) {
            board.members_open = members;
            board.detail = None;
            if members {
                board.refresh = true;
                state.changes.pane(crate::pane::Pane::Explorer);
                ui.ctx().request_repaint();
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if board.members_open {
                ui.label(muted(p, plural(feed.members.len(), "agent")));
            } else if board.detail.is_none() {
                let (found, all) = (board.matches.len(), feed.posts.len());
                let count = if found == all { plural(all, "post") } else { format!("{found} of {all}") };
                ui.label(muted(p, count));
            }
        });
    });

    let draft = board.drafts.entry(workspace.clone()).or_default();
    let mut submit = false;
    egui::Panel::bottom("board_composer")
        .frame(egui::Frame::new().inner_margin(MARGIN as i8))
        .show_separator_line(true)
        .show(ui, |ui| {
            submit = composer(ui, p, &workspace, draft);
        });
    if submit {
        // The list shows the post once it arrives.
        board.detail = None;
        board.members_open = false;
        board.jump = true;
    }

    let mut open = None;
    if board.members_open && feed.members.is_empty() {
        empty_state(
            ui,
            p,
            Icon::Users,
            "No agents yet",
            "Start an agent in this workspace.",
            None,
        );
    } else if board.members_open {
        let key = format!("board/members/{workspace}");
        tab_scroll(ui, &key, scroll(), |ui, area| {
            area.show_rows(ui, ui_row(56.0), feed.members.len(), |ui, range| {
                for member in &feed.members[range] {
                    let status = state
                        .agents
                        .get(&member.id)
                        .map_or(member.status.as_str(), |entry| {
                            entry.snapshot.status.as_str()
                        });
                    let label = format!("{}  ·  @{}", state::capitalize(status), member.handle);
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), ui_row(56.0)),
                        Sense::hover(),
                    );
                    let mut row = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink2(Vec2::new(MARGIN, 0.0)))
                            .layout(Layout::right_to_left(Align::Center)),
                    );
                    row.add_enabled_ui(draft.pending.is_none(), |ui| {
                        if TextButton::new(ButtonKind::Secondary, "Mention")
                            .show(ui, p)
                            .clicked()
                        {
                            draft.text.insert_str(0, &format!("@{} ", member.handle));
                            board.members_open = false;
                        }
                    });
                    if state.agents.contains_key(&member.id)
                        && IconButton::new(Icon::MessageSquare, "Open conversation")
                            .show(&mut row, p)
                            .clicked()
                    {
                        open = Some(member.id.clone());
                    }
                    let room = row.available_width() - 6.0;
                    let left = rect.left() + MARGIN;
                    paint_truncated_text(
                        ui.painter(),
                        left,
                        rect.center().y - ui_row(9.0),
                        room,
                        &member.name,
                        ui_font(Weight::Medium, 13.0),
                        p.foreground,
                    );
                    paint_truncated_text(
                        ui.painter(),
                        left,
                        rect.center().y + ui_row(10.0),
                        room,
                        &label,
                        ui_font(Weight::Regular, 12.0),
                        p.foreground_muted,
                    );
                }
            })
        });
    } else if let Some(post) = board.detail.and_then(|id| find_post(feed, id)) {
        sub_bar(ui, p, sub_bar_height(), |ui| {
            if TextButton::new(ButtonKind::Ghost, "Posts")
                .icon(Icon::ArrowLeft)
                .show(ui, p)
                .clicked()
            {
                board.detail = None;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                copy_button(ui, p, "Copy post", &post.text);
                if let Some(id) = &post.agent_id
                    && state.agents.contains_key(id)
                    && IconButton::new(Icon::MessageSquare, "Open conversation")
                        .show(ui, p)
                        .clicked()
                {
                    open = Some(id.clone());
                }
            });
        });
        tab_scroll(
            ui,
            &format!("board/{workspace}/{}", post.id),
            scroll(),
            |ui, area| {
                area.show(ui, |ui| {
                    egui::Frame::new().inner_margin(12).show(ui, |ui| {
                        ui.label(RichText::new(&post.author).font(ui_font(Weight::SemiBold, 14.0)).color(p.foreground));
                        let day = post.at.map(|(_, day)| day_label(day, today));
                        let time = [day.unwrap_or_default(), post.clock.clone(), format!("#{}", post.id)];
                        ui.label(muted(p, time.join("  ·  ")));
                        if !post.recipients.is_empty() {
                            let names: Vec<_> = post
                                .recipients
                                .iter()
                                .map(|id| member_name(feed, id))
                                .collect();
                            ui.label(muted(p, format!("To {}", names.join(", "))));
                        }
                        ui.add_space(10.0);
                        let job = post_job(p, post, &post.text, ui.available_width());
                        ui.add(egui::Label::new(job).wrap().selectable(true));
                    });
                })
            },
        );
    } else {
        let mut changed = false;
        sub_bar(ui, p, sub_bar_height(), |ui| {
            let hint = "Search posts, authors or recipients";
            let field = search_field(ui, p, ("board-search", &workspace), &mut board.query, hint, ui.available_width());
            name_field(&field, hint);
            changed = field.changed();
        });
        if changed {
            board.filter();
        }
        let Some(feed) = &board.feed else { return };
        if board.matches.is_empty() {
            if feed.posts.is_empty() {
                empty_state(
                    ui,
                    p,
                    Icon::MessageSquare,
                    "No posts yet",
                    "Share a brief or mention an agent to start.",
                    None,
                );
            } else {
                empty_state(
                    ui,
                    p,
                    Icon::Search,
                    "No matching posts",
                    &match board.oldest_kept() {
                        Some(oldest) => format!("Posts before #{oldest} are deleted and cannot be searched."),
                        None => "Try a different search.".to_owned(),
                    },
                    None,
                );
            }
        } else {
            let agents = &state.agents;
            let provider = |id: &str| agents.get(id).map(|agent| agent.snapshot.provider.as_str());
            if let Some(id) = post_list(ui, p, board, &workspace, today, provider) {
                board.detail = Some(id);
            }
            if board.follow && is_focused {
                board.mark_read();
            }
        }
    }
    if submit && let Some(command) = state.board.submit() {
        state.send_cmd(command);
    }
    if let Some(id) = open {
        state.select_agent(id);
    }
}

/// The name that assistive technology reads. A hint is gone once the field has text.
fn name_field(field: &egui::Response, name: &str) {
    field.ctx.accesskit_node_builder(field.id, |node| node.set_label(name));
}

fn scroll() -> ScrollArea {
    ScrollArea::vertical().auto_shrink([false, false])
}

fn find_post(feed: &Feed, id: u64) -> Option<&Post> {
    let index = feed.posts.binary_search_by_key(&id, |p| p.id).ok()?;
    feed.posts.get(index)
}

/// The longest post that the plugin takes, in UTF-16 units.
const LONGEST_POST: usize = 4000;

fn composer(ui: &mut Ui, p: &Palette, workspace: &str, draft: &mut Draft) -> bool {
    let mut post = false;
    let pending = draft.pending.is_some();
    ui.spacing_mut().item_spacing = Vec2::splat(6.0);
    if let Some(reason) = &draft.error {
        notice(ui, p, Icon::CircleAlert, Tone::Danger, reason);
    }
    let length = draft.text.trim().encode_utf16().count();
    if length > LONGEST_POST - 500 {
        let over = length > LONGEST_POST;
        let color = if over { p.status_danger } else { p.foreground_muted };
        let what = if over { "Too long" } else { "Length" };
        ui.label(RichText::new(format!("{what}: {length} of {LONGEST_POST} characters")).color(color));
    }
    let ready = !pending && length > 0 && length <= LONGEST_POST;
    ui.add_enabled_ui(!pending, |ui| {
        let id = ui.scope_id().with(("board-message", workspace));
        // Enter posts, Shift+Enter starts a new line.
        let enter = ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| take_enter(&mut i.events, |m| !m.shift));
        ui.horizontal_top(|ui| {
            let button = TextButton::new(ButtonKind::Primary, "Post");
            let button = if pending { button.busy() } else { button };
            let width = ui.available_width() - ui.spacing().item_spacing.x - button.width(ui);
            let field = ui.vertical(|ui| growing_field_with_id(ui, p, id, &mut draft.text, "Post or @mention an agent", width));
            name_field(&field.inner, "Message to the board");
            post = ui.add_enabled_ui(ready, |ui| button.show(ui, p).clicked()).inner;
        });
        post |= enter && ready;
    });
    post
}

/// Lines of a post in the list. The rest is on its own page.
const PREVIEW_LINES: usize = 6;
const MARK: f32 = 22.0;
const TEXT_LEFT: f32 = MARGIN + MARK + 10.0;

fn member_name<'a>(feed: &'a Feed, id: &'a str) -> &'a str {
    feed.members.iter().find(|m| m.id == id).map_or(id, |m| m.name.as_str())
}

fn day_label(day: jiff::civil::Date, today: jiff::civil::Date) -> String {
    if day == today {
        "Today".to_owned()
    } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        "Yesterday".to_owned()
    } else if day.year() == today.year() {
        day.strftime("%A, %-d %B").to_string()
    } else {
        day.strftime("%-d %B %Y").to_string()
    }
}

/// Whom a post notified, such as "Parser, Tests and 3 more".
fn recipients(feed: &Feed, post: &Post) -> String {
    let first: Vec<_> = post.recipients.iter().take(2).map(|id| member_name(feed, id)).collect();
    match post.recipients.len() - first.len() {
        0 => first.join(", "),
        more => format!("{} and {more} more", first.join(", ")),
    }
}

/// `text` is the text of the post, or its start. The names that it notified stand out.
fn post_job(p: &Palette, post: &Post, text: &str, width: f32) -> LayoutJob {
    let font = ui_font(Weight::Regular, 13.0);
    let split = post.address().end.min(text.len());
    let split = if text.is_char_boundary(split) { split } else { 0 };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let strong = ui_font(Weight::Medium, 13.0);
    job.append(&text[..split], 0.0, egui::TextFormat::simple(strong, p.accent_bright));
    job.append(&text[split..], 0.0, egui::TextFormat::simple(font, p.foreground));
    job
}

fn preview(ui: &Ui, p: &Palette, post: &Post, width: f32) -> std::sync::Arc<egui::Galley> {
    // More characters than fit in the lines, so that a long post is not laid out whole.
    const LONGEST: usize = 1200;
    let end = post.text.char_indices().nth(LONGEST).map_or(post.text.len(), |(at, _)| at);
    let mut job = post_job(p, post, &post.text[..end], width);
    job.wrap.max_rows = PREVIEW_LINES;
    elided_galley(ui.painter(), job)
}

/// What is in the list, from top to bottom.
enum Row<'a> {
    /// Older posts were deleted.
    Start(u64),
    Day(jiff::civil::Date),
    New,
    Post(&'a Post, bool),
}

/// The posts, grouped by day and author. Returns the one that was clicked.
fn post_list<'a>(
    ui: &mut Ui,
    p: &Palette,
    board: &mut Board,
    workspace: &str,
    today: jiff::civil::Date,
    provider: impl Fn(&str) -> Option<&'a str>,
) -> Option<u64> {
    let Board { feed: Some(feed), matches, heights, follow, jump, read, seen, query, .. } = board else { return None };
    let is_searching = !query.trim().is_empty();
    let full = ui.available_width();
    let width = (full - TEXT_LEFT - MARGIN - 4.0).max(40.0);
    let key = [width, ui_row(100.0), ui.pixels_per_point()].map(f32::to_bits);
    if heights.0 != key {
        *heights = (key, Default::default());
    }
    let label_h = ui_row(30.0);
    let head_h = ui_row(22.0);

    let mut rows: Vec<(f32, f32, Row<'_>)> = Vec::with_capacity(matches.len() + 8);
    let mut y = 0.0;
    let mut push = |height: f32, row| {
        rows.push((y, height, row));
        y += height;
    };
    if let Some(oldest) = feed.posts.first().map(|post| post.id).filter(|id| *id > 1 && !is_searching) {
        push(label_h, Row::Start(oldest));
    }
    let mut before: Option<&Post> = None;
    let mut news = 0;
    for &index in matches.iter() {
        let post = &feed.posts[index];
        let day = post.at.map(|(_, day)| day);
        if let Some(day) = day
            && before.is_none_or(|before| before.at.is_none_or(|(_, last)| last != day))
        {
            push(label_h, Row::Day(day));
            before = None;
        }
        if read.is_some_and(|read| post.id > read) {
            if news == 0 && !is_searching {
                push(label_h, Row::New);
                before = None;
            }
            news += 1;
        }
        let is_first = !before.is_some_and(|before| post.continues(before));
        let text_h = *heights.1.entry(post.id).or_insert_with(|| preview(ui, p, post, width).size().y);
        let height = if is_first { head_h + ui_row(8.0) } else { 0.0 } + text_h + ui_row(8.0);
        push(height, Row::Post(post, is_first));
        before = Some(post);
    }
    let bottom = ui_row(8.0);
    let total = y + bottom;

    let mut picked = None;
    let list = ui.available_rect_before_wrap();
    let jumps = std::mem::take(jump);
    *follow |= jumps;
    let mut area = scroll().stick_to_bottom(*follow);
    if jumps {
        area = area.vertical_scroll_offset(total);
    }
    let output = tab_scroll(ui, &format!("board/posts/{workspace}"), area, |ui, area| {
        area.show_viewport(ui, |ui, view| {
            let (canvas, _) = ui.allocate_exact_size(Vec2::new(full, total), Sense::hover());
            let first = rows.partition_point(|(top, height, _)| top + height < view.top());
            for (top, height, row) in &rows[first..] {
                if *top > view.bottom() {
                    break;
                }
                let rect = Rect::from_min_size(canvas.min + Vec2::new(0.0, *top), Vec2::new(full, *height));
                match row {
                    Row::Start(oldest) => {
                        let text = format!("The board keeps the last {KEPT_POSTS} posts. Posts before #{oldest} are deleted.");
                        divider(ui, p, rect, &text, p.foreground_extra_muted, false);
                    }
                    Row::Day(day) => divider(ui, p, rect, &day_label(*day, today), p.foreground_muted, true),
                    Row::New => divider(ui, p, rect, "New", p.accent_bright, true),
                    Row::Post(post, is_first) => {
                        let brand = post.agent_id.as_deref().map(|id| provider(id).unwrap_or_default());
                        if post_row(ui, p, feed, post, rect, *is_first, brand, width) {
                            picked = Some(post.id);
                        }
                    }
                }
            }
        })
    });
    let hidden = output.content_size.y - output.state.clamped_offset().y - output.inner_rect.height();
    *follow = hidden <= 1.0;
    if hidden > ui_row(24.0) {
        let last_seen = output.state.clamped_offset().y + output.inner_rect.height();
        let below = rows.iter().filter(|(top, _, row)| {
            *top >= last_seen && matches!(row, Row::Post(post, _) if post.id > *seen)
        });
        let label = match below.count() {
            0 => "Latest".to_owned(),
            1 => "1 new post".to_owned(),
            count => format!("{count} new posts"),
        };
        let place = Rect::from_center_size(
            Pos2::new(list.center().x, output.inner_rect.bottom() - ui_row(24.0)),
            Vec2::new(ui_row(140.0).min(list.width()), ui_row(CONTROL_HEIGHT)),
        );
        let layout = Layout::top_down(Align::Center);
        let mut over = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
        let back = over.painter().add(egui::Shape::Noop);
        let button = TextButton::new(ButtonKind::Secondary, &label).icon(Icon::ArrowDown).show(&mut over, p);
        over.painter().set(back, egui::Shape::rect_filled(button.rect, 6, p.surface1));
        if button.clicked() {
            *jump = true;
            over.ctx().request_repaint();
        }
    }
    picked
}

fn divider(ui: &Ui, p: &Palette, rect: Rect, text: &str, color: Color32, has_rule: bool) {
    let font = ui_font(Weight::Medium, 11.5);
    let room = rect.width() - 2.0 * MARGIN;
    let galley = elided_galley(ui.painter(), {
        let mut job = LayoutJob::simple(text.to_owned(), font, color, room);
        job.wrap.max_rows = 1;
        job
    });
    let size = galley.size();
    let y = rect.center().y;
    if has_rule {
        let stroke = egui::Stroke::new(1.0, if color == p.accent_bright { color.gamma_multiply(0.5) } else { p.border });
        let half = size.x * 0.5 + 10.0;
        ui.painter().hline(rect.left() + MARGIN..=rect.center().x - half, y, stroke);
        ui.painter().hline(rect.center().x + half..=rect.right() - MARGIN, y, stroke);
    }
    ui.painter().galley(rect.center() - size * 0.5, galley, color);
    let label = ui.interact(rect, ui.scope_id().with(("board_divider", text)), Sense::hover());
    label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// Paints a post in `rect`. `brand` is the provider of an agent, or empty if it is gone.
#[allow(clippy::too_many_arguments)]
fn post_row(ui: &Ui, p: &Palette, feed: &Feed, post: &Post, rect: Rect, is_first: bool, brand: Option<&str>, width: f32) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("board_post", post.id)), Sense::click());
    crate::render_cache::record_widget(&resp);
    let is_hot = resp.hovered() || resp.has_focus();
    paint_hover(ui, p, resp.id, rect.shrink2(Vec2::new(2.0, 0.0)), 6.into(), is_hot);
    let left = rect.left() + TEXT_LEFT;
    let mut top = rect.top() + ui_row(4.0);
    let time = post.clock.clone();
    if is_first {
        top += ui_row(4.0);
        let cy = top + ui_row(9.0);
        let mark = Pos2::new(rect.left() + MARGIN + MARK * 0.5, cy + 2.0);
        let (icon, tint) = match brand {
            Some("") => (Icon::Bot, p.foreground_muted),
            Some(provider) => (Icon::for_provider(provider), p.foreground_muted),
            None => (Icon::CircleUserRound, p.accent_bright),
        };
        ui.painter().circle_filled(mark, MARK * 0.5, tint.gamma_multiply(0.14));
        paint_icon(ui, icon, mark, 13.0, tint);
        let small = ui_font(Weight::Regular, 11.5);
        let stamp = Pos2::new(left + width, cy);
        let stamp = ui.painter().text(stamp, Align2::RIGHT_CENTER, &time, small.clone(), p.foreground_muted);
        let room = stamp.left() - left - 8.0;
        let to = (!post.recipients.is_empty()).then(|| format!("to {}", recipients(feed, post)));
        let name_room = if to.is_some() { room * 0.6 } else { room };
        let name_w = paint_truncated_text(
            ui.painter(), left, cy, name_room, &post.author, ui_font(Weight::SemiBold, 13.0), p.foreground,
        );
        if let Some(to) = to {
            let at = left + name_w + 6.0;
            paint_truncated_text(ui.painter(), at, cy, room - name_w - 6.0, &to, small, p.foreground_muted);
        }
        top += ui_row(22.0);
    } else if is_hot {
        let at = Pos2::new(rect.left() + MARGIN + MARK * 0.5, top + ui_row(8.0));
        ui.painter().text(at, Align2::CENTER_CENTER, &time, ui_font(Weight::Regular, 9.5), p.foreground_extra_muted);
    }
    ui.painter().galley(Pos2::new(left, top), preview(ui, p, post, width), p.foreground);
    resp.widget_info(|| {
        let to = if post.recipients.is_empty() { String::new() } else { format!(" to {}", recipients(feed, post)) };
        let label = format!("Open post {} by {}{to}, {time}. {}", post.id, post.author, post.text);
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ExplorerTab;
    use crate::ui::explorer::show_right_explorer;
    use serde_json::json;

    #[test]
    fn board_shows_workspace_posts_and_filters_by_author() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::theme::fonts_of(false));
        let mut state = AppState::new(
            String::new(),
            None,
            crate::theme::ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            Default::default(),
        );
        state.selected_workspace_id = Some("w".into());
        state.show_right_explorer = true;
        state.right_explorer_width = 340.0;
        state.explorer.active_tab = ExplorerTab::Board;
        let render = |state: &mut AppState| {
            let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 560.0));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| show_right_explorer(ui, state));
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        state.connection = ConnectionState::Connected(Default::default());
        assert!(
            render(&mut state)
                .iter()
                .any(|s| s.contains("Update the daemon"))
        );
        assert!(state.board.workspace.is_none());
        state.connection = ConnectionState::Connected(
            serde_json::from_value(json!({"features":{"workspaceBoard":true}})).unwrap(),
        );
        state.sync_board(true);
        assert!(render(&mut state).iter().any(|s| s == "Loading board"));
        let connected = std::mem::replace(&mut state.connection, ConnectionState::Disconnected("gone".into()));
        assert!(render(&mut state).iter().any(|s| s == "Not connected"));
        state.connection = connected;
        state.sync_board(true);
        state.board.feed = Some(
            serde_json::from_value(json!({
                "posts": [
                    {"id":1,"author":"Parser","text":"Ready for review"},
                    {"id":2,"author":"Tests","text":"Checking coverage"}
                ],
                "members":[{"id":"parser","name":"Parser","handle":"parser","status":"idle"}]
            }))
            .unwrap(),
        );
        state.board.filter();
        let texts = render(&mut state);
        for label in [
            "Board",
            "Disk",
            "Members",
            "Ready for review",
            "Checking coverage",
            "Post",
        ] {
            assert!(texts.iter().any(|s| s == label), "{texts:?}");
        }
        state.board.query = "parSER".into();
        state.board.filter();
        let texts = render(&mut state);
        assert!(texts.iter().any(|s| s == "Ready for review"));
        assert!(!texts.iter().any(|s| s == "Checking coverage"));
        state.board.members_open = true;
        assert!(render(&mut state).iter().any(|s| s.contains("@parser")));
    }

    struct Page {
        ctx: egui::Context,
        state: AppState,
    }

    impl Page {
        fn new(posts: serde_json::Value) -> Self {
            let ctx = egui::Context::default();
            let mut state = crate::ui::tests::test_ctx_and_state().1;
            state.selected_workspace_id = Some("w".into());
            state.show_right_explorer = true;
            state.right_explorer_width = 340.0;
            state.explorer.active_tab = ExplorerTab::Board;
            state.frame_now_secs = jiff::Timestamp::now().as_second();
            let info = serde_json::from_value(json!({"features":{"workspaceBoard":true}})).unwrap();
            state.connection = ConnectionState::Connected(info);
            state.sync_board(true);
            let mut page = Self { ctx, state };
            page.receive(posts, json!([{"id":"tests","name":"Tests","handle":"tests","status":"idle"}]));
            page
        }

        fn receive(&mut self, posts: serde_json::Value, members: serde_json::Value) {
            let feed = serde_json::from_value(json!({ "posts": posts, "members": members })).unwrap();
            let watch = self.state.board.watch();
            self.state.board.receive(watch, Ok(feed));
        }

        /// What the accessible parts say, and where they are.
        fn draw(&mut self, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 560.0));
            let input = egui::RawInput { screen_rect: Some(screen), events, focused: true, ..Default::default() };
            self.ctx.enable_accesskit();
            let state = &mut self.state;
            let mut out = self.ctx.run_ui(input, |ui| show_right_explorer(ui, state));
            let tree = out.platform_output.accesskit_update.take().expect("an accessibility tree");
            let nodes = tree.nodes.iter().filter_map(|(_, node)| {
                let (label, at) = (node.label().or(node.value())?, node.bounds()?);
                Some((label.to_owned(), Pos2::new((at.x0 + at.x1) as f32 / 2.0, (at.y0 + at.y1) as f32 / 2.0)))
            });
            let nodes = nodes.collect();
            out.drop_without_applying_deltas();
            nodes
        }

        fn settle(&mut self) -> Vec<(String, Pos2)> {
            (0..3).for_each(|_| _ = self.draw(Vec::new()));
            self.draw(Vec::new())
        }

        fn has(&mut self, text: &str) -> bool {
            self.settle().iter().any(|(label, _)| label.contains(text))
        }

        fn click(&mut self, text: &str) {
            let nodes = self.settle();
            let exact = nodes.iter().find(|(label, _)| label == text);
            let pos = exact.or_else(|| nodes.iter().find(|(label, _)| label.contains(text))).unwrap_or_else(|| panic!("no {text:?} in {nodes:?}")).1;
            self.draw(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
                self.draw(vec![egui::Event::PointerButton { pos, button, pressed, modifiers }]);
            }
        }
    }

    fn post(id: u64, minutes_ago: i64, text: &str) -> serde_json::Value {
        let time = jiff::Timestamp::from_second(jiff::Timestamp::now().as_second() - minutes_ago * 60).unwrap();
        json!({ "id": id, "time": time.to_string(), "author": "Parser", "agentId": "parser", "recipients": [], "text": text })
    }

    #[test]
    fn many_long_posts_build_only_the_rows_in_view() {
        let text = "@tests A sentence that is long enough to need a second line in the pane. ".repeat(40);
        let mut posts: Vec<_> = (1..=250).map(|id| post(id, 2 * (251 - id as i64), &text)).collect();
        posts[249]["recipients"] = json!(["tests"]);
        let mut page = Page::new(json!(posts));
        let shown = page.settle().iter().filter(|(label, _)| label.starts_with("Open post")).count();
        assert!((1..12).contains(&shown), "{shown} rows");
        assert!(page.has("Open post 250 by Parser to Tests"), "the list starts at the newest post");
        page.click("Open post 250");
        assert!(page.has("Copy post"));
    }

    #[test]
    fn posts_after_the_last_visit_are_marked_and_counted_while_scrolled_up() {
        let mut page = Page::new(json!((1..=60).map(|id: u64| post(id, 200 - id as i64, "Done.")).collect::<Vec<_>>()));
        assert!(!page.has("New"), "nothing is new on the first visit");
        assert_eq!(page.state.board.seen, 60);
        let up = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, 600.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        };
        page.draw(vec![egui::Event::PointerMoved(Pos2::new(650.0, 300.0))]);
        page.draw(vec![up]);
        assert!(page.has("Latest"));
        assert!(!page.has("Open post 60 "));
        page.receive(json!([post(61, 0, "One more."), post(62, 0, "And another.")]), json!([]));
        assert!(page.has("2 new posts"));
        assert_eq!(page.state.board.seen, 60);
        page.click("2 new posts");
        assert!(page.has("Open post 62 ") && !page.has("Latest"));
        assert!(page.state.board.read == Some(60), "the posts since the first visit stay marked");
        assert_eq!(page.state.board.seen, 62);
    }

    #[test]
    fn rows_are_as_tall_as_their_text_at_every_width() {
        let long = "The names of the tokens changed. ".repeat(12);
        let mut page = Page::new(json!([post(1, 3, "Done"), post(2, 2, &long)]));
        page.settle();
        let narrow = page.state.board.heights.1.clone();
        assert!(narrow[&2] > narrow[&1] + 20.0, "{narrow:?}");
        page.ctx = egui::Context::default();
        page.state.right_explorer_width = 700.0;
        page.settle();
        assert!(page.state.board.heights.1[&2] < narrow[&2]);
    }

    #[test]
    fn a_sent_post_opens_the_list_at_the_newest_post() {
        let mut page = Page::new(json!((1..=60).map(|id: u64| post(id, 200 - id as i64, "Done.")).collect::<Vec<_>>()));
        page.settle();
        page.state.board.drafts.entry("w".into()).or_default().text = "Taking it.".into();
        page.state.board.detail = Some(3);
        page.click("Post");
        assert!(page.state.board.drafts["w"].pending.is_some());
        assert!(page.state.board.detail.is_none());
        assert!(page.has("Open post 60 "));
        let call = page.state.board.drafts["w"].pending.unwrap();
        page.receive(json!([post(61, 0, "Taking it.")]), json!([]));
        page.state.board.answered(call, Ok(json!({ "post": { "id": 61 }, "failed": [] })));
        assert_eq!(page.state.board.read, Some(61), "an own post is not new");
    }

    #[test]
    fn deleted_posts_are_named_in_the_list_and_in_an_empty_search() {
        let mut page = Page::new(json!([post(41, 3, "Kept.")]));
        assert!(page.has("Posts before #41 are deleted"));
        page.state.board.query = "tokens".into();
        page.state.board.filter();
        assert!(page.has("cannot be searched"));
        let mut page = Page::new(json!([post(1, 3, "First.")]));
        assert!(!page.has("deleted"));
    }

    #[test]
    fn a_post_too_long_for_the_plugin_stays_in_the_field() {
        let mut page = Page::new(json!([post(1, 3, "First.")]));
        let draft = page.state.board.drafts.entry("w".into()).or_default();
        draft.text = "a".repeat(LONGEST_POST + 1);
        assert!(page.has("Too long: 4001 of 4000 characters"));
        page.click("Post");
        let draft = &page.state.board.drafts["w"];
        assert!(draft.pending.is_none() && draft.text.len() == LONGEST_POST + 1);
    }

    #[test]
    fn the_message_field_is_as_tall_as_its_button() {
        let mut page = Page::new(json!([]));
        let nodes = page.settle();
        let y = |name: &str| nodes.iter().find(|(label, _)| label == name).unwrap_or_else(|| panic!("{nodes:?}")).1.y;
        assert!((y("Message to the board") - y("Post")).abs() < 4.0);
    }

    #[test]
    fn days_have_names_people_use() {
        let day = |text: &str| text.parse::<jiff::civil::Date>().unwrap();
        let label = |text: &str| day_label(day(text), day("2026-12-29"));
        assert_eq!(["2026-12-29", "2026-12-28", "2026-12-04", "2025-12-29"].map(label), ["Today", "Yesterday", "Friday, 4 December", "29 December 2025"]);
    }
}
