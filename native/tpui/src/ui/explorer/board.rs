use super::{MARGIN, sub_bar, sub_bar_height, tab_scroll};
use crate::board::{Draft, Feed, Post};
use crate::icons::Icon;
use crate::state::{AppState, ConnectionState, clock_time, plural};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    ButtonKind, IconButton, TextButton, copy_button, elided_galley, empty_state, muted, notice,
    Tone, paint_cached_text, paint_hairline, paint_hover, paint_truncated_text, search_field, segmented_control, text_field, toggle_switch,
};
use egui::emath::GuiRounding;
use egui::{
    Align, Align2, Color32, Id, Key, Layout, Pos2, Rect, RichText, ScrollArea, Sense, Ui, Vec2, text::LayoutJob,
};
use fastframe_fonts::Weight;
use std::sync::Arc;

/// Left and right of the text of a post or an agent.
const INSET: f32 = 12.0;

pub(super) fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let Some(workspace) = state.board.workspace.clone() else {
        let hint = match state.connection {
            ConnectionState::Connected(_) if !state.features().workspace_board => {
                "Update the daemon to use the board."
            }
            ConnectionState::Connected(_) => "Select a workspace to see its posts.",
            _ => "Waiting for the daemon to reconnect.",
        };
        empty_state(ui, p, Icon::MessageSquare, "Messaging board", hint, None);
        return;
    };
    let board = &mut state.board;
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
        empty_state(ui, p, Icon::MessageSquare, "Loading board", "", None);
        return;
    };

    let mut jump = false;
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
            ui.spacing_mut().item_spacing.x = 8.0;
            if board.members_open {
                ui.label(muted(p, plural(feed.members.len(), "agent")));
            } else if board.detail.is_none() {
                jump = toggle_switch(ui, p, &mut board.follow, "Follow new posts") && board.follow;
                ui.label(muted(p, "Follow"));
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
        board.follow = true;
        jump = true;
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
                    let label = format!("@{} · {status}", member.handle);
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), ui_row(56.0)),
                        Sense::hover(),
                    );
                    let inner = Rect::from_min_max(
                        rect.min + Vec2::new(INSET, 0.0),
                        rect.max - Vec2::new(MARGIN, 0.0),
                    );
                    let mut row = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(inner)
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
                    let left = inner.left();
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
                    egui::Frame::new().inner_margin(INSET).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let author = RichText::new(&post.author).font(ui_font(Weight::Medium, 13.0));
                        ui.label(author.color(author_color(p, post)));
                        ui.label(muted(p, format!("#{} · {}", post.id, clock_time(&post.time))));
                        if !post.recipients.is_empty() {
                            let names: Vec<_> = post
                                .recipients
                                .iter()
                                .map(|id| {
                                    feed.members
                                        .iter()
                                        .find(|m| &m.id == id)
                                        .map_or(id.as_str(), |m| m.name.as_str())
                                })
                                .collect();
                            ui.label(muted(p, format!("To {}", names.join(", "))));
                        }
                        ui.add_space(8.0);
                        let text = RichText::new(&post.text).line_height(Some(ui_row(19.0)));
                        ui.add(egui::Label::new(text.color(p.foreground)).wrap().selectable(true));
                    });
                })
            },
        );
    } else {
        let mut changed = false;
        sub_bar(ui, p, sub_bar_height(), |ui| {
            changed = search_field(
                ui,
                p,
                ("board-search", &workspace),
                &mut board.query,
                "Search posts or authors",
                ui.available_width(),
            )
            .changed();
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
                    "Try a different search.",
                    None,
                );
            }
        } else {
            let width = ui.available_width();
            let key = [width, ui_row(1.0), ui.pixels_per_point()].map(f32::to_bits);
            if board.row_ends.0 != Some(key) {
                let mut end = 0.0;
                let ends = board.matches.iter().map(|&index| {
                    end += post_height(ui, &feed.posts[index].text, width);
                    end
                });
                board.row_ends = (Some(key), ends.collect());
            }
            let ends = &board.row_ends.1;
            let height = ends.last().copied().unwrap_or_default();
            let area = scroll().stick_to_bottom(board.follow);
            let area = if jump {
                area.vertical_scroll_offset(height)
            } else {
                area
            };
            let output = tab_scroll(ui, &format!("board/posts/{workspace}"), area, |ui, area| {
                area.show_viewport(ui, |ui, viewport| {
                    ui.set_min_size(Vec2::new(width, height));
                    let origin = ui.min_rect().min;
                    let first = ends.partition_point(|&end| end <= viewport.top());
                    let mut top = first.checked_sub(1).map_or(0.0, |previous| ends[previous]);
                    for (&index, &end) in board.matches.iter().zip(ends).skip(first) {
                        if top >= viewport.bottom() {
                            break;
                        }
                        let post = &feed.posts[index];
                        let rect = Rect::from_min_max(
                            origin + Vec2::new(0.0, top),
                            origin + Vec2::new(width, end),
                        );
                        if post_row(ui, p, post, rect) {
                            board.detail = Some(post.id);
                        }
                        top = end;
                    }
                })
            });
            if output.state.clamped_offset().y + output.inner_rect.height() + 1.0
                < output.content_size.y
            {
                board.follow = false;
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

fn scroll() -> ScrollArea {
    ScrollArea::vertical().auto_shrink([false, false])
}

fn find_post(feed: &Feed, id: u64) -> Option<&Post> {
    let index = feed.posts.binary_search_by_key(&id, |p| p.id).ok()?;
    feed.posts.get(index)
}

fn composer(ui: &mut Ui, p: &Palette, workspace: &str, draft: &mut Draft) -> bool {
    let mut post = false;
    let pending = draft.pending.is_some();
    if let Some(reason) = &draft.error {
        notice(ui, p, Icon::TriangleAlert, Tone::Danger, reason);
        ui.add_space(8.0);
    }
    ui.add_enabled_ui(!pending, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // As wide as it was in the frame before, since the field comes first.
            let id = Id::unique("board-post-width");
            let button = ui.data(|d| d.get_temp(id)).unwrap_or(ui_row(52.0));
            let width = ui.available_width() - button - 8.0;
            let field = text_field(
                ui,
                p,
                ("board-message", workspace),
                &mut draft.text,
                "Post or @mention an agent",
                width,
                Default::default(),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_enabled_ui(!draft.text.trim().is_empty(), |ui| {
                let button = TextButton::new(ButtonKind::Primary, "Post");
                let button = if pending { button.busy() } else { button };
                let resp = button.show(ui, p);
                if ui.data(|d| d.get_temp(id)) != Some(resp.rect.width()) {
                    ui.data_mut(|d| d.insert_temp(id, resp.rect.width()));
                    ui.ctx().request_repaint();
                }
                post = resp.clicked() || enter;
            });
        });
    });
    post
}

const POST_ROWS: usize = 3;

/// Agents are told from people, who have no conversation to open.
fn author_color(p: &Palette, post: &Post) -> Color32 {
    if post.agent_id.is_some() { p.accent_bright } else { p.foreground }
}

fn post_text(ui: &Ui, text: &str, width: f32) -> Arc<egui::Galley> {
    let width = width - 2.0 * INSET;
    // No letter is narrower than 3 px, so what follows is never seen.
    let text = text.chars().take(width.max(0.0) as usize).collect();
    let font = ui_font(Weight::Regular, 13.0);
    let mut job = LayoutJob::simple(text, font, Color32::PLACEHOLDER, width);
    job.wrap.max_rows = POST_ROWS;
    elided_galley(ui.painter(), job)
}

/// Above the author, from there to the text, and below the text.
fn post_gaps() -> [f32; 3] {
    [ui_row(10.0), ui_row(21.0), ui_row(11.0)]
}

fn post_height(ui: &Ui, text: &str, width: f32) -> f32 {
    let height = post_gaps().iter().sum::<f32>() + post_text(ui, text, width).size().y;
    height.round_to_pixels(ui.pixels_per_point())
}

fn post_row(ui: &mut Ui, p: &Palette, post: &Post, rect: Rect) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(post.id), Sense::click());
    let inner = rect.shrink2(Vec2::new(INSET, 0.0));
    let is_lit = resp.hovered() || resp.has_focus();
    paint_hover(ui, p, resp.id, rect.shrink(2.0), 6.into(), is_lit);
    let [above, author, _] = post_gaps();
    let center = inner.top() + above + ui_row(9.0);
    let stamp = paint_cached_text(
        ui.painter(),
        Pos2::new(inner.right(), center),
        Align2::RIGHT_CENTER,
        format!("#{} · {}", post.id, clock_time(&post.time)),
        ui_font(Weight::Regular, 12.0),
        p.foreground_muted,
    );
    paint_truncated_text(
        ui.painter(),
        inner.left(),
        center,
        stamp.left() - inner.left() - 8.0,
        &post.author,
        ui_font(Weight::Medium, 13.0),
        author_color(p, post),
    );
    let text = post_text(ui, &post.text, rect.width());
    let at = Pos2::new(inner.left(), inner.top() + above + author);
    ui.painter().galley(at, text, p.foreground);
    let line = Pos2::new(rect.left(), rect.bottom() - 1.0);
    paint_hairline(ui, p, Rect::from_min_max(line, rect.max));
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Open post {} by {}. {}", post.id, post.author, post.text),
        )
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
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

    #[test]
    fn rows_are_as_tall_as_their_text_and_only_those_in_view_are_painted() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(
            serde_json::from_value(json!({"features":{"workspaceBoard":true}})).unwrap(),
        );
        state.selected_workspace_id = Some("w".into());
        state.show_right_explorer = true;
        state.right_explorer_width = 340.0;
        state.explorer.active_tab = ExplorerTab::Board;
        state.sync_board(true);
        let long = "The names of the tokens changed. ".repeat(12);
        let posts: Vec<_> = (1..=200)
            .map(|id| json!({"id": id, "author": "A", "text": if id % 2 == 0 { &long } else { "Done" }}))
            .collect();
        state.board.feed = Some(serde_json::from_value(json!({"posts": posts})).unwrap());
        state.board.filter();
        let render = |state: &mut AppState| {
            let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 560.0));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| show_right_explorer(ui, state));
            out.textures_delta.clear();
            let is_post = |s: &egui::epaint::ClippedShape| match &s.shape {
                egui::Shape::Text(t) => t.galley.text() == "Done",
                _ => false,
            };
            out.shapes.iter().filter(|s| is_post(s)).count()
        };
        render(&mut state);
        assert!((1..12).contains(&render(&mut state)));
        let ends = state.board.row_ends.1.clone();
        assert_eq!(ends.len(), 200);
        assert!(ends[1] - ends[0] > ends[0] + 20.0, "{:?}", &ends[..2]);
        // Another width or another search needs other heights.
        state.right_explorer_width = 700.0;
        render(&mut state);
        assert!(state.board.row_ends.1[1] <= ends[1]);
        assert_ne!(state.board.row_ends.0, None);
        state.board.query = "done".into();
        state.board.filter();
        render(&mut state);
        assert_eq!(state.board.row_ends.1.len(), 100);
    }
}
