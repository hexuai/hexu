use crossbeam_channel::{Receiver, TryRecvError};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use url::Url;

const ROOTS: &[&str] = &[
    ".agents/skills",
    ".agent/skills",
    ".codex/skills",
    ".claude/skills",
    ".gemini/skills",
    ".config/opencode/skills",
    ".config/opencode/skill",
    ".opencode/skills",
    ".opencode/skill",
    ".cursor/skills",
    ".github/skills",
    ".windsurf/skills",
    ".kiro/skills",
    ".copilot/skills",
];

#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    pub source: String,
    pub source_type: String,
    pub source_url: String,
    pub updated_at: String,
    skill_path: String,
    skill_folder_hash: String,
    source_base_url: String,
    well_known_digest: String,
    #[serde(alias = "ref")]
    source_ref: String,
}

impl Source {
    pub fn url(&self) -> Option<Url> {
        https_url(&self.source_url)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Local,
    Unsupported,
    Unchecked,
    Current,
    Update,
    Unavailable,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Unsupported => "Update check unavailable",
            Self::Unchecked => "Not checked",
            Self::Current => "Up to date",
            Self::Update => "Update available",
            Self::Unavailable => "Couldn’t verify",
        }
    }
}

pub struct Skill {
    pub name: String,
    pub description: String,
    pub version: String,
    pub file: PathBuf,
    pub locations: Vec<(PathBuf, bool)>,
    pub source: Option<Source>,
    pub status: Status,
    pub update: Option<Update>,
}

#[derive(Clone)]
pub struct Update {
    pub name: String,
    tracked: Source,
    directory: PathBuf,
    file: PathBuf,
    project: bool,
}

impl Update {
    pub fn source(&self) -> &str {
        &self.tracked.source
    }

    pub fn scope(&self) -> &'static str {
        if self.project { "workspace" } else { "user" }
    }
}

pub const CLI_VERSION: &str = "1.12.1";

#[derive(Clone)]
pub struct BrokenLink {
    pub path: PathBuf,
    pub target: PathBuf,
    parent: PathBuf,
}

#[derive(Clone)]
pub enum Action {
    Update(Update),
    Unlink(BrokenLink),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Updates,
    Hygiene,
}

#[derive(Default)]
pub struct Inventory {
    pub skills: Vec<Skill>,
    pub warnings: Vec<String>,
    pub broken_links: Vec<BrokenLink>,
    pub unmatched: Vec<(String, PathBuf)>,
    pub duplicates: Vec<String>,
    pub notice: Option<String>,
}

impl Inventory {
    pub fn update_count(&self) -> usize {
        self.skills
            .iter()
            .filter(|skill| skill.status == Status::Update)
            .count()
    }
}

#[derive(Default)]
pub struct Library {
    pub inventory: Inventory,
    pub query: String,
    pub filter: Filter,
    pub recent_first: bool,
    pub pending: Option<Action>,
    pub usage: HashMap<PathBuf, String>,
    usage_loaded: bool,
    workspace: Option<PathBuf>,
    result: Option<Receiver<Inventory>>,
    loaded: bool,
    pub checking: bool,
    pub applying: bool,
}

impl Library {
    pub fn busy(&self) -> bool {
        self.result.is_some()
    }

    pub fn sync(&mut self, ctx: &egui::Context, workspace: Option<PathBuf>) {
        if let Some(result) = &self.result {
            match result.try_recv() {
                Ok(inventory) => {
                    self.inventory = inventory;
                    self.result = None;
                    self.applying = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.inventory
                        .warnings
                        .push("The skills scan did not finish.".into());
                    self.result = None;
                    self.applying = false;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if !self.applying && (!self.loaded || self.workspace != workspace) {
            self.pending = None;
            self.workspace = workspace;
            self.inventory = Inventory::default();
            self.refresh(ctx, false);
        }
    }

    pub fn refresh(&mut self, ctx: &egui::Context, check: bool) {
        self.start(ctx, check, None);
    }

    pub fn apply(&mut self, ctx: &egui::Context, action: Action) {
        if !self.busy() {
            self.start(ctx, true, Some(action));
        }
    }

    pub fn load_usage(&mut self) {
        if !self.usage_loaded {
            self.usage = crate::session::recall("skills/observed-usage").unwrap_or_default();
            self.usage_loaded = true;
        }
    }

    pub fn observe_read(&mut self, path: &Path, timestamp: &str) -> bool {
        if !path.is_absolute()
            || path.file_name().and_then(|name| name.to_str()) != Some("SKILL.md")
        {
            return false;
        }
        let (Ok(path), Ok(observed_at)) =
            (path.canonicalize(), timestamp.parse::<jiff::Timestamp>())
        else {
            return false;
        };
        self.load_usage();
        if self
            .usage
            .get(&path)
            .and_then(|previous| previous.parse::<jiff::Timestamp>().ok())
            .is_some_and(|previous| previous >= observed_at)
        {
            return false;
        }
        self.usage.insert(path, timestamp.to_owned());
        true
    }

    fn start(&mut self, ctx: &egui::Context, check: bool, action: Option<Action>) {
        self.loaded = true;
        self.checking = check;
        self.applying = action.is_some();
        let workspace = self.workspace.clone();
        let ctx = ctx.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.result = Some(rx);
        std::thread::spawn(move || {
            let notice = action.as_ref().map(apply_action);
            let mut inventory = scan(workspace.as_deref());
            if check && !matches!(action, Some(Action::Unlink(_))) {
                check_updates(&mut inventory.skills);
            }
            inventory.notice = notice;
            let _ = tx.send(inventory);
            ctx.request_repaint();
        });
    }
}

fn apply_action(action: &Action) -> String {
    match action {
        Action::Unlink(link) => match unlink(link) {
            Ok(()) => format!("Removed broken link {}", link.path.display()),
            Err(error) => format!("Couldn’t remove {} · {error}", link.path.display()),
        },
        Action::Update(update) => run_update(update),
    }
}

fn broken_link(path: &Path) -> Option<BrokenLink> {
    let target = fs::read_link(path).ok()?;
    if fs::metadata(path).err()?.kind() != io::ErrorKind::NotFound {
        return None;
    }
    Some(BrokenLink {
        path: path.to_owned(),
        target,
        parent: path.parent()?.canonicalize().ok()?,
    })
}

fn unlink(link: &BrokenLink) -> io::Result<()> {
    let Some(current) = broken_link(&link.path) else {
        return Err(io::Error::other("The link is no longer broken."));
    };
    if current.parent != link.parent || current.target != link.target {
        return Err(io::Error::other(
            "The link changed. Rescan to review it again.",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        if fs::symlink_metadata(&link.path)?
            .file_type()
            .is_symlink_dir()
        {
            return fs::remove_dir(&link.path);
        }
    }
    fs::remove_file(&link.path)
}

fn run_update(update: &Update) -> String {
    let mut warnings = Vec::new();
    let lock = read_lock(
        &update.directory.join(if update.project {
            "skills-lock.json"
        } else {
            ".agents/.skill-lock.json"
        }),
        &mut warnings,
    );
    if !lock
        .get(&update.name)
        .is_some_and(|source| *source == update.tracked)
        || managed_file(&update.directory, &update.name).as_ref() != Some(&update.file)
    {
        return "The tracked source changed. Rescan before updating.".into();
    }
    let scope = if update.project {
        "--project"
    } else {
        "--global"
    };
    let args = ["update", scope, "--yes", "--json", &update.name];
    let run = |command: &mut Command| {
        command
            .args(args)
            .current_dir(&update.directory)
            .stdin(Stdio::null())
            .output()
    };
    let output = run(&mut Command::new("skills")).or_else(|error| {
        if error.kind() != io::ErrorKind::NotFound {
            return Err(error);
        }
        #[cfg(windows)]
        let executable = "npx.cmd";
        #[cfg(not(windows))]
        let executable = "npx";
        let package = format!("--package=skills@{CLI_VERSION}");
        run(Command::new(executable).args(["--yes", &package, "--", "skills"]))
    });
    match output {
        Ok(output) => {
            let report = serde_json::from_slice::<Vec<Value>>(&output.stdout).unwrap_or_default();
            let row = report
                .iter()
                .find(|row| row["name"].as_str() == Some(&update.name))
                .or_else(|| report.first());
            match row.and_then(|row| row["status"].as_str()) {
                Some("updated") => format!("Updated {}", update.name),
                Some("up_to_date") => format!("{} is up to date", update.name),
                _ => {
                    let detail = row
                        .and_then(|row| row["error"].as_str().or(row["reason"].as_str()))
                        .map(str::to_owned)
                        .unwrap_or_else(|| String::from_utf8_lossy(&output.stderr).into_owned());
                    let detail: String = detail.trim().chars().take(500).collect();
                    if detail.is_empty() {
                        format!(
                            "No update was reported for {} ({})",
                            update.name, output.status
                        )
                    } else {
                        format!("{} · {detail}", update.name)
                    }
                }
            }
        }
        Err(error) => format!("Couldn’t start the skills manager · {error}"),
    }
}

fn read_limited(path: &Path, bytes: u64) -> io::Result<String> {
    let mut text = String::new();
    fs::File::open(path)?
        .take(bytes)
        .read_to_string(&mut text)?;
    Ok(text)
}

fn read_lock(path: &Path, warnings: &mut Vec<String>) -> HashMap<String, Source> {
    #[derive(Deserialize)]
    struct Lock {
        skills: HashMap<String, Value>,
    }
    let raw = match read_limited(path, 4 * 1024 * 1024) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return HashMap::new(),
        Err(error) => {
            warnings.push(format!("{} · {error}", path.display()));
            return HashMap::new();
        }
    };
    match serde_json::from_str::<Lock>(&raw) {
        Ok(lock) => lock
            .skills
            .into_iter()
            .filter_map(|(name, value)| {
                serde_json::from_value(value)
                    .ok()
                    .map(|source| (name, source))
            })
            .collect(),
        Err(error) => {
            warnings.push(format!("{} · {error}", path.display()));
            HashMap::new()
        }
    }
}

fn managed_file(directory: &Path, name: &str) -> Option<PathBuf> {
    directory
        .join(".agents/skills")
        .join(name)
        .join("SKILL.md")
        .canonicalize()
        .ok()
}

fn scan(workspace: Option<&Path>) -> Inventory {
    let mut inventory = Inventory::default();
    let home = std::env::home_dir();
    let codex = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".codex")));
    let user_lock = home
        .as_ref()
        .map(|home| {
            read_lock(
                &home.join(".agents/.skill-lock.json"),
                &mut inventory.warnings,
            )
        })
        .unwrap_or_default();
    let project_lock = workspace
        .map(|dir| read_lock(&dir.join("skills-lock.json"), &mut inventory.warnings))
        .unwrap_or_default();
    let mut roots = BTreeMap::new();
    for (base, project) in home
        .as_deref()
        .map(|home| (home, false))
        .into_iter()
        .chain(workspace.map(|dir| (dir, true)))
    {
        for root in ROOTS {
            roots.insert(base.join(root), project);
        }
    }
    if let Some(home) = &home {
        for root in [
            ".gemini/config/skills",
            ".gemini/antigravity/skills",
            ".gemini/antigravity-cli/skills",
        ] {
            roots.insert(home.join(root), false);
        }
    }
    if let Some(codex) = codex {
        roots.insert(codex.join("skills"), false);
        roots.insert(codex.join("skills/.system"), false);
    }
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
        let config = PathBuf::from(config);
        roots.insert(config.join("opencode/skills"), false);
        roots.insert(config.join("opencode/skill"), false);
    }

    let mut installed: BTreeMap<PathBuf, Skill> = BTreeMap::new();
    let mut seen = HashSet::new();
    for (root, project) in roots {
        let mut locations = Vec::new();
        skill_files(&root, 6, &mut locations, &mut inventory);
        for (location, file) in locations {
            let id = location
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let lock = if project { &project_lock } else { &user_lock };
            let source = lock.get(&id);
            if source.is_some() {
                seen.insert((project, id.clone()));
            }
            let skill = installed.entry(file.clone()).or_insert_with(|| {
                let raw = read_limited(&file, 32 * 1024).unwrap_or_default();
                let metadata = frontmatter(&raw);
                Skill {
                    name: metadata
                        .get("name")
                        .filter(|name| !name.is_empty())
                        .cloned()
                        .unwrap_or_else(|| id.clone()),
                    description: metadata.get("description").cloned().unwrap_or_default(),
                    version: metadata.get("version").cloned().unwrap_or_default(),
                    file,
                    locations: Vec::new(),
                    source: None,
                    status: Status::Local,
                    update: None,
                }
            });
            skill.locations.push((location, project));
            if let Some(source) = source {
                let directory = if project { workspace } else { home.as_deref() };
                if skill.update.is_none()
                    && let Some(directory) = directory
                    && !id.starts_with('-')
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                    && !source.source.is_empty()
                    && managed_file(directory, &id).as_ref() == Some(&skill.file)
                {
                    skill.update = Some(Update {
                        name: id,
                        tracked: source.clone(),
                        directory: directory.to_owned(),
                        file: skill.file.clone(),
                        project,
                    });
                    skill.source = Some(source.clone());
                } else if skill.source.is_none() {
                    skill.source = Some(source.clone());
                }
            }
        }
    }
    for (remaining, root, project, lockfile) in [
        (
            user_lock,
            home.as_deref(),
            false,
            ".agents/.skill-lock.json",
        ),
        (project_lock, workspace, true, "skills-lock.json"),
    ] {
        if let Some(root) = root {
            let path = root.join(lockfile);
            inventory.unmatched.extend(
                remaining
                    .into_keys()
                    .filter(|name| !seen.contains(&(project, name.clone())))
                    .map(|name| (name, path.clone())),
            );
        }
    }
    inventory.unmatched.sort();
    inventory.broken_links.sort_by(|a, b| a.path.cmp(&b.path));
    inventory.broken_links.dedup_by(|a, b| a.path == b.path);
    inventory.skills = installed.into_values().collect();
    for skill in &mut inventory.skills {
        skill.status = match skill.source.as_ref() {
            None => Status::Local,
            Some(source) if target(source).is_some() => Status::Unchecked,
            Some(_) => Status::Unsupported,
        };
    }
    inventory
        .skills
        .sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.file.cmp(&b.file)));
    for pair in inventory.skills.windows(2) {
        if pair[0].name == pair[1].name && inventory.duplicates.last() != Some(&pair[0].name) {
            inventory.duplicates.push(pair[0].name.clone());
        }
    }
    inventory
}

fn skill_files(
    root: &Path,
    depth: u8,
    files: &mut Vec<(PathBuf, PathBuf)>,
    inventory: &mut Inventory,
) {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            inventory
                .warnings
                .push(format!("{} · {error}", root.display()));
            return;
        }
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let location = entry.path();
        if let Ok(file) = location.join("SKILL.md").canonicalize()
            && file.is_file()
        {
            files.push((location, file));
        } else if depth > 0 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            skill_files(&location, depth - 1, files, inventory);
        } else if let Some(link) = broken_link(&location) {
            inventory.broken_links.push(link);
        }
    }
}

fn frontmatter(text: &str) -> HashMap<&str, String> {
    let mut fields = HashMap::new();
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().map(str::trim) != Some("---") {
        return fields;
    }
    let mut current = None;
    let mut metadata = false;
    for line in lines.take_while(|line| line.trim() != "---") {
        if line.starts_with(char::is_whitespace) {
            if let Some(value) = current.and_then(|key| fields.get_mut(key)) {
                let value: &mut String = value;
                if !value.is_empty() {
                    value.push(' ');
                }
                value.push_str(line.trim());
            } else if metadata && let Some(version) = line.trim().strip_prefix("version:") {
                fields
                    .entry("version")
                    .or_insert_with(|| version.trim().trim_matches(['"', '\'']).to_owned());
            }
            continue;
        }
        current = None;
        metadata = line.trim_end() == "metadata:";
        if let Some((key, value)) = line.split_once(':')
            && matches!(key, "name" | "description" | "version")
        {
            let value = value.trim();
            let block = matches!(value, ">" | ">-" | ">+" | "|" | "|-" | "|+");
            fields.insert(
                key,
                if block {
                    String::new()
                } else {
                    value.trim_matches(['"', '\'']).to_owned()
                },
            );
            if block || value.is_empty() {
                current = Some(key);
            }
        }
    }
    fields
}

fn https_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none())
    .then_some(url)
}

fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

enum Target<'a> {
    Github {
        endpoint: String,
        folder: &'a str,
        installed: &'a str,
    },
    Index {
        base: Url,
        installed: &'a str,
    },
}

fn target(source: &Source) -> Option<Target<'_>> {
    match source.source_type.as_str() {
        "github" if is_hex(&source.skill_folder_hash, 40) => {
            let (owner, repo) = source.source.split_once('/')?;
            let valid = |part: &str| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
            };
            if !valid(owner) || !valid(repo) {
                return None;
            }
            let (folder, file) = source
                .skill_path
                .rsplit_once('/')
                .unwrap_or(("", &source.skill_path));
            if !file.eq_ignore_ascii_case("SKILL.md") {
                return None;
            }
            let mut endpoint = Url::parse(&format!(
                "https://api.github.com/repos/{owner}/{repo}/git/trees/"
            ))
            .ok()?;
            endpoint.path_segments_mut().ok()?.pop_if_empty().push(
                if source.source_ref.is_empty() {
                    "HEAD"
                } else {
                    &source.source_ref
                },
            );
            endpoint.set_query(Some("recursive=1"));
            Some(Target::Github {
                endpoint: endpoint.into(),
                folder,
                installed: &source.skill_folder_hash,
            })
        }
        "well-known" if valid_digest(&source.well_known_digest) => {
            let base = https_url(&source.source_base_url)?;
            Some(Target::Index {
                base,
                installed: &source.well_known_digest,
            })
        }
        _ => None,
    }
}

fn valid_digest(value: &str) -> bool {
    value
        .strip_prefix("sha256:")
        .is_some_and(|hex| is_hex(hex, 64))
}

fn fetch_json(agent: &ureq::Agent, url: &str) -> Option<Value> {
    let mut response = agent.get(url).call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(12_000_000)
        .read_to_vec()
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn tree_revision<'a>(tree: &'a Value, folder: &str) -> Option<&'a str> {
    let revision = if folder.is_empty() {
        tree["sha"].as_str()
    } else {
        tree["tree"].as_array()?.iter().find(|entry| {
            entry["type"].as_str() == Some("tree") && entry["path"].as_str() == Some(folder)
        })?["sha"]
            .as_str()
    }?;
    is_hex(revision, 40).then_some(revision)
}

fn index_revision<'a>(
    index: &'a Value,
    name: &str,
    raw_url: &str,
    index_url: &Url,
) -> Option<&'a str> {
    let expected = https_url(raw_url)?;
    let entries = index["skills"].as_array()?;
    let matched = entries
        .iter()
        .find(|entry| {
            entry["url"]
                .as_str()
                .and_then(|url| index_url.join(url).ok())
                .as_ref()
                == Some(&expected)
        })
        .or_else(|| {
            let mut matches = entries
                .iter()
                .filter(|entry| entry["name"].as_str() == Some(name));
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        })?;
    let revision = matched["digest"].as_str()?;
    valid_digest(revision).then_some(revision)
}

fn check_updates(skills: &mut [Skill]) {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(8)))
            .build(),
    );
    let mut responses = HashMap::new();
    for skill in skills {
        let Some(source) = skill.source.as_ref() else {
            continue;
        };
        let Some(target) = target(source) else {
            continue;
        };
        let (latest, installed) = match target {
            Target::Github {
                endpoint,
                folder,
                installed,
            } => {
                let tree = responses
                    .entry(endpoint.clone())
                    .or_insert_with(|| fetch_json(&agent, &endpoint));
                (
                    tree.as_ref().and_then(|tree| tree_revision(tree, folder)),
                    installed,
                )
            }
            Target::Index { base, installed } => {
                let root = base.as_str().trim_end_matches('/');
                let latest = [
                    ".well-known/agent-skills/index.json",
                    ".well-known/skills/index.json",
                ]
                .into_iter()
                .find_map(|path| {
                    let endpoint = format!("{root}/{path}");
                    let url = Url::parse(&endpoint).ok()?;
                    responses
                        .entry(endpoint.clone())
                        .or_insert_with(|| fetch_json(&agent, &endpoint))
                        .as_ref()
                        .and_then(|index| {
                            index_revision(index, &skill.name, &source.source_url, &url)
                        })
                        .map(str::to_owned)
                });
                skill.status = compare(latest.as_deref(), installed);
                continue;
            }
        };
        skill.status = compare(latest, installed);
    }
}

fn compare(latest: Option<&str>, installed: &str) -> Status {
    match latest {
        Some(latest) if latest.eq_ignore_ascii_case(installed) => Status::Current,
        Some(_) => Status::Update,
        None => Status::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(unix)]
    #[test]
    fn cleanup_rechecks_that_the_selected_link_is_still_broken() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let root = std::env::temp_dir().join(format!(
            "tpui-skills-{}-{}",
            std::process::id(),
            nonce.as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let link = root.join("skill");
        let target = root.join("target");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let candidate = broken_link(&link).unwrap();
        fs::create_dir(&target).unwrap();
        assert!(unlink(&candidate).is_err());
        assert!(link.is_dir());
        fs::remove_dir(&target).unwrap();
        unlink(&candidate).unwrap();
        assert!(fs::symlink_metadata(&link).is_err());
        fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn github_revision_tracks_the_skill_folder() {
        let installed = "a".repeat(40);
        let latest = "b".repeat(40);
        let tree = json!({
            "sha": latest,
            "tree": [
                { "path": "skills/example", "type": "tree", "sha": installed },
                { "path": "skills/other", "type": "tree", "sha": latest },
            ],
        });
        assert!(compare(tree_revision(&tree, "skills/example"), &installed) == Status::Current);
        assert!(compare(tree_revision(&tree, "skills/other"), &installed) == Status::Update);
        assert!(compare(tree_revision(&tree, "skills/missing"), &installed) == Status::Unavailable);
        assert_eq!(tree_revision(&tree, ""), Some(latest.as_str()));
    }

    #[test]
    fn well_known_revision_can_match_a_renamed_installation() {
        let index_url = Url::parse("https://example.com/.well-known/skills/index.json").unwrap();
        let digest = format!("sha256:{}", "a".repeat(64));
        let index = json!({ "skills": [
            { "name": "original", "url": "original/SKILL.md", "digest": digest },
        ] });
        assert_eq!(
            index_revision(
                &index,
                "renamed",
                "https://example.com/.well-known/skills/original/SKILL.md",
                &index_url,
            ),
            Some(digest.as_str()),
        );
    }

    #[test]
    fn metadata_supports_folded_descriptions_and_nested_versions() {
        let fields = frontmatter(
            "---\nname: example\ndescription: >-\n  First line\n  second line\nmetadata:\n  version: 2.0\n---\nInstructions",
        );
        assert_eq!(fields["name"], "example");
        assert_eq!(fields["description"], "First line second line");
        assert_eq!(fields["version"], "2.0");
    }
}
