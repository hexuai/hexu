//! Goes through the workspaces that were quiet for a week, one card at a time.

use crate::display::plural;
use crate::icons::Icon;
use crate::navigate::{DAY, WEEK};
use crate::state::AppState;
use crate::theme::{Palette, identity_color, ui_font, ui_row};
use crate::ui::plugins::PAGE_WIDTH;
use crate::ui::switcher::paint_last_message;
use crate::ui::timeline::show_unconnected;
use crate::ui::widgets::{
    ButtonKind, TextButton, card, empty_state, key_cap, muted, page, page_header, paint_project_icon,
    paint_truncated_text,
};
use egui::{Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2};
use fastframe_fonts::Weight;

/// How long a kept workspace stays out of the sweep.
const KEEP: i64 = 90 * DAY;

#[derive(Default)]
pub struct Sweep {
    /// The versions of agents and workspaces, the minute and the sweep mutation version that
    /// `queue` was made for.
    key: Option<(u64, u64, i64, u64)>,
    queue: Vec<(String, Option<i64>)>,
    /// The workspace whose conversation was asked for.
    loaded: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Keep,
    Snooze,
    Archive,
    Open,
}

const VERDICTS: [(Verdict, Key, &str); 4] = [
    (Verdict::Keep, Key::K, "Keep"),
    (Verdict::Snooze, Key::S, "Snooze a week"),
    (Verdict::Archive, Key::A, "Archive"),
    (Verdict::Open, Key::O, "Open"),
];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    let p = state.palette;
    let key = (state.agents_version, state.workspaces_version, state.frame_now_secs / 60, state.sweep_version);
    if state.sweep.key != Some(key) {
        state.sweep.queue = state.quiet_workspaces();
        state.sweep.key = Some(key);
    }
    let queue = &state.sweep.queue;
    let left = queue.len();
    let next = queue.iter().find(|(id, _)| state.workspaces.contains_key(id)).cloned();
    if let Some((id, _)) = &next
        && state.sweep.loaded.as_ref() != Some(id)
    {
        state.sweep.loaded = Some(id.clone());
        state.warm_workspace_timelines(id);
    }
    let mut verdict = None;
    page(ui, "sweep", PAGE_WIDTH, |ui| {
        let subtitle = if left == 0 {
            "Workspaces that you did not touch for a week come here.".to_owned()
        } else {
            format!("{} without a visit for a week, the longest quiet first.", plural(left, "workspace"))
        };
        page_header(ui, &p, "Sweep", &subtitle, |_| {});
        let Some((id, touched)) = &next else {
            if !show_unconnected(ui, state, &p) {
                empty_state(ui, &p, Icon::CircleCheck, "Nothing to sweep", "Pinned workspaces never come here.", None);
            }
            return;
        };
        card(ui, &p, |ui| show_workspace(ui, state, &p, id, *touched));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (choice, key, label) in VERDICTS {
                let kind = if choice == Verdict::Keep { ButtonKind::Primary } else { ButtonKind::Secondary };
                let btn = TextButton::new(kind, label).show(ui, &p);
                // Ignore the second half of a double click so it cannot judge the next workspace.
                if btn.clicked() && !btn.double_clicked() {
                    verdict = Some(choice);
                }
                key_cap(ui, &p, key.name());
                ui.add_space(8.0);
            }
        });
    });
    let is_covered = state.command_center.open
        || state.loss_question.is_some()
        || ui.ctx().text_edit_focused()
        || ui.ctx().memory(|m| m.top_modal_layer().is_some());
    if !is_covered {
        ui.input_mut(|i| {
            for (choice, key, _) in VERDICTS {
                // A key held down must not judge the next workspace too.
                let fresh = i.events.iter().any(|event| {
                    matches!(event, egui::Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key)
                });
                if i.consume_key(Modifiers::NONE, key) && fresh {
                    verdict = Some(choice);
                }
            }
        });
    }
    if let (Some(verdict), Some((id, _))) = (verdict, next) {
        match verdict {
            Verdict::Keep => state.put_off_sweep(id, KEEP),
            Verdict::Snooze => state.put_off_sweep(id, WEEK),
            // Asks first if work would be lost.
            Verdict::Archive => state.ask_to_archive_workspace(id),
            Verdict::Open => state.select_workspace(id),
        }
        ui.ctx().request_repaint();
    }
}

fn show_workspace(ui: &mut Ui, state: &AppState, p: &Palette, id: &str, touched: Option<i64>) {
    let Some(ws) = state.workspaces.get(id) else {
        return;
    };
    let project = ws.effective_project_name();
    let (head, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ui_row(40.0)), Sense::hover());
    let image = ws.project_id.as_deref().and_then(|id| state.project_icon_for_project_id(id));
    let fallback = (identity_color(project), crate::sidebar_tree::identity_initial(project));
    paint_project_icon(ui, Pos2::new(head.left() + 16.0, head.center().y), 32.0, image, fallback);
    let left = head.left() + 44.0;
    let title_y = head.center().y - ui_row(9.0);
    let font = ui_font(Weight::SemiBold, 15.0);
    paint_truncated_text(ui.painter(), left, title_y, head.right() - left, ws.title_across_projects(), font, p.foreground);
    let mut detail = ws.name_beside_title().to_owned();
    if let Some(branch) = ws.telling_branch() {
        detail.push_str(" · ");
        detail.push_str(branch);
    }
    let font = ui_font(Weight::Regular, 12.0);
    let detail_y = head.center().y + ui_row(9.0);
    paint_truncated_text(ui.painter(), left, detail_y, head.right() - left, &detail, font, p.foreground_muted);

    ui.add_space(12.0);
    let mut facts = Vec::new();
    if let Some(secs) = touched {
        facts.push(format!("Quiet for {}", plural(((state.frame_now_secs - secs) / DAY) as usize, "day")));
    }
    let agents = state.agents_in(id).len();
    facts.push(if agents == 0 { "No agents".to_owned() } else { plural(agents, "agent") });
    match &ws.diff_stat {
        Some(stat) if stat.additions + stat.deletions > 0 => {
            facts.push(format!("+{} −{} lines changed", stat.additions, stat.deletions));
        }
        Some(_) => facts.push("No changes".to_owned()),
        None => {}
    }
    ui.label(muted(p, facts.join(" · ")));
    if agents == 0 {
        return;
    }
    ui.add_space(10.0);
    let (body, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ui_row(116.0)), Sense::hover());
    paint_last_message(ui, state, p, id, Rect::from_min_max(body.min, body.max), 700, true);
}
