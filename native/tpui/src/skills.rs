use crossbeam_channel::{Receiver, TryRecvError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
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

#[derive(Clone)]
pub struct Location {
    pub path: PathBuf,
    pub project: bool,
    pub linked: bool,
}

#[derive(Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub version: String,
    pub file: PathBuf,
    pub directory: PathBuf,
    pub locations: Vec<Location>,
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
pub struct Consolidation {
    pub path: PathBuf,
    pub target: PathBuf,
}

#[derive(Clone)]
pub enum Action {
    Update(Update),
    Unlink(BrokenLink),
    Consolidate(Consolidation),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Updates,
    Hygiene,
}

#[derive(Clone, Default)]
pub struct Inventory {
    pub skills: Vec<Skill>,
    pub warnings: Vec<String>,
    pub broken_links: Vec<BrokenLink>,
    pub unmatched: Vec<(String, PathBuf)>,
    pub duplicates: Vec<String>,
    pub consolidations: Vec<Consolidation>,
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

struct ScanUpdate {
    inventory: Inventory,
    done: bool,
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
    result: Option<Receiver<ScanUpdate>>,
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
            loop {
                match result.try_recv() {
                    Ok(update) => {
                        self.inventory = update.inventory;
                        if update.done {
                            self.result = None;
                            self.applying = false;
                            break;
                        }
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.inventory
                            .warnings
                            .push("The skills scan did not finish.".into());
                        self.result = None;
                        self.applying = false;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                }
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
        let initial_load = self.inventory.skills.is_empty() && !check && action.is_none();
        self.loaded = true;
        self.checking = check;
        self.applying = action.is_some();
        let workspace = self.workspace.clone();
        let ctx = ctx.clone();
        let (tx, rx) = crossbeam_channel::bounded(2);
        self.result = Some(rx);
        std::thread::spawn(move || {
            load_disk_cache_once();
            let notice = action.as_ref().map(apply_action);
            let mut inventory = if initial_load {
                scan_with_progress(workspace.as_deref(), Some(&tx), &ctx)
            } else {
                scan(workspace.as_deref())
            };
            save_disk_cache_if_dirty();
            if check && matches!(action, None | Some(Action::Update(_))) {
                check_updates(&mut inventory.skills);
            }
            inventory.notice = notice;
            let _ = tx.send(ScanUpdate {
                inventory,
                done: true,
            });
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
        Action::Consolidate(copy) => match consolidate(copy) {
            Ok(()) => format!(
                "Linked {} to {}",
                copy.path.display(),
                copy.target.display()
            ),
            Err(error) => format!("Couldn’t link {} · {error}", copy.path.display()),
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

fn identical_tree(left: &Path, right: &Path) -> io::Result<bool> {
    let left_tree = snapshot_tree(left, None)?;
    let right_tree = snapshot_tree(right, None)?;
    if !trees_meta_equal(&left_tree, &right_tree) {
        return Ok(false);
    }
    let mut left_path = left.to_owned();
    let mut right_path = right.to_owned();
    let mut left_buf = vec![0u8; 64 * 1024];
    let mut right_buf = vec![0u8; 64 * 1024];
    compare_tree_files(
        &mut left_path,
        &mut right_path,
        &left_tree,
        &right_tree,
        &mut left_buf,
        &mut right_buf,
    )
}

fn identical_files(
    left: &Path,
    right: &Path,
    mut remaining: u64,
    left_buf: &mut [u8],
    right_buf: &mut [u8],
) -> io::Result<bool> {
    let mut left = fs::File::open(left)?;
    let mut right = fs::File::open(right)?;
    while remaining > 0 {
        let len = remaining.min(left_buf.len() as u64) as usize;
        left.read_exact(&mut left_buf[..len])?;
        right.read_exact(&mut right_buf[..len])?;
        if left_buf[..len] != right_buf[..len] {
            return Ok(false);
        }
        remaining -= len as u64;
    }
    Ok(left.read(&mut left_buf[..1])? == 0 && right.read(&mut right_buf[..1])? == 0)
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct FileStamp {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    len: u64,
    #[cfg(unix)]
    mode: u32,
    #[cfg(not(unix))]
    readonly: bool,
    is_symlink: bool,
    mtime_secs: i64,
    mtime_nanos: u32,
    #[cfg(unix)]
    ctime_secs: i64,
    #[cfg(unix)]
    ctime_nanos: u32,
}

impl FileStamp {
    fn from_metadata(metadata: &fs::Metadata) -> Self {
        let is_symlink = metadata.file_type().is_symlink();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Self {
                dev: metadata.dev(),
                ino: metadata.ino(),
                len: metadata.len(),
                mode: metadata.mode(),
                is_symlink,
                mtime_secs: metadata.mtime(),
                mtime_nanos: metadata.mtime_nsec() as u32,
                ctime_secs: metadata.ctime(),
                ctime_nanos: metadata.ctime_nsec() as u32,
            }
        }
        #[cfg(not(unix))]
        {
            let (mtime_secs, mtime_nanos) = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or((0, 0), |duration| (duration.as_secs() as i64, duration.subsec_nanos()));
            Self {
                len: metadata.len(),
                readonly: metadata.permissions().readonly(),
                is_symlink,
                mtime_secs,
                mtime_nanos,
            }
        }
    }

    fn is_racy(self, now_secs: i64) -> bool {
        // Reject timestamps within 2s of scan time to guard against coarse FS clock ticks.
        if now_secs.saturating_sub(self.mtime_secs) < 2 || self.mtime_secs > now_secs {
            return true;
        }
        #[cfg(unix)]
        if now_secs.saturating_sub(self.ctime_secs) < 2 || self.ctime_secs > now_secs {
            return true;
        }
        false
    }
}

fn stamp_path(path: &Path) -> Option<FileStamp> {
    fs::symlink_metadata(path)
        .ok()
        .as_ref()
        .map(FileStamp::from_metadata)
}

fn target_stamp_path(path: &Path) -> Option<FileStamp> {
    fs::metadata(path)
        .ok()
        .as_ref()
        .map(FileStamp::from_metadata)
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

struct TreeEntry {
    name: OsString,
    readonly: bool,
    #[cfg(unix)]
    mode: u32,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    is_dir: bool,
    is_file: bool,
    len: u64,
    stamp: FileStamp,
    children: Vec<TreeEntry>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TreeDigest {
    h1: u64,
    h2: u64,
    entries: usize,
    total_bytes: u64,
    has_racy: bool,
}

impl TreeDigest {
    fn from_tree(root: &TreeEntry, now_secs: i64) -> Self {
        let mut digest = Self {
            h1: 0xcbf2_9ce4_8422_2325,
            h2: 0x517c_c1b7_2722_0a95,
            entries: 0,
            total_bytes: 0,
            has_racy: false,
        };
        digest.mix_entry(root, now_secs);
        digest
    }

    fn mix_u64(&mut self, value: u64) {
        self.h1 = (self.h1 ^ value).wrapping_mul(0x0100_0000_01b3);
        self.h2 = self
            .h2
            .rotate_left(5)
            .wrapping_add(value)
            .wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn mix_bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.h1 = (self.h1 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        self.mix_u64(bytes.len() as u64);
    }

    fn mix_entry(&mut self, entry: &TreeEntry, now_secs: i64) {
        self.entries += 1;
        self.total_bytes = self.total_bytes.wrapping_add(entry.len);
        self.has_racy |= entry.stamp.is_racy(now_secs);
        self.mix_bytes(entry.name.as_encoded_bytes());
        self.mix_u64(u64::from(entry.readonly) | (u64::from(entry.is_dir) << 1) | (u64::from(entry.is_file) << 2));
        self.mix_u64(entry.len);
        self.mix_u64(entry.stamp.mtime_secs as u64);
        self.mix_u64(u64::from(entry.stamp.mtime_nanos));
        #[cfg(unix)]
        {
            self.mix_u64(entry.dev);
            self.mix_u64(entry.ino);
            self.mix_u64(u64::from(entry.mode));
            self.mix_u64(entry.stamp.ctime_secs as u64);
            self.mix_u64(u64::from(entry.stamp.ctime_nanos));
        }
        self.mix_u64(entry.children.len() as u64);
        for child in &entry.children {
            self.mix_entry(child, now_secs);
        }
    }
}

fn snapshot_tree(
    dir: &Path,
    mut watcher: Option<&mut DirWatcher>,
) -> io::Result<TreeEntry> {
    let md = fs::symlink_metadata(dir)?;
    let is_dir = md.is_dir();
    let mut children = Vec::new();
    if is_dir {
        if let Some(watcher) = watcher.as_deref_mut() {
            watcher.watch(dir);
        }
        let mut path = dir.to_owned();
        read_tree_children(&mut path, &mut children, watcher)?;
    }
    Ok(entry_from_metadata(OsString::new(), &md, is_dir, children))
}

fn entry_from_metadata(
    name: OsString,
    md: &fs::Metadata,
    is_dir: bool,
    children: Vec<TreeEntry>,
) -> TreeEntry {
    #[cfg(unix)]
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    TreeEntry {
        name,
        readonly: md.permissions().readonly(),
        #[cfg(unix)]
        mode: md.permissions().mode(),
        #[cfg(unix)]
        dev: md.dev(),
        #[cfg(unix)]
        ino: md.ino(),
        is_dir,
        is_file: md.is_file(),
        len: md.len(),
        stamp: FileStamp::from_metadata(md),
        children,
    }
}

fn read_tree_children(
    dir: &mut PathBuf,
    out: &mut Vec<TreeEntry>,
    mut watcher: Option<&mut DirWatcher>,
) -> io::Result<()> {
    for item in fs::read_dir(&*dir)? {
        let item = item?;
        let name = item.file_name();
        dir.push(&name);
        let result = (|| -> io::Result<TreeEntry> {
            let md = fs::symlink_metadata(&*dir)?;
            let is_dir = md.is_dir();
            let mut children = Vec::new();
            if is_dir {
                if let Some(watcher) = watcher.as_deref_mut() {
                    watcher.watch(dir);
                }
                read_tree_children(dir, &mut children, watcher.as_deref_mut())?;
            }
            Ok(entry_from_metadata(name, &md, is_dir, children))
        })();
        dir.pop();
        out.push(result?);
    }
    out.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(())
}

fn trees_meta_equal(left: &TreeEntry, right: &TreeEntry) -> bool {
    if left.readonly != right.readonly || left.is_dir != right.is_dir || left.is_file != right.is_file
    {
        return false;
    }
    #[cfg(unix)]
    if left.mode != right.mode {
        return false;
    }
    if left.is_dir {
        left.children.len() == right.children.len()
            && left
                .children
                .iter()
                .zip(&right.children)
                .all(|(a, b)| a.name == b.name && trees_meta_equal(a, b))
    } else if left.is_file {
        left.len == right.len
    } else {
        false
    }
}

fn compare_tree_files(
    left_path: &mut PathBuf,
    right_path: &mut PathBuf,
    left: &TreeEntry,
    right: &TreeEntry,
    left_buf: &mut [u8],
    right_buf: &mut [u8],
) -> io::Result<bool> {
    if !left.is_dir {
        return Ok(true);
    }
    for (a, b) in left.children.iter().zip(&right.children) {
        left_path.push(&a.name);
        right_path.push(&b.name);
        let same = if a.is_dir {
            compare_tree_files(left_path, right_path, a, b, left_buf, right_buf)?
        } else if a.is_file {
            #[cfg(unix)]
            let same_inode = a.dev == b.dev && a.ino == b.ino;
            #[cfg(not(unix))]
            let same_inode = false;
            if same_inode {
                true
            } else {
                identical_files(left_path, right_path, a.len, left_buf, right_buf)?
            }
        } else {
            false
        };
        left_path.pop();
        right_path.pop();
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(target_os = "linux")]
struct DirWatcher {
    fd: i32,
    watched: HashSet<PathBuf>,
    complete: bool,
}

#[cfg(target_os = "linux")]
impl DirWatcher {
    fn new() -> Option<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        (fd >= 0).then(|| Self {
            fd,
            watched: HashSet::new(),
            complete: true,
        })
    }

    fn watch(&mut self, dir: &Path) {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        if !self.complete || self.watched.contains(dir) {
            return;
        }
        let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else {
            self.complete = false;
            return;
        };
        const MASK: u32 = libc::IN_MODIFY
            | libc::IN_ATTRIB
            | libc::IN_CLOSE_WRITE
            | libc::IN_MOVED_FROM
            | libc::IN_MOVED_TO
            | libc::IN_CREATE
            | libc::IN_DELETE
            | libc::IN_DELETE_SELF
            | libc::IN_MOVE_SELF;
        let wd = unsafe { libc::inotify_add_watch(self.fd, path.as_ptr(), MASK) };
        if wd < 0 {
            self.complete = false;
        } else {
            self.watched.insert(dir.to_owned());
        }
    }

    fn has_events(&self) -> bool {
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                return true;
            }
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return err.kind() != io::ErrorKind::WouldBlock;
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for DirWatcher {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

#[cfg(not(target_os = "linux"))]
struct DirWatcher {
    complete: bool,
    dir_stamps: Vec<(PathBuf, Option<FileStamp>)>,
    seen: HashSet<PathBuf>,
}

#[cfg(not(target_os = "linux"))]
impl DirWatcher {
    fn new() -> Option<Self> {
        Some(Self {
            complete: true,
            dir_stamps: Vec::new(),
            seen: HashSet::new(),
        })
    }

    fn watch(&mut self, dir: &Path) {
        if self.seen.insert(dir.to_owned()) {
            self.dir_stamps.push((dir.to_owned(), stamp_path(dir)));
        }
    }

    fn has_events(&self) -> bool {
        self.dir_stamps
            .iter()
            .any(|(path, stamp)| stamp_path(path) != *stamp)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct CacheKey {
    home: Option<PathBuf>,
    codex: Option<PathBuf>,
    xdg_config: Option<PathBuf>,
    workspace: Option<PathBuf>,
}

struct CachedScan {
    key: CacheKey,
    inventory: Inventory,
    root_stamps: Vec<(PathBuf, Option<FileStamp>, Option<FileStamp>)>,
    lock_stamps: Vec<(PathBuf, Option<FileStamp>)>,
    broken_stamps: Vec<(PathBuf, Option<FileStamp>)>,
    watcher: DirWatcher,
    #[cfg(not(target_os = "linux"))]
    file_stamps: Vec<(PathBuf, Option<FileStamp>)>,
    #[cfg(not(target_os = "linux"))]
    cached_at_secs: i64,
}

impl CachedScan {
    fn is_valid(&self, key: &CacheKey) -> bool {
        if self.key != *key || !self.watcher.complete || self.watcher.has_events() {
            return false;
        }
        #[cfg(not(target_os = "linux"))]
        {
            if self
                .root_stamps
                .iter()
                .any(|(_, stamp, _)| stamp.is_some_and(|s| s.is_racy(self.cached_at_secs)))
                || self
                    .lock_stamps
                    .iter()
                    .any(|(_, stamp)| stamp.is_some_and(|s| s.is_racy(self.cached_at_secs)))
                || self
                    .watcher
                    .dir_stamps
                    .iter()
                    .any(|(_, stamp)| stamp.is_some_and(|s| s.is_racy(self.cached_at_secs)))
                || self.file_stamps.iter().any(|(path, stamp)| {
                    stamp.is_some_and(|s| s.is_racy(self.cached_at_secs))
                        || stamp_path(path) != *stamp
                })
            {
                return false;
            }
        }
        for (path, stamp, target_stamp) in &self.root_stamps {
            if stamp_path(path) != *stamp {
                return false;
            }
            if target_stamp.is_some() && target_stamp_path(path) != *target_stamp {
                return false;
            }
        }
        if self
            .lock_stamps
            .iter()
            .any(|(path, stamp)| stamp_path(path) != *stamp)
        {
            return false;
        }
        if self
            .broken_stamps
            .iter()
            .any(|(path, stamp)| target_stamp_path(path) != *stamp)
        {
            return false;
        }
        true
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Frontmatter {
    name: String,
    description: String,
    version: String,
}

#[derive(Default)]
struct ScanCache {
    scans: Vec<CachedScan>,
    locks: HashMap<PathBuf, (FileStamp, HashMap<String, Source>)>,
    frontmatter: HashMap<PathBuf, (FileStamp, Frontmatter)>,
    tree_equal: HashMap<(PathBuf, PathBuf), (TreeDigest, TreeDigest, bool)>,
    disk_loaded: bool,
    dirty: bool,
}

const MAX_CACHED_SCANS: usize = 4;
const MAX_CACHED_LOCKS: usize = 16;
const MAX_CACHED_ENTRIES: usize = 2048;
const DISK_CACHE_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct DiskCache {
    v: u32,
    frontmatter: Vec<(PathBuf, FileStamp, Frontmatter)>,
    tree_equal: Vec<(PathBuf, PathBuf, TreeDigest, TreeDigest, bool)>,
}

fn disk_cache_path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let dir = crate::config::AppConfig::aot_cache_dir()
        .parent()
        .map(Path::to_owned)?;
    Some(dir.join("skills-cache.json"))
}

fn load_disk_cache_once() {
    let should_load = with_cache(|cache| {
        if cache.disk_loaded {
            false
        } else {
            cache.disk_loaded = true;
            true
        }
    });
    if !should_load {
        return;
    }
    let Some(path) = disk_cache_path() else {
        return;
    };
    let Ok(bytes) = fs::read(&path) else {
        return;
    };
    let Ok(disk) = serde_json::from_slice::<DiskCache>(&bytes) else {
        return;
    };
    if disk.v != DISK_CACHE_VERSION {
        return;
    }
    with_cache(|cache| {
        for (file, stamp, fm) in disk.frontmatter.into_iter().take(MAX_CACHED_ENTRIES) {
            cache.frontmatter.entry(file).or_insert((stamp, fm));
        }
        for (left, right, ld, rd, equal) in disk.tree_equal.into_iter().take(MAX_CACHED_ENTRIES) {
            cache.tree_equal.entry((left, right)).or_insert((ld, rd, equal));
        }
    });
}

fn save_disk_cache_if_dirty() {
    let Some(path) = disk_cache_path() else {
        return;
    };
    let payload = with_cache(|cache| {
        if !cache.dirty {
            return None;
        }
        cache.dirty = false;
        let frontmatter = cache
            .frontmatter
            .iter()
            .take(MAX_CACHED_ENTRIES)
            .map(|(file, (stamp, fm))| (file.clone(), *stamp, fm.clone()))
            .collect();
        let tree_equal = cache
            .tree_equal
            .iter()
            .take(MAX_CACHED_ENTRIES)
            .map(|((left, right), (ld, rd, equal))| {
                (left.clone(), right.clone(), *ld, *rd, *equal)
            })
            .collect();
        serde_json::to_vec(&DiskCache {
            v: DISK_CACHE_VERSION,
            frontmatter,
            tree_equal,
        })
        .ok()
    });
    let Some(bytes) = payload else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let tmp = path.with_file_name(format!(".skills-cache-{}.tmp", std::process::id()));
    if fs::write(&tmp, bytes).is_err() || fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

static SCAN_CACHE: Mutex<Option<ScanCache>> = Mutex::new(None);

fn with_cache<R>(f: impl FnOnce(&mut ScanCache) -> R) -> R {
    let mut guard = SCAN_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(ScanCache::default))
}

fn can_consolidate(copy: &Consolidation) -> bool {
    let path = &copy.path;
    let target = &copy.target;
    path != target
        && !path.starts_with(target)
        && !target.starts_with(path)
        && path
            .canonicalize()
            .as_ref()
            .is_ok_and(|resolved| resolved == path)
        && target
            .canonicalize()
            .as_ref()
            .is_ok_and(|resolved| resolved == target)
        && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
        && fs::symlink_metadata(target).is_ok_and(|metadata| metadata.is_dir())
        && identical_tree(path, target).unwrap_or(false)
}

fn link_directory(target: &Path, path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, path);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(target, path);
    #[cfg(not(any(unix, windows)))]
    return Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Directory symlinks are unavailable.",
    ));
}

fn consolidate(copy: &Consolidation) -> io::Result<()> {
    if !can_consolidate(copy) {
        return Err(io::Error::other(
            "The folders changed. Rescan to review them again.",
        ));
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?;
    let staging = copy.path.with_file_name(format!(
        ".tpui-skill-{}-{}",
        std::process::id(),
        nonce.as_nanos()
    ));
    fs::create_dir(&staging)?;
    let backup = staging.join("original");
    if let Err(error) = fs::rename(&copy.path, &backup) {
        let _ = fs::remove_dir(&staging);
        return Err(error);
    }
    let result = (|| {
        let staged = Consolidation {
            path: backup.clone(),
            target: copy.target.clone(),
        };
        if !can_consolidate(&staged) {
            return Err(io::Error::other(
                "The folders changed during consolidation.",
            ));
        }
        link_directory(&copy.target, &copy.path)
    })();
    if let Err(error) = result {
        if fs::symlink_metadata(&copy.path).is_err_and(|err| err.kind() == io::ErrorKind::NotFound)
            && fs::rename(&backup, &copy.path).is_ok()
        {
            let _ = fs::remove_dir(&staging);
            return Err(error);
        }
        return Err(io::Error::other(format!(
            "{error}. Original folder saved at {}",
            backup.display()
        )));
    }
    fs::remove_dir_all(&staging).map_err(|error| {
        io::Error::other(format!(
            "Link created. Couldn’t clean up {} · {error}",
            staging.display()
        ))
    })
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

fn absolute_location(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    #[cfg(windows)]
    if let Some(root) = path.ancestors().last()
        && let Ok(tail) = path.strip_prefix(root)
    {
        return Ok(root.canonicalize()?.join(tail));
    }
    Ok(path)
}

fn read_lock_cached(path: &Path, warnings: &mut Vec<String>, now_secs: i64) -> HashMap<String, Source> {
    let stamp = stamp_path(path);
    if let Some(stamp) = stamp
        && !stamp.is_racy(now_secs)
    {
        let cached = with_cache(|cache| {
            cache
                .locks
                .get(path)
                .filter(|(saved, _)| *saved == stamp)
                .map(|(_, data)| data.clone())
        });
        if let Some(data) = cached {
            return data;
        }
    }
    let before = warnings.len();
    let data = read_lock(path, warnings);
    if warnings.len() == before
        && let Some(stamp) = stamp
        && !stamp.is_racy(now_secs)
    {
        with_cache(|cache| {
            if cache.locks.len() >= MAX_CACHED_LOCKS && !cache.locks.contains_key(path) {
                cache.locks.clear();
            }
            cache.locks.insert(path.to_owned(), (stamp, data.clone()));
        });
    }
    data
}

fn find_frontmatter_end(buf: &[u8]) -> Option<usize> {
    let mut slice = buf;
    if slice.starts_with(b"\xef\xbb\xbf") {
        slice = &slice[3..];
    }
    let offset = buf.len() - slice.len();
    let trimmed = slice.trim_ascii_start();
    if trimmed.len() >= 3 && !trimmed.starts_with(b"---") {
        return Some(buf.len());
    }
    let nl = slice.iter().position(|&byte| byte == b'\n')?;
    if slice[..nl].trim_ascii() != b"---" {
        return Some(offset + nl + 1);
    }
    let mut pos = nl + 1;
    while pos < slice.len() {
        let rel = slice[pos..].iter().position(|&byte| byte == b'\n')?;
        let end = pos + rel;
        if slice[pos..end].trim_ascii() == b"---" {
            return Some(offset + end + 1);
        }
        pos = end + 1;
    }
    None
}

fn read_frontmatter(path: &Path, buf: &mut Vec<u8>) -> Frontmatter {
    const INITIAL_READ: usize = 1024;
    const MAX_READ: usize = 32 * 1024;
    buf.clear();
    let Ok(mut file) = fs::File::open(path) else {
        return Frontmatter::default();
    };
    let mut chunk = [0u8; 4096];
    let mut first = true;
    while buf.len() < MAX_READ {
        let limit = if first { INITIAL_READ } else { chunk.len() }.min(MAX_READ - buf.len());
        first = false;
        match file.read(&mut chunk[..limit]) {
            Ok(0) => break,
            Ok(read) => {
                buf.extend_from_slice(&chunk[..read]);
                if let Some(end) = find_frontmatter_end(buf) {
                    buf.truncate(end);
                    break;
                }
            }
            Err(_) => return Frontmatter::default(),
        }
    }
    let Ok(text) = std::str::from_utf8(buf) else {
        return Frontmatter::default();
    };
    parse_frontmatter(text)
}

fn parse_frontmatter(text: &str) -> Frontmatter {
    let mut out = Frontmatter::default();
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().map(str::trim) != Some("---") {
        return out;
    }
    let mut current: u8 = 0;
    let mut metadata = false;
    let mut has_version = false;
    for line in lines.take_while(|line| line.trim() != "---") {
        if line.starts_with(char::is_whitespace) {
            let trimmed = line.trim();
            match current {
                1 => {
                    if !out.name.is_empty() {
                        out.name.push(' ');
                    }
                    out.name.push_str(trimmed);
                }
                2 => {
                    if !out.description.is_empty() {
                        out.description.push(' ');
                    }
                    out.description.push_str(trimmed);
                }
                3 => {
                    if !out.version.is_empty() {
                        out.version.push(' ');
                    }
                    out.version.push_str(trimmed);
                }
                _ if metadata && !has_version => {
                    if let Some(version) = trimmed.strip_prefix("version:") {
                        out.version = version.trim().trim_matches(['"', '\'']).to_owned();
                        has_version = true;
                    }
                }
                _ => {}
            }
            continue;
        }
        current = 0;
        metadata = line.trim_end() == "metadata:";
        if let Some((key, value)) = line.split_once(':') {
            let slot = match key {
                "name" => 1u8,
                "description" => 2u8,
                "version" => 3u8,
                _ => continue,
            };
            let value = value.trim();
            let block = matches!(value, ">" | ">-" | ">+" | "|" | "|-" | "|+");
            let val = if block {
                String::new()
            } else {
                value.trim_matches(['"', '\'']).to_owned()
            };
            match slot {
                1 => out.name = val,
                2 => out.description = val,
                3 => {
                    out.version = val;
                    has_version = true;
                }
                _ => {}
            }
            if block || value.is_empty() {
                current = slot;
            }
        }
    }
    out
}

struct DiscoveredSkill {
    location: PathBuf,
    directory: PathBuf,
    file: PathBuf,
    project: bool,
    linked: bool,
    is_system: bool,
}

fn scan(workspace: Option<&Path>) -> Inventory {
    scan_inner(workspace, None)
}

fn scan_with_progress(
    workspace: Option<&Path>,
    tx: Option<&crossbeam_channel::Sender<ScanUpdate>>,
    ctx: &egui::Context,
) -> Inventory {
    scan_inner(workspace, tx.map(|tx| (tx, ctx)))
}

fn scan_inner(
    workspace: Option<&Path>,
    progress: Option<(&crossbeam_channel::Sender<ScanUpdate>, &egui::Context)>,
) -> Inventory {
    let home = std::env::home_dir();
    let codex = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".codex")));
    let xdg_config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let key = CacheKey {
        home: home.clone(),
        codex: codex.clone(),
        xdg_config: xdg_config.clone(),
        workspace: workspace.map(Path::to_owned),
    };
    let cached = with_cache(|cache| {
        if let Some(index) = cache.scans.iter().position(|entry| entry.is_valid(&key)) {
            if index > 0 {
                let entry = cache.scans.remove(index);
                cache.scans.insert(0, entry);
            }
            return Some(cache.scans[0].inventory.clone());
        }
        None
    });
    if let Some(inventory) = cached {
        return inventory;
    }

    let now_secs = now_unix_secs();
    let mut inventory = Inventory::default();
    let mut lock_stamps = Vec::with_capacity(2);
    let user_lock = home
        .as_ref()
        .map(|home| {
            let path = home.join(".agents/.skill-lock.json");
            lock_stamps.push((path.clone(), stamp_path(&path)));
            read_lock_cached(&path, &mut inventory.warnings, now_secs)
        })
        .unwrap_or_default();
    let project_lock = workspace
        .map(|dir| {
            let path = dir.join("skills-lock.json");
            lock_stamps.push((path.clone(), stamp_path(&path)));
            read_lock_cached(&path, &mut inventory.warnings, now_secs)
        })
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
    if let Some(config) = xdg_config {
        roots.insert(config.join("opencode/skills"), false);
        roots.insert(config.join("opencode/skill"), false);
    }

    let user_agents_root = home.as_ref().map(|home| home.join(".agents/skills"));
    let project_agents_root = workspace.map(|dir| dir.join(".agents/skills"));
    let mut managed_user: HashMap<String, (PathBuf, PathBuf)> = HashMap::new();
    let mut managed_project: HashMap<String, (PathBuf, PathBuf)> = HashMap::new();

    let mut watcher = DirWatcher::new();
    let mut root_stamps = Vec::with_capacity(roots.len());
    let mut discovered = Vec::new();
    for (root, project) in roots {
        let stamp = stamp_path(&root);
        let is_symlink_root = stamp.is_some_and(|s| s.is_symlink);
        let target_stamp = is_symlink_root.then(|| target_stamp_path(&root)).flatten();
        root_stamps.push((root.clone(), stamp, target_stamp));
        if stamp.is_none() {
            continue;
        }
        let is_system = root.ends_with("skills/.system");
        let is_agents_root = if project {
            project_agents_root.as_deref() == Some(root.as_path())
        } else {
            user_agents_root.as_deref() == Some(root.as_path())
        };
        skill_files(
            &root,
            project,
            is_system,
            is_agents_root,
            watcher.as_mut(),
            &mut discovered,
            if project {
                &mut managed_project
            } else {
                &mut managed_user
            },
            &mut inventory,
        );
    }

    let mut installed: BTreeMap<PathBuf, Skill> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut copies = BTreeMap::<_, Vec<_>>::new();
    let mut fm_buf = Vec::with_capacity(4096);
    #[cfg(not(target_os = "linux"))]
    let mut file_stamps = Vec::new();

    for entry in discovered {
        let id = entry
            .location
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let lock = if entry.project {
            &project_lock
        } else {
            &user_lock
        };
        let source = lock.get(&id);
        if source.is_some() {
            seen.insert((entry.project, id.clone()));
        }
        let directory = entry.directory;
        let file = entry.file;
        let linked = entry.linked;
        let skill = installed.entry(directory.clone()).or_insert_with(|| {
            let stamp = stamp_path(&file);
            #[cfg(not(target_os = "linux"))]
            file_stamps.push((file.clone(), stamp));
            let metadata = stamp
                .filter(|s| !s.is_racy(now_secs))
                .and_then(|s| {
                    with_cache(|cache| {
                        cache
                            .frontmatter
                            .get(&file)
                            .filter(|(saved, _)| *saved == s)
                            .map(|(_, fm)| fm.clone())
                    })
                })
                .unwrap_or_else(|| {
                    let fm = read_frontmatter(&file, &mut fm_buf);
                    if let Some(s) = stamp
                        && !s.is_racy(now_secs)
                    {
                        with_cache(|cache| {
                            if cache.frontmatter.len() >= MAX_CACHED_ENTRIES
                                && !cache.frontmatter.contains_key(&file)
                            {
                                cache.frontmatter.clear();
                            }
                            cache.frontmatter.insert(file.clone(), (s, fm.clone()));
                            cache.dirty = true;
                        });
                    }
                    fm
                });
            Skill {
                name: if metadata.name.is_empty() {
                    id.clone()
                } else {
                    metadata.name
                },
                description: metadata.description,
                version: metadata.version,
                file,
                directory: directory.clone(),
                locations: Vec::new(),
                source: None,
                status: Status::Local,
                update: None,
            }
        });
        if !linked && !entry.is_system {
            let agents_root = if entry.project {
                project_agents_root.as_deref()
            } else {
                user_agents_root.as_deref()
            };
            let preferred =
                agents_root.is_some_and(|base| entry.location.starts_with(base));
            copies
                .entry((entry.project, skill.name.clone()))
                .or_default()
                .push((!preferred, directory));
        }
        skill.locations.push(Location {
            path: entry.location,
            project: entry.project,
            linked,
        });
        if let Some(source) = source {
            let base = if entry.project {
                workspace
            } else {
                home.as_deref()
            };
            let managed = if entry.project {
                &managed_project
            } else {
                &managed_user
            };
            if skill.update.is_none()
                && let Some(base) = base
                && !id.starts_with('-')
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                && !source.source.is_empty()
                && matches_managed(base, &id, managed, &skill.directory, &skill.file)
            {
                skill.update = Some(Update {
                    name: id,
                    tracked: source.clone(),
                    directory: base.to_owned(),
                    file: skill.file.clone(),
                    project: entry.project,
                });
                skill.source = Some(source.clone());
            } else if skill.source.is_none() {
                skill.source = Some(source.clone());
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
    inventory.skills.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.directory.cmp(&b.directory))
    });
    for pair in inventory.skills.windows(2) {
        if pair[0].name == pair[1].name && inventory.duplicates.last() != Some(&pair[0].name) {
            inventory.duplicates.push(pair[0].name.clone());
        }
    }
    if let Some((tx, ctx)) = progress {
        let _ = tx.send(ScanUpdate {
            inventory: inventory.clone(),
            done: false,
        });
        ctx.request_repaint();
    }

    let mut left_buf = Vec::new();
    let mut right_buf = Vec::new();
    let mut left_path = PathBuf::new();
    let mut right_path = PathBuf::new();
    for mut locations in copies.into_values() {
        locations.sort();
        locations.dedup();
        if let Some(((_, target), others)) = locations.split_first() {
            let candidates: Vec<&PathBuf> = others
                .iter()
                .filter_map(|(fallback, path)| {
                    (*fallback
                        && path != target
                        && !path.starts_with(target)
                        && !target.starts_with(path))
                    .then_some(path)
                })
                .collect();
            if candidates.is_empty() {
                continue;
            }
            let Ok(target_tree) = snapshot_tree(target, watcher.as_mut()) else {
                continue;
            };
            if !target_tree.is_dir {
                continue;
            }
            let target_digest = TreeDigest::from_tree(&target_tree, now_secs);
            for path in candidates {
                let Ok(path_tree) = snapshot_tree(path, watcher.as_mut()) else {
                    continue;
                };
                if !path_tree.is_dir {
                    continue;
                }
                let path_digest = TreeDigest::from_tree(&path_tree, now_secs);
                let cache_pair = (path.clone(), target.clone());
                let cached_equal = if !path_digest.has_racy && !target_digest.has_racy {
                    with_cache(|cache| {
                        cache
                            .tree_equal
                            .get(&cache_pair)
                            .filter(|(pd, td, _)| *pd == path_digest && *td == target_digest)
                            .map(|(_, _, equal)| *equal)
                    })
                } else {
                    None
                };
                let equal = cached_equal.unwrap_or_else(|| {
                    let same = if !trees_meta_equal(&path_tree, &target_tree) {
                        false
                    } else {
                        if left_buf.is_empty() {
                            left_buf.resize(64 * 1024, 0);
                            right_buf.resize(64 * 1024, 0);
                        }
                        left_path.clone_from(path);
                        right_path.clone_from(target);
                        compare_tree_files(
                            &mut left_path,
                            &mut right_path,
                            &path_tree,
                            &target_tree,
                            &mut left_buf,
                            &mut right_buf,
                        )
                        .unwrap_or(false)
                    };
                    if !path_digest.has_racy && !target_digest.has_racy {
                        with_cache(|cache| {
                            if cache.tree_equal.len() >= MAX_CACHED_ENTRIES
                                && !cache.tree_equal.contains_key(&cache_pair)
                            {
                                cache.tree_equal.clear();
                            }
                            cache
                                .tree_equal
                                .insert(cache_pair, (path_digest, target_digest, same));
                            cache.dirty = true;
                        });
                    }
                    same
                });
                if equal {
                    inventory.consolidations.push(Consolidation {
                        path: path.clone(),
                        target: target.clone(),
                    });
                }
                #[cfg(not(target_os = "linux"))]
                collect_tree_file_stamps(path, &path_tree, &mut file_stamps);
            }
            #[cfg(not(target_os = "linux"))]
            collect_tree_file_stamps(target, &target_tree, &mut file_stamps);
        }
    }

    inventory.consolidations.sort_by(|a, b| a.path.cmp(&b.path));
    inventory.consolidations.dedup_by(|a, b| a.path == b.path);

    if let Some(watcher) = watcher
        && watcher.complete
        && !watcher.has_events()
    {
        let broken_stamps = inventory
            .broken_links
            .iter()
            .map(|link| (link.path.clone(), target_stamp_path(&link.path)))
            .collect();
        let entry = CachedScan {
            key,
            inventory: inventory.clone(),
            root_stamps,
            lock_stamps,
            broken_stamps,
            watcher,
            #[cfg(not(target_os = "linux"))]
            file_stamps,
            #[cfg(not(target_os = "linux"))]
            cached_at_secs: now_secs,
        };
        with_cache(|cache| {
            cache.scans.retain(|saved| saved.key != entry.key);
            if cache.scans.len() >= MAX_CACHED_SCANS {
                cache.scans.pop();
            }
            cache.scans.insert(0, entry);
        });
    }
    inventory
}

#[cfg(not(target_os = "linux"))]
fn collect_tree_file_stamps(
    base: &Path,
    entry: &TreeEntry,
    out: &mut Vec<(PathBuf, Option<FileStamp>)>,
) {
    for child in &entry.children {
        let path = base.join(&child.name);
        if child.is_dir {
            collect_tree_file_stamps(&path, child, out);
        } else {
            out.push((path, Some(child.stamp)));
        }
    }
}

fn matches_managed(
    base: &Path,
    id: &str,
    managed: &HashMap<String, (PathBuf, PathBuf)>,
    directory: &Path,
    file: &Path,
) -> bool {
    if let Some((managed_dir, managed_file)) = managed.get(id) {
        return managed_dir == directory && managed_file == file;
    }
    base.join(".agents/skills")
        .join(id)
        .canonicalize()
        .is_ok_and(|path| path == directory)
        && managed_file(base, id).as_deref() == Some(file)
}

#[allow(clippy::too_many_arguments)]
fn skill_files(
    root: &Path,
    project: bool,
    is_system: bool,
    is_agents_root: bool,
    mut watcher: Option<&mut DirWatcher>,
    files: &mut Vec<DiscoveredSkill>,
    managed: &mut HashMap<String, (PathBuf, PathBuf)>,
    inventory: &mut Inventory,
) {
    let root_canon = match root.canonicalize() {
        Ok(canon) => canon,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if let Some(link) = broken_link(root) {
                inventory.broken_links.push(link);
            }
            return;
        }
        Err(error) => {
            inventory
                .warnings
                .push(format!("{} · {error}", root.display()));
            return;
        }
    };
    let root_linked = absolute_location(root).map_or(true, |path| path != root_canon);
    if let Some(watcher) = watcher.as_deref_mut() {
        watcher.watch(&root_canon);
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if let Some(link) = broken_link(root) {
                inventory.broken_links.push(link);
            }
            return;
        }
        Err(error) => {
            inventory
                .warnings
                .push(format!("{} · {error}", root.display()));
            return;
        }
    };
    let mut stack = vec![(root.to_owned(), root_canon, root_linked, 6u8, entries)];
    while let Some((dir, dir_canon, dir_linked, depth, entries)) = stack.pop() {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let file_type = entry.file_type().ok();
            if file_type.is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let location = dir.join(&name);
            let skill_path = location.join("SKILL.md");
            if file_type.is_some_and(|kind| kind.is_dir()) {
                let canon = dir_canon.join(&name);
                match fs::symlink_metadata(&skill_path) {
                    Ok(metadata) if metadata.file_type().is_file() => {
                        if let Some(watcher) = watcher.as_deref_mut() {
                            watcher.watch(&canon);
                        }
                        let file = canon.join("SKILL.md");
                        if is_agents_root && depth == 6 {
                            managed.insert(
                                name.to_string_lossy().into_owned(),
                                (canon.clone(), file.clone()),
                            );
                        }
                        files.push(DiscoveredSkill {
                            location,
                            directory: canon,
                            file,
                            project,
                            linked: dir_linked,
                            is_system,
                        });
                    }
                    Ok(metadata) if metadata.file_type().is_symlink() => {
                        if let Ok(file) = skill_path.canonicalize()
                            && file.is_file()
                        {
                            if let Some(watcher) = watcher.as_deref_mut() {
                                watcher.watch(&canon);
                                if let Some(parent) = file.parent() {
                                    watcher.watch(parent);
                                }
                            }
                            let linked = dir_linked || canon.join("SKILL.md") != file;
                            if is_agents_root && depth == 6 {
                                managed.insert(
                                    name.to_string_lossy().into_owned(),
                                    (canon.clone(), file.clone()),
                                );
                            }
                            files.push(DiscoveredSkill {
                                location,
                                directory: canon,
                                file,
                                project,
                                linked,
                                is_system,
                            });
                        } else if depth > 0 {
                            if let Some(watcher) = watcher.as_deref_mut() {
                                watcher.watch(&canon);
                            }
                            if let Ok(sub) = fs::read_dir(&location) {
                                stack.push((location, canon, dir_linked, depth - 1, sub));
                            }
                        }
                    }
                    _ if depth > 0 => {
                        if let Some(watcher) = watcher.as_deref_mut() {
                            watcher.watch(&canon);
                        }
                        if let Ok(sub) = fs::read_dir(&location) {
                            stack.push((location, canon, dir_linked, depth - 1, sub));
                        }
                    }
                    _ => {}
                }
            } else if file_type.is_none_or(|kind| kind.is_symlink()) {
                if let Ok(file) = skill_path.canonicalize()
                    && file.is_file()
                {
                    if let Ok(canon) = location.canonicalize() {
                        if let Some(watcher) = watcher.as_deref_mut() {
                            watcher.watch(&canon);
                            if let Some(parent) = file.parent() {
                                watcher.watch(parent);
                            }
                        }
                        let linked = file_type.is_some_and(|kind| kind.is_symlink())
                            || absolute_location(&location).map_or(true, |path| path != canon)
                            || canon.join("SKILL.md") != file;
                        if is_agents_root && depth == 6 {
                            managed.insert(
                                name.to_string_lossy().into_owned(),
                                (canon.clone(), file.clone()),
                            );
                        }
                        files.push(DiscoveredSkill {
                            location,
                            directory: canon,
                            file,
                            project,
                            linked,
                            is_system,
                        });
                    }
                } else if let Some(link) = broken_link(&location) {
                    inventory.broken_links.push(link);
                }
            }
        }
    }
}

#[cfg(test)]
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

    #[cfg(unix)]
    #[test]
    fn scan_distinguishes_skill_copies_from_directory_aliases() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tpui-skill-copies-{}-{}",
            std::process::id(),
            nonce.as_nanos()
        ));
        let name = format!("tpui-test-{}", nonce.as_nanos());
        let target = root.join(".agents/skills").join(&name);
        let copy = root.join(".claude/skills").join(&name);
        let alias = root.join(".codex/skills").join(&name);
        let partial = root.join(".cursor/skills").join(&name);
        let alias_root = root.join(".gemini/skills");
        for folder in [&target, &copy, &partial] {
            fs::create_dir_all(folder.join("scripts")).unwrap();
            fs::write(folder.join("scripts/run"), "echo hello").unwrap();
        }
        for folder in [&target, &copy] {
            fs::write(folder.join("SKILL.md"), format!("---\nname: {name}\n---\n")).unwrap();
        }
        fs::create_dir_all(alias.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        fs::create_dir_all(alias_root.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target.parent().unwrap(), &alias_root).unwrap();
        std::os::unix::fs::symlink(target.join("SKILL.md"), partial.join("SKILL.md")).unwrap();

        let inventory = scan(Some(&root));
        let installations = inventory.skills.iter().filter(|skill| skill.name == name);
        assert_eq!(installations.count(), 3);
        let canonical = inventory
            .skills
            .iter()
            .find(|skill| skill.directory == target)
            .unwrap();
        for path in [alias, alias_root.join(&name)] {
            assert!(
                canonical
                    .locations
                    .iter()
                    .any(|location| location.path == path && location.linked)
            );
        }
        let candidates: Vec<_> = inventory
            .consolidations
            .iter()
            .filter(|candidate| candidate.path.starts_with(&root))
            .collect();
        assert_eq!(candidates.len(), 1);
        let candidate = candidates[0];
        assert_eq!(candidate.path, copy);
        assert_eq!(candidate.target, target);

        fs::write(copy.join("scripts/run"), "echo edits").unwrap();
        assert!(consolidate(candidate).is_err());
        assert_eq!(
            fs::read_to_string(copy.join("scripts/run")).unwrap(),
            "echo edits"
        );
        fs::write(copy.join("scripts/run"), "echo hello").unwrap();
        consolidate(candidate).unwrap();
        assert_eq!(fs::read_link(&copy).unwrap(), target);
        let inventory = scan(Some(&root));
        assert_eq!(
            inventory
                .skills
                .iter()
                .filter(|skill| skill.name == name)
                .count(),
            2
        );
        assert!(
            !inventory
                .consolidations
                .iter()
                .any(|candidate| candidate.path.starts_with(&root))
        );
        fs::remove_dir_all(&root).unwrap();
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

    #[test]
    fn frontmatter_prefix_stops_at_closing_fence_and_handles_edge_cases() {
        let text = "\u{feff}---\r\nname: demo\r\ndescription: hello\r\n---\r\nbody ignored";
        let fm = parse_frontmatter(text);
        assert_eq!(fm.name, "demo");
        assert_eq!(fm.description, "hello");
        assert!(find_frontmatter_end(text.as_bytes()).is_some_and(|end| end < text.len()));

        let no_fm = b"# Title\nNo frontmatter here\n";
        assert!(find_frontmatter_end(no_fm).is_some());

        let no_eof_nl = "---\nname: eof\n---";
        assert_eq!(parse_frontmatter(no_eof_nl).name, "eof");
        assert_eq!(find_frontmatter_end(no_eof_nl.as_bytes()), None);

        let long_desc = "a".repeat(1500);
        let long_fm = format!("---\nname: long\ndescription: {long_desc}\n---\nbody");
        assert_eq!(
            find_frontmatter_end(&long_fm.as_bytes()[..1024]),
            None
        );
        assert!(find_frontmatter_end(long_fm.as_bytes()).is_some_and(|end| end < long_fm.len()));
    }

    #[cfg(unix)]
    #[test]
    fn cached_scan_invalidates_on_skill_copy_and_root_changes() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tpui-skill-cache-{}-{}",
            std::process::id(),
            nonce.as_nanos()
        ));
        let name = format!("tpui-cache-test-{}", nonce.as_nanos());
        let primary = root.join(".agents/skills").join(&name);
        let copy = root.join(".claude/skills").join(&name);
        let missing_root = root.join(".cursor/skills");
        let extra = missing_root.join(format!("{name}-extra"));
        let broken = root.join(".codex/skills").join(format!("{name}-broken"));
        let broken_target = root.join("deferred-target");

        fs::create_dir_all(primary.join("scripts")).unwrap();
        fs::create_dir_all(copy.join("scripts")).unwrap();
        fs::create_dir_all(broken.parent().unwrap()).unwrap();
        fs::write(primary.join("SKILL.md"), format!("---\nname: {name}\ndescription: v1\n---\n")).unwrap();
        fs::write(copy.join("SKILL.md"), format!("---\nname: {name}\ndescription: v1\n---\n")).unwrap();
        fs::write(primary.join("scripts/run"), "same").unwrap();
        fs::write(copy.join("scripts/run"), "same").unwrap();
        std::os::unix::fs::symlink(&broken_target, &broken).unwrap();

        // Warm scan populates cache.
        let first = scan(Some(&root));
        assert_eq!(first.skills.iter().find(|s| s.directory == primary).unwrap().description, "v1");
        assert!(first.consolidations.iter().any(|c| c.path == copy && c.target == primary));
        assert!(first.broken_links.iter().any(|l| l.path == broken));

        // Second scan hits cache and returns identical results.
        let second = scan(Some(&root));
        assert_eq!(second.skills.len(), first.skills.len());
        assert_eq!(second.consolidations.len(), first.consolidations.len());
        assert_eq!(second.broken_links.len(), first.broken_links.len());

        // In-place edit to SKILL.md invalidates cache immediately.
        fs::write(primary.join("SKILL.md"), format!("---\nname: {name}\ndescription: v2\n---\n")).unwrap();
        let third = scan(Some(&root));
        assert_eq!(third.skills.iter().find(|s| s.directory == primary).unwrap().description, "v2");
        assert!(!third.consolidations.iter().any(|c| c.path == copy));

        // Restoring SKILL.md and editing nested copy file updates consolidations.
        fs::write(copy.join("SKILL.md"), format!("---\nname: {name}\ndescription: v2\n---\n")).unwrap();
        let fourth = scan(Some(&root));
        assert!(fourth.consolidations.iter().any(|c| c.path == copy && c.target == primary));
        fs::write(copy.join("scripts/run"), "diff").unwrap();
        let fifth = scan(Some(&root));
        assert!(!fifth.consolidations.iter().any(|c| c.path == copy));

        // Creating a previously missing root discovers its skills.
        fs::create_dir_all(&extra).unwrap();
        fs::write(extra.join("SKILL.md"), format!("---\nname: {name}-extra\n---\n")).unwrap();
        let sixth = scan(Some(&root));
        assert!(sixth.skills.iter().any(|s| s.name == format!("{name}-extra")));

        // Creating target of a broken symlink clears broken link and discovers skill.
        fs::create_dir_all(&broken_target).unwrap();
        fs::write(broken_target.join("SKILL.md"), format!("---\nname: {name}-broken\n---\n")).unwrap();
        let seventh = scan(Some(&root));
        assert!(!seventh.broken_links.iter().any(|l| l.path == broken));
        assert!(seventh.skills.iter().any(|s| s.name == format!("{name}-broken")));

        fs::remove_dir_all(&root).unwrap();
    }
}
