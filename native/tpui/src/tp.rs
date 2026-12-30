//! The `tp` command, and moving this computer from another Paseo to the daemon of TurboPaseo. All of
//! it runs programs, so it belongs on a worker thread.

use crate::{cpu_limit, host, processes};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Command shown when `tp` is not installed locally.
pub const INSTALL_COMMAND: &str =
    "curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh";

/// How long `tp doctor` or `tp update --check` may take.
const CHECK: Duration = Duration::from_secs(30);
/// How long `tp update` or `tp install` may take to download and unpack a release.
const UPDATE: Duration = Duration::from_secs(10 * 60);
/// How long a daemon may take to stop and start again. `tp` gives the old one two minutes to stop.
const CHANGE: Duration = Duration::from_secs(180);
/// How long the daemon of a service may take until it answers.
const READY: Duration = Duration::from_secs(45);
/// Sorts after the other files that change a service, so that it has the last word.
const OVERRIDE: &str = "zz-turbopaseo.conf";

/// What `tp doctor` says about the installation and the daemon of this computer.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Report {
    pub prefix: String,
    pub tag: Option<String>,
    pub home: String,
    pub endpoint: String,
    pub configured_endpoint: String,
    pub daemon: Option<Daemon>,
    pub executable: Option<String>,
    pub listener: String,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Daemon {
    pub pid: Option<u32>,
    pub listen: Option<String>,
}

impl Report {
    pub fn pid(&self) -> Option<u32> {
        self.daemon.as_ref()?.pid
    }

    /// Whether the daemon that runs came with TurboPaseo.
    pub fn runs_turbopaseo(&self) -> bool {
        let releases = Path::new(&self.prefix).join("opt").join("turbopaseo");
        let is_in = |folder: &Path| self.executable.as_ref().is_some_and(|file| Path::new(file).starts_with(folder));
        self.pid().is_some() && (is_in(&releases) || releases.canonicalize().is_ok_and(|folder| is_in(&folder)))
    }

    pub fn has_release(&self) -> bool {
        !self.issues.iter().any(|issue| issue == "Paseo is not installed")
    }

    /// Whether the running TurboPaseo daemon is still on an older release than `current`.
    pub fn daemon_needs_restart(&self) -> bool {
        self.runs_turbopaseo()
            && self.issues.iter().any(|issue| {
                issue.contains("run tp restart to switch releases")
                    || issue.contains("run tp reload")
            })
    }

    fn is_ready(&self) -> bool {
        self.daemon.as_ref().is_some_and(|daemon| daemon.pid.is_some() && daemon.listen.is_some())
    }
}

/// Result of checking GitHub releases against the local `tp` / `paseo-tp` / `tpui` install.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdateCheck {
    pub tag: String,
    pub tpui_tag: Option<String>,
    pub current_tag: Option<String>,
    pub current_tpui_tag: Option<String>,
    pub tp_version: Option<String>,
    pub tp_update_available: bool,
    pub paseo_update_available: bool,
    pub tpui_update_available: bool,
    pub update_available: bool,
}

impl UpdateCheck {
    /// Release tag for `tpui`, falling back to `tag` for older `tp` binaries.
    pub fn effective_tpui_tag(&self) -> &str {
        self.tpui_tag
            .as_deref()
            .filter(|tag| !tag.is_empty())
            .unwrap_or(&self.tag)
    }
}

/// Result of running `tp update --json` or `tp install --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdateOutcome {
    pub tag: String,
    pub tpui_tag: Option<String>,
    pub tp_changed: bool,
    pub paseo_changed: bool,
    pub tpui_changed: bool,
    pub changed: bool,
}

/// Older installers used this prefix to keep the existing Paseo command.
const APART: &str = ".local/turbopaseo";

/// Where `tp` is, or its name if it can only be on the PATH. An installation next to another Paseo
/// has to be told its folder, which comes second.
fn program() -> (PathBuf, Option<PathBuf>) {
    let name = if cfg!(windows) { "tp.exe" } else { "tp" };
    let in_folder = |folder: &Path| Some(folder.join("bin").join(name)).filter(|path| path.is_file());
    if let Some(folder) = std::env::var_os("TP_PREFIX").map(PathBuf::from) {
        return (in_folder(&folder).unwrap_or_else(|| name.into()), None);
    }
    let home = std::env::home_dir().unwrap_or_default();
    if let Some(path) = in_folder(&home.join(".local")) {
        return (path, None);
    }
    let apart = home.join(APART);
    in_folder(&apart).map_or_else(|| (name.into(), None), |path| (path, Some(apart)))
}

/// `tp` with `words` as the user types it.
pub fn typed(report: &Report, words: &str) -> String {
    typed_in(Path::new(&report.prefix), &std::env::home_dir().unwrap_or_default(), words)
}

fn typed_in(folder: &Path, home: &Path, words: &str) -> String {
    if cfg!(windows) || folder == home.join(".local") {
        return format!("tp {words}");
    }
    // An installation elsewhere is seldom on the PATH, and has to be told its folder.
    let folder = match folder.strip_prefix(home) {
        Ok(rest) => format!("$HOME/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    };
    format!("TP_PREFIX=\"{folder}\" \"{folder}/bin/tp\" {words}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// `tp` is not installed.
    Missing,
    Failed(String),
}

impl Trouble {
    pub fn display_message(&self) -> &str {
        match self {
            Self::Missing => "tp is not installed on this computer.",
            Self::Failed(message) => message,
        }
    }
}

/// Active resource limits enforced on a running local daemon (`tp status --json`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct DaemonLimits {
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub memory_bytes: Option<u64>,
    #[serde(default)]
    pub memory_used_bytes: Option<u64>,
    #[serde(default)]
    pub swap_bytes: Option<u64>,
    #[serde(default)]
    pub cpu_cores: Option<f64>,
    #[serde(default)]
    pub tasks: Option<u64>,
    #[serde(default)]
    pub process_memory_bytes: Option<u64>,
    #[serde(default)]
    pub workspaces_active: Option<u64>,
    #[serde(default)]
    pub workspaces_memory_bytes: Option<u64>,
}

impl DaemonLimits {
    /// Name and value of each limit that is enforced.
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let mut facts = Vec::new();
        if let Some(most) = self.memory_bytes {
            let used = format_size_bytes(self.memory_used_bytes.unwrap_or(0));
            facts.push(("Memory", format!("{used} of {}", format_size_bytes(most))));
        }
        if let Some(most) = self.process_memory_bytes {
            facts.push(("Memory per process", format!("At most {}", format_size_bytes(most))));
        }
        if let Some(swap) = self.swap_bytes {
            facts.push(("Swap", if swap == 0 { "None".to_owned() } else { format!("At most {}", format_size_bytes(swap)) }));
        }
        if let Some(cores) = self.cpu_cores {
            facts.push(("CPU", format!("At most {}", format_cores(cores))));
        }
        if let Some(tasks) = self.tasks {
            facts.push(("Tasks", format!("At most {tasks}")));
        }
        if let Some(active) = self.workspaces_active.filter(|&n| n > 0) {
            let memory = self.workspaces_memory_bytes.map(|used| format!(", {}", format_size_bytes(used)));
            facts.push(("Workspaces", format!("{active} active{}", memory.unwrap_or_default())));
        }
        facts
    }
}

/// Format bytes as a compact binary unit (`0`, `145 MB`, `16.0 GB`).
pub fn format_size_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bytes == 0 {
        return "0".to_owned();
    }
    let val = bytes as f64;
    if val >= GIB {
        format!("{:.1} GB", val / GIB)
    } else {
        format!("{} MB", (val / MIB).round() as u64)
    }
}

fn format_cores(cores: f64) -> String {
    let unit = if (cores - 1.0).abs() < 1e-6 { "core" } else { "cores" };
    if (cores - cores.round()).abs() < 1e-6 {
        format!("{} {unit}", cores.round() as u64)
    } else {
        format!("{cores:.1} {unit}")
    }
}

/// Format uptime in seconds into a compact human string (`45s`, `12m 5s`, `3h 42m 10s`, `2d 4h 15m`).
pub fn format_uptime_seconds(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let secs = seconds % 60;
    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h {minutes}m {secs}s")
    } else if minutes > 0 {
        format!("{minutes}m {secs}s")
    } else {
        format!("{secs}s")
    }
}

/// Daemon status object returned inside `tp status --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct DaemonStatus {
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub listen: Option<String>,
    #[serde(default)]
    pub limits: Option<DaemonLimits>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub executable: Option<String>,
    #[serde(default)]
    pub worker_pid: Option<u32>,
    #[serde(default, alias = "uptimeSeconds")]
    pub uptime_seconds: Option<u64>,
    #[serde(default, alias = "startedAt")]
    pub started_at: Option<String>,
    #[serde(default, alias = "rssBytes")]
    pub rss_bytes: Option<u64>,
    #[serde(default)]
    pub swap_bytes: Option<u64>,
    #[serde(default)]
    pub cpu_seconds: Option<f64>,
    #[serde(default)]
    pub threads: Option<u64>,
    #[serde(default)]
    pub open_fds: Option<u64>,
    #[serde(default)]
    pub health_latency_ms: Option<u64>,
    #[serde(default)]
    pub health_error: Option<String>,
}

/// Output of `tp status --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct StatusReport {
    #[serde(default)]
    pub tp_version: String,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub link_target: Option<String>,
    #[serde(default)]
    pub tpui: Option<String>,
    #[serde(default)]
    pub daemon: Option<DaemonStatus>,
}

impl StatusReport {
    pub fn is_installed(&self) -> bool {
        self.tag.is_some() || self.path.is_some()
    }

    pub fn is_running(&self) -> bool {
        self.daemon.as_ref().is_some_and(|d| d.running || d.pid.is_some())
    }

    pub fn pid(&self) -> Option<u32> {
        self.daemon.as_ref()?.pid
    }

    pub fn listen(&self) -> Option<&str> {
        self.daemon.as_ref()?.listen.as_deref()
    }
}

/// Output of `tp start --json`, `tp stop --json`, and `tp restart --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct LifecycleResult {
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub listen: Option<String>,
    #[serde(default)]
    pub limits: Option<DaemonLimits>,
    #[serde(default)]
    pub home: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub changed: bool,
}

/// Output of `tp logs --lines N --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct LogsResult {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub text: String,
}

/// One setting row from `tp config list --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ConfigSetting {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub description: String,
}

impl ConfigSetting {
    pub fn is_default(&self) -> bool {
        self.value == self.default
    }

    pub fn is_primary_limit(&self) -> bool {
        matches!(self.name.as_str(), "memory" | "cpu" | "swap" | "tasks" | "sandbox")
    }

    pub fn is_mount(&self) -> bool {
        self.name.ends_with("-mount")
    }

    pub fn apply_note(&self) -> &'static str {
        if self.is_mount() {
            "Mount changes take effect after stopping and starting the daemon."
        } else if self.is_primary_limit() || self.name == "worktrees-root" {
            "Changes apply on the next daemon start or restart."
        } else {
            "Saved to daemon configuration."
        }
    }
}

/// Output of `tp config list --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ConfigList {
    #[serde(default)]
    pub items: Vec<ConfigSetting>,
    #[serde(default)]
    pub path: Option<String>,
}

/// Output of `tp config set` / `tp config unset`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ConfigChange {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub changed: bool,
}

/// One retained release from `tp releases --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ReleaseEntry {
    #[serde(default)]
    pub directory: String,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub rollback: bool,
}

impl ReleaseEntry {
    pub fn display_label(&self) -> &str {
        self.tag.as_deref().filter(|t| !t.is_empty()).unwrap_or(&self.directory)
    }
}

/// Output of `tp releases --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ReleasesList {
    #[serde(default)]
    pub items: Vec<ReleaseEntry>,
}

impl ReleasesList {
    pub fn rollback_target(&self) -> Option<&ReleaseEntry> {
        self.items.iter().find(|item| item.rollback)
    }
}

/// Output of `tp rollback --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct RollbackResult {
    #[serde(default)]
    pub directory: String,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub rollback: bool,
    #[serde(default)]
    pub changed: bool,
}

/// Summary counts from `tp migrate --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct MigrateCounts {
    #[serde(default)]
    pub blockers: usize,
    #[serde(default)]
    pub warnings: usize,
    #[serde(default)]
    pub info: usize,
    #[serde(default)]
    pub fixable: usize,
}

/// One audit finding from `tp migrate --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct MigrateFinding {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub fixable: bool,
    #[serde(default)]
    pub action_id: Option<String>,
    #[serde(default)]
    pub manual_command: Option<String>,
}

/// Planned migration action from `tp migrate --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct MigrateAction {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub finding_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub backup_path: Option<String>,
    #[serde(default)]
    pub interrupts_daemon: bool,
    #[serde(default)]
    pub reversible: bool,
}

/// Applied or skipped action outcome from `tp migrate --fix --yes --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct MigrateOutcome {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub backup_path: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
}

/// Output of `tp migrate --dry-run --json` and `tp migrate --fix --yes --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct MigrateReport {
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub home: String,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub fix_requested: bool,
    #[serde(default)]
    pub include_daemon: bool,
    #[serde(default)]
    pub install_service: bool,
    #[serde(default)]
    pub changed: bool,
    #[serde(default)]
    pub counts: MigrateCounts,
    #[serde(default)]
    pub findings: Vec<MigrateFinding>,
    #[serde(default)]
    pub actions: Vec<MigrateAction>,
    #[serde(default)]
    pub applied: Vec<MigrateOutcome>,
    #[serde(default)]
    pub skipped: Vec<MigrateOutcome>,
    #[serde(default)]
    pub manual_steps: Vec<String>,
}

impl MigrateReport {
    /// Non-daemon reversible actions that `tp migrate --fix --yes` can apply safely.
    pub fn safe_fix_actions(&self) -> Vec<&MigrateAction> {
        self.actions.iter().filter(|action| !action.interrupts_daemon).collect()
    }
}

/// Runner for `tp` CLI subcommands. Defaults to auto-detected `tp` (`TP_PREFIX`, `~/.local`,
/// `~/.local/turbopaseo`, or `PATH`); tests inject a fake executable via [`TpCli::with_program`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TpCli {
    pub program: Option<PathBuf>,
    pub prefix: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

impl TpCli {
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self { program: Some(program.into()), prefix: None, home: None }
    }

    #[allow(dead_code)]
    pub fn with_prefix(mut self, prefix: impl Into<PathBuf>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    pub fn with_home(mut self, home: impl Into<PathBuf>) -> Self {
        self.home = Some(home.into());
        self
    }

    /// Runs `tp doctor --json`.
    pub fn doctor(&self) -> Result<(Report, String), Trouble> {
        let mut args = vec!["doctor".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHECK, false)?;
        let report = parse_json(&text, "tp doctor")?;
        Ok((report, text))
    }

    /// Runs `tp status --json`.
    pub fn status(&self) -> Result<StatusReport, Trouble> {
        let mut args = vec!["status".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHECK, false)?;
        parse_json(&text, "tp status")
    }

    /// Runs `tp start --json`.
    pub fn start(&self) -> Result<LifecycleResult, Trouble> {
        let mut args = vec!["start".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHANGE, true)?;
        parse_json(&text, "tp start")
    }

    /// Runs `tp stop --json`. Callers MUST confirm with the user before invoking.
    pub fn stop(&self) -> Result<LifecycleResult, Trouble> {
        let mut args = vec!["stop".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHANGE, false)?;
        parse_json(&text, "tp stop")
    }

    /// Runs `tp reload --json` to hot-reload the daemon worker without interrupting active agents
    /// or terminals. Falls back to `tp restart --json` when an older `tp` binary predates `reload`.
    pub fn reload(&self) -> Result<LifecycleResult, Trouble> {
        let mut args = vec!["reload".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        match self.run_raw(&args, CHANGE, true) {
            Ok(text) => parse_json(&text, "tp reload"),
            Err(Trouble::Failed(ref msg))
                if msg.contains("unknown command") || msg.contains("no command") =>
            {
                self.restart()
            }
            Err(err) => Err(err),
        }
    }

    /// Runs `tp restart --json`. Callers MUST confirm with the user before invoking.
    pub fn restart(&self) -> Result<LifecycleResult, Trouble> {
        let mut args = vec!["restart".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHANGE, true)?;
        parse_json(&text, "tp restart")
    }

    /// Runs `tp logs --lines N --json`.
    pub fn logs(&self, lines: usize) -> Result<LogsResult, Trouble> {
        let mut args = vec![
            "logs".to_owned(),
            "--lines".to_owned(),
            lines.to_string(),
            "--json".to_owned(),
        ];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHECK, false)?;
        parse_json(&text, "tp logs")
    }

    /// Runs `tp config list --json`.
    pub fn config_list(&self) -> Result<ConfigList, Trouble> {
        let mut args = vec!["config".to_owned(), "list".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHECK, false)?;
        parse_json(&text, "tp config list")
    }

    /// Runs `tp config set <name> <value> --json`.
    pub fn config_set(&self, name: &str, value: &str) -> Result<ConfigChange, Trouble> {
        let mut args = vec![
            "config".to_owned(),
            "set".to_owned(),
            name.to_owned(),
            value.to_owned(),
            "--json".to_owned(),
        ];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHECK, false)?;
        parse_json(&text, "tp config set")
    }

    /// Runs `tp config unset <name> --json`.
    pub fn config_unset(&self, name: &str) -> Result<ConfigChange, Trouble> {
        let mut args = vec![
            "config".to_owned(),
            "unset".to_owned(),
            name.to_owned(),
            "--json".to_owned(),
        ];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHECK, false)?;
        parse_json(&text, "tp config unset")
    }

    /// Runs `tp releases --json`.
    pub fn releases(&self) -> Result<ReleasesList, Trouble> {
        let args = ["releases".to_owned(), "--json".to_owned()];
        let text = self.run_raw(&args, CHECK, false)?;
        parse_json(&text, "tp releases")
    }

    /// Runs `tp rollback [tag] --json`. Callers MUST confirm with the user before invoking.
    pub fn rollback(&self, tag: Option<&str>) -> Result<RollbackResult, Trouble> {
        let mut args = vec!["rollback".to_owned()];
        if let Some(tag) = tag.filter(|t| !t.trim().is_empty()) {
            args.push(tag.to_owned());
        }
        args.push("--json".to_owned());
        let text = self.run_raw(&args, CHANGE, false)?;
        parse_json(&text, "tp rollback")
    }

    /// Runs `tp migrate --dry-run --json`.
    pub fn migrate_check(&self) -> Result<MigrateReport, Trouble> {
        let mut args = vec!["migrate".to_owned(), "--dry-run".to_owned(), "--json".to_owned()];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHECK, false)?;
        parse_json(&text, "tp migrate")
    }

    /// Runs `tp migrate --fix --yes --json` (never passes `--include-daemon`).
    /// Callers MUST confirm with the user before invoking.
    pub fn migrate_fix(&self) -> Result<MigrateReport, Trouble> {
        let mut args = vec![
            "migrate".to_owned(),
            "--fix".to_owned(),
            "--yes".to_owned(),
            "--json".to_owned(),
        ];
        self.push_home_arg(&mut args);
        let text = self.run_raw(&args, CHANGE, false)?;
        parse_json(&text, "tp migrate --fix")
    }

    fn push_home_arg(&self, args: &mut Vec<String>) {
        if let Some(home) = &self.home {
            args.push("--home".to_owned());
            args.push(home.to_string_lossy().into_owned());
        }
    }

    fn run_raw(&self, args: &[String], timeout: Duration, prefer_shell: bool) -> Result<String, Trouble> {
        let (bin, prefix) = match &self.program {
            Some(bin) => (bin.clone(), self.prefix.clone()),
            None => {
                // Under tests, never touch the host's real `tp` or live daemon.
                if cfg!(test) {
                    return Err(Trouble::Missing);
                }
                let (detected_bin, detected_prefix) = program();
                (detected_bin, self.prefix.clone().or(detected_prefix))
            }
        };
        let label = args.first().map_or("tp", String::as_str);
        let mut command = if self.program.is_some() {
            let mut cmd = Command::new(&bin);
            if let Some(dir) = &prefix {
                cmd.env("TP_PREFIX", dir);
            }
            cmd.args(args);
            cmd
        } else if prefer_shell && bin.is_file() {
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            in_shell_optional_env(bin.as_os_str(), prefix.as_deref(), &arg_refs)
        } else {
            let folder = prefix.map(|folder| folder.to_string_lossy().into_owned());
            let envs = folder.as_deref().map(|folder| [("TP_PREFIX", folder)]);
            let mut cmd = host::command(&bin, envs.as_ref().map_or(&[], |envs| &envs[..]));
            cmd.args(args);
            cmd
        };
        cpu_limit::run_within(&mut command, timeout).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Trouble::Missing,
            _ => {
                let raw = crate::display::error_text(&error);
                let detail = error_detail(&raw);
                Trouble::Failed(format!("tp {label} failed: {detail}"))
            }
        })
    }
}

fn parse_json<T: DeserializeOwned>(text: &str, label: &str) -> Result<T, Trouble> {
    let trimmed = text.trim();
    if let Ok(parsed) = serde_json::from_str::<T>(trimmed) {
        return Ok(parsed);
    }
    if let Some(last) = trimmed.lines().rev().find(|line| !line.trim().is_empty())
        && let Ok(parsed) = serde_json::from_str::<T>(last.trim())
    {
        return Ok(parsed);
    }
    let error = serde_json::from_str::<T>(trimmed).err().unwrap();
    Err(Trouble::Failed(format!("Could not read the {label} reply. {error}")))
}

/// Extracts `error.message` and optional `error.hint` from `tp`'s JSON error output.
fn error_detail(text: &str) -> String {
    let text = text.rsplit_once(STARTED).map_or(text, |(_, text)| text.trim());
    if text.is_empty() {
        return "tp ended without a message".to_owned();
    }
    let reply: Option<serde_json::Value> = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| serde_json::from_str(line.trim()).ok());
    if let Some(err) = reply.as_ref().and_then(|v| v.get("error"))
        && let Some(message) = err.get("message").and_then(|m| m.as_str())
    {
        return match err.get("hint").and_then(|h| h.as_str()).filter(|h| !h.is_empty()) {
            Some(hint) => format!("{message} ({hint})"),
            None => message.to_owned(),
        };
    }
    text.to_owned()
}

/// Runs `tp doctor`. Returns its report, and the text of it.
pub fn doctor() -> Result<(Report, String), Trouble> {
    TpCli::default().doctor()
}

/// Runs `tp status --json`.
#[allow(dead_code)]
pub fn status() -> Result<StatusReport, Trouble> {
    TpCli::default().status()
}

/// Runs `tp start --json`.
#[allow(dead_code)]
pub fn start() -> Result<LifecycleResult, Trouble> {
    TpCli::default().start()
}

/// Runs `tp stop --json`. Callers MUST confirm with the user before invoking.
#[allow(dead_code)]
pub fn stop() -> Result<LifecycleResult, Trouble> {
    TpCli::default().stop()
}

/// Runs `tp reload --json`. Callers MUST confirm with the user before invoking.
#[allow(dead_code)]
pub fn reload() -> Result<LifecycleResult, Trouble> {
    TpCli::default().reload()
}

/// Runs `tp restart --json`. Callers MUST confirm with the user before invoking.
#[allow(dead_code)]
pub fn restart() -> Result<LifecycleResult, Trouble> {
    TpCli::default().restart()
}

/// Runs `tp logs --lines N --json`.
#[allow(dead_code)]
pub fn logs(lines: usize) -> Result<LogsResult, Trouble> {
    TpCli::default().logs(lines)
}

/// Runs `tp config list --json`.
#[allow(dead_code)]
pub fn config_list() -> Result<ConfigList, Trouble> {
    TpCli::default().config_list()
}

/// Runs `tp config set <name> <value> --json`.
#[allow(dead_code)]
pub fn config_set(name: &str, value: &str) -> Result<ConfigChange, Trouble> {
    TpCli::default().config_set(name, value)
}

/// Runs `tp config unset <name> --json`.
#[allow(dead_code)]
pub fn config_unset(name: &str) -> Result<ConfigChange, Trouble> {
    TpCli::default().config_unset(name)
}

/// Runs `tp releases --json`.
#[allow(dead_code)]
pub fn releases() -> Result<ReleasesList, Trouble> {
    TpCli::default().releases()
}

/// Runs `tp rollback [tag] --json`. Callers MUST confirm with the user before invoking.
#[allow(dead_code)]
pub fn rollback(tag: Option<&str>) -> Result<RollbackResult, Trouble> {
    TpCli::default().rollback(tag)
}

/// Runs `tp migrate --dry-run --json`.
#[allow(dead_code)]
pub fn migrate_check() -> Result<MigrateReport, Trouble> {
    TpCli::default().migrate_check()
}

/// Runs `tp migrate --fix --yes --json` (never passes `--include-daemon`).
/// Callers MUST confirm with the user before invoking.
#[allow(dead_code)]
pub fn migrate_fix() -> Result<MigrateReport, Trouble> {
    TpCli::default().migrate_fix()
}

/// The daemon of this computer and how it was started.
#[derive(Clone, Debug, Default)]
pub struct Local {
    pub report: Report,
    /// The systemd service of this user that runs the daemon.
    pub service: Option<String>,
    /// Whether the service runs TurboPaseo because [`switch`] told it to.
    pub is_switched: bool,
}

pub fn look() -> Result<Local, Trouble> {
    let (report, _) = doctor()?;
    let service = report.pid().and_then(|pid| service_of(Path::new("/proc"), pid));
    let is_switched = service.as_deref().and_then(override_file).is_some_and(|file| file.exists());
    Ok(Local { report, service, is_switched })
}

fn service_of(proc: &Path, pid: u32) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let (path, _) = cpu_limit::read(proc, pid)?;
    // The service can run a supervisor, of which the daemon is a child.
    let group = cpu_limit::find_group(&path, |main| main == pid || processes::is_daemon(proc, main));
    service_from(&path, group)
}

fn service_from(path: &str, group: std::io::Result<Option<cpu_limit::Group>>) -> Option<String> {
    match group {
        Ok(group) => group?.service().map(str::to_owned),
        // systemd does not answer. The change then fails there, while a daemon that is taken for one
        // without a service would be stopped, and its service with it.
        Err(_) => cpu_limit::service_in(path).map(str::to_owned),
    }
}

/// The file with which `unit` runs TurboPaseo.
fn override_file(unit: &str) -> Option<PathBuf> {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let config = set.or_else(|| Some(std::env::home_dir()?.join(".config")))?;
    Some(config.join("systemd").join("user").join(format!("{unit}.d")).join(OVERRIDE))
}

/// Builds a `tp` command targeting the prefix of a known `Report`.
fn command_in_prefix(prefix: &str) -> Command {
    let name = if cfg!(windows) { "tp.exe" } else { "tp" };
    let candidate = Path::new(prefix).join("bin").join(name);
    let program = if candidate.is_file() { candidate } else { PathBuf::from(name) };
    host::command(program, &[("TP_PREFIX", prefix)])
}

/// Checks whether newer releases of `tp`, `paseo-tp`, or `tpui` are available.
/// Falls back to comparing `local.report.tag` against GitHub's latest release tag if the installed
/// `tp` predates `tp update --check`.
pub fn check_updates(local: &Local) -> Result<UpdateCheck, String> {
    let mut command = command_in_prefix(&local.report.prefix);
    command.args(["update", "--check", "--json"]);
    match cpu_limit::run_within(&mut command, CHECK) {
        Ok(text) => parse_update_check(&text),
        Err(error) => {
            let text = crate::display::error_text(&error);
            if text.contains("unknown option --check") || text.contains("takes no --check") {
                let latest = crate::releases::latest_tag(&crate::releases::github_base())?;
                Ok(fallback_update_check(local, &latest))
            } else {
                Err(message_of(&text))
            }
        }
    }
}

fn parse_update_check(text: &str) -> Result<UpdateCheck, String> {
    let line = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(text);
    serde_json::from_str(line)
        .map_err(|error| format!("Could not read tp update --check output: {error}"))
}

fn fallback_update_check(local: &Local, latest: &str) -> UpdateCheck {
    let current = local.report.tag.clone();
    let paseo_update = !local.report.has_release()
        || current.as_deref().is_none_or(|tag| crate::releases::is_newer(latest, tag));
    UpdateCheck {
        tag: latest.to_owned(),
        tpui_tag: None,
        current_tag: current,
        current_tpui_tag: None,
        tp_version: None,
        tp_update_available: paseo_update,
        paseo_update_available: paseo_update,
        tpui_update_available: paseo_update,
        update_available: paseo_update,
    }
}

/// Runs `tp update --json` (or `tp install --json` when `paseo-tp` is not installed yet),
/// forwarding non-empty progress lines from stderr to `on_progress`.
pub fn run_update(
    prefix: &str,
    install_missing: bool,
    only: Option<&str>,
    mut on_progress: impl FnMut(&str),
) -> Result<UpdateOutcome, String> {
    let run_once = |args: &[&str], on_progress: &mut dyn FnMut(&str)| -> Result<String, String> {
        let mut command = command_in_prefix(prefix);
        command.args(args);
        run_streaming(&mut command, UPDATE, on_progress)
    };
    let stdout = if install_missing && only.is_none() {
        run_once(&["install", "--json"], &mut on_progress)?
    } else if let Some(target) = only {
        match run_once(&["update", "--only", target, "--json"], &mut on_progress) {
            Ok(out) => out,
            Err(err) if err.contains("unknown option --only") || err.contains("takes no --only") => {
                // Older `tp` binaries do not know `--only`; run a full update instead.
                run_once(&["update", "--json"], &mut on_progress)?
            }
            Err(err) => return Err(err),
        }
    } else {
        run_once(&["update", "--json"], &mut on_progress)?
    };
    parse_update_outcome(&stdout, install_missing)
}

fn parse_update_outcome(text: &str, from_install: bool) -> Result<UpdateOutcome, String> {
    let line = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(text);
    let mut outcome: UpdateOutcome = serde_json::from_str(line)
        .map_err(|error| format!("Could not read tp update output: {error}"))?;
    if from_install && outcome.changed && !outcome.paseo_changed {
        outcome.paseo_changed = true;
    }
    Ok(outcome)
}

/// Runs `command` with a deadline, streaming stderr lines to `on_progress` and returning stdout.
fn run_streaming(
    command: &mut Command,
    timeout: Duration,
    on_progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start tp: {error}"))?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let (err_tx, err_rx) = crossbeam_channel::unbounded::<String>();
    let stderr_thread = std::thread::spawn(move || {
        let mut all = String::new();
        if let Some(pipe) = stderr_pipe {
            let reader = BufReader::new(pipe);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    if !all.is_empty() {
                        all.push('\n');
                    }
                    all.push_str(trimmed);
                    // Skip structured JSON error payloads from progress display.
                    if !trimmed.starts_with('{') {
                        let _ = err_tx.send(trimmed.to_owned());
                    }
                }
            }
        }
        all
    });
    let stdout_thread = std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_string(&mut out);
        }
        out
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        while let Ok(line) = err_rx.try_recv() {
            on_progress(&line);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err("tp update timed out".to_owned());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
            Err(error) => {
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("Could not wait for tp: {error}"));
            }
        }
    };
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    while let Ok(line) = err_rx.try_recv() {
        on_progress(&line);
    }
    if status.success() {
        Ok(stdout)
    } else {
        Err(message_of(if stderr.trim().is_empty() { &stdout } else { &stderr }))
    }
}

/// Hot-reloads the local TurboPaseo daemon worker into the active release without interrupting
/// running agents or terminals. Falls back to [`restart_daemon`] when the installed `tp` predates
/// `tp reload`. Call ONLY after explicit user confirmation.
pub fn reload_daemon(local: &Local) -> Result<(), String> {
    let folder = format!("TP_PREFIX={}", local.report.prefix);
    let tp = Path::new(&local.report.prefix)
        .join("bin")
        .join(if cfg!(windows) { "tp.exe" } else { "tp" });
    let words = ["reload", "--home", local.report.home.as_str(), "--json"];
    let mut command = in_shell(tp.as_os_str(), &folder, &words);
    match cpu_limit::run_within(&mut command, CHANGE) {
        Ok(_) => wait_until_ready(Report::runs_turbopaseo),
        Err(error) => {
            let text = crate::display::error_text(&error);
            if text.contains("unknown command") || text.contains("no command") {
                return restart_daemon(local);
            }
            Err(message_of(&text))
        }
    }
}

/// Restarts the local TurboPaseo daemon to apply an installed update.
/// Call ONLY after explicit user confirmation.
pub fn restart_daemon(local: &Local) -> Result<(), String> {
    if let Some(unit) = &local.service {
        restart_service(unit)?;
        return wait_until_ready(Report::runs_turbopaseo);
    }
    let folder = format!("TP_PREFIX={}", local.report.prefix);
    let tp = Path::new(&local.report.prefix)
        .join("bin")
        .join(if cfg!(windows) { "tp.exe" } else { "tp" });
    let words = ["restart", "--home", local.report.home.as_str(), "--json"];
    let mut command = in_shell(tp.as_os_str(), &folder, &words);
    cpu_limit::run_within(&mut command, CHANGE)
        .map_err(|error| message_of(&crate::display::error_text(&error)))?;
    wait_until_ready(Report::runs_turbopaseo)
}

/// Has the daemon of TurboPaseo take over from the one that runs, or start if none does. Returns once
/// it answers. A service goes back to the daemon it had if that fails.
pub fn switch(local: &Local) -> Result<(), String> {
    let Some(unit) = &local.service else {
        let words: &[&str] = if local.report.pid().is_some() { &["restart", "--force", "--json"] } else { &["start", "--json"] };
        // The folder is that of the report, whatever the user's shell sets.
        let folder = format!("TP_PREFIX={}", local.report.prefix);
        let tp = Path::new(&local.report.prefix).join("bin").join(if cfg!(windows) { "tp.exe" } else { "tp" });
        let mut command = in_shell(tp.as_os_str(), &folder, words);
        cpu_limit::run_within(&mut command, CHANGE).map_err(|error| message_of(&crate::display::error_text(&error)))?;
        return wait_until_ready(Report::runs_turbopaseo);
    };
    let file = override_file(unit).ok_or("There is no folder for the settings of the service")?;
    let paseo = service_cli(Path::new(&local.report.prefix))?;
    let text = service_override(&shell(), &paseo.to_string_lossy(), &local.report.home);
    let folder = file.parent().ok_or("There is no folder for the settings of the service")?;
    let previous = std::fs::read(&file).ok();
    write_override_atomic(folder, &file, text.as_bytes())
        .map_err(|error| format!("Could not change {unit}: {error}"))?;
    let changed = restart_service(unit).and_then(|()| wait_until_ready(Report::runs_turbopaseo));
    changed.map_err(|error| match restore_override(unit, previous.as_deref()) {
        Ok(()) => format!("{error}. The service runs its earlier daemon again"),
        Err(back) => format!("{error}. Going back failed too: {back}"),
    })
}

fn write_override_atomic(folder: &Path, file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let temporary = crate::session::write_beside(file, bytes, 0o644)?;
    std::fs::rename(&temporary, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    #[cfg(unix)]
    if let Ok(dir) = std::fs::File::open(folder) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn restore_override(unit: &str, previous: Option<&[u8]>) -> Result<(), String> {
    let file = override_file(unit).ok_or("There is no folder for the settings of the service")?;
    match previous {
        Some(bytes) => {
            let folder = file.parent().ok_or("There is no folder for the settings of the service")?;
            write_override_atomic(folder, &file, bytes)
                .map_err(|error| format!("Could not restore {unit}: {error}"))?;
        }
        None => match std::fs::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("Could not change {unit}: {error}"));
            }
            _ => {}
        },
    }
    restart_service(unit)?;
    wait_until_ready(|_| true)
}

/// Has the service `unit` run the daemon that it had before [`switch`]. Returns once it answers.
pub fn go_back(unit: &str) -> Result<(), String> {
    restore_override(unit, None)
}

fn restart_service(unit: &str) -> Result<(), String> {
    for words in [&["daemon-reload"][..], &["restart", "--", unit]] {
        let mut command = host::command("systemctl", &[]);
        command.arg("--user").args(words);
        cpu_limit::run_within(&mut command, CHANGE)
            .map_err(|error| format!("systemctl failed: {}", crate::display::error_text(&error)))?;
    }
    Ok(())
}

fn wait_until_ready(is_wanted: impl Fn(&Report) -> bool) -> Result<(), String> {
    let until = Instant::now() + READY;
    loop {
        match doctor() {
            Ok((report, _)) if report.is_ready() && is_wanted(&report) => return Ok(()),
            Err(Trouble::Failed(error)) if Instant::now() >= until => return Err(error),
            _ if Instant::now() >= until => return Err("The daemon did not answer in time".to_owned()),
            _ => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// What `tp` says went wrong. It writes notes, and the error as JSON on the last line.
fn message_of(text: &str) -> String {
    let text = text.rsplit_once(STARTED).map_or(text, |(_, text)| text.trim());
    if text.is_empty() {
        return "tp ended without a message".to_owned();
    }
    let reply: Option<serde_json::Value> = text.lines().last().and_then(|line| serde_json::from_str(line).ok());
    let message = reply.as_ref().and_then(|reply| reply["error"]["message"].as_str());
    message.unwrap_or(text).to_owned()
}

/// The user's shell, if it takes commands like `sh` does.
fn shell() -> String {
    let set = std::env::var("SHELL").unwrap_or_default();
    let name = Path::new(&set).file_name().and_then(OsStr::to_str);
    let is_known = matches!(name, Some("bash" | "zsh" | "ksh" | "dash" | "sh"));
    if is_known { set } else { "/bin/sh".to_owned() }
}

/// Runs the program after it with its arguments in place of the shell.
const EXEC: &str = r#"exec "$0" "$@""#;

/// Goes before the error output of the program. Shells and their startup files write there too.
const STARTED: &str = "shell ready";

/// `program` with the variables of a terminal, and `set` like `NAME=value`. The daemon hands its PATH
/// to the agents, and a window that the desktop started can lack folders of it.
fn in_shell(program: &OsStr, set: &str, words: &[&str]) -> Command {
    if cfg!(windows) {
        let mut command = Command::new(program);
        command.args(words).envs(set.split_once('='));
        return command;
    }
    let mut command = host::command(shell(), &[]);
    let script = format!("echo {STARTED} >&2; {EXEC}");
    command.args(["-ilc", &script, "env", set]).arg(program).args(words);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // An interactive shell takes the terminal that tpui was started from, and waits for it if tpui
        // runs in the background. A new session has none.
        // SAFETY: setsid is async-signal-safe and only changes the new process.
        unsafe { command.pre_exec(|| { libc::setsid(); Ok(()) }) };
    }
    command
}

/// Like [`in_shell`], with an optional `TP_PREFIX` override.
fn in_shell_optional_env(program: &OsStr, prefix: Option<&Path>, words: &[&str]) -> Command {
    if let Some(dir) = prefix {
        let set = format!("TP_PREFIX={}", dir.to_string_lossy());
        return in_shell(program, &set, words);
    }
    if cfg!(windows) {
        let mut command = Command::new(program);
        command.args(words);
        return command;
    }
    let mut command = host::command(shell(), &[]);
    let script = format!("echo {STARTED} >&2; {EXEC}");
    command.args(["-ilc", &script]).arg(program).args(words);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe and only changes the new process.
        unsafe { command.pre_exec(|| { libc::setsid(); Ok(()) }) };
    }
    command
}

/// Only switch a service to a launcher managed by tp. A rollback can pair the new name with the old binary.
fn service_cli(prefix: &Path) -> Result<PathBuf, String> {
    let current = prefix.join("opt/turbopaseo/current");
    for name in ["paseo-tp", "paseo"] {
        let link = prefix.join("bin").join(name);
        let Ok(target) = link.read_link() else { continue };
        if (target == current.join(name) || target == current.join("paseo")) && target.is_file() {
            return Ok(link);
        }
    }
    Err("No native CLI launcher found. Run tp install before switching the service.".to_owned())
}

/// Run the selected native launcher from the user's systemd service.
fn service_override(shell: &str, paseo: &str, home: &str) -> String {
    // systemd reads quotes, backslashes, variables and `%` itself.
    let quote = |word: &str| {
        let word = word.replace('\\', r"\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$");
        format!("\"{word}\"")
    };
    let words = [shell, "-ilc", EXEC, paseo, "daemon", "run", "--home", home].map(quote);
    let reload_words = [paseo, "daemon", "restart", "--home", home].map(quote);
    format!(
        "# Written by the setup wizard of tpui. Without this file the service runs its earlier daemon.\n\
         [Service]\nType=exec\nKillMode=process\nExecStop=\nExecStart=\nExecStart={}\nExecReload=\nExecReload={}\n",
        words.join(" "),
        reload_words.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_belongs_to_turbopaseo_by_its_folder() {
        let report = |executable: &str| Report {
            prefix: "/home/me/.local".into(),
            daemon: Some(Daemon { pid: Some(7), listen: None }),
            executable: Some(executable.into()),
            ..Report::default()
        };
        assert!(report("/home/me/.local/opt/turbopaseo/v1/paseo-daemon").runs_turbopaseo());
        assert!(!report("/usr/bin/node").runs_turbopaseo());
        assert!(!report("/home/me/.local/opt/turbopaseo-old/paseo").runs_turbopaseo());
        let stopped = Report { daemon: Some(Daemon::default()), ..report("/home/me/.local/opt/turbopaseo/v1/paseo") };
        assert!(!stopped.runs_turbopaseo());
    }

    #[test]
    fn a_service_starts_the_daemon_in_the_users_shell() {
        let text = service_override("/bin/zsh", "/opt/my apps/100%/paseo", "/home/me/.paseo");
        let start = text
            .lines()
            .find(|line| line.starts_with("ExecStart=") && line.len() > "ExecStart=".len())
            .unwrap();
        assert_eq!(
            start,
            r#"ExecStart="/bin/zsh" "-ilc" "exec \"$$0\" \"$$@\"" "/opt/my apps/100%%/paseo" "daemon" "run" "--home" "/home/me/.paseo""#
        );
        // Without an empty one before it, systemd would add the command to the earlier one.
        assert!(text.contains("\nExecStart=\nExecStart="), "{text}");
        assert!(text.contains("\nKillMode=process\n"), "{text}");
        assert!(
            text.contains(
                r#"ExecReload="/opt/my apps/100%%/paseo" "daemon" "restart" "--home" "/home/me/.paseo""#
            ),
            "{text}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn service_uses_only_the_native_launcher_across_upgrades_and_rollbacks() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!("tpui-service-cli-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let current = root.join("opt/turbopaseo/current");
        fs::create_dir_all(&current).unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        let old = root.join("bin/paseo");
        let new = root.join("bin/paseo-tp");
        fs::write(current.join("paseo"), "").unwrap();
        fs::write(current.join("paseo-tp"), "").unwrap();
        symlink(current.join("paseo"), &old).unwrap();
        assert_eq!(service_cli(&root).unwrap(), old);
        symlink(current.join("paseo-tp"), &new).unwrap();
        assert_eq!(service_cli(&root).unwrap(), new);
        fs::remove_file(&old).unwrap();
        fs::write(&old, "another installation").unwrap();
        fs::remove_file(&new).unwrap();
        symlink(current.join("paseo"), &new).unwrap();
        assert_eq!(service_cli(&root).unwrap(), new);
        fs::remove_file(&new).unwrap();
        symlink(&old, &new).unwrap();
        assert!(service_cli(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_service_counts_even_if_systemd_does_not_answer() {
        let path = "/user.slice/user-1000.slice/user@1000.service/app.slice/paseo.service";
        let silent = || Err(std::io::ErrorKind::TimedOut.into());
        assert_eq!(service_from(path, silent()).as_deref(), Some("paseo.service"));
        assert_eq!(service_from("/user.slice/user-1000.slice/session-2.scope", silent()), None);
        assert_eq!(service_from(path, Ok(None)), None, "the unit is that of a terminal");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_typed_command_names_an_unusual_folder() {
        let typed = |folder: &str| typed_in(Path::new(folder), Path::new("/home/me"), "stop");
        assert_eq!(typed("/home/me/.local"), "tp stop");
        let apart = r#"TP_PREFIX="$HOME/.local/turbopaseo" "$HOME/.local/turbopaseo/bin/tp" stop"#;
        assert_eq!(typed("/home/me/.local/turbopaseo"), apart);
        assert_eq!(typed("/opt/my tools"), r#"TP_PREFIX="/opt/my tools" "/opt/my tools/bin/tp" stop"#);
    }

    #[test]
    fn an_error_of_tp_is_the_message_in_its_reply() {
        let text = "target: ~/.paseo\n{\"error\":{\"code\":\"conflict\",\"message\":\"the port is in use\"}}";
        assert_eq!(message_of(text), "the port is in use");
        assert_eq!(message_of("no such file"), "no such file");
    }

    #[cfg(unix)]
    #[test]
    fn what_the_shell_writes_is_not_the_error() {
        let words = ["-c", "echo 'the port is in use' >&2; exit 1"];
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/tools", &words);
        let error = cpu_limit::run_within(&mut command, CHECK).unwrap_err().to_string();
        assert_eq!(message_of(&error), "the port is in use");
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/tools", &["-c", "exit 3"]);
        let error = cpu_limit::run_within(&mut command, CHECK).unwrap_err().to_string();
        assert_eq!(message_of(&error), "tp ended without a message");
        assert_eq!(message_of(&format!("bash: no job control in this shell\n{STARTED}\nno such file")), "no such file");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_in_the_shell_has_no_terminal() {
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/tools", &["-c", "cut -d' ' -f6 /proc/$$/stat; echo $$"]);
        let text = cpu_limit::run_within(&mut command, CHECK).unwrap();
        let [.., session, own] = text.lines().collect::<Vec<_>>()[..] else { panic!("{text}") };
        assert_eq!(session, own);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_in_the_shell_gets_its_arguments_as_they_are() {
        let print = "echo \"$TP_PREFIX\" \"$0\" \"$1\"";
        let words = ["-c", print, "two words", "$HOME \"x\""];
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/my tools", &words);
        let text = cpu_limit::run_within(&mut command, CHECK).unwrap();
        assert_eq!(text.lines().last(), Some("/my tools two words $HOME \"x\""));
    }

    #[test]
    fn daemon_needs_restart_detects_older_running_release() {
        let mut report = Report {
            prefix: "/home/me/.local".into(),
            daemon: Some(Daemon { pid: Some(42), listen: Some("127.0.0.1:6767".into()) }),
            executable: Some("/home/me/.local/opt/turbopaseo/paseo-1/paseo-daemon".into()),
            issues: vec!["daemon is running paseo-1; run tp restart to switch releases".into()],
            ..Report::default()
        };
        assert!(report.daemon_needs_restart());
        report.issues.clear();
        assert!(!report.daemon_needs_restart());
        report.executable = Some("/usr/bin/node".into());
        report.issues.push("daemon is running paseo-1; run tp restart to switch releases".into());
        assert!(!report.daemon_needs_restart(), "never restart a non-turbopaseo daemon");
    }

    #[test]
    fn update_check_and_outcome_json_parse_cleanly() {
        let check = parse_update_check(
            r#"{"tag":"v0.23.0-tp-9","current_tag":"v0.23.0-tp-8","tp_version":"v0.23.0-tp-8","tp_update_available":true,"paseo_update_available":true,"tpui_update_available":true,"update_available":true}"#,
        )
        .unwrap();
        assert!(check.update_available && check.paseo_update_available && check.tpui_update_available);
        assert_eq!(check.tag, "v0.23.0-tp-9");

        // Older `tp update --json` without `tpui_changed` defaults cleanly.
        let old = parse_update_outcome(
            r#"{"tag":"v0.23.0-tp-9","tp_changed":false,"paseo_changed":true,"changed":true}"#,
            false,
        )
        .unwrap();
        assert!(old.paseo_changed && !old.tpui_changed && old.changed);

        // `tp install --json` maps `changed` to `paseo_changed`.
        let installed = parse_update_outcome(
            r#"{"tag":"v0.23.0-tp-9","path":"/opt/x","changed":true}"#,
            true,
        )
        .unwrap();
        assert!(installed.paseo_changed && installed.changed);

        let local = Local {
            report: Report { tag: Some("v0.23.0-tp-8".into()), ..Report::default() },
            ..Local::default()
        };
        assert!(fallback_update_check(&local, "v0.23.0-tp-9").update_available);
        assert!(!fallback_update_check(&local, "v0.23.0-tp-8").update_available);
    }

    #[test]
    fn parses_status_config_releases_and_migrate_json_with_missing_or_unknown_fields() {
        let status: StatusReport = parse_json(
            r#"{
                "tp_version": "0.1.0",
                "tag": "v0.23.0-tp-2",
                "path": "/home/me/.local/opt/turbopaseo/paseo-0.23.0",
                "link": "/home/me/.local/bin/paseo-tp",
                "link_target": "/home/me/.local/opt/turbopaseo/current/paseo-tp",
                "tpui": null,
                "future_field": true,
                "daemon": {
                    "running": true,
                    "pid": 4242,
                    "listen": "127.0.0.1:6767",
                    "limits": {
                        "group": "turbopaseo-4242",
                        "memory_bytes": 17179869184,
                        "memory_used_bytes": 152043520,
                        "swap_bytes": 0,
                        "cpu_cores": 4.0,
                        "tasks": 4096,
                        "workspaces_active": 2,
                        "workspaces_memory_bytes": 67108864,
                        "extra_limit": 99
                    }
                }
            }"#,
            "tp status",
        )
        .unwrap();
        assert!(status.is_installed());
        assert!(status.is_running());
        assert_eq!(status.pid(), Some(4242));
        assert_eq!(status.listen(), Some("127.0.0.1:6767"));
        let limits = status.daemon.as_ref().unwrap().limits.as_ref().unwrap();
        let facts: Vec<_> = limits.facts().into_iter().map(|(name, value)| format!("{name}: {value}")).collect();
        let expected = [
            "Memory: 145 MB of 16.0 GB",
            "Swap: None",
            "CPU: At most 4 cores",
            "Tasks: At most 4096",
            "Workspaces: 2 active, 64 MB",
        ];
        assert_eq!(facts, expected);
        assert!(DaemonLimits::default().facts().is_empty());

        // Minimal / empty status payload still parses via defaults.
        let minimal: StatusReport = parse_json(r#"{}"#, "tp status").unwrap();
        assert!(!minimal.is_installed());
        assert!(!minimal.is_running());

        // New rich `tp status --json` telemetry fields parse cleanly alongside legacy fields.
        let rich: StatusReport = parse_json(
            r#"{
                "tp_version": "v0.23.0-tp-12",
                "tag": "v0.23.0-tp-12",
                "version": "0.23.0",
                "path": "/home/me/.local/opt/turbopaseo/paseo-0.23.0",
                "link": "/home/me/.local/bin/paseo-tp",
                "link_target": "/home/me/.local/opt/turbopaseo/current/paseo-tp",
                "tpui": null,
                "home": "/home/me/.paseo",
                "configured_endpoint": "127.0.0.1:6767",
                "daemon": {
                    "running": true,
                    "pid": 4242,
                    "worker_pid": 4243,
                    "listen": "127.0.0.1:6767",
                    "status": "healthy",
                    "version": "0.23.0",
                    "executable": "/home/me/.local/opt/turbopaseo/paseo-0.23.0/paseo-daemon",
                    "uptime_seconds": 13330,
                    "started_at": "2026-12-29T15:30:00.000Z",
                    "rss_bytes": 152043520,
                    "swap_bytes": 0,
                    "cpu_seconds": 18.5,
                    "threads": 14,
                    "open_fds": 64,
                    "health_latency_ms": 3,
                    "health_error": null,
                    "limits": null
                }
            }"#,
            "tp status",
        )
        .unwrap();
        let d = rich.daemon.as_ref().unwrap();
        assert_eq!(d.status.as_deref(), Some("healthy"));
        assert_eq!(d.worker_pid, Some(4243));
        assert_eq!(d.uptime_seconds, Some(13330));
        assert_eq!(d.started_at.as_deref(), Some("2026-12-29T15:30:00.000Z"));
        assert_eq!(d.rss_bytes, Some(152043520));
        assert_eq!(d.threads, Some(14));
        assert_eq!(d.open_fds, Some(64));
        assert_eq!(d.health_latency_ms, Some(3));
        assert_eq!(format_uptime_seconds(0), "0s");
        assert_eq!(format_uptime_seconds(45), "45s");
        assert_eq!(format_uptime_seconds(125), "2m 5s");
        assert_eq!(format_uptime_seconds(13330), "3h 42m 10s");
        assert_eq!(format_uptime_seconds(90061), "1d 1h 1m");

        let config: ConfigList = parse_json(
            r#"{
                "items": [
                    {"name": "memory", "value": "16G", "default": "80%", "description": "total memory", "extra": 1},
                    {"name": "cpu", "value": "95%", "default": "95%", "description": "total cpu"}
                ],
                "path": "/home/me/.config/turbopaseo/config.json"
            }"#,
            "tp config list",
        )
        .unwrap();
        assert_eq!(config.items.len(), 2);
        assert!(!config.items[0].is_default());
        assert!(config.items[1].is_default());

        let releases: ReleasesList = parse_json(
            r#"{
                "items": [
                    {"directory": "paseo-0.23.0-porffor-linux-x64", "tag": "v0.23.0-tp-2", "active": true, "rollback": false},
                    {"directory": "paseo-0.22.4-porffor-linux-x64", "tag": null, "active": false, "rollback": true}
                ],
                "unknown": "ok"
            }"#,
            "tp releases",
        )
        .unwrap();
        let target = releases.rollback_target().unwrap();
        assert_eq!(target.display_label(), "paseo-0.22.4-porffor-linux-x64");

        let migrate: MigrateReport = parse_json(
            r#"{
                "dry_run": true,
                "counts": {"blockers": 0, "warnings": 1, "info": 0, "fixable": 1},
                "findings": [
                    {"id": "f1", "category": "links", "severity": "warning", "summary": "Broken symlink", "detail": "Re-link paseo-tp", "fixable": true, "action_id": "a1"}
                ],
                "actions": [
                    {"id": "a1", "finding_id": "f1", "kind": "relink", "summary": "Fix symlink", "interrupts_daemon": false, "reversible": true},
                    {"id": "a2", "finding_id": "f2", "kind": "daemon", "summary": "Restart daemon", "interrupts_daemon": true, "reversible": true}
                ],
                "extra_section": []
            }"#,
            "tp migrate",
        )
        .unwrap();
        assert_eq!(migrate.counts.warnings, 1);
        assert_eq!(migrate.safe_fix_actions().len(), 1);
        assert_eq!(migrate.safe_fix_actions()[0].id, "a1");
    }

    #[test]
    fn error_detail_reads_tp_json_error_and_hint() {
        let stderr = "target: ~/.paseo\n{\"error\":{\"kind\":\"usage\",\"message\":\"bad value \\\"1M\\\"\",\"hint\":\"memory is at least 256M\"}}";
        assert_eq!(error_detail(stderr), "bad value \"1M\" (memory is at least 256M)");
    }

    #[test]
    fn default_cli_refuses_host_tp_under_tests() {
        assert_eq!(status(), Err(Trouble::Missing));
        assert_eq!(config_list(), Err(Trouble::Missing));
    }

    #[cfg(unix)]
    #[test]
    fn run_streaming_forwards_progress_and_extracts_errors() {
        let mut ok_cmd = Command::new("/bin/sh");
        ok_cmd.args([
            "-c",
            "echo 'downloading paseo-tp' >&2; echo 'unpacking paseo-tp' >&2; echo '{\"tag\":\"v9\",\"paseo_changed\":true,\"changed\":true}'",
        ]);
        let mut lines = Vec::new();
        let out = run_streaming(&mut ok_cmd, CHECK, &mut |line| lines.push(line.to_owned())).unwrap();
        assert_eq!(lines, ["downloading paseo-tp", "unpacking paseo-tp"]);
        assert!(parse_update_outcome(&out, false).unwrap().paseo_changed);

        let mut err_cmd = Command::new("/bin/sh");
        err_cmd.args([
            "-c",
            "echo 'downloading paseo-tp' >&2; echo '{\"error\":{\"kind\":\"checksum\",\"message\":\"checksum mismatch\"}}' >&2; exit 6",
        ]);
        let mut err_lines = Vec::new();
        let err = run_streaming(&mut err_cmd, CHECK, &mut |line| err_lines.push(line.to_owned())).unwrap_err();
        assert_eq!(err_lines, ["downloading paseo-tp"]);
        assert_eq!(err, "checksum mismatch");
    }

    #[cfg(unix)]
    #[test]
    fn fake_tp_round_trip_covers_all_commands_and_errors() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "tpui-fake-tp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("tp");
        let log_file = dir.join("invocations.log");
        let body = format!(
            r#"#!/bin/sh
echo "$@" >> "{log}"
case "$1" in
  status)
    printf '{{"tp_version":"0.2.0","tag":"v0.23.0-tp-2","path":"/opt/tp/cur","link":"/bin/paseo-tp","daemon":{{"running":true,"pid":777,"listen":"127.0.0.1:6767","limits":{{"group":"tp-777","memory_bytes":1073741824,"memory_used_bytes":104857600}}}}}}\n'
    ;;
  start)
    printf '{{"running":true,"pid":888,"listen":"127.0.0.1:6767","home":"/tmp/home","endpoint":"127.0.0.1:6767","changed":true}}\n'
    ;;
  stop)
    printf '{{"running":false,"pid":null,"listen":null,"home":"/tmp/home","endpoint":"127.0.0.1:6767","changed":true}}\n'
    ;;
  restart)
    printf '{{"running":true,"pid":999,"listen":"127.0.0.1:6767","home":"/tmp/home","endpoint":"127.0.0.1:6767","changed":true}}\n'
    ;;
  logs)
    printf '{{"path":"/tmp/home/daemon.log","text":"line 1\\nline 2\\n"}}\n'
    ;;
  config)
    case "$2" in
      list)
        printf '%s\n' '{{"items":[{{"name":"memory","value":"80%","default":"80%","description":"memory cap"}}],"path":"/tmp/config.json"}}'
        ;;
      set)
        if [ "$4" = "bad" ]; then
          printf '%s\n' '{{"error":{{"kind":"usage","message":"bad value \"bad\"","hint":"use 16G or 80%"}}}}' >&2
          exit 2
        fi
        printf '{{"name":"%s","value":"%s","default":"80%%","description":"memory cap","changed":true}}\n' "$3" "$4"
        ;;
      unset)
        printf '{{"name":"%s","value":"80%%","default":"80%%","description":"memory cap","changed":true}}\n' "$3"
        ;;
    esac
    ;;
  releases)
    printf '{{"items":[{{"directory":"rel-2","tag":"v2","active":true,"rollback":false}},{{"directory":"rel-1","tag":"v1","active":false,"rollback":true}}]}}\n'
    ;;
  rollback)
    printf '{{"directory":"rel-1","tag":"v1","active":true,"rollback":false,"changed":true}}\n'
    ;;
  migrate)
    printf '{{"dry_run":true,"changed":false,"counts":{{"blockers":0,"warnings":1,"info":0,"fixable":1}},"findings":[{{"id":"f1","category":"links","severity":"warning","summary":"stale link","detail":"relink","fixable":true,"action_id":"a1"}}],"actions":[{{"id":"a1","finding_id":"f1","kind":"relink","summary":"relink","interrupts_daemon":false,"reversible":true}}]}}\n'
    ;;
  *)
    printf '{{"error":{{"kind":"usage","message":"unknown command"}}}}\n' >&2
    exit 2
    ;;
esac
"#,
            log = log_file.display()
        );
        fs::write(&script, body).unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script, perms).unwrap();

        let cli = TpCli::with_program(&script).with_home(dir.join("paseo-home"));

        let st = cli.status().unwrap();
        assert_eq!(st.pid(), Some(777));
        assert_eq!(cli.start().unwrap().pid, Some(888));
        assert!(!cli.stop().unwrap().running);
        // Fake script does not define `reload`, so `TpCli::reload` falls back cleanly to `restart`.
        assert_eq!(cli.reload().unwrap().pid, Some(999));
        assert_eq!(cli.restart().unwrap().pid, Some(999));
        let logs = cli.logs(50).unwrap();
        assert_eq!(logs.text, "line 1\nline 2\n");
        assert_eq!(cli.config_list().unwrap().items[0].name, "memory");
        assert_eq!(cli.config_set("memory", "16G").unwrap().value, "16G");
        let err = cli.config_set("memory", "bad").unwrap_err();
        assert_eq!(
            err,
            Trouble::Failed("tp config failed: bad value \"bad\" (use 16G or 80%)".into())
        );
        assert_eq!(cli.config_unset("memory").unwrap().value, "80%");
        assert_eq!(cli.releases().unwrap().rollback_target().unwrap().directory, "rel-1");
        assert_eq!(cli.rollback(None).unwrap().directory, "rel-1");
        assert_eq!(cli.migrate_check().unwrap().counts.fixable, 1);
        assert!(cli.migrate_fix().is_ok());

        let invocations = fs::read_to_string(&log_file).unwrap();
        assert!(invocations.contains("logs --lines 50 --json"), "{invocations}");
        assert!(invocations.contains("migrate --fix --yes --json"), "{invocations}");
        assert!(!invocations.contains("--include-daemon"), "must never pass --include-daemon silently: {invocations}");

        let missing = TpCli::with_program(dir.join("does-not-exist")).status();
        assert_eq!(missing, Err(Trouble::Missing));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_report_detects_reload_and_restart_release_mismatch() {
        let mut report = Report {
            prefix: "/home/me/.local".into(),
            daemon: Some(Daemon { pid: Some(42), listen: Some("127.0.0.1:6767".into()) }),
            executable: Some("/home/me/.local/opt/turbopaseo/paseo-1/paseo-daemon".into()),
            issues: vec!["daemon worker is running paseo-1; run tp reload to switch releases".into()],
            ..Report::default()
        };
        assert!(report.daemon_needs_restart());
        report.issues = vec!["daemon is running paseo-1; run tp restart to switch releases".into()];
        assert!(report.daemon_needs_restart());
        report.issues.clear();
        assert!(!report.daemon_needs_restart());
    }
}
