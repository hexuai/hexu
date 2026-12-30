//! Local daemon control (`tp`) surface in Settings → System → Local daemon.
//!
//! All `tp` CLI invocations execute on named background worker threads and wake
//! the UI via `ctx.request_repaint()`. Destructive or disruptive actions
//! (`tp stop`, `tp restart`, `tp rollback`, `tp migrate --fix`) require
//! confirmation through [`confirm_dialog`].

use super::{
    ButtonKind, Palette, RichText, STACK_ROW_WIDTH, TextButton, Ui, card, muted, row_rule,
    section_gap, section_heading, setting_row, status_row,
};
use crate::display::plural;
use crate::icons::Icon;
use crate::motion;
use crate::theme::{ui_font, ui_mono, ui_row};
use crate::tp::{
    self, ConfigChange, ConfigList, ConfigSetting, DaemonLimits, DaemonStatus, LifecycleResult, LogsResult,
    MigrateReport, ReleasesList, Report, RollbackResult, StatusReport, TpCli, Trouble,
};
use crate::ui::widgets::{
    CONTROL_HEIGHT, FieldStyle, IconButton, Tone, badge, confirm_dialog, copy_button, field_fill, fold_row,
    label_at, notice, paint_cached_text, paint_spinner, paint_waiting_ring, row_galley_top, segmented_control,
    text_field, wrapped_galley,
};
use crossbeam_channel::{Receiver, Sender};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder, Vec2};
use fastframe_fonts::Weight;
use std::collections::{HashMap, HashSet};

const LOG_LINE_CHOICES: &[(usize, &str)] = &[(100, "100"), (200, "200"), (500, "500")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    Stop,
    Reload,
    Restart,
    Rollback {
        target_label: String,
        target_arg: Option<String>,
    },
    MigrateFix {
        fixable_count: usize,
        summaries: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BusyLifecycle {
    Start,
    Stop,
    Reload,
    Restart,
    Rollback,
    MigrateFix,
}

impl BusyLifecycle {
    const fn label(self) -> &'static str {
        match self {
            Self::Start => "Starting daemon",
            Self::Stop => "Stopping daemon",
            Self::Reload => "Reloading daemon",
            Self::Restart => "Restarting daemon",
            Self::Rollback => "Rolling back release",
            Self::MigrateFix => "Applying migration fixes",
        }
    }
}

enum JobResult {
    Status(Result<StatusReport, Trouble>),
    Lifecycle {
        action: BusyLifecycle,
        result: Result<LifecycleResult, Trouble>,
    },
    ConfigList(Result<ConfigList, Trouble>),
    ConfigUpdate {
        name: String,
        previous_value: String,
        typed_draft: String,
        result: Result<ConfigChange, Trouble>,
    },
    Logs {
        lines: usize,
        result: Result<LogsResult, Trouble>,
    },
    Doctor(Result<(Report, String), Trouble>),
    Releases(Result<ReleasesList, Trouble>),
    Rollback {
        target_label: String,
        result: Result<RollbackResult, Trouble>,
    },
    MigrateCheck(Result<MigrateReport, Trouble>),
    MigrateFix(Result<MigrateReport, Trouble>),
}

/// Persistent in-memory state for **Settings → Local daemon (`tp`)**.
pub struct DaemonControlState {
    cli: TpCli,
    tx: Sender<JobResult>,
    rx: Receiver<JobResult>,
    initialized: bool,

    // Status & lifecycle
    status: Option<Result<StatusReport, Trouble>>,
    loading_status: bool,
    busy_lifecycle: Option<BusyLifecycle>,
    lifecycle_notice: Option<(Tone, String)>,

    // Config (`tp config`)
    config: Option<Result<ConfigList, Trouble>>,
    loading_config: bool,
    config_drafts: HashMap<String, String>,
    saving_config: HashSet<String>,
    config_errors: HashMap<String, String>,
    config_notice: Option<String>,
    show_more_config: bool,

    // Logs (`tp logs`)
    logs_open: bool,
    log_lines: usize,
    logs: Option<Result<LogsResult, Trouble>>,
    loading_logs: bool,

    // Doctor (`tp doctor`)
    doctor: Option<Result<(Report, String), Trouble>>,
    loading_doctor: bool,

    // Releases (`tp releases` / `tp rollback`)
    releases: Option<Result<ReleasesList, Trouble>>,
    loading_releases: bool,

    // Migration (`tp migrate`)
    migrate: Option<Result<MigrateReport, Trouble>>,
    loading_migrate: bool,

    // Pending confirmation modal
    pending_confirm: Option<ConfirmAction>,
}

impl Default for DaemonControlState {
    fn default() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            cli: TpCli::default(),
            tx,
            rx,
            initialized: false,
            status: None,
            loading_status: false,
            busy_lifecycle: None,
            lifecycle_notice: None,
            config: None,
            loading_config: false,
            config_drafts: HashMap::new(),
            saving_config: HashSet::new(),
            config_errors: HashMap::new(),
            config_notice: None,
            show_more_config: false,
            logs_open: false,
            log_lines: 100,
            logs: None,
            loading_logs: false,
            doctor: None,
            loading_doctor: false,
            releases: None,
            loading_releases: false,
            migrate: None,
            loading_migrate: false,
            pending_confirm: None,
        }
    }
}

impl DaemonControlState {
    /// Whether a confirmation dialog is currently open.
    pub fn has_modal(&self) -> bool {
        self.pending_confirm.is_some()
    }

    /// Cached local TurboPaseo daemon detection from `tp status --json`, if already loaded.
    pub(crate) fn running_turbopaseo_daemon(&self) -> Option<Option<&str>> {
        let status = self.status.as_ref()?.as_ref().ok()?;
        if !status.is_running() {
            return None;
        }
        let runs_tp = status
            .daemon
            .as_ref()
            .and_then(|daemon| daemon.executable.as_deref())
            .is_some_and(|exe| crate::releases::is_in_tp_prefix(std::path::Path::new(exe)));
        if !runs_tp {
            return None;
        }
        let tag = status
            .tag
            .as_deref()
            .map(str::trim)
            .filter(|tag| !tag.is_empty());
        Some(tag)
    }

    /// True if tests have injected a fake `tp` binary or we are outside `cfg!(test)`.
    fn can_spawn(&self) -> bool {
        !cfg!(test) || self.cli.program.is_some()
    }

    #[cfg(test)]
    pub(crate) fn set_cli(&mut self, cli: TpCli) {
        self.cli = cli;
    }

    /// Triggers a refresh of status, config, and releases on background threads.
    pub fn refresh_all(&mut self, ctx: &egui::Context) {
        self.initialized = true;
        self.refresh_status(ctx);
        self.refresh_config(ctx);
        self.refresh_releases(ctx);
        if self.logs_open {
            self.refresh_logs(ctx);
        }
    }

    /// Triggers `tp start --json` on a background thread (safe/idempotent).
    pub fn request_start(&mut self, ctx: &egui::Context) {
        if self.busy_lifecycle.is_some() {
            return;
        }
        self.lifecycle_notice = None;
        self.initialized = true;
        self.spawn_lifecycle(ctx, BusyLifecycle::Start);
    }

    /// Queues a confirmation dialog before running a disruptive action.
    pub fn ask_confirm(&mut self, action: ConfirmAction) {
        self.pending_confirm = Some(action);
    }

    /// Expands the logs viewer and fetches recent daemon logs.
    pub fn open_logs(&mut self, ctx: &egui::Context) {
        self.initialized = true;
        self.logs_open = true;
        self.refresh_logs(ctx);
    }

    /// Runs `tp doctor --json` in the background.
    pub fn refresh_doctor(&mut self, ctx: &egui::Context) {
        self.initialized = true;
        if self.loading_doctor || !self.can_spawn() {
            return;
        }
        self.loading_doctor = true;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-doctor", move || {
            let _ = tx.send(JobResult::Doctor(cli.doctor()));
            ctx.request_repaint();
        });
    }

    pub fn refresh_status(&mut self, ctx: &egui::Context) {
        if self.loading_status || !self.can_spawn() {
            return;
        }
        self.loading_status = true;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-status", move || {
            let _ = tx.send(JobResult::Status(cli.status()));
            ctx.request_repaint();
        });
    }

    fn refresh_config(&mut self, ctx: &egui::Context) {
        if self.loading_config || !self.can_spawn() {
            return;
        }
        self.loading_config = true;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-config-list", move || {
            let _ = tx.send(JobResult::ConfigList(cli.config_list()));
            ctx.request_repaint();
        });
    }

    fn refresh_logs(&mut self, ctx: &egui::Context) {
        if self.loading_logs || !self.can_spawn() {
            return;
        }
        self.loading_logs = true;
        let lines = self.log_lines;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-logs", move || {
            let _ = tx.send(JobResult::Logs { lines, result: cli.logs(lines) });
            ctx.request_repaint();
        });
    }

    fn refresh_releases(&mut self, ctx: &egui::Context) {
        if self.loading_releases || !self.can_spawn() {
            return;
        }
        self.loading_releases = true;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-releases", move || {
            let _ = tx.send(JobResult::Releases(cli.releases()));
            ctx.request_repaint();
        });
    }

    fn run_migrate_check(&mut self, ctx: &egui::Context) {
        if self.loading_migrate || !self.can_spawn() {
            return;
        }
        self.loading_migrate = true;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-migrate-check", move || {
            let _ = tx.send(JobResult::MigrateCheck(cli.migrate_check()));
            ctx.request_repaint();
        });
    }

    fn spawn_lifecycle(&mut self, ctx: &egui::Context, action: BusyLifecycle) {
        if self.busy_lifecycle.is_some() || !self.can_spawn() {
            return;
        }
        self.busy_lifecycle = Some(action);
        self.lifecycle_notice = None;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let name = match action {
            BusyLifecycle::Start => "tp-start",
            BusyLifecycle::Stop => "tp-stop",
            BusyLifecycle::Reload => "tp-reload",
            BusyLifecycle::Restart => "tp-restart",
            BusyLifecycle::Rollback => "tp-rollback",
            BusyLifecycle::MigrateFix => "tp-migrate-fix",
        };
        spawn_worker(name, move || {
            let result = match action {
                BusyLifecycle::Start => cli.start(),
                BusyLifecycle::Stop => cli.stop(),
                BusyLifecycle::Reload => cli.reload(),
                BusyLifecycle::Restart => cli.restart(),
                BusyLifecycle::Rollback | BusyLifecycle::MigrateFix => {
                    unreachable!("rollback and migrate fix use dedicated spawners")
                }
            };
            let _ = tx.send(JobResult::Lifecycle { action, result });
            ctx.request_repaint();
        });
    }

    fn spawn_rollback(&mut self, ctx: &egui::Context, target_label: String, target_arg: Option<String>) {
        if self.busy_lifecycle.is_some() || !self.can_spawn() {
            return;
        }
        self.busy_lifecycle = Some(BusyLifecycle::Rollback);
        self.lifecycle_notice = None;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-rollback", move || {
            let result = cli.rollback(target_arg.as_deref());
            let _ = tx.send(JobResult::Rollback { target_label, result });
            ctx.request_repaint();
        });
    }

    fn spawn_migrate_fix(&mut self, ctx: &egui::Context) {
        if self.busy_lifecycle.is_some() || !self.can_spawn() {
            return;
        }
        self.busy_lifecycle = Some(BusyLifecycle::MigrateFix);
        self.lifecycle_notice = None;
        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-migrate-fix", move || {
            let _ = tx.send(JobResult::MigrateFix(cli.migrate_fix()));
            ctx.request_repaint();
        });
    }

    fn apply_config_set(&mut self, ctx: &egui::Context, name: String, value: String) {
        if self.saving_config.contains(&name) || !self.can_spawn() {
            return;
        }
        let previous_value = self
            .find_setting(&name)
            .map(|s| s.value.clone())
            .unwrap_or_default();
        let typed_draft = value.clone();
        // Optimistic UI update; reverted on request failure.
        if let Some(setting) = self.find_setting_mut(&name) {
            setting.value = value.clone();
        }
        self.saving_config.insert(name.clone());
        self.config_errors.remove(&name);
        self.config_notice = None;

        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-config-set", move || {
            let result = cli.config_set(&name, &value);
            let _ = tx.send(JobResult::ConfigUpdate {
                name,
                previous_value,
                typed_draft,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn apply_config_unset(&mut self, ctx: &egui::Context, name: String) {
        if self.saving_config.contains(&name) || !self.can_spawn() {
            return;
        }
        let (previous_value, default_value) = self
            .find_setting(&name)
            .map(|s| (s.value.clone(), s.default.clone()))
            .unwrap_or_default();
        let typed_draft = self
            .config_drafts
            .get(&name)
            .cloned()
            .unwrap_or_else(|| previous_value.clone());
        if let Some(setting) = self.find_setting_mut(&name) {
            setting.value = default_value.clone();
        }
        self.config_drafts.insert(name.clone(), default_value);
        self.saving_config.insert(name.clone());
        self.config_errors.remove(&name);
        self.config_notice = None;

        let cli = self.cli.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        spawn_worker("tp-config-unset", move || {
            let result = cli.config_unset(&name);
            let _ = tx.send(JobResult::ConfigUpdate {
                name,
                previous_value,
                typed_draft,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn find_setting(&self, name: &str) -> Option<&ConfigSetting> {
        let Ok(list) = self.config.as_ref()? else { return None };
        list.items.iter().find(|s| s.name == name)
    }

    fn find_setting_mut(&mut self, name: &str) -> Option<&mut ConfigSetting> {
        let Ok(list) = self.config.as_mut()? else { return None };
        list.items.iter_mut().find(|s| s.name == name)
    }

    /// Drains all completed background worker replies without blocking.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                JobResult::Status(res) => {
                    self.loading_status = false;
                    self.status = Some(res);
                }
                JobResult::Lifecycle { action, result } => {
                    self.busy_lifecycle = None;
                    match result {
                        Ok(outcome) => {
                            if let Some(Ok(status)) = self.status.as_mut() {
                                status.daemon = Some(DaemonStatus {
                                    running: outcome.running,
                                    pid: outcome.pid,
                                    listen: outcome.listen.clone(),
                                    limits: outcome.limits.clone(),
                                    ..Default::default()
                                });
                            }
                            let msg = match action {
                                BusyLifecycle::Start => match outcome.pid {
                                    Some(pid) if outcome.changed => {
                                        format!("Local daemon started (PID {pid}).")
                                    }
                                    Some(pid) => format!("Local daemon is already running (PID {pid})."),
                                    None => "Local daemon start completed.".to_owned(),
                                },
                                BusyLifecycle::Stop => {
                                    if outcome.changed {
                                        "Local daemon stopped.".to_owned()
                                    } else {
                                        "Local daemon was already stopped.".to_owned()
                                    }
                                }
                                BusyLifecycle::Reload => match outcome.pid {
                                    Some(pid) => format!("Daemon worker reloaded (supervisor PID {pid})."),
                                    None => "Daemon worker reloaded.".to_owned(),
                                },
                                BusyLifecycle::Restart => match outcome.pid {
                                    Some(pid) => format!("Local daemon restarted (PID {pid})."),
                                    None => "Local daemon restarted.".to_owned(),
                                },
                                _ => "Daemon action completed.".to_owned(),
                            };
                            self.lifecycle_notice = Some((Tone::Success, msg));
                            self.refresh_status(ctx);
                        }
                        Err(trouble) => {
                            self.lifecycle_notice =
                                Some((Tone::Danger, trouble.display_message().to_owned()));
                        }
                    }
                }
                JobResult::ConfigList(res) => {
                    self.loading_config = false;
                    if let Ok(list) = &res {
                        for item in &list.items {
                            if !self.saving_config.contains(&item.name) {
                                self.config_drafts
                                    .entry(item.name.clone())
                                    .or_insert_with(|| item.value.clone());
                                // Keep untouched drafts synchronized with refreshed values.
                                if self
                                    .find_setting(&item.name)
                                    .is_some_and(|old| self.config_drafts.get(&item.name) == Some(&old.value))
                                {
                                    self.config_drafts.insert(item.name.clone(), item.value.clone());
                                }
                            }
                        }
                    }
                    self.config = Some(res);
                }
                JobResult::ConfigUpdate {
                    name,
                    previous_value,
                    typed_draft,
                    result,
                } => {
                    self.saving_config.remove(&name);
                    match result {
                        Ok(change) => {
                            let hint = if let Some(setting) = self.find_setting_mut(&name) {
                                setting.value = change.value.clone();
                                if !change.default.is_empty() {
                                    setting.default = change.default.clone();
                                }
                                setting.apply_note()
                            } else {
                                "Changes apply on the next daemon start or restart."
                            };
                            self.config_drafts.insert(name.clone(), change.value.clone());
                            self.config_errors.remove(&name);
                            self.config_notice = Some(format!(
                                "Saved {} = {}. {hint}",
                                change.name, change.value
                            ));
                        }
                        Err(trouble) => {
                            // Revert optimistic UI update, restore typed text, and display error.
                            if let Some(setting) = self.find_setting_mut(&name) {
                                setting.value = previous_value;
                            }
                            self.config_drafts.insert(name.clone(), typed_draft);
                            self.config_errors
                                .insert(name, trouble.display_message().to_owned());
                        }
                    }
                }
                JobResult::Logs { lines, result } => {
                    self.loading_logs = false;
                    if lines == self.log_lines {
                        self.logs = Some(result);
                    }
                }
                JobResult::Doctor(res) => {
                    self.loading_doctor = false;
                    self.doctor = Some(res);
                }
                JobResult::Releases(res) => {
                    self.loading_releases = false;
                    self.releases = Some(res);
                }
                JobResult::Rollback { target_label, result } => {
                    self.busy_lifecycle = None;
                    match result {
                        Ok(outcome) => {
                            let label = outcome
                                .tag
                                .as_deref()
                                .filter(|t| !t.is_empty())
                                .unwrap_or(&target_label);
                            self.lifecycle_notice = Some((
                                Tone::Success,
                                format!(
                                    "Active release switched to {label}. Restart the daemon to run it."
                                ),
                            ));
                            self.refresh_status(ctx);
                            self.refresh_releases(ctx);
                        }
                        Err(trouble) => {
                            self.lifecycle_notice =
                                Some((Tone::Danger, trouble.display_message().to_owned()));
                        }
                    }
                }
                JobResult::MigrateCheck(res) => {
                    self.loading_migrate = false;
                    self.migrate = Some(res);
                }
                JobResult::MigrateFix(res) => {
                    self.busy_lifecycle = None;
                    match res {
                        Ok(report) => {
                            let applied = report.applied.len();
                            self.lifecycle_notice = Some((
                                Tone::Success,
                                format!(
                                    "Applied {}.",
                                    plural(applied, "safe migration fix")
                                ),
                            ));
                            self.migrate = Some(Ok(report));
                            self.refresh_status(ctx);
                        }
                        Err(trouble) => {
                            self.lifecycle_notice =
                                Some((Tone::Danger, trouble.display_message().to_owned()));
                        }
                    }
                }
            }
        }
    }
}

fn spawn_worker(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new().name(name.into()).spawn(work) {
        log::warn!("could not spawn {name}: {error}");
    }
}

/// Renders the **Settings → Local daemon (`tp`)** screen.
pub(super) fn show(
    ui: &mut Ui,
    p: &Palette,
    state: &mut DaemonControlState,
    working_agents: usize,
) {
    state.poll(ui.ctx());
    if !state.initialized {
        state.refresh_all(ui.ctx());
    }

    show_status_card(ui, p, state);

    // If `tp` is not installed, stop after showing the install hint card.
    if matches!(state.status, Some(Err(Trouble::Missing))) {
        show_confirm_dialog(ui, p, state, working_agents);
        return;
    }

    section_gap(ui);
    show_config_card(ui, p, state);

    section_gap(ui);
    show_logs_and_diagnostics(ui, p, state);

    show_confirm_dialog(ui, p, state, working_agents);
}

fn show_status_card(ui: &mut Ui, p: &Palette, state: &mut DaemonControlState) {
    super::group_heading(
        ui,
        p,
        Icon::Server,
        "Local daemon",
        "Manage the daemon on this computer with tp.",
    );
    card(ui, p, |ui| {
        if matches!(state.status, Some(Err(Trouble::Missing))) {
            status_row(
                ui,
                p,
                (
                    "tp is not installed",
                    "Install tp to manage the local TurboPaseo daemon from here.",
                    p.dot_warning,
                ),
                |ui| {
                    let btn = busy_button(
                        TextButton::new(ButtonKind::Secondary, "Check again").icon(Icon::RefreshCw),
                        state.loading_status,
                    );
                    if ui.add_enabled_ui(!state.loading_status, |ui| btn.show(ui, p)).inner.clicked()
                    {
                        state.refresh_all(ui.ctx());
                    }
                },
            );
            ui.add_space(10.0);
            command_box(ui, p, tp::INSTALL_COMMAND);
            return;
        }

        let (title, detail, dot_color) = match &state.status {
            None => ("Checking local daemon", "Running tp status".to_owned(), p.dot_warning),
            Some(Err(trouble)) => {
                ("Could not read status", trouble.display_message().to_owned(), p.dot_danger)
            }
            Some(Ok(st)) if st.is_running() => {
                let listen = st.listen().unwrap_or("Starting");
                let daemon = st.daemon.as_ref();
                let unresponsive = daemon.and_then(|d| d.status.as_deref()) == Some("unresponsive");
                let mut detail = st
                    .pid()
                    .map_or_else(|| listen.to_owned(), |pid| format!("{listen}, PID {pid}"));
                if unresponsive {
                    if let Some(err) = daemon.and_then(|d| d.health_error.as_deref()).filter(|e| !e.is_empty()) {
                        detail.push_str(&format!(" ({err})"));
                    }
                    ("Unresponsive", detail, p.dot_warning)
                } else {
                    ("Running", detail, p.dot_success)
                }
            }
            Some(Ok(st)) if st.is_installed() => ("Stopped", "Ready to start".to_owned(), p.dot_danger),
            Some(Ok(_)) => (
                "Daemon not installed",
                "Run tp install to download the local daemon.".to_owned(),
                p.dot_warning,
            ),
        };
        let is_running = matches!(&state.status, Some(Ok(st)) if st.is_running());
        let is_installed = matches!(&state.status, Some(Ok(st)) if st.is_installed());
        let busy = state.busy_lifecycle;
        let title = busy.map_or(title, BusyLifecycle::label);

        status_row(ui, p, (title, &detail, dot_color), |ui| {
            // Row runs right to left.
            ui.spacing_mut().item_spacing.x = 8.0;
            let refresh = ui.add_enabled_ui(!state.loading_status, |ui| {
                IconButton::new(Icon::RefreshCw, "Refresh").show(ui, p)
            });
            if refresh.inner.clicked() {
                state.refresh_all(ui.ctx());
            }
            let mut button = |kind, label, action| {
                let button = busy_button(TextButton::new(kind, label), busy == Some(action));
                ui.add_enabled_ui(busy.is_none(), |ui| button.show(ui, p)).inner.clicked()
            };
            let (mut start, mut stop, mut reload, mut restart) = (false, false, false, false);
            if is_running {
                stop = button(ButtonKind::Danger, "Stop", BusyLifecycle::Stop);
                restart = button(ButtonKind::Secondary, "Restart", BusyLifecycle::Restart);
                reload = button(ButtonKind::Secondary, "Reload", BusyLifecycle::Reload);
            } else if is_installed {
                start = button(ButtonKind::Primary, "Start", BusyLifecycle::Start);
            }
            if start {
                state.request_start(ui.ctx());
            } else if stop {
                state.ask_confirm(ConfirmAction::Stop);
            } else if reload {
                state.ask_confirm(ConfirmAction::Reload);
            } else if restart {
                state.ask_confirm(ConfirmAction::Restart);
            }
        });

        if let Some((tone, message)) = &state.lifecycle_notice {
            ui.add_space(10.0);
            let icon = match tone {
                Tone::Danger => Icon::TriangleAlert,
                Tone::Success => Icon::CircleCheck,
                _ => Icon::Info,
            };
            notice(ui, p, icon, *tone, message);
        }

        if let Some(Ok(st)) = &state.status {
            row_rule(ui, p);
            let release = st.tag.as_deref().unwrap_or("Not installed");
            let tp_version = if st.tp_version.is_empty() { "Unknown" } else { st.tp_version.as_str() };
            fact_row(ui, p, "Release", release);
            fact_row(ui, p, "tp version", tp_version);
            if let Some(daemon) = st.daemon.as_ref().filter(|d| d.running || d.pid.is_some()) {
                if let Some(uptime) = daemon.uptime_seconds {
                    fact_row(ui, p, "Uptime", &tp::format_uptime_seconds(uptime));
                }
                if let Some(rss) = daemon.rss_bytes {
                    let mem = match daemon.threads.filter(|&t| t > 0) {
                        Some(threads) => format!("{} ({})", tp::format_size_bytes(rss), plural(threads as usize, "thread")),
                        None => tp::format_size_bytes(rss),
                    };
                    fact_row(ui, p, "Daemon memory", &mem);
                }
            }
            let limits = st.daemon.as_ref().and_then(|d| d.limits.as_ref());
            match limits.map(DaemonLimits::facts) {
                Some(facts) if facts.is_empty() => fact_row(ui, p, "Limits", "None"),
                Some(facts) => facts.iter().for_each(|(name, value)| fact_row(ui, p, name, value)),
                None if st.is_running() => fact_row(ui, p, "Limits", "Not enforced (Linux cgroups only)"),
                None => fact_row(ui, p, "Limits", "Inactive while stopped"),
            }
            if let Some(group) = limits.and_then(|limits| limits.group.as_deref()).filter(|group| !group.is_empty()) {
                fact_row(ui, p, "Control group", group);
            }
        }
    });
}

fn show_config_card(ui: &mut Ui, p: &Palette, state: &mut DaemonControlState) {
    section_heading(
        ui,
        p,
        "Resource limits and tp config",
        "Start or restart the daemon to apply limits. For mount changes, stop it and start it again.",
    );
    card(ui, p, |ui| {
        if state.loading_config && state.config.is_none() {
            loading_row(ui, p, "Loading tp configuration");
            return;
        }
        let items = match &state.config {
            None => {
                ui.label(muted(p, "Configuration has not been loaded yet."));
                return;
            }
            Some(Err(trouble)) => {
                notice(ui, p, Icon::TriangleAlert, Tone::Danger, trouble.display_message());
                return;
            }
            Some(Ok(list)) => list.items.clone(),
        };

        if let Some(note) = &state.config_notice {
            notice(ui, p, Icon::CircleCheck, Tone::Success, note);
            ui.add_space(10.0);
        }

        let (primary, more): (Vec<_>, Vec<_>) =
            items.into_iter().partition(ConfigSetting::is_primary_limit);
        let mut pending_set: Option<(String, String)> = None;
        let mut pending_unset: Option<String> = None;

        for (index, setting) in primary.iter().enumerate() {
            if index > 0 {
                row_rule(ui, p);
            }
            show_config_row(ui, p, state, setting, &mut pending_set, &mut pending_unset);
        }

        if !more.is_empty() {
            if !primary.is_empty() {
                row_rule(ui, p);
            }
            let label = format!("Mounts and daemon settings ({})", more.len());
            fold_row(ui, p, &label, &mut state.show_more_config, |_| {});
            if state.show_more_config {
                for setting in &more {
                    row_rule(ui, p);
                    show_config_row(ui, p, state, setting, &mut pending_set, &mut pending_unset);
                }
            }
        }

        if let Some((name, value)) = pending_set {
            state.apply_config_set(ui.ctx(), name, value);
        }
        if let Some(name) = pending_unset {
            state.apply_config_unset(ui.ctx(), name);
        }
    });
}

/// The words for a setting of `tp config`.
fn setting_title(name: &str) -> String {
    let title = match name {
        "ugit" => "ugit",
        "cpu" => "CPU",
        "workspace-cpu" => "Workspace CPU",
        "tmp-mount" => "Mount for /tmp",
        "var-tmp-mount" => "Mount for /var/tmp",
        "cache-mount" => "Mount for ~/.cache",
        "scratch-mount" => "Mount for ~/.scratch",
        "npm-mount" => "Mount for ~/.npm",
        _ => return capitalized(&name.replace('-', " ")),
    };
    title.to_owned()
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn show_config_row(
    ui: &mut Ui,
    p: &Palette,
    state: &mut DaemonControlState,
    setting: &ConfigSetting,
    pending_set: &mut Option<(String, String)>,
    pending_unset: &mut Option<String>,
) {
    let draft = state
        .config_drafts
        .entry(setting.name.clone())
        .or_insert_with(|| setting.value.clone());
    let saving = state.saving_config.contains(&setting.name);
    let dirty = draft.trim() != setting.value;
    let is_default = setting.is_default();
    let title = setting_title(&setting.name);
    let mut detail = capitalized(&setting.description);
    if !detail.is_empty() {
        detail.push_str(". ");
    }
    detail.push_str(&format!("Default: {}", setting.default));
    let width = ui.available_width();
    let field_id = format!("tp_cfg_{}", setting.name);
    let mut enter = false;

    if width >= STACK_ROW_WIDTH {
        setting_row(ui, p, &title, &detail, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // Right-to-left row: Reset, Apply, TextField.
            if ui
                .add_enabled_ui(!saving && !is_default, |ui| {
                    IconButton::new(Icon::RotateCcw, &format!("Reset {title} to default"))
                        .show(ui, p)
                })
                .inner
                .clicked()
            {
                *pending_unset = Some(setting.name.clone());
            }
            let apply_btn = busy_button(
                TextButton::new(
                    if dirty { ButtonKind::Primary } else { ButtonKind::Secondary },
                    "Apply",
                ),
                saving,
            );
            if ui
                .add_enabled_ui(!saving && dirty && !draft.trim().is_empty(), |ui| {
                    apply_btn.show(ui, p)
                })
                .inner
                .clicked()
            {
                *pending_set = Some((setting.name.clone(), draft.trim().to_owned()));
            }
            let field = text_field(
                ui,
                p,
                &field_id,
                draft,
                &setting.default,
                120.0,
                FieldStyle { mono: true, ..Default::default() },
            );
            enter = is_entered(ui, &field);
        });
    } else {
        ui.label(
            RichText::new(&title)
                .font(ui_font(Weight::Medium, 13.0))
                .color(p.foreground),
        );
        ui.add_space(2.0);
        ui.label(muted(p, &detail));
        ui.add_space(8.0);
        let field_w = (width - 120.0).clamp(100.0, 220.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            let field = text_field(
                ui,
                p,
                &field_id,
                draft,
                &setting.default,
                field_w,
                FieldStyle { mono: true, ..Default::default() },
            );
            enter = is_entered(ui, &field);
            let apply_btn = busy_button(
                TextButton::new(
                    if dirty { ButtonKind::Primary } else { ButtonKind::Secondary },
                    "Apply",
                ),
                saving,
            );
            if ui
                .add_enabled_ui(!saving && dirty && !draft.trim().is_empty(), |ui| {
                    apply_btn.show(ui, p)
                })
                .inner
                .clicked()
            {
                *pending_set = Some((setting.name.clone(), draft.trim().to_owned()));
            }
            if ui
                .add_enabled_ui(!saving && !is_default, |ui| {
                    IconButton::new(Icon::RotateCcw, &format!("Reset {title} to default"))
                        .show(ui, p)
                })
                .inner
                .clicked()
            {
                *pending_unset = Some(setting.name.clone());
            }
        });
    }

    if enter && dirty && !saving && !draft.trim().is_empty() {
        *pending_set = Some((setting.name.clone(), draft.trim().to_owned()));
    }

    if let Some(err) = state.config_errors.get(&setting.name) {
        ui.add_space(6.0);
        notice(ui, p, Icon::TriangleAlert, Tone::Danger, err);
    }
}

fn show_logs_and_diagnostics(ui: &mut Ui, p: &Palette, state: &mut DaemonControlState) {
    section_heading(
        ui,
        p,
        "Logs and diagnostics",
        "Read logs, run health checks and find migration conflicts.",
    );

    // 1. Daemon logs (`tp logs`)
    card(ui, p, |ui| {
        let log_detail = match &state.logs {
            Some(Ok(logs)) if !logs.path.is_empty() => logs.path.clone(),
            _ => "Recent lines from the local daemon log file.".to_owned(),
        };
        setting_row(ui, p, "Daemon logs", &log_detail, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let toggle_label = if state.logs_open { "Hide" } else { "Show logs" };
            let toggle_icon = if state.logs_open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            if TextButton::new(ButtonKind::Secondary, toggle_label)
                .icon(toggle_icon)
                .show(ui, p)
                .clicked()
            {
                state.logs_open = !state.logs_open;
                if state.logs_open && state.logs.is_none() {
                    state.refresh_logs(ui.ctx());
                }
            }
            if state.logs_open {
                let refresh_btn = busy_button(
                    TextButton::new(ButtonKind::Secondary, "Refresh").icon(Icon::RefreshCw),
                    state.loading_logs,
                );
                if ui
                    .add_enabled_ui(!state.loading_logs, |ui| refresh_btn.show(ui, p))
                    .inner
                    .clicked()
                {
                    state.refresh_logs(ui.ctx());
                }
            }
        });

        if state.logs_open {
            row_rule(ui, p);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.set_min_height(ui_row(CONTROL_HEIGHT));
                ui.label(muted(p, "Lines"));
                if let Some(next_lines) = segmented_control(ui, p, LOG_LINE_CHOICES, state.log_lines) {
                    state.log_lines = next_lines;
                    state.refresh_logs(ui.ctx());
                }
                if let Some(Ok(logs)) = &state.logs
                    && !logs.text.is_empty()
                {
                    copy_button(ui, p, "Copy daemon logs", &logs.text);
                }
            });
            ui.add_space(8.0);
            if state.loading_logs && state.logs.is_none() {
                loading_row(ui, p, "Reading daemon logs");
            } else {
                match &state.logs {
                    None => {
                        ui.label(muted(p, "Click Refresh to load daemon logs."));
                    }
                    Some(Err(trouble)) => {
                        notice(ui, p, Icon::TriangleAlert, Tone::Danger, trouble.display_message());
                    }
                    Some(Ok(logs)) if logs.text.trim().is_empty() => {
                        ui.label(muted(p, "The daemon log is empty."));
                    }
                    Some(Ok(logs)) => {
                        egui::Frame::new()
                            .fill(field_fill(p))
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(6)
                            .inner_margin(egui::Margin::same(1))
                            .show(ui, |ui| {
                                egui::ScrollArea::both()
                                    .id_salt("tp_daemon_logs_scroll")
                                    .max_height(258.0)
                                    .auto_shrink([false, true])
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        egui::Frame::new().inner_margin(egui::Margin::same(9)).show(ui, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&logs.text)
                                                        .font(ui_mono(11.5))
                                                        .color(p.foreground),
                                                )
                                                .selectable(true),
                                            );
                                        });
                                    });
                            });
                    }
                }
            }
        }
    });

    ui.add_space(12.0);

    // 2. Doctor (`tp doctor`)
    card(ui, p, |ui| {
        let (title, detail, color) = match &state.doctor {
            None => (
                "Doctor".to_owned(),
                "Check launchers, listener ownership, and local daemon health.".to_owned(),
                None,
            ),
            Some(Err(trouble)) => (
                "Doctor failed".to_owned(),
                trouble.display_message().to_owned(),
                Some(p.dot_danger),
            ),
            Some(Ok((report, _))) => match report.issues.len() {
                0 => (
                    "Doctor: no issues found".to_owned(),
                    format!("Endpoint {} · listener {}", report.endpoint, report.listener),
                    Some(p.dot_success),
                ),
                n => (
                    format!("Doctor: {} found", plural(n, "issue")),
                    format!("Endpoint {} · listener {}", report.endpoint, report.listener),
                    Some(p.dot_warning),
                ),
            },
        };
        result_row(ui, p, (&title, &detail, color), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let btn = busy_button(
                TextButton::new(ButtonKind::Secondary, "Run doctor").icon(Icon::Activity),
                state.loading_doctor,
            );
            if ui
                .add_enabled_ui(!state.loading_doctor, |ui| btn.show(ui, p))
                .inner
                .clicked()
            {
                state.refresh_doctor(ui.ctx());
            }
            if let Some(Ok((_, json))) = &state.doctor {
                copy_button(ui, p, "Copy tp doctor JSON", json);
            }
        });
        if let Some(Ok((report, _))) = &state.doctor
            && !report.issues.is_empty()
        {
            for issue in &report.issues {
                row_rule(ui, p);
                ui.label(RichText::new(issue).color(p.foreground));
            }
        }
    });

    ui.add_space(12.0);

    // 3. Migration audit (`tp migrate --dry-run` and confirmed `tp migrate --fix --yes`)
    card(ui, p, |ui| {
        let (title, detail, color) = match &state.migrate {
            None => (
                "Migration check".to_owned(),
                "Look for other installations, PATH entries and services that get in the way. Changes nothing."
                    .to_owned(),
                None,
            ),
            Some(Err(trouble)) => (
                "Migration check failed".to_owned(),
                trouble.display_message().to_owned(),
                Some(p.dot_danger),
            ),
            Some(Ok(report)) => {
                let c = &report.counts;
                let summary = format!(
                    "{} · {} · {} · {} fixable",
                    plural(c.blockers, "blocker"),
                    plural(c.warnings, "warning"),
                    plural(c.info, "info item"),
                    c.fixable
                );
                let tone_color = if c.blockers > 0 {
                    p.dot_danger
                } else if c.warnings > 0 {
                    p.dot_warning
                } else {
                    p.dot_success
                };
                ("Migration check".to_owned(), summary, Some(tone_color))
            }
        };

        let mut ask_migrate_fix = None;
        result_row(ui, p, (&title, &detail, color), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let btn = busy_button(
                TextButton::new(ButtonKind::Secondary, "Run migration check").icon(Icon::ShieldCheck),
                state.loading_migrate,
            );
            if ui
                .add_enabled_ui(!state.loading_migrate, |ui| btn.show(ui, p))
                .inner
                .clicked()
            {
                state.run_migrate_check(ui.ctx());
            }
            if let Some(Ok(report)) = &state.migrate {
                let safe_actions = report.safe_fix_actions();
                if !safe_actions.is_empty() {
                    let fix_btn = busy_button(
                        TextButton::new(ButtonKind::Secondary, "Apply safe fixes").icon(Icon::Wrench),
                        state.busy_lifecycle == Some(BusyLifecycle::MigrateFix),
                    );
                    if ui
                        .add_enabled_ui(state.busy_lifecycle.is_none(), |ui| fix_btn.show(ui, p))
                        .inner
                        .clicked()
                    {
                        ask_migrate_fix = Some(ConfirmAction::MigrateFix {
                            fixable_count: safe_actions.len(),
                            summaries: safe_actions
                                .iter()
                                .take(5)
                                .map(|a| a.summary.clone())
                                .collect(),
                        });
                    }
                }
            }
        });
        if let Some(confirm) = ask_migrate_fix {
            state.ask_confirm(confirm);
        }

        if let Some(Ok(report)) = &state.migrate {
            if report.findings.is_empty() && report.applied.is_empty() {
                row_rule(ui, p);
                ui.label(muted(p, "No migration conflicts found."));
            }
            for finding in &report.findings {
                row_rule(ui, p);
                let (tone, sev_label) = match finding.severity.as_str() {
                    "blocker" => (Tone::Danger, "Blocker"),
                    "warning" => (Tone::Warning, "Warning"),
                    _ => (Tone::Neutral, "Info"),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                    badge(ui, p, tone, sev_label);
                    ui.label(
                        RichText::new(&finding.summary)
                            .font(ui_font(Weight::Medium, 13.0))
                            .color(p.foreground),
                    );
                });
                if !finding.detail.is_empty() {
                    ui.add_space(4.0);
                    ui.label(muted(p, &finding.detail));
                }
                if let Some(cmd) = finding.manual_command.as_deref().filter(|c| !c.is_empty()) {
                    ui.add_space(6.0);
                    command_box(ui, p, cmd);
                }
            }
            for outcome in &report.applied {
                row_rule(ui, p);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                    badge(ui, p, Tone::Success, "Applied");
                    ui.label(RichText::new(&outcome.summary).color(p.foreground));
                });
            }
        }
    });

    section_gap(ui);
    super::group_heading(ui, p, Icon::RotateCcw, "Installed releases", "Review local versions and roll back to a previous release.");
    card(ui, p, |ui| {
        let mut ask_rollback = None;
        let detail = match &state.releases {
            None => "Local releases that tp keeps.".to_owned(),
            Some(Err(trouble)) => trouble.display_message().to_owned(),
            Some(Ok(list)) if list.items.is_empty() => "tp keeps no releases.".to_owned(),
            Some(Ok(list)) => format!("{} kept", plural(list.items.len(), "release")),
        };
        setting_row(ui, p, "Release history", &detail, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(Ok(list)) = &state.releases
                && let Some(target) = list.rollback_target()
            {
                let rb_btn = busy_button(
                    TextButton::new(ButtonKind::Danger, "Roll back").icon(Icon::RotateCcw),
                    state.busy_lifecycle == Some(BusyLifecycle::Rollback),
                );
                if ui
                    .add_enabled_ui(state.busy_lifecycle.is_none(), |ui| rb_btn.show(ui, p))
                    .inner
                    .clicked()
                {
                    ask_rollback = Some(ConfirmAction::Rollback {
                        target_label: target.display_label().to_owned(),
                        target_arg: None,
                    });
                }
            }
            let refresh_btn = busy_button(
                TextButton::new(ButtonKind::Secondary, "Refresh").icon(Icon::RefreshCw),
                state.loading_releases,
            );
            if ui
                .add_enabled_ui(!state.loading_releases, |ui| refresh_btn.show(ui, p))
                .inner
                .clicked()
            {
                state.refresh_releases(ui.ctx());
            }
        });
        if let Some(confirm) = ask_rollback {
            state.ask_confirm(confirm);
        }

        if let Some(Ok(list)) = &state.releases {
            for release in &list.items {
                row_rule(ui, p);
                let label = release.display_label();
                let subtitle = match release.tag.as_deref() {
                    None => "Local build",
                    Some(tag) if tag == release.directory => "",
                    Some(_) => release.directory.as_str(),
                };
                setting_row(ui, p, label, subtitle, |ui| {
                    if release.active {
                        badge(ui, p, Tone::Success, "Active");
                    } else if release.rollback {
                        badge(ui, p, Tone::Neutral, "Rollback target");
                    }
                });
            }
        }
    });
}

/// A row for a check, with a dot once it has a result.
fn result_row(
    ui: &mut Ui,
    p: &Palette,
    (title, detail, dot): (&str, &str, Option<Color32>),
    control: impl FnOnce(&mut Ui),
) {
    match dot {
        Some(dot) => status_row(ui, p, (title, detail, dot), control),
        None => setting_row(ui, p, title, detail, control),
    }
}

fn show_confirm_dialog(
    ui: &Ui,
    p: &Palette,
    state: &mut DaemonControlState,
    working_agents: usize,
) {
    let Some(action) = state.pending_confirm.clone() else {
        return;
    };
    let (id, title, confirm_btn): (&'static str, String, TextButton<'static>) = match &action {
        ConfirmAction::Stop => (
            "tp_confirm_stop",
            "Stop the local daemon?".to_owned(),
            TextButton::new(ButtonKind::Danger, "Stop daemon"),
        ),
        ConfirmAction::Reload => (
            "tp_confirm_reload",
            "Hot-reload the daemon worker?".to_owned(),
            TextButton::new(ButtonKind::Primary, "Reload daemon"),
        ),
        ConfirmAction::Restart => (
            "tp_confirm_restart",
            "Restart the local daemon?".to_owned(),
            TextButton::new(ButtonKind::Primary, "Restart daemon"),
        ),
        ConfirmAction::Rollback { target_label, .. } => (
            "tp_confirm_rollback",
            format!("Roll back to {target_label}?"),
            TextButton::new(ButtonKind::Danger, "Roll back"),
        ),
        ConfirmAction::MigrateFix { .. } => (
            "tp_confirm_migrate_fix",
            "Apply safe migration fixes?".to_owned(),
            TextButton::new(ButtonKind::Primary, "Apply fixes"),
        ),
    };

    let answer = confirm_dialog(
        ui.ctx(),
        p,
        id,
        440.0,
        &title,
        |ui| match &action {
            ConfirmAction::Stop => {
                ui.add(
                    egui::Label::new(muted(
                        p,
                        "Stopping the local daemon ends all running agents and terminals hosted on this computer.",
                    ))
                    .wrap(),
                );
                show_working_agents_warning(ui, p, working_agents);
            }
            ConfirmAction::Reload => {
                ui.add(
                    egui::Label::new(muted(
                        p,
                        "Hot-reloads paseo-worker into the active release while keeping the supervisor, running agents, and terminals alive.",
                    ))
                    .wrap(),
                );
                if working_agents > 0 {
                    ui.add_space(8.0);
                    let verb = if working_agents == 1 { "is" } else { "are" };
                    let text = format!(
                        "{} {verb} currently working and will stay running.",
                        plural(working_agents, "agent")
                    );
                    notice(ui, p, Icon::Info, Tone::Neutral, &text);
                }
            }
            ConfirmAction::Restart => {
                ui.add(
                    egui::Label::new(muted(
                        p,
                        "Replaces both supervisor and worker on the active release and applies saved resource limits. Active agents and terminals stay alive across the handover on Linux and macOS.",
                    ))
                    .wrap(),
                );
                if working_agents > 0 {
                    ui.add_space(8.0);
                    let verb = if working_agents == 1 { "is" } else { "are" };
                    let text = format!(
                        "{} {verb} currently working. Updated daemons hand them over cleanly; older daemons may interrupt active turns.",
                        plural(working_agents, "agent")
                    );
                    notice(ui, p, Icon::Info, Tone::Neutral, &text);
                }
            }
            ConfirmAction::Rollback { target_label, .. } => {
                ui.add(
                    egui::Label::new(muted(
                        p,
                        format!(
                            "Switches the installed release to {target_label} via tp rollback. A running daemon keeps its current version until you restart it."
                        ),
                    ))
                    .wrap(),
                );
            }
            ConfirmAction::MigrateFix {
                fixable_count,
                summaries,
            } => {
                ui.add(
                    egui::Label::new(muted(
                        p,
                        format!(
                            "Runs tp migrate --fix --yes for {}. Running daemons are not restarted (--include-daemon is not passed).",
                            plural(*fixable_count, "reversible fix")
                        ),
                    ))
                    .wrap(),
                );
                for summary in summaries {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("• {summary}"))
                            .font(ui_font(Weight::Regular, 12.0))
                            .color(p.foreground),
                    );
                }
            }
        },
        confirm_btn,
    );

    if let Some(confirmed) = answer {
        state.pending_confirm = None;
        if confirmed {
            match action {
                ConfirmAction::Stop => state.spawn_lifecycle(ui.ctx(), BusyLifecycle::Stop),
                ConfirmAction::Reload => state.spawn_lifecycle(ui.ctx(), BusyLifecycle::Reload),
                ConfirmAction::Restart => state.spawn_lifecycle(ui.ctx(), BusyLifecycle::Restart),
                ConfirmAction::Rollback {
                    target_label,
                    target_arg,
                } => state.spawn_rollback(ui.ctx(), target_label, target_arg),
                ConfirmAction::MigrateFix { .. } => state.spawn_migrate_fix(ui.ctx()),
            }
        }
    }
}

fn show_working_agents_warning(ui: &mut Ui, p: &Palette, working_agents: usize) {
    if working_agents == 0 {
        return;
    }
    ui.add_space(8.0);
    let verb = if working_agents == 1 { "is" } else { "are" };
    let text = format!(
        "{} {verb} currently working and will be interrupted.",
        plural(working_agents, "agent")
    );
    notice(ui, p, Icon::TriangleAlert, Tone::Warning, &text);
}

fn is_entered(ui: &Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

fn busy_button<'a>(button: TextButton<'a>, busy: bool) -> TextButton<'a> {
    if !busy {
        button
    } else if motion::is_on() {
        button.busy()
    } else {
        button.icon(Icon::Hourglass)
    }
}

fn loading_row(ui: &mut Ui, p: &Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        paint_loading_mark(ui, p, rect.center());
        ui.label(muted(p, text));
    });
}

fn paint_loading_mark(ui: &Ui, p: &Palette, center: Pos2) {
    if motion::is_on() {
        paint_spinner(ui.painter(), center, 5.5, p.accent_bright, ui.input(|i| i.time));
    } else {
        paint_waiting_ring(ui.painter(), center, 5.5, p.foreground_muted);
    }
}

fn fact_row(ui: &mut Ui, p: &Palette, name: &str, value: &str) {
    let width = ui.available_width();
    let font = ui_font(Weight::Regular, 13.0);
    if width < ui_row(380.0) {
        ui.label(RichText::new(name).font(ui_font(Weight::Regular, 12.0)).color(p.foreground_muted));
        ui.add(egui::Label::new(RichText::new(value).font(font).color(p.foreground)).wrap());
        ui.add_space(4.0);
        return;
    }
    let column = ui_row(160.0);
    let galley = wrapped_galley(ui, value, font.clone(), p.foreground, width - column);
    let line = galley.rows.first().map_or(0.0, |row| row.height());
    let size = Vec2::new(width, ui_row(24.0) + galley.size().y - line);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let center = rect.top() + ui_row(12.0);
    paint_cached_text(ui.painter(), Pos2::new(rect.left(), center), Align2::LEFT_CENTER, name, font, p.foreground_muted);
    let top = row_galley_top(ui.painter(), center, &galley);
    label_at(ui, Pos2::new(rect.left() + column, top), galley);
}

fn command_box(ui: &mut Ui, p: &Palette, text: &str) {
    let width = ui.available_width();
    let galley = wrapped_galley(ui, text, ui_mono(12.0), p.foreground, (width - 52.0).max(80.0));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, (galley.size().y + 16.0).round()), Sense::hover());
    ui.painter().rect(rect, 6, field_fill(p), Stroke::new(1.0, p.border), StrokeKind::Inside);
    ui.painter().galley(rect.min + Vec2::new(12.0, 8.0), galley, p.foreground);
    let button = Rect::from_center_size(Pos2::new(rect.right() - 20.0, rect.center().y), Vec2::splat(24.0));
    ui.scope_builder(UiBuilder::new().max_rect(button), |ui| {
        copy_button(ui, p, "Copy command", text);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;
    use crate::tp::{ConfigSetting, ReleaseEntry};
    use egui::{Event, PointerButton, RawInput};

    fn seeded_state(running: bool) -> DaemonControlState {
        let mut state = DaemonControlState::default();
        state.initialized = true;
        state.status = Some(Ok(StatusReport {
            tp_version: "0.2.0".into(),
            tag: Some("v0.23.0-tp-2".into()),
            path: Some("/opt/turbopaseo/current".into()),
            link: "/home/me/.local/bin/paseo-tp".into(),
            link_target: Some("/opt/turbopaseo/current/paseo-tp".into()),
            tpui: None,
            daemon: Some(DaemonStatus {
                running,
                pid: running.then_some(4242),
                listen: running.then(|| "127.0.0.1:6767".into()),
                status: Some(if running { "healthy" } else { "stopped" }.into()),
                uptime_seconds: running.then_some(13_330),
                rss_bytes: running.then_some(152_043_520),
                threads: running.then_some(12),
                limits: running.then(|| DaemonLimits {
                    group: Some("turbopaseo-4242".into()),
                    memory_bytes: Some(16 * 1024 * 1024 * 1024),
                    memory_used_bytes: Some(256 * 1024 * 1024),
                    cpu_cores: Some(4.0),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        }));
        state.config = Some(Ok(ConfigList {
            items: vec![
                ConfigSetting {
                    name: "memory".into(),
                    value: "80%".into(),
                    default: "80%".into(),
                    description: "total memory for the daemon".into(),
                },
                ConfigSetting {
                    name: "cpu".into(),
                    value: "95%".into(),
                    default: "95%".into(),
                    description: "total CPU cores".into(),
                },
            ],
            path: Some("/tmp/config.json".into()),
        }));
        state.config_drafts.insert("memory".into(), "80%".into());
        state.config_drafts.insert("cpu".into(), "95%".into());
        state.releases = Some(Ok(ReleasesList {
            items: vec![
                ReleaseEntry {
                    directory: "paseo-0.23.0-porffor-linux-x64".into(),
                    tag: Some("v0.23.0-tp-2".into()),
                    active: true,
                    rollback: false,
                },
                ReleaseEntry {
                    directory: "paseo-0.22.4-porffor-linux-x64".into(),
                    tag: Some("v0.22.4-tp-1".into()),
                    active: false,
                    rollback: true,
                },
            ],
        }));
        state
    }

    fn run_frame(
        ctx: &egui::Context,
        width: f32,
        events: Vec<Event>,
        state: &mut DaemonControlState,
        working_agents: usize,
    ) -> egui::FullOutput {
        let p = Palette::for_theme(ThemeKind::PaseoDark);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 900.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    show(ui, &p, state, working_agents);
                });
            });
        });
        out.textures_delta.clear();
        out
    }

    fn button_center(output: &egui::FullOutput, label: &str) -> Option<Pos2> {
        let update = output.platform_output.accesskit_update.as_ref()?;
        update.nodes.iter().find_map(|(_, node)| {
            if node.role() == egui::accesskit::Role::Button && node.label() == Some(label) {
                let bounds = node.bounds()?;
                Some(Pos2::new(
                    ((bounds.x0 + bounds.x1) * 0.5) as f32,
                    ((bounds.y0 + bounds.y1) * 0.5) as f32,
                ))
            } else {
                None
            }
        })
    }

    fn click_at(pos: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn stop_and_restart_require_confirmation_before_running() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = seeded_state(true);

        let out = run_frame(&ctx, 760.0, Vec::new(), &mut state, 2);
        let stop_pos = button_center(&out, "Stop").expect("Stop button present");

        // Clicking Stop opens the confirmation dialog and does NOT start stopping.
        let _ = run_frame(&ctx, 760.0, click_at(stop_pos), &mut state, 2);
        let out = run_frame(&ctx, 760.0, Vec::new(), &mut state, 2);
        assert_eq!(state.pending_confirm, Some(ConfirmAction::Stop));
        assert_eq!(state.busy_lifecycle, None);
        assert!(button_center(&out, "Stop daemon").is_some());

        // Clicking Cancel closes the dialog without invoking `tp stop`.
        let cancel_pos = button_center(&out, "Cancel").expect("Cancel button present");
        let _ = run_frame(&ctx, 760.0, click_at(cancel_pos), &mut state, 2);
        assert_eq!(state.pending_confirm, None);
        assert_eq!(state.busy_lifecycle, None);

        // Let the closed modal layer clear, then click Restart.
        let out = run_frame(&ctx, 760.0, Vec::new(), &mut state, 2);
        let restart_pos = button_center(&out, "Restart").expect("Restart button present");
        let _ = run_frame(&ctx, 760.0, click_at(restart_pos), &mut state, 2);
        let out = run_frame(&ctx, 760.0, Vec::new(), &mut state, 2);
        assert_eq!(state.pending_confirm, Some(ConfirmAction::Restart));
        assert_eq!(state.busy_lifecycle, None);
        assert!(button_center(&out, "Restart daemon").is_some());
    }

    #[test]
    fn config_edit_optimistically_updates_and_reverts_with_typed_text_on_error() {
        let ctx = egui::Context::default();
        let mut state = seeded_state(true);

        // Simulate user typing a bad value and clicking Apply.
        state.config_drafts.insert("memory".into(), "bad-val".into());
        // Apply optimistic change directly as apply_config_set does, then deliver a failed result.
        state.find_setting_mut("memory").unwrap().value = "bad-val".into();
        state.saving_config.insert("memory".into());
        state
            .tx
            .send(JobResult::ConfigUpdate {
                name: "memory".into(),
                previous_value: "80%".into(),
                typed_draft: "bad-val".into(),
                result: Err(Trouble::Failed("tp config failed: bad value \"bad-val\"".into())),
            })
            .unwrap();
        state.poll(&ctx);

        assert!(!state.saving_config.contains("memory"));
        assert_eq!(state.find_setting("memory").unwrap().value, "80%");
        assert_eq!(
            state.config_drafts.get("memory").map(String::as_str),
            Some("bad-val"),
            "typed text must be restored after error"
        );
        assert!(
            state
                .config_errors
                .get("memory")
                .is_some_and(|e| e.contains("bad-val"))
        );
    }

    #[test]
    fn renders_cleanly_at_narrow_and_wide_widths() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = seeded_state(true);
        state.logs_open = true;
        state.logs = Some(Ok(LogsResult {
            path: "/home/me/.paseo/daemon.log".into(),
            text: "2026-12-29 daemon listening on 127.0.0.1:6767\n".into(),
        }));

        for width in [340.0, 520.0, 900.0] {
            let out = run_frame(&ctx, width, Vec::new(), &mut state, 1);
            assert!(button_center(&out, "Stop").is_some(), "width {width}");
            assert!(button_center(&out, "Reload").is_some(), "width {width}");
            assert!(button_center(&out, "Restart").is_some(), "width {width}");
            assert!(button_center(&out, "Run doctor").is_some(), "width {width}");
            assert!(button_center(&out, "Run migration check").is_some(), "width {width}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn confirmed_stop_invokes_fake_tp_off_thread_and_updates_status() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};

        let dir = std::env::temp_dir().join(format!(
            "tpui-daemon-ctrl-ui-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("tp");
        let marker = dir.join("stopped");
        let body = format!(
            r#"#!/bin/sh
case "$1" in
  stop)
    touch "{marker}"
    printf '{{"running":false,"pid":null,"listen":null,"home":"/tmp/h","endpoint":"127.0.0.1:6767","changed":true}}\n'
    ;;
  status)
    printf '{{"tp_version":"0.2.0","tag":"v0.23.0-tp-2","path":"/opt/tp","link":"/bin/paseo-tp","daemon":{{"running":false,"pid":null,"listen":null}}}}\n'
    ;;
  *)
    printf '{{}}\n'
    ;;
esac
"#,
            marker = marker.display()
        );
        fs::write(&script, body).unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut state = seeded_state(true);
        state.set_cli(TpCli::with_program(&script));

        let out = run_frame(&ctx, 760.0, Vec::new(), &mut state, 1);
        let stop_pos = button_center(&out, "Stop").unwrap();
        let _ = run_frame(&ctx, 760.0, click_at(stop_pos), &mut state, 1);
        let out = run_frame(&ctx, 760.0, Vec::new(), &mut state, 1);
        assert!(!marker.exists(), "must not execute before confirmation");

        let confirm_pos = button_center(&out, "Stop daemon").unwrap();
        let _ = run_frame(&ctx, 760.0, click_at(confirm_pos), &mut state, 1);

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            state.poll(&ctx);
            if state.busy_lifecycle.is_none()
                && matches!(&state.status, Some(Ok(st)) if !st.is_running())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        assert!(marker.exists(), "confirmed stop must run tp stop");
        assert!(matches!(&state.status, Some(Ok(st)) if !st.is_running()));
        let _ = fs::remove_dir_all(&dir);
    }
}
