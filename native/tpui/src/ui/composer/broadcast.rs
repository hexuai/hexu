use super::DISC;
use crate::display::plural;
use crate::icons::Icon;
use crate::keybindings::ShortcutAction;
use crate::protocol::AgentStatus;
use crate::state::AppState;
use crate::tabs_layout::SplitPreset;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::subagents::pill_frame;
use crate::ui::widgets::{
    CONTROL_HEIGHT, MenuRow, hover_fill, menu_caption, menu_row, menu_row_height, menu_separator,
    paint_checkbox, paint_hover, paint_icon, paint_status_indicator, paint_truncated_text,
    pointer_in, row_galley_top, tooltip,
};
use egui::emath::GuiRounding as _;
use egui::{Align, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;

pub(super) enum BroadcastAction {
    Toggle(String),
    FocusTab(String),
    Remove(String),
    AllOpenTabs,
    AllSplitPanes,
    Group(String),
    SplitTargets(SplitPreset),
    StopRunning,
    Clear,
}

/// Shows the active multi-send mission-control strip above the composer frame.
pub(super) fn show_broadcast_bar(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    targets: &[String],
) -> Option<BroadcastAction> {
    let mut action = None;
    let area = ui.available_rect_before_wrap();
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::left_to_right(Align::Min).with_main_wrap(true)),
    );
    row.spacing_mut().item_spacing = Vec2::splat(6.0);

    let mut running_count = 0usize;
    let mut asking_count = 0usize;
    for id in targets {
        if let Some(entry) = state.agents.get(id) {
            match entry.snapshot.agent_status() {
                AgentStatus::Running => running_count += 1,
                AgentStatus::NeedsInput => asking_count += 1,
                _ => {}
            }
        }
    }

    // Leading status badge with live cohort pulse
    let header_text = if asking_count > 0 {
        format!("Multi-send · {}, {asking_count} waiting", plural(targets.len(), "tab"))
    } else if running_count > 0 {
        format!("Multi-send · {}, {running_count} running", plural(targets.len(), "tab"))
    } else {
        format!("Multi-send · {}", plural(targets.len(), "tab"))
    };
    let font = ui_font(Weight::Medium, 12.0);
    let galley = row
        .painter()
        .layout_no_wrap(header_text, font.clone(), p.accent_text());
    let (hrect, _, _) = pill_frame(&mut row, p, 14.0 + 5.0 + galley.size().x, true);
    let hcy = hrect.center().y;
    paint_icon(&row, Icon::Users, Pos2::new(hrect.left() + 7.0, hcy), 13.0, p.accent_text());
    row.painter().galley(
        Pos2::new(hrect.left() + 19.0, row_galley_top(row.painter(), hcy, &galley)),
        galley,
        p.accent_text(),
    );

    // Interactive target chips: click body to jump to tab, click X to remove from multi-send
    const MAX_CHIPS: usize = 6;
    for id in targets.iter().take(MAX_CHIPS) {
        let Some(entry) = state.agents.get(id) else {
            continue;
        };
        let is_active = state.selected_agent_id.as_deref() == Some(id.as_str());
        let title = entry.snapshot.display_title();
        let chip_font = ui_font(if is_active { Weight::Medium } else { Weight::Regular }, 12.0);
        let title_w = row
            .painter()
            .layout_no_wrap(title.to_owned(), chip_font.clone(), p.foreground)
            .size()
            .x
            .min(120.0);
        let chip_w = 16.0 + title_w + 18.0;
        let (crect, resp, _) = pill_frame(&mut row, p, chip_w, is_active);
        let ccy = crect.center().y;
        let status = entry.snapshot.agent_status();
        if status != AgentStatus::Idle {
            paint_status_indicator(
                row.painter(),
                Pos2::new(crect.left() + 5.0, ccy),
                status,
                p,
                state.anim_time(),
            );
        } else {
            let dot_color = state
                .tab_groups
                .group_of(id)
                .map_or(p.accent_bright, |g| g.color.color(p.dark));
            row.painter()
                .circle_filled(Pos2::new(crect.left() + 5.0, ccy), 3.0, dot_color);
        }
        paint_truncated_text(
            row.painter(),
            crect.left() + 16.0,
            ccy,
            title_w + 1.0,
            title,
            chip_font,
            p.foreground,
        );
        let close_center = Pos2::new(crect.right() - 5.0, ccy);
        let close_hit = Rect::from_center_size(close_center, Vec2::splat(16.0));
        let close_resp = row.interact(close_hit, row.scope_id().with(("bc_rm", id)), Sense::click());
        let close_tint = if close_resp.hovered() {
            p.foreground
        } else {
            p.foreground_muted
        };
        paint_icon(&row, Icon::X, close_center, 11.0, close_tint);
        if tooltip(close_resp, p, &format!("Remove {title} from multi-send"), None).clicked() {
            action = Some(BroadcastAction::Remove(id.clone()));
        } else if tooltip(resp, p, &format!("Focus {title}"), None).clicked() {
            action = Some(BroadcastAction::FocusTab(id.clone()));
        }
    }
    if targets.len() > MAX_CHIPS {
        let more_text = format!("+{} more", targets.len() - MAX_CHIPS);
        let mg = row
            .painter()
            .layout_no_wrap(more_text, ui_font(Weight::Regular, 12.0), p.foreground_muted);
        let (mrect, _, _) = pill_frame(&mut row, p, mg.size().x, false);
        row.painter().galley(
            Pos2::new(mrect.left(), row_galley_top(row.painter(), mrect.center().y, &mg)),
            mg,
            p.foreground_muted,
        );
    }

    // One-click Stop All when 2+ targeted tabs are running
    if running_count >= 2 {
        let stop_label = format!("Stop {running_count}");
        let stop_g = row
            .painter()
            .layout_no_wrap(stop_label, font.clone(), p.status_danger);
        let (strect, stresp, _) = pill_frame(&mut row, p, 14.0 + 4.0 + stop_g.size().x, false);
        let stcy = strect.center().y;
        paint_icon(&row, Icon::CircleStop, Pos2::new(strect.left() + 7.0, stcy), 12.0, p.status_danger);
        row.painter().galley(
            Pos2::new(strect.left() + 18.0, row_galley_top(row.painter(), stcy, &stop_g)),
            stop_g,
            p.status_danger,
        );
        if tooltip(stresp, p, "Stop all running multi-send agents", None).clicked() {
            action = Some(BroadcastAction::StopRunning);
        }
    }

    // Smart Split / Grid button for broadcast targets
    if targets.len() >= 2 {
        let (preset, label, icon, tip) = if targets.len() >= 3 {
            (
                SplitPreset::Grid2x2,
                "Grid",
                Icon::Blocks,
                "View all multi-send tabs in a 2×2 grid",
            )
        } else {
            (
                SplitPreset::SideBySide,
                "Split",
                Icon::Columns2,
                "Show these tabs side by side",
            )
        };
        let split_g = row
            .painter()
            .layout_no_wrap(label.into(), font.clone(), p.foreground);
        let (srect, sresp, _) = pill_frame(&mut row, p, 14.0 + 4.0 + split_g.size().x, false);
        let scy = srect.center().y;
        paint_icon(&row, icon, Pos2::new(srect.left() + 7.0, scy), 12.0, p.foreground_muted);
        row.painter().galley(
            Pos2::new(srect.left() + 18.0, row_galley_top(row.painter(), scy, &split_g)),
            split_g,
            p.foreground,
        );
        if tooltip(sresp, p, tip, None).clicked() {
            action = Some(BroadcastAction::SplitTargets(preset));
        }
    }

    // Clear button
    let clear_g = row
        .painter()
        .layout_no_wrap("Clear".into(), font, p.foreground_muted);
    let (clrect, clresp, _) = pill_frame(&mut row, p, clear_g.size().x, false);
    row.painter().galley(
        Pos2::new(clrect.left(), row_galley_top(row.painter(), clrect.center().y, &clear_g)),
        clear_g,
        p.foreground_muted,
    );
    if tooltip(clresp, p, "Return to sending to active tab only", None).clicked() {
        action = Some(BroadcastAction::Clear);
    }

    let h = row.min_rect().height();
    if h > 0.0 {
        ui.add_space(h + 6.0);
    }
    action
}

/// Multi-send button & target checklist popover in the composer toolbar. Returns width consumed.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_broadcast_picker(
    ui: &Ui,
    state: &AppState,
    p: &Palette,
    right_edge: f32,
    cy: f32,
    composer_id: egui::Id,
    broadcast_count: usize,
    action: &mut Option<BroadcastAction>,
) -> f32 {
    let active = state.broadcast.active && broadcast_count > 0;
    let count_text = active.then(|| broadcast_count.to_string());
    let font = ui_font(Weight::Medium, 12.0);
    let count_galley = count_text
        .as_ref()
        .map(|t| ui.painter().layout_no_wrap(t.clone(), font.clone(), p.accent_bright));
    let height = ui_row(CONTROL_HEIGHT).min(DISC);
    let width = match &count_galley {
        Some(g) => (8.0 + 14.0 + 4.0 + g.size().x + 8.0).ceil(),
        None => DISC,
    };
    let rect = Rect::from_min_size(
        Pos2::new(right_edge - width, cy - height * 0.5).round_to_pixels(ui.pixels_per_point()),
        Vec2::new(width, height),
    );
    let btn_id = composer_id.with("broadcast_btn");
    let popup_id = composer_id.with("broadcast_popup");
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let resp = ui.interact(rect, btn_id, Sense::click());
    let hot = resp.hovered() || resp.has_focus() || open;

    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), p.accent_tint(0.18));
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, p.accent_bright.gamma_multiply(0.6)),
            StrokeKind::Inside,
        );
    } else if hot {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), hover_fill(p));
    }

    let tint = if active {
        p.accent_bright
    } else if hot {
        p.foreground
    } else {
        p.foreground_muted
    };
    if let Some(galley) = count_galley {
        paint_icon(ui, Icon::Users, Pos2::new(rect.left() + 14.0, cy), 14.0, tint);
        ui.painter().galley(
            Pos2::new(rect.left() + 25.0, row_galley_top(ui.painter(), cy, &galley)),
            galley,
            tint,
        );
    } else {
        paint_icon(ui, Icon::Users, rect.center(), 15.0, tint);
    }

    let tip = if active {
        format!("Multi-send to {}, click to choose", plural(broadcast_count, "tab"))
    } else {
        "Send to multiple tabs at once".to_owned()
    };
    let keys = state.config.keybindings.display_for(ShortcutAction::ToggleBroadcast);
    let resp = tooltip(resp, p, &tip, Some(&keys));

    egui::Popup::menu(&resp)
        .id(popup_id)
        .gap(6.0)
        .align(egui::RectAlign::TOP_END)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(280.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            menu_caption(ui, p, "Send to");
            let caption_only = ui.min_rect().height();

            let open_tabs = state.visual_workspace_tabs();
            let open_count = open_tabs.len();
            let all_count = plural(open_count, "tab");
            if open_count > 1
                && menu_row(
                    ui,
                    p,
                    MenuRow {
                        icon: Some(Icon::Users),
                        label: "All tabs of this workspace",
                        detail: &all_count,
                        detail_at_edge: true,
                        ..Default::default()
                    },
                )
                .clicked()
            {
                *action = Some(BroadcastAction::AllOpenTabs);
            }

            if state.is_split() {
                let split_count = state.split_visible_agents().len();
                let split_count = plural(split_count, "pane");
                if menu_row(
                    ui,
                    p,
                    MenuRow {
                        icon: Some(Icon::Columns2),
                        label: "All panes",
                        detail: &split_count,
                        detail_at_edge: true,
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    *action = Some(BroadcastAction::AllSplitPanes);
                }
            }

            for group in &state.tab_groups.groups {
                let count = group
                    .members
                    .iter()
                    .filter(|id| state.agents.contains_key(*id))
                    .count();
                if count == 0 {
                    continue;
                }
                let gname = if group.name.trim().is_empty() {
                    "Tab group"
                } else {
                    group.name.trim()
                };
                let tabs = plural(count, "tab");
                let color = group.color.color(p.dark);
                if menu_row(
                    ui,
                    p,
                    MenuRow {
                        swatch: Some([color, color]),
                        label: gname,
                        detail: &tabs,
                        detail_at_edge: true,
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    *action = Some(BroadcastAction::Group(group.id.clone()));
                }
            }

            if active {
                if menu_row(
                    ui,
                    p,
                    MenuRow {
                        icon: Some(Icon::X),
                        label: "Clear multi-send",
                        ..Default::default()
                    },
                )
                .clicked()
                {
                    *action = Some(BroadcastAction::Clear);
                    ui.close();
                }
            }

            // Build candidate checklist: workspace tabs + split panes + active targets + other open tabs
            let mut candidates: Vec<String> = open_tabs;
            for id in state
                .split_visible_agents()
                .into_iter()
                .chain(state.broadcast.targets.iter().cloned())
                .chain(state.open_tabs.iter().cloned())
            {
                if state.agents.contains_key(&id) && !candidates.contains(&id) {
                    candidates.push(id);
                }
            }

            if !candidates.is_empty() {
                if ui.min_rect().height() > caption_only {
                    menu_separator(ui, p);
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for id in &candidates {
                        let Some(entry) = state.agents.get(id) else {
                            continue;
                        };
                        let checked = state.broadcast.is_targeted(id);
                        let size = Vec2::new(ui.available_width(), menu_row_height());
                        let (r, r_resp) = ui.allocate_exact_size(size, Sense::click());
                        let r_hot = r_resp.has_focus() || pointer_in(ui, r);
                        paint_hover(ui, p, r_resp.id, r, CornerRadius::same(5), r_hot);
                        let rcy = r.center().y;
                        // The box and the name line up with the icons and labels of the rows above.
                        paint_checkbox(ui, p, Pos2::new(r.left() + 15.0, rcy), checked);
                        let tx = r.left() + 30.0;
                        let mut right = r.right() - 8.0;
                        let status = entry.snapshot.agent_status();
                        if status != AgentStatus::Idle {
                            let center = Pos2::new(right - 7.0, rcy);
                            paint_status_indicator(ui.painter(), center, status, p, state.anim_time());
                            right -= 22.0;
                        }
                        if let Some(group) = state.tab_groups.group_of(id) {
                            let center = Pos2::new(right - 7.0, rcy);
                            ui.painter().circle_filled(center, 3.0, group.color.color(p.dark));
                            right -= 22.0;
                        }
                        paint_truncated_text(
                            ui.painter(),
                            tx,
                            rcy,
                            right - tx,
                            entry.snapshot.display_title(),
                            ui_font(Weight::Regular, 13.0),
                            p.foreground,
                        );
                        r_resp.widget_info(|| {
                            let title = entry.snapshot.display_title();
                            egui::WidgetInfo::selected(egui::Role::CheckBox, true, checked, title)
                        });
                        if r_resp.clicked() {
                            *action = Some(BroadcastAction::Toggle(id.clone()));
                        }
                    }
                });
            }
        });

    width
}
