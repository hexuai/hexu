use super::{MARGIN, sub_bar, sub_bar_height, tab_scroll};
use crate::display::{plural, relative_time, single_line_summary};
use crate::icons::Icon;
use crate::protocol::{AgentStatus, ProviderSubagentDescriptor};
use crate::state::AppState;
use crate::subagents::{order_provider_subagents_tree, swarm_title_of};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::subagents::{ARCHIVE_FINISHED, Link, child_row};
use crate::ui::widgets::{
    ButtonKind, IconButton, TextButton, empty_state, hairline, menu_separator, muted,
    paint_cached_text, paint_hover, paint_status_indicator, paint_truncated_text, pointer_in,
    tooltip,
};
use egui::{Align, Align2, CornerRadius, Layout, Pos2, ScrollArea, Sense, Ui, Vec2, WidgetInfo};
use fastframe_fonts::Weight;

enum PanelAction {
    Link(Link),
    BackToCoordinator,
}

pub(super) fn show(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    let Some(agent_id) = state.selected_agent_id.clone() else {
        empty_state(
            ui,
            p,
            Icon::Bot,
            "Subagents & swarm",
            "Select an agent to inspect its subagents and swarm workers.",
            None,
        );
        return;
    };
    let paseo_children: Vec<String> = state.subagents.of(&agent_id).to_vec();
    let provider_children: Vec<ProviderSubagentDescriptor> =
        state.provider_subagents_of(&agent_id).to_vec();
    let total = paseo_children.len() + provider_children.len();
    if total == 0 {
        empty_state(
            ui,
            p,
            Icon::Bot,
            "No subagents yet",
            "Subagents and Antigravity swarm workers started by this agent appear here.",
            None,
        );
        return;
    }

    let mut action = None;
    let viewing_subagent = state
        .viewing_provider_subagent
        .as_ref()
        .filter(|(parent, _)| parent == &agent_id)
        .map(|(_, sub)| sub.clone());

    sub_bar(ui, p, sub_bar_height(), |ui| {
        if viewing_subagent.is_some()
            && TextButton::new(ButtonKind::Ghost, "Coordinator")
                .icon(Icon::ArrowLeft)
                .show(ui, p)
                .clicked()
        {
            action = Some(PanelAction::BackToCoordinator);
        } else {
            ui.label(
                egui::RichText::new(plural(total, "member"))
                    .font(ui_font(Weight::Medium, 12.0))
                    .color(p.foreground_muted),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if state.has_finished_subagents(&agent_id)
                && IconButton::new(Icon::Archive, ARCHIVE_FINISHED)
                    .danger()
                    .show(ui, p)
                    .clicked()
            {
                action = Some(PanelAction::Link(Link::ArchiveFinished(agent_id.clone())));
            }
        });
    });

    if let Some(swarm_title) = swarm_title_of(&provider_children) {
        show_swarm_banner(ui, p, swarm_title, &provider_children);
        hairline(ui, p);
    }

    let area = ScrollArea::vertical().auto_shrink([false, false]);
    let scroll_key = format!("explorer_subagents/{agent_id}");
    tab_scroll(ui, &scroll_key, area, |ui, area| {
        area.show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(MARGIN as i8, 6))
                .show(ui, |ui| {
                    if !paseo_children.is_empty() {
                        section_heading(ui, p, "Paseo subagents", paseo_children.len());
                        for id in paseo_children.iter().rev() {
                            if let Some(link) = child_row(ui, state, p, id) {
                                action = Some(PanelAction::Link(link));
                            }
                        }
                    }
                    if !paseo_children.is_empty() && !provider_children.is_empty() {
                        menu_separator(ui, p);
                    }
                    if !provider_children.is_empty() {
                        let has_swarm = provider_children.iter().any(ProviderSubagentDescriptor::is_swarm);
                        let label = if has_swarm {
                            "Swarm roster & internal subagents"
                        } else {
                            "Provider subagents"
                        };
                        section_heading(ui, p, label, provider_children.len());
                        for (depth, desc) in order_provider_subagents_tree(&provider_children) {
                            if let Some(link) = roster_member_row(
                                ui,
                                state,
                                p,
                                desc,
                                depth,
                                viewing_subagent.as_deref() == Some(desc.id.as_str()),
                            ) {
                                action = Some(PanelAction::Link(link));
                            }
                        }
                    }
                });
        })
    });

    match action {
        Some(PanelAction::BackToCoordinator) => state.close_provider_subagent(),
        Some(PanelAction::Link(Link::Open(id))) => state.select_agent(id),
        Some(PanelAction::Link(Link::Detach(id))) => state.detach_confirm_agent = Some(id),
        Some(PanelAction::Link(Link::Archive(id))) => state.ask_to_archive_agent(id),
        Some(PanelAction::Link(Link::ArchiveFinished(id))) => state.archive_finished_subagents(&id),
        Some(PanelAction::Link(Link::OpenProvider { parent_id, id })) => {
            state.open_provider_subagent(parent_id, id);
        }
        Some(PanelAction::Link(Link::ArchiveProvider { parent_id, id })) => {
            state.archive_provider_subagent(parent_id, id);
        }
        None => {}
    }
}

fn show_swarm_banner(
    ui: &mut Ui,
    p: &Palette,
    swarm_title: &str,
    members: &[ProviderSubagentDescriptor],
) {
    let mut working = 0usize;
    let mut waiting = 0usize;
    let mut stopped = 0usize;
    let mut killed = 0usize;
    let mut failed = 0usize;
    for desc in members {
        match desc.state_label() {
            "working" | "running" => working += 1,
            "waiting" | "done" => waiting += 1,
            "stopped" => stopped += 1,
            "killed" | "canceled" => killed += 1,
            _ => failed += 1,
        }
    }
    let mut counts = Vec::new();
    if working > 0 {
        counts.push(format!("{working} working"));
    }
    if waiting > 0 {
        counts.push(format!("{waiting} waiting"));
    }
    if stopped > 0 {
        counts.push(format!("{stopped} stopped"));
    }
    if killed > 0 {
        counts.push(format!("{killed} killed"));
    }
    if failed > 0 {
        counts.push(format!("{failed} failed"));
    }
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                egui::RichText::new(swarm_title)
                    .font(ui_font(Weight::Medium, 13.0))
                    .color(p.foreground),
            );
            if !counts.is_empty() {
                ui.label(muted(p, counts.join(" · ")));
            }
        });
}

fn section_heading(ui: &mut Ui, p: &Palette, label: &str, count: usize) {
    let size = Vec2::new(ui.available_width(), ui_row(24.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    paint_cached_text(
        ui.painter(),
        Pos2::new(rect.left() + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        ui_font(Weight::Medium, 11.0),
        p.foreground_muted,
    );
    paint_cached_text(
        ui.painter(),
        Pos2::new(rect.right() - 4.0, rect.center().y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        ui_font(Weight::Regular, 11.0),
        p.foreground_extra_muted,
    );
}

fn roster_member_row(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    desc: &ProviderSubagentDescriptor,
    depth: usize,
    selected: bool,
) -> Option<Link> {
    let status = desc.agent_status();
    let state_label = desc.state_label();
    let model_or_provider: std::borrow::Cow<'_, str> = if let Some(model) = desc.swarm_model() {
        std::borrow::Cow::Borrowed(model)
    } else if desc.is_swarm() {
        std::borrow::Cow::Borrowed("Swarm worker")
    } else if desc.provider.trim().is_empty() {
        std::borrow::Cow::Borrowed("Internal subagent")
    } else {
        crate::display::provider_label_cow(desc.provider.trim())
    };
    let preview = desc
        .description
        .as_deref()
        .map(|text| single_line_summary(text, 96))
        .filter(|s| !s.is_empty() && s != desc.display_title());
    let row_h = if preview.is_some() { ui_row(54.0) } else { ui_row(40.0) };
    let size = Vec2::new(ui.available_width(), row_h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered() || resp.has_focus() || pointer_in(ui, rect);
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), p.surface_sidebar_selected);
    } else {
        paint_hover(ui, p, resp.id, rect, CornerRadius::same(6), hovered);
    }

    let indent = (depth.min(4) as f32) * 14.0;
    let top_y = rect.top() + ui_row(13.0);
    let mark_at = Pos2::new(rect.left() + 14.0 + indent, top_y);
    paint_status_indicator(ui.painter(), mark_at, status, p, state.anim_time());

    let mut right = rect.right() - 8.0;
    let mut archive = false;
    let can_archive = status != AgentStatus::Running;
    if hovered && can_archive {
        archive = IconButton::new(Icon::Archive, "Archive subagent")
            .small()
            .danger()
            .show_at(ui, p, Pos2::new(right - 8.0, top_y), resp.id.with("archive"))
            .clicked();
        right -= 26.0;
    } else {
        if let Ok(ts) = desc.updated_at.parse::<jiff::Timestamp>() {
            let text = relative_time(ts.as_second(), state.frame_now_secs);
            let painted = paint_cached_text(
                ui.painter(),
                Pos2::new(right, top_y),
                Align2::RIGHT_CENTER,
                text,
                ui_font(Weight::Regular, 11.0),
                p.foreground_extra_muted,
            );
            right -= painted.width() + 8.0;
        }
        let state_color = match status {
            AgentStatus::Running => p.dot_running,
            AgentStatus::Failed => p.dot_danger,
            AgentStatus::RateLimited => p.dot_rate_limit,
            _ => p.foreground_muted,
        };
        let painted = paint_cached_text(
            ui.painter(),
            Pos2::new(right, top_y),
            Align2::RIGHT_CENTER,
            state_label,
            ui_font(Weight::Medium, 11.0),
            state_color,
        );
        right -= painted.width() + 8.0;
    }

    let left = rect.left() + 28.0 + indent;
    let title = desc.display_title();
    paint_truncated_text(
        ui.painter(),
        left,
        top_y,
        (right - left).max(0.0),
        title,
        ui_font(if selected { Weight::Medium } else { Weight::Regular }, 13.0),
        p.foreground,
    );
    let meta_y = top_y + ui_row(16.0);
    paint_truncated_text(
        ui.painter(),
        left,
        meta_y,
        (rect.right() - 8.0 - left).max(0.0),
        model_or_provider.as_ref(),
        ui_font(Weight::Regular, 11.0),
        p.foreground_extra_muted,
    );
    if let Some(preview) = preview.as_deref() {
        let preview_y = meta_y + ui_row(15.0);
        paint_truncated_text(
            ui.painter(),
            left,
            preview_y,
            (rect.right() - 8.0 - left).max(0.0),
            preview,
            ui_font(Weight::Regular, 11.0),
            p.foreground_muted,
        );
    }

    let resp = match desc
        .subtitle
        .as_deref()
        .or(desc.description.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(tip) => tooltip(resp, p, tip, None),
        None => resp,
    };
    let spoken = format!("{title}, {state_label}, {model_or_provider}");
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, &spoken));
    if archive {
        Some(Link::ArchiveProvider {
            parent_id: desc.parent_agent_id.clone(),
            id: desc.id.clone(),
        })
    } else {
        resp.clicked().then(|| Link::OpenProvider {
            parent_id: desc.parent_agent_id.clone(),
            id: desc.id.clone(),
        })
    }
}
