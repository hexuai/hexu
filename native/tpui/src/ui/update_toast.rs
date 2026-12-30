//! The notice about updates of tpui, `tp` and `paseo-tp` in the bottom left corner. A click updates
//! and restarts, and [`poll`] decides what there is to tell.

use crate::icons::Icon;
use crate::releases::{ReleaseStatus, is_newer};
use crate::state::{ActiveView, AppState};
use crate::theme::{Palette, ui_px};
use crate::ui::glass;
use crate::ui::notifications::toast_rect;
use crate::ui::settings::updates::TpUpdatesState;
use crate::ui::widgets::{IconButton, paint_focus_ring, paint_hover, paint_icon};
use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, WidgetInfo};
use std::hash::{Hash as _, Hasher as _};

/// How many dismissed notices stay remembered.
const REMEMBERED: usize = 12;
const WIDTH: f32 = 320.0;
const PAD: f32 = 10.0;
const ICON: f32 = 16.0;
const CLOSE: f32 = 18.0;
const FADE: f64 = 0.15;
pub(super) const CARD: &str = "paseo_update_toast_card";
pub(super) const CLOSE_BUTTON: &str = "paseo_update_toast_close";

/// What a click on the notice does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Nothing,
    Restart,
    /// Installs what is available: tpui by itself, through `tp`, or both.
    Update { own: bool, tools: bool },
    /// Asks before it reloads the daemon, which can stop agents.
    ReloadDaemon,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Notice {
    /// Names this notice once it is dismissed. Empty for one that goes by itself.
    id: String,
    is_problem: bool,
    title: String,
    detail: String,
    act: Act,
}

/// The notice, and where it can be.
#[derive(Default)]
pub struct UpdateToast {
    notice: Option<Notice>,
    /// What `notice` was made from.
    key: u64,
    /// Changes with the notice.
    pub revision: u64,
    since: f64,
    /// The list of the sidebar, above its footer, where it was painted last. Most frames show it as
    /// it was before, or not at all.
    pub sidebar: Option<Rect>,
    /// What went wrong with an update that the user asked for.
    failure: Option<String>,
    /// What the user has asked for: a release of tpui by itself, and what `tp` installs.
    asked: (bool, bool),
    /// `tp update` has to start once a check is over.
    starts_tools: bool,
}

/// `tpui-v1.4.0` and `tp-v1.4.0` as `1.4.0`.
pub(super) fn number(tag: &str) -> &str {
    let tag = tag.strip_prefix("tp-v").unwrap_or(tag);
    crate::releases::version_from_tag(tag).unwrap_or(tag)
}

/// The names and versions of what `tp` can install.
fn tools_available(updates: &TpUpdatesState, with_ui: bool) -> Vec<String> {
    let Some(check) = updates.latest() else { return Vec::new() };
    // A build without a tag is someone's own.
    let is_new = |tag: &str, than: &Option<String>| than.as_deref().is_some_and(|than| is_newer(tag, than));
    let (ui, tp) = (check.effective_tpui_tag(), check.tp_tag.as_deref().unwrap_or(&check.tag));
    let mut names = Vec::new();
    if with_ui && check.tpui_update_available && is_new(ui, &check.current_tpui_tag) {
        names.push(format!("TPUI {}", number(ui)));
    }
    if check.paseo_update_available && is_new(&check.tag, &check.current_tag) {
        names.push(format!("daemon {}", number(&check.tag)));
    }
    if check.tp_update_available {
        names.push(format!("tp {}", number(tp)));
    }
    names
}

/// All there is to tell now, the most important first.
fn notices(state: &AppState, failure: Option<&str>) -> Vec<Notice> {
    let mut all = Vec::new();
    let updates = &state.tp_updates;
    let version = |tag: &str| if tag.is_empty() { "The new build".to_owned() } else { format!("TPUI {}", number(tag)) };
    if state.update_wanted {
        let detail = match &state.update_status {
            ReleaseStatus::Downloading(tag) => Some(format!("Downloading TPUI {}", number(tag))),
            ReleaseStatus::Checking => Some("Checking the release".into()),
            _ => updates.progress.clone(),
        };
        if let Some(detail) = detail {
            all.push(Notice { id: String::new(), is_problem: false, title: "Updating".into(), detail, act: Act::Nothing });
        }
    }
    if let Some(error) = failure {
        all.push(Notice {
            id: "failure".into(),
            is_problem: true,
            title: "Update failed".into(),
            detail: format!("{error} Click for details."),
            act: Act::Settings,
        });
    }
    let skipped = updates.latest().and_then(|check| check.skipped.clone()).unwrap_or_default();
    let failed = [
        ("TPUI", state.update_skipped.as_ref()),
        ("Daemon", skipped.daemon.as_ref()),
        ("tp", skipped.tp.as_ref()),
    ];
    for (name, skipped) in failed {
        let Some(skipped) = skipped.filter(|skipped| !skipped.is_by_hand()) else { continue };
        let back = skipped.restored.as_deref().map_or("The earlier version", number);
        all.push(Notice {
            id: format!("skipped:{name}:{}", skipped.tag),
            is_problem: true,
            title: format!("{name} {} did not start", number(&skipped.tag)),
            detail: format!("{back} is back. Click for details."),
            act: Act::Settings,
        });
    }
    if state.update_ready {
        let tag = state.update_version.as_deref().unwrap_or_default();
        let detail = if state.restarts_by_itself() {
            "Restarts when you pause. Click to restart now."
        } else {
            "Click to restart into it."
        };
        all.push(Notice {
            id: format!("ready:{tag}"),
            is_problem: false,
            title: format!("{} is ready", version(tag)),
            detail: detail.into(),
            act: Act::Restart,
        });
    }
    let own = match &state.update_status {
        ReleaseStatus::Available { latest } if state.updates_itself => Some(latest),
        _ => None,
    };
    let own = own.filter(|tag| state.update_skipped.as_ref().is_none_or(|skipped| skipped.tag != **tag));
    // One that `tp` installed is updated without a click when that is automatic.
    let with_ui = state.managed_by_tp && !state.update_ready && !updates.installs_tpui(state.config.updates_automatically());
    let tools = tools_available(updates, with_ui);
    if (own.is_some() || !tools.is_empty()) && !updates.is_updating() {
        let act = Act::Update { own: own.is_some(), tools: !tools.is_empty() };
        let names: Vec<String> = own.map(|tag| version(tag)).into_iter().chain(tools).collect();
        let names = names.join(", ");
        all.push(Notice {
            id: format!("available:{names}"),
            is_problem: false,
            title: "Update available".into(),
            detail: format!("{names}. Click to update and restart."),
            act,
        });
    }
    if updates.daemon_needs_restart() && !updates.is_restarting_daemon() {
        let tag = updates.installed_tag().unwrap_or_default();
        all.push(Notice {
            id: format!("daemon:{tag}"),
            is_problem: false,
            title: format!("Daemon {} is ready", number(tag)),
            detail: "Click to reload the daemon.".into(),
            act: Act::ReloadDaemon,
        });
    }
    all
}

impl UpdateToast {
    fn key_of(&self, state: &AppState) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        state.update_ready.hash(&mut hash);
        state.update_version.hash(&mut hash);
        state.update_wanted.hash(&mut hash);
        state.update_status.hash(&mut hash);
        state.update_skipped.as_ref().map(|skipped| (&skipped.tag, &skipped.restored)).hash(&mut hash);
        (state.updates_itself, state.managed_by_tp, state.config.updates_automatically()).hash(&mut hash);
        state.restarts_by_itself().hash(&mut hash);
        state.tp_updates.revision.hash(&mut hash);
        state.config.dismissed_updates.hash(&mut hash);
        self.failure.hash(&mut hash);
        hash.finish()
    }
}

/// Follows an update that the user asked for, and starts one of a tpui that `tp` installed if updates
/// are automatic. Call it on every frame, after the news of the background threads.
pub fn poll(ctx: &egui::Context, state: &mut AppState) {
    let updates = &mut state.tp_updates;
    if std::mem::take(&mut state.update_toast.starts_tools) {
        if updates.is_checking() || updates.is_restarting_daemon() {
            state.update_toast.starts_tools = true;
        } else {
            updates.start_update(ctx, None);
        }
    } else if state.managed_by_tp && updates.installs_tpui(state.config.updates_automatically()) {
        updates.install_tpui(ctx);
    }
    if state.update_wanted {
        follow(state);
    }
    refresh(ctx, state);
}

/// Ends the wait for an update when it has failed or there is nothing left to restart into.
fn follow(state: &mut AppState) {
    let (own, tools) = state.update_toast.asked;
    let is_busy = state.install_update_requested
        || own && state.update_status.is_busy()
        || state.update_toast.starts_tools
        || state.tp_updates.is_updating();
    if is_busy {
        return;
    }
    let own_error = match &state.update_status {
        ReleaseStatus::Failed(error) if own => Some(error),
        _ => None,
    };
    let outcome = state.tp_updates.last_outcome.as_ref().filter(|_| tools);
    let error = own_error.or(outcome.and_then(|outcome| outcome.as_ref().err()));
    state.update_toast.failure = error.cloned();
    let is_installed = own && matches!(state.update_status, ReleaseStatus::Installed { .. })
        || state.managed_by_tp && outcome.is_some_and(|outcome| outcome.as_ref().is_ok_and(|done| done.tpui_changed));
    state.update_wanted = state.update_ready || is_installed;
}

/// Makes the notice anew if anything that it tells has changed.
fn refresh(ctx: &egui::Context, state: &mut AppState) {
    let key = state.update_toast.key_of(state);
    if key == state.update_toast.key {
        return;
    }
    let dismissed = &state.config.dismissed_updates;
    let all = notices(state, state.update_toast.failure.as_deref());
    let notice = all.into_iter().find(|notice| !dismissed.contains(&notice.id));
    let toast = &mut state.update_toast;
    toast.key = key;
    if toast.notice != notice {
        if toast.notice.is_none() {
            toast.since = ctx.input(|i| i.time);
        }
        toast.notice = notice;
        toast.revision += 1;
        ctx.request_repaint();
    }
}

/// The bottom left corner of the notice, and its width.
fn place(sidebar: Option<Rect>, content: Rect, above_composer: f32) -> (Pos2, f32) {
    match sidebar.filter(|list| list.width() >= 180.0 && list.height() >= 160.0) {
        Some(list) => (list.left_bottom() + Vec2::new(8.0, -8.0), (list.width() - 16.0).min(WIDTH)),
        None => {
            let left = content.left() + 20.0;
            (Pos2::new(left, above_composer), WIDTH.min(content.right() - 20.0 - left))
        }
    }
}

/// Shows the notice in the list of the `sidebar`, or at the left of `content` above the composer when
/// there is no sidebar. It goes above a toast in its way, so `show_toast` runs first.
pub(super) fn show(ctx: &egui::Context, state: &mut AppState, sidebar: Option<Rect>, content: Rect, above_composer: f32) {
    // Settings tells the same in full, and Zen keeps the window calm.
    if state.active_view == ActiveView::Settings || crate::motion::is_calm() {
        return;
    }
    let Some(notice) = state.update_toast.notice.clone() else { return };
    let p = state.palette;
    let (mut corner, width) = place(sidebar, content, above_composer);
    if let Some(toast) = toast_rect(ctx, state).filter(|toast| toast.left() < corner.x + width + 8.0) {
        corner.y = corner.y.min((toast.top() - 8.0).floor());
    }
    let mut opacity = 1.0;
    if crate::motion::is_on() {
        let age = ctx.input(|i| i.time) - state.update_toast.since;
        opacity = (age / FADE).clamp(0.0, 1.0) as f32;
        if opacity < 1.0 {
            crate::render_cache::mark_dynamic_animation();
            ctx.request_repaint();
        }
    }
    let (mut is_clicked, mut is_closed) = (false, false);
    egui::Area::new(Id::unique("paseo_update_toast"))
        .order(egui::Order::Middle)
        .movable(false)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(corner)
        .show(ctx, |ui| {
            ui.set_opacity(opacity);
            (is_clicked, is_closed) = paint(ui, &p, &notice, width);
        });
    if is_closed {
        state.dismiss_update(notice.id);
    } else if is_clicked {
        act(ctx, state, notice);
    }
}

/// Returns whether the notice and its close button were clicked.
fn paint(ui: &mut Ui, p: &Palette, notice: &Notice, width: f32) -> (bool, bool) {
    let text_left = PAD + ICON + 10.0;
    let can_close = !notice.id.is_empty();
    let text_width = width - text_left - if can_close { CLOSE + 10.0 } else { PAD };
    let lines = |text: &str, size: f32, color: Color32, rows: usize| {
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(ui_px(size)), color, text_width);
        job.wrap.max_rows = rows;
        ui.painter().layout_job(job)
    };
    let title = lines(&notice.title, 13.0, p.foreground, 2);
    let detail = lines(&notice.detail, 12.0, p.foreground_muted, 3);
    let height = (PAD + title.size().y + 2.0 + detail.size().y + PAD).ceil();
    let can_click = notice.act != Act::Nothing;
    let sense = if can_click { Sense::click() } else { Sense::hover() };
    let (_, rect) = ui.allocate_space(Vec2::new(width.floor(), height));
    let resp = ui.interact(rect, Id::unique(CARD), sense);
    let radius = CornerRadius::same(8);
    let frame = egui::Frame::new()
        .fill(p.surface2)
        .stroke(Stroke::new(1.0, p.surface2.blend(p.border_accent)))
        .corner_radius(radius)
        .shadow(ui.visuals().popup_shadow);
    ui.painter().add(frame.paint(rect));
    if let Some(g) = p.glass {
        glass::paint_glass_overlay_chrome(ui.painter(), rect, 8.0, g, 0.9);
    }
    if can_click {
        paint_hover(ui, p, resp.id, rect, radius, resp.hovered() || resp.has_focus());
        paint_focus_ring(ui, p, rect, &resp);
    }
    let (icon, tint) = match notice.act {
        _ if notice.is_problem => (Icon::TriangleAlert, p.status_warning),
        Act::ReloadDaemon => (Icon::RefreshCw, p.accent_bright),
        _ => (Icon::CircleArrowUp, p.accent_bright),
    };
    let first_line = title.rows.first().map_or(ICON, |row| row.height());
    paint_icon(ui, icon, rect.min + Vec2::new(PAD + ICON / 2.0, PAD + first_line / 2.0), ICON, tint);
    let below = rect.min + Vec2::new(text_left, PAD + title.size().y + 2.0);
    ui.painter().galley(rect.min + Vec2::new(text_left, PAD), title, p.foreground);
    ui.painter().galley(below, detail, p.foreground_muted);
    let text = format!("{}. {}", notice.title, notice.detail);
    let role = if can_click { Role::Button } else { Role::Label };
    resp.widget_info(|| WidgetInfo::labeled(role, ui.is_enabled(), &text));
    let resp = if can_click { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let is_closed = can_close && {
        let center = Pos2::new(rect.right() - 6.0 - CLOSE / 2.0, rect.top() + 6.0 + CLOSE / 2.0);
        IconButton::new(Icon::X, "Dismiss").tiny().show_at(ui, p, center, Id::unique(CLOSE_BUTTON)).clicked()
    };
    (resp.clicked(), is_closed)
}

fn act(ctx: &egui::Context, state: &mut AppState, notice: Notice) {
    match notice.act {
        Act::Nothing => {}
        Act::Restart => state.restart_requested = true,
        Act::Update { own, tools } => {
            state.update_toast.failure = None;
            state.update_toast.asked = (own, tools);
            state.update_toast.starts_tools = tools;
            state.update_wanted = true;
            state.install_update_requested |= own;
        }
        Act::ReloadDaemon => {
            open_settings(state);
            state.tp_updates.request_daemon_restart();
        }
        Act::Settings => {
            open_settings(state);
            state.dismiss_update(notice.id);
        }
    }
    ctx.request_repaint();
}

fn open_settings(state: &mut AppState) {
    super::settings::open_section_by_name("updates", &mut state.config.settings_level);
    state.open_view(ActiveView::Settings);
}

impl AppState {
    /// Whether the app restarts into a new build without a click.
    pub fn restarts_by_itself(&self) -> bool {
        self.config.restart_on_update || self.update_wanted
    }

    /// Hides a notice for good. One about another version comes up again.
    fn dismiss_update(&mut self, id: String) {
        if id == "failure" {
            self.update_toast.failure = None;
            return;
        }
        let dismissed = &mut self.config.dismissed_updates;
        dismissed.push(id);
        let extra = dismissed.len().saturating_sub(REMEMBERED);
        dismissed.drain(..extra);
        self.config.save();
    }
}
