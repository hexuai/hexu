//! Settings → Updates: manages both TPUI updates (standalone/AppImage/Flatpak/DMG self-update or
//! `tp`-managed updates) and local native daemon (`paseo-tp` & `tp`) updates via background workers.

use super::{
    Build, ButtonKind, Palette, SettingsAction, TextButton, Ui, badge, card, muted, row_rule,
    section_gap, section_heading, setting_row, setting_row_with, status_row_with,
};
use crate::config::{AppConfig, SettingsLevel};
use crate::display::plural;
use crate::releases::ReleaseStatus;
use crate::theme::ui_font;
use crate::tp::{self, Local, Trouble, UpdateCheck, UpdateOutcome};
use crate::ui::widgets::{
    Tone, confirm_dialog, copy_button, field_fill, toggle_switch, wrapped_galley,
};
use crossbeam_channel::Receiver;
use egui::{Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use fastframe_fonts::Weight;

const INSTALL_UNIX: &str =
    "curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh";
const INSTALL_WINDOWS: &str =
    "Download tp-windows-x64.exe from GitHub Releases, rename it to tp.exe, and run: tp install";

/// Snapshot of the local `tp` installation and latest GitHub release check.
#[derive(Clone, Debug)]
pub struct TpUpdateSnapshot {
    pub local: Local,
    pub check: Option<Result<UpdateCheck, String>>,
    pub checked_at: String,
}

enum UpdateEvent {
    Progress(String),
    Done(Result<UpdateOutcome, String>),
}

/// Persistent background state for local `tp` / `paseo-tp` / `tp`-managed `tpui` updates.
/// Kept on `AppState` so progress and pending daemon-restart prompts survive switching views.
#[derive(Default)]
pub struct TpUpdatesState {
    pub(crate) snapshot: Option<Result<TpUpdateSnapshot, Trouble>>,
    check_rx: Option<Receiver<Result<TpUpdateSnapshot, Trouble>>>,
    update_rx: Option<Receiver<UpdateEvent>>,
    restart_rx: Option<Receiver<Result<(), String>>>,
    pub(crate) progress: Option<String>,
    pub(crate) last_outcome: Option<Result<UpdateOutcome, String>>,
    pub(crate) daemon_restart_error: Option<String>,
    pub(crate) confirm_daemon_restart: bool,
    pub(crate) daemon_updated_since_restart: bool,
}

impl TpUpdatesState {
    pub fn is_checking(&self) -> bool {
        self.check_rx.is_some()
    }

    pub fn is_updating(&self) -> bool {
        self.update_rx.is_some()
    }

    pub fn is_restarting_daemon(&self) -> bool {
        self.restart_rx.is_some()
    }

    /// Drains non-blocking worker channels on each frame. Never performs I/O on the UI thread.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.check_rx
            && let Ok(result) = rx.try_recv()
        {
            self.check_rx = None;
            if let Ok(snap) = &result
                && !snap.local.report.daemon_needs_restart()
                && !snap.local.report.runs_turbopaseo()
            {
                self.daemon_updated_since_restart = false;
            }
            self.snapshot = Some(result);
            ctx.request_repaint();
        }

        let mut update_finished = None;
        if let Some(rx) = &self.update_rx {
            while let Ok(event) = rx.try_recv() {
                match event {
                    UpdateEvent::Progress(line) => {
                        self.progress = Some(line);
                        ctx.request_repaint();
                    }
                    UpdateEvent::Done(outcome) => {
                        update_finished = Some(outcome);
                        break;
                    }
                }
            }
        }
        if let Some(outcome) = update_finished {
            self.update_rx = None;
            self.progress = None;
            if let Ok(done) = &outcome {
                let runs_local_tp = self.local().is_some_and(|local| local.report.runs_turbopaseo());
                if done.paseo_changed && runs_local_tp {
                    self.daemon_updated_since_restart = true;
                }
            }
            self.last_outcome = Some(outcome);
            // Refresh local installation & daemon state in the background after an update.
            self.check_now(ctx);
            ctx.request_repaint();
        }

        if let Some(rx) = &self.restart_rx
            && let Ok(result) = rx.try_recv()
        {
            self.restart_rx = None;
            match result {
                Ok(()) => {
                    self.daemon_restart_error = None;
                    self.daemon_updated_since_restart = false;
                    self.check_now(ctx);
                }
                Err(error) => {
                    self.daemon_restart_error = Some(error);
                }
            }
            ctx.request_repaint();
        }
    }

    /// Triggers an initial check when Settings → Updates is opened for the first time.
    pub fn ensure_checked(&mut self, ctx: &egui::Context) {
        if self.snapshot.is_none() && !self.is_checking() {
            self.check_now(ctx);
        }
    }

    /// Checks `tp doctor` and the latest GitHub release on a background thread.
    pub fn check_now(&mut self, ctx: &egui::Context) {
        if self.is_checking() || cfg!(test) {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.check_rx = Some(rx);
        let ctx = ctx.clone();
        let spawn = std::thread::Builder::new()
            .name("tpui-tp-check".into())
            .spawn(move || {
                let result = inspect_local_tp();
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        if let Err(error) = spawn {
            self.check_rx = None;
            self.snapshot = Some(Err(Trouble::Failed(error.to_string())));
        }
    }

    /// Runs `tp update` (or `tp install` if `paseo-tp` is absent) on a background thread.
    pub fn start_update(&mut self, ctx: &egui::Context, only: Option<&'static str>) {
        if self.is_updating() || self.is_restarting_daemon() {
            return;
        }
        let Some(local) = self.local().cloned() else {
            return;
        };
        self.last_outcome = None;
        self.daemon_restart_error = None;
        self.progress = Some("Starting tp update".into());
        if cfg!(test) {
            return;
        }
        let install_missing = !local.report.has_release();
        let prefix = local.report.prefix;
        let (tx, rx) = crossbeam_channel::unbounded();
        self.update_rx = Some(rx);
        let ctx = ctx.clone();
        let spawn = std::thread::Builder::new()
            .name("tpui-tp-update".into())
            .spawn(move || {
                let outcome = tp::run_update(&prefix, install_missing, only, |line| {
                    let _ = tx.send(UpdateEvent::Progress(line.to_owned()));
                    ctx.request_repaint();
                });
                let _ = tx.send(UpdateEvent::Done(outcome));
                ctx.request_repaint();
            });
        if let Err(error) = spawn {
            self.update_rx = None;
            self.progress = None;
            self.last_outcome = Some(Err(error.to_string()));
        }
    }

    /// Opens the daemon restart confirmation dialog (never restarts immediately).
    pub fn request_daemon_restart(&mut self) {
        if !self.is_restarting_daemon() && self.local().is_some() {
            self.daemon_restart_error = None;
            self.confirm_daemon_restart = true;
        }
    }

    /// Restarts the local TurboPaseo daemon after explicit user confirmation.
    fn restart_daemon_confirmed(&mut self, ctx: &egui::Context) {
        if self.is_restarting_daemon() {
            return;
        }
        let Some(local) = self.local().cloned() else {
            return;
        };
        self.confirm_daemon_restart = false;
        self.daemon_restart_error = None;
        if cfg!(test) {
            // In tests, record a pending channel without spawning a real daemon restart.
            let (_tx, rx) = crossbeam_channel::bounded(1);
            self.restart_rx = Some(rx);
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.restart_rx = Some(rx);
        let ctx = ctx.clone();
        let spawn = std::thread::Builder::new()
            .name("tpui-daemon-reload".into())
            .spawn(move || {
                let result = tp::reload_daemon(&local);
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        if let Err(error) = spawn {
            self.restart_rx = None;
            self.daemon_restart_error = Some(error.to_string());
        }
    }

    fn local(&self) -> Option<&Local> {
        self.snapshot.as_ref()?.as_ref().ok().map(|snap| &snap.local)
    }

    fn update_check(&self) -> Option<&Result<UpdateCheck, String>> {
        self.snapshot.as_ref()?.as_ref().ok()?.check.as_ref()
    }

    /// Whether the local TurboPaseo daemon is running an older release than installed on disk.
    pub fn daemon_needs_restart(&self) -> bool {
        let Some(local) = self.local() else {
            return false;
        };
        local.report.runs_turbopaseo()
            && (self.daemon_updated_since_restart || local.report.daemon_needs_restart())
    }

    /// Cached local TurboPaseo daemon detection (`Some(tag)` when `tp` sees a running
    /// TurboPaseo daemon, with `None` for the tag if the running process predates an update).
    pub(crate) fn running_turbopaseo_daemon(&self) -> Option<Option<&str>> {
        let local = self.local()?;
        if !local.report.runs_turbopaseo() {
            return None;
        }
        let tag = (!self.daemon_needs_restart())
            .then(|| {
                local
                    .report
                    .tag
                    .as_deref()
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
            })
            .flatten();
        Some(tag)
    }

    /// Test helper: injects a progress/done channel for deterministic unit tests.
    #[cfg(test)]
    fn attach_update_channel(&mut self) -> crossbeam_channel::Sender<UpdateEvent> {
        let (tx, rx) = crossbeam_channel::unbounded();
        self.update_rx = Some(rx);
        tx
    }
}

fn inspect_local_tp() -> Result<TpUpdateSnapshot, Trouble> {
    let local = tp::look()?;
    let check = Some(tp::check_updates(&local));
    let checked_at = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("Checked %b %-d, %H:%M")
        .to_string();
    Ok(TpUpdateSnapshot { local, check, checked_at })
}

pub(super) fn available(build: Build<'_>, state: &TpUpdatesState) -> bool {
    build.update_ready || matches!(build.status, ReleaseStatus::Available { .. } | ReleaseStatus::Installed { .. })
        || state.update_check().is_some_and(|check| check.as_ref().is_ok_and(|c| c.update_available))
}

#[allow(clippy::too_many_arguments)]
pub(in crate::ui::settings) fn show(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    build: Build<'_>,
    tp_updates: &mut TpUpdatesState,
    working_agents: usize,
    action: &mut SettingsAction,
) {
    tp_updates.ensure_checked(ui.ctx());

    let subtitle = "Manage this app and the local daemon separately.";
    super::group_heading(ui, p, super::Icon::CircleArrowUp, "Updates", subtitle);
    show_tpui_card(ui, config, p, build, tp_updates, action);

    section_gap(ui);
    super::group_heading(
        ui,
        p,
        super::Icon::Server,
        "TurboPaseo daemon",
        "Update the local daemon (paseo-tp) and its launcher (tp).",
    );
    show_daemon_card(ui, p, tp_updates, action);
    show_restart_confirm_dialog(ui, p, tp_updates, working_agents);

    if config.settings_level < SettingsLevel::Expert {
        return;
    }
    section_gap(ui);
    section_heading(ui, p, "Diagnostics", "Monitor rendering performance.");
    card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            "Frame timing",
            "CPU time per frame, in the bottom right corner. Hover it for graphs.",
            |ui| {
                let on = &mut config.show_fps_hud;
                action.config_changed |= toggle_switch(ui, p, on, "Frame timing");
            },
        );
    });
}

fn show_tpui_card(
    ui: &mut Ui,
    config: &mut AppConfig,
    p: &Palette,
    build: Build<'_>,
    tp_updates: &mut TpUpdatesState,
    action: &mut SettingsAction,
) {
    let any_checking = build.status.is_busy() || tp_updates.is_checking();
    card(ui, p, |ui| {
        if build.updates_itself {
            let (detail, color) = match build.status {
                ReleaseStatus::Failed(error) => (error.as_str(), p.status_danger),
                ReleaseStatus::Checking => ("Checking GitHub for a new release", p.foreground_muted),
                ReleaseStatus::Downloading(tag) => {
                    // Rendered below with dynamic string.
                    let _ = tag;
                    ("", p.foreground_muted)
                }
                ReleaseStatus::UpToDate { .. } => {
                    ("Checked GitHub: TPUI is up to date.", p.foreground_muted)
                }
                ReleaseStatus::Available { .. } => {
                    ("A newer release is available on GitHub.", p.foreground_muted)
                }
                ReleaseStatus::Installed { .. } => {
                    ("A new release was installed and is ready after restart.", p.foreground_muted)
                }
                ReleaseStatus::Idle => (
                    build
                        .note
                        .unwrap_or("Looks for a new release on GitHub every 6 hours and installs it."),
                    p.foreground_muted,
                ),
            };
            let dynamic;
            let detail = match build.status {
                ReleaseStatus::Downloading(tag) => {
                    dynamic = format!("Downloading {tag}");
                    dynamic.as_str()
                }
                ReleaseStatus::Available { latest } => {
                    dynamic = format!("{latest} is available. Click Install update to download it.");
                    dynamic.as_str()
                }
                ReleaseStatus::UpToDate { latest } => {
                    dynamic = format!("Up to date (latest release: {latest}).");
                    dynamic.as_str()
                }
                _ => detail,
            };
            setting_row_with(ui, p, ("Download updates", detail, color), |ui| {
                let on = &mut config.download_updates;
                action.config_changed |= toggle_switch(ui, p, on, "Download updates");
            });
            row_rule(ui, p);
        } else if build.managed_by_tp {
            let tp_ready = tp_updates.local().is_some();
            let tpui_update_tag = tp_updates
                .update_check()
                .and_then(|res| res.as_ref().ok())
                .filter(|check| check.tpui_update_available)
                .map(|check| check.effective_tpui_tag().to_owned());
            let detail = if tp_updates.is_updating() {
                tp_updates
                    .progress
                    .clone()
                    .unwrap_or_else(|| "Updating via tp".into())
            } else if let Some(tag) = &tpui_update_tag {
                format!("{tag} is available via tp update.")
            } else if tp_ready {
                "Installed and updated by tp. TPUI restarts into the new build once updated.".into()
            } else {
                "Installed in a tp prefix. Check local tp installation to update from here.".into()
            };
            let has_tpui_update = tpui_update_tag.is_some();
            setting_row(ui, p, "TPUI updates (managed by tp)", &detail, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if tp_updates.is_updating() {
                    ui.add_enabled_ui(false, |ui| {
                        TextButton::new(ButtonKind::Secondary, "Updating").busy().show(ui, p);
                    });
                } else {
                    if has_tpui_update
                        && TextButton::new(ButtonKind::Primary, "Update TPUI").show(ui, p).clicked()
                    {
                        tp_updates.start_update(ui.ctx(), Some("tpui"));
                    }
                    let check_btn = if any_checking {
                        TextButton::new(ButtonKind::Secondary, "Checking").busy()
                    } else {
                        TextButton::new(ButtonKind::Secondary, "Check for updates")
                    };
                    if ui
                        .add_enabled_ui(!any_checking, |ui| check_btn.show(ui, p))
                        .inner
                        .clicked()
                    {
                        action.check_updates = true;
                        tp_updates.check_now(ui.ctx());
                    }
                }
            });
            row_rule(ui, p);
        }

        setting_row(
            ui,
            p,
            "Restart automatically",
            "Restart after 3 seconds of inactivity when a new build is installed.",
            |ui| {
                let on = &mut config.restart_on_update;
                action.config_changed |= toggle_switch(ui, p, on, "Restart automatically");
            },
        );
        row_rule(ui, p);

        let available_tag = match build.status {
            ReleaseStatus::Available { latest } => Some(latest.as_str()),
            _ => None,
        };
        let (kind, title, label) = if build.update_ready {
            (ButtonKind::Primary, "A new build is installed".to_owned(), "Restart to update")
        } else if let Some(tag) = available_tag {
            (ButtonKind::Secondary, format!("{tag} is available"), "Restart now")
        } else if build.status.is_busy() {
            (ButtonKind::Secondary, "Checking for updates".to_owned(), "Restart now")
        } else if matches!(build.status, ReleaseStatus::Failed(_)) || build.note.is_some() {
            (ButtonKind::Secondary, "TPUI could not look for updates".to_owned(), "Restart now")
        } else if matches!(build.status, ReleaseStatus::UpToDate { .. }) {
            (ButtonKind::Secondary, "TPUI is up to date".to_owned(), "Restart now")
        } else {
            (ButtonKind::Secondary, "Installed build".to_owned(), "Restart now")
        };
        let version = crate::releases::version();
        let pkg = build.package_label;
        let version_text = match build.time {
            Some(time) => format!("Version {version} ({pkg}), built {time}."),
            None => format!("Version {version} ({pkg})."),
        };
        ui.label(egui::RichText::new(&title).font(super::heading_font()).color(p.foreground));
        ui.add_space(4.0);
        ui.label(muted(p, version_text));
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            if build.updates_itself && !build.update_ready {
                if available_tag.is_some()
                    && TextButton::new(ButtonKind::Primary, "Install update")
                        .show(ui, p)
                        .clicked()
                {
                    action.install_tpui_update = true;
                }
                let check_btn = if any_checking {
                    TextButton::new(ButtonKind::Secondary, "Checking").busy()
                } else {
                    TextButton::new(ButtonKind::Secondary, "Check for updates")
                };
                if ui
                    .add_enabled_ui(!any_checking, |ui| check_btn.show(ui, p))
                    .inner
                    .clicked()
                {
                    action.check_updates = true;
                    tp_updates.check_now(ui.ctx());
                }
            } else if !build.updates_itself && !build.managed_by_tp {
                let check_btn = if any_checking {
                    TextButton::new(ButtonKind::Secondary, "Checking").busy()
                } else {
                    TextButton::new(ButtonKind::Secondary, "Check for updates")
                };
                if ui
                    .add_enabled_ui(!any_checking, |ui| check_btn.show(ui, p))
                    .inner
                    .clicked()
                {
                    action.check_updates = true;
                    tp_updates.check_now(ui.ctx());
                }
            }
            action.restart |= TextButton::new(kind, label).show(ui, p).clicked();
        });
    });
}

fn show_daemon_card(
    ui: &mut Ui,
    p: &Palette,
    tp_updates: &mut TpUpdatesState,
    action: &mut SettingsAction,
) {
    card(ui, p, |ui| {
        if tp_updates.is_updating() {
            let detail = tp_updates
                .progress
                .as_deref()
                .unwrap_or("Downloading and installing the latest release");
            setting_row(ui, p, "Updating paseo-tp and tp", detail, |ui| {
                ui.add_enabled_ui(false, |ui| {
                    TextButton::new(ButtonKind::Secondary, "Updating").busy().show(ui, p);
                });
            });
            return;
        }

        if tp_updates.is_restarting_daemon() {
            setting_row(
                ui,
                p,
                "Restarting daemon",
                "Waiting for the updated TurboPaseo daemon to answer.",
                |ui| {
                    ui.add_enabled_ui(false, |ui| {
                        TextButton::new(ButtonKind::Secondary, "Restarting").busy().show(ui, p);
                    });
                },
            );
            return;
        }

        let Some(snapshot_res) = tp_updates.snapshot.clone() else {
            setting_row(
                ui,
                p,
                "Checking local tp installation",
                "Looking for tp and paseo-tp on this computer.",
                |ui| {
                    ui.add_enabled_ui(false, |ui| {
                        TextButton::new(ButtonKind::Secondary, "Checking").busy().show(ui, p);
                    });
                },
            );
            return;
        };

        let snapshot = match snapshot_res {
            Err(Trouble::Missing) => {
                setting_row(
                    ui,
                    p,
                    "tp is not installed",
                    "Install tp to check and update paseo-tp from TPUI.",
                    |ui| {
                        let btn = if tp_updates.is_checking() {
                            TextButton::new(ButtonKind::Secondary, "Checking").busy()
                        } else {
                            TextButton::new(ButtonKind::Secondary, "Check again")
                        };
                        if ui
                            .add_enabled_ui(!tp_updates.is_checking(), |ui| btn.show(ui, p))
                            .inner
                            .clicked()
                        {
                            tp_updates.check_now(ui.ctx());
                        }
                    },
                );
                let install_cmd = if cfg!(windows) { INSTALL_WINDOWS } else { INSTALL_UNIX };
                command_box(ui, p, install_cmd);
                return;
            }
            Err(Trouble::Failed(error)) => {
                setting_row_with(
                    ui,
                    p,
                    ("Could not check tp installation", &error, p.status_danger),
                    |ui| {
                        if TextButton::new(ButtonKind::Secondary, "Try again").show(ui, p).clicked()
                        {
                            tp_updates.check_now(ui.ctx());
                        }
                    },
                );
                return;
            }
            Ok(snap) => snap,
        };

        let report = &snapshot.local.report;
        let installed = report.tag.as_deref().unwrap_or("not installed");
        let check_ok = snapshot.check.as_ref().and_then(|res| res.as_ref().ok());
        let check_err = snapshot.check.as_ref().and_then(|res| res.as_ref().err());
        let has_release = report.has_release();
        let daemon_update_available = check_ok.is_some_and(|check| {
            check.tp_update_available || check.paseo_update_available
        });
        let update_available = check_ok.is_some_and(|check| check.update_available);

        let (title, detail, dot_color, text_color) = if let Some(Err(error)) = &tp_updates.last_outcome {
            (
                "Update failed".to_owned(),
                error.clone(),
                p.dot_danger,
                p.status_danger,
            )
        } else if !has_release {
            let detail = match check_ok {
                Some(check) => format!("Latest release: {}\n{}", check.tag, snapshot.checked_at),
                None => format!("Prefix: {}", report.prefix),
            };
            ("paseo-tp is not installed".to_owned(), detail, p.dot_warning, p.foreground_muted)
        } else if let Some(check) = check_ok.filter(|c| c.update_available) {
            let mut parts = Vec::new();
            if check.tp_update_available {
                parts.push("tp");
            }
            if check.paseo_update_available {
                parts.push("paseo-tp");
            }
            if check.tpui_update_available {
                parts.push("tpui");
            }
            let replaces = if parts.is_empty() {
                String::new()
            } else {
                format!(" Replaces {}.", parts.join(", "))
            };
            let heading = if daemon_update_available {
                format!("{} is available", check.tag)
            } else {
                format!("{} is available", check.effective_tpui_tag())
            };
            (
                heading,
                format!("{installed} is installed.{replaces}\n{}", snapshot.checked_at),
                p.dot_warning,
                p.foreground_muted,
            )
        } else if let Some(err) = check_err {
            (
                "Could not check for updates".to_owned(),
                format!("{installed} is installed. {err}"),
                p.dot_warning,
                p.status_danger,
            )
        } else if let Some(Ok(done)) = &tp_updates.last_outcome {
            let summary = outcome_summary(done);
            (
                "The daemon is up to date".to_owned(),
                format!("{summary}\n{}", snapshot.checked_at),
                p.dot_success,
                p.foreground_muted,
            )
        } else {
            let tp_ver = check_ok
                .and_then(|c| c.tp_version.as_deref())
                .map(|v| format!(", tp {v}"))
                .unwrap_or_default();
            (
                "The daemon is up to date".to_owned(),
                format!("paseo-tp {installed}{tp_ver}\n{}", snapshot.checked_at),
                p.dot_success,
                p.foreground_muted,
            )
        };

        status_row_with(ui, p, (&title, &detail, text_color, dot_color), |ui| {
            // Row runs right-to-left.
            ui.spacing_mut().item_spacing.x = 8.0;
            if !has_release {
                if TextButton::new(ButtonKind::Primary, "Install paseo-tp")
                    .show(ui, p)
                    .clicked()
                {
                    tp_updates.start_update(ui.ctx(), None);
                }
            } else if update_available || matches!(tp_updates.last_outcome, Some(Err(_))) {
                let label = if matches!(tp_updates.last_outcome, Some(Err(_))) {
                    "Try again"
                } else {
                    "Install update"
                };
                if TextButton::new(ButtonKind::Primary, label).show(ui, p).clicked() {
                    tp_updates.start_update(ui.ctx(), None);
                }
            }
            let check_btn = if tp_updates.is_checking() {
                TextButton::new(ButtonKind::Secondary, "Checking").busy()
            } else {
                TextButton::new(ButtonKind::Secondary, "Check for updates")
            };
            if ui
                .add_enabled_ui(!tp_updates.is_checking(), |ui| check_btn.show(ui, p))
                .inner
                .clicked()
            {
                action.check_updates = true;
                tp_updates.check_now(ui.ctx());
            }
        });

        if tp_updates.daemon_needs_restart() {
            row_rule(ui, p);
            let pid_label = report
                .pid()
                .map(|pid| format!("PID {pid}"))
                .unwrap_or_else(|| "running".into());
            let service_note = snapshot
                .local
                .service
                .as_deref()
                .map(|unit| format!(" ({unit})"))
                .unwrap_or_default();
            let detail = match &tp_updates.daemon_restart_error {
                Some(err) => err.clone(),
                None => format!(
                    "The running daemon ({pid_label}{service_note}) is still on an earlier release. Hot-reloading switches the worker while active agents and terminals keep running."
                ),
            };
            let color = if tp_updates.daemon_restart_error.is_some() {
                p.status_danger
            } else {
                p.foreground_muted
            };
            setting_row_with(
                ui,
                p,
                ("Reload daemon to apply update", &detail, color),
                |ui| {
                    if TextButton::new(ButtonKind::Primary, "Reload daemon")
                        .show(ui, p)
                        .clicked()
                    {
                        tp_updates.request_daemon_restart();
                    }
                },
            );
        } else if report.runs_turbopaseo() {
            row_rule(ui, p);
            let pid = report
                .pid()
                .map(|pid| format!("PID {pid}"))
                .unwrap_or_else(|| "running".into());
            let listen = report
                .daemon
                .as_ref()
                .and_then(|d| d.listen.as_deref())
                .unwrap_or(&report.endpoint);
            let detail = format!("{pid} · {listen}");
            setting_row(ui, p, "Local TurboPaseo daemon", &detail, |ui| {
                badge(ui, p, Tone::Success, "Running");
            });
        } else if matches!(tp_updates.last_outcome, Some(Ok(ref done)) if done.paseo_changed) {
            row_rule(ui, p);
            setting_row(
                ui,
                p,
                "Local daemon is stopped",
                "The updated release will be used the next time you start the daemon.",
                |ui| {
                    badge(ui, p, Tone::Neutral, "Stopped");
                },
            );
        }
    });
}

fn outcome_summary(done: &UpdateOutcome) -> String {
    let tpui_tag = done.tpui_tag.as_deref().filter(|t| !t.is_empty()).unwrap_or(&done.tag);
    if !done.changed {
        return if tpui_tag != done.tag {
            format!("Already at {} (tpui {})", done.tag, tpui_tag)
        } else {
            format!("Already at {}", done.tag)
        };
    }
    let mut parts = Vec::new();
    if done.tp_changed {
        parts.push(format!("tp ({})", done.tag));
    }
    if done.paseo_changed {
        parts.push(format!("paseo-tp ({})", done.tag));
    }
    if done.tpui_changed {
        parts.push(format!("tpui ({tpui_tag})"));
    }
    if parts.is_empty() {
        format!("Updated to {}", done.tag)
    } else if tpui_tag == done.tag {
        let names: Vec<&str> = [
            done.tp_changed.then_some("tp"),
            done.paseo_changed.then_some("paseo-tp"),
            done.tpui_changed.then_some("tpui"),
        ]
        .into_iter()
        .flatten()
        .collect();
        format!("Updated {} to {}", names.join(", "), done.tag)
    } else {
        format!("Updated {}", parts.join(", "))
    }
}

fn show_restart_confirm_dialog(
    ui: &Ui,
    p: &Palette,
    tp_updates: &mut TpUpdatesState,
    working_agents: usize,
) {
    if !tp_updates.confirm_daemon_restart {
        return;
    }
    let service = tp_updates
        .local()
        .and_then(|local| local.service.as_deref())
        .map(str::to_owned);
    let content = |ui: &mut Ui| {
        let base = match &service {
            Some(unit) => format!(
                "Hot-reload the daemon worker for {unit} to switch to the installed paseo-tp release. Clients briefly reconnect; active agents, terminals, projects, and conversations keep running."
            ),
            None => "Hot-reload the local TurboPaseo daemon worker to switch to the installed paseo-tp release. Clients briefly reconnect; active agents, terminals, projects, and conversations keep running.".to_owned(),
        };
        ui.label(muted(p, &base));
        if working_agents > 0 {
            ui.add_space(4.0);
            let verb = if working_agents == 1 { "is" } else { "are" };
            let note = format!(
                "{} {verb} working and will stay running across the reload.",
                plural(working_agents, "agent")
            );
            ui.label(
                egui::RichText::new(note)
                    .font(ui_font(Weight::Regular, 13.0))
                    .color(p.foreground_muted),
            );
        }
    };
    let button = TextButton::new(ButtonKind::Primary, "Reload daemon");
    match confirm_dialog(
        ui.ctx(),
        p,
        "updates_restart_daemon",
        420.0,
        "Reload the daemon?",
        content,
        button,
    ) {
        Some(true) => tp_updates.restart_daemon_confirmed(ui.ctx()),
        Some(false) => tp_updates.confirm_daemon_restart = false,
        None => {}
    }
}

fn command_box(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(12.0);
    let width = ui.available_width();
    let galley = wrapped_galley(ui, text, crate::theme::ui_mono(12.0), p.foreground, width - 52.0);
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width, (galley.size().y + 16.0).round()), Sense::hover());
    ui.painter().rect(
        rect,
        6,
        field_fill(p),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.min + Vec2::new(12.0, 8.0), galley, p.foreground);
    let button =
        Rect::from_center_size(Pos2::new(rect.right() - 20.0, rect.center().y), Vec2::splat(24.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(button), |ui| {
        copy_button(ui, p, "Copy the command", text)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tp::{Daemon, Report};

    fn snapshot_running(tag: &str, latest: &str, older_running_daemon: bool) -> TpUpdateSnapshot {
        let mut issues = Vec::new();
        if older_running_daemon {
            issues.push("daemon is running paseo-old; run tp restart to switch releases".into());
        }
        let local = Local {
            report: Report {
                prefix: "/home/me/.local".into(),
                tag: Some(tag.into()),
                home: "/home/me/.paseo".into(),
                endpoint: "127.0.0.1:6767".into(),
                configured_endpoint: "127.0.0.1:6767".into(),
                daemon: Some(Daemon {
                    pid: Some(1234),
                    listen: Some("127.0.0.1:6767".into()),
                }),
                executable: Some("/home/me/.local/opt/turbopaseo/paseo-1/paseo-daemon".into()),
                listener: "daemon".into(),
                issues,
            },
            service: None,
            is_switched: false,
        };
        let update_available = tag != latest;
        TpUpdateSnapshot {
            local,
            check: Some(Ok(UpdateCheck {
                tag: latest.into(),
                tpui_tag: None,
                current_tag: Some(tag.into()),
                current_tpui_tag: None,
                tp_version: Some(tag.into()),
                tp_update_available: update_available,
                paseo_update_available: update_available,
                tpui_update_available: update_available,
                update_available,
            })),
            checked_at: "Checked now".into(),
        }
    }

    #[test]
    fn paseo_update_marks_daemon_restart_needed_without_auto_restarting() {
        let (ctx, _state) = crate::ui::tests::test_ctx_and_state();
        let mut updates = TpUpdatesState {
            snapshot: Some(Ok(snapshot_running("v0.23.0-tp-8", "v0.23.0-tp-9", false))),
            ..Default::default()
        };
        assert!(!updates.daemon_needs_restart());

        let tx = updates.attach_update_channel();
        tx.send(UpdateEvent::Progress("downloading paseo-tp-linux-x64".into()))
            .unwrap();
        updates.poll(&ctx);
        assert!(updates.is_updating());
        assert_eq!(updates.progress.as_deref(), Some("downloading paseo-tp-linux-x64"));

        tx.send(UpdateEvent::Done(Ok(UpdateOutcome {
            tag: "v0.23.0-tp-9".into(),
            tpui_tag: None,
            tp_changed: true,
            paseo_changed: true,
            tpui_changed: true,
            changed: true,
        })))
        .unwrap();
        updates.poll(&ctx);
        assert!(!updates.is_updating());
        assert!(updates.daemon_needs_restart());
        assert!(
            !updates.is_restarting_daemon() && !updates.confirm_daemon_restart,
            "daemon must NEVER auto-restart after tp update"
        );
    }

    #[test]
    fn daemon_restart_requires_explicit_confirmation() {
        let (ctx, _state) = crate::ui::tests::test_ctx_and_state();
        let mut updates = TpUpdatesState {
            snapshot: Some(Ok(snapshot_running("v0.23.0-tp-9", "v0.23.0-tp-9", true))),
            ..Default::default()
        };
        assert!(updates.daemon_needs_restart());
        updates.request_daemon_restart();
        assert!(updates.confirm_daemon_restart);
        assert!(!updates.is_restarting_daemon(), "must wait for confirmation dialog");

        // Escape cancels the confirmation dialog without restarting.
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut out = ctx.run_ui(input, |ui| {
            show_restart_confirm_dialog(ui, &p, &mut updates, 2);
        });
        out.textures_delta.clear();
        assert!(!updates.confirm_daemon_restart);
        assert!(!updates.is_restarting_daemon());

        // Confirming starts the restart.
        updates.request_daemon_restart();
        updates.restart_daemon_confirmed(&ctx);
        assert!(!updates.confirm_daemon_restart);
        assert!(updates.is_restarting_daemon());
    }

    #[test]
    fn tp_managed_tpui_shows_update_controls_in_settings() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let mut tp_updates = TpUpdatesState {
            snapshot: Some(Ok(snapshot_running("v0.23.0-tp-8", "v0.23.0-tp-9", false))),
            ..Default::default()
        };
        let build = Build {
            time: Some("Dec 29 2026, 22:00"),
            update_ready: false,
            updates_itself: false,
            managed_by_tp: true,
            package_label: "managed by tp",
            status: &ReleaseStatus::Idle,
            note: None,
        };
        let mut action = SettingsAction::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            show(ui, &mut state.config, &p, build, &mut tp_updates, 1, &mut action);
        });
        out.textures_delta.clear();
        assert!(!tp_updates.is_updating());
        assert!(!action.restart);
    }
}
