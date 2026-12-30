use super::*;
use crate::spydr::Outcome;
use crate::ui::execution_timeline::duration;
use egui::{Align2, pos2, vec2};

#[derive(Clone, Copy)]
enum State {
    Running,
    Reviewing,
    Approval,
    Completed,
    Failed,
    Queued,
    Waiting,
    Paused,
    Stopped,
    Unknown,
}

impl State {
    fn style(self, p: &Palette) -> (&'static str, Icon, Color32) {
        match self {
            Self::Running => ("Running", Icon::Zap, p.accent_bright),
            Self::Reviewing => ("In review", Icon::Eye, p.status_merged),
            Self::Approval => ("Awaiting approval", Icon::Star, p.status_warning),
            Self::Completed => ("Completed", Icon::CircleCheck, p.status_success),
            Self::Failed => ("Failed", Icon::CircleX, p.status_danger),
            Self::Queued => ("Queued", Icon::Clock, p.foreground_muted),
            Self::Waiting => ("Waiting for subtasks", Icon::Hourglass, p.foreground_muted),
            Self::Paused => ("Paused", Icon::Pause, p.status_warning),
            Self::Stopped => ("Stopped", Icon::CircleX, p.foreground_muted),
            Self::Unknown => ("Unknown", Icon::CircleAlert, p.foreground_muted),
        }
    }
}

struct Span {
    task: TaskId,
    depth: usize,
    role: Option<(Role, usize)>,
    identity: Role,
    chat: task_menu::ChatTarget,
    status: State,
    start: i64,
    end: i64,
    live: bool,
}

impl Span {
    fn end_at(&self, now: i64) -> i64 {
        if self.live { self.end.max(now) } else { self.end }
    }
}

#[derive(Default)]
pub(super) struct Projection {
    key: Option<(TaskId, u64)>,
    rows: Vec<Span>,
    axis: Option<Axis>,
    live: bool,
}

impl Projection {
    fn sync(&mut self, spydr: &Spydr, run: TaskId) {
        let key = (run, spydr.timeline_revision());
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.rows = spans(spydr, run);
        self.axis = self
            .rows
            .iter()
            .map(|row| row.start)
            .min()
            .zip(self.rows.iter().map(|row| row.end).max())
            .map(|(start, end)| Axis { start, end });
        self.live = self.rows.iter().any(|row| row.live);
    }
}

fn spans(spydr: &Spydr, root: TaskId) -> Vec<Span> {
    let mut events = BTreeMap::<TaskId, (Option<i64>, i64)>::new();
    for &index in spydr.activity(root).iter().rev() {
        let event = &spydr.log()[index];
        let timestamps = events.entry(event.task).or_insert((None, event.at));
        if event.what == What::Submitted {
            timestamps.0 = Some(event.at);
        }
        timestamps.1 = event.at;
    }

    layout(spydr.tasks(), spydr.all_calls(), &events, root)
}

fn layout(tasks: &BTreeMap<TaskId, Task>, active_calls: &[Call], events: &BTreeMap<TaskId, (Option<i64>, i64)>, root: TaskId) -> Vec<Span> {
    let Some(run) = tasks.get(&root) else {
        return Vec::new();
    };
    let origin = run
        .created
        .or_else(|| events.get(&root).and_then(|times| times.0))
        .or(run.began)
        .or(run.ended)
        .or_else(|| events.values().map(|times| times.1).min());
    let mut calls = BTreeMap::<TaskId, Vec<&Call>>::new();
    for call in active_calls {
        calls.entry(call.task).or_default().push(call);
    }
    let mut pending = vec![(root, 0, false, origin)];
    let mut visited = HashSet::new();
    let mut rows = Vec::new();
    while let Some((id, depth, parent_paused, parent_start)) = pending.pop() {
        let Some(task) = tasks.get(&id).filter(|_| visited.insert(id)) else {
            continue;
        };
        let paused = parent_paused || task.paused;
        let calls = calls.get(&id).map(Vec::as_slice).unwrap_or_default();
        let began = task
            .began
            .or_else(|| calls.iter().filter_map(|call| call.began().or(call.since())).min());
        let latest = events
            .get(&id)
            .map(|times| times.1)
            .into_iter()
            .chain(task.attempts.iter().map(|attempt| attempt.ended))
            .max();
        let active = matches!(task.status, Status::Working | Status::Decomposing | Status::Reviewing)
            && (calls.is_empty() || calls.iter().any(|call| !call.is_queued()));
        let live = active && !paused && task.ended.is_none();
        let status = match task.status {
            Status::Closed => State::Completed,
            Status::Failed => State::Failed,
            Status::AwaitingApproval => State::Approval,
            _ if paused => State::Paused,
            Status::Blocked => State::Waiting,
            Status::Reviewing if active => State::Reviewing,
            _ if active => State::Running,
            _ => State::Queued,
        };
        let start = began.or(task.created).or(task.ended).or(latest).or(parent_start);
        let end = task.ended.or(latest).or(start);
        let start = start.or(end).unwrap_or(i64::MAX);
        let end = end.unwrap_or(start).max(start);
        rows.push(Span {
            task: id,
            depth,
            role: None,
            identity: role_style::task_role(task, calls.iter().min_by_key(|call| call.is_queued()).map(|call| call.role)),
            chat: task_menu::ChatTarget::Task,
            status,
            start,
            end,
            live: live && start != i64::MAX,
        });

        for (index, attempt) in task.attempts.iter().enumerate() {
            let status = match attempt.outcome {
                Outcome::Completed => State::Completed,
                Outcome::Failed => State::Failed,
                Outcome::Stopped => State::Stopped,
                Outcome::Unknown => State::Unknown,
            };
            rows.push(Span {
                task: id,
                depth: depth + 1,
                role: Some((attempt.role, attempt.seat)),
                identity: attempt.role,
                chat: task_menu::ChatTarget::Recorded(index),
                status,
                start: attempt.began,
                end: attempt.ended.max(attempt.began),
                live: false,
            });
        }
        for call in calls {
            let live = !call.is_queued();
            let status = match (live, call.role) {
                (false, _) => State::Queued,
                (true, Role::Reviewer) => State::Reviewing,
                (true, _) => State::Running,
            };
            let start = call.began().or_else(|| call.since()).unwrap_or(end);
            rows.push(Span {
                task: id,
                depth: depth + 1,
                role: Some(call.seat()),
                identity: call.role,
                chat: task_menu::ChatTarget::Active(call.role, call.seat().1),
                status,
                start,
                end: start,
                live,
            });
        }
        pending.extend(
            task.children
                .iter()
                .rev()
                .map(|&child| (child, depth + 1, paused, (start != i64::MAX).then_some(start))),
        );
    }
    if rows.iter().any(|row| row.start == i64::MAX) {
        let first = rows
            .iter()
            .map(|row| row.start)
            .filter(|&start| start != i64::MAX)
            .min()
            .unwrap_or(0);
        for row in rows.iter_mut().filter(|row| row.start == i64::MAX) {
            row.start = first;
            row.end = first;
        }
    }
    // Waiting and paused tasks include time spent by their subtasks and agent attempts.
    let mut parents: Vec<usize> = Vec::new();
    let mut parent_rows = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        parents.truncate(row.depth);
        parent_rows.push(parents.last().copied());
        if row.role.is_none() {
            parents.push(index);
        }
    }
    for (index, parent) in parent_rows.into_iter().enumerate().rev() {
        if let Some(parent) = parent.filter(|&parent| matches!(rows[parent].status, State::Waiting | State::Paused)) {
            rows[parent].end = rows[parent].end.max(rows[index].end);
            rows[parent].live |= rows[index].live;
        }
    }
    rows
}

#[derive(Clone, Copy)]
struct Axis {
    start: i64,
    end: i64,
}

impl Axis {
    fn x(self, track: Rect, time: i64) -> f32 {
        let span = self.end.saturating_sub(self.start).max(1) as f64;
        let fraction = (time.saturating_sub(self.start) as f64 / span).clamp(0.0, 1.0);
        (track.left() + track.width() * fraction as f32)
            .round()
            .clamp(track.left(), track.right())
    }

    fn bar(self, track: Rect, start: i64, end: i64) -> Rect {
        let minimum = track.width().min(4.0);
        let left = self.x(track, start).min(track.right() - minimum);
        let right = self.x(track, end).max(left + minimum);
        Rect::from_min_max(pos2(left, track.top()), pos2(right, track.bottom()))
    }
}

fn split(rect: Rect) -> (f32, f32) {
    let label = (rect.width() * 0.39).min(360.0).round();
    (rect.left() + label, (rect.right() - 64.0).max(rect.left() + label + 1.0))
}

pub(super) fn show(ui: &mut Ui, state: &AppState, look: &Look, run: TaskId, projection: &mut Projection) -> (Option<TaskId>, Option<Action>) {
    let p = &state.palette;
    let spydr = &state.spydr;
    let now = state.frame_now_secs;
    ui.label(heading_text(p, "Execution Timeline"));
    ui.add_space(8.0);
    projection.sync(spydr, run);
    let Some(mut axis) = projection.axis else {
        ui.label(muted(p, "No tasks in this run."));
        return (None, None);
    };
    if projection.live {
        axis.end = axis.end.max(now);
        let wait = crate::ui::widgets::until_next_second();
        ui.ctx().request_repaint_after(wait);
        crate::pane::changes_in_duration(wait);
    }

    let Axis { start, end } = axis;
    let rows = &projection.rows;
    let (ruler, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui_row(24.0)), Sense::hover());
    let mut picked = None;
    let mut action = None;
    let height = ui_row(42.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let area = egui::ScrollArea::vertical()
        .id_salt(("spydr_timeline", run))
        .auto_shrink([false, false])
        .show_rows(ui, height, rows.len(), |ui, shown| {
            for row in &rows[shown] {
                let response = show_row(ui, look, axis, row, &spydr.tasks()[&row.task].title, now, height);
                action = task_menu::show(ui, &response, state, row.task, row.chat).or(action.take());
                if response.clicked() {
                    picked = Some(row.task);
                }
            }
        });
    let ruler = ruler.with_max_x(area.inner_rect.right() - 12.0);
    let (left, right) = split(ruler);
    let painter = ui.painter();
    painter.text(
        ruler.left_center(),
        Align2::LEFT_CENTER,
        "Task",
        ui_font(Weight::Medium, 11.0),
        p.foreground_muted,
    );
    let steps = if end == start {
        0
    } else if right - left >= 320.0 {
        4
    } else if right - left >= 128.0 {
        2
    } else {
        1
    };
    for tick in 0..=steps {
        let fraction = f64::from(tick) / f64::from(steps.max(1));
        let ms = ((end.saturating_sub(start) as f64 * fraction) * 1000.0).round() as i64;
        let anchor = if tick == 0 {
            Align2::LEFT_CENTER
        } else if tick == steps {
            Align2::RIGHT_CENTER
        } else {
            Align2::CENTER_CENTER
        };
        let x = left + (right - left) * fraction as f32;
        painter.text(pos2(x, ruler.center().y), anchor, duration(ms), ui_mono(10.0), p.foreground_muted);
    }
    painter.line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0, p.border));

    (picked, action)
}

fn show_row(ui: &mut Ui, look: &Look, axis: Axis, row: &Span, task_title: &str, now: i64, height: f32) -> egui::Response {
    let p = &look.p;
    let width = (ui.available_width() - 12.0).max(1.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let attempt = row.role.map(|_| (row.start, row.end));
    let id = ui.scope_id().with(("timeline_task", row.task, row.chat, attempt));
    let response = ui.interact(rect, id, Sense::click());
    crate::render_cache::record_widget(&response);
    crate::render_cache::record_tooltip_rect(rect);
    let (track_left, track_right) = split(rect);
    let end = row.end_at(now);
    let elapsed = end.saturating_sub(row.start);
    let timing = duration(elapsed.saturating_mul(1000));
    let (status, status_icon, accent) = row.status.style(p);
    let identity = look.task_role(row.identity);
    let role = row.role.map(|(role, seat)| match role {
        Role::Worker => format!("{} {}", role.label(), seat + 1),
        _ => role.label().to_owned(),
    });
    let title = role.as_deref().unwrap_or(task_title);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 4.0, p.foreground.gamma_multiply(0.07));
    }
    if response.has_focus() {
        painter.rect_stroke(rect.shrink(1.0), 4.0, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);
    }
    let indent = (row.depth as f32 * 12.0).min(rect.width() * 0.15);
    let x = rect.left() + 10.0 + indent;
    let cy = rect.center().y;
    let mark = Rect::from_center_size(pos2(x + 1.0, cy - ui_row(8.0)), vec2(17.0, 17.0));
    let ink = identity.ink;
    painter.rect(mark, identity.radius(mark), p.surface1, Stroke::new(1.0, ink), StrokeKind::Inside);
    paint_icon(ui, identity.icon, mark.center(), 11.0, ink);
    paint_icon(ui, status_icon, pos2(x + 1.0, cy + ui_row(9.0)), 12.0, p.status_text(accent, p.surface1));
    let label_x = x + 20.0;
    let label_width = track_left - label_x - 8.0;
    paint_truncated_text(
        painter,
        label_x,
        cy - ui_row(8.0),
        label_width,
        title,
        ui_font(Weight::Medium, 12.0),
        p.foreground,
    );
    paint_truncated_text(
        painter,
        label_x,
        cy + ui_row(8.0),
        label_width,
        status,
        ui_font(Weight::Regular, 10.5),
        p.foreground_muted,
    );
    let track = Rect::from_min_max(pos2(track_left, cy - 6.0), pos2(track_right, cy + 6.0));
    painter.rect_filled(track, 4.0, p.foreground.gamma_multiply(0.06));
    let bar = axis.bar(track, row.start, end);
    painter.rect_filled(bar, identity.radius(bar), ink);
    painter.text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        &timing,
        ui_mono(10.0),
        p.foreground_muted,
    );
    response.widget_info(|| {
        let name = if let Some(role) = &role {
            format!("{}, {role}", task_title)
        } else {
            format!("{}, {}", task_title, row.identity.label())
        };
        WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {status}, {timing}"))
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if response.hovered() {
        let details = role.map_or_else(|| format!("{}, {status}, {timing}", row.identity.label()), |role| format!("{role}, {status}, {timing}"));
        lines_tooltip(response, p, &[(task_title.to_owned(), true), (details, false)])
    } else {
        response
    };
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spydr::Attempt;

    fn run() -> (Spydr, TaskId) {
        let mut spydr = Spydr::default();
        let root = spydr.submit(
            &Draft {
                title: "Run".into(),
                ..Default::default()
            },
            Place {
                workspace: "test".into(),
                cwd: "/repo".into(),
            },
        );
        (spydr, root)
    }

    #[test]
    fn spydr_timeline_lays_out_nested_tasks_and_attempts() {
        let (mut spydr, root) = run();
        let children = spydr.grow(root, &["Working", "Completed", "Failed", "Queued"]);
        let nested = spydr.grow(children[1], &["Nested", "Other"])[0];
        let mut tasks = spydr.tasks().clone();
        for task in tasks.values_mut() {
            task.created = Some(100);
        }
        let [working, completed, failed, queued] = children[..] else {
            panic!("four children")
        };
        for (id, status, began, ended) in [
            (working, Status::Working, Some(110), None),
            (completed, Status::Closed, Some(115), Some(145)),
            (nested, Status::Closed, Some(120), Some(140)),
            (failed, Status::Failed, Some(125), Some(150)),
            (queued, Status::Ready, None, None),
        ] {
            let task = tasks.get_mut(&id).unwrap();
            task.status = status;
            task.began = began;
            task.ended = ended;
        }
        tasks.get_mut(&completed).unwrap().attempts.extend([
            Attempt {
                role: Role::Worker,
                seat: 0,
                agent_id: None,
                began: 115,
                ended: 130,
                outcome: Outcome::Completed,
            },
            Attempt {
                role: Role::Reviewer,
                seat: 0,
                agent_id: None,
                began: 130,
                ended: 145,
                outcome: Outcome::Completed,
            },
        ]);
        let rows = layout(&tasks, &[], &BTreeMap::new(), root);
        assert_eq!(
            rows.iter().map(|row| (row.task, row.depth, row.role)).collect::<Vec<_>>(),
            [
                (root, 0, None),
                (working, 1, None),
                (completed, 1, None),
                (completed, 2, Some((Role::Worker, 0))),
                (completed, 2, Some((Role::Reviewer, 0))),
                (nested, 2, None),
                (tasks[&completed].children[1], 2, None),
                (failed, 1, None),
                (queued, 1, None),
            ]
        );
        assert_eq!((rows[0].start, rows[0].end_at(160)), (100, 160));
        assert!(matches!(rows[1].status, State::Running));
        assert_eq!((rows[1].start, rows[1].end_at(160)), (110, 160));
        assert!(matches!(rows[2].status, State::Completed));
        assert_eq!((rows[2].start, rows[2].end_at(160)), (115, 145));
        assert!(matches!(rows[7].status, State::Failed));
        assert_eq!((rows[7].start, rows[7].end_at(160)), (125, 150));
        assert!(matches!(rows[8].status, State::Queued));
        assert_eq!((rows[8].start, rows[8].end_at(160)), (100, 100));

        let axis = Axis { start: 100, end: 160 };
        let track = Rect::from_min_max(pos2(200.0, 10.0), pos2(320.0, 22.0));
        let bar = axis.bar(track, rows[1].start, rows[1].end_at(160));
        assert_eq!((bar.left(), bar.right()), (220.0, 320.0));
        assert_eq!(axis.bar(track, 160, 160).width(), 4.0);
    }

    #[test]
    fn spydr_timeline_handles_empty_and_legacy_runs() {
        let (mut spydr, root) = run();
        let children = spydr.grow(root, &["Known", "Unknown"]);
        let mut tasks = spydr.tasks().clone();
        let events = BTreeMap::new();
        assert!(layout(&BTreeMap::new(), &[], &events, root).is_empty());
        for task in tasks.values_mut() {
            task.created = None;
            task.began = None;
            task.ended = None;
        }
        tasks.get_mut(&children[0]).unwrap().ended = Some(200);
        tasks.get_mut(&children[0]).unwrap().status = Status::Closed;
        let rows = layout(&tasks, &[], &events, root);
        assert!(rows.iter().all(|row| row.start == 200 && row.end == 200 && !row.live));

        tasks.get_mut(&children[0]).unwrap().ended = None;
        let rows = layout(&tasks, &[], &events, root);
        assert!(rows.iter().all(|row| row.start == row.end && !row.live));
    }

    #[test]
    fn spydr_timeline_reuses_projection_and_refreshes_on_task_or_run_change() {
        let (mut spydr, root) = run();
        let other = spydr.submit(
            &Draft {
                title: "Other".into(),
                ..Default::default()
            },
            Place {
                workspace: "test".into(),
                cwd: "/repo".into(),
            },
        );
        let mut projection = Projection::default();
        projection.sync(&spydr, root);
        let rows = projection.rows.as_ptr();
        projection.sync(&spydr, root);
        assert_eq!(projection.rows.as_ptr(), rows);
        spydr.set_paused(root, true);
        projection.sync(&spydr, root);
        assert!(matches!(projection.rows[0].status, State::Paused));
        projection.sync(&spydr, other);
        assert_eq!(projection.rows[0].task, other);
        assert!(matches!(projection.rows[0].status, State::Queued));
    }
}
