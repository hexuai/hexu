use crate::agent_data::AgentData;
use crate::ask::{Ask, RenameTarget};
use crate::client::{
    ArchiveTarget, DaemonClientHandle, DaemonEvent, LiveItem, PluginNews, TerminalSlot,
    TimelinePage, UiCommand, shown_address,
};
use crate::clipboard::PastedImage;
use crate::compaction;
use crate::config::{AppConfig, SendBehavior, SidebarSort, WorkspaceIsolation};
use crate::connection::Connection;
use crate::cpu_limit::CpuLimit;
use crate::dictation::ListenMode;
use crate::diff_cache::{FNV_OFFSET, fnv_bytes, with_explorer_state};
use crate::folder_sizes::FolderSizes;
use crate::frame_stats::FrameStats;
use crate::fs_stats::{FsMonitor, SampleMode};
use crate::host_layout::HostLayout;
use crate::icons::Icon;
use crate::markdown::{CachedMarkdown, first_text};
use crate::plugin_facts;
use crate::plugins::{
    AliasesState, CleanupState, PluginCatalogEntry, PluginListItem, PluginLogEntry, ScanAgent,
    AliasChange, AliasCommand, StuckAgent, SubscriptionsStateView, expand_draft_alias,
};
use crate::processes::{Owner, ProcessMonitor};
use crate::protocol::{
    AgentMetric, AgentPermissionRequest, AgentSnapshot, AgentStatus, BranchItem, CheckoutStatus,
    CreateAgentParams, CreateWorkspaceParams, DaemonConfig, DaemonStatus, DiffCompare, DiffScope,
    FileEntry, GithubRepoItem, ParsedDiffFile, PermissionAnswer, ProjectDescriptor,
    ProjectPlacement, ProviderSnapshotEntry, ProviderSubagentDescriptor, ScheduleRun,
    ScheduleSummary, ScheduleTarget, ServerInfo, SwitchProviderParams, TerminalInfo,
    TimelineCursor, TimelineEntryPayload, TimelineItem, TodoItem, ToolCallDetail, UploadedImage,
    WorkspaceDescriptor, WorkspaceSource, WorktreeAction,
};
use crate::scratch::Scratch;
use crate::search::DaemonSearch;
use crate::session::{forget, recall};
use crate::sidebar_tree::SidebarTree;
use crate::subagents::Subagents;
use crate::tabs_layout::{
    BroadcastState, PaneContent, SplitAxis, SplitDropZone, SplitLayout, SplitPreset, TabGroupColor,
    TabGroupsState,
};
use crate::theme::{Palette, ThemeKind};
use crate::tracked::{Agents, ProviderSubagents};
use crate::ui::explorer;
use crate::ui::processes::{ProcessPage, ProcessView};
use crate::ui::widgets::{SUMMARY_LENGTH, single_line_summary};
use crate::units::Units;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What happens when the daemon has listed its agents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnAgents {
    OpenFirst,
    /// Loads what the restored view shows.
    RestoreView,
    Nothing,
}

#[derive(Clone, Debug)]
pub enum ConnectionState {
    Connecting(String),
    Connected(ServerInfo),
    Disconnected(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SidebarGrouping {
    #[default]
    ByProject,
    ByStatus,
    /// By how long ago the user was there. What was quiet for a week is folded.
    ByActivity,
    Flat,
}

impl SidebarGrouping {
    pub const fn label(self) -> &'static str {
        match self {
            Self::ByProject => "Project",
            Self::ByStatus => "Status",
            Self::ByActivity => "Activity",
            Self::Flat => "Flat",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::ByProject => Self::ByStatus,
            Self::ByStatus => Self::ByActivity,
            Self::ByActivity => Self::Flat,
            Self::Flat => Self::ByProject,
        }
    }
}

/// Percent of one core from which an agent counts as busy.
const BUSY_CPU: f32 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActiveView {
    #[default]
    Conversation,
    NewWorkspace,
    BetterPaseoTasks,
    Schedules,
    Processes,
    Skills,
    Subscriptions,
    Aliases,
    Cleanup,
    Yolo,
    AotPlugin,
    Settings,
    AgentGraph,
    Arena,
    Spydr,
    Terminal,
    Browser,
    Statistics,
    Map,
    Sweep,
    ImportSessions,
    BugReports,
}

impl ActiveView {
    #[cfg(test)]
    pub const ALL: [Self; 22] = [
        Self::Conversation,
        Self::NewWorkspace,
        Self::BetterPaseoTasks,
        Self::Schedules,
        Self::Processes,
        Self::Skills,
        Self::Subscriptions,
        Self::Aliases,
        Self::Cleanup,
        Self::Yolo,
        Self::AotPlugin,
        Self::Settings,
        Self::AgentGraph,
        Self::Arena,
        Self::Spydr,
        Self::Terminal,
        Self::Browser,
        Self::Statistics,
        Self::Map,
        Self::Sweep,
        Self::ImportSessions,
        Self::BugReports,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleDerivedState {
    Active,
    Paused,
    Expired,
    Finished,
    TargetGone,
}

impl ScheduleDerivedState {
    pub const fn is_runnable(self) -> bool {
        matches!(self, Self::Active | Self::Paused)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Paused => "Paused",
            Self::Expired => "Expired",
            Self::Finished => "Finished",
            Self::TargetGone => "Agent gone",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScheduleLogsState {
    pub runs: Vec<ScheduleRun>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SchedulesState {
    pub items: Vec<ScheduleSummary>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub last_fetched: Option<Instant>,
    pub logs: HashMap<String, ScheduleLogsState>,
    pub pending_actions: HashSet<String>,
    pub editor: Option<ScheduleDraft>,
    pub next_save_seq: u64,
    pub saving_seq: Option<u64>,
}

/// The schedule open in the editor.
#[derive(Clone, Debug, Default)]
pub struct ScheduleDraft {
    /// `None` for a new one.
    pub id: Option<String>,
    pub name: String,
    pub prompt: String,
    /// Cron expression or English (empty preserves interval cadence).
    pub when: String,
    /// Preset button choice (`when` unused unless custom).
    pub picked: crate::cron::Picked,
    /// Shows the cron expression and the time zone.
    pub details: bool,
    pub timezone: String,
    pub cwd: String,
    pub provider: String,
    pub saving: bool,
    pub save_seq: u64,
    pub error: Option<String>,
    /// Puts the cursor into the task once.
    pub wants_focus: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RemoteResourcesState {
    pub hostname: Option<String>,
    pub in_flight: bool,
    pub last_requested: Option<Instant>,
    pub unsupported: Option<String>,
    pub received_any: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DaemonDbCompactReply {
    pub mode: String,
    pub wal_truncated: bool,
    pub wal_busy: bool,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub wal_before_bytes: u64,
    pub wal_after_bytes: u64,
    pub free_before_bytes: u64,
    pub free_after_bytes: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct DaemonDbCompactState {
    pub in_flight: bool,
    pub mode: Option<crate::ask::DatabaseCompactMode>,
    pub seq: u64,
    pub last_result: Option<Result<DaemonDbCompactReply, String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExplorerTab {
    #[default]
    #[serde(alias = "Terminals", alias = "Browser")]
    Files,
    Changes,
    Tasks,
    Disk,
    Processes,
    Subagents,
    Board,
    Sortie,
    Cua,
    Memory,
}

/// How long a running agent can stay silent before the UI flags it as quiet/stalled.
pub const QUIET_WORKING_THRESHOLD_SECS: i64 = 180;
/// Client-side timeout for agent control mutations (`set_agent_model`/`mode`/`thinking`).
pub const CONTROL_REQUEST_TIMEOUT: Duration = Duration::from_secs(35);

#[derive(Clone, Debug, PartialEq, Eq)]
enum PendingControlChange {
    Model {
        previous: Option<String>,
        requested: Option<String>,
    },
    Mode {
        previous: Option<String>,
        requested: String,
    },
    Thinking {
        previous: Option<String>,
        previous_effective: Option<String>,
        requested: Option<String>,
    },
}

impl PendingControlChange {
    const fn label(&self) -> &'static str {
        match self {
            Self::Model { .. } => "model",
            Self::Mode { .. } => "mode",
            Self::Thinking { .. } => "thinking level",
        }
    }
}

#[derive(Clone, Debug)]
struct PendingControlRequest {
    agent_id: String,
    change: PendingControlChange,
    sent_at: Instant,
}

#[derive(Clone, Debug)]
pub struct AgentEntry {
    pub snapshot: AgentSnapshot,
    pub project: Option<ProjectPlacement>,
    pub title_lower: String,
    pub project_label: String,
    /// Last activity in Unix seconds.
    pub updated_secs: Option<i64>,
}

impl AgentEntry {
    /// The project's identity colour and initial, used where it has no image.
    pub fn identity(&self) -> (egui::Color32, char) {
        (
            crate::theme::identity_color(&self.project_label),
            crate::sidebar_tree::identity_initial(&self.project_label),
        )
    }

    /// Whether each word of `query`, which is in lower case, is in the title, project or provider.
    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|word| self.title_lower.contains(word))
    }

    fn search_text(snapshot: &AgentSnapshot, project_label: &str) -> String {
        let mut title_lower = String::with_capacity(
            snapshot.display_title().len() + project_label.len() + snapshot.provider.len() + 2,
        );
        title_lower.push_str(snapshot.display_title());
        title_lower.push(' ');
        title_lower.push_str(project_label);
        title_lower.push(' ');
        title_lower.push_str(&snapshot.provider);
        title_lower.make_ascii_lowercase();
        title_lower
    }

    pub fn from_snapshot(snapshot: AgentSnapshot, project: Option<ProjectPlacement>) -> Self {
        let project_label = project
            .as_ref()
            .and_then(|p| p.effective_name().map(ToOwned::to_owned))
            .unwrap_or_else(|| snapshot.project_name().to_owned());
        let title_lower = Self::search_text(&snapshot, &project_label);
        let updated_secs = snapshot
            .updated_at
            .as_deref()
            .or(snapshot.created_at.as_deref())
            .and_then(parse_iso_secs);
        Self {
            snapshot,
            project,
            title_lower,
            project_label,
            updated_secs,
        }
    }
}

#[derive(Clone, Debug)]
pub struct UserImage {
    pub id: String,
    pub file_name: String,
    pub mime_type: String,
    pub size: u64,
    pub path: String,
    /// In-memory bytes kept from local paste/drop so the preview works immediately.
    pub bytes: Option<Arc<[u8]>>,
    /// Known pixel dimensions when pasted/dropped locally.
    pub width: u32,
    pub height: u32,
    /// `bytes://` URI when `bytes` is present, or `file://` URI for local paths.
    pub uri: String,
}

impl UserImage {
    pub fn from_pasted(img: &PastedImage) -> Self {
        Self {
            id: format!("pasted-{}", img.id),
            file_name: "image.png".to_owned(),
            mime_type: "image/png".to_owned(),
            size: img.png_bytes.len() as u64,
            path: String::new(),
            bytes: Some(Arc::clone(&img.png_bytes)),
            width: img.width,
            height: img.height,
            uri: img.uri.clone(),
        }
    }

    pub fn from_uploaded(img: UploadedImage) -> Self {
        let uri = if img.path.is_empty() {
            String::new()
        } else {
            crate::media::resolve_image_uri(&img.path, None)
        };
        Self {
            id: img.id,
            file_name: img.file_name,
            mime_type: img.mime_type,
            size: img.size,
            path: img.path,
            bytes: None,
            width: 0,
            height: 0,
            uri,
        }
    }

    pub fn display_name(&self) -> &str {
        if !self.file_name.is_empty() {
            return &self.file_name;
        }
        if !self.path.is_empty()
            && let Some(name) = std::path::Path::new(&self.path)
                .file_name()
                .and_then(|n| n.to_str())
            && !name.is_empty()
        {
            return name;
        }
        "image"
    }

    pub fn is_local_file(&self) -> bool {
        !self.path.is_empty() && std::path::Path::new(&self.path).is_file()
    }

    fn extension_hint(&self) -> &str {
        if let Some(ext) = std::path::Path::new(self.display_name())
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
        {
            return ext;
        }
        match self.mime_type.as_str() {
            "image/jpeg" | "image/jpg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/svg+xml" => "svg",
            _ => "png",
        }
    }

    /// Returns a loadable `(uri, bytes)` pair for `egui::Image` and the lightbox.
    pub fn load_source(
        &self,
        remote: Option<&Arc<[u8]>>,
    ) -> Option<(String, Option<Arc<[u8]>>)> {
        if let Some(bytes) = &self.bytes {
            let uri = if self.uri.starts_with("bytes://") {
                self.uri.clone()
            } else {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                self.id.hash(&mut h);
                self.path.hash(&mut h);
                format!("bytes://paseo-user-img-{:016x}.{}", h.finish(), self.extension_hint())
            };
            return Some((uri, Some(Arc::clone(bytes))));
        }
        if self.is_local_file() {
            let uri = if self.uri.starts_with("file://") {
                self.uri.clone()
            } else {
                crate::media::resolve_image_uri(&self.path, None)
            };
            return Some((uri, None));
        }
        if let Some(bytes) = remote {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.id.hash(&mut h);
            self.path.hash(&mut h);
            let uri = format!(
                "bytes://paseo-remote-img-{:016x}.{}",
                h.finish(),
                self.extension_hint()
            );
            return Some((uri, Some(Arc::clone(bytes))));
        }
        None
    }
}

/// Keeps local bytes/dimensions or previously loaded image entries when an echo/reload has less metadata.
fn merge_user_images(incoming: &mut Vec<UserImage>, existing: &[UserImage]) {
    if existing.is_empty() {
        return;
    }
    if incoming.is_empty() {
        *incoming = existing.to_vec();
        return;
    }
    let same_len = incoming.len() == existing.len();
    for (idx, inc) in incoming.iter_mut().enumerate() {
        let matched = if !inc.id.is_empty() {
            existing.iter().find(|old| old.id == inc.id)
        } else {
            None
        }
        .or_else(|| same_len.then(|| &existing[idx]));
        let Some(old) = matched else {
            continue;
        };
        if inc.path.is_empty() && !old.path.is_empty() {
            inc.path.clone_from(&old.path);
            if inc.uri.is_empty() {
                inc.uri = crate::media::resolve_image_uri(&inc.path, None);
            }
        }
        if inc.file_name.is_empty() && !old.file_name.is_empty() {
            inc.file_name.clone_from(&old.file_name);
        }
        if inc.mime_type.is_empty() && !old.mime_type.is_empty() {
            inc.mime_type.clone_from(&old.mime_type);
        }
        if inc.size == 0 && old.size > 0 {
            inc.size = old.size;
        }
        if inc.width == 0 && old.width > 0 {
            inc.width = old.width;
            inc.height = old.height;
        }
        if inc.bytes.is_none() && old.bytes.is_some() {
            inc.bytes.clone_from(&old.bytes);
            if old.uri.starts_with("bytes://") {
                inc.uri.clone_from(&old.uri);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum RemoteImageState {
    Pending,
    Loaded(Arc<[u8]>),
    Failed(String),
}

#[derive(Clone, Debug)]
pub enum TimelineRowKind {
    User {
        text: String,
        images: Vec<UserImage>,
        /// The id it was sent from here with, until the daemon has it in the history.
        sent: Option<String>,
    },
    Assistant {
        md: CachedMarkdown,
        /// Text with another id is another message.
        message_id: Option<String>,
    },
    Reasoning {
        md: CachedMarkdown,
        expanded: bool,
    },
    ToolCall {
        call_id: String,
        name: String,
        status: String,
        summary: String,
        detail: Option<ToolCallDetail>,
        error: Option<String>,
        timing: ToolTiming,
        /// Lines added and removed, for edits.
        diff_stats: (usize, usize),
        expanded: bool,
    },
    Todo {
        items: Vec<TodoItem>,
    },
    Error {
        message: String,
    },
    Notification {
        level: String,
        message: String,
    },
    /// A note between two rules, such as a compaction or an account switch.
    Marker {
        icon: Icon,
        text: String,
    },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ToolTiming {
    pub start_ms: Option<i64>,
    pub finish_ms: Option<i64>,
}

impl ToolTiming {
    fn observe(&mut self, status: &str, at_ms: Option<i64>) {
        match status {
            "running" => self.start_ms = self.start_ms.or(at_ms),
            "completed" | "failed" | "canceled" => self.finish_ms = self.finish_ms.or(at_ms),
            _ => {}
        }
    }
}

#[derive(Clone, Debug)]
pub struct TimelineRow {
    pub id: u64,
    /// Local wall-clock time, with the date when it is not today.
    pub time: String,
    /// Unix timestamp in seconds, for turn duration and live working timers.
    pub ts_secs: Option<i64>,
    pub last_height: f32,
    pub kind: TimelineRowKind,
    pub turn_id: Option<String>,
    pub turn_metrics: Vec<AgentMetric>,
}

/// True if `next` continues `shown` (not all providers supply message IDs).
fn continues(shown: Option<&str>, next: Option<&str>) -> bool {
    next.is_none() || next == shown
}

fn is_delivered_prompt_call_id(call_id: &str) -> bool {
    call_id.starts_with("paseo-agent-message:")
        || call_id.starts_with("paseo-change-request:")
        || call_id.starts_with("paseo-system:")
}

/// Out-of-band rows that can land mid-stream without starting a new assistant reply.
fn is_assistant_stream_interruption(kind: &TimelineRowKind) -> bool {
    match kind {
        TimelineRowKind::Notification { .. } => true,
        TimelineRowKind::ToolCall { call_id, .. } => is_delivered_prompt_call_id(call_id),
        TimelineRowKind::Marker { icon: Icon::Plug, .. } => true,
        TimelineRowKind::Marker { icon: Icon::ArrowRightLeft, text } => {
            !text.starts_with("Switched from ")
        }
        _ => false,
    }
}

/// Row index that an incoming `AssistantMessage` chunk continues, if any.
/// Adjacent chunks merge per [`continues`]; crossing an out-of-band interruption row
/// (notice, plugin marker, or daemon-delivered agent/system message) requires an
/// explicit matching provider `message_id` so a separate reply never merges.
fn find_continuing_assistant_index(
    rows: &[TimelineRow],
    message_id: Option<&str>,
    turn_id: Option<&str>,
) -> Option<usize> {
    let last_idx = rows.len().checked_sub(1)?;
    let mut idx = last_idx;
    while is_assistant_stream_interruption(&rows[idx].kind) {
        idx = idx.checked_sub(1)?;
    }
    let skipped = idx < last_idx;
    let candidate = &rows[idx];
    if !candidate.turn_metrics.is_empty()
        || candidate.turn_id.as_deref().zip(turn_id).is_some_and(|(a, b)| a != b)
    {
        return None;
    }
    let TimelineRowKind::Assistant { message_id: shown, .. } = &candidate.kind else {
        return None;
    };
    let matches_id = if skipped {
        message_id.is_some() && shown.as_deref() == message_id
    } else {
        continues(shown.as_deref(), message_id)
    };
    matches_id.then_some(idx)
}

impl TimelineRow {
    /// True if sent locally and unconfirmed in history.
    const fn is_sent(&self) -> bool {
        matches!(self.kind, TimelineRowKind::User { sent: Some(_), .. })
    }

    /// Whether `item` is this message, sent from here. Older daemons do not tell its id.
    fn is_confirmed_by(&self, item: &TimelineItem) -> bool {
        let (
            TimelineRowKind::User { text, sent: Some(id), .. },
            TimelineItem::UserMessage { text: theirs, message_id, client_message_id, .. },
        ) = (&self.kind, item)
        else {
            return false;
        };
        match client_message_id {
            Some(theirs) => theirs == id,
            None => message_id.as_ref() == Some(id) || theirs == text,
        }
    }
}

/// History page size.
const TIMELINE_PAGE: u32 = 100;
/// How many round trips are kept.
pub const RTT_HISTORY: usize = 24;
const SUBSCRIPTIONS_INTERVAL: Duration = Duration::from_secs(15);

/// Where someone stopped reading a conversation.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Reading {
    pub row: u64,
    /// Row top offset from viewport top.
    pub top: f32,
    /// How many rows were loaded.
    pub rows: usize,
}

/// The key that [`crate::session`] keeps an agent's [`Reading`] under.
pub fn reading_key(agent_id: &str) -> String {
    format!("reading/{agent_id}")
}

/// The key that [`crate::session`] keeps an open row under.
pub fn open_key(row_id: u64) -> String {
    format!("open/{row_id:016x}")
}

/// Pending scroll restoration to a [`Reading`].
#[derive(Clone, Debug)]
pub struct Restoring {
    pub reading: Reading,
    since: Option<Instant>,
    /// Where the next pass scrolls to.
    pub offset: Option<f32>,
    moved: bool,
}

#[cfg(test)]
impl Restoring {
    pub const fn for_test(reading: Reading) -> Self {
        Self {
            reading,
            since: None,
            offset: None,
            moved: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AgentTimeline {
    pub rows: Vec<TimelineRow>,
    pub loaded: bool,
    /// Why the history could not be loaded.
    pub error: Option<String>,
    /// Whether the view is at the end and stays there when rows are added. It does not move there
    /// by this alone, see [`Self::go_to_end`].
    pub stick_to_bottom: bool,
    /// Set until the view has moved to the end.
    pub to_end: bool,
    /// Bumped by [`Self::go_to_end`] so split panes showing the same agent each jump independently.
    pub to_end_seq: u64,
    pub restoring: Option<Restoring>,
    seed: u64,
    /// Whether the daemon has sent every change since the history was loaded.
    current: bool,
    fetching: bool,
    /// When the current `FetchTimeline` request was sent, so a stalled request cannot wedge preloading.
    fetching_since: Option<Instant>,
    /// What arrived while the history was on its way, which it may not have.
    meanwhile: Vec<LiveItem>,
    /// The newest entry shown.
    end: Option<TimelineCursor>,
    /// The oldest entry shown, if there are older ones.
    older: Option<TimelineCursor>,
    fetching_older: bool,
    /// Metadata of the last tail page loaded, enabling zero-churn no-op reconciliation.
    loaded_start: Option<TimelineCursor>,
    loaded_has_older: bool,
    loaded_entry_count: usize,
    loaded_fingerprint: u64,
    /// Number of unconfirmed `sent: Some(_)` user rows, avoiding O(N) scans in `confirm`.
    unconfirmed_sent: usize,
    /// Maps non-empty `ToolCall.call_id` to its index in `rows` for O(1) updates.
    call_id_index: HashMap<String, usize>,
    /// Index of the newest non-empty `Todo` row for O(1) `latest_todos`.
    latest_todo_row: Option<usize>,
    /// Incrementally extracted tasks from task-mutating tool calls (`TodoWrite`, `update_steps`, etc.).
    extracted_tasks: crate::ui::explorer::tasks::ExtractedTaskState,
    /// Index of the newest `User` row for O(1) `last_user` lookup.
    last_user_row: Option<usize>,
    /// Cached timestamp parse/format for repeated identical timestamps.
    last_ts_raw: String,
    last_ts_secs: Option<i64>,
    last_clock: String,
    /// Latest observed timeline activity timestamp (Unix seconds), for stalled/quiet detection.
    pub last_activity_secs: Option<i64>,
}

impl AgentTimeline {
    pub fn new(agent_id: &str) -> Self {
        Self {
            rows: Vec::new(),
            loaded: false,
            error: None,
            stick_to_bottom: true,
            to_end: false,
            to_end_seq: 0,
            restoring: None,
            seed: fnv_bytes(FNV_OFFSET, agent_id.as_bytes()),
            current: false,
            fetching: false,
            fetching_since: None,
            meanwhile: Vec::new(),
            end: None,
            older: None,
            fetching_older: false,
            loaded_start: None,
            loaded_has_older: false,
            loaded_entry_count: 0,
            loaded_fingerprint: 0,
            unconfirmed_sent: 0,
            call_id_index: HashMap::new(),
            latest_todo_row: None,
            extracted_tasks: crate::ui::explorer::tasks::ExtractedTaskState::default(),
            last_user_row: None,
            last_ts_raw: String::new(),
            last_ts_secs: None,
            last_clock: String::new(),
            last_activity_secs: None,
        }
    }

    /// Recomputes auxiliary row indices after bulk replacement, prepending, or removal.
    pub fn rebuild_indices(&mut self) {
        self.unconfirmed_sent = 0;
        self.call_id_index.clear();
        self.latest_todo_row = None;
        self.extracted_tasks.clear();
        self.last_user_row = None;
        let mut latest_secs = self.last_activity_secs;
        for (idx, row) in self.rows.iter().enumerate() {
            if let Some(ts) = row.ts_secs {
                latest_secs = Some(latest_secs.map_or(ts, |prev| prev.max(ts)));
            }
            match &row.kind {
                TimelineRowKind::User { sent, .. } => {
                    if sent.is_some() {
                        self.unconfirmed_sent += 1;
                    }
                    self.last_user_row = Some(idx);
                }
                TimelineRowKind::ToolCall {
                    call_id,
                    name,
                    detail,
                    ..
                } => {
                    if !call_id.is_empty() {
                        self.call_id_index.insert(call_id.clone(), idx);
                    }
                    self.extracted_tasks
                        .observe_tool_call(idx, call_id, name, detail.as_ref());
                }
                TimelineRowKind::Todo { items } if !items.is_empty() => {
                    self.latest_todo_row = Some(idx);
                }
                _ => {}
            }
        }
        self.last_activity_secs = latest_secs;
    }

    /// Newest non-empty task list in O(1).
    pub fn latest_todos(&self) -> Option<&[TodoItem]> {
        let idx = self.latest_todo_row?;
        match &self.rows.get(idx)?.kind {
            TimelineRowKind::Todo { items } if !items.is_empty() => Some(items.as_slice()),
            _ => None,
        }
    }

    /// Newest non-empty task list from either canonical `Todo` rows or task-mutating tool calls,
    /// in O(1).
    pub fn task_items(&self) -> &[TodoItem] {
        let todo = self.latest_todo_row.and_then(|idx| match &self.rows.get(idx)?.kind {
            TimelineRowKind::Todo { items } if !items.is_empty() => Some((idx, items.as_slice())),
            _ => None,
        });
        let extracted = self.extracted_tasks.latest();
        match (todo, extracted) {
            (Some((t_idx, t_items)), Some((e_idx, e_items))) => {
                if e_idx > t_idx { e_items } else { t_items }
            }
            (Some((_, items)), None) | (None, Some((_, items))) => items,
            (None, None) => &[],
        }
    }

    /// Index of the newest `User` row strictly before `limit` (O(1) on the common full-slice path).
    pub fn last_user_index(&self, limit: usize) -> Option<usize> {
        if let Some(idx) = self.last_user_row
            && idx < limit
        {
            return Some(idx);
        }
        self.rows[..limit.min(self.rows.len())]
            .iter()
            .rposition(|row| matches!(row.kind, TimelineRowKind::User { .. }))
    }

    /// True if last user message is the compact command.
    fn asked_to_compact(&self) -> bool {
        self.last_user_index(self.rows.len()).is_some_and(|index| {
            matches!(&self.rows[index].kind, TimelineRowKind::User { text, .. } if text.trim_start().starts_with("/compact"))
        })
    }

    fn resolve_timestamp(&mut self, timestamp: &str) -> (String, Option<i64>) {
        if !timestamp.is_empty() && timestamp == self.last_ts_raw {
            return (self.last_clock.clone(), self.last_ts_secs);
        }
        let parsed = timestamp.parse::<jiff::Timestamp>().ok();
        let ts_secs = parsed.map(jiff::Timestamp::as_second);
        let clock = parsed.map_or_else(String::new, clock_time_from_timestamp);
        self.last_ts_raw.clear();
        self.last_ts_raw.push_str(timestamp);
        self.last_ts_secs = ts_secs;
        self.last_clock.clone_from(&clock);
        (clock, ts_secs)
    }

    /// The place in the history before which messages are not loaded, if there are any.
    pub fn older_than(&self) -> Option<u64> {
        self.older.as_ref().map(|cursor| cursor.seq)
    }

    /// Forgets what was asked for on a connection that is gone.
    fn disconnected(&mut self) {
        self.current = false;
        self.fetching = false;
        self.fetching_since = None;
        self.fetching_older = false;
        self.meanwhile.clear();
    }

    fn failed(&mut self, reason: String) {
        // Scrolling up can request the older page again.
        if !std::mem::take(&mut self.fetching_older) {
            self.fetching = false;
            self.fetching_since = None;
            self.meanwhile.clear();
            self.error = Some(reason);
        }
    }

    pub const fn is_fetching(&self) -> bool {
        self.fetching
    }

    /// Whether a fetch is actively in flight and has not stalled past the queue backoff window.
    fn is_actively_fetching(&self) -> bool {
        const FETCH_STALL: Duration = Duration::from_secs(8);
        self.fetching && self.fetching_since.is_none_or(|since| since.elapsed() < FETCH_STALL)
    }

    /// Whether the page above the rows is on its way.
    pub const fn is_fetching_older(&self) -> bool {
        self.fetching_older
    }

    /// Builds a timeline from `page` off the UI thread (pre-parsing markdown, diff stats,
    /// timestamps, and indices without accessing UI thread-local session state).
    pub fn build_prepared(agent_id: &str, page: TimelinePage) -> Self {
        let mut tl = Self::new(agent_id);
        let fp = page_fingerprint(&page);
        let entry_count = page.entries.len();
        for entry in page.entries {
            tl.push_measured_item_inner(
                entry.item,
                &entry.timestamp,
                Some(entry.seq_start),
                entry.turn_id,
                entry.turn_metrics,
                false,
            );
        }
        tl.loaded_start = page.start.clone();
        tl.loaded_has_older = page.has_older;
        tl.loaded_entry_count = entry_count;
        tl.loaded_fingerprint = fp;
        tl.older = page.start.filter(|_| page.has_older);
        tl.end = page.end;
        tl.loaded = true;
        tl
    }

    /// Installs a pre-built cached timeline onto `self` on the UI thread if fresher data is not
    /// already present. Restores per-row open flags and preserves in-flight fetch/send state.
    pub fn apply_cached(&mut self, agent_id: &str, mut prepared: Self) -> bool {
        if self.loaded && (!self.rows.is_empty() || self.current || prepared.rows.is_empty()) {
            return false;
        }
        for row in &mut prepared.rows {
            if let TimelineRowKind::ToolCall { expanded, .. }
            | TimelineRowKind::Reasoning { expanded, .. } = &mut row.kind
            {
                *expanded = crate::session::recall_open_flag(row.id);
            }
        }
        if self.unconfirmed_sent > 0 {
            let sent: Vec<TimelineRow> = self
                .rows
                .extract_if(.., |row| row.is_sent())
                .collect();
            for row in sent {
                if let TimelineRowKind::User { text, images, .. } = &row.kind
                    && let Some(existing) = prepared.rows.iter_mut().rev().find(|r| {
                        matches!(&r.kind, TimelineRowKind::User { text: t, .. } if t == text)
                    })
                {
                    if let TimelineRowKind::User { images: target, .. } = &mut existing.kind {
                        merge_user_images(target, images);
                    }
                } else {
                    prepared.rows.push(row);
                }
            }
            prepared.rebuild_indices();
        }
        self.rows = prepared.rows;
        self.unconfirmed_sent = prepared.unconfirmed_sent;
        self.call_id_index = prepared.call_id_index;
        self.latest_todo_row = prepared.latest_todo_row;
        self.extracted_tasks = prepared.extracted_tasks;
        self.last_user_row = prepared.last_user_row;
        self.last_ts_raw = prepared.last_ts_raw;
        self.last_ts_secs = prepared.last_ts_secs;
        self.last_clock = prepared.last_clock;
        self.older = prepared.older;
        self.end = prepared.end;
        self.loaded_start = prepared.loaded_start;
        self.loaded_has_older = prepared.loaded_has_older;
        self.loaded_entry_count = prepared.loaded_entry_count;
        self.loaded_fingerprint = prepared.loaded_fingerprint;
        self.loaded = true;
        self.error = None;
        if !self.meanwhile.is_empty() {
            let pending = self.meanwhile.clone();
            let was_fetching = std::mem::replace(&mut self.fetching, false);
            for live in pending {
                self.push_live(live);
            }
            self.fetching = was_fetching;
        }
        self.restore_view(agent_id);
        true
    }

    /// Returns whether `page` matches the tail currently loaded in this timeline.
    fn matches_loaded(&self, page: &TimelinePage) -> bool {
        !page.is_older
            && self.loaded
            && self.unconfirmed_sent == 0
            && self.meanwhile.is_empty()
            && page.end.is_some()
            && self.end == page.end
            && self.loaded_start == page.start
            && self.loaded_has_older == page.has_older
            && self.loaded_entry_count == page.entries.len()
            && self.loaded_fingerprint == page_fingerprint(page)
    }

    fn mark_loaded_unchanged(&mut self) {
        self.error = None;
        self.fetching = false;
        self.fetching_since = None;
        self.fetching_older = false;
    }

    /// Replaces the rows with `page`, or puts it above them. Rows that stay keep what was worked
    /// out for them.
    fn load(&mut self, agent_id: &str, page: TimelinePage) {
        if page.is_older && !std::mem::take(&mut self.fetching_older) {
            return; // The rows it belongs above are gone.
        }
        let fp = if page.is_older { 0 } else { page_fingerprint(&page) };
        let entry_count = page.entries.len();
        if !page.is_older
            && self.loaded
            && self.unconfirmed_sent == 0
            && self.meanwhile.is_empty()
            && page.end.is_some()
            && self.end == page.end
            && self.loaded_start == page.start
            && self.loaded_has_older == page.has_older
            && self.loaded_entry_count == entry_count
            && self.loaded_fingerprint == fp
        {
            self.mark_loaded_unchanged();
            return;
        }
        let mut old = std::mem::take(&mut self.rows);
        self.unconfirmed_sent = 0;
        self.call_id_index.clear();
        self.latest_todo_row = None;
        self.extracted_tasks.clear();
        self.last_user_row = None;
        // What was sent since the page was asked for is not in it.
        let sent = if page.is_older {
            Vec::new()
        } else {
            let is_missing =
                |row: &mut TimelineRow| row.is_sent() && !page.entries.iter().any(|e| row.is_confirmed_by(&e.item));
            old.extract_if(.., is_missing).collect()
        };
        for entry in page.entries {
            self.push_measured_item(
                entry.item, &entry.timestamp, Some(entry.seq_start), entry.turn_id, entry.turn_metrics,
            );
        }
        self.rows.extend(sent);
        let page_start = page.start.clone();
        self.older = page.start.filter(|_| page.has_older);
        if page.is_older {
            self.rows.extend(old);
            self.rebuild_indices();
            if !self.stick_to_bottom {
                self.restore_view(agent_id);
            }
            return;
        }
        let mut old_by_id: HashMap<u64, TimelineRow> = HashMap::with_capacity(old.len());
        let mut old_user_images: Vec<(String, Vec<UserImage>)> = Vec::new();
        for row in old {
            if let TimelineRowKind::User { text, images, .. } = &row.kind
                && !images.is_empty()
            {
                old_user_images.push((text.clone(), images.clone()));
            }
            old_by_id.insert(row.id, row);
        }
        for row in &mut self.rows {
            if let Some(before) = old_by_id.remove(&row.id) {
                row.last_height = before.last_height;
                if let TimelineRowKind::Assistant { md, .. } = &row.kind
                    && matches!(&before.kind, TimelineRowKind::Assistant { md: old, .. } if old.source == md.source)
                {
                    row.kind = before.kind;
                } else if let TimelineRowKind::Reasoning { md, .. } = &row.kind
                    && matches!(&before.kind, TimelineRowKind::Reasoning { md: old, .. } if old.source == md.source)
                {
                    row.kind = before.kind;
                } else if let (
                    TimelineRowKind::User { images, .. },
                    TimelineRowKind::User { images: prev, .. },
                ) = (&mut row.kind, &before.kind)
                {
                    merge_user_images(images, prev);
                } else if let (
                    TimelineRowKind::ToolCall { timing, .. },
                    TimelineRowKind::ToolCall { timing: old, .. },
                ) = (&mut row.kind, &before.kind)
                {
                    timing.start_ms = old.start_ms.or(timing.start_ms);
                    timing.finish_ms = old.finish_ms.or(timing.finish_ms);
                }
            } else if let TimelineRowKind::User { text, images, .. } = &mut row.kind
                && let Some(pos) = old_user_images.iter().position(|(t, _)| t == text)
            {
                let (_, prev) = old_user_images.remove(pos);
                merge_user_images(images, &prev);
            }
        }
        self.rebuild_indices();
        self.end = page.end;
        self.loaded_start = page_start;
        self.loaded_has_older = page.has_older;
        self.loaded_entry_count = entry_count;
        self.loaded_fingerprint = fp;
        self.loaded = true;
        self.error = None;
        self.fetching = false;
        self.fetching_since = None;
        self.fetching_older = false;
        for live in std::mem::take(&mut self.meanwhile) {
            self.push_live(live);
        }
        self.restore_view(agent_id);
    }

    /// The first row that `live` will change, if it changes nothing but the rows from there on.
    fn first_changed_by(&self, live: &LiveItem) -> Option<usize> {
        let last = self.rows.len().saturating_sub(1);
        if !live.turn_metrics.is_empty() {
            return None;
        }
        match &live.item {
            TimelineItem::AssistantMessage { message_id, .. } => Some(
                find_continuing_assistant_index(
                    &self.rows,
                    message_id.as_deref(),
                    live.turn_id.as_deref(),
                )
                .map_or(last, |index| index.min(last)),
            ),
            TimelineItem::Reasoning { .. } => Some(last),
            TimelineItem::ToolCall { call_id, .. } => {
                Some(self.call_id_index.get(call_id).map_or(last, |&index| index.min(last)))
            }
            _ => None,
        }
    }

    /// Adds an entry the agent just wrote, unless it is shown already.
    fn push_live(&mut self, live: LiveItem) {
        if self.fetching {
            self.meanwhile.push(live.clone());
        }
        if !self.loaded {
            return;
        }
        let seq = live.at.as_ref().map(|at| at.seq);
        if let Some(at) = live.at {
            if self.end.as_ref().is_some_and(|end| end.epoch == at.epoch && at.seq <= end.seq) {
                return;
            }
            self.end = Some(at);
        }
        if matches!(live.item, TimelineItem::Other) && !live.turn_metrics.is_empty() {
            self.complete_turn_metrics(live.turn_id.as_deref(), &live.timestamp, live.turn_metrics);
        } else {
            self.push_measured_item(live.item, &live.timestamp, seq, live.turn_id, live.turn_metrics);
        }
    }

    fn complete_turn_metrics(&mut self, turn_id: Option<&str>, timestamp: &str, metrics: Vec<AgentMetric>) {
        let finished = timestamp.parse::<jiff::Timestamp>().ok().map(jiff::Timestamp::as_second);
        let mut fallback = None;
        for (index, row) in self.rows.iter().enumerate().rev() {
            if finished.zip(row.ts_secs).is_some_and(|(end, at)| at > end) {
                return;
            }
            let same_turn = turn_id.zip(row.turn_id.as_deref());
            if same_turn.is_some_and(|(event, row)| event != row) {
                break;
            }
            if matches!(row.kind, TimelineRowKind::User { .. }) && same_turn.is_none() {
                break;
            }
            if matches!(row.kind, TimelineRowKind::Assistant { .. }) {
                fallback = Some(index);
                break;
            }
            if matches!(row.kind, TimelineRowKind::ToolCall { .. }) {
                fallback = fallback.or(Some(index));
            }
        }
        if let Some(index) = fallback {
            let row = &mut self.rows[index];
            row.turn_metrics = metrics;
            if row.turn_id.is_none() {
                row.turn_id = turn_id.map(str::to_owned);
            }
        }
    }

    /// Marks a message sent from here as part of the history. The agent may have gone on before it
    /// got the message, which then belongs below that. Returns whether there was one.
    fn confirm(&mut self, item: &TimelineItem) -> bool {
        if self.unconfirmed_sent == 0 || !matches!(item, TimelineItem::UserMessage { .. }) {
            return false;
        }
        let Some(at) = self.rows.iter().position(|row| row.is_confirmed_by(item)) else {
            return false;
        };
        let mut row = self.rows.remove(at);
        if let (
            TimelineRowKind::User { images, sent, .. },
            TimelineItem::UserMessage { images: incoming, .. },
        ) = (&mut row.kind, item)
        {
            *sent = None;
            let mut next: Vec<UserImage> = incoming.iter().cloned().map(UserImage::from_uploaded).collect();
            merge_user_images(&mut next, images);
            *images = next;
        }
        // The message had cut a text in two.
        if at > 0
            && let Some([before, after]) = self.rows.get_mut(at - 1..=at)
        {
            let joined = match (&mut before.kind, &after.kind) {
                (
                    TimelineRowKind::Assistant { md, message_id },
                    TimelineRowKind::Assistant { md: rest, message_id: next },
                ) if continues(message_id.as_deref(), next.as_deref()) => {
                    md.append(&rest.source);
                    true
                }
                (TimelineRowKind::Reasoning { md, .. }, TimelineRowKind::Reasoning { md: rest, .. }) => {
                    md.append(&rest.source);
                    true
                }
                _ => false,
            };
            if joined {
                before.ts_secs = after.ts_secs;
                before.time = std::mem::take(&mut after.time);
                self.rows.remove(at);
            }
        }
        self.rows.push(row);
        self.rebuild_indices();
        true
    }

    /// An id that is the same each time the history loads, so that what is kept for a row still
    /// finds it. A tool call has an id of its own, and other rows have the number of their first
    /// entry. A message the daemon has not numbered yet is told apart by the row before.
    fn row_id(&self, kind: &TimelineRowKind, seq: Option<u64>) -> u64 {
        let previous = self.rows.last().map_or(self.seed, |row| row.id);
        let (from, tag, text) = match kind {
            TimelineRowKind::ToolCall { call_id, .. } if !call_id.is_empty() => {
                (self.seed, "call", call_id.as_str())
            }
            _ if let Some(seq) = seq => {
                return fnv_bytes(self.seed ^ FNV_OFFSET, &seq.to_le_bytes());
            }
            TimelineRowKind::ToolCall { name, .. } => (previous, "tool", name.as_str()),
            TimelineRowKind::User { text, .. } => (previous, "user", text.as_str()),
            TimelineRowKind::Assistant { .. } => (previous, "assistant", ""),
            TimelineRowKind::Reasoning { .. } => (previous, "reasoning", ""),
            TimelineRowKind::Todo { .. } => (previous, "todo", ""),
            TimelineRowKind::Error { message } => (previous, "error", message.as_str()),
            TimelineRowKind::Notification { message, .. } => (previous, "note", message.as_str()),
            TimelineRowKind::Marker { .. } => (previous, "marker", ""),
        };
        let hash = fnv_bytes(from ^ FNV_OFFSET, tag.as_bytes());
        fnv_bytes(hash, text.as_bytes())
    }

    /// Moves the view to the end, from wherever it is.
    pub fn go_to_end(&mut self) {
        self.restoring = None;
        self.stick_to_bottom = true;
        self.to_end = true;
        self.to_end_seq = self.to_end_seq.wrapping_add(1);
    }

    /// Puts the view back to where it was kept, or at the end.
    fn restore_view(&mut self, agent_id: &str) {
        self.restoring = recall(&reading_key(agent_id)).map(|reading| Restoring {
            reading,
            since: None,
            offset: None,
            moved: false,
        });
        self.stick_to_bottom = self.restoring.is_none();
    }

    /// Scrolls until the kept row is where it was, then follows it for a moment while images above
    /// it load. `top` is where that row is now, `offset` the scroll position, `end` the largest
    /// one, and `wheeled` whether a wheel scroll landed in the view this frame (checked before the
    /// scroll area consumes `smooth_scroll_delta`). Returns whether the view is still being restored.
    pub fn restore_reading(
        &mut self,
        ui: &egui::Ui,
        top: Option<f32>,
        offset: f32,
        end: f32,
        wheeled: bool,
    ) -> bool {
        const FOLLOW: Duration = Duration::from_millis(1500);
        let Some(restoring) = &mut self.restoring else {
            return false;
        };
        // Someone who scrolls while rows are added above still has to stay where they are.
        let touched = restoring.moved
            && (wheeled
                || ui.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO || i.pointer.any_down()));
        let since = *restoring.since.get_or_insert_with(Instant::now);
        if touched || since.elapsed() > FOLLOW {
            self.restoring = None;
            return false;
        }
        let Some(top) = top else {
            // The row is gone from the history.
            self.go_to_end();
            ui.ctx().request_discard("scrolling to the end");
            return true;
        };
        let target = (offset + top - restoring.reading.top).clamp(0.0, end.max(0.0));
        restoring.moved = true;
        if (target - offset).abs() > 0.5 {
            restoring.offset = Some(target);
            ui.ctx().request_discard("restoring the reading position");
        }
        ui.ctx().request_repaint();
        true
    }

    fn push_row(&mut self, timestamp: &str, kind: TimelineRowKind, seq: Option<u64>) {
        self.push_row_inner(timestamp, kind, seq, true);
    }

    fn push_row_inner(
        &mut self,
        timestamp: &str,
        mut kind: TimelineRowKind,
        seq: Option<u64>,
        recall_open: bool,
    ) {
        let id = self.row_id(&kind, seq);
        if recall_open
            && let TimelineRowKind::ToolCall { expanded, .. }
                | TimelineRowKind::Reasoning { expanded, .. } = &mut kind
        {
            *expanded = crate::session::recall_open_flag(id);
        }
        let idx = self.rows.len();
        match &kind {
            TimelineRowKind::User { sent, .. } => {
                if sent.is_some() {
                    self.unconfirmed_sent += 1;
                }
                self.last_user_row = Some(idx);
            }
            TimelineRowKind::ToolCall {
                call_id,
                name,
                detail,
                ..
            } => {
                if !call_id.is_empty() {
                    self.call_id_index.insert(call_id.clone(), idx);
                }
                self.extracted_tasks
                    .observe_tool_call(idx, call_id, name, detail.as_ref());
            }
            TimelineRowKind::Todo { items } if !items.is_empty() => {
                self.latest_todo_row = Some(idx);
            }
            _ => {}
        }
        let (time, ts_secs) = self.resolve_timestamp(timestamp);
        self.rows.push(TimelineRow {
            id,
            time,
            ts_secs,
            last_height: 0.0,
            kind,
            turn_id: None,
            turn_metrics: Vec::new(),
        });
    }

    pub fn push_item(&mut self, item: TimelineItem, timestamp: &str, seq: Option<u64>) {
        self.push_measured_item(item, timestamp, seq, None, Vec::new());
    }

    fn push_measured_item(
        &mut self,
        item: TimelineItem,
        timestamp: &str,
        seq: Option<u64>,
        turn_id: Option<String>,
        turn_metrics: Vec<AgentMetric>,
    ) {
        self.push_measured_item_inner(item, timestamp, seq, turn_id, turn_metrics, true);
    }

    fn push_measured_item_inner(
        &mut self,
        item: TimelineItem,
        timestamp: &str,
        seq: Option<u64>,
        turn_id: Option<String>,
        turn_metrics: Vec<AgentMetric>,
        recall_open: bool,
    ) {
        let set_metrics = |row: &mut TimelineRow, turn_id: Option<String>, metrics: Vec<AgentMetric>| {
            if turn_id.is_some() {
                row.turn_id = turn_id;
            }
            if !metrics.is_empty() {
                row.turn_metrics = metrics;
            }
        };
        let (_, activity_ts) = self.resolve_timestamp(timestamp);
        if let Some(ts) = activity_ts {
            self.last_activity_secs =
                Some(self.last_activity_secs.map_or(ts, |prev| prev.max(ts)));
        }
        // The daemon echoes the message the composer already added.
        if self.confirm(&item) {
            if let Some(row) = self.rows.last_mut() {
                set_metrics(row, turn_id, turn_metrics);
            }
            return;
        }
        let kind = match item {
            TimelineItem::UserMessage { text, images, .. } => {
                let mut incoming: Vec<UserImage> =
                    images.into_iter().map(UserImage::from_uploaded).collect();
                if let Some(last) = self.rows.last_mut()
                    && let TimelineRowKind::User { text: prev, images: prev_images, .. } = &mut last.kind
                    && prev == &text
                {
                    if !incoming.is_empty() {
                        merge_user_images(&mut incoming, prev_images);
                        *prev_images = incoming;
                    }
                    return;
                }
                TimelineRowKind::User {
                    text,
                    images: incoming,
                    sent: None,
                }
            }
            TimelineItem::AssistantMessage { text, message_id } => {
                if let Some(idx) = find_continuing_assistant_index(
                    &self.rows,
                    message_id.as_deref(),
                    turn_id.as_deref(),
                ) {
                    let (clock, ts_secs) = self.resolve_timestamp(timestamp);
                    if let Some(target) = self.rows.get_mut(idx)
                        && let TimelineRowKind::Assistant { md, .. } = &mut target.kind
                    {
                        md.append(&text);
                        if ts_secs.is_some() {
                            target.ts_secs = ts_secs;
                            target.time = clock;
                        }
                        set_metrics(target, turn_id, turn_metrics);
                    }
                    return;
                }
                TimelineRowKind::Assistant {
                    md: CachedMarkdown::from_text(text),
                    message_id,
                }
            }
            TimelineItem::Reasoning { text } => {
                if let Some(last) = self.rows.last_mut()
                    && let TimelineRowKind::Reasoning { md, .. } = &mut last.kind
                {
                    md.append(&text);
                    return;
                }
                TimelineRowKind::Reasoning {
                    md: CachedMarkdown::from_text(text),
                    expanded: false,
                }
            }
            TimelineItem::ToolCall {
                call_id,
                name,
                mcp,
                status,
                error,
                detail,
                metadata,
            } => {
                let name = mcp.map_or(name, |m| format!("{}.{}", m.server, m.tool));
                let plan = detail.as_ref().and_then(ToolCallDetail::plan).map(first_text);
                let label = if plan.is_some() {
                    plan_label(&status, metadata.as_ref()).to_owned()
                } else {
                    tool_label(&name, detail.as_ref())
                };
                let summary = match &plan {
                    Some(plan) => plan.as_deref(),
                    None => detail.as_ref().and_then(ToolCallDetail::primary_summary),
                };
                let summary = summary.map(|s| single_line_summary(s, SUMMARY_LENGTH)).unwrap_or_default();
                let error = error.as_ref().map(tool_error_text);
                let diff_stats = detail.as_ref().map(ToolCallDetail::diff_stats);
                let at_ms = timestamp.parse::<jiff::Timestamp>().ok().map(jiff::Timestamp::as_millisecond);
                if !call_id.is_empty()
                    && let Some(&existing_idx) = self.call_id_index.get(&call_id)
                    && let Some(TimelineRow {
                        kind:
                            TimelineRowKind::ToolCall {
                                name: shown,
                                status: st,
                                summary: sum,
                                detail: det,
                                error: err,
                                diff_stats: stats,
                                timing,
                                ..
                            },
                        ..
                    }) = self.rows.get_mut(existing_idx)
                {
                    timing.observe(&status, at_ms);
                    *st = status;
                    if plan.is_some()
                        || detail.as_ref().is_some_and(|d| {
                            d.kind == "sub_agent"
                                && (d.sub_agent_type.as_deref().is_some_and(|s| !s.is_empty())
                                    || det.as_ref().is_some_and(|prev| prev.kind != "sub_agent"))
                        })
                    {
                        *shown = label;
                    }
                    if !summary.is_empty() {
                        *sum = summary;
                    }
                    if let Some(new_stats) = diff_stats {
                        *stats = new_stats;
                        let mut next = detail;
                        if let (Some(prev), Some(curr)) = (det.as_ref(), next.as_mut())
                            && curr.kind == "sub_agent"
                        {
                            if curr.description.as_deref().is_none_or(str::is_empty) {
                                curr.description.clone_from(&prev.description);
                            }
                            if curr.sub_agent_type.as_deref().is_none_or(str::is_empty) {
                                curr.sub_agent_type.clone_from(&prev.sub_agent_type);
                            }
                            if curr.child_session_id.as_deref().is_none_or(str::is_empty) {
                                curr.child_session_id.clone_from(&prev.child_session_id);
                            }
                        }
                        *det = next;
                    }
                    if error.is_some() {
                        *err = error;
                    }
                    let updated_name = shown.clone();
                    let updated_detail = det.clone();
                    set_metrics(&mut self.rows[existing_idx], turn_id, turn_metrics);
                    self.extracted_tasks.observe_tool_call(
                        existing_idx,
                        &call_id,
                        &updated_name,
                        updated_detail.as_ref(),
                    );
                    return;
                }
                let mut timing = ToolTiming::default();
                timing.observe(&status, at_ms);
                TimelineRowKind::ToolCall {
                    call_id,
                    name: label,
                    status,
                    summary,
                    detail,
                    error,
                    timing,
                    diff_stats: diff_stats.unwrap_or_default(),
                    expanded: false,
                }
            }
            TimelineItem::Todo { items } => {
                // Each update carries the whole list, so an uninterrupted run keeps one card.
                if let Some(last) = self.rows.last_mut()
                    && let TimelineRowKind::Todo { items: shown } = &mut last.kind
                {
                    let non_empty = !items.is_empty();
                    *shown = items;
                    let last_idx = self.rows.len() - 1;
                    if non_empty {
                        self.latest_todo_row = Some(last_idx);
                    } else if self.latest_todo_row == Some(last_idx) {
                        self.latest_todo_row = self.rows[..last_idx].iter().rposition(|row| {
                            matches!(&row.kind, TimelineRowKind::Todo { items } if !items.is_empty())
                        });
                    }
                    return;
                }
                TimelineRowKind::Todo { items }
            }
            TimelineItem::Error { message } => TimelineRowKind::Error { message },
            TimelineItem::Notification { level, message } => {
                TimelineRowKind::Notification { level, message }
            }
            TimelineItem::Compaction { status, .. } => {
                let text = if status == "loading" {
                    "Compacting context"
                } else {
                    "Context compacted"
                };
                if let Some(last) = self.rows.last_mut()
                    && let TimelineRowKind::Marker {
                        icon: Icon::Scissors,
                        text: shown,
                    } = &mut last.kind
                {
                    text.clone_into(shown);
                    return;
                }
                TimelineRowKind::Marker {
                    icon: Icon::Scissors,
                    text: text.to_owned(),
                }
            }
            TimelineItem::ProviderSwitch {
                from_provider,
                to_provider,
            } => TimelineRowKind::Marker {
                icon: Icon::ArrowRightLeft,
                text: format!(
                    "Switched from {} to {}",
                    provider_label(&from_provider),
                    provider_label(&to_provider)
                ),
            },
            TimelineItem::Plugin {
                plugin_id,
                kind,
                data,
                ..
            } => plugin_marker(&plugin_id, &kind, &data),
            TimelineItem::Other => return,
        };
        self.push_row_inner(timestamp, kind, seq, recall_open);
        if let Some(row) = self.rows.last_mut() {
            set_metrics(row, turn_id, turn_metrics);
        }
    }
}

/// Fast content fingerprint of a `TimelinePage` so identical reloads skip row & markdown rebuilds.
fn page_fingerprint(page: &TimelinePage) -> u64 {
    let mut h = fnv_bytes(FNV_OFFSET, &(page.entries.len() as u64).to_le_bytes());
    for entry in &page.entries {
        h = fnv_bytes(h, &entry.seq_start.to_le_bytes());
        h = fnv_bytes(h, &entry.seq_end.to_le_bytes());
        h = fnv_bytes(h, entry.timestamp.as_bytes());
        if let Some(tid) = entry.turn_id.as_deref() {
            h = fnv_bytes(h, tid.as_bytes());
        }
        h = fnv_bytes(h, &(entry.turn_metrics.len() as u64).to_le_bytes());
        for m in &entry.turn_metrics {
            h = fnv_bytes(h, m.label.as_bytes());
            h = fnv_bytes(h, m.value.as_bytes());
        }
        match &entry.item {
            TimelineItem::UserMessage { text, message_id, client_message_id, images } => {
                h = fnv_bytes(h, &[1]);
                h = fnv_bytes(h, text.as_bytes());
                if let Some(id) = message_id.as_deref() {
                    h = fnv_bytes(h, id.as_bytes());
                }
                if let Some(id) = client_message_id.as_deref() {
                    h = fnv_bytes(h, id.as_bytes());
                }
                h = fnv_bytes(h, &(images.len() as u64).to_le_bytes());
                for img in images {
                    h = fnv_bytes(h, img.id.as_bytes());
                    h = fnv_bytes(h, img.path.as_bytes());
                }
            }
            TimelineItem::AssistantMessage { text, message_id } => {
                h = fnv_bytes(h, &[2]);
                h = fnv_bytes(h, text.as_bytes());
                if let Some(id) = message_id.as_deref() {
                    h = fnv_bytes(h, id.as_bytes());
                }
            }
            TimelineItem::Reasoning { text } => {
                h = fnv_bytes(h, &[3]);
                h = fnv_bytes(h, text.as_bytes());
            }
            TimelineItem::ToolCall { call_id, name, status, error, detail, .. } => {
                h = fnv_bytes(h, &[4]);
                h = fnv_bytes(h, call_id.as_bytes());
                h = fnv_bytes(h, name.as_bytes());
                h = fnv_bytes(h, status.as_bytes());
                h = fnv_bytes(h, &[u8::from(error.is_some())]);
                if let Some(d) = detail {
                    h = fnv_bytes(h, d.kind.as_bytes());
                    if let Some(code) = d.exit_code {
                        h = fnv_bytes(h, &code.to_le_bytes());
                    }
                    if let Some(out) = d.output.as_deref() {
                        h = fnv_bytes(h, &(out.len() as u64).to_le_bytes());
                    }
                    if let Some(diff) = d.unified_diff.as_deref() {
                        h = fnv_bytes(h, &(diff.len() as u64).to_le_bytes());
                    }
                    if let Some(t) = d.text.as_deref() {
                        h = fnv_bytes(h, &(t.len() as u64).to_le_bytes());
                    }
                }
            }
            TimelineItem::Todo { items } => {
                h = fnv_bytes(h, &[5]);
                for item in items {
                    h = fnv_bytes(h, item.text.as_bytes());
                    h = fnv_bytes(h, &[u8::from(item.completed)]);
                    if let Some(st) = item.status.as_deref() {
                        h = fnv_bytes(h, st.as_bytes());
                    }
                }
            }
            TimelineItem::Error { message } => {
                h = fnv_bytes(h, &[6]);
                h = fnv_bytes(h, message.as_bytes());
            }
            TimelineItem::Notification { level, message } => {
                h = fnv_bytes(h, &[7]);
                h = fnv_bytes(h, level.as_bytes());
                h = fnv_bytes(h, message.as_bytes());
            }
            TimelineItem::Compaction { status, .. } => {
                h = fnv_bytes(h, &[8]);
                h = fnv_bytes(h, status.as_bytes());
            }
            TimelineItem::ProviderSwitch { from_provider, to_provider } => {
                h = fnv_bytes(h, &[9]);
                h = fnv_bytes(h, from_provider.as_bytes());
                h = fnv_bytes(h, to_provider.as_bytes());
            }
            TimelineItem::Plugin { id, plugin_id, kind, .. } => {
                h = fnv_bytes(h, &[10]);
                h = fnv_bytes(h, id.as_bytes());
                h = fnv_bytes(h, plugin_id.as_bytes());
                h = fnv_bytes(h, kind.as_bytes());
            }
            TimelineItem::Other => {
                h = fnv_bytes(h, &[11]);
            }
        }
    }
    h
}

fn plugin_marker(plugin_id: &str, kind: &str, data: &serde_json::Value) -> TimelineRowKind {
    let field = |name: &str| {
        data.get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
    };
    if plugin_id == "paseo-subscriptions"
        && let Some(to) = field("to")
    {
        let from = field("from");
        let reason = field("reason").unwrap_or_default();
        let mut text = match (field("outcome").unwrap_or("switched"), from) {
            _ if reason == "exhausted" => "Every account is at its limit".to_owned(),
            ("reset", _) => format!("Used a banked reset on {}", from.unwrap_or(to)),
            ("stayed", _) => format!("Stayed on account {}", from.unwrap_or(to)),
            ("continued", _) => format!("Continued in a new agent on account {to}"),
            ("pending", Some(from)) => format!("Switching account from {from} to {to}"),
            ("pending", None) => format!("Switching account to {to}"),
            (_, Some(from)) => format!("Switched account from {from} to {to}"),
            (_, None) => format!("Switched account to {to}"),
        };
        let cause = match reason {
            "limit" => "usage limit reached",
            "near_limit" => "close to the usage limit",
            "signed_out" => "signed out",
            "disabled" => "account disabled",
            "removed" => "account removed",
            "enabled" => "account enabled again",
            "default" => "default account changed",
            "room" => "subscription has room again",
            "pacing" => "ahead of its usage pace",
            _ => "",
        };
        if !cause.is_empty() {
            text.push_str(", ");
            text.push_str(cause);
        }
        return TimelineRowKind::Marker {
            icon: Icon::ArrowRightLeft,
            text,
        };
    }
    TimelineRowKind::Marker {
        icon: Icon::Plug,
        text: format!("{plugin_id}: {kind}"),
    }
}

/// Timeline label for a plan by outcome.
fn plan_label(status: &str, metadata: Option<&serde_json::Value>) -> &'static str {
    match metadata.and_then(|metadata| metadata.get("approved")?.as_bool()) {
        _ if status == "canceled" => "Canceled plan",
        Some(true) => "Approved plan",
        Some(false) => "Rejected plan",
        None => "Plan",
    }
}

/// What a tool call is called in the timeline: its action where the daemon knows it, otherwise the
/// tool's own name in words.
pub fn tool_label(name: &str, detail: Option<&ToolCallDetail>) -> String {
    let known = match detail.map(|d| d.kind.as_str()) {
        Some("shell") => "Shell",
        Some("read") => "Read",
        Some("edit") => "Edit",
        Some("write") => "Write",
        Some("search") => "Search",
        Some("fetch") => "Fetch",
        Some("worktree_setup") => "Worktree setup",
        Some("sub_agent") => detail
            .and_then(|d| d.sub_agent_type.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or("Task"),
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    if let Some(call) = crate::subagents::classify_internal_subagent_call(name, detail) {
        return call.label;
    }
    let name = name.trim();
    let name = match mcp_tool(name) {
        Some(("paseo", tool)) => match tool {
            "get_agent_status" => return "Check agent".to_owned(),
            "get_agent_activity" => return "Read agent activity".to_owned(),
            "send_agent_prompt" => return "Send message".to_owned(),
            "set_agent_progress" => return "Update progress".to_owned(),
            "subscribe_agent" => return "Subscribe to agent".to_owned(),
            "unsubscribe_agent" => return "Unsubscribe from agent".to_owned(),
            _ => tool,
        },
        Some((server, tool)) => return format!("{}.{tool}", server_label(server)),
        None => name,
    };
    if name.contains("__") || name.contains([':', '.', '/']) {
        return name.to_owned();
    }
    let spaced = split_camel_case(name);
    let words: Vec<_> = spaced
        .split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .collect();
    capitalize(&words.join(" "))
}

/// `name` with a space before each capital that starts a new word, as in "Tool search".
fn split_camel_case(name: &str) -> String {
    let mut words = String::with_capacity(name.len() + 4);
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        let starts_word = c.is_uppercase() && words.ends_with(char::is_lowercase);
        if starts_word {
            words.push(' ');
        }
        if starts_word && chars.peek().is_some_and(|next| next.is_lowercase()) {
            words.extend(c.to_lowercase());
        } else {
            words.push(c);
        }
    }
    words
}

/// The server and the tool in an MCP tool's name.
fn mcp_tool(name: &str) -> Option<(&str, &str)> {
    match name.strip_prefix("mcp__") {
        Some(rest) => rest.split_once("__"),
        None => name.split_once('.'),
    }
}

/// An MCP server's name without the prefix that marks a plugin's own server, which names both the
/// plugin and the server.
fn server_label(server: &str) -> &str {
    let Some(name) = server.strip_prefix("plugin_") else {
        return server;
    };
    match name.split_at_checked(name.len() / 2) {
        Some((plugin, own)) if own.strip_prefix('_') == Some(plugin) => plugin,
        _ => name,
    }
}

/// Extracts readable text from string or object tool-call errors.
fn tool_error_text(error: &serde_json::Value) -> String {
    if let serde_json::Value::String(text) = error {
        return text.clone();
    }
    let text = ["content", "message", "error", "output"]
        .into_iter()
        .filter_map(|key| error.get(key)?.as_str())
        .find(|text| !text.trim().is_empty());
    let code = error.get("exit_code").or_else(|| error.get("exitCode"));
    match (text, code.and_then(serde_json::Value::as_i64)) {
        (Some(text), _) => text.to_owned(),
        (None, Some(code)) => format!("Exit code {code}"),
        (None, None) => format!("{error:#}"),
    }
}

pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Fallback provider display name before daemon provider list arrives.
pub fn provider_label_cow(id: &str) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;
    match id {
        "claude" => Cow::Borrowed("Claude"),
        "codex" => Cow::Borrowed("Codex"),
        "opencode" => Cow::Borrowed("OpenCode"),
        "copilot" => Cow::Borrowed("GitHub Copilot"),
        "gemini" => Cow::Borrowed("Gemini"),
        "antigravity" => Cow::Borrowed("Antigravity"),
        "microagent" => Cow::Borrowed("Microagent"),
        "muse" => Cow::Borrowed("Muse Code"),
        "grok" => Cow::Borrowed("Grok Build"),
        "grok-cloud" => Cow::Borrowed("Grok Build Cloud"),
        _ => Cow::Owned(capitalize(id)),
    }
}

/// Whether `id` is a cloud provider listed below local providers in menus.
pub fn is_cloud_provider(id: &str) -> bool {
    id.ends_with("-cloud")
}

pub fn provider_label(id: &str) -> String {
    provider_label_cow(id).into_owned()
}

/// Fast parser for UTC ISO-8601 timestamps (`YYYY-MM-DDTHH:MM:SS(.frac)?Z`) with Howard Hinnant's
/// `days_from_civil` (<https://howardhinnant.github.io/date_algorithms.html#days_from_civil>).
/// Offsets and non-canonical forms go to `jiff::Timestamp::parse`.
pub fn parse_iso_secs(iso: &str) -> Option<i64> {
    let b = iso.as_bytes();
    if b.len() >= 20
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && b[b.len() - 1] == b'Z'
        && (b.len() == 20
            || (b[19] == b'.'
                && b.len() > 21
                && b[20..b.len() - 1].iter().all(u8::is_ascii_digit)))
    {
        let d2 = |i: usize| -> Option<i64> {
            let a = b[i].checked_sub(b'0')?;
            let c = b[i + 1].checked_sub(b'0')?;
            (a < 10 && c < 10).then(|| i64::from(a) * 10 + i64::from(c))
        };
        if let (Some(y_hi), Some(y_lo), Some(month), Some(day), Some(hour), Some(min), Some(sec)) =
            (d2(0), d2(2), d2(5), d2(8), d2(11), d2(14), d2(17))
        {
            let year = y_hi * 100 + y_lo;
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            let max_day = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 => if leap { 29 } else { 28 },
                _ => 0,
            };
            if (1..=max_day).contains(&day) && hour <= 23 && min <= 59 && sec <= 59 {
                let y = if month <= 2 { year - 1 } else { year };
                let era = y.div_euclid(400);
                let yoe = y.rem_euclid(400);
                let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
                let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
                let days = era * 146_097 + doe - 719_468;
                return Some(days * 86_400 + hour * 3_600 + min * 60 + sec);
            }
        }
    }
    iso.parse::<jiff::Timestamp>().ok().map(jiff::Timestamp::as_second)
}

fn workspace_own_secs(ws: &WorkspaceDescriptor) -> Option<i64> {
    ws.activity_at
        .as_deref()
        .or(ws.updated_at.as_deref())
        .or(ws.created_at.as_deref())
        .and_then(parse_iso_secs)
}

/// Same as `a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())`, without allocations.
fn cmp_ascii_ci(a: &str, b: &str) -> std::cmp::Ordering {
    for (&x, &y) in a.as_bytes().iter().zip(b.as_bytes()) {
        let ord = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

/// A count with its noun, such as "1 file" or "2 files".
pub fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        return format!("1 {noun}");
    }
    match noun.strip_suffix('y') {
        Some(stem) if !stem.ends_with(['a', 'e', 'o', 'u']) => format!("{count} {stem}ies"),
        _ if noun.ends_with(['s', 'x']) || noun.ends_with("ch") || noun.ends_with("sh") => format!("{count} {noun}es"),
        _ => format!("{count} {noun}s"),
    }
}

/// Strips trailing OS error code from error message.
pub fn error_text(error: &impl std::fmt::Display) -> String {
    let mut text = error.to_string();
    if let Some(at) = text.rfind(" (os error ") {
        text.truncate(at);
    }
    text
}

/// Shortens a path under `$HOME` to `~/…`.
pub fn home_relative(path: &std::path::Path) -> String {
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

/// Provider display name from a daemon label or ID fallback, normalizing old Grok labels.
pub fn provider_entry_name<'a>(id: &str, label: Option<&'a str>) -> std::borrow::Cow<'a, str> {
    if let Some(label) = label.filter(|label| !label.is_empty()) {
        if id == "grok"
            && (label.eq_ignore_ascii_case("grok") || label.eq_ignore_ascii_case("grok cli"))
        {
            return std::borrow::Cow::Borrowed("Grok Build");
        }
        if id == "grok-cloud" && label.eq_ignore_ascii_case("grok cloud") {
            return std::borrow::Cow::Borrowed("Grok Build Cloud");
        }
        return std::borrow::Cow::Borrowed(label);
    }
    provider_label_cow(id)
}

/// The name the daemon reports for a provider, or one derived from its id, without allocating
/// for built-in providers when the daemon provides no custom label.
pub fn provider_name_cow<'a>(
    providers: &'a [ProviderSnapshotEntry],
    id: &str,
) -> std::borrow::Cow<'a, str> {
    let label = providers
        .iter()
        .find(|e| e.provider == id)
        .and_then(|e| e.label.as_deref());
    provider_entry_name(id, label)
}

/// The name the daemon reports for a provider, or one derived from its id.
pub fn provider_name(providers: &[ProviderSnapshotEntry], id: &str) -> String {
    provider_name_cow(providers, id).into_owned()
}

/// Provider model display name or trailing ID segment.
pub fn model_name<'a>(
    providers: &'a [ProviderSnapshotEntry],
    provider: &str,
    id: &'a str,
) -> &'a str {
    providers
        .iter()
        .find(|e| e.provider == provider)
        .and_then(|e| e.models.as_ref()?.iter().find(|m| m.id == id))
        .map(|m| m.label.as_str())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| id.rsplit('/').next().unwrap_or(id))
}

#[derive(Clone, Debug, Default)]
pub struct ComposerDraft {
    pub text: String,
    pub images: Vec<PastedImage>,
}

/// Target provider settings staged to apply when the next message is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedProviderSwitch {
    pub provider: String,
    pub model: Option<String>,
    pub mode_id: Option<String>,
    pub thinking_option_id: Option<String>,
    pub provider_options: serde_json::Map<String, serde_json::Value>,
}

struct UnansweredEntry {
    agent_id: String,
    draft: ComposerDraft,
    provider_switch: Option<StagedProviderSwitch>,
    previous_status: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspacePlacement {
    #[default]
    Project,
    NoProject,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewWorkspaceDraft {
    pub provider: String,
    pub cwd: String,
    pub project_id: Option<String>,
    pub placement: WorkspacePlacement,
    pub worktree_action: WorktreeAction,
    /// Base/checkout branch for new worktree.
    pub ref_name: Option<String>,
    pub branch_name: String,
    pub title: String,
    /// When set, creates a new agent inside this existing workspace.
    pub workspace_id: Option<String>,
    pub model: Option<String>,
    pub mode_id: Option<String>,
    pub thinking_option_id: Option<String>,
    pub subscription_account_id: Option<String>,
    /// The Daybreak switch of a Codex draft, once it was used.
    pub daybreak: Option<bool>,
    pub prompt: String,
    #[serde(skip)]
    pub branches: DaemonSearch<BranchItem>,
    /// The folder `branches` belongs to.
    #[serde(skip)]
    pub branches_cwd: String,
    /// Stable client idempotency key reused across disconnect-retries of the same draft.
    #[serde(skip)]
    pub pending_idempotency_key: Option<String>,
}

impl NewWorkspaceDraft {
    fn set_project(&mut self, project_id: Option<String>, root: String) {
        self.placement = WorkspacePlacement::Project;
        if self.project_id != project_id || self.cwd != root {
            self.ref_name = None;
            self.branch_name.clear();
        }
        self.project_id = project_id;
        self.cwd = root;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AddProjectTab {
    #[default]
    Existing,
    Clone,
    NewFolder,
}

/// The Add project dialog.
#[derive(Clone, Debug, Default)]
pub struct AddProjectState {
    pub open: bool,
    /// Focuses the first input in the tab.
    pub focus: bool,
    pub tab: AddProjectTab,
    pub folders: DaemonSearch<String>,
    pub repos: DaemonSearch<GithubRepoItem>,
    /// The row that was picked in the list of the tab.
    pub picked: Option<usize>,
    pub name: String,
    /// The folder a new or cloned project goes into.
    pub location: String,
    /// What the daemon is doing.
    pub busy: Option<String>,
    pub error: Option<String>,
}

/// Maximum cached directory listings retained per workspace in the Explorer Files tree.
pub const MAX_EXPLORER_CACHED_DIRS: usize = 512;
/// Maximum number of workspaces whose directory listings are retained in the Explorer LRU.
pub const MAX_EXPLORER_WORKSPACE_CACHES: usize = 8;
/// Maximum expanded directories re-fetched at once on a manual refresh.
const MAX_REFRESH_EXPANDED_DIRS: usize = 64;

/// Normalizes a relative directory path from the daemon or UI (`""` for workspace root).
pub fn normalize_explorer_dir_path(path: &str) -> String {
    let trimmed = path.trim().trim_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        String::new()
    } else if let Some(rest) = trimmed.strip_prefix("./") {
        rest.trim_matches('/').to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Normalizes a file or directory entry path relative to the workspace root.
pub fn normalize_explorer_entry_path(parent_dir: &str, entry_path: &str, entry_name: &str) -> String {
    let normalized = normalize_explorer_dir_path(entry_path);
    if !normalized.is_empty() {
        normalized
    } else if parent_dir.is_empty() {
        entry_name.to_owned()
    } else {
        format!("{parent_dir}/{entry_name}")
    }
}

fn cmp_ascii_case_insensitive(a: &str, b: &str) -> std::cmp::Ordering {
    for (ba, bb) in a.bytes().zip(b.bytes()) {
        let ord = ba.to_ascii_lowercase().cmp(&bb.to_ascii_lowercase());
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

#[derive(Clone, Debug, Default)]
pub struct CachedDirectory {
    /// Pre-sorted entries (directories first, then ASCII case-insensitive name).
    pub entries: Vec<FileEntry>,
    pub error: Option<String>,
    pub last_access: u64,
}

#[derive(Clone, Debug, Default)]
pub struct FileTreeStore {
    /// Cached directory listings keyed by normalized relative path (`""` = workspace root).
    pub dirs: HashMap<String, CachedDirectory>,
    /// Normalized directory paths currently expanded in Tree view.
    pub expanded: BTreeSet<String>,
    /// Normalized directory paths currently awaiting a `ListFiles` response.
    pub loading: HashSet<String>,
    /// Monotonic revision bumped on every mutation to `dirs`, `expanded`, or `loading`.
    pub version: u64,
    /// Monotonic access counter for LRU eviction when `dirs.len() > MAX_EXPLORER_CACHED_DIRS`.
    access_clock: u64,
}

impl FileTreeStore {
    fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    fn next_access(&mut self) -> u64 {
        self.access_clock = self.access_clock.wrapping_add(1);
        self.access_clock
    }

    pub fn get_dir(&self, dir: &str) -> Option<&CachedDirectory> {
        self.dirs.get(dir)
    }

    pub fn is_expanded(&self, dir: &str) -> bool {
        self.expanded.contains(dir)
    }

    pub fn is_loading(&self, dir: &str) -> bool {
        self.loading.contains(dir)
    }

    /// Marks `dir` as in-flight and returns `true` only when a new RPC should be sent.
    pub fn begin_loading(&mut self, raw_dir: &str) -> bool {
        let key = normalize_explorer_dir_path(raw_dir);
        if self.loading.insert(key) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Stores a directory listing response, sorting entries once and enforcing the cache bound.
    pub fn apply_loaded(&mut self, raw_path: &str, mut entries: Vec<FileEntry>, error: Option<String>) {
        let key = normalize_explorer_dir_path(raw_path);
        self.loading.remove(&key);
        for entry in &mut entries {
            entry.path = normalize_explorer_entry_path(&key, &entry.path, &entry.name);
        }
        entries.sort_by(|a, b| {
            let da = a.kind == "directory";
            let db = b.kind == "directory";
            db.cmp(&da).then_with(|| cmp_ascii_case_insensitive(&a.name, &b.name))
        });
        let stamp = self.next_access();
        self.dirs.insert(
            key,
            CachedDirectory {
                entries,
                error,
                last_access: stamp,
            },
        );
        self.evict_if_needed();
        self.bump();
    }

    fn evict_if_needed(&mut self) {
        while self.dirs.len() > MAX_EXPLORER_CACHED_DIRS {
            // Prefer evicting the least recently accessed collapsed non-root directory.
            let victim = self
                .dirs
                .iter()
                .filter(|(k, _)| !k.is_empty() && !self.expanded.contains(k.as_str()))
                .min_by_key(|(_, v)| v.last_access)
                .map(|(k, _)| k.clone())
                .or_else(|| {
                    self.dirs
                        .iter()
                        .filter(|(k, _)| !k.is_empty())
                        .min_by_key(|(_, v)| v.last_access)
                        .map(|(k, _)| k.clone())
                });
            match victim {
                Some(key) => {
                    self.dirs.remove(&key);
                }
                None => break,
            }
        }
    }

    /// Expands `dir` and returns `true` if its children must be fetched from the daemon.
    pub fn expand(&mut self, raw_dir: &str) -> bool {
        let key = normalize_explorer_dir_path(raw_dir);
        if key.is_empty() {
            return false;
        }
        let inserted = self.expanded.insert(key.clone());
        if self.dirs.contains_key(&key) {
            let stamp = self.next_access();
            if let Some(dir) = self.dirs.get_mut(&key) {
                dir.last_access = stamp;
            }
            if inserted {
                self.bump();
            }
            return false;
        }
        if inserted {
            self.bump();
        }
        self.begin_loading(&key)
    }

    /// Collapses `dir` and returns whether state changed.
    pub fn collapse(&mut self, raw_dir: &str) -> bool {
        let key = normalize_explorer_dir_path(raw_dir);
        if self.expanded.remove(&key) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Toggles `dir` and returns `(now_expanded, needs_fetch)`.
    pub fn toggle_expand(&mut self, raw_dir: &str) -> (bool, bool) {
        let key = normalize_explorer_dir_path(raw_dir);
        if key.is_empty() {
            return (false, false);
        }
        if self.expanded.contains(&key) {
            self.collapse(&key);
            (false, false)
        } else {
            let needs_fetch = self.expand(&key);
            (true, needs_fetch)
        }
    }

    /// Collapses every expanded directory.
    pub fn collapse_all(&mut self) -> bool {
        if self.expanded.is_empty() {
            false
        } else {
            self.expanded.clear();
            self.bump();
            true
        }
    }

    /// Collapses `dir` and any expanded descendants underneath it.
    pub fn collapse_subtree(&mut self, raw_dir: &str) -> bool {
        let key = normalize_explorer_dir_path(raw_dir);
        if key.is_empty() {
            return self.collapse_all();
        }
        let before = self.expanded.len();
        self.expanded.retain(|p| {
            p != &key
                && !p
                    .strip_prefix(key.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        });
        if self.expanded.len() != before {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Expands `dir` and each of its ancestor directories, returning any directories that need loading.
    pub fn expand_path_and_ancestors(&mut self, raw_dir: &str) -> Vec<String> {
        let key = normalize_explorer_dir_path(raw_dir);
        let mut to_fetch = Vec::new();
        if !self.dirs.contains_key("") && self.begin_loading("") {
            to_fetch.push(String::new());
        }
        if key.is_empty() {
            return to_fetch;
        }
        let mut acc = String::new();
        for segment in key.split('/') {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(segment);
            if self.expand(&acc) {
                to_fetch.push(acc.clone());
            }
        }
        to_fetch
    }

    /// Invalidates a single cached directory and marks it loading for a fresh fetch.
    pub fn invalidate_dir(&mut self, raw_dir: &str) -> bool {
        let key = normalize_explorer_dir_path(raw_dir);
        self.dirs.remove(&key);
        self.loading.remove(&key);
        self.bump();
        self.begin_loading(&key)
    }

    /// Invalidates all cached listings for this workspace while keeping `expanded`,
    /// returning the normalized directories to re-fetch (always including root `""`).
    pub fn invalidate_all_keep_expanded(&mut self) -> Vec<String> {
        self.dirs.clear();
        self.loading.clear();
        self.bump();
        let mut to_fetch = Vec::new();
        if self.begin_loading("") {
            to_fetch.push(String::new());
        }
        let expanded_dirs: Vec<String> = self
            .expanded
            .iter()
            .take(MAX_REFRESH_EXPANDED_DIRS)
            .cloned()
            .collect();
        for dir in expanded_dirs {
            if self.begin_loading(&dir) {
                to_fetch.push(dir);
            }
        }
        to_fetch
    }

    pub fn clear_loading(&mut self) {
        if !self.loading.is_empty() {
            self.loading.clear();
            self.bump();
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExplorerState {
    pub active_tab: ExplorerTab,
    pub current_cwd: String,
    pub current_path: String,
    pub files: Vec<FileEntry>,
    pub file_error: Option<String>,
    /// Answers the last `ListFiles` request. Until then an empty list is still loading.
    pub files_loaded: bool,
    /// Per-workspace cached directory listings, expanded paths, and in-flight requests for Tree view.
    pub file_tree: FileTreeStore,
    /// Bounded LRU of recent workspace file tree caches keyed by `cwd`.
    pub file_tree_lru: Vec<(String, FileTreeStore)>,
    pub preview_path: Option<String>,
    pub preview_content: String,
    pub preview_error: Option<String>,
    pub diff_files: Vec<ParsedDiffFile>,
    /// O(1) lookup from file path to index in `diff_files`.
    pub diff_index: HashMap<String, usize>,
    pub diff_error: Option<String>,
    /// The two above answer the last request. Until then no files does not mean no changes.
    pub diff_loaded: bool,
    /// Monotonic counter bumped whenever `diff_files` changes for O(1) cache validation.
    pub diff_version: u64,
    /// Selected comparison scope (`All` matches `workspace.diff_stat`).
    pub diff_scope: DiffScope,
    /// Active comparison endpoints for `diff_files` (drops late frames from prior scopes).
    pub diff_compare: Option<DiffCompare>,
    /// Live daemon `(cwd, compare, ignore_whitespace)` diff subscription.
    pub diff_subscribed: Option<(String, DiffCompare, bool)>,
    /// Whether the daemon has answered for the current diff epoch.
    pub daemon_diff_answered: bool,
    /// Monotonic epoch incremented on cwd / whitespace / forced refresh to reject stale reads.
    pub diff_epoch: u64,
    /// Last completed daemon revision's files by path for hydrating incremental `BEGIN` deltas
    /// even after an interrupted revision.
    pub committed_diff_files: HashMap<String, ParsedDiffFile>,
    /// True while waiting for a forced non-incremental resync after an incremental revision lacked
    /// committed hunks.
    pub diff_resync_pending: bool,
    /// Recent `(cwd, compare, ignore_whitespace)` diff LRU for instant switching.
    pub diff_lru: Vec<(String, DiffCompare, bool, Vec<ParsedDiffFile>)>,
}

/// UI state for the embedded Paseo Browser tab and MCP browser host.
#[derive(Default)]
pub struct BrowserUiState {
    pub handle: Option<crate::browser::BrowserHandle>,
    pub event_rx: Option<crossbeam_channel::Receiver<crate::browser::BrowserEvent>>,
    pub tabs: Vec<crate::browser::BrowserTabSummary>,
    /// Tabs that the user closed, while the engine still reports them.
    pub closing: HashSet<String>,
    pub selected_tab_id: Option<String>,
    pub url_draft: String,
    pub url_synced_for: Option<(String, String)>,
    /// Per-split-pane URL bar draft and `(browser_id, url)` sync key.
    pub pane_url_drafts: HashMap<u64, (String, Option<(String, String)>)>,
    pub binary_path: Option<String>,
    pub engine_running: bool,
    pub error: Option<String>,
    pub registered_host_label: Option<String>,
    pub textures: HashMap<String, egui::TextureHandle>,
    pub last_viewport_sizes: HashMap<(Option<u64>, String), (u32, u32, f32)>,
    pub screencast_targets: Vec<String>,
    pub focus_url_bar: bool,
    pub focus_url_bar_pane: Option<u64>,
    /// Split pane waiting for a newly opened browser tab to be assigned to it.
    pub pending_split_pane: Option<u64>,
    /// The answer typed for the `prompt` of a page, with the ID of its tab.
    pub prompt_draft: Option<(String, String)>,
}

impl ExplorerState {
    /// Whether an answer about `cwd` belongs here. One for the workspace shown before may come late.
    fn takes_answer_for(&self, cwd: &str) -> bool {
        self.current_cwd.is_empty() || self.current_cwd == cwd
    }

    /// True if a diff reply still matches active workspace, epoch, and comparison endpoints.
    fn takes_diff_answer(&self, cwd: &str, compare: &DiffCompare, epoch: u64) -> bool {
        if !self.takes_answer_for(cwd) {
            return false;
        }
        if epoch != 0 && self.diff_epoch != 0 && epoch != self.diff_epoch {
            return false;
        }
        match &self.diff_compare {
            Some(active) => active == compare,
            None => self.diff_epoch == 0,
        }
    }

    fn next_diff_epoch(&mut self) -> u64 {
        let next = self.diff_epoch.wrapping_add(1);
        self.diff_epoch = if next == 0 { 1 } else { next };
        self.diff_epoch
    }

    pub fn rebuild_diff_index(&mut self) {
        self.diff_index.clear();
        self.diff_index.reserve(self.diff_files.len());
        for (idx, file) in self.diff_files.iter().enumerate() {
            self.diff_index.insert(file.path.clone(), idx);
        }
        self.diff_version = self.diff_version.wrapping_add(1);
    }

    fn save_file_tree_lru(&mut self) {
        if self.current_cwd.is_empty()
            || (self.file_tree.dirs.is_empty() && self.file_tree.expanded.is_empty())
        {
            return;
        }
        let mut snapshot = self.file_tree.clone();
        snapshot.clear_loading();
        self.file_tree_lru.retain(|(c, _)| c != &self.current_cwd);
        self.file_tree_lru.insert(0, (self.current_cwd.clone(), snapshot));
        self.file_tree_lru.truncate(MAX_EXPLORER_WORKSPACE_CACHES);
    }

    fn save_diff_lru(&mut self, ignore_whitespace: bool) {
        let Some(compare) = self.diff_compare.clone() else {
            return;
        };
        if self.current_cwd.is_empty() || !self.diff_loaded || self.diff_error.is_some() {
            return;
        }
        self.diff_lru.retain(|(c, cmp, ws, _)| {
            !(c == &self.current_cwd && cmp == &compare && *ws == ignore_whitespace)
        });
        self.diff_lru.insert(
            0,
            (self.current_cwd.clone(), compare, ignore_whitespace, self.diff_files.clone()),
        );
        self.diff_lru.truncate(6);
    }

    fn take_diff_lru(
        &mut self,
        cwd: &str,
        compare: &DiffCompare,
        ignore_whitespace: bool,
    ) -> Option<Vec<ParsedDiffFile>> {
        let pos = self
            .diff_lru
            .iter()
            .position(|(c, cmp, ws, _)| c == cwd && cmp == compare && *ws == ignore_whitespace)?;
        Some(self.diff_lru.remove(pos).3)
    }
}

/// Category scope filter for the Ctrl+K command palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandScope {
    #[default]
    All,
    Workspaces,
    Commands,
    Files,
    Themes,
    Conversations,
}

impl CommandScope {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Conversations,
        Self::Workspaces,
        Self::Commands,
        Self::Files,
        Self::Themes,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Workspaces => "Workspaces",
            Self::Commands => "Commands",
            Self::Files => "Files",
            Self::Themes => "Themes",
            Self::Conversations => "Agents",
        }
    }

    pub const fn prefix(self) -> Option<char> {
        match self {
            Self::All => None,
            Self::Workspaces => Some('@'),
            Self::Commands => Some('>'),
            Self::Files => Some('/'),
            Self::Themes => Some('#'),
            Self::Conversations => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Conversations,
            Self::Conversations => Self::Workspaces,
            Self::Workspaces => Self::Commands,
            Self::Commands => Self::Files,
            Self::Files => Self::Themes,
            Self::Themes => Self::All,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::All => Self::Themes,
            Self::Conversations => Self::All,
            Self::Workspaces => Self::Conversations,
            Self::Commands => Self::Workspaces,
            Self::Files => Self::Commands,
            Self::Themes => Self::Files,
        }
    }
}

/// A temporary theme from the command palette or sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewTheme {
    Builtin(ThemeKind),
    Plugin(String),
}

#[derive(Clone, Debug, Default)]
pub struct CommandCenterState {
    pub open: bool,
    /// Whether the selected command waits to be chosen again.
    pub confirming: bool,
    pub query: String,
    /// When the query was last changed, until a theme was chosen with the keys.
    pub typed_at: Option<f64>,
    pub selected_index: usize,
    pub just_opened: bool,
    /// Previous frame was in files scope (triggers file fetch on entry).
    pub lists_files: bool,
    pub conversation_search: crate::ui::command_center::ConversationSearch,
    pub scope: CommandScope,
    /// Most-recently-run palette item keys (front = newest).
    pub recent: Vec<String>,
    /// Theme preview from either picker. Never persisted.
    pub preview_theme: Option<PreviewTheme>,
}

impl CommandCenterState {
    pub fn open_with_scope(&mut self, scope: CommandScope) {
        self.open = true;
        self.just_opened = true;
        self.confirming = false;
        self.query.clear();
        self.typed_at = None;
        self.conversation_search.clear();
        self.selected_index = 0;
        self.scope = scope;
    }

    pub fn record_recent(&mut self, key: String) {
        self.recent.retain(|existing| existing != &key);
        self.recent.insert(0, key);
        self.recent.truncate(5);
    }
}

/// Agents per workspace, rebuilt once in `rebuild_sorted_agents`, which makes `workspace_agents`,
/// `workspace_status` and `workspace_updated_secs` O(1) lookups instead of O(A) scans.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceIndex {
    pub top_level_agents: Vec<String>,
    pub all_agent_count: usize,
    pub best_agent_status: Option<AgentStatus>,
    pub latest_agent_updated_secs: Option<i64>,
    /// Background tasks and other agents that its agents wait to hear from.
    pub waiting_on: usize,
}

/// What the compiled plugins last got to see of the app.
struct AotFeed {
    input: Arc<str>,
    built: Option<Instant>,
    /// A hash of what the user looks at.
    place: u64,
    minute: i64,
    composer_text: String,
    /// Whether the app changed since.
    stale: bool,
    /// Whether a plugin's own request was answered since.
    answered: bool,
}

impl Default for AotFeed {
    fn default() -> Self {
        Self {
            input: Arc::from(""),
            built: None,
            place: 0,
            minute: 0,
            composer_text: String::new(),
            stale: true,
            answered: false,
        }
    }
}

/// Animates status change on agent indicators.
fn note_status(agent: &AgentSnapshot, before: AgentStatus) {
    let workspace = agent.workspace_id.as_deref();
    crate::motion::status_changed(&agent.id, workspace, before, agent.agent_status());
}

fn observed_skill_read(item: &TimelineItem) -> Option<(&std::path::Path, &str, Option<usize>)> {
    let TimelineItem::ToolCall {
        status,
        error: None,
        detail: Some(detail),
        call_id,
        ..
    } = item
    else {
        return None;
    };
    if status != "completed" {
        return None;
    }
    let path = match detail.kind.as_str() {
        "read" => detail.file_path.as_deref().or(detail.path.as_deref())?,
        "shell" if detail.exit_code == Some(0) => {
            let mut words = detail.command.as_deref()?.split_whitespace();
            let path = match (words.next()?, words.next()?) {
                ("cat" | "head", path) if path != "--" => path,
                ("cat" | "head", "--") => words.next()?,
                ("sed", "-n") => {
                    let range = words.next()?.trim_matches(['\'', '"']).strip_suffix('p')?;
                    if range.is_empty()
                        || !range.bytes().all(|ch| ch.is_ascii_digit() || ch == b',')
                    {
                        return None;
                    }
                    words.next()?
                }
                _ => return None,
            };
            if words.next().is_some() {
                return None;
            }
            path.trim_matches(['\'', '"'])
        }
        _ => return None,
    };
    let output_bytes = [&detail.output, &detail.content, &detail.result, &detail.text]
        .into_iter()
        .find_map(|output| output.as_ref().map(String::len));
    Some((std::path::Path::new(path), call_id, output_bytes))
}


fn timeline_item_quota_stop_at<'a>(item: &'a TimelineItem, timestamp: &'a str) -> Option<&'a str> {
    match item {
        TimelineItem::Plugin { plugin_id, kind, data, .. }
            if plugin_id == "paseo-subscriptions" && kind == "zerosub-switch" =>
        {
            let stopped = matches!(data["reason"].as_str(), Some("limit" | "exhausted"))
                && data["outcome"].as_str() == Some("stayed")
                && data["continued"].as_bool() != Some(true)
                && data["continuedIn"].is_null();
            stopped.then(|| data["at"].as_str().unwrap_or(timestamp))
        }
        TimelineItem::Error { message } => {
            crate::protocol::is_rate_limit_error(message).then_some(timestamp)
        }
        TimelineItem::Notification { level, message } if level.eq_ignore_ascii_case("error") => {
            crate::protocol::is_rate_limit_error(message).then_some(timestamp)
        }
        TimelineItem::AssistantMessage { text, .. } => {
            crate::protocol::is_rate_limit_notice(text).then_some(timestamp)
        }
        _ => None,
    }
}

fn timeline_item_clears_quota_stop(item: &TimelineItem) -> bool {
    match item {
        TimelineItem::UserMessage { .. }
        | TimelineItem::ToolCall { .. }
        | TimelineItem::Error { .. } => true,
        TimelineItem::AssistantMessage { text, .. } => !text.trim().is_empty(),
        _ => false,
    }
}

fn timeline_ended_with_quota_stop(entries: &[TimelineEntryPayload]) -> bool {
    for row in entries.iter().rev() {
        if timeline_item_quota_stop_at(&row.item, &row.timestamp).is_some() {
            return true;
        }
        if timeline_item_clears_quota_stop(&row.item) {
            return false;
        }
    }
    false
}

fn note_quota_stop(agent: &mut AgentSnapshot, item: &TimelineItem, timestamp: &str) -> bool {
    let notice_at = timeline_item_quota_stop_at(item, timestamp);
    let Some(at) = notice_at.and_then(|at| at.parse::<jiff::Timestamp>().ok()) else {
        return false;
    };
    if agent.rate_limit_notice_at.is_some_and(|previous| previous >= at) {
        return false;
    }
    let before = agent.agent_status();
    agent.rate_limit_notice_at = Some(at);
    let changed = agent.agent_status() != before;
    if changed {
        note_status(agent, before);
    }
    changed
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspacePanel {
    tab: ExplorerTab,
    path: String,
    preview: Option<String>,
    #[serde(default)]
    diff_scope: DiffScope,
}

#[derive(Default)]
pub struct TerminalTabs {
    pub workspace: Option<String>,
    pub cwd: Option<String>,
    pub listed: bool,
    pub entries: Vec<TerminalInfo>,
    pub selected: Option<String>,
    pub creating: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct TerminalDock {
    pub generation: u64,
    pub observing: Option<String>,
    pub ready: bool,
    pub error: Option<String>,
    pub size: Option<(u16, u16)>,
    pub anchor: Option<(u16, u16)>,
    pub wheel_remainder: f32,
    /// The mouse button that a program in the terminal was told about.
    pub mouse_button: Option<egui::PointerButton>,
    pub mouse_cell: Option<(u16, u16)>,
    pub focus: Option<egui::Id>,
    /// Whether this split terminal pane was active on the previous frame (for focus transitions).
    pub was_active: bool,
    /// The next size and colours that go to the daemon take the terminal over.
    pub claim: bool,
    pub window_focused: bool,
    /// When the last key went to the terminal, in seconds.
    pub typed_at: f64,
    /// The colours that the daemon has from this window.
    pub colors: Option<crate::protocol::TerminalColors>,
    /// Keys whose press was sent to the terminal, so releases match under Kitty report-events.
    pub held_keys: Vec<egui::Key>,
    /// What was typed before the daemon sent the terminal. The shell gets it afterwards.
    pub typed_ahead: Vec<egui::Event>,
    /// The terminal that `grid` shows. It stays there until the daemon has sent it again.
    pub shown: Option<String>,
    #[cfg(tpui_ghostty)]
    pub grid: Option<crate::terminal::Terminal>,
    /// What the daemon has sent so far of a screen that takes the place of `grid`.
    #[cfg(tpui_ghostty)]
    pub incoming: Option<crate::terminal::Terminal>,
    #[cfg(tpui_ghostty)]
    pub kitty_textures: HashMap<(u32, u64), (egui::TextureHandle, [u32; 2])>,
    #[cfg(tpui_ghostty)]
    pub kitty_storage_gen: u64,
}

#[derive(Clone, Debug)]
pub struct LanPairingState {
    pub discovery_enabled: bool,
    pub self_fingerprint: Option<String>,
    pub peers: Vec<crate::protocol::LanDiscoveredPeer>,
    pub incoming: Vec<crate::protocol::LanPairingIncoming>,
    pub starting_discovery_id: Option<String>,
    pub active_outbound: Option<crate::protocol::LanPairingStarted>,
    pub pin_draft: String,
    pub include_relay: bool,
    pub submitting_pin: bool,
    pub error: Option<String>,
    pub adding_relay_hosts: HashSet<String>,
    pub relay_errors: HashMap<String, String>,
    pub manual_label: String,
    pub manual_url: String,
    pub manual_password: String,
    pub manual_error: Option<String>,
    pub confirm_remove_host: Option<(String, String)>,
}

impl Default for LanPairingState {
    fn default() -> Self {
        Self {
            discovery_enabled: false,
            self_fingerprint: None,
            peers: Vec::new(),
            incoming: Vec::new(),
            starting_discovery_id: None,
            active_outbound: None,
            pin_draft: String::new(),
            include_relay: true,
            submitting_pin: false,
            error: None,
            adding_relay_hosts: HashSet::new(),
            relay_errors: HashMap::new(),
            manual_label: String::new(),
            manual_url: String::new(),
            manual_password: String::new(),
            manual_error: None,
            confirm_remove_host: None,
        }
    }
}

pub struct AppState {
    pub arena: crate::arena::Arena,
    pub spydr: crate::spydr::Spydr,
    pub bug_reports: crate::bug_reports::BugReports,
    pub client: Option<DaemonClientHandle>,
    pub daemon_url: String,
    pub daemon_password: Option<String>,
    pub connection: ConnectionState,
    /// Last hostname reported by the active daemon URL, kept across transient reconnects
    /// so the sidebar layout does not jump when the connection flickers.
    last_connected_hostname: Option<String>,
    pub rtt: Option<Duration>,
    subscriptions_asked: Option<Instant>,
    /// Recent round trips, oldest first.
    pub rtt_history: VecDeque<Duration>,
    pub daemon_status: Option<DaemonStatus>,
    /// LAN discovery, PIN pairing, and remote relay management state.
    pub lan: LanPairingState,
    /// Relay fallback `(relay_url, password)` tried once if direct LAN connect fails.
    pub pending_relay_fallback: Option<(String, Option<String>)>,
    /// `None` until the daemon has answered.
    pub daemon_config: Option<DaemonConfig>,
    /// Unsaved daemon settings draft.
    pub daemon_drafts: crate::ui::daemon_settings::Drafts,
    /// Local speech model catalog and polling state for Settings → Voice.
    pub voice_models: crate::ui::voice_settings::VoiceModelsState,
    /// Unsaved form drafts for Settings → Voice.
    pub voice_drafts: crate::ui::voice_settings::VoiceDrafts,
    /// Daemon events were taken while the window was hidden, so the last frame is out of date.
    pub changed_while_hidden: bool,
    /// What the daemon changed since the last frame.
    pub changes: crate::pane::Changes,

    pub theme: ThemeKind,
    pub palette: Palette,
    pub config: AppConfig,
    pub sidebar_tree: SidebarTree,
    pub text_rendering: fastframe_text::TextRendering,
    pub mono_font: crate::mono_font::Switch,
    pub scrolling: crate::smooth_scroll::SmoothScrolling,
    pub start_instant: Instant,
    /// [`Self::anim_time`], and how far it is ahead of the time of the frame.
    anim_clock: Option<(f64, f64)>,

    pub providers: Vec<ProviderSnapshotEntry>,
    pub projects: HashMap<String, ProjectDescriptor>,
    pub project_by_root: HashMap<String, String>,
    pub project_icons: HashMap<String, (String, Arc<[u8]>)>,
    pub project_icons_version: u64,
    project_icon_colors: HashMap<String, egui::Color32>,
    pub workspaces: HashMap<String, WorkspaceDescriptor>,
    /// Pre-parsed Unix seconds for each workspace's own timestamp (rebuilt in `rebuild_sorted_workspaces`).
    workspace_own_updated_secs: HashMap<String, i64>,
    /// O(1) per-workspace agent index (rebuilt in `rebuild_sorted_agents`).
    workspace_index: HashMap<String, WorkspaceIndex>,
    pub empty_projects: Vec<ProjectDescriptor>,
    /// Every workspace, in the order of the sidebar.
    pub sorted_workspace_ids: Vec<String>,
    pub workspaces_version: u64,
    non_idle_workspace_count: usize,
    pub selected_workspace_id: Option<String>,
    /// Last active agent tab per workspace.
    pub active_agent_by_workspace: HashMap<String, String>,
    pub agents: Agents,
    /// Submitted names kept until the daemon accepts them, for retry on failure.
    pub rename_drafts: HashMap<RenameTarget, String>,
    budget_notices: crate::budgets::BudgetNotices,
    /// Every agent, in the order of the sidebar.
    pub sorted_agent_ids: Vec<String>,
    /// Agents visible in lists (with or without subagents).
    pub listed_agent_ids: Vec<String>,
    pub agents_version: u64,
    non_idle_agent_count: usize,
    non_idle_subagents: bool,
    /// Non-idle listed agents sorted by `(attention_priority(status), listed_agent_ids order)`.
    /// Maintained incrementally so sidebar `show_attention` does O(1) work on steady-state frames.
    pub attention_rows: Vec<(String, AgentStatus)>,
    running_agent_ids: Vec<String>,
    attention_agents_len: usize,
    attention_listed_len: usize,
    pub subagents: Subagents,
    pub provider_subagents: ProviderSubagents,
    pub provider_subagents_version: u64,
    pub provider_subagent_timelines: HashMap<(String, String), AgentTimeline>,
    provider_subagent_listed: HashSet<String>,
    provider_subagent_rate_limit_checked: HashMap<(String, String), String>,
    provider_subagent_rate_limited: HashSet<(String, String)>,
    pub viewing_provider_subagent: Option<(String, String)>,
    pub pinned_ids: HashSet<String>,
    pub sidebar_grouping: SidebarGrouping,
    pub collapsed_groups: HashSet<String>,
    pub sidebar_filter: String,
    pub filter_open_tabs: bool,
    /// The name of the focus set that the sidebar is limited to.
    pub focus_set: Option<String>,
    pub visits: crate::navigate::Visits,
    pub jump_hints: crate::navigate::JumpHints,
    pub switcher: Option<crate::navigate::Switcher>,
    pub sweep_later: crate::navigate::SweepLater,
    /// Monotonic counter bumped whenever `sweep_later` or workspace visits change so the Sweep
    /// queue cache never freezes when an expired snooze is pruned on insert.
    pub sweep_version: u64,
    pub workspace_map: crate::ui::workspace_map::WorkspaceMap,
    pub sweep: crate::ui::sweep::Sweep,
    pub session_import: crate::session_import::SessionImport,
    pub inbox_open: bool,
    pub working_open: bool,
    pub tools_open: bool,

    pub timelines: HashMap<String, AgentTimeline>,
    /// Agents whose history is loaded before anyone opens it.
    timelines_to_load: VecDeque<String>,
    /// Lazily spawned background worker for local SQLite + persistent disk conversation caching.
    timeline_cache: Option<crate::timeline_cache::TimelineCacheWorker>,
    /// The agent under the pointer in the sidebar, and since when.
    hovered_agent: Option<(String, Instant)>,
    pub selected_agent_id: Option<String>,
    pub open_tabs: Vec<String>,
    /// User-arranged tab order per workspace ID.
    pub tab_order: BTreeMap<String, Vec<String>>,
    /// Agent tabs explicitly closed by the user; cleared when the agent is re-selected.
    pub closed_tabs: HashSet<String>,
    pub tab_groups: TabGroupsState,
    pub split_layout: Option<SplitLayout>,
    /// The layouts of the daemons that are not shown, by `host_key`.
    pub host_layouts: BTreeMap<String, HostLayout>,
    /// The address that the client was told to move to. What arrives before the client starts on it
    /// is from the previous daemon.
    moving_to: Option<String>,
    pub broadcast: BroadcastState,
    pub active_view: ActiveView,

    pub composer_text: String,
    pub pasted_images: Vec<PastedImage>,
    pub drafts: HashMap<String, ComposerDraft>,
    /// Per-agent messages sent during this session, for Up/Down history recall.
    pub sent_history: HashMap<String, Vec<String>>,
    /// Current Up/Down history index for active agent.
    pub history_cursor: Option<usize>,
    /// Draft stashed before Up-arrow history navigation.
    pub history_saved_draft: String,
    pub next_pasted_image_id: u64,
    pub focus_composer: bool,
    /// The message box shown next puts its cursor behind the text code added to it.
    pub cursor_to_end: bool,
    pub new_workspace: NewWorkspaceDraft,
    pub new_workspace_images: Vec<PastedImage>,
    /// The trimmed/expanded prompt sent in the in-flight `create_new_agent` request, and its message id.
    new_workspace_sent_prompt: Option<(String, String)>,
    /// Uploaded image bytes fetched from a remote daemon, keyed by daemon path.
    pub remote_images: HashMap<String, RemoteImageState>,
    /// Monotonic ID for remote file uploads triggered by drag-and-drop or paste.
    pub next_upload_id: u64,
    /// In-flight remote file uploads (`upload_id -> file_name`).
    pub active_uploads: HashMap<u64, String>,
    /// Runtime state for opt-in global cross-host clipboard sync.
    pub clipboard_sync: crate::clipboard_sync::ClipboardSyncState,
    clipboard_sync_worker: crate::clipboard_sync::ClipboardSyncWorker,

    pub show_left_sidebar: bool,
    pub left_sidebar_width: f32,
    pub show_right_explorer: bool,
    /// Whether the overview card has no room beside the conversation on screen, and whether it was
    /// opened over it.
    pub overview_floats: bool,
    pub overview_over: bool,
    pub right_explorer_width: f32,
    pub focus_mode: bool,

    pub explorer: ExplorerState,
    /// Latest daemon git checkout status keyed by workspace `cwd`.
    pub checkout_statuses: HashMap<String, CheckoutStatus>,
    /// Checkouts with an in-flight `checkout_status_request`.
    checkout_status_requested: HashSet<String>,
    pub board: crate::board::Board,
    pub cua: crate::cua::CuaState,
    pub manager: crate::manager::ManagerState,
    pub terminal_dock: TerminalDock,
    /// Per-split-pane terminal docks keyed by `pane_id`.
    pub split_terminal_docks: HashMap<u64, TerminalDock>,
    /// Per-terminal OSC 133 / OSC 633 command lifecycle and exit-code tracking.
    pub terminal_commands: HashMap<String, crate::terminal_osc::TerminalCommandTracker>,
    /// Active remote and reverse TCP port forwards over Paseo's network tunnel.
    pub port_forwards: crate::port_forward::PortForwardState,
    /// Split pane waiting for a newly created terminal to be assigned to it.
    pub pending_terminal_pane: Option<u64>,
    next_terminal_generation: u64,
    pub terminal_tabs: TerminalTabs,
    pub quick_terminal: crate::ui::quick_terminal::QuickTerminal,
    pub workspace_panels: BTreeMap<String, WorkspacePanel>,
    /// Lazily spawned background worker for local-daemon speculative git diff fast-paths.
    local_diff: Option<crate::local_diff::LocalDiffWorker>,
    /// Last `(epoch, cwd, path)` requested via `local_diff` so loading frames deduplicate.
    local_diff_pending_file: Option<(u64, String, String)>,
    pub command_center: CommandCenterState,
    pub add_project: AddProjectState,
    /// The daemon is making what the New workspace page asked for.
    pub creating: bool,
    pub(crate) setup: Option<Box<crate::ui::setup::Wizard>>,
    pub settings_url_draft: String,
    pub settings_password_draft: String,
    pub daemon_control: crate::ui::settings::daemon_control::DaemonControlState,

    pub toast: Option<(String, Instant)>,
    pub frame_stats: FrameStats,
    pub render_cache: crate::render_cache::RetainedFrameCache,
    pub panes: crate::pane::Panes,
    /// Cached wall-clock Unix seconds for the current frame.
    pub frame_now_secs: i64,
    pub client_msg_seq: u64,
    /// Unanswered sent messages `(agent, draft)` by message ID.
    unanswered: HashMap<String, UnansweredEntry>,
    /// In-flight optimistic model/mode/thinking requests awaiting daemon acknowledgement.
    pending_control_requests: HashMap<String, PendingControlRequest>,
    next_control_seq: u64,
    pub find: crate::ui::find::Find,
    /// The messages that wait for the agent on screen.
    pub queue: crate::queue::MessageQueue,
    pub slash_commands: HashMap<crate::ask::CommandTarget, crate::answers::SlashCommands>,
    pub file_hits: crate::answers::FileHits,
    /// What each agent left running, by agent.
    pub background_work: HashMap<String, Vec<crate::protocol::BackgroundWorkItem>>,
    /// Background work that was asked to stop.
    pub stopping_work: HashSet<String>,
    /// The background work that has to stop before the tab of an agent closes, by agent.
    pub closing_tabs: HashMap<String, HashSet<String>>,
    /// Closed tabs whose running agent was cancelled on close; cleared once the agent stops so
    /// in-flight running updates do not immediately reopen the tab.
    pub(crate) cancelling_closed_tabs: HashSet<String>,
    /// Agents with a desktop notification.
    pub alerted: HashSet<String>,
    pub presence: crate::answers::PresenceReport,
    /// Slash commands of compiled plugins that were sent, for their next run.
    plugin_events: Vec<(String, crate::plugin_aot::PluginUiEvent)>,
    /// The workspace whose archiving the toast on screen can undo.
    pub toast_undo: Option<String>,
    pub detach_confirm_agent: Option<String>,
    pub loss_question: Option<crate::loss::LossQuestion>,
    pending_detaches: HashSet<String>,
    /// Last archived item, timestamp, and streak count.
    pending_archives: HashSet<ArchiveTarget>,
    archive_confirmed: usize,
    archive_failed: usize,
    archive_error: Option<String>,
    archive_label: Option<&'static str>,
    last_archived: Option<(&'static str, Instant, usize)>,
    /// A restored workspace, which opens once the daemon lists it again.
    pub open_when_back: Option<String>,
    /// Per-agent provider switches staged in the composer until the next send.
    pub staged_switches: HashMap<String, StagedProviderSwitch>,

    // Native plugin state (paseo-subscriptions, paseo-alias, paseo-cleanup)
    pub plugins: Vec<PluginListItem>,
    pub gallery: crate::plugins::Gallery,
    pub plugin_catalog: Vec<PluginCatalogEntry>,
    pub plugin_logs: HashMap<String, Vec<PluginLogEntry>>,
    pub subscriptions: SubscriptionsStateView,
    pub subscriptions_refreshing: bool,
    pub subscriptions_revision: u64,
    pub account_dialog: Option<crate::accounts::AccountDialog>,
    pub account_changes: crate::accounts::AccountChanges,
    pub aliases: AliasesState,
    pub cleanup: CleanupState,
    cleanup_initial_scanned: bool,
    pub schedules: SchedulesState,
    pub aot_plugins: crate::plugin_aot::AotPluginHost,
    pub selected_aot_screen: Option<(String, String)>,
    /// Last measured content width of the AOT plugin page, rounded to 16px steps.
    pub aot_viewport_width: f32,
    aot_feed: AotFeed,
    sortie_running: Option<(String, usize)>,
    /// The plugin by the number of a request that the daemon has not answered.
    aot_calls: BTreeMap<u64, String>,
    /// Answers for the next run of each plugin.
    aot_answers: BTreeMap<String, Vec<serde_json::Value>>,
    /// What the compiled plugins listen to on this connection.
    aot_subs: BTreeSet<(String, u64)>,
    /// Those of `aot_subs` that broke off. They start again once the daemon lists its plugins.
    aot_subs_lost: BTreeSet<(String, u64)>,
    /// The plugin theme, the theme and the system appearance that the colours were made from.
    applied_theme: Option<(Option<String>, ThemeKind, bool)>,
    /// A theme that is applied once a whole frame is drawn in the one before.
    pub next_look: Option<(String, Palette)>,
    /// Raw daemon plugin RPC responses cached by method name for AOT plugins.
    pub plugin_rpc_cache: BTreeMap<String, serde_json::Value>,
    /// Raw daemon plugin settings cached by settings ID -> `(revision, values)` for AOT plugins.
    pub plugin_settings_cache: BTreeMap<String, (String, serde_json::Value)>,
    /// Open Block Details side panel target (Better Paseo).
    pub block_details: Option<crate::ui::better_paseo::BlockDetailsTarget>,

    pub graph: crate::agent_graph::AgentGraph,
    pub processes: ProcessMonitor,
    pub folder_sizes: FolderSizes,
    pub worktrees: crate::worktrees::Worktrees,
    pub disk_tab: crate::ui::disk::DiskTab,
    pub agent_data: AgentData,
    pub statistics: crate::statistics::Statistics,
    pub statistics_page: crate::ui::statistics::StatisticsPage,
    pub units: Units,
    pub scratch: Scratch,
    pub fs_stats: FsMonitor,
    pub remote_resources: RemoteResourcesState,
    pub daemon_db_compact: DaemonDbCompactState,
    pub process_page: ProcessPage,
    pub skills: crate::skills::Library,
    pub compacting: compaction::Compacting,
    /// Per-agent CPU % (of one core) for busy agents.
    pub busy_agents: HashMap<String, f32>,
    /// Per-workspace CPU % (of one core).
    pub busy_workspaces: HashMap<String, f32>,
    /// CPU use, in percent of one core, of everything on the Resources page. Zero when it is low.
    pub busy_total: f32,

    pub on_agents: OnAgents,
    /// The daemon listed no agents before its workspaces, so the first workspace is opened later.
    open_first_later: bool,
    /// Automatically approves agent approval requests while active.
    pub yolo_mode: bool,
    /// When YOLO mode turns itself off, in Unix seconds. Without it, it stays on.
    pub yolo_until: Option<i64>,
    /// Shows the warning dialog before turning YOLO mode on.
    pub yolo_confirm_open: bool,
    /// What the `paseo-yolo` plugin approves by itself on this daemon, once it answered.
    pub yolo_plugin: Option<YoloPlugin>,
    /// An answer from the keyboard, until the card of the request takes it.
    pub approval_key: Option<ApprovalKey>,
    /// Whether a text field had the focus in the last frame.
    pub was_editing: bool,
    /// `(agent_id, request_id)` pairs already auto-approved and awaiting daemon resolution.
    yolo_approved: HashSet<(String, String)>,
    /// Newest-first log of permission requests automatically approved by YOLO mode on this host.
    pub yolo_audit_log: VecDeque<YoloAuditEntry>,
    /// Total permission requests auto-approved by YOLO mode on the current host.
    pub yolo_total_approved: usize,
    pub(crate) space_hold: Option<crate::ui::SpaceHold>,
    /// Native microphone capture and streaming voice dictation (composer + Vibe Mode).
    pub dictation: crate::dictation::DictationController,
    /// The agents as a record that plays their work.
    pub vibe: crate::ui::vibe::VibeState,
    /// An update that a restart puts to use.
    pub update_ready: bool,
    /// Whether this build looks for new releases, and what came of it.
    pub updates_itself: bool,
    pub update_status: crate::releases::ReleaseStatus,
    pub update_note: Option<String>,
    pub check_updates_requested: bool,
    pub install_update_requested: bool,
    pub tp_updates: crate::ui::settings::updates::TpUpdatesState,
    pub restart_requested: bool,
    /// When this build was made.
    pub build_time: Option<String>,

    // Native Wayland drag-and-drop bridge
    pub wayland_dnd_rx: Option<crossbeam_channel::Receiver<crate::wayland_dnd::WaylandDndEvent>>,
    pub wayland_dnd_hovering: bool,
    /// Embedded Paseo Browser pane + MCP browser host state.
    pub browser: BrowserUiState,
    /// Last workspace id pushed to the WebSocket client for browser automation fallback.
    last_reported_browser_workspace: Option<String>,
    /// Last OS window title emitted via `ViewportCommand::Title`, for change-only updates.
    pub(crate) last_window_title: String,
    /// Reusable scratch buffer for formatting the window title without per-frame allocations.
    pub(crate) window_title_buf: String,
    /// Optimistically dismissed permission requests kept until confirmed or rolled back.
    pub(crate) pending_permission_responses: HashMap<(String, String), PendingPermissionResponse>,
    /// Optimistically archived workspaces kept until daemon confirmation or rollback.
    pub(crate) pending_workspace_archives: HashMap<String, WorkspaceArchiveSnapshot>,
    /// Pre-mutation workspace pin state `(was_pinned_id, prev_pinned_at)` for rollback on error.
    pub(crate) pending_workspace_pins: HashMap<String, (bool, Option<String>)>,
    /// Last daemon-confirmed `DaemonConfig` for rollback on offline/disconnect/save failure.
    pub(crate) confirmed_daemon_config: Option<DaemonConfig>,
    /// Number of in-flight `SetDaemonConfig` saves awaiting daemon confirmation.
    pub(crate) pending_daemon_config_saves: u32,
    /// In-flight Daybreak toggles keyed by `agent_id` -> monotonic sequence number.
    pub(crate) daybreak_in_flight: HashMap<String, u64>,
    daybreak_seq: u64,
    /// In-flight immediate provider switches keyed by `agent_id`.
    pub(crate) in_flight_switches: HashMap<String, StagedProviderSwitch>,
    /// In-flight project removals preventing duplicate `project.remove.request`.
    pub(crate) pending_project_removals: HashSet<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingPermissionResponse {
    pub request: AgentPermissionRequest,
}

#[derive(Clone, Debug)]
pub(crate) struct WorkspaceArchiveSnapshot {
    pub workspace: Option<WorkspaceDescriptor>,
    pub was_pinned: bool,
    pub active_agent: Option<String>,
    pub removed_agents: Vec<(String, AgentEntry)>,
    pub open_tabs: Vec<String>,
    pub tab_order: BTreeMap<String, Vec<String>>,
    pub selected_workspace_id: Option<String>,
    pub selected_agent_id: Option<String>,
}

/// What `paseo-yolo` answers about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct YoloPlugin {
    pub enabled: bool,
    /// In Unix milliseconds.
    pub expires_at: Option<i64>,
}

/// Record of a permission request automatically approved by YOLO mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YoloAuditEntry {
    pub timestamp_secs: i64,
    pub agent_id: String,
    pub agent_title: String,
    pub provider: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub action_label: String,
}

const YOLO_AUDIT_LIMIT: usize = 200;
/// Above this, a start drops the marks of closed tabs whose agents are not listed.
const MAX_CLOSED_TABS: usize = 1000;

pub struct ApprovalKey {
    pub agent_id: String,
    pub allow: bool,
    /// When it was pressed. A card that opens much later is not what it was for.
    pub pressed: f64,
}

impl AppState {
    pub fn new(
        daemon_url: String,
        daemon_password: Option<String>,
        theme: ThemeKind,
        text_rendering: fastframe_text::TextRendering,
        client: Option<DaemonClientHandle>,
        mut config: AppConfig,
    ) -> Self {
        config.theme = theme;
        config.daemon_url = daemon_url.clone();
        let show_hud = config.show_fps_hud;
        // Started in a project, the app offers it. A desktop entry starts it in the home folder.
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let is_project = |dir: &std::path::PathBuf| dir.parent().is_some() && Some(dir) != home.as_ref();
        let started_in = std::env::current_dir().ok().filter(is_project);
        let default_cwd = started_in.map_or_else(String::new, |dir| dir.to_string_lossy().into_owned());
        Self {
            client,
            setup: config.setup_pending.then(|| Box::new(crate::ui::setup::Wizard::new(&config))),
            settings_url_draft: daemon_url.clone(),
            settings_password_draft: daemon_password.clone().unwrap_or_default(),
            connection: ConnectionState::Connecting(daemon_url.clone()),
            last_connected_hostname: None,
            daemon_url,
            daemon_password,
            rtt: None,
            subscriptions_asked: None,
            rtt_history: VecDeque::new(),
            daemon_status: None,
            lan: LanPairingState::default(),
            pending_relay_fallback: None,
            daemon_config: None,
            daemon_drafts: Default::default(),
            voice_models: Default::default(),
            voice_drafts: Default::default(),
            changed_while_hidden: false,
            changes: crate::pane::Changes::default(),
            theme,
            palette: Palette::for_theme(theme),
            mono_font: crate::mono_font::Switch::new(&config.mono_font, theme == ThemeKind::Windows2000),
            config,
            sidebar_tree: SidebarTree::default(),
            text_rendering,
            scrolling: crate::smooth_scroll::SmoothScrolling::default(),
            start_instant: Instant::now(),
            anim_clock: None,
            providers: Vec::new(),
            projects: HashMap::new(),
            project_by_root: HashMap::new(),
            project_icons: HashMap::new(),
            project_icons_version: 0,
            project_icon_colors: HashMap::new(),
            workspaces: HashMap::new(),
            workspace_own_updated_secs: HashMap::new(),
            workspace_index: HashMap::new(),
            empty_projects: Vec::new(),
            sorted_workspace_ids: Vec::new(),
            workspaces_version: 0,
            non_idle_workspace_count: 0,
            selected_workspace_id: None,
            active_agent_by_workspace: HashMap::new(),
            agents: Agents::default(),
            rename_drafts: HashMap::new(),
            budget_notices: Default::default(),
            sorted_agent_ids: Vec::new(),
            listed_agent_ids: Vec::new(),
            agents_version: 0,
            non_idle_agent_count: 0,
            non_idle_subagents: false,
            attention_rows: Vec::new(),
            running_agent_ids: Vec::new(),
            attention_agents_len: 0,
            attention_listed_len: 0,
            subagents: Subagents::default(),
            provider_subagents: ProviderSubagents::default(),
            provider_subagents_version: 0,
            provider_subagent_timelines: HashMap::new(),
            provider_subagent_listed: HashSet::new(),
            provider_subagent_rate_limit_checked: HashMap::new(),
            provider_subagent_rate_limited: HashSet::new(),
            viewing_provider_subagent: None,
            pinned_ids: HashSet::new(),
            sidebar_grouping: SidebarGrouping::ByProject,
            collapsed_groups: HashSet::new(),
            sidebar_filter: String::new(),
            filter_open_tabs: false,
            focus_set: None,
            visits: crate::navigate::Visits::default(),
            jump_hints: crate::navigate::JumpHints::default(),
            switcher: None,
            sweep_later: crate::navigate::SweepLater::default(),
            workspace_map: crate::ui::workspace_map::WorkspaceMap::default(),
            sweep: crate::ui::sweep::Sweep::default(),
            session_import: Default::default(),
            inbox_open: false,
            working_open: false,
            tools_open: false,
            timelines: HashMap::new(),
            timelines_to_load: VecDeque::new(),
            timeline_cache: None,
            hovered_agent: None,
            selected_agent_id: None,
            open_tabs: Vec::new(),
            tab_order: BTreeMap::new(),
            closed_tabs: HashSet::new(),
            tab_groups: TabGroupsState::default(),
            split_layout: None,
            host_layouts: BTreeMap::new(),
            moving_to: None,
            broadcast: BroadcastState::default(),
            active_view: ActiveView::Conversation,
            composer_text: String::new(),
            pasted_images: Vec::new(),
            drafts: HashMap::new(),
            sent_history: HashMap::new(),
            history_cursor: None,
            history_saved_draft: String::new(),
            next_pasted_image_id: 1,
            focus_composer: false,
            cursor_to_end: false,
            new_workspace: NewWorkspaceDraft {
                provider: "claude".into(),
                cwd: default_cwd,
                ..NewWorkspaceDraft::default()
            },
            new_workspace_images: Vec::new(),
            new_workspace_sent_prompt: None,
            remote_images: HashMap::new(),
            next_upload_id: 1,
            active_uploads: HashMap::new(),
            clipboard_sync: crate::clipboard_sync::ClipboardSyncState::default(),
            clipboard_sync_worker: crate::clipboard_sync::ClipboardSyncWorker::new(),
            show_left_sidebar: true,
            left_sidebar_width: 280.0,
            show_right_explorer: false,
            overview_floats: false,
            overview_over: false,
            right_explorer_width: 340.0,
            focus_mode: false,
            explorer: ExplorerState::default(),
            checkout_statuses: HashMap::new(),
            checkout_status_requested: HashSet::new(),
            board: Default::default(),
            cua: Default::default(),
            manager: Default::default(),
            terminal_dock: TerminalDock::default(),
            split_terminal_docks: HashMap::new(),
            terminal_commands: HashMap::new(),
            port_forwards: crate::port_forward::PortForwardState::default(),
            pending_terminal_pane: None,
            next_terminal_generation: 0,
            terminal_tabs: TerminalTabs::default(),
            quick_terminal: Default::default(),
            workspace_panels: BTreeMap::new(),
            local_diff: None,
            local_diff_pending_file: None,
            command_center: CommandCenterState::default(),
            add_project: AddProjectState::default(),
            creating: false,
            daemon_control: crate::ui::settings::daemon_control::DaemonControlState::default(),
            arena: crate::arena::Arena::default(),
            spydr: crate::spydr::Spydr::default(),
            bug_reports: crate::bug_reports::BugReports::default(),
            toast: None,
            frame_stats: FrameStats::new(show_hud),
            render_cache: crate::render_cache::RetainedFrameCache::default(),
            panes: crate::pane::Panes::default(),
            frame_now_secs: jiff::Timestamp::now().as_second(),
            // The daemon remembers message IDs and refuses a used one, so they must not start over
            // with the app.
            client_msg_seq: jiff::Timestamp::now().as_microsecond().unsigned_abs(),
            unanswered: HashMap::new(),
            pending_control_requests: HashMap::new(),
            next_control_seq: 0,
            find: crate::ui::find::Find::default(),
            queue: crate::queue::MessageQueue::default(),
            slash_commands: HashMap::new(),
            file_hits: crate::answers::FileHits::default(),
            background_work: HashMap::new(),
            stopping_work: HashSet::new(),
            closing_tabs: HashMap::new(),
            cancelling_closed_tabs: HashSet::new(),
            alerted: HashSet::new(),
            presence: crate::answers::PresenceReport::default(),
            plugin_events: Vec::new(),
            toast_undo: None,
            detach_confirm_agent: None,
            loss_question: None,
            pending_detaches: HashSet::new(),
            pending_archives: HashSet::new(),
            archive_confirmed: 0,
            archive_failed: 0,
            archive_error: None,
            archive_label: None,
            last_archived: None,
            open_when_back: None,
            staged_switches: HashMap::new(),
            plugins: Vec::new(),
            gallery: Default::default(),
            plugin_catalog: Vec::new(),
            plugin_logs: HashMap::new(),
            subscriptions: SubscriptionsStateView::default(),
            subscriptions_refreshing: false,
            subscriptions_revision: 0,
            account_dialog: None,
            account_changes: Default::default(),
            aliases: AliasesState::default(),
            cleanup: CleanupState::default(),
            cleanup_initial_scanned: false,
            schedules: SchedulesState::default(),
            aot_plugins: crate::plugin_aot::AotPluginHost::default(),
            selected_aot_screen: None,
            aot_viewport_width: 1000.0,
            aot_feed: AotFeed::default(),
            sortie_running: None,
            aot_calls: BTreeMap::new(),
            aot_answers: BTreeMap::new(),
            aot_subs: BTreeSet::new(),
            aot_subs_lost: BTreeSet::new(),
            applied_theme: None,
            next_look: None,
            plugin_rpc_cache: BTreeMap::new(),
            plugin_settings_cache: BTreeMap::new(),
            block_details: None,
            graph: crate::agent_graph::AgentGraph::default(),
            processes: ProcessMonitor::default(),
            folder_sizes: FolderSizes::default(),
            worktrees: crate::worktrees::Worktrees::default(),
            disk_tab: crate::ui::disk::DiskTab::default(),
            agent_data: AgentData::default(),
            statistics: crate::statistics::Statistics::default(),
            statistics_page: crate::ui::statistics::StatisticsPage::default(),
            units: Units::default(),
            scratch: Scratch::default(),
            fs_stats: FsMonitor::default(),
            remote_resources: RemoteResourcesState::default(),
            daemon_db_compact: DaemonDbCompactState::default(),
            process_page: ProcessPage::default(),
            skills: crate::skills::Library::default(),
            compacting: compaction::Compacting::default(),
            busy_agents: HashMap::new(),
            busy_workspaces: HashMap::new(),
            busy_total: 0.0,
            on_agents: OnAgents::OpenFirst,
            open_first_later: false,
            yolo_mode: false,
            yolo_until: None,
            yolo_confirm_open: false,
            yolo_plugin: None,
            approval_key: None,
            was_editing: false,
            yolo_approved: HashSet::new(),
            yolo_audit_log: VecDeque::new(),
            yolo_total_approved: 0,
            dictation: crate::dictation::DictationController::new(),
            space_hold: None,
            vibe: crate::ui::vibe::VibeState::new(),
            update_ready: false,
            updates_itself: false,
            update_status: crate::releases::ReleaseStatus::Idle,
            update_note: None,
            check_updates_requested: false,
            install_update_requested: false,
            tp_updates: crate::ui::settings::updates::TpUpdatesState::default(),
            restart_requested: false,
            build_time: None,
            wayland_dnd_rx: None,
            wayland_dnd_hovering: false,
            browser: BrowserUiState::default(),
            last_reported_browser_workspace: None,
            last_window_title: crate::ui::APP_TITLE.to_owned(),
            window_title_buf: String::new(),
            sweep_version: 0,
            pending_permission_responses: HashMap::new(),
            pending_workspace_archives: HashMap::new(),
            pending_workspace_pins: HashMap::new(),
            confirmed_daemon_config: None,
            pending_daemon_config_saves: 0,
            daybreak_in_flight: HashMap::new(),
            daybreak_seq: 0,
            in_flight_switches: HashMap::new(),
            pending_project_removals: HashSet::new(),
        }
    }

    pub fn attach_browser(
        &mut self,
        handle: Option<crate::browser::BrowserHandle>,
        event_rx: Option<crossbeam_channel::Receiver<crate::browser::BrowserEvent>>,
    ) {
        self.browser.handle = handle;
        self.browser.event_rx = event_rx;
    }

    pub fn shutdown_browser(&mut self) {
        if let Some(ref handle) = self.browser.handle {
            handle.send(crate::browser::BrowserCommand::Shutdown);
        }
    }

    pub fn open_browser_view(&mut self) {
        self.focus_mode = false;
        self.active_view = ActiveView::Browser;
        if let Some(handle) = &self.browser.handle {
            handle.send(crate::browser::BrowserCommand::EnsureStarted);
        }
    }

    /// Opens a URL in an embedded browser workspace tab.
    pub fn open_in_paseo_browser(&mut self, raw_url: String) {
        let Some(url) = crate::browser::normalize_browser_url(&raw_url) else {
            self.show_toast(format!("Invalid browser URL: {raw_url}"));
            return;
        };
        let ws_id = self
            .selected_workspace_id
            .clone()
            .unwrap_or_else(|| "default".to_owned());
        if self.browser.handle.is_some() {
            self.open_browser_view();
        }
        if let Some(ref handle) = self.browser.handle {
            handle.send(crate::browser::BrowserCommand::OpenTab {
                workspace_id: ws_id,
                url,
                activate: true,
            });
        } else {
            if let Err(err) = crate::browser::open_external_url(&url) {
                self.show_toast(format!("Could not open the browser: {err}"));
            }
        }
    }

    /// Keeps Chromium screencasting active only while the embedded Browser tab is visible.
    pub fn sync_browser_screencast(&mut self, visible: bool) {
        let desired = if visible {
            self.browser.selected_tab_id.clone().into_iter().collect()
        } else {
            Vec::new()
        };
        self.sync_browser_screencasts(desired);
    }

    /// Keeps Chromium screencasting active for every visible browser tab (single view or split panes).
    pub fn sync_browser_screencasts(&mut self, mut desired: Vec<String>) {
        desired.sort();
        desired.dedup();
        if self.browser.screencast_targets != desired {
            self.browser.screencast_targets = desired.clone();
            if let Some(ref handle) = self.browser.handle {
                handle.send(crate::browser::BrowserCommand::SetScreencasts {
                    browser_ids: desired,
                });
            }
        }
    }

    /// Drains browser engine updates (tab metadata, decoded frames, status) and opens the URLs that
    /// other widgets asked for in the embedded browser.
    pub fn poll_browser_events(&mut self, ctx: &egui::Context) {
        if let Some(url) = crate::browser::take_pending_open_in_paseo_browser(ctx) {
            self.open_in_paseo_browser(url);
        }
        if self.last_reported_browser_workspace != self.selected_workspace_id {
            self.last_reported_browser_workspace = self.selected_workspace_id.clone();
            self.send_cmd(UiCommand::SetActiveWorkspace(
                self.selected_workspace_id.clone(),
            ));
        }
        let mut events = Vec::new();
        if let Some(ref rx) = self.browser.event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                crate::browser::BrowserEvent::TabsChanged(mut tabs) => {
                    let prev_ids: HashSet<String> =
                        self.browser.tabs.iter().map(|t| t.browser_id.clone()).collect();
                    let closing = &mut self.browser.closing;
                    closing.retain(|id| tabs.iter().any(|tab| tab.browser_id == *id));
                    tabs.retain(|tab| !closing.contains(&tab.browser_id));
                    let existing_selected = self
                        .browser
                        .selected_tab_id
                        .as_ref()
                        .filter(|id| tabs.iter().any(|t| &t.browser_id == *id))
                        .cloned();
                    self.browser.selected_tab_id = existing_selected
                        .or_else(|| tabs.last().map(|t| t.browser_id.clone()));
                    let live: HashSet<&str> = tabs.iter().map(|t| t.browser_id.as_str()).collect();
                    self.browser.textures.retain(|k, _| live.contains(k.as_str()));
                    self.browser
                        .last_viewport_sizes
                        .retain(|(_, id), _| live.contains(id.as_str()));
                    if let Some(pane_id) = self.browser.pending_split_pane {
                        if let Some(new_tab) =
                            tabs.iter().rev().find(|t| !prev_ids.contains(&t.browser_id))
                        {
                            self.browser.pending_split_pane = None;
                            let bid = new_tab.browser_id.clone();
                            if let Some(layout) = &mut self.split_layout
                                && layout.pane_ids().contains(&pane_id)
                            {
                                layout.set_pane_content(pane_id, Some(PaneContent::browser(Some(bid))));
                                layout.active_pane = pane_id;
                            }
                        }
                    }
                    self.browser.tabs = tabs;
                    if self.is_split_showing_browser() {
                        self.changes.pane(crate::pane::Pane::Conversation);
                        self.changes.pane(crate::pane::Pane::Tabs);
                    }
                }
                crate::browser::BrowserEvent::TabActivated(id) => {
                    if self.browser.tabs.iter().any(|tab| tab.browser_id == id) {
                        self.browser.selected_tab_id = Some(id);
                    }
                }
                crate::browser::BrowserEvent::Alert(message) => {
                    let message = crate::ui::widgets::head(&message, 300);
                    self.show_toast(format!("The page says: {message}"));
                }
                crate::browser::BrowserEvent::Frame(frame) => {
                    if self.browser.closing.contains(&frame.browser_id) {
                        continue;
                    }
                    if self.is_split_showing_browser() {
                        self.changes.pane(crate::pane::Pane::Conversation);
                    }
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [frame.width, frame.height],
                        &frame.rgba,
                    );
                    if let Some(tex) = self.browser.textures.get_mut(&frame.browser_id) {
                        tex.set(image, egui::TextureOptions::LINEAR);
                    } else {
                        let tex = ctx.load_texture(
                            format!("paseo_browser_{}", frame.browser_id),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.browser.textures.insert(frame.browser_id, tex);
                    }
                }
                crate::browser::BrowserEvent::Status {
                    binary,
                    error,
                    running,
                } => {
                    self.browser.binary_path = binary;
                    self.browser.error = error;
                    self.browser.engine_running = running;
                }
            }
        }
    }

    pub fn has_plugin(&self, id: &str) -> bool {
        self.plugins
            .iter()
            .any(|p| p.id == id && p.enabled && p.status == "running")
    }

    pub const fn use_builtin_subscriptions(&self) -> bool {
        self.config.builtin_plugin_uis.use_subscriptions()
    }

    pub const fn use_builtin_aliases(&self) -> bool {
        self.config.builtin_plugin_uis.use_aliases()
    }

    /// Expands plugin aliases locally until an agent exists to receive them.
    pub fn use_draft_aliases(&self) -> bool {
        self.use_builtin_aliases()
            || (self.lists_compiled("paseo-alias") && self.has_plugin("paseo-alias"))
    }

    pub const fn use_builtin_cleanup(&self) -> bool {
        self.config.builtin_plugin_uis.use_cleanup()
    }

    pub const fn use_builtin_better_paseo(&self) -> bool {
        self.config.builtin_plugin_uis.use_better_paseo()
    }

    pub const fn use_builtin_daybreak(&self) -> bool {
        self.config.builtin_plugin_uis.use_daybreak()
    }

    fn daybreak_change(&self, agent_id: &str, value: Option<bool>) -> Result<bool, &'static str> {
        let Some(agent) = self.agents.get(agent_id).filter(|a| a.snapshot.provider == "codex") else {
            return Err("Daybreak requires Codex");
        };
        let db = crate::plugins::daybreak_state(&agent.snapshot);
        let value = value.unwrap_or(!db.requested);
        if value && let Some(reason) = db.blocked {
            return Err(reason);
        }
        Ok(value)
    }

    pub(crate) fn set_daybreak(&mut self, agent_id: &str, value: Option<bool>, from_command: bool) {
        if !from_command && self.daybreak_in_flight.contains_key(agent_id) {
            return self.show_toast("Daybreak is already changing for this chat");
        }
        let value = match self.daybreak_change(agent_id, value) {
            Ok(value) => value,
            Err(reason) => return self.show_toast(reason),
        };
        let command = from_command.then(|| std::mem::take(&mut self.composer_text));
        self.daybreak_seq = self.daybreak_seq.wrapping_add(1);
        let seq = self.daybreak_seq;
        self.daybreak_in_flight.insert(agent_id.to_owned(), seq);
        self.ask(Ask::Daybreak { agent_id: agent_id.to_owned(), value, command, seq });
        self.show_toast(if value { "Turning Daybreak on" } else { "Turning Daybreak off" });
    }

    /// Whether the New workspace page has the Daybreak switch. It is there with the interface of
    /// the plugin too, as compiled items of a message box know only the agent on screen.
    pub fn offers_daybreak_for_draft(&self) -> bool {
        let draft = &self.new_workspace;
        if draft.provider != "codex" || !self.has_plugin("paseo-daybreak") {
            return false;
        }
        self.use_builtin_daybreak() || self.lists_compiled("paseo-daybreak")
    }

    pub fn use_builtin_nested_workspaces(&self) -> bool {
        self.config.effective_nested_workspaces()
            || (self.lists_compiled("nested-workspaces")
                && self.aot_plugins.is_loaded("nested-workspaces"))
    }

    /// Leaves any built-in plugin view that is currently disabled.
    pub fn enforce_active_view_enabled(&mut self) {
        if !self.config.builtin_plugin_uis.use_yolo() {
            self.disable_yolo_mode();
        }
        let disabled = match self.active_view {
            ActiveView::Subscriptions => !self.use_builtin_subscriptions(),
            ActiveView::Aliases => !self.use_builtin_aliases(),
            ActiveView::Cleanup => !self.use_builtin_cleanup(),
            ActiveView::Yolo => !self.config.builtin_plugin_uis.use_yolo(),
            ActiveView::Statistics => !self.config.builtin_plugin_uis.use_statistics(),
            ActiveView::BetterPaseoTasks => !self.use_builtin_better_paseo(),
            ActiveView::Spydr => !self.config.builtin_plugin_uis.use_spydr(),
            ActiveView::Skills => !self.config.builtin_plugin_uis.use_skills(),
            ActiveView::Schedules => !self.config.builtin_plugin_uis.use_schedules(),
            ActiveView::AgentGraph => !self.config.builtin_plugin_uis.use_agent_graph(),
            ActiveView::Arena => !self.config.builtin_plugin_uis.use_agent_arena(),
            ActiveView::Processes => !self.config.builtin_plugin_uis.use_resources(),
            ActiveView::Map => !self.config.builtin_plugin_uis.use_map(),
            ActiveView::Sweep => !self.config.builtin_plugin_uis.use_sweep(),
            ActiveView::ImportSessions => !self.config.builtin_plugin_uis.use_import_sessions(),
            ActiveView::BugReports => !self.config.builtin_plugin_uis.use_bug_reports(),
            // A page stays while its plugin compiles or waits for the daemon's list.
            ActiveView::AotPlugin => {
                !self.config.experimental_aot_plugins
                    || self.selected_aot_screen.as_ref().is_none_or(|(id, _)| {
                        self.config.disabled_plugin_uis.contains(id)
                            || (!self.plugins.is_empty()
                                && self.aot_plugins.status(id)
                                    == &crate::plugin_aot::AotLoadStatus::Idle)
                    })
            }
            _ => false,
        };
        if disabled {
            self.active_view = ActiveView::Conversation;
        }
        if !self.config.use_better_paseo_block_details() {
            self.block_details = None;
        }
    }

    /// Plugin name, or its ID until the daemon lists it.
    pub fn plugin_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.plugins
            .iter()
            .find(|plugin| plugin.id == id)
            .and_then(|plugin| plugin.name.as_deref())
            .unwrap_or(id)
    }

    /// What a plugin says it does, as a sentence under the title of its page.
    pub fn plugin_description(&self, id: &str) -> String {
        let own = self
            .plugins
            .iter()
            .find(|plugin| plugin.id == id)
            .and_then(|plugin| plugin.description.as_deref())
            .and_then(|text| text.lines().next())
            .map_or("", |line| line.trim().trim_end_matches('.'));
        if own.is_empty() {
            return format!("From the plugin {}.", self.plugin_name(id));
        }
        format!("{own}.")
    }

    /// Whether the compiled UI of `plugin_id` is enabled (compiled plugins on, not disabled for
    /// this plugin, and not superseded by an active built-in UI).
    pub fn lists_compiled(&self, plugin_id: &str) -> bool {
        self.config.uses_compiled_plugin_ui(plugin_id)
    }

    /// Unloads any loaded compiled plugin whose UI is disabled or superseded by a built-in UI.
    pub fn sync_compiled_plugin_uis(&mut self) {
        let to_unload: Vec<String> = self
            .aot_plugins
            .status_views()
            .into_iter()
            .filter(|sv| {
                sv.status == crate::plugin_aot::AotLoadStatus::Loaded
                    && !self.lists_compiled(&sv.plugin_id)
            })
            .map(|sv| sv.plugin_id)
            .collect();
        for id in to_unload {
            self.aot_plugins.unload(&id);
        }
    }

    pub fn open_aot_screen(&mut self, plugin_id: String, screen_id: String) {
        self.selected_aot_screen = Some((plugin_id, screen_id));
        self.active_view = ActiveView::AotPlugin;
    }

    pub fn compile_aot_plugin(&mut self, plugin_id: &str, ctx: &egui::Context) {
        let Some(plugin) = self.plugins.iter().find(|p| p.id == plugin_id) else {
            self.show_toast(format!("Plugin {plugin_id} not found"));
            return;
        };
        let path = std::path::PathBuf::from(&plugin.path);
        match self
            .aot_plugins
            .start_compile(plugin_id.to_owned(), path, ctx.clone())
        {
            Ok(()) => self.show_toast(format!("Compiling {}", self.plugin_name(plugin_id))),
            Err(err) => self.show_compile_error(plugin_id, &err),
        }
    }

    fn show_compile_error(&mut self, plugin_id: &str, err: &str) {
        let name = self.plugin_name(plugin_id);
        let reason = crate::ui::widgets::single_line_summary(err, 120);
        self.show_toast(format!("{name} failed: {reason}"));
    }

    pub fn compile_all_aot_plugins(&mut self, ctx: &egui::Context) {
        let targets: Vec<(String, std::path::PathBuf)> = self
            .plugins
            .iter()
            .filter(|p| p.enabled && !p.path.is_empty())
            .filter_map(|p| {
                let dir = std::path::PathBuf::from(&p.path);
                self.gallery.files.entries.get(&p.id).filter(|local| local.code).map(|_| (p.id.clone(), dir))
            })
            .collect();
        if targets.is_empty() {
            self.show_toast("No enabled plugin has client code");
            return;
        }
        let count = targets.len();
        let mut failure = None;
        for (id, dir) in targets {
            if let Err(error) = self.aot_plugins.start_compile(id.clone(), dir, ctx.clone()) {
                failure = Some((id, error));
            }
        }
        if let Some((id, error)) = failure {
            self.show_compile_error(&id, &error);
        } else {
            self.show_toast(format!("Compiling {}", plural(count, "plugin")));
        }
    }

    /// Serializes live app state (including active theme palette and optional UI event) for Porffor AOT plugins.
    /// The event comes with the run of the plugin that it was made in.
    pub fn build_aot_input_json(
        &self,
        event: Option<(u64, &crate::plugin_aot::PluginUiEvent)>,
        answers: &[serde_json::Value],
    ) -> String {
        let p = &self.palette;
        let hex = |c: egui::Color32| {
            let c = crate::plugin_aot::opaque(p, c);
            format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
        };
        let mut workspaces_map = serde_json::Map::new();
        for (id, ws) in &self.workspaces {
            let status = match self.workspace_status(id) {
                AgentStatus::NeedsInput => "needs_input",
                AgentStatus::Failed => "failed",
                AgentStatus::RateLimited => "rate_limited",
                AgentStatus::Running => "running",
                AgentStatus::Unread => "unread",
                AgentStatus::Idle => "idle",
            };
            workspaces_map.insert(id.clone(), plugin_facts::workspace(ws, status));
        }
        let mut agents_map = serde_json::Map::new();
        for (id, entry) in &self.agents {
            agents_map.insert(id.clone(), plugin_facts::agent(&entry.snapshot));
        }
        let mut settings_map = serde_json::Map::new();
        let mut revisions_map = serde_json::Map::new();
        for (sid, (rev, vals)) in &self.plugin_settings_cache {
            settings_map.insert(sid.clone(), vals.clone());
            revisions_map.insert(sid.clone(), json!(rev));
        }
        settings_map
            .entry("aliases".to_owned())
            .or_insert_with(|| json!({ "aliases": self.aliases.aliases }));
        revisions_map
            .entry("aliases".to_owned())
            .or_insert_with(|| json!(self.aliases.revision));
        let empty = self.empty_projects.iter().filter(|prj| !self.projects.contains_key(&prj.project_id));
        let projects_list: Vec<_> = self.projects.values().chain(empty).map(plugin_facts::project).collect();
        let now_secs = self.frame_now_secs;
        let connection = match self.connection {
            ConnectionState::Connected(_) => "online",
            ConnectionState::Connecting(_) => "connecting",
            ConnectionState::Disconnected(_) => "offline",
        };
        let hosts_list: Vec<serde_json::Value> = self
            .config
            .hosts
            .iter()
            .map(|h| {
                let status = if h.is_at(&self.daemon_url) {
                    connection
                } else if h.status.is_empty() {
                    "saved"
                } else {
                    h.status.as_str()
                };
                json!({
                    "serverId": h.id,
                    "id": h.id,
                    "label": h.label,
                    "status": status,
                })
            })
            .collect();
        let saved_host = self.config.hosts.iter().position(|h| h.is_at(&self.daemon_url));
        let host = saved_host.map_or_else(
            || {
                let label = self.last_connected_hostname.as_ref().unwrap_or(&self.daemon_url);
                json!({ "id": self.daemon_url, "label": label, "status": connection })
            },
            |at| hosts_list[at].clone(),
        );
        let viewport_w = self.aot_viewport_width.max(320.0);
        let draft = self.active_view == ActiveView::NewWorkspace;
        let mut root = json!({
            "workspaceId": if draft { &self.new_workspace.workspace_id } else { &self.selected_workspace_id },
            "agentId": self.selected_agent_id.as_deref().filter(|_| !draft),
            "composerText": if draft { &self.new_workspace.prompt } else { &self.composer_text },
            // Runs the plugins again for texts such as "2m ago".
            "minute": now_secs / 60,
            "layout": {
                "width": viewport_w,
                "compact": viewport_w < 620.0,
            },
            "host": host,
            "hosts": hosts_list,
            "theme": {
                "colors": {
                    "surface0": hex(p.surface0),
                    "surface1": hex(p.surface1),
                    "surface2": hex(p.surface2),
                    "border": hex(p.border),
                    "foreground": hex(p.foreground),
                    "foregroundMuted": hex(p.foreground_muted),
                    "foregroundExtraMuted": hex(p.foreground_extra_muted),
                    "accent": hex(p.accent),
                    "accentForeground": hex(p.accent_foreground),
                    "statusSuccess": hex(p.status_success),
                    "statusWarning": hex(p.status_warning),
                    "statusDanger": hex(p.status_danger),
                },
            },
            "workspaces": workspaces_map,
            "agents": agents_map,
            "projects": projects_list,
            "settings": settings_map,
            "settingsRevisions": revisions_map,
            "openScreen": self.open_aot_screen_id().map(|(_, screen_id)| screen_id),
            "sortieExplorer": self.sortie_explorer_input(),
            "answers": answers,
        });
        if let Some(ev) = event
            && let Some(obj) = root.as_object_mut()
        {
            let (run, ev) = ev;
            let ev_json = match ev {
                crate::plugin_aot::PluginUiEvent::Press(id) => {
                    json!({ "kind": "press", "id": id, "gen": run })
                }
                crate::plugin_aot::PluginUiEvent::InputChanged { id, value } => {
                    json!({ "kind": "input", "id": id, "value": value, "gen": run })
                }
                crate::plugin_aot::PluginUiEvent::Command { id, args } => {
                    json!({ "kind": "command", "id": id, "value": args, "gen": run })
                }
            };
            obj.insert("event".into(), ev_json);
        }
        crate::plugin_aot::input_with_versions(&root)
    }

    /// Dispatches an interactive UI event into a loaded AOT plugin and executes returned host effects.
    pub fn dispatch_aot_event(
        &mut self,
        plugin_id: &str,
        event: &crate::plugin_aot::PluginUiEvent,
        ctx: &egui::Context,
    ) {
        let run = self.aot_plugins.output_for(plugin_id).map_or(0, |out| out.run);
        let input = self.build_aot_input_json(Some((run, event)), &[]);
        self.aot_plugins.run_now(plugin_id, input.into(), Some(event), ctx);
    }

    /// Sends a compiled plugin's request, or rejects it when disconnected.
    fn ask_for_plugin(&mut self, plugin_id: &str, call: u64, request: UiCommand) {
        if matches!(self.connection, ConnectionState::Connected(_)) {
            self.aot_calls.insert(call, plugin_id.to_owned());
            self.send_cmd(request);
        } else {
            self.answer_plugin(plugin_id.to_owned(), call, Err("Paseo is not connected".to_owned()));
        }
    }

    /// Keeps the answer for the plugin's next run.
    fn answer_plugin(&mut self, plugin_id: String, call: u64, output: Result<serde_json::Value, String>) {
        let answer = match output {
            Ok(output) => json!({ "call": call, "output": output }),
            Err(error) => json!({ "call": call, "error": error }),
        };
        self.aot_answers.entry(plugin_id).or_default().push(answer);
    }

    /// Asks for what the compiled plugins newly listen to, and ends what they no longer do.
    fn sync_aot_subscriptions(&mut self) {
        if !self.features().plugin_subscriptions {
            return;
        }
        let subs = || {
            let shown = self.aot_plugins.loaded_outputs().filter(|(plugin_id, _)| self.lists_compiled(plugin_id));
            shown.flat_map(|(plugin_id, out)| out.subscriptions.iter().map(move |sub| (plugin_id, sub)))
        };
        let is_open = |plugin_id: &str, id: u64| self.aot_subs.iter().any(|(plugin, sub)| *sub == id && plugin == plugin_id);
        // Most frames change nothing.
        if subs().count() == self.aot_subs.len() && subs().all(|(plugin_id, sub)| is_open(plugin_id, sub.id)) {
            return;
        }
        for (plugin_id, sub) in subs().filter(|(plugin_id, sub)| !is_open(plugin_id, sub.id)) {
            self.send_cmd(UiCommand::PluginRpcSubscribe {
                plugin_id: plugin_id.to_owned(),
                method: sub.name.clone(),
                input: sub.input.clone(),
                sub: sub.id,
            });
        }
        let wanted: BTreeSet<(String, u64)> = subs().map(|(plugin_id, sub)| (plugin_id.to_owned(), sub.id)).collect();
        for (plugin_id, sub) in self.aot_subs.difference(&wanted) {
            self.send_cmd(UiCommand::PluginRpcRelease { plugin_id: plugin_id.clone(), sub: *sub });
        }
        self.aot_subs = wanted;
    }

    fn hear_for_plugin(&mut self, plugin_id: String, sub: u64, news: PluginNews) {
        let key = (plugin_id, sub);
        if !self.aot_subs.contains(&key) {
            return;
        }
        let news = match news {
            PluginNews::Live => json!({ "sub": sub, "kind": "live" }),
            PluginNews::Event(event) => json!({ "sub": sub, "kind": "event", "event": event }),
            PluginNews::Ended => json!({ "sub": sub, "kind": "closed" }),
            PluginNews::Refused(error) => json!({ "sub": sub, "kind": "closed", "error": error }),
            PluginNews::Lost => {
                self.aot_subs_lost.insert(key);
                return;
            }
        };
        self.aot_answers.entry(key.0).or_default().push(news);
    }

    fn apply_aot_effects(
        &mut self,
        plugin_id: &str,
        effects: Vec<crate::plugin_aot::PluginEffect>,
        ctx: &egui::Context,
    ) {
        for effect in effects {
            // A compiled plugin may predate session eligibility or have rendered before a login change.
            if let crate::plugin_aot::PluginEffect::Rpc { method, input, call } = &effect
                && plugin_id == "paseo-daybreak" && method == "daybreak.toggle"
                && input["value"] != false
                && let Err(reason) = self.daybreak_change(input["agentId"].as_str().unwrap_or_default(), Some(true))
            {
                if let Some(call) = call {
                    self.answer_plugin(plugin_id.to_owned(), *call, Err(reason.to_owned()));
                }
                self.show_toast(reason);
                continue;
            }
            match effect {
                crate::plugin_aot::PluginEffect::Copy { text } => {
                    crate::clipboard::write_clipboard_text(ctx, &text);
                }
                crate::plugin_aot::PluginEffect::Toast { message } => {
                    self.show_toast(message);
                }
                crate::plugin_aot::PluginEffect::Rpc {
                    method,
                    input,
                    call: Some(call),
                } => {
                    let plugin_id = plugin_id.to_owned();
                    let request = UiCommand::PluginCall { plugin_id: plugin_id.clone(), method, input, call };
                    self.ask_for_plugin(&plugin_id, call, request);
                }
                crate::plugin_aot::PluginEffect::Rpc { method, input, .. } => {
                    self.send_cmd(UiCommand::PluginRpc {
                        plugin_id: plugin_id.to_owned(),
                        method,
                        input,
                    });
                }
                crate::plugin_aot::PluginEffect::OpenUrl { url } => {
                    if !url.is_empty()
                        && let Err(err) = crate::browser::open_external_url(&url)
                    {
                        self.show_toast(format!("Could not open the link: {err}"));
                    }
                }
                crate::plugin_aot::PluginEffect::OpenBrowser { url } => {
                    // The address can hold a sign-in token, so the message leaves it out.
                    if crate::browser::open_link_in_built_in_browser(ctx, &url).is_err() {
                        self.show_toast("The plugin gave an address that is not a web page");
                    }
                }
                crate::plugin_aot::PluginEffect::OpenScreen { screen_id } => {
                    self.open_aot_screen(plugin_id.to_owned(), screen_id);
                }
                crate::plugin_aot::PluginEffect::SetComposerText { text } => {
                    if self.active_view == ActiveView::NewWorkspace {
                        if self.creating {
                            continue;
                        }
                        self.new_workspace.prompt = text;
                    } else {
                        self.composer_text = text;
                    }
                    self.focus_composer = true;
                    self.cursor_to_end = true;
                }
                crate::plugin_aot::PluginEffect::ArchiveAgent { agent_id } => {
                    self.archive_agent(agent_id);
                }
                crate::plugin_aot::PluginEffect::ArchiveWorkspace { workspace_id } => {
                    self.archive_workspace(workspace_id, false);
                }
                crate::plugin_aot::PluginEffect::ReloadAgent { agent_id, call } => {
                    let plugin_id = plugin_id.to_owned();
                    let request = UiCommand::PluginReloadAgent { plugin_id: plugin_id.clone(), agent_id, call };
                    self.ask_for_plugin(&plugin_id, call, request);
                }
                crate::plugin_aot::PluginEffect::SendMessage { agent_id, text, call } => {
                    let sent = if !matches!(self.connection, ConnectionState::Connected(_)) {
                        Err("Paseo is not connected".to_owned())
                    } else if !self.agents.contains_key(&agent_id) {
                        Err("The agent is not open".to_owned())
                    } else {
                        let draft = ComposerDraft { text: text.clone(), images: Vec::new() };
                        let behavior = self.config.send_behavior;
                        self.dispatch_message_to_agent(agent_id, text, Vec::new(), draft, behavior);
                        Ok(serde_json::Value::Null)
                    };
                    self.answer_plugin(plugin_id.to_owned(), call, sent);
                }
            }
        }
    }

    /// Polls finished Porffor builds, loads cached `.so` plugins, and compiles and runs plugins
    /// when state changes. `had_events` says that the daemon sent something since the last frame.
    pub fn poll_aot_plugins(&mut self, ctx: &egui::Context, had_events: bool) {
        if !self.config.experimental_aot_plugins {
            self.aot_plugins.unload_all();
            return;
        }
        for (plugin_id, res) in self.aot_plugins.poll_compiles() {
            if plugin_id == "sortie" && self.explorer.active_tab == ExplorerTab::Sortie {
                self.changes.pane(crate::pane::Pane::Explorer);
            }
            match res {
                Ok(()) => {
                    if !self.lists_compiled(&plugin_id) {
                        self.aot_plugins.unload(&plugin_id);
                    }
                    self.show_toast(format!("Compiled {}", self.plugin_name(&plugin_id)));
                }
                Err(err) => self.show_compile_error(&plugin_id, &err),
            }
        }
        self.sync_compiled_plugin_uis();
        let enabled: Vec<(String, std::path::PathBuf)> = self
            .plugins
            .iter()
            .filter(|p| p.enabled && !p.path.is_empty() && self.lists_compiled(&p.id))
            .map(|p| (p.id.clone(), std::path::PathBuf::from(&p.path)))
            .collect();
        for (id, dir) in enabled {
            if self.aot_plugins.try_load_cached(&id)
                && crate::plugin_aot::find_client_entry(&dir).is_some()
            {
                let _ = self.aot_plugins.start_compile(id, dir, ctx.clone());
            }
        }
        let sortie_visible = self.sortie_explorer_workspace().is_some();
        let sortie_before = sortie_visible.then(|| self.aot_plugins.output_for("sortie").cloned()).flatten();
        for (pid, effect) in self.aot_plugins.poll_runs() {
            self.apply_aot_effects(&pid, vec![effect], ctx);
        }
        if sortie_visible {
            let sortie_after = self.aot_plugins.output_for("sortie");
            if sortie_before.as_ref().map(Arc::as_ptr) != sortie_after.map(Arc::as_ptr) {
                self.changes.pane(crate::pane::Pane::Explorer);
            }
        }
        self.sync_aot_subscriptions();
        if self.aot_plugins.any_loaded() {
            self.feed_aot_plugins(ctx, had_events);
        }
    }

    /// Active compiled page's `(plugin, screen)` (task board is built-in).
    fn open_aot_screen_id(&self) -> Option<(&str, &str)> {
        if self.sortie_explorer_workspace().is_some() {
            return Some(("sortie", "sessions"));
        }
        let (plugin_id, screen_id) = self.selected_aot_screen.as_ref()?;
        if self.active_view != ActiveView::AotPlugin || plugin_id == "better-paseo" && screen_id == "tasks" {
            return None;
        }
        let screens = self.aot_plugins.output_for(plugin_id).map_or(&[][..], |out| &out.screens);
        let known = screens.iter().any(|s| s.id == *screen_id);
        let shown = screens.first().filter(|_| !known).map_or(screen_id, |first| &first.id);
        Some((plugin_id, shown))
    }

    /// Runs the compiled plugins once the app has changed.
    fn feed_aot_plugins(&mut self, ctx: &egui::Context, had_events: bool) {
        /// Minimum interval between state snapshots (each takes a few ms).
        const LEAST_WAIT: Duration = Duration::from_millis(250);
        // What the user just changed shows at once, and all else soon.
        let draft = self.active_view == ActiveView::NewWorkspace;
        let composer_text = if draft { &self.new_workspace.prompt } else { &self.composer_text };
        let place = {
            let mut hasher = std::hash::DefaultHasher::new();
            draft.hash(&mut hasher);
            if draft {
                self.new_workspace.workspace_id.hash(&mut hasher);
            }
            self.selected_workspace_id.hash(&mut hasher);
            self.selected_agent_id.hash(&mut hasher);
            self.aot_viewport_width.to_bits().hash(&mut hasher);
            self.palette.surface0.hash(&mut hasher);
            self.palette.accent.hash(&mut hasher);
            self.open_aot_screen_id().hash(&mut hasher);
            if let Some(workspace) = self.sortie_explorer_workspace() {
                workspace.hash(&mut hasher);
                self.sortie_explorer_width().to_bits().hash(&mut hasher);
            }
            hasher.finish()
        };
        let feed = &mut self.aot_feed;
        let urgent = feed.place != place || feed.answered;
        feed.stale |= had_events
            || urgent
            || feed.minute != self.frame_now_secs / 60
            || feed.composer_text != *composer_text;
        let waited = feed.built.map_or(Duration::MAX, |at| at.elapsed());
        if feed.stale && (urgent || waited >= LEAST_WAIT) {
            let input = self.build_aot_input_json(None, &[]);
            self.aot_feed = AotFeed {
                input: input.into(),
                built: Some(Instant::now()),
                place,
                minute: self.frame_now_secs / 60,
                composer_text: composer_text.clone(),
                stale: false,
                answered: false,
            };
        } else if feed.stale {
            ctx.request_repaint_after(LEAST_WAIT - waited);
        }
        let open = self.open_aot_screen_id().map(|(plugin_id, _)| plugin_id.to_owned());
        for (plugin_id, event) in std::mem::take(&mut self.plugin_events) {
            self.dispatch_aot_event(&plugin_id, &event, ctx);
        }
        for (plugin_id, answers) in std::mem::take(&mut self.aot_answers) {
            // A plugin that asks again after each answer would never pause.
            let wait = self.aot_plugins.answer_wait(&plugin_id, open.as_deref() == Some(&plugin_id));
            if wait > Duration::ZERO {
                ctx.request_repaint_after(wait);
                self.aot_answers.insert(plugin_id, answers);
                continue;
            }
            let input = self.build_aot_input_json(None, &answers);
            self.aot_plugins.run_now(&plugin_id, input.into(), None, ctx);
        }
        let input = &self.aot_feed.input;
        if let Some(wait) = self.aot_plugins.run_due(input, urgent, open.as_deref(), ctx) {
            ctx.request_repaint_after(wait);
        }
        if self.active_view == ActiveView::AotPlugin || self.sortie_explorer_workspace().is_some() {
            ctx.request_repaint_after(Duration::from_secs(60 - self.frame_now_secs.rem_euclid(60) as u64));
        }
    }

    /// Returns the cached `(uri, bytes)` real project icon for `cwd` (longest-prefix match on project root).
    pub fn project_icon_for_cwd(&self, cwd: &str) -> Option<&(String, Arc<[u8]>)> {
        self.project_icon_id_for_cwd(cwd).and_then(|pid| self.project_icons.get(pid))
    }

    pub fn project_icon_color_for_cwd(&self, cwd: &str) -> Option<egui::Color32> {
        self.project_icon_id_for_cwd(cwd).and_then(|pid| self.project_icon_colors.get(pid)).copied()
    }

    pub fn project_icon_color(&self, project_id: &str) -> Option<egui::Color32> {
        self.project_icon_colors.get(project_id).copied()
    }

    fn project_icon_id_for_cwd(&self, cwd: &str) -> Option<&str> {
        let norm = cwd.trim_end_matches('/');
        if let Some(pid) = self.project_by_root.get(norm)
            && self.project_icons.contains_key(pid)
        {
            return Some(pid);
        }
        // Longest prefix match (covers worktrees & subdirectories inside a project)
        let mut best_len = 0usize;
        let mut best_pid: Option<&str> = None;
        for (root, pid) in &self.project_by_root {
            if !self.project_icons.contains_key(pid) {
                continue;
            }
            if norm.len() > root.len()
                && norm.starts_with(root.as_str())
                && norm.as_bytes().get(root.len()) == Some(&b'/')
                && root.len() > best_len
            {
                best_len = root.len();
                best_pid = Some(pid.as_str());
            }
        }
        best_pid
    }

    pub fn project_icon_for_project_id(&self, project_id: &str) -> Option<&(String, Arc<[u8]>)> {
        self.project_icons.get(project_id)
    }

    /// Extracts the directory path from a sidebar `collapse_key` (`prj:<id>` or `host:<id>:<path>`)
    /// and finds its icon.
    pub fn project_icon_for_collapse_key(&self, key: &str) -> Option<&(String, Arc<[u8]>)> {
        if let Some(pid) = key.strip_prefix("prj:")
            && let Some(icon) = self.project_icons.get(pid)
        {
            return Some(icon);
        }
        if let Some(icon) = self.project_icons.get(key) {
            return Some(icon);
        }
        let dir = key
            .strip_prefix("host:")
            .and_then(|rest| rest.split_once(':'))
            .map(|(_, path)| path)
            .unwrap_or(key);
        self.project_icon_for_cwd(dir)
    }

    pub fn request_remote_image(&mut self, path: &str) {
        if path.is_empty() || self.remote_images.contains_key(path) {
            return;
        }
        self.remote_images
            .insert(path.to_owned(), RemoteImageState::Pending);
        self.send_cmd(UiCommand::FetchUploadedImage {
            path: path.to_owned(),
        });
    }

    pub fn paste_images(&mut self, images: impl IntoIterator<Item = PastedImage>) {
        let target = match self.active_view {
            ActiveView::NewWorkspace if !self.creating => &mut self.new_workspace_images,
            ActiveView::Conversation if self.selected_agent_id.is_some() => &mut self.pasted_images,
            ActiveView::BugReports if self.bug_reports.form.open => {
                for image in images {
                    self.bug_reports.form.pictures.push(image);
                    self.next_pasted_image_id += 1;
                }
                return;
            }
            _ => return,
        };
        for image in images {
            target.push(image);
            self.next_pasted_image_id += 1;
            self.focus_composer = true;
        }
    }

    /// Attaches raw image bytes (PNG/JPEG/WebP/GIF) as a composer thumbnail chip.
    pub fn attach_image_bytes(&mut self, raw: Vec<u8>, is_png: bool) -> bool {
        use base64::Engine as _;
        let (w, h, png_vec) = if is_png {
            let dims = image::load_from_memory(&raw)
                .map(|im| (im.width(), im.height()))
                .unwrap_or((0, 0));
            (dims.0, dims.1, raw)
        } else if let Ok(dyn_im) = image::load_from_memory(&raw) {
            let mut buf = Vec::new();
            if dyn_im
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .is_ok()
            {
                (dyn_im.width(), dyn_im.height(), buf)
            } else {
                return false;
            }
        } else {
            return false;
        };
        let id = self.next_pasted_image_id;
        self.next_pasted_image_id += 1;
        let base64_png = base64::engine::general_purpose::STANDARD.encode(&png_vec);
        let uri = format!("bytes://paseo-dropped-img-{id}.png");
        let target = if self.active_view == ActiveView::NewWorkspace && !self.creating {
            &mut self.new_workspace_images
        } else if self.active_view == ActiveView::BugReports && self.bug_reports.form.open {
            &mut self.bug_reports.form.pictures
        } else {
            &mut self.pasted_images
        };
        target.push(PastedImage {
            id,
            width: w,
            height: h,
            png_bytes: Arc::from(png_vec),
            base64_png,
            uri,
        });
        true
    }

    /// Whether the active daemon URL points to a remote host (not localhost / unix socket / empty).
    pub fn is_remote_host(&self) -> bool {
        !self.daemon_url.trim().is_empty() && !crate::local_diff::is_local_daemon(&self.daemon_url)
    }

    /// Returns the terminal ID currently targeted by the user (quick terminal, main terminal tab,
    /// or active/focused split terminal pane).
    pub fn active_terminal_id(&self, ctx: Option<&egui::Context>) -> Option<String> {
        if let Some(id) = self.quick_terminal.open_id() {
            return Some(id.to_owned());
        }
        if self.active_view == ActiveView::Terminal {
            return self.terminal_dock.observing.clone();
        }
        if self.active_view == ActiveView::Conversation && self.is_split() {
            if let Some(ctx) = ctx {
                for dock in self.split_terminal_docks.values() {
                    if dock
                        .focus
                        .is_some_and(|id| ctx.memory(|memory| memory.has_focus(id)))
                        && let Some(tid) = dock.observing.as_ref()
                    {
                        return Some(tid.clone());
                    }
                }
            }
            if let Some(layout) = self.split_layout.as_ref()
                && let Some(dock) = self.split_terminal_docks.get(&layout.active_pane)
                && let Some(tid) = dock.observing.as_ref()
            {
                return Some(tid.clone());
            }
        }
        None
    }

    /// Sends pasted text into a terminal, respecting bracketed paste mode when the terminal grid
    /// is attached.
    pub fn paste_text_into_terminal(&mut self, terminal_id: &str, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        #[cfg(tpui_ghostty)]
        let encoded = {
            let dock = if self.quick_terminal.dock.observing.as_deref() == Some(terminal_id) {
                Some(&self.quick_terminal.dock)
            } else if self.terminal_dock.observing.as_deref() == Some(terminal_id) {
                Some(&self.terminal_dock)
            } else {
                self.split_terminal_docks
                    .values()
                    .find(|d| d.observing.as_deref() == Some(terminal_id))
            };
            dock.and_then(|d| d.grid.as_ref())
                .and_then(|g| g.paste(text))
                .unwrap_or_else(|| text.to_owned())
        };
        #[cfg(not(tpui_ghostty))]
        let encoded = text.to_owned();

        self.send_cmd(UiCommand::SendTerminalInput {
            terminal_id: terminal_id.to_owned(),
            data: encoded,
        });
        true
    }

    fn enqueue_remote_upload(
        &mut self,
        target: crate::client::UploadTarget,
        source: crate::client::UploadSource,
        display_name: String,
    ) {
        let upload_id = self.next_upload_id;
        self.next_upload_id += 1;
        self.active_uploads.insert(upload_id, display_name);
        self.send_cmd(UiCommand::UploadFile {
            upload_id,
            target,
            source,
        });
    }

    /// Handles a clipboard paste targeted at an active terminal (text, copied files, or images).
    pub fn handle_terminal_paste(
        &mut self,
        terminal_id: String,
        paste: crate::clipboard::ClipboardTerminalPaste,
    ) {
        match paste {
            crate::clipboard::ClipboardTerminalPaste::Text(text) => {
                self.paste_text_into_terminal(&terminal_id, &text);
            }
            crate::clipboard::ClipboardTerminalPaste::Files(paths) => {
                self.handle_dropped_paths_for_target(&paths, Some(terminal_id));
            }
            crate::clipboard::ClipboardTerminalPaste::Image(img) => {
                if !self.is_remote_host() {
                    self.show_toast("Clipboard images attach in the message box or remote terminals");
                    return;
                }
                if !self.features().uploaded_image_attachments {
                    self.show_toast("Remote host does not support file uploads");
                    return;
                }
                let file_name = format!("clipboard-{}.png", img.id);
                self.enqueue_remote_upload(
                    crate::client::UploadTarget::Terminal { terminal_id },
                    crate::client::UploadSource::Bytes {
                        file_name: file_name.clone(),
                        mime_type: "image/png".to_owned(),
                        bytes: img.png_bytes,
                    },
                    file_name.clone(),
                );
                self.show_toast(format!("Uploading {file_name}..."));
            }
        }
    }

    /// Handles dropped image bytes (Wayland DnD or `Event::PasteImage`), routing to a remote
    /// terminal upload when targeted at a remote terminal or attaching to the composer otherwise.
    pub fn handle_dropped_image_bytes_for_target(
        &mut self,
        bytes: Vec<u8>,
        is_png: bool,
        terminal_target: Option<String>,
    ) {
        if let Some(terminal_id) = terminal_target {
            if !self.is_remote_host() {
                self.show_toast("Image drops attach in the message box or remote terminals");
                return;
            }
            if !self.features().uploaded_image_attachments {
                self.show_toast("Remote host does not support file uploads");
                return;
            }
            let ext = if is_png { "png" } else { "bin" };
            let mime = if is_png {
                "image/png"
            } else {
                "application/octet-stream"
            };
            let file_name = format!("dropped-{}.{ext}", self.next_upload_id);
            self.enqueue_remote_upload(
                crate::client::UploadTarget::Terminal { terminal_id },
                crate::client::UploadSource::Bytes {
                    file_name: file_name.clone(),
                    mime_type: mime.to_owned(),
                    bytes: Arc::from(bytes),
                },
                file_name.clone(),
            );
            self.show_toast(format!("Uploading {file_name}..."));
            return;
        }

        let in_new_workspace = self.active_view == ActiveView::NewWorkspace && !self.creating;
        if self.attach_image_bytes(bytes, is_png) {
            if !in_new_workspace {
                self.active_view = ActiveView::Conversation;
            }
            self.focus_composer = true;
            self.show_toast("Attached 1 image");
        }
    }

    fn insert_composer_path(&mut self, path: &std::path::Path, in_new_workspace: bool) -> bool {
        let agent = self
            .selected_agent_id
            .as_ref()
            .and_then(|id| self.agents.get(id))
            .filter(|_| !in_new_workspace);
        // An agent knows the files of its own folder by a shorter path.
        let home = agent
            .map(|agent| agent.snapshot.cwd.clone())
            .filter(|cwd| !cwd.is_empty());
        let within = home.as_ref().and_then(|home| path.strip_prefix(home).ok());
        let s = within
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(path)
            .to_string_lossy();
        if s.is_empty() {
            return false;
        }
        let text = if in_new_workspace {
            &mut self.new_workspace.prompt
        } else {
            &mut self.composer_text
        };
        if !text.is_empty() && !text.ends_with(' ') {
            text.push(' ');
        }
        text.push('@');
        text.push_str(&s);
        text.push(' ');
        true
    }

    /// Handles dropped files (images -> thumbnail chips; other files -> `@path`, or remote upload
    /// when connected to a remote host).
    pub fn handle_dropped_paths(&mut self, paths: &[std::path::PathBuf]) {
        self.handle_dropped_paths_for_target(paths, None);
    }

    /// Handles dropped or pasted local file paths with an optional active terminal target.
    pub fn handle_dropped_paths_for_target(
        &mut self,
        paths: &[std::path::PathBuf],
        terminal_target: Option<String>,
    ) {
        if paths.is_empty() {
            return;
        }

        if let Some(terminal_id) = terminal_target {
            if !self.is_remote_host() {
                let raw: Vec<String> = paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                if !raw.is_empty() {
                    let escaped = crate::clipboard::shell_escape_paths(&raw);
                    self.paste_text_into_terminal(&terminal_id, &escaped);
                    self.show_toast(format!(
                        "Inserted {} into terminal",
                        plural(raw.len(), "path")
                    ));
                }
                return;
            }
            if !self.features().uploaded_image_attachments {
                self.show_toast("Remote host does not support file uploads");
                return;
            }
            let count = paths.len();
            let first_name = paths
                .first()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_owned();
            for path in paths {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_owned();
                self.enqueue_remote_upload(
                    crate::client::UploadTarget::Terminal {
                        terminal_id: terminal_id.clone(),
                    },
                    crate::client::UploadSource::Path(path.clone()),
                    name,
                );
            }
            self.show_toast(if count == 1 {
                format!("Uploading {first_name}...")
            } else {
                format!("Uploading {}...", plural(count, "file"))
            });
            return;
        }

        let in_new_workspace = self.active_view == ActiveView::NewWorkspace && !self.creating;
        let in_report = self.active_view == ActiveView::BugReports && self.bug_reports.form.open;
        let remote = self.is_remote_host();

        let mut image_paths = Vec::new();
        let mut other_paths = Vec::new();
        for path in paths {
            if crate::clipboard::is_image_path(path) {
                image_paths.push(path.clone());
            } else {
                other_paths.push(path.clone());
            }
        }

        let mut attached_imgs = 0usize;
        let mut attached_paths = 0usize;
        let mut queued_uploads = 0usize;
        let mut first_upload_name = None;

        if !image_paths.is_empty() {
            if self.client.is_some() {
                // Keep all local filesystem I/O off the UI thread.
                self.send_cmd(UiCommand::ReadDroppedLocalImages {
                    paths: image_paths,
                    in_new_workspace,
                    in_report,
                });
            } else {
                for path in &image_paths {
                    let is_png = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
                    if let Ok(raw) = std::fs::read(path)
                        && self.attach_image_bytes(raw, is_png)
                    {
                        attached_imgs += 1;
                    } else if !in_report && self.insert_composer_path(path, in_new_workspace) {
                        attached_paths += 1;
                    }
                }
            }
        }

        if in_report {
            if !other_paths.is_empty() {
                self.show_toast("Only pictures can go with a bug report");
            }
            return;
        }

        if !other_paths.is_empty() {
            if remote {
                if !self.features().uploaded_image_attachments {
                    self.show_toast("Remote host does not support file uploads");
                } else {
                    for path in &other_paths {
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file")
                            .to_owned();
                        if first_upload_name.is_none() {
                            first_upload_name = Some(name.clone());
                        }
                        self.enqueue_remote_upload(
                            crate::client::UploadTarget::Composer { in_new_workspace },
                            crate::client::UploadSource::Path(path.clone()),
                            name,
                        );
                        queued_uploads += 1;
                    }
                }
            } else {
                for path in &other_paths {
                    if self.insert_composer_path(path, in_new_workspace) {
                        attached_paths += 1;
                    }
                }
            }
        }

        if attached_imgs > 0 || attached_paths > 0 {
            if !in_new_workspace {
                self.active_view = ActiveView::Conversation;
            }
            self.focus_composer = true;
            self.cursor_to_end |= attached_paths > 0;
            let images = plural(attached_imgs, "image");
            let files = plural(attached_paths, "file");
            self.show_toast(match (attached_imgs, attached_paths) {
                (_, 0) => format!("Attached {images}"),
                (0, _) => format!("Attached {files}"),
                _ => format!("Attached {images} and {files}"),
            });
        } else if queued_uploads > 0 {
            self.show_toast(if queued_uploads == 1 {
                format!(
                    "Uploading {}...",
                    first_upload_name.as_deref().unwrap_or("file")
                )
            } else {
                format!("Uploading {}...", plural(queued_uploads, "file"))
            });
        }
    }

    /// Updates the daemon's `"clipboard.sync.update"` subscription to match user opt-in & pause.
    pub fn sync_clipboard_subscription(&mut self) {
        let active = self.config.clipboard_sync.enabled && !self.clipboard_sync.paused;
        self.send_cmd(UiCommand::SetClipboardSync(active));
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    /// Toggles temporary clipboard sync pause without changing the saved Settings opt-in.
    pub fn toggle_clipboard_sync_paused(&mut self) {
        if !self.config.clipboard_sync.enabled {
            return;
        }
        self.clipboard_sync.paused = !self.clipboard_sync.paused;
        self.sync_clipboard_subscription();
        self.show_toast(if self.clipboard_sync.paused {
            "Clipboard sync paused"
        } else {
            "Clipboard sync resumed"
        });
    }

    /// Evaluates locally copied UTF-8 text and publishes it if opt-in clipboard sync is active.
    pub fn on_local_clipboard_copy(&mut self, text: &str) {
        match self.clipboard_sync.prepare_outbound(
            text,
            &self.config.clipboard_sync,
            self.features().clipboard_sync,
        ) {
            crate::clipboard_sync::OutboundDecision::Publish(payload) => {
                self.send_cmd(UiCommand::ClipboardSyncPublish {
                    origin_id: payload.origin_id,
                    origin_label: Some(payload.origin_label),
                    content_hash: payload.content_hash,
                    text: payload.text,
                    sent_at_ms: payload.sent_at_ms,
                });
                self.changes.pane(crate::pane::Pane::Sidebar);
            }
            crate::clipboard_sync::OutboundDecision::SkipOversized { .. }
            | crate::clipboard_sync::OutboundDecision::SkipSensitive { .. } => {
                self.changes.pane(crate::pane::Pane::Sidebar);
            }
            _ => {}
        }
    }

    /// Requests a one-shot background read of the OS clipboard (no polling, off the UI thread).
    pub fn request_local_clipboard_sync_read(&self, ctx: &egui::Context) {
        if self
            .clipboard_sync
            .is_active(&self.config.clipboard_sync, self.features().clipboard_sync)
        {
            self.clipboard_sync_worker.request_read(Some(ctx.clone()));
        }
    }

    /// Drains local copy events and triggers a one-shot OS clipboard read when the window gains focus.
    pub fn poll_clipboard_sync_frame(&mut self, ctx: &egui::Context, focused: bool) {
        for text in crate::clipboard::take_local_copied_texts() {
            self.on_local_clipboard_copy(&text);
        }
        for text in self.clipboard_sync_worker.drain_reads() {
            self.on_local_clipboard_copy(&text);
        }
        if focused && !self.clipboard_sync.was_focused {
            self.request_local_clipboard_sync_read(ctx);
        }
        self.clipboard_sync.was_focused = focused;
    }

    /// Drains native Wayland drag-and-drop events (zero cost when idle).
    pub fn drain_wayland_dnd_events(&mut self, terminal_target: Option<String>) {
        let events: Vec<_> = match &self.wayland_dnd_rx {
            Some(rx) => std::iter::from_fn(|| rx.try_recv().ok()).collect(),
            None => return,
        };
        for ev in events {
            let in_new_workspace = self.active_view == ActiveView::NewWorkspace && !self.creating;
            match ev {
                crate::wayland_dnd::WaylandDndEvent::Hovering(h) => {
                    self.wayland_dnd_hovering = h;
                }
                crate::wayland_dnd::WaylandDndEvent::DroppedPaths(paths) => {
                    self.wayland_dnd_hovering = false;
                    self.handle_dropped_paths_for_target(&paths, terminal_target.clone());
                }
                crate::wayland_dnd::WaylandDndEvent::DroppedImage { bytes, mime } => {
                    self.wayland_dnd_hovering = false;
                    self.handle_dropped_image_bytes_for_target(
                        bytes,
                        mime == "image/png",
                        terminal_target.clone(),
                    );
                }
                crate::wayland_dnd::WaylandDndEvent::DroppedText(text) => {
                    self.wayland_dnd_hovering = false;
                    if let Some(terminal_id) = terminal_target.clone() {
                        self.paste_text_into_terminal(&terminal_id, text.trim());
                        self.show_toast("Inserted dropped text into terminal");
                        continue;
                    }
                    let target = if in_new_workspace {
                        &mut self.new_workspace.prompt
                    } else {
                        &mut self.composer_text
                    };
                    if !target.is_empty() && !target.ends_with(' ') {
                        target.push(' ');
                    }
                    target.push_str(text.trim());
                    if !in_new_workspace {
                        self.active_view = ActiveView::Conversation;
                    }
                    self.focus_composer = true;
                    self.cursor_to_end = true;
                    self.show_toast("Inserted dropped text");
                }
            }
        }
    }

    /// Asks the plugin to store `change`. The list and the typed text stay until it did.
    pub fn save_alias(&mut self, change: crate::plugins::AliasChange) {
        if self.aliases.saving.is_some() {
            return;
        }
        let is_connected = matches!(self.connection, ConnectionState::Connected(_));
        if !is_connected || self.aliases.revision.is_empty() {
            let reason = if is_connected { "the aliases are not loaded yet" } else { "the daemon is not connected" };
            self.aliases.error = Some(format!("Not saved: {reason}."));
            return;
        }
        let mut aliases = self.aliases.aliases.clone();
        match &change.text {
            Some(text) => _ = aliases.insert(change.name.clone(), text.clone()),
            None => _ = aliases.remove(&change.name),
        }
        self.aliases.error = None;
        self.aliases.saving = Some(change);
        self.send_cmd(UiCommand::PluginRpc {
            plugin_id: "paseo-alias".into(),
            method: "settings.aliases.write".into(),
            input: json!({ "revision": self.aliases.revision, "values": { "aliases": aliases } }),
        });
    }

    pub fn read_aliases(&mut self) {
        self.aliases.load_error = None;
        self.send_cmd(UiCommand::PluginRpc {
            plugin_id: "paseo-alias".into(),
            method: "settings.aliases.read".into(),
            input: json!({}),
        });
    }

    fn alias_not_saved(&mut self, reason: &str) {
        if let Some(change) = self.aliases.saving.take() {
            let verb = if change.text.is_some() { "saved" } else { "removed" };
            let error = format!("/{} was not {verb}: {reason}", change.name);
            if let Some((agent_id, command)) = self.aliases.unsent.take() {
                if let Some(agent_id) = agent_id {
                    self.restore_draft(
                        &agent_id,
                        ComposerDraft {
                            text: command,
                            images: Vec::new(),
                        },
                    );
                } else if self.composer_text.is_empty() {
                    self.composer_text = command;
                }
            }
            if self.active_view != ActiveView::Aliases {
                self.show_toast(error.clone());
            }
            self.aliases.error = Some(error);
        }
    }

    pub fn trigger_cleanup_scan(&mut self) {
        self.cleanup.provider_checked.clear();
        self.cleanup.provider_failed = 0;
        self.cleanup.provider_pending = self
            .agents
            .values()
            .map(|entry| &entry.snapshot)
            .filter(|agent| agent.provider != "claude" && agent.archived_at.is_none())
            .map(|agent| agent.id.clone())
            .collect();
        for parent_agent_id in &self.cleanup.provider_pending {
            self.send_cmd(UiCommand::ListProviderSubagents {
                parent_agent_id: parent_agent_id.clone(),
            });
        }

        self.cleanup.last_message = None;
        self.cleanup.error = None;
        self.cleanup.missing_paths.clear();
        let stale = self.find_stale();
        let folders = stale.workspaces.iter().chain(&stale.kept).chain(&stale.projects).map(|item| item.folder.clone());
        let folders: std::collections::BTreeSet<String> = folders.filter(|folder| !folder.is_empty()).collect();
        if !folders.is_empty() {
            self.send_cmd(UiCommand::PluginRpc {
                plugin_id: "paseo-cleanup".into(),
                method: "cleanup.missing_paths".into(),
                input: json!({ "paths": folders }),
            });
        }
        self.trigger_claude_cleanup_scan();
    }

    /// The call by which the answer to a reload for the Cleanup page is known.
    const CLEANUP_RELOAD: u64 = u64::MAX;

    pub fn find_stale(&self) -> crate::stale::Stale {
        let mut in_use: HashSet<&str> = self.pinned_ids.iter().map(String::as_str).collect();
        in_use.extend(self.selected_agent_id.as_deref());
        in_use.extend(self.selected_workspace_id.as_deref());
        let opened = |id: &'_ String| self.visits.last(id);
        crate::stale::find(&crate::stale::Facts {
            agents: self.agents.values().map(|entry| &entry.snapshot).collect(),
            workspaces: self.workspaces.values().collect(),
            empty_projects: self.empty_projects.iter().collect(),
            in_use,
            opened: self.workspaces.keys().filter_map(|id| Some((id.as_str(), opened(id)?))).collect(),
            missing: &self.cleanup.missing_paths,
            now: self.frame_now_secs,
        })
    }

    /// Archives agents that are still stale. A list can be older than what its agents do now.
    pub fn archive_stale_agents(&mut self, ids: &[String]) {
        let stale = self.find_stale().agents;
        let targets = stale.into_iter().filter(|item| ids.contains(&item.id));
        let targets: Vec<_> = targets.map(|item| ArchiveTarget::Agent(item.id)).collect();
        if targets.is_empty() {
            self.show_toast("Not archived: something happened there in the meantime");
            return;
        }
        self.request_archives(targets, "agent");
    }

    /// Archives workspaces that are still stale. The daemon refuses one that would lose work.
    pub fn archive_stale_workspaces(&mut self, ids: &[String]) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.show_toast("Not archived: the daemon is not connected");
            return;
        }
        let stale = self.find_stale().workspaces;
        for item in stale.into_iter().filter(|item| ids.contains(&item.id)) {
            self.archive_workspace(item.id, false);
        }
    }

    /// Removes projects that are still without workspaces. This app does not list background
    /// workspaces, so the daemon has to refuse a removal that would lose their work.
    pub fn remove_stale_projects(&mut self, ids: &[String]) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.show_toast("Not removed: the daemon is not connected");
            return;
        }
        for item in self.find_stale().projects.into_iter().filter(|item| ids.contains(&item.id)) {
            self.ask(Ask::RemoveProject { project_id: item.id, force: false });
        }
    }

    /// Puts back the subagents that `stuck.purge` did not end.
    fn restore_purged(&mut self, reason: &str) {
        if let Some(agent) = self.cleanup.purging.take() {
            self.cleanup.last_message = None;
            self.cleanup.error = Some(format!("Could not end the subagents: {reason}"));
            if !self.cleanup.stuck_agents.iter().any(|listed| listed.agent_id == agent.agent_id) {
                self.cleanup.stuck_agents.push(agent);
            }
        }
    }

    fn trigger_claude_cleanup_scan(&mut self) {
        let scan_agents: Vec<ScanAgent> = self
            .agents
            .values()
            .filter_map(|e| {
                let snapshot = &e.snapshot;
                if snapshot.provider != "claude" || snapshot.archived_at.is_some() {
                    return None;
                }
                let session_id = snapshot
                    .runtime_info
                    .as_ref()
                    .and_then(|info| info.session_id.as_deref())
                    .filter(|id| !id.is_empty())
                    .or_else(|| snapshot.persistence.as_ref()?.get("sessionId")?.as_str())
                    .filter(|id| !id.is_empty())?
                    .to_owned();
                Some(ScanAgent {
                    agent_id: snapshot.id.clone(),
                    session_id,
                    title: snapshot.title.clone(),
                    cwd: Some(snapshot.cwd.clone()),
                    running: snapshot.is_running(),
                })
            })
            .collect();
        self.cleanup.stuck_agents.clear();
        self.cleanup.unresolved = 0;
        self.cleanup.claude_scan_failed = false;
        self.cleanup.scanning = !scan_agents.is_empty();
        self.cleanup.scan_deadline = Some(Instant::now() + Duration::from_secs(30));
        if self.cleanup.scanning {
            self.send_cmd(UiCommand::PluginRpc {
                plugin_id: "paseo-cleanup".into(),
                method: "stuck.list".into(),
                input: json!({ "agents": scan_agents }),
            });
        }
    }

    /// The daemon's id of a stuck subagent. A Claude transcript goes by another id there, so its task
    /// has to tell it apart. `None` when several running ones have the same task.
    pub fn stuck_subagent_id(&self, agent_id: &str, stuck: &crate::plugins::StuckSubagent) -> Option<String> {
        let listed = self.provider_subagents_of(agent_id);
        if listed.iter().any(|child| child.id == stuck.task_id) {
            return Some(stuck.task_id.clone());
        }
        let mut same = listed.iter().filter(|child| {
            let task = child.description.as_deref().or(child.title.as_deref());
            child.status == "running" && task.map(str::trim) == Some(stuck.title.trim())
        });
        let found = same.next()?;
        same.next().is_none().then(|| found.id.clone())
    }

    pub fn cleanup_provider_candidates(&self) -> Vec<StuckAgent> {
        const STALE_SECONDS: i64 = 60 * 60;
        let now = jiff::Timestamp::now().as_second();
        let mut candidates = Vec::new();
        for id in &self.cleanup.provider_checked {
            let Some(entry) = self.agents.get(id) else { continue };
            let agent = &entry.snapshot;
            if agent.archived_at.is_some() || agent.provider == "claude" {
                continue;
            }
            let subagents: Vec<_> = self
                .provider_subagents_of(id)
                .iter()
                .filter(|child| child.status == "running" && !child.is_archived())
                .filter_map(|child| {
                    let updated = child.updated_at.parse::<jiff::Timestamp>().ok()?;
                    let idle = now - updated.as_second();
                    (idle >= STALE_SECONDS).then(|| crate::plugins::StuckSubagent {
                        task_id: child.id.clone(),
                        title: child.display_title().to_owned(),
                        description: child.description.clone(),
                        idle_ms: idle as f64 * 1_000.0,
                    })
                })
                .collect();
            if !subagents.is_empty() {
                candidates.push(StuckAgent {
                    agent_id: id.clone(),
                    title: Some(format!("{} · {}", agent.display_title(), agent.provider)),
                    cwd: Some(agent.cwd.clone()),
                    subagents,
                    ..StuckAgent::default()
                });
            }
        }
        candidates.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.agent_id.cmp(&b.agent_id)));
        candidates
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, kind: ThemeKind) {
        self.command_center.preview_theme = None;
        self.theme = kind;
        self.config.theme = kind;
        self.config.active_plugin_theme = None;
        self.config.save();
        self.sync_theme(ctx);
    }

    /// Applies `kind` visually without touching `self.theme` or `self.config`.
    pub fn preview_theme(&mut self, ctx: &egui::Context, kind: ThemeKind) {
        let next = Some(PreviewTheme::Builtin(kind));
        if self.command_center.preview_theme != next {
            self.command_center.preview_theme = next;
            self.sync_theme(ctx);
        }
    }

    /// Applies a plugin theme visually without touching `self.theme` or `self.config`.
    pub fn preview_plugin_theme(&mut self, ctx: &egui::Context, id: String) {
        let next = Some(PreviewTheme::Plugin(id));
        if self.command_center.preview_theme != next {
            self.command_center.preview_theme = next;
            self.sync_theme(ctx);
        }
    }

    /// Restores the saved theme after a preview.
    pub fn restore_theme_preview(&mut self, ctx: &egui::Context) {
        if self.command_center.preview_theme.take().is_some() {
            self.sync_theme(ctx);
        }
    }

    /// Closes the command palette, reverts any live theme preview, and returns focus to the composer.
    pub fn close_command_center(&mut self, ctx: &egui::Context) {
        self.command_center.open = false;
        self.command_center.confirming = false;
        self.restore_theme_preview(ctx);
        self.focus_composer = true;
    }

    /// Whether the app shows the built-in theme `kind`, and not one of a plugin.
    pub fn shows_theme(&self, kind: ThemeKind) -> bool {
        self.config.active_plugin_theme.is_none() && self.theme == kind
    }

    /// Whether the app's saved theme is the plugin theme `id`.
    pub fn shows_plugin_theme(&self, id: &str) -> bool {
        self.config.active_plugin_theme.as_deref() == Some(id)
    }

    /// Keeps the colours in step with the picked theme, the system appearance and the loaded
    /// plugins. A plugin's theme gives way to the built-in one while the plugin is not loaded.
    pub fn sync_theme(&mut self, ctx: &egui::Context) {
        let effective_theme = match &self.command_center.preview_theme {
            Some(PreviewTheme::Builtin(kind)) => *kind,
            _ => self.theme,
        };
        let plugin_id = match &self.command_center.preview_theme {
            Some(PreviewTheme::Builtin(_)) => None,
            Some(PreviewTheme::Plugin(id)) => Some(id.as_str()),
            None => self.config.active_plugin_theme.as_deref(),
        };
        let plugin_theme = plugin_id.and_then(|id| {
            self.aot_plugins
                .loaded_outputs()
                .filter(|(pid, _)| self.lists_compiled(pid))
                .flat_map(|(_, output)| &output.themes)
                .find(|theme| theme.id == id)
        });
        let system_dark = ctx.system_theme() != Some(egui::Theme::Light);
        let source = (plugin_theme.map(|theme| theme.id.clone()), effective_theme, system_dark);
        if self.applied_theme.as_ref() == Some(&source) {
            return;
        }
        let (name, palette) = match plugin_theme {
            Some(theme) => (theme.name.as_str(), Palette::from_plugin_theme(theme)),
            None => (
                effective_theme.name(),
                Palette::for_theme_resolved(effective_theme, system_dark),
            ),
        };
        if crate::motion::is_on() && self.applied_theme.is_some() {
            self.next_look = Some((name.to_owned(), palette));
            ctx.request_repaint();
        } else {
            crate::theme::apply_palette(ctx, name, palette, &self.text_rendering);
            self.palette = palette;
            self.changes.everything();
        }
        self.applied_theme = Some(source);
    }

    /// Puts a theme that waits for the end of a frame into effect. Returns whether there was one.
    pub fn apply_next_look(&mut self, ctx: &egui::Context) -> bool {
        let Some((name, palette)) = self.next_look.take() else {
            return false;
        };
        crate::theme::apply_palette(ctx, &name, palette, &self.text_rendering);
        self.palette = palette;
        true
    }

    pub fn set_plugin_theme(&mut self, ctx: &egui::Context, id: String) {
        self.command_center.preview_theme = None;
        self.config.active_plugin_theme = Some(id);
        self.config.save();
        self.sync_theme(ctx);
    }

    pub fn send_cmd(&self, cmd: UiCommand) {
        if let Some(ref c) = self.client {
            c.send(cmd);
        }
    }

    /// Refreshes all daemon state, or reconnects if disconnected.
    pub fn refresh(&mut self) {
        if matches!(self.connection, ConnectionState::Connected(_)) {
            self.send_cmd(UiCommand::RefreshAll);
            self.show_toast("Refreshing");
        } else {
            let (url, password) = (self.daemon_url.clone(), self.daemon_password.clone());
            self.connection = ConnectionState::Connecting(url.clone());
            self.send_cmd(UiCommand::Reconnect { url, password });
        }
    }

    /// Drops what the current daemon reported, remembers `url` and connects to it. The tabs, groups
    /// and splits of each daemon are kept for when it is shown again.
    pub fn connect_to(&mut self, url: String, password: Option<String>) {
        self.pending_relay_fallback = None;
        self.connect_to_inner(url, password);
    }

    /// Connects to a saved host, falling back to its configured relay URL if direct LAN is unreachable.
    pub fn connect_to_saved_host(&mut self, host: &crate::config::SavedHost) {
        self.pending_relay_fallback = host
            .relay_url
            .clone()
            .filter(|relay| !relay.is_empty() && relay != &host.ws_url)
            .map(|relay| (relay, host.password.clone()));
        self.connect_to_inner(host.ws_url.clone(), host.password.clone());
    }

    fn connect_to_inner(&mut self, url: String, password: Option<String>) {
        self.keep_layout();
        let shown = self.selected_agent_id.clone();
        self.swap_draft(shown.as_deref(), None);
        self.clear_host_state();
        self.lan.peers.clear();
        self.lan.incoming.clear();
        self.lan.starting_discovery_id = None;
        self.lan.active_outbound = None;
        self.lan.submitting_pin = false;
        self.lan.self_fingerprint = None;
        self.daemon_url.clone_from(&url);
        self.restore_layout();
        let shown = self.selected_agent_id.clone();
        self.swap_draft(None, shown.as_deref());
        self.moving_to = self.client.is_some().then(|| url.clone());
        self.daemon_password.clone_from(&password);
        self.settings_url_draft.clone_from(&url);
        if Connection::parse(&url).is_ok_and(|target| target.rememberable()) {
            self.config.daemon_url.clone_from(&url);
            self.config.save();
        }
        self.connection = ConnectionState::Connecting(url.clone());
        self.send_cmd(UiCommand::Reconnect { url, password });
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.toast_undo = None;
    }

    /// The clock of spinners and shimmers in seconds, which stands still within a frame. All that look
    /// the same can then share one picture.
    pub fn anim_time(&self) -> f64 {
        self.anim_clock.map_or_else(|| self.start_instant.elapsed().as_secs_f64(), |(now, _)| now)
    }

    /// Sets [`Self::anim_time`] for a frame at `frame_time` seconds. It stays equally far ahead of the
    /// time of the frames, by which kept parts go on with it.
    pub fn tick_animations(&mut self, frame_time: f64) {
        const OFF: f64 = 0.25;
        let since_start = self.start_instant.elapsed().as_secs_f64();
        let ahead = self
            .anim_clock
            .map(|(_, ahead)| ahead)
            .filter(|ahead| (frame_time + ahead - since_start).abs() < OFF)
            .unwrap_or(since_start - frame_time);
        self.anim_clock = Some((frame_time + ahead, ahead));
    }

    /// Counts what agents have used since the last look, and stops when the page is switched off.
    /// `is_visible` is whether the window is.
    pub fn poll_statistics(&mut self, ctx: &egui::Context, is_visible: bool) {
        if !self.config.builtin_plugin_uis.use_statistics() {
            return self.statistics.stop();
        }
        let shown = is_visible && self.active_view == ActiveView::Statistics;
        let mut statistics = std::mem::take(&mut self.statistics);
        statistics.update(self, ctx, shown);
        self.statistics = statistics;
    }

    /// Opens a screen and requests its data.
    pub fn open_view(&mut self, view: ActiveView) {
        self.active_view = view;
        self.enforce_active_view_enabled();
        self.changes.pane(crate::pane::Pane::Sidebar);
        let (plugin_id, method, input) = match self.active_view {
            ActiveView::Spydr => {
                self.spydr.view.pending_workspace.clone_from(&self.selected_workspace_id);
                return;
            }
            ActiveView::Arena => {
                self.arena.open_in_workspace(self.selected_workspace_id.as_deref());
                return;
            }
            ActiveView::Schedules => return self.refresh_schedules(),
            ActiveView::ImportSessions => return self.session_import.refresh(),
            ActiveView::Subscriptions => (
                "paseo-subscriptions",
                "subscriptions.state",
                serde_json::json!({ "refreshUsage": false }),
            ),
            ActiveView::Aliases => (
                "paseo-alias",
                "settings.aliases.read",
                serde_json::json!({}),
            ),
            ActiveView::Cleanup => return self.trigger_cleanup_scan(),
            ActiveView::Yolo => return self.ask_yolo_plugin("yolo.status"),
            _ => return,
        };
        self.send_cmd(UiCommand::PluginRpc {
            plugin_id: plugin_id.into(),
            method: method.into(),
            input,
        });
    }

    /// Fetches archived agent metadata once per connection without triggering graph history reads.
    pub fn ensure_archived_agents_listed(&mut self, ctx: &egui::Context) {
        let ConnectionState::Connected(info) = &self.connection else {
            return;
        };
        let before = self.graph.revision();
        if !self.graph.recall(&info.server_id, ctx) {
            return;
        }
        self.graph.sync_archived(&self.agents);
        if self.graph.revision() != before {
            self.changes.pane(crate::pane::Pane::Sidebar);
        }
        if self.graph.wants_archive() {
            self.send_cmd(UiCommand::ListArchivedAgents { since: self.graph.archive_since() });
        }
    }

    /// Asks for what the agent graph does not know yet. Only while it is on screen.
    pub fn read_for_graph(&mut self, ctx: &egui::Context) {
        let ConnectionState::Connected(info) = &self.connection else {
            return;
        };
        if !self.graph.recall(&info.server_id, ctx) {
            return;
        }
        if self.graph.wants_archive() {
            self.send_cmd(UiCommand::ListArchivedAgents { since: self.graph.archive_since() });
        }
        for (agent_id, after) in self.graph.next_reads(&self.agents, Instant::now()) {
            self.send_cmd(UiCommand::ReadHistory { agent_id, after });
        }
    }

    pub fn refresh_schedules(&mut self) {
        self.schedules.loading = true;
        // Timestamp before request so failures aren't retried immediately.
        self.schedules.last_fetched = Some(Instant::now());
        self.send_cmd(UiCommand::ListSchedules);
    }

    pub fn fetch_schedule_logs(&mut self, schedule_id: String) {
        let entry = self.schedules.logs.entry(schedule_id.clone()).or_default();
        entry.loading = true;
        entry.error = None;
        self.send_cmd(UiCommand::FetchScheduleLogs { schedule_id });
    }

    pub fn pause_schedule(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::PauseSchedule { schedule_id });
    }

    pub fn resume_schedule(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::ResumeSchedule { schedule_id });
    }

    pub fn run_schedule_once(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::RunScheduleOnce { schedule_id });
    }

    pub fn delete_schedule(&mut self, schedule_id: String) {
        self.schedules.pending_actions.insert(schedule_id.clone());
        self.changes.pane(crate::pane::Pane::Composer);
        self.send_cmd(UiCommand::DeleteSchedule { schedule_id });
    }

    fn has_runnable_heartbeat(&self, agent_id: &str) -> bool {
        self.schedules.items.iter().any(|s| {
            matches!(&s.target, ScheduleTarget::Agent { agent_id: id } if id == agent_id)
                && self.schedule_derived_state(s).is_runnable()
        })
    }

    fn maybe_refresh_schedules_for_agent(
        &mut self,
        agent_id: &str,
        waiting_changed: bool,
        running_changed: bool,
    ) {
        if !matches!(self.connection, ConnectionState::Connected(_))
            || self.client.is_none()
            || self.schedules.loading
        {
            return;
        }
        let should_refresh =
            waiting_changed || (running_changed && self.has_runnable_heartbeat(agent_id));
        if should_refresh
            && self
                .schedules
                .last_fetched
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.refresh_schedules();
        }
    }

    /// Derives the displayed state of a schedule, matching Paseo's own precedence:
    /// expiry and missing agent target take precedence over stored status.
    pub fn schedule_derived_state(&self, schedule: &ScheduleSummary) -> ScheduleDerivedState {
        if let Some(expires_at) = schedule.expires_at.as_deref()
            && let Ok(ts) = expires_at.parse::<jiff::Timestamp>()
            && ts.as_second() <= self.frame_now_secs
        {
            return ScheduleDerivedState::Expired;
        }
        if let ScheduleTarget::Agent { agent_id } = &schedule.target
            && self.on_agents == OnAgents::Nothing
            && !self.agents.contains_key(agent_id)
        {
            return ScheduleDerivedState::TargetGone;
        }
        match schedule.status.as_str() {
            "completed" => ScheduleDerivedState::Finished,
            "paused" => ScheduleDerivedState::Paused,
            _ => ScheduleDerivedState::Active,
        }
    }

    /// Schedules and heartbeats that have not ended.
    pub fn active_schedule_count(&self) -> usize {
        self.schedules
            .items
            .iter()
            .filter(|s| self.schedule_derived_state(s).is_runnable())
            .count()
    }

    /// Whether the connected daemon starts its processes where this app can read them.
    pub fn sees_processes(&self) -> bool {
        let host = match &self.connection {
            ConnectionState::Connected(info) => Some(info.hostname.as_str()),
            _ => self.last_connected_hostname.as_deref(),
        };
        host.is_some_and(|h| self.processes.runs_here(h))
    }

    /// The CPU limit of the connected daemon, if it runs on this computer.
    pub fn cpu_limit(&self) -> Option<&CpuLimit> {
        let limits = &self.processes.snapshot.cpu_limits;
        let direct = Connection::parse(&self.daemon_url).ok().filter(|target| target.relay.is_none());
        match direct.and_then(|target| target.url.port_or_known_default()) {
            Some(port) => limits.iter().find(|limit| limit.ports.contains(&port)),
            // A relay or a socket does not tell which daemon it is, so there must be only one.
            None => limits.first().filter(|first| {
                limits.iter().all(|limit| (&limit.group, limit.cores) == (&first.group, first.cores))
            }),
        }
    }

    /// Whether Resources telemetry is served via on-demand RPC from a connected remote host.
    pub fn is_remote_resources(&self) -> bool {
        !self.sees_processes()
            && matches!(self.connection, ConnectionState::Connected(_))
            && self.remote_resources.unsupported.is_none()
    }

    /// Whether Resources telemetry is available locally or from the daemon.
    pub fn has_resources_view(&self) -> bool {
        self.sees_processes() || self.is_remote_resources()
    }

    /// The listed agent that a process is shown under. Terminals and scripts belong to a workspace,
    /// and go to its first agent.
    pub fn agent_of(&self, owner: &Owner) -> Option<&str> {
        let id = match owner {
            Owner::Agent { id, .. } => self.agents.get_key_value(id).map(|(id, _)| id),
            Owner::Terminal { workspace } | Owner::Script { workspace, .. } => {
                let workspace = workspace.as_ref()?;
                self.listed_agent_ids.iter().find(|id| {
                    self.agents
                        .get(*id)
                        .is_some_and(|a| a.snapshot.workspace_id.as_ref() == Some(workspace))
                })
            }
            Owner::Paseo => None,
        };
        id.map(String::as_str)
    }

    pub fn refresh_resources(&mut self, ctx: &egui::Context) {
        if self.sees_processes() {
            self.processes.request_refresh();
            if matches!(
                self.process_page.view(),
                ProcessView::Filesystem | ProcessView::Suggestions
            ) {
                let worktrees = crate::fs_stats::WorktreeContext::from_state(self);
                self.fs_stats.request_refresh(worktrees);
            }
        } else if self.is_remote_resources() {
            self.remote_resources.last_requested = None;
            ctx.request_repaint();
        }
    }

    /// Whether the explorer shows what the selected workspace takes on the disk.
    pub fn shows_disk_tab(&self) -> bool {
        self.show_right_explorer && !self.focus_mode && self.explorer.active_tab == ExplorerTab::Disk
    }

    /// True if the right explorer is open on the Processes tab.
    pub fn explorer_shows_processes(&self) -> bool {
        self.show_right_explorer
            && !self.focus_mode
            && self.explorer.active_tab == ExplorerTab::Processes
    }

    /// Effective workspace ID for the active selection (workspace or its selected agent).
    pub fn explorer_workspace_id(&self) -> Option<&str> {
        self.selected_workspace_id.as_deref().or_else(|| {
            self.selected_agent_id
                .as_deref()
                .and_then(|id| self.agents.get(id))
                .and_then(|a| a.snapshot.workspace_id.as_deref())
        })
    }

    pub(crate) fn sortie_available(&self) -> bool {
        self.explorer_workspace_id().is_some()
            && self.plugins.iter().any(|plugin| plugin.id == "sortie")
    }

    pub(crate) fn sortie_running(&self) -> Option<usize> {
        let (workspace, running) = self.sortie_running.as_ref()?;
        (self.explorer_workspace_id() == Some(workspace.as_str())
            && matches!(self.connection, ConnectionState::Connected(_))
            && self.has_plugin("sortie")
            && self.lists_compiled("sortie"))
            .then_some(*running)
    }

    pub(crate) fn sortie_explorer_open(&self) -> bool {
        self.show_right_explorer
            && !self.focus_mode
            && self.explorer.active_tab == ExplorerTab::Sortie
    }

    pub(crate) fn show_sortie_composer_pill(&self) -> bool {
        self.sortie_available()
            && (self.sortie_running().is_some_and(|n| n > 0) || self.sortie_explorer_open())
    }

    #[cfg(test)]
    pub(crate) fn set_sortie_running(&mut self, value: Option<(String, usize)>) {
        self.sortie_running = value;
    }

    pub(crate) fn open_sortie_explorer(&mut self) {
        if !self.sortie_available() {
            return;
        }
        self.focus_mode = false;
        self.show_right_explorer = true;
        self.sync_explorer_for_selected();
        self.explorer.active_tab = ExplorerTab::Sortie;
        self.changes.pane(crate::pane::Pane::Explorer);
        self.changes.pane(crate::pane::Pane::Composer);
    }

    pub(crate) fn sortie_explorer_workspace(&self) -> Option<&str> {
        (self.active_view == ActiveView::Conversation
            && self.show_right_explorer
            && !self.focus_mode
            && self.explorer.active_tab == ExplorerTab::Sortie
            && matches!(self.connection, ConnectionState::Connected(_))
            && self.lists_compiled("sortie")
            && self.has_plugin("sortie"))
            .then(|| self.explorer_workspace_id())
            .flatten()
    }

    fn sortie_explorer_width(&self) -> f32 {
        (self.right_explorer_width / 16.0).floor() * 16.0
    }

    fn sortie_explorer_input(&self) -> Option<serde_json::Value> {
        self.sortie_explorer_workspace().map(|id| {
            json!({ "workspaceId": id, "width": self.sortie_explorer_width() })
        })
    }

    /// Processes spawned by agents in the active workspace, excluding each agent's own process.
    pub fn workspace_spawned_processes(&self) -> Vec<&crate::processes::ProcessInfo> {
        let ws_id = self.explorer_workspace_id();
        let ws_cwd = self.selected_directory();
        if ws_id.is_none() && ws_cwd.is_none() && self.selected_agent_id.is_none() {
            return Vec::new();
        }
        let procs = &self.processes.snapshot.processes;
        let paseo_pids: std::collections::HashSet<u32> = procs
            .iter()
            .filter(|p| matches!(p.owner, Owner::Paseo))
            .map(|p| p.pid)
            .collect();
        fn norm_dir(s: &str) -> &str {
            let t = s.trim_end_matches(['/', '\\']);
            if t.is_empty() && !s.is_empty() { "/" } else { t }
        }
        let same_dir = |a: &str, b: &str| norm_dir(a) == norm_dir(b);
        let selected_root = self
            .selected_agent_id
            .as_deref()
            .map(|id| self.listed_agent(id));

        procs
            .iter()
            .filter(|p| {
                let Owner::Agent { id, cwd, workspace } = &p.owner else {
                    return false;
                };
                // Exclude the agent process itself (direct child of the Paseo daemon/launcher).
                if paseo_pids.contains(&p.parent) {
                    return false;
                }
                let entry = self.agents.get(id);
                let agent_ws = entry
                    .and_then(|a| a.snapshot.workspace_id.as_deref())
                    .or_else(|| {
                        let listed = self.listed_agent(id);
                        (listed != id.as_str())
                            .then(|| self.agents.get(listed))
                            .flatten()
                            .and_then(|a| a.snapshot.workspace_id.as_deref())
                    })
                    .or(workspace.as_deref());
                let agent_cwd = entry
                    .map(|a| a.snapshot.cwd.as_str())
                    .or(cwd.as_deref());

                if let Some(target_ws) = ws_id {
                    if let Some(proc_ws) = agent_ws {
                        proc_ws == target_ws
                    } else if let (Some(proc_cwd), Some(target_cwd)) = (agent_cwd, ws_cwd) {
                        same_dir(proc_cwd, target_cwd)
                    } else {
                        false
                    }
                } else {
                    if let Some(sel) = selected_root
                        && (id == sel || self.listed_agent(id) == sel)
                    {
                        return true;
                    }
                    agent_ws.is_none()
                        && agent_cwd.zip(ws_cwd).is_some_and(|(a, b)| same_dir(a, b))
                }
            })
            .collect()
    }

    /// Reads and measures the worktrees of the selected workspace while the explorer lists them.
    pub fn poll_worktrees(&mut self, ctx: &egui::Context) {
        if !self.shows_disk_tab() || !self.sees_processes() {
            self.worktrees.stop();
            return;
        }
        let mut worktrees = std::mem::take(&mut self.worktrees);
        if worktrees.update(self, ctx) {
            self.changes.pane(crate::pane::Pane::Explorer);
        }
        self.worktrees = worktrees;
    }

    /// Runs the process sampler while a view uses its data and takes its latest sample.
    pub fn poll_processes(&mut self, ctx: &egui::Context) -> bool {
        let explorer_procs = self.explorer_shows_processes();
        let shown = matches!(self.active_view, ActiveView::Processes | ActiveView::Cleanup)
            || self.config.show_cpu_use
            || self.vibe.tracks_resources()
            || explorer_procs
            || self.processes.controls_io();
        let active = shown && self.sees_processes();
        self.processes.set_active(active, active && self.active_view == ActiveView::Processes, ctx);

        // Remote host Resources: poll on-demand while Resources screen or explorer Processes tab is open.
        if !self.sees_processes() {
            #[cfg(target_os = "linux")]
            if self.processes.controls_io()
                && let Err(error) = self.processes.io_throttler.sample(None, &self.fs_stats.snapshot, ctx)
            {
                self.show_toast(error.to_string());
            }
            let mut fs_stats = std::mem::take(&mut self.fs_stats);
            fs_stats.set_mode(SampleMode::Idle, self, ctx);
            self.fs_stats = fs_stats;
            self.folder_sizes.stop();
            self.agent_data.stop();
            self.scratch.stop();
            if (self.active_view == ActiveView::Processes || explorer_procs)
                && self.is_remote_resources()
            {
                const REMOTE_POLL_INTERVAL: Duration = Duration::from_secs(2);
                let now = Instant::now();
                if !self.remote_resources.in_flight {
                    let due = self
                        .remote_resources
                        .last_requested
                        .is_none_or(|t| now.saturating_duration_since(t) >= REMOTE_POLL_INTERVAL);
                    if due {
                        let include_fs = self.active_view == ActiveView::Processes
                            && matches!(
                                self.process_page.view(),
                                ProcessView::Filesystem | ProcessView::Suggestions
                            );
                        self.remote_resources.in_flight = true;
                        self.remote_resources.last_requested = Some(now);
                        self.send_cmd(UiCommand::FetchHostResources { include_fs });
                    } else if let Some(last) = self.remote_resources.last_requested {
                        let wait = REMOTE_POLL_INTERVAL.saturating_sub(now.saturating_duration_since(last));
                        ctx.request_repaint_after(wait);
                    }
                }
            }
            return false;
        }
        let view = (active && self.active_view == ActiveView::Processes)
            .then(|| self.process_page.view());
        let fs_mode = match view {
            Some(ProcessView::Suggestions) => SampleMode::Slow,
            Some(ProcessView::Filesystem) => SampleMode::Live,
            Some(_) => SampleMode::Summary,
            None if self.processes.controls_io() => SampleMode::Summary,
            None => SampleMode::Idle,
        };
        let mut fs_stats = std::mem::take(&mut self.fs_stats);
        fs_stats.set_mode(fs_mode, self, ctx);
        let fs_changed = fs_stats.poll();
        let prune_done = fs_stats.poll_prune();
        let gc_done = fs_stats.poll_gc();
        self.fs_stats = fs_stats;
        #[cfg(target_os = "linux")]
        if fs_changed && self.processes.controls_io() {
            let group = self.cpu_limit().and_then(|limit| limit.group.clone());
            if let Err(error) = self.processes.io_throttler.sample(group.as_ref(), &self.fs_stats.snapshot, ctx) {
                self.show_toast(error.to_string());
            }
        }
        if let Some(res) = prune_done {
            let msg = if !res.errors.is_empty() {
                format!("Pruned {}, {}", plural(res.pruned, "ghost worktree"), plural(res.errors.len(), "error"))
            } else if res.pruned > 0 {
                format!("Pruned {}", plural(res.pruned, "ghost worktree"))
            } else {
                "No ghost worktrees pruned".to_owned()
            };
            self.show_toast(msg);
            let wt_ctx = crate::fs_stats::WorktreeContext::from_state(self);
            self.fs_stats.request_refresh(wt_ctx);
        }
        if let Some(res) = gc_done {
            let msg = match res.error {
                Some(err) => format!("git gc failed in {}: {err}", res.repo_name),
                None => format!("Ran git gc --auto in {}", res.repo_name),
            };
            self.show_toast(msg);
            let wt_ctx = crate::fs_stats::WorktreeContext::from_state(self);
            self.fs_stats.request_refresh(wt_ctx);
        }
        if view.is_some() {
            self.folder_sizes.update(&self.agents, ctx);
        } else {
            self.folder_sizes.stop();
        }
        // Both look through the folders of the workspaces, which have to be known by then.
        let view = view.filter(|_| self.on_agents == OnAgents::Nothing);
        if cfg!(any(target_os = "linux", target_os = "macos", windows))
            && matches!(view, Some(ProcessView::Units | ProcessView::Suggestions))
        {
            let mut units = std::mem::take(&mut self.units);
            units.update(self, ctx);
            self.units = units;
        }
        if matches!(view, Some(ProcessView::AgentData | ProcessView::Suggestions)) {
            let mut agent_data = std::mem::take(&mut self.agent_data);
            agent_data.update(self, ctx);
            self.agent_data = agent_data;
        } else {
            self.agent_data.stop();
        }
        // Its first look reads the whole history, so it does not wait for the tab.
        if cfg!(any(target_os = "linux", target_os = "macos", windows))
            && self.on_agents == OnAgents::Nothing
            && self.sees_processes()
        {
            let mut scratch = std::mem::take(&mut self.scratch);
            scratch.update(
                self,
                ctx,
                matches!(view, Some(ProcessView::Scratch | ProcessView::Suggestions)),
                self.selected_workspace_id.as_deref().filter(|_| self.shows_disk_tab()),
            );
            self.scratch = scratch;
        } else {
            self.scratch.stop();
        }
        if self.processes.poll() {
            self.refresh_busy_agents();
            true
        } else if fs_changed {
            true
        } else if !active || !self.config.show_cpu_use {
            // The total is at least that of the busiest agent or workspace.
            let had = self.busy_total > 0.0;
            self.busy_agents.clear();
            self.busy_workspaces.clear();
            self.busy_total = 0.0;
            had
        } else {
            false
        }
    }

    fn refresh_busy_agents(&mut self) {
        let mut use_by_agent: HashMap<String, f32> = HashMap::new();
        let mut use_by_ws: HashMap<String, f32> = HashMap::new();
        let mut total = 0.0;
        if self.config.show_cpu_use {
            for process in self.processes.snapshot.processes.iter().filter(|p| p.cpu > 0.0) {
                total += process.cpu;
                if let Some(id) = self.agent_of(&process.owner) {
                    let id = self.listed_agent(id);
                    *use_by_agent.entry(id.to_owned()).or_default() += process.cpu;
                }
                let ws_id = match &process.owner {
                    Owner::Agent { id, .. } => self
                        .agents
                        .get(id)
                        .and_then(|a| a.snapshot.workspace_id.as_deref()),
                    Owner::Terminal { workspace } | Owner::Script { workspace, .. } => {
                        workspace.as_deref()
                    }
                    Owner::Paseo => None,
                };
                if let Some(ws_id) = ws_id {
                    *use_by_ws.entry(ws_id.to_owned()).or_default() += process.cpu;
                }
            }
        }
        // The lower bound for one that is marked already keeps the mark from flickering.
        let busy = |cpu: f32, marked: bool| cpu >= if marked { BUSY_CPU * 0.5 } else { BUSY_CPU };
        use_by_agent.retain(|id, cpu| busy(*cpu, self.busy_agents.contains_key(id)));
        use_by_ws.retain(|id, cpu| busy(*cpu, self.busy_workspaces.contains_key(id)));
        self.busy_agents = use_by_agent;
        self.busy_workspaces = use_by_ws;
        self.busy_total = if busy(total, self.busy_total > 0.0) { total } else { 0.0 };
    }

    pub fn has_any_running_agent(&self) -> bool {
        if self.attention_rows_fresh() {
            self.running_agent_ids
                .iter()
                .any(|id| self.agents.get(id).is_some_and(|a| a.snapshot.is_running()))
        } else {
            self.agents.values().any(|a| a.snapshot.is_running())
        }
    }

    /// Drains daemon events within a time budget, so that bursts of streaming tokens never delay
    /// typing, clicks or scrolling.
    pub fn drain_daemon_events(&mut self, ctx: &egui::Context) -> bool {
        // A test on a busy machine must not depend on the time that passes.
        const BUDGET: Duration = if cfg!(test) { Duration::MAX } else { Duration::from_micros(1500) };
        self.drain_daemon_events_budgeted(ctx, BUDGET, 64)
    }

    /// Processes queued daemon events up to `max_budget` or `max_events`, checking the elapsed time
    /// after each one.
    pub fn drain_daemon_events_budgeted(
        &mut self,
        ctx: &egui::Context,
        max_budget: Duration,
        max_events: usize,
    ) -> bool {
        let mut had_local = self.poll_local_diff_events(ctx);
        if self.gallery.poll(ctx) {
            self.changes.pane(crate::pane::Pane::Conversation);
        }
        if had_local {
            self.changes.everything();
        }
        had_local |= self.poll_port_forward_events(ctx);
        had_local |= self.poll_timeline_cache(ctx, max_budget);
        self.compacting.learn();
        let Some(rx) = self.client.as_ref().map(|c| c.event_rx.clone()) else {
            return had_local;
        };
        let Ok(first) = rx.try_recv() else {
            return had_local;
        };
        had_local = true;
        let _ = had_local;
        self.expire_yolo_mode(jiff::Timestamp::now().as_second());
        let budget_start = Instant::now();
        let (mut agents_dirty, mut workspaces_dirty, mut listed, mut warm) =
            (false, false, false, false);
        let budgets_enabled = self.config.budgets.enabled();
        let mut budget_updates = HashSet::new();
        let mut budget_snapshot = false;
        let mut restored = false;
        let mut workspaces_listed = false;
        let mut processed = 0usize;
        let mut batch_iter: std::vec::IntoIter<DaemonEvent> = Vec::new().into_iter();
        let mut next = Some(first);
        while let Some(ev) = next.take() {
            if let DaemonEvent::Batch(items) = ev {
                batch_iter = items.into_iter();
                next = batch_iter.next().or_else(|| rx.try_recv().ok());
                continue;
            }
            if let Some(url) = &self.moving_to {
                if !matches!(&ev, DaemonEvent::Connecting { url: now } if *now == shown_address(url)) {
                    next = batch_iter.next().or_else(|| rx.try_recv().ok());
                    continue;
                }
                self.moving_to = None;
            }
            processed += 1;
            let updated = match &ev {
                DaemonEvent::AgentDelta(delta) => Some(delta.id.clone()),
                DaemonEvent::AgentFastDelta(delta) => Some(delta.id.to_string()),
                DaemonEvent::AgentUpsert(snap, _) => Some(snap.id.clone()),
                DaemonEvent::WorkspaceFastDelta(delta) if self.only_lists(&delta.id) => {
                    self.changes.listed(&delta.id, None);
                    None
                }
                // No panel shows the graph or a terminal.
                DaemonEvent::TimelineStreamItem { .. }
                | DaemonEvent::Rtt(_)
                | DaemonEvent::HistoryRead { .. }
                | DaemonEvent::ArchivedAgentsListed { .. }
                | DaemonEvent::TerminalFrame { .. } => None,
                DaemonEvent::TimelineLoaded { agent_id, .. } | DaemonEvent::TimelineFailed { agent_id, .. } => {
                    self.note_history(agent_id);
                    None
                }
                _ => {
                    self.changes.everything();
                    None
                }
            }
            .map(|id| (self.agents.get(&id).cloned(), id));
            match ev {
                DaemonEvent::Batch(_) => {}
                DaemonEvent::DiffChunk { path, hunks, done } => {
                    let (parsed_hunks, is_binary) = match std::str::from_utf8(&hunks) {
                        Ok(text) if !text.is_empty() => crate::local_diff::parse_unified_patch(text),
                        _ => (Vec::new(), false),
                    };
                    let mut additions = 0u32;
                    let mut deletions = 0u32;
                    for hunk in &parsed_hunks {
                        for line in &hunk.lines {
                            match line.kind.as_ref() {
                                "add" => additions = additions.saturating_add(1),
                                "remove" => deletions = deletions.saturating_add(1),
                                _ => {}
                            }
                        }
                    }
                    self.explorer.daemon_diff_answered = true;
                    if let Some(&idx) = self.explorer.diff_index.get(&path)
                        && let Some(file) = self.explorer.diff_files.get_mut(idx)
                    {
                        if !parsed_hunks.is_empty() {
                            file.hunks.extend(parsed_hunks);
                            file.additions = file.additions.saturating_add(additions);
                            file.deletions = file.deletions.saturating_add(deletions);
                        }
                        if is_binary {
                            file.is_binary = true;
                        }
                        if done && file.is_loading() {
                            file.status = None;
                        }
                    } else {
                        let idx = self.explorer.diff_files.len();
                        self.explorer.diff_index.insert(path.clone(), idx);
                        self.explorer.diff_files.push(ParsedDiffFile {
                            path,
                            old_path: None,
                            status: (!done).then(|| ParsedDiffFile::LOADING.to_owned()),
                            is_new: false,
                            is_deleted: false,
                            additions,
                            deletions,
                            is_binary,
                            hunks: parsed_hunks,
                        });
                    }
                    if done {
                        self.explorer.diff_loaded = true;
                    }
                    self.explorer.diff_version = self.explorer.diff_version.wrapping_add(1);
                }
                DaemonEvent::Connecting { url } => {
                    // A retry keeps the reason of the last failure on screen.
                    if !matches!(self.connection, ConnectionState::Disconnected(_)) {
                        self.connection = ConnectionState::Connecting(url);
                    }
                }
                DaemonEvent::Connected(info) => {
                    self.command_center.conversation_search.reset_connection();
                    let host_changed = self.last_connected_hostname.as_deref() != Some(info.hostname.as_str());
                    if host_changed {
                        self.remote_resources = RemoteResourcesState {
                            hostname: Some(info.hostname.clone()),
                            ..Default::default()
                        };
                        if !self.processes.runs_here(&info.hostname) {
                            self.processes.clear();
                            self.fs_stats.clear();
                        }
                    } else {
                        self.remote_resources.in_flight = false;
                    }
                    self.pending_relay_fallback = None;
                    self.last_connected_hostname = Some(info.hostname.clone());
                    let connected_server_id = (!info.server_id.is_empty()).then(|| info.server_id.clone());
                    self.connection = ConnectionState::Connected(info);
                    self.sync_port_forward_connection();
                    if self.config.clipboard_sync.enabled && !self.clipboard_sync.paused {
                        self.sync_clipboard_subscription();
                    }
                    self.changes.pane(crate::pane::Pane::Sidebar);
                    // The daemon ended them with the connection before.
                    self.aot_subs.clear();
                    self.aot_subs_lost.clear();
                    self.sync_timeline_cache_daemon(connected_server_id);
                    self.add_project.folders.reconnected();
                    self.add_project.repos.reconnected();
                    self.new_workspace.branches.reconnected();
                    // Those on screen are asked for again.
                    self.remote_images.retain(|_, image| matches!(image, RemoteImageState::Loaded(_)));
                    // Nothing says what the open conversations missed.
                    for tl in self.timelines.values_mut() {
                        tl.disconnected();
                    }
                    for tl in self.provider_subagent_timelines.values_mut() {
                        tl.disconnected();
                    }
                    self.provider_subagent_listed.clear();
                    self.provider_subagent_rate_limit_checked.clear();
                    self.subscribe_timelines();
                    let mut fetched = Vec::new();
                    if let Some(id) = self.selected_agent_id.clone() {
                        self.fetch_timeline(&id);
                        self.ensure_provider_subagents_listed(&id);
                        fetched.push(id);
                    }
                    for id in self.split_visible_agents() {
                        if !fetched.iter().any(|seen| seen == &id) {
                            self.fetch_timeline(&id);
                            fetched.push(id);
                        }
                    }
                    if let Some((parent_id, sub_id)) = self.viewing_provider_subagent.clone() {
                        self.fetch_provider_subagent_timeline(&parent_id, &sub_id);
                    }
                    self.queue.agent_id.clear();
                    self.follow_queue();
                    // In-flight requests are lost on disconnect.
                    self.checkout_status_requested.clear();
                    // What was on its way when the connection dropped is lost.
                    if self.show_right_explorer {
                        self.refresh_explorer_for_selected();
                    }
                }
                DaemonEvent::Answered { ask, output } => self.take_answer(ask, output),
                DaemonEvent::QueueUpdate(update) => self.update_queue(&update),
                DaemonEvent::BackgroundWork { agent_id, items } => {
                    self.take_background_work(agent_id, items);
                }
                DaemonEvent::AttentionRequired { agent_id, reason, body } => {
                    self.alert(agent_id, reason, body);
                }
                DaemonEvent::FilesPicked(Ok(paths)) => self.handle_dropped_paths(&paths),
                DaemonEvent::FilesPicked(Err(reason)) => {
                    log::warn!("no file dialog: {reason}");
                    self.show_toast("This desktop has no file dialog. Drop files here instead.");
                }
                DaemonEvent::BoardAvatarPicked(Ok(Some(png_base64))) => {
                    self.config.owner_avatar = crate::config::OwnerAvatarConfig::Image { png_base64 };
                    self.config.save();
                    self.board.owner_avatar_rev = self.board.owner_avatar_rev.wrapping_add(1);
                    self.board.avatar_error = None;
                    self.changes.pane(crate::pane::Pane::Explorer);
                }
                DaemonEvent::BoardAvatarPicked(Ok(None)) => {}
                DaemonEvent::BoardAvatarPicked(Err(reason)) => {
                    self.board.avatar_error = Some(reason);
                    self.changes.pane(crate::pane::Pane::Explorer);
                }
                DaemonEvent::AlertOpened { target, token } => self.open_alert(target, token, ctx),
                DaemonEvent::Disconnected { reason } => {
                    let was_connecting = matches!(self.connection, ConnectionState::Connecting(_));
                    if was_connecting
                        && let Some((relay_url, relay_pw)) = self.pending_relay_fallback.take()
                    {
                        self.show_toast("Direct connection unavailable, trying relay");
                        self.connect_to_inner(relay_url, relay_pw);
                        continue;
                    }
                    self.arena.disconnected();
                    self.spydr.disconnected();
                    self.bug_reports.disconnected();
                    self.connection = ConnectionState::Disconnected(reason);
                    self.sync_port_forward_connection();
                    self.sortie_running = None;
                    self.alias_not_saved("the connection dropped. Check the list once it is back.");
                    self.terminal_dock.observing = None;
                    self.terminal_dock.ready = false;
                    for dock in self.split_terminal_docks.values_mut() {
                        dock.observing = None;
                        dock.ready = false;
                    }
                    self.pending_terminal_pane = None;
                    if std::mem::take(&mut self.terminal_tabs.creating) {
                        self.terminal_tabs.error =
                            Some("The connection dropped before the terminal started".into());
                    }
                    self.terminal_tabs.listed = false;
                    self.quick_terminal.disconnect();
                    self.yolo_approved.clear();
                    self.in_flight_switches.clear();

                    self.cleanup.provider_failed += self.cleanup.provider_pending.len();
                    self.cleanup.provider_pending.clear();
                    self.cleanup.claude_scan_failed |= std::mem::take(&mut self.cleanup.scanning);
                    self.restore_purged("the connection dropped. Rescan to see whether they ended.");
                    self.remote_resources.in_flight = false;
                    self.voice_models.loading = false;
                    self.explorer.diff_subscribed = None;
                    self.explorer.file_tree.clear_loading();
                    self.explorer.committed_diff_files.clear();
                    self.explorer.diff_resync_pending = false;
                    self.checkout_status_requested.clear();
                    self.board.disconnect();
                    self.cua.disconnect();
                    self.manager.disconnect();
                    self.forget_requests();
                    self.graph.disconnected();
                    // The answer to these is lost.
                    if std::mem::take(&mut self.creating) {
                        self.new_workspace_sent_prompt = None;
                        self.finish_creating();
                        self.show_toast("The connection dropped before the daemon answered");
                    }
                    if std::mem::take(&mut self.subscriptions_refreshing) {
                        self.subscriptions_revision = self.subscriptions_revision.wrapping_add(1);
                        self.show_toast("The connection dropped before usage finished refreshing");
                    }
                    self.accounts_disconnected();
                    if self.add_project.busy.take().is_some() {
                        let error = "The connection dropped before the daemon answered";
                        self.add_project.error = Some(error.to_owned());
                    }
                    for (call, plugin_id) in std::mem::take(&mut self.aot_calls) {
                        let error = "The connection dropped before the daemon answered";
                        self.answer_plugin(plugin_id, call, Err(error.to_owned()));
                    }
                }
                DaemonEvent::BoardFeed { watch, result } => {
                    self.board.receive(watch, result);
                    self.changes.pane(crate::pane::Pane::Explorer);
                }
                DaemonEvent::CuaStatus { watch, result } => {
                    self.cua.receive(watch, result);
                    self.changes.pane(crate::pane::Pane::Explorer);
                    self.changes.pane(crate::pane::Pane::Composer);
                    if self.is_split_showing_cua() {
                        self.changes.pane(crate::pane::Pane::Conversation);
                    }
                }
                DaemonEvent::ManagerEvent { watch, result } => {
                    self.handle_manager_event(watch, result);
                }
                DaemonEvent::PluginCallAnswered {
                    plugin_id,
                    method,
                    call,
                    output,
                } => {
                    if plugin_id == crate::board::PLUGIN && method == "post" {
                        self.board.answered(call, output);
                        self.changes.pane(crate::pane::Pane::Explorer);
                    } else if plugin_id == crate::board::PLUGIN && method == "pin" {
                        self.board.pin_answered(call, output);
                        self.changes.pane(crate::pane::Pane::Explorer);
                    } else if plugin_id == crate::cua::PLUGIN {
                        self.cua.answered(&method, call, output);
                        self.changes.pane(crate::pane::Pane::Explorer);
                        self.changes.pane(crate::pane::Pane::Composer);
                        if self.is_split_showing_cua() {
                            self.changes.pane(crate::pane::Pane::Conversation);
                        }
                    } else if plugin_id == crate::manager::PLUGIN {
                        self.handle_manager_call_answered(ctx, &method, call, output);
                    } else if plugin_id == "paseo-cleanup" && call == Self::CLEANUP_RELOAD {
                        if let Err(reason) = output {
                            self.cleanup.error =
                                Some(format!("The subagents ended, but their agent did not reload: {reason}"));
                        }
                    } else if self.aot_calls.remove(&call).is_some() {
                        if let Ok(output) = &output {
                            self.handle_plugin_rpc_response(&plugin_id, &method, false, output.clone());
                        }
                        self.answer_plugin(plugin_id, call, output);
                    }
                }
                DaemonEvent::PluginSubscription { plugin_id, sub, news } => {
                    self.hear_for_plugin(plugin_id, sub, news);
                }
                DaemonEvent::Rtt(rtt) => {
                    self.rtt = Some(rtt);
                    self.changes.pane(crate::pane::Pane::Sidebar);
                    if self.rtt_history.len() >= RTT_HISTORY {
                        self.rtt_history.pop_front();
                    }
                    self.rtt_history.push_back(rtt);
                    // The plugin announces no account changes, so ask now and then.
                    if self.subscriptions_asked.is_none_or(|at| at.elapsed() >= SUBSCRIPTIONS_INTERVAL) {
                        self.refresh_subscriptions();
                    }
                }
                DaemonEvent::DaemonStatus(st) => {
                    self.daemon_status = Some(st);
                }
                DaemonEvent::LanDiscoveryUpdated {
                    peers,
                    enabled,
                    self_fingerprint,
                } => {
                    self.lan.discovery_enabled = enabled;
                    if let Some(fp) = self_fingerprint {
                        self.lan.self_fingerprint = Some(fp);
                    }
                    self.lan.peers = peers;
                }
                DaemonEvent::LanPairingPendingUpdated(requests) => {
                    self.lan.incoming = requests;
                }
                DaemonEvent::LanPairingIncoming(request) => {
                    self.lan
                        .incoming
                        .retain(|item| item.pairing_id != request.pairing_id);
                    self.lan.incoming.push(request);
                }
                DaemonEvent::LanPairingResolved {
                    pairing_id,
                    outcome,
                    peer_label,
                } => {
                    self.lan
                        .incoming
                        .retain(|item| item.pairing_id != pairing_id);
                    if outcome == "paired" {
                        let who = peer_label.as_deref().unwrap_or("remote daemon");
                        self.show_toast(format!("Paired with {who}"));
                    }
                }
                DaemonEvent::LanPairingStarted(started) => {
                    self.lan.starting_discovery_id = None;
                    self.lan.active_outbound = Some(started);
                    self.lan.pin_draft.clear();
                    self.lan.submitting_pin = false;
                    self.lan.error = None;
                }
                DaemonEvent::LanPairingStartFailed { error } => {
                    self.lan.starting_discovery_id = None;
                    self.lan.error = Some(error);
                }
                DaemonEvent::LanPairingCompleted(paired) => {
                    self.lan.active_outbound = None;
                    self.lan.pin_draft.clear();
                    self.lan.submitting_pin = false;
                    self.lan.error = None;
                    let relay_added = paired.relay_url.is_some();
                    let label = paired.label.clone();
                    let relay_err = paired.relay_error.clone();
                    self.config.upsert_saved_host(crate::config::SavedHost {
                        id: paired.server_id.clone(),
                        label: paired.label,
                        ws_url: paired.direct_url,
                        relay_url: paired.relay_url,
                        server_id: Some(paired.server_id),
                        key_fingerprint: Some(paired.key_fingerprint),
                        password: None,
                        is_relay: false,
                        status: "paired".into(),
                    });
                    self.config.save();
                    if relay_added {
                        self.show_toast(format!("Paired with {label}, also through the relay"));
                    } else if let Some(err) = relay_err {
                        self.show_toast(format!("Paired with {label}, but not through the relay. {err}"));
                    } else {
                        self.show_toast(format!("Paired with {label}"));
                    }
                    self.send_cmd(UiCommand::LanDiscoveryRefresh);
                }
                DaemonEvent::LanPairingSubmitFailed { pairing_id, error } => {
                    self.lan.submitting_pin = false;
                    if self
                        .lan
                        .active_outbound
                        .as_ref()
                        .is_some_and(|s| s.pairing_id == pairing_id)
                    {
                        self.lan.error = Some(error);
                    }
                }
                DaemonEvent::RemoteRelayConfigured {
                    host_id,
                    relay_url,
                    server_id,
                    key_fingerprint,
                } => {
                    self.lan.adding_relay_hosts.remove(&host_id);
                    self.lan.relay_errors.remove(&host_id);
                    if self
                        .config
                        .set_host_relay_url(&host_id, relay_url, server_id, key_fingerprint)
                    {
                        self.config.save();
                    }
                    let label = self
                        .config
                        .hosts
                        .iter()
                        .find(|h| h.id == host_id)
                        .map_or("remote", |h| h.label.as_str())
                        .to_owned();
                    self.show_toast(format!("Relay added for {label}"));
                }
                DaemonEvent::RemoteRelayFailed { host_id, error } => {
                    self.lan.adding_relay_hosts.remove(&host_id);
                    self.lan.relay_errors.insert(host_id, error);
                }
                DaemonEvent::HostResourcesUnsupported(reason) => {
                    self.remote_resources.in_flight = false;
                    self.remote_resources.unsupported = Some(reason);
                }
                DaemonEvent::HostResourcesSnapshot(payload) => {
                    self.remote_resources.in_flight = false;
                    self.remote_resources.unsupported = None;
                    self.remote_resources.received_any = true;
                    if let Some((proc_snap, fs_snap)) = parse_remote_resources_payload(&payload) {
                        self.processes.apply_remote(proc_snap);
                        self.fs_stats.apply_remote(fs_snap);
                        self.refresh_busy_agents();
                    }
                }
                DaemonEvent::AgentSkillsReconciled { installed: 0 } => {
                    self.show_toast("No Paseo skills are selected on this daemon");
                }
                DaemonEvent::AgentSkillsReconciled { installed } => {
                    self.show_toast(format!("Installed {}", plural(installed, "Paseo skill")));
                    if !self.skills.busy() {
                        self.skills.refresh(ctx, false);
                    }
                }
                DaemonEvent::DaemonConfigLoaded(config) => {
                    self.confirmed_daemon_config = Some(config.clone());
                    self.pending_daemon_config_saves =
                        self.pending_daemon_config_saves.saturating_sub(1);
                    if self.pending_daemon_config_saves == 0 {
                        self.daemon_config = Some(config);
                    }
                    if self.voice_models.loaded && !self.voice_models.loading {
                        self.voice_models.loading = true;
                        self.voice_models.last_poll = Some(Instant::now());
                        self.send_cmd(UiCommand::ListLocalSpeechModels);
                    }
                }
                DaemonEvent::DaemonConfigSaveFailed { error } => {
                    self.pending_daemon_config_saves =
                        self.pending_daemon_config_saves.saturating_sub(1);
                    if self.pending_daemon_config_saves == 0
                        && let Some(confirmed) = self.confirmed_daemon_config.clone()
                    {
                        self.daemon_config = Some(confirmed);
                    }
                    self.show_toast(format!("Settings not saved: {error}"));
                }
                DaemonEvent::PermissionRespondFailed {
                    agent_id,
                    request_id,
                    error,
                } => {
                    self.yolo_approved.remove(&(agent_id.clone(), request_id.clone()));
                    if let Some(saved) =
                        self.pending_permission_responses.remove(&(agent_id.clone(), request_id))
                    {
                        let before_agent = self.agent_status(&agent_id);
                        let ws_id = self
                            .agents
                            .get(&agent_id)
                            .and_then(|e| e.snapshot.workspace_id.clone());
                        let before_ws = ws_id.as_deref().map(|id| self.workspace_status(id));
                        if let Some(entry) = self.agents.get_mut(&agent_id) {
                            let perms = entry
                                .snapshot
                                .pending_permissions
                                .get_or_insert_with(Vec::new);
                            if !perms.iter().any(|p| p.id == saved.request.id) {
                                perms.push(saved.request);
                            }
                        }
                        self.sidebar_tree.mark_dirty();
                        self.note_agent_status_mutation(
                            &agent_id,
                            ws_id.as_deref(),
                            before_agent,
                            before_ws,
                        );
                    }
                    self.show_toast(format!("Permission response failed: {error}"));
                }
                DaemonEvent::WorkspacePinFailed {
                    workspace_id,
                    pinned,
                    error,
                } => {
                    if let Some((was_pinned, prev_pinned_at)) =
                        self.pending_workspace_pins.remove(&workspace_id)
                        && self.workspace_is_pinned(&workspace_id) == pinned
                    {
                        if was_pinned {
                            self.pinned_ids.insert(workspace_id.clone());
                        } else {
                            self.pinned_ids.remove(&workspace_id);
                        }
                        if let Some(ws) = self.workspaces.get_mut(&workspace_id) {
                            ws.pinned_at = prev_pinned_at;
                        }
                        self.rebuild_sorted_workspaces();
                        self.sidebar_tree.mark_dirty();
                    }
                    self.show_toast(format!("Workspace pin failed: {error}"));
                }
                DaemonEvent::CancelAgentFailed { agent_id, error } => {
                    if self.cancelling_closed_tabs.remove(&agent_id) {
                        self.closed_tabs.remove(&agent_id);
                        if self.agents.contains_key(&agent_id)
                            && !self.open_tabs.contains(&agent_id)
                        {
                            self.open_tabs.push(agent_id);
                        }
                        self.changes.pane(crate::pane::Pane::Tabs);
                        self.changes.pane(crate::pane::Pane::Sidebar);
                    }
                    self.show_toast(format!("Could not stop agent: {error}"));
                }
                DaemonEvent::SessionResumed => {
                    self.spydr.on_listed();
                    self.bug_reports.on_listed();
                }
                DaemonEvent::LocalSpeechModelsLoaded(result) => {
                    self.voice_models.loading = false;
                    self.voice_models.loaded = true;
                    match result {
                        Ok(models) => {
                            self.voice_models.models = models;
                            self.voice_models.error = None;
                        }
                        Err(err) => {
                            self.voice_models.error = Some(err);
                        }
                    }
                }
                DaemonEvent::LocalSpeechModelActionFailed(err) => {
                    self.show_toast(err);
                }
                DaemonEvent::ProvidersSnapshot(list) => {
                    if let Some(first_enabled) = list
                        .iter()
                        .find(|p| p.enabled.unwrap_or(true) && p.error.is_none())
                        && !list.iter().any(|p| {
                            p.provider == self.new_workspace.provider && p.enabled != Some(false)
                        })
                    {
                        self.new_workspace.provider = first_enabled.provider.clone();
                        self.new_workspace.model = None;
                        self.new_workspace.thinking_option_id = None;
                        self.new_workspace.subscription_account_id = None;
                    }
                    self.providers = list;
                    self.sidebar_tree.mark_dirty();
                }
                DaemonEvent::WorkspacesSnapshot {
                    workspaces,
                    empty_projects,
                } => {
                    self.workspaces.clear();
                    for ws in workspaces {
                        if ws.archiving_at.is_some() {
                            continue;
                        }
                        self.workspaces.insert(ws.id.clone(), ws);
                    }
                    self.empty_projects = empty_projects;
                    workspaces_dirty = true;
                    workspaces_listed = true;
                }
                DaemonEvent::EmptyProjects(empty_projects) => {
                    self.empty_projects = empty_projects;
                    workspaces_dirty = true;
                }
                DaemonEvent::WorkspaceUpsert(ws) => {
                    if !workspaces_dirty && !agents_dirty {
                        if let Err(ws) = self.try_upsert_workspace_fast(ws) {
                            if ws.archiving_at.is_some() {
                                self.workspaces.remove(&ws.id);
                            } else {
                                if let Some(ref pid) = ws.project_id {
                                    self.empty_projects.retain(|p| &p.project_id != pid);
                                }
                                restored |= self.open_when_back.as_ref() == Some(&ws.id);
                                self.workspaces.insert(ws.id.clone(), ws);
                            }
                            workspaces_dirty = true;
                        }
                    } else {
                        if ws.archiving_at.is_some() {
                            self.workspaces.remove(&ws.id);
                        } else {
                            if let Some(ref pid) = ws.project_id {
                                self.empty_projects.retain(|p| &p.project_id != pid);
                            }
                            restored |= self.open_when_back.as_ref() == Some(&ws.id);
                            self.workspaces.insert(ws.id.clone(), ws);
                        }
                        workspaces_dirty = true;
                    }
                }
                DaemonEvent::WorkspaceFastDelta(delta) => {
                    if let Some(ws) = self.workspaces.get_mut(delta.id.as_ref()) {
                        delta.apply_to(ws);
                    } else {
                        let ws = delta.into_descriptor();
                        restored |= self.open_when_back.as_ref() == Some(&ws.id);
                        self.workspaces.insert(ws.id.clone(), ws);
                    }
                    workspaces_dirty = true;
                }
                DaemonEvent::WorkspaceDelta(delta) => {
                    if delta.archiving_at.is_some() {
                        self.workspaces.remove(&delta.id);
                    } else if let Some(ws) = self.workspaces.get_mut(&delta.id) {
                        if let Some(ref pid) = delta.project_id {
                            self.empty_projects.retain(|p| &p.project_id != pid);
                        }
                        delta.apply_to(ws);
                    } else {
                        let ws = delta.into_descriptor();
                        if let Some(ref pid) = ws.project_id {
                            self.empty_projects.retain(|p| &p.project_id != pid);
                        }
                        restored |= self.open_when_back.as_ref() == Some(&ws.id);
                        self.workspaces.insert(ws.id.clone(), ws);
                    }
                    workspaces_dirty = true;
                }
                DaemonEvent::WorkspaceRemove {
                    id,
                    empty_project,
                    removed_project_id,
                } => {
                    self.workspaces.remove(&id);
                    self.tab_order.remove(&id);
                    self.active_agent_by_workspace.remove(&id);
                    if let Some(prj) = empty_project {
                        self.empty_projects.retain(|p| p.project_id != prj.project_id);
                        self.empty_projects.push(prj);
                    }
                    if let Some(pid) = removed_project_id {
                        self.empty_projects.retain(|p| p.project_id != pid);
                        self.projects.remove(&pid);
                    }
                    if self.selected_workspace_id.as_deref() == Some(id.as_str()) {
                        self.selected_workspace_id = None;
                    }
                    workspaces_dirty = true;
                }
                DaemonEvent::AgentsSnapshot(list) => {
                    budget_snapshot = budgets_enabled;
                    self.spydr.on_listed();
                    self.bug_reports.on_listed();
                    self.agents.clear();
                    // What the contexts did while disconnected is unknown.
                    self.compacting = compaction::Compacting::default();
                    if let ConnectionState::Connected(info) = &self.connection {
                        self.compacting.read(&info.server_id, ctx);
                    }
                    for (snap, proj) in list {
                        if snap.archived_at.is_some() {
                            continue;
                        }
                        self.compacting.observe(&snap);
                        let entry = self.agent_entry(snap, proj);
                        self.agents.insert(entry.snapshot.id.clone(), entry);
                    }
                    if self.yolo_mode {
                        let live: HashSet<(String, String)> = self
                            .agents
                            .iter()
                            .flat_map(|(aid, entry)| {
                                entry
                                    .snapshot
                                    .pending_permissions
                                    .iter()
                                    .flatten()
                                    .map(move |req| (aid.clone(), req.id.clone()))
                            })
                            .collect();
                        self.yolo_approved.retain(|key| live.contains(key));
                        self.auto_approve_all_pending_permissions();
                    }
                    (agents_dirty, listed) = (true, true);
                    warm = true;
                    self.graph.agents_listed();
                    self.graph.sync_archived(&self.agents);
                }
                DaemonEvent::HistoryRead { agent_id, read } => {
                    self.graph.learn(agent_id.clone(), read);
                    self.graph.keep(&self.agents, &agent_id);
                }
                DaemonEvent::ArchivedAgentsListed { list, is_last } => {
                    let list: Vec<_> = list.into_iter().map(|(snap, proj)| self.agent_entry(snap, proj)).collect();
                    self.graph.add_archived(list);
                    self.graph.sync_archived(&self.agents);
                    self.changes.pane(crate::pane::Pane::Sidebar);
                    if is_last {
                        self.graph.archive_listed();
                    }
                }
                DaemonEvent::AgentFastDelta(delta) => {
                    if budgets_enabled {
                        budget_updates.insert(delta.id.to_string());
                    }
                    let mut schedule_signal = None;
                    if let Some(entry) = self.agents.get_mut(delta.id.as_ref()) {
                        let was_running = entry.snapshot.is_running();
                        let was_waiting = waiting_background_work(&entry.snapshot);
                        let before = entry.snapshot.agent_status();
                        delta.apply_to(&mut entry.snapshot);
                        let now_running = entry.snapshot.is_running();
                        let now_waiting = waiting_background_work(&entry.snapshot);
                        if !was_running && now_running {
                            entry.snapshot.rate_limit_notice_at = None;
                        }
                        note_status(&entry.snapshot, before);
                        self.compacting.observe(&entry.snapshot);
                        if was_waiting != now_waiting || was_running != now_running {
                            schedule_signal = Some((
                                entry.snapshot.id.clone(),
                                was_waiting != now_waiting,
                                was_running != now_running,
                            ));
                        }
                    } else {
                        let snap = delta.into_snapshot();
                        let id = snap.id.clone();
                        let entry = self.agent_entry(snap, None);
                        self.agents.insert(id, entry);
                    }
                    if let Some((id, waiting_changed, running_changed)) = schedule_signal {
                        self.maybe_refresh_schedules_for_agent(&id, waiting_changed, running_changed);
                    }
                    agents_dirty = true;
                }
                DaemonEvent::AgentDelta(mut delta) => {
                    if budgets_enabled {
                        budget_updates.insert(delta.id.clone());
                    }
                    let mut schedule_signal = None;
                    if delta.archived_at.is_some() {
                        if self.agents.contains_key(&delta.id)
                            && self.pending_archives.contains(&ArchiveTarget::Agent(delta.id.clone()))
                        {
                            self.remove_archived_agent(&delta.id);
                        } else {
                            let id = delta.id.clone();
                            if let Some(mut entry) = self.agents.remove(&id) {
                                delta.apply_to(&mut entry.snapshot);
                                self.graph.add_archived([entry]);
                            }
                            self.staged_switches.remove(&id);
                            self.cancelling_closed_tabs.remove(&id);
                            self.yolo_approved.retain(|(aid, _)| aid != &id);
                        }
                    } else if let Some(entry) = self.agents.get_mut(&delta.id) {
                        let was_running = entry.snapshot.is_running();
                        let was_waiting = waiting_background_work(&entry.snapshot);
                        let before = entry.snapshot.agent_status();
                        let prev_provider = delta.provider.is_some().then(|| entry.snapshot.provider.clone());
                        if let Some(proj) = delta.project.take() {
                            entry.project = Some(proj);
                        }
                        if let Some(ref prov) = delta.provider
                            && self.staged_switches.get(&delta.id).is_some_and(|sw| &sw.provider == prov)
                        {
                            self.staged_switches.remove(&delta.id);
                        }
                        let renamed = delta.title.is_some();
                        let had_title = entry.snapshot.title.is_some();
                        delta.apply_to(&mut entry.snapshot);
                        let now_running = entry.snapshot.is_running();
                        let now_waiting = waiting_background_work(&entry.snapshot);
                        let provider_changed = prev_provider.is_some_and(|p| p != entry.snapshot.provider);
                        if provider_changed || (!was_running && now_running) {
                            entry.snapshot.rate_limit_notice_at = None;
                        }
                        note_status(&entry.snapshot, before);
                        if renamed || had_title != entry.snapshot.title.is_some() {
                            entry.title_lower = AgentEntry::search_text(&entry.snapshot, &entry.project_label);
                        }
                        self.compacting.observe(&entry.snapshot);
                        if was_waiting != now_waiting || was_running != now_running {
                            schedule_signal = Some((
                                entry.snapshot.id.clone(),
                                was_waiting != now_waiting,
                                was_running != now_running,
                            ));
                        }
                    } else {
                        let proj = delta.project.take();
                        let snap = delta.into_snapshot();
                        let id = snap.id.clone();
                        let entry = self.agent_entry(snap, proj);
                        self.agents.insert(id, entry);
                    }
                    if let Some((id, waiting_changed, running_changed)) = schedule_signal {
                        self.maybe_refresh_schedules_for_agent(&id, waiting_changed, running_changed);
                    }
                    agents_dirty = true;
                }
                DaemonEvent::AgentUpsert(snap, proj) => {
                    if budgets_enabled {
                        budget_updates.insert(snap.id.clone());
                    }
                    self.compacting.observe(&snap);
                    let fallback = if !agents_dirty && !workspaces_dirty && !self.yolo_mode {
                        self.try_upsert_agent_fast(snap, proj)
                    } else {
                        Err((snap, proj))
                    };
                    if let Err((mut snap, proj)) = fallback {
                        if snap.archived_at.is_some() {
                            if self.agents.contains_key(&snap.id)
                                && self.pending_archives.contains(&ArchiveTarget::Agent(snap.id.clone()))
                            {
                                self.remove_archived_agent(&snap.id);
                            } else {
                                let id = snap.id.clone();
                                let existing_proj =
                                    proj.or_else(|| self.agents.get(&id).and_then(|a| a.project.clone()));
                                self.agents.remove(&id);
                                let entry = self.agent_entry(snap, existing_proj);
                                self.graph.add_archived([entry]);
                                self.staged_switches.remove(&id);
                                self.cancelling_closed_tabs.remove(&id);
                                self.yolo_approved.retain(|(aid, _)| aid != &id);
                            }
                        } else {
                            if self
                                .staged_switches
                                .get(&snap.id)
                                .is_some_and(|sw| sw.provider == snap.provider)
                            {
                                self.staged_switches.remove(&snap.id);
                            }
                            let existing_proj =
                                proj.or_else(|| self.agents.get(&snap.id).and_then(|a| a.project.clone()));
                            let mut schedule_signal = None;
                            if let Some(before) = self.agents.get(&snap.id) {
                                let previous = &before.snapshot;
                                let was_running = previous.is_running();
                                let was_waiting = waiting_background_work(previous);
                                let now_running = snap.is_running();
                                let now_waiting = waiting_background_work(&snap);
                                if snap.provider == previous.provider
                                    && (!now_running || was_running)
                                {
                                    snap.rate_limit_notice_at = previous.rate_limit_notice_at;
                                }
                                note_status(&snap, previous.agent_status());
                                if was_waiting != now_waiting || was_running != now_running {
                                    schedule_signal = Some((
                                        snap.id.clone(),
                                        was_waiting != now_waiting,
                                        was_running != now_running,
                                    ));
                                }
                            }
                            let mut entry = self.agent_entry(snap, existing_proj);
                            let id = entry.snapshot.id.clone();
                            // Do not re-show permission cards whose response is currently in flight.
                            if let Some(perms) = &mut entry.snapshot.pending_permissions {
                                perms.retain(|p| {
                                    !self
                                        .pending_permission_responses
                                        .contains_key(&(id.clone(), p.id.clone()))
                                });
                            }
                            self.agents.insert(id.clone(), entry);
                            if let Some((aid, waiting_changed, running_changed)) = schedule_signal {
                                self.maybe_refresh_schedules_for_agent(
                                    &aid,
                                    waiting_changed,
                                    running_changed,
                                );
                            }
                            if self.yolo_mode {
                                let live: HashSet<String> = self
                                    .agents
                                    .get(&id)
                                    .into_iter()
                                    .flat_map(|a| a.snapshot.pending_permissions.iter().flatten())
                                    .map(|req| req.id.clone())
                                    .collect();
                                self.yolo_approved
                                    .retain(|(aid, rid)| aid != &id || live.contains(rid));
                                self.auto_approve_agent_permissions(&id);
                            }
                        }
                        agents_dirty = true;
                    }
                }
                DaemonEvent::DetachAnswered { agent_id, result } => {
                    if self.pending_detaches.remove(&agent_id) {
                        match result {
                            Ok(()) if self.agents.contains_key(&agent_id) => self.select_agent(agent_id),
                            Ok(()) => {}
                            Err(error) => self.show_toast(format!("Could not detach the subagent: {error}")),
                        }
                    }
                }
                DaemonEvent::ArchiveAnswered { target, result } => {
                    if let ArchiveTarget::Agent(id) = &target
                        && self.spydr.on_archived(id)
                        && result.is_ok()
                    {
                        if self.agents.contains_key(id) {
                            self.remove_archived_agent(id);
                        }
                        self.closed_tabs.remove(id);
                    }
                    self.finish_archive(target, result);
                }
                DaemonEvent::AgentRemove(id) => {
                    self.budget_notices.remove(&id);
                    if self.agents.contains_key(&id)
                        && self.pending_archives.contains(&ArchiveTarget::Agent(id.clone()))
                    {
                        self.remove_archived_agent(&id);
                    } else {
                        self.agents.remove(&id);
                        self.staged_switches.remove(&id);
                        self.cancelling_closed_tabs.remove(&id);
                        self.yolo_approved.retain(|(aid, _)| aid != &id);
                        self.forget_tab(&id);
                        self.timelines.remove(&id);
                        self.evict_cached_timeline(&id);
                        agents_dirty = true;
                    }
                }
                DaemonEvent::ArenaCreated { request_id, agent, error } => {
                    let agent = agent.filter(|snapshot| !snapshot.id.is_empty());
                    let agent_id = agent.as_ref().map(|snapshot| snapshot.id.as_str());
                    self.spydr.on_created(&request_id, agent_id, error.clone());
                    self.bug_reports.on_created(&request_id, agent_id, error.clone());
                    if let Some(command) = self.arena.on_created(
                        &request_id, agent.as_ref().map(|snapshot| snapshot.id.as_str()), error,
                    ) {
                        self.send_cmd(command);
                    }
                    self.subscribe_timelines();
                    if let Some(snapshot) = agent {
                        let id = snapshot.id.clone();
                        if budgets_enabled {
                            budget_updates.insert(id.clone());
                        }
                        let previous = self.agents.get(&id);
                        if previous.is_none_or(|entry| {
                            crate::arena::prefer_create_snapshot(&entry.snapshot, &snapshot)
                        }) {
                            let project = previous.and_then(|entry| entry.project.clone());
                            let entry = self.agent_entry(snapshot, project);
                            self.agents.insert(id, entry);
                            agents_dirty = true;
                        }
                    }
                }
                DaemonEvent::ArenaRead { request_id, result } => {
                    if request_id.starts_with(crate::spydr::READ) {
                        self.spydr.on_history(&request_id, result);
                    } else {
                        self.arena.on_history(&request_id, result);
                    }
                }
                DaemonEvent::AgentCreated { agent, error } => {
                    let id = self.accept_new_agent(agent, error);
                    if budgets_enabled {
                        budget_updates.insert(id.clone());
                    }
                    agents_dirty = true;
                    if self.finish_creating() {
                        self.select_agent(id);
                    }
                }
                DaemonEvent::WorkspaceCreated { workspace, agent, error } => {
                    let ws_id = workspace.id.clone();
                    self.workspaces.insert(ws_id.clone(), workspace);
                    self.rebuild_sorted_workspaces();
                    self.sidebar_tree.mark_dirty();
                    let on_page = self.finish_creating();
                    if let (Some(error), None) = (&error, &agent) {
                        // Keep message on page and target the created workspace even if the user
                        // briefly navigated away, so retrying never creates a duplicate workspace.
                        self.new_workspace_sent_prompt = None;
                        self.new_workspace.pending_idempotency_key = None;
                        self.new_workspace.workspace_id = Some(ws_id.clone());
                        self.show_toast(format!("The workspace is there without an agent: {error}"));
                        if on_page {
                            self.open_new_agent_in_workspace(Some(ws_id));
                        }
                        continue;
                    }
                    self.new_workspace.pending_idempotency_key = None;
                    let agent_id = agent.map(|snap| {
                        let id = self.accept_new_agent(snap, error);
                        self.active_agent_by_workspace.insert(ws_id.clone(), id.clone());
                        agents_dirty = true;
                        id
                    });
                    if on_page {
                        self.select_workspace(ws_id);
                        if let Some(id) = agent_id {
                            self.select_agent(id);
                        }
                    }
                }
                DaemonEvent::CreateFailed(error) => {
                    self.new_workspace_sent_prompt = None;
                    self.finish_creating();
                    self.show_toast(format!("Could not start: {error}"));
                }
                DaemonEvent::ProjectAdded(project) => self.project_added(project),
                DaemonEvent::ProjectAddFailed(error) => {
                    self.add_project.busy = None;
                    if !self.add_project.open {
                        self.show_toast(format!("Project not added: {error}"));
                    }
                    self.add_project.error = Some(error);
                    self.add_project.focus = true;
                }
                DaemonEvent::GithubReposLoaded { query, found } => {
                    if self.add_project.repos.answer(&query, found) {
                        self.add_project.picked = None;
                    }
                }
                DaemonEvent::DirectorySuggestionsLoaded { query, found } => {
                    if self.add_project.folders.answer(&query, found) {
                        self.add_project.picked = None;
                    }
                }
                DaemonEvent::BranchSuggestionsLoaded { cwd, query, found } => {
                    if self.new_workspace.branches_cwd == cwd {
                        self.new_workspace.branches.answer(&query, found);
                    }
                }
                DaemonEvent::TimelineLoaded { agent_id, page } => {
                    if self.sees_processes() {
                        let mut changed = false;
                        for row in &page.entries {
                            changed |= self.record_skill_read(&agent_id, &row.item, &row.timestamp, &row.provider);
                        }
                        if changed {
                            self.skills.save_usage();
                            self.changes.everything();
                        }
                    }
                    let is_open = self.open_tabs.contains(&agent_id);
                    if !page.is_older
                        && let Some(entry) = self.agents.get_mut(&agent_id)
                    {
                        for row in &page.entries {
                            if note_quota_stop(&mut entry.snapshot, &row.item, &row.timestamp) {
                                agents_dirty = true;
                                self.changes.everything();
                            }
                            compaction::note_past(&entry.snapshot, &row.provider, &row.item, &row.timestamp);
                        }
                    }
                    let unchanged = !page.is_older
                        && self
                            .timelines
                            .get(&agent_id)
                            .is_some_and(|tl| tl.matches_loaded(&page));
                    if !page.is_older && !page.entries.is_empty() && !unchanged {
                        self.persist_cached_timeline(&agent_id, &page);
                    }
                    if let Some(tl) = self.timelines.get_mut(&agent_id) {
                        if unchanged {
                            tl.mark_loaded_unchanged();
                        } else {
                            tl.load(&agent_id, page);
                        }
                        tl.current = is_open;
                    }
                    self.load_next_timeline();
                }
                DaemonEvent::TimelineFailed { agent_id, reason } => {
                    if let Some(tl) = self.timelines.get_mut(&agent_id) {
                        tl.failed(reason);
                    }
                    self.load_next_timeline();
                }
                DaemonEvent::TimelineStreamItem { agent_id, live } => {
                    if self.sees_processes()
                        && self.record_skill_read(&agent_id, &live.item, &live.timestamp, "")
                    {
                        self.skills.save_usage();
                        self.changes.everything();
                    }
                    if let Some(entry) = self.agents.get_mut(&agent_id) {
                        if note_quota_stop(&mut entry.snapshot, &live.item, &live.timestamp) {
                            agents_dirty = true;
                            self.changes.everything();
                        }
                        let asked = self.timelines.get(&agent_id).is_some_and(AgentTimeline::asked_to_compact);
                        self.compacting.note(&entry.snapshot, &live.item, &live.timestamp, asked);
                    }
                    if matches!(&live.item, TimelineItem::Plugin { plugin_id, .. } if plugin_id == "paseo-subscriptions")
                    {
                        self.refresh_subscriptions();
                    }
                    self.arena.on_live(&agent_id, &live.item);
                    let in_selected_ws = self.explorer_workspace_id().is_some_and(|ws| {
                        self.agents
                            .get(&agent_id)
                            .and_then(|a| a.snapshot.workspace_id.as_deref())
                            == Some(ws)
                    });
                    if let Some(tl) = self.timelines.get_mut(&agent_id) {
                        match tl.first_changed_by(&live) {
                            Some(first) => self.changes.rows(&agent_id, first),
                            None => self.changes.everything(),
                        }
                        // The changes panel lists what the turn edited, and the tasks panel tracks
                        // live todo snapshots and task-mutating tool calls in the workspace.
                        let affects_explorer_tasks = match &live.item {
                            TimelineItem::Todo { .. } => true,
                            TimelineItem::ToolCall { name, .. } => {
                                crate::ui::explorer::tasks::is_task_tool_name(name)
                            }
                            _ => false,
                        };
                        if (matches!(live.item, TimelineItem::ToolCall { .. })
                            && self.selected_agent_id.as_deref() == Some(agent_id.as_str()))
                            || (affects_explorer_tasks
                                && (self.selected_agent_id.as_deref() == Some(agent_id.as_str())
                                    || in_selected_ws))
                        {
                            self.changes.pane(crate::pane::Pane::Explorer);
                        }
                        tl.push_live(live);
                    }
                }
                DaemonEvent::TimelineReplacement { agent_id } => {
                    self.fetch_timeline(&agent_id);
                }
                DaemonEvent::ProviderSubagentsListed {
                    parent_agent_id,
                    subagents,
                    error,
                } => {
                    if self.cleanup.provider_pending.remove(&parent_agent_id) {
                        if error.is_some() {
                            self.cleanup.provider_failed += 1;
                        } else {
                            self.cleanup.provider_checked.insert(parent_agent_id.clone());
                        }
                    }
                    if let Some(error) = error {
                        self.provider_subagent_listed.remove(&parent_agent_id);
                        eprintln!("provider subagents list failed: {error}");
                        continue;
                    }
                    self.provider_subagent_listed.insert(parent_agent_id.clone());
                    let mut active: Vec<_> =
                        subagents.into_iter().filter(|s| !s.is_archived()).collect();
                    for desc in &mut active {
                        let key = (parent_agent_id.clone(), desc.id.clone());
                        if desc.status == "failed" {
                            desc.rate_limited = self.provider_subagent_rate_limited.contains(&key);
                        } else {
                            desc.rate_limited = false;
                            self.provider_subagent_rate_limited.remove(&key);
                            self.provider_subagent_rate_limit_checked.remove(&key);
                        }
                    }
                    active.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
                    self.provider_subagents.insert(parent_agent_id.clone(), active);
                    self.provider_subagents_version = self.provider_subagents_version.wrapping_add(1);
                    self.sidebar_tree.mark_dirty();
                    if self.sync_closed_tab_activity(&parent_agent_id) {
                        self.subscribe_timelines();
                    }
                    let ws = self.agents.get(&parent_agent_id).and_then(|a| a.snapshot.workspace_id.clone());
                    self.changes.listed(&parent_agent_id, ws.as_deref());
                    if self.is_agent_visible_or_open(&parent_agent_id) {
                        self.changes.pane(crate::pane::Pane::Conversation);
                        self.changes.pane(crate::pane::Pane::Explorer);
                        self.probe_failed_provider_subagents(&parent_agent_id);
                    }
                }
                DaemonEvent::ProviderSubagentUpsert(mut desc) => {
                    let parent_id = desc.parent_agent_id.clone();
                    let key = (parent_id.clone(), desc.id.clone());
                    let list = self.provider_subagents.entry(parent_id.clone()).or_default();
                    if desc.is_archived() {
                        list.retain(|s| s.id != desc.id);
                        self.provider_subagent_rate_limited.remove(&key);
                        self.provider_subagent_rate_limit_checked.remove(&key);
                    } else {
                        if desc.status == "failed" {
                            desc.rate_limited = self.provider_subagent_rate_limited.contains(&key);
                        } else {
                            desc.rate_limited = false;
                            self.provider_subagent_rate_limited.remove(&key);
                            self.provider_subagent_rate_limit_checked.remove(&key);
                        }
                        let is_failed = desc.status == "failed";
                        if let Some(existing) = list.iter_mut().find(|s| s.id == desc.id) {
                            *existing = desc;
                        } else {
                            list.push(desc);
                            list.sort_by(|a, b| {
                                a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id))
                            });
                        }
                        if is_failed && self.is_agent_visible_or_open(&parent_id) {
                            self.probe_failed_provider_subagents(&parent_id);
                        }
                    }
                    self.provider_subagents_version = self.provider_subagents_version.wrapping_add(1);
                    self.sidebar_tree.mark_dirty();
                    if self.sync_closed_tab_activity(&parent_id) {
                        self.subscribe_timelines();
                    }
                    let ws = self.agents.get(&parent_id).and_then(|a| a.snapshot.workspace_id.clone());
                    self.changes.listed(&parent_id, ws.as_deref());
                    if self.is_agent_visible_or_open(&parent_id) {
                        self.changes.pane(crate::pane::Pane::Conversation);
                        self.changes.pane(crate::pane::Pane::Explorer);
                    }
                }
                DaemonEvent::ProviderSubagentRemove {
                    parent_agent_id,
                    subagent_id,
                } => {
                    let key = (parent_agent_id.clone(), subagent_id.clone());
                    if let Some(list) = self.provider_subagents.get_mut(&parent_agent_id) {
                        list.retain(|s| s.id != subagent_id);
                    }
                    self.provider_subagent_rate_limited.remove(&key);
                    self.provider_subagent_rate_limit_checked.remove(&key);
                    self.provider_subagent_timelines.remove(&key);
                    self.provider_subagents_version = self.provider_subagents_version.wrapping_add(1);
                    self.sidebar_tree.mark_dirty();
                    let ws = self.agents.get(&parent_agent_id).and_then(|a| a.snapshot.workspace_id.clone());
                    self.changes.listed(&parent_agent_id, ws.as_deref());
                    if self.is_agent_visible_or_open(&parent_agent_id) {
                        self.changes.pane(crate::pane::Pane::Conversation);
                        self.changes.pane(crate::pane::Pane::Explorer);
                    }
                    if self.viewing_provider_subagent.as_ref()
                        == Some(&(parent_agent_id, subagent_id))
                    {
                        self.viewing_provider_subagent = None;
                    }
                }
                DaemonEvent::ProviderSubagentTimelineLoaded {
                    parent_agent_id,
                    subagent_id,
                    page,
                } => {
                    let key = (parent_agent_id, subagent_id);
                    if !page.is_older {
                        let rate_limited = timeline_ended_with_quota_stop(&page.entries);
                        self.set_provider_subagent_rate_limited(&key, rate_limited, true);
                    }
                    let tl_id = format!("{}:{}", key.0, key.1);
                    let mut has_tasks = false;
                    if let Some(tl) = self.provider_subagent_timelines.get_mut(&key) {
                        tl.load(&tl_id, page);
                        tl.current = true;
                        has_tasks = !tl.task_items().is_empty();
                    }
                    if self.viewing_provider_subagent.as_ref() == Some(&key) {
                        self.changes.pane(crate::pane::Pane::Conversation);
                        self.changes.pane(crate::pane::Pane::Explorer);
                    } else if has_tasks && self.selected_agent_id.as_deref() == Some(key.0.as_str()) {
                        self.changes.pane(crate::pane::Pane::Explorer);
                    }
                }
                DaemonEvent::ProviderSubagentTimelineFailed {
                    parent_agent_id,
                    subagent_id,
                    reason,
                } => {
                    let key = (parent_agent_id, subagent_id);
                    if let Some(tl) = self.provider_subagent_timelines.get_mut(&key) {
                        tl.failed(reason);
                    }
                    if self.viewing_provider_subagent.as_ref() == Some(&key) {
                        self.changes.pane(crate::pane::Pane::Conversation);
                    }
                }
                DaemonEvent::ProviderSubagentTimelineItem {
                    parent_agent_id,
                    subagent_id,
                    live,
                } => {
                    let key = (parent_agent_id, subagent_id);
                    if timeline_item_quota_stop_at(&live.item, &live.timestamp).is_some() {
                        self.set_provider_subagent_rate_limited(&key, true, false);
                    } else if timeline_item_clears_quota_stop(&live.item) {
                        self.set_provider_subagent_rate_limited(&key, false, false);
                    }
                    let affects_tasks = match &live.item {
                        TimelineItem::Todo { .. } => true,
                        TimelineItem::ToolCall { name, .. } => {
                            crate::ui::explorer::tasks::is_task_tool_name(name)
                        }
                        _ => false,
                    };
                    if let Some(tl) = self.provider_subagent_timelines.get_mut(&key) {
                        tl.push_live(live);
                    }
                    if self.viewing_provider_subagent.as_ref() == Some(&key) {
                        self.changes.pane(crate::pane::Pane::Conversation);
                        if affects_tasks {
                            self.changes.pane(crate::pane::Pane::Explorer);
                        }
                    } else if affects_tasks
                        && self.selected_agent_id.as_deref() == Some(key.0.as_str())
                    {
                        self.changes.pane(crate::pane::Pane::Explorer);
                    }
                }
                DaemonEvent::PermissionRequested { agent_id, request } => {
                    if self
                        .pending_permission_responses
                        .contains_key(&(agent_id.clone(), request.id.clone()))
                    {
                        // Already responding to this permission request.
                    } else if self.yolo_mode
                        && !matches!(self.connection, ConnectionState::Disconnected(_))
                        && !self.bug_reports.is_kept_in(&agent_id)
                        && let Some(answer) = request.auto_approve_answer()
                    {
                        if self.yolo_approved.insert((agent_id.clone(), request.id.clone())) {
                            self.record_yolo_approval(&agent_id, &request, &answer);
                            self.pending_permission_responses.insert(
                                (agent_id.clone(), request.id.clone()),
                                PendingPermissionResponse {
                                    request: request.clone(),
                                },
                            );
                            self.send_cmd(UiCommand::RespondPermission {
                                agent_id,
                                request_id: request.id,
                                answer,
                            });
                        }
                    } else if self.agents.contains_key(&agent_id) {
                        let before_agent = self.agent_status(&agent_id);
                        let ws_id = self.agents[&agent_id].snapshot.workspace_id.clone();
                        let before_ws = ws_id.as_deref().map(|id| self.workspace_status(id));
                        if let Some(entry) = self.agents.get_mut(&agent_id) {
                            let before = entry.snapshot.agent_status();
                            let perms = entry
                                .snapshot
                                .pending_permissions
                                .get_or_insert_with(Vec::new);
                            if !perms.iter().any(|p| p.id == request.id) {
                                perms.push(request);
                            }
                            note_status(&entry.snapshot, before);
                        }
                        self.note_agent_status_mutation(&agent_id, ws_id.as_deref(), before_agent, before_ws);
                    }
                }
                DaemonEvent::PermissionResolved {
                    agent_id,
                    request_id,
                } => {
                    self.yolo_approved.remove(&(agent_id.clone(), request_id.clone()));
                    self.pending_permission_responses
                        .remove(&(agent_id.clone(), request_id.clone()));
                    let before_agent = self.agent_status(&agent_id);
                    let ws_id = self
                        .agents
                        .get(&agent_id)
                        .and_then(|e| e.snapshot.workspace_id.clone());
                    let before_ws = ws_id.as_deref().map(|id| self.workspace_status(id));
                    let mut changed = false;
                    if let Some(entry) = self.agents.get_mut(&agent_id)
                        && let Some(perms) = &mut entry.snapshot.pending_permissions
                    {
                        let len = perms.len();
                        perms.retain(|p| p.id != request_id);
                        changed = perms.len() != len;
                    }
                    if changed {
                        self.note_agent_status_mutation(&agent_id, ws_id.as_deref(), before_agent, before_ws);
                    }
                }
                DaemonEvent::FileListLoaded {
                    cwd,
                    path,
                    entries,
                    error,
                } => {
                    if !self.explorer.takes_answer_for(&cwd) {
                        continue;
                    }
                    self.explorer.current_cwd = cwd;
                    let dir_key = normalize_explorer_dir_path(&path);
                    self.explorer
                        .file_tree
                        .apply_loaded(&dir_key, entries.clone(), error.clone());
                    let active_folder = normalize_explorer_dir_path(&self.explorer.current_path);
                    let matches_active_folder = dir_key == active_folder;
                    if matches_active_folder
                        || (self.config.explorer_files_view == crate::config::FilesViewMode::Tree
                            && dir_key.is_empty()
                            && active_folder.is_empty())
                    {
                        self.explorer.current_path = dir_key.clone();
                        self.explorer.files = self
                            .explorer
                            .file_tree
                            .get_dir(&dir_key)
                            .map(|d| d.entries.clone())
                            .unwrap_or(entries);
                        self.explorer.file_error = error;
                        self.explorer.files_loaded = true;
                    }
                    self.changes.pane(crate::pane::Pane::Explorer);
                }
                DaemonEvent::FileContentLoaded {
                    cwd,
                    path,
                    content,
                    error,
                } => {
                    if !self.explorer.takes_answer_for(&cwd) {
                        continue;
                    }
                    self.explorer.preview_path = Some(path);
                    self.explorer.preview_error = error;
                    self.explorer.preview_content = content;
                    self.changes.pane(crate::pane::Pane::Explorer);
                }
                DaemonEvent::UploadedImageLoaded { path, bytes, error } => {
                    let state = match (bytes, error) {
                        (Some(bytes), None) => RemoteImageState::Loaded(Arc::from(bytes)),
                        (_, Some(err)) => RemoteImageState::Failed(err),
                        (None, None) => RemoteImageState::Failed("Could not load image".into()),
                    };
                    self.remote_images.insert(path, state);
                }
                DaemonEvent::FileUploadProgress {
                    upload_id,
                    file_name,
                    bytes_sent,
                    total_bytes,
                } => {
                    if !self.active_uploads.contains_key(&upload_id) {
                        continue;
                    }
                    if total_bytes > 0 {
                        let pct = ((bytes_sent as f64 / total_bytes as f64) * 100.0)
                            .round()
                            .clamp(0.0, 100.0) as u32;
                        self.show_toast(format!("Uploading {file_name} ({pct}%)"));
                    } else {
                        self.show_toast(format!("Uploading {file_name}..."));
                    }
                }
                DaemonEvent::FileUploadFinished {
                    upload_id,
                    target,
                    result,
                } => {
                    let fallback_name = self.active_uploads.remove(&upload_id);
                    match result {
                        Ok(file) => match target {
                            crate::client::UploadTarget::Terminal { terminal_id } => {
                                let escaped = crate::clipboard::shell_escape_path(&file.path);
                                self.paste_text_into_terminal(&terminal_id, &escaped);
                                self.show_toast(format!("Uploaded {} to terminal", file.file_name));
                            }
                            crate::client::UploadTarget::Composer { in_new_workspace } => {
                                let remote_path = std::path::PathBuf::from(&file.path);
                                if self.insert_composer_path(&remote_path, in_new_workspace) {
                                    if !in_new_workspace {
                                        self.active_view = ActiveView::Conversation;
                                    }
                                    self.focus_composer = true;
                                    self.cursor_to_end = true;
                                }
                                self.show_toast(format!("Uploaded {}", file.file_name));
                            }
                        },
                        Err(err) => {
                            let label = fallback_name.as_deref().unwrap_or("file");
                            self.show_toast(format!("Failed to upload {label}: {err}"));
                        }
                    }
                }
                DaemonEvent::DroppedLocalImagesRead {
                    images,
                    non_image_paths,
                    in_new_workspace,
                    in_report,
                } => {
                    let mut attached_imgs = 0usize;
                    for (raw, is_png) in images {
                        if self.attach_image_bytes(raw, is_png) {
                            attached_imgs += 1;
                        }
                    }
                    let mut attached_paths = 0usize;
                    if !in_report && !self.is_remote_host() {
                        for path in &non_image_paths {
                            if self.insert_composer_path(path, in_new_workspace) {
                                attached_paths += 1;
                            }
                        }
                    }
                    if attached_imgs > 0 || attached_paths > 0 {
                        if !in_new_workspace && !in_report {
                            self.active_view = ActiveView::Conversation;
                        }
                        if !in_report {
                            self.focus_composer = true;
                            self.cursor_to_end |= attached_paths > 0;
                        }
                        let img_label = plural(attached_imgs, "image");
                        let file_label = plural(attached_paths, "file");
                        self.show_toast(match (attached_imgs, attached_paths) {
                            (_, 0) => format!("Attached {img_label}"),
                            (0, _) => format!("Attached {file_label}"),
                            _ => format!("Attached {img_label} and {file_label}"),
                        });
                    }
                }
                DaemonEvent::ClipboardSyncReceived {
                    origin_id,
                    origin_label,
                    content_hash,
                    text,
                    byte_length,
                    sent_at_ms,
                } => {
                    let decision = self.clipboard_sync.evaluate_inbound(
                        crate::clipboard_sync::InboundClipboardUpdate {
                            origin_id,
                            origin_label,
                            content_hash,
                            text,
                            byte_length,
                            sent_at_ms,
                        },
                        &self.config.clipboard_sync,
                    );
                    match decision {
                        crate::clipboard_sync::InboundDecision::Apply {
                            text,
                            origin_label,
                            ..
                        } => {
                            ctx.copy_text(text.clone());
                            self.clipboard_sync_worker.write_remote_text(text);
                            self.changes.pane(crate::pane::Pane::Sidebar);
                            self.show_toast(format!("Clipboard synced from {origin_label}"));
                        }
                        crate::clipboard_sync::InboundDecision::SkipOversized { .. }
                        | crate::clipboard_sync::InboundDecision::SkipSensitive { .. } => {
                            self.changes.pane(crate::pane::Pane::Sidebar);
                        }
                        _ => {}
                    }
                }
                DaemonEvent::CheckoutStatus(status) => {
                    let cwd = status.cwd.clone();
                    self.checkout_status_requested.remove(&cwd);
                    self.checkout_statuses.insert(cwd.clone(), status);
                    if self.explorer.active_tab == ExplorerTab::Changes
                        && self.selected_directory() == Some(cwd.as_str())
                    {
                        self.sync_explorer_for_selected();
                    }
                }
                DaemonEvent::DiffLoaded { cwd, compare, epoch, files, error, complete } => {
                    if !self.explorer.takes_diff_answer(&cwd, &compare, epoch) {
                        continue;
                    }
                    // What was read before has the lines that these files still lack.
                    if !complete && !self.explorer.diff_files.is_empty() {
                        continue;
                    }
                    self.explorer.diff_resync_pending = false;
                    self.explorer.daemon_diff_answered = true;
                    if error.is_some() {
                        self.explorer.diff_subscribed = None;
                        self.explorer.committed_diff_files.clear();
                    } else if complete {
                        self.explorer.committed_diff_files = files
                            .iter()
                            .map(|f| (f.path.clone(), f.clone()))
                            .collect();
                    }
                    self.explorer.diff_loaded = complete;
                    self.explorer.current_cwd = cwd;
                    with_explorer_state(explorer::view_id(), |view| {
                        view.replace_files(&self.explorer.diff_files, &files);
                    });
                    self.explorer.diff_files = files;
                    self.explorer.diff_error = error;
                    self.explorer.rebuild_diff_index();
                }
                DaemonEvent::DiffListed { cwd, compare, epoch, mut files, incremental } => {
                    if !self.explorer.takes_diff_answer(&cwd, &compare, epoch) {
                        continue;
                    }
                    if incremental && self.explorer.diff_resync_pending {
                        continue;
                    }
                    if !incremental {
                        self.explorer.diff_resync_pending = false;
                    }
                    self.explorer.daemon_diff_answered = true;
                    self.explorer.current_cwd = cwd.clone();
                    self.explorer.diff_error = None;
                    with_explorer_state(explorer::view_id(), |view| {
                        view.replace_files(&self.explorer.diff_files, &files);
                    });
                    let mut prev_by_path: HashMap<String, ParsedDiffFile> =
                        std::mem::take(&mut self.explorer.diff_files)
                            .into_iter()
                            .map(|f| (f.path.clone(), f))
                            .collect();
                    let carry_hydrated = !self.explorer.diff_loaded;
                    let mut needs_full_resync = false;
                    for file in &mut files {
                        if file.is_binary {
                            continue;
                        }
                        if incremental && !file.is_loading() {
                            let source = self
                                .explorer
                                .committed_diff_files
                                .get(&file.path)
                                .or_else(|| prev_by_path.get(&file.path));
                            let expects_hunks = file.additions > 0 || file.deletions > 0;
                            if let Some(prev) = source
                                && !prev.is_loading()
                                && prev.additions == file.additions
                                && prev.deletions == file.deletions
                                && (prev.status.as_deref() == Some("too_large")
                                    || !prev.hunks.is_empty()
                                    || !expects_hunks)
                            {
                                file.hunks = prev.hunks.clone();
                                if prev.status.as_deref() == Some("too_large") {
                                    file.status = prev.status.clone();
                                }
                            } else if expects_hunks {
                                file.status = Some(ParsedDiffFile::LOADING.to_owned());
                                needs_full_resync = true;
                            }
                        } else if carry_hydrated
                            && file.is_loading()
                            && let Some(prev) = prev_by_path.remove(&file.path)
                            && !prev.is_loading()
                            && prev.additions == file.additions
                            && prev.deletions == file.deletions
                            && (!prev.hunks.is_empty() || prev.status.as_deref() == Some("too_large"))
                        {
                            // Preserve speculative local file hunks until daemon bodies overwrite them.
                            file.hunks = prev.hunks;
                            file.status = prev.status;
                        }
                    }
                    self.explorer.diff_files = files;
                    self.explorer.diff_loaded = false;
                    self.explorer.rebuild_diff_index();
                    if needs_full_resync && !self.explorer.diff_resync_pending {
                        let next_epoch = self.explorer.next_diff_epoch();
                        self.explorer.diff_resync_pending = true;
                        self.explorer.committed_diff_files.clear();
                        self.local_diff_pending_file = None;
                        self.send_cmd(UiCommand::FetchDiff {
                            cwd,
                            compare,
                            ignore_whitespace: self.config.hide_whitespace,
                            force: true,
                            epoch: next_epoch,
                        });
                    }
                }
                DaemonEvent::DiffBodies { cwd, compare, epoch, updates } => {
                    if !self.explorer.takes_diff_answer(&cwd, &compare, epoch) {
                        continue;
                    }
                    self.explorer.daemon_diff_answered = true;
                    for (path, hunks) in updates {
                        if let Some(&idx) = self.explorer.diff_index.get(&path)
                            && let Some(file) = self.explorer.diff_files.get_mut(idx)
                        {
                            file.hunks = hunks;
                            if file.is_loading() || file.status.as_deref() == Some("too_large") {
                                file.status = None;
                            }
                        }
                    }
                    self.explorer.diff_version = self.explorer.diff_version.wrapping_add(1);
                }
                DaemonEvent::DiffFinished { cwd, compare, epoch, omitted, error } => {
                    if !self.explorer.takes_diff_answer(&cwd, &compare, epoch) {
                        continue;
                    }
                    if error.is_none() && self.explorer.diff_resync_pending {
                        continue;
                    }
                    self.explorer.diff_resync_pending = false;
                    self.explorer.daemon_diff_answered = true;
                    self.explorer.current_cwd = cwd;
                    if error.is_some() {
                        self.explorer.diff_subscribed = None;
                        self.explorer.diff_files.clear();
                        self.explorer.diff_index.clear();
                        self.explorer.committed_diff_files.clear();
                    } else {
                        for file in &mut self.explorer.diff_files {
                            if file.is_loading() {
                                file.status = None;
                            }
                        }
                        for path in omitted {
                            if let Some(&idx) = self.explorer.diff_index.get(&path)
                                && let Some(file) = self.explorer.diff_files.get_mut(idx)
                            {
                                file.status = Some("too_large".to_owned());
                                file.hunks.clear();
                            }
                        }
                        self.explorer.committed_diff_files = self
                            .explorer
                            .diff_files
                            .iter()
                            .map(|f| (f.path.clone(), f.clone()))
                            .collect();
                    }
                    self.explorer.diff_loaded = true;
                    self.explorer.diff_error = error;
                    self.explorer.diff_version = self.explorer.diff_version.wrapping_add(1);
                }
                DaemonEvent::TerminalsListed { cwd, mut terminals } => {
                    if cwd.is_some() && cwd == self.terminal_tabs.cwd {
                        if let Some(workspace) = self.terminal_tabs.workspace.as_deref() {
                            let quick = crate::protocol::QuickTerminalTarget::new(workspace);
                            terminals.retain(|terminal| quick.allows_tab(&terminal.id));
                        }
                        self.terminal_tabs.entries = terminals;
                        let selected = self.terminal_tabs.selected.as_ref();
                        if selected.is_none_or(|id| !self.tab_terminals().any(|terminal| &terminal.id == id)) {
                            let first = self.tab_terminals().next().map(|t| t.id.clone());
                            self.terminal_tabs.selected = first;
                        }
                    }
                }
                DaemonEvent::TerminalsRefused { cwd, error } => {
                    if self.terminal_tabs.cwd.as_ref() == Some(&cwd) {
                        self.terminal_tabs.error = Some(error);
                    }
                }
                DaemonEvent::TerminalCreated { cwd, quick, result } => {
                    if let Some(quick) = &quick {
                        self.quick_terminal.created(quick, &result);
                    }
                    if self.terminal_tabs.cwd.as_deref() == Some(cwd.as_str())
                        && quick.as_ref().is_none_or(|target| {
                            self.terminal_tabs
                                .workspace
                                .as_deref()
                                .unwrap_or(cwd.as_str())
                                == target.workspace
                        })
                    {
                        if quick.is_none() {
                            self.terminal_tabs.creating = false;
                        }
                        match result {
                            Ok(terminal) => {
                                if quick.is_none() {
                                    self.terminal_tabs.selected = Some(terminal.id.clone());
                                    if let Some(pane_id) = self.pending_terminal_pane.take()
                                        && let Some(layout) = &mut self.split_layout
                                        && layout.pane_ids().contains(&pane_id)
                                    {
                                        layout.set_pane_content(
                                            pane_id,
                                            Some(PaneContent::terminal(
                                                Some(terminal.id.clone()),
                                                self.terminal_tabs.workspace.clone(),
                                            )),
                                        );
                                        layout.active_pane = pane_id;
                                        self.active_view = ActiveView::Conversation;
                                    }
                                }
                                if !self.terminal_tabs.entries.iter().any(|t| t.id == terminal.id) {
                                    self.terminal_tabs.entries.push(terminal);
                                }
                            }
                            Err(error) if quick.is_none() => {
                                self.pending_terminal_pane = None;
                                self.terminal_tabs.error = Some(error);
                            }
                            Err(error) if error == "terminal_id_in_use" => {
                                self.send_cmd(UiCommand::ListTerminals { cwd: Some(cwd) });
                            }
                            Err(_) => {}
                        }
                    }
                }
                DaemonEvent::TerminalClosed { terminal_id, success } => {
                    if success {
                        self.remove_terminal_tab(&terminal_id);
                    } else if self.terminal_tabs.entries.iter().any(|t| t.id == terminal_id) {
                        self.show_toast("Could not close the terminal");
                    }
                }
                DaemonEvent::TerminalFrame { generation, frame } => self.apply_terminal_frame(generation, frame),
                DaemonEvent::TerminalEnded { generation, error } => {
                    let slot = self.slot_for_terminal_generation(generation);
                    if let Some(slot) = slot {
                        let quick = slot == TerminalSlot::Quick;
                        let is_split = matches!(slot, TerminalSlot::SplitPane(_));
                        let dock = self.dock_for_slot_mut(slot);
                        #[cfg(tpui_ghostty)]
                        if !dock.ready {
                            // Nothing arrived, so the error takes the place of the empty screen.
                            dock.grid = None;
                        }
                        dock.ready = false;
                        let id = dock.observing.clone();
                        match error {
                            Some(error) if !quick || error != "Terminal not found" => {
                                dock.error = Some(error);
                            }
                            _ => {
                                if let Some(id) = id {
                                    self.remove_terminal_tab(&id);
                                }
                            }
                        }
                        if is_split {
                            self.changes.pane(crate::pane::Pane::Conversation);
                        }
                    }
                }

                DaemonEvent::PluginsListed(list) => {
                    self.gallery.files.scan(ctx, &list, crate::local_diff::is_local_daemon(&self.daemon_url));
                    self.gallery.revision = Default::default();
                    self.changes.pane(crate::pane::Pane::Conversation);
                    self.plugins = list;
                    for sub in std::mem::take(&mut self.aot_subs_lost) {
                        self.aot_subs.remove(&sub);
                    }
                }
                DaemonEvent::PluginCatalogLoaded(list) => {
                    self.plugin_catalog = list;
                    self.gallery.revision = Default::default();
                    self.changes.pane(crate::pane::Pane::Conversation);
                }
                DaemonEvent::PluginLogsLoaded { plugin_id, entries } => {
                    self.plugin_logs.insert(plugin_id, entries);
                }
                DaemonEvent::ProjectsListed(list) => {
                    self.projects.clear();
                    self.project_by_root.clear();
                    for prj in list {
                        let root = prj.project_root_path.trim_end_matches('/').to_owned();
                        if !root.is_empty() {
                            self.project_by_root.insert(root, prj.project_id.clone());
                        }
                        self.projects.insert(prj.project_id.clone(), prj);
                    }
                    // Apply custom project names to already-loaded agents.
                    for entry in self.agents.values_mut().chain(self.graph.archived.values_mut()) {
                        let cwd = entry.snapshot.cwd.trim_end_matches('/');
                        if let Some(pid) = self.project_by_root.get(cwd)
                            && let Some(prj) = self.projects.get(pid)
                        {
                            entry.project_label = prj.effective_name().to_owned();
                        }
                    }
                    self.graph.invalidate_projects();
                    self.sidebar_tree.mark_dirty();
                }
                DaemonEvent::ProjectUpsert(prj) => {
                    let pid = prj.project_id.clone();
                    self.project_by_root.retain(|_, existing| existing != &pid);
                    let root = prj.project_root_path.trim_end_matches('/').to_owned();
                    if !root.is_empty() {
                        self.project_by_root.insert(root.clone(), pid.clone());
                    }
                    let label = prj.effective_name().to_owned();
                    self.projects.insert(pid.clone(), prj);
                    if !root.is_empty() {
                        for entry in self.agents.values_mut().chain(self.graph.archived.values_mut()) {
                            if entry.snapshot.cwd.trim_end_matches('/') == root {
                                entry.project_label.clone_from(&label);
                            }
                        }
                    }
                    self.graph.invalidate_projects();
                    self.sidebar_tree.mark_dirty();
                }
                DaemonEvent::ProjectRemoved(project_id) => {
                    self.projects.remove(&project_id);
                    self.project_by_root.retain(|_, existing| existing != &project_id);
                    if let Some((old_uri, _)) = self.project_icons.remove(&project_id) {
                        ctx.forget_image(&old_uri);
                        self.project_icons_version = self.project_icons_version.wrapping_add(1);
                    }
                    self.project_icon_colors.remove(&project_id);
                    self.graph.invalidate_projects();
                    self.sidebar_tree.mark_dirty();
                }
                DaemonEvent::ProjectIconLoaded {
                    project_id,
                    mime_type,
                    bytes,
                    color,
                } => {
                    let ext = if mime_type.contains("svg") {
                        "svg"
                    } else if mime_type.contains("jpeg") || mime_type.contains("jpg") {
                        "jpg"
                    } else if mime_type.contains("webp") {
                        "webp"
                    } else {
                        "png"
                    };
                    self.project_icons_version = self.project_icons_version.wrapping_add(1);
                    let uri = format!(
                        "bytes://paseo-prj-icon-{project_id}-{}.{ext}",
                        self.project_icons_version
                    );
                    if let Some(color) = color {
                        self.project_icon_colors.insert(project_id.clone(), color);
                    } else {
                        self.project_icon_colors.remove(&project_id);
                    }
                    if let Some((old_uri, _)) = self.project_icons.insert(project_id, (uri, bytes)) {
                        ctx.forget_image(&old_uri);
                    }
                    self.graph.invalidate_projects();
                    self.sidebar_tree.mark_dirty();
                }
                DaemonEvent::ProjectIconCleared(project_id) => {
                    if let Some((old_uri, _)) = self.project_icons.remove(&project_id) {
                        ctx.forget_image(&old_uri);
                        self.project_icons_version = self.project_icons_version.wrapping_add(1);
                    }
                    self.project_icon_colors.remove(&project_id);
                    self.graph.invalidate_projects();
                    self.sidebar_tree.mark_dirty();
                }
                DaemonEvent::PluginRpcResponse {
                    plugin_id,
                    method,
                    refresh_usage,
                    output,
                } => {
                    self.handle_plugin_rpc_response(&plugin_id, &method, refresh_usage, output);
                }
                DaemonEvent::PluginRpcFailed {
                    plugin_id,
                    method,
                    refresh_usage,
                    reason,
                } => {
                    let reads_accounts =
                        plugin_id == "paseo-subscriptions" && method == "subscriptions.state";
                    if reads_accounts && refresh_usage {
                        if std::mem::take(&mut self.subscriptions_refreshing) {
                            self.subscriptions_revision =
                                self.subscriptions_revision.wrapping_add(1);
                        }
                        self.show_toast(format!("Could not refresh usage: {reason}"));
                    } else if reads_accounts {
                        // The accounts last read stay, and the next ping asks again.
                        log::warn!("could not read the subscription accounts: {reason}");
                        // Without any, the open page would only say that there are none.
                        if self.active_view == ActiveView::Subscriptions
                            && self.subscriptions.accounts.is_empty()
                        {
                            self.show_toast(format!("Could not load accounts: {reason}"));
                        }
                    } else if method == "stuck.purge" {
                        self.restore_purged(&reason);
                    } else if method == "stuck.list" {
                        self.cleanup.claude_scan_failed |= std::mem::take(&mut self.cleanup.scanning);
                        if self.active_view == ActiveView::Cleanup {
                            self.show_toast(format!("Could not scan the transcripts: {reason}"));
                        } else {
                            log::warn!("could not scan for stuck subagents: {reason}");
                        }
                    } else if method == "cleanup.missing_paths" {
                        // Older plugins lack it. The lists only leave out that a folder is missing.
                        log::info!("could not look for missing folders: {reason}");
                    } else if method == "settings.aliases.write" {
                        if self.aliases.saving.is_some() {
                            self.alias_not_saved(&reason);
                        } else {
                            self.show_toast(reason);
                        }
                    } else if method == "yolo.status" {
                        log::warn!("could not ask paseo-yolo for its state: {reason}");
                    } else if method == "yolo.disable" {
                        self.show_toast(format!("The paseo-yolo plugin is still on: {reason}"));
                    } else if plugin_id == crate::accounts::PLUGIN && method == "subscriptions.agents.account" {
                        self.account_changes.switching_agents.clear();
                        self.show_toast(format!("Account switch failed: {reason}"));
                        if matches!(self.connection, ConnectionState::Connected(_)) {
                            self.send_cmd(UiCommand::PluginRpc {
                                plugin_id: crate::accounts::PLUGIN.into(),
                                method: "subscriptions.state".into(),
                                input: json!({ "refreshUsage": false }),
                            });
                        }
                    } else if plugin_id == crate::accounts::PLUGIN {
                        self.account_answered(&method, Err(&reason));
                    } else if method == "settings.aliases.read" {
                        // Every connection asks for them, also where the plugin is not installed.
                        log::info!("could not read the aliases: {reason}");
                        if self.active_view == ActiveView::Aliases {
                            self.show_toast(format!("Could not load the aliases: {reason}"));
                        }
                        self.aliases.load_error = Some(reason);
                    } else {
                        self.show_toast(reason);
                    }
                }
                DaemonEvent::PluginSettingsChanged {
                    plugin_id,
                    settings_id,
                } => {
                    if plugin_id == "paseo-alias" && settings_id == "aliases" {
                        self.read_aliases();
                    }
                }
                DaemonEvent::PluginNotification(notification) => self.plugin_notification(notification),
                DaemonEvent::SchedulesListed(list) => {
                    self.schedules.items = list;
                    self.schedules.loaded = true;
                    self.schedules.loading = false;
                    self.schedules.error = None;
                    self.changes.pane(crate::pane::Pane::Composer);
                }
                DaemonEvent::SchedulesFailed(err) => {
                    self.schedules.loading = false;
                    self.schedules.error = Some(err);
                }
                DaemonEvent::ScheduleSaved(Ok(schedule)) => {
                    let matches_open = self.schedules.saving_seq.is_none()
                        || self
                            .schedules
                            .editor
                            .as_ref()
                            .is_some_and(|e| Some(e.save_seq) == self.schedules.saving_seq);
                    self.schedules.saving_seq = None;
                    if matches_open {
                        self.schedules.editor = None;
                    }
                    let existing = self.schedules.items.iter_mut().find(|s| s.id == schedule.id);
                    match existing {
                        Some(existing) => *existing = schedule,
                        None => self.schedules.items.push(schedule),
                    }
                    self.changes.pane(crate::pane::Pane::Composer);
                    self.show_toast("Schedule saved");
                }
                DaemonEvent::ScheduleSaved(Err(reason)) => {
                    let matches_open = self.schedules.saving_seq.is_none()
                        || self
                            .schedules
                            .editor
                            .as_ref()
                            .is_some_and(|e| Some(e.save_seq) == self.schedules.saving_seq);
                    self.schedules.saving_seq = None;
                    if matches_open && let Some(editor) = &mut self.schedules.editor {
                        editor.saving = false;
                        editor.error = Some(reason);
                    } else {
                        self.show_toast(reason);
                    }
                }
                DaemonEvent::ScheduleUpdated { schedule, runs } => {
                    let id = schedule.id.clone();
                    self.schedules.pending_actions.remove(&id);
                    if let Some(existing) = self.schedules.items.iter_mut().find(|s| s.id == id) {
                        *existing = schedule;
                    } else {
                        self.schedules.items.push(schedule);
                    }
                    if let Some(runs) = runs {
                        let entry = self.schedules.logs.entry(id).or_default();
                        entry.runs = runs;
                        entry.loaded = true;
                        entry.loading = false;
                        entry.error = None;
                    }
                    self.schedules.loaded = true;
                    self.schedules.error = None;
                    self.changes.pane(crate::pane::Pane::Composer);
                }
                DaemonEvent::ScheduleDeleted(id) => {
                    self.schedules.pending_actions.remove(&id);
                    self.schedules.items.retain(|s| s.id != id);
                    self.schedules.logs.remove(&id);
                    self.changes.pane(crate::pane::Pane::Composer);
                    self.show_toast("Schedule deleted");
                }
                DaemonEvent::ScheduleLogsLoaded { schedule_id, runs } => {
                    let entry = self.schedules.logs.entry(schedule_id).or_default();
                    entry.runs = runs;
                    entry.loaded = true;
                    entry.loading = false;
                    entry.error = None;
                }
                DaemonEvent::ScheduleLogsFailed {
                    schedule_id,
                    reason,
                } => {
                    let entry = self.schedules.logs.entry(schedule_id).or_default();
                    entry.loading = false;
                    entry.error = Some(reason);
                }
                DaemonEvent::ScheduleActionFailed {
                    schedule_id,
                    reason,
                } => {
                    self.schedules.pending_actions.remove(&schedule_id);
                    self.changes.pane(crate::pane::Pane::Composer);
                    self.show_toast(reason);
                }
                DaemonEvent::DictationAck {
                    dictation_id,
                    ack_seq,
                } => {
                    let acts = self.dictation.on_ack(&dictation_id, ack_seq);
                    self.apply_dictation_actions(ctx, acts);
                }
                DaemonEvent::DictationFinishAccepted {
                    dictation_id,
                    timeout_ms,
                } => {
                    self.dictation
                        .on_finish_accepted(&dictation_id, timeout_ms);
                }
                DaemonEvent::DictationPartial { dictation_id, text } => {
                    self.dictation.on_partial(&dictation_id, text);
                }
                DaemonEvent::DictationFinal { dictation_id, text } => {
                    if let Some(act) = self.dictation.on_final(&dictation_id, text) {
                        self.apply_dictation_actions(ctx, vec![act]);
                    }
                }
                DaemonEvent::DictationError {
                    dictation_id,
                    error,
                    retryable,
                } => {
                    self.dictation
                        .on_error(&dictation_id, error.clone(), retryable);
                    if !self.vibe.active {
                        self.show_toast(format!("Dictation: {error}"));
                    }
                }
                DaemonEvent::BrowserHostRegistered { label } => {
                    self.browser.registered_host_label = Some(label);
                }
                DaemonEvent::ErrorBanner(err) => {
                    self.show_toast(err);
                }
                DaemonEvent::MessageAnswered { client_message_id, queued, error } => {
                    let sent = self.unanswered.remove(&client_message_id);
                    match (sent, error) {
                        (Some(entry), Some(error)) => {
                            self.take_back(
                                &client_message_id,
                                &entry.agent_id,
                                entry.draft,
                                entry.previous_status,
                            );
                            self.show_toast(format!("Message not sent: {error}"));
                        }
                        (Some(entry), None) if queued => {
                            self.unsend_row(&entry.agent_id, &client_message_id);
                        }
                        _ => {}
                    }
                }
                DaemonEvent::AgentControlAnswered { request_id, error, notice } => {
                    self.finish_control_request(&request_id, error, notice);
                }
                DaemonEvent::ProviderSwitchAnswered {
                    client_message_id,
                    queued,
                    committed,
                    error,
                } => {
                    let sent = self.unanswered.remove(&client_message_id);
                    if let Some(entry) = sent {
                        self.in_flight_switches.remove(&entry.agent_id);
                        if let Some(error) = error {
                            self.take_back(
                                &client_message_id,
                                &entry.agent_id,
                                entry.draft,
                                (!committed).then_some(entry.previous_status).flatten(),
                            );
                            if !committed
                                && let Some(sw) = entry.provider_switch
                            {
                                self.staged_switches.entry(entry.agent_id).or_insert(sw);
                            }
                            self.show_toast(format!("Switch failed: {error}"));
                        } else if queued {
                            self.unsend_row(&entry.agent_id, &client_message_id);
                        }
                    }
                }
            }
            if let Some((before, id)) = updated {
                self.note_agent_update(&id, before);
            }
            if batch_iter.len() == 0
                && (processed >= max_events || budget_start.elapsed() >= max_budget)
            {
                if !rx.is_empty() {
                    ctx.request_repaint();
                }
                break;
            }
            next = batch_iter.next().or_else(|| rx.try_recv().ok());
        }

        if budget_snapshot {
            self.check_agent_budgets(self.agents.keys().cloned().collect::<Vec<_>>());
        } else if !budget_updates.is_empty() {
            self.check_agent_budgets(budget_updates);
        }
        if agents_dirty {
            self.rebuild_sorted_agents();
            self.reopen_working_tabs();
            workspaces_dirty = true;
            if self.use_builtin_cleanup()
                && !self.cleanup_initial_scanned
                && !self.agents.is_empty()
            {
                self.cleanup_initial_scanned = true;
                if self.active_view == ActiveView::Cleanup {
                    self.trigger_cleanup_scan();
                } else {
                    self.trigger_claude_cleanup_scan();
                }
            }
        }
        if workspaces_dirty {
            self.rebuild_sorted_workspaces();
            if restored && let Some(workspace_id) = self.open_when_back.take() {
                self.select_workspace(workspace_id);
            }
            // Sync selected_workspace_id from selected_agent_id if needed.
            if self.selected_workspace_id.is_none()
                && let Some(ref aid) = self.selected_agent_id
                && let Some(ws_id) = self
                    .agents
                    .get(aid)
                    .and_then(|a| a.snapshot.workspace_id.clone())
            {
                self.selected_workspace_id = Some(ws_id);
            }
        }
        if listed {
            match std::mem::replace(&mut self.on_agents, OnAgents::Nothing) {
                OnAgents::OpenFirst => self.open_first_later = !self.open_first(),
                OnAgents::RestoreView => self.load_restored_view(),
                OnAgents::Nothing => {}
            }
        } else if workspaces_listed && std::mem::take(&mut self.open_first_later) {
            self.open_first();
        }
        if warm {
            self.queue_timelines();
        }
        true
    }

    /// Opens the first workspace or agent, unless something is open. False if there is none yet.
    fn open_first(&mut self) -> bool {
        if self.selected_agent_id.is_some()
            || self.selected_workspace_id.is_some()
            || self.active_view != ActiveView::Conversation
        {
            return true;
        }
        if let Some(first) = self.sorted_workspace_ids.first().cloned() {
            self.select_workspace(first);
        } else if let Some(first) = self.listed_agent_ids.first().cloned() {
            self.select_agent(first);
        } else {
            return false;
        }
        true
    }

    /// Fetches data for the restored view once agents are known.
    fn load_restored_view(&mut self) {
        let view = self.active_view;
        for id in self.open_tabs.clone() {
            if !self.agents.contains_key(&id) {
                self.forget_tab(&id);
            }
        }
        // The list ends after the 200 latest agents. An older one can return to it, still closed.
        if self.closed_tabs.len() > MAX_CLOSED_TABS {
            self.closed_tabs.retain(|id| self.agents.contains_key(id));
        }
        self.reopen_working_tabs();
        // The agent snapshot can arrive before the workspace snapshot.
        self.tab_order.retain(|_, ids| {
            ids.retain(|id| self.agents.contains_key(id));
            !ids.is_empty()
        });
        self.tab_groups.prune(|id| self.agents.contains_key(id));
        self.broadcast.prune(|id| self.agents.contains_key(id));
        if let Some(mut layout) = self.split_layout.take() {
            if layout.prune(|id| self.agents.contains_key(id)) {
                let visible = layout.visible_agents();
                self.split_layout = Some(layout);
                for id in visible {
                    if !self
                        .timelines
                        .get(&id)
                        .is_some_and(|tl| tl.fetching || (tl.loaded && tl.current))
                    {
                        self.fetch_timeline(&id);
                    }
                }
            }
        }
        self.sync_explorer_after_agent_selection();
        self.open_view(view);
        self.subscribe_timelines();
    }

    fn refresh_subscriptions(&mut self) {
        if self.use_builtin_subscriptions() && self.has_plugin("paseo-subscriptions") {
            self.subscriptions_asked = Some(Instant::now());
            self.send_cmd(UiCommand::PluginRpc {
                plugin_id: "paseo-subscriptions".into(),
                method: "subscriptions.state".into(),
                input: json!({ "refreshUsage": false }),
            });
        }
    }

    pub fn refresh_subscriptions_usage(&mut self) {
        if self.subscriptions_refreshing
            || !matches!(self.connection, ConnectionState::Connected(_))
        {
            return;
        }
        self.subscriptions_refreshing = true;
        self.subscriptions_revision = self.subscriptions_revision.wrapping_add(1);
        self.send_cmd(UiCommand::PluginRpc {
            plugin_id: "paseo-subscriptions".into(),
            method: "subscriptions.state".into(),
            input: json!({ "refreshUsage": true }),
        });
    }

    pub(crate) fn handle_plugin_rpc_response(
        &mut self,
        plugin_id: &str,
        method: &str,
        refresh_usage: bool,
        output: serde_json::Value,
    ) {
        self.aot_feed.answered = true;
        self.plugin_rpc_cache
            .insert(method.to_owned(), output.clone());
        if let Some(rest) = method.strip_prefix("settings.")
            && let Some(sid) = rest
                .strip_suffix(".read")
                .or_else(|| rest.strip_suffix(".write"))
            && let Some(values) = output.get("values").cloned()
        {
            let rev = output
                .get("revision")
                .and_then(|v| v.as_str())
                .unwrap_or("1")
                .to_owned();
            self.plugin_settings_cache
                .insert(sid.to_owned(), (rev, values));
        }
        match (plugin_id, method) {
            ("sortie", "sessions.list") => {
                let workspace = output.pointer("/workspace/id").and_then(serde_json::Value::as_str);
                if workspace.is_some() && workspace == self.explorer_workspace_id()
                    && output.get("pending").and_then(serde_json::Value::as_bool) == Some(false)
                {
                    self.sortie_running = output.pointer("/snapshot/sessions")
                        .and_then(serde_json::Value::as_array)
                        .map(|sessions| {
                            let running = sessions.iter().filter(|session| {
                                session.get("machine").and_then(serde_json::Value::as_str) == Some("running")
                            }).count();
                            (workspace.unwrap_or_default().to_owned(), running)
                        });
                    self.changes.pane(crate::pane::Pane::Composer);
                }
            }
            ("paseo-subscriptions", "subscriptions.state") => {
                // Skip overwriting optimistic account edits with a stale background poll
                // that was in flight while an account mutation was submitted.
                if self.account_changes.in_flight_mutations == 0
                    && let Ok(view) = serde_json::from_value::<SubscriptionsStateView>(output)
                {
                    self.subscriptions = view;
                    self.accounts_read();
                    self.subscriptions_revision = self.subscriptions_revision.wrapping_add(1);
                }
                if refresh_usage && std::mem::take(&mut self.subscriptions_refreshing) {
                    self.subscriptions_revision = self.subscriptions_revision.wrapping_add(1);
                    self.show_toast("Usage refreshed");
                }
            }
            ("paseo-subscriptions", "subscriptions.agents.account") => {
                self.account_changes.switching_agents.clear();
                if let Some(failed) = output
                    .get("failed")
                    .and_then(serde_json::Value::as_array)
                    .filter(|arr| !arr.is_empty())
                {
                    let detail = failed
                        .first()
                        .and_then(|item| item.get("error").and_then(serde_json::Value::as_str))
                        .unwrap_or("account reload failed");
                    self.show_toast(format!("Account switch failed: {detail}"));
                } else if let Some(continued_id) = output
                    .pointer("/continuedIn/agentId")
                    .and_then(serde_json::Value::as_str)
                {
                    self.show_toast(format!("Account switched (continued in chat {continued_id})"));
                } else if output
                    .get("deferred")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|arr| !arr.is_empty())
                {
                    self.show_toast("Account switch will apply after the running turn ends");
                }
                self.send_cmd(UiCommand::PluginRpc {
                    plugin_id: "paseo-subscriptions".into(),
                    method: "subscriptions.state".into(),
                    input: json!({ "refreshUsage": false }),
                });
            }
            ("paseo-subscriptions", _) => {
                self.account_answered(method, Ok(&output));
                // After any mutation RPC, refresh subscriptions state so UI stays exact.
                self.send_cmd(UiCommand::PluginRpc {
                    plugin_id: "paseo-subscriptions".into(),
                    method: "subscriptions.state".into(),
                    input: json!({ "refreshUsage": false }),
                });
            }
            ("paseo-alias", "settings.aliases.read") | ("paseo-alias", "settings.aliases.write") => {
                let is_write = method == "settings.aliases.write";
                let status = output.get("status").and_then(serde_json::Value::as_str).unwrap_or_default();
                let reason = output.get("error").and_then(serde_json::Value::as_str).unwrap_or("the plugin gave no reason");
                match (is_write, status) {
                    (true, "conflict") => {
                        self.alias_not_saved("the aliases changed in the meantime. Check the list and try again.");
                        self.read_aliases();
                        return;
                    }
                    (true, "invalid") => return self.alias_not_saved(reason),
                    (true, _) => {
                        if let (Some(_), Some(change)) = (self.aliases.unsent.take(), &self.aliases.saving) {
                            let done = if change.text.is_some() { "Saved" } else { "Removed" };
                            self.show_toast(format!("{done} /{}", change.name));
                        }
                        if let Some(AliasChange { name, text: Some(text) }) = self.aliases.saving.take()
                            && name == self.aliases.new_name.trim().trim_start_matches('/')
                            && text == self.aliases.new_expansion.trim()
                        {
                            self.aliases.new_name.clear();
                            self.aliases.new_expansion.clear();
                        }
                    }
                    (false, "invalid") => {
                        self.aliases.load_error = Some(reason.to_owned());
                        return;
                    }
                    (false, _) => self.aliases.load_error = None,
                }
                if let Some(rev) = output.get("revision").and_then(|v| v.as_str()) {
                    self.aliases.revision = rev.to_owned();
                }
                if let Some(map_val) = output
                    .get("values")
                    .and_then(|v| v.get("aliases"))
                    .cloned()
                    && let Ok(map) = serde_json::from_value::<BTreeMap<String, String>>(map_val)
                {
                    self.aliases.aliases = map;
                }
            }
            ("paseo-cleanup", "stuck.list") => {
                self.cleanup.scanning = false;
                self.cleanup.claude_scan_failed = !output.is_object();
                if let Some(arr) = output.get("agents").cloned()
                    && let Ok(agents) = serde_json::from_value::<Vec<StuckAgent>>(arr)
                {
                    for agent in &agents {
                        self.ensure_provider_subagents_listed(&agent.agent_id);
                    }
                    self.cleanup.stuck_agents = agents;
                }
                self.cleanup.unresolved = output
                    .get("unresolved")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
            }
            ("paseo-cleanup", "stuck.purge") => {
                let count = output
                    .get("purged")
                    .and_then(|v| v.as_array())
                    .map_or(0, Vec::len);
                let purged = self.cleanup.purging.take();
                self.cleanup.error = None;
                self.cleanup.last_message = None;
                if count == 0 {
                    self.cleanup.error = Some("No subagent was ended. It may have finished by itself. Rescan to check.".to_owned());
                    return;
                }
                let ended = format!("Ended {}.", plural(count, "subagent"));
                // A reload would interrupt a turn that runs.
                let agent = purged.filter(|agent| self.agents.contains_key(&agent.agent_id));
                let runs = |agent: &StuckAgent| {
                    agent.running || self.agents.get(&agent.agent_id).is_some_and(|entry| entry.snapshot.is_running())
                };
                match agent {
                    Some(agent) if !runs(&agent) => {
                        self.send_cmd(UiCommand::PluginReloadAgent {
                            plugin_id: "paseo-cleanup".into(),
                            agent_id: agent.agent_id,
                            call: Self::CLEANUP_RELOAD,
                        });
                        self.cleanup.last_message = Some(ended);
                    }
                    Some(_) => {
                        self.cleanup.last_message =
                            Some(format!("{ended} The agent is running, so its list changes at its next reload."));
                    }
                    None => self.cleanup.last_message = Some(ended),
                }
            }
            ("paseo-cleanup", "cleanup.missing_paths") => {
                let missing = output.get("missing").cloned().unwrap_or_default();
                self.cleanup.missing_paths = serde_json::from_value(missing).unwrap_or_default();
                self.cleanup.stale.0 = Default::default();
            }
            ("paseo-yolo", "yolo.status" | "yolo.disable") => {
                self.yolo_plugin = serde_json::from_value(output).ok();
            }
            ("paseo-daybreak", "daybreak.toggle") => {
                self.show_toast("Daybreak updated");
            }
            _ => {}
        }
    }

    /// Whether lists show subagents on their own. Below a workspace that takes its agents as well.
    pub fn lists_subagents(&self) -> bool {
        self.config.list_subagents
            && (self.config.sidebar_show_agents || self.workspaces.is_empty())
    }

    /// The status of an agent, with that of the subagents it stands for in the lists.
    pub fn agent_status(&self, id: &str) -> AgentStatus {
        let own = self
            .agents
            .get(id)
            .map_or(AgentStatus::Idle, |a| a.snapshot.agent_status());
        let with_paseo = if self.lists_subagents() {
            own
        } else {
            self.subagents.status(id, own)
        };
        crate::subagents::provider_status(with_paseo, self.provider_subagents_of(id))
    }

    /// The agent under which lists show `id`: itself, or the one it is a subagent of.
    pub fn listed_agent<'a>(&'a self, id: &'a str) -> &'a str {
        if self.lists_subagents() || self.pinned_ids.contains(id) {
            return id;
        }
        self.subagents.owner(id).unwrap_or(id)
    }

    /// Whether the lists leave out a subagent that no agent stands for. A search finds it, and a
    /// question it asks brings it back.
    fn is_left_out(&self, id: &str) -> bool {
        self.subagents.is_orphan(id)
            && !self.lists_subagents()
            && !self.pinned_ids.contains(id)
            && self.agent_status(id) != AgentStatus::NeedsInput
    }

    pub fn stop_agent(&mut self, agent_id: String) {
        self.arena.on_agent_stopped(&agent_id, "The agent was stopped.");
        self.spydr.on_agent_stopped(&agent_id, "The agent was stopped.");
        crate::motion::agent_stopped(&agent_id);
        let title = self.agents.get(&agent_id).map(|agent| agent.snapshot.display_title());
        let notice = title.map_or_else(|| "Stopping the agent".to_owned(), |title| format!("Stopping “{title}”"));
        self.send_cmd(UiCommand::CancelAgent { agent_id });
        self.show_toast(notice);
    }

    /// Seconds since the last observed activity for a running agent (snapshot update or timeline
    /// event), or `None` if the agent is not running or is waiting for user approval.
    pub fn agent_quiet_secs(&self, agent_id: &str, now_secs: i64) -> Option<i64> {
        let entry = self.agents.get(agent_id)?;
        if !entry.snapshot.is_running() || entry.snapshot.has_pending_permissions() {
            return None;
        }
        let tl = self.timelines.get(agent_id);
        let last_row_secs = tl.and_then(|t| t.rows.last().and_then(|r| r.ts_secs));
        let last_stream_secs = tl.and_then(|t| t.last_activity_secs);
        let latest = [entry.updated_secs, last_row_secs, last_stream_secs]
            .into_iter()
            .flatten()
            .max()?;
        Some(now_secs.saturating_sub(latest).max(0))
    }

    fn next_control_request_id(&mut self, prefix: &str) -> String {
        self.next_control_seq = self.next_control_seq.wrapping_add(1);
        format!("{prefix}-ctrl-{}", self.next_control_seq)
    }

    fn mark_agent_controls_changed(&mut self, agent_id: &str, workspace: Option<&str>) {
        self.changes.listed(agent_id, workspace);
        self.changes.pane(crate::pane::Pane::Composer);
        self.changes.pane(crate::pane::Pane::Tabs);
    }

    pub fn request_set_model(&mut self, agent_id: &str, model_id: Option<String>) {
        let request_id = self.next_control_request_id("model");
        // Preserve the daemon-confirmed baseline from any earlier in-flight request so chained
        // double-failures never revert to an unconfirmed intermediate model.
        let inherited_previous = self
            .pending_control_requests
            .values()
            .filter(|p| p.agent_id == agent_id)
            .find_map(|p| match &p.change {
                PendingControlChange::Model { previous, .. } => Some(previous.clone()),
                _ => None,
            });
        let info = self.agents.get_mut(agent_id).map(|entry| {
            let prev = inherited_previous.unwrap_or_else(|| entry.snapshot.model.clone());
            let ws = entry.snapshot.workspace_id.clone();
            let provider = entry.snapshot.provider.clone();
            entry.snapshot.model = model_id.clone();
            (prev, ws, provider)
        });
        let expected_provider = info.as_ref().map(|(_, _, p)| p.clone());
        if let Some((previous, workspace, _)) = info {
            self.pending_control_requests.insert(
                request_id.clone(),
                PendingControlRequest {
                    agent_id: agent_id.to_owned(),
                    change: PendingControlChange::Model {
                        previous,
                        requested: model_id.clone(),
                    },
                    sent_at: Instant::now(),
                },
            );
            self.mark_agent_controls_changed(agent_id, workspace.as_deref());
        }
        self.send_cmd(UiCommand::SetModel {
            request_id,
            agent_id: agent_id.to_owned(),
            model_id,
            expected_provider,
        });
    }

    pub fn request_set_mode(&mut self, agent_id: &str, mode_id: String) {
        let request_id = self.next_control_request_id("mode");
        let inherited_previous = self
            .pending_control_requests
            .values()
            .filter(|p| p.agent_id == agent_id)
            .find_map(|p| match &p.change {
                PendingControlChange::Mode { previous, .. } => Some(previous.clone()),
                _ => None,
            });
        let info = self.agents.get_mut(agent_id).map(|entry| {
            let prev = inherited_previous.unwrap_or_else(|| entry.snapshot.current_mode_id.clone());
            let ws = entry.snapshot.workspace_id.clone();
            let provider = entry.snapshot.provider.clone();
            entry.snapshot.current_mode_id = Some(mode_id.clone());
            (prev, ws, provider)
        });
        let expected_provider = info.as_ref().map(|(_, _, p)| p.clone());
        if let Some((previous, workspace, _)) = info {
            self.pending_control_requests.insert(
                request_id.clone(),
                PendingControlRequest {
                    agent_id: agent_id.to_owned(),
                    change: PendingControlChange::Mode {
                        previous,
                        requested: mode_id.clone(),
                    },
                    sent_at: Instant::now(),
                },
            );
            self.mark_agent_controls_changed(agent_id, workspace.as_deref());
        }
        self.send_cmd(UiCommand::SetMode {
            request_id,
            agent_id: agent_id.to_owned(),
            mode_id,
            expected_provider,
        });
    }

    pub fn request_set_thinking(&mut self, agent_id: &str, thinking_option_id: Option<String>) {
        let request_id = self.next_control_request_id("think");
        let inherited_previous = self
            .pending_control_requests
            .values()
            .filter(|p| p.agent_id == agent_id)
            .find_map(|p| match &p.change {
                PendingControlChange::Thinking {
                    previous,
                    previous_effective,
                    ..
                } => Some((previous.clone(), previous_effective.clone())),
                _ => None,
            });
        let info = self.agents.get_mut(agent_id).map(|entry| {
            let (prev, prev_eff) = inherited_previous.unwrap_or_else(|| {
                (
                    entry.snapshot.thinking_option_id.clone(),
                    entry.snapshot.effective_thinking_option_id.clone(),
                )
            });
            let ws = entry.snapshot.workspace_id.clone();
            let provider = entry.snapshot.provider.clone();
            entry.snapshot.thinking_option_id = thinking_option_id.clone();
            entry.snapshot.effective_thinking_option_id = thinking_option_id.clone();
            (prev, prev_eff, ws, provider)
        });
        let expected_provider = info.as_ref().map(|(_, _, _, p)| p.clone());
        if let Some((previous, previous_effective, workspace, _)) = info {
            self.pending_control_requests.insert(
                request_id.clone(),
                PendingControlRequest {
                    agent_id: agent_id.to_owned(),
                    change: PendingControlChange::Thinking {
                        previous,
                        previous_effective,
                        requested: thinking_option_id.clone(),
                    },
                    sent_at: Instant::now(),
                },
            );
            self.mark_agent_controls_changed(agent_id, workspace.as_deref());
        }
        self.send_cmd(UiCommand::SetThinking {
            request_id,
            agent_id: agent_id.to_owned(),
            thinking_option_id,
            expected_provider,
        });
    }

    /// Expires control requests that received no daemon reply within [`CONTROL_REQUEST_TIMEOUT`],
    /// reverting optimistic UI state and returning the wait until the next pending deadline.
    pub fn expire_timed_out_control_requests(&mut self, now: Instant) -> Option<Duration> {
        if self.pending_control_requests.is_empty() {
            return None;
        }
        let mut expired = Vec::new();
        let mut next_wait: Option<Duration> = None;
        for (request_id, pending) in &self.pending_control_requests {
            let elapsed = now.saturating_duration_since(pending.sent_at);
            if elapsed >= CONTROL_REQUEST_TIMEOUT {
                expired.push(request_id.clone());
            } else {
                let remaining = CONTROL_REQUEST_TIMEOUT - elapsed;
                next_wait = Some(next_wait.map_or(remaining, |cur| cur.min(remaining)));
            }
        }
        for request_id in expired {
            self.finish_control_request(
                &request_id,
                Some("daemon did not respond in time".to_owned()),
                None,
            );
        }
        next_wait
    }

    fn finish_control_request(
        &mut self,
        request_id: &str,
        error: Option<String>,
        notice: Option<String>,
    ) {
        let Some(pending) = self.pending_control_requests.remove(request_id) else {
            return;
        };
        if let Some(error) = error {
            let label = pending.change.label();
            let workspace = self.agents.get_mut(&pending.agent_id).map(|entry| {
                // Only revert if the optimistic value is still what was requested, so a newer
                // user choice or newer daemon snapshot is never overwritten by a late failure.
                match pending.change {
                    PendingControlChange::Model { previous, requested } => {
                        if entry.snapshot.model == requested {
                            entry.snapshot.model = previous;
                        }
                    }
                    PendingControlChange::Mode { previous, requested } => {
                        if entry.snapshot.current_mode_id.as_deref() == Some(requested.as_str()) {
                            entry.snapshot.current_mode_id = previous;
                        }
                    }
                    PendingControlChange::Thinking {
                        previous,
                        previous_effective,
                        requested,
                    } => {
                        if entry.snapshot.thinking_option_id == requested {
                            entry.snapshot.thinking_option_id = previous;
                            entry.snapshot.effective_thinking_option_id = previous_effective;
                        }
                    }
                }
                entry.snapshot.workspace_id.clone()
            });
            if let Some(workspace) = workspace {
                self.mark_agent_controls_changed(&pending.agent_id, workspace.as_deref());
            }
            self.show_toast(format!("Failed to change {label}: {error}"));
        } else if let Some(notice) = notice
            && !notice.trim().is_empty()
        {
            self.show_toast(notice);
        }
    }

    pub fn refresh_agent_budgets(&mut self) {
        self.budget_notices = Default::default();
        if self.config.budgets.enabled() {
            self.check_agent_budgets(self.agents.keys().cloned().collect::<Vec<_>>());
        }
    }

    fn check_agent_budgets(&mut self, ids: impl IntoIterator<Item = String>) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            return;
        }
        let mut notices = Vec::new();
        for id in ids {
            let Some(agent) = self.agents.get(&id).map(|entry| &entry.snapshot) else {
                self.budget_notices.remove(&id);
                continue;
            };
            let action = self.budget_notices.observe(self.config.budgets, agent);
            if let Some(label) = action.notify.or(action.cancel.then_some("Budget reached")) {
                let suffix = if action.cancel { " · Stop requested" } else { "" };
                notices.push(format!("{label} for {}{suffix}", agent.display_title()));
            }
            if action.cancel {
                self.arena.on_agent_stopped(&id, "The agent reached its budget.");
                self.spydr.on_agent_stopped(&id, "The agent reached its budget.");
                crate::motion::agent_stopped(&id);
                self.send_cmd(UiCommand::CancelAgent { agent_id: id });
            }
        }
        if notices.len() > 1 {
            self.show_toast(format!("Usage budgets reached for {} agents", notices.len()));
        } else if let Some(notice) = notices.pop() {
            self.show_toast(notice);
        }
    }

    pub fn can_detach_subagent(&self, agent_id: &str) -> bool {
        matches!(&self.connection, ConnectionState::Connected(info) if info.features.agent_detach)
            && self.subagents.owner(agent_id).is_some()
            && !self.pending_detaches.contains(agent_id)
    }

    pub fn detach_subagent(&mut self, agent_id: String) {
        if !self.can_detach_subagent(&agent_id) {
            return;
        }
        if self.client.as_ref().is_some_and(|client| {
            client.cmd_tx.send(UiCommand::DetachAgent(agent_id.clone())).is_ok()
        }) {
            self.pending_detaches.insert(agent_id);
        } else {
            self.show_toast("Could not detach the subagent: the daemon is not connected");
        }
    }

    /// Clears an agent's self-reported progress indicator locally and on the daemon.
    pub fn clear_agent_progress(&mut self, agent_id: &str) {
        let workspace = self.agents.get_mut(agent_id).and_then(|entry| {
            entry
                .snapshot
                .metadata
                .remove(crate::protocol::AGENT_PROGRESS_METADATA_KEY);
            entry.snapshot.workspace_id.clone()
        });
        self.changes.listed(agent_id, workspace.as_deref());
        self.changes.pane(crate::pane::Pane::Composer);
        if let Some(client) = &self.client {
            let _ = client.cmd_tx.send(UiCommand::UpdateAgentMetadata {
                agent_id: agent_id.to_owned(),
                patch: serde_json::json!({ crate::protocol::AGENT_PROGRESS_METADATA_KEY: null }),
            });
        }
    }

    /// Archives an agent. The daemon does the same to its subagents in that workspace, and the ones
    /// in other workspaces stand on their own from then on.
    pub fn archive_agent(&mut self, agent_id: String) {
        let label = if self.subagents.owner(&agent_id).is_some() { "subagent" } else { "agent" };
        self.request_archives(vec![ArchiveTarget::Agent(agent_id)], label);
    }

    fn remove_archived_agent(&mut self, agent_id: &str) {
        let page = self.active_view;
        let had_selection = self.selected_agent_id.is_some();
        let parent_for_redirect = self
            .agents
            .get(agent_id)
            .and_then(|a| crate::subagents::parent_id(&a.snapshot))
            .map(ToOwned::to_owned);
        let ws_for_redirect = self
            .agents
            .get(agent_id)
            .and_then(|a| a.snapshot.workspace_id.clone());
        let mut gone = vec![agent_id.to_owned()];
        while let Some(id) = gone.pop() {
            let workspace = |id: &String| self.agents.get(id)?.snapshot.workspace_id.as_deref();
            let goes_too = |child: &&String| {
                let (own, its) = (workspace(&id), workspace(child));
                self.subagents.owner(child).is_some() && (own.is_none() || its.is_none() || own == its)
            };
            gone.extend(self.subagents.of(&id).iter().filter(goes_too).cloned());
            if let Some(mut entry) = self.agents.remove(&id) {
                entry
                    .snapshot
                    .archived_at
                    .get_or_insert_with(|| jiff::Timestamp::now().to_string());
                self.graph.add_archived([entry]);
            }
            self.staged_switches.remove(&id);
            self.cancelling_closed_tabs.remove(&id);
            self.yolo_approved.retain(|(aid, _)| aid != &id);
            self.close_tab(&id);
            self.closed_tabs.remove(&id);
            self.timelines.remove(&id);
            self.evict_cached_timeline(&id);
        }
        self.rebuild_sorted_agents();
        self.rebuild_sorted_workspaces();
        if had_selection && self.selected_agent_id.is_none() {
            let is_open = |id: &String| self.agents.contains_key(id) && !self.closed_tabs.contains(id);
            if let Some(parent) = parent_for_redirect.filter(is_open) {
                self.select_agent(parent);
            } else if let Some(ws_id) = ws_for_redirect
                && let Some(next) = self.agents_in(&ws_id).iter().find(|id| !self.closed_tabs.contains(*id)).cloned()
            {
                self.select_agent(next);
            }
        }
        self.stay_on(page);
    }

    /// Says that something was archived, and counts what was archived right before it. Returns the number.
    fn tell_archived(&mut self, what: &'static str) -> usize {
        const TOGETHER: Duration = Duration::from_secs(1);
        let before = self.last_archived.take().filter(|last| last.0 == what && last.1.elapsed() < TOGETHER);
        let count = before.map_or(0, |last| last.2) + 1;
        self.last_archived = Some((what, Instant::now(), count));
        self.show_toast(match count {
            1 => format!("{what} archived"),
            _ => format!("{count} {}s archived", what.to_lowercase()),
        });
        count
    }

    /// Returns to the page on which something was archived, once what was selected gave way to another.
    fn stay_on(&mut self, page: ActiveView) {
        if page != ActiveView::Conversation {
            self.active_view = page;
        }
    }

    /// Whether subagent `id` and all that it started are done, so that archiving it stops no work.
    fn is_finished_subagent(&self, id: &str) -> bool {
        if self
            .pending_archives
            .contains(&ArchiveTarget::Agent(id.to_owned()))
        {
            return false;
        }
        // Mutual-parent cycles have no owner, preventing infinite loops.
        let mut below = self
            .subagents
            .of(id)
            .iter()
            .filter(|c| self.subagents.owner(c).is_some());
        self.agents
            .get(id)
            .is_some_and(|a| a.snapshot.is_finished())
            && below.all(|child| self.is_finished_subagent(child))
    }

    fn finished_provider_subagents<'a>(
        &'a self,
        parent_id: &'a str,
    ) -> impl Iterator<Item = &'a ProviderSubagentDescriptor> {
        self.provider_subagents_of(parent_id)
            .iter()
            .filter(move |subagent| {
                subagent.is_finished()
                    && !self
                        .pending_archives
                        .contains(&ArchiveTarget::ProviderSubagent {
                            parent_agent_id: parent_id.to_owned(),
                            subagent_id: subagent.id.clone(),
                        })
            })
    }

    pub fn is_archiving_subagent(&self, id: &str, provider_parent: Option<&str>) -> bool {
        self.pending_archives.iter().any(|target| match target {
            ArchiveTarget::Agent(agent_id) => provider_parent.is_none() && agent_id == id,
            ArchiveTarget::ProviderSubagent { parent_agent_id, subagent_id } => {
                provider_parent == Some(parent_agent_id.as_str()) && subagent_id == id
            }
        })
    }

    /// Whether there are finished subagents eligible for a new archive request.
    pub fn has_finished_subagents(&self, parent_id: &str) -> bool {
        self.subagents
            .of(parent_id)
            .iter()
            .any(|id| self.is_finished_subagent(id))
            || self.finished_provider_subagents(parent_id).next().is_some()
    }

    pub fn archive_finished_subagents(&mut self, parent_id: &str) {
        let agents = self
            .subagents
            .of(parent_id)
            .iter()
            .filter(|id| self.is_finished_subagent(id))
            .cloned()
            .map(ArchiveTarget::Agent);
        let provider = self.finished_provider_subagents(parent_id).map(|subagent| {
            ArchiveTarget::ProviderSubagent {
                parent_agent_id: parent_id.to_owned(),
                subagent_id: subagent.id.clone(),
            }
        });
        self.request_archives(agents.chain(provider).collect(), "subagent");
    }

    fn request_archives(&mut self, mut targets: Vec<ArchiveTarget>, label: &'static str) {
        targets.retain(|target| !self.pending_archives.contains(target));
        if targets.is_empty() {
            return;
        }
        let Some(client) = self
            .client
            .as_ref()
            .filter(|_| matches!(self.connection, ConnectionState::Connected(_)))
        else {
            self.show_toast("Not archived: the daemon is not connected");
            return;
        };
        self.archive_label = Some(match self.archive_label {
            Some(previous) if previous != label => "item",
            _ => label,
        });
        let mut sent = 0;
        for target in targets {
            if client
                .cmd_tx
                .send(UiCommand::Archive(target.clone()))
                .is_ok()
            {
                self.pending_archives.insert(target);
                sent += 1;
            } else {
                self.archive_failed += 1;
                self.archive_error
                    .get_or_insert_with(|| "The daemon is not connected".into());
            }
        }
        if self.pending_archives.is_empty() {
            self.show_archive_outcome();
        } else if sent > 0 {
            self.show_toast(format!("Archiving {}", plural(sent, label)));
        }
    }

    fn finish_archive(&mut self, target: ArchiveTarget, result: Result<(), String>) {
        if !self.pending_archives.remove(&target) {
            return;
        }
        match result {
            Ok(()) => {
                if let ArchiveTarget::Agent(id) = target
                    && self.agents.contains_key(&id)
                {
                    self.remove_archived_agent(&id);
                }
                self.archive_confirmed += 1;
            }
            Err(error) => {
                self.archive_failed += 1;
                self.archive_error.get_or_insert(error);
            }
        }
        if self.pending_archives.is_empty() {
            self.show_archive_outcome();
        }
    }

    fn show_archive_outcome(&mut self) {
        let confirmed = std::mem::take(&mut self.archive_confirmed);
        let failed = std::mem::take(&mut self.archive_failed);
        let label = self.archive_label.take().unwrap_or("item");
        let message = if let Some(error) = self.archive_error.take() {
            if confirmed == 0 {
                format!("Archive failed for {}: {error}", plural(failed, label))
            } else {
                format!(
                    "{} archived, {failed} failed: {error}",
                    plural(confirmed, label)
                )
            }
        } else {
            format!("{} archived", plural(confirmed, label))
        };
        self.show_toast(message);
    }

    /// Top-level (non-subagent) agents belonging to `workspace_id`, oldest first. O(1) indexed lookup.
    pub fn workspace_agents(&self, workspace_id: &str) -> Vec<String> {
        self.agents_in(workspace_id).to_vec()
    }

    /// [`Self::workspace_agents`] without a copy.
    pub fn agents_in(&self, workspace_id: &str) -> &[String] {
        self.workspace_index.get(workspace_id).map_or(&[], |index| &index.top_level_agents)
    }

    /// The most recently active open agent in a workspace.
    pub fn latest_agent_in(&self, workspace_id: &str) -> Option<String> {
        let latest = |id: &String| self.agents.get(id).and_then(|agent| agent.updated_secs);
        // The first of several is the last one in reverse, which `max_by_key` returns.
        self.workspace_agents(workspace_id)
            .into_iter()
            .rev()
            .filter(|id| !self.closed_tabs.contains(id))
            .max_by_key(latest)
    }

    /// The agents of a workspace for which each word of `query`, which is in lower case, is in their
    /// title or in what the workspace itself is found by.
    pub fn workspace_agents_matching(&self, workspace_id: &str, query: &str) -> Vec<String> {
        let ws = self.workspaces.get(workspace_id);
        let mut words: Vec<&str> = query.split_whitespace().collect();
        words.retain(|word| ws.is_none_or(|ws| !ws.matches(word)));
        let mut ids = self.workspace_agents(workspace_id);
        ids.retain(|id| words.iter().all(|word| self.agents[id].title_lower.contains(word)));
        ids
    }

    /// Sole agent of `ws` when titles match, allowing one combined row.
    pub fn agent_in_row<'a>(&self, ws: &WorkspaceDescriptor, agents: &'a [String]) -> Option<&'a str> {
        let [id] = agents else {
            return None;
        };
        (self.agents[id].snapshot.display_title() == ws.display_name()).then_some(id)
    }

    /// What lists show below the row of `ws`: its agents, or the subagents of the one in the row.
    pub fn agents_below<'a>(
        &'a self,
        ws: &WorkspaceDescriptor,
        agents: &'a [String],
        with_subagents: bool,
    ) -> &'a [String] {
        match self.agent_in_row(ws, agents) {
            Some(id) if with_subagents => self.subagents.of(id),
            Some(_) => &[],
            None => agents,
        }
    }

    /// Who works in a workspace: the provider of its only agent, or how many agents there are.
    pub fn agents_summary_cow<'a>(&'a self, agents: &[String]) -> Option<std::borrow::Cow<'a, str>> {
        match agents {
            [] => None,
            [id] => Some(provider_name_cow(&self.providers, &self.agents[id].snapshot.provider)),
            _ => Some(std::borrow::Cow::Owned(plural(agents.len(), "agent"))),
        }
    }

    /// Owned form of [`Self::agents_summary_cow`].
    pub fn agents_summary(&self, agents: &[String]) -> Option<String> {
        self.agents_summary_cow(agents).map(std::borrow::Cow::into_owned)
    }

    /// Count of non-idle workspaces (or non-idle listed agents when no workspaces exist). O(1).
    pub fn non_idle_count(&self) -> usize {
        if self.workspaces.is_empty() {
            if self.non_idle_subagents == self.lists_subagents() {
                self.non_idle_agent_count
            } else {
                self.listed_agent_ids
                    .iter()
                    .filter(|id| self.agent_status(id) != AgentStatus::Idle)
                    .count()
            }
        } else {
            self.non_idle_workspace_count
        }
    }

    /// Priority order for the sidebar attention queue (`Inbox` < 4, `Working` == 4, `Idle` == 5).
    #[inline]
    pub const fn attention_priority(status: AgentStatus) -> u8 {
        match status {
            AgentStatus::NeedsInput => 0,
            AgentStatus::Failed => 1,
            AgentStatus::RateLimited => 2,
            AgentStatus::Unread => 3,
            AgentStatus::Running => 4,
            AgentStatus::Idle => 5,
        }
    }

    /// Whether `self.attention_rows` matches the current `agents` / `listed_agent_ids` / subagents
    /// settings (false only if a test mutated `agents` or `config.list_subagents` directly).
    #[inline]
    pub fn attention_rows_fresh(&self) -> bool {
        self.non_idle_subagents == self.lists_subagents()
            && self.attention_agents_len == self.agents.len()
            && self.attention_listed_len == self.listed_agent_ids.len()
    }

    fn compare_attention_entry(&self, a: &(String, AgentStatus), b: &(String, AgentStatus)) -> std::cmp::Ordering {
        Self::attention_priority(a.1)
            .cmp(&Self::attention_priority(b.1))
            .then_with(|| self.compare_agent_ids(&a.0, &b.0))
    }

    fn update_attention_row_after_mutation(
        &mut self,
        agent_id: &str,
        new_status: AgentStatus,
    ) {
        if !self.attention_rows_fresh() {
            return;
        }
        let listed = self.listed_agent(agent_id) == agent_id && !self.is_left_out(agent_id);
        let old_pos = self.attention_rows.iter().position(|(id, _)| id == agent_id);
        if !listed || new_status == AgentStatus::Idle {
            if let Some(pos) = old_pos {
                self.attention_rows.remove(pos);
            }
            return;
        }
        let target = (agent_id.to_owned(), new_status);
        if let Some(pos) = old_pos {
            self.attention_rows[pos].1 = new_status;
            let mut rows = std::mem::take(&mut self.attention_rows);
            let len = rows.len();
            if pos > 0 && self.compare_attention_entry(&rows[pos - 1], &rows[pos]) == std::cmp::Ordering::Greater {
                let new_pos = rows[..pos].partition_point(|other| {
                    self.compare_attention_entry(other, &rows[pos]) == std::cmp::Ordering::Less
                });
                rows[new_pos..=pos].rotate_right(1);
            } else if pos + 1 < len && self.compare_attention_entry(&rows[pos], &rows[pos + 1]) == std::cmp::Ordering::Greater {
                let rel = rows[pos + 1..].partition_point(|other| {
                    self.compare_attention_entry(other, &rows[pos]) == std::cmp::Ordering::Less
                });
                rows[pos..=pos + rel].rotate_left(1);
            }
            self.attention_rows = rows;
        } else {
            let pos = self.attention_rows.partition_point(|other| {
                self.compare_attention_entry(other, &target) == std::cmp::Ordering::Less
            });
            self.attention_rows.insert(pos, target);
        }
    }

    fn note_agent_status_mutation(
        &mut self,
        agent_id: &str,
        ws_id: Option<&str>,
        before_agent: AgentStatus,
        before_ws: Option<AgentStatus>,
    ) {
        self.agents_version = self.agents_version.wrapping_add(1);
        let after_agent = self.agent_status(agent_id);
        if (before_agent != AgentStatus::Idle) != (after_agent != AgentStatus::Idle)
            && self.listed_agent(agent_id) == agent_id
            && !self.is_left_out(agent_id)
        {
            if after_agent != AgentStatus::Idle {
                self.non_idle_agent_count += 1;
            } else {
                self.non_idle_agent_count = self.non_idle_agent_count.saturating_sub(1);
            }
        }
        if before_agent != after_agent {
            self.update_attention_row_after_mutation(agent_id, after_agent);
        }
        if let Some(ws_id) = ws_id
            && let Some(slot) = self.workspace_index.get(ws_id)
        {
            let best = if slot.all_agent_count == slot.top_level_agents.len() {
                let mut best = None;
                for id in &slot.top_level_agents {
                    let st = self.agent_status(id);
                    best = Some(match best {
                        Some(prev) => AgentStatus::min(prev, st),
                        None => st,
                    });
                }
                best
            } else {
                // Workspace has subagents; update conservatively via full agent scan for this workspace.
                let mut best = None;
                for (id, entry) in &self.agents {
                    if entry.snapshot.workspace_id.as_deref() == Some(ws_id) {
                        let st = self.agent_status(id);
                        best = Some(match best {
                            Some(prev) => AgentStatus::min(prev, st),
                            None => st,
                        });
                    }
                }
                best
            };
            if let Some(slot) = self.workspace_index.get_mut(ws_id) {
                slot.best_agent_status = best;
            }
            if let Some(before_ws) = before_ws {
                let after_ws = self.workspace_status(ws_id);
                if (before_ws != AgentStatus::Idle) != (after_ws != AgentStatus::Idle) {
                    if after_ws != AgentStatus::Idle {
                        self.non_idle_workspace_count += 1;
                    } else {
                        self.non_idle_workspace_count =
                            self.non_idle_workspace_count.saturating_sub(1);
                    }
                }
            }
            self.workspaces_version = self.workspaces_version.wrapping_add(1);
        }
    }

    /// The agents with a tab in the active workspace. A subagent has one while it is selected, and
    /// for as long as it is grouped, pinned or shown in a pane.
    pub fn workspace_tabs(&self) -> Vec<String> {
        if let Some(ws_id) = self.selected_workspace_id.as_deref() {
            let mut default_tabs: Vec<String> = self
                .workspace_agents(ws_id)
                .into_iter()
                .filter(|id| !self.closed_tabs.contains(id))
                .collect();
            let grouped = self.tab_groups.groups.iter().flat_map(|group| &group.members);
            let panes = self.split_visible_agents();
            let placed = grouped.chain(self.tab_groups.pinned_tabs()).chain(&panes).filter(|id| {
                let agent = self.agents.get(*id);
                agent.is_some_and(|agent| agent.snapshot.workspace_id.as_deref() == Some(ws_id))
            });
            for id in placed.chain(self.selected_agent_id.iter().filter(|id| self.agents.contains_key(*id))) {
                if !self.closed_tabs.contains(id) && !default_tabs.contains(id) {
                    default_tabs.push(id.clone());
                }
            }
            if let Some(custom) = self.tab_order.get(ws_id) {
                let present: HashSet<&str> = default_tabs.iter().map(String::as_str).collect();
                let mut ordered = Vec::with_capacity(default_tabs.len());
                let mut seen: HashSet<&str> = HashSet::with_capacity(default_tabs.len());
                for id in custom {
                    if present.contains(id.as_str()) && seen.insert(id.as_str()) {
                        ordered.push(id.clone());
                    }
                }
                for id in default_tabs {
                    if !seen.contains(id.as_str()) {
                        ordered.push(id);
                    }
                }
                return ordered;
            }
            return default_tabs;
        }
        self.open_tabs
            .iter()
            .filter(|id| !self.closed_tabs.contains(*id))
            .cloned()
            .collect()
    }

    /// Most urgent status across a workspace and all of its agents. O(1) indexed lookup.
    pub fn workspace_status(&self, workspace_id: &str) -> AgentStatus {
        let ws_status = self
            .workspaces
            .get(workspace_id)
            .map_or(AgentStatus::Idle, WorkspaceDescriptor::workspace_status);
        match self
            .workspace_index
            .get(workspace_id)
            .and_then(|idx| idx.best_agent_status)
        {
            // The daemon has no rate-limit workspace bucket and reports unread quota stops as "failed".
            Some(AgentStatus::RateLimited) if ws_status == AgentStatus::Failed => {
                AgentStatus::RateLimited
            }
            Some(agent_status) => ws_status.min(agent_status),
            None => ws_status,
        }
    }

    /// How many background tasks and other agents the agents of a workspace wait for. O(1) indexed lookup.
    pub fn workspace_waiting_on(&self, workspace_id: &str) -> usize {
        self.workspace_index.get(workspace_id).map_or(0, |index| index.waiting_on)
    }

    /// Most recent activity timestamp (Unix seconds) across a workspace and its agents. O(1) indexed lookup.
    pub fn workspace_updated_secs(&self, workspace_id: &str) -> Option<i64> {
        let ws_secs = self.workspace_own_updated_secs.get(workspace_id).copied();
        let agent_secs = self
            .workspace_index
            .get(workspace_id)
            .and_then(|idx| idx.latest_agent_updated_secs);
        match (ws_secs, agent_secs) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn workspace_is_pinned(&self, workspace_id: &str) -> bool {
        self.pinned_ids.contains(workspace_id)
            || self
                .workspaces
                .get(workspace_id)
                .is_some_and(WorkspaceDescriptor::is_pinned)
    }

    /// The open agent to select when entering a workspace.
    pub fn agent_for_workspace(&self, workspace_id: &str) -> Option<String> {
        self.active_agent_by_workspace
            .get(workspace_id)
            .filter(|id| self.agents.contains_key(*id) && !self.closed_tabs.contains(*id))
            .cloned()
            .or_else(|| self.latest_agent_in(workspace_id))
            .or_else(|| {
                self.agents
                    .iter()
                    .find(|(id, a)| {
                        !self.closed_tabs.contains(*id)
                            && a.snapshot.workspace_id.as_deref() == Some(workspace_id)
                    })
                    .map(|(id, _)| id.clone())
            })
    }

    pub fn select_workspace(&mut self, workspace_id: String) {
        self.selected_workspace_id = Some(workspace_id.clone());
        self.sweep_version = self.sweep_version.wrapping_add(1);
        self.active_view = ActiveView::Conversation;
        self.changes.pane(crate::pane::Pane::Sidebar);
        self.warm_workspace_timelines(&workspace_id);
        let target = self.agent_for_workspace(&workspace_id);
        if let Some(agent_id) = target {
            self.select_agent(agent_id);
        } else {
            let prev = self.selected_agent_id.clone();
            self.swap_draft(prev.as_deref(), None);
            self.selected_agent_id = None;
            self.history_cursor = None;
            if self.show_right_explorer {
                self.sync_explorer_for_selected();
            }
        }
    }

    pub fn submit_daemon_config_patch(&mut self, patch: serde_json::Value) {
        self.pending_daemon_config_saves = self.pending_daemon_config_saves.saturating_add(1);
        self.send_cmd(UiCommand::SetDaemonConfig(patch));
    }

    pub fn toggle_workspace_pin(&mut self, workspace_id: String) {
        let was_pinned = self.workspace_is_pinned(&workspace_id);
        let prev_pinned_at = self
            .workspaces
            .get(&workspace_id)
            .and_then(|ws| ws.pinned_at.clone());
        self.pending_workspace_pins
            .entry(workspace_id.clone())
            .or_insert((was_pinned, prev_pinned_at));
        let now_pinned = !was_pinned;
        if now_pinned {
            self.pinned_ids.insert(workspace_id.clone());
        } else {
            self.pinned_ids.remove(&workspace_id);
        }
        if let Some(ws) = self.workspaces.get_mut(&workspace_id) {
            ws.pinned_at = now_pinned.then(|| jiff::Timestamp::now().to_string());
        }
        self.send_cmd(UiCommand::SetWorkspacePin {
            workspace_id,
            pinned: now_pinned,
        });
        self.rebuild_sorted_workspaces();
    }

    /// Archives a workspace at once. `force` says that the user agreed to what is lost with it.
    pub fn archive_workspace(&mut self, workspace_id: String, force: bool) {
        let page = self.active_view;
        let snapshot_open_tabs = self.open_tabs.clone();
        let snapshot_tab_order = self.tab_order.clone();
        let snapshot_selected_ws = self.selected_workspace_id.clone();
        let snapshot_selected_agent = self.selected_agent_id.clone();
        let workspace = self.workspaces.remove(&workspace_id);
        let was_pinned = self.pinned_ids.remove(&workspace_id);
        let active_agent = self.active_agent_by_workspace.remove(&workspace_id);
        // Defer `arena.close_workspace` until the daemon confirms the archive so a rejected
        // archive never cancels live Arena runs.
        let removed_agent_ids: Vec<String> = self
            .agents
            .iter()
            .filter(|(_, a)| a.snapshot.workspace_id.as_deref() == Some(&workspace_id))
            .map(|(id, _)| id.clone())
            .collect();
        let mut removed_agents = Vec::with_capacity(removed_agent_ids.len());
        for aid in removed_agent_ids {
            if let Some(entry) = self.agents.remove(&aid) {
                removed_agents.push((aid.clone(), entry));
            }
            self.forget_tab(&aid);
        }
        self.pending_workspace_archives.insert(
            workspace_id.clone(),
            WorkspaceArchiveSnapshot {
                workspace,
                was_pinned,
                active_agent,
                removed_agents,
                open_tabs: snapshot_open_tabs,
                tab_order: snapshot_tab_order,
                selected_workspace_id: snapshot_selected_ws,
                selected_agent_id: snapshot_selected_agent,
            },
        );
        if self.selected_workspace_id.as_deref() == Some(&workspace_id) {
            self.selected_workspace_id = None;
            self.selected_agent_id = None;
        }
        self.rebuild_sorted_agents();
        self.rebuild_sorted_workspaces();
        if self.selected_workspace_id.is_none()
            && let Some(next_ws) = self.sorted_workspace_ids.first().cloned()
        {
            self.select_workspace(next_ws);
        }
        self.new_workspace.workspace_id.take_if(|id| *id == workspace_id);
        self.stay_on(page);
        self.sidebar_tree.mark_dirty();
        self.ask(Ask::ArchiveWorkspace { workspace_id: workspace_id.clone(), force });
        let several = self.tell_archived("Workspace") > 1;
        let can_undo = self.features().workspace_archive_undo && !several;
        self.toast_undo = Some(workspace_id).filter(|_| can_undo);
    }

    pub(crate) fn restore_failed_workspace_archive(&mut self, workspace_id: &str) {
        let Some(snap) = self.pending_workspace_archives.remove(workspace_id) else {
            return;
        };
        if let Some(ws) = snap.workspace {
            self.workspaces.entry(workspace_id.to_owned()).or_insert(ws);
        }
        if snap.was_pinned {
            self.pinned_ids.insert(workspace_id.to_owned());
        }
        if let Some(active) = snap.active_agent {
            self.active_agent_by_workspace
                .entry(workspace_id.to_owned())
                .or_insert(active);
        }
        for (aid, entry) in snap.removed_agents {
            self.agents.entry(aid).or_insert(entry);
        }
        for tab in snap.open_tabs {
            if self.agents.contains_key(&tab) && !self.open_tabs.contains(&tab) {
                self.open_tabs.push(tab);
            }
        }
        for (ws_id, order) in snap.tab_order {
            self.tab_order.entry(ws_id).or_insert(order);
        }
        if snap.selected_workspace_id.as_deref() == Some(workspace_id) {
            self.selected_workspace_id = snap.selected_workspace_id;
            self.selected_agent_id = snap.selected_agent_id;
        }
        self.rebuild_sorted_agents();
        self.rebuild_sorted_workspaces();
        self.sidebar_tree.mark_dirty();
    }

    /// Opens new-agent page for a workspace, or new-workspace page.
    pub fn open_new_agent_in_workspace(&mut self, workspace_id: Option<String>) {
        if let Some(id) = &workspace_id {
            if self.workspaces.contains_key(id) && self.selected_workspace_id.as_ref() != Some(id) {
                self.select_workspace(id.clone());
            }
        } else if self.new_workspace.prompt.is_empty() && self.new_workspace_images.is_empty() {
            self.use_project_in_view();
        }
        self.new_workspace.workspace_id = workspace_id;
        self.active_view = ActiveView::NewWorkspace;
    }

    /// Sets the New workspace page to the project of the workspace in view.
    fn use_project_in_view(&mut self) {
        let workspace = self.selected_workspace_id.as_ref().and_then(|id| self.workspaces.get(id));
        if let Some(workspace) = workspace
            && let Some(root) = workspace.project_root_path.clone().filter(|root| !root.is_empty())
        {
            let project_id = workspace.project_id.clone();
            self.new_workspace.set_project(project_id, root);
        }
    }

    /// The workspace the New agent page is open for.
    pub fn starts_agent_in(&self) -> Option<&str> {
        (self.active_view == ActiveView::NewWorkspace)
            .then_some(self.new_workspace.workspace_id.as_deref())
            .flatten()
    }

    /// Opens the Add project dialog. One that waits for the daemon is shown as it was left.
    pub fn open_add_project(&mut self) {
        if self.add_project.busy.is_none() {
            self.add_project = AddProjectState {
                focus: true,
                location: self.new_project_location(),
                ..Default::default()
            };
        }
        self.add_project.open = true;
    }

    /// The folder used last, or else the one that holds the first project.
    fn new_project_location(&self) -> String {
        let remembered = self.config.project_location.trim();
        if !remembered.is_empty() {
            return remembered.to_owned();
        }
        let roots = self.projects.values().map(|project| &project.project_root_path);
        let parent = roots.min().and_then(|root| std::path::Path::new(root).parent());
        parent.map_or_else(|| "~".to_owned(), home_relative)
    }

    /// Sends what adds a project. `busy` says what the daemon is doing meanwhile.
    pub fn submit_project(&mut self, busy: String, command: UiCommand) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.add_project.error = Some("Not connected to the daemon".to_owned());
            return;
        }
        self.add_project.error = None;
        self.add_project.busy = Some(busy);
        self.send_cmd(command);
    }

    /// Goes on to a workspace in the project, unless the dialog was closed meanwhile.
    fn project_added(&mut self, project: ProjectDescriptor) {
        let id = project.project_id.clone();
        let root = project.project_root_path.trim_end_matches('/').to_owned();
        self.add_project.busy = None;
        if self.add_project.tab != AddProjectTab::Existing {
            self.config.project_location = self.add_project.location.trim().to_owned();
            self.config.save();
        }
        if std::mem::take(&mut self.add_project.open) {
            self.new_workspace.workspace_id = None;
            self.new_workspace.set_project(Some(id.clone()), root.clone());
            self.active_view = ActiveView::NewWorkspace;
            self.focus_composer = true;
        } else {
            self.show_toast(format!("Added {}", project.effective_name()));
        }
        let of_project = |ws: &WorkspaceDescriptor| ws.project_id.as_deref() == Some(id.as_str());
        if !self.workspaces.values().any(of_project) {
            self.empty_projects.retain(|other| other.project_id != id);
            self.empty_projects.push(project.clone());
        }
        self.project_by_root.insert(root, id.clone());
        self.projects.insert(id, project);
        self.sidebar_tree.mark_dirty();
    }

    /// Opens the New workspace page for a project.
    pub fn open_new_workspace_for_project(&mut self, project_id: Option<String>, dir: String) {
        let project_id =
            project_id.or_else(|| self.project_by_root.get(dir.trim_end_matches('/')).cloned());
        self.new_workspace.workspace_id = None;
        self.new_workspace.set_project(project_id, dir);
        self.active_view = ActiveView::NewWorkspace;
    }

    /// The project the New workspace page is set to.
    pub fn new_workspace_project(&self) -> Option<&ProjectDescriptor> {
        let draft = &self.new_workspace;
        if draft.placement == WorkspacePlacement::NoProject {
            return None;
        }
        let root = draft.cwd.trim().trim_end_matches('/');
        let id = draft.project_id.as_ref().or_else(|| self.project_by_root.get(root))?;
        let empty = || self.empty_projects.iter().find(|project| &project.project_id == id);
        self.projects.get(id).or_else(empty)
    }

    /// Whether the New workspace page makes a git worktree.
    pub fn makes_worktree(&self) -> bool {
        self.new_workspace.workspace_id.is_none()
            && self.new_workspace.placement == WorkspacePlacement::Project
            && self.config.new_workspace_isolation == WorkspaceIsolation::NewWorktree
            && self.new_workspace_project().is_none_or(ProjectDescriptor::is_git)
    }

    /// New agent's folder (empty for projectless workspaces).
    pub fn new_agent_folder(&self) -> &str {
        let draft = &self.new_workspace;
        match draft.workspace_id.as_ref() {
            Some(id) => self.workspaces.get(id).map_or("", |ws| ws.directory()),
            None if draft.placement == WorkspacePlacement::NoProject => "",
            None => draft.cwd.trim(),
        }
    }

    /// Why the New workspace page cannot start yet.
    pub fn new_workspace_lacks(&self) -> Option<&'static str> {
        let draft = &self.new_workspace;
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            Some("Not connected to the daemon")
        } else if self.new_agent_folder().is_empty()
            && (draft.workspace_id.is_some() || draft.placement == WorkspacePlacement::Project)
        {
            Some("Choose a project first")
        } else if self.makes_worktree()
            && draft.worktree_action == WorktreeAction::Checkout
            && draft.ref_name.is_none()
        {
            Some("Choose the branch to check out first")
        } else {
            None
        }
    }

    /// Notes the daemon's answer. Returns whether the New workspace page is still in view. The
    /// message box, which was disabled meanwhile, gets the cursor back then.
    fn finish_creating(&mut self) -> bool {
        self.creating = false;
        let on_page = self.active_view == ActiveView::NewWorkspace;
        self.focus_composer |= on_page && !self.add_project.open;
        on_page
    }

    /// Opens the New Workspace view pre-filled with a project's root directory.
    pub fn open_new_workspace_in_dir(&mut self, dir: String) {
        self.open_new_workspace_for_project(None, dir);
    }

    /// Total order matching `rebuild_sorted_workspaces`.
    pub fn compare_workspace_ids(&self, id_a: &str, id_b: &str) -> std::cmp::Ordering {
        let (Some(ws_a), Some(ws_b)) = (self.workspaces.get(id_a), self.workspaces.get(id_b)) else {
            return id_a.cmp(id_b);
        };
        let unpinned_a = !self.workspace_is_pinned(id_a);
        let unpinned_b = !self.workspace_is_pinned(id_b);
        unpinned_a
            .cmp(&unpinned_b)
            .then_with(|| match self.config.sidebar_sort {
                SidebarSort::StatusPriority => self
                    .workspace_status(id_a)
                    .cmp(&self.workspace_status(id_b))
                    .then_with(|| self.workspace_updated_secs(id_b).cmp(&self.workspace_updated_secs(id_a))),
                SidebarSort::UpdatedAt => {
                    self.workspace_updated_secs(id_b).cmp(&self.workspace_updated_secs(id_a))
                }
                SidebarSort::CreatedAt => ws_b.created_at.cmp(&ws_a.created_at),
                SidebarSort::AlphabeticalAsc => {
                    let names = self.config.workspace_names;
                    cmp_ascii_ci(ws_a.sidebar_name(names), ws_b.sidebar_name(names))
                }
                SidebarSort::AlphabeticalDesc => {
                    let names = self.config.workspace_names;
                    cmp_ascii_ci(ws_b.sidebar_name(names), ws_a.sidebar_name(names))
                }
            })
            .then_with(|| id_a.cmp(id_b))
    }

    /// Total order matching `rebuild_sorted_agents`.
    pub fn compare_agent_ids(&self, id_a: &str, id_b: &str) -> std::cmp::Ordering {
        let (Some(a), Some(b)) = (self.agents.get(id_a), self.agents.get(id_b)) else {
            return id_a.cmp(id_b);
        };
        let unpinned_a = !self.pinned_ids.contains(id_a);
        let unpinned_b = !self.pinned_ids.contains(id_b);
        unpinned_a
            .cmp(&unpinned_b)
            .then_with(|| match self.config.sidebar_sort {
                SidebarSort::StatusPriority => self
                    .agent_status(id_a)
                    .cmp(&self.agent_status(id_b))
                    .then_with(|| b.snapshot.updated_at.cmp(&a.snapshot.updated_at)),
                SidebarSort::UpdatedAt => b.snapshot.updated_at.cmp(&a.snapshot.updated_at),
                SidebarSort::CreatedAt => b.snapshot.created_at.cmp(&a.snapshot.created_at),
                SidebarSort::AlphabeticalAsc => a.title_lower.cmp(&b.title_lower),
                SidebarSort::AlphabeticalDesc => b.title_lower.cmp(&a.title_lower),
            })
            .then_with(|| id_a.cmp(id_b))
    }

    fn reposition_workspace_id(&mut self, old_pos: usize) {
        let len = self.sorted_workspace_ids.len();
        if old_pos >= len {
            return;
        }
        let target_id = self.sorted_workspace_ids[old_pos].as_str();
        let left_bad = old_pos > 0
            && self.compare_workspace_ids(&self.sorted_workspace_ids[old_pos - 1], target_id)
                == std::cmp::Ordering::Greater;
        if left_bad {
            let new_pos = self.sorted_workspace_ids[..old_pos].partition_point(|other| {
                self.compare_workspace_ids(other, target_id) == std::cmp::Ordering::Less
            });
            self.sorted_workspace_ids[new_pos..=old_pos].rotate_right(1);
            return;
        }
        let right_bad = old_pos + 1 < len
            && self.compare_workspace_ids(target_id, &self.sorted_workspace_ids[old_pos + 1])
                == std::cmp::Ordering::Greater;
        if right_bad {
            let rel = self.sorted_workspace_ids[old_pos + 1..].partition_point(|other| {
                self.compare_workspace_ids(other, target_id) == std::cmp::Ordering::Less
            });
            self.sorted_workspace_ids[old_pos..=old_pos + rel].rotate_left(1);
        }
    }

    fn reposition_agent_in_list(
        &self,
        list: &mut [String],
        old_pos: usize,
    ) {
        let len = list.len();
        if old_pos >= len {
            return;
        }
        let target_id = list[old_pos].as_str();
        let left_bad = old_pos > 0
            && self.compare_agent_ids(&list[old_pos - 1], target_id)
                == std::cmp::Ordering::Greater;
        if left_bad {
            let new_pos = list[..old_pos].partition_point(|other| {
                self.compare_agent_ids(other, target_id) == std::cmp::Ordering::Less
            });
            list[new_pos..=old_pos].rotate_right(1);
            return;
        }
        let right_bad = old_pos + 1 < len
            && self.compare_agent_ids(target_id, &list[old_pos + 1])
                == std::cmp::Ordering::Greater;
        if right_bad {
            let rel = list[old_pos + 1..].partition_point(|other| {
                self.compare_agent_ids(other, target_id) == std::cmp::Ordering::Less
            });
            list[old_pos..=old_pos + rel].rotate_left(1);
        }
    }

    /// Incremental O(log W + shift) fast path for a single existing workspace upsert.
    /// Falls back by returning `Err(ws)` whenever grouping, pinning, empty projects, or order
    /// invariants could be affected.
    fn try_upsert_workspace_fast(
        &mut self,
        ws: WorkspaceDescriptor,
    ) -> Result<(), WorkspaceDescriptor> {
        if ws.archiving_at.is_some()
            || self.open_when_back.as_ref() == Some(&ws.id)
            || self.sorted_workspace_ids.len() != self.workspaces.len()
            || (self.selected_workspace_id.is_none() && self.selected_agent_id.is_some())
        {
            return Err(ws);
        }
        let Some(old_ws) = self.workspaces.get(&ws.id) else {
            return Err(ws);
        };
        if old_ws.project_id != ws.project_id
            || old_ws.project_root_path != ws.project_root_path
            || old_ws.pinned_at.is_some() != ws.pinned_at.is_some()
        {
            return Err(ws);
        }
        if let Some(ref pid) = ws.project_id
            && self.empty_projects.iter().any(|p| &p.project_id == pid)
        {
            return Err(ws);
        }
        let Ok(old_ws_pos) = self
            .sorted_workspace_ids
            .binary_search_by(|other| self.compare_workspace_ids(other, &ws.id))
        else {
            return Err(ws);
        };
        let old_status = self.workspace_status(&ws.id);
        let tree_loc = self.sidebar_tree.locate_workspace_for_update(self, &ws.id);
        let ws_id = ws.id.clone();
        if let Some(secs) = workspace_own_secs(&ws) {
            if let Some(slot) = self.workspace_own_updated_secs.get_mut(&ws_id) {
                *slot = secs;
            } else {
                self.workspace_own_updated_secs.insert(ws_id.clone(), secs);
            }
        } else {
            self.workspace_own_updated_secs.remove(&ws_id);
        }
        self.workspaces.insert(ws_id.clone(), ws);
        let new_status = self.workspace_status(&ws_id);
        if (old_status != AgentStatus::Idle) != (new_status != AgentStatus::Idle) {
            if new_status != AgentStatus::Idle {
                self.non_idle_workspace_count += 1;
            } else {
                self.non_idle_workspace_count = self.non_idle_workspace_count.saturating_sub(1);
            }
        }
        self.workspaces_version = self.workspaces_version.wrapping_add(1);
        self.reposition_workspace_id(old_ws_pos);

        let mut tree = std::mem::take(&mut self.sidebar_tree);
        if let Some(loc) = tree_loc {
            if !tree.finish_workspace_update(self, &ws_id, old_status, new_status, loc) {
                tree.mark_dirty();
            }
        } else {
            tree.mark_dirty();
        }
        self.sidebar_tree = tree;
        Ok(())
    }

    /// Incremental O(log A + log W + shift) fast path for a single existing top-level agent upsert.
    fn try_upsert_agent_fast(
        &mut self,
        mut snap: AgentSnapshot,
        proj: Option<ProjectPlacement>,
    ) -> Result<(), (AgentSnapshot, Option<ProjectPlacement>)> {
        if snap.archived_at.is_some()
            || self.closed_tabs.contains(&snap.id)
            || self.cancelling_closed_tabs.contains(&snap.id)
            || self.sorted_agent_ids.len() != self.agents.len()
            || (self.use_builtin_cleanup() && !self.cleanup_initial_scanned)
            || (self.selected_workspace_id.is_none() && self.selected_agent_id.is_some())
        {
            return Err((snap, proj));
        }
        let Some(before) = self.agents.get(&snap.id) else {
            return Err((snap, proj));
        };
        if before.snapshot.workspace_id != snap.workspace_id
            || self.subagents.owner(&snap.id).is_some()
            || self.subagents.is_orphan(&snap.id)
            || !self.subagents.of(&snap.id).is_empty()
            || crate::subagents::parent_id(&snap).is_some()
            // The index has to be right by the time the workspace arrives.
            || snap.workspace_id.as_ref().is_some_and(|id| !self.workspaces.contains_key(id))
        {
            return Err((snap, proj));
        }
        let Ok(old_sorted_pos) = self
            .sorted_agent_ids
            .binary_search_by(|other| self.compare_agent_ids(other, &snap.id))
        else {
            return Err((snap, proj));
        };
        let Ok(old_listed_pos) = self
            .listed_agent_ids
            .binary_search_by(|other| self.compare_agent_ids(other, &snap.id))
        else {
            return Err((snap, proj));
        };
        let ws_ctx = if let Some(ws_id) = snap.workspace_id.as_deref()
            && self.workspaces.contains_key(ws_id)
        {
            if self.sorted_workspace_ids.len() != self.workspaces.len() {
                return Err((snap, proj));
            }
            let Some(slot) = self.workspace_index.get(ws_id) else {
                return Err((snap, proj));
            };
            if slot.all_agent_count != slot.top_level_agents.len() {
                return Err((snap, proj));
            }
            let Ok(old_ws_pos) = self
                .sorted_workspace_ids
                .binary_search_by(|other| self.compare_workspace_ids(other, ws_id))
            else {
                return Err((snap, proj));
            };
            let old_ws_status = self.workspace_status(ws_id);
            let tree_loc = self.sidebar_tree.locate_workspace_for_update(self, ws_id);
            Some((ws_id.to_owned(), old_ws_pos, old_ws_status, tree_loc))
        } else {
            None
        };

        let old_agent_status = self.agent_status(&snap.id);
        let old_was_running = before.snapshot.is_running();
        let old_waiting = waiting_background_work(&before.snapshot);
        let old_attention_pos = if old_agent_status != AgentStatus::Idle && self.attention_rows_fresh() {
            let probe = (snap.id.clone(), old_agent_status);
            self.attention_rows
                .binary_search_by(|other| self.compare_attention_entry(other, &probe))
                .ok()
        } else {
            None
        };
        let old_created = before.snapshot.created_at.clone();
        if self
            .staged_switches
            .get(&snap.id)
            .is_some_and(|sw| sw.provider == snap.provider)
        {
            self.staged_switches.remove(&snap.id);
        }
        let existing_proj = proj.or_else(|| before.project.clone());
        let previous = &before.snapshot;
        if snap.provider == previous.provider && (!snap.is_running() || previous.is_running()) {
            snap.rate_limit_notice_at = previous.rate_limit_notice_at;
        }
        note_status(&snap, previous.agent_status());
        let created_changed = snap.created_at != old_created;
        let entry = self.agent_entry(snap, existing_proj);
        let id = entry.snapshot.id.clone();
        let new_is_running = entry.snapshot.is_running();
        let new_waiting = waiting_background_work(&entry.snapshot);
        self.agents.insert(id.clone(), entry);
        if old_waiting != new_waiting || old_was_running != new_is_running {
            self.maybe_refresh_schedules_for_agent(
                &id,
                old_waiting != new_waiting,
                old_was_running != new_is_running,
            );
        }
        if old_was_running != new_is_running {
            if new_is_running {
                if !self.running_agent_ids.iter().any(|existing| existing == &id) {
                    self.running_agent_ids.push(id.clone());
                }
            } else if let Some(pos) = self.running_agent_ids.iter().position(|existing| existing == &id) {
                self.running_agent_ids.swap_remove(pos);
            }
        }

        let new_agent_status = self.agent_status(&id);
        if (old_agent_status != AgentStatus::Idle) != (new_agent_status != AgentStatus::Idle) {
            if new_agent_status != AgentStatus::Idle {
                self.non_idle_agent_count += 1;
            } else {
                self.non_idle_agent_count = self.non_idle_agent_count.saturating_sub(1);
            }
        }
        self.agents_version = self.agents_version.wrapping_add(1);

        let mut sorted = std::mem::take(&mut self.sorted_agent_ids);
        self.reposition_agent_in_list(&mut sorted, old_sorted_pos);
        self.sorted_agent_ids = sorted;
        let mut listed = std::mem::take(&mut self.listed_agent_ids);
        self.reposition_agent_in_list(&mut listed, old_listed_pos);
        self.listed_agent_ids = listed;

        if self.attention_rows_fresh() {
            if let Some(pos) = old_attention_pos {
                if new_agent_status == AgentStatus::Idle {
                    self.attention_rows.remove(pos);
                } else {
                    self.attention_rows[pos].1 = new_agent_status;
                    let mut rows = std::mem::take(&mut self.attention_rows);
                    let len = rows.len();
                    if pos > 0
                        && self.compare_attention_entry(&rows[pos - 1], &rows[pos])
                            == std::cmp::Ordering::Greater
                    {
                        let new_pos = rows[..pos].partition_point(|other| {
                            self.compare_attention_entry(other, &rows[pos])
                                == std::cmp::Ordering::Less
                        });
                        rows[new_pos..=pos].rotate_right(1);
                    } else if pos + 1 < len
                        && self.compare_attention_entry(&rows[pos], &rows[pos + 1])
                            == std::cmp::Ordering::Greater
                    {
                        let rel = rows[pos + 1..].partition_point(|other| {
                            self.compare_attention_entry(other, &rows[pos])
                                == std::cmp::Ordering::Less
                        });
                        rows[pos..=pos + rel].rotate_left(1);
                    }
                    self.attention_rows = rows;
                }
            } else if new_agent_status != AgentStatus::Idle {
                let target = (id.clone(), new_agent_status);
                let pos = self.attention_rows.partition_point(|other| {
                    self.compare_attention_entry(other, &target) == std::cmp::Ordering::Less
                });
                self.attention_rows.insert(pos, target);
            }
        }

        if let Some((ws_id, old_ws_pos, old_ws_status, tree_loc)) = ws_ctx {
            let mut ws_index = std::mem::take(&mut self.workspace_index);
            if let Some(slot) = ws_index.get_mut(&ws_id) {
                let mut best = None;
                let mut latest = None;
                slot.waiting_on = 0;
                for aid in &slot.top_level_agents {
                    slot.waiting_on += self.agents.get(aid).map_or(0, |e| e.snapshot.workspace_waits_for());
                    let st = self.agent_status(aid);
                    best = Some(match best {
                        Some(prev) => AgentStatus::min(prev, st),
                        None => st,
                    });
                    if let Some(secs) = self.agents.get(aid).and_then(|e| e.updated_secs) {
                        latest = Some(match latest {
                            Some(prev) => i64::max(prev, secs),
                            None => secs,
                        });
                    }
                }
                slot.best_agent_status = best;
                slot.latest_agent_updated_secs = latest;
                if created_changed && slot.top_level_agents.len() > 1 {
                    slot.top_level_agents.sort_by(|a, b| {
                        let ca = self.agents[a].snapshot.created_at.as_deref();
                        let cb = self.agents[b].snapshot.created_at.as_deref();
                        ca.cmp(&cb).then_with(|| a.cmp(b))
                    });
                }
            }
            self.workspace_index = ws_index;
            let new_ws_status = self.workspace_status(&ws_id);
            if (old_ws_status != AgentStatus::Idle) != (new_ws_status != AgentStatus::Idle) {
                if new_ws_status != AgentStatus::Idle {
                    self.non_idle_workspace_count += 1;
                } else {
                    self.non_idle_workspace_count =
                        self.non_idle_workspace_count.saturating_sub(1);
                }
            }
            self.workspaces_version = self.workspaces_version.wrapping_add(1);
            self.reposition_workspace_id(old_ws_pos);

            let mut tree = std::mem::take(&mut self.sidebar_tree);
            if let Some(loc) = tree_loc {
                if !tree.finish_workspace_update(self, &ws_id, old_ws_status, new_ws_status, loc) {
                    tree.mark_dirty();
                }
            } else {
                tree.mark_dirty();
            }
            self.sidebar_tree = tree;
        } else {
            self.sidebar_tree.mark_dirty();
        }
        Ok(())
    }

    pub fn rebuild_sorted_workspaces(&mut self) {
        if self.workspace_own_updated_secs.len() > self.workspaces.len() {
            self.workspace_own_updated_secs
                .retain(|id, _| self.workspaces.contains_key(id));
        } else {
            self.workspace_own_updated_secs
                .reserve(self.workspaces.len().saturating_sub(self.workspace_own_updated_secs.len()));
        }
        for (id, ws) in &self.workspaces {
            if let Some(secs) = workspace_own_secs(ws) {
                if let Some(slot) = self.workspace_own_updated_secs.get_mut(id) {
                    *slot = secs;
                } else {
                    self.workspace_own_updated_secs.insert(id.clone(), secs);
                }
            } else {
                self.workspace_own_updated_secs.remove(id);
            }
        }
        let sort_mode = self.config.sidebar_sort;
        let names = self.config.workspace_names;
        let mut non_idle = 0usize;
        let mut keyed: Vec<_> = self
            .workspaces
            .iter()
            .map(|(id, ws)| {
                let status = self.workspace_status(id);
                if status != AgentStatus::Idle {
                    non_idle += 1;
                }
                let sort_status = match sort_mode {
                    SidebarSort::StatusPriority => status,
                    _ => AgentStatus::Idle,
                };
                let name = match sort_mode {
                    SidebarSort::AlphabeticalAsc | SidebarSort::AlphabeticalDesc => {
                        ws.sidebar_name(names)
                    }
                    _ => "",
                };
                (
                    !self.workspace_is_pinned(id),
                    sort_status,
                    self.workspace_updated_secs(id),
                    name,
                    ws.created_at.as_deref(),
                    id.as_str(),
                )
            })
            .collect();
        keyed.sort_unstable_by(|a, b| {
            let (unpinned_a, status_a, updated_a, name_a, created_a, id_a) = a;
            let (unpinned_b, status_b, updated_b, name_b, created_b, id_b) = b;
            unpinned_a
                .cmp(unpinned_b)
                .then_with(|| match sort_mode {
                    SidebarSort::StatusPriority => {
                        status_a.cmp(status_b).then_with(|| updated_b.cmp(updated_a))
                    }
                    SidebarSort::UpdatedAt => updated_b.cmp(updated_a),
                    SidebarSort::CreatedAt => created_b.cmp(created_a),
                    SidebarSort::AlphabeticalAsc => cmp_ascii_ci(name_a, name_b),
                    SidebarSort::AlphabeticalDesc => cmp_ascii_ci(name_b, name_a),
                })
                .then_with(|| id_a.cmp(id_b))
        });
        let n = keyed.len();
        self.sorted_workspace_ids.truncate(n);
        if self.sorted_workspace_ids.capacity() < n {
            self.sorted_workspace_ids
                .reserve(n - self.sorted_workspace_ids.len());
        }
        for (i, (.., id)) in keyed.into_iter().enumerate() {
            if let Some(slot) = self.sorted_workspace_ids.get_mut(i) {
                slot.clear();
                slot.push_str(id);
            } else {
                self.sorted_workspace_ids.push(id.to_owned());
            }
        }
        self.non_idle_workspace_count = non_idle;
        self.workspaces_version = self.workspaces_version.wrapping_add(1);
        self.sidebar_tree.mark_dirty();
    }

    /// Ordered user message history (oldest to newest) for Up/Down composer recall.
    pub fn composer_history_for(&self, agent_id: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if let Some(tl) = self.timelines.get(agent_id) {
            for row in &tl.rows {
                if let TimelineRowKind::User { text, .. } = &row.kind {
                    let t = text.trim();
                    if !t.is_empty() && out.last().map(String::as_str) != Some(t) {
                        out.push(text.clone());
                    }
                }
            }
        }
        if let Some(sent) = self.sent_history.get(agent_id) {
            for text in sent {
                let t = text.trim();
                if !t.is_empty() && out.last().map(String::as_str) != Some(t) {
                    out.push(text.clone());
                }
            }
        }
        out
    }

    pub fn rebuild_sorted_agents(&mut self) {
        self.subagents = Subagents::new(&self.agents);
        // Rebuild O(1) per-workspace agent index in a single O(A) pass, reusing map capacity.
        let mut ws_index = std::mem::take(&mut self.workspace_index);
        for slot in ws_index.values_mut() {
            slot.top_level_agents.clear();
            slot.all_agent_count = 0;
            slot.best_agent_status = None;
            slot.latest_agent_updated_secs = None;
            slot.waiting_on = 0;
        }
        ws_index.reserve(self.workspaces.len().saturating_sub(ws_index.len()));
        for (id, entry) in &self.agents {
            let Some(ws_id) = entry.snapshot.workspace_id.as_deref() else {
                continue;
            };
            let status = self.agent_status(id);
            let slot = if let Some(slot) = ws_index.get_mut(ws_id) {
                slot
            } else {
                ws_index.entry(ws_id.to_owned()).or_default()
            };
            slot.all_agent_count += 1;
            slot.waiting_on += entry.snapshot.workspace_waits_for();
            slot.best_agent_status = Some(match slot.best_agent_status {
                Some(prev) => prev.min(status),
                None => status,
            });
            if let Some(secs) = entry.updated_secs {
                slot.latest_agent_updated_secs = Some(match slot.latest_agent_updated_secs {
                    Some(prev) => prev.max(secs),
                    None => secs,
                });
            }
            if self.subagents.owner(id).is_none() && !self.subagents.is_orphan(id) {
                slot.top_level_agents.push(id.clone());
            }
        }
        ws_index.retain(|_, slot| slot.all_agent_count > 0);
        for slot in ws_index.values_mut() {
            if slot.top_level_agents.len() > 1 {
                slot.top_level_agents.sort_by(|a, b| {
                    let ca = self.agents[a].snapshot.created_at.as_deref();
                    let cb = self.agents[b].snapshot.created_at.as_deref();
                    ca.cmp(&cb).then_with(|| a.cmp(b))
                });
            }
        }
        self.workspace_index = ws_index;

        let sort_mode = self.config.sidebar_sort;
        let mut keyed: Vec<_> = self
            .agents
            .iter()
            .map(|(id, entry)| {
                let status = self.agent_status(id);
                let sort_status = match sort_mode {
                    SidebarSort::StatusPriority => status,
                    _ => AgentStatus::Idle,
                };
                (!self.pinned_ids.contains(id), sort_status, status, entry, id.as_str())
            })
            .collect();
        keyed.sort_unstable_by(
            |(unpinned_a, status_a, _, a, id_a), (unpinned_b, status_b, _, b, id_b)| {
                unpinned_a
                    .cmp(unpinned_b)
                    .then_with(|| match sort_mode {
                        SidebarSort::StatusPriority => status_a
                            .cmp(status_b)
                            .then_with(|| b.snapshot.updated_at.cmp(&a.snapshot.updated_at)),
                        SidebarSort::UpdatedAt => b.snapshot.updated_at.cmp(&a.snapshot.updated_at),
                        SidebarSort::CreatedAt => b.snapshot.created_at.cmp(&a.snapshot.created_at),
                        SidebarSort::AlphabeticalAsc => a.title_lower.cmp(&b.title_lower),
                        SidebarSort::AlphabeticalDesc => b.title_lower.cmp(&a.title_lower),
                    })
                    .then_with(|| id_a.cmp(id_b))
            },
        );
        let n = keyed.len();
        self.sorted_agent_ids.truncate(n);
        if self.sorted_agent_ids.capacity() < n {
            self.sorted_agent_ids
                .reserve(n - self.sorted_agent_ids.len());
        }
        let mut listed_len = 0usize;
        let mut non_idle_agents = 0usize;
        self.attention_rows.clear();
        self.running_agent_ids.clear();
        for (i, (_, _, status, _, id)) in keyed.into_iter().enumerate() {
            let is_running = self.agents.get(id).is_some_and(|a| a.snapshot.is_running());
            if is_running {
                self.running_agent_ids.push(id.to_owned());
            }
            if let Some(slot) = self.sorted_agent_ids.get_mut(i) {
                slot.clear();
                slot.push_str(id);
            } else {
                self.sorted_agent_ids.push(id.to_owned());
            }
            if self.listed_agent(id) == id && !self.is_left_out(id) {
                if status != AgentStatus::Idle {
                    non_idle_agents += 1;
                    self.attention_rows.push((id.to_owned(), status));
                }
                if let Some(slot) = self.listed_agent_ids.get_mut(listed_len) {
                    slot.clear();
                    slot.push_str(id);
                } else {
                    self.listed_agent_ids.push(id.to_owned());
                }
                listed_len += 1;
            }
        }
        self.listed_agent_ids.truncate(listed_len);
        self.attention_rows
            .sort_by_key(|(_, status)| Self::attention_priority(*status));
        self.non_idle_agent_count = non_idle_agents;
        self.non_idle_subagents = self.lists_subagents();
        self.attention_agents_len = self.agents.len();
        self.attention_listed_len = self.listed_agent_ids.len();
        if !self.workspaces.is_empty() {
            self.non_idle_workspace_count = self
                .workspaces
                .keys()
                .filter(|id| self.workspace_status(id) != AgentStatus::Idle)
                .count();
        }
        self.agents_version = self.agents_version.wrapping_add(1);
        self.sidebar_tree.mark_dirty();
    }

    fn record_skill_read(&mut self, agent: &str, item: &TimelineItem, timestamp: &str, provider: &str) -> bool {
        let Some((path, call, output_bytes)) = observed_skill_read(item) else {
            return false;
        };
        let entry = self.agents.get(agent);
        let context = crate::skills::ReadContext {
            project: entry.map(|entry| entry.project_label.as_str()),
            provider: if provider.is_empty() {
                entry.map(|entry| entry.snapshot.provider.as_str())
            } else {
                Some(provider)
            },
            output_bytes,
        };
        self.skills.observe_read(path, agent, call, timestamp, context)
    }

    /// An agent under the name its project has here, which can differ from that of its folder.
    pub(crate) fn agent_entry(&self, snapshot: AgentSnapshot, project: Option<ProjectPlacement>) -> AgentEntry {
        let mut entry = AgentEntry::from_snapshot(snapshot, project);
        if let Some(name) = self.custom_project_name_for_cwd(&entry.snapshot.cwd) {
            entry.project_label = name.to_owned();
        }
        entry
    }

    pub fn custom_project_name_for_cwd(&self, cwd: &str) -> Option<&str> {
        let norm = cwd.trim_end_matches('/');
        self.project_by_root
            .get(norm)
            .and_then(|pid| self.projects.get(pid))
            .map(ProjectDescriptor::effective_name)
    }

    pub fn clear_host_state(&mut self) {
        self.arena.disconnected();
        self.spydr.disconnected();
        self.bug_reports.disconnected();
        self.unanswered.clear();
        self.pending_control_requests.clear();
        self.pending_archives.clear();
        self.pending_detaches.clear();
        self.pending_permission_responses.clear();
        self.pending_workspace_archives.clear();
        self.pending_workspace_pins.clear();
        self.pending_project_removals.clear();
        self.daybreak_in_flight.clear();
        self.in_flight_switches.clear();
        self.pinned_ids.clear();
        self.toast_undo = None;
        self.queue = Default::default();
        self.stopping_work.clear();
        self.background_work.clear();
        self.confirmed_daemon_config = None;
        self.pending_daemon_config_saves = 0;
        self.daemon_db_compact.in_flight = false;
        self.daemon_db_compact.mode = None;
        self.daemon_db_compact.seq = self.daemon_db_compact.seq.wrapping_add(1);
        self.account_changes.switching_agents.clear();
        self.account_changes.in_flight_mutations = 0;
        self.rtt = None;
        self.rtt_history.clear();
        self.agent_data.reset_host();
        self.graph.reset_host();
        self.budget_notices = Default::default();
        self.workspaces.clear();
        self.checkout_statuses.clear();
        self.checkout_status_requested.clear();
        self.empty_projects.clear();
        self.add_project = AddProjectState::default();
        self.creating = false;
        self.new_workspace_sent_prompt = None;
        self.remote_images.clear();
        self.new_workspace.workspace_id = None;
        self.new_workspace.set_project(None, String::new());
        self.sorted_workspace_ids.clear();
        self.workspace_own_updated_secs.clear();
        self.workspace_index.clear();
        self.non_idle_workspace_count = 0;
        self.workspaces_version = self.workspaces_version.wrapping_add(1);
        self.selected_workspace_id = None;
        self.active_agent_by_workspace.clear();
        self.busy_workspaces.clear();
        self.agents.clear();
        self.rename_drafts.clear();
        self.sorted_agent_ids.clear();
        self.listed_agent_ids.clear();
        self.attention_rows.clear();
        self.running_agent_ids.clear();
        self.attention_agents_len = 0;
        self.attention_listed_len = 0;
        self.non_idle_agent_count = 0;
        self.agents_version = self.agents_version.wrapping_add(1);
        self.subagents = Subagents::default();
        self.open_tabs.clear();
        self.tab_order.clear();
        self.closed_tabs.clear();
        self.closing_tabs.clear();
        self.cancelling_closed_tabs.clear();
        self.tab_groups = TabGroupsState::default();
        self.split_layout = None;
        self.split_terminal_docks.clear();
        self.pending_terminal_pane = None;
        self.browser.pane_url_drafts.clear();
        self.browser.pending_split_pane = None;
        self.broadcast.clear();
        self.last_connected_hostname = None;
        self.selected_agent_id = None;
        self.sent_history.clear();
        self.history_cursor = None;
        self.history_saved_draft.clear();
        self.timelines.clear();
        self.timelines_to_load.clear();
        self.provider_subagents.clear();
        self.provider_subagent_timelines.clear();
        self.provider_subagent_listed.clear();
        self.provider_subagent_rate_limit_checked.clear();
        self.provider_subagent_rate_limited.clear();
        self.viewing_provider_subagent = None;
        self.sync_timeline_cache_daemon(None);
        self.hovered_agent = None;
        self.projects.clear();
        self.project_by_root.clear();
        self.project_icons.clear();
        self.project_icons_version = self.project_icons_version.wrapping_add(1);
        self.project_icon_colors.clear();
        self.graph.invalidate_projects();
        self.plugins.clear();
        self.gallery = Default::default();
        self.plugin_catalog.clear();
        self.board = Default::default();
        self.cua = Default::default();
        self.plugin_logs.clear();
        self.daemon_config = None;
        self.daemon_drafts = Default::default();
        self.voice_models = Default::default();
        self.voice_drafts = Default::default();
        self.staged_switches.clear();
        self.yolo_mode = false;
        self.yolo_until = None;
        self.yolo_confirm_open = false;
        self.yolo_plugin = None;
        self.yolo_approved.clear();
        self.yolo_audit_log.clear();
        self.yolo_total_approved = 0;
        self.subscriptions = SubscriptionsStateView::default();
        self.subscriptions_refreshing = false;
        self.subscriptions_revision = self.subscriptions_revision.wrapping_add(1);
        self.aliases = AliasesState::default();
        self.cleanup = CleanupState::default();
        self.cleanup_initial_scanned = false;
        self.schedules = SchedulesState::default();
        self.session_import.reset();
        self.on_agents = OnAgents::OpenFirst;
        self.open_first_later = false;
        self.workspace_panels.clear();
        self.explorer = ExplorerState {
            active_tab: self.explorer.active_tab,
            ..ExplorerState::default()
        };
        self.sidebar_tree.mark_dirty();
    }

    /// Saves the current composer draft under `prev_id` and restores the draft for `next_id`.
    fn swap_draft(&mut self, prev_id: Option<&str>, next_id: Option<&str>) {
        if prev_id == next_id {
            return;
        }
        if let Some(pid) = prev_id {
            if self.composer_text.is_empty() && self.pasted_images.is_empty() {
                self.drafts.remove(pid);
            } else {
                self.drafts.insert(
                    pid.to_owned(),
                    ComposerDraft {
                        text: std::mem::take(&mut self.composer_text),
                        images: std::mem::take(&mut self.pasted_images),
                    },
                );
            }
        }
        if let Some(nid) = next_id
            && let Some(draft) = self.drafts.remove(nid)
        {
            self.composer_text = draft.text;
            self.pasted_images = draft.images;
        }
    }

    /// Puts a refused message or command back before what has been typed since.
    pub(crate) fn restore_draft(&mut self, agent_id: &str, mut draft: ComposerDraft) {
        let selected = self.selected_agent_id.as_deref() == Some(agent_id);
        let (text, images) = if selected {
            (&mut self.composer_text, &mut self.pasted_images)
        } else {
            let kept = self.drafts.entry(agent_id.to_owned()).or_default();
            (&mut kept.text, &mut kept.images)
        };
        if !draft.text.is_empty() && !text.is_empty() {
            draft.text.push_str("\n\n");
        }
        text.insert_str(0, &draft.text);
        images.splice(0..0, draft.images);
    }

    fn take_back(
        &mut self,
        client_message_id: &str,
        agent_id: &str,
        draft: ComposerDraft,
        previous_status: Option<String>,
    ) {
        self.restore_draft(agent_id, draft);
        if let Some(prev) = previous_status
            && let Some(entry) = self.agents.get_mut(agent_id)
            && entry.snapshot.status == "running"
        {
            entry.snapshot.status = prev;
            if !entry.snapshot.is_running() {
                self.running_agent_ids.retain(|id| id != agent_id);
            }
        }
        if let Some(tl) = self.timelines.get_mut(agent_id) {
            tl.rows.retain(|row| {
                !matches!(&row.kind, TimelineRowKind::User { sent: Some(id), .. } if id == client_message_id)
            });
            tl.rebuild_indices();
        }
        // The daemon may have kept the message, and the agent still shows as running.
        self.fetch_timeline(agent_id);
        self.send_cmd(UiCommand::RefreshAll);
    }

    /// Closes a tab and selects its neighbour cleanly, fetching/subscribing it.
    pub fn close_tab(&mut self, id: &str) {
        let visible_before = self.visual_workspace_tabs();
        let vis_pos = visible_before.iter().position(|t| t == id);
        let parent_for_redirect = self
            .agents
            .get(id)
            .and_then(|a| crate::subagents::parent_id(&a.snapshot))
            .map(ToOwned::to_owned)
            .filter(|p| p != id && self.agents.contains_key(p) && !self.closed_tabs.contains(p));
        let remaining_split_content = self.drop_tab(id);
        if self.selected_agent_id.as_deref() == Some(id) {
            let remaining: Vec<String> = visible_before
                .into_iter()
                .filter(|t| t != id && self.agents.contains_key(t))
                .collect();
            let next = parent_for_redirect.or_else(|| {
                vis_pos.and_then(|idx| {
                    remaining
                        .get(idx)
                        .or_else(|| idx.checked_sub(1).and_then(|i| remaining.get(i)))
                        .cloned()
                })
            });
            if let Some(next_id) = next {
                self.select_agent(next_id);
            } else {
                self.swap_draft(Some(id), None);
                self.selected_agent_id = None;
                if let Some(ws_id) = self.selected_workspace_id.as_deref() {
                    self.active_agent_by_workspace.remove(ws_id);
                }
            }
        }
        if !self.is_split()
            && let Some(content) = remaining_split_content
            && !content.is_agent()
        {
            self.open_single_content(content);
        }
        self.subscribe_timelines();
    }

    /// Takes the tab of a missing agent out of the strip. If the agent returns, so does the tab,
    /// unless the user had closed it.
    fn forget_tab(&mut self, id: &str) {
        let closed = self.closed_tabs.contains(id);
        self.close_tab(id);
        if !closed {
            self.closed_tabs.remove(id);
        }
    }

    /// Removes tab from strip (keeps draft for reopening via sidebar).
    /// Returns the surviving split pane content if closing this tab collapsed a split layout.
    fn drop_tab(&mut self, id: &str) -> Option<PaneContent> {
        self.closed_tabs.insert(id.to_owned());
        self.closing_tabs.remove(id);
        self.open_tabs.retain(|t| t != id);
        self.tab_groups.remove_tab(id);
        self.tab_groups.unpin(id);
        self.broadcast.remove_target(id);
        let mut remaining_single = None;
        if let Some(mut layout) = self.split_layout.take() {
            let mut keep_split = true;
            while let Some(pane_id) = layout.pane_for_agent(id) {
                if let Some(rem) = layout.close_pane_content(pane_id) {
                    keep_split = false;
                    remaining_single = rem;
                    break;
                }
            }
            if keep_split {
                self.split_layout = Some(layout);
            } else {
                self.clear_split_docks();
            }
        }
        forget(&reading_key(id));
        if let Some(tl) = self.timelines.get_mut(id) {
            tl.current = false;
        }
        remaining_single
    }

    /// Brings back the closed tabs of a workspace.
    pub fn reopen_tabs(&mut self, workspace_id: String) {
        for id in self.workspace_agents(&workspace_id) {
            self.closed_tabs.remove(&id);
            self.cancelling_closed_tabs.remove(&id);
        }
        self.select_workspace(workspace_id);
    }

    pub(crate) fn active_provider_subagents(&self, parent_id: &str) -> usize {
        self.provider_subagents_of(parent_id)
            .iter()
            .filter(|desc| !desc.is_archived() && desc.agent_status() == AgentStatus::Running)
            .count()
    }

    pub(crate) fn agent_is_actively_working(&self, agent_id: &str) -> bool {
        let Some(agent) = self.agents.get(agent_id).map(|a| &a.snapshot) else {
            return false;
        };
        agent.is_running()
            || agent.has_pending_permissions()
            || agent.background_tasks() > 0
            || self.active_provider_subagents(agent_id) > 0
    }

    pub(crate) fn tab_has_active_work(&self, agent_id: &str) -> bool {
        self.agent_is_actively_working(agent_id) || self.unfinished_below(agent_id) > 0
    }

    fn is_panel_managed_agent(&self, agent_id: &str) -> bool {
        self.spydr.owns(agent_id) || self.bug_reports.owns(agent_id)
    }

    /// Reopens a closed top-level tab whenever its agent is actively working so running work never
    /// continues unseen. Returns `true` when the tab was reopened.
    pub(crate) fn sync_closed_tab_activity(&mut self, agent_id: &str) -> bool {
        if !self.tab_has_active_work(agent_id) {
            self.cancelling_closed_tabs.remove(agent_id);
            return false;
        }
        if self.cancelling_closed_tabs.contains(agent_id)
            || !self.closed_tabs.contains(agent_id)
            || self.is_panel_managed_agent(agent_id)
            || self.subagents.owner(agent_id).is_some()
        {
            return false;
        }
        self.closed_tabs.remove(agent_id);
        if !self.open_tabs.contains(&agent_id.to_owned()) {
            self.open_tabs.push(agent_id.to_owned());
        }
        self.changes.pane(crate::pane::Pane::Tabs);
        self.changes.pane(crate::pane::Pane::Sidebar);
        true
    }

    fn reopen_working_tabs(&mut self) {
        if self.closed_tabs.is_empty() && self.cancelling_closed_tabs.is_empty() {
            return;
        }
        let ids: Vec<String> = self
            .closed_tabs
            .iter()
            .chain(self.cancelling_closed_tabs.iter())
            .cloned()
            .collect();
        let mut reopened = false;
        for id in ids {
            reopened |= self.sync_closed_tab_activity(&id);
        }
        if reopened {
            self.subscribe_timelines();
        }
    }

    /// Closes every idle visible tab in the current strip except `keep_id`. Running tabs stay open.
    pub fn close_other_tabs(&mut self, keep_id: &str) {
        let mut to_close = Vec::new();
        let mut skipped = 0usize;
        for id in self.displayed_workspace_tabs() {
            if id == keep_id {
                continue;
            }
            if self.tab_has_active_work(&id) {
                skipped += 1;
            } else {
                to_close.push(id);
            }
        }
        for id in to_close {
            self.drop_tab(&id);
        }
        if self.agents.contains_key(keep_id) {
            self.select_agent(keep_id.to_owned());
        }
        if skipped > 0 {
            self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
        }
        self.subscribe_timelines();
    }

    /// Closes every idle visible tab to the right of `anchor_id`. Running tabs stay open.
    pub fn close_tabs_to_right(&mut self, anchor_id: &str) {
        let tabs = self.tab_groups.visual_tabs(&self.displayed_workspace_tabs());
        let Some(pos) = tabs.iter().position(|t| t == anchor_id) else {
            return;
        };
        let mut to_close = Vec::new();
        let mut skipped = 0usize;
        for id in &tabs[pos + 1..] {
            if self.tab_has_active_work(id) {
                skipped += 1;
            } else {
                to_close.push(id.clone());
            }
        }
        if to_close.is_empty() {
            if skipped > 0 {
                self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
            }
            return;
        }
        let closing_selected = self
            .selected_agent_id
            .as_deref()
            .is_some_and(|sel| to_close.iter().any(|id| id == sel));
        for id in &to_close {
            self.drop_tab(id);
        }
        if closing_selected && self.agents.contains_key(anchor_id) {
            self.select_agent(anchor_id.to_owned());
        }
        if skipped > 0 {
            self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
        }
        self.subscribe_timelines();
    }

    pub fn tab_filter_query(&self) -> Option<&str> {
        let query = self.sidebar_filter.trim();
        (self.filter_open_tabs && !query.is_empty()).then_some(query)
    }

    fn tab_matches_query(&self, id: &str, query: &str) -> bool {
        self.agents.get(id).is_some_and(|entry| entry.matches(query))
    }

    pub fn workspace_tab_match_count(&self) -> (usize, usize) {
        let query = self.sidebar_filter.trim().to_ascii_lowercase();
        let tabs = self.workspace_tabs();
        let matching = tabs.iter().filter(|id| self.tab_matches_query(id, &query)).count();
        (matching, tabs.len())
    }

    pub fn displayed_workspace_tabs(&self) -> Vec<String> {
        let query = self.tab_filter_query().map(str::to_ascii_lowercase);
        let mut tabs = self.workspace_tabs();
        tabs.retain(|id| self.tab_matches_query(id, query.as_deref().unwrap_or_default()));
        tabs
    }

    /// Visual tab order for the active workspace after grouping tabs beside their group chips.
    pub fn visual_workspace_tabs(&self) -> Vec<String> {
        self.tab_groups.visual_tabs(&self.workspace_tabs())
    }

    /// Saves a new tab order for the active workspace (or `open_tabs` when no workspace is active).
    pub fn set_workspace_tab_order(&mut self, order: Vec<String>) {
        if let Some(ws_id) = self.selected_workspace_id.clone() {
            let mut deduped = Vec::with_capacity(order.len());
            let mut seen: HashSet<String> = HashSet::with_capacity(order.len());
            for id in order {
                if seen.insert(id.clone()) {
                    deduped.push(id);
                }
            }
            if let Some(prev) = self.tab_order.get(&ws_id) {
                for id in prev {
                    if self.agents.contains_key(id) && seen.insert(id.clone()) {
                        deduped.push(id.clone());
                    }
                }
            }
            self.tab_order.insert(ws_id, deduped);
        } else {
            let mut next = Vec::with_capacity(self.open_tabs.len());
            let mut seen: HashSet<String> = HashSet::with_capacity(self.open_tabs.len());
            for id in order {
                if self.open_tabs.contains(&id) && seen.insert(id.clone()) {
                    next.push(id);
                }
            }
            for id in &self.open_tabs {
                if seen.insert(id.clone()) {
                    next.push(id.clone());
                }
            }
            self.open_tabs = next;
        }
    }

    /// Reorders a pinned tab among pins or updates an unpinned tab’s order and group.
    pub fn reorder_tab(
        &mut self,
        tab_id: &str,
        new_visual_order: Vec<String>,
        target_group: Option<(&str, usize)>,
    ) {
        if self.tab_groups.is_pinned(tab_id) {
            self.tab_groups.reorder_pins(&new_visual_order);
            return;
        }
        match target_group {
            Some((group_id, member_idx)) => {
                self.tab_groups.add_tab_at(tab_id, group_id, member_idx);
            }
            None => {
                self.tab_groups.remove_tab(tab_id);
            }
        }
        self.set_workspace_tab_order(new_visual_order);
    }

    /// Returns the `PaneContent` currently shown in the single-pane main area.
    pub fn current_view_content(&self) -> Option<PaneContent> {
        match self.active_view {
            ActiveView::Terminal => Some(PaneContent::terminal(
                self.terminal_tabs.selected.clone(),
                self.terminal_tabs.workspace.clone().or_else(|| self.selected_workspace_id.clone()),
            )),
            ActiveView::Browser => Some(PaneContent::browser(
                self.browser.selected_tab_id.clone(),
            )),
            ActiveView::Conversation => self
                .selected_agent_id
                .clone()
                .filter(|id| self.agents.contains_key(id))
                .map(PaneContent::agent),
            _ => self
                .selected_agent_id
                .clone()
                .filter(|id| self.agents.contains_key(id))
                .map(PaneContent::agent),
        }
    }

    fn is_valid_pane_content(&self, content: &PaneContent) -> bool {
        match content {
            PaneContent::Agent { id } => self.agents.contains_key(id),
            PaneContent::Terminal { .. } => true,
            PaneContent::Browser { .. } => true,
            PaneContent::Cua { .. } => self.cua_available(),
            PaneContent::Unknown => false,
        }
    }

    fn ensure_content_loaded_for_pane(&mut self, content: &PaneContent) {
        match content {
            PaneContent::Agent { id } => self.ensure_agent_loaded_for_pane(id),
            PaneContent::Terminal { .. } => self.sync_terminal_tabs(),
            PaneContent::Browser { .. } => {
                if let Some(handle) = &self.browser.handle {
                    handle.send(crate::browser::BrowserCommand::EnsureStarted);
                }
            }
            PaneContent::Cua { .. } => self.sync_cua(self.show_right_explorer && !self.focus_mode),
            PaneContent::Unknown => {}
        }
    }

    /// Activates `content` as the standalone view (after exiting split mode or dropping on Center).
    fn open_single_content(&mut self, content: PaneContent) {
        match content {
            PaneContent::Agent { id } => {
                if self.agents.contains_key(&id) {
                    self.select_agent(id);
                }
            }
            PaneContent::Terminal { id, .. } => {
                self.quick_terminal.hide();
                if let Some(tid) = id {
                    self.terminal_tabs.selected = Some(tid);
                }
                self.open_terminal_tabs();
            }
            PaneContent::Browser { id } => {
                self.open_browser_view();
                if let Some(bid) = id {
                    self.browser.selected_tab_id = Some(bid.clone());
                    if let Some(ref handle) = self.browser.handle {
                        handle.send(crate::browser::BrowserCommand::SelectTab { browser_id: bid });
                    }
                }
            }
            PaneContent::Cua { .. } => {
                self.active_view = ActiveView::Conversation;
                self.open_cua_explorer();
            }
            PaneContent::Unknown => {}
        }
    }

    /// Drops any `PaneContent` (Agent, Terminal, Browser, or CUA) into a split drop `zone` of
    /// `target_pane` (or the active view when `None`).
    pub fn drop_content_into_split(
        &mut self,
        content: PaneContent,
        target_pane: Option<u64>,
        zone: SplitDropZone,
    ) {
        if !self.is_valid_pane_content(&content) {
            return;
        }
        if let Some(pane_id) = target_pane
            && self.is_split_visible()
        {
            self.active_view = ActiveView::Conversation;
            let shown_in = self
                .split_layout
                .as_ref()
                .and_then(|layout| layout.pane_for_content(&content));
            if let Some(source) = shown_in.filter(|source| *source != pane_id) {
                self.drop_pane_into_split(source, pane_id, zone);
                return;
            }
            if zone == SplitDropZone::Center {
                self.set_split_pane_content(pane_id, content);
                return;
            }
            let left_behind = shown_in.and_then(|_| self.next_unshown_content(Some(&content)));
            if let Some(layout) = &mut self.split_layout {
                layout.split_pane_content_at(pane_id, zone, Some(content.clone()));
                if left_behind.is_some() {
                    layout.set_pane_content(pane_id, left_behind.clone());
                }
            }
            if let Some(ref behind) = left_behind {
                self.ensure_content_loaded_for_pane(behind);
            }
            self.ensure_content_loaded_for_pane(&content);
            self.sync_selection_to_active_pane();
            self.subscribe_timelines();
            self.changes.everything();
            return;
        }
        if zone == SplitDropZone::Center {
            self.open_single_content(content);
            return;
        }
        let mut existing = self.current_view_content();
        if existing.is_none() {
            self.open_single_content(content);
            return;
        }
        if existing.as_ref().is_some_and(|e| e.same_target(&content)) {
            existing = self.next_unshown_content(Some(&content)).or(existing);
        }
        if self.split_layout.is_some() {
            self.clear_split_docks();
        }
        self.active_view = ActiveView::Conversation;
        self.split_layout = Some(SplitLayout::new_split_content_at(
            existing.clone(),
            Some(content.clone()),
            zone,
        ));
        if let Some(ref ex) = existing {
            self.ensure_content_loaded_for_pane(ex);
        }
        self.ensure_content_loaded_for_pane(&content);
        self.sync_selection_to_active_pane();
        self.subscribe_timelines();
        self.changes.everything();
    }

    /// Drops `agent_id` into a split drop `zone` of `target_pane` (or the active view when `None`).
    /// An agent that has a pane moves, and what it leaves behind shows the next open tab.
    pub fn drop_tab_into_split(
        &mut self,
        agent_id: String,
        target_pane: Option<u64>,
        zone: SplitDropZone,
    ) {
        self.drop_content_into_split(PaneContent::agent(agent_id), target_pane, zone);
    }

    /// Moves `source_pane` to `zone` of `target_pane` in the active split layout.
    pub fn drop_pane_into_split(&mut self, source_pane: u64, target_pane: u64, zone: SplitDropZone) {
        let changed = self
            .split_layout
            .as_mut()
            .is_some_and(|layout| layout.move_pane(source_pane, target_pane, zone));
        if changed {
            if zone == SplitDropZone::Center {
                let a = self.browser.pane_url_drafts.remove(&source_pane);
                let b = self.browser.pane_url_drafts.remove(&target_pane);
                if let Some(draft) = b {
                    self.browser.pane_url_drafts.insert(source_pane, draft);
                }
                if let Some(draft) = a {
                    self.browser.pane_url_drafts.insert(target_pane, draft);
                }
            }
            self.sync_selection_to_active_pane();
            self.subscribe_timelines();
            self.changes.everything();
        }
    }

    /// Drops an entire tab group into the split view area.
    pub fn drop_group_into_split(
        &mut self,
        group_id: &str,
        target_pane: Option<u64>,
        zone: SplitDropZone,
    ) {
        let members: Vec<String> = self
            .tab_groups
            .get(group_id)
            .map(|g| {
                g.members
                    .iter()
                    .filter(|id| self.agents.contains_key(*id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        match members.as_slice() {
            [] => {}
            [only] => self.drop_tab_into_split(only.clone(), target_pane, zone),
            _ => {
                let axis = zone.axis().unwrap_or(SplitAxis::Horizontal);
                self.split_agents(members, axis);
            }
        }
    }

    pub fn create_tab_group(
        &mut self,
        initial_tab: Option<String>,
        name: Option<String>,
    ) -> String {
        self.tab_groups.create_group(initial_tab, name)
    }

    pub fn add_tab_to_group(&mut self, tab_id: &str, group_id: &str) {
        self.tab_groups.add_tab(tab_id, group_id);
    }

    pub fn remove_tab_from_group(&mut self, tab_id: &str) {
        self.tab_groups.remove_tab(tab_id);
    }

    pub fn toggle_tab_group_collapsed(&mut self, group_id: &str) {
        self.tab_groups.toggle_collapsed(group_id);
    }

    pub fn rename_tab_group(&mut self, group_id: &str, name: String) {
        self.tab_groups.rename(group_id, name);
    }

    pub fn set_tab_group_color(&mut self, group_id: &str, color: TabGroupColor) {
        self.tab_groups.set_color(group_id, color);
    }

    pub fn ungroup_tabs(&mut self, group_id: &str) {
        self.tab_groups.ungroup(group_id);
    }

    pub fn close_tab_group(&mut self, group_id: &str) {
        let members = self
            .tab_groups
            .get(group_id)
            .map(|g| g.members.clone())
            .unwrap_or_default();
        self.tab_groups.ungroup(group_id);
        let mut skipped = 0usize;
        for id in members {
            if self.tab_has_active_work(&id) {
                skipped += 1;
            } else {
                self.close_tab(&id);
            }
        }
        if skipped > 0 {
            self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
        }
    }

    pub fn is_split(&self) -> bool {
        self.split_layout.is_some()
    }

    /// Whether a multi-pane split layout is currently visible on screen.
    pub fn is_split_visible(&self) -> bool {
        self.active_view == ActiveView::Conversation && self.split_layout.is_some()
    }

    fn clear_split_docks(&mut self) {
        let pane_ids: Vec<u64> = self.split_terminal_docks.keys().copied().collect();
        for pid in pane_ids {
            self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
        }
        self.split_terminal_docks.clear();
        self.browser.pane_url_drafts.clear();
    }

    /// Whether the panels show a workspace only in the list of the sidebar.
    fn only_lists(&self, workspace: &str) -> bool {
        let is_in_it = |id: &String| {
            self.agents.get(id).is_some_and(|entry| entry.snapshot.workspace_id.as_deref() == Some(workspace))
        };
        self.workspaces.contains_key(workspace)
            && self.selected_workspace_id.as_deref() != Some(workspace)
            && !self.selected_agent_id.iter().chain(&self.split_visible_agents()).any(is_in_it)
    }

    /// Notes that another history of an agent changes what shows it.
    fn note_history(&mut self, agent: &str) {
        use crate::pane::Pane;
        self.changes.rows(agent, 0);
        if self.shows_conversation(agent) {
            [Pane::Composer, Pane::Explorer, Pane::Tabs].into_iter().for_each(|pane| self.changes.pane(pane));
        } else if self.explorer_workspace_id().is_some_and(|ws| {
            self.agents
                .get(agent)
                .and_then(|a| a.snapshot.workspace_id.as_deref())
                == Some(ws)
        }) && self
            .timelines
            .get(agent)
            .is_some_and(|tl| !tl.task_items().is_empty())
        {
            self.changes.pane(Pane::Explorer);
        }
    }

    /// Marks UI regions changed by an agent update relative to `before`.
    fn note_agent_update(&mut self, id: &str, before: Option<AgentEntry>) {
        let (Some(mut before), Some(entry)) = (before, self.agents.get(id)) else {
            self.changes.everything();
            return;
        };
        let now = &entry.snapshot;
        let mut was = std::mem::take(&mut before.snapshot);
        was.updated_at.clone_from(&now.updated_at);
        was.last_usage.clone_from(&now.last_usage);
        was.session_metrics.clone_from(&now.session_metrics);
        let is_named_as_before = before.project_label == entry.project_label && before.project == entry.project;
        let is_shown = self.shows_conversation(id)
            || self.subagents.owner(id).is_some()
            || !self.subagents.of(id).is_empty();
        // Without an open conversation the agents are listed in its place.
        if !is_named_as_before || self.selected_agent_id.is_none() || is_shown && was != *now {
            self.changes.everything();
            return;
        }
        if is_shown {
            self.changes.pane(crate::pane::Pane::Composer);
            // Last turn footer shows what it used (`timeline.rs` dirties `turn_start` separately).
            if let Some(tl) = self.timelines.get(id) {
                let start = tl.last_user_index(tl.rows.len()).unwrap_or(0);
                let footer = tl.rows[start..]
                    .iter()
                    .rposition(|row| {
                        matches!(row.kind, TimelineRowKind::Assistant { .. })
                            || !row.turn_metrics.is_empty()
                    })
                    .map_or_else(|| tl.rows.len().saturating_sub(1), |offset| start + offset);
                self.changes.rows(id, footer);
            }
        } else if was != *now {
            was.status.clone_from(&now.status);
            was.last_error.clone_from(&now.last_error);
            was.last_user_message_at.clone_from(&now.last_user_message_at);
            was.requires_attention = now.requires_attention;
            was.attention_reason.clone_from(&now.attention_reason);
            was.background_work = now.background_work;
            was.waiting_on = now.waiting_on;
            if was != *now {
                self.changes.everything();
                return;
            }
            self.changes.pane(crate::pane::Pane::Tabs);
            if self.explorer.active_tab == ExplorerTab::Tasks
                && self.explorer_workspace_id().is_some()
                && entry.snapshot.workspace_id.as_deref() == self.explorer_workspace_id()
            {
                self.changes.pane(crate::pane::Pane::Explorer);
            }
        }
        let entry = &self.agents[id];
        self.changes.listed(id, entry.snapshot.workspace_id.as_deref());
    }

    /// Whether the page shows the conversation of `agent`.
    pub fn shows_conversation(&self, agent: &str) -> bool {
        self.selected_agent_id.as_deref() == Some(agent) || self.split_visible_agents().iter().any(|id| id == agent)
    }

    pub fn split_visible_agents(&self) -> Vec<String> {
        self.split_layout
            .as_ref()
            .map(SplitLayout::visible_agents)
            .unwrap_or_default()
    }

    pub fn split_visible_contents(&self) -> Vec<PaneContent> {
        self.split_layout
            .as_ref()
            .map(SplitLayout::visible_contents)
            .unwrap_or_default()
    }

    pub fn split_has_agent_pane(&self) -> bool {
        self.split_layout
            .as_ref()
            .is_some_and(SplitLayout::has_agent_pane)
    }

    pub fn is_split_showing_terminal(&self) -> bool {
        self.split_layout.as_ref().is_some_and(SplitLayout::has_terminal)
    }

    pub fn is_split_showing_browser(&self) -> bool {
        self.split_layout.as_ref().is_some_and(SplitLayout::has_browser)
    }

    pub fn is_split_showing_cua(&self) -> bool {
        self.split_layout.as_ref().is_some_and(SplitLayout::has_cua)
    }

    pub fn split_cua_workspace_id(&self) -> Option<&str> {
        let layout = self.split_layout.as_ref()?;
        let pane_id = layout.pane_for_cua()?;
        match layout.content_of_pane(pane_id)? {
            PaneContent::Cua { workspace_id } => workspace_id.as_deref(),
            _ => None,
        }
    }

    pub fn is_split_showing_non_agent(&self) -> bool {
        self.split_layout.as_ref().is_some_and(SplitLayout::has_non_agent)
    }

    pub fn active_split_is_browser(&self) -> bool {
        self.active_view == ActiveView::Conversation
            && self
                .split_layout
                .as_ref()
                .and_then(SplitLayout::active_content)
                .is_some_and(PaneContent::is_browser)
    }

    /// Picks the next open tab (Agent, Terminal, or Browser) not currently visible on screen.
    fn next_unshown_content(&self, exclude: Option<&PaneContent>) -> Option<PaneContent> {
        let mut shown: Vec<PaneContent> = if self.is_split_visible() {
            self.split_visible_contents()
        } else {
            self.current_view_content().into_iter().collect()
        };
        if let Some(ex) = exclude {
            shown.push(ex.clone());
        }
        let is_shown = |cand: &PaneContent| shown.iter().any(|s| s.same_target(cand));

        // 1. Prefer an unshown agent tab (starting after selected_agent_id, including selected_agent_id
        // itself when it is not currently visible, e.g. while viewing Terminal or Browser).
        let visual = self.visual_workspace_tabs();
        if let Some(cur) = self.selected_agent_id.as_deref()
            && self.agents.contains_key(cur)
        {
            let cur_content = PaneContent::agent(cur);
            if !is_shown(&cur_content) {
                return Some(cur_content);
            }
            if let Some(pos) = visual.iter().position(|id| id == cur) {
                let mut after = visual[pos + 1..].iter().chain(&visual[..pos]);
                if let Some(found) = after.find(|id| {
                    self.agents.contains_key(*id) && !is_shown(&PaneContent::agent((*id).clone()))
                }) {
                    return Some(PaneContent::agent(found.clone()));
                }
            }
        }
        for id in visual.into_iter().chain(self.open_tabs.iter().cloned()) {
            let cand = PaneContent::agent(id);
            if self.is_valid_pane_content(&cand) && !is_shown(&cand) {
                return Some(cand);
            }
        }

        // 2. Unshown workspace terminal tabs.
        if cfg!(tpui_ghostty) && self.selected_directory().is_some() {
            let ws = self
                .terminal_tabs
                .workspace
                .clone()
                .or_else(|| self.selected_workspace_id.clone());
            for term in self.tab_terminals() {
                let cand = PaneContent::terminal(Some(term.id.clone()), ws.clone());
                if !is_shown(&cand) {
                    return Some(cand);
                }
            }
        }

        // 3. Unshown browser tabs.
        for tab in &self.browser.tabs {
            let cand = PaneContent::browser(Some(tab.browser_id.clone()));
            if !is_shown(&cand) {
                return Some(cand);
            }
        }

        None
    }

    fn ensure_agent_loaded_for_pane(&mut self, agent_id: &str) {
        self.closed_tabs.remove(agent_id);
        self.cancelling_closed_tabs.remove(agent_id);
        if !self.open_tabs.contains(&agent_id.to_owned()) {
            self.open_tabs.push(agent_id.to_owned());
        }
        if !self.timelines.get(agent_id).is_some_and(|tl| tl.loaded) {
            self.request_cached_timeline(agent_id);
        }
        if !self
            .timelines
            .get(agent_id)
            .is_some_and(|tl| tl.is_actively_fetching() || (tl.loaded && tl.current))
        {
            self.fetch_timeline(agent_id);
        }
    }

    /// Splits the active pane or single view along `axis` with `target` (or the next unshown tab).
    pub fn split_active_content(&mut self, axis: SplitAxis, target: Option<PaneContent>) {
        let was_split_visible = self.is_split_visible();
        let first_before = self.current_view_content();
        let second = target
            .filter(|c| self.is_valid_pane_content(c))
            .or_else(|| self.next_unshown_content(first_before.as_ref()));
        self.active_view = ActiveView::Conversation;
        if was_split_visible
            && let Some(layout) = &mut self.split_layout
        {
            let active = layout.active_pane;
            layout.split_pane_content(active, axis, second.clone());
        } else {
            if self.split_layout.is_some() {
                self.clear_split_docks();
            }
            self.split_layout = Some(SplitLayout::new_split_content(
                first_before.clone(),
                second.clone(),
                axis,
            ));
            if let Some(ref first) = first_before {
                self.ensure_content_loaded_for_pane(first);
            }
        }
        if let Some(ref content) = second {
            self.ensure_content_loaded_for_pane(content);
            self.sync_selection_to_active_pane();
        }
        self.subscribe_timelines();
        self.changes.everything();
    }

    /// Splits the active conversation pane along `axis` with `target_agent` (or the next unshown tab).
    pub fn split_active(&mut self, axis: SplitAxis, target_agent: Option<String>) {
        self.split_active_content(axis, target_agent.map(PaneContent::agent));
    }

    /// Splits a tab from its right-click menu ("Split right" / "Split down").
    /// If `content` is already shown in a visible split pane, splits that pane; if it is the
    /// currently visible single view, splits it with the next unshown tab; otherwise opens
    /// `content` beside the current view or active pane.
    pub fn split_content_tab(&mut self, content: PaneContent, axis: SplitAxis) {
        if !self.is_valid_pane_content(&content) {
            return;
        }
        if self.is_split_visible()
            && let Some(pane_id) = self
                .split_layout
                .as_ref()
                .and_then(|layout| layout.pane_for_content(&content))
        {
            self.split_pane_with_content(pane_id, axis, None);
            return;
        }
        if !self.is_split_visible()
            && self
                .current_view_content()
                .as_ref()
                .is_some_and(|cur| cur.same_target(&content))
        {
            self.split_active_content(axis, None);
        } else {
            self.split_active_content(axis, Some(content));
        }
    }

    /// Opens `content` in a split beside the current view, focusing it if already shown in a visible pane.
    pub fn open_content_in_split(&mut self, content: PaneContent, axis: SplitAxis) {
        if !self.is_valid_pane_content(&content) {
            return;
        }
        if self.is_split_visible()
            && let Some(pane_id) = self
                .split_layout
                .as_ref()
                .and_then(|layout| layout.pane_for_content(&content))
        {
            self.focus_split_pane(pane_id);
            return;
        }
        if !self.is_split_visible()
            && self
                .current_view_content()
                .as_ref()
                .is_some_and(|cur| cur.same_target(&content))
        {
            self.split_active_content(axis, None);
        } else {
            self.split_active_content(axis, Some(content));
        }
    }

    /// Splits a specific pane `pane_id` along `axis` with `target` content.
    pub fn split_pane_with_content(
        &mut self,
        pane_id: u64,
        axis: SplitAxis,
        target: Option<PaneContent>,
    ) {
        let was_split_visible = self.is_split_visible();
        let second = target
            .filter(|c| self.is_valid_pane_content(c))
            .or_else(|| self.next_unshown_content(None));
        self.active_view = ActiveView::Conversation;
        if was_split_visible
            && let Some(layout) = &mut self.split_layout
        {
            layout.split_pane_content(pane_id, axis, second.clone());
            if let Some(ref content) = second {
                self.ensure_content_loaded_for_pane(content);
            }
            self.sync_selection_to_active_pane();
            self.subscribe_timelines();
            self.changes.everything();
        } else {
            self.split_active_content(axis, second);
        }
    }

    /// Splits a specific pane `pane_id` along `axis`.
    pub fn split_pane(&mut self, pane_id: u64, axis: SplitAxis, target_agent: Option<String>) {
        self.split_pane_with_content(pane_id, axis, target_agent.map(PaneContent::agent));
    }

    /// Opens two or more pane contents together in a structured `SplitPreset` layout.
    pub fn apply_split_preset_contents(&mut self, contents: Vec<PaneContent>, preset: SplitPreset) {
        let mut valid = Vec::new();
        for c in contents {
            if self.is_valid_pane_content(&c) && !valid.iter().any(|v: &PaneContent| v.same_target(&c)) {
                valid.push(c);
            }
        }
        if valid.len() < 2 {
            for id in self.visual_workspace_tabs() {
                let candidate = PaneContent::agent(id);
                if self.is_valid_pane_content(&candidate)
                    && !valid.iter().any(|v| v.same_target(&candidate))
                {
                    valid.push(candidate);
                    if valid.len() >= 2 {
                        break;
                    }
                }
            }
        }
        if valid.len() < 2 && cfg!(tpui_ghostty) && self.selected_directory().is_some() {
            let ws = self
                .terminal_tabs
                .workspace
                .clone()
                .or_else(|| self.selected_workspace_id.clone());
            for term in self.tab_terminals() {
                let candidate = PaneContent::terminal(Some(term.id.clone()), ws.clone());
                if !valid.iter().any(|v| v.same_target(&candidate)) {
                    valid.push(candidate);
                    if valid.len() >= 2 {
                        break;
                    }
                }
            }
        }
        if valid.len() < 2 {
            for tab in &self.browser.tabs {
                let candidate = PaneContent::browser(Some(tab.browser_id.clone()));
                if !valid.iter().any(|v| v.same_target(&candidate)) {
                    valid.push(candidate);
                    if valid.len() >= 2 {
                        break;
                    }
                }
            }
        }
        if valid.len() < 2 {
            self.show_toast("Need at least two open tabs for a split layout");
            return;
        }
        let Some(layout) = SplitLayout::from_preset_contents(&valid, preset) else {
            return;
        };
        if self.split_layout.is_some() {
            self.clear_split_docks();
        }
        self.active_view = ActiveView::Conversation;
        self.split_layout = Some(layout);
        for content in &valid {
            self.ensure_content_loaded_for_pane(content);
        }
        self.sync_selection_to_active_pane();
        self.subscribe_timelines();
        self.changes.everything();
    }

    /// Opens two or more agents together in a structured `SplitPreset` layout.
    pub fn apply_split_preset(&mut self, agents: Vec<String>, preset: SplitPreset) {
        let contents = agents.into_iter().map(PaneContent::agent).collect();
        self.apply_split_preset_contents(contents, preset);
    }

    /// Equalizes every divider ratio in the current split layout.
    pub fn equalize_splits(&mut self) {
        if let Some(layout) = &mut self.split_layout {
            layout.equalize_ratios();
        }
    }

    /// Opens two or more agents together in an evenly divided split layout along `axis`.
    pub fn split_agents(&mut self, agents: Vec<String>, axis: SplitAxis) {
        let mut valid = Vec::new();
        for id in agents {
            if self.agents.contains_key(&id) && !valid.contains(&id) {
                valid.push(id);
            }
        }
        if valid.len() < 2 {
            self.show_toast("Need at least two open tabs to split");
            return;
        }
        let Some(layout) = SplitLayout::from_agents(&valid, axis) else {
            return;
        };
        self.active_view = ActiveView::Conversation;
        self.split_layout = Some(layout);
        for id in &valid {
            self.ensure_agent_loaded_for_pane(id);
        }
        self.sync_selection_to_active_pane();
        self.subscribe_timelines();
    }

    /// Focuses `pane_id` in the active split layout and points the composer at its agent (if any).
    pub fn focus_split_pane(&mut self, pane_id: u64) {
        let Some(layout) = &mut self.split_layout else {
            return;
        };
        if layout.active_pane == pane_id || layout.content_of_pane(pane_id).is_none() {
            return;
        }
        layout.active_pane = pane_id;
        let focused_term = match layout.content_of_pane(pane_id) {
            Some(PaneContent::Terminal { id, .. }) => id.clone(),
            _ => None,
        };
        self.sync_selection_to_active_pane();
        if let Some(tid) = focused_term {
            self.focus_terminal_tab(&tid);
        }
        self.changes.pane(crate::pane::Pane::Conversation);
        self.changes.pane(crate::pane::Pane::Tabs);
    }

    /// Cycles focus across split panes by `delta` (+1 or -1).
    pub fn focus_next_split_pane(&mut self, delta: isize) {
        let Some(layout) = &mut self.split_layout else {
            return;
        };
        layout.focus_step_content(delta);
        self.sync_selection_to_active_pane();
        self.changes.pane(crate::pane::Pane::Conversation);
        self.changes.pane(crate::pane::Pane::Tabs);
    }

    /// Assigns `content` (Agent, Terminal, Browser, or CUA) to a specific split pane and focuses it.
    pub fn set_split_pane_content(&mut self, pane_id: u64, content: PaneContent) {
        if !self.is_valid_pane_content(&content) {
            return;
        }
        self.active_view = ActiveView::Conversation;
        if let Some(layout) = &mut self.split_layout {
            layout.set_pane_content(pane_id, Some(content.clone()));
            layout.active_pane = pane_id;
        }
        self.ensure_content_loaded_for_pane(&content);
        self.sync_selection_to_active_pane();
        self.subscribe_timelines();
        self.changes.everything();
    }

    /// Starts a new terminal tab and assigns it to `pane_id` once the daemon creates it.
    pub fn create_terminal_in_pane(&mut self, pane_id: u64) {
        self.sync_terminal_tabs();
        if !self.terminal_tabs.creating
            && let Some(cwd) = self.terminal_tabs.cwd.clone()
        {
            self.quick_terminal.hide();
            self.pending_terminal_pane = Some(pane_id);
            self.terminal_tabs.creating = true;
            self.terminal_tabs.error = None;
            let workspace = self
                .terminal_tabs
                .workspace
                .clone()
                .filter(|id| self.workspaces.contains_key(id));
            let colors = crate::protocol::TerminalColors::from(&self.terminal_palette());
            self.send_cmd(UiCommand::CreateTerminal {
                cwd,
                workspace,
                rows: 24,
                cols: 80,
                colors,
                quick: None,
            });
        }
    }

    /// Opens a new blank browser tab and assigns it to `pane_id` once the browser engine reports it.
    pub fn create_browser_in_pane(&mut self, pane_id: u64) {
        if let Some(ref handle) = self.browser.handle {
            let ws_id = self
                .selected_workspace_id
                .clone()
                .unwrap_or_else(|| "default".to_owned());
            self.browser.pending_split_pane = Some(pane_id);
            self.browser.focus_url_bar_pane = Some(pane_id);
            handle.send(crate::browser::BrowserCommand::EnsureStarted);
            handle.send(crate::browser::BrowserCommand::OpenTab {
                workspace_id: ws_id,
                url: "about:blank".to_owned(),
                activate: true,
            });
        }
    }

    /// Closes any split panes displaying `browser_id`, exiting split mode if fewer than 2 remain.
    pub fn remove_browser_from_splits(&mut self, browser_id: &str) {
        let Some(mut layout) = self.split_layout.take() else {
            return;
        };
        let mut remaining_single = None;
        let mut keep_split = true;
        while let Some(pane_id) = layout.pane_for_browser(browser_id) {
            if let Some(rem) = layout.close_pane_content(pane_id) {
                keep_split = false;
                remaining_single = rem;
                break;
            }
        }
        if keep_split {
            self.split_layout = Some(layout);
            self.sync_selection_to_active_pane();
        } else if let Some(content) = remaining_single {
            self.open_single_content(content);
        }
        self.subscribe_timelines();
    }

    /// Closes a split pane, exiting split mode if fewer than two panes remain.
    pub fn close_split_pane(&mut self, pane_id: u64) {
        if self.split_terminal_docks.contains_key(&pane_id) {
            self.observe_terminal_slot(TerminalSlot::SplitPane(pane_id), None, 24, 80);
            self.split_terminal_docks.remove(&pane_id);
        }
        self.browser.pane_url_drafts.remove(&pane_id);
        let Some(mut layout) = self.split_layout.take() else {
            return;
        };
        if let Some(remaining) = layout.close_pane_content(pane_id) {
            if let Some(content) = remaining {
                self.open_single_content(content);
            }
        } else {
            self.split_layout = Some(layout);
            self.sync_selection_to_active_pane();
        }
        self.subscribe_timelines();
        self.changes.everything();
    }

    /// Exits split mode, keeping the active pane's content (or `keep` if provided).
    pub fn unsplit_to_content(&mut self, keep: Option<PaneContent>) {
        let active = keep.or_else(|| {
            self.split_layout
                .as_ref()
                .and_then(|l| l.active_content().cloned())
        });
        let pane_ids: Vec<u64> = self.split_terminal_docks.keys().copied().collect();
        for pid in pane_ids {
            self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
        }
        self.split_terminal_docks.clear();
        self.browser.pane_url_drafts.clear();
        self.split_layout = None;
        if let Some(content) = active {
            self.open_single_content(content);
        }
        self.subscribe_timelines();
        self.changes.everything();
    }

    /// Exits split mode, keeping the active pane's agent (or `keep_agent` if provided).
    pub fn unsplit_all(&mut self, keep_agent: Option<String>) {
        self.unsplit_to_content(keep_agent.map(PaneContent::agent));
    }

    /// Synchronizes `selected_agent_id` and drafts with the active pane of `split_layout`.
    fn sync_selection_to_active_pane(&mut self) {
        let target = self
            .split_layout
            .as_ref()
            .and_then(|l| l.active_agent().map(ToOwned::to_owned));
        let Some(agent_id) = target.filter(|id| self.agents.contains_key(id)) else {
            return;
        };
        let prev = self.selected_agent_id.clone();
        if prev.as_deref() == Some(agent_id.as_str()) {
            return;
        }
        self.swap_draft(prev.as_deref(), Some(&agent_id));
        self.history_cursor = None;
        self.history_saved_draft.clear();
        self.viewing_provider_subagent = None;
        self.selected_agent_id = Some(agent_id.clone());
        self.tab_groups.expand_for_tab(&agent_id);
        self.ensure_provider_subagents_listed(&agent_id);
        if let Some(ws_id) = self
            .agents
            .get(&agent_id)
            .and_then(|a| a.snapshot.workspace_id.clone())
        {
            self.selected_workspace_id = Some(ws_id.clone());
            self.active_agent_by_workspace
                .insert(ws_id, agent_id.clone());
        }
        if let Some(entry) = self.agents.get_mut(&agent_id)
            && entry.snapshot.requires_attention.unwrap_or(false)
        {
            entry.snapshot.requires_attention = Some(false);
            self.send_cmd(UiCommand::ClearAttention {
                agent_id: agent_id.clone(),
            });
        }
        self.sync_explorer_after_agent_selection();
    }

    pub fn toggle_broadcast_target(&mut self, agent_id: &str) {
        if !self.agents.contains_key(agent_id) {
            return;
        }
        let current = self.selected_agent_id.clone();
        self.broadcast
            .toggle_target(agent_id, current.as_deref());
        self.subscribe_timelines();
    }

    pub fn set_broadcast_targets(&mut self, targets: Vec<String>) {
        let valid: Vec<String> = targets
            .into_iter()
            .filter(|id| self.agents.contains_key(id))
            .collect();
        self.broadcast.set_targets(valid);
        self.subscribe_timelines();
    }

    pub fn broadcast_to_group(&mut self, group_id: &str) {
        let members: Vec<String> = self
            .tab_groups
            .get(group_id)
            .map(|g| g.members.clone())
            .unwrap_or_default();
        self.start_broadcast(members, "tab");
    }

    /// Points the message box at `targets`, which takes at least two of them.
    fn start_broadcast(&mut self, targets: Vec<String>, noun: &str) {
        self.set_broadcast_targets(targets);
        let count = self.broadcast_valid_targets().len();
        if count == 0 {
            self.broadcast.clear();
            self.show_toast("Multi-send needs at least two open tabs");
            return;
        }
        self.focus_composer = true;
        self.show_toast(format!("Messages now go to {}", plural(count, noun)));
    }

    pub fn broadcast_to_split_panes(&mut self) {
        self.start_broadcast(self.split_visible_agents(), "pane");
    }

    pub fn broadcast_to_open_tabs(&mut self) {
        self.start_broadcast(self.visual_workspace_tabs(), "tab");
    }

    pub fn clear_broadcast(&mut self) {
        self.broadcast.clear();
    }

    /// The agents that get the next message besides the usual one. A single pick waits for a
    /// second, or the message would leave for another tab than the one on screen.
    pub fn broadcast_valid_targets(&self) -> Vec<String> {
        if !self.broadcast.active {
            return Vec::new();
        }
        let known = |id: &&String| self.agents.contains_key(*id);
        let targets: Vec<String> = self.broadcast.targets.iter().filter(known).cloned().collect();
        if targets.len() < 2 { Vec::new() } else { targets }
    }

    /// Has the daemon send what changes in every open tab, split pane, and broadcast target, and in
    /// what Vibe Mode follows.
    pub fn subscribe_timelines(&self) {
        let mut agent_ids = self.open_tabs.clone();
        for id in self.split_visible_agents() {
            if !agent_ids.contains(&id) {
                agent_ids.push(id);
            }
        }
        if self.broadcast.active {
            for id in &self.broadcast.targets {
                if self.agents.contains_key(id) && !agent_ids.contains(id) {
                    agent_ids.push(id.clone());
                }
            }
        }
        for id in &self.vibe.following {
            if !agent_ids.contains(id) {
                agent_ids.push(id.clone());
            }
        }
        for id in self.arena.followed() {
            if !agent_ids.iter().any(|known| known == id) {
                agent_ids.push(id.to_owned());
            }
        }
        self.send_cmd(UiCommand::SubscribeTimelines { agent_ids });
    }

    pub(crate) fn timeline_cache_stats(
        &self,
    ) -> Option<(crate::timeline_cache::CacheStats, [usize; 4])> {
        self.timeline_cache.as_ref().map(|worker| worker.stats())
    }

    pub(crate) fn timeline_query_stats(&self) -> crate::timeline_cache::QueryStats {
        self.timeline_cache
            .as_ref()
            .map_or_else(Default::default, |worker| worker.query_stats())
    }

    fn ensure_timeline_cache(&mut self) -> Option<&crate::timeline_cache::TimelineCacheWorker> {
        #[cfg(not(test))]
        if self.timeline_cache.is_none() && !self.daemon_url.is_empty() {
            self.timeline_cache = Some(crate::timeline_cache::TimelineCacheWorker::spawn(
                self.daemon_url.clone(),
            ));
        }
        self.timeline_cache.as_ref()
    }

    fn timeline_fetch_limit(agent_id: &str) -> u32 {
        let read = recall::<Reading>(&reading_key(agent_id)).map_or(0, |r| r.rows);
        TIMELINE_PAGE.saturating_add(u32::try_from(read).unwrap_or(u32::MAX))
    }

    fn sync_timeline_cache_daemon(&mut self, server_id: Option<String>) {
        let url = self.daemon_url.clone();
        if let Some(worker) = self.ensure_timeline_cache() {
            worker.set_daemon(url, server_id);
        }
    }

    fn request_cached_timeline(&mut self, agent_id: &str) {
        let url = self.daemon_url.clone();
        let limit = Self::timeline_fetch_limit(agent_id);
        if let Some(worker) = self.ensure_timeline_cache() {
            worker.request_urgent(url, agent_id.to_owned(), limit);
        }
    }

    fn persist_cached_timeline(&mut self, agent_id: &str, page: &TimelinePage) {
        let url = self.daemon_url.clone();
        if let Some(worker) = self.ensure_timeline_cache() {
            worker.persist_page(&url, agent_id, page);
        }
    }

    fn evict_cached_timeline(&mut self, agent_id: &str) {
        let url = self.daemon_url.clone();
        if let Some(worker) = self.timeline_cache.as_ref() {
            worker.evict(url, agent_id.to_owned());
        }
    }

    /// Pre-warms restored conversations from local SQLite / disk cache before the daemon connects.
    pub fn warm_restored_timelines(&mut self) {
        let mut urgent = Vec::new();
        if let Some(id) = self.selected_agent_id.clone() {
            urgent.push(id);
        }
        for id in self.split_visible_agents() {
            if !urgent.contains(&id) {
                urgent.push(id);
            }
        }
        for id in urgent.iter().rev() {
            if !self.timelines.get(id).is_some_and(|tl| tl.loaded) {
                self.request_cached_timeline(id);
            }
        }
        let open: Vec<(String, u32)> = self
            .open_tabs
            .iter()
            .filter(|id| !urgent.contains(id) && !self.timelines.get(*id).is_some_and(|tl| tl.loaded))
            .map(|id| (id.clone(), Self::timeline_fetch_limit(id)))
            .collect();
        if !open.is_empty() {
            let url = self.daemon_url.clone();
            if let Some(worker) = self.ensure_timeline_cache() {
                worker.enqueue_warmup(&url, open);
            }
        }
    }

    pub fn warm_workspace_timelines(&mut self, workspace_id: &str) {
        let agents: Vec<(String, u32)> = self
            .workspace_agents(workspace_id)
            .into_iter()
            .filter(|id| !self.timelines.get(id).is_some_and(|tl| tl.loaded))
            .map(|id| {
                let limit = Self::timeline_fetch_limit(&id);
                (id, limit)
            })
            .collect();
        if !agents.is_empty() {
            let url = self.daemon_url.clone();
            if let Some(worker) = self.ensure_timeline_cache() {
                worker.enqueue_warmup(&url, agents);
            }
        }
    }

    fn poll_timeline_cache(&mut self, ctx: &egui::Context, max_budget: Duration) -> bool {
        let Some(worker) = self.timeline_cache.as_ref() else {
            return false;
        };
        worker.bind_ctx(ctx);
        let start = Instant::now();
        let mut changed = false;
        let mut count = 0usize;
        const MAX_HITS_PER_FRAME: usize = 16;
        while count < MAX_HITS_PER_FRAME {
            let Some(hit) = self.timeline_cache.as_ref().and_then(|w| w.try_recv()) else {
                break;
            };
            count += 1;
            if hit.server_key != self.daemon_url {
                continue;
            }
            let tl = self
                .timelines
                .entry(hit.agent_id.clone())
                .or_insert_with(|| AgentTimeline::new(&hit.agent_id));
            if tl.apply_cached(&hit.agent_id, hit.timeline) {
                changed = true;
                self.note_history(&hit.agent_id);
            }
            if start.elapsed() >= max_budget {
                ctx.request_repaint();
                break;
            }
        }
        if count >= MAX_HITS_PER_FRAME {
            ctx.request_repaint();
        }
        changed
    }

    /// Loads history tail back to user's saved reading position.
    pub fn fetch_timeline(&mut self, agent_id: &str) {
        let tl = self
            .timelines
            .entry(agent_id.to_owned())
            .or_insert_with(|| AgentTimeline::new(agent_id));
        tl.fetching = true;
        tl.fetching_since = Some(Instant::now());
        tl.error = None;
        self.changes.rows(agent_id, 0);
        self.send_cmd(UiCommand::FetchTimeline {
            agent_id: agent_id.to_owned(),
            before: None,
            limit: Self::timeline_fetch_limit(agent_id),
        });
    }

    /// Loads the next older page if available.
    pub fn fetch_older(&mut self, agent_id: &str) {
        if let Some(tl) = self.timelines.get_mut(agent_id)
            && !tl.fetching
            && !tl.fetching_older
            && let Some(before) = tl.older.clone()
        {
            tl.fetching_older = true;
            self.send_cmd(UiCommand::FetchTimeline {
                agent_id: agent_id.to_owned(),
                before: Some(before),
                limit: TIMELINE_PAGE,
            });
        }
    }

    /// Lines up the conversations likely to be opened next: the open tabs, then those that wait for
    /// an answer, run, or finished last. Also queues a deeper batch in the worker of the local
    /// SQLite/disk cache, so that switching across large workspaces stays instant under load.
    fn queue_timelines(&mut self) {
        const AHEAD: usize = 48;
        const CACHE_WARMUP_MAX: usize = 128;
        let mut next: Vec<_> = self
            .listed_agent_ids
            .iter()
            .filter(|id| !self.open_tabs.contains(id))
            .filter_map(|id| self.agents.get(id))
            .map(|a| (a.snapshot.agent_status(), std::cmp::Reverse(a.updated_secs), &a.snapshot.id))
            .collect();
        next.sort();

        // Warm local SQLite / persistent disk cache off-thread (open tabs -> active workspace -> rest).
        let mut warm_ids: Vec<String> = Vec::with_capacity(CACHE_WARMUP_MAX);
        let mut seen: HashSet<String> = HashSet::new();
        for id in &self.open_tabs {
            if seen.insert(id.clone()) {
                warm_ids.push(id.clone());
            }
        }
        if let Some(ws_id) = self.selected_workspace_id.as_deref() {
            for id in self.workspace_agents(ws_id) {
                if warm_ids.len() >= CACHE_WARMUP_MAX {
                    break;
                }
                if seen.insert(id.clone()) {
                    warm_ids.push(id);
                }
            }
        }
        for (.., id) in &next {
            if warm_ids.len() >= CACHE_WARMUP_MAX {
                break;
            }
            if seen.insert((*id).clone()) {
                warm_ids.push((*id).clone());
            }
        }
        let warm_batch: Vec<(String, u32)> = warm_ids
            .into_iter()
            .filter(|id| !self.timelines.get(id).is_some_and(|tl| tl.loaded))
            .map(|id| {
                let limit = Self::timeline_fetch_limit(&id);
                (id, limit)
            })
            .collect();
        let next = next.into_iter().take(AHEAD).map(|(.., id)| id);
        self.timelines_to_load = self.open_tabs.iter().chain(next).cloned().collect();

        if !warm_batch.is_empty() {
            let url = self.daemon_url.clone();
            if let Some(worker) = self.ensure_timeline_cache() {
                worker.enqueue_warmup(&url, warm_batch);
            }
        }

        self.load_next_timeline();
    }

    /// Prefetches one queued chat at a time so newly opened chats don't wait.
    fn load_next_timeline(&mut self) {
        if self.timelines.values().any(AgentTimeline::is_actively_fetching) {
            return;
        }
        while let Some(id) = self.timelines_to_load.pop_front() {
            let is_open = self.open_tabs.contains(&id);
            let is_ready = |tl: &AgentTimeline| tl.loaded && (tl.current || !is_open);
            if self.agents.contains_key(&id) && !self.timelines.get(&id).is_some_and(is_ready) {
                self.fetch_timeline(&id);
                return;
            }
        }
    }

    /// Loads the conversation the pointer rests on, which is often opened next.
    pub fn load_hovered(&mut self, ctx: &egui::Context, hovered: Option<String>) {
        const REST: Duration = Duration::from_millis(40);
        let Some(id) = hovered else {
            self.hovered_agent = None;
            return;
        };
        match &self.hovered_agent {
            Some((shown, since)) if *shown == id => {
                let rested = since.elapsed();
                if rested < REST {
                    ctx.request_repaint_after(REST - rested);
                } else if !self.timelines.get(&id).is_some_and(|tl| tl.loaded || tl.is_actively_fetching()) {
                    self.fetch_timeline(&id);
                }
            }
            _ => {
                // Start zero-delay local SQLite / disk cache load immediately on hover entry.
                if !self.timelines.get(&id).is_some_and(|tl| tl.loaded) {
                    self.request_cached_timeline(&id);
                }
                self.hovered_agent = Some((id, Instant::now()));
                ctx.request_repaint_after(REST);
            }
        }
    }

    pub fn provider_subagents_of(&self, parent_agent_id: &str) -> &[ProviderSubagentDescriptor] {
        self.provider_subagents
            .get(parent_agent_id)
            .map_or(&[], Vec::as_slice)
    }

    pub fn ensure_provider_subagents_listed(&mut self, parent_agent_id: &str) {
        if self.provider_subagent_listed.insert(parent_agent_id.to_owned()) {
            self.send_cmd(UiCommand::ListProviderSubagents {
                parent_agent_id: parent_agent_id.to_owned(),
            });
        } else {
            self.probe_failed_provider_subagents(parent_agent_id);
        }
    }

    fn is_agent_visible_or_open(&self, agent_id: &str) -> bool {
        self.selected_agent_id.as_deref() == Some(agent_id)
            || self.open_tabs.iter().any(|id| id == agent_id)
            || self.split_visible_agents().iter().any(|id| id == agent_id)
    }

    fn probe_failed_provider_subagents(&mut self, parent_agent_id: &str) {
        const TAIL_LIMIT: u32 = 8;
        let to_probe: Vec<(String, String)> = self
            .provider_subagents_of(parent_agent_id)
            .iter()
            .filter(|desc| desc.status == "failed")
            .filter_map(|desc| {
                let key = (parent_agent_id.to_owned(), desc.id.clone());
                let checked = self
                    .provider_subagent_rate_limit_checked
                    .get(&key)
                    .map(String::as_str);
                let fetching = self
                    .provider_subagent_timelines
                    .get(&key)
                    .is_some_and(|tl| tl.fetching);
                (checked != Some(desc.updated_at.as_str()) && !fetching)
                    .then(|| (desc.id.clone(), desc.updated_at.clone()))
            })
            .collect();
        for (subagent_id, updated_at) in to_probe {
            self.provider_subagent_rate_limit_checked
                .insert((parent_agent_id.to_owned(), subagent_id.clone()), updated_at);
            self.send_cmd(UiCommand::FetchProviderSubagentTimeline {
                parent_agent_id: parent_agent_id.to_owned(),
                subagent_id,
                limit: TAIL_LIMIT,
            });
        }
    }

    fn set_provider_subagent_rate_limited(
        &mut self,
        key: &(String, String),
        rate_limited: bool,
        mark_checked: bool,
    ) {
        if rate_limited {
            self.provider_subagent_rate_limited.insert(key.clone());
        } else {
            self.provider_subagent_rate_limited.remove(key);
        }
        if let Some(list) = self.provider_subagents.get_mut(&key.0)
            && let Some(desc) = list.iter_mut().find(|d| d.id == key.1)
        {
            if mark_checked && desc.status == "failed" {
                self.provider_subagent_rate_limit_checked
                    .insert(key.clone(), desc.updated_at.clone());
            }
            let next = desc.status == "failed" && rate_limited;
            if desc.rate_limited != next {
                desc.rate_limited = next;
                self.changes.everything();
            }
        }
    }

    pub fn fetch_provider_subagent_timeline(&mut self, parent_agent_id: &str, subagent_id: &str) {
        let key = (parent_agent_id.to_owned(), subagent_id.to_owned());
        let tl_id = format!("{}:{}", key.0, key.1);
        let tl = self
            .provider_subagent_timelines
            .entry(key)
            .or_insert_with(|| AgentTimeline::new(&tl_id));
        tl.fetching = true;
        tl.error = None;
        self.send_cmd(UiCommand::FetchProviderSubagentTimeline {
            parent_agent_id: parent_agent_id.to_owned(),
            subagent_id: subagent_id.to_owned(),
            limit: 100,
        });
    }

    pub fn selected_subagent_count(&self) -> usize {
        let Some(agent_id) = self.selected_agent_id.as_deref() else {
            return 0;
        };
        self.subagents.of(agent_id).len() + self.provider_subagents_of(agent_id).len()
    }

    pub fn open_provider_subagent(&mut self, parent_agent_id: String, subagent_id: String) {
        if self.selected_agent_id.as_deref() != Some(parent_agent_id.as_str())
            && self.agents.contains_key(&parent_agent_id)
        {
            self.select_agent(parent_agent_id.clone());
        }
        self.active_view = ActiveView::Conversation;
        self.viewing_provider_subagent = Some((parent_agent_id.clone(), subagent_id.clone()));
        self.changes.pane(crate::pane::Pane::Sidebar);
        self.changes.pane(crate::pane::Pane::Conversation);
        self.changes.pane(crate::pane::Pane::Explorer);
        let key = (parent_agent_id.clone(), subagent_id.clone());
        let needs_fetch = !self
            .provider_subagent_timelines
            .get(&key)
            .is_some_and(|tl| tl.fetching || (tl.loaded && tl.current));
        if needs_fetch {
            self.fetch_provider_subagent_timeline(&parent_agent_id, &subagent_id);
        }
    }

    pub fn close_provider_subagent(&mut self) {
        if self.viewing_provider_subagent.take().is_some() {
            self.changes.pane(crate::pane::Pane::Sidebar);
            self.changes.pane(crate::pane::Pane::Conversation);
            self.changes.pane(crate::pane::Pane::Explorer);
        }
    }

    pub fn archive_provider_subagent(&mut self, parent_agent_id: String, subagent_id: String) {
        self.request_archives(
            vec![ArchiveTarget::ProviderSubagent {
                parent_agent_id,
                subagent_id,
            }],
            "subagent",
        );
    }

    /// Selects an agent without waiting for the daemon. Each agent keeps its own draft.
    pub fn select_agent(&mut self, agent_id: String) {
        self.closed_tabs.remove(&agent_id);
        self.cancelling_closed_tabs.remove(&agent_id);
        self.tab_groups.expand_for_tab(&agent_id);
        if let Some(layout) = &mut self.split_layout {
            if layout.active_agent() != Some(agent_id.as_str()) {
                if let Some(pane) = layout.pane_for_agent(&agent_id) {
                    layout.active_pane = pane;
                } else {
                    layout.show_agent(&agent_id);
                }
            }
        }
        let prev = self.selected_agent_id.clone();
        self.swap_draft(prev.as_deref(), Some(&agent_id));
        self.history_cursor = None;
        self.history_saved_draft.clear();
        self.active_view = ActiveView::Conversation;
        self.viewing_provider_subagent = None;
        self.selected_agent_id = Some(agent_id.clone());
        self.changes.pane(crate::pane::Pane::Sidebar);
        self.ensure_provider_subagents_listed(&agent_id);
        self.follow_queue();
        self.dismiss_alert(&agent_id);
        if let Some(ws_id) = self
            .agents
            .get(&agent_id)
            .and_then(|a| a.snapshot.workspace_id.clone())
        {
            self.selected_workspace_id = Some(ws_id.clone());
            self.active_agent_by_workspace
                .insert(ws_id, agent_id.clone());
        }
        if !self.open_tabs.contains(&agent_id) {
            self.open_tabs.push(agent_id.clone());
            // Before the history is asked for, so that nothing falls between the two.
            self.subscribe_timelines();
        }
        // Populate immediately from local SQLite / persistent disk cache when not yet loaded.
        if !self.timelines.get(&agent_id).is_some_and(|tl| tl.loaded) {
            self.request_cached_timeline(&agent_id);
        }
        // Show cached or previous rows until the daemon sends history.
        if !self
            .timelines
            .get(&agent_id)
            .is_some_and(|tl| tl.is_actively_fetching() || (tl.loaded && tl.current))
        {
            self.fetch_timeline(&agent_id);
        }
        // Clear attention flag on the daemon when viewing the agent
        if let Some(entry) = self.agents.get_mut(&agent_id)
            && entry.snapshot.requires_attention.unwrap_or(false)
        {
            entry.snapshot.requires_attention = Some(false);
            self.send_cmd(UiCommand::ClearAttention {
                agent_id: agent_id.clone(),
            });
        }
        self.sync_explorer_after_agent_selection();
    }

    /// The directory of the selected workspace, or of the selected agent when it has none.
    pub fn selected_directory(&self) -> Option<&str> {
        self.selected_workspace_id
            .as_ref()
            .and_then(|ws_id| self.workspaces.get(ws_id))
            .map(|ws| ws.directory())
            .filter(|dir| !dir.is_empty())
            .or_else(|| {
                self.selected_agent_id
                    .as_ref()
                    .and_then(|id| self.agents.get(id))
                    .map(|a| a.snapshot.cwd.as_str())
            })
    }

    /// Ensures the active explorer tab has data for the selected workspace without tearing down
    /// an already-live diff subscription for the same `(cwd, ignore_whitespace)`.
    pub fn sync_explorer_for_selected(&mut self) {
        self.refresh_explorer_inner(false);
    }

    /// Forces a fresh read of the active explorer tab (Refresh button, whitespace toggle, reconnect).
    pub fn refresh_explorer_for_selected(&mut self) {
        self.refresh_explorer_inner(true);
    }

    pub fn sync_terminal_tabs(&mut self) {
        if !cfg!(tpui_ghostty) || !matches!(self.connection, ConnectionState::Connected(_)) {
            return;
        }
        let cwd = self.selected_directory().map(str::to_owned);
        let workspace = self.selected_workspace_id.clone();
        if self.terminal_tabs.cwd != cwd || self.terminal_tabs.workspace != workspace {
            self.observe_terminal(false, None, 24, 80);
            let split_ids: Vec<u64> = self.split_terminal_docks.keys().copied().collect();
            for pid in split_ids {
                self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
            }
            self.split_terminal_docks.clear();
            self.pending_terminal_pane = None;
            self.quick_terminal.leave();
            if cwd.is_none() && self.terminal_tabs.listed {
                self.send_cmd(UiCommand::WatchTerminals(None));
            }
            self.terminal_tabs = TerminalTabs {
                workspace,
                cwd: cwd.clone(),
                ..TerminalTabs::default()
            };
        }
        if !self.terminal_tabs.listed && let Some(cwd) = cwd {
            self.terminal_tabs.listed = true;
            self.terminal_tabs.error = None;
            let workspace = self.terminal_tabs.workspace.clone();
            self.send_cmd(UiCommand::WatchTerminals(Some((cwd, workspace))));
        }
        if self.active_view != ActiveView::Terminal && self.terminal_dock.observing.is_some() {
            self.observe_terminal(false, None, 24, 80);
        }
        let active_split_terminal_panes: HashSet<u64> = if self.active_view == ActiveView::Conversation {
            self.split_layout
                .as_ref()
                .map(|layout| {
                    layout
                        .pane_ids()
                        .into_iter()
                        .filter(|pid| layout.content_of_pane(*pid).is_some_and(PaneContent::is_terminal))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        let stale_panes: Vec<u64> = self
            .split_terminal_docks
            .keys()
            .copied()
            .filter(|pid| !active_split_terminal_panes.contains(pid))
            .collect();
        for pid in stale_panes {
            if self
                .split_terminal_docks
                .get(&pid)
                .is_some_and(|d| d.observing.is_some())
            {
                self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
            }
            self.split_terminal_docks.remove(&pid);
        }
        if !self.quick_terminal.is_visible() && self.quick_terminal.dock.observing.is_some() {
            self.observe_terminal(true, None, 24, 80);
        }
    }

    /// The terminals with a tab. The Quick Terminal has a place of its own, unless it is turned off.
    pub fn tab_terminals(&self) -> impl Iterator<Item = &crate::protocol::TerminalInfo> {
        let apart = self.config.builtin_plugin_uis.uses_builtin_for("quick-terminal");
        self.terminal_tabs.entries.iter().filter(move |terminal| !apart || !self.quick_terminal.owns(terminal))
    }

    pub fn open_terminal_tabs(&mut self) {
        self.active_view = ActiveView::Terminal;
        self.sync_terminal_tabs();
    }

    fn remove_terminal_tab(&mut self, id: &str) {
        let Some(index) = self.terminal_tabs.entries.iter().position(|terminal| terminal.id == id) else {
            return;
        };
        let tab = self.tab_terminals().position(|terminal| terminal.id == id);
        self.terminal_tabs.entries.remove(index);
        self.terminal_commands.remove(id);
        self.dismiss_alert(&format!("terminal:{id}"));
        self.quick_terminal.closed(id);
        if self.terminal_tabs.selected.as_deref() == Some(id) {
            let next = tab.and_then(|at| self.tab_terminals().nth(at)).or_else(|| self.tab_terminals().last());
            self.terminal_tabs.selected = next.map(|tab| tab.id.clone());
        }
        for quick in [false, true] {
            if self.dock_mut(quick).observing.as_deref() == Some(id) {
                self.observe_terminal(quick, None, 24, 80);
            }
        }
        let split_panes: Vec<u64> = self
            .split_terminal_docks
            .iter()
            .filter_map(|(pid, dock)| (dock.observing.as_deref() == Some(id)).then_some(*pid))
            .collect();
        for pid in split_panes {
            self.observe_terminal_slot(TerminalSlot::SplitPane(pid), None, 24, 80);
            self.split_terminal_docks.remove(&pid);
        }
        if let Some(mut layout) = self.split_layout.take() {
            let mut remaining_single = None;
            let mut keep_split = true;
            while let Some(pane_id) = layout.pane_for_terminal(id) {
                if let Some(rem) = layout.close_pane_content(pane_id) {
                    keep_split = false;
                    remaining_single = rem;
                    break;
                }
            }
            if keep_split {
                self.split_layout = Some(layout);
                self.sync_selection_to_active_pane();
            } else if let Some(content) = remaining_single {
                self.open_single_content(content);
            }
        }
    }

    pub fn create_terminal_tab(&mut self) {
        self.sync_terminal_tabs();
        if !self.terminal_tabs.creating
            && let Some(cwd) = self.terminal_tabs.cwd.clone()
        {
            self.quick_terminal.hide();
            self.active_view = ActiveView::Terminal;
            self.terminal_tabs.creating = true;
            self.terminal_tabs.error = None;
            // The daemon rejects unknown workspace IDs and looks up workspaces by folder.
            let workspace = self.terminal_tabs.workspace.clone().filter(|id| self.workspaces.contains_key(id));
            let colors = crate::protocol::TerminalColors::from(&self.terminal_palette());
            self.send_cmd(UiCommand::CreateTerminal { cwd, workspace, rows: 24, cols: 80, colors, quick: None });
        }
    }

    /// Resolves the active terminal color scheme (independent of the app theme unless `MatchApp`).
    pub fn terminal_palette(&self) -> crate::theme::TerminalPalette {
        crate::theme::TerminalPalette::resolve(self.config.terminal_theme, &self.palette)
    }

    pub fn terminal_has_focus(&self, ctx: &egui::Context) -> bool {
        let has_focus = |dock: &TerminalDock| dock.focus.is_some_and(|id| ctx.memory(|memory| memory.has_focus(id)));
        let split_focused = self.is_split_visible()
            && self
                .split_layout
                .as_ref()
                .filter(|layout| layout.active_content().is_some_and(PaneContent::is_terminal))
                .and_then(|layout| self.split_terminal_docks.get(&layout.active_pane))
                .is_some_and(has_focus);
        (self.active_view == ActiveView::Terminal && has_focus(&self.terminal_dock)
            || split_focused
            || self.quick_terminal.open_id().is_some() && has_focus(&self.quick_terminal.dock))
            && !egui::Popup::is_any_open(ctx)
    }

    /// The dock of the Quick Terminal, or of the terminal tabs.
    pub fn dock_mut(&mut self, quick: bool) -> &mut TerminalDock {
        if quick { &mut self.quick_terminal.dock } else { &mut self.terminal_dock }
    }

    /// Returns the mutable `TerminalDock` for any terminal slot (Main, Quick, or SplitPane).
    pub fn dock_for_slot_mut(&mut self, slot: TerminalSlot) -> &mut TerminalDock {
        match slot {
            TerminalSlot::Main => &mut self.terminal_dock,
            TerminalSlot::Quick => &mut self.quick_terminal.dock,
            TerminalSlot::SplitPane(pane_id) => self.split_terminal_docks.entry(pane_id).or_default(),
        }
    }

    fn slot_for_terminal_generation(&self, generation: u64) -> Option<TerminalSlot> {
        if generation == 0 {
            return None;
        }
        if self.quick_terminal.dock.generation == generation {
            return Some(TerminalSlot::Quick);
        }
        if self.terminal_dock.generation == generation {
            return Some(TerminalSlot::Main);
        }
        self.split_terminal_docks
            .iter()
            .find_map(|(&pane_id, dock)| {
                (dock.generation == generation).then_some(TerminalSlot::SplitPane(pane_id))
            })
    }

    pub fn observe_terminal_slot(
        &mut self,
        slot: TerminalSlot,
        terminal_id: Option<String>,
        rows: u16,
        cols: u16,
    ) {
        self.next_terminal_generation = self
            .next_terminal_generation
            .max(self.terminal_dock.generation)
            .max(self.quick_terminal.dock.generation)
            .wrapping_add(1)
            .max(1);
        let generation = self.next_terminal_generation;
        let quick = slot == TerminalSlot::Quick;
        let dock = self.dock_for_slot_mut(slot);
        let old = std::mem::take(dock);
        // The Quick Terminal comes down again with what it showed.
        let hides = quick && terminal_id.is_none();
        #[cfg(tpui_ghostty)]
        let known = old.grid.filter(|_| hides || old.shown == terminal_id);
        *dock = TerminalDock {
            generation,
            observing: terminal_id.clone(),
            size: terminal_id.as_ref().map(|_| (rows, cols)),
            // Show empty screen until daemon replies so typing routes here.
            #[cfg(tpui_ghostty)]
            grid: known.or_else(|| terminal_id.as_ref().and_then(|_| crate::terminal::Terminal::new(rows, cols))),
            shown: if hides { old.shown } else { terminal_id.clone() },
            ..TerminalDock::default()
        };
        self.send_cmd(UiCommand::ObserveTerminal { slot, terminal_id, generation, rows, cols });
    }

    pub fn observe_terminal(&mut self, quick: bool, terminal_id: Option<String>, rows: u16, cols: u16) {
        let slot = if quick { TerminalSlot::Quick } else { TerminalSlot::Main };
        self.observe_terminal_slot(slot, terminal_id, rows, cols);
    }

    fn apply_terminal_frame(&mut self, generation: u64, frame: crate::protocol::TerminalFrame) {
        use crate::protocol::TerminalFrame::*;
        let Some(slot) = self.slot_for_terminal_generation(generation) else {
            return;
        };
        #[cfg(tpui_ghostty)]
        let is_split = matches!(slot, TerminalSlot::SplitPane(_));
        let (terminal_id, was_ready) = {
            let dock = self.dock_for_slot_mut(slot);
            if generation != dock.generation {
                return;
            }
            (dock.observing.clone(), dock.ready)
        };

        // Feed OSC 133 / OSC 633 command lifecycle scanner without affecting ANSI rendering.
        if let Some(ref tid) = terminal_id {
            match &frame {
                ReplayBegin { .. } => {
                    if let Some(tracker) = self.terminal_commands.get_mut(tid) {
                        tracker.reset_for_replay();
                    }
                }
                Restore(data) => {
                    let tracker = self.terminal_commands.entry(tid.clone()).or_default();
                    tracker.reset_for_replay();
                    self.record_terminal_osc_bytes(tid, data, false);
                }
                ReplayData(data) => {
                    self.record_terminal_osc_bytes(tid, data, false);
                }
                Output(data) => {
                    self.record_terminal_osc_bytes(tid, data, was_ready);
                }
                ReplayEnd => {}
            }
        }

        #[cfg(tpui_ghostty)]
        {
            let dock = self.dock_for_slot_mut(slot);
            let mut reply_cmd = None;
            match frame {
                ReplayBegin { rows, cols } => {
                    dock.ready = false;
                    dock.error = None;
                    dock.incoming = crate::terminal::Terminal::new(rows, cols);
                    if dock.incoming.is_none() {
                        dock.grid = None;
                        dock.error = Some("Could not initialize Ghostty".into());
                    }
                }
                Restore(data) => {
                    let (rows, cols) = dock.size.unwrap_or((24, 80));
                    dock.anchor = None;
                    dock.held_keys.clear();
                    dock.kitty_textures.clear();
                    dock.kitty_storage_gen = 0;
                    dock.grid = crate::terminal::Terminal::new(rows, cols);
                    if let Some(grid) = &mut dock.grid {
                        grid.write(&data);
                        dock.ready = true;
                    } else {
                        dock.error = Some("Could not initialize Ghostty".into());
                    }
                }
                ReplayData(data) => {
                    if let Some(grid) = &mut dock.incoming {
                        grid.write(&data);
                    }
                }
                Output(data) => {
                    let reply = if let Some(grid) = dock.incoming.as_mut().or(dock.grid.as_mut()) {
                        if dock.ready {
                            grid.write_live(&data)
                        } else {
                            grid.write(&data);
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    if !reply.is_empty()
                        && let Some(terminal_id) = dock.observing.clone()
                    {
                        reply_cmd = Some(UiCommand::SendTerminalInput {
                            terminal_id,
                            data: reply,
                        });
                    }
                }
                ReplayEnd => {
                    if let Some(grid) = dock.incoming.take() {
                        dock.anchor = None;
                        dock.held_keys.clear();
                        dock.kitty_textures.clear();
                        dock.kitty_storage_gen = 0;
                        dock.grid = Some(grid);
                    }
                    dock.ready = dock.grid.is_some();
                }
            }
            if let Some(cmd) = reply_cmd {
                self.send_cmd(cmd);
            }
            if is_split {
                self.changes.pane(crate::pane::Pane::Conversation);
            }
        }
    }

    pub fn terminal_command_status(&self, terminal_id: &str) -> crate::terminal_osc::TerminalCommandStatus {
        self.terminal_commands
            .get(terminal_id)
            .map_or(crate::terminal_osc::TerminalCommandStatus::Idle, |t| t.status)
    }

    pub fn focus_terminal_tab(&mut self, terminal_id: &str) {
        self.dismiss_alert(&format!("terminal:{terminal_id}"));
        if let Some(tracker) = self.terminal_commands.get_mut(terminal_id)
            && tracker.clear_done_on_focus()
        {
            self.changes.pane(crate::pane::Pane::Tabs);
            self.changes.pane(crate::pane::Pane::Conversation);
        }
    }

    pub fn is_terminal_focused(&self, terminal_id: &str) -> bool {
        if !self.presence.window_focused() {
            return false;
        }
        if self.quick_terminal.open_id() == Some(terminal_id) {
            return true;
        }
        match self.active_view {
            ActiveView::Terminal => self.terminal_tabs.selected.as_deref() == Some(terminal_id),
            ActiveView::Conversation => self.split_layout.as_ref().is_some_and(|layout| {
                matches!(
                    layout.content_of_pane(layout.active_pane),
                    Some(PaneContent::Terminal { id: Some(tid), .. }) if tid == terminal_id
                )
            }),
            _ => false,
        }
    }

    fn record_terminal_osc_bytes(&mut self, terminal_id: &str, bytes: &[u8], live: bool) {
        let now = Instant::now();
        let (changed, completed) = {
            let tracker = self.terminal_commands.entry(terminal_id.to_owned()).or_default();
            tracker.feed(bytes, live, now)
        };
        if changed {
            self.changes.pane(crate::pane::Pane::Tabs);
            self.changes.pane(crate::pane::Pane::Conversation);
        }
        for done in completed {
            if let Some(duration) = done.duration {
                self.notify_terminal_command_finished(terminal_id, done.exit_code, duration);
            }
        }
    }

    /// True when the active daemon connection is on this local machine.
    pub fn is_local_host(&self) -> bool {
        let url = self.daemon_url.trim();
        let local_url = crate::local_diff::is_local_daemon(url)
            || url.starts_with("tp3+unix://")
            || url.starts_with("tp3+shm://");
        if !local_url {
            return false;
        }
        match &self.connection {
            ConnectionState::Connected(info) if !info.hostname.is_empty() => {
                self.processes.runs_here(&info.hostname)
            }
            _ => true,
        }
    }

    pub fn ensure_port_forward_manager(&mut self, ctx: &egui::Context) {
        if self.port_forwards.handle.is_some() {
            return;
        }
        let (handle, rx) = crate::port_forward::spawn_port_forward_manager(ctx.clone());
        self.port_forwards.handle = Some(handle);
        self.port_forwards.events = Some(rx);
        self.sync_port_forward_connection();
    }

    pub fn sync_port_forward_connection(&mut self) {
        let Some(handle) = &self.port_forwards.handle else {
            return;
        };
        let (connected, server_id, supports_tunnel, supports_reverse) = match &self.connection {
            ConnectionState::Connected(info) => (
                true,
                (!info.server_id.is_empty()).then(|| info.server_id.clone()),
                info.features.network_tunnel,
                info.features.reverse_network_tunnel,
            ),
            _ => (false, None, false, false),
        };
        if !connected {
            self.port_forwards.ticket_in_flight = false;
        }
        handle.send(crate::port_forward::PortForwardCommand::DaemonConnectionChanged {
            connected,
            daemon_url: self.daemon_url.clone(),
            server_id,
            supports_tunnel,
            supports_reverse,
        });
    }

    pub fn start_forward_port(
        &mut self,
        ctx: &egui::Context,
        remote_port: u16,
        open_in_browser: bool,
        label: Option<String>,
    ) {
        if let Some(existing) = self.port_forwards.find_forward_for_remote_port(remote_port) {
            if open_in_browser
                && matches!(existing.status, crate::port_forward::PortForwardStatus::Active)
            {
                let url = existing.local_http_url();
                self.open_in_paseo_browser(url);
                return;
            }
        }
        if !self.features().network_tunnel {
            self.show_toast("Remote daemon does not support port forwarding");
            return;
        }
        self.ensure_port_forward_manager(ctx);
        if let Some(handle) = &self.port_forwards.handle {
            handle.send(crate::port_forward::PortForwardCommand::StartForward {
                remote_port,
                local_port: None,
                open_in_browser,
                label,
            });
        }
    }

    pub fn start_reverse_port(
        &mut self,
        ctx: &egui::Context,
        local_port: u16,
        remote_port: u16,
        label: Option<String>,
    ) {
        if !self.features().reverse_network_tunnel {
            self.show_toast("Update the remote daemon to support reverse port forwarding");
            return;
        }
        self.ensure_port_forward_manager(ctx);
        if let Some(handle) = &self.port_forwards.handle {
            handle.send(crate::port_forward::PortForwardCommand::StartReverse {
                local_port,
                remote_port,
                label,
            });
        }
    }

    pub fn stop_port_forward(&mut self, id: u64) {
        if let Some(handle) = &self.port_forwards.handle {
            handle.send(crate::port_forward::PortForwardCommand::Stop { id });
        }
    }

    fn poll_port_forward_events(&mut self, _ctx: &egui::Context) -> bool {
        let mut events = Vec::new();
        if let Some(rx) = &self.port_forwards.events {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if events.is_empty() {
            return false;
        }
        for ev in events {
            match ev {
                crate::port_forward::PortForwardEvent::Changed(list) => {
                    self.port_forwards.forwards = list;
                    self.port_forwards.version = self.port_forwards.version.wrapping_add(1);
                    self.changes.pane(crate::pane::Pane::Explorer);
                    if self.active_view == ActiveView::Processes {
                        self.changes.everything();
                    }
                }
                crate::port_forward::PortForwardEvent::RequestTicket => {
                    if !self.port_forwards.ticket_in_flight
                        && matches!(self.connection, ConnectionState::Connected(_))
                    {
                        self.port_forwards.ticket_in_flight = true;
                        self.ask(crate::ask::Ask::NetworkTunnelTicket);
                    }
                }
                crate::port_forward::PortForwardEvent::ReadyToOpen { url, .. } => {
                    self.open_in_paseo_browser(url);
                }
                crate::port_forward::PortForwardEvent::Toast(msg) => {
                    self.show_toast(msg);
                }
            }
        }
        true
    }

    /// Requests a directory listing for `dir` in the current workspace, deduplicating in-flight RPCs.
    pub fn request_explorer_dir(&mut self, dir: &str) {
        let Some(cwd) = (!self.explorer.current_cwd.is_empty())
            .then(|| self.explorer.current_cwd.clone())
            .or_else(|| self.selected_directory().map(ToOwned::to_owned))
        else {
            return;
        };
        if self.explorer.current_cwd.is_empty() {
            self.explorer.current_cwd = cwd.clone();
        }
        let key = normalize_explorer_dir_path(dir);
        if self.explorer.file_tree.begin_loading(&key) {
            let path = (!key.is_empty()).then_some(key);
            self.send_cmd(UiCommand::ListFiles { cwd, path });
            self.changes.pane(crate::pane::Pane::Explorer);
        }
    }

    /// Toggles expand/collapse for `dir` in the Files tree, lazy-loading children if uncached.
    pub fn toggle_explorer_tree_dir(&mut self, dir: &str) -> bool {
        let key = normalize_explorer_dir_path(dir);
        let (now_expanded, needs_fetch) = self.explorer.file_tree.toggle_expand(&key);
        if needs_fetch && !self.explorer.current_cwd.is_empty() {
            self.send_cmd(UiCommand::ListFiles {
                cwd: self.explorer.current_cwd.clone(),
                path: (!key.is_empty()).then_some(key),
            });
        }
        self.changes.pane(crate::pane::Pane::Explorer);
        now_expanded
    }

    /// Expands `dir` in the Files tree, lazy-loading children if uncached.
    pub fn expand_explorer_tree_dir(&mut self, dir: &str) {
        let key = normalize_explorer_dir_path(dir);
        if self.explorer.file_tree.expand(&key) && !self.explorer.current_cwd.is_empty() {
            self.send_cmd(UiCommand::ListFiles {
                cwd: self.explorer.current_cwd.clone(),
                path: (!key.is_empty()).then_some(key),
            });
        }
        self.changes.pane(crate::pane::Pane::Explorer);
    }

    /// Collapses `dir` in the Files tree.
    pub fn collapse_explorer_tree_dir(&mut self, dir: &str) {
        if self.explorer.file_tree.collapse(dir) {
            self.changes.pane(crate::pane::Pane::Explorer);
        }
    }

    /// Collapses `dir` and all expanded descendants in the Files tree.
    pub fn collapse_explorer_tree_subtree(&mut self, dir: &str) {
        if self.explorer.file_tree.collapse_subtree(dir) {
            self.changes.pane(crate::pane::Pane::Explorer);
        }
    }

    /// Collapses all expanded directories in the Files tree.
    pub fn collapse_all_explorer_tree_dirs(&mut self) {
        if self.explorer.file_tree.collapse_all() {
            self.changes.pane(crate::pane::Pane::Explorer);
        }
    }

    /// Invalidates cached children of `dir` and re-fetches it from the daemon.
    pub fn refresh_explorer_tree_dir(&mut self, dir: &str) {
        let key = normalize_explorer_dir_path(dir);
        if self.explorer.file_tree.invalidate_dir(&key) && !self.explorer.current_cwd.is_empty() {
            self.send_cmd(UiCommand::ListFiles {
                cwd: self.explorer.current_cwd.clone(),
                path: (!key.is_empty()).then_some(key),
            });
        }
        self.changes.pane(crate::pane::Pane::Explorer);
    }

    /// Navigates Folder view to `dir` (`None` or `""` for workspace root), reusing cached entries if present.
    pub fn open_explorer_folder(&mut self, dir: Option<String>) {
        let key = dir
            .as_deref()
            .map(normalize_explorer_dir_path)
            .unwrap_or_default();
        self.explorer.preview_path = None;
        self.explorer.preview_error = None;
        self.explorer.current_path = key.clone();
        if let Some(cached) = self.explorer.file_tree.get_dir(&key).cloned() {
            self.explorer.files = cached.entries;
            self.explorer.file_error = cached.error;
            self.explorer.files_loaded = true;
        } else {
            self.explorer.files.clear();
            self.explorer.file_error = None;
            self.explorer.files_loaded = false;
            self.request_explorer_dir(&key);
        }
        self.changes.pane(crate::pane::Pane::Explorer);
    }

    /// Switches between Tree and Folder views in the Files tab, persisting the preference and
    /// preserving cached directory listings.
    pub fn set_explorer_files_view(
        &mut self,
        mode: crate::config::FilesViewMode,
        focus_dir: Option<String>,
    ) {
        let changed_mode = self.config.explorer_files_view != mode;
        if changed_mode {
            self.config.explorer_files_view = mode;
            self.config.save();
        }
        match mode {
            crate::config::FilesViewMode::Folder => {
                let target = focus_dir.or_else(|| {
                    let cur = normalize_explorer_dir_path(&self.explorer.current_path);
                    (!cur.is_empty()).then_some(cur)
                });
                self.open_explorer_folder(target);
            }
            crate::config::FilesViewMode::Tree => {
                self.explorer.preview_path = None;
                self.explorer.preview_error = None;
                let target = focus_dir.unwrap_or_else(|| {
                    normalize_explorer_dir_path(&self.explorer.current_path)
                });
                let to_fetch = self.explorer.file_tree.expand_path_and_ancestors(&target);
                if !self.explorer.current_cwd.is_empty() {
                    let cwd = self.explorer.current_cwd.clone();
                    for dir in to_fetch {
                        self.send_cmd(UiCommand::ListFiles {
                            cwd: cwd.clone(),
                            path: (!dir.is_empty()).then_some(dir),
                        });
                    }
                }
                self.changes.pane(crate::pane::Pane::Explorer);
            }
        }
    }

    /// Switches Changes comparison scope and refreshes the diff subscription.
    pub fn set_diff_scope(&mut self, scope: DiffScope) {
        if self.explorer.diff_scope == scope {
            return;
        }
        self.explorer.save_diff_lru(self.config.hide_whitespace);
        self.explorer.diff_scope = scope;
        self.sync_explorer_for_selected();
    }

    fn refresh_explorer_inner(&mut self, force: bool) {
        let Some(cwd) = self.selected_directory().map(ToOwned::to_owned) else {
            return;
        };
        let ignore_whitespace = self.config.hide_whitespace;
        let mut released_prev_diff_sub = false;
        if self.explorer.current_cwd != cwd {
            let had_prev_cwd = !self.explorer.current_cwd.is_empty();
            released_prev_diff_sub = self.explorer.diff_subscribed.is_some();
            let previous = &mut self.explorer;
            if had_prev_cwd {
                self.workspace_panels.insert(previous.current_cwd.clone(), WorkspacePanel {
                    tab: previous.active_tab,
                    path: std::mem::take(&mut previous.current_path),
                    preview: previous.preview_path.take(),
                    diff_scope: previous.diff_scope,
                });
            }
            self.explorer.save_diff_lru(ignore_whitespace);
            self.explorer.save_file_tree_lru();
            let mut lru = std::mem::take(&mut self.explorer.diff_lru);
            let mut file_tree_lru = std::mem::take(&mut self.explorer.file_tree_lru);
            let diff_version = self.explorer.diff_version.wrapping_add(1);
            let diff_epoch = self.explorer.next_diff_epoch();
            let next_tree_version = self.explorer.file_tree.version.wrapping_add(1);
            let saved = self.workspace_panels.remove(&cwd);
            let next_tab = saved.as_ref().map_or(self.explorer.active_tab, |s| s.tab);
            let next_scope = saved.as_ref().map_or(
                if had_prev_cwd { DiffScope::All } else { self.explorer.diff_scope },
                |s| s.diff_scope,
            );
            let expected_compare = match next_scope {
                DiffScope::Uncommitted => Some(DiffCompare::uncommitted()),
                _ => self.checkout_statuses.get(&cwd).and_then(|st| {
                    DiffCompare::for_scope(next_scope, st.comparison_base_ref.as_deref())
                }),
            };
            let cached = expected_compare.as_ref().and_then(|cmp| {
                lru.iter()
                    .position(|(c, cached_cmp, ws, _)| {
                        c == &cwd && cached_cmp == cmp && *ws == ignore_whitespace
                    })
                    .map(|pos| lru.remove(pos).3)
            });
            let mut next_file_tree = file_tree_lru
                .iter()
                .position(|(c, _)| c == &cwd)
                .map(|pos| file_tree_lru.remove(pos).1)
                .unwrap_or_default();
            next_file_tree.clear_loading();
            next_file_tree.version = next_file_tree.version.max(next_tree_version).wrapping_add(1);
            self.explorer = ExplorerState {
                active_tab: next_tab,
                current_cwd: cwd.clone(),
                file_tree: next_file_tree,
                file_tree_lru,
                diff_version,
                diff_epoch,
                diff_scope: next_scope,
                diff_lru: lru,
                ..ExplorerState::default()
            };
            if let Some(saved) = saved {
                self.explorer.current_path = saved.path;
                self.explorer.preview_path = saved.preview;
            }
            let active_folder = normalize_explorer_dir_path(&self.explorer.current_path);
            if let Some(cached_dir) = self.explorer.file_tree.get_dir(&active_folder).cloned() {
                self.explorer.files = cached_dir.entries;
                self.explorer.file_error = cached_dir.error;
                self.explorer.files_loaded = true;
            }
            if let Some(files) = cached {
                self.explorer.diff_compare = expected_compare;
                self.explorer.diff_files = files;
                self.explorer.rebuild_diff_index();
            }
            self.local_diff_pending_file = None;
            if next_tab != ExplorerTab::Changes && released_prev_diff_sub {
                self.send_cmd(UiCommand::ReleaseDiff);
                released_prev_diff_sub = false;
            }
        }
        match self.explorer.active_tab {
            ExplorerTab::Files => {
                if let Some(path) = self.explorer.preview_path.clone()
                    && !explorer::is_raster_image_path(&path)
                {
                    let cwd = cwd.clone();
                    self.send_cmd(UiCommand::ReadFile { cwd, path });
                }
                let active_folder = normalize_explorer_dir_path(&self.explorer.current_path);
                if force {
                    self.explorer.files_loaded = false;
                    self.explorer.file_error = None;
                    let mut to_fetch = self.explorer.file_tree.invalidate_all_keep_expanded();
                    if self.config.explorer_files_view == crate::config::FilesViewMode::Folder
                        && !active_folder.is_empty()
                        && self.explorer.file_tree.begin_loading(&active_folder)
                    {
                        to_fetch.push(active_folder);
                    }
                    for dir in to_fetch {
                        self.send_cmd(UiCommand::ListFiles {
                            cwd: cwd.clone(),
                            path: (!dir.is_empty()).then_some(dir),
                        });
                    }
                } else {
                    if self.explorer.file_tree.get_dir("").is_none() {
                        self.explorer.files_loaded = false;
                    }
                    if self.explorer.file_tree.begin_loading("") {
                        self.send_cmd(UiCommand::ListFiles {
                            cwd: cwd.clone(),
                            path: None,
                        });
                    }
                    if self.config.explorer_files_view == crate::config::FilesViewMode::Folder
                        && !active_folder.is_empty()
                    {
                        if self.explorer.file_tree.get_dir(&active_folder).is_none() {
                            self.explorer.files_loaded = false;
                        }
                        if self.explorer.file_tree.begin_loading(&active_folder) {
                            self.send_cmd(UiCommand::ListFiles {
                                cwd,
                                path: Some(active_folder),
                            });
                        }
                    }
                }
            }
            ExplorerTab::Changes => {
                let scope = self.explorer.diff_scope;
                let known_status = self.checkout_statuses.get(&cwd);
                if (force || known_status.is_none())
                    && (force || self.checkout_status_requested.insert(cwd.clone()))
                {
                    self.send_cmd(UiCommand::FetchCheckoutStatus { cwd: cwd.clone() });
                }
                let compare = match scope {
                    DiffScope::Uncommitted => Some(DiffCompare::uncommitted()),
                    DiffScope::All | DiffScope::Committed => {
                        let Some(status) = known_status else {
                            // Wait for daemon checkout status so All/Committed diffs against the right base ref.
                            let drop_sub = released_prev_diff_sub
                                || self.explorer.diff_subscribed.take().is_some();
                            if drop_sub {
                                self.send_cmd(UiCommand::ReleaseDiff);
                            }
                            if self.explorer.diff_compare.is_some() {
                                self.explorer.save_diff_lru(ignore_whitespace);
                                self.explorer.diff_files.clear();
                                self.explorer.diff_index.clear();
                                self.explorer.diff_compare = None;
                                self.explorer.committed_diff_files.clear();
                                self.explorer.diff_resync_pending = false;
                                self.explorer.next_diff_epoch();
                                self.explorer.rebuild_diff_index();
                            }
                            self.explorer.diff_error = None;
                            self.explorer.diff_loaded = false;
                            self.local_diff_pending_file = None;
                            return;
                        };
                        DiffCompare::for_scope(scope, status.comparison_base_ref.as_deref())
                    }
                };
                let Some(compare) = compare else {
                    if released_prev_diff_sub || self.explorer.diff_subscribed.take().is_some() {
                        self.send_cmd(UiCommand::ReleaseDiff);
                    }
                    self.explorer.diff_compare = None;
                    self.explorer.diff_files.clear();
                    self.explorer.committed_diff_files.clear();
                    self.explorer.diff_resync_pending = false;
                    self.explorer.diff_error = None;
                    self.explorer.diff_loaded = true;
                    self.explorer.next_diff_epoch();
                    self.explorer.rebuild_diff_index();
                    self.local_diff_pending_file = None;
                    return;
                };

                let already_live = !force
                    && self.explorer.diff_error.is_none()
                    && self.explorer.diff_subscribed.as_ref().is_some_and(
                        |(sub_cwd, sub_cmp, ws)| {
                            sub_cwd == &cwd && sub_cmp == &compare && *ws == ignore_whitespace
                        },
                    );
                if already_live {
                    return;
                }
                if self.explorer.diff_compare.as_ref() != Some(&compare) {
                    self.explorer.save_diff_lru(ignore_whitespace);
                    self.explorer.diff_files.clear();
                    self.explorer.diff_index.clear();
                    self.explorer.diff_error = None;
                    self.explorer.rebuild_diff_index();
                }
                if !force
                    && self.explorer.diff_files.is_empty()
                    && let Some(files) =
                        self.explorer.take_diff_lru(&cwd, &compare, ignore_whitespace)
                {
                    self.explorer.diff_files = files;
                    self.explorer.rebuild_diff_index();
                }
                let epoch = self.explorer.next_diff_epoch();
                self.explorer.daemon_diff_answered = false;
                self.explorer.committed_diff_files.clear();
                self.explorer.diff_resync_pending = false;
                self.explorer.diff_compare = Some(compare.clone());
                self.explorer.diff_subscribed =
                    Some((cwd.clone(), compare.clone(), ignore_whitespace));
                if force || self.explorer.diff_files.is_empty() {
                    self.explorer.diff_loaded = false;
                }
                self.local_diff_pending_file = None;
                self.send_cmd(UiCommand::FetchDiff {
                    cwd: cwd.clone(),
                    compare: compare.clone(),
                    ignore_whitespace,
                    force,
                    epoch,
                });
                if self.explorer.diff_files.is_empty()
                    && crate::local_diff::is_local_daemon(&self.daemon_url)
                    && std::path::Path::new(&cwd).is_dir()
                {
                    self.local_diff
                        .get_or_insert_with(crate::local_diff::LocalDiffWorker::new)
                        .request_list(epoch, cwd, compare, ignore_whitespace, None);
                }
            }
            ExplorerTab::Tasks => {
                if let Some((parent_id, sub_id)) = self.viewing_provider_subagent.clone() {
                    if force
                        || self
                            .provider_subagent_timelines
                            .get(&(parent_id.clone(), sub_id.clone()))
                            .is_none_or(|tl| !tl.loaded && !tl.fetching)
                    {
                        self.fetch_provider_subagent_timeline(&parent_id, &sub_id);
                    }
                } else if let Some(agent_id) = self.selected_agent_id.clone() {
                    if force
                        || self
                            .timelines
                            .get(&agent_id)
                            .is_none_or(|tl| !tl.loaded && !tl.fetching)
                    {
                        self.fetch_timeline(&agent_id);
                    }
                    if force
                        && self.features().agent_background_work
                        && self
                            .agents
                            .get(&agent_id)
                            .is_some_and(|a| a.snapshot.background_tasks() > 0)
                    {
                        self.list_background_work(&agent_id);
                    }
                }
                self.changes.pane(crate::pane::Pane::Explorer);
            }
            ExplorerTab::Subagents => {
                if let Some(agent_id) = self.selected_agent_id.clone() {
                    if force {
                        self.provider_subagent_listed.remove(&agent_id);
                    }
                    self.ensure_provider_subagents_listed(&agent_id);
                }
            }
            ExplorerTab::Board => self.board.refresh |= force,
            ExplorerTab::Cua => {
                if force {
                    self.cua.refresh = true;
                    if self.cua_available() {
                        let cmd = self.cua.control("refresh_diagnostics");
                        self.send_cmd(cmd);
                    }
                }
            }
            ExplorerTab::Processes => {
                if force {
                    if self.sees_processes() {
                        self.processes.request_refresh();
                    } else if self.is_remote_resources() {
                        self.remote_resources.last_requested = None;
                    }
                }
            }
            // [`Self::poll_worktrees`] reads them.
            ExplorerTab::Disk | ExplorerTab::Sortie => {}
            ExplorerTab::Memory => {
                if force || !self.manager.memory.loaded {
                    self.refresh_manager_memories();
                }
            }
        }
    }

    /// Runs a local `git diff` for a single `LOADING` file when connected to a local daemon, so
    /// that a clicked file shows in a few milliseconds, without waiting for the daemon to stream
    /// every other file.
    pub fn request_local_file_diff(
        &mut self,
        ctx: &egui::Context,
        path: &str,
        old_path: Option<&str>,
        is_new: bool,
    ) {
        if !crate::local_diff::is_local_daemon(&self.daemon_url) {
            return;
        }
        let cwd = self.explorer.current_cwd.as_str();
        if cwd.is_empty() || !std::path::Path::new(cwd).is_dir() {
            return;
        }
        let Some(compare) = self.explorer.diff_compare.clone() else {
            return;
        };
        let epoch = self.explorer.diff_epoch;
        if self
            .local_diff_pending_file
            .as_ref()
            .is_some_and(|(e, c, p)| *e == epoch && c == cwd && p == path)
        {
            return;
        }
        self.local_diff_pending_file = Some((epoch, cwd.to_owned(), path.to_owned()));
        let ignore_whitespace = self.config.hide_whitespace;
        self.local_diff
            .get_or_insert_with(crate::local_diff::LocalDiffWorker::new)
            .request_file(
                epoch,
                cwd.to_owned(),
                compare,
                path.to_owned(),
                old_path.map(ToOwned::to_owned),
                is_new,
                ignore_whitespace,
                Some(ctx),
            );
    }

    /// Applies completed background local-diff results when still relevant and not superseded by
    /// the daemon.
    fn poll_local_diff_events(&mut self, ctx: &egui::Context) -> bool {
        let Some(worker) = self.local_diff.as_ref() else {
            return false;
        };
        worker.bind_ctx(ctx);
        let mut changed = false;
        while let Some(res) = worker.try_recv() {
            match res {
                crate::local_diff::LocalDiffResult::Listed {
                    epoch,
                    cwd,
                    compare,
                    ignore_whitespace,
                    files,
                } => {
                    if epoch != self.explorer.diff_epoch
                        || self.explorer.current_cwd != cwd
                        || self.explorer.diff_compare.as_ref() != Some(&compare)
                        || ignore_whitespace != self.config.hide_whitespace
                        || self.explorer.daemon_diff_answered
                        || !self.explorer.diff_files.is_empty()
                    {
                        continue;
                    }
                    with_explorer_state(explorer::view_id(), |view| {
                        view.replace_files(&self.explorer.diff_files, &files);
                    });
                    if files.is_empty() {
                        self.explorer.diff_loaded = true;
                    }
                    self.explorer.diff_files = files;
                    self.explorer.rebuild_diff_index();
                    changed = true;
                }
                crate::local_diff::LocalDiffResult::SingleFile {
                    epoch,
                    cwd,
                    compare,
                    path,
                    hunks,
                    is_binary,
                    too_large,
                } => {
                    if epoch != self.explorer.diff_epoch
                        || self.explorer.current_cwd != cwd
                        || self.explorer.diff_compare.as_ref() != Some(&compare)
                    {
                        continue;
                    }
                    if let Some(&idx) = self.explorer.diff_index.get(&path)
                        && let Some(file) = self.explorer.diff_files.get_mut(idx)
                    {
                        let needs_rescue = file.status.is_none()
                            && !file.is_binary
                            && file.hunks.is_empty()
                            && (file.additions > 0 || file.deletions > 0);
                        if !file.is_loading() && !needs_rescue {
                            continue;
                        }
                        if is_binary {
                            file.is_binary = true;
                            file.status = Some("binary".to_owned());
                        } else if too_large {
                            file.status = Some("too_large".to_owned());
                        } else if !hunks.is_empty() || (file.additions == 0 && file.deletions == 0)
                        {
                            file.hunks = hunks;
                            file.status = None;
                        } else {
                            continue;
                        }
                        if self.explorer.diff_loaded && self.explorer.diff_error.is_none() {
                            self.explorer
                                .committed_diff_files
                                .insert(file.path.clone(), file.clone());
                        }
                        self.explorer.diff_version = self.explorer.diff_version.wrapping_add(1);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Sends `prompt` to `agent_id`, opening that conversation while preserving any unsent draft.
    pub fn send_prompt_to_agent(&mut self, agent_id: String, prompt: String) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.show_toast("Not connected. Connect to a daemon to send a prompt.");
            return;
        }
        let trimmed = prompt.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        self.select_agent(agent_id.clone());
        self.dispatch_message_to_agent(
            agent_id,
            trimmed,
            Vec::new(),
            ComposerDraft::default(),
            self.config.send_behavior,
        );
        self.show_toast("Prompt sent");
    }

    /// Appends the user's message in the frame of the key press, before the daemon confirms it.
    /// Expands `paseo-alias` slash commands and handles `/alias add|remove|list`.
    pub fn send_composer_message(&mut self) {
        self.send_composer_message_as(self.config.send_behavior);
    }

    /// Sends composer contents (`behavior` controls active-turn handling).
    pub fn send_composer_message_as(&mut self, behavior: SendBehavior) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.show_toast("Not connected. Your message is kept as a draft.");
            return;
        }
        let mut text = self.composer_text.trim().to_owned();
        let has_images = !self.pasted_images.is_empty();
        if text.is_empty() && !has_images {
            return;
        }

        if !has_images && let Some((plugin_id, command)) = self.plugin_command_in(&text) {
            self.composer_text.clear();
            self.plugin_events.push((plugin_id, command));
            return;
        }

        // Handle `/bp-timeline [1|2|3]` (Better Paseo agent steps level)
        if self.use_builtin_better_paseo()
            && (text == "/bp-timeline" || text.starts_with("/bp-timeline "))
        {
            let arg = text.strip_prefix("/bp-timeline").unwrap_or("").trim();
            let next = match arg {
                "" => self.config.better_paseo.agent_steps.next(),
                "1" | "simple" => crate::config::AgentStepsLevel::Simple,
                "2" | "standard" => crate::config::AgentStepsLevel::Standard,
                "3" | "detailed" => crate::config::AgentStepsLevel::Detailed,
                _ => {
                    self.show_toast("Use /bp-timeline [1|2|3]");
                    return;
                }
            };
            self.config.better_paseo.enabled = true;
            self.config.better_paseo.agent_steps = next;
            self.config.save();
            self.composer_text.clear();
            self.show_toast(format!("Agent steps: {}", next.label()));
            return;
        }

        // Handle `/yolo [off|log]`
        if self.config.builtin_plugin_uis.use_yolo() && (text == "/yolo" || text.starts_with("/yolo ")) {
            match text["/yolo".len()..].trim() {
                "" if self.yolo_mode => self.show_toast("YOLO mode is on already. Use /yolo off to turn it off."),
                "" => self.yolo_confirm_open = true,
                "off" => self.disable_yolo_mode(),
                "log" => self.open_view(ActiveView::Yolo),
                _ => {
                    self.show_toast("Use /yolo, /yolo off or /yolo log");
                    return;
                }
            }
            self.composer_text.clear();
            return;
        }

        if self.use_builtin_daybreak()
            && let Some(args) = text.strip_prefix("/daybreak")
            && (args.is_empty() || args.starts_with(char::is_whitespace))
            && self.has_plugin("paseo-daybreak")
            && let Some(agent_id) = self.selected_agent_id.clone()
        {
            let value = match args.trim().to_ascii_lowercase().as_str() {
                "" => None,
                "on" => Some(true),
                "off" => Some(false),
                _ => return self.show_toast("Use /daybreak on or /daybreak off"),
            };
            return self.set_daybreak(&agent_id, value, true);
        }

        if self.use_builtin_aliases()
            && self.has_plugin("paseo-alias")
            && let Some(command) = crate::plugins::parse_alias_command(&text)
        {
            let change = match command {
                Err(error) => return self.show_toast(error),
                Ok(AliasCommand::List) => {
                    self.composer_text.clear();
                    return self.open_view(ActiveView::Aliases);
                }
                Ok(AliasCommand::Change(change)) => change,
            };
            if change.text.is_none() && !self.aliases.aliases.contains_key(&change.name) {
                return self.show_toast(format!("There is no alias /{}", change.name));
            }
            if self.aliases.saving.is_some() {
                return self.show_toast("Another alias is being saved. Try again in a moment.");
            }
            self.save_alias(change);
            if let Some(error) = self.aliases.error.clone() {
                return self.show_toast(error);
            }
            self.aliases.unsent = Some((
                self.selected_agent_id.clone(),
                std::mem::take(&mut self.composer_text),
            ));
            return;
        }

        if self.use_builtin_aliases()
            && !text.is_empty()
            && let Some(expanded) = expand_draft_alias(&self.aliases.aliases, &text)
        {
            match expanded {
                Ok(resolved) => text = resolved,
                Err(err) => {
                    self.show_toast(err);
                    return;
                }
            }
        }

        let targets: Vec<String> = if self.broadcast.active {
            let valid = self.broadcast_valid_targets();
            if valid.is_empty() {
                self.selected_agent_id.iter().cloned().collect()
            } else {
                valid
            }
        } else {
            self.selected_agent_id.iter().cloned().collect()
        };
        if targets.is_empty() {
            return;
        }
        let raw_trimmed = self.composer_text.trim().to_owned();
        if !raw_trimmed.is_empty() {
            for target_id in &targets {
                let hist = self.sent_history.entry(target_id.clone()).or_default();
                if hist.last().map(String::as_str) != Some(raw_trimmed.as_str()) {
                    hist.push(raw_trimmed.clone());
                }
            }
        }
        let draft = ComposerDraft {
            text: std::mem::take(&mut self.composer_text),
            images: self.pasted_images.clone(),
        };
        self.history_cursor = None;
        self.history_saved_draft.clear();
        let images: Vec<(String, String)> = self
            .pasted_images
            .drain(..)
            .map(|im| (im.base64_png, "image/png".to_owned()))
            .collect();
        let multi_count = targets.len();
        for target_id in targets {
            self.dispatch_message_to_agent(
                target_id,
                text.clone(),
                images.clone(),
                draft.clone(),
                behavior,
            );
        }
        if multi_count > 1 {
            self.subscribe_timelines();
            self.show_toast(format!("Sent to {}", plural(multi_count, "tab")));
        }
    }

    fn dispatch_message_to_agent(
        &mut self,
        agent_id: String,
        text: String,
        images: Vec<(String, String)>,
        draft: ComposerDraft,
        behavior: SendBehavior,
    ) {
        let client_message_id = format!("ui-msg-{}", self.client_msg_seq);
        self.client_msg_seq += 1;
        let staged_switch = self.staged_switches.remove(&agent_id).filter(|sw| {
            self.agents
                .get(&agent_id)
                .is_some_and(|a| a.snapshot.provider != sw.provider)
        });
        let is_running = self
            .agents
            .get(&agent_id)
            .is_some_and(|a| a.snapshot.is_running());
        let queue_switch = staged_switch.is_some() && is_running && self.supports_agent_message_queue();

        let previous_status = if !queue_switch {
            self.agents
                .get(&agent_id)
                .filter(|a| !a.snapshot.is_running())
                .map(|a| a.snapshot.status.clone())
        } else {
            None
        };
        let user_images: Vec<UserImage> = draft.images.iter().map(UserImage::from_pasted).collect();
        self.unanswered.insert(
            client_message_id.clone(),
            UnansweredEntry {
                agent_id: agent_id.clone(),
                draft,
                provider_switch: staged_switch.clone(),
                previous_status,
            },
        );

        let tl = self
            .timelines
            .entry(agent_id.clone())
            .or_insert_with(|| AgentTimeline::new(&agent_id));
        tl.push_row(
            &jiff::Timestamp::now().to_string(),
            TimelineRowKind::User {
                text: text.clone(),
                images: user_images,
                sent: Some(client_message_id.clone()),
            },
            None,
        );
        tl.go_to_end();
        crate::motion::message_sent(&agent_id);
        // It is in the conversation of the main agent.
        self.viewing_provider_subagent = None;

        if !queue_switch
            && let Some(entry) = self.agents.get_mut(&agent_id)
        {
            entry.snapshot.status = "running".into();
            if !self.running_agent_ids.iter().any(|existing| existing == &agent_id) {
                self.running_agent_ids.push(agent_id.clone());
            }
        }

        if let Some(sw) = staged_switch {
            self.send_cmd(UiCommand::SwitchProvider(SwitchProviderParams {
                agent_id,
                provider: sw.provider,
                model: sw.model,
                mode_id: sw.mode_id,
                thinking_option_id: sw.thinking_option_id,
                provider_options: sw.provider_options,
                text: Some(text),
                client_message_id,
                images,
                queue_if_running: queue_switch,
            }));
        } else {
            let active_turn_behavior = match behavior {
                SendBehavior::Steer => "steer",
                SendBehavior::Queue => "queue",
                SendBehavior::Interrupt => "interrupt",
            }
            .to_owned();

            self.send_cmd(UiCommand::SendMessage {
                agent_id,
                text,
                client_message_id,
                active_turn_behavior,
                images,
            });
        }
    }

    /// What the connected daemon can do.
    pub fn features(&self) -> crate::protocol::ServerFeatures {
        match &self.connection {
            ConnectionState::Connected(info) => info.features,
            _ => crate::protocol::ServerFeatures::default(),
        }
    }

    pub fn supports_provider_switching(&self) -> bool {
        self.features().provider_switching
    }

    pub fn supports_imperative_provider_switch(&self) -> bool {
        self.features().imperative_provider_switch
    }

    pub fn supports_agent_message_queue(&self) -> bool {
        self.features().agent_message_queue
    }

    /// Migrates an idle agent to its staged provider immediately without sending a prompt.
    pub fn switch_provider_now(&mut self, agent_id: &str) {
        if !self.supports_imperative_provider_switch() {
            return;
        }
        if self.in_flight_switches.contains_key(agent_id) {
            self.show_toast("Provider switch is already in progress for this chat");
            return;
        }
        let Some(agent) = self.agents.get(agent_id) else {
            return;
        };
        if agent.snapshot.is_running() {
            return;
        }
        let current = agent.snapshot.provider.clone();
        let Some(sw) = self
            .staged_switches
            .remove(agent_id)
            .filter(|sw| sw.provider != current)
        else {
            return;
        };
        self.in_flight_switches.insert(agent_id.to_owned(), sw.clone());
        let client_message_id = format!("ui-sw-{}", self.client_msg_seq);
        self.client_msg_seq += 1;
        self.unanswered.insert(
            client_message_id.clone(),
            UnansweredEntry {
                agent_id: agent_id.to_owned(),
                draft: ComposerDraft::default(),
                provider_switch: Some(sw.clone()),
                previous_status: None,
            },
        );
        self.send_cmd(UiCommand::SwitchProvider(SwitchProviderParams {
            agent_id: agent_id.to_owned(),
            provider: sw.provider,
            model: sw.model,
            mode_id: sw.mode_id,
            thinking_option_id: sw.thinking_option_id,
            provider_options: sw.provider_options,
            text: None,
            client_message_id,
            images: Vec::new(),
            queue_if_running: false,
        }));
    }

    pub fn stage_provider_switch(&mut self, agent_id: &str, provider: String) {
        let same_provider = self
            .agents
            .get(agent_id)
            .is_some_and(|a| a.snapshot.provider == provider);
        if same_provider {
            self.staged_switches.remove(agent_id);
            return;
        }
        let mode_id = self
            .providers
            .iter()
            .find(|e| e.provider == provider)
            .and_then(|e| e.default_mode_id.clone());
        self.staged_switches.insert(
            agent_id.to_owned(),
            StagedProviderSwitch {
                provider,
                model: None,
                mode_id,
                thinking_option_id: None,
                provider_options: serde_json::Map::new(),
            },
        );
    }

    pub fn clear_staged_provider_switch(&mut self, agent_id: &str) {
        self.staged_switches.remove(agent_id);
    }

    /// The id of the first message of a new agent, unlike that of any other message.
    fn new_message_id(&mut self) -> String {
        let id = format!("ui-new-{}", self.client_msg_seq);
        self.client_msg_seq += 1;
        id
    }

    /// If only the first message failed, keep it in the new agent's chat for retry.
    fn accept_new_agent(&mut self, agent: AgentSnapshot, error: Option<String>) -> String {
        let id = agent.id.clone();
        let entry = self.agent_entry(agent, None);
        self.agents.insert(id.clone(), entry);
        self.closed_tabs.remove(&id);
        self.cancelling_closed_tabs.remove(&id);
        if !self.open_tabs.contains(&id) {
            self.open_tabs.push(id.clone());
            self.subscribe_timelines();
        }
        if self.yolo_mode {
            self.auto_approve_agent_permissions(&id);
        }
        let draft = &mut self.new_workspace;
        draft.title.clear();
        draft.branch_name.clear();
        draft.ref_name = None;
        draft.worktree_action = WorktreeAction::default();
        let sent_prompt = self.new_workspace_sent_prompt.take();
        let message = ComposerDraft {
            text: std::mem::take(&mut draft.prompt),
            images: std::mem::take(&mut self.new_workspace_images),
        };
        if let Some(error) = error {
            self.show_toast(format!("The message was not sent: {error}"));
            self.drafts.insert(id.clone(), message);
        } else {
            let (text, sent_id) = sent_prompt.unwrap_or_else(|| (message.text.trim().to_owned(), self.new_message_id()));
            // The history may have come before this answer, with the message in it.
            let is_shown = self.timelines.get(&id).is_some_and(|tl| tl.last_user_row.is_some());
            if !is_shown && (!text.is_empty() || !message.images.is_empty()) {
                let tl = self
                    .timelines
                    .entry(id.clone())
                    .or_insert_with(|| AgentTimeline::new(&id));
                tl.push_row(
                    &jiff::Timestamp::now().to_string(),
                    TimelineRowKind::User {
                        text,
                        images: message.images.iter().map(UserImage::from_pasted).collect(),
                        sent: Some(sent_id),
                    },
                    None,
                );
                tl.go_to_end();
            }
        }
        id
    }

    /// Keeps the first message until the daemon has made the agent.
    pub fn create_new_agent(&mut self, ctx: &egui::Context) {
        if self.creating {
            return;
        }
        if let Some(lack) = self.new_workspace_lacks() {
            self.show_toast(lack);
            return;
        }
        let cwd = self.new_agent_folder().to_owned();
        let mut prompt = self.new_workspace.prompt.trim().to_owned();
        if self.use_draft_aliases()
            && let Some(expansion) = expand_draft_alias(&self.aliases.aliases, &prompt)
        {
            match expansion {
                Ok(expanded) => prompt = expanded,
                Err(error) => return self.show_toast(error),
            }
        } else if let Some((plugin_id, command)) = self.plugin_command_in(&prompt) {
            if !self.new_workspace_images.is_empty() {
                return self.show_toast("This plugin command cannot take images. Remove them to run it.");
            }
            self.dispatch_aot_event(&plugin_id, &command, ctx);
            self.new_workspace.prompt.clear();
            self.focus_composer = true;
            return;
        }
        let subscription_account_id = self.new_workspace.subscription_account_id.clone().filter(|id| {
            self.use_builtin_subscriptions()
                && self
                    .subscriptions
                    .providers
                    .get(&self.new_workspace.provider)
                    .is_some_and(|family| {
                        self.subscriptions
                            .accounts
                            .iter()
                            .any(|a| a.id == *id && a.family == *family && !a.disabled)
                    })
        });
        let daybreak = self.new_workspace.daybreak.filter(|_| self.offers_daybreak_for_draft());
        let initial_prompt = Some(prompt.clone()).filter(|prompt| !prompt.is_empty());
        let client_message_id = self.new_message_id();
        self.new_workspace_sent_prompt = Some((prompt, client_message_id.clone()));
        let params = CreateAgentParams {
            provider: self.new_workspace.provider.clone(),
            cwd: cwd.clone(),
            workspace_id: self.new_workspace.workspace_id.clone(),
            model: self.new_workspace.model.clone(),
            mode_id: self.new_workspace.mode_id.clone(),
            thinking_option_id: self.new_workspace.thinking_option_id.clone(),
            subscription_account_id,
            daybreak,
            initial_prompt,
            client_message_id: Some(client_message_id),
            images: self.new_workspace_images.iter()
                .map(|image| (image.base64_png.clone(), "image/png".to_owned()))
                .collect(),
            agent_id: None,
            title: None,
            sandbox: None,
        };

        self.creating = true;
        if params.workspace_id.is_some() {
            self.send_cmd(UiCommand::CreateAgent(params));
            return;
        }
        let draft = &self.new_workspace;
        let filled = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        let project_id = self.new_workspace_project().map(|project| project.project_id.clone());
        let source = if draft.placement == WorkspacePlacement::NoProject {
            WorkspaceSource::ManagedDirectory
        } else if self.makes_worktree() {
            WorkspaceSource::Worktree {
                cwd,
                project_id,
                action: draft.worktree_action,
                ref_name: draft.ref_name.clone(),
                branch_name: filled(&draft.branch_name),
            }
        } else {
            WorkspaceSource::Directory { path: cwd, project_id }
        };
        let title = filled(&draft.title);
        let idempotency_key = Some(
            self.new_workspace
                .pending_idempotency_key
                .get_or_insert_with(crate::browser::new_uuid_v4)
                .clone(),
        );
        let agent = Some(params);
        self.send_cmd(UiCommand::CreateWorkspace(CreateWorkspaceParams {
            source,
            title,
            agent,
            idempotency_key,
        }));
    }

    pub fn respond_permission(
        &mut self,
        agent_id: &str,
        request_id: &str,
        answer: PermissionAnswer,
    ) {
        let key = (agent_id.to_owned(), request_id.to_owned());
        if self.pending_permission_responses.contains_key(&key) {
            return;
        }
        if matches!(self.connection, ConnectionState::Disconnected(_)) {
            self.show_toast("Not connected. Permission response was not sent.");
            return;
        }
        // Dismiss the permission card in the frame of the click, keeping a copy so failure or
        // disconnect restores both the card and any typed question answers.
        let before_agent = self.agent_status(agent_id);
        let ws_id = self
            .agents
            .get(agent_id)
            .and_then(|e| e.snapshot.workspace_id.clone());
        let before_ws = ws_id.as_deref().map(|id| self.workspace_status(id));
        let mut removed = None;
        if let Some(entry) = self.agents.get_mut(agent_id)
            && let Some(perms) = &mut entry.snapshot.pending_permissions
            && let Some(pos) = perms.iter().position(|p| p.id == request_id)
        {
            removed = Some(perms.remove(pos));
            self.sidebar_tree.mark_dirty();
        }
        if let Some(req) = removed {
            self.pending_permission_responses.insert(
                key,
                PendingPermissionResponse {
                    request: req,
                },
            );
            self.note_agent_status_mutation(agent_id, ws_id.as_deref(), before_agent, before_ws);
        }
        self.send_cmd(UiCommand::RespondPermission {
            agent_id: agent_id.to_owned(),
            request_id: request_id.to_owned(),
            answer,
        });
    }

    /// Opens the warning dialog to turn YOLO mode on, or turns it off right away.
    pub fn request_toggle_yolo_mode(&mut self) {
        if self.yolo_mode {
            self.disable_yolo_mode();
        } else if self.config.builtin_plugin_uis.use_yolo() {
            self.yolo_confirm_open = true;
        }
    }

    /// Enables YOLO mode for `minutes`, or until it is turned off.
    pub fn enable_yolo_mode_for(&mut self, minutes: Option<u32>) {
        self.enable_yolo_mode();
        if self.yolo_mode {
            self.yolo_until = minutes.map(|minutes| jiff::Timestamp::now().as_second() + i64::from(minutes) * 60);
        }
    }

    /// Moves the end of YOLO mode `minutes` further away, at most to a day from now.
    pub fn extend_yolo_mode(&mut self, minutes: u32) {
        let now = jiff::Timestamp::now().as_second();
        if let Some(until) = &mut self.yolo_until {
            *until = (*until + i64::from(minutes) * 60).min(now + 86_400);
        }
    }

    /// Turns YOLO mode off once its time is over. Runs before any request is approved.
    pub fn expire_yolo_mode(&mut self, now: i64) {
        if self.yolo_mode && self.yolo_until.is_some_and(|until| now >= until) {
            self.disable_yolo_mode();
            self.show_toast("YOLO mode is off: its time is over");
        }
    }

    /// Asks the `paseo-yolo` plugin whether it approves requests on the daemon.
    pub fn ask_yolo_plugin(&self, method: &str) {
        if self.has_plugin("paseo-yolo") {
            self.send_cmd(UiCommand::PluginRpc { plugin_id: "paseo-yolo".into(), method: method.into(), input: json!({}) });
        }
    }

    /// The commands that built-in plugin interfaces add to the message box of an agent.
    pub fn builtin_slash_commands(&self, provider: Option<&str>) -> Vec<crate::answers::SlashCommand> {
        let ui = &self.config.builtin_plugin_uis;
        let daybreak = provider == Some("codex") && self.use_builtin_daybreak() && self.has_plugin("paseo-daybreak");
        let all = [
            (ui.use_yolo(), "yolo", "[off|log]", "Approve requests of agents without asking"),
            (daybreak, "daybreak", "[on|off]", "Turn Daybreak on or off for this chat"),
            (self.use_builtin_better_paseo(), "bp-timeline", "[1|2|3]", "Choose how much detail agent steps show"),
        ];
        let shown = all.into_iter().filter(|(is_on, ..)| *is_on);
        shown
            .map(|(_, name, hint, description)| crate::answers::SlashCommand {
                name: name.into(),
                description: description.into(),
                argument_hint: hint.into(),
            })
            .collect()
    }

    /// Enables YOLO mode and approves pending permission requests.
    pub fn enable_yolo_mode(&mut self) {
        self.yolo_confirm_open = false;
        if !self.config.builtin_plugin_uis.use_yolo() {
            return;
        }
        self.yolo_mode = true;
        self.yolo_until = None;
        let approved = self.auto_approve_all_pending_permissions();
        match approved {
            0 => self.show_toast("YOLO mode on"),
            1 => self.show_toast("YOLO mode on. Approved 1 pending request."),
            n => self.show_toast(format!("YOLO mode on. Approved {n} pending requests.")),
        }
    }

    pub fn disable_yolo_mode(&mut self) {
        self.yolo_confirm_open = false;
        if self.yolo_mode {
            self.yolo_mode = false;
            self.yolo_until = None;
            self.yolo_approved.clear();
            self.show_toast("YOLO mode off");
        }
    }

    /// Polls active microphone dictation outside Vibe Mode (no-op when idle).
    pub fn poll_dictation(&mut self, ctx: &egui::Context) {
        if !self.dictation.is_active() {
            return;
        }
        let connected = matches!(self.connection, ConnectionState::Connected(_));
        let acts = self.dictation.poll_now(connected);
        self.apply_dictation_actions(ctx, acts);
        if !self.vibe.active
            && let crate::dictation::DictationPhase::Error(err) = self.dictation.phase.clone()
        {
            self.dictation.phase = crate::dictation::DictationPhase::Muted;
            self.show_toast(err);
        }
    }

    /// Executes commands or delivers finalized transcripts from `DictationController`.
    pub fn apply_dictation_actions(
        &mut self,
        ctx: &egui::Context,
        actions: Vec<crate::dictation::DictationAction>,
    ) {
        for action in actions {
            match action {
                crate::dictation::DictationAction::SendCommand(cmd) => self.send_cmd(cmd),
                crate::dictation::DictationAction::FinalTranscript(text) => {
                    if self.vibe.active {
                        let now = ctx.input(|i| i.time);
                        crate::ui::vibe::handle_final_transcript(ctx, self, text, now);
                    } else if self.manager.dictation.open {
                        self.handle_manager_dictation_final(ctx, text);
                    } else {
                        self.insert_dictated_text(&text);
                    }
                }
            }
        }
    }

    /// Appends finalized dictation into the active message composer with smart spacing.
    pub fn insert_dictated_text(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let target = match self.active_view {
            ActiveView::NewWorkspace => &mut self.new_workspace.prompt,
            _ => {
                if self.active_view != ActiveView::Conversation {
                    self.active_view = ActiveView::Conversation;
                }
                &mut self.composer_text
            }
        };
        if !target.is_empty() && !target.ends_with(char::is_whitespace) {
            target.push(' ');
        }
        target.push_str(trimmed);
        self.focus_composer = true;
        self.cursor_to_end = true;
    }

    /// Starts one-shot voice dictation, or finishes it if already recording.
    pub fn toggle_dictation(&mut self, ctx: &egui::Context) {
        let connected = matches!(self.connection, ConnectionState::Connected(_));
        if self.vibe.active {
            let acts = self
                .dictation
                .toggle_primary_action(Some(ctx.clone()), connected);
            self.apply_dictation_actions(ctx, acts);
            return;
        }
        if self.dictation.is_recording() {
            let acts = self.dictation.finish_recording();
            self.apply_dictation_actions(ctx, acts);
            return;
        }
        if self.dictation.is_transcribing() {
            return;
        }
        if !connected {
            self.show_toast("Not connected. Connect to a daemon to use voice dictation.");
            return;
        }
        if !matches!(
            self.active_view,
            ActiveView::Conversation | ActiveView::NewWorkspace
        ) {
            self.active_view = ActiveView::Conversation;
        }
        let acts = self.dictation.start_one_shot(Some(ctx.clone()), true);
        self.apply_dictation_actions(ctx, acts);
    }

    /// Finishes an active recording and waits for the final transcript.
    pub fn finish_dictation(&mut self, ctx: &egui::Context) {
        let acts = self.dictation.finish_recording();
        self.apply_dictation_actions(ctx, acts);
    }

    /// Cancels an active dictation stream and stops microphone capture in regular mode.
    pub fn cancel_dictation(&mut self, ctx: &egui::Context) {
        let acts = self.dictation.cancel_current();
        self.apply_dictation_actions(ctx, acts);
    }

    /// Opens Vibe Mode, or restores it if it is currently minimized.
    pub fn enter_vibe_mode(&mut self, ctx: &egui::Context) {
        if self.vibe.active {
            return;
        }
        if self.vibe.minimized {
            self.restore_vibe_mode(ctx);
            return;
        }
        self.command_center.open = false;
        self.add_project.open = false;
        self.block_details = None;
        self.active_view = ActiveView::Conversation;
        let acts = self.dictation.cancel_current();
        self.apply_dictation_actions(ctx, acts);
        let hands_free = self.vibe.enter(ctx, self.config.animates_interface());
        let mut busy: Vec<_> = self
            .agents
            .iter()
            .filter_map(|(id, agent)| {
                let status = agent.snapshot.agent_status();
                matches!(status, AgentStatus::Running | AgentStatus::NeedsInput)
                    .then_some((status != AgentStatus::NeedsInput, std::cmp::Reverse(agent.updated_secs), id, status))
            })
            .collect();
        busy.sort_unstable_by(|a, b| (a.0, a.1, a.2.as_str()).cmp(&(b.0, b.1, b.2.as_str())));
        for (_, _, id, status) in busy {
            self.vibe.band.seat(id, status);
        }
        self.send_cmd(UiCommand::PlayFor(Some(self.vibe.band.clone())));
        self.dictation.listen_mode = ListenMode::TapToTalk;
        if hands_free {
            self.dictation.listen_mode = ListenMode::HandsFree;
            self.dictation.start_mic(Some(ctx.clone()));
        }
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    /// Minimizes fullscreen Vibe Mode into the footer dock orb while keeping the music playing.
    pub fn minimize_vibe_mode(&mut self, ctx: &egui::Context) {
        if !self.vibe.active {
            return;
        }
        let acts = self.dictation.stop_all();
        self.apply_dictation_actions(ctx, acts);
        self.vibe.minimize(ctx, &self.palette, self.config.animates_interface());
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    /// Reopens minimized Vibe Mode in fullscreen without restarting the music.
    pub fn restore_vibe_mode(&mut self, ctx: &egui::Context) {
        if !self.vibe.minimized {
            return;
        }
        self.command_center.open = false;
        self.add_project.open = false;
        self.block_details = None;
        self.active_view = ActiveView::Conversation;
        let acts = self.dictation.cancel_current();
        self.apply_dictation_actions(ctx, acts);
        let hands_free = self.vibe.restore(ctx, self.config.animates_interface());
        self.dictation.listen_mode = ListenMode::TapToTalk;
        if hands_free {
            self.dictation.listen_mode = ListenMode::HandsFree;
            self.dictation.start_mic(Some(ctx.clone()));
        }
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    /// Leaves Vibe Mode (from fullscreen or minimized), closes the microphone, fades music out, and restores the window.
    pub fn exit_vibe_mode(&mut self, ctx: &egui::Context) {
        if !self.vibe.is_running() {
            return;
        }
        let was_fullscreen_vibe = self.vibe.active;
        if was_fullscreen_vibe {
            let acts = self.dictation.stop_all();
            self.apply_dictation_actions(ctx, acts);
        }
        self.send_cmd(UiCommand::PlayFor(None));
        let summary = crate::ui::vibe::summary(self.vibe.band.tally());
        if !summary.is_empty() {
            self.show_toast(summary);
        }
        let was_following = !self.vibe.following.is_empty();
        self.vibe.exit(ctx, &self.palette, self.config.animates_interface());
        if was_following {
            self.subscribe_timelines();
        }
        self.changes.pane(crate::pane::Pane::Sidebar);
    }

    pub fn toggle_zen_mode(&mut self, ctx: &egui::Context) {
        self.config.zen_mode = !self.config.zen_mode;
        self.config.save();
        self.changes.pane(crate::pane::Pane::Sidebar);
        ctx.request_repaint();
    }

    pub fn toggle_vibe_mode(&mut self, ctx: &egui::Context) {
        if self.vibe.active {
            self.exit_vibe_mode(ctx);
        } else if self.vibe.minimized {
            self.restore_vibe_mode(ctx);
        } else {
            self.enter_vibe_mode(ctx);
        }
    }

    /// How many pending permission requests across all agents YOLO mode would approve right now.
    pub fn pending_approvable_permission_count(&self) -> usize {
        let approvable = |entry: &AgentEntry| entry.snapshot.pending_permissions.iter().flatten().filter(|req| req.auto_approve_answer().is_some()).count();
        let counts = self.agents.iter().map(|(id, entry)| (id, approvable(entry)));
        counts.filter(|(id, count)| *count > 0 && !self.bug_reports.is_kept_in(id)).map(|(_, count)| count).sum()
    }

    /// How many pending user questions across all agents are waiting for a human answer.
    pub fn pending_question_count(&self) -> usize {
        self.agents
            .values()
            .flat_map(|a| a.snapshot.pending_permissions.iter().flatten())
            .filter(|req| req.kind == "question")
            .count()
    }

    /// Clears the in-memory YOLO auto-approval audit feed.
    pub fn clear_yolo_audit_log(&mut self) {
        self.yolo_audit_log.clear();
    }

    fn record_yolo_approval(
        &mut self,
        agent_id: &str,
        request: &AgentPermissionRequest,
        answer: &PermissionAnswer,
    ) {
        let (agent_title, provider) = self.agents.get(agent_id).map_or_else(
            || (agent_id.to_owned(), request.provider.clone()),
            |entry| {
                let provider = if entry.snapshot.provider.is_empty() {
                    request.provider.clone()
                } else {
                    entry.snapshot.provider.clone()
                };
                (entry.snapshot.display_title().to_owned(), provider)
            },
        );
        let title = crate::ui::question::title(request);
        let detail = request
            .detail
            .as_ref()
            .and_then(ToolCallDetail::primary_summary)
            .or(request.description.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != title)
            .map(|s| s.lines().next().unwrap_or_default().trim().to_owned())
            .or_else(|| {
                request
                    .plan()
                    .and_then(crate::markdown::first_text)
                    .filter(|s| *s != title)
            })
            .unwrap_or_default();
        let action_label = match answer {
            PermissionAnswer::Allow { action_id: Some(id), .. } => request
                .actions
                .as_deref()
                .and_then(|actions| actions.iter().find(|a| a.id == *id))
                .map(|a| a.label.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Allow once")
                .to_owned(),
            _ => "Allow once".to_owned(),
        };
        let timestamp_secs = if self.frame_now_secs > 0 {
            self.frame_now_secs
        } else {
            jiff::Timestamp::now().as_second()
        };
        self.yolo_audit_log.push_front(YoloAuditEntry {
            timestamp_secs,
            agent_id: agent_id.to_owned(),
            agent_title,
            provider,
            kind: request.kind.clone(),
            title,
            detail,
            action_label,
        });
        while self.yolo_audit_log.len() > YOLO_AUDIT_LIMIT {
            self.yolo_audit_log.pop_back();
        }
        self.yolo_total_approved = self.yolo_total_approved.saturating_add(1);
        self.sidebar_tree.mark_dirty();
    }

    fn auto_approve_all_pending_permissions(&mut self) -> usize {
        let ids: Vec<String> = self
            .agents
            .iter()
            .filter(|(_, a)| a.snapshot.has_pending_permissions())
            .map(|(id, _)| id.clone())
            .collect();
        ids.iter()
            .map(|id| self.auto_approve_agent_permissions(id))
            .sum()
    }

    fn auto_approve_agent_permissions(&mut self, agent_id: &str) -> usize {
        // An agent in a sandbox asks for what is outside of it. That is for a person to decide.
        if !self.yolo_mode
            || matches!(self.connection, ConnectionState::Disconnected(_))
            || self.bug_reports.is_kept_in(agent_id)
        {
            return 0;
        }
        let before_agent = self.agent_status(agent_id);
        let ws_id = self
            .agents
            .get(agent_id)
            .and_then(|e| e.snapshot.workspace_id.clone());
        let before_ws = ws_id.as_deref().map(|id| self.workspace_status(id));
        let mut to_send = Vec::new();
        let mut dismissed_any = false;
        if let Some(entry) = self.agents.get_mut(agent_id)
            && let Some(perms) = &mut entry.snapshot.pending_permissions
        {
            let mut kept = Vec::with_capacity(perms.len());
            for req in perms.drain(..) {
                let key = (agent_id.to_owned(), req.id.clone());
                if self.yolo_approved.contains(&key) || self.pending_permission_responses.contains_key(&key) {
                    dismissed_any = true;
                    continue;
                }
                if let Some(answer) = req.auto_approve_answer() {
                    self.yolo_approved.insert(key.clone());
                    self.pending_permission_responses.insert(
                        key,
                        PendingPermissionResponse {
                            request: req.clone(),
                        },
                    );
                    to_send.push((req, answer));
                    dismissed_any = true;
                } else {
                    kept.push(req);
                }
            }
            *perms = kept;
        }
        if dismissed_any {
            self.note_agent_status_mutation(agent_id, ws_id.as_deref(), before_agent, before_ws);
        }
        if dismissed_any {
            self.sidebar_tree.mark_dirty();
        }
        let count = to_send.len();
        for (req, answer) in to_send {
            self.record_yolo_approval(agent_id, &req, &answer);
            self.send_cmd(UiCommand::RespondPermission {
                agent_id: agent_id.to_owned(),
                request_id: req.id,
                answer,
            });
        }
        count
    }

    /// Whether the open conversation waits for an approval, which the keyboard can give.
    pub fn waits_for_approval(&self) -> bool {
        self.pending_permissions_for_selected().iter().any(|request| request.questions().is_none())
    }

    /// Answers the first approval of the open conversation, which its card does when it is shown.
    pub fn answer_approval(&mut self, allow: bool, now: f64) {
        if let Some(agent_id) = self.selected_agent_id.clone().filter(|_| self.waits_for_approval()) {
            self.approval_key = Some(ApprovalKey { agent_id, allow, pressed: now });
        }
    }

    pub fn pending_permissions_for_selected(&self) -> &[AgentPermissionRequest] {
        self.selected_agent_id
            .as_ref()
            .and_then(|id| self.agents.get(id))
            .and_then(|a| a.snapshot.pending_permissions.as_deref())
            .unwrap_or(&[])
    }
}

/// Formats a duration in seconds compactly, e.g. "42s", "1m 24s", "1h 5m".
/// The time a message takes to the daemon and back, in the largest unit that does not show zero.
pub fn format_latency(rtt: Duration) -> String {
    match rtt.as_nanos() {
        ns @ 0..1_000 => format!("{ns} ns"),
        ns @ 1_000..1_000_000 => format!("{} µs", ns / 1_000),
        ns => format!("{} ms", ns / 1_000_000),
    }
}

pub fn format_duration_secs(secs: i64) -> String {
    let secs = secs.max(0);
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    }
}

/// Formats a line count compactly, e.g. "107", "1.2k", "45.4k".
pub fn format_compact_count(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Background work items that wait rather than run (such as heartbeats).
fn waiting_background_work(snap: &AgentSnapshot) -> usize {
    snap.background_work
        .map_or(0, |work| work.count.saturating_sub(work.running_count.unwrap_or(work.count)))
}

/// How long before `now` something happened, such as "5m" or "3d".
pub fn relative_time(secs: i64, now: i64) -> String {
    let elapsed = now.saturating_sub(secs);
    let unit = match elapsed {
        ..3600 => 60,
        3600..86_400 => 3600,
        _ => 86_400,
    };
    crate::pane::changes_in(unit - elapsed.rem_euclid(unit));
    match elapsed {
        ..60 => "now".to_owned(),
        60..3600 => format!("{}m", elapsed / 60),
        3600..86_400 => format!("{}h", elapsed / 3600),
        _ => format!("{}d", elapsed / 86_400),
    }
}

/// The local time of an ISO timestamp, such as "14:32", or "Dec 24, 14:32" on another day.
fn clock_time_from_timestamp(timestamp: jiff::Timestamp) -> String {
    let zone = jiff::tz::TimeZone::system();
    let at = timestamp.to_zoned_datetime(zone.clone());
    let today = jiff::Timestamp::now().to_zoned_datetime(zone).date();
    let format = if at.date() == today {
        "%H:%M"
    } else {
        "%b %-d, %H:%M"
    };
    at.strftime(format).to_string()
}

/// Parses a `resources.snapshot.response` daemon payload into `ProcessSnapshot` + `FsSnapshot`.
fn parse_remote_resources_payload(
    v: &serde_json::Value,
) -> Option<(crate::processes::ProcessSnapshot, crate::fs_stats::FsSnapshot)> {
    use crate::fs_stats::{
        FsDetail, FsHealth, FsSnapshot, FsSpace, InotifyStats, KernelMem, KernelStorage, MountedFs,
        NetIfaceRate, NetStats, NvmeHealth, PsiIo, SwapZramStats, VfsStats,
    };
    use crate::gpu::GpuInfo;
    use crate::processes::{DiskSpace, DiskUse, NetUse, Owner, ProcessInfo, ProcessSnapshot};

    let cores = v.get("cores").and_then(serde_json::Value::as_u64)? as usize;
    if cores == 0 {
        return None;
    }
    let total_memory = v.get("totalMemory").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let space = match (
        v.get("diskTotal").and_then(serde_json::Value::as_u64),
        v.get("diskFree").and_then(serde_json::Value::as_u64),
    ) {
        (Some(total), Some(free)) if total > 0 => Some(DiskSpace { total, free }),
        _ => None,
    };
    let inotify_instances = v.get("inotifyInstances").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let inotify_watches = v.get("inotifyWatches").and_then(serde_json::Value::as_u64).unwrap_or(0);

    let mut processes = Vec::new();
    let mut has_net_io = false;
    if let Some(arr) = v.get("processes").and_then(serde_json::Value::as_array) {
        for item in arr {
            let pid = item.get("pid").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
            if pid == 0 {
                continue;
            }
            let parent = item.get("parent").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
            let started = item.get("started").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let name = item
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let args = item
                .get("args")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let owner_kind = item
                .get("ownerKind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("paseo");
            let owner = match owner_kind {
                "agent" => Owner::Agent {
                    id: item
                        .get("ownerId")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    cwd: item
                        .get("ownerCwd")
                        .and_then(serde_json::Value::as_str)
                        .map(ToOwned::to_owned),
                    workspace: item
                        .get("ownerWorkspace")
                        .and_then(serde_json::Value::as_str)
                        .map(ToOwned::to_owned),
                },
                "terminal" => Owner::Terminal {
                    workspace: item
                        .get("ownerWorkspace")
                        .and_then(serde_json::Value::as_str)
                        .map(ToOwned::to_owned),
                },
                "script" => Owner::Script {
                    workspace: item
                        .get("ownerWorkspace")
                        .and_then(serde_json::Value::as_str)
                        .map(ToOwned::to_owned),
                    name: item
                        .get("ownerName")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("script")
                        .to_owned(),
                },
                _ => Owner::Paseo,
            };
            let cpu = item.get("cpu").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
            let memory = item.get("memory").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let disk_read = item.get("diskRead").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let disk_write = item.get("diskWrite").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let net_rx = item.get("netRx").and_then(serde_json::Value::as_u64);
            let net_tx = item.get("netTx").and_then(serde_json::Value::as_u64);
            has_net_io |= net_rx.is_some() || net_tx.is_some();
            let gpu = item.get("gpu").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32;
            let vram = item.get("vram").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let threads = item
                .get("threads")
                .and_then(serde_json::Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            let open_fds = item
                .get("openFds")
                .and_then(serde_json::Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            let started_at = item
                .get("startUnixSecs")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let listening_ports = item
                .get("listeningPorts")
                .and_then(serde_json::Value::as_array)
                .map(|ports| {
                    ports
                        .iter()
                        .filter_map(serde_json::Value::as_u64)
                        .filter_map(|p| u16::try_from(p).ok())
                        .collect()
                })
                .unwrap_or_default();
            processes.push(ProcessInfo {
                live_cwd: None,
                pid,
                parent,
                started,
                started_at,
                name,
                args,
                owner,
                cpu,
                memory,
                disk: DiskUse { read: disk_read, written: disk_write },
                net: NetUse {
                    rx: net_rx.unwrap_or(0),
                    tx: net_tx.unwrap_or(0),
                },
                gpu,
                vram,
                listening_ports,
                active_connections: Vec::new(),
                open_scratch_paths: Vec::new(),
                threads,
                open_fds,
            });
        }
    }

    let gpus: Vec<GpuInfo> = v
        .get("gpus")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .enumerate()
                .map(|(i, g)| GpuInfo {
                    id: g
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .map_or_else(|| format!("gpu{i}"), ToOwned::to_owned),
                    name: g
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("GPU")
                        .to_owned(),
                    pci_slot: g
                        .get("pciSlot")
                        .and_then(serde_json::Value::as_str)
                        .map(ToOwned::to_owned),
                    driver: g
                        .get("driver")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    boot_vga: i == 0,
                    utilization: g
                        .get("utilization")
                        .and_then(serde_json::Value::as_f64)
                        .map(|x| x as f32),
                    vram_used: g.get("vramUsed").and_then(serde_json::Value::as_u64),
                    vram_total: g.get("vramTotal").and_then(serde_json::Value::as_u64),
                })
                .collect()
        })
        .unwrap_or_default();
    let has_net_io =
        has_net_io || v.get("hasNetIo").and_then(serde_json::Value::as_bool).unwrap_or(false);

    let parse_psi = |key: &str| -> Option<PsiIo> {
        let obj = v.get(key)?.as_object()?;
        Some(PsiIo {
            some_avg10: obj.get("someAvg10").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32,
            some_avg60: obj.get("someAvg60").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32,
            some_avg300: obj.get("someAvg300").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32,
            full_avg10: obj.get("fullAvg10").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32,
            full_avg60: obj.get("fullAvg60").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32,
            full_avg300: obj.get("fullAvg300").and_then(serde_json::Value::as_f64).unwrap_or(0.0) as f32,
        })
    };

    let swap_total = v.get("swapTotal").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let swap_used = v.get("swapUsed").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let zram_orig = v.get("zramOrigBytes").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let zram_compr = v.get("zramComprBytes").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let oom_delta = v.get("oomKillsDelta").and_then(serde_json::Value::as_u64).unwrap_or(0);

    let nvme: Vec<NvmeHealth> = v
        .get("nvme")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|n| NvmeHealth {
                    ctrl: n.get("device").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                    model: n.get("model").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                    temp_c: n.get("tempC").and_then(serde_json::Value::as_f64).map(|x| x.round() as i32),
                    temp_warn_c: n.get("warnC").and_then(serde_json::Value::as_f64).map(|x| x.round() as i32),
                    temp_crit_c: n.get("critC").and_then(serde_json::Value::as_f64).map(|x| x.round() as i32),
                    temp_alarm: false,
                    link_speed: n.get("linkSpeed").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                    link_width: n.get("linkWidth").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                })
                .collect()
        })
        .unwrap_or_default();

    let net_ifaces: Vec<NetIfaceRate> = v
        .get("netIfaces")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|i| NetIfaceRate {
                    name: i.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                    rx_bps: i.get("rxBps").and_then(serde_json::Value::as_u64).unwrap_or(0),
                    tx_bps: i.get("txBps").and_then(serde_json::Value::as_u64).unwrap_or(0),
                    rx_errs: 0,
                    tx_errs: 0,
                })
                .collect()
        })
        .unwrap_or_default();

    let mut filesystems = Vec::new();
    if let Some(arr) = v.get("mounts").and_then(serde_json::Value::as_array) {
        for m in arr {
            let mount_point = m
                .get("mountPoint")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            if mount_point.is_empty() {
                continue;
            }
            let fstype = m.get("fstype").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
            let source = m.get("source").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
            let read_only = m.get("readOnly").and_then(serde_json::Value::as_bool).unwrap_or(false);
            let total_bytes = m.get("totalBytes").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let avail_bytes = m.get("availBytes").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let used_bytes = m.get("usedBytes").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let total_inodes = m.get("filesTotal").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let free_inodes = m.get("filesFree").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let sp = FsSpace {
                total_bytes,
                used_bytes,
                avail_bytes,
                total_inodes,
                used_inodes: total_inodes.saturating_sub(free_inodes),
            };
            let pct = sp.used_pct();
            let health = if pct >= 95.0 {
                FsHealth::crit("FULL", format!("{mount_point} is {pct:.0}% full"))
            } else if pct >= 85.0 {
                FsHealth::warn("TIGHT", format!("{mount_point} is {pct:.0}% full"))
            } else {
                FsHealth::ok("HEALTHY", format!("{pct:.0}% used"))
            };
            filesystems.push(MountedFs {
                id: format!("remote:{mount_point}"),
                mount_point,
                extra_mounts: Vec::new(),
                fstype,
                source,
                options: Vec::new(),
                read_only,
                space: (total_bytes > 0).then_some(sp),
                device_rate: None,
                health,
                detail: FsDetail::Generic,
            });
        }
    }

    let sampled_secs = v
        .get("sampledAtMs")
        .and_then(serde_json::Value::as_i64)
        .map(|ms| ms / 1000)
        .unwrap_or_else(|| jiff::Timestamp::now().as_second());

    let mut overall_health = FsHealth::ok("HEALTHY", "Remote host storage nominal");
    if oom_delta > 0 {
        overall_health = FsHealth::crit("OOM KILL", format!("+{oom_delta} OOM kill(s)"));
    } else if let Some(hot) = nvme.iter().find(|n| n.is_crit()) {
        overall_health = FsHealth::crit(
            "NVME HOT",
            format!("{} at {}°C", hot.ctrl, hot.temp_c.unwrap_or(0)),
        );
    } else if let Some(bad) = filesystems.iter().find(|f| f.health.level == crate::fs_stats::HealthLevel::Crit) {
        overall_health = bad.health.clone();
    } else if let Some(warm) = nvme.iter().find(|n| n.is_warn()) {
        overall_health = FsHealth::warn(
            "NVME WARM",
            format!("{} at {}°C", warm.ctrl, warm.temp_c.unwrap_or(0)),
        );
    } else if let Some(warn) = filesystems.iter().find(|f| f.health.level == crate::fs_stats::HealthLevel::Warn) {
        overall_health = warn.health.clone();
    }

    let kernel = KernelStorage {
        psi_io: parse_psi("psiIo"),
        psi_cpu: parse_psi("psiCpu"),
        psi_mem: parse_psi("psiMem"),
        mem: KernelMem {
            dirty_bytes: v.get("dirtyBytes").and_then(serde_json::Value::as_u64).unwrap_or(0),
            writeback_bytes: v.get("writebackBytes").and_then(serde_json::Value::as_u64).unwrap_or(0),
            slab_reclaimable_bytes: 0,
            slab_unreclaimable_bytes: 0,
            swap_total_bytes: swap_total,
            swap_used_bytes: swap_used,
        },
        swap: SwapZramStats {
            swap_total_bytes: swap_total,
            swap_used_bytes: swap_used,
            swap_in_bps: 0,
            swap_out_bps: 0,
            oom_kills: 0,
            oom_kills_delta: oom_delta,
            zram_orig_bytes: zram_orig,
            zram_compr_bytes: zram_compr,
            zram_mem_used_bytes: zram_compr,
        },
        vfs: VfsStats {
            dentries: 0,
            dentries_unused: 0,
            inodes: 0,
            inodes_unused: 0,
            open_files: 0,
            max_files: 0,
            inotify: InotifyStats {
                max_user_watches: v.get("inotifyMaxWatches").and_then(serde_json::Value::as_u64).unwrap_or(0),
                max_user_instances: v.get("inotifyMaxInstances").and_then(serde_json::Value::as_u64).unwrap_or(0),
                tracked_instances: inotify_instances,
                tracked_watches: inotify_watches,
            },
        },
        net: NetStats {
            rx_bps: v.get("netTotalRxBps").and_then(serde_json::Value::as_u64).unwrap_or(0),
            tx_bps: v.get("netTotalTxBps").and_then(serde_json::Value::as_u64).unwrap_or(0),
            ifaces: net_ifaces,
        },
        nvme,
        devices: Vec::new(),
    };

    let workspace_cgroups: Vec<crate::processes::WorkspaceCgroupStat> = v
        .get("workspaceCgroups")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|cg| {
                    let name = cg.get("name")?.as_str()?.to_owned();
                    Some(crate::processes::WorkspaceCgroupStat {
                        name,
                        workspace_id: cg
                            .get("workspaceId")
                            .and_then(serde_json::Value::as_str)
                            .map(ToOwned::to_owned),
                        memory_bytes: cg
                            .get("memoryBytes")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        memory_max_bytes: cg
                            .get("memoryMaxBytes")
                            .and_then(serde_json::Value::as_u64),
                        swap_bytes: cg
                            .get("swapBytes")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        pids_current: cg
                            .get("pidsCurrent")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        pids_max: cg.get("pidsMax").and_then(serde_json::Value::as_u64),
                        cpu_usage_usec: cg
                            .get("cpuUsageUsec")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        oom_kills: cg
                            .get("oomKills")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Some((
        ProcessSnapshot {
            processes,
            cores,
            total_memory,
            space,
            gpus,
            has_net_io,
            inotify_instances,
            inotify_watches,
            cpu_limits: Vec::new(),
            workspace_cgroups,
        },
        FsSnapshot {
            filesystems,
            kernel,
            overall_health,
            worktrees: None,
            sampled_secs,
        },
    ))
}

pub fn clock_time(iso: &str) -> String {
    let Ok(timestamp) = iso.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    clock_time_from_timestamp(timestamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(value: serde_json::Value) -> TimelineItem {
        serde_json::from_value(value).expect("timeline item")
    }

    #[test]
    fn quota_errors_set_status_across_providers() {
        for (provider, error) in [
            ("claude", json!({"type": "assistant_message", "text": "You've hit your 5-hour limit · resets 1am (Asia/Singapore)"})),
            ("codex", json!({"type": "assistant_message", "text": "[System Error] You've hit your 5-hour limit · resets 1am (Asia/Singapore)\n\ncode: rate_limit"})),
            ("opencode", json!({"type": "error", "message": "HTTP 429: RESOURCE_EXHAUSTED"})),
            ("grok", json!({"type": "assistant_message", "text": "[System Error] ACP prompt failed: status code: 429"})),
            ("antigravity", json!({"type": "assistant_message", "text": "[System Error] You have exhausted your capacity on this model."})),
            ("microagent", json!({"type": "assistant_message", "text": "[System Error] rate_limit: slow down"})),
            ("custom-provider", json!({"type": "notification", "level": "error", "message": "Request failed (HTTP/2 429)"})),
        ] {
            let mut agent: AgentSnapshot = serde_json::from_value(json!({
                "provider": provider, "status": "idle", "requiresAttention": true,
            })).unwrap();
            let timestamp = "2026-12-28T00:01:00Z";
            let discussion = item(json!({
                "type": "assistant_message", "text": "We should handle rate_limit errors here.",
            }));
            assert!(!note_quota_stop(&mut agent, &discussion, timestamp));
            assert!(note_quota_stop(&mut agent, &item(error), timestamp));
            assert_eq!(agent.agent_status(), AgentStatus::RateLimited);
        }
    }

    #[test]
    fn animations_have_one_time_per_frame_that_runs_with_the_frames() {
        let text = fastframe_text::TextRendering::default();
        let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, None, AppConfig::default());
        state.tick_animations(100.0);
        let first = state.anim_time();
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(state.anim_time(), first);
        state.tick_animations(100.008);
        assert!((state.anim_time() - first - 0.008).abs() < 1e-9);
        // The time of the frames jumped, but not that of the animations.
        state.tick_animations(900.0);
        assert!(state.anim_time() - first < 100.0);
    }

    #[test]
    fn closed_rate_limited_agents_keep_workspace_rate_limited_instead_of_unread_or_failed() {
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        for (ws_id, status) in [("ws-serpio", "done"), ("ws-failed", "failed"), ("ws-mixed", "failed")] {
            let ws: WorkspaceDescriptor = serde_json::from_value(json!({
                "workspaceId": ws_id,
                "name": ws_id,
                "status": status,
            }))
            .unwrap();
            state.workspaces.insert(ws_id.into(), ws);
        }
        for raw in [
            json!({
                "id": "serpio-parent",
                "workspaceId": "ws-serpio",
                "status": "closed",
                "requiresAttention": false,
                "lastError": "You've hit your 5-hour limit · resets 1am (Asia/Singapore)",
            }),
            json!({
                "id": "serpio-child",
                "workspaceId": "ws-serpio",
                "status": "closed",
                "requiresAttention": true,
                "attentionReason": "error",
                "labels": { "paseo.parent-agent-id": "serpio-parent" },
                "lastError": "You’ve hit your usage limit. Visit https://chatgpt.com/settings/usage",
            }),
            json!({
                "id": "quota-only",
                "workspaceId": "ws-failed",
                "status": "closed",
                "requiresAttention": true,
                "attentionReason": "error",
                "lastError": "You've hit your 5-hour limit · resets 1am (Asia/Singapore)",
            }),
            json!({
                "id": "mixed-quota",
                "workspaceId": "ws-mixed",
                "status": "closed",
                "requiresAttention": true,
                "attentionReason": "error",
                "lastError": "You've hit your 5-hour limit · resets 1am (Asia/Singapore)",
            }),
            json!({
                "id": "mixed-real-err",
                "workspaceId": "ws-mixed",
                "status": "closed",
                "requiresAttention": true,
                "attentionReason": "error",
                "lastError": "Internal error",
            }),
        ] {
            let snap: AgentSnapshot = serde_json::from_value(raw).unwrap();
            let id = snap.id.clone();
            state.agents.insert(id, AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.rebuild_sorted_workspaces();

        assert_eq!(state.agent_status("serpio-parent"), AgentStatus::RateLimited);
        assert_eq!(state.agent_status("serpio-child"), AgentStatus::RateLimited);
        assert_eq!(state.workspace_status("ws-serpio"), AgentStatus::RateLimited);
        assert_eq!(state.workspace_status("ws-failed"), AgentStatus::RateLimited);
        assert_eq!(state.workspace_status("ws-mixed"), AgentStatus::Failed);
    }

    #[test]
    fn failed_provider_subagents_probe_tail_and_mark_quota_stops_as_rate_limited() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(crate::client::DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let parent: AgentSnapshot = serde_json::from_value(json!({
            "id": "parent",
            "provider": "claude",
            "status": "closed",
            "cwd": "/repo",
        }))
        .unwrap();
        state.agents.insert("parent".into(), AgentEntry::from_snapshot(parent, None));
        state.rebuild_sorted_agents();

        let mk_sub = |id: &str, status: &str| ProviderSubagentDescriptor {
            id: id.into(),
            parent_agent_id: "parent".into(),
            provider: "claude".into(),
            status: status.into(),
            updated_at: "2026-12-28T10:37:39Z".into(),
            ..ProviderSubagentDescriptor::default()
        };

        // Listing for an unopened agent (e.g. cleanup scan) must not send timeline probes yet.
        events
            .send(DaemonEvent::ProviderSubagentsListed {
                parent_agent_id: "parent".into(),
                subagents: vec![
                    mk_sub("sub-done", "completed"),
                    mk_sub("sub-quota", "failed"),
                    mk_sub("sub-crash", "failed"),
                ],
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&egui::Context::default());
        assert!(sent.try_recv().is_err(), "unopened agent should not probe failed subagents");

        // Selecting the agent probes only failed provider subagents.
        state.select_agent("parent".into());
        let mut probed: Vec<(String, u32)> = std::iter::from_fn(|| sent.try_recv().ok())
            .filter_map(|cmd| match cmd {
                UiCommand::FetchProviderSubagentTimeline { subagent_id, limit, .. } => {
                    Some((subagent_id, limit))
                }
                _ => None,
            })
            .collect();
        probed.sort();
        assert_eq!(
            probed,
            vec![("sub-crash".to_owned(), 8), ("sub-quota".to_owned(), 8)]
        );

        let page = |text: &str| TimelinePage {
            entries: vec![TimelineEntryPayload {
                provider: "claude".into(),
                item: item(json!({ "type": "assistant_message", "text": text })),
                turn_id: None,
                timestamp: "2026-12-28T10:37:39Z".into(),
                seq_start: 1,
                seq_end: 1,
                turn_metrics: Vec::new(),
            }],
            is_older: false,
            start: None,
            end: None,
            has_older: false,
        };
        // Daemon sends descriptor upsert alongside timeline response.
        events
            .send(DaemonEvent::ProviderSubagentUpsert(mk_sub("sub-quota", "failed")))
            .unwrap();
        events
            .send(DaemonEvent::ProviderSubagentTimelineLoaded {
                parent_agent_id: "parent".into(),
                subagent_id: "sub-quota".into(),
                page: page("You've hit your weekly limit · resets Jan 3, 2027, 7am (Asia/Singapore)"),
            })
            .unwrap();
        events
            .send(DaemonEvent::ProviderSubagentTimelineLoaded {
                parent_agent_id: "parent".into(),
                subagent_id: "sub-crash".into(),
                page: page("Process exited with code 1"),
            })
            .unwrap();
        state.drain_daemon_events(&egui::Context::default());

        let status_of = |state: &AppState, id: &str| {
            state
                .provider_subagents_of("parent")
                .iter()
                .find(|d| d.id == id)
                .unwrap()
                .agent_status()
        };
        assert_eq!(status_of(&state, "sub-done"), AgentStatus::Idle);
        assert_eq!(status_of(&state, "sub-quota"), AgentStatus::RateLimited);
        assert_eq!(status_of(&state, "sub-crash"), AgentStatus::Failed);

        // Subsequent descriptor upsert preserves rate_limited without re-probing.
        events
            .send(DaemonEvent::ProviderSubagentUpsert(mk_sub("sub-quota", "failed")))
            .unwrap();
        state.drain_daemon_events(&egui::Context::default());
        assert_eq!(status_of(&state, "sub-quota"), AgentStatus::RateLimited);
        assert!(sent.try_recv().is_err(), "already-checked updated_at should not re-probe");

        // Opening the probed subagent still fetches its full timeline (limit 100).
        state.open_provider_subagent("parent".into(), "sub-quota".into());
        let fetched = std::iter::from_fn(|| sent.try_recv().ok()).find_map(|cmd| match cmd {
            UiCommand::FetchProviderSubagentTimeline { subagent_id, limit, .. } => {
                Some((subagent_id, limit))
            }
            _ => None,
        });
        assert_eq!(fetched, Some(("sub-quota".to_owned(), 100)));
    }

    #[test]
    fn parses_remote_resources_snapshot_and_handles_unsupported() {
        let payload: serde_json::Value = serde_json::from_str(
            r#"{
                "requestId": "res-1",
                "hostname": "remote-box",
                "platform": "linux",
                "sampledAtMs": 1700000000000,
                "cores": 16,
                "totalMemory": 32000000000,
                "availableMemory": 16000000000,
                "swapTotal": 8000000000,
                "swapUsed": 1000000000,
                "zramOrigBytes": 2000000000,
                "zramComprBytes": 500000000,
                "zramCount": 1,
                "oomKillsDelta": 0,
                "dirtyBytes": 4096000,
                "writebackBytes": 0,
                "pageCacheBytes": 4000000000,
                "diskTotal": 500000000000,
                "diskFree": 200000000000,
                "inotifyInstances": 4,
                "inotifyWatches": 1200,
                "inotifyMaxWatches": 524288,
                "inotifyMaxInstances": 1024,
                "psiCpu": { "someAvg10": 1.2, "someAvg60": 0.5, "someAvg300": 0.1, "fullAvg10": 0.0, "fullAvg60": 0.0, "fullAvg300": 0.0 },
                "psiMem": { "someAvg10": 0.4, "someAvg60": 0.2, "someAvg300": 0.0, "fullAvg10": 0.0, "fullAvg60": 0.0, "fullAvg300": 0.0 },
                "psiIo": { "someAvg10": 2.5, "someAvg60": 1.0, "someAvg300": 0.5, "fullAvg10": 0.3, "fullAvg60": 0.1, "fullAvg300": 0.0 },
                "netTotalRxBps": 125000,
                "netTotalTxBps": 45000,
                "netIfaces": [{ "name": "eth0", "rxBps": 125000, "txBps": 45000 }],
                "nvme": [{ "device": "nvme0", "model": "WD Black", "tempC": 42, "warnC": 75, "critC": 82, "linkSpeed": "16.0 GT/s PCIe", "linkWidth": "4" }],
                "mounts": [{ "mountPoint": "/", "fstype": "btrfs", "source": "/dev/nvme0n1p2", "readOnly": false, "totalBytes": 500000000000, "availBytes": 200000000000, "usedBytes": 300000000000 }],
                "processes": [{
                    "pid": 4242,
                    "parent": 1,
                    "started": 99,
                    "name": "vite",
                    "args": "--port 5173",
                    "ownerKind": "agent",
                    "ownerId": "agent-1",
                    "ownerCwd": "/srv/app",
                    "cpu": 12.5,
                    "memory": 256000000,
                    "diskRead": 4096,
                    "diskWrite": 1024,
                    "listeningPorts": [5173]
                }]
            }"#,
        )
        .expect("valid json");
        let (proc_snap, fs_snap) = parse_remote_resources_payload(&payload).expect("valid payload");
        assert_eq!(proc_snap.cores, 16);
        assert_eq!(proc_snap.inotify_watches, 1200);
        assert_eq!(proc_snap.processes.len(), 1);
        assert_eq!(proc_snap.processes[0].listening_ports, vec![5173]);
        assert_eq!(fs_snap.filesystems.len(), 1);
        assert_eq!(fs_snap.kernel.net.rx_bps, 125_000);
        assert_eq!(fs_snap.kernel.nvme[0].temp_c, Some(42));
        assert_eq!(fs_snap.kernel.vfs.inotify.max_user_watches, 524288);
        assert!(!proc_snap.has_net_io);
        assert!(proc_snap.gpus.is_empty());
    }

    #[test]
    fn parses_remote_resources_gpu_net_io_and_process_metadata() {
        let payload: serde_json::Value = serde_json::from_str(
            r#"{
                "cores": 8,
                "totalMemory": 16000000000,
                "hasNetIo": true,
                "gpus": [{
                    "id": "gpu0",
                    "name": "NVIDIA RTX 4090",
                    "driver": "nvidia",
                    "pciSlot": "0000:01:00.0",
                    "utilization": 62.5,
                    "vramUsed": 4294967296,
                    "vramTotal": 25769803776
                }],
                "processes": [{
                    "pid": 9001,
                    "parent": 100,
                    "started": 777,
                    "startUnixSecs": 1700000123,
                    "name": "python",
                    "args": "train.py",
                    "ownerKind": "agent",
                    "ownerId": "agent-gpu",
                    "cpu": 140.0,
                    "memory": 1073741824,
                    "diskRead": 2048,
                    "diskWrite": 8192,
                    "netRx": 524288,
                    "netTx": 131072,
                    "gpu": 61.5,
                    "vram": 4000000000,
                    "threads": 24,
                    "openFds": 180,
                    "listeningPorts": [8000]
                }]
            }"#,
        )
        .expect("valid json");
        let (proc_snap, _fs_snap) = parse_remote_resources_payload(&payload).expect("valid payload");
        assert!(proc_snap.has_net_io);
        assert_eq!(proc_snap.gpus.len(), 1);
        assert_eq!(proc_snap.gpus[0].id, "gpu0");
        assert_eq!(proc_snap.gpus[0].name, "NVIDIA RTX 4090");
        assert_eq!(proc_snap.gpus[0].driver, "nvidia");
        assert_eq!(proc_snap.gpus[0].pci_slot.as_deref(), Some("0000:01:00.0"));
        assert_eq!(proc_snap.gpus[0].utilization, Some(62.5));
        assert_eq!(proc_snap.gpus[0].vram_used, Some(4_294_967_296));
        assert_eq!(proc_snap.gpus[0].vram_total, Some(25_769_803_776));
        assert_eq!(proc_snap.processes.len(), 1);
        let p = &proc_snap.processes[0];
        assert_eq!(p.net.rx, 524_288);
        assert_eq!(p.net.tx, 131_072);
        assert_eq!(p.gpu, 61.5);
        assert_eq!(p.vram, 4_000_000_000);
        assert_eq!(p.threads, 24);
        assert_eq!(p.open_fds, 180);
        assert_eq!(p.started_at, 1_700_000_123);
        assert_eq!(p.listening_ports, vec![8000]);
    }

    #[test]
    fn the_plugins_see_the_app_again_only_after_a_change() {
        let config = AppConfig {
            experimental_aot_plugins: true,
            ..AppConfig::default()
        };
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            config,
        );
        let ctx = egui::Context::default();
        state.feed_aot_plugins(&ctx, false);
        let first = state.aot_feed.input.clone();
        let quarter = state.aot_feed.built.and_then(|at| at.checked_sub(Duration::from_secs(1)));
        state.aot_feed.built = quarter;
        state.feed_aot_plugins(&ctx, false);
        assert!(Arc::ptr_eq(&first, &state.aot_feed.input));
        state.feed_aot_plugins(&ctx, true);
        assert!(!Arc::ptr_eq(&first, &state.aot_feed.input));
        // A second event shortly after waits, and the choice of an agent does not.
        let second = state.aot_feed.input.clone();
        state.feed_aot_plugins(&ctx, true);
        assert!(Arc::ptr_eq(&second, &state.aot_feed.input));
        state.selected_agent_id = Some("a".into());
        state.feed_aot_plugins(&ctx, false);
        assert!(!Arc::ptr_eq(&second, &state.aot_feed.input));

        state.composer_text = "chat".into();
        state.open_new_agent_in_workspace(Some("w".into()));
        state.new_workspace.prompt = "/shot".into();
        state.feed_aot_plugins(&ctx, false);
        let input: serde_json::Value = serde_json::from_str(&state.aot_feed.input).unwrap();
        assert!(input["agentId"].is_null());
        assert_eq!(input["workspaceId"], "w");
        assert_eq!(input["composerText"], "/shot");
        let effect = crate::plugin_aot::PluginEffect::SetComposerText { text: "expanded".into() };
        state.apply_aot_effects("p", vec![effect], &ctx);
        assert_eq!(state.new_workspace.prompt, "expanded");
        assert_eq!(state.composer_text, "chat");
    }

    fn daybreak_chat() -> (AppState, tokio::sync::mpsc::UnboundedReceiver<UiCommand>) {
        let (cmd_tx, sent) = tokio::sync::mpsc::unbounded_channel();
        let (_, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(), None, ThemeKind::PaseoDark, fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }), AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(ServerInfo::default());
        state.plugins.push(PluginListItem {
            id: "paseo-daybreak".into(), enabled: true, status: "running".into(), ..Default::default()
        });
        let snapshot = AgentSnapshot { id: "a".into(), provider: "codex".into(), ..Default::default() };
        state.agents.insert("a".into(), AgentEntry::from_snapshot(snapshot, None));
        state.selected_agent_id = Some("a".into());
        (state, sent)
    }

    #[test]
    fn daybreak_commands_require_session_eligibility_only_to_turn_on() {
        use crate::plugins::{DAYBREAK_ELIGIBLE_KEY, DAYBREAK_KEY};
        let (mut state, mut sent) = daybreak_chat();
        for command in ["/daybreak", "/daybreak on", "/daybreak\tON"] {
            state.composer_text = command.into();
            state.send_composer_message();
            assert_eq!(state.composer_text, command);
            assert!(state.toast.as_ref().unwrap().0.contains("hardware-key"));
            assert!(sent.try_recv().is_err());
        }
        state.agents.get_mut("a").unwrap().snapshot.metadata.insert(DAYBREAK_KEY.into(), json!(true));
        for command in ["/daybreak", "/daybreak off"] {
            state.composer_text = command.into();
            state.send_composer_message();
            assert!(matches!(sent.try_recv(), Ok(UiCommand::Ask(Ask::Daybreak { value: false, .. }))));
        }

        let metadata = &mut state.agents.get_mut("a").unwrap().snapshot.metadata;
        metadata.insert(DAYBREAK_ELIGIBLE_KEY.into(), json!(true));
        metadata.insert(DAYBREAK_KEY.into(), json!(false));
        state.composer_text = "/daybreak on".into();
        state.send_composer_message();
        let UiCommand::Ask(ask @ Ask::Daybreak { value: true, .. }) = sent.try_recv().unwrap() else {
            panic!("missing Daybreak request");
        };
        let payload: serde_json::Value = serde_json::from_str(&ask.message("r")).unwrap();
        assert_eq!(payload["message"], json!({
            "type": "plugin.rpc.invoke.request", "requestId": "r", "pluginId": "paseo-daybreak",
            "method": "daybreak.toggle", "input": { "agentId": "a", "value": true },
        }));
        assert!(state.composer_text.is_empty());
        state.composer_text = "new text".into();
        state.take_answer(ask, Err("Session changed".into()));
        assert_eq!(state.composer_text, "/daybreak on\n\nnew text");
        assert_eq!(state.toast.unwrap().0, "Session changed");
    }

    #[test]
    fn daybreak_rechecks_the_target_chat_for_native_and_compiled_controls() {
        use crate::plugins::{DAYBREAK_ELIGIBLE_KEY, DAYBREAK_UNSUPPORTED_KEY};
        let (mut state, mut sent) = daybreak_chat();
        let ctx = egui::Context::default();
        let agent = &mut state.agents.get_mut("a").unwrap().snapshot;
        agent.metadata.insert(DAYBREAK_ELIGIBLE_KEY.into(), json!(true));
        agent.model = Some("codex/other".into());
        agent.metadata.insert(DAYBREAK_UNSUPPORTED_KEY.into(), json!(["other"]));
        state.set_daybreak("a", Some(true), false);
        assert!(state.toast.as_ref().unwrap().0.contains("model"));
        assert!(sent.try_recv().is_err());

        state.agents.get_mut("a").unwrap().snapshot.metadata.clear();
        state.set_daybreak("a", Some(true), false);
        let toggle = |value, call| crate::plugin_aot::PluginEffect::Rpc {
            method: "daybreak.toggle".into(), input: json!({ "agentId": "a", "value": value }), call,
        };
        state.apply_aot_effects("paseo-daybreak", vec![toggle(true, None), toggle(true, Some(4))], &ctx);
        assert!(sent.try_recv().is_err());
        let reply = &state.aot_answers["paseo-daybreak"][0];
        assert_eq!(reply["call"], 4);
        assert!(reply["error"].as_str().unwrap().contains("hardware-key"));
        state.apply_aot_effects("paseo-daybreak", vec![toggle(false, Some(5))], &ctx);
        assert!(matches!(sent.try_recv(), Ok(UiCommand::PluginCall { call: 5, .. })));
    }

    #[test]
    fn a_request_of_a_plugin_is_always_answered() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();
        let ask = |state: &mut AppState, call: u64| {
            let effect = crate::plugin_aot::PluginEffect::Rpc {
                method: "x.get".into(),
                input: json!({}),
                call: Some(call),
            };
            state.apply_aot_effects("p", vec![effect], &ctx);
        };
        let answers = |state: &mut AppState| std::mem::take(&mut state.aot_answers).remove("p");
        // Without a daemon at once.
        ask(&mut state, 1);
        assert!(sent.try_recv().is_err());
        assert_eq!(answers(&mut state), Some(vec![json!({ "call": 1, "error": "Paseo is not connected" })]));
        let info = serde_json::from_value(json!({ "status": "server_info", "serverId": "s", "hostname": "h" }));
        state.connection = ConnectionState::Connected(info.expect("info"));
        ask(&mut state, 2);
        ask(&mut state, 3);
        assert!(matches!(sent.try_recv(), Ok(UiCommand::PluginCall { call: 2, .. })));
        assert_eq!(answers(&mut state), None);
        let answered = |call: u64, output: Result<serde_json::Value, String>| DaemonEvent::PluginCallAnswered {
            plugin_id: "p".into(),
            method: "x.get".into(),
            call,
            output,
        };
        events.send(answered(2, Ok(json!({ "n": 1 })))).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(answers(&mut state), Some(vec![json!({ "call": 2, "output": { "n": 1 } })]));
        // What is out when the connection drops fails.
        events.send(DaemonEvent::Disconnected { reason: "gone".into() }).unwrap();
        events.send(answered(3, Ok(json!(null)))).unwrap();
        state.drain_daemon_events(&ctx);
        let failed = answers(&mut state).expect("an answer");
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0]["call"], 3);
        assert!(failed[0]["error"].is_string());
    }

    #[test]
    fn a_plugin_hears_what_it_listens_to_on_each_connection() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let config = AppConfig { experimental_aot_plugins: true, ..AppConfig::default() };
        let client = Some(DaemonClientHandle { cmd_tx, event_rx });
        let url = "ws://127.0.0.1:6767/ws".to_owned();
        let mut state = AppState::new(url, None, ThemeKind::PaseoDark, fastframe_text::detect(), client, config);
        let ctx = egui::Context::default();
        let mut subs = |state: &mut AppState| {
            state.sync_aot_subscriptions();
            let mut asked = Vec::new();
            while let Ok(command) = sent.try_recv() {
                match command {
                    UiCommand::PluginRpcSubscribe { plugin_id, method, sub, .. } => {
                        asked.push(format!("{plugin_id} {method} {sub}"));
                    }
                    UiCommand::PluginRpcRelease { plugin_id, sub } => asked.push(format!("end {plugin_id} {sub}")),
                    _ => {}
                }
            }
            asked
        };
        let connected = || {
            let info = json!({ "status": "server_info", "serverId": "s", "hostname": "h",
                "features": { "pluginSubscriptions": true } });
            DaemonEvent::Connected(serde_json::from_value(info).expect("info"))
        };
        let news = |sub: u64, news: PluginNews| DaemonEvent::PluginSubscription { plugin_id: "p".into(), sub, news };
        let listening = |ids: &[u64]| {
            json!({ "subscriptions": ids.iter().map(|id| json!({ "id": id, "name": "x.watch", "input": {} })).collect::<Vec<_>>() })
        };
        state.aot_plugins.show_output("p", listening(&[1, 2]));
        assert!(subs(&mut state).is_empty(), "nothing is connected");
        events.send(connected()).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(subs(&mut state), ["p x.watch 1", "p x.watch 2"]);
        assert!(subs(&mut state).is_empty());

        events.send(news(1, PluginNews::Event(json!(7)))).unwrap();
        events.send(news(9, PluginNews::Event(json!(8)))).unwrap();
        state.drain_daemon_events(&ctx);
        let heard = std::mem::take(&mut state.aot_answers).remove("p");
        assert_eq!(heard, Some(vec![json!({ "sub": 1, "kind": "event", "event": 7 })]));

        // One that broke off starts again with the plugin.
        events.send(news(1, PluginNews::Lost)).unwrap();
        state.drain_daemon_events(&ctx);
        assert!(subs(&mut state).is_empty());
        events.send(DaemonEvent::PluginsListed(Vec::new())).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(subs(&mut state), ["p x.watch 1"]);

        state.aot_plugins.show_output("p", listening(&[2]));
        assert_eq!(subs(&mut state), ["end p 1"]);

        // Plugins number their subscriptions themselves.
        state.aot_plugins.show_output("q", listening(&[2]));
        assert_eq!(subs(&mut state), ["q x.watch 2"]);
        state.aot_plugins.show_output("q", listening(&[]));
        assert_eq!(subs(&mut state), ["end q 2"]);
        events.send(DaemonEvent::Disconnected { reason: "gone".into() }).unwrap();
        events.send(connected()).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(subs(&mut state), ["p x.watch 2"]);
    }

    #[test]
    fn a_plugin_sends_a_message_to_an_agent() {
        use crate::plugin_aot::PluginEffect;
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (_events, event_rx) = crossbeam_channel::unbounded();
        let client = Some(DaemonClientHandle { cmd_tx, event_rx });
        let url = "ws://127.0.0.1:6767/ws".to_owned();
        let text = fastframe_text::detect();
        let mut state = AppState::new(url, None, ThemeKind::PaseoDark, text, client, AppConfig::default());
        let info = serde_json::from_value(json!({ "status": "server_info", "serverId": "s", "hostname": "h" }));
        state.connection = ConnectionState::Connected(info.expect("info"));
        let agent = AgentSnapshot { id: "a".into(), provider: "claude".into(), ..Default::default() };
        state.agents.insert("a".into(), AgentEntry::from_snapshot(agent, None));
        let send = |agent_id: &str, call| PluginEffect::SendMessage { agent_id: agent_id.into(), text: "Hi".into(), call };
        state.apply_aot_effects("p", vec![send("a", 1), send("gone", 2)], &egui::Context::default());
        let messages: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok())
            .filter(|command| matches!(command, UiCommand::SendMessage { agent_id, text, .. } if agent_id == "a" && text == "Hi"))
            .collect();
        assert_eq!(messages.len(), 1);
        assert_eq!(state.aot_answers["p"], [
            json!({ "call": 1, "output": null }),
            json!({ "call": 2, "error": "The agent is not open" }),
        ]);
    }

    #[test]
    fn a_plugin_opens_only_web_pages_in_the_built_in_browser() {
        let ctx = egui::Context::default();
        let url = "ws://127.0.0.1:6767/ws".to_owned();
        let text = fastframe_text::detect();
        let mut state = AppState::new(url, None, ThemeKind::PaseoDark, text, None, AppConfig::default());
        let open = |url: &str| {
            let effect = json!({ "kind": "openBrowser", "url": url });
            vec![serde_json::from_value(effect).expect("effect")]
        };
        let link = "http://127.0.0.1:7777/login#secret";
        state.apply_aot_effects("sortie", open(link), &ctx);
        assert_eq!(crate::browser::take_pending_open_in_paseo_browser(&ctx).as_deref(), Some(link));
        assert!(state.toast.is_none());
        state.apply_aot_effects("sortie", open("file:///etc/passwd#secret"), &ctx);
        assert_eq!(crate::browser::take_pending_open_in_paseo_browser(&ctx), None);
        assert!(state.toast.as_ref().is_some_and(|toast| !toast.0.contains("secret")));
    }

    #[test]
    fn archiving_from_another_page_stays_on_it() {
        use crate::plugin_aot::PluginEffect;
        let url = "ws://127.0.0.1:6767/ws".to_owned();
        let text = fastframe_text::detect();
        let mut state = AppState::new(url, None, ThemeKind::PaseoDark, text, None, AppConfig::default());
        for id in ["w1", "w2", "w3"] {
            let ws = serde_json::from_value(json!({ "id": id, "name": id, "projectId": "p" })).expect("workspace");
            state.workspaces.insert(id.into(), ws);
        }
        state.rebuild_sorted_workspaces();
        let archive = |id: &str| PluginEffect::ArchiveWorkspace { workspace_id: id.into() };
        state.select_workspace("w1".into());
        state.active_view = ActiveView::AotPlugin;
        state.apply_aot_effects("p", vec![archive("w1"), archive("w2")], &egui::Context::default());
        assert_eq!(state.selected_workspace_id.as_deref(), Some("w3"));
        assert_eq!(state.active_view, ActiveView::AotPlugin);
        assert_eq!(state.toast.as_ref().map(|toast| toast.0.as_str()), Some("2 workspaces archived"));
        assert_eq!(state.toast_undo, None);
    }

    #[test]
    fn a_plugin_describes_itself_in_one_sentence() {
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        state.plugins = serde_json::from_value(json!([
            { "id": "a", "name": "Alpha", "description": "Does it. " },
            { "id": "b", "name": "Beta" },
        ]))
        .expect("plugins");
        assert_eq!(state.plugin_description("a"), "Does it.");
        assert_eq!(state.plugin_description("b"), "From the plugin Beta.");
    }

    #[test]
    fn a_compiled_page_waits_for_the_daemon_and_leaves_without_its_plugin() {
        let config = AppConfig {
            experimental_aot_plugins: true,
            ..AppConfig::default()
        };
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            config,
        );
        state.open_aot_screen("paseo-alias".into(), "aliases".into());
        state.enforce_active_view_enabled();
        assert_eq!(state.active_view, ActiveView::AotPlugin);

        state.plugins.push(crate::plugins::PluginListItem {
            id: "paseo-alias".into(),
            ..Default::default()
        });
        state.enforce_active_view_enabled();
        assert_eq!(state.active_view, ActiveView::Conversation);
    }

    #[test]
    fn a_compiled_plugin_is_listed_once_its_built_in_screen_is_off() {
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig {
                experimental_aot_plugins: true,
                ..AppConfig::default()
            },
        );
        assert!(!state.lists_compiled("paseo-alias"));
        assert!(state.lists_compiled("something-else"));
        state.config.builtin_plugin_uis.aliases = false;
        assert!(state.lists_compiled("paseo-alias"));
        state.plugins.push(crate::plugins::PluginListItem {
            id: "paseo-alias".into(),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });
        assert!(state.use_draft_aliases());
        state.config.experimental_aot_plugins = false;
        assert!(!state.lists_compiled("paseo-alias"));
        assert!(!state.use_draft_aliases());
    }

    #[test]
    fn yolo_plugin_ui_mode_switches_away_from_standalone_auto_approval() {
        use crate::config::PluginUiMode;

        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig {
                experimental_aot_plugins: true,
                ..AppConfig::default()
            },
        );
        state.open_view(ActiveView::Yolo);
        assert_eq!(state.active_view, ActiveView::Yolo);
        assert!(!state.lists_compiled("paseo-yolo"));
        state.enable_yolo_mode();
        assert!(state.yolo_mode);

        state.config.set_plugin_ui_mode("paseo-yolo", PluginUiMode::Plugin);
        state.enforce_active_view_enabled();
        assert_eq!(state.active_view, ActiveView::Conversation);
        assert!(state.lists_compiled("paseo-yolo"));
        assert!(!state.yolo_mode);
        state.request_toggle_yolo_mode();
        assert!(!state.yolo_confirm_open);
        state.enter_vibe_mode(&egui::Context::default());
        assert!(!state.yolo_mode);

        state.config.set_plugin_ui_mode("paseo-yolo", PluginUiMode::Off);
        assert!(!state.lists_compiled("paseo-yolo"));
        state.config.set_plugin_ui_mode("paseo-yolo", PluginUiMode::BuiltIn);
        assert!(!state.lists_compiled("paseo-yolo"));
        state.open_view(ActiveView::Yolo);
        assert_eq!(state.active_view, ActiveView::Yolo);
        assert!(!state.yolo_mode);
    }

    #[test]
    fn cleanup_routes_sessions_to_their_scanner() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        for (id, provider, archived_at, runtime_session, persisted_session) in [
            ("live", "claude", None, Some("current"), Some("old")),
            ("stored", "claude", None, None, Some("persisted")),
            ("archived", "claude", Some("2026-12-28"), None, Some("archived")),
            ("codex", "codex", None, None, Some("other")),
            ("opencode", "opencode", None, None, None),
            ("closed", "codex", Some("2026-12-28"), None, Some("closed")),
            ("new", "claude", None, None, None),
        ] {
            let snapshot = serde_json::from_value(json!({
                "id": id,
                "provider": provider,
                "archivedAt": archived_at,
                "runtimeInfo": { "sessionId": runtime_session },
                "persistence": { "sessionId": persisted_session },
            }))
            .unwrap();
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snapshot, None));
        }

        state.trigger_cleanup_scan();

        let commands: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok()).collect();
        let mut requested: Vec<_> = commands
            .iter()
            .filter_map(|cmd| match cmd {
                UiCommand::ListProviderSubagents { parent_agent_id } => Some(parent_agent_id.as_str()),
                _ => None,
            })
            .collect();
        requested.sort_unstable();
        assert_eq!(requested, ["codex", "opencode"]);

        let input = commands
            .into_iter()
            .find_map(|cmd| match cmd {
                UiCommand::PluginRpc { plugin_id, method, input }
                    if plugin_id == "paseo-cleanup" && method == "stuck.list" =>
                {
                    Some(input)
                }
                _ => None,
            })
            .expect("cleanup scan request");
        let mut agents: Vec<ScanAgent> = serde_json::from_value(input["agents"].clone()).unwrap();
        agents.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));
        let sessions: Vec<_> = agents
            .iter()
            .map(|agent| (agent.agent_id.as_str(), agent.session_id.as_str()))
            .collect();
        assert_eq!(sessions, [("live", "current"), ("stored", "persisted")]);

        let stale = jiff::Timestamp::from_second(jiff::Timestamp::now().as_second() - 3601)
            .unwrap()
            .to_string();
        let recent = jiff::Timestamp::now().to_string();
        let subagents = [
            ("stale", "running", &stale),
            ("finished", "completed", &stale),
            ("recent", "running", &recent),
        ]
        .into_iter()
        .map(|(id, status, updated_at)| ProviderSubagentDescriptor {
            id: id.into(),
            status: status.into(),
            updated_at: updated_at.clone(),
            ..ProviderSubagentDescriptor::default()
        })
        .collect();
        events
            .send(DaemonEvent::ProviderSubagentsListed {
                parent_agent_id: "codex".into(),
                subagents,
                error: None,
            })
            .unwrap();
        events
            .send(DaemonEvent::ProviderSubagentsListed {
                parent_agent_id: "opencode".into(),
                subagents: vec![],
                error: Some("status unavailable".into()),
            })
            .unwrap();
        state.drain_daemon_events(&egui::Context::default());

        assert!(state.cleanup.provider_pending.is_empty());
        assert_eq!(state.cleanup.provider_failed, 1);
        let candidates = state.cleanup_provider_candidates();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].agent_id, "codex");
        assert_eq!(candidates[0].subagents.len(), 1);
        assert_eq!(candidates[0].subagents[0].task_id, "stale");
    }

    #[test]
    fn disabling_plugin_ui_components_uses_builtin_when_available_and_keeps_daemon_plugin() {
        use crate::config::PluginUiMode;

        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig {
                experimental_aot_plugins: true,
                ..AppConfig::default()
            },
        );

        for id in [
            "paseo-subscriptions",
            "paseo-alias",
            "paseo-cleanup",
            "paseo-yolo",
            "better-paseo",
            "paseo-daybreak",
            "nested-workspaces",
        ] {
            assert_eq!(state.config.plugin_ui_mode(id), PluginUiMode::BuiltIn);
            assert!(!state.lists_compiled(id), "{id} should use built-in UI");
        }

        // Switching a built-in-capable plugin to Plugin UI enables compiled UI and disables built-in.
        state.config.set_plugin_ui_mode("paseo-daybreak", PluginUiMode::Plugin);
        assert_eq!(state.config.plugin_ui_mode("paseo-daybreak"), PluginUiMode::Plugin);
        assert!(!state.use_builtin_daybreak());
        assert!(state.lists_compiled("paseo-daybreak"));

        state.config.set_plugin_ui_mode("paseo-daybreak", PluginUiMode::BuiltIn);
        assert_eq!(state.config.plugin_ui_mode("paseo-daybreak"), PluginUiMode::BuiltIn);
        assert!(state.use_builtin_daybreak());
        assert!(!state.lists_compiled("paseo-daybreak"));

        // Setting a built-in-capable plugin to Off disables both built-in and compiled UI.
        state.config.set_plugin_ui_mode("paseo-alias", PluginUiMode::Off);
        assert_eq!(state.config.plugin_ui_mode("paseo-alias"), PluginUiMode::Off);
        assert!(!state.use_builtin_aliases());
        assert!(!state.lists_compiled("paseo-alias"));

        // A plugin without a built-in UI has none once its own is off.
        assert!(state.lists_compiled("windows-2000-theme"));
        state.open_aot_screen("windows-2000-theme".into(), "settings".into());
        state.config.set_plugin_ui_mode("windows-2000-theme", PluginUiMode::Off);
        assert_eq!(state.config.plugin_ui_mode("windows-2000-theme"), PluginUiMode::Off);
        assert!(!state.lists_compiled("windows-2000-theme"));
        state.enforce_active_view_enabled();
        assert_eq!(state.active_view, ActiveView::Conversation);

        // Persists cleanly through config JSON round-trip.
        let json = serde_json::to_string(&state.config).expect("serialize config");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserialize config");
        assert!(parsed.disabled_plugin_uis.contains("windows-2000-theme"));
        assert!(parsed.disabled_plugin_uis.contains("paseo-alias"));
        assert!(!parsed.disabled_plugin_uis.contains("paseo-daybreak"));
    }

    #[test]
    fn picking_one_built_in_ui_leaves_the_others_off() {
        use crate::config::PluginUiMode;

        let mut config = AppConfig::default();
        config.builtin_plugin_uis.enabled = false;
        config.set_plugin_ui_mode("paseo-alias", PluginUiMode::BuiltIn);
        assert_eq!(config.plugin_ui_mode("paseo-alias"), PluginUiMode::BuiltIn);
        assert_eq!(config.plugin_ui_mode("better-paseo"), PluginUiMode::Plugin);
        config.set_plugin_ui_mode("better-paseo", PluginUiMode::BuiltIn);
        assert_eq!(config.plugin_ui_mode("paseo-alias"), PluginUiMode::BuiltIn);
    }

    #[test]
    fn a_plugin_theme_gives_way_while_its_plugin_is_not_loaded() {
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::Light,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        state.config.active_plugin_theme = Some("windows-2000".into());
        state.sync_theme(&ctx);
        assert!(!state.palette.dark);
        assert!(!state.shows_theme(ThemeKind::Light));
    }

    #[test]
    fn account_switch_rows_name_the_accounts_and_the_cause() {
        let text = |data| match plugin_marker("paseo-subscriptions", "zerosub-switch", &data) {
            TimelineRowKind::Marker { text, .. } => text,
            _ => panic!("not a marker"),
        };
        for (data, expected) in [
            (
                json!({ "from": "work", "to": "home", "reason": "limit", "outcome": "switched" }),
                "Switched account from work to home, usage limit reached",
            ),
            (json!({ "from": null, "to": "home", "reason": "manual" }), "Switched account to home"),
            (
                json!({ "from": "work", "to": "home", "reason": "manual", "outcome": "pending" }),
                "Switching account from work to home",
            ),
            (
                json!({ "from": "work", "to": "work", "reason": "exhausted", "outcome": "stayed" }),
                "Every account is at its limit",
            ),
        ] {
            assert_eq!(text(data), expected);
        }
    }

    #[test]
    fn account_changes_made_by_the_plugin_are_fetched() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();
        let mut requests = |state: &mut AppState, event| {
            while sent.try_recv().is_ok() {}
            events.send(event).unwrap();
            state.drain_daemon_events(&ctx);
            std::iter::from_fn(|| sent.try_recv().ok())
                .filter(|cmd| matches!(cmd, UiCommand::PluginRpc { method, .. } if method == "subscriptions.state"))
                .count()
        };
        let switched = || DaemonEvent::TimelineStreamItem {
            agent_id: "a".into(),
            live: LiveItem::new(
                item(json!({ "type": "plugin", "pluginId": "paseo-subscriptions", "kind": "zerosub-switch" })),
                String::new(),
                None,
            ),
        };
        assert_eq!(requests(&mut state, DaemonEvent::Rtt(Duration::from_millis(1))), 0, "the plugin is not running");
        state.plugins = vec![
            serde_json::from_value(json!({ "id": "paseo-subscriptions", "enabled": true, "status": "running" }))
                .expect("plugin"),
        ];
        assert_eq!(requests(&mut state, DaemonEvent::Rtt(Duration::from_millis(1))), 1);
        assert_eq!(requests(&mut state, DaemonEvent::Rtt(Duration::from_millis(1))), 0, "asked a moment ago");
        state.subscriptions_asked = Instant::now().checked_sub(SUBSCRIPTIONS_INTERVAL);
        assert_eq!(requests(&mut state, DaemonEvent::Rtt(Duration::from_millis(1))), 1);
        state.changes = Default::default();
        requests(&mut state, DaemonEvent::Rtt(Duration::from_micros(80)));
        let mut sidebar = crate::pane::Changes::default();
        sidebar.pane(crate::pane::Pane::Sidebar);
        assert_eq!(state.changes, sidebar, "a new latency is painted");
        assert_eq!(requests(&mut state, switched()), 1);
    }

    #[test]
    fn subscriptions_usage_refresh_tracks_in_flight_state_across_pings_errors_and_disconnects() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();

        // Ignored while disconnected.
        state.refresh_subscriptions_usage();
        assert!(!state.subscriptions_refreshing);
        assert!(sent.try_recv().is_err());

        state.connection = ConnectionState::Connected(crate::protocol::ServerInfo::default());
        let rev0 = state.subscriptions_revision;
        state.refresh_subscriptions_usage();
        assert!(state.subscriptions_refreshing);
        assert_ne!(state.subscriptions_revision, rev0);

        // Duplicate clicks while in flight do not queue another RPC.
        state.refresh_subscriptions_usage();
        let cmds: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok()).collect();
        assert_eq!(cmds.len(), 1);
        assert!(matches!(
            &cmds[0],
            UiCommand::PluginRpc { plugin_id, method, input }
                if plugin_id == "paseo-subscriptions"
                    && method == "subscriptions.state"
                    && input.get("refreshUsage").and_then(|v| v.as_bool()) == Some(true)
        ));

        // Background poll responses do not clear the active usage refresh indicator.
        events
            .send(DaemonEvent::PluginRpcResponse {
                plugin_id: "paseo-subscriptions".into(),
                method: "subscriptions.state".into(),
                refresh_usage: false,
                output: json!({ "accounts": [], "autoSwitch": true }),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.subscriptions_refreshing);
        assert!(state.subscriptions.auto_switch);

        // Matching usage refresh response clears the indicator and shows a toast.
        events
            .send(DaemonEvent::PluginRpcResponse {
                plugin_id: "paseo-subscriptions".into(),
                method: "subscriptions.state".into(),
                refresh_usage: true,
                output: json!({ "accounts": [], "autoSwitch": false }),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.subscriptions_refreshing);
        assert!(!state.subscriptions.auto_switch);
        assert_eq!(
            state.toast.as_ref().map(|(msg, _)| msg.as_str()),
            Some("Usage refreshed")
        );

        // Failures clear the indicator and report the reason.
        state.refresh_subscriptions_usage();
        assert!(state.subscriptions_refreshing);
        events
            .send(DaemonEvent::PluginRpcFailed {
                plugin_id: "paseo-subscriptions".into(),
                method: "subscriptions.state".into(),
                refresh_usage: true,
                reason: "rate limited".into(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.subscriptions_refreshing);
        assert_eq!(
            state.toast.as_ref().map(|(msg, _)| msg.as_str()),
            Some("Could not refresh usage: rate limited")
        );

        // Disconnect clears the indicator.
        state.refresh_subscriptions_usage();
        assert!(state.subscriptions_refreshing);
        events
            .send(DaemonEvent::Disconnected {
                reason: "closed".into(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.subscriptions_refreshing);
    }

    #[test]
    fn aliases_that_a_daemon_does_not_have_are_no_error() {
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let mut toast_after = |view: ActiveView, method: &str| {
            state.active_view = view;
            let failed = DaemonEvent::PluginRpcFailed {
                plugin_id: "paseo-alias".into(),
                method: method.into(),
                refresh_usage: false,
                reason: "Plugin is not available: paseo-alias".into(),
            };
            events.send(failed).unwrap();
            state.drain_daemon_events(&egui::Context::default());
            state.toast.take().map(|(message, _)| message)
        };
        assert_eq!(toast_after(ActiveView::Conversation, "settings.aliases.read"), None);
        assert!(toast_after(ActiveView::Aliases, "settings.aliases.read").is_some());
        assert!(toast_after(ActiveView::Conversation, "settings.aliases.write").is_some());
    }

    #[test]
    fn a_failed_background_read_of_the_accounts_keeps_them_and_stays_quiet() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();
        state.plugins = vec![
            serde_json::from_value(json!({ "id": "paseo-subscriptions", "enabled": true, "status": "running" }))
                .expect("plugin"),
        ];
        let toast_after_failure = |state: &mut AppState, method: &str| {
            state.toast = None;
            events
                .send(DaemonEvent::PluginRpcFailed {
                    plugin_id: "paseo-subscriptions".into(),
                    method: method.into(),
                    refresh_usage: false,
                    reason: "timed out".into(),
                })
                .unwrap();
            state.drain_daemon_events(&ctx);
            state.toast.take().map(|(message, _)| message)
        };

        // Nothing is loaded: only the page that would show the accounts reports it.
        state.active_view = ActiveView::Conversation;
        assert_eq!(toast_after_failure(&mut state, "subscriptions.state"), None);
        state.active_view = ActiveView::Subscriptions;
        assert_eq!(
            toast_after_failure(&mut state, "subscriptions.state").as_deref(),
            Some("Could not load accounts: timed out")
        );

        state.handle_plugin_rpc_response(
            "paseo-subscriptions",
            "subscriptions.state",
            false,
            json!({ "accounts": [{ "id": "a", "family": "claude", "label": "Work" }] }),
        );
        assert_eq!(state.subscriptions.accounts.len(), 1);
        // A usage refresh the user asked for goes on when a background read fails.
        state.subscriptions_refreshing = true;
        assert_eq!(toast_after_failure(&mut state, "subscriptions.state"), None);
        assert!(state.subscriptions_refreshing);
        assert_eq!(state.subscriptions.accounts.len(), 1);

        // The next ping asks again.
        while sent.try_recv().is_ok() {}
        state.refresh_subscriptions();
        assert!(matches!(
            sent.try_recv(),
            Ok(UiCommand::PluginRpc { method, .. }) if method == "subscriptions.state"
        ));

        // A change the user made still reports its failure.
        assert_eq!(
            toast_after_failure(&mut state, "subscriptions.accounts.priority").as_deref(),
            Some("timed out")
        );
    }

    #[test]
    fn home_relative_shortens_only_paths_under_home() {
        let Ok(home) = std::env::var("HOME") else {
            return;
        };
        let inside = std::path::Path::new(&home).join(".config/tpui/config.json");
        assert_eq!(home_relative(&inside), "~/.config/tpui/config.json");
        assert_eq!(home_relative(std::path::Path::new(&home)), "~");
        assert_eq!(
            home_relative(std::path::Path::new("/etc/paseo.json")),
            "/etc/paseo.json"
        );
    }

    #[test]
    fn tool_errors_read_as_text() {
        let text = |error: serde_json::Value| tool_error_text(&error);
        assert_eq!(text(serde_json::json!("Denied")), "Denied");
        assert_eq!(text(serde_json::json!({"content": "Denied"})), "Denied");
        assert_eq!(text(serde_json::json!({"exit_code": 1, "output": "2 failed"})), "2 failed");
        assert_eq!(text(serde_json::json!({"exit_code": -1, "output": ""})), "Exit code -1");
        assert_eq!(text(serde_json::json!({"code": 7})), "{\n  \"code\": 7\n}");
    }

    #[test]
    fn the_busy_total_counts_agents_that_no_list_shows() {
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        for (cpu, total) in [(19.0, 0.0), (97.0, 97.0), (12.0, 12.0), (9.0, 0.0)] {
            state.processes.snapshot.processes = vec![crate::processes::ProcessInfo {
                pid: 10,
                parent: 1,
                started: 1,
                started_at: 0,
                name: "vite".into(),
                args: String::new(),
                owner: Owner::Agent { id: "archived".into(), cwd: None, workspace: None },
                cpu,
                memory: 0,
                disk: Default::default(),
                net: Default::default(),
                gpu: 0.0,
                vram: 0,
                live_cwd: None,
                listening_ports: Vec::new(),
                active_connections: Vec::new(),
                open_scratch_paths: Vec::new(),
                threads: 0,
                open_fds: 0,
            }];
            state.refresh_busy_agents();
            assert!(state.busy_agents.is_empty() && state.busy_workspaces.is_empty());
            assert_eq!(state.busy_total, total);
        }
    }

    #[test]
    fn a_workspace_opens_the_agent_that_did_something_last() {
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        for (id, hour) in [("a", 9), ("b", 11), ("c", 10)] {
            let snap = AgentSnapshot {
                id: id.into(),
                workspace_id: Some("ws".into()),
                updated_at: Some(format!("2026-12-01T{hour:02}:00:00Z")),
                ..Default::default()
            };
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.select_workspace("ws".into());
        assert_eq!(state.selected_agent_id.as_deref(), Some("b"));
    }

    #[test]
    fn lists_are_in_the_order_of_a_plain_comparison() {
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        // Few distinct values, so most comparisons reach a later key.
        let stamp = |n: usize| (n % 4 > 0).then(|| format!("2026-12-01T0{}:00:00Z", n % 4));
        for i in 0..96_usize {
            let mix = i * 37 % 101;
            let name = ["beta", "Alpha", "alpha", "Gamma"][mix % 4];
            let status = ["done", "failed", "running", "needs_input"][mix / 3 % 4];
            let ws: WorkspaceDescriptor = serde_json::from_value(json!({
                "id": format!("w{mix}"), "name": name, "status": status,
                "createdAt": stamp(mix / 2), "updatedAt": stamp(mix / 5),
                "pinnedAt": (mix % 7 == 0).then_some("2026-12-01T00:00:00Z"),
            }))
            .expect("a workspace");
            state.workspaces.insert(ws.id.clone(), ws);
            let snap = AgentSnapshot {
                id: format!("a{mix}"),
                workspace_id: Some(format!("w{}", mix / 2)),
                title: Some(["same", "Same", "other"][mix % 3].into()),
                status: ["idle", "running", "error"][mix / 3 % 3].into(),
                created_at: stamp(mix / 2),
                updated_at: stamp(mix / 5),
                ..Default::default()
            };
            if mix % 9 == 0 {
                state.pinned_ids.insert(snap.id.clone());
            }
            state.agents.insert(snap.id.clone(), AgentEntry::from_snapshot(snap, None));
        }
        for mode in SidebarSort::ALL {
            state.config.sidebar_sort = mode;
            state.rebuild_sorted_agents();
            state.rebuild_sorted_workspaces();
            let names = state.config.workspace_names;

            let mut agents: Vec<&String> = state.agents.keys().collect();
            agents.sort_by(|a, b| {
                let (x, y) = (&state.agents[*a], &state.agents[*b]);
                let by_mode = match mode {
                    SidebarSort::StatusPriority => (state.agent_status(a), &y.snapshot.updated_at)
                        .cmp(&(state.agent_status(b), &x.snapshot.updated_at)),
                    SidebarSort::UpdatedAt => y.snapshot.updated_at.cmp(&x.snapshot.updated_at),
                    SidebarSort::CreatedAt => y.snapshot.created_at.cmp(&x.snapshot.created_at),
                    SidebarSort::AlphabeticalAsc => x.title_lower.cmp(&y.title_lower),
                    SidebarSort::AlphabeticalDesc => y.title_lower.cmp(&x.title_lower),
                };
                let pins = state.pinned_ids.contains(*b).cmp(&state.pinned_ids.contains(*a));
                pins.then(by_mode).then_with(|| a.cmp(b))
            });
            assert!(agents.into_iter().eq(&state.sorted_agent_ids), "agents, {mode:?}");

            let mut workspaces: Vec<&String> = state.workspaces.keys().collect();
            workspaces.sort_by(|a, b| {
                let (x, y) = (&state.workspaces[*a], &state.workspaces[*b]);
                let name = |ws: &WorkspaceDescriptor| ws.sidebar_name(names).to_ascii_lowercase();
                let updated = |id: &str| state.workspace_updated_secs(id);
                let by_mode = match mode {
                    SidebarSort::StatusPriority => (state.workspace_status(a), updated(b))
                        .cmp(&(state.workspace_status(b), updated(a))),
                    SidebarSort::UpdatedAt => updated(b).cmp(&updated(a)),
                    SidebarSort::CreatedAt => y.created_at.cmp(&x.created_at),
                    SidebarSort::AlphabeticalAsc => name(x).cmp(&name(y)),
                    SidebarSort::AlphabeticalDesc => name(y).cmp(&name(x)),
                };
                let pins = state.workspace_is_pinned(b).cmp(&state.workspace_is_pinned(a));
                pins.then(by_mode).then_with(|| a.cmp(b))
            });
            assert!(workspaces.into_iter().eq(&state.sorted_workspace_ids), "workspaces, {mode:?}");
        }
    }

    #[test]
    fn error_texts_leave_out_the_system_code() {
        let refused = std::io::Error::from_raw_os_error(1);
        assert!(refused.to_string().contains("os error"));
        assert_eq!(error_text(&refused), "Operation not permitted");
        assert_eq!(error_text(&"it already ended"), "it already ended");
    }

    fn timeline(items: &[serde_json::Value]) -> AgentTimeline {
        let mut tl = AgentTimeline::new("agent");
        for value in items {
            tl.push_item(item(value.clone()), "2026-12-01T10:00:00Z", None);
        }
        tl
    }

    #[test]
    fn relative_time_picks_the_largest_unit() {
        for (elapsed, expected) in [
            (-5, "now"),
            (59, "now"),
            (60, "1m"),
            (3_599, "59m"),
            (3_600, "1h"),
            (86_400, "1d"),
        ] {
            assert_eq!(relative_time(1_000, 1_000 + elapsed), expected);
        }
        assert_eq!(format_duration_secs(42), "42s");
        assert_eq!(format_duration_secs(84), "1m 24s");
        assert_eq!(format_duration_secs(120), "2m");
        assert_eq!(format_duration_secs(3_660), "1h 1m");
        assert_eq!(format_compact_count(107), "107");
        assert_eq!(format_compact_count(45_400), "45.4k");
    }

    #[test]
    fn a_plan_is_named_after_its_heading_and_what_became_of_it() {
        let mut timeline = AgentTimeline::new("agent");
        let mut push = |status: &str, metadata: serde_json::Value| {
            let item = json!({
                "type": "tool_call", "callId": "p", "name": "ExitPlanMode", "status": status,
                "detail": { "type": "plan", "text": "# Move the `orders`\n\nIn batches." }, "metadata": metadata,
            });
            timeline.push_item(serde_json::from_value(item).unwrap(), "", None);
            let [TimelineRow { kind: TimelineRowKind::ToolCall { name, summary, .. }, .. }] = &timeline.rows[..] else {
                panic!("one row for one call");
            };
            (name.clone(), summary.clone())
        };
        let named = |name: &str| (name.to_owned(), "Move the orders".to_owned());
        assert_eq!(push("running", json!({})), named("Plan"));
        assert_eq!(push("completed", json!({ "approved": false })), named("Rejected plan"));
        assert_eq!(push("completed", json!({ "approved": true })), named("Approved plan"));
        assert_eq!(push("canceled", json!(null)), named("Canceled plan"));
    }

    #[test]
    fn tool_labels_name_the_action() {
        let detail = |kind: &str| ToolCallDetail {
            kind: kind.to_owned(),
            ..Default::default()
        };
        assert_eq!(tool_label("Bash", Some(&detail("shell"))), "Shell");
        assert_eq!(tool_label("Task", Some(&detail("sub_agent"))), "Task");
        assert_eq!(tool_label("list_open_files", None), "List open files");
        assert_eq!(tool_label("ToolSearch", None), "Tool search");
        assert_eq!(tool_label("ExitPlanMode", None), "Exit plan mode");
        assert_eq!(tool_label("ReadPDF", None), "Read PDF");
        assert_eq!(tool_label("mcp__paseo__list_agents", None), "List agents");
        assert_eq!(tool_label("paseo.get_agent_status", None), "Check agent");
        assert_eq!(tool_label("paseo.create_agent", None), "Create agent");
        assert_eq!(tool_label("Agent", None), "Sub-agent");
        assert_eq!(tool_label("spawn_agent", None), "Sub-agent");
        assert_eq!(tool_label("invoke_subagent", None), "Sub-agent");
        assert_eq!(tool_label("subagent", None), "Sub-agent");
        assert_eq!(tool_label("send_input", None), "Message sub-agent");
        assert_eq!(tool_label("wait_agent", None), "Wait for sub-agent");
        assert_eq!(tool_label("close_agent", None), "Close sub-agent");
        assert_eq!(tool_label("run_workflow", None), "Workflow");
        assert_eq!(tool_label("mcp__plugin_docs_docs__find", None), "docs.find");
        assert_eq!(tool_label("mcp__plugin_a_docs__find", None), "a_docs.find");
        assert_eq!(tool_label("mail.inbox.read", None), "mail.inbox.read");
        assert_eq!(tool_label("", None), "");
    }

    #[test]
    fn agent_status_reflects_running_provider_internal_subagents() {
        let mut state = AppState::new(
            "ws://127.0.0.1:1/ws".into(),
            None,
            crate::theme::ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            crate::config::AppConfig::default(),
        );
        let snap = AgentSnapshot {
            id: "parent-1".into(),
            provider: "antigravity".into(),
            status: "idle".into(),
            ..Default::default()
        };
        state.agents.insert("parent-1".into(), AgentEntry::from_snapshot(snap, None));
        assert_eq!(state.agent_status("parent-1"), AgentStatus::Idle);

        state.provider_subagents.insert(
            "parent-1".into(),
            vec![ProviderSubagentDescriptor {
                id: "child-1".into(),
                parent_agent_id: "parent-1".into(),
                provider: "antigravity".into(),
                title: Some("research".into()),
                status: "running".into(),
                ..Default::default()
            }],
        );
        assert_eq!(state.agent_status("parent-1"), AgentStatus::Running);

        state.provider_subagents.get_mut("parent-1").unwrap()[0].status = "completed".into();
        assert_eq!(state.agent_status("parent-1"), AgentStatus::Idle);
    }

    #[test]
    fn a_tool_call_update_changes_its_row() {
        let tl = timeline(&[
            json!({"type": "tool_call", "callId": "c", "name": "Edit", "status": "running"}),
            json!({"type": "tool_call", "callId": "c", "name": "Edit", "status": "completed",
                "detail": {"type": "edit", "filePath": "a.rs", "unifiedDiff": "--- a\n+++ b\n@@ -1 +1,2 @@\n-x\n+y\n+z"}}),
        ]);
        let [TimelineRow { kind, .. }] = tl.rows.as_slice() else {
            panic!("expected one row");
        };
        assert!(matches!(
            kind,
            TimelineRowKind::ToolCall { status, summary, diff_stats: (2, 1), .. }
                if status == "completed" && summary == "a.rs"
        ));
    }

    #[test]
    fn a_sub_agent_update_refreshes_its_label_and_keeps_its_description() {
        let tl = timeline(&[
            json!({
                "type": "tool_call", "callId": "sub-1", "name": "Sub-agent", "status": "running",
                "detail": { "type": "sub_agent", "subAgentType": "Sub-agent", "description": "Audit tax binaries" }
            }),
            json!({
                "type": "tool_call", "callId": "sub-1", "name": "Sub-agent", "status": "completed",
                "detail": { "type": "sub_agent", "subAgentType": "Explorer" }
            }),
        ]);
        let [TimelineRow { kind: TimelineRowKind::ToolCall { name, status, summary, detail, .. }, .. }] =
            tl.rows.as_slice()
        else {
            panic!("expected one row");
        };
        assert_eq!(name, "Explorer");
        assert_eq!(status, "completed");
        assert_eq!(summary, "Audit tax binaries");
        assert_eq!(
            detail.as_ref().and_then(|d| d.description.as_deref()),
            Some("Audit tax binaries")
        );
    }

    #[test]
    fn rows_get_the_same_ids_when_the_history_loads_again() {
        let history = [
            json!({"type": "user_message", "text": "go on"}),
            json!({"type": "assistant_message", "text": "ok"}),
            json!({"type": "user_message", "text": "go on"}),
            json!({"type": "reasoning", "text": "hm"}),
            json!({"type": "tool_call", "callId": "c", "name": "Bash", "status": "completed"}),
            json!({"type": "assistant_message", "text": "done"}),
        ];
        let ids = |items| {
            let tl = timeline(items);
            tl.rows.iter().map(|row| row.id).collect::<Vec<_>>()
        };
        let all = ids(&history);
        assert_eq!(all, ids(&history));
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), history.len());
        // A shorter history agrees from the first tool call on.
        assert_eq!(ids(&history[3..])[1..], all[4..]);
    }

    #[test]
    fn an_open_tool_call_is_open_after_a_reload() {
        let call = [json!({"type": "tool_call", "callId": "c", "name": "Bash", "status": "completed"})];
        let is_open = |tl: &AgentTimeline| {
            matches!(tl.rows[0].kind, TimelineRowKind::ToolCall { expanded, .. } if expanded)
        };
        let tl = timeline(&call);
        assert!(!is_open(&tl));
        crate::session::remember_flag(&open_key(tl.rows[0].id), true);
        assert!(is_open(&timeline(&call)));
    }

    fn said(seq: u64, text: &str) -> LiveItem {
        LiveItem::new(
            item(json!({"type": "assistant_message", "text": text})),
            String::new(),
            Some(at(seq)),
        )
    }

    #[test]
    fn history_keeps_metrics_on_their_own_turn() {
        let entries = serde_json::from_value(json!([
            { "seqStart": 1, "turnId": "one", "item": { "type": "assistant_message", "text": "first" },
              "turnMetrics": [{ "label": "Model", "value": "A" }] },
            { "seqStart": 2, "turnId": "two", "item": { "type": "assistant_message", "text": "second" },
              "turnMetrics": [{ "label": "Model", "value": "B" }] }
        ])).unwrap();
        let mut timeline = AgentTimeline::new("agent");
        timeline.load("agent", TimelinePage { entries, ..Default::default() });
        assert_eq!(timeline.rows.len(), 2);
        assert_eq!(timeline.rows[0].turn_metrics[0].value, "A");
        assert_eq!(timeline.rows[1].turn_metrics[0].value, "B");
    }

    #[test]
    fn live_completion_marks_the_last_reply_in_its_turn() {
        let mut timeline = AgentTimeline::new("agent");
        timeline.loaded = true;
        let mut reply = said(1, "done");
        reply.turn_id = Some("one".into());
        timeline.push_live(reply);
        let finish = |id: &str| LiveItem {
            item: TimelineItem::Other,
            timestamp: String::new(),
            at: None,
            turn_id: Some(id.into()),
            turn_metrics: vec![AgentMetric { label: "Elapsed".into(), value: "1s".into(), tone: None }],
        };
        timeline.push_live(finish("old"));
        assert!(timeline.rows[0].turn_metrics.is_empty());
        timeline.push_live(finish("one"));
        assert_eq!(timeline.rows[0].turn_metrics[0].value, "1s");
    }

    fn at(seq: u64) -> TimelineCursor {
        TimelineCursor { epoch: "e".into(), seq }
    }

    /// Entries numbered from `first`, each a message with its number.
    fn page(first: u64, last: u64, is_older: bool) -> TimelinePage {
        let entry = |seq: u64| {
            json!({"seqStart": seq, "seqEnd": seq,
                "item": {"type": "user_message", "text": seq.to_string()}})
        };
        let entries = (first..=last).map(entry).collect();
        TimelinePage {
            entries: serde_json::from_value(serde_json::Value::Array(entries)).expect("entries"),
            is_older,
            start: Some(at(first)),
            end: Some(at(last)),
            has_older: first > 1,
        }
    }

    fn texts(tl: &AgentTimeline) -> Vec<String> {
        let text = |row: &TimelineRow| match &row.kind {
            TimelineRowKind::User { text, .. } => text.clone(),
            TimelineRowKind::Assistant { md, .. } => md.source.clone(),
            other => format!("{other:?}"),
        };
        tl.rows.iter().map(text).collect()
    }

    /// The conversations asked for since the last call, and the tabs last subscribed to.
    fn requests(sent: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>) -> (Vec<String>, Option<Vec<String>>) {
        let (mut fetched, mut subscribed) = (Vec::new(), None);
        while let Ok(command) = sent.try_recv() {
            match command {
                UiCommand::FetchTimeline { agent_id, .. } => fetched.push(agent_id),
                UiCommand::SubscribeTimelines { agent_ids } => subscribed = Some(agent_ids),
                _ => {}
            }
        }
        (fetched, subscribed)
    }

    #[test]
    fn detaching_focuses_a_standalone_workspace_tab() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let info = serde_json::from_value(json!({"features": {"agentDetach": true}})).unwrap();
        state.connection = ConnectionState::Connected(info);
        let snapshot = |id, labels| {
            serde_json::from_value::<AgentSnapshot>(json!({
                "id": id, "cwd": "/w", "status": "running", "workspaceId": "w1", "labels": labels
            }))
            .unwrap()
        };
        for (id, labels) in [
            ("parent", json!({})),
            ("child", json!({"paseo.parent-agent-id": "parent"})),
        ] {
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snapshot(id, labels), None));
        }
        state.rebuild_sorted_agents();
        state.select_agent("parent".into());
        while sent.try_recv().is_ok() {}

        assert!(!state.workspace_tabs().contains(&"child".into()));
        state.detach_subagent("child".into());
        state.detach_subagent("child".into());
        assert!(matches!(sent.try_recv(), Ok(UiCommand::DetachAgent(id)) if id == "child"));
        assert!(sent.try_recv().is_err());
        assert_eq!(state.selected_agent_id.as_deref(), Some("parent"));

        events
            .send(DaemonEvent::AgentUpsert(snapshot("child", json!({})), None))
            .unwrap();
        events
            .send(DaemonEvent::DetachAnswered {
                agent_id: "child".into(),
                result: Ok(()),
            })
            .unwrap();
        state.drain_daemon_events(&egui::Context::default());

        assert_eq!(state.selected_agent_id.as_deref(), Some("child"));
        assert!(state.subagents.of("parent").is_empty());
        state.select_agent("parent".into());
        assert!(state.workspace_tabs().contains(&"child".into()));
    }

    #[test]
    fn a_subagent_keeps_its_tab_where_the_user_put_it() {
        let text = fastframe_text::detect();
        let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, None, AppConfig::default());
        for (id, labels) in [("parent", json!({})), ("child", json!({"paseo.parent-agent-id": "parent"}))] {
            let snapshot = json!({ "id": id, "cwd": "/w", "status": "idle", "workspaceId": "w1", "labels": labels });
            let snapshot = serde_json::from_value(snapshot).expect("snapshot");
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snapshot, None));
        }
        state.rebuild_sorted_agents();
        state.select_agent("child".into());
        state.select_agent("parent".into());
        assert_eq!(state.workspace_tabs(), ["parent"]);

        state.tab_groups.toggle_pin("child");
        assert_eq!(state.workspace_tabs(), ["parent", "child"]);
        state.tab_groups.toggle_pin("child");
        state.tab_groups.create_group(Some("child".into()), None);
        assert_eq!(state.workspace_tabs(), ["parent", "child"]);
        state.close_tab("child");
        assert_eq!(state.workspace_tabs(), ["parent"]);
    }

    #[test]
    fn archiving_a_subagent_leaves_the_closed_tab_of_its_parent_closed() {
        for closed in [false, true] {
            let text = fastframe_text::detect();
            let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, None, AppConfig::default());
            for (id, labels) in [("parent", json!({})), ("child", json!({"paseo.parent-agent-id": "parent"}))] {
                let snapshot = json!({ "id": id, "cwd": "/w", "status": "idle", "workspaceId": "w1", "labels": labels });
                let snapshot = serde_json::from_value(snapshot).expect("snapshot");
                state.agents.insert(id.into(), AgentEntry::from_snapshot(snapshot, None));
            }
            state.rebuild_sorted_agents();
            state.select_agent("parent".into());
            state.select_agent("child".into());
            if closed {
                state.close_tab("parent");
            }
            state.remove_archived_agent("child");
            let left: &[&str] = if closed { &[] } else { &["parent"] };
            assert_eq!(state.workspace_tabs(), left);
            assert_eq!(state.selected_agent_id.as_deref(), left.first().copied());
        }
    }

    #[test]
    fn only_finished_subagents_are_archived_together() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(ServerInfo::default());
        for (id, parent, status, more) in [
            ("main", "", "idle", json!({})),
            ("other", "", "idle", json!({})),
            ("others-own", "other", "idle", json!({})),
            ("idle", "main", "idle", json!({"requiresAttention": true})),
            ("failed", "main", "error", json!({})),
            (
                "closed",
                "main",
                "closed",
                json!({"backgroundWork": {"count": 0}, "waitingOn": 0}),
            ),
            ("running", "main", "running", json!({})),
            ("starting", "main", "initializing", json!({})),
            (
                "asking",
                "main",
                "idle",
                json!({"pendingPermissions": [{"id": "p"}]}),
            ),
            (
                "background",
                "main",
                "idle",
                json!({"backgroundWork": {"count": 1, "runningCount": 0}}),
            ),
            ("waiting", "main", "idle", json!({"waitingOn": 1})),
            ("leading", "main", "idle", json!({})),
            ("led", "leading", "running", json!({})),
            // Started each other.
            ("loop-a", "loop-b", "idle", json!({})),
            ("loop-b", "loop-a", "idle", json!({})),
        ] {
            let mut agent = json!({
                "id": id, "cwd": "/w", "status": status, "workspaceId": "w1",
                "labels": {"paseo.parent-agent-id": parent}
            });
            agent
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            let snapshot = serde_json::from_value(agent).expect("agent");
            state
                .agents
                .insert(id.into(), AgentEntry::from_snapshot(snapshot, None));
        }
        state.rebuild_sorted_agents();
        let of_provider = ["completed", "failed", "canceled", "running"].map(|status| {
            serde_json::from_value(json!({"id": status, "parentAgentId": "main", "status": status}))
                .expect("subagent")
        });
        state
            .provider_subagents
            .insert("main".into(), of_provider.into());
        state.select_agent("main".into());
        while sent.try_recv().is_ok() {}

        assert!(state.has_finished_subagents("main"));
        assert!(state.has_finished_subagents("loop-a"));
        assert!(!state.has_finished_subagents("leading"));
        state.archive_finished_subagents("main");

        let mut archived: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok())
            .filter_map(|command| match command {
                UiCommand::Archive(ArchiveTarget::Agent(agent_id)) => Some(agent_id),
                UiCommand::Archive(ArchiveTarget::ProviderSubagent {
                    parent_agent_id,
                    subagent_id,
                }) => Some(format!("{parent_agent_id}/{subagent_id}")),
                _ => None,
            })
            .collect();
        archived.sort();
        let expected = [
            "closed",
            "failed",
            "idle",
            "main/canceled",
            "main/completed",
            "main/failed",
        ];
        assert_eq!(archived, expected);
        assert_eq!(state.provider_subagents_of("main").len(), 4);
        assert!(state.agents.contains_key("idle"));
        assert_eq!(
            state.toast.as_ref().map(|t| t.0.as_str()),
            Some("Archiving 6 subagents"),
        );
        assert!(!state.has_finished_subagents("main"));
        state.archive_finished_subagents("main");
        assert!(sent.try_recv().is_err());

        for id in ["closed", "failed", "idle"] {
            events
                .send(DaemonEvent::ArchiveAnswered {
                    target: ArchiveTarget::Agent(id.into()),
                    result: Ok(()),
                })
                .unwrap();
        }
        for id in ["canceled", "completed", "failed"] {
            let result = if id == "failed" {
                Err("Permission denied".into())
            } else {
                events
                    .send(DaemonEvent::ProviderSubagentRemove {
                        parent_agent_id: "main".into(),
                        subagent_id: id.into(),
                    })
                    .unwrap();
                Ok(())
            };
            events
                .send(DaemonEvent::ArchiveAnswered {
                    target: ArchiveTarget::ProviderSubagent {
                        parent_agent_id: "main".into(),
                        subagent_id: id.into(),
                    },
                    result,
                })
                .unwrap();
        }
        state.drain_daemon_events(&egui::Context::default());

        let mut left = state.subagents.of("main").to_vec();
        left.sort();
        assert_eq!(
            left,
            [
                "asking",
                "background",
                "leading",
                "running",
                "starting",
                "waiting"
            ]
        );
        let provider_left: Vec<_> = state
            .provider_subagents_of("main")
            .iter()
            .map(|subagent| subagent.id.as_str())
            .collect();
        assert_eq!(provider_left, ["failed", "running"]);
        assert!(state.agents.contains_key("others-own"));
        assert_eq!(state.selected_agent_id.as_deref(), Some("main"));
        assert_eq!(
            state.toast.as_ref().map(|t| t.0.as_str()),
            Some("5 subagents archived, 1 failed: Permission denied"),
        );
        assert!(state.has_finished_subagents("main"));
        while sent.try_recv().is_ok() {}
        state.archive_finished_subagents("main");
        assert!(matches!(
            sent.try_recv(),
            Ok(UiCommand::Archive(ArchiveTarget::ProviderSubagent { subagent_id, .. }))
                if subagent_id == "failed"
        ));
        assert!(sent.try_recv().is_err());
    }

    #[test]
    fn likely_conversations_load_ahead_one_at_a_time() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.on_agents = OnAgents::Nothing;
        let agent = |id: &str, status: &str, updated: &str| {
            let snapshot = AgentSnapshot {
                id: id.into(),
                status: status.into(),
                updated_at: Some(updated.into()),
                ..Default::default()
            };
            (snapshot, None)
        };
        let agents = vec![
            agent("old", "idle", "2026-12-01T10:00:00Z"),
            agent("new", "idle", "2026-12-02T10:00:00Z"),
            agent("busy", "running", "2026-11-01T10:00:00Z"),
        ];
        events.send(DaemonEvent::AgentsSnapshot(agents)).unwrap();
        let mut order = Vec::new();
        for _ in 0..4 {
            state.drain_daemon_events(&ctx);
            let (fetched, _) = requests(&mut sent);
            assert!(fetched.len() <= 1);
            for agent_id in fetched {
                order.push(agent_id.clone());
                events.send(DaemonEvent::TimelineLoaded { agent_id, page: page(1, 2, false) }).unwrap();
            }
        }
        assert_eq!(order, ["busy", "new", "old"]);

        // Opening one shows what is there and asks for what it missed. Returning to it does neither.
        state.select_agent("old".into());
        assert_eq!(texts(&state.timelines["old"]), ["1", "2"]);
        assert_eq!(requests(&mut sent), (vec!["old".into()], Some(vec!["old".into()])));
        events.send(DaemonEvent::TimelineLoaded { agent_id: "old".into(), page: page(1, 3, false) }).unwrap();
        state.drain_daemon_events(&ctx);
        state.select_agent("new".into());
        requests(&mut sent);
        state.select_agent("old".into());
        assert_eq!(requests(&mut sent), (vec![], None));
    }

    #[test]
    fn a_sent_message_is_shown_once_and_where_the_agent_got_it() {
        let live = |item: serde_json::Value, seq: u64| LiveItem::new(
            serde_json::from_value(item).expect("item"),
            "2026-12-01T10:00:00Z".into(),
            Some(at(seq)),
        );
        let says = |text: &str, seq| live(json!({"type": "assistant_message", "text": text}), seq);
        let echo = |text: &str, id: &str, seq| {
            live(json!({"type": "user_message", "text": text, "clientMessageId": id}), seq)
        };
        let send = |tl: &mut AgentTimeline, text: &str, id: &str| {
            let kind = TimelineRowKind::User { text: text.into(), images: Vec::new(), sent: Some(id.into()) };
            tl.push_row("2026-12-01T10:00:00Z", kind, None);
        };

        // Sent while the history was on its way, which does not have it.
        let mut tl = AgentTimeline::new("agent");
        tl.fetching = true;
        send(&mut tl, "2", "m1");
        tl.load("agent", page(3, 4, false));
        assert_eq!(texts(&tl), ["3", "4", "2"]);
        tl.push_live(echo("2", "m1", 5));
        assert_eq!(texts(&tl), ["3", "4", "2"]);

        // Sent while the agent wrote, which had more to say before it got the message.
        tl.push_live(says("Look", 6));
        send(&mut tl, "stop", "m2");
        tl.push_live(says("ing", 7));
        assert_eq!(texts(&tl), ["3", "4", "2", "Look", "stop", "ing"]);
        tl.push_live(echo("stop", "m2", 8));
        tl.push_live(says("Stopped.", 9));
        assert_eq!(texts(&tl), ["3", "4", "2", "Looking", "stop", "Stopped."]);

        // Another message starts on its own, wherever the one from here ends up.
        let part = |text: &str, id: &str, seq| {
            live(json!({"type": "assistant_message", "text": text, "messageId": id}), seq)
        };
        let mut two = AgentTimeline::new("agent");
        two.loaded = true;
        two.push_live(part("Do", "a1", 1));
        two.push_live(part("ne.", "a1", 2));
        send(&mut two, "next", "m4");
        two.push_live(part("Wait.", "a2", 3));
        two.push_live(echo("next", "m4", 4));
        two.push_live(part("Now.", "a3", 5));
        two.push_live(part("Really.", "a4", 6));
        assert_eq!(texts(&two), ["Done.", "Wait.", "next", "Now.", "Really."]);

        // One from another app is not taken for the one from here.
        send(&mut tl, "go on", "m3");
        tl.push_live(says("Hm.", 10));
        tl.push_live(echo("go on", "other", 11));
        assert_eq!(texts(&tl)[6..], ["go on", "Hm.", "go on"]);
    }

    #[test]
    fn a_late_answer_for_another_workspace_leaves_the_explorer_alone() {
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.explorer.current_cwd = "/w/new".into();
        let diff = |cwd: &str, files: usize| DaemonEvent::DiffLoaded {
            cwd: cwd.into(),
            compare: DiffCompare::uncommitted(),
            epoch: 0,
            files: vec![ParsedDiffFile::default(); files],
            error: None,
            complete: true,
        };
        events.send(diff("/w/new", 2)).unwrap();
        events.send(diff("/w/old", 5)).unwrap();
        state.drain_daemon_events(&egui::Context::default());
        assert_eq!(state.explorer.current_cwd, "/w/new");
        assert_eq!(state.explorer.diff_files.len(), 2);
        assert!(state.explorer.diff_loaded);

        // The names of the files alone show up only where nothing was read before.
        let names = |files: usize| DaemonEvent::DiffLoaded {
            cwd: "/w/new".into(),
            compare: DiffCompare::uncommitted(),
            epoch: 0,
            files: vec![ParsedDiffFile::default(); files],
            error: None,
            complete: false,
        };
        events.send(names(7)).unwrap();
        state.drain_daemon_events(&egui::Context::default());
        assert_eq!(state.explorer.diff_files.len(), 2);
        state.explorer.diff_files.clear();
        events.send(names(7)).unwrap();
        state.drain_daemon_events(&egui::Context::default());
        assert_eq!(state.explorer.diff_files.len(), 7);
        assert!(!state.explorer.diff_loaded);
    }

    #[test]
    fn incremental_diff_bodies_hydrate_individual_files_before_end_and_keep_subscription_warm() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ws_a: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "wa", "workspaceDirectory": "/w/a" })).unwrap();
        let ws_b: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "wb", "workspaceDirectory": "/w/b" })).unwrap();
        state.workspaces.insert("wa".into(), ws_a);
        state.workspaces.insert("wb".into(), ws_b);
        state.selected_workspace_id = Some("wa".into());
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.diff_scope = DiffScope::Uncommitted;
        let cmp = DiffCompare::uncommitted();

        // First sync subscribes once.
        state.sync_explorer_for_selected();
        assert!(matches!(
            sent.try_recv(),
            Ok(UiCommand::FetchCheckoutStatus { cwd }) if cwd == "/w/a"
        ));
        let epoch = match sent.try_recv() {
            Ok(UiCommand::FetchDiff { cwd, force: false, epoch, .. }) if cwd == "/w/a" => epoch,
            other => panic!("expected FetchDiff for /w/a, got {other:?}"),
        };
        // Redundant sync while live subscription is active sends nothing.
        state.sync_explorer_for_selected();
        assert!(sent.try_recv().is_err());

        // BEGIN arrives with 2 loading files.
        let loading_file = |path: &str| ParsedDiffFile {
            path: path.into(),
            status: Some(ParsedDiffFile::LOADING.into()),
            ..Default::default()
        };
        events
            .send(DaemonEvent::DiffListed {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                files: vec![loading_file("a.rs"), loading_file("b.rs")],
                incremental: false,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.explorer.diff_files[0].is_loading());
        assert!(state.explorer.diff_files[1].is_loading());

        // BODIES arrives for a.rs BEFORE END: a.rs stops loading immediately while b.rs is still loading.
        let hunk = crate::protocol::DiffHunk {
            header: Some("@@ -1 +1 @@".into()),
            old_start: Some(1),
            new_start: Some(1),
            lines: vec![crate::protocol::DiffLine {
                kind: std::borrow::Cow::Borrowed("add"),
                content: "let x = 1;".into(),
                old_line_number: None,
                new_line_number: None,
            }],
        };
        events
            .send(DaemonEvent::DiffBodies {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                updates: vec![("a.rs".into(), vec![hunk])],
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.explorer.diff_files[0].is_loading());
        assert_eq!(state.explorer.diff_files[0].hunks.len(), 1);
        assert!(state.explorer.diff_files[1].is_loading());

        // END marks b.rs omitted (`too_large`) and completes the revision.
        events
            .send(DaemonEvent::DiffFinished {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                omitted: vec!["b.rs".into()],
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.explorer.diff_loaded);
        assert_eq!(state.explorer.diff_files[1].status.as_deref(), Some("too_large"));

        // Incremental BEGIN reuses committed a.rs hunks without marking it loading again.
        events
            .send(DaemonEvent::DiffListed {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                files: vec![
                    ParsedDiffFile {
                        path: "a.rs".into(),
                        status: None,
                        ..Default::default()
                    },
                    loading_file("c.rs"),
                ],
                incremental: true,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.explorer.diff_files[0].is_loading());
        assert_eq!(state.explorer.diff_files[0].hunks.len(), 1);
        assert!(state.explorer.diff_files[1].is_loading());

        // Complete revision so /w/a enters LRU cache, then switch to /w/b and back to /w/a.
        events
            .send(DaemonEvent::DiffFinished {
                cwd: "/w/a".into(),
                compare: cmp,
                epoch,
                omitted: Vec::new(),
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        state.selected_workspace_id = Some("wb".into());
        state.sync_explorer_for_selected();
        assert!(state.explorer.diff_files.is_empty());

        state.selected_workspace_id = Some("wa".into());
        state.sync_explorer_for_selected();
        // Restored from the LRU cache, without an empty loading state.
        assert_eq!(state.explorer.diff_files.len(), 2);
        assert_eq!(state.explorer.diff_files[0].hunks.len(), 1);
    }

    #[test]
    fn default_all_diff_scope_waits_for_checkout_status_and_uses_merge_base() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ws: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "w", "workspaceDirectory": "/w" })).unwrap();
        state.workspaces.insert("w".into(), ws);
        state.selected_workspace_id = Some("w".into());
        state.explorer.active_tab = ExplorerTab::Changes;
        assert_eq!(state.explorer.diff_scope, DiffScope::All);

        // First sync asks daemon for checkout status before subscribing to diff.
        state.sync_explorer_for_selected();
        assert!(matches!(
            sent.try_recv(),
            Ok(UiCommand::FetchCheckoutStatus { cwd }) if cwd == "/w"
        ));
        assert!(sent.try_recv().is_err());
        assert!(!state.explorer.diff_loaded);

        // Once checkout status arrives with comparisonBaseRef, subscribe to merge-base All diff.
        let status = CheckoutStatus {
            cwd: "/w".into(),
            is_git: true,
            current_branch: Some("wip/feature".into()),
            is_dirty: Some(false),
            base_ref: Some("main".into()),
            comparison_base_ref: Some("refs/remotes/origin/main".into()),
            ahead: Some(3),
            behind: Some(0),
        };
        events.send(DaemonEvent::CheckoutStatus(status)).unwrap();
        state.drain_daemon_events(&ctx);

        let expected_all = DiffCompare::all("refs/remotes/origin/main".into());
        let all_epoch = match sent.try_recv() {
            Ok(UiCommand::FetchDiff { cwd, compare, force: false, epoch, .. })
                if cwd == "/w" && compare == expected_all =>
            {
                epoch
            }
            other => panic!("expected All FetchDiff, got {other:?}"),
        };

        // Diff files arrive for All scope.
        events
            .send(DaemonEvent::DiffLoaded {
                cwd: "/w".into(),
                compare: expected_all.clone(),
                epoch: all_epoch,
                files: vec![ParsedDiffFile {
                    path: "branch.rs".into(),
                    additions: 100,
                    deletions: 20,
                    ..Default::default()
                }],
                error: None,
                complete: true,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.explorer.diff_files.len(), 1);
        assert!(state.explorer.diff_loaded);

        // Switching to Uncommitted switches subscription and drops late frames from All.
        state.set_diff_scope(DiffScope::Uncommitted);
        assert!(matches!(
            sent.try_recv(),
            Ok(UiCommand::FetchDiff { cwd, compare, .. })
                if cwd == "/w" && compare == DiffCompare::uncommitted()
        ));
        assert!(state.explorer.diff_files.is_empty());

        events
            .send(DaemonEvent::DiffLoaded {
                cwd: "/w".into(),
                compare: expected_all,
                epoch: all_epoch,
                files: vec![ParsedDiffFile {
                    path: "stale.rs".into(),
                    ..Default::default()
                }],
                error: None,
                complete: true,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.explorer.diff_files.is_empty(), "stale All reply must be dropped");
    }

    #[test]
    fn tp3_diff_chunk_streams_hunks_directly_into_explorer() {
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();
        let v0 = state.explorer.diff_version;
        let patch = b"@@ -1,2 +1,3 @@\n line1\n-old\n+new1\n+new2\n";
        events
            .send(DaemonEvent::DiffChunk {
                path: "src/main.rs".into(),
                hunks: patch.to_vec(),
                done: true,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);

        assert_eq!(state.explorer.diff_files.len(), 1);
        assert_eq!(state.explorer.diff_files[0].path, "src/main.rs");
        assert_eq!(state.explorer.diff_files[0].hunks.len(), 1);
        assert_eq!(state.explorer.diff_files[0].additions, 2);
        assert_eq!(state.explorer.diff_files[0].deletions, 1);
        assert!(!state.explorer.diff_files[0].is_loading());
        assert!(state.explorer.diff_loaded);
        assert!(state.explorer.diff_version > v0);
    }

    fn make_d3_scan_hunk() -> crate::protocol::DiffHunk {
        let mut lines = Vec::with_capacity(72);
        lines.push(crate::protocol::DiffLine {
            kind: std::borrow::Cow::Borrowed("context"),
            content: "static int d3_scan_init(void) {".into(),
            old_line_number: None,
            new_line_number: None,
        });
        lines.push(crate::protocol::DiffLine {
            kind: std::borrow::Cow::Borrowed("remove"),
            content: "    return 0;".into(),
            old_line_number: None,
            new_line_number: None,
        });
        for i in 0..69 {
            lines.push(crate::protocol::DiffLine {
                kind: std::borrow::Cow::Borrowed("add"),
                content: format!("    d3_scan_step({i});"),
                old_line_number: None,
                new_line_number: None,
            });
        }
        lines.push(crate::protocol::DiffLine {
            kind: std::borrow::Cow::Borrowed("context"),
            content: "}".into(),
            old_line_number: None,
            new_line_number: None,
        });
        crate::protocol::DiffHunk {
            header: Some("@@ -10,3 +10,71 @@ static int d3_scan_init(void)".into()),
            old_start: Some(10),
            new_start: Some(10),
            lines,
        }
    }

    #[test]
    fn incremental_diff_after_interrupted_revision_keeps_committed_hunks() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ws: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "wa", "workspaceDirectory": "/w/a" })).unwrap();
        state.workspaces.insert("wa".into(), ws);
        state.selected_workspace_id = Some("wa".into());
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.diff_scope = DiffScope::Uncommitted;
        let cmp = DiffCompare::uncommitted();

        state.sync_explorer_for_selected();
        let _ = sent.try_recv(); // FetchCheckoutStatus
        let epoch = match sent.try_recv() {
            Ok(UiCommand::FetchDiff { epoch, .. }) => epoch,
            other => panic!("expected FetchDiff, got {other:?}"),
        };

        let path = "src/Develop/Units/d3/d3_scan.c";
        // Rev 1 completes with +69 -1 hunks.
        events
            .send(DaemonEvent::DiffListed {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                files: vec![ParsedDiffFile {
                    path: path.into(),
                    status: Some(ParsedDiffFile::LOADING.into()),
                    additions: 69,
                    deletions: 1,
                    ..Default::default()
                }],
                incremental: false,
            })
            .unwrap();
        events
            .send(DaemonEvent::DiffBodies {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                updates: vec![(path.into(), vec![make_d3_scan_hunk()])],
            })
            .unwrap();
        events
            .send(DaemonEvent::DiffFinished {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                omitted: Vec::new(),
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.explorer.diff_files[0].hunks.len(), 1);

        // Rev 2 starts incrementally and marks d3_scan.c as loading, then gets interrupted (no DiffFinished).
        events
            .send(DaemonEvent::DiffListed {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                files: vec![ParsedDiffFile {
                    path: path.into(),
                    status: Some(ParsedDiffFile::LOADING.into()),
                    additions: 69,
                    deletions: 1,
                    ..Default::default()
                }],
                incremental: true,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.explorer.diff_files[0].is_loading());

        // Rev 3 starts incrementally against committed Rev 1 with d3_scan.c unchanged (body = false).
        events
            .send(DaemonEvent::DiffListed {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch,
                files: vec![ParsedDiffFile {
                    path: path.into(),
                    status: None,
                    additions: 69,
                    deletions: 1,
                    ..Default::default()
                }],
                incremental: true,
            })
            .unwrap();
        events
            .send(DaemonEvent::DiffFinished {
                cwd: "/w/a".into(),
                compare: cmp,
                epoch,
                omitted: Vec::new(),
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);

        let file = &state.explorer.diff_files[0];
        assert!(!file.is_loading());
        assert_eq!((file.additions, file.deletions), (69, 1));
        assert_eq!(file.hunks.len(), 1, "must hydrate from committed Rev 1, not interrupted Rev 2");
        assert!(sent.try_recv().is_err(), "no resync needed when committed snapshot matched");
    }

    #[test]
    fn incremental_diff_without_committed_hunks_forces_resync_and_drops_stale_end() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ws: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "wa", "workspaceDirectory": "/w/a" })).unwrap();
        state.workspaces.insert("wa".into(), ws);
        state.selected_workspace_id = Some("wa".into());
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.diff_scope = DiffScope::Uncommitted;
        let cmp = DiffCompare::uncommitted();

        state.sync_explorer_for_selected();
        let _ = sent.try_recv(); // FetchCheckoutStatus
        let epoch1 = match sent.try_recv() {
            Ok(UiCommand::FetchDiff { epoch, .. }) => epoch,
            other => panic!("expected FetchDiff, got {other:?}"),
        };

        let path = "src/Develop/Units/d3/d3_scan.c";
        // Simulate an incremental BEGIN arriving while state has no committed hunks for d3_scan.c.
        events
            .send(DaemonEvent::DiffListed {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch: epoch1,
                files: vec![ParsedDiffFile {
                    path: path.into(),
                    status: None,
                    additions: 69,
                    deletions: 1,
                    ..Default::default()
                }],
                incremental: true,
            })
            .unwrap();
        // Queued END from the old desynced subscription arrives right behind it.
        events
            .send(DaemonEvent::DiffFinished {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch: epoch1,
                omitted: Vec::new(),
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);

        // File stays LOADING (never empty status=None) and forces a full resync on a new epoch.
        assert!(state.explorer.diff_files[0].is_loading());
        assert!(!state.explorer.diff_loaded);
        let epoch2 = match sent.try_recv() {
            Ok(UiCommand::FetchDiff { cwd, force: true, epoch, .. }) if cwd == "/w/a" => epoch,
            other => panic!("expected forced FetchDiff resync, got {other:?}"),
        };
        assert_ne!(epoch2, epoch1);

        // Forced non-incremental stream arrives and hydrates d3_scan.c.
        events
            .send(DaemonEvent::DiffListed {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch: epoch2,
                files: vec![ParsedDiffFile {
                    path: path.into(),
                    status: Some(ParsedDiffFile::LOADING.into()),
                    additions: 69,
                    deletions: 1,
                    ..Default::default()
                }],
                incremental: false,
            })
            .unwrap();
        events
            .send(DaemonEvent::DiffBodies {
                cwd: "/w/a".into(),
                compare: cmp.clone(),
                epoch: epoch2,
                updates: vec![(path.into(), vec![make_d3_scan_hunk()])],
            })
            .unwrap();
        events
            .send(DaemonEvent::DiffFinished {
                cwd: "/w/a".into(),
                compare: cmp,
                epoch: epoch2,
                omitted: Vec::new(),
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);

        let file = &state.explorer.diff_files[0];
        assert!(!file.is_loading());
        assert!(state.explorer.diff_loaded);
        assert_eq!(file.hunks.len(), 1);
    }

    #[test]
    fn switching_to_files_workspace_or_pending_status_releases_diff_subscription() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (_events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ws_a: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "wa", "workspaceDirectory": "/w/a" })).unwrap();
        let ws_b: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "wb", "workspaceDirectory": "/w/b" })).unwrap();
        state.workspaces.insert("wa".into(), ws_a);
        state.workspaces.insert("wb".into(), ws_b);
        state.workspace_panels.insert(
            "/w/b".into(),
            WorkspacePanel {
                tab: ExplorerTab::Files,
                path: String::new(),
                preview: None,
                diff_scope: DiffScope::All,
            },
        );
        state.selected_workspace_id = Some("wa".into());
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.diff_scope = DiffScope::Uncommitted;
        state.sync_explorer_for_selected();
        while sent.try_recv().is_ok() {}

        // Switching to a workspace on Files tab must release /w/a's diff subscription.
        state.selected_workspace_id = Some("wb".into());
        state.sync_explorer_for_selected();
        let cmds: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok()).collect();
        assert!(
            cmds.iter().any(|c| matches!(c, UiCommand::ReleaseDiff)),
            "expected ReleaseDiff when switching to non-Changes workspace, got {cmds:?}"
        );

        // Switching back to /w/a and then changing scope to All without CheckoutStatus must also release.
        state.selected_workspace_id = Some("wa".into());
        state.sync_explorer_for_selected();
        while sent.try_recv().is_ok() {}
        state.set_diff_scope(DiffScope::All);
        let cmds: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok()).collect();
        assert!(
            cmds.iter().any(|c| matches!(c, UiCommand::ReleaseDiff)),
            "expected ReleaseDiff when waiting on CheckoutStatus for All scope, got {cmds:?}"
        );
    }

    #[test]
    fn stale_diff_finished_from_previous_epoch_after_force_refresh_is_dropped() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ws: WorkspaceDescriptor =
            serde_json::from_value(json!({ "id": "wa", "workspaceDirectory": "/w/a" })).unwrap();
        state.workspaces.insert("wa".into(), ws);
        state.selected_workspace_id = Some("wa".into());
        state.explorer.active_tab = ExplorerTab::Changes;
        state.explorer.diff_scope = DiffScope::Uncommitted;
        let cmp = DiffCompare::uncommitted();

        state.sync_explorer_for_selected();
        let _ = sent.try_recv(); // FetchCheckoutStatus
        let epoch1 = match sent.try_recv() {
            Ok(UiCommand::FetchDiff { epoch, .. }) => epoch,
            other => panic!("expected FetchDiff, got {other:?}"),
        };

        // Start a force refresh (e.g. Refresh button or whitespace toggle) while a file is loading.
        state.explorer.diff_files = vec![ParsedDiffFile {
            path: "src/Develop/Units/d3/d3_scan.c".into(),
            status: Some(ParsedDiffFile::LOADING.into()),
            additions: 69,
            deletions: 1,
            ..Default::default()
        }];
        state.explorer.rebuild_diff_index();
        state.refresh_explorer_for_selected();
        while sent.try_recv().is_ok() {}

        // Queued DiffFinished from epoch1 must be ignored so the loading file does not flip to empty.
        events
            .send(DaemonEvent::DiffFinished {
                cwd: "/w/a".into(),
                compare: cmp,
                epoch: epoch1,
                omitted: Vec::new(),
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.explorer.diff_files[0].is_loading());
        assert!(!state.explorer.diff_loaded);
    }

    #[test]
    fn what_the_agent_writes_is_shown_once() {
        let mut tl = AgentTimeline::new("agent");
        tl.fetching = true;
        // Both arrive before the history, which has only the first of them.
        tl.push_live(said(3, "a"));
        tl.push_live(said(4, "b"));
        assert!(tl.rows.is_empty());
        tl.load("agent", page(1, 3, false));
        tl.push_live(said(4, "b"));
        tl.push_live(said(5, "c"));
        tl.push_live(said(5, "c"));
        assert_eq!(texts(&tl), ["1", "2", "3", "bc"]);
    }

    #[test]
    fn older_entries_go_above_and_keep_the_ids_below() {
        let mut tl = AgentTimeline::new("agent");
        tl.load("agent", page(5, 6, false));
        let ids: Vec<_> = tl.rows.iter().map(|row| row.id).collect();
        tl.rows[0].last_height = 40.0;
        // A page nobody waits for belongs to rows that are gone.
        tl.load("agent", page(3, 4, true));
        assert_eq!(texts(&tl), ["5", "6"]);
        tl.fetching_older = true;
        tl.load("agent", page(3, 4, true));
        assert_eq!(texts(&tl), ["3", "4", "5", "6"]);
        assert_eq!(tl.older, Some(at(3)));
        assert_eq!(tl.rows[2..].iter().map(|row| row.id).collect::<Vec<_>>(), ids);
        // Loading it all again changes neither ids nor heights.
        tl.load("agent", page(1, 7, false));
        assert_eq!((tl.rows[4].id, tl.rows[4].last_height), (ids[0], 40.0));
        assert_eq!(tl.older, None);
    }

    #[test]
    fn repeated_todo_and_compaction_updates_share_a_row() {
        let tl = timeline(&[
            json!({"type": "todo", "items": [{"text": "a"}]}),
            json!({"type": "todo", "items": [{"text": "a", "completed": true}, {"text": "b"}]}),
            json!({"type": "compaction", "status": "loading"}),
            json!({"type": "compaction", "status": "completed"}),
        ]);
        assert!(matches!(
            tl.rows.iter().map(|r| &r.kind).collect::<Vec<_>>().as_slice(),
            [
                TimelineRowKind::Todo { items },
                TimelineRowKind::Marker { text, .. },
            ] if items.len() == 2 && text == "Context compacted"
        ));
    }

    #[test]
    fn compactions_mark_the_context_bar_from_live_entries_and_from_the_history() {
        let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let agent = |id: &str, provider: &str, used: u64| -> AgentSnapshot {
            serde_json::from_value(json!({
                "id": id, "provider": provider, "model": "m",
                "lastUsage": {"contextWindowUsedTokens": used, "contextWindowMaxTokens": 272_000}
            }))
            .unwrap()
        };
        let codex = agent("a", "codex", 240_000);
        let claude = agent("b", "claude", 1_000);
        let grok = |used| AgentSnapshot {
            status: "running".into(),
            updated_at: Some("2026-12-28T10:00:00Z".into()),
            ..agent("c", "grok", used)
        };
        let agents = vec![(codex.clone(), None), (claude.clone(), None), (grok(100_000), None)];
        events.send(DaemonEvent::AgentsSnapshot(agents)).unwrap();
        for (status, second) in [("loading", 1), ("completed", 2)] {
            let live = LiveItem::new(
                item(json!({"type": "compaction", "status": status})),
                format!("2026-12-28T10:00:0{second}Z"),
                None,
            );
            events.send(DaemonEvent::TimelineStreamItem { agent_id: "a".into(), live }).unwrap();
        }
        let entry = serde_json::from_value(json!({
            "provider": "claude",
            "item": {"type": "compaction", "status": "completed", "trigger": "auto", "preTokens": 167_000},
            "timestamp": "2026-12-28T10:00:00Z", "seqStart": 1, "seqEnd": 1
        }))
        .unwrap();
        let page = TimelinePage {
            entries: vec![entry],
            is_older: false,
            start: None,
            end: None,
            has_older: false,
        };
        events.send(DaemonEvent::TimelineLoaded { agent_id: "b".into(), page }).unwrap();
        state.drain_daemon_events(&ctx);

        // Unopened agent whose provider doesn't report compaction.
        for used in [200_000, 30_000] {
            events.send(DaemonEvent::AgentUpsert(grok(used), None)).unwrap();
        }
        state.drain_daemon_events(&ctx);

        assert_eq!(compaction::point(&codex), Some(compaction::Point::Seen(240_000)));
        assert_eq!(compaction::point(&claude), Some(compaction::Point::Seen(167_000)));
        assert_eq!(compaction::point(&agent("d", "grok", 1)), Some(compaction::Point::Seen(200_000)));
    }

    #[test]
    fn first_workspace_opens_when_it_arrives_after_an_empty_agent_list() {
        let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let workspaces = |ids: &[&str]| DaemonEvent::WorkspacesSnapshot {
            workspaces: ids
                .iter()
                .map(|id| WorkspaceDescriptor { id: (*id).into(), ..Default::default() })
                .collect(),
            empty_projects: Vec::new(),
        };

        events.send(DaemonEvent::AgentsSnapshot(Vec::new())).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.selected_workspace_id, None);
        events.send(workspaces(&["first"])).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.selected_workspace_id.as_deref(), Some("first"));

        // Only once: a view that was closed since stays closed.
        state.selected_workspace_id = None;
        events.send(workspaces(&["first", "second"])).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.selected_workspace_id, None);
    }

    #[test]
    fn empty_projects_event_preserves_workspace_and_agent_baselines() {
        let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );

        events
            .send(DaemonEvent::WorkspacesSnapshot {
                workspaces: vec![WorkspaceDescriptor {
                    id: "ws-1".into(),
                    name: "Alpha".into(),
                    ..Default::default()
                }],
                empty_projects: vec![ProjectDescriptor {
                    project_id: "stale-empty".into(),
                    ..Default::default()
                }],
            })
            .unwrap();
        events
            .send(DaemonEvent::AgentsSnapshot(vec![(
                AgentSnapshot {
                    id: "ag-1".into(),
                    workspace_id: Some("ws-1".into()),
                    ..Default::default()
                },
                None,
            )]))
            .unwrap();
        state.drain_daemon_events(&ctx);

        events
            .send(DaemonEvent::EmptyProjects(vec![ProjectDescriptor {
                project_id: "new-empty".into(),
                project_display_name: "New Empty".into(),
                ..Default::default()
            }]))
            .unwrap();
        events
            .send(DaemonEvent::WorkspaceUpsert(WorkspaceDescriptor {
                id: "ws-2".into(),
                name: "Beta".into(),
                ..Default::default()
            }))
            .unwrap();
        events
            .send(DaemonEvent::WorkspaceDelta(Box::new(
                crate::turbopaseo::WorkspaceDelta {
                    id: "ws-1".into(),
                    status: Some("idle".into()),
                    ..Default::default()
                },
            )))
            .unwrap();
        state.drain_daemon_events(&ctx);

        assert_eq!(
            state
                .empty_projects
                .iter()
                .map(|p| p.project_id.as_str())
                .collect::<Vec<_>>(),
            vec!["new-empty"]
        );
        assert_eq!(
            state.workspaces.get("ws-1").map(|w| w.name.as_str()),
            Some("Alpha")
        );
        assert_eq!(
            state.workspaces.get("ws-2").map(|w| w.name.as_str()),
            Some("Beta")
        );
        assert_eq!(
            state.agents.get("ag-1").and_then(|a| a.snapshot.workspace_id.as_deref()),
            Some("ws-1")
        );

        events.send(DaemonEvent::EmptyProjects(Vec::new())).unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.empty_projects.is_empty());
        assert!(state.workspaces.contains_key("ws-1"));
        assert!(state.agents.contains_key("ag-1"));
    }

    #[test]
    fn a_closed_tab_stays_closed_when_its_agent_is_missing_from_the_first_list() {
        let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let agent = |id: &str| AgentSnapshot {
            id: id.into(),
            workspace_id: Some("ws".into()),
            ..Default::default()
        };
        state.on_agents = OnAgents::RestoreView;
        state.selected_workspace_id = Some("ws".into());
        state.open_tabs = vec!["listed".into(), "open".into()];
        state.closed_tabs.insert("closed".into());
        events.send(DaemonEvent::AgentsSnapshot(vec![(agent("listed"), None)])).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.workspace_tabs(), ["listed"]);

        for id in ["closed", "open"] {
            events.send(DaemonEvent::AgentUpsert(agent(id), None)).unwrap();
        }
        state.drain_daemon_events(&ctx);
        assert!(state.agents.contains_key("closed"));
        assert_eq!(state.workspace_tabs(), ["listed", "open"], "only the user closes a tab for good");

        for id in ["closed", "open"] {
            events.send(DaemonEvent::AgentRemove(id.into())).unwrap();
            events.send(DaemonEvent::AgentUpsert(agent(id), None)).unwrap();
        }
        state.drain_daemon_events(&ctx);
        assert_eq!(state.workspace_tabs(), ["listed", "open"]);

        state.closed_tabs.extend((0..MAX_CLOSED_TABS).map(|n| format!("gone-{n}")));
        state.load_restored_view();
        assert_eq!(state.closed_tabs, HashSet::from(["closed".to_owned()]), "the marks have a limit");
    }

    #[test]
    fn restored_tab_group_order_survives_agents_arriving_before_workspaces() {
        let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.on_agents = OnAgents::RestoreView;
        state.selected_workspace_id = Some("ws".into());
        let group = state.tab_groups.create_group(Some("a".into()), None);
        state.tab_groups.add_tab("b", &group);
        state.set_workspace_tab_order(vec!["c".into(), "a".into(), "b".into()]);
        let agents = ["a", "b", "c"]
            .into_iter()
            .map(|id| {
                (
                    AgentSnapshot {
                        id: id.into(),
                        workspace_id: Some("ws".into()),
                        ..Default::default()
                    },
                    None,
                )
            })
            .collect();

        events.send(DaemonEvent::AgentsSnapshot(agents)).unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.workspaces.is_empty());

        events
            .send(DaemonEvent::WorkspacesSnapshot {
                workspaces: vec![WorkspaceDescriptor {
                    id: "ws".into(),
                    ..Default::default()
                }],
                empty_projects: Vec::new(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);

        assert_eq!(state.visual_workspace_tabs(), ["c", "a", "b"]);
    }

    #[test]
    fn closing_workspace_tabs_updates_strip_and_selects_neighbour() {
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        state.workspaces.insert(
            "ws1".into(),
            WorkspaceDescriptor {
                id: "ws1".into(),
                name: "App".into(),
                ..Default::default()
            },
        );
        for (i, id) in ["a1", "a2", "a3"].into_iter().enumerate() {
            state.agents.insert(
                id.into(),
                AgentEntry::from_snapshot(
                    AgentSnapshot {
                        id: id.into(),
                        workspace_id: Some("ws1".into()),
                        title: Some(format!("Agent {id}")),
                        created_at: Some(format!("2026-01-01T00:00:0{i}Z")),
                        ..Default::default()
                    },
                    None,
                ),
            );
        }
        state.rebuild_sorted_agents();
        state.rebuild_sorted_workspaces();
        state.select_agent("a2".into());
        assert_eq!(state.workspace_tabs(), ["a1", "a2", "a3"]);

        state.sidebar_filter = " A1 ".into();
        assert_eq!(state.workspace_tab_match_count(), (1, 3));
        assert_eq!(state.displayed_workspace_tabs(), ["a1", "a2", "a3"]);
        state.filter_open_tabs = true;
        assert_eq!(state.displayed_workspace_tabs(), ["a1"]);
        state.close_tabs_to_right("a1");
        assert_eq!(state.workspace_tabs(), ["a1", "a2", "a3"]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("a2"));

        state.sidebar_filter.clear();
        assert_eq!(state.displayed_workspace_tabs(), ["a1", "a2", "a3"]);

        state.close_tab("a2");
        assert_eq!(state.workspace_tabs(), ["a1", "a3"]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("a3"));

        // Re-selecting from sidebar re-opens the closed tab.
        state.select_agent("a2".into());
        assert_eq!(state.workspace_tabs(), ["a1", "a2", "a3"]);

        state.close_tabs_to_right("a1");
        assert_eq!(state.workspace_tabs(), ["a1"]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("a1"));

        state.select_agent("a2".into());
        state.select_agent("a3".into());
        state.close_other_tabs("a2");
        assert_eq!(state.workspace_tabs(), ["a2"]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("a2"));

        state.composer_text = "half a thought".into();
        state.close_tab("a2");
        assert!(state.workspace_tabs().is_empty() && state.selected_agent_id.is_none());
        assert_eq!(state.composer_text, "");
        state.reopen_tabs("ws1".into());
        assert_eq!(state.workspace_tabs(), ["a1", "a2", "a3"]);
        state.select_agent("a2".into());
        assert_eq!(state.composer_text, "half a thought");
    }

    #[test]
    fn bulk_tab_close_keeps_running_tabs_open() {
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        state.workspaces.insert(
            "ws1".into(),
            WorkspaceDescriptor { id: "ws1".into(), name: "w".into(), ..Default::default() },
        );
        for (i, (id, status)) in [("a1", "idle"), ("a2", "running"), ("a3", "idle")].into_iter().enumerate() {
            state.agents.insert(
                id.into(),
                AgentEntry::from_snapshot(
                    AgentSnapshot {
                        id: id.into(),
                        workspace_id: Some("ws1".into()),
                        status: status.into(),
                        created_at: Some(format!("2026-01-01T00:00:0{i}Z")),
                        ..Default::default()
                    },
                    None,
                ),
            );
        }
        state.rebuild_sorted_agents();
        state.rebuild_sorted_workspaces();
        state.select_agent("a1".into());

        state.close_tabs_to_right("a1");
        assert_eq!(state.workspace_tabs(), ["a1", "a2"]);
        assert_eq!(state.toast.as_ref().map(|t| t.0.as_str()), Some("Kept 1 running tab open"));

        state.select_agent("a3".into());
        state.close_other_tabs("a1");
        assert_eq!(state.workspace_tabs(), ["a1", "a2"]);
        assert_eq!(state.toast.as_ref().map(|t| t.0.as_str()), Some("Kept 1 running tab open"));

        let gid = state.create_tab_group(Some("a1".into()), None);
        state.add_tab_to_group("a2", &gid);
        state.close_tab_group(&gid);
        assert_eq!(state.workspace_tabs(), ["a2"]);
        assert_eq!(state.toast.as_ref().map(|t| t.0.as_str()), Some("Kept 1 running tab open"));
    }

    #[test]
    fn closed_tab_reopens_when_agent_is_running_or_starts_running() {
        let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.workspaces.insert(
            "ws".into(),
            WorkspaceDescriptor { id: "ws".into(), name: "w".into(), ..Default::default() },
        );
        state.on_agents = OnAgents::RestoreView;
        state.selected_workspace_id = Some("ws".into());
        state.closed_tabs.insert("was-running".into());
        state.closed_tabs.insert("wakes-up".into());
        state.closed_tabs.insert("swarm".into());

        let snap = |id: &str, status: &str| AgentSnapshot {
            id: id.into(),
            workspace_id: Some("ws".into()),
            status: status.into(),
            ..Default::default()
        };
        events
            .send(DaemonEvent::AgentsSnapshot(vec![
                (snap("was-running", "running"), None),
                (snap("wakes-up", "idle"), None),
                (snap("swarm", "idle"), None),
            ]))
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.workspace_tabs(), ["was-running"]);
        assert!(state.closed_tabs.contains("wakes-up"));
        assert!(state.closed_tabs.contains("swarm"));

        // An idle closed tab that later starts running reopens even on the fast upsert path.
        events.send(DaemonEvent::AgentUpsert(snap("wakes-up", "running"), None)).unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.closed_tabs.contains("wakes-up"));
        assert!(state.workspace_tabs().iter().any(|id| id == "wakes-up"));

        // An idle closed coordinator whose Antigravity swarm subagent starts running also reopens.
        let sub: crate::protocol::ProviderSubagentDescriptor = serde_json::from_value(serde_json::json!({
            "id": "worker-1",
            "parentAgentId": "swarm",
            "status": "running",
            "title": "worker"
        }))
        .unwrap();
        events.send(DaemonEvent::ProviderSubagentUpsert(sub)).unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.closed_tabs.contains("swarm"));
        assert!(state.workspace_tabs().iter().any(|id| id == "swarm"));
    }

    #[test]
    fn agent_created_after_leaving_page_still_opens_tab() {
        let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let ctx = egui::Context::default();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.active_view = ActiveView::Conversation;
        state.creating = true;
        events
            .send(DaemonEvent::AgentCreated {
                agent: AgentSnapshot {
                    id: "created-away".into(),
                    workspace_id: Some("ws".into()),
                    status: "running".into(),
                    ..Default::default()
                },
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.open_tabs.iter().any(|id| id == "created-away"));
        assert!(!state.closed_tabs.contains("created-away"));
    }

    #[test]
    fn budget_updates_warn_and_cancel_only_with_opt_in() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let config = AppConfig {
            budgets: crate::budgets::BudgetSettings { tokens: 1000, ..Default::default() },
            ..Default::default()
        };
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            config,
        );
        state.connection = ConnectionState::Connected(ServerInfo::default());
        let snapshot = AgentSnapshot {
            id: "a".into(),
            title: Some("Budget test".into()),
            status: "running".into(),
            session_metrics: vec![crate::protocol::AgentMetric {
                label: "Total tokens".into(),
                value: "1000".into(),
                tone: None,
            }],
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let cancel_count = |sent: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>| {
            std::iter::from_fn(|| sent.try_recv().ok())
                .filter(|cmd| matches!(cmd, UiCommand::CancelAgent { agent_id } if agent_id == "a"))
                .count()
        };
        events.send(DaemonEvent::AgentUpsert(snapshot.clone(), None)).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(
            state.toast.as_ref().map(|t| t.0.as_str()),
            Some("Token budget reached for Budget test")
        );
        assert_eq!(cancel_count(&mut sent), 0);

        state.config.budgets.stop_running = true;
        state.refresh_agent_budgets();
        assert_eq!(cancel_count(&mut sent), 1);

        events.send(DaemonEvent::AgentUpsert(snapshot, None)).unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(cancel_count(&mut sent), 0);
    }

    #[test]
    fn a_new_status_of_another_agent_concerns_only_its_rows_and_the_tabs() {
        use crate::pane::Changes;
        use crate::turbopaseo::AgentFastDelta;
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();
        let changes = |agent: &AgentSnapshot, state: &mut AppState| {
            state.changes = crate::pane::Changes::default();
            events.send(DaemonEvent::AgentUpsert(agent.clone(), None)).unwrap();
            state.drain_daemon_events(&ctx);
            std::mem::take(&mut state.changes)
        };
        let agent = |id: &str| AgentSnapshot {
            id: id.into(),
            status: "idle".into(),
            workspace_id: Some("ws".into()),
            ..Default::default()
        };
        let (shown, mut other) = (agent("shown"), agent("other"));
        changes(&shown, &mut state);
        changes(&other, &mut state);
        state.select_agent("shown".into());

        other.status = "running".into();
        let mut expected = Changes::default();
        expected.pane(crate::pane::Pane::Tabs);
        expected.listed("other", Some("ws"));
        assert_eq!(changes(&other, &mut state), expected);

        other.title = Some("Another title".into());
        let mut everything = Changes::default();
        everything.everything();
        assert_eq!(changes(&other, &mut state), everything);

        // An update that holds only what changed says the same.
        let mut changes = |delta: AgentFastDelta| {
            events.send(DaemonEvent::AgentFastDelta(delta)).unwrap();
            state.drain_daemon_events(&ctx);
            std::mem::take(&mut state.changes)
        };
        let ends = AgentFastDelta { id: "other".into(), status: Some("idle".into()), ..Default::default() };
        assert_eq!(changes(ends), expected);
        let shown = AgentFastDelta { id: "shown".into(), status: Some("running".into()), ..Default::default() };
        assert_eq!(changes(shown), everything);
    }

    #[test]
    fn an_update_of_a_workspace_that_is_not_open_concerns_only_its_row() {
        use crate::pane::Changes;
        use crate::turbopaseo::WorkspaceFastDelta;
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        for id in ["open", "other"] {
            state.workspaces.insert(id.into(), WorkspaceDescriptor { id: id.into(), ..Default::default() });
        }
        state.selected_workspace_id = Some("open".into());
        let mut row = Changes::default();
        row.listed("other", None);
        let mut everything = Changes::default();
        everything.everything();
        for (id, expected) in [("open", &everything), ("other", &row), ("new", &everything)] {
            state.changes = Changes::default();
            let delta = WorkspaceFastDelta { id: id.into(), status: Some("running".into()), ..Default::default() };
            events.send(DaemonEvent::WorkspaceFastDelta(delta)).unwrap();
            state.drain_daemon_events(&egui::Context::default());
            assert_eq!(state.changes, *expected, "the workspace {id}");
        }
    }

    #[test]
    fn what_no_panel_shows_changes_none() {
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let frame = crate::protocol::TerminalFrame::Output(b"text".to_vec());
        for event in [
            DaemonEvent::HistoryRead { agent_id: "a".into(), read: None },
            DaemonEvent::TerminalFrame { generation: 0, frame },
        ] {
            events.send(event).unwrap();
            state.drain_daemon_events(&egui::Context::default());
            assert_eq!(state.changes, crate::pane::Changes::default());
        }
    }

    #[test]
    fn a_loaded_history_concerns_only_what_shows_it() {
        use crate::pane::{Changes, Pane};
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();
        for id in ["shown", "other"] {
            let agent = AgentSnapshot { id: id.into(), status: "idle".into(), ..Default::default() };
            events.send(DaemonEvent::AgentUpsert(agent, None)).unwrap();
        }
        state.drain_daemon_events(&ctx);
        state.select_agent("shown".into());
        for (id, panes) in [("shown", &[Pane::Composer, Pane::Explorer, Pane::Tabs][..]), ("other", &[])] {
            for event in [
                DaemonEvent::TimelineLoaded { agent_id: id.into(), page: TimelinePage::default() },
                DaemonEvent::TimelineFailed { agent_id: id.into(), reason: "a test".into() },
            ] {
                state.changes = Changes::default();
                events.send(event).unwrap();
                state.drain_daemon_events(&ctx);
                let mut expected = Changes::default();
                expected.rows(id, 0);
                panes.iter().for_each(|pane| expected.pane(*pane));
                assert_eq!(state.changes, expected, "the history of {id}");
            }
        }
    }

    #[test]
    fn a_workspace_adds_up_what_its_agents_wait_for() {
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let ctx = egui::Context::default();
        let agent = |id: &str, more: serde_json::Value| -> AgentSnapshot {
            let mut agent = serde_json::json!({ "id": id, "status": "idle", "workspaceId": "ws" });
            agent.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            serde_json::from_value(agent).expect("an agent")
        };
        let waits_after = |state: &mut AppState, event: DaemonEvent| {
            events.send(event).unwrap();
            state.drain_daemon_events(&ctx);
            let kept = state.workspace_waiting_on("ws");
            state.rebuild_sorted_agents();
            assert_eq!(kept, state.workspace_waiting_on("ws"), "an update and a rebuild agree");
            kept
        };
        let upsert = |agent: AgentSnapshot| DaemonEvent::AgentUpsert(agent, None);

        assert_eq!(state.workspace_waiting_on("ws"), 0);
        assert_eq!(waits_after(&mut state, upsert(agent("a", serde_json::json!({ "waitingOn": 3 })))), 3);
        // An older daemon reports no more than background tasks, of which only the running ones count.
        let tasks = serde_json::json!({ "backgroundWork": { "count": 5, "runningCount": 1 } });
        assert_eq!(waits_after(&mut state, upsert(agent("b", tasks))), 4);
        // Its agents can be known before the workspace is, and change until then.
        assert_eq!(waits_after(&mut state, upsert(agent("a", serde_json::json!({ "waitingOn": 6 })))), 7);
        assert_eq!(waits_after(&mut state, upsert(agent("a", serde_json::json!({ "waitingOn": 3 })))), 4);
        let ws = serde_json::json!({ "id": "ws", "name": "harbour", "workspaceDirectory": "/tmp/repo" });
        let ws = serde_json::from_value(ws).expect("a workspace");
        assert_eq!(waits_after(&mut state, DaemonEvent::WorkspaceUpsert(ws)), 4);
        // The daemon's own number includes the tasks.
        let both = serde_json::json!({ "waitingOn": 2, "backgroundWork": { "count": 2 } });
        assert_eq!(waits_after(&mut state, upsert(agent("b", both))), 5);
        let delta = crate::turbopaseo::AgentFastDelta { id: "a".into(), waiting_on: Some(1), ..Default::default() };
        assert_eq!(waits_after(&mut state, DaemonEvent::AgentFastDelta(delta)), 3);
        // A background agent reports to its creator, a subagent counts like any other agent.
        let hidden = serde_json::json!({ "waitingOn": 9, "background": true });
        assert_eq!(waits_after(&mut state, upsert(agent("c", hidden))), 3);
        let child = serde_json::json!({ "waitingOn": 4, "labels": { "paseo.parent-agent-id": "a" } });
        assert_eq!(waits_after(&mut state, upsert(agent("d", child))), 7);
        let other = serde_json::json!({ "waitingOn": 8, "workspaceId": "elsewhere" });
        assert_eq!(waits_after(&mut state, upsert(agent("e", other))), 7);
        for id in ["a", "b", "d"] {
            waits_after(&mut state, upsert(agent(id, serde_json::json!({ "waitingOn": 0 }))));
        }
        assert_eq!(state.workspace_waiting_on("ws"), 0);
    }

    #[test]
    fn a_refused_message_returns_to_the_composer() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(crate::protocol::ServerInfo::default());
        let first_id = state.client_msg_seq;
        assert!(first_id > 1_700_000_000_000_000, "IDs must not start over with the app");
        for id in ["a1", "a2"] {
            let snap = crate::protocol::AgentSnapshot { id: id.into(), ..Default::default() };
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        let mut answer = |state: &mut AppState, error: Option<&str>| {
            let id = std::iter::from_fn(|| sent.try_recv().ok())
                .find_map(|cmd| match cmd {
                    UiCommand::SendMessage { client_message_id, .. } => Some(client_message_id),
                    _ => None,
                })
                .expect("a message was sent");
            let error = error.map(ToOwned::to_owned);
            events.send(DaemonEvent::MessageAnswered { client_message_id: id, queued: false, error }).unwrap();
            state.drain_daemon_events(&egui::Context::default());
        };

        state.select_agent("a1".into());
        state.open_provider_subagent("a1".into(), "s1".into());
        state.composer_text = "one".into();
        state.send_composer_message();
        assert_eq!(state.viewing_provider_subagent, None, "the message is in view");
        state.composer_text = "two".into();
        answer(&mut state, Some("busy"));
        assert_eq!(state.composer_text, "one\n\ntwo");
        assert_eq!(texts(&state.timelines["a1"]), [""; 0], "a refused message is not in the conversation");
        assert_eq!(state.toast.as_ref().map(|t| t.0.as_str()), Some("Message not sent: busy"));

        state.send_composer_message();
        answer(&mut state, None);
        assert_eq!(state.composer_text, "");

        state.composer_text = "three".into();
        state.send_composer_message();
        state.select_agent("a2".into());
        answer(&mut state, Some("busy"));
        assert_eq!(state.composer_text, "");
        state.select_agent("a1".into());
        assert_eq!(state.composer_text, "three");
        assert!(state.unanswered.is_empty());
    }

    #[test]
    fn transient_disconnect_keeps_sees_processes_stable() {
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let local_host = std::fs::read_to_string("/proc/sys/kernel/hostname")
            .unwrap_or_default()
            .trim()
            .to_owned();
        let ctx = egui::Context::default();
        events
            .send(DaemonEvent::Connected(ServerInfo {
                hostname: local_host,
                ..Default::default()
            }))
            .unwrap();
        state.drain_daemon_events(&ctx);
        let connected = state.sees_processes();
        events
            .send(DaemonEvent::Disconnected {
                reason: "transient".into(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.sees_processes(), connected);
        events
            .send(DaemonEvent::Connecting {
                url: "ws://127.0.0.1:6767/ws".into(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.sees_processes(), connected);
        state.clear_host_state();
        assert!(!state.sees_processes());
    }

    #[test]
    fn staged_provider_switch_dispatches_and_recovers_pre_and_post_commit() {
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(ServerInfo {
            features: crate::protocol::ServerFeatures {
                provider_switching: true,
                agent_message_queue: true,
                ..Default::default()
            },
            ..Default::default()
        });
        state.providers.push(ProviderSnapshotEntry {
            provider: "codex".into(),
            default_mode_id: Some("auto".into()),
            ..Default::default()
        });
        let snap = crate::protocol::AgentSnapshot {
            id: "a1".into(),
            provider: "claude".into(),
            status: "idle".into(),
            ..Default::default()
        };
        state.agents.insert("a1".into(), AgentEntry::from_snapshot(snap, None));
        state.select_agent("a1".into());
        let ctx = egui::Context::default();

        // Staging current provider is a no-op; staging a different one saves target defaults.
        state.stage_provider_switch("a1", "claude".into());
        assert!(!state.staged_switches.contains_key("a1"));
        state.stage_provider_switch("a1", "codex".into());
        assert_eq!(state.staged_switches["a1"].mode_id.as_deref(), Some("auto"));

        // Sending emits SwitchProvider and clears the staged draft until answered.
        let next_switch = |sent: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>| {
            std::iter::from_fn(|| sent.try_recv().ok())
                .find_map(|cmd| match cmd {
                    UiCommand::SwitchProvider(p) => Some(p),
                    _ => None,
                })
                .expect("expected SwitchProvider")
        };
        state.composer_text = "continue".into();
        state.send_composer_message();
        assert!(!state.staged_switches.contains_key("a1"));
        let p1 = next_switch(&mut sent);
        assert_eq!(p1.provider, "codex");
        assert_eq!(p1.mode_id.as_deref(), Some("auto"));
        assert!(!p1.queue_if_running);
        let msg_id = p1.client_message_id;

        // Pre-commit rejection restores both draft text and staged switch.
        events
            .send(DaemonEvent::ProviderSwitchAnswered {
                client_message_id: msg_id,
                queued: false,
                committed: false,
                error: Some("offline".into()),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.composer_text, "continue");
        assert_eq!(state.staged_switches["a1"].provider, "codex");
        assert_eq!(state.agents["a1"].snapshot.status, "idle");
        assert!(state.running_agent_ids.is_empty());

        // Immediate imperative switch (local <-> cloud) sends no prompt and rolls back on failure.
        state.connection = ConnectionState::Connected(ServerInfo {
            features: crate::protocol::ServerFeatures {
                provider_switching: true,
                imperative_provider_switch: true,
                agent_message_queue: true,
                ..Default::default()
            },
            ..Default::default()
        });
        state.stage_provider_switch("a1", "claude-cloud".into());
        state
            .staged_switches
            .get_mut("a1")
            .unwrap()
            .provider_options
            .insert("account".into(), serde_json::json!("acct-2"));
        state.switch_provider_now("a1");
        assert!(!state.staged_switches.contains_key("a1"));
        let imm = next_switch(&mut sent);
        assert_eq!(imm.provider, "claude-cloud");
        assert_eq!(imm.provider_options.get("account"), Some(&serde_json::json!("acct-2")));
        assert!(imm.text.is_none());
        events
            .send(DaemonEvent::ProviderSwitchAnswered {
                client_message_id: imm.client_message_id,
                queued: false,
                committed: false,
                error: Some("no cloud account".into()),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.staged_switches["a1"].provider, "claude-cloud");
        assert_eq!(state.agents["a1"].snapshot.provider, "claude");
        state.stage_provider_switch("a1", "codex".into());

        // Post-commit rejection while running queues, updates agent, and does not re-stage.
        state.agents.get_mut("a1").unwrap().snapshot.status = "running".into();
        state.send_composer_message();
        let p2 = next_switch(&mut sent);
        assert!(p2.queue_if_running);
        let msg_id2 = p2.client_message_id;
        events
            .send(DaemonEvent::AgentUpsert(
                crate::protocol::AgentSnapshot {
                    id: "a1".into(),
                    provider: "codex".into(),
                    status: "error".into(),
                    ..Default::default()
                },
                None,
            ))
            .unwrap();
        events
            .send(DaemonEvent::ProviderSwitchAnswered {
                client_message_id: msg_id2,
                queued: false,
                committed: true,
                error: Some("rate limit".into()),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.agents["a1"].snapshot.provider, "codex");
        assert!(!state.staged_switches.contains_key("a1"));
        assert_eq!(state.composer_text, "continue");
        assert!(state.unanswered.is_empty());
    }

    #[test]
    fn create_new_agent_forwards_thinking_and_valid_subscription_account() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (_events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(Default::default());
        state.subscriptions.providers.insert("claude".into(), "claude".into());
        state.subscriptions.accounts.push(crate::plugins::SubscriptionAccount {
            id: "work".into(),
            family: "claude".into(),
            label: "Work".into(),
            ..Default::default()
        });
        state.subscriptions.accounts.push(crate::plugins::SubscriptionAccount {
            id: "off".into(),
            family: "claude".into(),
            label: "Disabled".into(),
            disabled: true,
            ..Default::default()
        });
        state.new_workspace = NewWorkspaceDraft {
            provider: "claude".into(),
            cwd: "/repo".into(),
            thinking_option_id: Some("high".into()),
            subscription_account_id: Some("work".into()),
            prompt: "hello".into(),
            ..Default::default()
        };
        state.create_new_agent(&ctx);
        let first = match sent.try_recv().unwrap() {
            UiCommand::CreateWorkspace(ws) => ws.agent.expect("initial agent"),
            other => panic!("expected CreateWorkspace, got {other:?}"),
        };
        assert_eq!(first.thinking_option_id.as_deref(), Some("high"));
        assert_eq!(first.subscription_account_id.as_deref(), Some("work"));

        // Disabled account is filtered out, and existing workspace_id emits CreateAgent.
        let workspace = json!({ "id": "wks_existing", "name": "Old", "workspaceDirectory": "/repo" });
        let workspace = serde_json::from_value(workspace).expect("workspace");
        state.workspaces.insert("wks_existing".into(), workspace);
        state.creating = false;
        state.new_workspace.workspace_id = Some("wks_existing".into());
        state.new_workspace.subscription_account_id = Some("off".into());
        state.create_new_agent(&ctx);
        let second = match sent.try_recv().unwrap() {
            UiCommand::CreateAgent(p) => p,
            other => panic!("expected CreateAgent, got {other:?}"),
        };
        assert_eq!(second.subscription_account_id, None);
        assert_eq!(second.workspace_id.as_deref(), Some("wks_existing"));
    }

    #[test]
    fn a_codex_draft_sends_the_daybreak_switch_only_after_it_was_used() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (_events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://elsewhere.invalid/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        // Another computer, so its login files are not looked at.
        let info = ServerInfo { hostname: "elsewhere.invalid".into(), ..Default::default() };
        state.connection = ConnectionState::Connected(info);
        let plugin = json!({ "id": "paseo-daybreak", "name": "Daybreak", "path": "/p", "enabled": true, "status": "running" });
        state.plugins = vec![serde_json::from_value(plugin).unwrap()];
        let mut created = |state: &mut AppState, provider: &str, daybreak| {
            state.creating = false;
            state.new_workspace =
                NewWorkspaceDraft { provider: provider.into(), cwd: "/repo".into(), daybreak, prompt: "hi".into(), ..Default::default() };
            state.create_new_agent(&ctx);
            loop {
                if let UiCommand::CreateWorkspace(made) = sent.try_recv().expect("a workspace") {
                    return made.agent.expect("an agent").daybreak;
                }
            }
        };
        assert_eq!(created(&mut state, "codex", None), None);
        assert_eq!(created(&mut state, "codex", Some(false)), Some(false));
        assert_eq!(created(&mut state, "claude", Some(false)), None);
        state.plugins.clear();
        assert_eq!(created(&mut state, "codex", Some(false)), None);
    }

    #[test]
    fn a_workspace_keeps_its_message_until_the_agent_has_it() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(Default::default());
        state.active_view = ActiveView::NewWorkspace;
        state.new_workspace = NewWorkspaceDraft {
            provider: "claude".into(),
            cwd: "/repo".into(),
            placement: WorkspacePlacement::NoProject,
            prompt: "/shot this".into(),
            ..Default::default()
        };
        state.aliases.aliases.insert("shot".into(), "Describe {args}".into());
        let image = egui::ColorImage::new([1, 1], vec![egui::Color32::BLUE]);
        let pasted = crate::clipboard::pasted_image_from_color_image(1, &image).unwrap();
        let data = pasted.base64_png.clone();
        state.paste_images([pasted]);
        let mut answer = |state: &mut AppState, event| {
            state.create_new_agent(&ctx);
            assert!(state.creating);
            state.create_new_agent(&ctx);
            let asked = sent.try_recv().expect("a request");
            assert!(sent.try_recv().is_err(), "a second Enter asks once");
            events.send(event).unwrap();
            state.focus_composer = false;
            state.drain_daemon_events(&ctx);
            assert!(!state.creating);
            asked
        };

        let asked = answer(&mut state, DaemonEvent::CreateFailed("no space".into()));
        let UiCommand::CreateWorkspace(params) = asked else {
            panic!("expected CreateWorkspace, got {asked:?}");
        };
        // The old folder of a draft must not tie a workspace without a project to it.
        assert!(matches!(params.source, WorkspaceSource::ManagedDirectory));
        let request = crate::protocol::build_workspace_create("first", &params);
        let request: serde_json::Value = serde_json::from_str(&request).unwrap();
        let agent = &request["message"]["agent"];
        assert_eq!(agent["initialPrompt"], "Describe this");
        assert_eq!(agent["images"], json!([{ "data": data, "mimeType": "image/png" }]));
        assert_eq!(params.agent.expect("an agent").cwd, "");
        assert_eq!(state.new_workspace.prompt, "/shot this");
        assert_eq!(state.new_workspace_images[0].base64_png, data);
        assert!(state.focus_composer);

        let workspace = json!({ "id": "w", "name": "New", "workspaceDirectory": "/work/w" });
        let workspace = serde_json::from_value(workspace).expect("workspace");
        let error = Some("not signed in".into());
        answer(&mut state, DaemonEvent::WorkspaceCreated { workspace, agent: None, error });
        assert_eq!(state.starts_agent_in(), Some("w"));
        assert_eq!(state.new_workspace.prompt, "/shot this");
        assert_eq!(state.new_workspace_images.len(), 1);

        let snap = crate::protocol::AgentSnapshot { id: "a".into(), ..Default::default() };
        let asked = answer(&mut state, DaemonEvent::AgentCreated { agent: snap, error: None });
        assert!(matches!(asked, UiCommand::CreateAgent(params)
            if params.cwd == "/work/w" && params.images[0].0 == data));
        assert_eq!(state.selected_agent_id.as_deref(), Some("a"));
        assert_eq!(state.new_workspace.prompt, "");
        assert!(state.new_workspace_images.is_empty());
        assert!(state.pasted_images.is_empty());
    }

    #[test]
    fn an_agent_has_the_name_of_its_project_however_it_arrives() {
        let ctx = egui::Context::default();
        let (cmd_tx, _sent) = tokio::sync::mpsc::unbounded_channel();
        let (tx, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let snap = |id: &str| crate::protocol::AgentSnapshot { id: id.into(), cwd: "/work/app".into(), ..Default::default() };
        let project = ProjectDescriptor {
            project_id: "p".into(),
            project_display_name: "me/app".into(),
            project_root_path: "/work/app".into(),
            ..Default::default()
        };
        tx.send(DaemonEvent::ArchivedAgentsListed { list: vec![(snap("old"), None)], is_last: true }).unwrap();
        tx.send(DaemonEvent::ProjectsListed(vec![project])).unwrap();
        tx.send(DaemonEvent::AgentUpsert(snap("told"), None)).unwrap();
        tx.send(DaemonEvent::AgentCreated { agent: snap("made"), error: None }).unwrap();
        state.drain_daemon_events(&ctx);
        for entry in [&state.agents["told"], &state.agents["made"], &state.graph.archived["old"]] {
            assert_eq!(entry.project_label, "me/app", "{}", entry.snapshot.id);
        }
    }

    #[test]
    fn a_refused_first_message_moves_with_its_image_into_the_new_chat() {
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        state.select_agent("previous".into());
        state.composer_text = "previous draft".into();
        state.open_new_agent_in_workspace(None);
        state.new_workspace.prompt = "describe this".into();
        let image = egui::ColorImage::new([1, 1], vec![egui::Color32::BLUE]);
        state.paste_images([crate::clipboard::pasted_image_from_color_image(1, &image).unwrap()]);
        let agent = AgentSnapshot { id: "new".into(), ..Default::default() };
        let id = state.accept_new_agent(agent, Some("refused".into()));
        state.select_agent(id);
        assert_eq!(state.composer_text, "describe this");
        assert_eq!(state.pasted_images.len(), 1);
        assert!(state.new_workspace.prompt.is_empty());
        assert!(state.new_workspace_images.is_empty());
        state.select_agent("previous".into());
        assert_eq!(state.composer_text, "previous draft");
        assert!(state.pasted_images.is_empty());
    }

    #[test]
    fn yolo_mode_warns_first_then_auto_approves_permissions_without_touching_questions() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.on_agents = OnAgents::Nothing;
        let req = |id: &str, kind: &str| -> crate::protocol::AgentPermissionRequest {
            serde_json::from_value(json!({
                "id": id,
                "kind": kind,
                "name": if kind == "question" { "AskUserQuestion" } else { "Bash" },
            }))
            .unwrap()
        };
        let snap = crate::protocol::AgentSnapshot {
            id: "a1".into(),
            pending_permissions: Some(vec![req("pending-tool", "tool"), req("pending-q", "question")]),
            ..Default::default()
        };
        state.agents.insert("a1".into(), AgentEntry::from_snapshot(snap, None));

        let take_responses = |sent: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>| {
            std::iter::from_fn(|| sent.try_recv().ok())
                .filter_map(|cmd| match cmd {
                    UiCommand::RespondPermission { agent_id, request_id, answer } => {
                        Some((agent_id, request_id, answer))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        // Toggling on opens a warning without enabling immediately.
        state.request_toggle_yolo_mode();
        assert!(state.yolo_confirm_open);
        assert!(!state.yolo_mode);
        assert_eq!(state.pending_approvable_permission_count(), 1);
        assert!(take_responses(&mut sent).is_empty());

        // Confirming enables YOLO mode and approves pending approvals only.
        state.enable_yolo_mode();
        assert!(!state.yolo_confirm_open);
        assert!(state.yolo_mode);
        let responses = take_responses(&mut sent);
        assert_eq!(responses.len(), 1);
        assert!(matches!(
            &responses[0],
            (agent_id, request_id, PermissionAnswer::Allow { .. })
            if agent_id == "a1" && request_id == "pending-tool"
        ));
        let kept: Vec<&str> = state.agents["a1"]
            .snapshot
            .pending_permissions
            .as_deref()
            .unwrap()
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(kept, vec!["pending-q"]);

        // Re-sending a snapshot with the in-flight request neither re-sends nor re-shows it.
        events
            .send(DaemonEvent::AgentUpsert(
                crate::protocol::AgentSnapshot {
                    id: "a1".into(),
                    pending_permissions: Some(vec![req("pending-tool", "tool"), req("pending-q", "question")]),
                    ..Default::default()
                },
                None,
            ))
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(take_responses(&mut sent).is_empty());
        assert_eq!(state.agents["a1"].snapshot.pending_permissions.as_deref().unwrap().len(), 1);

        // Live permission requests are approved immediately; live questions still wait.
        events
            .send(DaemonEvent::PermissionRequested { agent_id: "a1".into(), request: req("live-tool", "tool") })
            .unwrap();
        events
            .send(DaemonEvent::PermissionRequested { agent_id: "a1".into(), request: req("live-q", "question") })
            .unwrap();
        state.drain_daemon_events(&ctx);
        let responses = take_responses(&mut sent);
        assert_eq!(responses.len(), 1);
        assert!(matches!(
            &responses[0],
            (agent_id, request_id, PermissionAnswer::Allow { .. })
            if agent_id == "a1" && request_id == "live-tool"
        ));
        let kept: Vec<&str> = state.agents["a1"]
            .snapshot
            .pending_permissions
            .as_deref()
            .unwrap()
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(kept, vec!["pending-q", "live-q"]);

        // An agent in a sandbox asks for what is outside of it, which is not for YOLO mode to answer.
        let mut case = crate::bug_reports::Case::default();
        let run = case.run.insert(crate::bug_reports::Run::of("kept-in"));
        run.confined = true;
        state.bug_reports = crate::bug_reports::BugReports::with(vec![case], Vec::new(), Vec::new());
        let snap = crate::protocol::AgentSnapshot {
            id: "kept-in".into(),
            pending_permissions: Some(vec![req("outside", "tool")]),
            ..Default::default()
        };
        events.send(DaemonEvent::AgentUpsert(snap, None)).unwrap();
        events
            .send(DaemonEvent::PermissionRequested { agent_id: "kept-in".into(), request: req("outside-2", "tool") })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(take_responses(&mut sent).is_empty());
        assert_eq!(state.agents["kept-in"].snapshot.pending_permissions.as_deref().unwrap().len(), 2);
        assert_eq!(state.pending_approvable_permission_count(), 0);

        // Toggling off disables immediately without a dialog and stops auto-approval.
        state.request_toggle_yolo_mode();
        assert!(!state.yolo_mode);
        assert!(!state.yolo_confirm_open);
        events
            .send(DaemonEvent::PermissionRequested { agent_id: "a1".into(), request: req("after-off", "tool") })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(take_responses(&mut sent).is_empty());
        assert!(
            state.agents["a1"]
                .snapshot
                .pending_permissions
                .as_deref()
                .unwrap()
                .iter()
                .any(|p| p.id == "after-off")
        );
    }

    #[test]
    fn broadcast_sends_same_message_to_multiple_tabs_at_once() {
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        state.client = Some(DaemonClientHandle {
            cmd_tx,
            event_rx,
        });
        state.connection = ConnectionState::Connected(ServerInfo::default());
        for id in ["a1", "a2", "a3"] {
            let snap = AgentSnapshot {
                id: id.into(),
                provider: "claude".into(),
                status: "idle".into(),
                title: Some(format!("Agent {id}")),
                ..Default::default()
            };
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.select_agent("a1".into());
        state.select_agent("a2".into());
        state.select_agent("a3".into());

        // Group a1 and a3, then broadcast to the group.
        let gid = state.create_tab_group(Some("a1".into()), Some("Review".into()));
        state.add_tab_to_group("a3", &gid);
        state.broadcast_to_group(&gid);
        assert!(state.broadcast.active);
        assert_eq!(state.broadcast_valid_targets(), vec!["a1", "a3"]);

        // One pick on its own does not take the message away from the tab on screen.
        state.set_broadcast_targets(vec!["a3".into()]);
        assert!(state.broadcast_valid_targets().is_empty());
        state.start_broadcast(vec!["a3".into()], "tab");
        assert!(!state.broadcast.active);
        state.broadcast_to_group(&gid);

        // Drain subscribe/fetch commands before sending.
        while cmd_rx.try_recv().is_ok() {}

        state.composer_text = "Run the tests".into();
        state.send_composer_message();
        assert!(state.composer_text.is_empty());

        let mut sent_messages: Vec<(String, String, String)> = Vec::new();
        while let Ok(cmd) = cmd_rx.try_recv() {
            if let UiCommand::SendMessage {
                agent_id,
                text,
                client_message_id,
                ..
            } = cmd
            {
                sent_messages.push((agent_id, text, client_message_id));
            }
        }
        assert_eq!(sent_messages.len(), 2);
        assert_eq!(sent_messages[0].0, "a1");
        assert_eq!(sent_messages[0].1, "Run the tests");
        assert_eq!(sent_messages[1].0, "a3");
        assert_eq!(sent_messages[1].1, "Run the tests");
        assert_ne!(sent_messages[0].2, sent_messages[1].2);
        assert_eq!(state.agents["a1"].snapshot.status, "running");
        assert_eq!(state.agents["a2"].snapshot.status, "idle");
        assert_eq!(state.agents["a3"].snapshot.status, "running");
    }

    #[test]
    fn split_panes_and_tab_grouping_sync_selection_and_cleanup() {
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        for id in ["a1", "a2", "a3"] {
            let snap = AgentSnapshot {
                id: id.into(),
                provider: "claude".into(),
                workspace_id: Some("ws1".into()),
                title: Some(format!("Agent {id}")),
                ..Default::default()
            };
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.select_agent("a1".into());
        state.select_agent("a2".into());
        state.select_agent("a3".into());
        state.select_agent("a1".into());

        // Grouping a1 and a3 puts them adjacent in visual tab order.
        let gid = state.create_tab_group(Some("a1".into()), Some("Pair".into()));
        state.add_tab_to_group("a3", &gid);
        let visual = state.visual_workspace_tabs();
        let p1 = visual.iter().position(|id| id == "a1").unwrap();
        let p3 = visual.iter().position(|id| id == "a3").unwrap();
        assert_eq!(p1 + 1, p3);

        // Collapsing then selecting a grouped tab expands the group.
        state.toggle_tab_group_collapsed(&gid);
        assert!(state.tab_groups.get(&gid).unwrap().collapsed);
        state.select_agent("a3".into());
        assert!(!state.tab_groups.get(&gid).unwrap().collapsed);

        // Split horizontally, then vertically, then cycle focus and close panes.
        state.split_active(SplitAxis::Horizontal, None);
        assert!(state.is_split());
        assert_eq!(state.split_visible_agents().len(), 2);

        state.split_active(SplitAxis::Vertical, None);
        assert_eq!(state.split_visible_agents().len(), 3);

        let before_sel = state.selected_agent_id.clone();
        state.focus_next_split_pane(1);
        assert_ne!(state.selected_agent_id, before_sel);

        // Closing a tab shown in a split pane removes that pane cleanly.
        let closing = state.selected_agent_id.clone().unwrap();
        state.close_tab(&closing);
        assert!(state.is_split());
        assert_eq!(state.split_visible_agents().len(), 2);

        state.unsplit_all(None);
        assert!(!state.is_split());
        assert!(state.selected_agent_id.is_some());
    }

    #[test]
    fn a_dropped_tab_is_on_screen_once() {
        let text = fastframe_text::detect();
        let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, None, AppConfig::default());
        for id in ["a1", "a2", "a3"] {
            let snap = AgentSnapshot { id: id.into(), workspace_id: Some("ws1".into()), ..Default::default() };
            state.agents.insert(id.into(), AgentEntry::from_snapshot(snap, None));
        }
        state.rebuild_sorted_agents();
        state.select_agent("a1".into());
        let shown = |state: &AppState| {
            let mut agents = state.split_visible_agents();
            agents.sort();
            agents
        };

        // The tab in view leaves room for the next one.
        state.drop_tab_into_split("a1".into(), None, SplitDropZone::Bottom);
        assert_eq!(shown(&state), ["a1", "a2"]);
        assert_eq!(state.selected_agent_id.as_deref(), Some("a1"));
        let layout = state.split_layout.as_ref().expect("a split");
        let (first, second) = (layout.pane_for_agent("a1").unwrap(), layout.pane_for_agent("a2").unwrap());

        // One from another pane moves here.
        state.drop_tab_into_split("a1".into(), Some(second), SplitDropZone::Left);
        assert_eq!(shown(&state), ["a1", "a2"]);

        // One from this pane splits it.
        let here = state.split_layout.as_ref().and_then(|layout| layout.pane_for_agent("a1")).unwrap_or(first);
        state.drop_tab_into_split("a1".into(), Some(here), SplitDropZone::Right);
        assert_eq!(shown(&state), ["a1", "a2", "a3"]);
    }

    #[test]
    fn switching_hosts_clears_yolo_authority_and_deduplication() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
        let (events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://host-a/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.on_agents = OnAgents::Nothing;
        let req = |id: &str| -> crate::protocol::AgentPermissionRequest {
            serde_json::from_value(json!({ "id": id, "kind": "tool", "name": "Bash" })).unwrap()
        };
        let take_responses = |sent: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>| {
            std::iter::from_fn(|| sent.try_recv().ok())
                .filter(|cmd| matches!(cmd, UiCommand::RespondPermission { .. }))
                .count()
        };

        state.agents.insert(
            "a1".into(),
            AgentEntry::from_snapshot(
                crate::protocol::AgentSnapshot {
                    id: "a1".into(),
                    pending_permissions: Some(vec![req("req-1")]),
                    ..Default::default()
                },
                None,
            ),
        );
        state.enable_yolo_mode();
        assert!(state.yolo_mode);
        assert_eq!(take_responses(&mut sent), 1);

        // Switching hosts clears YOLO authority, pending confirm dialog, and deduplication keys.
        state.yolo_confirm_open = true;
        state.clear_host_state();
        assert!(!state.yolo_mode);
        assert!(!state.yolo_confirm_open);

        // A request with the same agent/request ID on the new host must wait for approval,
        // and must not be silently skipped by stale deduplication if YOLO is later re-enabled.
        events
            .send(DaemonEvent::AgentUpsert(
                crate::protocol::AgentSnapshot {
                    id: "a1".into(),
                    pending_permissions: Some(vec![req("req-1")]),
                    ..Default::default()
                },
                None,
            ))
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(take_responses(&mut sent), 0);
        assert_eq!(state.agents["a1"].snapshot.pending_permissions.as_deref().unwrap().len(), 1);

        state.enable_yolo_mode();
        assert_eq!(take_responses(&mut sent), 1);
    }

    #[test]
    fn prepared_cached_timeline_installs_cleanly_and_noop_reconciles() {
        let mut tl = AgentTimeline::new("agent-c");
        tl.fetching = true;
        tl.fetching_since = Some(Instant::now());
        // Simulate an unconfirmed optimistic user message sent before cache hit arrives.
        tl.push_row(
            "2026-12-28T10:00:05Z",
            TimelineRowKind::User {
                text: "pending".into(),
                images: Vec::new(),
                sent: Some("c1".into()),
            },
            None,
        );

        let initial = page(1, 3, false);
        let prepared = AgentTimeline::build_prepared("agent-c", initial.clone());
        assert!(tl.apply_cached("agent-c", prepared));
        assert!(tl.loaded);
        assert!(tl.fetching, "cache hit must keep in-flight daemon fetch active");
        assert_eq!(texts(&tl), ["1", "2", "3", "pending"]);

        // A second stale cache hit must not overwrite already-loaded data.
        let stale = AgentTimeline::build_prepared("agent-c", page(1, 1, false));
        assert!(!tl.apply_cached("agent-c", stale));
        assert_eq!(texts(&tl), ["1", "2", "3", "pending"]);

        // Reconciling with an identical daemon page after sent rows are cleared preserves heights
        // via the zero-churn no-op path.
        let mut tl2 = AgentTimeline::new("agent-d");
        let prepared2 = AgentTimeline::build_prepared("agent-d", initial.clone());
        assert!(tl2.apply_cached("agent-d", prepared2));
        tl2.rows[0].last_height = 123.5;
        tl2.fetching = true;
        tl2.load("agent-d", initial);
        assert!(!tl2.fetching);
        assert_eq!(tl2.rows[0].last_height, 123.5);
        assert_eq!(texts(&tl2), ["1", "2", "3"]);
    }

    /// The daemon names a message itself when the client sends no id.
    #[test]
    fn the_first_message_of_a_new_agent_is_shown_once() {
        let mut wrong = Vec::new();
        for in_workspace in [true, false] {
            for history_first in [true, false] {
                let ctx = egui::Context::default();
                let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
                let (events, event_rx) = crossbeam_channel::unbounded();
                let mut state = AppState::new(
                    String::new(),
                    None,
                    ThemeKind::PaseoDark,
                    fastframe_text::detect(),
                    Some(DaemonClientHandle { cmd_tx, event_rx }),
                    AppConfig::default(),
                );
                state.connection = ConnectionState::Connected(crate::protocol::ServerInfo::default());
                state.active_view = ActiveView::NewWorkspace;
                state.new_workspace.cwd = "/work/demo".into();
                let workspace = crate::protocol::WorkspaceDescriptor {
                    id: "w".into(),
                    workspace_directory: Some("/work/demo".into()),
                    ..Default::default()
                };
                state.workspaces.insert("w".into(), workspace);
                state.new_workspace.workspace_id = in_workspace.then(|| "w".to_owned());
                state.new_workspace.prompt = "zen mode button is gone".into();
                state.create_new_agent(&ctx);
                let params = std::iter::from_fn(|| sent.try_recv().ok())
                    .find_map(|command| match command {
                        UiCommand::CreateAgent(params) => Some(params),
                        UiCommand::CreateWorkspace(params) => params.agent,
                        _ => None,
                    })
                    .expect("a request for the agent");
                let id = params.client_message_id.unwrap_or_else(|| "picked by the daemon".into());

                let mut history = page(1, 1, false);
                history.entries[0].item = TimelineItem::UserMessage {
                    text: "zen mode button is gone".into(),
                    message_id: Some("of the provider".into()),
                    client_message_id: Some(id),
                    images: Vec::new(),
                };
                let snapshot = || AgentSnapshot { id: "new".into(), cwd: "/work/demo".into(), ..Default::default() };
                let created = DaemonEvent::AgentCreated { agent: snapshot(), error: None };
                let loaded = DaemonEvent::TimelineLoaded { agent_id: "new".into(), page: history };
                let order = if history_first { [loaded, created] } else { [created, loaded] };
                events.send(DaemonEvent::AgentUpsert(snapshot(), None)).unwrap();
                if history_first {
                    state.timelines.insert("new".into(), AgentTimeline::new("new"));
                }
                for event in order {
                    events.send(event).unwrap();
                    state.drain_daemon_events(&ctx);
                }
                let shown = texts(&state.timelines["new"]);
                if shown != ["zen mode button is gone"] {
                    wrong.push((in_workspace, history_first, shown));
                }
            }
        }
        assert!(wrong.is_empty(), "(in a workspace, history first, rows): {wrong:?}");
    }

    #[test]
    fn new_chat_pasted_image_stays_previewable_through_creation_and_reload() {
        let ctx = egui::Context::default();
        let (cmd_tx, _cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.connection = ConnectionState::Connected(crate::protocol::ServerInfo::default());
        state.active_view = ActiveView::NewWorkspace;
        state.new_workspace.cwd = "/work/demo".into();
        state.new_workspace.prompt = "Check this screenshot".into();

        let color_img = egui::ColorImage::new([4, 3], vec![egui::Color32::from_rgb(10, 20, 30); 12]);
        let pasted = crate::clipboard::pasted_image_from_color_image(1, &color_img).unwrap();
        let expected_bytes = Arc::clone(&pasted.png_bytes);
        state.paste_images([pasted]);
        assert_eq!(state.new_workspace_images.len(), 1);

        state.create_new_agent(&ctx);
        assert!(state.creating);

        let snap = crate::protocol::AgentSnapshot {
            id: "agent-new".into(),
            cwd: "/work/demo".into(),
            ..Default::default()
        };
        event_tx
            .send(DaemonEvent::AgentCreated {
                agent: snap,
                error: None,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);

        // Optimistic initial row has full in-memory image bytes immediately.
        let tl = state.timelines.get("agent-new").expect("seeded timeline");
        assert_eq!(tl.rows.len(), 1);
        match &tl.rows[0].kind {
            TimelineRowKind::User { text, images, .. } => {
                assert_eq!(text, "Check this screenshot");
                assert_eq!(images.len(), 1);
                assert_eq!(images[0].width, 4);
                assert_eq!(images[0].height, 3);
                assert!(Arc::ptr_eq(images[0].bytes.as_ref().unwrap(), &expected_bytes));
            }
            other => panic!("expected user row, got {other:?}"),
        }

        // Daemon page without images (e.g. older TP3 daemon) must not wipe out the preview bytes.
        let legacy_page = TimelinePage {
            entries: vec![crate::protocol::TimelineEntryPayload {
                provider: "claude".into(),
                item: TimelineItem::UserMessage {
                    text: "Check this screenshot".into(),
                    message_id: Some("m-1".into()),
                    client_message_id: None,
                    images: Vec::new(),
                },
                turn_id: Some("t-1".into()),
                timestamp: "2026-12-29T04:00:00Z".into(),
                seq_start: 1,
                seq_end: 1,
                turn_metrics: Vec::new(),
            }],
            is_older: false,
            start: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
            end: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
            has_older: false,
        };
        event_tx
            .send(DaemonEvent::TimelineLoaded {
                agent_id: "agent-new".into(),
                page: legacy_page,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        match &state.timelines["agent-new"].rows[0].kind {
            TimelineRowKind::User { images, sent, .. } => {
                assert!(sent.is_none());
                assert_eq!(images.len(), 1);
                assert!(images[0].bytes.is_some());
            }
            other => panic!("expected user row, got {other:?}"),
        }

        // Daemon page with canonical UploadedImage metadata preserves bytes and records the path.
        let canonical_page = TimelinePage {
            entries: vec![crate::protocol::TimelineEntryPayload {
                provider: "claude".into(),
                item: TimelineItem::UserMessage {
                    text: "Check this screenshot".into(),
                    message_id: Some("m-1".into()),
                    client_message_id: None,
                    images: vec![UploadedImage {
                        id: "upload_123".into(),
                        file_name: "image.png".into(),
                        mime_type: "image/png".into(),
                        size: expected_bytes.len() as u64,
                        path: "/home/user/.paseo/uploads/upload_123/image.png".into(),
                    }],
                },
                turn_id: Some("t-1".into()),
                timestamp: "2026-12-29T04:00:00Z".into(),
                seq_start: 1,
                seq_end: 1,
                turn_metrics: Vec::new(),
            }],
            is_older: false,
            start: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
            end: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
            has_older: false,
        };
        event_tx
            .send(DaemonEvent::TimelineLoaded {
                agent_id: "agent-new".into(),
                page: canonical_page,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        match &state.timelines["agent-new"].rows[0].kind {
            TimelineRowKind::User { images, .. } => {
                assert_eq!(images.len(), 1);
                assert_eq!(images[0].id, "upload_123");
                assert_eq!(images[0].path, "/home/user/.paseo/uploads/upload_123/image.png");
                assert!(images[0].bytes.is_some());
            }
            other => panic!("expected user row, got {other:?}"),
        }
    }

    #[test]
    fn dropping_files_in_new_chat_attaches_to_new_workspace() {
        let dir = std::env::temp_dir().join(format!(
            "tpui-drop-new-chat-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let note_path = dir.join("notes.txt");
        std::fs::write(&note_path, "hello").unwrap();

        let img_path = dir.join("pic.png");
        let color_img = egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]);
        let pasted = crate::clipboard::pasted_image_from_color_image(1, &color_img).unwrap();
        std::fs::write(&img_path, &pasted.png_bytes).unwrap();

        let mut state = AppState::new(
            String::new(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            AppConfig::default(),
        );
        state.active_view = ActiveView::NewWorkspace;
        state.handle_dropped_paths(&[img_path.clone(), note_path.clone()]);

        assert_eq!(state.active_view, ActiveView::NewWorkspace);
        assert_eq!(state.new_workspace_images.len(), 1);
        assert!(state.pasted_images.is_empty());
        assert!(state.new_workspace.prompt.contains(&format!("@{}", note_path.display())));
        assert!(state.composer_text.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_of_the_agents_folder_is_mentioned_by_its_path_there() {
        let text = fastframe_text::detect();
        let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, None, AppConfig::default());
        let agent = serde_json::json!({ "id": "a", "title": "a", "status": "idle", "cwd": "/repo" });
        let agent = AgentEntry::from_snapshot(serde_json::from_value(agent).expect("agent"), None);
        state.agents.insert("a".into(), agent);
        state.selected_agent_id = Some("a".into());
        state.handle_dropped_paths(&["/repo/docs/plan.md".into(), "/elsewhere/plan.md".into()]);
        assert_eq!(state.composer_text, "@docs/plan.md @/elsewhere/plan.md ");
    }

    #[test]
    fn grok_provider_is_named_grok_build() {
        assert_eq!(provider_label("grok"), "Grok Build");
        assert_eq!(provider_label("grok-cloud"), "Grok Build Cloud");
        assert_eq!(provider_label("microagent"), "Microagent");
        assert_eq!(provider_entry_name("grok", Some("Grok")), "Grok Build");
        assert_eq!(provider_entry_name("grok", Some("Grok CLI")), "Grok Build");
        assert_eq!(provider_entry_name("grok", Some("Grok Work")), "Grok Work");
        assert_eq!(provider_entry_name("grok-cloud", Some("Grok Cloud")), "Grok Build Cloud");
        assert_eq!(provider_entry_name("grok-cloud", Some("Grok Build Cloud")), "Grok Build Cloud");
    }

    #[test]
    fn mid_token_agent_message_does_not_split_streamed_assistant_table() {
        let mut tl = AgentTimeline::new("a");
        tl.loaded = true;
        let part1 = "| `/home/maci/Projects/ad5m-decomp` | `e19eca64` | resume `AppClient::getUserInfo` (`0x001";
        let part2 = "bbebc`) |\n| `/home/maci/Desktop/holiday-archive` | `fb0d55cb` | done |";

        let chunk1 = LiveItem {
            item: TimelineItem::AssistantMessage {
                text: part1.into(),
                message_id: Some("msg-1".into()),
            },
            timestamp: "2026-12-29T10:00:01Z".into(),
            at: None,
            turn_id: Some("turn-1".into()),
            turn_metrics: Vec::new(),
        };
        tl.push_live(chunk1);

        let agent_msg = LiveItem {
            item: TimelineItem::ToolCall {
                call_id: "paseo-agent-message:steer-1".into(),
                name: "agent_message".into(),
                mcp: None,
                status: "completed".into(),
                error: None,
                detail: None,
                metadata: None,
            },
            timestamp: "2026-12-29T10:00:02Z".into(),
            at: None,
            turn_id: Some("turn-1".into()),
            turn_metrics: Vec::new(),
        };
        tl.push_live(agent_msg);

        let chunk2 = LiveItem {
            item: TimelineItem::AssistantMessage {
                text: part2.into(),
                message_id: Some("msg-1".into()),
            },
            timestamp: "2026-12-29T10:00:03Z".into(),
            at: None,
            turn_id: Some("turn-1".into()),
            turn_metrics: Vec::new(),
        };
        // Retained row cache must be invalidated from the merged assistant row (index 0).
        assert_eq!(tl.first_changed_by(&chunk2), Some(0));
        tl.push_live(chunk2);

        assert_eq!(tl.rows.len(), 2);
        match &tl.rows[0].kind {
            TimelineRowKind::Assistant { md, message_id } => {
                assert_eq!(message_id.as_deref(), Some("msg-1"));
                assert_eq!(md.source, format!("{part1}{part2}"));
            }
            other => panic!("expected unbroken assistant row at 0, got {other:?}"),
        }
        assert!(matches!(
            &tl.rows[1].kind,
            TimelineRowKind::ToolCall { call_id, .. } if call_id == "paseo-agent-message:steer-1"
        ));

        // A distinct assistant reply after the agent message stays a separate row.
        let reply2 = LiveItem {
            item: TimelineItem::AssistantMessage {
                text: "Second reply".into(),
                message_id: Some("msg-2".into()),
            },
            timestamp: "2026-12-29T10:00:04Z".into(),
            at: None,
            turn_id: Some("turn-1".into()),
            turn_metrics: Vec::new(),
        };
        tl.push_live(reply2);
        assert_eq!(tl.rows.len(), 3);

        // A regular model tool call is never crossed even with the same message ID.
        let model_tool = LiveItem {
            item: TimelineItem::ToolCall {
                call_id: "call-1".into(),
                name: "bash".into(),
                mcp: None,
                status: "completed".into(),
                error: None,
                detail: None,
                metadata: None,
            },
            timestamp: "2026-12-29T10:00:05Z".into(),
            at: None,
            turn_id: Some("turn-1".into()),
            turn_metrics: Vec::new(),
        };
        tl.push_live(model_tool);
        let after_tool = LiveItem {
            item: TimelineItem::AssistantMessage {
                text: "After tool".into(),
                message_id: Some("msg-2".into()),
            },
            timestamp: "2026-12-29T10:00:06Z".into(),
            at: None,
            turn_id: Some("turn-1".into()),
            turn_metrics: Vec::new(),
        };
        tl.push_live(after_tool);
        assert_eq!(tl.rows.len(), 5);
    }

    #[test]
    fn agent_quiet_secs_reports_silence_only_for_running_agents() {
        let mut state = AppState::new(
            "http://127.0.0.1:6767".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::TextRendering::default(),
            None,
            AppConfig::default(),
        );
        let mut snap = AgentSnapshot {
            id: "a1".into(),
            provider: "antigravity".into(),
            status: "running".into(),
            updated_at: Some("2026-12-29T10:00:00Z".into()),
            ..Default::default()
        };
        let t0 = parse_iso_secs("2026-12-29T10:00:00Z").unwrap();
        state.agents.insert("a1".into(), AgentEntry::from_snapshot(snap.clone(), None));

        // 5 minutes silent with no newer timeline events -> 300s.
        assert_eq!(state.agent_quiet_secs("a1", t0 + 300), Some(300));

        // Newer timeline chunk resets silence to 60s.
        let mut tl = AgentTimeline::new("a1");
        tl.push_item(
            TimelineItem::AssistantMessage { text: "working".into(), message_id: None },
            "2026-12-29T10:04:00Z",
            Some(1),
        );
        state.timelines.insert("a1".into(), tl);
        assert_eq!(state.agent_quiet_secs("a1", t0 + 300), Some(60));

        // Idle agent -> None.
        snap.status = "idle".into();
        state.agents.insert("a1".into(), AgentEntry::from_snapshot(snap, None));
        assert_eq!(state.agent_quiet_secs("a1", t0 + 300), None);
    }

    #[test]
    fn control_requests_revert_optimistic_state_on_error_and_timeout_without_clobbering_newer_pick() {
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "http://127.0.0.1:6767".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::TextRendering::default(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let snap = AgentSnapshot {
            id: "a1".into(),
            provider: "antigravity".into(),
            status: "idle".into(),
            model: Some("model-a".into()),
            current_mode_id: Some("default".into()),
            thinking_option_id: Some("medium".into()),
            effective_thinking_option_id: Some("medium".into()),
            ..Default::default()
        };
        state.agents.insert("a1".into(), AgentEntry::from_snapshot(snap, None));

        // 1. Rejection reverts optimistic model change and shows error toast.
        state.request_set_model("a1", Some("model-b".into()));
        assert_eq!(state.agents["a1"].snapshot.model.as_deref(), Some("model-b"));
        let req_id = match cmd_rx.try_recv().unwrap() {
            UiCommand::SetModel { request_id, .. } => request_id,
            other => panic!("expected SetModel, got {other:?}"),
        };
        state.finish_control_request(&req_id, Some("session/load timed out".into()), None);
        assert_eq!(state.agents["a1"].snapshot.model.as_deref(), Some("model-a"));
        assert!(
            state.toast.as_ref().is_some_and(|(msg, _)| msg.contains("Failed to change model")),
            "expected failure toast, got {:?}",
            state.toast
        );

        // 2. Client-side timeout reverts optimistic mode change.
        state.request_set_mode("a1", "plan".into());
        assert_eq!(state.agents["a1"].snapshot.current_mode_id.as_deref(), Some("plan"));
        let _ = cmd_rx.try_recv().unwrap();
        assert!(state.expire_timed_out_control_requests(Instant::now() + CONTROL_REQUEST_TIMEOUT).is_none());
        assert_eq!(state.agents["a1"].snapshot.current_mode_id.as_deref(), Some("default"));
        assert!(
            state
                .toast
                .as_ref()
                .is_some_and(|(msg, _)| msg.contains("daemon did not respond in time")),
            "expected timeout toast, got {:?}",
            state.toast
        );

        // 3. A late failure for an older selection must NOT overwrite a newer user selection.
        state.request_set_model("a1", Some("model-b".into()));
        let first_req = match cmd_rx.try_recv().unwrap() {
            UiCommand::SetModel { request_id, .. } => request_id,
            other => panic!("expected SetModel, got {other:?}"),
        };
        state.request_set_model("a1", Some("model-c".into()));
        let _second_req = cmd_rx.try_recv().unwrap();
        state.finish_control_request(&first_req, Some("stale timeout".into()), None);
        assert_eq!(state.agents["a1"].snapshot.model.as_deref(), Some("model-c"));
    }

    #[test]
    fn daemon_hot_reload_reconnect_preserves_drafts_tabs_and_refreshes_timelines() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::TextRendering::default(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        state.open_tabs = vec!["a1".into(), "a2".into()];
        state.selected_agent_id = Some("a1".into());
        state.composer_text = "unsent active draft".into();
        state.drafts.insert(
            "a2".into(),
            ComposerDraft { text: "unsent background draft".into(), images: Vec::new() },
        );

        // Simulate disconnect during daemon worker hot-reload, then reconnect.
        event_tx
            .send(DaemonEvent::Disconnected { reason: "daemon restarting".into() })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.composer_text, "unsent active draft");
        assert_eq!(state.drafts["a2"].text, "unsent background draft");
        assert_eq!(state.open_tabs, vec!["a1", "a2"]);

        let mut info = ServerInfo::default();
        info.server_id = "srv-handover".into();
        info.hostname = "localhost".into();
        info.features.agents_survive_restart = true;
        info.features.terminals_survive_restart = true;
        event_tx.send(DaemonEvent::Connected(info)).unwrap();
        state.drain_daemon_events(&ctx);

        assert_eq!(state.composer_text, "unsent active draft");
        assert_eq!(state.drafts["a2"].text, "unsent background draft");
        assert_eq!(state.open_tabs, vec!["a1", "a2"]);
        let mut fetched_a1 = false;
        let mut subscribed = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                UiCommand::FetchTimeline { agent_id, .. } if agent_id == "a1" => fetched_a1 = true,
                UiCommand::SubscribeTimelines { agent_ids }
                    if agent_ids.contains(&"a1".to_owned()) && agent_ids.contains(&"a2".to_owned()) =>
                {
                    subscribed = true;
                }
                _ => {}
            }
        }
        assert!(subscribed, "reconnect must re-subscribe open tabs");
        assert!(fetched_a1, "reconnect must refresh the selected agent timeline");
    }

    fn atomicity_harness() -> (
        AppState,
        tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
        crossbeam_channel::Sender<DaemonEvent>,
    ) {
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::TextRendering::default(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        (state, cmd_rx, event_tx)
    }

    fn atomicity_agent(id: &str, ws_id: Option<&str>) -> AgentSnapshot {
        AgentSnapshot {
            id: id.into(),
            workspace_id: ws_id.map(str::to_owned),
            provider: "claude".into(),
            status: "idle".into(),
            ..AgentSnapshot::default()
        }
    }

    fn atomicity_workspace(id: &str, name: &str) -> WorkspaceDescriptor {
        WorkspaceDescriptor {
            id: id.into(),
            name: name.into(),
            ..WorkspaceDescriptor::default()
        }
    }

    #[test]
    fn atomicity_permission_rollback_double_submit_and_yolo_disconnect_recovery() {
        let ctx = egui::Context::default();
        let (mut state, mut cmd_rx, event_tx) = atomicity_harness();
        state.connection = ConnectionState::Connected(ServerInfo::default());
        let perm: AgentPermissionRequest = serde_json::from_value(serde_json::json!({
            "id": "perm-1",
            "kind": "tool",
            "title": "Run bash",
            "description": "ls"
        }))
        .unwrap();
        let mut agent = atomicity_agent("a1", Some("ws1"));
        agent.pending_permissions = Some(vec![perm.clone()]);
        let entry = state.agent_entry(agent, None);
        state.agents.insert("a1".into(), entry);

        // First click dismisses card and sends one RespondPermission; rapid second click is ignored.
        let allow = PermissionAnswer::Allow { action_id: None, updated_input: None };
        state.respond_permission("a1", "perm-1", allow.clone());
        state.respond_permission("a1", "perm-1", allow);
        assert!(state.agents["a1"].snapshot.pending_permissions.as_ref().unwrap().is_empty());
        let mut sent = 0;
        while let Ok(cmd) = cmd_rx.try_recv() {
            if matches!(cmd, UiCommand::RespondPermission { .. }) {
                sent += 1;
            }
        }
        assert_eq!(sent, 1, "double-submit must be blocked while in flight");

        // Failure restores the permission card cleanly.
        event_tx
            .send(DaemonEvent::PermissionRespondFailed {
                agent_id: "a1".into(),
                request_id: "perm-1".into(),
                error: "connection dropped".into(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(
            state.agents["a1"].snapshot.pending_permissions.as_ref().unwrap().len(),
            1,
            "failed permission response must restore the card"
        );

        // YOLO mode: disconnect must clear yolo_approved so reconnect re-approves a still-pending card.
        state.yolo_mode = true;
        state.yolo_approved.insert(("a1".into(), "perm-1".into()));
        event_tx
            .send(DaemonEvent::Disconnected { reason: "drop".into() })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.yolo_approved.is_empty(), "disconnect must clear yolo_approved");

        state.connection = ConnectionState::Connected(ServerInfo::default());
        let mut snap = atomicity_agent("a1", Some("ws1"));
        snap.pending_permissions = Some(vec![perm]);
        event_tx.send(DaemonEvent::AgentUpsert(snap, None)).unwrap();
        state.drain_daemon_events(&ctx);
        let mut resent = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            if matches!(cmd, UiCommand::RespondPermission { ref request_id, .. } if request_id == "perm-1") {
                resent = true;
            }
        }
        assert!(resent, "YOLO must re-send approval after reconnect rather than hiding the card");
    }

    #[test]
    fn atomicity_workspace_pin_archive_cancel_and_control_double_failure_rollbacks() {
        let ctx = egui::Context::default();
        let (mut state, mut cmd_rx, event_tx) = atomicity_harness();
        state.connection = ConnectionState::Connected(ServerInfo::default());
        state.workspaces.insert("ws1".into(), atomicity_workspace("ws1", "One"));
        let mut agent = atomicity_agent("a1", Some("ws1"));
        agent.provider = "claude".into();
        agent.model = Some("m1".into());
        let entry = state.agent_entry(agent, None);
        state.agents.insert("a1".into(), entry);
        state.open_tabs.push("a1".into());
        state.selected_workspace_id = Some("ws1".into());
        state.selected_agent_id = Some("a1".into());

        // 1. Workspace pin rollback on failure.
        state.toggle_workspace_pin("ws1".into());
        assert!(state.workspace_is_pinned("ws1"));
        event_tx
            .send(DaemonEvent::WorkspacePinFailed {
                workspace_id: "ws1".into(),
                pinned: true,
                error: "disk full".into(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.workspace_is_pinned("ws1"), "failed pin must revert");

        // 2. Chained control double-failure (m1 -> m2 -> m3) must revert to confirmed m1, not m2,
        //    and must carry expected_provider.
        state.request_set_model("a1", Some("m2".into()));
        state.request_set_model("a1", Some("m3".into()));
        let mut ids = Vec::new();
        while let Ok(cmd) = cmd_rx.try_recv() {
            if let UiCommand::SetModel { request_id, expected_provider, .. } = cmd {
                assert_eq!(expected_provider.as_deref(), Some("claude"));
                ids.push(request_id);
            }
        }
        assert_eq!(ids.len(), 2);
        for req_id in ids {
            event_tx
                .send(DaemonEvent::AgentControlAnswered {
                    request_id: req_id,
                    error: Some("rejected".into()),
                    notice: None,
                })
                .unwrap();
        }
        state.drain_daemon_events(&ctx);
        assert_eq!(
            state.agents["a1"].snapshot.model.as_deref(),
            Some("m1"),
            "double-failure must revert to daemon-confirmed m1, never unconfirmed m2"
        );

        // 3. Failed CancelAgent reopens a closed tab that was in cancelling_closed_tabs.
        state.closed_tabs.insert("a1".into());
        state.open_tabs.retain(|id| id != "a1");
        state.cancelling_closed_tabs.insert("a1".into());
        event_tx
            .send(DaemonEvent::CancelAgentFailed {
                agent_id: "a1".into(),
                error: "cannot stop".into(),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(!state.closed_tabs.contains("a1"));
        assert!(state.open_tabs.contains(&"a1".to_owned()));

        // 4. Failed workspace archive restores workspace, agents, and tabs cleanly.
        state.archive_workspace("ws1".into(), false);
        assert!(!state.workspaces.contains_key("ws1"));
        assert!(!state.agents.contains_key("a1"));
        event_tx
            .send(DaemonEvent::Answered {
                ask: crate::ask::Ask::ArchiveWorkspace {
                    workspace_id: "ws1".into(),
                    force: false,
                },
                output: Err("uncommitted changes".into()),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert!(state.workspaces.contains_key("ws1"), "failed archive must restore workspace");
        assert!(state.agents.contains_key("a1"), "failed archive must restore agents");
        assert!(state.open_tabs.contains(&"a1".to_owned()), "failed archive must restore open tabs");
    }

    #[test]
    fn atomicity_edit_withdrawn_targets_named_agent_and_schedule_late_reply_preserves_new_editor() {
        let ctx = egui::Context::default();
        let (mut state, _cmd_rx, event_tx) = atomicity_harness();
        state.connection = ConnectionState::Connected(ServerInfo::default());
        let e1 = state.agent_entry(atomicity_agent("a1", None), None);
        let e2 = state.agent_entry(atomicity_agent("a2", None), None);
        state.agents.insert("a1".into(), e1);
        state.agents.insert("a2".into(), e2);
        state.selected_agent_id = Some("a2".into());
        state.composer_text = "agent 2 draft".into();

        // Withdrawing a queued message belonging to a1 while a2 is selected must land in a1's draft.
        event_tx
            .send(DaemonEvent::Answered {
                ask: crate::ask::Ask::WithdrawQueued {
                    agent_id: "a1".into(),
                    message_id: "q1".into(),
                    edit: true,
                    fallback_text: Some("queued for a1".into()),
                },
                output: Ok(serde_json::json!({
                    "withdrawn": true,
                    "item": { "text": "queued for a1" }
                })),
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_eq!(state.composer_text, "agent 2 draft", "a2 composer must stay untouched");
        assert_eq!(state.drafts["a1"].text, "queued for a1", "a1 draft must receive withdrawn text");

        // Late ScheduleSaved reply must NOT close a newly opened schedule editor.
        state.schedules.saving_seq = Some(1);
        state.schedules.editor = Some(ScheduleDraft {
            name: "New unsaved schedule".into(),
            save_seq: 0,
            ..ScheduleDraft::default()
        });
        let summary: crate::protocol::ScheduleSummary = serde_json::from_value(serde_json::json!({
            "id": "s-old",
            "prompt": "old",
            "cadence": { "type": "every", "everyMs": 3600000 },
            "target": { "type": "new-agent", "config": { "cwd": "/tmp", "provider": "claude" } }
        }))
        .unwrap();
        event_tx.send(DaemonEvent::ScheduleSaved(Ok(summary))).unwrap();
        state.drain_daemon_events(&ctx);
        assert!(
            state.schedules.editor.is_some(),
            "late reply for save_seq 1 must not close newly opened editor (save_seq 0)"
        );
    }

    #[test]
    fn atomicity_send_prompt_to_agent_does_not_broadcast_and_clear_host_state_clears_pending() {
        let (mut state, mut cmd_rx, _event_tx) = atomicity_harness();
        state.connection = ConnectionState::Connected(ServerInfo::default());
        let e1 = state.agent_entry(atomicity_agent("a1", None), None);
        let e2 = state.agent_entry(atomicity_agent("a2", None), None);
        state.agents.insert("a1".into(), e1);
        state.agents.insert("a2".into(), e2);
        state.open_tabs = vec!["a1".into(), "a2".into()];
        state.broadcast.active = true;
        state.broadcast.targets = vec!["a1".into(), "a2".into()];

        state.send_prompt_to_agent("a1".into(), "only for a1".into());
        let mut recipients = Vec::new();
        while let Ok(cmd) = cmd_rx.try_recv() {
            if let UiCommand::SendMessage { agent_id, .. } = cmd {
                recipients.push(agent_id);
            }
        }
        assert_eq!(recipients, vec!["a1"], "single-agent prompt must never fan out to broadcast targets");

        // clear_host_state must clear all host-scoped pending maps.
        state.toast_undo = Some("ws-old".into());
        state.daemon_db_compact.in_flight = true;
        state.clear_host_state();
        assert!(state.unanswered.is_empty());
        assert!(state.toast_undo.is_none());
        assert!(!state.daemon_db_compact.in_flight);
    }

    #[test]
    fn local_terminal_drop_inserts_escaped_path_instantly_and_remote_drop_uploads() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (_event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut local_state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::TextRendering::default(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        local_state.handle_dropped_paths_for_target(
            &[std::path::PathBuf::from("/tmp/my file.txt")],
            Some("term-local".into()),
        );
        let mut local_inputs = Vec::new();
        while let Ok(cmd) = cmd_rx.try_recv() {
            if let UiCommand::SendTerminalInput { terminal_id, data } = cmd {
                local_inputs.push((terminal_id, data));
            }
        }
        assert_eq!(local_inputs, vec![("term-local".into(), "'/tmp/my file.txt'".into())]);

        // Remote host with feature enabled uploads via UploadFile and inserts remote path on reply.
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut remote_state = AppState::new(
            "ws://192.168.1.50:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::TextRendering::default(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            AppConfig::default(),
        );
        let mut info = ServerInfo::default();
        info.server_id = "remote-1".into();
        info.features.uploaded_image_attachments = true;
        remote_state.connection = ConnectionState::Connected(info);

        remote_state.handle_dropped_paths_for_target(
            &[std::path::PathBuf::from("/Users/maci/report.pdf")],
            Some("term-remote".into()),
        );
        let upload_id = match cmd_rx.try_recv().expect("UploadFile command") {
            UiCommand::UploadFile { upload_id, target, source } => {
                assert_eq!(
                    target,
                    crate::client::UploadTarget::Terminal {
                        terminal_id: "term-remote".into()
                    }
                );
                assert!(matches!(source, crate::client::UploadSource::Path(_)));
                upload_id
            }
            other => panic!("expected UploadFile, got {other:?}"),
        };

        event_tx
            .send(DaemonEvent::FileUploadFinished {
                upload_id,
                target: crate::client::UploadTarget::Terminal {
                    terminal_id: "term-remote".into(),
                },
                result: Ok(crate::protocol::UploadedFileAttachment {
                    id: "upload_1".into(),
                    file_name: "report.pdf".into(),
                    mime_type: "application/pdf".into(),
                    size: 128,
                    path: "/home/remote/.paseo/uploads/upload_1/my report.pdf".into(),
                }),
            })
            .unwrap();
        remote_state.drain_daemon_events(&ctx);
        match cmd_rx.try_recv().expect("SendTerminalInput after upload") {
            UiCommand::SendTerminalInput { terminal_id, data } => {
                assert_eq!(terminal_id, "term-remote");
                assert_eq!(data, "'/home/remote/.paseo/uploads/upload_1/my report.pdf'");
            }
            other => panic!("expected SendTerminalInput, got {other:?}"),
        }

        // Legacy remote daemon without uploaded_image_attachments refuses safely.
        let mut legacy_info = ServerInfo::default();
        legacy_info.server_id = "remote-old".into();
        legacy_info.features.uploaded_image_attachments = false;
        remote_state.connection = ConnectionState::Connected(legacy_info);
        remote_state.handle_dropped_paths_for_target(
            &[std::path::PathBuf::from("/Users/maci/nope.txt")],
            Some("term-remote".into()),
        );
        assert!(cmd_rx.try_recv().is_err());
    }

    #[test]
    fn opt_in_clipboard_sync_publishes_and_applies_without_ping_pong() {
        let ctx = egui::Context::default();
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let mut cfg = AppConfig::default();
        assert!(!cfg.clipboard_sync.enabled, "clipboard sync must default to off");
        cfg.clipboard_sync.enabled = true;

        let mut state = AppState::new(
            "ws://192.168.1.50:6767/ws".into(),
            None,
            ThemeKind::PaseoDark,
            fastframe_text::TextRendering::default(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            cfg,
        );
        let mut info = ServerInfo::default();
        info.server_id = "remote-1".into();
        info.features.clipboard_sync = true;
        state.connection = ConnectionState::Connected(info);

        state.on_local_clipboard_copy("cross-host text");
        let published_hash = match cmd_rx.try_recv().expect("ClipboardSyncPublish") {
            UiCommand::ClipboardSyncPublish {
                content_hash, text, ..
            } => {
                assert_eq!(text, "cross-host text");
                content_hash
            }
            other => panic!("expected ClipboardSyncPublish, got {other:?}"),
        };

        // Re-copying identical text does not emit a duplicate publish.
        state.on_local_clipboard_copy("cross-host text");
        assert!(cmd_rx.try_recv().is_err());

        // Remote update from another host applies and suppresses immediate echo back.
        let incoming_text = "from workstation";
        event_tx
            .send(DaemonEvent::ClipboardSyncReceived {
                origin_id: "other-tpui".into(),
                origin_label: Some("Workstation".into()),
                content_hash: crate::clipboard_sync::content_hash(incoming_text),
                text: incoming_text.into(),
                byte_length: incoming_text.len(),
                sent_at_ms: 42,
            })
            .unwrap();
        state.drain_daemon_events(&ctx);
        assert_ne!(state.clipboard_sync.last_hash.as_deref(), Some(published_hash.as_str()));
        state.on_local_clipboard_copy(incoming_text);
        assert!(cmd_rx.try_recv().is_err(), "applied remote clipboard must not ping-pong back");
    }
}
