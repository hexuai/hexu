//! Organizes Bug Reports workspaces under a single Paseo project named
//! "TurboPaseo Bug Triage", with one workspace per bug case inside that project.

use super::Case;
use super::prompts::one_line;
use crate::protocol::{ProjectDescriptor, WorkspaceDescriptor};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Canonical Paseo project name for all Bug Reports / Crash Triage workspaces.
pub const TRIAGE_PROJECT_NAME: &str = "TurboPaseo Bug Triage";

/// Older project names recognized and renamed in place instead of creating a duplicate project.
const LEGACY_TRIAGE_PROJECT_NAMES: [&str; 2] = ["TPUI Bug Triage", "TPUI Crash Triage"];

/// Whether `name` is one of the older Bug Reports project names.
pub fn is_legacy_triage_project_name(name: &str) -> bool {
    let trimmed = name.trim();
    LEGACY_TRIAGE_PROJECT_NAMES
        .iter()
        .any(|legacy| trimmed.eq_ignore_ascii_case(legacy))
}

/// Whether `name` is the canonical or legacy Bug Reports project name.
pub fn is_triage_project_name(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case(TRIAGE_PROJECT_NAME) || is_legacy_triage_project_name(name)
}

/// Whether `id` is a valid TPUI / Paseo / `tp` CLI bug or crash identifier with no path separators.
pub fn is_bug_id(id: &str) -> bool {
    let rest = id
        .strip_prefix("tpui-")
        .or_else(|| id.strip_prefix("paseo-"))
        .or_else(|| id.strip_prefix("tp-"));
    rest.is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    })
}

/// Read-only view of the daemon's current projects and workspaces.
pub struct WorkspaceCatalog<'a> {
    pub projects: &'a HashMap<String, ProjectDescriptor>,
    pub empty_projects: &'a [ProjectDescriptor],
    pub workspaces: &'a HashMap<String, WorkspaceDescriptor>,
}

impl<'a> WorkspaceCatalog<'a> {
    pub const fn new(
        projects: &'a HashMap<String, ProjectDescriptor>,
        empty_projects: &'a [ProjectDescriptor],
        workspaces: &'a HashMap<String, WorkspaceDescriptor>,
    ) -> Self {
        Self { projects, empty_projects, workspaces }
    }
}

/// Candidate project record normalized across `projects`, `empty_projects`, and `workspaces`.
struct ProjectEntry<'a> {
    id: &'a str,
    name: &'a str,
    root: &'a str,
}

fn known_projects<'a>(catalog: &'a WorkspaceCatalog<'a>) -> Vec<ProjectEntry<'a>> {
    let mut by_id: HashMap<&'a str, ProjectEntry<'a>> = HashMap::new();
    for project in catalog.projects.values().chain(catalog.empty_projects.iter()) {
        if project.project_id.is_empty() {
            continue;
        }
        by_id.entry(project.project_id.as_str()).or_insert(ProjectEntry {
            id: project.project_id.as_str(),
            name: project.effective_name(),
            root: project.project_root_path.as_str(),
        });
    }
    for workspace in catalog.workspaces.values() {
        let Some(id) = workspace.project_id.as_deref().filter(|id| !id.is_empty()) else { continue };
        by_id.entry(id).or_insert(ProjectEntry {
            id,
            name: workspace.effective_project_name(),
            root: workspace.project_root_path.as_deref().unwrap_or_default(),
        });
    }
    let mut entries: Vec<ProjectEntry<'a>> = by_id.into_values().collect();
    entries.sort_by_key(|entry| entry.id);
    entries
}

/// Finds an existing project to host Bug Reports workspaces.
///
/// Returns `(project_id, needs_rename)` where `needs_rename` is true when the project should be
/// renamed to [`TRIAGE_PROJECT_NAME`] before creating new workspaces.
pub fn find_triage_project(
    catalog: &WorkspaceCatalog<'_>,
    root: &Path,
    rename_failed: &HashSet<String>,
) -> Option<(String, bool)> {
    let entries = known_projects(catalog);
    let needs_rename = |entry: &ProjectEntry<'_>| {
        entry.name.trim() != TRIAGE_PROJECT_NAME && !rename_failed.contains(entry.id)
    };
    // 1. Existing project already named "TurboPaseo Bug Triage" (exact match first, then case-insensitive).
    if let Some(entry) = entries.iter().find(|entry| entry.name.trim() == TRIAGE_PROJECT_NAME) {
        return Some((entry.id.to_owned(), false));
    }
    if let Some(entry) = entries.iter().find(|entry| entry.name.trim().eq_ignore_ascii_case(TRIAGE_PROJECT_NAME)) {
        return Some((entry.id.to_owned(), needs_rename(entry)));
    }
    // 2. Existing project using a legacy bug triage name: reuse and rename in place.
    if let Some(entry) = entries.iter().find(|entry| {
        let name = entry.name.trim();
        LEGACY_TRIAGE_PROJECT_NAMES.iter().any(|legacy| name.eq_ignore_ascii_case(legacy))
    }) {
        return Some((entry.id.to_owned(), needs_rename(entry)));
    }
    // 3. Existing project rooted at the configured bug reports directory.
    if !root.as_os_str().is_empty()
        && let Some(entry) = entries.iter().find(|entry| !entry.root.is_empty() && paths_match(entry.root, root))
    {
        return Some((entry.id.to_owned(), needs_rename(entry)));
    }
    None
}

/// Finds an active workspace for `case` inside `project_id` whose directory matches `case.place`.
pub fn find_case_workspace(
    catalog: &WorkspaceCatalog<'_>,
    case: &Case,
    project_id: &str,
) -> Option<String> {
    if case.place.as_os_str().is_empty() {
        return None;
    }
    let matches_case = |workspace: &WorkspaceDescriptor| {
        workspace.archiving_at.is_none()
            && workspace.project_id.as_deref() == Some(project_id)
            && workspace
                .workspace_directory
                .as_deref()
                .is_some_and(|dir| paths_match(dir, &case.place))
    };
    if let Some(ws_id) = case.workspace_id.as_deref()
        && let Some(workspace) = catalog.workspaces.get(ws_id)
        && matches_case(workspace)
    {
        return Some(ws_id.to_owned());
    }
    let mut matching: Vec<&str> = catalog
        .workspaces
        .values()
        .filter(|workspace| matches_case(workspace))
        .map(|workspace| workspace.id.as_str())
        .collect();
    matching.sort_unstable();
    matching.first().map(|id| (*id).to_owned())
}

/// Returns all active (non-archiving) workspace IDs linked to `case` by ID or checkout directory.
pub fn case_workspace_ids(catalog: &WorkspaceCatalog<'_>, case: &Case) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(ws_id) = case.workspace_id.as_deref()
        && let Some(workspace) = catalog.workspaces.get(ws_id)
        && workspace.archiving_at.is_none()
    {
        ids.push(ws_id.to_owned());
    }
    if !case.place.as_os_str().is_empty() {
        for workspace in catalog.workspaces.values() {
            if workspace.archiving_at.is_some() {
                continue;
            }
            if workspace
                .workspace_directory
                .as_deref()
                .is_some_and(|dir| paths_match(dir, &case.place))
                && !ids.iter().any(|existing| existing == &workspace.id)
            {
                ids.push(workspace.id.clone());
            }
        }
    }
    ids.sort_unstable();
    ids
}

/// Concise per-bug workspace title inside the "TurboPaseo Bug Triage" project.
pub fn workspace_title(case: &Case) -> String {
    let title = one_line(&case.title, 80);
    match (&case.issue_link, title.is_empty()) {
        (Some(issue), false) => one_line(&format!("#{} {title}", issue.number), 80),
        (Some(issue), true) => format!("#{} {}", issue.number, case.id),
        (None, false) => title,
        (None, true) => case.id.clone(),
    }
}

/// Whether `place` is a real (non-symlink) directory with TPUI bug checkout markers.
fn has_checkout_markers(place: &Path) -> bool {
    std::fs::symlink_metadata(place).is_ok_and(|data| data.is_dir())
        && (place.join("skills/tpui-bug-triage/SKILL.md").is_file()
            || (place.join("report.md").is_file() && place.join("source").is_dir()))
}

/// Whether `place` is a real TPUI bug checkout directory for `id` (never a symlink).
pub fn is_own_checkout(place: &Path, id: &str) -> bool {
    is_bug_id(id)
        && place.file_name().is_some_and(|name| {
            let name = name.to_string_lossy();
            name == id
                || name.strip_prefix(id).is_some_and(|tail| {
                    tail.starts_with('-')
                        && tail.len() > 1
                        && tail[1..].bytes().all(|byte| byte.is_ascii_digit())
                })
        })
        && has_checkout_markers(place)
}

/// Whether `place` is any real TPUI bug checkout directory (never a symlink).
pub fn is_bug_checkout_dir(place: &Path) -> bool {
    place.file_name().and_then(|name| name.to_str()).is_some_and(is_bug_id)
        && has_checkout_markers(place)
}

fn normalize_path(path: &str) -> String {
    let trimmed = path.trim();
    let stripped = trimmed.trim_end_matches(['/', '\\']);
    if stripped.is_empty() && !trimmed.is_empty() {
        trimmed.to_owned()
    } else {
        stripped.to_owned()
    }
}

pub(crate) fn paths_match(daemon_path: &str, local_path: &Path) -> bool {
    if normalize_path(daemon_path) == normalize_path(&local_path.to_string_lossy()) {
        return true;
    }
    match (std::fs::canonicalize(daemon_path), std::fs::canonicalize(local_path)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Whether `path` is a strict descendant of `root` (never equal to `root` itself).
pub(crate) fn is_strictly_inside_root(path: &str, root: &Path) -> bool {
    if path.trim().is_empty() || root.as_os_str().is_empty() {
        return false;
    }
    let norm_path = normalize_path(path);
    let norm_root = normalize_path(&root.to_string_lossy());
    if norm_path != norm_root {
        let candidate = Path::new(&norm_path);
        let root_path = Path::new(&norm_root);
        if candidate.starts_with(root_path) {
            return true;
        }
    }
    match (std::fs::canonicalize(path), std::fs::canonicalize(root)) {
        (Ok(left), Ok(right)) => left != right && left.starts_with(&right),
        _ => false,
    }
}
