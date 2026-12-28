//! Schedules, which start an agent on a timer, and heartbeats, which prompt a running one.

use crate::flow;
use crate::icons::Icon;
use crate::protocol::{ScheduleCadence, ScheduleRun, ScheduleSummary, ScheduleTarget};
use crate::session::{recall, remember};
use crate::state::{
    AppState, ConnectionState, ScheduleDerivedState, capitalize, clock_time, home_relative, model_name,
    plural, provider_name, relative_time,
};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::plugins::{PAGE_WIDTH, list_card};
use crate::ui::timeline::show_unconnected;
use crate::ui::widgets::{
    ButtonKind, IconButton, SUMMARY_LENGTH, TextButton, Tone, badge, cached_no_wrap_galley, confirm_removal,
    empty_state, hairline, muted, notice, page, page_header, paint_cached_text, paint_hover, paint_icon,
    paint_spinner, paint_truncated_text, pointer_in, row_galley_top, search_field, segmented_control,
    show_with_end_fades, single_line_summary, tooltip, wrapped_galley,
};
use egui::{
    Align, Align2, Color32, CornerRadius, Layout, Margin, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo,
};
use fastframe_fonts::Weight;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

const AUTO_REFRESH_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum ScheduleBucket {
    #[default]
    Active,
    Ended,
}

enum RowAction {
    ToggleExpand(String),
    Pause(String),
    Resume(String),
    RunNow(String),
    Delete(String),
    OpenAgent(String),
}

/// A schedule as the list shows it.
struct Row<'a> {
    schedule: &'a ScheduleSummary,
    derived: ScheduleDerivedState,
    target: TargetInfo,
    cadence: String,
    expanded: bool,
    confirming: bool,
}

struct TargetInfo {
    label: String,
    provider: Option<String>,
    agent_id: Option<String>,
}

fn resolve_target(state: &AppState, schedule: &ScheduleSummary) -> TargetInfo {
    match &schedule.target {
        ScheduleTarget::Agent { agent_id } => {
            if let Some(entry) = state.agents.get(agent_id) {
                TargetInfo {
                    label: entry.snapshot.display_title().to_owned(),
                    provider: Some(entry.snapshot.provider.clone()),
                    agent_id: Some(agent_id.clone()),
                }
            } else {
                TargetInfo {
                    label: String::new(),
                    provider: None,
                    agent_id: None,
                }
            }
        }
        ScheduleTarget::NewAgent { config } => {
            let norm = config.cwd.trim_end_matches('/');
            let label = state
                .project_by_root
                .get(norm)
                .and_then(|pid| state.projects.get(pid))
                .map(|p| p.effective_name().to_owned())
                .unwrap_or_else(|| {
                    if config.cwd.is_empty() {
                        "New agent".to_owned()
                    } else {
                        home_relative(Path::new(&config.cwd))
                    }
                });
            TargetInfo {
                label,
                provider: (!config.provider.is_empty()).then(|| config.provider.clone()),
                agent_id: None,
            }
        }
    }
}

fn state_tone(state: ScheduleDerivedState) -> Tone {
    match state {
        ScheduleDerivedState::Active => Tone::Success,
        ScheduleDerivedState::TargetGone => Tone::Danger,
        ScheduleDerivedState::Paused
        | ScheduleDerivedState::Expired
        | ScheduleDerivedState::Finished => Tone::Neutral,
    }
}

/// How often a schedule runs, in words where the cron expression is a common one.
pub fn format_cadence(cadence: &ScheduleCadence) -> String {
    match cadence {
        ScheduleCadence::Every { every_ms } => format_every_ms(*every_ms),
        ScheduleCadence::Cron {
            expression,
            timezone,
        } => describe_cron(expression, timezone.as_deref()).unwrap_or_else(|| {
            match timezone.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(tz) => format!("{expression} ({tz})"),
                None => expression.clone(),
            }
        }),
    }
}

fn format_every_ms(ms: u64) -> String {
    const MS_PER_SEC: u64 = 1_000;
    const MS_PER_MIN: u64 = 60_000;
    const MS_PER_HOUR: u64 = 3_600_000;
    const MS_PER_DAY: u64 = 86_400_000;

    let every = |count: u64, unit: &str| {
        if count == 1 { format!("Every {unit}") } else { format!("Every {}", plural(count as usize, unit)) }
    };
    if ms == 0 {
        return every(1, "minute");
    }
    if ms.is_multiple_of(MS_PER_DAY) {
        return every(ms / MS_PER_DAY, "day");
    }
    if ms.is_multiple_of(MS_PER_HOUR) {
        return every(ms / MS_PER_HOUR, "hour");
    }
    if ms.is_multiple_of(MS_PER_MIN) {
        return every(ms / MS_PER_MIN, "minute");
    }
    if ms < MS_PER_MIN && ms.is_multiple_of(MS_PER_SEC) {
        return every(ms / MS_PER_SEC, "second");
    }
    every(((ms + MS_PER_MIN / 2) / MS_PER_MIN).max(1), "minute")
}

fn describe_cron(expression: &str, timezone: Option<&str>) -> Option<String> {
    let fields: Vec<&str> = expression.split_whitespace().collect();
    let [minute, hour, dom, month, dow] = fields.as_slice() else {
        return None;
    };
    if *dom != "*" || *month != "*" {
        return None;
    }
    if *minute == "*" && *hour == "*" && *dow == "*" {
        return Some("Every minute".to_owned());
    }
    if let Some(step) = minute.strip_prefix("*/")
        && *hour == "*"
        && *dow == "*"
        && let Ok(n) = step.parse::<usize>()
        && n > 0
    {
        return Some(format!("Every {}", plural(n, "minute")));
    }
    let min_num = minute.parse::<u32>().ok()?;
    if min_num >= 60 {
        return None;
    }
    if *hour == "*" && *dow == "*" {
        return Some(if min_num == 0 {
            "Every hour".to_owned()
        } else {
            format!("Every hour at :{min_num:02}")
        });
    }
    if let Some(step) = hour.strip_prefix("*/")
        && min_num == 0
        && *dow == "*"
        && let Ok(n) = step.parse::<usize>()
        && n > 0
    {
        return Some(format!("Every {}", plural(n, "hour")));
    }
    let hour_num = hour.parse::<u32>().ok()?;
    if hour_num >= 24 {
        return None;
    }
    let tz = timezone
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC");
    let day = match *dow {
        "*" => "Daily",
        "1-5" => "Weekdays",
        "0,6" | "6,0" => "Weekends",
        "0" | "7" => "Sundays",
        "1" => "Mondays",
        "2" => "Tuesdays",
        "3" => "Wednesdays",
        "4" => "Thursdays",
        "5" => "Fridays",
        "6" => "Saturdays",
        _ => return None,
    };
    Some(format!("{day} at {hour_num:02}:{min_num:02} {tz}"))
}

/// Forward-relative description of an upcoming timestamp, such as `"in 5m"` or `"soon"`.
pub fn format_next_run(iso: &str, now_secs: i64) -> Option<String> {
    let target = iso.parse::<jiff::Timestamp>().ok()?.as_second();
    let diff = target - now_secs;
    if diff <= 60 {
        return Some("soon".to_owned());
    }
    if diff < 3600 {
        return Some(format!("in {}m", (diff + 30) / 60));
    }
    if diff < 86_400 {
        return Some(format!("in {}h", (diff + 1800) / 3600));
    }
    Some(format!("in {}d", (diff + 43_200) / 86_400))
}

fn format_ago(iso: &str, now_secs: i64) -> Option<String> {
    let ts = iso.parse::<jiff::Timestamp>().ok()?.as_second();
    let rel = relative_time(ts, now_secs);
    if rel == "now" {
        Some("just now".to_owned())
    } else {
        Some(format!("{rel} ago"))
    }
}

fn format_run_duration(started_at: &str, ended_at: Option<&str>) -> Option<String> {
    let start = started_at.parse::<jiff::Timestamp>().ok()?.as_second();
    let end = ended_at?.parse::<jiff::Timestamp>().ok()?.as_second();
    let secs = (end - start).max(0);
    Some(match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {}s", secs / 60, secs % 60),
        _ => format!("{}h {}m", secs / 3600, (secs % 3600) / 60),
    })
    .map(|took| took.trim_end_matches(" 0s").trim_end_matches(" 0m").to_owned())
}

fn iso_secs(iso: &str) -> i64 {
    iso.parse::<jiff::Timestamp>()
        .map(jiff::Timestamp::as_second)
        .unwrap_or(0)
}

fn matches_query(
    schedule: &ScheduleSummary,
    target: &TargetInfo,
    cadence_label: &str,
    query: &str,
) -> bool {
    if query.is_empty() {
        return true;
    }
    let kind = if schedule.is_heartbeat() {
        "heartbeat"
    } else {
        "schedule"
    };
    let title = schedule.display_title();
    let fields = [
        title.as_str(),
        schedule.prompt.as_str(),
        target.label.as_str(),
        cadence_label,
        kind,
        schedule.id.as_str(),
    ];
    fields
        .into_iter()
        .any(|text| text.to_ascii_lowercase().contains(query))
}

/// The schedules and heartbeats of the daemon.
pub fn show_schedules_screen(ui: &mut Ui, state: &mut AppState) {
    // Keep relative countdowns and standing state fresh while the view is open.
    let connected = matches!(state.connection, ConnectionState::Connected(_));
    if connected
        && !state.schedules.loading
        && state
            .schedules
            .last_fetched
            .is_none_or(|t| t.elapsed() >= AUTO_REFRESH_INTERVAL)
    {
        state.refresh_schedules();
    }
    if !state.schedules.items.is_empty() {
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    }

    let p = state.palette;
    let mut bucket = recall::<ScheduleBucket>("schedules/bucket").unwrap_or_default();
    let mut filter = recall::<String>("schedules/filter").unwrap_or_default();
    let mut expanded_id = recall::<Option<String>>("schedules/expanded").unwrap_or(None);
    let mut confirming_delete =
        recall::<Option<String>>("schedules/confirm_delete").unwrap_or(None);

    let mut refresh = false;
    let mut action: Option<RowAction> = None;

    page(ui, "paseo_schedules_screen", PAGE_WIDTH, |ui| {
        let subtitle = "Agents that start or continue on a timer.";
        page_header(ui, &p, "Schedules", subtitle, |ui| {
            let button = TextButton::new(ButtonKind::Secondary, "Refresh").icon(Icon::RefreshCw);
            ui.add_enabled_ui(connected, |ui| refresh = button.show(ui, &p).clicked());
        });

        if !connected && !state.schedules.loaded {
            show_unconnected(ui, state, &p);
            return;
        }
        if !state.schedules.loaded && state.schedules.loading {
            ui.add_space(80.0);
            let size = Vec2::new(ui.available_width(), 20.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            paint_spinner(
                ui.painter(),
                rect.center(),
                8.0,
                p.foreground_muted,
                state.anim_time(),
            );
            ui.ctx().request_repaint();
            return;
        }

        if let Some(error) = &state.schedules.error {
            notice(ui, &p, Icon::CircleAlert, Tone::Danger, error);
            if !state.schedules.loaded {
                ui.add_space(12.0);
                if TextButton::new(ButtonKind::Secondary, "Try again")
                    .icon(Icon::RefreshCw)
                    .show(ui, &p)
                    .clicked()
                {
                    refresh = true;
                }
                return;
            }
            ui.add_space(12.0);
        }

        if state.schedules.items.is_empty() {
            let detail = "Ask an agent to do something on a timer, and it appears here.";
            empty_state(ui, &p, Icon::Clock, "No schedules yet", detail, None);
            return;
        }

        let mut active_count = 0usize;
        let mut ended_count = 0usize;
        let mut resolved: Vec<(&ScheduleSummary, ScheduleDerivedState, TargetInfo, String)> =
            Vec::with_capacity(state.schedules.items.len());
        for schedule in &state.schedules.items {
            let derived = state.schedule_derived_state(schedule);
            if derived.is_runnable() {
                active_count += 1;
            } else {
                ended_count += 1;
            }
            let target = resolve_target(state, schedule);
            let cadence = format_cadence(&schedule.cadence);
            resolved.push((schedule, derived, target, cadence));
        }

        let active_label = format!("Active {active_count}");
        let ended_label = format!("Ended {ended_count}");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let choices = [
                (ScheduleBucket::Active, active_label.as_str()),
                (ScheduleBucket::Ended, ended_label.as_str()),
            ];
            if let Some(picked) = segmented_control(ui, &p, &choices, bucket) {
                bucket = picked;
                confirming_delete = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let width = ui.available_width().min(220.0);
                search_field(
                    ui,
                    &p,
                    "schedules_filter",
                    &mut filter,
                    "Filter schedules",
                    width,
                );
            });
        });
        ui.add_space(12.0);

        let query = filter.trim().to_ascii_lowercase();
        let mut visible: Vec<_> = resolved
            .into_iter()
            .filter(|(schedule, derived, target, cadence)| {
                let in_bucket = match bucket {
                    ScheduleBucket::Active => derived.is_runnable(),
                    ScheduleBucket::Ended => !derived.is_runnable(),
                };
                in_bucket && matches_query(schedule, target, cadence, &query)
            })
            .collect();

        // Sort active before paused, then newest created first.
        visible.sort_by(|a, b| {
            let rank = |d: ScheduleDerivedState| match d {
                ScheduleDerivedState::Active => 0u8,
                ScheduleDerivedState::Paused => 1,
                ScheduleDerivedState::TargetGone => 2,
                ScheduleDerivedState::Expired => 3,
                ScheduleDerivedState::Finished => 4,
            };
            rank(a.1)
                .cmp(&rank(b.1))
                .then_with(|| iso_secs(&b.0.created_at).cmp(&iso_secs(&a.0.created_at)))
                .then_with(|| a.0.id.cmp(&b.0.id))
        });

        if visible.is_empty() {
            let (title, detail) = if !query.is_empty() {
                (
                    "No matching schedules",
                    "Try a name, a prompt, a project or a time.",
                )
            } else if bucket == ScheduleBucket::Active {
                (
                    "No active schedules",
                    "The ones that ran out are under Ended.",
                )
            } else {
                (
                    "No ended schedules",
                    "The ones that expired, finished or lost their agent appear here.",
                )
            };
            empty_state(ui, &p, Icon::Clock, title, detail, None);
            return;
        }

        list_card(ui, &p, |ui| {
            let last = visible.len() - 1;
            for (i, (schedule, derived, target, cadence)) in visible.into_iter().enumerate() {
                if i > 0 {
                    hairline(ui, &p);
                }
                let expanded = expanded_id.as_ref() == Some(&schedule.id);
                let confirming = confirming_delete.as_ref() == Some(&schedule.id);
                // The fill of a row stays inside the round corners of the card.
                let (top, bottom) = (u8::from(i == 0) * 7, u8::from(i == last && !expanded) * 7);
                let corners = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
                let row = Row { schedule, derived, target, cadence, expanded, confirming };
                let picked = show_schedule_row(ui, state, &p, &row, corners, &mut confirming_delete);
                action = picked.or(action.take());
            }
        });
    });

    // Kept open across a restart, or since before the connection was there.
    if connected
        && let Some(id) = &expanded_id
        && !state.schedules.logs.contains_key(id)
        && state.schedules.items.iter().any(|schedule| schedule.id == *id)
    {
        state.fetch_schedule_logs(id.clone());
    }
    if refresh {
        state.show_toast("Refreshing schedules");
        state.refresh_schedules();
        if let Some(ref id) = expanded_id {
            state.fetch_schedule_logs(id.clone());
        }
    }

    match action {
        Some(RowAction::ToggleExpand(id)) => {
            if expanded_id.as_deref() == Some(id.as_str()) {
                expanded_id = None;
            } else {
                expanded_id = Some(id.clone());
                state.fetch_schedule_logs(id);
            }
            confirming_delete = None;
        }
        Some(RowAction::Pause(id)) => {
            confirming_delete = None;
            state.pause_schedule(id);
        }
        Some(RowAction::Resume(id)) => {
            confirming_delete = None;
            state.resume_schedule(id);
        }
        Some(RowAction::RunNow(id)) => {
            confirming_delete = None;
            state.run_schedule_once(id);
        }
        Some(RowAction::Delete(id)) => {
            confirming_delete = None;
            if expanded_id.as_deref() == Some(id.as_str()) {
                expanded_id = None;
            }
            state.delete_schedule(id);
        }
        Some(RowAction::OpenAgent(agent_id)) => {
            state.select_agent(agent_id);
        }
        None => {}
    }

    remember("schedules/bucket", bucket);
    remember("schedules/filter", filter);
    remember("schedules/expanded", expanded_id);
    remember("schedules/confirm_delete", confirming_delete);
}

/// A schedule on one row of the list, and below it its details when it is open.
fn show_schedule_row(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    row: &Row<'_>,
    corners: CornerRadius,
    confirm_slot: &mut Option<String>,
) -> Option<RowAction> {
    let schedule = row.schedule;
    let mut action = None;
    let size = Vec2::new(ui.available_width(), ui_row(52.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    flow::opens(&resp);
    if resp.clicked() {
        action = Some(RowAction::ToggleExpand(schedule.id.clone()));
    }
    let title = schedule.display_title();
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, row.expanded, &title));
    let hot = pointer_in(ui, rect) || resp.has_focus();
    paint_hover(ui, p, resp.id, rect, corners, hot);
    if resp.has_focus() {
        let ring = Stroke::new(1.0, p.border_focus);
        ui.painter().rect_stroke(rect, corners, ring, StrokeKind::Inside);
    }

    let chevron = if row.expanded { Icon::ChevronDown } else { Icon::ChevronRight };
    let tint = if hot { p.foreground } else { p.foreground_muted };
    paint_icon(ui, chevron, Pos2::new(rect.right() - 20.0, rect.center().y), 12.0, tint);
    let mut right = rect.right() - 36.0;
    let buttons = UiBuilder::new()
        .id_salt(&schedule.id)
        .max_rect(rect.with_max_x(right))
        .layout(Layout::right_to_left(Align::Center));
    let mut buttons = ui.new_child(buttons);
    action = show_row_buttons(&mut buttons, state, p, row, confirm_slot).or(action);
    right = buttons.min_rect().left() - 12.0;

    let icon = row.target.provider.as_deref().map_or(Icon::Clock, Icon::for_provider);
    let line = ui_row(9.0);
    let cy = rect.center().y;
    let icon_at = Pos2::new(rect.left() + 24.0, cy - line);
    paint_icon(ui, icon, icon_at, 16.0, p.foreground_muted);

    let kind = if schedule.is_heartbeat() { "Heartbeat" } else { "Schedule" };
    let mut badges = vec![(Tone::Neutral, kind)];
    if row.derived != ScheduleDerivedState::Active {
        badges.insert(0, (state_tone(row.derived), row.derived.label()));
    }
    let badge_font = ui_font(Weight::Medium, 11.0);
    let badge_w = |(_, text): &(Tone, &str)| {
        let galley = cached_no_wrap_galley(ui.painter(), text, badge_font.clone(), Color32::PLACEHOLDER);
        (galley.size().x + 12.0).ceil() + 6.0
    };
    let badges_w: f32 = badges.iter().map(badge_w).sum();
    let left = rect.left() + 40.0;
    let font = ui_font(Weight::Medium, 13.0);
    let title_w = (right - left - badges_w - 2.0).max(40.0);
    let painter = ui.painter_at(rect.with_max_x(right.max(left)));
    let shown_w = paint_truncated_text(&painter, left, cy - line, title_w, &title, font, p.foreground);
    // A schedule without a name is titled by its prompt, which the details then need not repeat.
    let prompt_shown = title == schedule.prompt.trim() && shown_w < title_w - 1.0;
    let badge_row = Rect::from_x_y_ranges(left + shown_w + 8.0..=right, cy - line - 14.0..=cy - line + 14.0);
    let badge_row = UiBuilder::new().max_rect(badge_row).layout(Layout::left_to_right(Align::Center));
    let mut badge_row = ui.new_child(badge_row);
    badge_row.set_clip_rect(painter.clip_rect());
    badge_row.spacing_mut().item_spacing.x = 6.0;
    for (tone, text) in badges {
        badge(&mut badge_row, p, tone, text);
    }

    let mut about = vec![row.cadence.clone()];
    about.extend((!row.target.label.is_empty()).then(|| row.target.label.clone()));
    let now = state.frame_now_secs;
    let next = schedule.next_run_at.as_deref().filter(|_| row.derived == ScheduleDerivedState::Active);
    about.extend(next.and_then(|at| format_next_run(at, now)).map(|next| format!("Next run {next}")));
    let last = schedule.last_run_at.as_deref().and_then(|at| format_ago(at, now));
    about.push(last.map_or("Never run".to_owned(), |ago| format!("Last run {ago}")));
    let font = ui_font(Weight::Regular, 12.0);
    let about = about.join(" \u{b7} ");
    paint_truncated_text(ui.painter(), left, cy + line, right - left, &about, font, p.foreground_muted);

    if row.expanded {
        action = show_schedule_details(ui, state, p, row, prompt_shown).or(action);
    }
    action
}

/// The buttons of a row, from the right.
fn show_row_buttons(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    row: &Row<'_>,
    confirm_slot: &mut Option<String>,
) -> Option<RowAction> {
    let id = &row.schedule.id;
    ui.spacing_mut().item_spacing.x = 2.0;
    if state.schedules.pending_actions.contains(id) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        paint_spinner(ui.painter(), rect.center(), 5.5, p.foreground_muted, state.anim_time());
        ui.ctx().request_repaint();
        return None;
    }
    if row.confirming {
        let delete = confirm_removal(ui, p, "Delete")?;
        *confirm_slot = None;
        return delete.then(|| RowAction::Delete(id.clone()));
    }
    let mut action = None;
    if IconButton::new(Icon::Trash, "Delete").small().danger().show(ui, p).clicked() {
        *confirm_slot = Some(id.clone());
    }
    if row.derived.is_runnable() {
        let paused = row.derived == ScheduleDerivedState::Paused;
        let (icon, label) = if paused { (Icon::Play, "Resume") } else { (Icon::Pause, "Pause") };
        if IconButton::new(icon, label).small().show(ui, p).clicked() {
            action = Some(if paused { RowAction::Resume(id.clone()) } else { RowAction::Pause(id.clone()) });
        }
        if !row.schedule.is_heartbeat()
            && IconButton::new(Icon::Zap, "Run now").small().show(ui, p).clicked()
        {
            action = Some(RowAction::RunNow(id.clone()));
        }
    }
    if let Some(agent_id) = &row.target.agent_id
        && IconButton::new(Icon::ExternalLink, "Open agent").small().show(ui, p).clicked()
    {
        action = Some(RowAction::OpenAgent(agent_id.clone()));
    }
    action
}

/// What the row has no room for, as labels and values.
fn facts(state: &AppState, row: &Row<'_>) -> Vec<(&'static str, String)> {
    let schedule = row.schedule;
    let mut facts = Vec::new();
    if let ScheduleCadence::Cron { expression, timezone } = &schedule.cadence {
        let zone = timezone.as_deref().filter(|zone| !zone.is_empty()).unwrap_or("UTC");
        facts.push(("Cron", format!("{expression} ({zone})")));
    }
    let next = schedule.next_run_at.as_deref().filter(|_| row.derived == ScheduleDerivedState::Active);
    facts.push(("Next run", next.map(clock_time).unwrap_or_default()));
    if let ScheduleTarget::NewAgent { config } = &schedule.target {
        let provider = (!config.provider.is_empty()).then(|| provider_name(&state.providers, &config.provider).to_owned());
        let model = config.model.as_deref().filter(|model| !model.is_empty());
        let model = model.map(|model| model_name(&state.providers, &config.provider, model).to_owned());
        let agent: Vec<_> = provider.into_iter().chain(model).collect();
        facts.push(("Agent", agent.join(", ")));
        facts.push(("Folder", home_relative(Path::new(&config.cwd))));
        let isolation = config.isolation.as_deref().filter(|kind| *kind != "none").unwrap_or_default();
        facts.push(("Isolation", capitalize(isolation)));
    }
    let runs = schedule.max_runs.map(|runs| format!("{} at most", plural(runs as usize, "run")));
    let until = schedule.expires_at.as_deref().map(clock_time).filter(|at| !at.is_empty());
    let limits: Vec<_> = runs.into_iter().chain(until.map(|at| format!("until {at}"))).collect();
    facts.push(("Limit", capitalize(&limits.join(", "))));
    facts.push(("Created", clock_time(&schedule.created_at)));
    facts.push(("ID", schedule.id.clone()));
    facts.retain(|(_, value)| !value.is_empty());
    facts
}

/// A part of the details that stands out from the card.
fn inset(ui: &mut Ui, p: &Palette, content: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(p.surface0)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            content(ui);
        });
}

fn show_schedule_details(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    row: &Row<'_>,
    prompt_shown: bool,
) -> Option<RowAction> {
    let schedule = row.schedule;
    let mut action = None;
    let margin = Margin { left: 40, right: 16, top: 8, bottom: 16 };
    egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        if !prompt_shown {
            inset(ui, p, |ui| {
                let area = egui::ScrollArea::vertical()
                    .id_salt(("schedule_prompt", &schedule.id))
                    .max_height(220.0)
                    .auto_shrink([false, true]);
                show_with_end_fades(ui, area, |ui, _| {
                    egui::Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let width = ui.available_width();
                        let font = ui_font(Weight::Regular, 13.0);
                        let text = wrapped_galley(ui, schedule.prompt.trim(), font, p.foreground, width);
                        ui.add(egui::Label::new(text).selectable(true));
                    });
                });
            });
            ui.add_space(12.0);
        }
        let font = ui_font(Weight::Regular, 12.0);
        let label_w = ui_row(72.0);
        for (label, value) in facts(state, row) {
            let left = ui.cursor().left();
            let value_w = ui.available_width() - label_w;
            let value = wrapped_galley(ui, &value, font.clone(), p.foreground, value_w);
            let row_h = ui_row(20.0);
            let height = row_h.max(value.size().y + 4.0);
            let size = Vec2::new(ui.available_width(), height);
            let (line, _) = ui.allocate_exact_size(size, Sense::hover());
            let cy = line.top() + row_h * 0.5;
            let at = Pos2::new(left, cy);
            paint_cached_text(ui.painter(), at, Align2::LEFT_CENTER, label, font.clone(), p.foreground_muted);
            let top = row_galley_top(ui.painter(), cy, &value);
            let area = Rect::from_min_size(Pos2::new(left + label_w, top), value.size());
            ui.put(area, egui::Label::new(value).selectable(true));
        }

        ui.add_space(12.0);
        let logs = state.schedules.logs.get(&schedule.id);
        let runs = logs.map_or(&[][..], |logs| &logs.runs);
        let title = if runs.is_empty() { "Runs" } else { "Latest runs" };
        ui.label(muted(p, title).font(ui_font(Weight::Medium, 13.0)).color(p.foreground));
        ui.add_space(6.0);
        if let Some(error) = logs.and_then(|logs| logs.error.as_ref()) {
            notice(ui, p, Icon::CircleAlert, Tone::Danger, error);
        } else if !runs.is_empty() {
            let mut runs: Vec<_> = runs.iter().collect();
            runs.sort_by_key(|run| std::cmp::Reverse(iso_secs(&run.started_at)));
            runs.truncate(10);
            // The columns are as wide as their widest entry.
            let small = ui_font(Weight::Regular, 12.0);
            let width = |run: &&ScheduleRun| {
                let started = clock_time(&run.started_at);
                cached_no_wrap_galley(ui.painter(), &started, small.clone(), Color32::PLACEHOLDER).size().x
            };
            let started_w = runs.iter().map(width).fold(0.0, f32::max);
            let opens = runs.iter().any(|run| agent_of_run(state, run).is_some());
            inset(ui, p, |ui| {
                for (i, run) in runs.into_iter().enumerate() {
                    if i > 0 {
                        hairline(ui, p);
                    }
                    action = show_run_row(ui, state, p, run, started_w, opens).or(action.take());
                }
            });
        } else if logs.is_some_and(|logs| logs.loaded) {
            let none = if schedule.last_run_at.is_some() { "Nothing recorded." } else { "It has not run yet." };
            ui.label(muted(p, none));
        } else {
            ui.label(muted(p, "Loading"));
        }
    });
    action
}

/// The agent that a run started, while it is still listed.
fn agent_of_run<'a>(state: &AppState, run: &'a ScheduleRun) -> Option<&'a String> {
    run.agent_id.as_ref().filter(|id| state.agents.contains_key(*id))
}

/// One run: how it went, when, what came out and how long it took. `opens` leaves room for the
/// button that opens its agent.
fn show_run_row(
    ui: &mut Ui,
    state: &AppState,
    p: &Palette,
    run: &ScheduleRun,
    started_w: f32,
    opens: bool,
) -> Option<RowAction> {
    let mut action = None;
    let size = Vec2::new(ui.available_width(), ui_row(32.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let cy = rect.center().y;
    let mark = Pos2::new(rect.left() + 20.0, cy);
    match run.status.as_str() {
        "running" => {
            paint_spinner(ui.painter(), mark, 5.5, p.dot_running, state.anim_time());
            ui.ctx().request_repaint();
        }
        "failed" => paint_icon(ui, Icon::CircleX, mark, 16.0, p.status_danger),
        "succeeded" => paint_icon(ui, Icon::CircleCheck, mark, 16.0, p.status_success),
        _ => paint_icon(ui, Icon::Circle, mark, 16.0, p.foreground_muted),
    }

    let mut right = rect.right() - if opens { 40.0 } else { 12.0 };
    if let Some(agent_id) = agent_of_run(state, run) {
        let open = IconButton::new(Icon::ExternalLink, "Open agent").small();
        let at = Pos2::new(rect.right() - 20.0, cy);
        if open.show_at(ui, p, at, resp.id.with("open")).clicked() {
            action = Some(RowAction::OpenAgent(agent_id.clone()));
        }
    }
    let small = ui_font(Weight::Regular, 12.0);
    if let Some(took) = format_run_duration(&run.started_at, run.ended_at.as_deref()) {
        let at = Pos2::new(right, cy);
        let color = p.foreground_extra_muted;
        let took = paint_cached_text(ui.painter(), at, Align2::RIGHT_CENTER, took, small.clone(), color);
        right = took.left() - 12.0;
    }
    let at = Pos2::new(rect.left() + 36.0, cy);
    let started = clock_time(&run.started_at);
    paint_cached_text(ui.painter(), at, Align2::LEFT_CENTER, started, small.clone(), p.foreground);
    let left = at.x + started_w + 12.0;

    let said = |text: &Option<String>| text.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(ToOwned::to_owned);
    let error = said(&run.error);
    let color = if error.is_some() { p.status_danger } else { p.foreground_muted };
    if let Some(text) = error.or_else(|| said(&run.output)) {
        let line = single_line_summary(&text, SUMMARY_LENGTH);
        let width = paint_truncated_text(ui.painter(), left, cy, right - left, &line, small, color);
        if width >= right - left - 2.0 || line.len() < text.len() {
            let over = Rect::from_x_y_ranges(left..=left + width, rect.y_range());
            let over = ui.interact(over, resp.id.with("text"), Sense::hover());
            tooltip(over, p, &text.chars().take(600).collect::<String>(), None);
        }
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::test_ctx_and_state;
    use serde_json::json;

    /// The texts of the page and where they are.
    fn texts(state: &mut AppState, ctx: &egui::Context, width: f32) -> Vec<(String, Rect)> {
        let mut out = egui::FullOutput::default();
        for _ in 0..4 {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 1200.0)));
            let input = egui::RawInput { screen_rect, ..Default::default() };
            out = ctx.run_ui(input, |ui| show_schedules_screen(ui, state));
            out.textures_delta.clear();
        }
        let text = |shape: egui::epaint::ClippedShape| match shape.shape {
            egui::Shape::Text(text) if !matches!(text.galley.text(), "" | "⚠") => {
                Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
            }
            _ => None,
        };
        out.shapes.into_iter().filter_map(text).collect()
    }

    fn state_with_schedules() -> (egui::Context, AppState) {
        let (ctx, mut state) = test_ctx_and_state();
        let schedule = |id: &str, name: &str, status: &str| {
            let created = "2026-12-28T10:00:00Z";
            serde_json::from_value(json!({
                "id": id, "name": name, "prompt": "Look for what changed.", "status": status,
                "cadence": { "type": "every", "everyMs": 900_000 },
                "target": { "type": "new-agent", "config": { "provider": "claude", "cwd": "/tmp/repo" } },
                "createdAt": created, "updatedAt": created,
            }))
            .unwrap()
        };
        let long = "Watch the deployment of the checkout service and report every error that is new";
        state.schedules.items = vec![schedule("a", "Nightly", "active"), schedule("b", long, "paused")];
        state.schedules.loaded = true;
        state.schedules.last_fetched = Some(std::time::Instant::now());
        (ctx, state)
    }

    #[test]
    fn rows_and_details_do_not_run_into_each_other() {
        let (ctx, mut state) = state_with_schedules();
        for (width, open) in [(1000.0, None), (1000.0, Some("a")), (420.0, None), (420.0, Some("b"))] {
            remember("schedules/expanded", &open.map(str::to_owned));
            let texts = texts(&mut state, &ctx, width);
            assert_eq!(texts.iter().any(|(text, _)| text == "Look for what changed."), open.is_some());
            for (i, (text, rect)) in texts.iter().enumerate() {
                assert!(rect.right() <= width, "{text} is cut at the edge");
                for (other, at) in &texts[..i] {
                    let common = rect.intersect(*at);
                    assert!(common.width() < 1.0 || common.height() < 1.0, "{other} is under {text} at {width}");
                }
            }
        }
        remember("schedules/expanded", &None::<String>);
    }

    #[test]
    fn a_failed_list_is_not_asked_for_again_at_once() {
        let (_, mut state) = state_with_schedules();
        state.schedules.last_fetched = None;
        state.refresh_schedules();
        assert!(state.schedules.last_fetched.is_some());
    }

    #[test]
    fn formats_interval_and_cron_cadences() {
        assert_eq!(
            format_cadence(&ScheduleCadence::Every { every_ms: 60_000 }),
            "Every minute"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Every { every_ms: 900_000 }),
            "Every 15 minutes"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Every {
                every_ms: 3_600_000
            }),
            "Every hour"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Every {
                every_ms: 86_400_000 * 2
            }),
            "Every 2 days"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "* * * * *".into(),
                timezone: None,
            }),
            "Every minute"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "*/5 * * * *".into(),
                timezone: None,
            }),
            "Every 5 minutes"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "0 * * * *".into(),
                timezone: None,
            }),
            "Every hour"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "0 9 * * 1-5".into(),
                timezone: Some("America/New_York".into()),
            }),
            "Weekdays at 09:00 America/New_York"
        );
        assert_eq!(
            format_cadence(&ScheduleCadence::Cron {
                expression: "15 10 1 * *".into(),
                timezone: Some("UTC".into()),
            }),
            "15 10 1 * * (UTC)"
        );
    }

    #[test]
    fn a_duration_has_no_empty_parts() {
        let took = |ended| format_run_duration("2026-12-28T10:00:00Z", Some(ended)).unwrap();
        assert_eq!(took("2026-12-28T10:00:40Z"), "40s");
        assert_eq!(took("2026-12-28T10:10:00Z"), "10m");
        assert_eq!(took("2026-12-28T10:01:05Z"), "1m 5s");
        assert_eq!(took("2026-12-28T12:00:09Z"), "2h");
        assert_eq!(format_run_duration("2026-12-28T10:00:00Z", None), None);
    }

    #[test]
    fn formats_upcoming_run_times() {
        let now = "2026-12-28T10:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        assert_eq!(
            format_next_run("2026-12-28T10:00:30Z", now).as_deref(),
            Some("soon")
        );
        assert_eq!(
            format_next_run("2026-12-28T10:05:00Z", now).as_deref(),
            Some("in 5m")
        );
        assert_eq!(
            format_next_run("2026-12-28T13:00:00Z", now).as_deref(),
            Some("in 3h")
        );
        assert_eq!(
            format_next_run("2026-12-30T10:00:00Z", now).as_deref(),
            Some("in 2d")
        );
    }
}
