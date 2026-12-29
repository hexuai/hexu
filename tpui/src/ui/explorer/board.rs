use super::{MARGIN, sub_bar, sub_bar_height, tab_scroll};
use crate::board::{Draft, Feed, Post};
use crate::icons::Icon;
use crate::state::{AppState, ConnectionState, clock_time};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::widgets::{
    ButtonKind, IconButton, TextButton, copy_button, elided_galley, empty_state, muted,
    paint_hover, paint_truncated_text, search_field, segmented_control, text_field, toggle_switch,
};
use egui::{
    Align, Align2, Key, Layout, Pos2, RichText, ScrollArea, Sense, Ui, Vec2, text::LayoutJob,
};
use fastframe_fonts::Weight;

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
            if board.members_open {
                ui.label(muted(p, format!("{} agents", feed.members.len())));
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
                    let label = format!("@{}  ·  {status}", member.handle);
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
                        ui.label(RichText::new(&post.author).color(p.accent_bright).strong());
                        ui.label(muted(p, format!("#{}  ·  {}", post.id, post.time)));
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
                        ui.add_space(10.0);
                        ui.add(egui::Label::new(&post.text).wrap().selectable(true));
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
            let height = ui_row(88.0);
            let area = scroll().stick_to_bottom(board.follow);
            let area = if jump {
                area.vertical_scroll_offset(height * board.matches.len() as f32)
            } else {
                area
            };
            let output = tab_scroll(ui, &format!("board/posts/{workspace}"), area, |ui, area| {
                area.show_rows(ui, height, board.matches.len(), |ui, range| {
                    for &index in &board.matches[range] {
                        let post = &feed.posts[index];
                        if post_row(ui, p, post, height) {
                            board.detail = Some(post.id);
                        }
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
    ui.spacing_mut().item_spacing = Vec2::splat(6.0);
    if let Some(reason) = &draft.error {
        ui.label(RichText::new(reason).color(p.status_danger));
    }
    ui.add_enabled_ui(!pending, |ui| {
        ui.horizontal(|ui| {
            let width = ui.available_width() - ui_row(if pending { 94.0 } else { 64.0 });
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
                let button = TextButton::new(
                    ButtonKind::Primary,
                    if pending { "Posting…" } else { "Post" },
                );
                post = button.show(ui, p).clicked() || enter;
            });
        });
    });
    post
}

fn post_row(ui: &mut Ui, p: &Palette, post: &Post, height: f32) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let inner = rect.shrink2(Vec2::new(12.0, ui_row(8.0)));
    paint_hover(
        ui,
        p,
        resp.id,
        rect.shrink(2.0),
        6.into(),
        resp.hovered() || resp.has_focus(),
    );
    let time = format!("#{}  ·  {}", post.id, clock_time(&post.time));
    let stamp = ui.painter().text(
        inner.right_top(),
        Align2::RIGHT_TOP,
        time,
        ui_font(Weight::Regular, 11.5),
        p.foreground_muted,
    );
    let tone = if post.agent_id.is_some() {
        p.accent_bright
    } else {
        p.foreground
    };
    paint_truncated_text(
        ui.painter(),
        inner.left(),
        inner.top() + ui_row(8.0),
        stamp.left() - inner.left() - 8.0,
        &post.author,
        ui_font(Weight::Medium, 13.0),
        tone,
    );
    let mut job = LayoutJob::simple(
        post.text.clone(),
        ui_font(Weight::Regular, 13.0),
        p.foreground,
        inner.width(),
    );
    job.wrap.max_rows = 3;
    let text = elided_galley(ui.painter(), job);
    ui.painter().galley(
        Pos2::new(inner.left(), inner.top() + ui_row(21.0)),
        text,
        p.foreground,
    );
    ui.painter().hline(
        inner.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0, p.border),
    );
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
}
