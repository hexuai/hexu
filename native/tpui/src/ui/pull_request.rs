//! The pull request of a workspace: the pill above the composer with its checks, and the mark in
//! the sidebar.

use crate::icons::Icon;
use crate::protocol::{PullRequest, PullRequestCheck, PullRequestState};
use crate::state::AppState;
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::subagents::{Mark, pill};
use crate::ui::widgets::{
    MENU_ROW_HEIGHT, MenuRow, cached_no_wrap_galley, hover_fill, menu_row, menu_separator, paint_icon,
    paint_truncated_text, row_galley_top, text_tooltip, tooltip, truncated_galley, wrapped_galley,
};
use egui::{Color32, CornerRadius, Pos2, Sense, Ui, Vec2};
use fastframe_fonts::Weight;

const MENU_WIDTH: f32 = 360.0;
/// Height of the checks before they scroll.
const CHECKS_HEIGHT: f32 = 240.0;

pub fn state_icon(state: PullRequestState, p: &Palette) -> (Icon, Color32) {
    match state {
        PullRequestState::Draft => (Icon::GitPullRequestDraft, p.foreground_muted),
        PullRequestState::Open => (Icon::GitPullRequest, p.status_success),
        PullRequestState::Merged => (Icon::GitMerge, p.status_merged),
        PullRequestState::Closed => (Icon::GitPullRequestClosed, p.status_danger),
    }
}

/// The checks in a few words: what failed, else what still runs, else that all is well. Without a
/// list there is nothing to count.
fn tally_mark(pull: &PullRequest, p: &Palette) -> Option<(Icon, Color32, String)> {
    let tally = pull.tally();
    let counted = |count: usize, word: &str| match pull.checks.as_deref() {
        Some([_, ..]) => format!("{count} {word}"),
        _ => format!("Checks {word}"),
    };
    if tally.failed > 0 {
        Some((Icon::CircleX, p.status_danger, counted(tally.failed, "failed")))
    } else if tally.running > 0 {
        Some((Icon::Clock, p.status_warning, counted(tally.running, "running")))
    } else if tally.passed > 0 {
        Some((Icon::CircleCheck, p.status_success, "Passed".to_owned()))
    } else {
        None
    }
}

fn check_mark(check: &PullRequestCheck, p: &Palette) -> (Icon, Color32) {
    match check.status.as_str() {
        "success" => (Icon::CircleCheck, p.status_success),
        "failure" => (Icon::CircleX, p.status_danger),
        "skipped" | "cancelled" => (Icon::SquareSlash, p.foreground_muted),
        _ => (Icon::Clock, p.status_warning),
    }
}

/// Shows the pull request of the selected workspace, with its checks in a menu.
pub fn show_pill(ui: &mut Ui, state: &AppState, p: &Palette) {
    let workspace = state.selected_workspace_id.as_ref().and_then(|id| state.workspaces.get(id));
    let Some((workspace, pull)) = workspace.and_then(|w| Some((w, w.pull_request()?))) else {
        return;
    };
    let pull_state = pull.state();
    let name = pull.name();
    let (icon, tint) = state_icon(pull_state, p);
    let label = match pull_state {
        PullRequestState::Merged | PullRequestState::Closed => format!("{name} {}", pull_state.label().to_lowercase()),
        _ => name.clone(),
    };
    let mut parts = vec![(Mark::Tinted(icon, tint), label)];
    // The checks of a finished pull request no longer matter.
    let checks = tally_mark(pull, p).filter(|_| pull_state.is_unfinished());
    if let Some((icon, tint, text)) = checks {
        parts.push((Mark::Tinted(icon, tint), text));
    }
    let popup_id = ui.make_persistent_id("composer_pull_request");
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let resp = pill(ui, state, p, &parts, open);
    let spoken = format!("{} {name}, {}", pull.noun(), pull_state.label().to_lowercase());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &spoken));
    egui::Popup::menu(&resp)
        .id(popup_id)
        .gap(4.0)
        .align(egui::RectAlign::TOP_START)
        .show(|ui| {
            ui.set_width(MENU_WIDTH);
            ui.spacing_mut().item_spacing.y = 0.0;
            show_menu(ui, p, pull, workspace.forge_name());
        });
    if !open {
        tooltip(resp, p, &pull.title, None);
    }
}

fn show_menu(ui: &mut Ui, p: &Palette, pull: &PullRequest, forge: &str) {
    show_heading(ui, p, pull);
    let pull_state = pull.state();
    if pull_state.is_unfinished() {
        let review = match pull.review_decision.as_deref() {
            Some("approved") => Some((Icon::CircleCheck, p.status_success, "Approved")),
            Some("changes_requested") => Some((Icon::CircleAlert, p.status_danger, "Changes requested")),
            Some("pending") => Some((Icon::Clock, p.foreground_muted, "Waiting for a review")),
            _ => None,
        };
        let conflict = pull.mergeable.as_deref() == Some("CONFLICTING");
        let conflict_text = format!("Conflicts with {}", pull.base_ref_name);
        let conflict = conflict.then_some((Icon::TriangleAlert, p.status_warning, conflict_text.as_str()));
        for (icon, tint, text) in review.into_iter().chain(conflict) {
            show_line(ui, p, icon, tint, text, "", false);
        }
    }
    let checks = pull.sorted_checks();
    if !checks.is_empty() {
        menu_separator(ui, p);
        let height = (checks.len() as f32 * ui_row(MENU_ROW_HEIGHT)).min(ui_row(CHECKS_HEIGHT));
        // The popup keeps the height of its first content otherwise.
        egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
            for check in checks {
                let (icon, tint) = check_mark(check, p);
                let url = check.url.as_deref().filter(|url| is_web_link(url));
                let note = match check.status.as_str() {
                    "skipped" => "Skipped",
                    "cancelled" => "Cancelled",
                    _ => check.duration.as_deref().unwrap_or_default(),
                };
                if show_line(ui, p, icon, tint, &check.name, note, url.is_some())
                    && let Some(url) = url
                {
                    if let Err(err) = crate::browser::open_external_url(url) {
                        log::warn!("failed to open check link: {err}");
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
            }
        });
    }
    if !is_web_link(&pull.url) {
        return;
    }
    menu_separator(ui, p);
    let label = format!("Open on {forge}");
    let open_row = MenuRow { icon: Some(Icon::ExternalLink), label: &label, ..Default::default() };
    if menu_row(ui, p, open_row).clicked() {
        if let Err(err) = crate::browser::open_external_url(&pull.url) {
            log::warn!("failed to open pull request link: {err}");
            ui.ctx().open_url(egui::OpenUrl::new_tab(&pull.url));
        }
    }
    let copy_row = MenuRow { icon: Some(Icon::Copy), label: "Copy link", ..Default::default() };
    if menu_row(ui, p, copy_row).clicked() {
        ui.ctx().copy_text(pull.url.clone());
    }
}

/// The title with the number, the state and the branches below it.
fn show_heading(ui: &mut Ui, p: &Palette, pull: &PullRequest) {
    let pad = Vec2::new(8.0, 6.0);
    let width = ui.available_width() - 2.0 * pad.x;
    let title = wrapped_galley(ui, pull.title.trim(), ui_font(Weight::Medium, 13.0), p.foreground, width);
    let gap = 2.0;
    let line = ui_row(18.0);
    let size = Vec2::new(ui.available_width(), (2.0 * pad.y + title.size().y + gap + line).ceil());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.min + pad;
    let cy = at.y + title.size().y + gap + line * 0.5;
    ui.painter().galley(at, title, p.foreground);

    let pull_state = pull.state();
    let (icon, tint) = state_icon(pull_state, p);
    paint_icon(ui, icon, Pos2::new(at.x + 7.0, cy), 14.0, tint);
    let font = ui_font(Weight::Regular, 12.0);
    let text = format!("{} {}", pull.name(), pull_state.label().to_lowercase());
    let galley = cached_no_wrap_galley(ui.painter(), &text, font.clone(), p.foreground_muted);
    let mut left = at.x + 20.0;
    let top = row_galley_top(ui.painter(), cy, &galley);
    let taken = galley.size().x;
    ui.painter().galley(Pos2::new(left, top), galley, p.foreground_muted);
    left += taken + 12.0;
    if !pull.head_ref_name.is_empty() && !pull.base_ref_name.is_empty() {
        // A long branch is cut before the one it goes into.
        let color = p.foreground_extra_muted;
        let base = format!(" into {}", pull.base_ref_name);
        let base = truncated_galley(ui.painter(), &base, font.clone(), color, width * 0.4);
        let room = rect.right() - pad.x - left - base.size().x;
        let shown = paint_truncated_text(ui.painter(), left, cy, room, &pull.head_ref_name, font.clone(), color);
        let at = Pos2::new(left + shown, row_galley_top(ui.painter(), cy, &base));
        ui.painter().galley(at, base, color);
        if shown > room - 12.0 {
            text_tooltip(resp, p, &format!("{} into {}", pull.head_ref_name, pull.base_ref_name), font);
        }
    }
}

/// A line of the menu with a coloured icon and a short note at its end. Returns whether it was
/// clicked, which only a line with a link can be.
fn show_line(ui: &mut Ui, p: &Palette, icon: Icon, tint: Color32, text: &str, note: &str, link: bool) -> bool {
    let size = Vec2::new(ui.available_width(), ui_row(MENU_ROW_HEIGHT));
    let sense = if link { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hot = link && (resp.hovered() || resp.has_focus());
    if hot {
        ui.painter().rect_filled(rect, CornerRadius::same(5), hover_fill(p));
    }
    let cy = rect.center().y;
    paint_icon(ui, icon, Pos2::new(rect.left() + 15.0, cy), 14.0, tint);
    let mut right = rect.right() - 8.0;
    if hot {
        paint_icon(ui, Icon::ExternalLink, Pos2::new(right - 7.0, cy), 14.0, p.foreground_muted);
        right -= 24.0;
    } else if !note.is_empty() {
        let galley = cached_no_wrap_galley(ui.painter(), note, ui_font(Weight::Regular, 12.0), p.foreground_extra_muted);
        right -= galley.size().x;
        let at = Pos2::new(right, row_galley_top(ui.painter(), cy, &galley));
        ui.painter().galley(at, galley, p.foreground_extra_muted);
        right -= 10.0;
    }
    let left = rect.left() + 30.0;
    let font = ui_font(Weight::Regular, 13.0);
    let room = right - left;
    let shown = paint_truncated_text(ui.painter(), left, cy, room, text, font.clone(), p.foreground);
    resp.widget_info(|| egui::WidgetInfo::labeled(if link { egui::Role::Link } else { egui::Role::Label }, true, text));
    let clicked = resp.clicked();
    if shown > room - 12.0 {
        text_tooltip(resp, p, text, font);
    }
    clicked
}

/// Links come from the forge, so only those a browser opens are followed.
pub fn is_web_link(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The pull request in a sidebar row, `size` wide around `center`, with a dot while a check fails.
pub fn paint_sidebar_mark(ui: &Ui, p: &Palette, pull: &PullRequest, center: Pos2, size: f32, behind: Color32) {
    let (icon, tint) = state_icon(pull.state(), p);
    paint_icon(ui, icon, center, size, tint);
    if pull.state().is_unfinished() && pull.tally().failed > 0 {
        let at = center + Vec2::new(size * 0.5 - 1.0, -size * 0.5 + 1.0);
        ui.painter().circle_filled(at, 4.0, behind);
        ui.painter().circle_filled(at, 2.5, p.dot_danger);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CheckTally, WorkspaceDescriptor};
    use serde_json::{Value, json};

    fn pull(value: Value) -> PullRequest {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_workspace_carries_the_pull_request_of_its_branch() {
        let workspace: WorkspaceDescriptor = serde_json::from_value(json!({
            "id": "w",
            "forge": "gitlab",
            "githubRuntime": { "pullRequest": {
                "url": "https://gitlab.com/a/b/-/merge_requests/7", "title": "T", "state": "open", "isMerged": false
            } }
        }))
        .unwrap();
        let pull = workspace.pull_request().unwrap();
        assert_eq!(("!7", "Merge request"), (pull.name().as_str(), pull.noun()));
        assert_eq!("GitLab", workspace.forge_name());
        let none: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "w", "githubRuntime": { "pullRequest": null } })).unwrap();
        assert!(none.pull_request().is_none());
    }

    #[test]
    fn the_state_tells_drafts_and_merges_apart() {
        let state = |state: &str, merged: bool, draft: bool| {
            pull(json!({ "url": "u", "state": state, "isMerged": merged, "isDraft": draft })).state()
        };
        assert_eq!(PullRequestState::Open, state("OPEN", false, false));
        assert_eq!(PullRequestState::Draft, state("open", false, true));
        assert_eq!(PullRequestState::Merged, state("closed", true, true));
        assert_eq!(PullRequestState::Closed, state("closed", false, true));
    }

    #[test]
    fn failed_checks_come_first_and_skipped_ones_do_not_count() {
        let pull = pull(json!({ "url": "https://github.com/a/b/pull/12", "checksStatus": "success", "checks": [
            { "name": "a", "status": "success" }, { "name": "b", "status": "skipped" },
            { "name": "c", "status": "pending" }, { "name": "d", "status": "failure" }
        ] }));
        assert_eq!(CheckTally { passed: 1, failed: 1, running: 1 }, pull.tally());
        let order: Vec<_> = pull.sorted_checks().iter().map(|c| c.name.as_str()).collect();
        assert_eq!(["d", "c", "a", "b"], order.as_slice());
        assert_eq!("#12", pull.name());
    }

    #[test]
    fn a_forge_without_a_list_reports_one_status() {
        let tally = |status: &str| pull(json!({ "url": "u", "checksStatus": status })).tally();
        assert_eq!(1, tally("failure").failed);
        assert_eq!(1, tally("pending").running);
        assert_eq!(CheckTally::default(), tally("none"));
    }

    #[test]
    fn only_web_links_open() {
        assert!(is_web_link("https://github.com/a/b/pull/1"));
        assert!(!is_web_link("file:///etc/passwd"));
        assert!(!is_web_link("javascript:alert(1)"));
    }
}
