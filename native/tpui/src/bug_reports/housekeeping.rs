//! Housekeeping for Bug Reports: discovers and cleans up old Paseo projects, workspaces, agents,
//! checkout directories, crash logs, orphaned state folders, and repository caches.
//!
//! [`scan`] runs on a background worker thread against a [`ScanSnapshot`] captured on the UI
//! thread, so disk walks and size measurements never block frames. [`build_plan`] re-checks live
//! state on the UI thread right before cleaning so active runs are never touched.

use super::github::LinkState;
use super::prompts::Verdict;
use super::workspace::{
    self, TRIAGE_PROJECT_NAME, WorkspaceCatalog, is_bug_checkout_dir, is_bug_id,
    is_legacy_triage_project_name, is_strictly_inside_root, is_triage_project_name, paths_match,
};
use super::{Case, FOLDER, Stage};
use crate::crash::{self, CrashLog};
use crate::display::{home_relative, plural, relative_time, single_line_summary};
use crate::folder_sizes::folder_size_with_stop;
use crate::protocol::{AgentSnapshot, ProjectDescriptor, WorkspaceDescriptor};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const DAY_SECS: i64 = 86_400;
const WEEK_SECS: i64 = 7 * DAY_SECS;
const MONTH_SECS: i64 = 30 * DAY_SECS;

/// Which bug reports and artifacts are eligible for cleanup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Finished reports, muted crashes, legacy/empty projects, and orphaned workspaces/files.
    #[default]
    Finished,
    /// Finished & orphaned items, plus idle reports untouched for at least 7 days.
    Week,
    /// Finished & orphaned items, plus idle reports untouched for at least 30 days.
    Month,
    /// Everything not currently running.
    AllIdle,
}

impl Scope {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Finished, "Finished & orphaned"),
        (Self::Week, "7+ days"),
        (Self::Month, "30+ days"),
        (Self::AllIdle, "All idle"),
    ];

    pub const fn summary(self) -> &'static str {
        match self {
            Self::Finished => {
                "Orphaned folders and workspaces, legacy projects, muted crashes, and completed reports."
            }
            Self::Week => "Finished & orphaned items, plus idle reports quiet for at least 7 days.",
            Self::Month => "Finished & orphaned items, plus idle reports quiet for at least 30 days.",
            Self::AllIdle => "All bug projects, workspaces, checkouts, and reports not currently running.",
        }
    }
}

/// Grouping of discovered housekeeping items in the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Projects,
    Workspaces,
    Checkouts,
    Files,
}

impl Category {
    pub const ALL: [Self; 4] = [Self::Projects, Self::Workspaces, Self::Checkouts, Self::Files];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Projects => "Old projects",
            Self::Workspaces => "Workspaces & agents",
            Self::Checkouts => "Checkout folders",
            Self::Files => "Reports, crash logs & cache",
        }
    }
}

/// Kind of state file or cache inside `<state>/bug-reports/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateFileKind {
    OrphanedCaseDir,
    BrokenCasesFile,
    UnusedGitCache,
    ActiveGitCache,
}

/// Concrete target behind a housekeeping row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Project {
        project_id: String,
        name: String,
        path: String,
        workspace_ids: Vec<String>,
        legacy: bool,
    },
    Workspace {
        workspace_id: String,
        project_id: Option<String>,
        case_id: Option<String>,
        path: String,
        folder_missing: bool,
    },
    Agent {
        agent_id: String,
        case_id: Option<String>,
        cwd: String,
    },
    Checkout {
        path: PathBuf,
        case_id: Option<String>,
        orphaned: bool,
    },
    StateFile {
        path: PathBuf,
        kind: StateFileKind,
    },
    CaseRecord {
        case_id: String,
        has_crash_log: bool,
        is_test: bool,
    },
}

/// One cleanable item shown in the Housekeeping view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub key: String,
    pub category: Category,
    pub title: String,
    pub detail: String,
    pub bytes: Option<u64>,
    pub default_selected: bool,
    pub kind: ItemKind,
}

/// Full result of a background housekeeping scan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub scope: Scope,
    pub items: Vec<Item>,
    pub local_daemon: bool,
    pub scanned_at: i64,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn by_category(&self, category: Category) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |item| item.category == category)
    }

    pub fn default_selection(&self) -> HashSet<String> {
        self.items
            .iter()
            .filter(|item| item.default_selected)
            .map(|item| item.key.clone())
            .collect()
    }

    pub fn selected_stats(&self, selected: &HashSet<String>) -> (usize, u64) {
        let mut count = 0usize;
        let mut bytes = 0u64;
        for item in &self.items {
            if selected.contains(&item.key) {
                count += 1;
                bytes = bytes.saturating_add(item.bytes.unwrap_or(0));
            }
        }
        (count, bytes)
    }

    pub fn total_bytes(&self) -> u64 {
        self.items
            .iter()
            .fold(0u64, |sum, item| sum.saturating_add(item.bytes.unwrap_or(0)))
    }
}

/// Immutable snapshot of app & daemon state passed to the background scanner thread.
pub struct ScanSnapshot {
    pub cases: Vec<Case>,
    pub crashes: HashMap<String, CrashLog>,
    pub projects: HashMap<String, ProjectDescriptor>,
    pub empty_projects: Vec<ProjectDescriptor>,
    pub workspaces: HashMap<String, WorkspaceDescriptor>,
    pub agents: Vec<AgentSnapshot>,
    pub root: PathBuf,
    pub state_dir: PathBuf,
    pub repository: String,
    pub local_daemon: bool,
    pub now: i64,
}

/// Daemon operations emitted when executing a housekeeping plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DaemonCleanup {
    pub remove_projects: Vec<(String, bool)>,
    pub archive_workspaces: Vec<(String, bool)>,
    pub archive_agents: Vec<String>,
}

impl DaemonCleanup {
    pub fn count(&self) -> usize {
        self.remove_projects.len() + self.archive_workspaces.len() + self.archive_agents.len()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }
}

/// Filesystem deletions executed on a background worker thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiskTask {
    pub checkouts: Vec<(PathBuf, Option<String>, u64)>,
    pub state_paths: Vec<(PathBuf, StateFileKind, u64)>,
    pub forget_cases: Vec<(String, u64)>,
}

impl DiskTask {
    pub fn is_empty(&self) -> bool {
        self.checkouts.is_empty() && self.state_paths.is_empty() && self.forget_cases.is_empty()
    }
}

/// Validated execution plan produced right before cleanup runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub daemon: DaemonCleanup,
    pub disk: DiskTask,
    pub deleted_case_ids: Vec<String>,
    pub archived_case_workspaces: Vec<String>,
    pub skipped_active: usize,
}

/// Result returned when a housekeeping run finishes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanOutcome {
    pub cleared_case_checkouts: Vec<String>,
    pub cleared_case_workspaces: Vec<String>,
    pub removed_disk_items: usize,
    pub daemon_items: usize,
    pub deleted_cases: usize,
    pub skipped_active: usize,
    pub freed_bytes: u64,
    pub errors: Vec<String>,
}

impl CleanOutcome {
    pub fn total_cleaned(&self) -> usize {
        self.removed_disk_items + self.daemon_items + self.deleted_cases
    }

    pub fn summary(&self) -> String {
        let total = self.total_cleaned();
        let mut parts = Vec::new();
        if total > 0 {
            parts.push(format!("Cleaned {}", plural(total, "item")));
        }
        if self.freed_bytes > 0 {
            parts.push(format!("freed {}", crate::tp::format_size_bytes(self.freed_bytes)));
        }
        if self.skipped_active > 0 {
            parts.push(format!("skipped {} active", self.skipped_active));
        }
        if parts.is_empty() {
            if self.errors.is_empty() {
                "Nothing was cleaned".to_owned()
            } else {
                format!("Cleanup failed: {}", self.errors[0])
            }
        } else {
            let mut text = parts.join(" · ");
            if !self.errors.is_empty() {
                text.push_str(&format!(" ({} failed)", self.errors.len()));
            }
            text
        }
    }
}

/// Live UI-thread state for the Housekeeping sub-view.
#[derive(Default)]
pub struct State {
    pub open: bool,
    pub scope: Scope,
    pub scanning: bool,
    pub cleaning: bool,
    pub report: Option<Report>,
    pub selected: HashSet<String>,
    pub last_result: Option<CleanOutcome>,
    pub pending_daemon_only: Option<CleanOutcome>,
}

impl State {
    pub fn apply_scan(&mut self, report: Report) {
        self.scanning = false;
        self.selected = report.default_selection();
        self.scope = report.scope;
        self.report = Some(report);
    }

    pub fn select_all(&mut self) {
        if let Some(report) = &self.report {
            self.selected = report.items.iter().map(|item| item.key.clone()).collect();
        }
    }

    pub fn select_default(&mut self) {
        if let Some(report) = &self.report {
            self.selected = report.default_selection();
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    pub fn select_category(&mut self, category: Category, select: bool) {
        let Some(report) = &self.report else { return };
        for item in report.by_category(category) {
            if select {
                self.selected.insert(item.key.clone());
            } else {
                self.selected.remove(&item.key);
            }
        }
    }
}

/// Whether a case is considered finished/settled (safe to clean its checkout/workspace in
/// [`Scope::Finished`]) and a human-readable reason why.
fn case_eligibility(case: &Case, crash: Option<&CrashLog>, scope: Scope, now: i64) -> Option<String> {
    if case.is_under_way() {
        return None;
    }
    let is_test = crash.is_some_and(CrashLog::is_test);
    let age = now.saturating_sub(case.updated.max(case.created));
    let pull_state = case.pull_link.as_ref().map(|link| (link.number, link.state));

    let finished_reason = if is_test {
        Some("Test crash".to_owned())
    } else if case.muted {
        Some("Muted".to_owned())
    } else {
        match pull_state {
            Some((number, LinkState::Merged)) => Some(format!("PR #{number} merged")),
            Some((number, LinkState::Closed)) => Some(format!("PR #{number} closed")),
            Some((_, LinkState::Open)) => None,
            None if case.stage == Stage::Done => match &case.triage {
                Some(triage) if triage.verdict != Verdict::Bug => {
                    Some(triage.verdict.label(case.component).to_owned())
                }
                _ if case.issue_link.as_ref().is_some_and(|link| link.state != LinkState::Open) => {
                    let number = case.issue_link.as_ref().map_or(0, |link| link.number);
                    Some(format!("Issue #{number} closed"))
                }
                _ if !case.note.is_empty() => Some(single_line_summary(&case.note, 64)),
                _ => Some("Done".to_owned()),
            },
            None => None,
        }
    };

    if let Some(reason) = finished_reason {
        return Some(reason);
    }

    let min_age = match scope {
        Scope::Finished => return None,
        Scope::Week => WEEK_SECS,
        Scope::Month => MONTH_SECS,
        Scope::AllIdle => 0,
    };
    if age < min_age {
        return None;
    }
    let quiet = if age >= DAY_SECS {
        format!("Quiet for {}", plural((age / DAY_SECS) as usize, "day"))
    } else {
        format!("Updated {}", relative_time(case.updated.max(case.created), now))
    };
    if let Some((number, LinkState::Open)) = pull_state {
        Some(format!("PR #{number} open · {quiet}"))
    } else {
        match case.stage {
            Stage::Stopped => Some(format!("Stopped · {quiet}")),
            Stage::New => Some(format!("Not started · {quiet}")),
            Stage::Ready => Some(format!("Waiting for you · {quiet}")),
            Stage::Answer => Some(format!("Waiting for an answer · {quiet}")),
            _ => Some(quiet),
        }
    }
}

/// Computes active/protected sets from live or snapshotted agents and cases.
struct Protection {
    active_cases: HashSet<String>,
    active_agents: HashSet<String>,
    active_workspaces: HashSet<String>,
    active_paths: Vec<PathBuf>,
}

impl Protection {
    fn from_data(cases: &[Case], agents: &[AgentSnapshot]) -> Self {
        let mut active_cases = HashSet::new();
        let mut active_agents = HashSet::new();
        let mut active_workspaces = HashSet::new();
        let mut active_paths = Vec::new();

        for agent in agents {
            if agent.archived_at.is_some() {
                continue;
            }
            if !agent.is_finished() {
                active_agents.insert(agent.id.clone());
                if let Some(ws_id) = &agent.workspace_id {
                    active_workspaces.insert(ws_id.clone());
                }
                if !agent.cwd.is_empty() {
                    active_paths.push(PathBuf::from(&agent.cwd));
                }
            }
        }
        for case in cases {
            let run_active = case
                .run
                .as_ref()
                .is_some_and(|run| active_agents.contains(&run.agent));
            if case.is_under_way() || run_active {
                active_cases.insert(case.id.clone());
                if let Some(ws_id) = &case.workspace_id {
                    active_workspaces.insert(ws_id.clone());
                }
                if !case.place.as_os_str().is_empty() {
                    active_paths.push(case.place.clone());
                }
            }
        }
        Self { active_cases, active_agents, active_workspaces, active_paths }
    }

    fn is_path_active(&self, path: &Path) -> bool {
        let text = path.to_string_lossy();
        self.active_paths
            .iter()
            .any(|active| paths_match(&text, active))
    }

    fn is_workspace_active(&self, ws: &WorkspaceDescriptor) -> bool {
        self.active_workspaces.contains(&ws.id)
            || ws
                .workspace_directory
                .as_deref()
                .is_some_and(|dir| self.is_path_active(Path::new(dir)))
    }
}

fn measure_dir(path: &Path, stop: &AtomicBool) -> Option<u64> {
    static EMPTY: std::sync::OnceLock<HashMap<String, u64>> = std::sync::OnceLock::new();
    let done = EMPTY.get_or_init(HashMap::new);
    folder_size_with_stop(path, done, stop)
}

fn measure_file(path: &Path) -> Option<u64> {
    std::fs::symlink_metadata(path).ok().map(|meta| meta.len())
}

fn case_record_bytes(state_dir: &Path, case_id: &str, stop: &AtomicBool) -> u64 {
    let mut total = 0u64;
    let bug_dir = state_dir.join(FOLDER).join(case_id);
    if std::fs::symlink_metadata(&bug_dir).is_ok_and(|meta| meta.is_dir()) {
        total = total.saturating_add(measure_dir(&bug_dir, stop).unwrap_or(0));
    }
    let crash_dir = state_dir.join(crash::FOLDER);
    if case_id.starts_with("tp-") {
        if let Ok(entries) = std::fs::read_dir(crash_dir.join("tp")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "json")
                    && let Ok(bytes) = std::fs::read(&path)
                    && let Ok(log) = serde_json::from_slice::<CrashLog>(&bytes)
                    && log.id() == case_id
                {
                    total = total.saturating_add(bytes.len() as u64);
                }
            }
        }
    } else {
        total = total
            .saturating_add(measure_file(&crash_dir.join(format!("{case_id}.json"))).unwrap_or(0));
    }
    total
}

fn find_case_for_workspace<'a>(ws: &WorkspaceDescriptor, cases: &'a [Case]) -> Option<&'a Case> {
    if let Some(case) = cases
        .iter()
        .find(|case| case.workspace_id.as_deref() == Some(ws.id.as_str()))
    {
        return Some(case);
    }
    let dir = ws.workspace_directory.as_deref()?;
    cases
        .iter()
        .find(|case| !case.place.as_os_str().is_empty() && paths_match(dir, &case.place))
}

fn find_case_for_checkout<'a>(path: &Path, cases: &'a [Case]) -> Option<&'a Case> {
    let text = path.to_string_lossy();
    cases
        .iter()
        .find(|case| !case.place.as_os_str().is_empty() && paths_match(&text, &case.place))
}

fn expected_git_cache_name(repository: &str) -> String {
    format!("{}.git", repository.replace('/', "--"))
}

/// Scans the local filesystem and the snapshotted Paseo catalog for cleanable Bug Reports items.
pub fn scan(snapshot: &ScanSnapshot, scope: Scope, stop: &AtomicBool) -> Report {
    let protection = Protection::from_data(&snapshot.cases, &snapshot.agents);
    let eligibility: HashMap<&str, String> = snapshot
        .cases
        .iter()
        .filter(|case| !protection.active_cases.contains(&case.id))
        .filter_map(|case| {
            let reason = case_eligibility(case, snapshot.crashes.get(&case.id), scope, snapshot.now)?;
            Some((case.id.as_str(), reason))
        })
        .collect();

    let mut items = Vec::new();
    let mut covered_workspaces: HashSet<String> = HashSet::new();
    let mut covered_projects: HashSet<String> = HashSet::new();

    if snapshot.local_daemon {
        scan_daemon_items(
            snapshot,
            &protection,
            &eligibility,
            &mut covered_projects,
            &mut covered_workspaces,
            &mut items,
        );
    }

    if stop.load(Relaxed) {
        return Report {
            scope,
            items,
            local_daemon: snapshot.local_daemon,
            scanned_at: snapshot.now,
        };
    }

    scan_checkout_items(snapshot, &protection, &eligibility, stop, &mut items);

    if !stop.load(Relaxed) {
        scan_state_and_case_items(snapshot, &eligibility, stop, &mut items);
    }

    Report {
        scope,
        items,
        local_daemon: snapshot.local_daemon,
        scanned_at: snapshot.now,
    }
}

fn scan_daemon_items(
    snapshot: &ScanSnapshot,
    protection: &Protection,
    eligibility: &HashMap<&str, String>,
    covered_projects: &mut HashSet<String>,
    covered_workspaces: &mut HashSet<String>,
    items: &mut Vec<Item>,
) {
    let catalog = WorkspaceCatalog::new(
        &snapshot.projects,
        &snapshot.empty_projects,
        &snapshot.workspaces,
    );

    // Collect every known project ID + metadata + active workspace IDs.
    let mut project_meta: HashMap<&str, (String, String)> = HashMap::new();
    for project in catalog.projects.values().chain(catalog.empty_projects.iter()) {
        if !project.project_id.is_empty() {
            project_meta
                .entry(project.project_id.as_str())
                .or_insert_with(|| {
                    (
                        project.effective_name().to_owned(),
                        project.project_root_path.clone(),
                    )
                });
        }
    }
    let mut workspaces_by_project: HashMap<&str, Vec<&WorkspaceDescriptor>> = HashMap::new();
    for ws in catalog.workspaces.values() {
        if ws.archiving_at.is_some() {
            continue;
        }
        if let Some(pid) = ws.project_id.as_deref().filter(|id| !id.is_empty()) {
            project_meta.entry(pid).or_insert_with(|| {
                (
                    ws.effective_project_name().to_owned(),
                    ws.project_root_path.clone().unwrap_or_default(),
                )
            });
            workspaces_by_project.entry(pid).or_default().push(ws);
        }
    }

    // 1. Projects: legacy per-bug projects (rooted strictly inside settings.folder()) and empty
    //    triage projects.
    let mut project_ids: Vec<&str> = project_meta.keys().copied().collect();
    project_ids.sort_unstable();

    let mut triage_project_ids: HashSet<&str> = HashSet::new();
    for pid in &project_ids {
        let (name, root_path) = &project_meta[pid];
        let is_root_project =
            !root_path.is_empty() && !snapshot.root.as_os_str().is_empty() && paths_match(root_path, &snapshot.root);
        if is_triage_project_name(name) || is_root_project {
            triage_project_ids.insert(*pid);
        }
    }

    for pid in project_ids {
        let (name, root_path) = &project_meta[pid];
        let children = workspaces_by_project.get(pid).map(Vec::as_slice).unwrap_or(&[]);
        let is_legacy_per_bug = is_strictly_inside_root(root_path, &snapshot.root);
        let is_triage = triage_project_ids.contains(pid);

        if is_legacy_per_bug {
            if protection.is_path_active(Path::new(root_path))
                || children.iter().any(|ws| protection.is_workspace_active(ws))
            {
                continue;
            }
            // If any child workspace belongs to an ineligible (e.g., in-review) case, keep project.
            let all_eligible = children.iter().all(|ws| {
                match find_case_for_workspace(ws, &snapshot.cases) {
                    Some(case) => eligibility.contains_key(case.id.as_str()),
                    None => true,
                }
            });
            if !all_eligible {
                continue;
            }
            let ws_ids: Vec<String> = children.iter().map(|ws| ws.id.clone()).collect();
            covered_workspaces.extend(ws_ids.iter().cloned());
            covered_projects.insert(pid.to_owned());
            let mut detail = if ws_ids.is_empty() {
                "Legacy bug project · no workspaces".to_owned()
            } else {
                format!("Legacy bug project · {}", plural(ws_ids.len(), "workspace"))
            };
            if !root_path.is_empty() {
                detail.push_str(&format!(" · {}", home_relative(Path::new(root_path))));
            }
            items.push(Item {
                key: format!("project:{pid}"),
                category: Category::Projects,
                title: name.clone(),
                detail,
                bytes: None,
                default_selected: true,
                kind: ItemKind::Project {
                    project_id: pid.to_owned(),
                    name: name.clone(),
                    path: root_path.clone(),
                    workspace_ids: ws_ids,
                    legacy: true,
                },
            });
        } else if is_triage && children.is_empty() {
            covered_projects.insert(pid.to_owned());
            let legacy = is_legacy_triage_project_name(name);
            let reason = if legacy {
                "Legacy triage project · no workspaces".to_owned()
            } else {
                format!("Empty {TRIAGE_PROJECT_NAME} project · recreated when needed")
            };
            items.push(Item {
                key: format!("project:{pid}"),
                category: Category::Projects,
                title: name.clone(),
                detail: reason,
                bytes: None,
                default_selected: true,
                kind: ItemKind::Project {
                    project_id: pid.to_owned(),
                    name: name.clone(),
                    path: root_path.clone(),
                    workspace_ids: Vec::new(),
                    legacy,
                },
            });
        }
    }

    // 2. Workspaces belonging to Bug Reports (not already covered by a listed legacy project).
    let mut workspaces: Vec<&WorkspaceDescriptor> = catalog
        .workspaces
        .values()
        .filter(|ws| ws.archiving_at.is_none() && !covered_workspaces.contains(&ws.id))
        .collect();
    workspaces.sort_by(|a, b| a.id.cmp(&b.id));

    for ws in workspaces {
        if protection.is_workspace_active(ws) {
            continue;
        }
        let linked_case = find_case_for_workspace(ws, &snapshot.cases);
        let in_triage_project = ws
            .project_id
            .as_deref()
            .is_some_and(|pid| triage_project_ids.contains(pid));
        let dir = ws.workspace_directory.as_deref().unwrap_or_default();
        let in_bug_root = is_strictly_inside_root(dir, &snapshot.root);

        if linked_case.is_none() && !in_triage_project && !in_bug_root {
            continue;
        }

        let folder_missing = !dir.is_empty() && !Path::new(dir).exists();
        let reason = match linked_case {
            Some(case) => match eligibility.get(case.id.as_str()) {
                Some(reason) => {
                    if folder_missing {
                        format!("{reason} · folder missing")
                    } else {
                        reason.clone()
                    }
                }
                None if folder_missing && !protection.active_cases.contains(&case.id) => {
                    "Checkout folder missing".to_owned()
                }
                None => continue,
            },
            None => {
                if folder_missing {
                    "Orphaned workspace · folder missing".to_owned()
                } else {
                    "Orphaned bug workspace".to_owned()
                }
            }
        };

        covered_workspaces.insert(ws.id.clone());
        let title = linked_case
            .map(|case| single_line_summary(&case.title, 100))
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| ws.display_name().to_owned());
        let detail = if dir.is_empty() {
            reason
        } else {
            format!("{reason} · {}", home_relative(Path::new(dir)))
        };
        items.push(Item {
            key: format!("workspace:{}", ws.id),
            category: Category::Workspaces,
            title,
            detail,
            bytes: None,
            default_selected: true,
            kind: ItemKind::Workspace {
                workspace_id: ws.id.clone(),
                project_id: ws.project_id.clone(),
                case_id: linked_case.map(|case| case.id.clone()),
                path: dir.to_owned(),
                folder_missing,
            },
        });
    }

    // 3. Standalone bug agents not in any covered workspace.
    let mut agents: Vec<&AgentSnapshot> = snapshot
        .agents
        .iter()
        .filter(|agent| {
            agent.archived_at.is_none()
                && !protection.active_agents.contains(&agent.id)
                && agent
                    .workspace_id
                    .as_deref()
                    .is_none_or(|ws_id| !covered_workspaces.contains(ws_id))
        })
        .collect();
    agents.sort_by(|a, b| a.id.cmp(&b.id));

    for agent in agents {
        let linked_case = snapshot
            .cases
            .iter()
            .find(|case| case.run.as_ref().is_some_and(|run| run.agent == agent.id))
            .or_else(|| {
                (!agent.cwd.is_empty()).then(|| {
                    snapshot.cases.iter().find(|case| {
                        !case.place.as_os_str().is_empty() && paths_match(&agent.cwd, &case.place)
                    })
                })?
            });
        let in_bug_root = is_strictly_inside_root(&agent.cwd, &snapshot.root);
        if linked_case.is_none() && !in_bug_root {
            continue;
        }
        let reason = match linked_case {
            Some(case) => match eligibility.get(case.id.as_str()) {
                Some(reason) => format!("Agent · {reason}"),
                None => continue,
            },
            None => "Orphaned bug agent".to_owned(),
        };
        let detail = if agent.cwd.is_empty() {
            reason
        } else {
            format!("{reason} · {}", home_relative(Path::new(&agent.cwd)))
        };
        items.push(Item {
            key: format!("agent:{}", agent.id),
            category: Category::Workspaces,
            title: agent.display_title().to_owned(),
            detail,
            bytes: None,
            default_selected: true,
            kind: ItemKind::Agent {
                agent_id: agent.id.clone(),
                case_id: linked_case.map(|case| case.id.clone()),
                cwd: agent.cwd.clone(),
            },
        });
    }
}

fn scan_checkout_items(
    snapshot: &ScanSnapshot,
    protection: &Protection,
    eligibility: &HashMap<&str, String>,
    stop: &AtomicBool,
    items: &mut Vec<Item>,
) {
    let mut seen_paths: Vec<PathBuf> = Vec::new();
    let mut candidates: Vec<(PathBuf, Option<&Case>)> = Vec::new();

    // Checkouts tracked by known cases (even if the user changed settings.folder() later).
    for case in &snapshot.cases {
        if case.place.as_os_str().is_empty() || !workspace::is_own_checkout(&case.place, &case.id) {
            continue;
        }
        candidates.push((case.place.clone(), Some(case)));
        seen_paths.push(case.place.clone());
    }

    // Scan configured bug reports root folder for any orphaned checkouts (including retries like
    // `<id>-2` or folders left from deleted/trimmed cases).
    if let Ok(entries) = std::fs::read_dir(&snapshot.root) {
        let mut dir_paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        dir_paths.sort();
        for path in dir_paths {
            if stop.load(Relaxed) {
                return;
            }
            if !is_bug_checkout_dir(&path) {
                continue;
            }
            let text = path.to_string_lossy();
            if seen_paths.iter().any(|seen| paths_match(&text, seen)) {
                continue;
            }
            let linked = find_case_for_checkout(&path, &snapshot.cases);
            candidates.push((path.clone(), linked));
            seen_paths.push(path);
        }
    }

    let mut checkout_items = Vec::new();
    for (path, linked_case) in candidates {
        if stop.load(Relaxed) {
            return;
        }
        if protection.is_path_active(&path) {
            continue;
        }
        let (title, reason, orphaned, case_id) = match linked_case {
            Some(case) => {
                let Some(reason) = eligibility.get(case.id.as_str()) else { continue };
                let title = single_line_summary(&case.title, 100);
                let title = if title.is_empty() { case.id.clone() } else { title };
                (title, reason.clone(), false, Some(case.id.clone()))
            }
            None => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                (name, "Orphaned checkout folder".to_owned(), true, None)
            }
        };
        let bytes = measure_dir(&path, stop);
        if stop.load(Relaxed) {
            return;
        }
        let detail = format!("{reason} · {}", home_relative(&path));
        checkout_items.push(Item {
            key: format!("checkout:{}", path.display()),
            category: Category::Checkouts,
            title,
            detail,
            bytes,
            default_selected: true,
            kind: ItemKind::Checkout { path, case_id, orphaned },
        });
    }

    // Largest checkouts first so the biggest space hogs stand at the top.
    checkout_items.sort_by(|a, b| {
        b.bytes
            .unwrap_or(0)
            .cmp(&a.bytes.unwrap_or(0))
            .then_with(|| a.key.cmp(&b.key))
    });
    items.extend(checkout_items);
}

fn scan_state_and_case_items(
    snapshot: &ScanSnapshot,
    eligibility: &HashMap<&str, String>,
    stop: &AtomicBool,
    items: &mut Vec<Item>,
) {
    let bug_state_dir = snapshot.state_dir.join(FOLDER);
    let known_case_ids: HashSet<&str> = snapshot.cases.iter().map(|case| case.id.as_str()).collect();
    let active_cache_name = expected_git_cache_name(&snapshot.repository);

    // 1. Orphaned per-case state dirs, broken cases backup, and git repository caches.
    if let Ok(entries) = std::fs::read_dir(&bug_state_dir) {
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if stop.load(Relaxed) {
                return;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else { continue };
            let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };

            if name == "cases.json.broken" && meta.is_file() {
                items.push(Item {
                    key: format!("state:{}", path.display()),
                    category: Category::Files,
                    title: "Corrupted reports backup".to_owned(),
                    detail: format!("cases.json.broken · {}", home_relative(&path)),
                    bytes: Some(meta.len()),
                    default_selected: true,
                    kind: ItemKind::StateFile { path, kind: StateFileKind::BrokenCasesFile },
                });
            } else if meta.is_dir() && is_bug_id(name) && !known_case_ids.contains(name) {
                let bytes = measure_dir(&path, stop);
                items.push(Item {
                    key: format!("state:{}", path.display()),
                    category: Category::Files,
                    title: format!("Orphaned report files ({name})"),
                    detail: format!("No matching report · {}", home_relative(&path)),
                    bytes,
                    default_selected: true,
                    kind: ItemKind::StateFile { path, kind: StateFileKind::OrphanedCaseDir },
                });
            } else if meta.is_dir() && name.ends_with(".git") && path.join("HEAD").is_file() {
                let is_active = name == active_cache_name;
                let repo_label = name.strip_suffix(".git").unwrap_or(name).replace("--", "/");
                let bytes = measure_dir(&path, stop);
                let (title, detail, kind, default_selected) = if is_active {
                    (
                        format!("Git cache for {repo_label}"),
                        "Shared clone cache · re-downloaded on next bug report".to_owned(),
                        StateFileKind::ActiveGitCache,
                        false,
                    )
                } else {
                    (
                        format!("Unused git cache for {repo_label}"),
                        "Repository no longer configured".to_owned(),
                        StateFileKind::UnusedGitCache,
                        true,
                    )
                };
                items.push(Item {
                    key: format!("state:{}", path.display()),
                    category: Category::Files,
                    title,
                    detail,
                    bytes,
                    default_selected,
                    kind: ItemKind::StateFile { path, kind },
                });
            }
        }
    }

    // 2. Old / finished case records and crash logs (unchecked by default except test crashes so
    //    users keep their report history and muted crash preferences unless they opt in).
    let mut eligible_cases: Vec<&Case> = snapshot
        .cases
        .iter()
        .filter(|case| eligibility.contains_key(case.id.as_str()))
        .collect();
    eligible_cases.sort_by_key(|case| (case.updated, case.id.as_str()));

    for case in eligible_cases {
        if stop.load(Relaxed) {
            return;
        }
        let reason = &eligibility[case.id.as_str()];
        let crash = snapshot.crashes.get(&case.id);
        let is_test = crash.is_some_and(CrashLog::is_test);
        let has_crash_log = crash.is_some();
        let bytes = case_record_bytes(&snapshot.state_dir, &case.id, stop);
        let title = single_line_summary(&case.title, 100);
        let title = if title.is_empty() { case.id.clone() } else { title };
        let what = if has_crash_log { "Report & crash log" } else { "Report history" };
        items.push(Item {
            key: format!("case:{}", case.id),
            category: Category::Files,
            title,
            detail: format!("{what} · {reason}"),
            bytes: (bytes > 0).then_some(bytes),
            default_selected: is_test,
            kind: ItemKind::CaseRecord {
                case_id: case.id.clone(),
                has_crash_log,
                is_test,
            },
        });
    }
}

/// Validates selected items against live state right before running cleanup.
pub fn build_plan(
    report: &Report,
    selected: &HashSet<String>,
    cases: &[Case],
    agents: &[AgentSnapshot],
    workspaces: &HashMap<String, WorkspaceDescriptor>,
    local_daemon: bool,
) -> Plan {
    let protection = Protection::from_data(cases, agents);
    let mut plan = Plan::default();

    // First collect all selected checkout paths (that are not active) so we know when archiving
    // a workspace or removing a project can safely use `force: true`.
    let mut deleting_checkout_paths: Vec<PathBuf> = Vec::new();
    for item in &report.items {
        if !selected.contains(&item.key) {
            continue;
        }
        if let ItemKind::Checkout { path, case_id, .. } = &item.kind {
            let case_active = case_id
                .as_deref()
                .is_some_and(|id| protection.active_cases.contains(id));
            if !case_active && !protection.is_path_active(path) {
                deleting_checkout_paths.push(path.clone());
            }
        }
    }
    let is_deleting_dir = |dir: &str| {
        !dir.is_empty()
            && deleting_checkout_paths
                .iter()
                .any(|path| paths_match(dir, path))
    };

    let mut removed_projects: HashSet<String> = HashSet::new();
    let mut archived_workspaces: HashSet<String> = HashSet::new();

    // Pass 1: projects.
    if local_daemon {
        for item in &report.items {
            if !selected.contains(&item.key) {
                continue;
            }
            let ItemKind::Project { project_id, path, workspace_ids, .. } = &item.kind else {
                continue;
            };
            let live_children: Vec<&WorkspaceDescriptor> = workspaces
                .values()
                .filter(|ws| {
                    ws.archiving_at.is_none()
                        && ws.project_id.as_deref() == Some(project_id.as_str())
                })
                .collect();
            let active = (!path.is_empty() && protection.is_path_active(Path::new(path)))
                || live_children.iter().any(|ws| protection.is_workspace_active(ws));
            if active {
                plan.skipped_active += 1;
                continue;
            }
            let force = live_children.is_empty()
                || live_children.iter().all(|ws| {
                    let dir = ws.workspace_directory.as_deref().unwrap_or_default();
                    dir.is_empty() || !Path::new(dir).exists() || is_deleting_dir(dir)
                });
            removed_projects.insert(project_id.clone());
            archived_workspaces.extend(workspace_ids.iter().cloned());
            archived_workspaces.extend(live_children.iter().map(|ws| ws.id.clone()));
            plan.daemon.remove_projects.push((project_id.clone(), force));
        }

        // Pass 2: workspaces.
        for item in &report.items {
            if !selected.contains(&item.key) {
                continue;
            }
            let ItemKind::Workspace { workspace_id, project_id, case_id, path, folder_missing } =
                &item.kind
            else {
                continue;
            };
            if project_id
                .as_deref()
                .is_some_and(|pid| removed_projects.contains(pid))
            {
                continue;
            }
            let Some(live_ws) = workspaces
                .get(workspace_id)
                .filter(|ws| ws.archiving_at.is_none())
            else {
                continue;
            };
            if protection.is_workspace_active(live_ws)
                || case_id
                    .as_deref()
                    .is_some_and(|id| protection.active_cases.contains(id))
            {
                plan.skipped_active += 1;
                continue;
            }
            let force = *folder_missing || is_deleting_dir(path);
            archived_workspaces.insert(workspace_id.clone());
            plan.daemon
                .archive_workspaces
                .push((workspace_id.clone(), force));
            if let Some(case_id) = case_id {
                plan.archived_case_workspaces.push(case_id.clone());
            }
        }

        // Pass 3: standalone agents.
        for item in &report.items {
            if !selected.contains(&item.key) {
                continue;
            }
            let ItemKind::Agent { agent_id, case_id, .. } = &item.kind else {
                continue;
            };
            let Some(live_agent) = agents
                .iter()
                .find(|agent| agent.id == *agent_id && agent.archived_at.is_none())
            else {
                continue;
            };
            if live_agent
                .workspace_id
                .as_deref()
                .is_some_and(|ws_id| archived_workspaces.contains(ws_id))
            {
                continue;
            }
            if protection.active_agents.contains(agent_id)
                || case_id
                    .as_deref()
                    .is_some_and(|id| protection.active_cases.contains(id))
            {
                plan.skipped_active += 1;
                continue;
            }
            plan.daemon.archive_agents.push(agent_id.clone());
        }
    }

    // Pass 4: disk checkouts, state files, and case records.
    for item in &report.items {
        if !selected.contains(&item.key) {
            continue;
        }
        match &item.kind {
            ItemKind::Checkout { path, case_id, .. } => {
                let case_active = case_id
                    .as_deref()
                    .is_some_and(|id| protection.active_cases.contains(id));
                if case_active || protection.is_path_active(path) {
                    plan.skipped_active += 1;
                    continue;
                }
                plan.disk
                    .checkouts
                    .push((path.clone(), case_id.clone(), item.bytes.unwrap_or(0)));
            }
            ItemKind::StateFile { path, kind } => {
                plan.disk
                    .state_paths
                    .push((path.clone(), *kind, item.bytes.unwrap_or(0)));
            }
            ItemKind::CaseRecord { case_id, .. } => {
                if protection.active_cases.contains(case_id) {
                    plan.skipped_active += 1;
                    continue;
                }
                plan.deleted_case_ids.push(case_id.clone());
                plan.disk
                    .forget_cases
                    .push((case_id.clone(), item.bytes.unwrap_or(0)));
            }
            ItemKind::Project { .. } | ItemKind::Workspace { .. } | ItemKind::Agent { .. } => {}
        }
    }

    plan
}

/// Executes the filesystem portion of a [`Plan`] on a background worker thread.
///
/// Re-verifies safety markers on every path immediately before removal so unrelated files or
/// symlinks are never deleted.
pub fn execute_disk(
    state_dir: &Path,
    task: &DiskTask,
    daemon_items: usize,
    deleted_cases: usize,
    cleared_case_workspaces: Vec<String>,
    skipped_active: usize,
) -> CleanOutcome {
    let bug_dir = state_dir.join(FOLDER);
    let mut outcome = CleanOutcome {
        cleared_case_workspaces,
        daemon_items,
        deleted_cases,
        skipped_active,
        ..CleanOutcome::default()
    };

    for (path, case_id, estimated_bytes) in &task.checkouts {
        match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Some(id) = case_id {
                    outcome.cleared_case_checkouts.push(id.clone());
                }
                continue;
            }
            Err(error) => {
                outcome
                    .errors
                    .push(format!("{}: {error}", home_relative(path)));
                continue;
            }
            Ok(meta) if !meta.is_dir() => {
                outcome.errors.push(format!(
                    "{} is not a bug checkout folder, so it stays",
                    home_relative(path)
                ));
                continue;
            }
            Ok(_) => {}
        }
        let verified = match case_id {
            Some(id) => workspace::is_own_checkout(path, id),
            None => is_bug_checkout_dir(path),
        };
        if !verified {
            outcome.errors.push(format!(
                "{} does not look like a TPUI bug checkout, so it stays",
                home_relative(path)
            ));
            continue;
        }
        match std::fs::remove_dir_all(path) {
            Ok(()) => {
                outcome.removed_disk_items += 1;
                outcome.freed_bytes = outcome.freed_bytes.saturating_add(*estimated_bytes);
                if let Some(id) = case_id {
                    outcome.cleared_case_checkouts.push(id.clone());
                }
            }
            Err(error) => {
                outcome
                    .errors
                    .push(format!("{}: {error}", home_relative(path)));
            }
        }
    }

    for (path, kind, estimated_bytes) in &task.state_paths {
        if path.parent() != Some(bug_dir.as_path()) {
            outcome.errors.push(format!(
                "{} is outside Bug Reports state, so it stays",
                home_relative(path)
            ));
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            continue;
        };
        let result = match kind {
            StateFileKind::BrokenCasesFile => {
                if meta.is_file() && path.file_name().is_some_and(|name| name == "cases.json.broken")
                {
                    std::fs::remove_file(path)
                } else {
                    continue;
                }
            }
            StateFileKind::OrphanedCaseDir => {
                if meta.is_dir()
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(is_bug_id)
                {
                    std::fs::remove_dir_all(path)
                } else {
                    continue;
                }
            }
            StateFileKind::UnusedGitCache | StateFileKind::ActiveGitCache => {
                if meta.is_dir()
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.ends_with(".git"))
                    && path.join("HEAD").is_file()
                {
                    std::fs::remove_dir_all(path)
                } else {
                    continue;
                }
            }
        };
        match result {
            Ok(()) => {
                outcome.removed_disk_items += 1;
                outcome.freed_bytes = outcome.freed_bytes.saturating_add(*estimated_bytes);
            }
            Err(error) => {
                outcome
                    .errors
                    .push(format!("{}: {error}", home_relative(path)));
            }
        }
    }

    for (case_id, estimated_bytes) in &task.forget_cases {
        crash::forget(state_dir, case_id);
        if is_bug_id(case_id) {
            let dir = bug_dir.join(case_id);
            if std::fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
        outcome.freed_bytes = outcome.freed_bytes.saturating_add(*estimated_bytes);
    }

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::github::Link;
    use super::super::prompts::{Confidence, Triage};
    use serde_json::json;

    const NOW: i64 = 1_800_000_000;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tpui-bug-housekeeping-{tag}-{}-{}",
            std::process::id(),
            crate::browser::new_uuid_v4()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_checkout(root: &Path, name: &str, payload_bytes: usize) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(dir.join("skills/tpui-bug-triage")).unwrap();
        std::fs::write(dir.join("skills/tpui-bug-triage/SKILL.md"), b"skill").unwrap();
        std::fs::write(dir.join("payload.bin"), vec![1u8; payload_bytes]).unwrap();
        dir
    }

    fn make_case(id: &str, stage: Stage, updated: i64) -> Case {
        Case {
            id: id.to_owned(),
            title: format!("Bug {id}"),
            stage,
            created: updated,
            updated,
            ..Case::default()
        }
    }

    fn make_ws(id: &str, project_id: &str, project_name: &str, dir: &Path) -> WorkspaceDescriptor {
        serde_json::from_value(json!({
            "id": id,
            "name": id,
            "projectId": project_id,
            "projectDisplayName": project_name,
            "workspaceDirectory": dir.to_string_lossy(),
        }))
        .unwrap()
    }

    fn make_project(id: &str, name: &str, root: &Path) -> ProjectDescriptor {
        ProjectDescriptor {
            project_id: id.to_owned(),
            project_display_name: name.to_owned(),
            project_root_path: root.to_string_lossy().into_owned(),
            ..Default::default()
        }
    }

    fn make_agent(id: &str, status: &str, ws_id: Option<&str>, cwd: &Path) -> AgentSnapshot {
        serde_json::from_value(json!({
            "id": id,
            "provider": "claude",
            "status": status,
            "cwd": cwd.to_string_lossy(),
            "workspaceId": ws_id,
            "title": format!("Agent {id}"),
        }))
        .unwrap()
    }

    #[test]
    fn validates_bug_ids_and_checkout_markers_across_components() {
        let dir = temp_root("markers");
        for id in ["tpui-0123456789abcdef", "paseo-0123456789abcdef", "tp-0123456789abcdef", "tpui-ugit-abcdef"] {
            assert!(is_bug_id(id), "{id} should be valid");
            let place = make_checkout(&dir, id, 16);
            assert!(workspace::is_own_checkout(&place, id));
            assert!(is_bug_checkout_dir(&place));
            let retry = make_checkout(&dir, &format!("{id}-2"), 16);
            assert!(workspace::is_own_checkout(&retry, id));
        }
        assert!(!is_bug_id("tpui-"));
        assert!(!is_bug_id("tpui-../escape"));
        assert!(!is_bug_id("other-123"));

        // Prefix collision must not match another bug ID.
        let other = make_checkout(&dir, "tpui-abcdef", 16);
        assert!(!workspace::is_own_checkout(&other, "tpui-abc"));

        // Unrelated directory without markers must be rejected.
        let random = dir.join("tpui-no-markers");
        std::fs::create_dir_all(&random).unwrap();
        assert!(!is_bug_checkout_dir(&random));

        // Symlink to a real checkout must never pass.
        #[cfg(unix)]
        {
            let target = make_checkout(&dir, "tpui-real", 16);
            let link = dir.join("tpui-link");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(!is_bug_checkout_dir(&link));
            assert!(!workspace::is_own_checkout(&link, "tpui-link"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_finds_orphans_legacy_projects_finished_cases_and_protects_active_work() {
        let base = temp_root("scan");
        let bugs_root = base.join("bugs");
        let state_dir = base.join("state");
        std::fs::create_dir_all(state_dir.join(FOLDER)).unwrap();
        std::fs::create_dir_all(state_dir.join(crash::FOLDER)).unwrap();

        // 1. Finished (merged PR) case with checkout + workspace under canonical triage project.
        let merged_dir = make_checkout(&bugs_root, "tpui-merged", 8192);
        let mut merged_case = make_case("tpui-merged", Stage::Done, NOW - 100);
        merged_case.place = merged_dir.clone();
        merged_case.workspace_id = Some("ws-merged".into());
        merged_case.pull_link = Some(Link { number: 42, url: "u".into(), state: LinkState::Merged });

        // 2. Open PR case (in review) — must be excluded from Scope::Finished, included in AllIdle.
        let open_pr_dir = make_checkout(&bugs_root, "tpui-openpr", 4096);
        let mut open_pr_case = make_case("tpui-openpr", Stage::Done, NOW - 2 * DAY_SECS);
        open_pr_case.place = open_pr_dir.clone();
        open_pr_case.workspace_id = Some("ws-openpr".into());
        open_pr_case.pull_link = Some(Link { number: 99, url: "u".into(), state: LinkState::Open });

        // 3. Running case — must NEVER appear in any scope.
        let active_dir = make_checkout(&bugs_root, "paseo-active", 4096);
        let mut active_case = make_case("paseo-active", Stage::Working, NOW);
        active_case.place = active_dir.clone();
        active_case.workspace_id = Some("ws-active".into());

        // 4. Legacy per-bug project for a finished daemon crash.
        let legacy_dir = make_checkout(&bugs_root, "paseo-legacy", 16384);
        let mut legacy_case = make_case("paseo-legacy", Stage::Done, NOW - 10 * DAY_SECS);
        legacy_case.place = legacy_dir.clone();
        legacy_case.workspace_id = Some("ws-legacy".into());
        legacy_case.triage = Some(Triage {
            verdict: Verdict::NoBug,
            confidence: Confidence::High,
            ..Default::default()
        });

        // 5. Orphaned checkout, orphaned state dir, cases.json.broken, unused + active git caches.
        let orphan_dir = make_checkout(&bugs_root, "tp-orphan", 12288);
        let orphan_state = state_dir.join(FOLDER).join("tpui-gone");
        std::fs::create_dir_all(&orphan_state).unwrap();
        std::fs::write(orphan_state.join("1.png"), vec![2u8; 512]).unwrap();
        std::fs::write(state_dir.join(FOLDER).join("cases.json.broken"), b"{bad").unwrap();
        let active_git = state_dir.join(FOLDER).join("maci0--turbopaseo.git");
        let unused_git = state_dir.join(FOLDER).join("old--repo.git");
        for git_dir in [&active_git, &unused_git] {
            std::fs::create_dir_all(git_dir).unwrap();
            std::fs::write(git_dir.join("HEAD"), b"ref: refs/heads/main\n").unwrap();
        }

        // Projects & workspaces.
        let mut projects = HashMap::new();
        projects.insert("p-triage".into(), make_project("p-triage", TRIAGE_PROJECT_NAME, &bugs_root));
        projects.insert("p-legacy".into(), make_project("p-legacy", "paseo-legacy", &legacy_dir));
        let empty_projects = vec![make_project("p-empty-old", "TPUI Crash Triage", &bugs_root)];

        let mut workspaces = HashMap::new();
        workspaces.insert("ws-merged".into(), make_ws("ws-merged", "p-triage", TRIAGE_PROJECT_NAME, &merged_dir));
        workspaces.insert("ws-openpr".into(), make_ws("ws-openpr", "p-triage", TRIAGE_PROJECT_NAME, &open_pr_dir));
        workspaces.insert("ws-active".into(), make_ws("ws-active", "p-triage", TRIAGE_PROJECT_NAME, &active_dir));
        workspaces.insert("ws-legacy".into(), make_ws("ws-legacy", "p-legacy", "paseo-legacy", &legacy_dir));
        workspaces.insert(
            "ws-orphan".into(),
            make_ws("ws-orphan", "p-triage", TRIAGE_PROJECT_NAME, &bugs_root.join("tpui-missing-dir")),
        );

        let agents = vec![
            make_agent("a-active", "running", Some("ws-active"), &active_dir),
            make_agent("a-orphan", "idle", None, &orphan_dir),
        ];

        let snapshot = ScanSnapshot {
            cases: vec![merged_case, open_pr_case, active_case, legacy_case],
            crashes: HashMap::new(),
            projects,
            empty_projects,
            workspaces,
            agents,
            root: bugs_root.clone(),
            state_dir: state_dir.clone(),
            repository: "maci0/turbopaseo".into(),
            local_daemon: true,
            now: NOW,
        };

        let stop = AtomicBool::new(false);
        let finished = scan(&snapshot, Scope::Finished, &stop);
        let keys: HashSet<String> = finished.items.iter().map(|item| item.key.clone()).collect();

        // Expected in Scope::Finished:
        assert!(keys.contains("project:p-legacy"), "legacy per-bug project");
        assert!(keys.contains("project:p-empty-old"), "empty legacy triage project");
        assert!(keys.contains("workspace:ws-merged"), "merged PR workspace");
        assert!(keys.contains("workspace:ws-orphan"), "orphaned workspace");
        assert!(!keys.contains("workspace:ws-legacy"), "covered by p-legacy project");
        assert!(keys.contains("agent:a-orphan"), "standalone orphan bug agent");
        assert!(keys.contains(&format!("checkout:{}", merged_dir.display())));
        assert!(keys.contains(&format!("checkout:{}", legacy_dir.display())));
        assert!(keys.contains(&format!("checkout:{}", orphan_dir.display())));
        assert!(keys.contains(&format!("state:{}", orphan_state.display())));
        assert!(keys.contains(&format!("state:{}", unused_git.display())));
        assert!(keys.contains(&format!("state:{}", active_git.display())));

        // Protected / excluded in Scope::Finished:
        assert!(!keys.contains("workspace:ws-active"));
        assert!(!keys.contains("agent:a-active"));
        assert!(!keys.contains(&format!("checkout:{}", active_dir.display())));
        assert!(!keys.contains("workspace:ws-openpr"));
        assert!(!keys.contains(&format!("checkout:{}", open_pr_dir.display())));

        // Default selection checks safe clutter, leaves history records and active git cache off.
        let defaults = finished.default_selection();
        assert!(defaults.contains("project:p-legacy"));
        assert!(defaults.contains("workspace:ws-merged"));
        assert!(defaults.contains(&format!("checkout:{}", merged_dir.display())));
        assert!(defaults.contains(&format!("state:{}", unused_git.display())));
        assert!(!defaults.contains(&format!("state:{}", active_git.display())));
        assert!(!defaults.contains("case:tpui-merged"));

        // Scope::AllIdle includes open-PR case, still protects active running case.
        let all_idle = scan(&snapshot, Scope::AllIdle, &stop);
        let idle_keys: HashSet<String> = all_idle.items.iter().map(|item| item.key.clone()).collect();
        assert!(idle_keys.contains("workspace:ws-openpr"));
        assert!(idle_keys.contains(&format!("checkout:{}", open_pr_dir.display())));
        assert!(!idle_keys.contains("workspace:ws-active"));
        assert!(!idle_keys.contains(&format!("checkout:{}", active_dir.display())));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn build_plan_skips_items_that_became_active_after_scan_and_executes_disk_safely() {
        let base = temp_root("exec");
        let bugs_root = base.join("bugs");
        let state_dir = base.join("state");
        std::fs::create_dir_all(state_dir.join(FOLDER)).unwrap();
        std::fs::create_dir_all(state_dir.join(crash::FOLDER)).unwrap();

        let dir_a = make_checkout(&bugs_root, "tpui-aaaa", 4096);
        let dir_b = make_checkout(&bugs_root, "paseo-bbbb", 4096);
        let mut case_a = make_case("tpui-aaaa", Stage::Done, NOW - 100);
        case_a.place = dir_a.clone();
        case_a.workspace_id = Some("ws-a".into());
        let mut case_b = make_case("paseo-bbbb", Stage::Done, NOW - 100);
        case_b.place = dir_b.clone();
        case_b.workspace_id = Some("ws-b".into());

        // Crash log + state folder for case_b.
        let crash_file = state_dir.join(crash::FOLDER).join("paseo-bbbb.json");
        std::fs::write(&crash_file, b"{}").unwrap();
        let case_state = state_dir.join(FOLDER).join("paseo-bbbb");
        std::fs::create_dir_all(&case_state).unwrap();
        std::fs::write(case_state.join("1.png"), b"png").unwrap();

        let mut workspaces = HashMap::new();
        workspaces.insert("ws-a".into(), make_ws("ws-a", "p", TRIAGE_PROJECT_NAME, &dir_a));
        workspaces.insert("ws-b".into(), make_ws("ws-b", "p", TRIAGE_PROJECT_NAME, &dir_b));

        let snapshot = ScanSnapshot {
            cases: vec![case_a.clone(), case_b.clone()],
            crashes: HashMap::from([(
                "paseo-bbbb".into(),
                CrashLog { message: "boom".into(), ..Default::default() },
            )]),
            projects: HashMap::from([("p".into(), make_project("p", TRIAGE_PROJECT_NAME, &bugs_root))]),
            empty_projects: Vec::new(),
            workspaces: workspaces.clone(),
            agents: Vec::new(),
            root: bugs_root.clone(),
            state_dir: state_dir.clone(),
            repository: "maci0/turbopaseo".into(),
            local_daemon: true,
            now: NOW,
        };
        let report = scan(&snapshot, Scope::Finished, &AtomicBool::new(false));
        let mut selected: HashSet<String> = report.items.iter().map(|item| item.key.clone()).collect();
        selected.insert("case:paseo-bbbb".into());

        // Suppose case_a started running AFTER the scan!
        let mut live_case_a = case_a;
        live_case_a.stage = Stage::Working;
        let live_agents = vec![make_agent("ag-a", "running", Some("ws-a"), &dir_a)];

        let plan = build_plan(
            &report,
            &selected,
            &[live_case_a, case_b],
            &live_agents,
            &workspaces,
            true,
        );
        assert!(plan.skipped_active >= 2, "workspace and checkout for active case_a must be skipped");
        assert_eq!(plan.daemon.archive_workspaces, vec![("ws-b".into(), true)]);
        assert_eq!(plan.deleted_case_ids, vec!["paseo-bbbb".to_owned()]);
        assert_eq!(plan.disk.checkouts.len(), 1);
        assert_eq!(plan.disk.checkouts[0].0, dir_b);

        let outcome = execute_disk(
            &state_dir,
            &plan.disk,
            plan.daemon.count(),
            plan.deleted_case_ids.len(),
            plan.archived_case_workspaces,
            plan.skipped_active,
        );
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert!(dir_a.exists(), "active checkout must stay");
        assert!(!dir_b.exists(), "selected finished checkout must be deleted");
        assert!(!crash_file.exists(), "crash log must be deleted");
        assert!(!case_state.exists(), "per-case state dir must be deleted");
        assert!(outcome.freed_bytes > 0);

        let _ = std::fs::remove_dir_all(&base);
    }
}
