use crate::agent_graph::HistoryRead;
use crate::alerts::{self, Alert, AlertTarget};
use crate::ask::{self, Ask};
use crate::band::Band;
use crate::daemon_socket::DaemonSocket;
use crate::diff_stream::{DiffProgress, DiffRead};
use crate::display::{error_text, parse_iso_secs};
use crate::perf;
use crate::plugins::{PluginCatalogEntry, PluginListItem, PluginLogEntry};
use crate::protocol::{
    AgentFeature, AgentMetric, AgentOptionControl, AgentPermissionRequest, AgentSnapshot,
    AttentionReason, BackgroundWorkItem, BranchItem, CheckoutStatus, CreateAgentParams,
    CreateWorkspaceParams, DaemonConfig, DaemonStatus, DiffCompare, DiffHunk, FileEntry,
    GithubRepoItem, LanDiscoveredPeer, LanPairingIncoming, LanPairingResult, LanPairingStarted,
    LocalSpeechModel, ParsedDiffFile, PermissionAnswer, PluginNotification, ProjectDescriptor,
    ProjectPlacement, ProviderControlsKey, ProviderSnapshotEntry, ProviderSubagentDescriptor,
    ScheduleRun, ScheduleSummary, ServerInfo, SwitchProviderParams, TerminalInfo, TimelineCursor,
    TimelineEntryPayload, TimelineItem, UploadedFileAttachment, WorkspaceDescriptor,
    build_access_policy_set_relay_auth, build_apply_agent_options_for_provider,
    build_archive_agent, build_archive_provider_subagents, build_branch_suggestions,
    build_browser_automation_response, build_browser_host_register, build_cancel_agent,
    build_checkout_status, build_clear_attention, build_clipboard_sync_publish, build_create_agent,
    build_daemon_get_pairing_offer, build_daemon_get_status, build_daemon_relay_set,
    build_delete_agent, build_dictation_stream_cancel, build_dictation_stream_chunk,
    build_dictation_stream_finish, build_dictation_stream_start, build_directory_suggestions,
    build_fetch_agent, build_fetch_agents, build_fetch_archived_agents,
    build_fetch_provider_subagent_timeline, build_fetch_workspaces, build_file_explorer_list,
    build_file_explorer_read, build_file_explorer_read_image, build_file_upload_request,
    build_get_daemon_config, build_get_providers_snapshot, build_github_search_repositories,
    build_hello_proof, build_hello_with_device, build_lan_discovery_list, build_lan_pairing_cancel,
    build_lan_pairing_pending_list, build_lan_pairing_start, build_lan_pairing_submit_pin,
    build_list_provider_subagents, build_list_terminals, build_permission_response,
    build_plugin_catalog_get, build_plugin_disable, build_plugin_enable, build_plugin_list,
    build_plugin_logs_get, build_plugin_reload, build_plugin_remove, build_plugin_rpc_invoke,
    build_plugin_rpc_subscribe, build_project_add, build_project_create_directory,
    build_project_github_clone, build_project_icon_get, build_project_list,
    build_provider_controls_list, build_release_subscription, build_resources_snapshot_request,
    build_schedule_delete, build_schedule_list, build_schedule_logs, build_schedule_pause,
    build_schedule_resume, build_schedule_run_once, build_schedule_save, build_send_message,
    build_session_ping, build_set_agent_feature_for_provider, build_set_daemon_config,
    build_set_event_subscriptions_with_clipboard, build_set_mode_for_provider,
    build_set_model_for_provider, build_set_thinking_for_provider, build_set_workspace_pin,
    build_speech_local_models_delete, build_speech_local_models_download,
    build_speech_local_models_list, build_subscribe_diff, build_subscribe_timeline,
    build_switch_provider, build_terminal_heartbeat, build_terminal_input,
    build_unwatch_terminals, build_workspace_create, controls_from_features,
    encode_file_transfer_begin, encode_file_transfer_chunk, encode_file_transfer_end,
    options_from_features,
};
use crate::turbopaseo::{
    AgentFastDelta, AgentSnapshotOrDelta, TpC2sOp, TpInboundMessage, TpInboundRef, TpStreamEvent,
    TurbopaseoClientSession, WorkspaceFastDelta, WorkspaceOrDelta, agent_action, simple_req,
};
use base64::Engine as _;
use crossbeam_channel::{Receiver, Sender, unbounded};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// History entries per agent-graph fetch.
const HISTORY_PAGE: u32 = 400;
/// Pages of 200 archived agents that the agent graph shows.
const ARCHIVE_PAGES: usize = 2;
/// Further pages, as long as they have agents that were active after the last look.
const NEW_ARCHIVE_PAGES: usize = 8;

static NEXT_REQ_ID: AtomicU64 = AtomicU64::new(1);

/// Per-process nonce so request IDs (which the daemon persists as creation/message idempotency
/// keys) never collide across app restarts or multiple windows.
fn req_session_nonce() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher as _, Hasher as _};
    use std::sync::OnceLock;
    static NONCE: OnceLock<u64> = OnceLock::new();
    *NONCE.get_or_init(|| {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let mut h = RandomState::new().build_hasher();
        h.write_u64(nanos);
        h.write_u32(std::process::id());
        nanos ^ h.finish()
    })
}

pub(crate) fn next_req_id(prefix: &str) -> String {
    let n = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
    let nonce = req_session_nonce();
    format!("{prefix}-{nonce:016x}-{n}")
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Maximum time without any inbound frame from a previously responsive daemon before
/// treating the connection as blackholed (e.g. Wi-Fi <-> hotspot IP change) and reconnecting.
const STALE_PEER_TIMEOUT: Duration = Duration::from_secs(6);
/// After detecting a system sleep/wake clock jump, wait at most this long for the probe pong
/// before tearing down the half-open socket and reconnecting immediately.
const WAKE_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// Wall-clock vs monotonic-clock divergence or tick pause threshold indicating system suspend.
const SLEEP_WAKE_JUMP_MS: u64 = 4_000;
const SLEEP_WAKE_TICK_GAP: Duration = Duration::from_secs(5);

/// Detects a system sleep/wake transition from either wall-clock advance relative to monotonic
/// time (Linux `CLOCK_MONOTONIC` pauses during suspend) or a large monotonic gap between 1s ticks.
fn detect_sleep_wake_jump(
    last_mono: Instant,
    now_mono: Instant,
    last_wall_ms: u64,
    now_wall_ms: u64,
) -> bool {
    let mono_elapsed = now_mono.saturating_duration_since(last_mono);
    if mono_elapsed >= SLEEP_WAKE_TICK_GAP {
        return true;
    }
    let wall_elapsed_ms = now_wall_ms.saturating_sub(last_wall_ms);
    let mono_ms = mono_elapsed.as_millis().min(u128::from(u64::MAX)) as u64;
    wall_elapsed_ms > mono_ms.saturating_add(SLEEP_WAKE_JUMP_MS)
}

/// Checks whether a previously responsive daemon socket has stalled (IP roam or sleep/wake).
fn detect_connection_stall(
    seen_pong: bool,
    last_inbound_at: Instant,
    wake_probe: Option<(Instant, Instant)>,
    now: Instant,
) -> Option<&'static str> {
    if !seen_pong {
        return None;
    }
    if let Some((wake_at, deadline)) = wake_probe
        && now >= deadline
        && last_inbound_at < wake_at
    {
        return Some("Connection lost after wake from sleep");
    }
    if now.saturating_duration_since(last_inbound_at) >= STALE_PEER_TIMEOUT {
        return Some("Connection stalled (network changed or peer unreachable)");
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    /// The agent on screen.
    pub agent_id: Option<String>,
    /// The terminal on screen.
    pub terminal_id: Option<String>,
    /// The window has the focus.
    pub focused: bool,
}

/// Maximum size of a single local file uploaded to a remote Paseo host (50 MiB).
pub const MAX_REMOTE_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;
/// Bounded binary chunk size for streaming remote file uploads over WS/TP3.
const FILE_UPLOAD_CHUNK_BYTES: usize = 64 * 1024;

/// Where a completed remote file upload should be inserted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadTarget {
    Terminal { terminal_id: String },
    Composer { in_new_workspace: bool },
}

/// Source data for a remote file upload (local file read off the UI thread, or in-memory bytes).
#[derive(Clone, Debug)]
pub enum UploadSource {
    Path(std::path::PathBuf),
    Bytes {
        file_name: String,
        mime_type: String,
        bytes: Arc<[u8]>,
    },
}

#[derive(Clone, Debug)]
struct PendingFileUpload {
    upload_id: u64,
    target: UploadTarget,
    file_name: String,
}

struct PreparedUpload {
    upload_id: u64,
    target: UploadTarget,
    file_name: String,
    mime_type: String,
    modified_at: String,
    bytes: Arc<[u8]>,
}

struct PreparedUploadOutcome {
    upload_id: u64,
    target: UploadTarget,
    result: Result<PreparedUpload, String>,
}

/// Commands sent from the UI thread to the background WebSocket client.
#[derive(Clone, Debug)]
pub enum UiCommand {
    Reconnect {
        url: String,
        password: Option<String>,
    },
    LanDiscoveryRefresh,
    LanPairingStart {
        discovery_id: String,
        include_relay: bool,
    },
    LanPairingSubmitPin {
        pairing_id: String,
        pin: String,
        include_relay: bool,
    },
    LanPairingCancel {
        pairing_id: String,
    },
    AddRelayToRemote {
        host_id: String,
        target_url: String,
        password: Option<String>,
        expected_server_id: Option<String>,
    },
    RefreshAll,
    Ask(Ask),
    /// Whether to show desktop notifications.
    SetAlerts(bool),
    /// Whether this window opts into receiving `"clipboard.sync.update"` events.
    SetClipboardSync(bool),
    /// Broadcasts copied UTF-8 text to other opted-in clients on the connected daemon.
    ClipboardSyncPublish {
        origin_id: String,
        origin_label: Option<String>,
        content_hash: String,
        text: String,
        sent_at_ms: u64,
    },
    /// Uploads a local file or in-memory payload to a remote daemon's private staging directory.
    UploadFile {
        upload_id: u64,
        target: UploadTarget,
        source: UploadSource,
    },
    /// Reads dropped local image files on a background worker thread (never blocks UI thread).
    ReadDroppedLocalImages {
        paths: Vec<std::path::PathBuf>,
        in_new_workspace: bool,
        in_report: bool,
    },
    /// Extra listener for agent events (`None` disables).
    PlayFor(Option<Arc<Band>>),
    ShowAlert(Alert),
    /// Opens the file dialog of the desktop.
    PickFiles,
    /// Opens the file dialog to pick a custom Owner avatar image for the Workspace Board.
    PickBoardAvatar,
    DismissAlert {
        agent_id: String,
    },
    /// What the user looks at, sent when it changes and as long as they do something.
    Presence(Presence),
    /// Tracks the selected workspace for fallback browser automation context.
    SetActiveWorkspace(Option<String>),
    /// Asks for the last `limit` entries, or the last ones before `before`.
    FetchTimeline {
        agent_id: String,
        before: Option<TimelineCursor>,
        limit: u32,
    },
    /// Asks for the last entries, or those behind `after`, for the agent graph.
    ReadHistory {
        agent_id: String,
        after: Option<TimelineCursor>,
    },
    /// Asks for the agents that were archived last, and all that were active after `since`.
    ListArchivedAgents {
        since: Option<i64>,
    },
    FetchHostResources {
        include_fs: bool,
    },
    SubscribeTimelines {
        agent_ids: Vec<String>,
    },
    ListProviderSubagents {
        parent_agent_id: String,
    },
    FetchProviderSubagentTimeline {
        parent_agent_id: String,
        subagent_id: String,
        limit: u32,
    },
    SendMessage {
        agent_id: String,
        text: String,
        client_message_id: String,
        active_turn_behavior: String,
        images: Vec<(String, String)>,
    },
    SwitchProvider(SwitchProviderParams),
    ClearAttention {
        agent_id: String,
    },
    CancelAgent {
        agent_id: String,
    },
    Archive(ArchiveTarget),
    DetachAgent(String),
    UpdateAgentMetadata {
        agent_id: String,
        patch: Value,
    },
    SetWorkspacePin {
        workspace_id: String,
        pinned: bool,
    },
    DeleteAgent {
        agent_id: String,
    },
    CreateAgent(CreateAgentParams),
    ArenaCreate { request_id: String, params: CreateAgentParams },
    ArenaRead { request_id: String, agent_id: String, limit: u32 },
    SetModel {
        request_id: String,
        agent_id: String,
        model_id: Option<String>,
        expected_provider: Option<String>,
    },
    SetMode {
        request_id: String,
        agent_id: String,
        mode_id: String,
        expected_provider: Option<String>,
    },
    SetThinking {
        request_id: String,
        agent_id: String,
        thinking_option_id: Option<String>,
        expected_provider: Option<String>,
    },
    SetOption {
        request_id: String,
        agent_id: String,
        key: String,
        value: Value,
        expected_provider: Option<String>,
        use_config_apply: bool,
    },
    FetchAgent {
        agent_id: String,
    },
    ListProviderControls {
        key: ProviderControlsKey,
        provider_options: serde_json::Map<String, Value>,
        legacy: bool,
    },
    RespondPermission {
        agent_id: String,
        request_id: String,
        answer: PermissionAnswer,
    },
    ListFiles {
        cwd: String,
        path: Option<String>,
    },
    ReadFile {
        cwd: String,
        path: String,
    },
    FetchUploadedImage {
        path: String,
    },
    FetchCheckoutStatus {
        cwd: String,
    },
    FetchDiff {
        cwd: String,
        compare: DiffCompare,
        ignore_whitespace: bool,
        force: bool,
        epoch: u64,
    },
    ReleaseDiff,
    ListTerminals {
        cwd: Option<String>,
    },
    /// Watches terminals in a folder or workspace, replacing the previous watch.
    WatchTerminals(Option<(String, Option<String>)>),
    CreateTerminal {
        cwd: String,
        workspace: Option<String>,
        rows: u16,
        cols: u16,
        colors: crate::protocol::TerminalColors,
        quick: Option<crate::protocol::QuickTerminalTarget>,
    },
    CloseTerminal { terminal_id: String },
    /// Follows a terminal in place of the one that the same dock followed before.
    ObserveTerminal {
        slot: TerminalSlot,
        terminal_id: Option<String>,
        generation: u64,
        rows: u16,
        cols: u16,
        /// Optional `(stream_epoch, byte_offset)` cursor for zero-drop reconnect resume.
        resume: Option<(String, u64)>,
    },
    ResizeTerminal { terminal_id: String, rows: u16, cols: u16, claim: bool },
    ColorTerminal { terminal_id: String, colors: crate::protocol::TerminalColors, claim: bool },
    SendTerminalInput {
        terminal_id: String,
        data: String,
    },
    PluginList,
    PluginEnable {
        plugin_id: String,
    },
    PluginDisable {
        plugin_id: String,
    },
    PluginReload {
        plugin_id: String,
    },
    PluginRemove {
        plugin_id: String,
    },
    PluginLogsGet {
        plugin_id: String,
    },
    PluginCatalogGet,
    PluginRpc {
        plugin_id: String,
        method: String,
        input: Value,
    },
    /// Reloads an agent for a compiled plugin, which gets the answer as that of a
    /// [`Self::PluginCall`].
    PluginReloadAgent {
        plugin_id: String,
        agent_id: String,
        call: u64,
    },
    /// A request of a compiled plugin, whose answer goes back to it under the number `call`.
    PluginCall {
        plugin_id: String,
        method: String,
        input: Value,
        call: u64,
    },
    /// Listens to the server code of a plugin for the compiled plugin's subscription `sub`.
    PluginRpcSubscribe {
        plugin_id: String,
        method: String,
        input: Value,
        sub: u64,
    },
    PluginRpcRelease {
        plugin_id: String,
        sub: u64,
    },
    WatchBoard(Option<(u64, String)>),
    WatchCua(Option<(u64, crate::cua::CuaWatchTarget)>),
    WatchManager(Option<u64>),
    /// Changes the settings of the daemon that are in the patch.
    SetDaemonConfig(Value),
    ListLocalSpeechModels,
    DownloadLocalSpeechModel {
        model_id: String,
    },
    DeleteLocalSpeechModel {
        model_id: String,
    },
    ReconcileAgentSkills,
    ListSchedules,
    FetchScheduleLogs {
        schedule_id: String,
    },
    PauseSchedule {
        schedule_id: String,
    },
    ResumeSchedule {
        schedule_id: String,
    },
    RunScheduleOnce {
        schedule_id: String,
    },
    DeleteSchedule {
        schedule_id: String,
    },
    /// New schedule fields, or updates for `scheduleId`.
    SaveSchedule(Value),
    CreateWorkspace(CreateWorkspaceParams),
    AddProject {
        cwd: String,
    },
    CreateProjectDirectory {
        parent_path: String,
        name: String,
    },
    CloneGithubProject {
        repo: String,
        clone_protocol: Option<String>,
        target_directory: String,
    },
    SearchGithubRepos {
        query: String,
    },
    DirectorySuggestions {
        query: String,
    },
    BranchSuggestions {
        cwd: String,
        query: String,
    },
    DictationStreamStart {
        dictation_id: String,
        format: String,
    },
    DictationStreamChunk {
        dictation_id: String,
        seq: u32,
        audio_base64: String,
        format: String,
    },
    DictationStreamFinish {
        dictation_id: String,
        final_seq: u32,
    },
    DictationStreamCancel {
        dictation_id: String,
    },
}

/// A stretch of an agent's history.
#[derive(Clone, Debug, Default)]
pub struct TimelinePage {
    pub entries: Vec<TimelineEntryPayload>,
    /// Whether it goes above the rows shown instead of replacing them.
    pub is_older: bool,
    pub start: Option<TimelineCursor>,
    pub end: Option<TimelineCursor>,
    pub has_older: bool,
}

impl TimelinePage {
    /// Colours the code in it, so that the first frame that shows it does not have to.
    pub fn prepare_code(&self) {
        crate::markdown::prepare_code(self.entries.iter().rev().filter_map(|entry| match &entry.item {
            TimelineItem::AssistantMessage { text, .. } | TimelineItem::Reasoning { text, .. } => Some(text.as_str()),
            _ => None,
        }));
    }
}

/// Entry streamed live from an agent.
#[derive(Clone, Debug)]
pub struct LiveItem {
    pub item: TimelineItem,
    pub timestamp: String,
    pub at: Option<TimelineCursor>,
    pub turn_id: Option<String>,
    pub turn_metrics: Vec<AgentMetric>,
}

impl LiveItem {
    pub fn new(item: TimelineItem, timestamp: String, at: Option<TimelineCursor>) -> Self {
        Self { item, timestamp, at, turn_id: None, turn_metrics: Vec::new() }
    }

    fn with_event_metrics(mut self, event: &Value, field: &str) -> Self {
        self.turn_id = event.get("turnId").and_then(Value::as_str).map(str::to_owned);
        self.turn_metrics = event.get(field).and_then(readable).unwrap_or_default();
        self
    }
}

fn emit_turn_metrics(
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    agent_id: String,
    timestamp: String,
    event: &Value,
) {
    let live = LiveItem::new(TimelineItem::Other, timestamp, None).with_event_metrics(event, "metrics");
    if !live.turn_metrics.is_empty() {
        emit(tx, ctx, DaemonEvent::TimelineStreamItem { agent_id, live });
    }
}

#[derive(Clone, Debug)]
enum ScheduleRequest {
    List,
    Logs(String),
    Action(String),
    Save,
}

impl ScheduleRequest {
    /// The answer when none can come any more. A new connection asks for the list again.
    fn failed(self, reason: &str) -> Option<DaemonEvent> {
        let reason = reason.to_owned();
        Some(match self {
            Self::List => return None,
            Self::Logs(schedule_id) => DaemonEvent::ScheduleLogsFailed { schedule_id, reason },
            Self::Action(schedule_id) => DaemonEvent::ScheduleActionFailed { schedule_id, reason },
            Self::Save => DaemonEvent::ScheduleSaved(Err(reason)),
        })
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ArchiveTarget {
    Agent(String),
    ProviderSubagent { parent_agent_id: String, subagent_id: String },
}

/// What happened to a compiled plugin's subscription.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginNews {
    Live,
    Event(Value),
    /// The server code ended it.
    Ended,
    /// It broke off, for example because the plugin stopped.
    Lost,
    /// The daemon did not start it.
    Refused(String),
}

/// Pending `plugin.rpc.invoke` request metadata.
struct PluginRpcRequest {
    plugin_id: String,
    method: String,
    refresh_usage: bool,
}

fn is_subscriptions_usage_refresh(plugin_id: &str, method: &str, input: &Value) -> bool {
    plugin_id == "paseo-subscriptions"
        && method == "subscriptions.state"
        && input.get("refreshUsage").and_then(Value::as_bool).unwrap_or(false)
}

/// In-flight connection requests.
#[derive(Default)]
struct Requests {
    /// `clientSentAt` of the newest ping, and when it left.
    ping: Option<(u64, Instant)>,
    asks: HashMap<String, Ask>,
    detaches: HashMap<String, (String, tokio::time::Instant)>,
    archives: HashMap<String, (ArchiveTarget, tokio::time::Instant)>,
    /// Plugin and method by request.
    plugin_rpcs: HashMap<String, PluginRpcRequest>,
    /// Plugin, method and number of a compiled plugin's request, by request.
    plugin_calls: HashMap<String, (String, String, u64)>,
    /// Plugin and subscription by request, or nothing once the plugin gave it up.
    plugin_subs: HashMap<String, Option<(String, u64)>>,
    /// Plugin and subscription by the daemon's name for it.
    plugin_streams: HashMap<String, (String, u64)>,
    board: Option<BoardWatch>,
    cua: Option<BoardWatch>,
    manager: Option<BoardWatch>,
    /// Agent by request.
    timelines: HashMap<String, String>,
    /// Agent by request, for the agent graph.
    history_reads: HashMap<String, String>,
    /// Daemon upload path by request, for remote timeline image previews.
    image_reads: HashMap<String, String>,
    /// In-flight `file.upload.request` operations by daemon `requestId`.
    file_uploads: HashMap<String, PendingFileUpload>,
    /// Remaining archived-agent pages to fetch.
    archive_pages: usize,
    /// The same for pages that are only asked for when they have agents active after this.
    new_archive_pages: usize,
    archive_since: Option<i64>,
    /// Schedule operation by request.
    schedules: HashMap<String, ScheduleRequest>,
    /// Folder and text of a branch search by request.
    branch_queries: HashMap<String, (String, String)>,
    /// Text of a folder search by request.
    dir_queries: HashMap<String, String>,
    /// Text of a GitHub search by request.
    github_queries: HashMap<String, String>,
    /// The daemon adds a subscription each time, and sends everything once for each of them.
    timeline_subscription: Option<String>,
    agent_subscription: Option<String>,
    workspace_subscription: Option<String>,
    event_subscription: Option<String>,
    queue_subscription: Option<String>,
    browser_host_subscription: Option<String>,
    lan_discovery_subscription: Option<String>,
    lan_pairing_subscription: Option<String>,
    lan_pairing_starts: HashMap<String, ()>,
    lan_pairing_submits: HashMap<String, String>,
    pinned_daemon_public_key_b64: Option<String>,
    checkout_status_requests: HashMap<String, String>,
    diff: Option<DiffRead>,
    /// At most one for the terminal tabs and one for the Quick Terminal.
    observed: Vec<TerminalObservation>,
    /// True once the daemon answered at least one ping on this connection.
    seen_pong: bool,
    terminals: Option<TerminalsWatch>,
    terminal_create: HashMap<String, (String, Option<crate::protocol::QuickTerminalTarget>)>,
    turbopaseo_version: u8,
    pending_shm_path: Option<String>,
    pending_shm_fd_pass: bool,
    resume_epoch: Option<String>,
    resume_seq: u64,
    had_agents_snapshot: bool,
    had_workspaces_snapshot: bool,
    /// Non-journaled bootstrap replies already received on this host connection.
    aux_bootstrap_done: u8,
    cached_agents: Vec<CachedAgentRow>,
    cached_workspaces: Vec<CachedWorkspaceRow>,
    /// Project icon revisions already loaded into the UI (`project_id` -> revision key).
    project_icon_revisions: HashMap<String, String>,
    /// In-flight project icon fetches (`project_id` -> expected revision key).
    pending_project_icon_revisions: HashMap<String, String>,

    /// Desktop notifications are off. Outlives the connection, like the next three.
    no_alerts: bool,
    /// User opted into cross-host clipboard sync (and not paused). Outlives reconnects.
    clipboard_sync_wanted: bool,
    /// Connected daemon advertised `features.clipboardSync`.
    clipboard_sync_supported: bool,
    band: Option<Arc<Band>>,
    presence: Presence,
    /// Last local user activity (ms).
    active_at: u64,
    browser_host: Option<crate::browser::BrowserHandle>,
    browser_reply_tx: Option<mpsc::UnboundedSender<String>>,
    active_workspace_id: Option<String>,
    /// Messages without an answer, oldest first. They outlive the connection: the daemon delivers a
    /// message ID once, so sending one again is safe, ONLY after `server_info` confirms the same
    /// `server_id` (never across a host switch or before handshake auth).
    messages: Vec<UnansweredMessage>,
    /// Promptless provider switches (`request_id` -> local id); failed on disconnect, never resent.
    immediate_switches: HashMap<String, String>,
    /// In-flight agent control requests (`set_agent_model`/`mode`/`thinking`/`feature`/`config.apply`), failed on disconnect.
    control_requests: HashSet<String>,
    /// In-flight `provider.controls.list.request` / `list_provider_features_request` keyed by `requestId`.
    provider_controls_requests: HashMap<String, ProviderControlsKey>,
    /// In-flight permission responses (`permission_request_id` -> `agent_id`), failed on disconnect.
    permission_responses: HashMap<String, String>,
    /// In-flight workspace pin mutations (`request_id` -> `(workspace_id, pinned)`).
    workspace_pins: HashMap<String, (String, bool)>,
    /// In-flight agent cancel requests (`request_id` -> `agent_id`).
    cancels: HashMap<String, String>,
    /// In-flight `SetDaemonConfig` requests (`request_id`).
    daemon_config_sets: HashSet<String>,
    /// Server ID authenticated on the current/last connection.
    connected_server_id: Option<String>,
    /// Set when any optimistic/tracked mutation dropped during disconnect so reconnect fetches full lists
    /// instead of relying solely on TP3 delta-resume.
    needs_full_refresh_on_reconnect: bool,
}

struct UnansweredMessage {
    request_id: String,
    client_message_id: String,
    payload: String,
    is_switch: bool,
    server_id: Option<String>,
}

struct BoardWatch {
    watch: u64,
    request_id: String,
    subscription_id: Option<String>,
}

/// The subscription to a workspace's list of terminals.
struct TerminalsWatch {
    request_id: String,
    cwd: String,
    workspace: Option<String>,
    /// The first list is here.
    answered: bool,
    /// Daemons before 0.8 give none.
    subscription_id: Option<String>,
}

impl TerminalsWatch {
    /// Nothing to end before the first list: [`Requests::watched`] does it when that comes.
    fn release(&self) -> Option<String> {
        if let Some(id) = &self.subscription_id {
            return Some(build_release_subscription(&next_req_id("unsub"), id));
        }
        self.answered.then(|| build_unwatch_terminals(&self.cwd, self.workspace.as_deref()))
    }
}

/// Identifies which terminal surface owns an active terminal stream subscription.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TerminalSlot {
    Main,
    Quick,
    SplitPane(u64),
}

struct TerminalObservation {
    slot: TerminalSlot,
    terminal_id: String,
    request_id: String,
    generation: u64,
    subscription: Option<(u8, Option<String>)>,
}

impl TerminalObservation {
    fn release(&self) -> Option<String> {
        let (_, id) = self.subscription.as_ref()?;
        Some(match id {
            Some(id) => build_release_subscription(&next_req_id("unsub"), id),
            None => crate::protocol::build_unsubscribe_terminal(&self.terminal_id),
        })
    }
}

impl Requests {
    /// The wall clock counts whole milliseconds, so it only times answers to older pings.
    fn round_trip(&self, client_sent_at: u64) -> Duration {
        match self.ping {
            Some((sent_at, left)) if sent_at == client_sent_at => left.elapsed(),
            _ => Duration::from_millis(now_millis().saturating_sub(client_sent_at)),
        }
    }

    /// Forgets a compiled plugin's subscription. Returns the message that ends it on the daemon.
    fn release_plugin_sub(&mut self, plugin_id: &str, sub: u64) -> Option<String> {
        let is_it = |(plugin, id): &(String, u64)| *id == sub && plugin == plugin_id;
        for asked in self.plugin_subs.values_mut() {
            // The answer names the subscription to end.
            asked.take_if(|asked| is_it(asked));
        }
        let stream = self.plugin_streams.iter().find(|(_, open)| is_it(open))?.0.clone();
        self.plugin_streams.remove(&stream);
        Some(build_release_subscription(&next_req_id("release"), &stream))
    }

    fn watch_board(&mut self, next: Option<(u64, String)>) -> Vec<String> {
        let mut messages = Vec::new();
        if let Some(id) = self.board.take().and_then(|b| b.subscription_id) {
            messages.push(build_release_subscription(&next_req_id("unsub"), &id));
        }
        if let Some((watch, workspace)) = next {
            let request_id = next_req_id("board");
            messages.push(build_plugin_rpc_subscribe(
                &request_id, crate::board::PLUGIN, "watch", json!({ "workspaceId": workspace }),
            ));
            self.board = Some(BoardWatch { watch, request_id, subscription_id: None });
        }
        messages
    }

    fn watch_cua(&mut self, next: Option<(u64, crate::cua::CuaWatchTarget)>) -> Vec<String> {
        let mut messages = Vec::new();
        if let Some(id) = self.cua.take().and_then(|c| c.subscription_id) {
            messages.push(build_release_subscription(&next_req_id("unsub"), &id));
        }
        if let Some((watch, target)) = next {
            let request_id = next_req_id("cua");
            let mut input = serde_json::Map::new();
            if let Some(ws) = target.workspace_id {
                input.insert("workspaceId".into(), Value::String(ws));
            }
            if let Some(agent) = target.agent_id {
                input.insert("agentId".into(), Value::String(agent));
            }
            messages.push(build_plugin_rpc_subscribe(
                &request_id,
                crate::cua::PLUGIN,
                "watch",
                Value::Object(input),
            ));
            self.cua = Some(BoardWatch { watch, request_id, subscription_id: None });
        }
        messages
    }

    fn watch_manager(&mut self, next: Option<u64>) -> Vec<String> {
        let mut messages = Vec::new();
        if let Some(id) = self.manager.take().and_then(|m| m.subscription_id) {
            messages.push(build_release_subscription(&next_req_id("unsub"), &id));
        }
        if let Some(watch) = next {
            let request_id = next_req_id("manager");
            messages.push(build_plugin_rpc_subscribe(
                &request_id,
                crate::manager::PLUGIN,
                "manager.ui.actions.watch",
                json!({}),
            ));
            self.manager = Some(BoardWatch { watch, request_id, subscription_id: None });
        }
        messages
    }

    /// The generation of the dock that takes the output in `slot`.
    fn terminal_in(&self, slot: u8) -> Option<u64> {
        let takes = |seen: &&TerminalObservation| seen.subscription.as_ref().is_some_and(|(own, _)| *own == slot);
        self.observed.iter().find(takes).map(|seen| seen.generation)
    }

    fn forget_requests(&mut self) {
        *self = Self {
            messages: std::mem::take(&mut self.messages),
            connected_server_id: self.connected_server_id.clone(),
            needs_full_refresh_on_reconnect: self.needs_full_refresh_on_reconnect,
            no_alerts: self.no_alerts,
            clipboard_sync_wanted: self.clipboard_sync_wanted,
            band: self.band.take(),
            presence: std::mem::take(&mut self.presence),
            active_at: self.active_at,
            browser_host: self.browser_host.clone(),
            browser_reply_tx: self.browser_reply_tx.clone(),
            active_workspace_id: self.active_workspace_id.clone(),
            resume_epoch: self.resume_epoch.clone(),
            resume_seq: self.resume_seq,
            had_agents_snapshot: self.had_agents_snapshot,
            had_workspaces_snapshot: self.had_workspaces_snapshot,
            // Plugin availability can change while the directory journal is disconnected.
            aux_bootstrap_done: self.aux_bootstrap_done & !(AUX_PLUGINS | AUX_SUBSCRIPTIONS | AUX_ALIASES),
            cached_agents: std::mem::take(&mut self.cached_agents),
            cached_workspaces: std::mem::take(&mut self.cached_workspaces),
            project_icon_revisions: std::mem::take(&mut self.project_icon_revisions),
            ..Self::default()
        };
    }

    fn has_directory_bootstrap(&self) -> bool {
        self.had_agents_snapshot && self.had_workspaces_snapshot
    }

    fn reset_for_host_switch(&mut self, host_changed: bool) {
        self.resume_epoch = None;
        self.resume_seq = 0;
        self.had_agents_snapshot = false;
        self.had_workspaces_snapshot = false;
        self.aux_bootstrap_done = 0;
        self.cached_agents.clear();
        self.cached_workspaces.clear();
        self.project_icon_revisions.clear();
        self.pending_project_icon_revisions.clear();
        if host_changed {
            // Never resend Host A's unanswered prompts/images to Host B.
            self.messages.clear();
            self.connected_server_id = None;
            self.needs_full_refresh_on_reconnect = false;
        }
    }

    fn archive(&mut self, target: ArchiveTarget) -> String {
        let request_id = next_req_id("archive");
        let payload = match &target {
            ArchiveTarget::Agent(id) => build_archive_agent(&request_id, id),
            ArchiveTarget::ProviderSubagent {
                parent_agent_id,
                subagent_id,
            } => build_archive_provider_subagents(
                &request_id,
                parent_agent_id,
                std::slice::from_ref(subagent_id),
            ),
        };
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        self.archives.insert(request_id, (target, deadline));
        payload
    }

    fn answer_archive(
        &mut self,
        request_id: Option<&str>,
        result: Result<(), String>,
        tx: &Sender<DaemonEvent>,
        ctx: &egui::Context,
    ) -> bool {
        let Some((target, _)) = request_id.and_then(|id| self.archives.remove(id)) else {
            return false;
        };
        emit(tx, ctx, DaemonEvent::ArchiveAnswered { target, result });
        true
    }

    /// Whether a list is from the current watch, and else the message that ends the old one.
    fn watched(&mut self, payload: &Value) -> Result<(), Option<String>> {
        let text = |key: &str| payload.get(key).and_then(Value::as_str);
        let (request, id) = (text("requestId"), text("subscriptionId"));
        if let Some(watch) = &mut self.terminals {
            if request == Some(watch.request_id.as_str()) {
                watch.answered = true;
                watch.subscription_id = id.map(str::to_owned);
                return Ok(());
            }
            let current = watch.subscription_id.as_deref() == id;
            if request.is_none() && watch.answered && current && text("cwd") == Some(&watch.cwd) {
                return Ok(());
            }
        }
        // Only the first list names its request.
        Err(request.and_then(|_| match id {
            Some(id) => Some(build_release_subscription(&next_req_id("unsub"), id)),
            None => Some(build_unwatch_terminals(text("cwd")?, text("workspaceId"))),
        }))
    }

    /// Someone who works in another window is still at the desk.
    fn heartbeat_fields(&self) -> (Option<&str>, bool, u64) {
        let at_desk = crate::wayland_dnd::session_is_active() == Some(true);
        let active_at = if at_desk { now_millis() } else { self.active_at };
        let Presence { agent_id, focused, .. } = &self.presence;
        (agent_id.as_deref(), *focused, active_at)
    }

    fn heartbeat(&self) -> String {
        let (agent_id, focused, active_at) = self.heartbeat_fields();
        let active_at = jiff::Timestamp::from_millisecond(active_at as i64).unwrap_or_default();
        let terminal_id = self.presence.terminal_id.as_deref();
        build_terminal_heartbeat(agent_id, terminal_id, focused, &active_at.to_string())
    }

    /// Takes the message that `request_id` sent.
    fn answered(&mut self, request_id: Option<&str>) -> Option<(String, bool)> {
        if let Some(at) = self.messages.iter().position(|m| Some(m.request_id.as_str()) == request_id) {
            let msg = self.messages.remove(at);
            return Some((msg.client_message_id, msg.is_switch));
        }
        let id = request_id.and_then(|id| self.immediate_switches.remove(id))?;
        Some((id, true))
    }

    /// Messages switching diff subscription to `(cwd, compare, ignore_whitespace)` (empty if unchanged and `!force`).
    fn read_diff(
        &mut self,
        cwd: String,
        compare: DiffCompare,
        ignore_whitespace: bool,
        force: bool,
        epoch: u64,
    ) -> Vec<String> {
        let same = |read: &DiffRead| {
            read.cwd == cwd && read.compare == compare && read.ignore_whitespace == ignore_whitespace
        };
        if !force
            && let Some(read) = self.diff.as_mut()
            && same(read)
        {
            read.epoch = epoch;
            return Vec::new();
        }
        let request_id = next_req_id("diff");
        let start = build_subscribe_diff(&request_id, &cwd, &compare, ignore_whitespace);
        let previous = self
            .diff
            .replace(DiffRead::new(request_id, cwd, compare, ignore_whitespace, epoch));
        let stop = previous.and_then(|read| read.release(&next_req_id("unsub")));
        stop.into_iter().chain([start]).collect()
    }

    fn release_diff(&mut self) -> Option<String> {
        self.diff
            .take()
            .and_then(|read| read.release(&next_req_id("unsub")))
    }

    fn is_diff(&self, request_id: Option<&str>) -> bool {
        self.diff.as_ref().is_some_and(|read| Some(read.request_id.as_str()) == request_id)
    }

    fn fail_diff(&mut self, tx: &Sender<DaemonEvent>, ctx: &egui::Context, error: String) {
        if let Some(DiffRead { cwd, compare, epoch, .. }) = self.diff.take() {
            let (files, error) = (Vec::new(), Some(error));
            emit(
                tx,
                ctx,
                DaemonEvent::DiffLoaded { cwd, compare, epoch, files, error, complete: true },
            );
        }
    }
}

/// Notes where the frames of a diff will come from. Returns the message that ends one that is no
/// longer wanted.
fn diff_opened(
    payload: &Value,
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    requests: &mut Requests,
) -> Option<Vec<String>> {
    let id = payload.get("subscriptionId").and_then(Value::as_str).filter(|id| !id.is_empty());
    if !requests.is_diff(payload.get("requestId").and_then(Value::as_str)) {
        return Some(vec![build_release_subscription(&next_req_id("unsub"), id?)]);
    }
    let slot = payload.get("slot").and_then(Value::as_u64).and_then(|slot| u8::try_from(slot).ok());
    match (&mut requests.diff, id, slot) {
        (Some(read), Some(id), Some(slot)) => read.started(slot, id.to_owned()),
        _ => {
            let error = payload.pointer("/error/message").and_then(Value::as_str);
            let error = error.unwrap_or("The daemon gave no reason").to_owned();
            requests.fail_diff(tx, ctx, error);
        }
    }
    None
}

/// Takes a binary message, which is part of a diff. Keeps the subscription alive after a
/// successful revision so edits stream incrementally and reopening Changes is instant; releases
/// only when a revision fails or a frame is malformed.
fn handle_inbound_frame(
    frame: &[u8],
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    requests: &mut Requests,
) -> Option<String> {
    if matches!(frame.first(), Some(0x01 | 0x05..=0x08)) {
        if let Some(generation) = frame.get(1).and_then(|slot| requests.terminal_in(*slot))
            && let Some((_, frame)) = crate::protocol::decode_terminal_frame(frame)
        {
            emit(tx, ctx, DaemonEvent::TerminalFrame { generation, frame });
        }
        return None;
    }
    let read = requests.diff.as_mut()?;
    match read.receive(frame)? {
        DiffProgress::Listed { files, incremental } => {
            let cwd = read.cwd.clone();
            let compare = read.compare.clone();
            let epoch = read.epoch;
            emit(tx, ctx, DaemonEvent::DiffListed { cwd, compare, epoch, files, incremental });
            None
        }
        DiffProgress::Bodies(updates) => {
            let cwd = read.cwd.clone();
            let compare = read.compare.clone();
            let epoch = read.epoch;
            emit(tx, ctx, DaemonEvent::DiffBodies { cwd, compare, epoch, updates });
            None
        }
        DiffProgress::Finished { omitted, error } => {
            if error.is_some() {
                let read = requests.diff.take()?;
                let release = read.release(&next_req_id("unsub"));
                emit(
                    tx,
                    ctx,
                    DaemonEvent::DiffFinished {
                        cwd: read.cwd,
                        compare: read.compare,
                        epoch: read.epoch,
                        omitted,
                        error,
                    },
                );
                release
            } else {
                let cwd = read.cwd.clone();
                let compare = read.compare.clone();
                let epoch = read.epoch;
                emit(
                    tx,
                    ctx,
                    DaemonEvent::DiffFinished { cwd, compare, epoch, omitted, error: None },
                );
                None
            }
        }
    }
}

const AUX_PROVIDERS: u8 = 1 << 0;
const AUX_DAEMON_STATUS: u8 = 1 << 1;
const AUX_DAEMON_CONFIG: u8 = 1 << 2;
const AUX_PLUGINS: u8 = 1 << 3;
const AUX_SCHEDULES: u8 = 1 << 4;
const AUX_SUBSCRIPTIONS: u8 = 1 << 5;
const AUX_ALIASES: u8 = 1 << 6;

fn plugin_bootstrap(requests: &mut Requests, plugins: &[PluginListItem]) -> Vec<String> {
    let mut out = Vec::new();
    for (bit, id, method) in [
        (AUX_SUBSCRIPTIONS, "paseo-subscriptions", "subscriptions.state"),
        (AUX_ALIASES, "paseo-alias", "settings.aliases.read"),
    ] {
        if !plugins.iter().any(|plugin| plugin.is_running(id)) {
            requests.aux_bootstrap_done &= !bit;
            continue;
        }
        if requests.aux_bootstrap_done & bit != 0 {
            continue;
        }
        requests.aux_bootstrap_done |= bit;
        let request_id = next_req_id("prpc");
        requests.plugin_rpcs.insert(request_id.clone(), PluginRpcRequest {
            plugin_id: id.into(),
            method: method.into(),
            refresh_usage: false,
        });
        let input = if bit == AUX_SUBSCRIPTIONS { json!({ "refreshUsage": false }) } else { json!({}) };
        out.push(build_plugin_rpc_invoke(&request_id, id, method, input));
    }
    out
}

fn append_missing_aux_bootstrap(requests: &mut Requests, out: &mut Vec<String>, force_all: bool) {
    let need = |bit: u8| force_all || (requests.aux_bootstrap_done & bit) == 0;
    if need(AUX_PROVIDERS) {
        out.push(build_get_providers_snapshot(&next_req_id("prov")));
    }
    if need(AUX_DAEMON_STATUS) {
        out.push(build_daemon_get_status(&next_req_id("status")));
    }
    if need(AUX_DAEMON_CONFIG) {
        out.push(build_get_daemon_config(&next_req_id("dcfg")));
    }
    if need(AUX_PLUGINS) {
        out.push(build_plugin_list(&next_req_id("plist")));
    }
    if need(AUX_SCHEDULES) {
        let sched_req = next_req_id("sched_list");
        requests
            .schedules
            .insert(sched_req.clone(), ScheduleRequest::List);
        out.push(build_schedule_list(&sched_req));
    }
}

/// Computes `project.icon.get.request` follow-ups for projects whose icons are missing or changed,
/// plus project IDs whose previously cached icons were removed.
fn plan_project_icon_fetches(
    projects: &[ProjectDescriptor],
    requests: &mut Requests,
) -> (Vec<String>, Vec<String>) {
    let active_ids: HashSet<&str> = projects
        .iter()
        .filter(|prj| !prj.project_id.is_empty())
        .map(|prj| prj.project_id.as_str())
        .collect();
    let mut cleared = Vec::new();
    requests.project_icon_revisions.retain(|pid, _| {
        let keep = active_ids.contains(pid.as_str());
        if !keep {
            cleared.push(pid.clone());
        }
        keep
    });
    requests
        .pending_project_icon_revisions
        .retain(|pid, _| active_ids.contains(pid.as_str()));

    let mut follow_ups = Vec::new();
    for prj in projects {
        if prj.project_id.is_empty() {
            continue;
        }
        if let Some(rev) = prj.icon_revision_key() {
            if requests.project_icon_revisions.get(&prj.project_id) != Some(&rev) {
                requests
                    .pending_project_icon_revisions
                    .insert(prj.project_id.clone(), rev);
                follow_ups.push(build_project_icon_get(&next_req_id("picon"), &prj.project_id));
            }
        } else {
            requests.pending_project_icon_revisions.remove(&prj.project_id);
            if requests.project_icon_revisions.remove(&prj.project_id).is_some() {
                cleared.push(prj.project_id.clone());
            }
        }
    }
    (follow_ups, cleared)
}

/// Notes the subscription a response opened. Returns the message that ends the one before it.
fn replace_subscription(current: &mut Option<String>, payload: &Value) -> Option<Vec<String>> {
    let id = payload.get("subscriptionId").and_then(Value::as_str)?;
    let previous = current.replace(id.to_owned()).filter(|old| old != id)?;
    Some(vec![build_release_subscription(&next_req_id("unsub"), &previous)])
}

/// Parses readable agents from a directory page.
fn directory_entries(payload: &Value) -> Option<Vec<(AgentSnapshot, Option<ProjectPlacement>)>> {
    let read = |entry: &Value| {
        let agent = AgentSnapshot::deserialize(entry.get("agent")?).ok()?;
        let project = entry.get("project").and_then(|p| ProjectPlacement::deserialize(p).ok());
        Some((agent, project))
    };
    Some(payload.get("entries")?.as_array()?.iter().filter_map(read).collect())
}

fn response_error(payload: &Value) -> String {
    let error = payload.get("error").and_then(Value::as_str);
    error.unwrap_or("The daemon gave no reason").to_owned()
}

/// Extracts `key` list from search response, or its error.
fn search_result<T: DeserializeOwned>(payload: &Value, key: &str) -> Result<Vec<T>, String> {
    if payload.get("error").is_some_and(|error| !error.is_null())
        || payload.get("available") == Some(&Value::Bool(false))
    {
        return Err(response_error(payload));
    }
    Ok(payload.get(key).and_then(readable).unwrap_or_default())
}

/// The mean colour of an icon, in which strong colours count more than greys.
fn project_icon_color(bytes: &[u8], svg: bool) -> Option<egui::Color32> {
    let mut total = 0u64;
    let mut sum = [0u64; 3];
    let mut sample = |rgb: [u8; 3], alpha: u8| {
        let [r, g, b] = rgb;
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        let weight = u64::from(alpha) * (1 + u64::from(chroma).pow(2));
        total += weight;
        for (sum, channel) in sum.iter_mut().zip(rgb) {
            *sum += weight * u64::from(channel);
        }
    };
    const SIZE: u32 = 32;
    if svg {
        use resvg::{tiny_skia, usvg};
        let options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_string: Box::new(|_, _| None),
                ..Default::default()
            },
            ..Default::default()
        };
        let tree = usvg::Tree::from_data(bytes, &options).ok()?;
        let scale = SIZE as f32 / tree.size().width().max(tree.size().height());
        let mut pixmap = tiny_skia::Pixmap::new(SIZE, SIZE)?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        for pixel in pixmap.pixels() {
            let pixel = pixel.demultiply();
            sample([pixel.red(), pixel.green(), pixel.blue()], pixel.alpha());
        }
    } else {
        let image = image::load_from_memory(bytes).ok()?.thumbnail(SIZE, SIZE).into_rgba8();
        for pixel in image.pixels() {
            let [r, g, b, a] = pixel.0;
            sample([r, g, b], a);
        }
    }
    (total > 0).then(|| {
        let [r, g, b] = sum.map(|channel| (channel / total) as u8);
        egui::Color32::from_rgb(r, g, b)
    })
}

/// Deserializes valid items from a list, skipping malformed ones.
fn readable<T: DeserializeOwned>(list: &Value) -> Option<Vec<T>> {
    let read = |item: &Value| {
        T::deserialize(item)
            .inspect_err(|err| log::warn!("skipped a {}: {err}", std::any::type_name::<T>()))
            .ok()
    };
    Some(list.as_array()?.iter().filter_map(read).collect())
}

/// Pre-parsed events from WebSocket thread to UI thread.
#[derive(Clone, Debug)]
pub enum DaemonEvent {
    Batch(Vec<DaemonEvent>),
    DiffChunk {
        path: String,
        hunks: Vec<u8>,
        done: bool,
    },
    Connecting {
        url: String,
    },
    Connected(ServerInfo),
    Disconnected {
        reason: String,
    },
    /// The time a ping took to the daemon and back.
    Rtt(Duration),
    /// The daemon answered a [`UiCommand::Ask`].
    Answered {
        ask: Ask,
        output: Result<Value, String>,
    },
    /// The queue of an agent changed.
    QueueUpdate(Value),
    BackgroundWork {
        agent_id: String,
        items: Vec<BackgroundWorkItem>,
    },
    /// An unfocused agent that needs attention.
    AttentionRequired {
        agent_id: String,
        reason: AttentionReason,
        body: String,
    },
    /// The files the user chose in the file dialog, or why there is none.
    FilesPicked(Result<Vec<std::path::PathBuf>, String>),
    /// The downscaled base64 PNG chosen for the Owner board avatar, or `Ok(None)` if canceled.
    BoardAvatarPicked(Result<Option<String>, String>),
    /// A notification was clicked. `token` lets the window come to the front.
    AlertOpened {
        target: AlertTarget,
        token: Option<String>,
    },
    DaemonStatus(DaemonStatus),
    LanDiscoveryUpdated {
        peers: Vec<LanDiscoveredPeer>,
        enabled: bool,
        self_fingerprint: Option<String>,
    },
    LanPairingPendingUpdated(Vec<LanPairingIncoming>),
    LanPairingIncoming(LanPairingIncoming),
    LanPairingResolved {
        pairing_id: String,
        outcome: String,
        peer_label: Option<String>,
    },
    LanPairingStarted(LanPairingStarted),
    LanPairingStartFailed {
        error: String,
    },
    LanPairingCompleted(LanPairingResult),
    LanPairingSubmitFailed {
        pairing_id: String,
        error: String,
    },
    RemoteRelayConfigured {
        host_id: String,
        relay_url: String,
        server_id: Option<String>,
        key_fingerprint: Option<String>,
    },
    RemoteRelayFailed {
        host_id: String,
        error: String,
    },
    HostResourcesSnapshot(Value),
    HostResourcesUnsupported(String),
    ProvidersSnapshot(Vec<ProviderSnapshotEntry>),
    ProviderControlsLoaded {
        key: ProviderControlsKey,
        controls: Vec<AgentOptionControl>,
        options: serde_json::Map<String, Value>,
        error: Option<String>,
    },
    AgentsSnapshot(Vec<(AgentSnapshot, Option<ProjectPlacement>)>),
    AgentUpsert(AgentSnapshot, Option<ProjectPlacement>),
    AgentFastDelta(crate::turbopaseo::AgentFastDelta),
    AgentDelta(Box<crate::turbopaseo::AgentDelta>),
    AgentRemove(String),
    ArchiveAnswered { target: ArchiveTarget, result: Result<(), String> },
    DetachAnswered { agent_id: String, result: Result<(), String> },
    AgentCreated { agent: AgentSnapshot, error: Option<String> },
    ArenaCreated { request_id: String, agent: Option<AgentSnapshot>, error: Option<String> },
    ArenaRead { request_id: String, result: Result<TimelinePage, String> },
    WorkspacesSnapshot {
        workspaces: Vec<WorkspaceDescriptor>,
        empty_projects: Vec<ProjectDescriptor>,
    },
    EmptyProjects(Vec<ProjectDescriptor>),
    WorkspaceUpsert(WorkspaceDescriptor),
    WorkspaceFastDelta(crate::turbopaseo::WorkspaceFastDelta),
    WorkspaceDelta(Box<crate::turbopaseo::WorkspaceDelta>),
    WorkspaceRemove {
        id: String,
        empty_project: Option<ProjectDescriptor>,
        removed_project_id: Option<String>,
    },
    TimelineLoaded {
        agent_id: String,
        page: TimelinePage,
    },
    TimelineFailed {
        agent_id: String,
        reason: String,
    },
    /// Agent-graph fetch reply (`None` if unreadable).
    HistoryRead {
        agent_id: String,
        read: Option<HistoryRead>,
    },
    /// A page of the archived agents.
    ArchivedAgentsListed {
        list: Vec<(AgentSnapshot, Option<ProjectPlacement>)>,
        /// No further page follows.
        is_last: bool,
    },
    TimelineStreamItem {
        agent_id: String,
        live: LiveItem,
    },
    /// The history changed in a way that only loading it again shows.
    TimelineReplacement {
        agent_id: String,
    },
    ProviderSubagentsListed {
        parent_agent_id: String,
        subagents: Vec<ProviderSubagentDescriptor>,
        error: Option<String>,
    },
    ProviderSubagentTimelineLoaded {
        parent_agent_id: String,
        subagent_id: String,
        page: TimelinePage,
    },
    ProviderSubagentTimelineFailed {
        parent_agent_id: String,
        subagent_id: String,
        reason: String,
    },
    ProviderSubagentUpsert(ProviderSubagentDescriptor),
    ProviderSubagentTimelineItem {
        parent_agent_id: String,
        subagent_id: String,
        live: LiveItem,
    },
    ProviderSubagentRemove {
        parent_agent_id: String,
        subagent_id: String,
    },
    PermissionRequested {
        agent_id: String,
        request: AgentPermissionRequest,
    },
    PermissionResolved {
        agent_id: String,
        request_id: String,
    },
    FileListLoaded {
        cwd: String,
        path: String,
        entries: Vec<FileEntry>,
        error: Option<String>,
    },
    FileContentLoaded {
        cwd: String,
        path: String,
        content: String,
        error: Option<String>,
    },
    UploadedImageLoaded {
        path: String,
        bytes: Option<Vec<u8>>,
        error: Option<String>,
    },
    FileUploadProgress {
        upload_id: u64,
        file_name: String,
        bytes_sent: u64,
        total_bytes: u64,
    },
    FileUploadFinished {
        upload_id: u64,
        target: UploadTarget,
        result: Result<UploadedFileAttachment, String>,
    },
    DroppedLocalImagesRead {
        images: Vec<(Vec<u8>, bool)>,
        non_image_paths: Vec<std::path::PathBuf>,
        in_new_workspace: bool,
        in_report: bool,
    },
    ClipboardSyncReceived {
        origin_id: String,
        origin_label: Option<String>,
        content_hash: String,
        text: String,
        byte_length: usize,
        sent_at_ms: u64,
    },
    CheckoutStatus(CheckoutStatus),
    DiffLoaded {
        cwd: String,
        compare: DiffCompare,
        epoch: u64,
        files: Vec<ParsedDiffFile>,
        error: Option<String>,
        /// The lines of the files are there too, not only their names.
        complete: bool,
    },
    DiffListed {
        cwd: String,
        compare: DiffCompare,
        epoch: u64,
        files: Vec<ParsedDiffFile>,
        incremental: bool,
    },
    DiffBodies {
        cwd: String,
        compare: DiffCompare,
        epoch: u64,
        updates: Vec<(String, Vec<DiffHunk>)>,
    },
    DiffFinished {
        cwd: String,
        compare: DiffCompare,
        epoch: u64,
        omitted: Vec<String>,
        error: Option<String>,
    },
    TerminalsListed {
        cwd: Option<String>,
        terminals: Vec<TerminalInfo>,
    },
    /// The daemon cannot reach the terminals of `cwd`.
    TerminalsRefused { cwd: String, error: String },
    TerminalCreated { cwd: String, quick: Option<crate::protocol::QuickTerminalTarget>, result: Result<TerminalInfo, String> },
    TerminalClosed { terminal_id: String, success: bool },
    TerminalFrame { generation: u64, frame: crate::protocol::TerminalFrame },
    TerminalResumed {
        generation: u64,
        stream_epoch: Option<String>,
        stream_offset: Option<u64>,
    },
    TerminalEnded { generation: u64, error: Option<String> },
    PluginsListed(Vec<PluginListItem>),
    PluginCatalogLoaded(Vec<PluginCatalogEntry>),
    PluginLogsLoaded {
        plugin_id: String,
        entries: Vec<PluginLogEntry>,
    },
    ProjectsListed(Vec<ProjectDescriptor>),
    ProjectUpsert(ProjectDescriptor),
    ProjectRemoved(String),
    ProjectIconLoaded {
        project_id: String,
        mime_type: String,
        bytes: Arc<[u8]>,
        color: Option<egui::Color32>,
    },
    ProjectIconCleared(String),
    PluginRpcResponse {
        plugin_id: String,
        method: String,
        refresh_usage: bool,
        output: Value,
    },
    PluginRpcFailed {
        plugin_id: String,
        method: String,
        refresh_usage: bool,
        reason: String,
    },
    CuaPicture {
        call: u64,
        result: Result<crate::cua::Picture, String>,
    },
    PluginCallAnswered {
        plugin_id: String,
        method: String,
        call: u64,
        output: Result<Value, String>,
    },
    PluginSubscription {
        plugin_id: String,
        sub: u64,
        news: PluginNews,
    },
    BoardFeed {
        watch: u64,
        result: Result<crate::board::Feed, String>,
    },
    CuaStatus {
        watch: u64,
        result: Result<crate::cua::CuaStatus, String>,
    },
    ManagerEvent {
        watch: u64,
        result: Result<Value, String>,
    },
    PluginSettingsChanged {
        plugin_id: String,
        settings_id: String,
    },
    PluginNotification(PluginNotification),
    DaemonConfigLoaded(DaemonConfig),
    DaemonConfigSaveFailed {
        error: String,
    },
    PermissionRespondFailed {
        agent_id: String,
        request_id: String,
        error: String,
    },
    WorkspacePinFailed {
        workspace_id: String,
        pinned: bool,
        error: String,
    },
    CancelAgentFailed {
        agent_id: String,
        error: String,
    },
    /// Emitted when TP3 delta-resume reconnects without a full agents/workspaces snapshot
    /// so subsystems waiting for directory readiness (`Spydr`, `BugReports`) resume.
    SessionResumed,
    LocalSpeechModelsLoaded(Result<Vec<LocalSpeechModel>, String>),
    LocalSpeechModelActionFailed(String),
    AgentSkillsReconciled { installed: usize },
    /// The daemon took a message, or refused it for the reason in `error`.
    MessageAnswered {
        client_message_id: String,
        /// It waits for the running turn to end.
        queued: bool,
        error: Option<String>,
    },
    /// The daemon answered a provider switch request.
    ProviderSwitchAnswered {
        client_message_id: String,
        queued: bool,
        committed: bool,
        error: Option<String>,
    },
    /// The daemon answered a model, mode, or thinking change request (or the connection dropped).
    AgentControlAnswered {
        request_id: String,
        error: Option<String>,
        notice: Option<String>,
    },
    SchedulesListed(Vec<ScheduleSummary>),
    SchedulesFailed(String),
    /// The editor's schedule was stored, or why not.
    ScheduleSaved(Result<ScheduleSummary, String>),
    ScheduleUpdated {
        schedule: ScheduleSummary,
        runs: Option<Vec<ScheduleRun>>,
    },
    ScheduleDeleted(String),
    ScheduleLogsLoaded {
        schedule_id: String,
        runs: Vec<ScheduleRun>,
    },
    ScheduleLogsFailed {
        schedule_id: String,
        reason: String,
    },
    ScheduleActionFailed {
        schedule_id: String,
        reason: String,
    },
    WorkspaceCreated {
        workspace: WorkspaceDescriptor,
        agent: Option<AgentSnapshot>,
        /// Why the workspace has no agent.
        error: Option<String>,
    },
    /// Neither the workspace nor the agent was made.
    CreateFailed(String),
    ProjectAdded(ProjectDescriptor),
    ProjectAddFailed(String),
    GithubReposLoaded {
        query: String,
        found: Result<Vec<GithubRepoItem>, String>,
    },
    DirectorySuggestionsLoaded {
        query: String,
        found: Result<Vec<String>, String>,
    },
    BranchSuggestionsLoaded {
        cwd: String,
        query: String,
        found: Result<Vec<BranchItem>, String>,
    },
    DictationAck {
        dictation_id: String,
        ack_seq: i64,
    },
    DictationFinishAccepted {
        dictation_id: String,
        timeout_ms: u64,
    },
    DictationPartial {
        dictation_id: String,
        text: String,
    },
    DictationFinal {
        dictation_id: String,
        text: String,
    },
    DictationError {
        dictation_id: String,
        error: String,
        retryable: bool,
    },
    BrowserHostRegistered {
        label: String,
    },
    ErrorBanner(String),
}

pub struct DaemonClientHandle {
    pub cmd_tx: mpsc::UnboundedSender<UiCommand>,
    pub event_rx: Receiver<DaemonEvent>,
}

impl DaemonClientHandle {
    pub fn send(&self, cmd: UiCommand) {
        let _ = self.cmd_tx.send(cmd);
    }
}

/// The address as `DaemonEvent::Connecting` names it. A relay link holds a key.
pub fn shown_address(url: &str) -> String {
    let relay = crate::connection::Connection::parse(url).is_ok_and(|target| target.relay.is_some());
    if relay { "Paseo relay".into() } else { url.to_owned() }
}

/// Spawns the background Tokio WebSocket client thread.
pub fn spawn_daemon_client(
    initial_url: String,
    initial_password: Option<String>,
    egui_ctx: egui::Context,
    browser_host: Option<crate::browser::BrowserHandle>,
) -> DaemonClientHandle {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = unbounded();

    std::thread::Builder::new()
        .name("paseo-ws-client".into())
        .spawn(move || {
            perf::boost_io_thread_priority();
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .on_thread_start(perf::boost_io_thread_priority)
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(run_client_loop(
                initial_url,
                initial_password,
                cmd_rx,
                event_tx,
                egui_ctx,
                browser_host,
            ));
        })
        .expect("spawn paseo-ws-client");

    DaemonClientHandle { cmd_tx, event_rx }
}

fn emit_daemon_config(payload: &Value, tx: &Sender<DaemonEvent>, ctx: &egui::Context) {
    match payload.get("config").map(DaemonConfig::deserialize) {
        Some(Ok(config)) => emit(tx, ctx, DaemonEvent::DaemonConfigLoaded(config.normalize())),
        Some(Err(err)) => log::warn!("cannot read the settings of the daemon: {err}"),
        None => {}
    }
}

/// Mock connection capturing outbound messages.
#[cfg(feature = "bench")]
pub struct Replay {
    tx: Sender<DaemonEvent>,
    requests: Requests,
}

#[cfg(feature = "bench")]
impl Replay {
    pub fn new() -> (Self, Receiver<DaemonEvent>) {
        let (tx, rx) = unbounded();
        (Self { tx, requests: Requests::default() }, rx)
    }

    pub fn receive(&mut self, text: &str, ctx: &egui::Context) {
        handle_inbound_text(text, &self.tx, ctx, &mut self.requests);
    }
}

/// Another client, such as the `paseo-yolo` plugin, answered this permission request first.
/// Providers word the refusal differently, and binary errors omit the request type.
fn permission_already_answered(request_id: &str, reason: &str) -> bool {
    reason.contains("No pending ") && reason.ends_with(&format!("permission request with id '{request_id}'"))
}

fn emit_uploaded_image_result(
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    path: String,
    content: String,
    error: Option<String>,
) {
    use base64::Engine as _;
    let (bytes, error) = if let Some(err) = error {
        (None, Some(err))
    } else if content.is_empty() {
        (None, Some("Empty image response".to_owned()))
    } else {
        match base64::engine::general_purpose::STANDARD.decode(content.trim()) {
            Ok(decoded) => (Some(decoded), None),
            Err(err) => (None, Some(format!("Invalid image data: {err}"))),
        }
    };
    emit(tx, ctx, DaemonEvent::UploadedImageLoaded { path, bytes, error });
}

fn emit(tx: &Sender<DaemonEvent>, ctx: &egui::Context, ev: DaemonEvent) {
    let _ = tx.send(ev);
    crate::pane::wake_for_events(ctx);
}

fn prepare_upload_on_worker(
    upload_id: u64,
    target: UploadTarget,
    source: UploadSource,
) -> Result<PreparedUpload, String> {
    let now_iso = jiff::Timestamp::now().to_string();
    match source {
        UploadSource::Bytes {
            file_name,
            mime_type,
            bytes,
        } => {
            if bytes.len() as u64 > MAX_REMOTE_UPLOAD_BYTES {
                return Err(format!(
                    "{file_name} exceeds the {} MiB upload limit",
                    MAX_REMOTE_UPLOAD_BYTES / (1024 * 1024)
                ));
            }
            let file_name = if file_name.trim().is_empty() {
                "upload.bin".to_owned()
            } else {
                file_name
            };
            let mime_type = if mime_type.trim().is_empty() {
                "application/octet-stream".to_owned()
            } else {
                mime_type
            };
            Ok(PreparedUpload {
                upload_id,
                target,
                file_name,
                mime_type,
                modified_at: now_iso,
                bytes,
            })
        }
        UploadSource::Path(path) => {
            let meta = std::fs::metadata(&path)
                .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            if !meta.is_file() {
                return Err(format!("{} is not a regular file", path.display()));
            }
            let size = meta.len();
            if size > MAX_REMOTE_UPLOAD_BYTES {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file");
                return Err(format!(
                    "{name} exceeds the {} MiB upload limit",
                    MAX_REMOTE_UPLOAD_BYTES / (1024 * 1024)
                ));
            }
            let bytes = std::fs::read(&path)
                .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("upload")
                .to_owned();
            let mime_type = crate::clipboard::infer_mime_type(&path).to_owned();
            let modified_at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| jiff::Timestamp::from_millisecond(d.as_millis() as i64).ok())
                .map_or(now_iso, |ts| ts.to_string());
            Ok(PreparedUpload {
                upload_id,
                target,
                file_name,
                mime_type,
                modified_at,
                bytes: Arc::from(bytes),
            })
        }
    }
}

async fn stream_prepared_upload(
    socket: &mut DaemonSocket,
    request_id: &str,
    prep: &PreparedUpload,
    event_tx: &Sender<DaemonEvent>,
    egui_ctx: &egui::Context,
) -> Result<(), String> {
    let total_bytes = prep.bytes.len() as u64;
    let req_json = build_file_upload_request(
        request_id,
        &prep.file_name,
        &prep.mime_type,
        total_bytes,
        &prep.modified_at,
    );
    socket.send_json(req_json).await.map_err(|e| error_text(&e))?;

    let begin = encode_file_transfer_begin(
        request_id,
        &prep.file_name,
        &prep.mime_type,
        total_bytes,
        &prep.modified_at,
    )?;
    socket
        .send(Message::Binary(begin.into()))
        .await
        .map_err(|e| error_text(&e))?;

    emit(
        event_tx,
        egui_ctx,
        DaemonEvent::FileUploadProgress {
            upload_id: prep.upload_id,
            file_name: prep.file_name.clone(),
            bytes_sent: 0,
            total_bytes,
        },
    );

    let mut bytes_sent = 0u64;
    let mut since_progress = 0usize;
    for chunk in prep.bytes.chunks(FILE_UPLOAD_CHUNK_BYTES) {
        let frame = encode_file_transfer_chunk(request_id, chunk)?;
        socket
            .send(Message::Binary(frame.into()))
            .await
            .map_err(|e| error_text(&e))?;
        bytes_sent += chunk.len() as u64;
        since_progress += chunk.len();
        if since_progress >= 256 * 1024 || bytes_sent == total_bytes {
            since_progress = 0;
            emit(
                event_tx,
                egui_ctx,
                DaemonEvent::FileUploadProgress {
                    upload_id: prep.upload_id,
                    file_name: prep.file_name.clone(),
                    bytes_sent,
                    total_bytes,
                },
            );
        }
        tokio::task::yield_now().await;
    }

    let end = encode_file_transfer_end(request_id)?;
    socket
        .send(Message::Binary(end.into()))
        .await
        .map_err(|e| error_text(&e))?;
    Ok(())
}

fn spawn_read_dropped_local_images(
    paths: Vec<std::path::PathBuf>,
    in_new_workspace: bool,
    in_report: bool,
    event_tx: Sender<DaemonEvent>,
    egui_ctx: egui::Context,
) {
    tokio::task::spawn_blocking(move || {
        let mut images = Vec::new();
        let mut non_image_paths = Vec::new();
        for path in paths {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if crate::clipboard::is_image_path(&path)
                && let Ok(raw) = std::fs::read(&path)
            {
                images.push((raw, ext == "png"));
            } else {
                non_image_paths.push(path);
            }
        }
        emit(
            &event_tx,
            &egui_ctx,
            DaemonEvent::DroppedLocalImagesRead {
                images,
                non_image_paths,
                in_new_workspace,
                in_report,
            },
        );
    });
}

/// [`emit`] for all that came at once. It takes one frame.
pub fn deliver(tx: &Sender<DaemonEvent>, ctx: &egui::Context, mut batch: Vec<DaemonEvent>) {
    match batch.len() {
        0 => {}
        1 => emit(tx, ctx, batch.remove(0)),
        _ => emit(tx, ctx, DaemonEvent::Batch(batch)),
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct CachedAgentRow {
    id: String,
    provider: String,
    cwd: String,
    workspace_id: Option<String>,
    model: Option<String>,
    status: String,
    title: Option<String>,
    created_at: Option<String>,
    updated_at: Option<String>,
    requires_attention: Option<bool>,
    archived_at: Option<String>,
    background: Option<bool>,
}

impl CachedAgentRow {
    fn from_snapshot(a: &AgentSnapshot) -> Self {
        Self {
            id: a.id.clone(),
            provider: a.provider.clone(),
            cwd: a.cwd.clone(),
            workspace_id: a.workspace_id.clone(),
            model: a.model.clone(),
            status: a.status.clone(),
            title: a.title.clone(),
            created_at: a.created_at.clone(),
            updated_at: a.updated_at.clone(),
            requires_attention: a.requires_attention,
            archived_at: a.archived_at.clone(),
            background: a.background,
        }
    }

    fn into_snapshot(self) -> AgentSnapshot {
        AgentSnapshot {
            id: self.id,
            provider: self.provider,
            cwd: self.cwd,
            workspace_id: self.workspace_id,
            model: self.model,
            status: self.status,
            title: self.title,
            created_at: self.created_at,
            updated_at: self.updated_at,
            requires_attention: self.requires_attention,
            archived_at: self.archived_at,
            background: self.background,
            ..AgentSnapshot::default()
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct CachedWorkspaceRow {
    id: String,
    project_id: Option<String>,
    project_display_name: Option<String>,
    project_custom_name: Option<String>,
    project_root_path: Option<String>,
    workspace_directory: Option<String>,
    worktree_slug: Option<String>,
    project_kind: Option<String>,
    workspace_kind: String,
    name: String,
    title: Option<String>,
    branch: Option<String>,
    pinned_at: Option<String>,
    background: Option<bool>,
    status: String,
    activity_at: Option<String>,
    created_at: Option<String>,
}

impl CachedWorkspaceRow {
    fn from_descriptor(w: &WorkspaceDescriptor) -> Self {
        Self {
            id: w.id.clone(),
            project_id: w.project_id.clone(),
            project_display_name: w.project_display_name.clone(),
            project_custom_name: w.project_custom_name.clone(),
            project_root_path: w.project_root_path.clone(),
            workspace_directory: w.workspace_directory.clone(),
            worktree_slug: w.worktree_slug.clone(),
            project_kind: w.project_kind.clone(),
            workspace_kind: w.workspace_kind.clone(),
            name: w.name.clone(),
            title: w.title.clone(),
            branch: w.branch.clone(),
            pinned_at: w.pinned_at.clone(),
            background: w.background,
            status: w.status.clone(),
            activity_at: w.activity_at.clone(),
            created_at: w.created_at.clone(),
        }
    }

    fn into_descriptor(self) -> WorkspaceDescriptor {
        WorkspaceDescriptor {
            id: self.id,
            project_id: self.project_id,
            project_display_name: self.project_display_name,
            project_custom_name: self.project_custom_name,
            project_root_path: self.project_root_path,
            workspace_directory: self.workspace_directory,
            worktree_slug: self.worktree_slug,
            project_kind: self.project_kind,
            workspace_kind: self.workspace_kind,
            name: self.name,
            title: self.title,
            branch: self.branch,
            pinned_at: self.pinned_at,
            background: self.background,
            status: self.status,
            activity_at: self.activity_at,
            created_at: self.created_at,
            ..WorkspaceDescriptor::default()
        }
    }
}

fn snapshot_cache_db_path() -> Option<std::path::PathBuf> {
    if cfg!(test) || std::env::var("TPUI_RESUME_CACHE").as_deref() == Ok("0") {
        return None;
    }
    let home = std::env::var("PASEO_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|s| !s.is_empty())
                .map(|h| std::path::PathBuf::from(h).join(".paseo"))
                .filter(|p| p.is_absolute())
        })?;
    Some(home.join("tp3-snapshot-cache.db"))
}

fn open_snapshot_cache_db() -> Option<rusqlite::Connection> {
    let path = snapshot_cache_db_path()?;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true).append(true).mode(0o600);
        let _ = opts.open(&path);
    }
    let conn = rusqlite::Connection::open(&path).ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(50));
    let _ = conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA temp_store=MEMORY;
         PRAGMA cache_size=-8192;
         PRAGMA mmap_size=33554432;
         CREATE TABLE IF NOT EXISTS tp3_snapshots (
           url TEXT PRIMARY KEY,
           epoch TEXT NOT NULL,
           seq INTEGER NOT NULL,
           saved_at_ms INTEGER NOT NULL,
           agents_z BLOB NOT NULL,
           workspaces_z BLOB NOT NULL
         );",
    );
    let _ = conn.pragma_update(None, "mmap_size", 67_108_864_i64);
    Some(conn)
}

fn open_snapshot_cache_db_ro() -> Option<rusqlite::Connection> {
    let path = snapshot_cache_db_path()?;
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = rusqlite::Connection::open_with_flags(&path, flags).ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(50));
    crate::timeline_cache::configure_read_only_db(&conn, 8_192, true);
    Some(conn)
}

fn deflate_bytes(raw: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write as _;
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(raw).ok()?;
    enc.finish().ok()
}

fn inflate_bytes(z: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut dec = flate2::read::DeflateDecoder::new(z);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).ok()?;
    Some(out)
}

fn load_sqlite_snapshot(
    url: &str,
) -> Option<(String, u64, Vec<CachedAgentRow>, Vec<CachedWorkspaceRow>)> {
    let conn = open_snapshot_cache_db_ro()?;
    let (epoch, seq, saved_at_ms, agents_z, ws_z): (String, i64, i64, Vec<u8>, Vec<u8>) = conn
        .query_row(
            "SELECT epoch, seq, saved_at_ms, agents_z, workspaces_z FROM tp3_snapshots WHERE url = ?1",
            [url],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .ok()?;
    if now_millis().saturating_sub(saved_at_ms.max(0) as u64) > 10 * 60 * 1000 {
        return None;
    }
    let agents_raw = inflate_bytes(&agents_z)?;
    let ws_raw = inflate_bytes(&ws_z)?;
    let agents: Vec<CachedAgentRow> = serde_json::from_slice(&agents_raw).ok()?;
    let workspaces: Vec<CachedWorkspaceRow> = serde_json::from_slice(&ws_raw).ok()?;
    Some((epoch, seq.max(0) as u64, agents, workspaces))
}

fn save_sqlite_snapshot_async(
    url: String,
    epoch: Option<String>,
    seq: u64,
    agents: Vec<CachedAgentRow>,
    workspaces: Vec<CachedWorkspaceRow>,
) {
    let Some(epoch) = epoch else { return };
    if seq == 0 || (agents.is_empty() && workspaces.is_empty()) {
        return;
    }
    std::thread::spawn(move || {
        let Some(conn) = open_snapshot_cache_db() else { return };
        let Ok(a_raw) = serde_json::to_vec(&agents) else { return };
        let Ok(w_raw) = serde_json::to_vec(&workspaces) else { return };
        let (Some(a_z), Some(w_z)) = (deflate_bytes(&a_raw), deflate_bytes(&w_raw)) else { return };
        let _ = conn.execute(
            "INSERT INTO tp3_snapshots (url, epoch, seq, saved_at_ms, agents_z, workspaces_z)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(url) DO UPDATE SET
               epoch = excluded.epoch,
               seq = excluded.seq,
               saved_at_ms = excluded.saved_at_ms,
               agents_z = excluded.agents_z,
               workspaces_z = excluded.workspaces_z",
            rusqlite::params![url, epoch, seq as i64, now_millis() as i64, a_z, w_z],
        );
    });
}

async fn run_client_loop(
    mut url: String,
    mut password: Option<String>,
    mut cmd_rx: mpsc::UnboundedReceiver<UiCommand>,
    event_tx: Sender<DaemonEvent>,
    egui_ctx: egui::Context,
    browser_host: Option<crate::browser::BrowserHandle>,
) {
    let client_id = format!("tpui-{}", now_millis());
    let mut backoff = Duration::from_millis(250);
    let (browser_reply_tx, mut browser_reply_rx) = mpsc::unbounded_channel::<String>();
    let (upload_ready_tx, mut upload_ready_rx) = mpsc::unbounded_channel::<PreparedUploadOutcome>();
    let mut requests = Requests {
        browser_host,
        browser_reply_tx: Some(browser_reply_tx),
        ..Requests::default()
    };
    if let Some((epoch, seq, agents, workspaces)) = load_sqlite_snapshot(&url) {
        requests.resume_epoch = Some(epoch);
        requests.resume_seq = seq;
        if !agents.is_empty() || !workspaces.is_empty() {
            requests.cached_agents = agents.clone();
            requests.cached_workspaces = workspaces.clone();
            requests.had_agents_snapshot = true;
            requests.had_workspaces_snapshot = true;
            let hydrated_ws: Vec<WorkspaceDescriptor> =
                workspaces.into_iter().map(CachedWorkspaceRow::into_descriptor).collect();
            let hydrated_ag: Vec<(AgentSnapshot, Option<ProjectPlacement>)> = agents
                .into_iter()
                .map(|a| (a.into_snapshot(), None))
                .collect();
            emit(
                &event_tx,
                &egui_ctx,
                DaemonEvent::Batch(vec![
                    DaemonEvent::WorkspacesSnapshot {
                        workspaces: hydrated_ws,
                        empty_projects: Vec::new(),
                    },
                    DaemonEvent::AgentsSnapshot(hydrated_ag),
                ]),
            );
        }
    }

    loop {
        emit(
            &event_tx,
            &egui_ctx,
            DaemonEvent::Connecting {
                url: shown_address(&url),
            },
        );

        match DaemonSocket::connect(&url, password.as_deref()).await {
            Ok((mut socket, daemon_password)) => {
                backoff = Duration::from_millis(250);

                // 1. Send hello handshake immediately (with persistent Ed25519 device key).
                let pinned_key = crate::connection::Connection::parse(&url)
                    .ok()
                    .and_then(|conn| conn.relay)
                    .map(|r| base64::engine::general_purpose::STANDARD.encode(r.key));

                // 1. Send hello handshake immediately.
                let host_id = requests
                    .browser_host
                    .as_ref()
                    .map(|h| (h.identity.label.as_str(), h.identity.instance_id.as_str()));
                let resume = requests
                    .has_directory_bootstrap()
                    .then(|| {
                        requests
                            .resume_epoch
                            .as_deref()
                            .map(|ep| (ep, requests.resume_seq))
                    })
                    .flatten();
                let want_shm = socket.is_unix_tp3()
                    && std::env::var("TPUI_DISABLE_SHM").as_deref() != Ok("1");
                let dev = crate::device_auth::DeviceIdentity::global();
                let hello = build_hello_with_device(
                    &client_id,
                    daemon_password.as_deref(),
                    host_id,
                    resume,
                    want_shm,
                    Some((dev.public_key_b64(), dev.label())),
                );
                if socket.send(Message::Text(hello.into())).await.is_err() {
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::Disconnected {
                            reason: "Failed to send hello handshake".into(),
                        },
                    );
                    tokio::time::sleep(backoff).await;
                    continue;
                }

                let mut ping_interval = tokio::time::interval(Duration::from_secs(15));
                ping_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                ping_interval.tick().await; // skip immediate first tick
                let mut latency_interval = tokio::time::interval(Duration::from_secs(1));
                latency_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                latency_interval.tick().await;

                let mut reconnect_requested = false;
                let mut disconnected_emitted = false;
                requests.forget_requests();
                requests.pinned_daemon_public_key_b64 = pinned_key;
                // Unanswered deduplicated messages are NOT sent here: they wait until
                // `hello.challenge` pinned-key verification and `server_info` confirm the
                // authenticated daemon matches their originating `server_id`.

                let mut rx_scratch: Vec<u8> = Vec::with_capacity(16384);
                let mut cmd_burst: Vec<UiCommand> = Vec::with_capacity(16);
                let mut pending_ops: Vec<TpC2sOp> = Vec::with_capacity(16);
                let mut last_inbound_at = Instant::now();
                let mut last_tick_mono = Instant::now();
                let mut last_tick_wall_ms = now_millis();
                let mut wake_probe: Option<(Instant, Instant)> = None;

                loop {
                    tokio::select! {
                        biased;
                        maybe_cmd = cmd_rx.recv() => {
                            let Some(cmd) = maybe_cmd else {
                                return; // UI dropped
                            };
                            // Drain all immediately queued commands and coalesce bursts into one batch frame.
                            cmd_burst.clear();
                            cmd_burst.push(cmd);
                            while let Ok(mut next) = cmd_rx.try_recv() {
                                if let (
                                    Some(UiCommand::SendTerminalInput { terminal_id: prev_tid, data: prev_data }),
                                    UiCommand::SendTerminalInput { terminal_id: next_tid, data: next_data },
                                ) = (cmd_burst.last_mut(), &next)
                                    && prev_tid == next_tid
                                {
                                    prev_data.push_str(next_data);
                                    continue;
                                }
                                if matches!(cmd_burst.last(), Some(UiCommand::Presence(_)))
                                    && matches!(next, UiCommand::Presence(_))
                                {
                                    *cmd_burst.last_mut().unwrap() = next;
                                    continue;
                                }
                                if matches!(cmd_burst.last(), Some(UiCommand::SetActiveWorkspace(_)))
                                    && matches!(next, UiCommand::SetActiveWorkspace(_))
                                {
                                    *cmd_burst.last_mut().unwrap() = next;
                                    continue;
                                }
                                if matches!(cmd_burst.last(), Some(UiCommand::SubscribeTimelines { .. }))
                                    && matches!(next, UiCommand::SubscribeTimelines { .. })
                                {
                                    *cmd_burst.last_mut().unwrap() = next;
                                    continue;
                                }
                                if let (
                                    Some(UiCommand::ResizeTerminal { terminal_id: prev_tid, claim: claimed, .. }),
                                    UiCommand::ResizeTerminal { terminal_id: next_tid, claim, .. },
                                ) = (cmd_burst.last(), &mut next)
                                    && prev_tid == next_tid
                                {
                                    *claim |= claimed;
                                    *cmd_burst.last_mut().unwrap() = next;
                                    continue;
                                }
                                cmd_burst.push(next);
                                if cmd_burst.len() >= 128 {
                                    break;
                                }
                            }
                            let mut send_failed = false;
                            pending_ops.clear();
                            for mut cmd in cmd_burst.drain(..) {
                            let images = match &mut cmd {
                                UiCommand::SendMessage { images, .. } => Some(images),
                                UiCommand::SwitchProvider(params) => Some(&mut params.images),
                                UiCommand::CreateAgent(params) => Some(&mut params.images),
                                UiCommand::CreateWorkspace(params) => {
                                    params.agent.as_mut().map(|agent| &mut agent.images)
                                }
                                _ => None,
                            };
                            if let Some(images) = images
                                && let Err(error) = crate::prompt_image::prepare(images)
                            {
                                if let Some(answer) = command_error(cmd, error) {
                                    emit(&event_tx, &egui_ctx, answer);
                                }
                                continue;
                            }
                            match cmd {
                                UiCommand::Reconnect { url: new_url, password: new_pw } => {
                                    let host_changed = new_url != url;
                                    url = new_url;
                                    password = new_pw;
                                    requests.reset_for_host_switch(host_changed);
                                    reconnect_requested = true;
                                    let _ = socket.close().await;
                                    send_failed = true;
                                    break;
                                }
                                UiCommand::LanDiscoveryRefresh => {
                                    let req_id = next_req_id("landisc");
                                    pending_ops.push(TpC2sOp::RawJson(build_lan_discovery_list(
                                        &req_id, true, true,
                                    )));
                                }
                                UiCommand::LanPairingStart { discovery_id, include_relay } => {
                                    let req_id = next_req_id("lanpair_start");
                                    requests.lan_pairing_starts.insert(req_id.clone(), ());
                                    pending_ops.push(TpC2sOp::RawJson(build_lan_pairing_start(
                                        &req_id,
                                        &discovery_id,
                                        include_relay,
                                    )));
                                }
                                UiCommand::LanPairingSubmitPin { pairing_id, pin, include_relay } => {
                                    let req_id = next_req_id("lanpair_pin");
                                    requests.lan_pairing_submits.insert(req_id.clone(), pairing_id.clone());
                                    let dev = crate::device_auth::DeviceIdentity::global();
                                    pending_ops.push(TpC2sOp::RawJson(build_lan_pairing_submit_pin(
                                        &req_id,
                                        &pairing_id,
                                        &pin,
                                        include_relay,
                                        Some(dev.public_key_b64()),
                                        Some(dev.label()),
                                    )));
                                }
                                UiCommand::LanPairingCancel { pairing_id } => {
                                    let req_id = next_req_id("lanpair_cancel");
                                    pending_ops.push(TpC2sOp::RawJson(build_lan_pairing_cancel(
                                        &req_id,
                                        &pairing_id,
                                    )));
                                }
                                UiCommand::AddRelayToRemote {
                                    host_id,
                                    target_url,
                                    password: remote_pw,
                                    expected_server_id,
                                } => {
                                    spawn_add_relay_to_remote(
                                        host_id,
                                        target_url,
                                        remote_pw,
                                        expected_server_id,
                                        event_tx.clone(),
                                        egui_ctx.clone(),
                                    );
                                }
                                UiCommand::RefreshAll => {
                                    let sched_req = next_req_id("sched_list");
                                    requests.schedules.insert(sched_req.clone(), ScheduleRequest::List);
                                    pending_ops.extend([
                                        TpC2sOp::FetchWorkspaces { request_id: next_req_id("workspaces") },
                                        TpC2sOp::FetchAgents { request_id: next_req_id("agents") },
                                        TpC2sOp::SimpleReq { kind: simple_req::PROJECT_LIST, request_id: next_req_id("projlist") },
                                        TpC2sOp::SimpleReq { kind: simple_req::GET_PROVIDERS_SNAPSHOT, request_id: next_req_id("prov") },
                                        TpC2sOp::SimpleReq { kind: simple_req::DAEMON_GET_STATUS, request_id: next_req_id("status") },
                                        TpC2sOp::SimpleReq { kind: simple_req::PLUGIN_LIST, request_id: next_req_id("plist") },
                                        TpC2sOp::SimpleReq { kind: simple_req::SCHEDULE_LIST, request_id: sched_req },
                                    ]);
                                }
                                UiCommand::DetachAgent(agent_id) => {
                                    let request_id = next_req_id("detach");
                                    let message = crate::protocol::wrap_session(json!({
                                        "type": "agent.detach.request",
                                        "agentId": agent_id,
                                        "requestId": request_id,
                                    }));
                                    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
                                    requests.detaches.insert(request_id, (agent_id, deadline));
                                    pending_ops.push(TpC2sOp::RawJson(message));
                                }
                                UiCommand::UpdateAgentMetadata { agent_id, patch } => {
                                    let request_id = next_req_id("meta");
                                    let message = crate::protocol::wrap_session(json!({
                                        "type": "agent.metadata.update.request",
                                        "agentId": agent_id,
                                        "patch": patch,
                                        "requestId": request_id,
                                    }));
                                    pending_ops.push(TpC2sOp::RawJson(message));
                                }
                                UiCommand::Archive(target) => {
                                    pending_ops.push(TpC2sOp::RawJson(requests.archive(target)));
                                }
                                UiCommand::Ask(ask) => {
                                    let req_id = next_req_id("ask");
                                    let payload = ask.message(&req_id);
                                    requests.asks.insert(req_id, ask);
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::SetAlerts(on) => {
                                    requests.no_alerts = !on;
                                    pending_ops.push(TpC2sOp::RawJson(
                                        build_set_event_subscriptions_with_clipboard(
                                            &next_req_id("subev"),
                                            on,
                                            requests.clipboard_sync_wanted
                                                && requests.clipboard_sync_supported,
                                        ),
                                    ));
                                }
                                UiCommand::SetClipboardSync(wanted) => {
                                    requests.clipboard_sync_wanted = wanted;
                                    if requests.clipboard_sync_supported {
                                        pending_ops.push(TpC2sOp::RawJson(
                                            build_set_event_subscriptions_with_clipboard(
                                                &next_req_id("subev"),
                                                !requests.no_alerts,
                                                wanted,
                                            ),
                                        ));
                                    }
                                }
                                UiCommand::ClipboardSyncPublish {
                                    origin_id,
                                    origin_label,
                                    content_hash,
                                    text,
                                    sent_at_ms,
                                } => {
                                    if requests.clipboard_sync_supported {
                                        pending_ops.push(TpC2sOp::RawJson(
                                            build_clipboard_sync_publish(
                                                &origin_id,
                                                origin_label.as_deref(),
                                                &content_hash,
                                                &text,
                                                sent_at_ms,
                                            ),
                                        ));
                                    }
                                }
                                UiCommand::UploadFile { upload_id, target, source } => {
                                    let ready_tx = upload_ready_tx.clone();
                                    tokio::task::spawn_blocking(move || {
                                        let result = prepare_upload_on_worker(
                                            upload_id,
                                            target.clone(),
                                            source,
                                        );
                                        let _ = ready_tx.send(PreparedUploadOutcome {
                                            upload_id,
                                            target,
                                            result,
                                        });
                                    });
                                }
                                UiCommand::ReadDroppedLocalImages {
                                    paths,
                                    in_new_workspace,
                                    in_report,
                                } => {
                                    spawn_read_dropped_local_images(
                                        paths,
                                        in_new_workspace,
                                        in_report,
                                        event_tx.clone(),
                                        egui_ctx.clone(),
                                    );
                                }
                                UiCommand::PlayFor(band) => requests.band = band,
                                UiCommand::ShowAlert(alert) => alerts::show(alert, &event_tx, &egui_ctx),
                                UiCommand::PickFiles => crate::file_dialog::open(&event_tx, &egui_ctx),
                                UiCommand::PickBoardAvatar => crate::file_dialog::open_avatar(&event_tx, &egui_ctx),
                                UiCommand::DismissAlert { agent_id } => alerts::dismiss(&agent_id),
                                UiCommand::Presence(presence) => {
                                    requests.presence = presence;
                                    requests.active_at = now_millis();
                                    // Short form omits terminal field.
                                    if requests.presence.terminal_id.is_some() {
                                        pending_ops.push(TpC2sOp::RawJson(requests.heartbeat()));
                                        continue;
                                    }
                                    let (agent_id, focused, active_at) = requests.heartbeat_fields();
                                    pending_ops.push(TpC2sOp::Heartbeat {
                                        focused_agent_id: agent_id.map(str::to_owned),
                                        app_visible: focused,
                                        last_activity_at: crate::turbopaseo::format_iso_ms(active_at as i64),
                                    });
                                }
                                UiCommand::SetActiveWorkspace(ws_id) => {
                                    requests.active_workspace_id = ws_id;
                                }
                                UiCommand::ListSchedules => {
                                    let req_id = next_req_id("sched_list");
                                    requests.schedules.insert(req_id.clone(), ScheduleRequest::List);
                                    pending_ops.push(TpC2sOp::SimpleReq {
                                        kind: simple_req::SCHEDULE_LIST,
                                        request_id: req_id,
                                    });
                                }
                                UiCommand::FetchScheduleLogs { schedule_id } => {
                                    let req_id = next_req_id("sched_logs");
                                    let payload = build_schedule_logs(&req_id, &schedule_id);
                                    requests.schedules.insert(req_id, ScheduleRequest::Logs(schedule_id));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::PauseSchedule { schedule_id } => {
                                    let req_id = next_req_id("sched_pause");
                                    let payload = build_schedule_pause(&req_id, &schedule_id);
                                    requests.schedules.insert(req_id, ScheduleRequest::Action(schedule_id));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::ResumeSchedule { schedule_id } => {
                                    let req_id = next_req_id("sched_resume");
                                    let payload = build_schedule_resume(&req_id, &schedule_id);
                                    requests.schedules.insert(req_id, ScheduleRequest::Action(schedule_id));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::RunScheduleOnce { schedule_id } => {
                                    let req_id = next_req_id("sched_run");
                                    let payload = build_schedule_run_once(&req_id, &schedule_id);
                                    requests.schedules.insert(req_id, ScheduleRequest::Action(schedule_id));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::DeleteSchedule { schedule_id } => {
                                    let req_id = next_req_id("sched_del");
                                    let payload = build_schedule_delete(&req_id, &schedule_id);
                                    requests.schedules.insert(req_id, ScheduleRequest::Action(schedule_id));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::SaveSchedule(fields) => {
                                    let req_id = next_req_id("sched_save");
                                    pending_ops.push(TpC2sOp::RawJson(build_schedule_save(&req_id, fields)));
                                    requests.schedules.insert(req_id, ScheduleRequest::Save);
                                }
                                UiCommand::WatchBoard(next) => {
                                    pending_ops.extend(requests.watch_board(next).into_iter().map(TpC2sOp::RawJson));
                                }
                                UiCommand::WatchCua(next) => {
                                    pending_ops.extend(requests.watch_cua(next).into_iter().map(TpC2sOp::RawJson));
                                }
                                UiCommand::WatchManager(next) => {
                                    pending_ops.extend(requests.watch_manager(next).into_iter().map(TpC2sOp::RawJson));
                                }
                                UiCommand::PluginRpc { plugin_id, method, input } => {
                                    let req_id = next_req_id("prpc");
                                    let refresh_usage =
                                        is_subscriptions_usage_refresh(&plugin_id, &method, &input);
                                    requests.plugin_rpcs.insert(
                                        req_id.clone(),
                                        PluginRpcRequest {
                                            plugin_id: plugin_id.clone(),
                                            method: method.clone(),
                                            refresh_usage,
                                        },
                                    );
                                    pending_ops.push(TpC2sOp::RawJson(build_plugin_rpc_invoke(&req_id, &plugin_id, &method, input)));
                                }
                                UiCommand::PluginReloadAgent { plugin_id, agent_id, call } => {
                                    let req_id = next_req_id("preload");
                                    requests.plugin_calls.insert(req_id.clone(), (plugin_id, "agents.reload".to_owned(), call));
                                    pending_ops.push(TpC2sOp::AgentAction {
                                        action: agent_action::RELOAD,
                                        request_id: req_id,
                                        agent_id,
                                    });
                                }
                                UiCommand::PluginCall { plugin_id, method, input, call } => {
                                    let req_id = next_req_id("pcall");
                                    let payload = build_plugin_rpc_invoke(&req_id, &plugin_id, &method, input);
                                    requests.plugin_calls.insert(req_id, (plugin_id, method, call));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::PluginRpcSubscribe { plugin_id, method, input, sub } => {
                                    let req_id = next_req_id("psub");
                                    let payload = build_plugin_rpc_subscribe(&req_id, &plugin_id, &method, input);
                                    requests.plugin_subs.insert(req_id, Some((plugin_id, sub)));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::PluginRpcRelease { plugin_id, sub } => {
                                    pending_ops.extend(requests.release_plugin_sub(&plugin_id, sub).map(TpC2sOp::RawJson));
                                }
                                UiCommand::FetchCheckoutStatus { cwd } => {
                                    let req_id = next_req_id("chkst");
                                    let payload = build_checkout_status(&req_id, &cwd);
                                    requests.checkout_status_requests.insert(req_id, cwd);
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::FetchDiff {
                                    cwd,
                                    compare,
                                    ignore_whitespace,
                                    force,
                                    epoch,
                                } => {
                                    pending_ops.extend(
                                        requests
                                            .read_diff(cwd, compare, ignore_whitespace, force, epoch)
                                            .into_iter()
                                            .map(TpC2sOp::RawJson),
                                    );
                                }
                                UiCommand::ReleaseDiff => {
                                    if let Some(stop) = requests.release_diff() {
                                        pending_ops.push(TpC2sOp::RawJson(stop));
                                    }
                                }
                                UiCommand::FetchTimeline { agent_id, before, limit } => {
                                    let req_id = next_req_id("tl");
                                    requests.timelines.insert(req_id.clone(), agent_id.clone());
                                    let direction = if before.is_some() { 1 } else { 0 };
                                    pending_ops.push(TpC2sOp::FetchTimeline {
                                        request_id: req_id,
                                        agent_id,
                                        direction,
                                        cursor: before,
                                        limit: limit as usize,
                                        canonical: true,
                                    });
                                }
                                UiCommand::ArenaRead { request_id, agent_id, limit } => {
                                    pending_ops.push(TpC2sOp::FetchTimeline {
                                        request_id,
                                        agent_id,
                                        direction: 0,
                                        cursor: None,
                                        limit: limit as usize,
                                        canonical: true,
                                    });
                                }
                                UiCommand::ReadHistory { agent_id, after } => {
                                    let req_id = next_req_id("hist");
                                    requests.history_reads.insert(req_id.clone(), agent_id.clone());
                                    let direction = if after.is_some() { 2 } else { 0 };
                                    pending_ops.push(TpC2sOp::FetchTimeline {
                                        request_id: req_id,
                                        agent_id,
                                        direction,
                                        cursor: after,
                                        limit: HISTORY_PAGE as usize,
                                        canonical: false,
                                    });
                                }
                                UiCommand::ListArchivedAgents { since } => {
                                    requests.archive_pages = ARCHIVE_PAGES - 1;
                                    requests.new_archive_pages = NEW_ARCHIVE_PAGES;
                                    requests.archive_since = since;
                                    pending_ops.push(TpC2sOp::FetchArchivedAgents {
                                        request_id: next_req_id("arch"),
                                        cursor: None,
                                    });
                                }
                                UiCommand::SendTerminalInput { terminal_id, data } => {
                                    pending_ops.push(TpC2sOp::TerminalInput { terminal_id, data });
                                }
                                UiCommand::ResizeTerminal { terminal_id, rows, cols, claim } => {
                                    pending_ops.push(TpC2sOp::TerminalResize { terminal_id, rows, cols, claim });
                                }
                                UiCommand::SubscribeTimelines { agent_ids } => {
                                    pending_ops.push(TpC2sOp::SubscribeTimeline {
                                        request_id: next_req_id("subtl"),
                                        agent_ids,
                                    });
                                }
                                UiCommand::SetModel {
                                    request_id,
                                    agent_id,
                                    model_id,
                                    expected_provider,
                                } => {
                                    requests.control_requests.insert(request_id.clone());
                                    if expected_provider.is_some() {
                                        pending_ops.push(TpC2sOp::RawJson(build_set_model_for_provider(
                                            &request_id,
                                            &agent_id,
                                            model_id.as_deref(),
                                            expected_provider.as_deref(),
                                        )));
                                    } else {
                                        pending_ops.push(TpC2sOp::SetAgentOpt {
                                            kind: 0,
                                            request_id,
                                            agent_id,
                                            value: model_id,
                                        });
                                    }
                                }
                                UiCommand::SetMode {
                                    request_id,
                                    agent_id,
                                    mode_id,
                                    expected_provider,
                                } => {
                                    requests.control_requests.insert(request_id.clone());
                                    if expected_provider.is_some() {
                                        pending_ops.push(TpC2sOp::RawJson(build_set_mode_for_provider(
                                            &request_id,
                                            &agent_id,
                                            &mode_id,
                                            expected_provider.as_deref(),
                                        )));
                                    } else {
                                        pending_ops.push(TpC2sOp::SetAgentOpt {
                                            kind: 1,
                                            request_id,
                                            agent_id,
                                            value: Some(mode_id),
                                        });
                                    }
                                }
                                UiCommand::SetThinking {
                                    request_id,
                                    agent_id,
                                    thinking_option_id,
                                    expected_provider,
                                } => {
                                    requests.control_requests.insert(request_id.clone());
                                    if expected_provider.is_some() {
                                        pending_ops.push(TpC2sOp::RawJson(build_set_thinking_for_provider(
                                            &request_id,
                                            &agent_id,
                                            thinking_option_id.as_deref(),
                                            expected_provider.as_deref(),
                                        )));
                                    } else {
                                        pending_ops.push(TpC2sOp::SetAgentOpt {
                                            kind: 2,
                                            request_id,
                                            agent_id,
                                            value: thinking_option_id,
                                        });
                                    }
                                }
                                UiCommand::SetOption {
                                    request_id,
                                    agent_id,
                                    key,
                                    value,
                                    expected_provider,
                                    use_config_apply,
                                } => {
                                    requests.control_requests.insert(request_id.clone());
                                    let msg = if use_config_apply {
                                        build_apply_agent_options_for_provider(
                                            &request_id,
                                            &agent_id,
                                            &key,
                                            &value,
                                            expected_provider.as_deref(),
                                        )
                                    } else {
                                        build_set_agent_feature_for_provider(
                                            &request_id,
                                            &agent_id,
                                            &key,
                                            &value,
                                            expected_provider.as_deref(),
                                        )
                                    };
                                    pending_ops.push(TpC2sOp::RawJson(msg));
                                }
                                UiCommand::FetchAgent { agent_id } => {
                                    let request_id = next_req_id("agent");
                                    pending_ops.push(TpC2sOp::RawJson(build_fetch_agent(
                                        &request_id,
                                        &agent_id,
                                    )));
                                }
                                UiCommand::ListProviderControls {
                                    key,
                                    provider_options,
                                    legacy,
                                } => {
                                    let request_id = next_req_id("ctrls");
                                    let msg = build_provider_controls_list(
                                        &request_id,
                                        &key,
                                        &provider_options,
                                        legacy,
                                    );
                                    requests.provider_controls_requests.insert(request_id, key);
                                    pending_ops.push(TpC2sOp::RawJson(msg));
                                }
                                UiCommand::SetWorkspacePin { workspace_id, pinned } => {
                                    let request_id = next_req_id("pin_ws");
                                    requests.workspace_pins.insert(
                                        request_id.clone(),
                                        (workspace_id.clone(), pinned),
                                    );
                                    pending_ops.push(TpC2sOp::WorkspaceAction {
                                        kind: if pinned { 1 } else { 2 },
                                        request_id,
                                        workspace_id,
                                    });
                                }
                                UiCommand::CancelAgent { agent_id } => {
                                    let request_id = next_req_id("cancel");
                                    requests.cancels.insert(request_id.clone(), agent_id.clone());
                                    pending_ops.push(TpC2sOp::AgentAction {
                                        action: agent_action::CANCEL,
                                        request_id,
                                        agent_id,
                                    });
                                }
                                UiCommand::RespondPermission {
                                    agent_id,
                                    request_id,
                                    answer,
                                } => {
                                    requests
                                        .permission_responses
                                        .insert(request_id.clone(), agent_id.clone());
                                    pending_ops.push(TpC2sOp::RawJson(build_permission_response(
                                        &agent_id,
                                        &request_id,
                                        &answer,
                                    )));
                                }
                                UiCommand::SetDaemonConfig(patch) => {
                                    let request_id = next_req_id("dcfgset");
                                    requests.daemon_config_sets.insert(request_id.clone());
                                    pending_ops.push(TpC2sOp::RawJson(build_set_daemon_config(
                                        &request_id,
                                        &patch,
                                    )));
                                }
                                UiCommand::DeleteAgent { agent_id } => {
                                    pending_ops.push(TpC2sOp::AgentAction {
                                        action: agent_action::DELETE,
                                        request_id: next_req_id("del"),
                                        agent_id,
                                    });
                                }
                                UiCommand::ClearAttention { agent_id } => {
                                    pending_ops.push(TpC2sOp::AgentAction {
                                        action: agent_action::CLEAR_ATTENTION,
                                        request_id: String::new(),
                                        agent_id,
                                    });
                                }
                                UiCommand::ListFiles { cwd, path } => {
                                    pending_ops.push(TpC2sOp::FileExplorer {
                                        request_id: next_req_id("fs"),
                                        cwd,
                                        path,
                                        is_file: false,
                                    });
                                }
                                UiCommand::ReadFile { cwd, path } => {
                                    pending_ops.push(TpC2sOp::FileExplorer {
                                        request_id: next_req_id("fsc"),
                                        cwd,
                                        path: Some(path),
                                        is_file: true,
                                    });
                                }
                                UiCommand::FetchUploadedImage { path } => {
                                    let p = std::path::Path::new(&path);
                                    let (cwd, rel) = match (
                                        p.parent().and_then(|d| d.to_str()).filter(|d| !d.is_empty()),
                                        p.file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()),
                                    ) {
                                        (Some(parent), Some(name)) => (parent.to_owned(), name.to_owned()),
                                        _ => ("/".to_owned(), path.clone()),
                                    };
                                    let req_id = next_req_id("img");
                                    requests.image_reads.insert(req_id.clone(), path);
                                    pending_ops.push(TpC2sOp::RawJson(
                                        build_file_explorer_read_image(&req_id, &cwd, &rel),
                                    ));
                                }
                                UiCommand::SendMessage {
                                    agent_id,
                                    text,
                                    client_message_id,
                                    active_turn_behavior,
                                    images,
                                } => {
                                    let request_id = next_req_id("send");
                                    let payload = build_send_message(
                                        &request_id,
                                        &agent_id,
                                        &text,
                                        &client_message_id,
                                        &active_turn_behavior,
                                        &images,
                                    );
                                    requests.messages.push(UnansweredMessage {
                                        request_id: request_id.clone(),
                                        client_message_id: client_message_id.clone(),
                                        payload,
                                        is_switch: false,
                                        server_id: requests.connected_server_id.clone(),
                                    });
                                    let img_pairs = images
                                        .into_iter()
                                        .map(|(data, mime)| (mime, data))
                                        .collect();
                                    pending_ops.push(TpC2sOp::SendMessage {
                                        request_id,
                                        agent_id,
                                        text,
                                        message_id: client_message_id,
                                        active_turn_behavior,
                                        images: img_pairs,
                                    });
                                }
                                UiCommand::SearchGithubRepos { query } => {
                                    let req_id = next_req_id("ghrepo");
                                    let payload = build_github_search_repositories(&req_id, &query, 30);
                                    requests.github_queries.insert(req_id, query);
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::DirectorySuggestions { query } => {
                                    let req_id = next_req_id("dirsug");
                                    let payload = build_directory_suggestions(&req_id, &query);
                                    requests.dir_queries.insert(req_id, query);
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::BranchSuggestions { cwd, query } => {
                                    let req_id = next_req_id("brsug");
                                    let payload = build_branch_suggestions(&req_id, &cwd, &query);
                                    requests.branch_queries.insert(req_id, (cwd, query));
                                    pending_ops.push(TpC2sOp::RawJson(payload));
                                }
                                UiCommand::ObserveTerminal { slot, terminal_id, generation, rows, cols, resume } => {
                                    let old = requests.observed.iter().position(|old| old.slot == slot);
                                    if let Some(release) = old.and_then(|at| requests.observed.swap_remove(at).release()) {
                                        pending_ops.push(TpC2sOp::RawJson(release));
                                    }
                                    if let Some(terminal_id) = terminal_id {
                                        let request_id = next_req_id("terminal");
                                        let message = crate::protocol::build_subscribe_terminal_with_resume(
                                            &request_id,
                                            &terminal_id,
                                            rows,
                                            cols,
                                            resume.as_ref().map(|(e, o)| (e.as_str(), *o)),
                                        );
                                        requests.observed.push(TerminalObservation {
                                            slot, terminal_id, request_id, generation, subscription: None,
                                        });
                                        pending_ops.push(TpC2sOp::RawJson(message));
                                    }
                                }
                                UiCommand::WatchTerminals(folder) => {
                                    let end = requests.terminals.take().and_then(|old| old.release());
                                    pending_ops.extend(end.map(TpC2sOp::RawJson));
                                    if let Some((cwd, workspace)) = folder {
                                        let request_id = next_req_id("terms");
                                        pending_ops.push(TpC2sOp::RawJson(crate::protocol::build_watch_terminals(
                                            &request_id, &cwd, workspace.as_deref(),
                                        )));
                                        requests.terminals = Some(TerminalsWatch {
                                            request_id, cwd, workspace, answered: false, subscription_id: None,
                                        });
                                    }
                                }
                                UiCommand::CreateTerminal { cwd, workspace, rows, cols, colors, quick } => {
                                    let request_id = next_req_id("terminal_new");
                                    let message = crate::protocol::build_create_terminal(
                                        &request_id, &cwd, workspace.as_deref(), (rows, cols), colors, quick.as_ref(),
                                    );
                                    requests.terminal_create.insert(request_id, (cwd, quick));
                                    pending_ops.push(TpC2sOp::RawJson(message));
                                }
                                other => {
                                    let sent = match &other {
                                        UiCommand::SendMessage { client_message_id, .. } => {
                                            Some((client_message_id.clone(), false, true))
                                        }
                                        UiCommand::SwitchProvider(params) => {
                                            Some((params.client_message_id.clone(), true, params.text.is_some()))
                                        }
                                        _ => None,
                                    };
                                    let request_id = next_req_id("send");
                                    let payload = encode_command(other, &request_id);
                                    if let (Some((client_message_id, is_switch, deduplicated)), Some(payload)) =
                                        (sent, &payload)
                                    {
                                        if deduplicated {
                                            requests.messages.push(UnansweredMessage {
                                                request_id,
                                                client_message_id,
                                                payload: payload.clone(),
                                                is_switch,
                                                server_id: requests.connected_server_id.clone(),
                                            });
                                        } else {
                                            requests.immediate_switches.insert(request_id, client_message_id);
                                        }
                                    }
                                    if let Some(payload) = payload {
                                        pending_ops.push(TpC2sOp::RawJson(payload));
                                    }
                                }
                            }
                            }
                            if send_failed {
                                break;
                            }
                            if !pending_ops.is_empty()
                                && socket.send_ops_batch(&pending_ops).await.is_err()
                            {
                                break;
                            }
                        }
                        Some(reply_json) = browser_reply_rx.recv() => {
                            if socket.send_json(reply_json).await.is_err() {
                                break;
                            }
                        }
                        Some(prepared) = upload_ready_rx.recv() => {
                            match prepared.result {
                                Err(err) => {
                                    emit(&event_tx, &egui_ctx, DaemonEvent::FileUploadFinished {
                                        upload_id: prepared.upload_id,
                                        target: prepared.target,
                                        result: Err(err),
                                    });
                                }
                                Ok(prep) => {
                                    let request_id = next_req_id("upload");
                                    requests.file_uploads.insert(
                                        request_id.clone(),
                                        PendingFileUpload {
                                            upload_id: prep.upload_id,
                                            target: prep.target.clone(),
                                            file_name: prep.file_name.clone(),
                                        },
                                    );
                                    if let Err(err) = stream_prepared_upload(
                                        &mut socket,
                                        &request_id,
                                        &prep,
                                        &event_tx,
                                        &egui_ctx,
                                    )
                                    .await
                                    {
                                        log::warn!("file upload stream failed: {err}");
                                        if let Some(pending) = requests.file_uploads.remove(&request_id) {
                                            emit(&event_tx, &egui_ctx, DaemonEvent::FileUploadFinished {
                                                upload_id: pending.upload_id,
                                                target: pending.target,
                                                result: Err(err),
                                            });
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                        maybe_msg = socket.next_into(&mut rx_scratch) => {
                            use crate::daemon_socket::InboundMsg;
                            if matches!(
                                maybe_msg,
                                Some(Ok(
                                    InboundMsg::ScratchText
                                        | InboundMsg::ScratchBinary
                                        | InboundMsg::Ws(Message::Text(_) | Message::Binary(_) | Message::Ping(_) | Message::Pong(_))
                                ))
                            ) {
                                last_inbound_at = Instant::now();
                                wake_probe = None;
                            }
                            match maybe_msg {
                                Some(Ok(InboundMsg::ScratchText)) => {
                                    let Ok(text) = std::str::from_utf8(&rx_scratch) else {
                                        log::warn!("invalid UTF-8 in TP3 text frame");
                                        break;
                                    };
                                    let follow_ups = handle_inbound_text(text, &event_tx, &egui_ctx, &mut requests);
                                    if requests.turbopaseo_version > 0 && !socket.is_turbopaseo() {
                                        socket.enable_turbopaseo(requests.turbopaseo_version);
                                    }
                                    if requests.pending_shm_fd_pass {
                                        requests.pending_shm_fd_pass = false;
                                        let _ = socket.upgrade_to_shm_fd().await;
                                    } else if let Some(shm_path) = requests.pending_shm_path.take() {
                                        let _ = socket.upgrade_to_shm(&shm_path).await;
                                    }
                                    if let Some(follow_ups) = follow_ups
                                        && socket.send_json_batch(&follow_ups).await.is_err()
                                    {
                                        break;
                                    }
                                }
                                Some(Ok(InboundMsg::Ws(Message::Text(text)))) => {
                                    let follow_ups = handle_inbound_text(&text, &event_tx, &egui_ctx, &mut requests);
                                    if requests.turbopaseo_version > 0 && !socket.is_turbopaseo() {
                                        socket.enable_turbopaseo(requests.turbopaseo_version);
                                    }
                                    if requests.pending_shm_fd_pass {
                                        requests.pending_shm_fd_pass = false;
                                        let _ = socket.upgrade_to_shm_fd().await;
                                    } else if let Some(shm_path) = requests.pending_shm_path.take() {
                                        let _ = socket.upgrade_to_shm(&shm_path).await;
                                    }
                                    if let Some(follow_ups) = follow_ups
                                        && socket.send_json_batch(&follow_ups).await.is_err()
                                    {
                                        break;
                                    }
                                }
                                Some(Ok(InboundMsg::ScratchBinary)) => {
                                    let mut follow_ups = Vec::new();
                                    let mut batch: Vec<DaemonEvent> = Vec::new();
                                    let mut proto_err: Option<&'static str> = None;
                                    let mut drained = 0usize;
                                    loop {
                                        let frame: &[u8] = &rx_scratch;
                                        if socket.is_turbopaseo() && TurbopaseoClientSession::is_tp_frame(frame) {
                                            if let Err(err) = socket.decode_tp_frame_ref(frame, |msg| {
                                                if let Some(mut more) = handle_inbound_tp_ref(
                                                    msg,
                                                    &mut batch,
                                                    &event_tx,
                                                    &egui_ctx,
                                                    &mut requests,
                                                ) {
                                                    follow_ups.append(&mut more);
                                                }
                                            }) {
                                                proto_err = Some(err);
                                                break;
                                            }
                                        } else if let Some(release) = handle_inbound_frame(frame, &event_tx, &egui_ctx, &mut requests) {
                                            follow_ups.push(release);
                                        }
                                        drained += 1;
                                        if drained >= 64 {
                                            break;
                                        }
                                        match socket.try_next_binary_into(&mut rx_scratch) {
                                            Some(Ok(())) => continue,
                                            Some(Err(_)) | None => break,
                                        }
                                    }
                                    deliver(&event_tx, &egui_ctx, batch);
                                    if let Some(err) = proto_err {
                                        log::warn!("turbopaseo decode failed: {err}");
                                        disconnected_emitted = true;
                                        emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected {
                                            reason: format!("Turbopaseo protocol error: {err}"),
                                        });
                                        break;
                                    }
                                    if !follow_ups.is_empty()
                                        && socket.send_json_batch(&follow_ups).await.is_err()
                                    {
                                        break;
                                    }
                                }
                                Some(Ok(InboundMsg::Ws(Message::Binary(frame)))) => {
                                    if socket.is_turbopaseo() && TurbopaseoClientSession::is_tp_frame(&frame) {
                                        let mut follow_ups = Vec::new();
                                        let mut batch: Vec<DaemonEvent> = Vec::new();
                                        match socket.decode_tp_frame_ref(&frame, |msg| {
                                            if let Some(mut more) = handle_inbound_tp_ref(
                                                msg,
                                                &mut batch,
                                                &event_tx,
                                                &egui_ctx,
                                                &mut requests,
                                            ) {
                                                follow_ups.append(&mut more);
                                            }
                                        }) {
                                            Ok(()) => {
                                                deliver(&event_tx, &egui_ctx, batch);
                                                if !follow_ups.is_empty()
                                                    && socket.send_json_batch(&follow_ups).await.is_err()
                                                {
                                                    break;
                                                }
                                            }
                                            Err(err) => {
                                                log::warn!("turbopaseo decode failed: {err}");
                                                disconnected_emitted = true;
                                                emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected {
                                                    reason: format!("Turbopaseo protocol error: {err}"),
                                                });
                                                break;
                                            }
                                        }
                                    } else if let Some(release) = handle_inbound_frame(&frame, &event_tx, &egui_ctx, &mut requests) {
                                        let _ = socket.send_json(release).await;
                                    }
                                }
                                Some(Ok(InboundMsg::Ws(Message::Ping(data)))) => {
                                    let _ = socket.send(Message::Pong(data)).await;
                                }
                                Some(Ok(InboundMsg::Ws(Message::Close(frame)))) => {
                                    save_sqlite_snapshot_async(
                                        url.clone(),
                                        requests.resume_epoch.clone(),
                                        requests.resume_seq,
                                        requests.cached_agents.clone(),
                                        requests.cached_workspaces.clone(),
                                    );
                                    let reason = frame
                                        .map(|f| f.reason.to_string())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or_else(|| "Connection closed".into());
                                    log::warn!("daemon ws closed: {reason}");
                                    disconnected_emitted = true;
                                    emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected { reason });
                                    break;
                                }
                                Some(Ok(_)) => {}
                                Some(Err(err)) => {
                                    let reason = error_text(&err);
                                    log::warn!("daemon ws error: {reason}");
                                    disconnected_emitted = true;
                                    emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected { reason });
                                    break;
                                }
                                None => {
                                    log::warn!("daemon ws stream ended");
                                    disconnected_emitted = true;
                                    emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected {
                                        reason: "Daemon closed stream".into(),
                                    });
                                    break;
                                }
                            }
                        }
                        _ = latency_interval.tick() => {
                            let now_mono = Instant::now();
                            let now_wall = now_millis();
                            if detect_sleep_wake_jump(last_tick_mono, now_mono, last_tick_wall_ms, now_wall) {
                                log::info!("detected system sleep/wake jump; probing daemon connection");
                                wake_probe = Some((now_mono, now_mono + WAKE_PROBE_TIMEOUT));
                            }
                            last_tick_mono = now_mono;
                            last_tick_wall_ms = now_wall;
                            if let Some(reason) = detect_connection_stall(
                                requests.seen_pong,
                                last_inbound_at,
                                wake_probe,
                                now_mono,
                            ) {
                                log::warn!("daemon connection stalled: {reason}");
                                backoff = Duration::from_millis(250);
                                emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected { reason: reason.into() });
                                break;
                            }
                            let ping_req = next_req_id("ping");
                            let sent_at = now_wall;
                            requests.ping = Some((sent_at, now_mono));
                            let sent = if let Some(tp) = socket.tp_mut() {
                                let bytes = tp.encode_ping(&ping_req, sent_at);
                                socket.send(Message::Binary(bytes.into())).await
                            } else {
                                socket.send_json(build_session_ping(&ping_req, sent_at)).await
                            };
                            if let Err(err) = sent {
                                let reason = error_text(&err);
                                log::warn!("daemon latency ping failed: {reason}");
                                disconnected_emitted = true;
                                emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected { reason });
                                break;
                            }
                        }
                        _ = ping_interval.tick() => {
                            let now = tokio::time::Instant::now();
                            requests.detaches.retain(|_, (agent_id, deadline)| {
                                if now < *deadline {
                                    return true;
                                }
                                emit(&event_tx, &egui_ctx, DaemonEvent::DetachAnswered {
                                    agent_id: agent_id.clone(), result: Err("Daemon reply timed out".into()),
                                });
                                false
                            });
                            requests.archives.retain(|_, (target, deadline)| {
                                if now < *deadline {
                                    return true;
                                }
                                emit(&event_tx, &egui_ctx, DaemonEvent::ArchiveAnswered {
                                    target: target.clone(), result: Err("Daemon reply timed out".into()),
                                });
                                false
                            });
                            // A failure shows up at the ping; TP3/TP1 combines heartbeat + ping into 1 frame.
                            let ping_req = next_req_id("ping");
                            let sent_at = now_millis();
                            requests.ping = Some((sent_at, Instant::now()));
                            let ping_res = if requests.presence.terminal_id.is_none()
                                && let Some(tp) = socket.tp_mut()
                            {
                                let (agent_id, focused, active_at) = requests.heartbeat_fields();
                                let active_iso = (active_at != sent_at).then(|| {
                                    jiff::Timestamp::from_millisecond(active_at as i64)
                                        .unwrap_or_default()
                                        .to_string()
                                });
                                let bytes = tp.encode_ping_heartbeat(
                                    &ping_req,
                                    sent_at,
                                    agent_id,
                                    focused,
                                    active_iso.as_deref(),
                                );
                                socket.send(Message::Binary(bytes.into())).await
                            } else {
                                let _ = socket.send_json(requests.heartbeat()).await;
                                socket.send_json(build_session_ping(&ping_req, sent_at)).await
                            };
                            if let Err(err) = ping_res {
                                let reason = error_text(&err);
                                log::warn!("daemon ws ping failed: {reason}");
                                disconnected_emitted = true;
                                emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected { reason });
                                break;
                            }
                        }
                    }
                }

                if !disconnected_emitted && !reconnect_requested {
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::Disconnected {
                            reason: CONNECTION_DROPPED.into(),
                        },
                    );
                }

                for (_, ask) in requests.asks.drain() {
                    if matches!(
                        ask,
                        Ask::ArchiveWorkspace { .. }
                            | Ask::UndoArchive { .. }
                            | Ask::RemoveProject { .. }
                    ) {
                        requests.needs_full_refresh_on_reconnect = true;
                    }
                    if matches!(
                        ask,
                        Ask::PluginRegistry
                            | Ask::CheckPluginUpdates
                            | Ask::UpdatePlugin { .. }
                            | Ask::InstallPlugin(_)
                            | Ask::Rename { .. }
                            | Ask::Daybreak { .. }
                            | Ask::CompactDaemonDatabase { .. }
                            | Ask::ArchiveWorkspace { .. }
                            | Ask::UndoArchive { .. }
                            | Ask::InspectArchive { .. }
                            | Ask::RemoveProject { .. }
                            | Ask::RenameTerminal { .. }
                            | Ask::WithdrawQueued { .. }
                            | Ask::PromoteQueued { .. }
                            | Ask::StopBackgroundWork { .. }
                            | Ask::ImportSession { .. }
                            | Ask::BugTriageAddProject { .. }
                            | Ask::BugTriageRenameProject { .. }
                            | Ask::BugTriageCreateWorkspace { .. }
                            | Ask::BugTriageRenameWorkspace { .. }
                    ) {
                        emit(&event_tx, &egui_ctx, DaemonEvent::Answered {
                            ask, output: Err(CONNECTION_DROPPED.into()),
                        });
                    }
                }
                for (request_id, agent_id) in requests.permission_responses.drain() {
                    requests.needs_full_refresh_on_reconnect = true;
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::PermissionRespondFailed {
                            agent_id,
                            request_id,
                            error: CONNECTION_DROPPED.into(),
                        },
                    );
                }
                for (_, (workspace_id, pinned)) in requests.workspace_pins.drain() {
                    requests.needs_full_refresh_on_reconnect = true;
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::WorkspacePinFailed {
                            workspace_id,
                            pinned,
                            error: CONNECTION_DROPPED.into(),
                        },
                    );
                }
                for (_, agent_id) in requests.cancels.drain() {
                    requests.needs_full_refresh_on_reconnect = true;
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::CancelAgentFailed {
                            agent_id,
                            error: CONNECTION_DROPPED.into(),
                        },
                    );
                }
                if !requests.daemon_config_sets.is_empty() {
                    requests.needs_full_refresh_on_reconnect = true;
                    requests.aux_bootstrap_done &= !(AUX_DAEMON_CONFIG | AUX_PROVIDERS);
                    for _ in requests.daemon_config_sets.drain() {
                        emit(
                            &event_tx,
                            &egui_ctx,
                            DaemonEvent::DaemonConfigSaveFailed {
                                error: CONNECTION_DROPPED.into(),
                            },
                        );
                    }
                }
                for (_, req) in requests.plugin_rpcs.drain() {
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::PluginRpcFailed {
                            plugin_id: req.plugin_id,
                            method: req.method,
                            refresh_usage: req.refresh_usage,
                            reason: CONNECTION_DROPPED.into(),
                        },
                    );
                }
                for (_, (plugin_id, method, call)) in requests.plugin_calls.drain() {
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::PluginCallAnswered {
                            plugin_id,
                            method,
                            call,
                            output: Err(CONNECTION_DROPPED.into()),
                        },
                    );
                }
                for (_, pending) in requests.file_uploads.drain() {
                    emit(&event_tx, &egui_ctx, DaemonEvent::FileUploadFinished {
                        upload_id: pending.upload_id,
                        target: pending.target,
                        result: Err(CONNECTION_DROPPED.into()),
                    });
                }
                while let Ok(prepared) = upload_ready_rx.try_recv() {
                    emit(&event_tx, &egui_ctx, DaemonEvent::FileUploadFinished {
                        upload_id: prepared.upload_id,
                        target: prepared.target,
                        result: Err(CONNECTION_DROPPED.into()),
                    });
                }
                for (_, (agent_id, _)) in requests.detaches.drain() {
                    emit(&event_tx, &egui_ctx, DaemonEvent::DetachAnswered {
                        agent_id, result: Err(CONNECTION_DROPPED.into()),
                    });
                }
                for (_, (target, _)) in requests.archives.drain() {
                    emit(&event_tx, &egui_ctx, DaemonEvent::ArchiveAnswered {
                        target, result: Err(CONNECTION_DROPPED.into()),
                    });
                }
                for (_, client_message_id) in requests.immediate_switches.drain() {
                    emit(&event_tx, &egui_ctx, DaemonEvent::ProviderSwitchAnswered {
                        client_message_id,
                        queued: false,
                        committed: false,
                        error: Some(CONNECTION_DROPPED.into()),
                    });
                }
                for request_id in requests.control_requests.drain() {
                    emit(&event_tx, &egui_ctx, DaemonEvent::AgentControlAnswered {
                        request_id,
                        error: Some(CONNECTION_DROPPED.into()),
                        notice: None,
                    });
                }
                for (_, key) in requests.provider_controls_requests.drain() {
                    emit(&event_tx, &egui_ctx, DaemonEvent::ProviderControlsLoaded {
                        key,
                        controls: Vec::new(),
                        options: serde_json::Map::new(),
                        error: Some(CONNECTION_DROPPED.into()),
                    });
                }
                for (_, request) in requests.schedules.drain() {
                    if let Some(answer) = request.failed(CONNECTION_DROPPED) {
                        emit(&event_tx, &egui_ctx, answer);
                    }
                }
                for _ in requests.lan_pairing_starts.drain() {
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::LanPairingStartFailed {
                            error: "Connection dropped before pairing started".into(),
                        },
                    );
                }
                for (_, pairing_id) in requests.lan_pairing_submits.drain() {
                    emit(
                        &event_tx,
                        &egui_ctx,
                        DaemonEvent::LanPairingSubmitFailed {
                            pairing_id,
                            error: "Connection dropped while verifying PIN".into(),
                        },
                    );
                }
                if reconnect_requested {
                    continue;
                }
            }
            Err(error) => {
                emit(&event_tx, &egui_ctx, DaemonEvent::Disconnected { reason: error_text(&error) });
            }
        }

        // Back off, waking immediately only on timer expiry or user-requested reconnect.
        // Non-reconnect commands (Presence, SetActiveWorkspace, refused commands) are processed
        // without cutting the backoff timer short.
        let sleep = tokio::time::sleep(backoff);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                () = &mut sleep => {
                    backoff = (backoff * 2).min(Duration::from_secs(5));
                    break;
                }
                maybe_cmd = cmd_rx.recv() => {
                    let Some(cmd) = maybe_cmd else { return; };
                    match cmd {
                        UiCommand::Reconnect { url: new_url, password: new_pw } => {
                            let host_changed = new_url != url;
                            url = new_url;
                            password = new_pw;
                            requests.reset_for_host_switch(host_changed);
                            backoff = Duration::from_millis(250);
                            break;
                        }
                        UiCommand::AddRelayToRemote {
                            host_id,
                            target_url,
                            password: remote_pw,
                            expected_server_id,
                        } => {
                            spawn_add_relay_to_remote(
                                host_id,
                                target_url,
                                remote_pw,
                                expected_server_id,
                                event_tx.clone(),
                                egui_ctx.clone(),
                            );
                        }
                        // The next connection starts with these.
                        UiCommand::SetAlerts(on) => requests.no_alerts = !on,
                        UiCommand::SetClipboardSync(wanted) => {
                            requests.clipboard_sync_wanted = wanted;
                        }
                        UiCommand::ReadDroppedLocalImages {
                            paths,
                            in_new_workspace,
                            in_report,
                        } => {
                            spawn_read_dropped_local_images(
                                paths,
                                in_new_workspace,
                                in_report,
                                event_tx.clone(),
                                egui_ctx.clone(),
                            );
                        }
                        UiCommand::PlayFor(band) => requests.band = band,
                        UiCommand::Presence(presence) => requests.presence = presence,
                        UiCommand::SetActiveWorkspace(ws_id) => requests.active_workspace_id = ws_id,
                        UiCommand::ShowAlert(alert) => alerts::show(alert, &event_tx, &egui_ctx),
                        UiCommand::DismissAlert { agent_id } => alerts::dismiss(&agent_id),
                        UiCommand::PickFiles => crate::file_dialog::open(&event_tx, &egui_ctx),
                        UiCommand::PickBoardAvatar => crate::file_dialog::open_avatar(&event_tx, &egui_ctx),
                        other => {
                            if let Some(answer) = refuse(other) {
                                emit(&event_tx, &egui_ctx, answer);
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(crate) const NOT_CONNECTED: &str = "The daemon is not connected";
pub(crate) const CONNECTION_DROPPED: &str = "Connection dropped before the daemon answered";

/// The answer to a command that cannot be sent, because the daemon is not connected. The match has
/// every command, so that a new one is not dropped by accident.
fn refuse(cmd: UiCommand) -> Option<DaemonEvent> {
    command_error(cmd, NOT_CONNECTED)
}

fn command_error(cmd: UiCommand, reason: &str) -> Option<DaemonEvent> {
    let error = || reason.to_owned();
    Some(match cmd {
        UiCommand::WatchBoard(Some((watch, _))) => DaemonEvent::BoardFeed { watch, result: Err(error()) },
        UiCommand::WatchBoard(None) => return None,
        UiCommand::WatchCua(Some((watch, _))) => DaemonEvent::CuaStatus { watch, result: Err(error()) },
        UiCommand::WatchCua(None) => return None,
        UiCommand::WatchManager(Some(watch)) => DaemonEvent::ManagerEvent { watch, result: Err(error()) },
        UiCommand::WatchManager(None) => return None,
        UiCommand::Ask(ask) => DaemonEvent::Answered { ask, output: Err(error()) },
        UiCommand::SendMessage { client_message_id, .. } => {
            DaemonEvent::MessageAnswered { client_message_id, queued: false, error: Some(error()) }
        }
        UiCommand::SwitchProvider(params) => DaemonEvent::ProviderSwitchAnswered {
            client_message_id: params.client_message_id,
            queued: false,
            committed: false,
            error: Some(error()),
        },
        UiCommand::Archive(target) => DaemonEvent::ArchiveAnswered { target, result: Err(error()) },
        UiCommand::DetachAgent(agent_id) => DaemonEvent::DetachAnswered { agent_id, result: Err(error()) },
        UiCommand::CreateAgent(_) | UiCommand::CreateWorkspace(_) => DaemonEvent::CreateFailed(error()),
        UiCommand::AddProject { .. }
        | UiCommand::CreateProjectDirectory { .. }
        | UiCommand::CloneGithubProject { .. } => DaemonEvent::ProjectAddFailed(error()),
        UiCommand::ArenaCreate { request_id, .. } => {
            DaemonEvent::ArenaCreated { request_id, agent: None, error: Some(error()) }
        }
        UiCommand::ArenaRead { request_id, .. } => DaemonEvent::ArenaRead { request_id, result: Err(error()) },
        UiCommand::PluginRpc { plugin_id, method, input } => DaemonEvent::PluginRpcFailed {
            refresh_usage: is_subscriptions_usage_refresh(&plugin_id, &method, &input),
            plugin_id,
            method,
            reason: error(),
        },
        UiCommand::PluginCall { plugin_id, method, call, .. } => {
            DaemonEvent::PluginCallAnswered { plugin_id, method, call, output: Err(error()) }
        }
        UiCommand::PluginReloadAgent { plugin_id, call, .. } => DaemonEvent::PluginCallAnswered {
            plugin_id,
            method: "agents.reload".to_owned(),
            call,
            output: Err(error()),
        },
        UiCommand::PauseSchedule { schedule_id }
        | UiCommand::ResumeSchedule { schedule_id }
        | UiCommand::RunScheduleOnce { schedule_id }
        | UiCommand::DeleteSchedule { schedule_id } => {
            return ScheduleRequest::Action(schedule_id).failed(NOT_CONNECTED);
        }
        UiCommand::FetchScheduleLogs { schedule_id } => {
            return ScheduleRequest::Logs(schedule_id).failed(NOT_CONNECTED);
        }
        UiCommand::SaveSchedule(_) => return ScheduleRequest::Save.failed(NOT_CONNECTED),
        UiCommand::CreateTerminal { cwd, quick, .. } => {
            DaemonEvent::TerminalCreated { cwd, quick, result: Err(error()) }
        }
        UiCommand::CloseTerminal { terminal_id } => DaemonEvent::TerminalClosed { terminal_id, success: false },
        UiCommand::ReadFile { cwd, path } => {
            DaemonEvent::FileContentLoaded { cwd, path, content: String::new(), error: Some(error()) }
        }
        UiCommand::FetchUploadedImage { path } => {
            DaemonEvent::UploadedImageLoaded { path, bytes: None, error: Some(error()) }
        }
        UiCommand::UploadFile { upload_id, target, .. } => DaemonEvent::FileUploadFinished {
            upload_id,
            target,
            result: Err(error()),
        },
        UiCommand::ListLocalSpeechModels => DaemonEvent::LocalSpeechModelsLoaded(Err(error())),
        UiCommand::DictationStreamStart { dictation_id, .. }
        | UiCommand::DictationStreamFinish { dictation_id, .. } => {
            DaemonEvent::DictationError { dictation_id, error: error(), retryable: false }
        }
        UiCommand::LanPairingStart { .. } => DaemonEvent::LanPairingStartFailed { error: error() },
        UiCommand::LanPairingSubmitPin { pairing_id, .. } => {
            DaemonEvent::LanPairingSubmitFailed { pairing_id, error: error() }
        }
        UiCommand::SetModel { request_id, .. }
        | UiCommand::SetMode { request_id, .. }
        | UiCommand::SetThinking { request_id, .. }
        | UiCommand::SetOption { request_id, .. } => DaemonEvent::AgentControlAnswered {
            request_id,
            error: Some(error()),
            notice: None,
        },
        UiCommand::ListProviderControls { key, .. } => DaemonEvent::ProviderControlsLoaded {
            key,
            controls: Vec::new(),
            options: serde_json::Map::new(),
            error: Some(error()),
        },
        UiCommand::CancelAgent { agent_id } => DaemonEvent::CancelAgentFailed {
            agent_id,
            error: error(),
        },
        UiCommand::SetWorkspacePin { workspace_id, pinned } => DaemonEvent::WorkspacePinFailed {
            workspace_id,
            pinned,
            error: error(),
        },
        UiCommand::RespondPermission { agent_id, request_id, .. } => {
            DaemonEvent::PermissionRespondFailed {
                agent_id,
                request_id,
                error: error(),
            }
        }
        UiCommand::SetDaemonConfig(_) => DaemonEvent::DaemonConfigSaveFailed { error: error() },
        // Nothing waits for these, but the user asked for them.
        UiCommand::DeleteAgent { .. }
        | UiCommand::UpdateAgentMetadata { .. }
        | UiCommand::PluginEnable { .. }
        | UiCommand::PluginDisable { .. }
        | UiCommand::PluginReload { .. }
        | UiCommand::PluginRemove { .. }
        | UiCommand::PluginLogsGet { .. }
        | UiCommand::DownloadLocalSpeechModel { .. }
        | UiCommand::DeleteLocalSpeechModel { .. }
        | UiCommand::ReconcileAgentSkills => DaemonEvent::ErrorBanner(error()),
        // A new connection asks for these again, or they have no use without one. An error for
        // `ListProviderSubagents` would make the window ask again in each frame.
        UiCommand::RefreshAll
        | UiCommand::ClearAttention { .. }
        | UiCommand::SubscribeTimelines { .. }
        | UiCommand::FetchTimeline { .. }
        | UiCommand::ReadHistory { .. }
        | UiCommand::ListArchivedAgents { .. }
        | UiCommand::FetchHostResources { .. }
        | UiCommand::ListProviderSubagents { .. }
        | UiCommand::FetchProviderSubagentTimeline { .. }
        | UiCommand::FetchAgent { .. }
        | UiCommand::ListFiles { .. }
        | UiCommand::FetchDiff { .. }
        | UiCommand::FetchCheckoutStatus { .. }
        | UiCommand::ReleaseDiff
        | UiCommand::LanDiscoveryRefresh
        | UiCommand::LanPairingCancel { .. }
        | UiCommand::ListTerminals { .. }
        | UiCommand::WatchTerminals(_)
        | UiCommand::ObserveTerminal { .. }
        | UiCommand::ResizeTerminal { .. }
        | UiCommand::ColorTerminal { .. }
        | UiCommand::SendTerminalInput { .. }
        | UiCommand::PluginList
        | UiCommand::PluginCatalogGet
        | UiCommand::PluginRpcSubscribe { .. }
        | UiCommand::PluginRpcRelease { .. }
        | UiCommand::ListSchedules
        | UiCommand::SearchGithubRepos { .. }
        | UiCommand::DirectorySuggestions { .. }
        | UiCommand::BranchSuggestions { .. }
        | UiCommand::DictationStreamChunk { .. }
        | UiCommand::DictationStreamCancel { .. }
        // The caller handles these without a connection.
        | UiCommand::AddRelayToRemote { .. }
        | UiCommand::Reconnect { .. }
        | UiCommand::SetAlerts(_)
        | UiCommand::SetClipboardSync(_)
        | UiCommand::ClipboardSyncPublish { .. }
        | UiCommand::ReadDroppedLocalImages { .. }
        | UiCommand::PlayFor(_)
        | UiCommand::ShowAlert(_)
        | UiCommand::DismissAlert { .. }
        | UiCommand::PickFiles
        | UiCommand::PickBoardAvatar
        | UiCommand::Presence(_)
        | UiCommand::SetActiveWorkspace(_) => return None,
    })
}

/// `send_id` is the request ID of a message.
fn encode_command(cmd: UiCommand, send_id: &str) -> Option<String> {
    match cmd {
        UiCommand::SubscribeTimelines { agent_ids } => {
            Some(build_subscribe_timeline(&next_req_id("subtl"), &agent_ids))
        }
        UiCommand::SendMessage {
            agent_id,
            text,
            client_message_id,
            active_turn_behavior,
            images,
        } => Some(build_send_message(
            send_id,
            &agent_id,
            &text,
            &client_message_id,
            &active_turn_behavior,
            &images,
        )),
        UiCommand::SwitchProvider(params) => Some(build_switch_provider(send_id, &params)),
        UiCommand::ClearAttention { agent_id } => Some(build_clear_attention(&agent_id)),
        UiCommand::CancelAgent { agent_id } => {
            Some(build_cancel_agent(&next_req_id("cancel"), &agent_id))
        }
        UiCommand::SetWorkspacePin {
            workspace_id,
            pinned,
        } => Some(build_set_workspace_pin(
            &next_req_id("pin_ws"),
            &workspace_id,
            pinned,
        )),
        UiCommand::DeleteAgent { agent_id } => {
            Some(build_delete_agent(&next_req_id("del"), &agent_id))
        }
        UiCommand::CreateAgent(params) => Some(build_create_agent(&next_req_id("create"), &params)),
        UiCommand::ArenaCreate { request_id, params } => Some(build_create_agent(&request_id, &params)),
        UiCommand::CreateWorkspace(params) => {
            Some(build_workspace_create(&next_req_id("wscreate"), &params))
        }
        UiCommand::AddProject { cwd } => Some(build_project_add(&next_req_id("prjadd"), &cwd)),
        UiCommand::CreateProjectDirectory { parent_path, name } => Some(
            build_project_create_directory(&next_req_id("prjmkdir"), &parent_path, &name),
        ),
        UiCommand::CloneGithubProject {
            repo,
            clone_protocol,
            target_directory,
        } => Some(build_project_github_clone(
            &next_req_id("prjclone"),
            &repo,
            clone_protocol.as_deref(),
            &target_directory,
        )),
        UiCommand::SearchGithubRepos { .. }
        | UiCommand::DirectorySuggestions { .. }
        | UiCommand::BranchSuggestions { .. }
        | UiCommand::FetchUploadedImage { .. }
        | UiCommand::UploadFile { .. }
        | UiCommand::ReadDroppedLocalImages { .. }
        | UiCommand::Ask(_)
        | UiCommand::SetAlerts(_)
        | UiCommand::SetClipboardSync(_)
        | UiCommand::ClipboardSyncPublish { .. }
        | UiCommand::PlayFor(_)
        | UiCommand::ShowAlert(_)
        | UiCommand::PickFiles
        | UiCommand::PickBoardAvatar
        | UiCommand::DismissAlert { .. }
        | UiCommand::Presence(_) => None,
        UiCommand::SetModel {
            request_id,
            agent_id,
            model_id,
            expected_provider,
        } => Some(build_set_model_for_provider(
            &request_id,
            &agent_id,
            model_id.as_deref(),
            expected_provider.as_deref(),
        )),
        UiCommand::SetMode {
            request_id,
            agent_id,
            mode_id,
            expected_provider,
        } => Some(build_set_mode_for_provider(
            &request_id,
            &agent_id,
            &mode_id,
            expected_provider.as_deref(),
        )),
        UiCommand::SetThinking {
            request_id,
            agent_id,
            thinking_option_id,
            expected_provider,
        } => Some(build_set_thinking_for_provider(
            &request_id,
            &agent_id,
            thinking_option_id.as_deref(),
            expected_provider.as_deref(),
        )),
        UiCommand::SetOption {
            request_id,
            agent_id,
            key,
            value,
            expected_provider,
            use_config_apply,
        } => Some(if use_config_apply {
            build_apply_agent_options_for_provider(
                &request_id,
                &agent_id,
                &key,
                &value,
                expected_provider.as_deref(),
            )
        } else {
            build_set_agent_feature_for_provider(
                &request_id,
                &agent_id,
                &key,
                &value,
                expected_provider.as_deref(),
            )
        }),
        UiCommand::FetchAgent { agent_id } => Some(build_fetch_agent(&next_req_id("agent"), &agent_id)),
        UiCommand::ListProviderControls {
            key,
            provider_options,
            legacy,
        } => Some(build_provider_controls_list(
            &next_req_id("ctrls"),
            &key,
            &provider_options,
            legacy,
        )),
        UiCommand::RespondPermission {
            agent_id,
            request_id,
            answer,
        } => Some(build_permission_response(&agent_id, &request_id, &answer)),
        UiCommand::ListFiles { cwd, path } => Some(build_file_explorer_list(
            &next_req_id("fs"),
            &cwd,
            path.as_deref(),
        )),
        UiCommand::ReadFile { cwd, path } => {
            Some(build_file_explorer_read(&next_req_id("fsc"), &cwd, &path))
        }
        UiCommand::ListTerminals { cwd } => {
            Some(build_list_terminals(&next_req_id("terms"), cwd.as_deref()))
        }
        UiCommand::CloseTerminal { terminal_id } => Some(crate::protocol::wrap_session(json!({
            "type": "kill_terminal_request",
            "requestId": next_req_id("terminal_close"),
            "terminalId": terminal_id,
        }))),
        UiCommand::ResizeTerminal { terminal_id, rows, cols, claim } => {
            Some(crate::protocol::build_terminal_resize(&terminal_id, rows, cols, claim))
        }
        UiCommand::ColorTerminal { terminal_id, colors, claim } => {
            Some(crate::protocol::build_terminal_colors(&terminal_id, colors, claim))
        }
        UiCommand::SendTerminalInput { terminal_id, data } => {
            Some(build_terminal_input(&terminal_id, &data))
        }
        UiCommand::PluginList => Some(build_plugin_list(&next_req_id("plist"))),
        UiCommand::PluginEnable { plugin_id } => {
            Some(build_plugin_enable(&next_req_id("pen"), &plugin_id))
        }
        UiCommand::PluginDisable { plugin_id } => {
            Some(build_plugin_disable(&next_req_id("pdis"), &plugin_id))
        }
        UiCommand::PluginReload { plugin_id } => {
            Some(build_plugin_reload(&next_req_id("prel"), &plugin_id))
        }
        UiCommand::PluginRemove { plugin_id } => {
            Some(build_plugin_remove(&next_req_id("prem"), &plugin_id))
        }
        UiCommand::PluginLogsGet { plugin_id } => {
            Some(build_plugin_logs_get(&next_req_id("plogs"), &plugin_id))
        }
        UiCommand::PluginCatalogGet => Some(build_plugin_catalog_get(&next_req_id("pcat"))),
        UiCommand::ReconcileAgentSkills => Some(crate::protocol::wrap_session(json!({
            "type": "agent.skills.reconcile.request",
            "requestId": next_req_id("skills-install"),
        }))),
        UiCommand::SetDaemonConfig(patch) => {
            Some(build_set_daemon_config(&next_req_id("dcfgset"), &patch))
        }
        UiCommand::ListLocalSpeechModels => {
            Some(build_speech_local_models_list(&next_req_id("slmlist")))
        }
        UiCommand::DownloadLocalSpeechModel { model_id } => {
            Some(build_speech_local_models_download(&next_req_id("slmdown"), &model_id))
        }
        UiCommand::DeleteLocalSpeechModel { model_id } => {
            Some(build_speech_local_models_delete(&next_req_id("slmdel"), &model_id))
        }
        UiCommand::ListProviderSubagents { parent_agent_id } => {
            Some(build_list_provider_subagents(&next_req_id("pslist"), &parent_agent_id))
        }
        UiCommand::FetchProviderSubagentTimeline {
            parent_agent_id,
            subagent_id,
            limit,
        } => Some(build_fetch_provider_subagent_timeline(
            &next_req_id("pstl"),
            &parent_agent_id,
            &subagent_id,
            limit,
        )),
        UiCommand::DictationStreamStart {
            dictation_id,
            format,
        } => Some(build_dictation_stream_start(&dictation_id, &format)),
        UiCommand::DictationStreamChunk {
            dictation_id,
            seq,
            audio_base64,
            format,
        } => Some(build_dictation_stream_chunk(
            &dictation_id,
            seq,
            &audio_base64,
            &format,
        )),
        UiCommand::DictationStreamFinish {
            dictation_id,
            final_seq,
        } => Some(build_dictation_stream_finish(&dictation_id, final_seq)),
        UiCommand::DictationStreamCancel { dictation_id } => {
            Some(build_dictation_stream_cancel(&dictation_id))
        }
        UiCommand::FetchHostResources { include_fs } => {
            Some(build_resources_snapshot_request(&next_req_id("res"), include_fs))
        }
        UiCommand::Reconnect { .. }
        | UiCommand::SetActiveWorkspace(_)
        | UiCommand::ObserveTerminal { .. }
        | UiCommand::CreateTerminal { .. }
        | UiCommand::WatchTerminals(_)
        | UiCommand::WatchBoard(_)
        | UiCommand::WatchCua(_)
        | UiCommand::WatchManager(_)
        | UiCommand::RefreshAll
        | UiCommand::Archive(_)
        | UiCommand::DetachAgent(_)
        | UiCommand::UpdateAgentMetadata { .. }
        | UiCommand::PluginRpc { .. }
        | UiCommand::PluginCall { .. }
        | UiCommand::PluginRpcSubscribe { .. }
        | UiCommand::PluginRpcRelease { .. }
        | UiCommand::PluginReloadAgent { .. }
        | UiCommand::FetchCheckoutStatus { .. }
        | UiCommand::FetchDiff { .. }
        | UiCommand::ReleaseDiff
        | UiCommand::FetchTimeline { .. }
        | UiCommand::ArenaRead { .. }
        | UiCommand::ReadHistory { .. }
        | UiCommand::ListArchivedAgents { .. }
        | UiCommand::ListSchedules
        | UiCommand::FetchScheduleLogs { .. }
        | UiCommand::PauseSchedule { .. }
        | UiCommand::ResumeSchedule { .. }
        | UiCommand::RunScheduleOnce { .. }
        | UiCommand::DeleteSchedule { .. }
        | UiCommand::SaveSchedule(_)
        | UiCommand::LanDiscoveryRefresh
        | UiCommand::LanPairingStart { .. }
        | UiCommand::LanPairingSubmitPin { .. }
        | UiCommand::LanPairingCancel { .. }
        | UiCommand::AddRelayToRemote { .. } => None,
    }
}

fn replace_subscription_id(current: &mut Option<String>, id: Option<&str>) -> Option<Vec<String>> {
    let id = id?;
    let previous = current.replace(id.to_owned()).filter(|old| old != id)?;
    Some(vec![build_release_subscription(&next_req_id("unsub"), &previous)])
}

fn emit_timeline_result(
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    request_id: Option<&str>,
    agent_id: String,
    result: Result<TimelinePage, String>,
) {
    if let Ok(page) = &result {
        page.prepare_code();
    }
    let event = if let Some(request_id) = request_id.filter(|id| id.starts_with("arenaread-")) {
        DaemonEvent::ArenaRead { request_id: request_id.to_owned(), result }
    } else {
        match result {
            Ok(page) => DaemonEvent::TimelineLoaded { agent_id, page },
            Err(reason) => DaemonEvent::TimelineFailed { agent_id, reason },
        }
    };
    emit(tx, ctx, event);
}

/// Zero-copy visitor for `decode_tp_frame_ref`: collects hot streaming, delta, PTY and pong events
/// into one batch per super-frame (1 channel send + 1 repaint wake).
fn handle_inbound_tp_ref(
    msg: TpInboundRef<'_>,
    batch: &mut Vec<DaemonEvent>,
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    requests: &mut Requests,
) -> Option<Vec<String>> {
    match msg {
        TpInboundRef::Pong { client_sent_at, .. } => {
            requests.seen_pong = true;
            batch.push(DaemonEvent::Rtt(requests.round_trip(client_sent_at)));
            None
        }
        TpInboundRef::JournalSync(seq) => {
            if seq > requests.resume_seq {
                requests.resume_seq = seq;
            }
            None
        }
        TpInboundRef::DiffChunk { path, hunks, done } => {
            batch.push(DaemonEvent::DiffChunk {
                path: path.to_owned(),
                hunks: hunks.to_vec(),
                done,
            });
            None
        }
        TpInboundRef::TerminalOutput { slot, data } => {
            if let Some(generation) = requests.terminal_in(slot) {
                batch.push(DaemonEvent::TerminalFrame {
                    generation,
                    frame: crate::protocol::TerminalFrame::Output(data.to_vec()),
                });
            }
            None
        }
        TpInboundRef::RawBinary(bytes) => {
            handle_inbound_frame(bytes, tx, ctx, requests).map(|release| vec![release])
        }
        TpInboundRef::AgentStreamText {
            agent_id,
            timestamp,
            epoch,
            seq,
            kind,
            message_id,
            client_message_id,
            text,
        } => {
            let item = match kind {
                0 => TimelineItem::AssistantMessage {
                    text: text.to_owned(),
                    message_id: message_id.map(str::to_owned),
                },
                1 => TimelineItem::Reasoning { text: text.to_owned() },
                _ => TimelineItem::UserMessage {
                    text: text.to_owned(),
                    message_id: message_id.map(str::to_owned),
                    client_message_id: client_message_id.map(str::to_owned),
                    images: Vec::new(),
                },
            };
            if let Some(band) = &requests.band {
                band.hear(agent_id, &item);
            }
            let at = seq.map(|seq| TimelineCursor { epoch: epoch.to_owned(), seq });
            let live = LiveItem::new(item, timestamp.to_iso_string(), at);
            batch.push(DaemonEvent::TimelineStreamItem { agent_id: agent_id.to_owned(), live });
            None
        }
        TpInboundRef::AgentFastDelta {
            id,
            is_status,
            updated_at,
            status,
            last_usage,
            waiting_on,
            requires_attention,
        } => {
            if !is_status
                && let Some(band) = &requests.band
                && let Some(st) = status
            {
                band.set_status(id, crate::protocol::AgentStatus::from_wire(st));
            }
            batch.push(DaemonEvent::AgentFastDelta(AgentFastDelta {
                id: Arc::from(id),
                is_status,
                updated_at: updated_at.map(|t| t.to_owned_tp()),
                status: status.map(Arc::from),
                last_usage: last_usage.map(Box::new),
                waiting_on,
                requires_attention,
                session_metrics: None,
            }));
            None
        }
        TpInboundRef::WorkspaceFastDelta {
            id,
            status,
            activity_at,
            updated_at,
            diff_stat,
        } => {
            batch.push(DaemonEvent::WorkspaceFastDelta(WorkspaceFastDelta {
                id: Arc::from(id),
                status: status.map(Arc::from),
                activity_at: activity_at.map(|t| t.to_owned_tp()),
                updated_at: updated_at.map(|t| t.to_owned_tp()),
                diff_stat,
            }));
            None
        }
        TpInboundRef::Owned(owned) => {
            handle_inbound_tp_message(owned, tx, ctx, requests)
        }
    }
}

fn handle_inbound_tp_message(
    msg: TpInboundMessage,
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    requests: &mut Requests,
) -> Option<Vec<String>> {
    match msg {
        TpInboundMessage::Pong { client_sent_at, .. } => {
            requests.seen_pong = true;
            emit(tx, ctx, DaemonEvent::Rtt(requests.round_trip(client_sent_at)));
            None
        }
        TpInboundMessage::AgentStreamText {
            agent_id,
            timestamp,
            epoch,
            seq,
            kind,
            message_id,
            client_message_id,
            text,
            turn_metrics,
        } => {
            let item = match kind {
                0 => TimelineItem::AssistantMessage {
                    text,
                    message_id: message_id.map(|m| m.as_ref().to_owned()),
                },
                1 => TimelineItem::Reasoning { text },
                _ => TimelineItem::UserMessage {
                    text,
                    message_id: message_id.map(|m| m.as_ref().to_owned()),
                    client_message_id,
                    images: Vec::new(),
                },
            };
            if let Some(band) = &requests.band {
                band.hear(&agent_id, &item);
            }
            let at = seq.map(|seq| TimelineCursor { epoch: epoch.as_ref().to_owned(), seq });
            let mut live = LiveItem::new(item, timestamp.to_iso_string(), at);
            live.turn_metrics = turn_metrics;
            emit(tx, ctx, DaemonEvent::TimelineStreamItem { agent_id: agent_id.as_ref().to_owned(), live });
            None
        }
        TpInboundMessage::AgentStream {
            agent_id,
            timestamp,
            cursor,
            event,
            turn_metrics,
        } => {
            match *event {
                TpStreamEvent::Timeline(item) => {
                    if let Some(band) = &requests.band {
                        band.hear(&agent_id, &item);
                    }
                    let mut live = LiveItem::new(item, timestamp, cursor);
                    live.turn_metrics = turn_metrics;
                    emit(tx, ctx, DaemonEvent::TimelineStreamItem { agent_id, live });
                }
                TpStreamEvent::PermissionRequested(request) => {
                    if let Some(band) = &requests.band {
                        band.set_status(&agent_id, crate::protocol::AgentStatus::NeedsInput);
                    }
                    emit(tx, ctx, DaemonEvent::PermissionRequested { agent_id, request });
                }
                TpStreamEvent::PermissionResolved(request_id) => {
                    emit(tx, ctx, DaemonEvent::PermissionResolved { agent_id, request_id });
                }
                TpStreamEvent::Other(event) => {
                    if event.get("type").and_then(Value::as_str) == Some("turn_completed") {
                        emit_turn_metrics(tx, ctx, agent_id, timestamp, &event);
                    }
                }
            }
            None
        }
        TpInboundMessage::TerminalOutput { slot, data } => {
            if let Some(generation) = requests.terminal_in(slot) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::TerminalFrame {
                        generation,
                        frame: crate::protocol::TerminalFrame::Output(data),
                    },
                );
            }
            None
        }
        TpInboundMessage::RawBinary(bytes) => {
            handle_inbound_frame(&bytes, tx, ctx, requests).map(|release| vec![release])
        }
        TpInboundMessage::TurnCompleted {
            agent_id,
            timestamp,
            turn_id,
            turn_metrics,
        } => {
            if !turn_metrics.is_empty() {
                let mut live = LiveItem::new(TimelineItem::Other, timestamp.to_iso_string(), None);
                live.turn_id = turn_id;
                live.turn_metrics = turn_metrics;
                emit(
                    tx,
                    ctx,
                    DaemonEvent::TimelineStreamItem {
                        agent_id: agent_id.as_ref().to_owned(),
                        live,
                    },
                );
            }
            None
        }
        TpInboundMessage::JournalSync(seq) => {
            if seq > requests.resume_seq {
                requests.resume_seq = seq;
            }
            None
        }
        TpInboundMessage::DiffChunk { path, hunks, done } => {
            emit(tx, ctx, DaemonEvent::DiffChunk { path, hunks, done });
            None
        }
        TpInboundMessage::QueueUpdate(payload) => {
            emit(tx, ctx, DaemonEvent::QueueUpdate(payload));
            None
        }
        TpInboundMessage::AgentUpsert { agent, project, is_status } => {
            let agent = *agent;
            let project = project.map(|p| *p);
            if !is_status
                && let Some(band) = &requests.band
            {
                if agent.archived_at.is_some() {
                    band.leave(&agent.id);
                } else {
                    band.set_status(&agent.id, agent.agent_status());
                }
            }
            emit(tx, ctx, DaemonEvent::AgentUpsert(agent, project));
            None
        }
        TpInboundMessage::AgentFastDelta(delta) => {
            if !delta.is_status
                && let Some(band) = &requests.band
                && let Some(ref st) = delta.status
            {
                band.set_status(&delta.id, crate::protocol::AgentStatus::from_wire(st));
            }
            emit(tx, ctx, DaemonEvent::AgentFastDelta(delta));
            None
        }
        TpInboundMessage::AgentDelta(delta) => {
            if !delta.is_status
                && let Some(band) = &requests.band
            {
                if delta.archived_at.is_some() {
                    band.leave(&delta.id);
                } else if delta.pending_permissions.as_ref().is_some_and(|p| !p.is_empty()) {
                    band.set_status(&delta.id, crate::protocol::AgentStatus::NeedsInput);
                } else if let Some(ref st) = delta.status {
                    band.set_status(&delta.id, crate::protocol::AgentStatus::from_wire(st));
                }
            }
            emit(tx, ctx, DaemonEvent::AgentDelta(delta));
            None
        }
        TpInboundMessage::AgentRemove(id) => {
            if let Some(band) = &requests.band {
                band.leave(&id);
            }
            emit(tx, ctx, DaemonEvent::AgentRemove(id));
            None
        }
        TpInboundMessage::WorkspaceUpsert(ws) => {
            emit(tx, ctx, DaemonEvent::WorkspaceUpsert(*ws));
            None
        }
        TpInboundMessage::WorkspaceFastDelta(delta) => {
            emit(tx, ctx, DaemonEvent::WorkspaceFastDelta(delta));
            None
        }
        TpInboundMessage::WorkspaceDelta(delta) => {
            emit(tx, ctx, DaemonEvent::WorkspaceDelta(delta));
            None
        }
        TpInboundMessage::WorkspaceRemove {
            id,
            empty_project,
            removed_project_id,
        } => {
            emit(
                tx,
                ctx,
                DaemonEvent::WorkspaceRemove {
                    id,
                    empty_project: empty_project.map(|p| *p),
                    removed_project_id,
                },
            );
            None
        }
        TpInboundMessage::FetchAgentsResponse {
            subscription_id,
            entries,
            ..
        } => {
            let mut list = Vec::with_capacity(entries.len());
            let mut deltas = Vec::new();
            let mut fast_deltas = Vec::new();
            for entry in entries {
                match entry {
                    AgentSnapshotOrDelta::Full(agent, project) => {
                        let agent = *agent;
                        if let Some(band) = &requests.band {
                            band.set_status(&agent.id, agent.agent_status());
                        }
                        list.push((agent, project.map(|p| *p)));
                    }
                    AgentSnapshotOrDelta::FastDelta(d) => {
                        if !d.is_status
                            && let Some(band) = &requests.band
                            && let Some(ref st) = d.status
                        {
                            band.set_status(&d.id, crate::protocol::AgentStatus::from_wire(st));
                        }
                        fast_deltas.push(d);
                    }
                    AgentSnapshotOrDelta::Delta(d) => {
                        if !d.is_status
                            && let Some(band) = &requests.band
                        {
                            if d.archived_at.is_some() {
                                band.leave(&d.id);
                            } else if d.pending_permissions.as_ref().is_some_and(|p| !p.is_empty()) {
                                band.set_status(&d.id, crate::protocol::AgentStatus::NeedsInput);
                            } else if let Some(ref st) = d.status {
                                band.set_status(&d.id, crate::protocol::AgentStatus::from_wire(st));
                            }
                        }
                        deltas.push(d);
                    }
                }
            }
            // Mixed responses depend on records already in the UI.
            if deltas.is_empty() && fast_deltas.is_empty() {
                requests.had_agents_snapshot = true;
                requests.cached_agents = list.iter().map(|(a, _)| CachedAgentRow::from_snapshot(a)).collect();
                emit(tx, ctx, DaemonEvent::AgentsSnapshot(list));
            } else {
                for (agent, project) in list {
                    emit(tx, ctx, DaemonEvent::AgentUpsert(agent, project));
                }
            }
            for d in fast_deltas {
                emit(tx, ctx, DaemonEvent::AgentFastDelta(d));
            }
            for d in deltas {
                emit(tx, ctx, DaemonEvent::AgentDelta(d));
            }
            replace_subscription_id(&mut requests.agent_subscription, subscription_id.as_deref())
        }
        TpInboundMessage::FetchWorkspacesResponse {
            subscription_id,
            workspaces,
            empty_projects,
            ..
        } => {
            let mut full = Vec::with_capacity(workspaces.len());
            let mut deltas = Vec::new();
            let mut fast_deltas = Vec::new();
            for entry in workspaces {
                match entry {
                    WorkspaceOrDelta::Full(ws) => full.push(*ws),
                    WorkspaceOrDelta::FastDelta(d) => fast_deltas.push(d),
                    WorkspaceOrDelta::Delta(d) => deltas.push(d),
                }
            }
            if deltas.is_empty() && fast_deltas.is_empty() {
                requests.had_workspaces_snapshot = true;
                requests.cached_workspaces = full.iter().map(CachedWorkspaceRow::from_descriptor).collect();
                emit(
                    tx,
                    ctx,
                    DaemonEvent::WorkspacesSnapshot {
                        workspaces: full,
                        empty_projects,
                    },
                );
            } else {
                emit(tx, ctx, DaemonEvent::EmptyProjects(empty_projects));
                for workspace in full {
                    emit(tx, ctx, DaemonEvent::WorkspaceUpsert(workspace));
                }
            }
            for d in fast_deltas {
                emit(tx, ctx, DaemonEvent::WorkspaceFastDelta(d));
            }
            for d in deltas {
                emit(tx, ctx, DaemonEvent::WorkspaceDelta(d));
            }
            replace_subscription_id(&mut requests.workspace_subscription, subscription_id.as_deref())
        }
        TpInboundMessage::FetchTimelineResponse {
            request_id,
            agent_id,
            is_before,
            is_after,
            reset,
            has_older,
            has_newer,
            window_max_seq,
            error,
            start,
            end,
            entries,
        } => {
            if let Some(req_id) = request_id.as_deref() {
                if let Some(hist_agent_id) = requests.history_reads.remove(req_id) {
                    let read = if error.is_some() {
                        None
                    } else {
                        HistoryRead::from_tp_page(
                            &entries,
                            is_after && !reset,
                            end,
                            has_newer,
                            has_older,
                            window_max_seq,
                        )
                    };
                    emit(tx, ctx, DaemonEvent::HistoryRead { agent_id: hist_agent_id, read });
                    return None;
                }
                requests.timelines.remove(req_id);
            }
            let result = match error {
                Some(reason) => Err(reason),
                None => Ok(TimelinePage {
                    entries,
                    is_older: is_before && !reset,
                    start,
                    end,
                    has_older,
                }),
            };
            emit_timeline_result(tx, ctx, request_id.as_deref(), agent_id, result);
            None
        }
        TpInboundMessage::FileExplorerResponse {
            request_id,
            cwd,
            path,
            is_file,
            error,
            content,
            entries,
        } => {
            if let Some(full_path) =
                request_id.as_deref().and_then(|id| requests.image_reads.remove(id))
            {
                emit_uploaded_image_result(tx, ctx, full_path, content, error);
                return None;
            }
            if is_file {
                emit(tx, ctx, DaemonEvent::FileContentLoaded { cwd, path, content, error });
            } else {
                emit(tx, ctx, DaemonEvent::FileListLoaded { cwd, path, entries, error });
            }
            None
        }
        TpInboundMessage::ProjectsList { projects, .. } => {
            let (follow_ups, cleared) = plan_project_icon_fetches(&projects, requests);
            emit(tx, ctx, DaemonEvent::ProjectsListed(projects));
            for project_id in cleared {
                emit(tx, ctx, DaemonEvent::ProjectIconCleared(project_id));
            }
            (!follow_ups.is_empty()).then_some(follow_ups)
        }
        TpInboundMessage::SendMessageResponse {
            request_id,
            refused,
            delivery_status,
            error,
            ..
        } => {
            if let Some((client_message_id, _)) = requests.answered(Some(&request_id)) {
                let err = refused.then(|| error.unwrap_or_else(|| "no reason given".to_owned()));
                let queued = delivery_status.as_deref() == Some("queued");
                emit(tx, ctx, DaemonEvent::MessageAnswered { client_message_id, queued, error: err });
            }
            None
        }
        TpInboundMessage::SubscriptionResponse {
            kind,
            subscription_id,
            ..
        } => match kind {
            0 => replace_subscription_id(&mut requests.timeline_subscription, subscription_id.as_deref()),
            1 => replace_subscription_id(&mut requests.event_subscription, subscription_id.as_deref()),
            2 => {
                if let Some(ref host) = requests.browser_host {
                    emit(
                        tx,
                        ctx,
                        DaemonEvent::BrowserHostRegistered {
                            label: host.identity.label.clone(),
                        },
                    );
                }
                replace_subscription_id(
                    &mut requests.browser_host_subscription,
                    subscription_id.as_deref(),
                )
            }
            _ => None,
        },
        TpInboundMessage::TimelineInvalidate { agent_id, .. } => {
            emit(tx, ctx, DaemonEvent::TimelineReplacement { agent_id });
            None
        }
        TpInboundMessage::RpcError { request_id, error, .. } => {
            let synth = json!({
                "requestId": request_id,
                "error": error,
            });
            handle_inbound_session_value("rpc_error", &synth, tx, ctx, requests)
        }
        TpInboundMessage::BackgroundWork { agent_id, items } => {
            emit(tx, ctx, DaemonEvent::BackgroundWork { agent_id, items });
            None
        }
        TpInboundMessage::GenericSession { msg_type, payload } => {
            handle_inbound_session_value(&msg_type, &payload, tx, ctx, requests)
        }
        TpInboundMessage::GenericTop(val) => handle_inbound_value(&val, tx, ctx, requests),
    }
}

fn handle_inbound_text(
    text: &str,
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    requests: &mut Requests,
) -> Option<Vec<String>> {
    let val: Value = serde_json::from_str(text).ok()?;
    handle_inbound_value(&val, tx, ctx, requests)
}

fn handle_inbound_value(
    val: &Value,
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    requests: &mut Requests,
) -> Option<Vec<String>> {
    let top_type = val.get("type")?.as_str()?;

    if top_type == "hello.challenge" {
        let nonce = val.get("nonce").and_then(Value::as_str)?;
        let daemon_pub = val.get("daemonPublicKeyB64").and_then(Value::as_str)?;
        let server_id = val.get("serverId").and_then(Value::as_str).unwrap_or("");
        if let Some(expected_pub) = requests.pinned_daemon_public_key_b64.as_deref()
            && expected_pub != daemon_pub
        {
            emit(
                tx,
                ctx,
                DaemonEvent::Disconnected {
                    reason: "Daemon public key in challenge did not match pinned key".into(),
                },
            );
            return None;
        }
        let sig = crate::device_auth::DeviceIdentity::global()
            .sign_challenge(server_id, daemon_pub, nonce);
        return Some(vec![build_hello_proof(&sig)]);
    }

    if top_type == "hello.rejected" {
        let msg = val
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| val.get("reason").and_then(Value::as_str))
            .unwrap_or("Handshake rejected")
            .to_owned();
        emit(tx, ctx, DaemonEvent::Disconnected { reason: msg });
        return None;
    }

    if top_type != "session" {
        return None;
    }

    let message = val.get("message")?;
    let msg_type = message.get("type")?.as_str()?;
    let payload = message.get("payload").unwrap_or(&Value::Null);
    if msg_type == "browser.automation.execute.request" {
        if let (Some(host), Some(reply_tx)) =
            (requests.browser_host.clone(), requests.browser_reply_tx.clone())
        {
            let req = message.clone();
            let fallback_ws = requests.active_workspace_id.clone();
            tokio::spawn(async move {
                let rx = host.execute_automation(req, fallback_ws);
                if let Ok(payload) = rx.await {
                    let _ = reply_tx.send(build_browser_automation_response(payload));
                }
            });
        }
        return None;
    }
    handle_inbound_session_value(msg_type, payload, tx, ctx, requests)
}

fn handle_inbound_session_value(
    msg_type: &str,
    payload: &Value,
    tx: &Sender<DaemonEvent>,
    ctx: &egui::Context,
    requests: &mut Requests,
) -> Option<Vec<String>> {
    let answered = payload.get("requestId").and_then(Value::as_str);
    if let Some(ask) = answered.and_then(|id| requests.asks.remove(id)) {
        let release = matches!(ask, Ask::Queue { .. })
            .then(|| replace_subscription(&mut requests.queue_subscription, payload))
            .flatten();
        emit(tx, ctx, DaemonEvent::Answered { ask, output: ask::outcome(payload) });
        return release;
    }

    match msg_type {
        "session.events.set_subscription.response" => {
            return replace_subscription(&mut requests.event_subscription, payload);
        }
        "browser.host.register.response" => {
            if let Some(ref host) = requests.browser_host {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::BrowserHostRegistered {
                        label: host.identity.label.clone(),
                    },
                );
            }
            return replace_subscription(&mut requests.browser_host_subscription, payload);
        }
        "browser.automation.execute.request" => {
            if let (Some(host), Some(reply_tx)) =
                (requests.browser_host.clone(), requests.browser_reply_tx.clone())
            {
                let req = json!({ "type": msg_type, "payload": payload });
                let fallback_ws = requests.active_workspace_id.clone();
                tokio::spawn(async move {
                    let rx = host.execute_automation(req, fallback_ws);
                    if let Ok(payload) = rx.await {
                        let _ = reply_tx.send(build_browser_automation_response(payload));
                    }
                });
            }
            return None;
        }
        "agent.detach.response" => {
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if let Some((agent_id, _)) = request_id.and_then(|id| requests.detaches.remove(id)) {
                let result = if payload.get("accepted").and_then(Value::as_bool) == Some(true) {
                    Ok(())
                } else {
                    Err(payload.get("error").and_then(Value::as_str).unwrap_or("Request failed").to_owned())
                };
                emit(tx, ctx, DaemonEvent::DetachAnswered { agent_id, result });
            }
        }
        "agent.queue.update" => emit(tx, ctx, DaemonEvent::QueueUpdate(payload.clone())),
        "agent.background_work.update" => {
            if let Some(agent_id) = payload.get("agentId").and_then(Value::as_str) {
                let items = payload.get("items").and_then(readable).unwrap_or_default();
                emit(tx, ctx, DaemonEvent::BackgroundWork { agent_id: agent_id.to_owned(), items });
            }
        }
        "agent_attention_required" => {
            // The daemon notifies one window unless the user is viewing the agent.
            if payload.get("shouldNotify") == Some(&Value::Bool(true))
                && let Some(agent_id) = payload.get("agentId").and_then(Value::as_str)
                && let Some(Ok(reason)) = payload.get("reason").map(AttentionReason::deserialize)
            {
                let body = payload.pointer("/notification/body").and_then(Value::as_str);
                let (agent_id, body) = (agent_id.to_owned(), body.unwrap_or_default().to_owned());
                emit(tx, ctx, DaemonEvent::AttentionRequired { agent_id, reason, body });
            }
        }
        "status" => {
            let status_kind = payload.get("status").and_then(Value::as_str).unwrap_or("");
            if status_kind == "server_info"
                && let Ok(info) = serde_json::from_value::<ServerInfo>(payload.clone())
            {
                requests.turbopaseo_version = info.wire_protocol_version();
                requests.pending_shm_fd_pass = info.tp3_shm.as_ref().is_some_and(|s| s.fd_pass);
                requests.pending_shm_path = info
                    .tp3_shm
                    .as_ref()
                    .and_then(|s| s.path.clone())
                    .filter(|s| !s.is_empty());
                let mut delta_resumed = false;
                if let Some(resume) = payload
                    .get("resume")
                    .or_else(|| payload.pointer("/features/resume"))
                {
                    if let Some(ep) = resume.get("epoch").and_then(Value::as_str) {
                        requests.resume_epoch = Some(ep.to_owned());
                    }
                    if let Some(seq) = resume.get("seq").and_then(Value::as_u64) {
                        requests.resume_seq = seq;
                    }
                    if resume.get("resumed").and_then(Value::as_bool) == Some(true)
                        && requests.has_directory_bootstrap()
                    {
                        delta_resumed = true;
                    }
                }
                let lan_pairing = info.features.lan_pairing;
                let server_id = info.server_id.clone();
                requests.connected_server_id = Some(server_id.clone());
                let force_full = std::mem::take(&mut requests.needs_full_refresh_on_reconnect);
                if force_full {
                    delta_resumed = false;
                }
                // Resend daemon-deduplicated messages ONLY after `server_info` verifies
                // authentication and matching `server_id`. Messages belonging to a different
                // server are drained and failed rather than sent to the wrong host.
                let mut resend_payloads = Vec::new();
                let mut kept_messages = Vec::new();
                for msg in std::mem::take(&mut requests.messages) {
                    let matches_server = msg
                        .server_id
                        .as_deref()
                        .is_none_or(|orig| orig.is_empty() || orig == server_id);
                    if matches_server {
                        resend_payloads.push(msg.payload.clone());
                        kept_messages.push(msg);
                    } else {
                        let err = Some("Connected to a different daemon; message was not resent".to_owned());
                        let event = if msg.is_switch {
                            DaemonEvent::ProviderSwitchAnswered {
                                client_message_id: msg.client_message_id,
                                queued: false,
                                committed: false,
                                error: err,
                            }
                        } else {
                            DaemonEvent::MessageAnswered {
                                client_message_id: msg.client_message_id,
                                queued: false,
                                error: err,
                            }
                        };
                        emit(tx, ctx, event);
                    }
                }
                requests.messages = kept_messages;

                requests.clipboard_sync_supported = info.features.clipboard_sync;
                let sub_clipboard =
                    requests.clipboard_sync_wanted && requests.clipboard_sync_supported;
                emit(tx, ctx, DaemonEvent::Connected(info));
                if delta_resumed {
                    emit(tx, ctx, DaemonEvent::SessionResumed);
                    // The TP3 resume journal replays agent and workspace updates, not project
                    // metadata, custom project icons, or non-journaled initial snapshots.
                    let mut resume_reqs = vec![
                        build_set_event_subscriptions_with_clipboard(
                            &next_req_id("subev"),
                            !requests.no_alerts,
                            sub_clipboard,
                        ),
                        build_project_list(&next_req_id("projlist")),
                    ];
                    append_missing_aux_bootstrap(requests, &mut resume_reqs, false);
                    if lan_pairing {
                        resume_reqs.push(build_lan_discovery_list(&next_req_id("landisc"), true, false));
                        resume_reqs.push(build_lan_pairing_pending_list(&next_req_id("lanpend"), true));
                    }
                    if let Some(ref host) = requests.browser_host {
                        resume_reqs.push(build_browser_host_register(
                            &next_req_id("bhost"),
                            &host.identity.label,
                            &host.identity.instance_id,
                        ));
                    }
                    resume_reqs.extend(resend_payloads);
                    return Some(resume_reqs);
                }
                let mut initial = vec![
                    build_set_event_subscriptions_with_clipboard(
                        &next_req_id("subev"),
                        !requests.no_alerts,
                        sub_clipboard,
                    ),
                    build_fetch_workspaces(&next_req_id("workspaces")),
                    build_fetch_agents(&next_req_id("agents")),
                    build_project_list(&next_req_id("projlist")),
                ];
                append_missing_aux_bootstrap(requests, &mut initial, true);
                if lan_pairing {
                    initial.push(build_lan_discovery_list(&next_req_id("landisc"), true, true));
                    initial.push(build_lan_pairing_pending_list(&next_req_id("lanpend"), true));
                }
                if let Some(ref host) = requests.browser_host {
                    initial.push(build_browser_host_register(
                        &next_req_id("bhost"),
                        &host.identity.label,
                        &host.identity.instance_id,
                    ));
                }
                initial.extend(resend_payloads);
                return Some(initial);
            } else if status_kind == "plugin_settings_changed" {
                let plugin_id = payload
                    .get("pluginId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let settings_id = payload
                    .get("settingsId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PluginSettingsChanged {
                        plugin_id,
                        settings_id,
                    },
                );
            } else if status_kind == "agent_refreshed" {
                let req_id = payload.get("requestId").and_then(Value::as_str).unwrap_or("");
                if let Some((plugin_id, method, call)) = requests.plugin_calls.remove(req_id) {
                    let output = Ok(Value::Null);
                    emit(tx, ctx, DaemonEvent::PluginCallAnswered { plugin_id, method, call, output });
                }
            } else if status_kind == "plugin_catalog_changed" {
                return Some(vec![build_plugin_list(&next_req_id("plist"))]);
            } else if status_kind == "daemon_config_changed" {
                emit_daemon_config(payload, tx, ctx);
            }
        }
        "file.upload.response" => {
            let req_id = payload
                .get("requestId")
                .and_then(Value::as_str)
                .unwrap_or("");
            if let Some(pending) = requests.file_uploads.remove(req_id) {
                let err = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                let result = if let Some(err) = err {
                    Err(err.to_owned())
                } else if let Some(file_val) = payload.get("file")
                    && !file_val.is_null()
                    && let Ok(file) = UploadedFileAttachment::deserialize(file_val)
                {
                    Ok(file)
                } else {
                    Err(format!("Upload of {} returned an invalid response", pending.file_name))
                };
                emit(
                    tx,
                    ctx,
                    DaemonEvent::FileUploadFinished {
                        upload_id: pending.upload_id,
                        target: pending.target,
                        result,
                    },
                );
            }
        }
        "clipboard.sync.update" => {
            let origin_id = payload
                .get("originId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let content_hash = payload
                .get("contentHash")
                .and_then(Value::as_str)
                .unwrap_or("");
            let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
            if !origin_id.is_empty() && !content_hash.is_empty() && !text.is_empty() {
                let origin_label = payload
                    .get("originLabel")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let byte_length = payload
                    .get("byteLength")
                    .and_then(Value::as_u64)
                    .map_or(text.len(), |n| n as usize);
                let sent_at_ms = payload
                    .get("sentAtMs")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::ClipboardSyncReceived {
                        origin_id: origin_id.to_owned(),
                        origin_label,
                        content_hash: content_hash.to_owned(),
                        text: text.to_owned(),
                        byte_length,
                        sent_at_ms,
                    },
                );
            }
        }
        "agent.skills.reconcile.response" => {
            if let Some(installed) = payload.get("installed").and_then(Value::as_array) {
                emit(tx, ctx, DaemonEvent::AgentSkillsReconciled { installed: installed.len() });
            } else {
                emit(tx, ctx, DaemonEvent::ErrorBanner("Invalid built-in skills response".into()));
            }
        }
        "get_daemon_config_response" | "set_daemon_config_response" => {
            if let Some(req_id) = payload.get("requestId").and_then(Value::as_str) {
                requests.daemon_config_sets.remove(req_id);
            }
            requests.aux_bootstrap_done |= AUX_DAEMON_CONFIG;
            emit_daemon_config(payload, tx, ctx);
        }
        "cancel_agent_response" => {
            let req_id = payload.get("requestId").and_then(Value::as_str);
            let tracked = req_id.and_then(|id| requests.cancels.remove(id));
            let err = payload
                .get("error")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let rejected = payload.get("accepted") == Some(&Value::Bool(false));
            if err.is_some() || rejected {
                let agent_id = tracked
                    .or_else(|| payload.get("agentId").and_then(Value::as_str).map(str::to_owned))
                    .unwrap_or_default();
                if !agent_id.is_empty() {
                    emit(
                        tx,
                        ctx,
                        DaemonEvent::CancelAgentFailed {
                            agent_id,
                            error: err.unwrap_or("Daemon refused to cancel agent").to_owned(),
                        },
                    );
                }
            }
        }
        "set_workspace_pin_response" => {
            let req_id = payload.get("requestId").and_then(Value::as_str);
            let tracked = req_id.and_then(|id| requests.workspace_pins.remove(id));
            let err = payload
                .get("error")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let rejected = payload.get("accepted") == Some(&Value::Bool(false));
            if (err.is_some() || rejected)
                && let Some((workspace_id, pinned)) = tracked
            {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::WorkspacePinFailed {
                        workspace_id,
                        pinned,
                        error: err.unwrap_or("Daemon refused workspace pin change").to_owned(),
                    },
                );
            }
        }
        "speech.local_models.list.response" => {
            if let Some(err) = payload
                .get("error")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                emit(tx, ctx, DaemonEvent::LocalSpeechModelsLoaded(Err(err.to_owned())));
            } else if let Some(models_val) = payload.get("models")
                && let Some(models) = readable::<LocalSpeechModel>(models_val)
            {
                emit(tx, ctx, DaemonEvent::LocalSpeechModelsLoaded(Ok(models)));
            } else {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::LocalSpeechModelsLoaded(Err(
                        "Invalid local speech models response".to_owned(),
                    )),
                );
            }
        }
        "speech.local_models.download.response" | "speech.local_models.delete.response" => {
            if let Some(err) = payload
                .get("error")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                emit(tx, ctx, DaemonEvent::LocalSpeechModelActionFailed(err.to_owned()));
            }
            return Some(vec![build_speech_local_models_list(&next_req_id("slmlist"))]);
        }
        "project.list.response" => {
            if let Some(proj_val) = payload.get("projects")
                && let Some(projects) = readable::<ProjectDescriptor>(proj_val)
            {
                let (follow_ups, cleared) = plan_project_icon_fetches(&projects, requests);
                emit(tx, ctx, DaemonEvent::ProjectsListed(projects));
                for project_id in cleared {
                    emit(tx, ctx, DaemonEvent::ProjectIconCleared(project_id));
                }
                if !follow_ups.is_empty() {
                    return Some(follow_ups);
                }
            }
        }
        "project.update" => {
            let kind = payload.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind == "upsert" {
                if let Some(prj_val) = payload.get("project")
                    && let Ok(project) = ProjectDescriptor::deserialize(prj_val)
                {
                    let project_id = project.project_id.clone();
                    let next_rev = project.icon_revision_key();
                    emit(tx, ctx, DaemonEvent::ProjectUpsert(project));
                    if !project_id.is_empty() {
                        if let Some(rev) = next_rev {
                            if requests.project_icon_revisions.get(&project_id) != Some(&rev) {
                                requests
                                    .pending_project_icon_revisions
                                    .insert(project_id.clone(), rev);
                                return Some(vec![build_project_icon_get(
                                    &next_req_id("picon"),
                                    &project_id,
                                )]);
                            }
                        } else {
                            requests.pending_project_icon_revisions.remove(&project_id);
                            if requests.project_icon_revisions.remove(&project_id).is_some() {
                                emit(tx, ctx, DaemonEvent::ProjectIconCleared(project_id));
                            }
                        }
                    }
                }
            } else if kind == "remove"
                && let Some(project_id) = payload.get("projectId").and_then(Value::as_str)
            {
                requests.pending_project_icon_revisions.remove(project_id);
                requests.project_icon_revisions.remove(project_id);
                emit(tx, ctx, DaemonEvent::ProjectRemoved(project_id.to_owned()));
            }
        }
        "project.icon.get.response" => {
            if let Some(project_id) = payload.get("projectId").and_then(Value::as_str) {
                let pending_rev = requests.pending_project_icon_revisions.remove(project_id);
                if let Some(icon_obj) = payload.get("icon")
                    && !icon_obj.is_null()
                    && let Some(b64) = icon_obj.get("data").and_then(Value::as_str)
                    && let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64)
                {
                    let mime_type = icon_obj
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .unwrap_or("image/png")
                        .to_owned();
                    let color = project_icon_color(&raw, mime_type.contains("svg"));
                    if let Some(rev) = pending_rev {
                        requests.project_icon_revisions.insert(project_id.to_owned(), rev);
                    }
                    emit(
                        tx,
                        ctx,
                        DaemonEvent::ProjectIconLoaded {
                            project_id: project_id.to_owned(),
                            mime_type,
                            bytes: Arc::from(raw),
                            color,
                        },
                    );
                } else if payload
                    .get("error")
                    .and_then(Value::as_str)
                    .is_none_or(|e| e.trim().is_empty())
                    && requests.project_icon_revisions.remove(project_id).is_some()
                {
                    emit(tx, ctx, DaemonEvent::ProjectIconCleared(project_id.to_owned()));
                }
            }
        }
        "plugin.list.response" => {
            if let Some(list_val) = payload.get("plugins")
                && let Some(list) = readable::<PluginListItem>(list_val)
            {
                requests.aux_bootstrap_done |= AUX_PLUGINS;
                let follow_ups = plugin_bootstrap(requests, &list);
                emit(tx, ctx, DaemonEvent::PluginsListed(list));
                return (!follow_ups.is_empty()).then_some(follow_ups);
            }
        }
        "plugin.catalog.get.response" => {
            if let Some(list_val) = payload.get("plugins")
                && let Some(list) = readable::<PluginCatalogEntry>(list_val)
            {
                emit(tx, ctx, DaemonEvent::PluginCatalogLoaded(list));
            }
        }
        "plugin.logs.get.response" => {
            if let Some(plugin_id) = payload.get("pluginId").and_then(Value::as_str)
                && let Some(entries_val) = payload.get("entries")
                && let Some(entries) = readable::<PluginLogEntry>(entries_val)
            {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PluginLogsLoaded {
                        plugin_id: plugin_id.to_owned(),
                        entries,
                    },
                );
            }
        }
        "plugin.enable.response"
        | "plugin.disable.response"
        | "plugin.reload.response"
        | "plugin.remove.response" => {
            if let Some(err) = payload.get("error").and_then(Value::as_str)
                && !err.is_empty()
            {
                emit(tx, ctx, DaemonEvent::ErrorBanner(format!("Plugin error: {err}")));
            }
            return Some(vec![build_plugin_list(&next_req_id("plist"))]);
        }
        "plugin.rpc.invoke.response" => {
            let req_id = payload.get("requestId").and_then(Value::as_str).unwrap_or("");
            if let Some((plugin_id, method, call)) = requests.plugin_calls.remove(req_id) {
                let output = payload.get("output").cloned().unwrap_or(Value::Null);
                if plugin_id == crate::cua::PLUGIN && call & crate::cua::PICTURE != 0 {
                    let (tx, ctx) = (tx.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let result = crate::cua::read_picture(output);
                        emit(&tx, &ctx, DaemonEvent::CuaPicture { call, result });
                    });
                    return None;
                }
                let output = Ok(output);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PluginCallAnswered {
                        plugin_id,
                        method,
                        call,
                        output,
                    },
                );
            } else if let Some(req) = requests.plugin_rpcs.remove(req_id) {
                let output = payload.get("output").cloned().unwrap_or(Value::Null);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PluginRpcResponse {
                        plugin_id: req.plugin_id,
                        method: req.method,
                        refresh_usage: req.refresh_usage,
                        output,
                    },
                );
            }
        }
        "plugin.rpc.subscribe.response" => {
            let text = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or("");
            let (request, stream) = (text("requestId"), text("subscriptionId"));
            if let Some(board) = requests.board.as_mut().filter(|board| board.request_id == request) {
                board.subscription_id = Some(stream.to_owned());
                return None;
            }
            if request.starts_with("board-") {
                return Some(vec![build_release_subscription(&next_req_id("unsub"), stream)]);
            }
            if let Some(cua) = requests.cua.as_mut().filter(|cua| cua.request_id == request) {
                cua.subscription_id = Some(stream.to_owned());
                return None;
            }
            if request.starts_with("cua-") {
                return Some(vec![build_release_subscription(&next_req_id("unsub"), stream)]);
            }
            if let Some(manager) = requests.manager.as_mut().filter(|m| m.request_id == request) {
                manager.subscription_id = Some(stream.to_owned());
                return None;
            }
            if request.starts_with("manager-") {
                return Some(vec![build_release_subscription(&next_req_id("unsub"), stream)]);
            }
            match requests.plugin_subs.remove(request) {
                Some(Some((plugin_id, sub))) => {
                    requests.plugin_streams.insert(stream.to_owned(), (plugin_id.clone(), sub));
                    emit(tx, ctx, DaemonEvent::PluginSubscription { plugin_id, sub, news: PluginNews::Live });
                }
                Some(None) => return Some(vec![build_release_subscription(&next_req_id("release"), stream)]),
                None => {}
            }
        }
        "plugin.rpc.event" | "plugin.rpc.closed"
            if requests.board.as_ref().is_some_and(|board| {
                board.subscription_id.is_some()
                    && board.subscription_id.as_deref() == payload.get("subscriptionId").and_then(Value::as_str)
            }) =>
        {
            let watch = requests.board.as_ref()?.watch;
            let result = if let Some(event) = payload.get("event") {
                crate::board::Feed::deserialize(event).map_err(|e| format!("Invalid board update: {e}"))
            } else {
                requests.board = None;
                Err(payload.get("error").and_then(Value::as_str).unwrap_or("Board closed").to_owned())
            };
            emit(tx, ctx, DaemonEvent::BoardFeed { watch, result });
        }
        "plugin.rpc.event" | "plugin.rpc.closed"
            if requests.cua.as_ref().is_some_and(|cua| {
                cua.subscription_id.is_some()
                    && cua.subscription_id.as_deref() == payload.get("subscriptionId").and_then(Value::as_str)
            }) =>
        {
            let watch = requests.cua.as_ref()?.watch;
            let result = if let Some(event) = payload.get("event") {
                crate::cua::CuaStatus::deserialize(event).map_err(|e| format!("Invalid update: {e}"))
            } else {
                requests.cua = None;
                Err(payload.get("error").and_then(Value::as_str).unwrap_or("The daemon stopped sending updates.").to_owned())
            };
            emit(tx, ctx, DaemonEvent::CuaStatus { watch, result });
        }
        "plugin.rpc.event" | "plugin.rpc.closed"
            if requests.manager.as_ref().is_some_and(|manager| {
                manager.subscription_id.is_some()
                    && manager.subscription_id.as_deref() == payload.get("subscriptionId").and_then(Value::as_str)
            }) =>
        {
            let watch = requests.manager.as_ref()?.watch;
            let result = if let Some(event) = payload.get("event") {
                Ok(event.clone())
            } else {
                requests.manager = None;
                Err(payload.get("error").and_then(Value::as_str).unwrap_or("Manager watch closed").to_owned())
            };
            emit(tx, ctx, DaemonEvent::ManagerEvent { watch, result });
        }
        "plugin.rpc.event" => {
            let stream = payload.get("subscriptionId").and_then(Value::as_str).unwrap_or("");
            if let Some((plugin_id, sub)) = requests.plugin_streams.get(stream).cloned() {
                let news = PluginNews::Event(payload.get("event").cloned().unwrap_or(Value::Null));
                emit(tx, ctx, DaemonEvent::PluginSubscription { plugin_id, sub, news });
            }
        }
        "plugin.rpc.closed" => {
            let stream = payload.get("subscriptionId").and_then(Value::as_str).unwrap_or("");
            if let Some((plugin_id, sub)) = requests.plugin_streams.remove(stream) {
                let news = if payload.get("error").is_some() { PluginNews::Lost } else { PluginNews::Ended };
                emit(tx, ctx, DaemonEvent::PluginSubscription { plugin_id, sub, news });
            }
        }
        "plugin.notification" => {
            if let Ok(notification) = PluginNotification::deserialize(payload) {
                emit(tx, ctx, DaemonEvent::PluginNotification(notification));
            }
        }
        "pong" => {
            requests.seen_pong = true;
            if let Some(sent) = payload.get("clientSentAt").and_then(Value::as_u64) {
                emit(tx, ctx, DaemonEvent::Rtt(requests.round_trip(sent)));
            }
        }
        "daemon.get_status.response" => {
            if let Ok(status) = serde_json::from_value::<DaemonStatus>(payload.clone()) {
                requests.aux_bootstrap_done |= AUX_DAEMON_STATUS;
                emit(tx, ctx, DaemonEvent::DaemonStatus(status));
            }
        }
        "lan.discovery.list.response" => {
            let peers = payload
                .get("peers")
                .and_then(readable::<LanDiscoveredPeer>)
                .unwrap_or_default();
            let enabled = payload.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let self_fingerprint = payload
                .get("selfFingerprint")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            emit(
                tx,
                ctx,
                DaemonEvent::LanDiscoveryUpdated {
                    peers,
                    enabled,
                    self_fingerprint,
                },
            );
            return replace_subscription(&mut requests.lan_discovery_subscription, payload);
        }
        "lan.discovery.changed" => {
            if let Some(peers) = payload.get("peers").and_then(readable::<LanDiscoveredPeer>) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::LanDiscoveryUpdated {
                        peers,
                        enabled: true,
                        self_fingerprint: None,
                    },
                );
            }
        }
        "lan.pairing.pending.list.response" => {
            let pending = payload
                .get("requests")
                .and_then(readable::<LanPairingIncoming>)
                .unwrap_or_default();
            emit(tx, ctx, DaemonEvent::LanPairingPendingUpdated(pending));
            return replace_subscription(&mut requests.lan_pairing_subscription, payload);
        }
        "lan.pairing.incoming" => {
            if let Some(req_val) = payload.get("request")
                && let Ok(incoming) = serde_json::from_value::<LanPairingIncoming>(req_val.clone())
            {
                emit(tx, ctx, DaemonEvent::LanPairingIncoming(incoming));
            }
        }
        "lan.pairing.resolved" => {
            if let Some(pairing_id) = payload.get("pairingId").and_then(Value::as_str) {
                let outcome = payload
                    .get("outcome")
                    .and_then(Value::as_str)
                    .unwrap_or("cancelled")
                    .to_owned();
                let peer_label = payload
                    .get("peerLabel")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::LanPairingResolved {
                        pairing_id: pairing_id.to_owned(),
                        outcome,
                        peer_label,
                    },
                );
            }
        }
        "lan.pairing.start.response" => {
            if let Some(req_id) = payload.get("requestId").and_then(Value::as_str) {
                requests.lan_pairing_starts.remove(req_id);
            }
            if let Ok(started) = serde_json::from_value::<LanPairingStarted>(payload.clone()) {
                emit(tx, ctx, DaemonEvent::LanPairingStarted(started));
            }
        }
        "lan.pairing.submit_pin.response" => {
            if let Some(req_id) = payload.get("requestId").and_then(Value::as_str) {
                requests.lan_pairing_submits.remove(req_id);
            }
            if let Some(paired_val) = payload.get("paired")
                && let Ok(result) = serde_json::from_value::<LanPairingResult>(paired_val.clone())
            {
                emit(tx, ctx, DaemonEvent::LanPairingCompleted(result));
            }
        }
        "resources.snapshot.response" => {
            emit(tx, ctx, DaemonEvent::HostResourcesSnapshot(payload.clone()));
        }
        "get_providers_snapshot_response" | "providers_snapshot_update" => {
            if let Some(entries_val) = payload.get("entries")
                && let Some(entries) = readable::<ProviderSnapshotEntry>(entries_val)
            {
                requests.aux_bootstrap_done |= AUX_PROVIDERS;
                emit(tx, ctx, DaemonEvent::ProvidersSnapshot(entries));
            }
        }
        "fetch_workspaces_response" => {
            requests.had_workspaces_snapshot = true;
            let workspaces = payload
                .get("entries")
                .and_then(readable::<WorkspaceDescriptor>)
                .unwrap_or_default();
            let empty_projects = payload
                .get("emptyProjects")
                .and_then(readable::<ProjectDescriptor>)
                .unwrap_or_default();
            emit(
                tx,
                ctx,
                DaemonEvent::WorkspacesSnapshot {
                    workspaces,
                    empty_projects,
                },
            );
            return replace_subscription(&mut requests.workspace_subscription, payload);
        }
        "workspace_update" => {
            let kind = payload.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind == "upsert" {
                if let Some(ws_val) = payload.get("workspace")
                    && let Ok(ws) = serde_json::from_value::<WorkspaceDescriptor>(ws_val.clone())
                {
                    emit(tx, ctx, DaemonEvent::WorkspaceUpsert(ws));
                }
            } else if kind == "remove"
                && let Some(id) = payload.get("id").and_then(Value::as_str)
            {
                let empty_project = payload
                    .get("emptyProject")
                    .and_then(|v| serde_json::from_value::<ProjectDescriptor>(v.clone()).ok());
                let removed_project_id = payload
                    .get("removedProjectId")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::WorkspaceRemove {
                        id: id.to_owned(),
                        empty_project,
                        removed_project_id,
                    },
                );
            }
        }
        "fetch_agents_response" => {
            if let Some(mut list) = directory_entries(payload) {
                for (agent, _) in &mut list {
                    agent.normalize_option_controls();
                }
                requests.had_agents_snapshot = true;
                if let Some(band) = &requests.band {
                    for (agent, _) in &list {
                        band.set_status(&agent.id, agent.agent_status());
                    }
                }
                emit(tx, ctx, DaemonEvent::AgentsSnapshot(list));
            }
            return replace_subscription(&mut requests.agent_subscription, payload);
        }
        "fetch_agent_response" => {
            if let Some(agent_val) = payload.get("agent").filter(|v| !v.is_null())
                && let Ok(mut agent) = serde_json::from_value::<AgentSnapshot>(agent_val.clone())
            {
                agent.normalize_option_controls();
                if agent.controls.is_none() {
                    // Full JSON response from the daemon with no controls/features means 0 controls.
                    agent.controls = Some(Vec::new());
                }
                let project = payload
                    .get("project")
                    .and_then(|p| serde_json::from_value::<ProjectPlacement>(p.clone()).ok());
                emit(tx, ctx, DaemonEvent::AgentUpsert(agent, project));
            }
        }
        "provider.controls.list.response" => {
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if let Some(key) = request_id.and_then(|id| requests.provider_controls_requests.remove(id))
            {
                let controls = payload
                    .get("controls")
                    .and_then(readable::<AgentOptionControl>)
                    .unwrap_or_default();
                let options = payload
                    .get("options")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let error = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::ProviderControlsLoaded {
                        key,
                        controls,
                        options,
                        error,
                    },
                );
            }
        }
        "list_provider_features_response" => {
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if let Some(key) = request_id.and_then(|id| requests.provider_controls_requests.remove(id))
            {
                let features = payload
                    .get("features")
                    .and_then(readable::<AgentFeature>)
                    .unwrap_or_default();
                let controls = controls_from_features(&features);
                let options = options_from_features(&features);
                let error = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::ProviderControlsLoaded {
                        key,
                        controls,
                        options,
                        error,
                    },
                );
            }
        }
        "fetch_agent_history_response" => {
            let mut list = directory_entries(payload)?;
            let oldest = list.last().and_then(|(agent, _)| parse_iso_secs(agent.updated_at.as_deref()?));
            let is_new = oldest.zip(requests.archive_since).is_some_and(|(at, since)| at >= since);
            let left = if requests.archive_pages > 0 || !is_new {
                &mut requests.archive_pages
            } else {
                &mut requests.new_archive_pages
            };
            let next = payload.pointer("/pageInfo/nextCursor").and_then(Value::as_str);
            let next = next.filter(|_| *left > 0);
            *left = left.saturating_sub(1);
            // Older daemons send active agents too.
            list.retain(|(agent, _)| agent.archived_at.is_some());
            emit(tx, ctx, DaemonEvent::ArchivedAgentsListed { list, is_last: next.is_none() });
            return Some(vec![build_fetch_archived_agents(&next_req_id("arch"), Some(next?))]);
        }
        "agent_update" => {
            let kind = payload.get("kind").and_then(Value::as_str).unwrap_or("");
            if kind == "upsert" {
                if let Some(agent_val) = payload.get("agent")
                    && let Ok(mut agent) = serde_json::from_value::<AgentSnapshot>(agent_val.clone())
                {
                    agent.normalize_option_controls();
                    let project = payload
                        .get("project")
                        .and_then(|p| serde_json::from_value::<ProjectPlacement>(p.clone()).ok());
                    if let Some(band) = &requests.band {
                        if agent.archived_at.is_some() {
                            band.leave(&agent.id);
                        } else {
                            band.set_status(&agent.id, agent.agent_status());
                        }
                    }
                    emit(tx, ctx, DaemonEvent::AgentUpsert(agent, project));
                }
            } else if kind == "remove"
                && let Some(id) = payload.get("agentId").and_then(Value::as_str)
            {
                if let Some(band) = &requests.band {
                    band.leave(id);
                }
                emit(tx, ctx, DaemonEvent::AgentRemove(id.to_owned()));
            }
        }
        "agent_status" => {
            if let Some(info_val) = payload.get("info")
                && let Ok(mut agent) = serde_json::from_value::<AgentSnapshot>(info_val.clone())
            {
                agent.normalize_option_controls();
                emit(tx, ctx, DaemonEvent::AgentUpsert(agent, None));
            }
        }
        "agent.create.response" => {
            let agent = payload.get("agent")
                .and_then(|agent| AgentSnapshot::deserialize(agent).ok())
                .map(|mut agent| {
                    agent.normalize_option_controls();
                    agent
                });
            let error = payload.get("error").and_then(Value::as_str).map(ToOwned::to_owned);
            let req_id = payload.get("requestId").and_then(Value::as_str);
            if let Some(request_id) = req_id.filter(|id| id.starts_with("arena-")) {
                let error = error.or_else(|| agent.is_none().then(|| response_error(payload)));
                emit(tx, ctx, DaemonEvent::ArenaCreated { request_id: request_id.to_owned(), agent, error });
            } else if let Some(agent) = agent {
                emit(tx, ctx, DaemonEvent::AgentCreated { agent, error });
            } else {
                emit(tx, ctx, DaemonEvent::CreateFailed(response_error(payload)));
            }
        }
        "workspace.create.response" => {
            if let Some(ws_val) = payload.get("workspace")
                && !ws_val.is_null()
                && let Ok(workspace) = serde_json::from_value::<WorkspaceDescriptor>(ws_val.clone())
            {
                let agent = payload
                    .get("agent")
                    .filter(|v| !v.is_null())
                    .and_then(|v| serde_json::from_value::<AgentSnapshot>(v.clone()).ok());
                let error = payload.get("error").and_then(Value::as_str).map(ToOwned::to_owned);
                emit(tx, ctx, DaemonEvent::WorkspaceCreated { workspace, agent, error });
            } else {
                emit(tx, ctx, DaemonEvent::CreateFailed(response_error(payload)));
            }
        }
        "project.add.response"
        | "project.create_directory.response"
        | "project.github.clone.response" => {
            if let Some(prj_val) = payload.get("project")
                && !prj_val.is_null()
                && let Ok(project) = serde_json::from_value::<ProjectDescriptor>(prj_val.clone())
            {
                emit(tx, ctx, DaemonEvent::ProjectAdded(project));
                return Some(vec![build_project_list(&next_req_id("projlist"))]);
            }
            emit(tx, ctx, DaemonEvent::ProjectAddFailed(response_error(payload)));
        }
        "workspace.github.search_repositories.response" => {
            let req_id = payload.get("requestId").and_then(Value::as_str).unwrap_or("");
            let query = requests.github_queries.remove(req_id).unwrap_or_default();
            let found = search_result(payload, "repositories");
            emit(tx, ctx, DaemonEvent::GithubReposLoaded { query, found });
        }
        "directory_suggestions_response" => {
            let req_id = payload.get("requestId").and_then(Value::as_str).unwrap_or("");
            let query = requests.dir_queries.remove(req_id).unwrap_or_default();
            let found = search_result(payload, "directories");
            emit(tx, ctx, DaemonEvent::DirectorySuggestionsLoaded { query, found });
        }
        "branch_suggestions_response" => {
            let req_id = payload.get("requestId").and_then(Value::as_str).unwrap_or("");
            let (cwd, query) = requests.branch_queries.remove(req_id).unwrap_or_default();
            let found = if payload.get("branchDetails").is_some() {
                search_result(payload, "branchDetails")
            } else {
                let named = |name| BranchItem { name, ..Default::default() };
                search_result(payload, "branches")
                    .map(|names| names.into_iter().map(named).collect())
            };
            emit(tx, ctx, DaemonEvent::BranchSuggestionsLoaded { cwd, query, found });
        }
        "agent_archived" | "agent_deleted" => {
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if msg_type == "agent_archived" && requests.answer_archive(request_id, Ok(()), tx, ctx) {
                return None;
            }
            if let Some(id) = payload.get("agentId").and_then(Value::as_str) {
                emit(tx, ctx, DaemonEvent::AgentRemove(id.to_owned()));
            }
        }
        "agent.timeline.set_subscription.response" => {
            return replace_subscription(&mut requests.timeline_subscription, payload);
        }
        "fetch_agent_timeline_response" => {
            if let Some(req_id) = payload.get("requestId").and_then(Value::as_str) {
                if let Some(agent_id) = requests.history_reads.remove(req_id) {
                    let read = HistoryRead::from_page(payload);
                    emit(tx, ctx, DaemonEvent::HistoryRead { agent_id, read });
                    return None;
                }
                requests.timelines.remove(req_id);
            }
            let agent_id = payload
                .get("agentId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let req_id = payload.get("requestId").and_then(Value::as_str);
            if let Some(reason) = payload.get("error").and_then(Value::as_str) {
                emit_timeline_result(tx, ctx, req_id, agent_id, Err(reason.to_owned()));
                return None;
            }
            let flag = |key: &str| payload.get(key).and_then(Value::as_bool);
            let cursor = |key: &str| TimelineCursor::deserialize(payload.get(key)?).ok();
            let page = TimelinePage {
                entries: payload.get("entries").and_then(readable).unwrap_or_default(),
                is_older: payload.get("direction").and_then(Value::as_str) == Some("before")
                    && !flag("reset").unwrap_or(false),
                start: cursor("startCursor"),
                end: cursor("endCursor"),
                has_older: flag("hasOlder").unwrap_or(false),
            };
            emit_timeline_result(tx, ctx, req_id, agent_id, Ok(page));
        }
        "agent_stream" => {
            let agent_id = payload
                .get("agentId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let timestamp = payload
                .get("timestamp")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let at = TimelineCursor::deserialize(payload).ok();
            if let Some(event) = payload.get("event") {
                let ev_type = event.get("type").and_then(Value::as_str).unwrap_or("");
                match ev_type {
                    "timeline" => {
                        if let Some(item_val) = event.get("item")
                            && let Ok(item) = TimelineItem::deserialize(item_val)
                        {
                            if let Some(band) = &requests.band {
                                band.hear(&agent_id, &item);
                            }
                            let live = LiveItem::new(item, timestamp, at).with_event_metrics(event, "turnMetrics");
                            emit(tx, ctx, DaemonEvent::TimelineStreamItem { agent_id, live });
                        }
                    }
                    "turn_completed" => emit_turn_metrics(tx, ctx, agent_id, timestamp, event),
                    "permission_requested" => {
                        if let Some(req_val) = event.get("request")
                            && let Ok(req) =
                                serde_json::from_value::<AgentPermissionRequest>(req_val.clone())
                        {
                            if let Some(band) = &requests.band {
                                band.set_status(&agent_id, crate::protocol::AgentStatus::NeedsInput);
                            }
                            emit(
                                tx,
                                ctx,
                                DaemonEvent::PermissionRequested {
                                    agent_id,
                                    request: req,
                                },
                            );
                        }
                    }
                    "permission_resolved" => {
                        if let Some(req_id) = event.get("requestId").and_then(Value::as_str) {
                            requests.permission_responses.remove(req_id);
                            emit(
                                tx,
                                ctx,
                                DaemonEvent::PermissionResolved {
                                    agent_id,
                                    request_id: req_id.to_owned(),
                                },
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        "agent.timeline.replacement" | "agent.timeline.rewind" => {
            if let Some(agent_id) = payload.get("agentId").and_then(Value::as_str) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::TimelineReplacement {
                        agent_id: agent_id.to_owned(),
                    },
                );
            }
        }
        "agent.provider_subagents.list.response" => {
            let error = payload.get("error").and_then(Value::as_str).map(str::to_owned);
            let parent_agent_id = payload
                .get("parentAgentId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if parent_agent_id.is_empty() {
                return None;
            }
            let subagents = payload
                .get("subagents")
                .and_then(readable::<ProviderSubagentDescriptor>)
                .unwrap_or_default();
            emit(
                tx,
                ctx,
                DaemonEvent::ProviderSubagentsListed {
                    parent_agent_id,
                    subagents,
                    error,
                },
            );
        }
        "agent.provider_subagents.timeline.get.response" => {
            let parent_agent_id = payload
                .get("parentAgentId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let subagent_id = payload
                .get("subagentId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if parent_agent_id.is_empty() || subagent_id.is_empty() {
                return None;
            }
            if let Some(reason) = payload.get("error").and_then(Value::as_str) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::ProviderSubagentTimelineFailed {
                        parent_agent_id,
                        subagent_id,
                        reason: reason.to_owned(),
                    },
                );
                return None;
            }
            if let Some(desc_val) = payload.get("descriptor")
                && !desc_val.is_null()
                && let Ok(desc) =
                    serde_json::from_value::<ProviderSubagentDescriptor>(desc_val.clone())
            {
                emit(tx, ctx, DaemonEvent::ProviderSubagentUpsert(desc));
            }
            let epoch = payload
                .get("epoch")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let provider = payload
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let rows = payload
                .get("rows")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|row| {
                            let item = TimelineItem::deserialize(row.get("item")?).ok()?;
                            let timestamp = row
                                .get("timestamp")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let seq = row.get("seq").and_then(Value::as_u64).unwrap_or(0);
                            let seq_start = row
                                .get("seqStart")
                                .and_then(Value::as_u64)
                                .unwrap_or(seq);
                            let seq_end = row
                                .get("seqEnd")
                                .and_then(Value::as_u64)
                                .unwrap_or(seq);
                            Some(TimelineEntryPayload {
                                provider: provider.clone(),
                                item,
                                turn_id: None,
                                timestamp,
                                seq_start,
                                seq_end,
                                turn_metrics: Vec::new(),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let end = payload
                .get("endCursor")
                .and_then(|v| TimelineCursor::deserialize(v).ok())
                .or_else(|| {
                    rows.last().map(|r| TimelineCursor {
                        epoch: epoch.clone(),
                        seq: r.seq_end,
                    })
                });
            let start = payload
                .get("startCursor")
                .and_then(|v| TimelineCursor::deserialize(v).ok());
            let flag = |key: &str| payload.get(key).and_then(Value::as_bool).unwrap_or(false);
            let page = TimelinePage {
                entries: rows,
                is_older: false,
                start,
                end,
                has_older: flag("hasOlder"),
            };
            page.prepare_code();
            emit(
                tx,
                ctx,
                DaemonEvent::ProviderSubagentTimelineLoaded {
                    parent_agent_id,
                    subagent_id,
                    page,
                },
            );
        }
        "agent.provider_subagents.update" => {
            let kind = payload.get("kind").and_then(Value::as_str).unwrap_or("");
            match kind {
                "upsert" => {
                    if let Some(sub_val) = payload.get("subagent")
                        && let Ok(desc) =
                            serde_json::from_value::<ProviderSubagentDescriptor>(sub_val.clone())
                    {
                        emit(tx, ctx, DaemonEvent::ProviderSubagentUpsert(desc));
                    }
                }
                "timeline" => {
                    let parent_agent_id = payload
                        .get("parentAgentId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let subagent_id = payload
                        .get("subagentId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let timestamp = payload
                        .get("timestamp")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let epoch = payload
                        .get("epoch")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let seq = payload.get("seq").and_then(Value::as_u64);
                    if !parent_agent_id.is_empty()
                        && !subagent_id.is_empty()
                        && let Some(item_val) = payload.get("item")
                        && let Ok(item) = TimelineItem::deserialize(item_val)
                    {
                        if let Some(band) = &requests.band {
                            band.hear_subagent(&parent_agent_id, &subagent_id, &item);
                        }
                        let at = seq.map(|seq| TimelineCursor { epoch, seq });
                        emit(
                            tx,
                            ctx,
                            DaemonEvent::ProviderSubagentTimelineItem {
                                parent_agent_id,
                                subagent_id,
                                live: LiveItem::new(item, timestamp, at),
                            },
                        );
                    }
                }
                "remove" => {
                    if let (Some(parent_agent_id), Some(subagent_id)) = (
                        payload.get("parentAgentId").and_then(Value::as_str),
                        payload.get("subagentId").and_then(Value::as_str),
                    ) {
                        emit(
                            tx,
                            ctx,
                            DaemonEvent::ProviderSubagentRemove {
                                parent_agent_id: parent_agent_id.to_owned(),
                                subagent_id: subagent_id.to_owned(),
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        "agent.provider_subagents.archive.response" => {
            if let Some(parent_agent_id) = payload.get("parentAgentId").and_then(Value::as_str)
                && let Some(archived) = payload.get("archived").and_then(Value::as_array)
            {
                for entry in archived {
                    if let Some(subagent_id) = entry.get("subagentId").and_then(Value::as_str) {
                        emit(
                            tx,
                            ctx,
                            DaemonEvent::ProviderSubagentRemove {
                                parent_agent_id: parent_agent_id.to_owned(),
                                subagent_id: subagent_id.to_owned(),
                            },
                        );
                    }
                }
            }
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if let Some((ArchiveTarget::ProviderSubagent { subagent_id, .. }, _)) =
                request_id.and_then(|id| requests.archives.get(id))
            {
                let archived = payload.get("archived").and_then(Value::as_array);
                let result = if let Some(error) = payload.get("error").and_then(Value::as_str) {
                    Err(error.to_owned())
                } else if archived.into_iter().flatten().any(|entry| {
                    entry.get("subagentId").and_then(Value::as_str) == Some(subagent_id.as_str())
                }) {
                    Ok(())
                } else {
                    Err(format!("Daemon skipped subagent {subagent_id}"))
                };
                requests.answer_archive(request_id, result, tx, ctx);
            }
        }
        "agent_permission_request" => {
            let agent_id = payload
                .get("agentId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if let Some(req_val) = payload.get("request")
                && let Ok(req) = serde_json::from_value::<AgentPermissionRequest>(req_val.clone())
            {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PermissionRequested {
                        agent_id,
                        request: req,
                    },
                );
            }
        }
        "agent_permission_resolved" => {
            if let (Some(agent_id), Some(req_id)) = (
                payload.get("agentId").and_then(Value::as_str),
                payload.get("requestId").and_then(Value::as_str),
            ) {
                requests.permission_responses.remove(req_id);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PermissionResolved {
                        agent_id: agent_id.to_owned(),
                        request_id: req_id.to_owned(),
                    },
                );
            }
        }
        "file_explorer_response" => {
            let request_id = payload.get("requestId").and_then(Value::as_str);
            let cwd = payload
                .get("cwd")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let path = payload
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let mode = payload.get("mode").and_then(Value::as_str).unwrap_or("");
            let error = payload
                .get("error")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            if let Some(full_path) =
                request_id.and_then(|id| requests.image_reads.remove(id))
            {
                let content = payload
                    .get("file")
                    .and_then(|f| f.get("content"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                emit_uploaded_image_result(tx, ctx, full_path, content, error);
                return None;
            }
            if mode == "list" {
                let entries = payload
                    .get("directory")
                    .and_then(|d| d.get("entries"))
                    .and_then(readable::<FileEntry>)
                    .unwrap_or_default();
                emit(
                    tx,
                    ctx,
                    DaemonEvent::FileListLoaded {
                        cwd,
                        path,
                        entries,
                        error,
                    },
                );
            } else if mode == "file" {
                let content = payload
                    .get("file")
                    .and_then(|f| f.get("content"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                emit(
                    tx,
                    ctx,
                    DaemonEvent::FileContentLoaded {
                        cwd,
                        path,
                        content,
                        error,
                    },
                );
            }
        }
        "checkout_status_response" | "checkout_status_update" => {
            if let Some(req_id) = payload.get("requestId").and_then(Value::as_str) {
                requests.checkout_status_requests.remove(req_id);
            }
            if let Some(status) = CheckoutStatus::from_payload(payload) {
                emit(tx, ctx, DaemonEvent::CheckoutStatus(status));
            }
        }
        "diff.subscribe.response" => return diff_opened(payload, tx, ctx, requests),
        "list_terminals_response" | "terminals_changed" => {
            if msg_type == "terminals_changed"
                && let Err(end) = requests.watched(payload)
            {
                return end.map(|message| vec![message]);
            }
            if let Some(terms) = payload
                .get("terminals")
                .and_then(readable::<TerminalInfo>)
            {
                let cwd = payload.get("cwd").and_then(Value::as_str).map(str::to_owned);
                emit(tx, ctx, DaemonEvent::TerminalsListed { cwd, terminals: terms });
            }
        }
        "subscribe_terminal_response" => {
            let id = payload.get("subscriptionId").and_then(Value::as_str);
            let request = payload.get("requestId").and_then(Value::as_str);
            let slot = payload.get("slot").and_then(Value::as_u64).and_then(|n| u8::try_from(n).ok());
            let resumed = payload.get("resumed").and_then(Value::as_bool).unwrap_or(false);
            let stream_epoch = payload
                .get("streamEpoch")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let stream_offset = payload.get("streamOffset").and_then(Value::as_u64);
            if let Some(at) = requests.observed.iter().position(|seen| request == Some(seen.request_id.as_str())) {
                if let Some(slot) = slot {
                    let generation = requests.observed[at].generation;
                    requests.observed[at].subscription = Some((slot, id.map(str::to_owned)));
                    if resumed {
                        emit(
                            tx,
                            ctx,
                            DaemonEvent::TerminalResumed {
                                generation,
                                stream_epoch,
                                stream_offset,
                            },
                        );
                    }
                } else {
                    let generation = requests.observed.swap_remove(at).generation;
                    let error = payload.get("error").and_then(Value::as_str)
                        .unwrap_or("Could not open terminal stream");
                    emit(tx, ctx, DaemonEvent::TerminalEnded { generation, error: Some(error.into()) });
                }
            } else if let Some(id) = id {
                return Some(vec![build_release_subscription(&next_req_id("unsub"), id)]);
            }
        }
        "terminal_stream_exit" => {
            if let Some(at) = requests.observed.iter().position(|active| {
                let id = active.subscription.as_ref().and_then(|(_, id)| id.as_deref());
                payload.get("terminalId").and_then(Value::as_str) == Some(active.terminal_id.as_str())
                    && active.subscription.is_some()
                    && payload.get("subscriptionId").and_then(Value::as_str) == id
            }) {
                let active = requests.observed.swap_remove(at);
                let error = payload.get("error").and_then(Value::as_str).map(str::to_owned);
                emit(tx, ctx, DaemonEvent::TerminalEnded { generation: active.generation, error });
                return active.release().map(|message| vec![message]);
            }
        }
        "kill_terminal_response" => {
            if let (Some(id), Some(success)) = (payload.get("terminalId").and_then(Value::as_str),
                payload.get("success").and_then(Value::as_bool))
            {
                emit(tx, ctx, DaemonEvent::TerminalClosed { terminal_id: id.into(), success });
            }
        }
        "create_terminal_response" => {
            if let Some(request) = payload.get("requestId").and_then(Value::as_str)
                && let Some((cwd, quick)) = requests.terminal_create.remove(request)
            {
                let result = payload.get("terminal")
                    .and_then(|terminal| serde_json::from_value(terminal.clone()).ok())
                    .ok_or_else(|| payload.get("error").and_then(Value::as_str)
                        .unwrap_or("Could not create terminal").to_owned());
                emit(tx, ctx, DaemonEvent::TerminalCreated { cwd, quick, result });
            }
        }
        "schedule/list/response" => {
            if let Some(req_id) = payload.get("requestId").and_then(Value::as_str) {
                requests.schedules.remove(req_id);
            }
            requests.aux_bootstrap_done |= AUX_SCHEDULES;
            if let Some(err) = payload.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                emit(tx, ctx, DaemonEvent::SchedulesFailed(err.to_owned()));
                return None;
            }
            let schedules = payload
                .get("schedules")
                .and_then(readable::<ScheduleSummary>)
                .unwrap_or_default();
            emit(tx, ctx, DaemonEvent::SchedulesListed(schedules));
        }
        "schedule/logs/response" => {
            let tracked = payload
                .get("requestId")
                .and_then(Value::as_str)
                .and_then(|id| requests.schedules.remove(id));
            let Some(ScheduleRequest::Logs(schedule_id)) = tracked else {
                return None;
            };
            if let Some(err) = payload.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::ScheduleLogsFailed {
                        schedule_id,
                        reason: err.to_owned(),
                    },
                );
                return None;
            }
            let runs = payload
                .get("runs")
                .and_then(readable::<ScheduleRun>)
                .unwrap_or_default();
            emit(tx, ctx, DaemonEvent::ScheduleLogsLoaded { schedule_id, runs });
        }
        "schedule/create/response" | "schedule/update/response" => {
            let tracked = payload
                .get("requestId")
                .and_then(Value::as_str)
                .and_then(|id| requests.schedules.remove(id));
            if matches!(tracked, Some(ScheduleRequest::Save)) {
                let error = payload.get("error").and_then(Value::as_str).filter(|s| !s.is_empty());
                let saved = match error {
                    Some(error) => Err(error.to_owned()),
                    None => payload
                        .get("schedule")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .ok_or_else(|| "The daemon returned no schedule".to_owned()),
                };
                emit(tx, ctx, DaemonEvent::ScheduleSaved(saved));
            }
        }
        "schedule/pause/response"
        | "schedule/resume/response"
        | "schedule/run-once/response"
        | "schedule/inspect/response" => {
            let tracked = payload
                .get("requestId")
                .and_then(Value::as_str)
                .and_then(|id| requests.schedules.remove(id));
            if let Some(err) = payload.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                match tracked {
                    Some(ScheduleRequest::Action(schedule_id)) => emit(
                        tx,
                        ctx,
                        DaemonEvent::ScheduleActionFailed {
                            schedule_id,
                            reason: err.to_owned(),
                        },
                    ),
                    _ => emit(tx, ctx, DaemonEvent::ErrorBanner(err.to_owned())),
                }
                return None;
            }
            if let Some(sched_val) = payload.get("schedule")
                && !sched_val.is_null()
                && let Ok(schedule) = serde_json::from_value::<ScheduleSummary>(sched_val.clone())
            {
                let runs = sched_val.get("runs").and_then(readable::<ScheduleRun>);
                emit(tx, ctx, DaemonEvent::ScheduleUpdated { schedule, runs });
            }
        }
        "schedule/delete/response" => {
            let tracked = payload
                .get("requestId")
                .and_then(Value::as_str)
                .and_then(|id| requests.schedules.remove(id));
            let schedule_id = payload
                .get("scheduleId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| match tracked {
                    Some(ScheduleRequest::Action(id)) => Some(id),
                    _ => None,
                });
            if let Some(err) = payload.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                match schedule_id {
                    Some(schedule_id) => emit(
                        tx,
                        ctx,
                        DaemonEvent::ScheduleActionFailed {
                            schedule_id,
                            reason: err.to_owned(),
                        },
                    ),
                    None => emit(tx, ctx, DaemonEvent::ErrorBanner(err.to_owned())),
                }
                return None;
            }
            if let Some(schedule_id) = schedule_id {
                emit(tx, ctx, DaemonEvent::ScheduleDeleted(schedule_id));
            }
        }
        "set_agent_model_response"
        | "set_agent_mode_response"
        | "set_agent_thinking_response"
        | "set_agent_feature_response"
        | "agent.config.apply.response" => {
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if let Some(request_id) = request_id
                && requests.control_requests.remove(request_id)
            {
                let refused = payload.get("accepted").and_then(Value::as_bool) == Some(false);
                let reason = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Request rejected");
                let error = refused.then(|| reason.to_owned());
                let notice = payload
                    .get("notice")
                    .and_then(|n| n.get("message"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::AgentControlAnswered {
                        request_id: request_id.to_owned(),
                        error,
                        notice,
                    },
                );
            }
        }
        "send_agent_message_response" => {
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if let Some((client_message_id, _)) = requests.answered(request_id) {
                let refused = payload.get("accepted").and_then(Value::as_bool) == Some(false);
                let reason = payload.get("error").and_then(Value::as_str).unwrap_or("no reason given");
                let error = refused.then(|| reason.to_owned());
                let queued = payload.get("deliveryStatus").and_then(Value::as_str) == Some("queued");
                emit(tx, ctx, DaemonEvent::MessageAnswered { client_message_id, queued, error });
            }
        }
        "agent.provider.switch.response" => {
            let has_agent = payload
                .get("agent")
                .filter(|v| !v.is_null())
                .and_then(|v| serde_json::from_value::<AgentSnapshot>(v.clone()).ok())
                .map(|mut snap| {
                    snap.normalize_option_controls();
                    emit(tx, ctx, DaemonEvent::AgentUpsert(snap, None));
                })
                .is_some();
            let request_id = payload.get("requestId").and_then(Value::as_str);
            if let Some((client_message_id, _)) = requests.answered(request_id) {
                let refused = payload.get("accepted").and_then(Value::as_bool) == Some(false);
                let queued = payload.get("deliveryStatus").and_then(Value::as_str) == Some("queued");
                let committed = !queued && (!refused || has_agent);
                let reason = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("no reason given");
                let error = refused.then(|| reason.to_owned());
                emit(
                    tx,
                    ctx,
                    DaemonEvent::ProviderSwitchAnswered {
                        client_message_id,
                        queued,
                        committed,
                        error,
                    },
                );
            }
        }
        "rpc_error" => {
            let reason = payload.get("error").and_then(Value::as_str).unwrap_or("Request failed").to_owned();
            let req_id = payload.get("requestId").and_then(Value::as_str);
            if let Some(request_id) = req_id.filter(|id| id.starts_with("arena-")) {
                emit(tx, ctx, DaemonEvent::ArenaCreated {
                    request_id: request_id.to_owned(), agent: None, error: Some(reason),
                });
            } else if let Some(request_id) = req_id.filter(|id| id.starts_with("arenaread-")) {
                emit(tx, ctx, DaemonEvent::ArenaRead { request_id: request_id.to_owned(), result: Err(reason) });
            } else if let Some(watch) =
                requests.terminals.take_if(|watch| Some(watch.request_id.as_str()) == req_id)
            {
                emit(tx, ctx, DaemonEvent::TerminalsRefused { cwd: watch.cwd, error: reason });
            } else if let Some((cwd, quick)) = req_id.and_then(|id| requests.terminal_create.remove(id)) {
                emit(tx, ctx, DaemonEvent::TerminalCreated { cwd, quick, result: Err(reason) });
            } else if let Some((agent_id, _)) = req_id.and_then(|id| requests.detaches.remove(id)) {
                emit(tx, ctx, DaemonEvent::DetachAnswered { agent_id, result: Err(reason) });
            } else if requests.archives.contains_key(req_id.unwrap_or_default()) {
                requests.answer_archive(req_id, Err(reason), tx, ctx);
            } else if let Some(request_id) =
                req_id.filter(|id| requests.control_requests.remove(*id))
            {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::AgentControlAnswered {
                        request_id: request_id.to_owned(),
                        error: Some(reason),
                        notice: None,
                    },
                );
            } else if let Some(key) = req_id.and_then(|id| requests.provider_controls_requests.remove(id)) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::ProviderControlsLoaded {
                        key,
                        controls: Vec::new(),
                        options: serde_json::Map::new(),
                        error: Some(reason),
                    },
                );
            } else if let Some((client_message_id, is_switch)) = requests.answered(req_id) {
                if is_switch {
                    emit(
                        tx,
                        ctx,
                        DaemonEvent::ProviderSwitchAnswered {
                            client_message_id,
                            queued: false,
                            committed: false,
                            error: Some(reason),
                        },
                    );
                } else {
                    emit(
                        tx,
                        ctx,
                        DaemonEvent::MessageAnswered {
                            client_message_id,
                            queued: false,
                            error: Some(reason),
                        },
                    );
                }
            } else if let Some(board) = requests.board.take_if(|b| Some(b.request_id.as_str()) == req_id) {
                emit(tx, ctx, DaemonEvent::BoardFeed { watch: board.watch, result: Err(reason) });
            } else if let Some(cua) = requests.cua.take_if(|c| Some(c.request_id.as_str()) == req_id) {
                emit(tx, ctx, DaemonEvent::CuaStatus { watch: cua.watch, result: Err(reason) });
            } else if let Some(manager) = requests.manager.take_if(|m| Some(m.request_id.as_str()) == req_id) {
                emit(tx, ctx, DaemonEvent::ManagerEvent { watch: manager.watch, result: Err(reason) });
            } else if let Some((plugin_id, method, call)) =
                req_id.and_then(|id| requests.plugin_calls.remove(id))
            {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PluginCallAnswered {
                        plugin_id,
                        method,
                        call,
                        output: Err(reason),
                    },
                );
            } else if let Some(asked) = req_id.and_then(|id| requests.plugin_subs.remove(id)) {
                if let Some((plugin_id, sub)) = asked {
                    let news = PluginNews::Refused(reason);
                    emit(tx, ctx, DaemonEvent::PluginSubscription { plugin_id, sub, news });
                }
            } else if let Some(()) = req_id.and_then(|id| requests.lan_pairing_starts.remove(id)) {
                emit(tx, ctx, DaemonEvent::LanPairingStartFailed { error: reason });
            } else if let Some(pairing_id) =
                req_id.and_then(|id| requests.lan_pairing_submits.remove(id))
            {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::LanPairingSubmitFailed {
                        pairing_id,
                        error: reason,
                    },
                );
            } else if let Some(req) = req_id.and_then(|id| requests.plugin_rpcs.remove(id)) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::PluginRpcFailed {
                        plugin_id: req.plugin_id,
                        method: req.method,
                        refresh_usage: req.refresh_usage,
                        reason,
                    },
                );
            } else if let Some(cwd) = req_id.and_then(|id| requests.checkout_status_requests.remove(id)) {
                emit(tx, ctx, DaemonEvent::CheckoutStatus(CheckoutStatus { cwd, ..Default::default() }));
            } else if requests.is_diff(req_id) {
                requests.fail_diff(tx, ctx, reason);
            } else if let Some(agent_id) = req_id.and_then(|id| requests.timelines.remove(id)) {
                emit(tx, ctx, DaemonEvent::TimelineFailed { agent_id, reason });
            } else if let Some(agent_id) = req_id.and_then(|id| requests.history_reads.remove(id)) {
                emit(tx, ctx, DaemonEvent::HistoryRead { agent_id, read: None });
            } else if let Some(query) = req_id.and_then(|id| requests.dir_queries.remove(id)) {
                let found = Err(reason);
                emit(tx, ctx, DaemonEvent::DirectorySuggestionsLoaded { query, found });
            } else if let Some(query) = req_id.and_then(|id| requests.github_queries.remove(id)) {
                let found = Err(reason);
                emit(tx, ctx, DaemonEvent::GithubReposLoaded { query, found });
            } else if let Some((cwd, query)) =
                req_id.and_then(|id| requests.branch_queries.remove(id))
            {
                let found = Err(reason);
                emit(tx, ctx, DaemonEvent::BranchSuggestionsLoaded { cwd, query, found });
            } else if let Some(sched) = req_id.and_then(|id| requests.schedules.remove(id)) {
                emit(
                    tx,
                    ctx,
                    match sched {
                        ScheduleRequest::List => DaemonEvent::SchedulesFailed(reason),
                        ScheduleRequest::Logs(schedule_id) => {
                            DaemonEvent::ScheduleLogsFailed { schedule_id, reason }
                        }
                        ScheduleRequest::Action(schedule_id) => {
                            DaemonEvent::ScheduleActionFailed { schedule_id, reason }
                        }
                        ScheduleRequest::Save => DaemonEvent::ScheduleSaved(Err(reason)),
                    },
                );
            } else if let Some(agent_id) =
                req_id.and_then(|id| requests.permission_responses.remove(id))
            {
                let req_id_str = req_id.unwrap_or_default().to_owned();
                if permission_already_answered(&req_id_str, &reason) {
                    emit(
                        tx,
                        ctx,
                        DaemonEvent::PermissionResolved {
                            agent_id,
                            request_id: req_id_str,
                        },
                    );
                } else {
                    emit(
                        tx,
                        ctx,
                        DaemonEvent::PermissionRespondFailed {
                            agent_id,
                            request_id: req_id_str,
                            error: reason,
                        },
                    );
                }
            } else if let Some((workspace_id, pinned)) =
                req_id.and_then(|id| requests.workspace_pins.remove(id))
            {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::WorkspacePinFailed {
                        workspace_id,
                        pinned,
                        error: reason,
                    },
                );
            } else if let Some(agent_id) = req_id.and_then(|id| requests.cancels.remove(id)) {
                emit(
                    tx,
                    ctx,
                    DaemonEvent::CancelAgentFailed {
                        agent_id,
                        error: reason,
                    },
                );
            } else if req_id.is_some_and(|id| requests.daemon_config_sets.remove(id)) {
                emit(tx, ctx, DaemonEvent::DaemonConfigSaveFailed { error: reason });
                return Some(vec![
                    build_get_daemon_config(&next_req_id("dcfg")),
                    build_get_providers_snapshot(&next_req_id("prov")),
                ]);
            } else {
                // The request ID prefix identifies the request type.
                let asked = req_id.and_then(|id| id.split_once('-')).map(|(prefix, _)| prefix);
                let req_type = payload.get("requestType").and_then(Value::as_str);
                let event = match (asked, req_type) {
                    (Some("res"), _) | (_, Some("resources.snapshot.request")) => {
                        DaemonEvent::HostResourcesUnsupported(reason)
                    }
                    (Some("create" | "wscreate"), _) => DaemonEvent::CreateFailed(reason),
                    (Some("prjadd" | "prjmkdir" | "prjclone"), _) => {
                        DaemonEvent::ProjectAddFailed(reason)
                    }
                    (Some("diff"), _) => return None,
                    _ if req_id.is_some_and(|id| permission_already_answered(id, &reason)) => return None,
                    _ => DaemonEvent::ErrorBanner(reason),
                };
                emit(tx, ctx, event);
                if asked == Some("dcfgset") {
                    // The switch shows the refused value. Those of providers are in their own list.
                    return Some(vec![
                        build_get_daemon_config(&next_req_id("dcfg")),
                        build_get_providers_snapshot(&next_req_id("prov")),
                    ]);
                }
            }
        }
        "dictation_stream_ack" => {
            if let Some(dictation_id) = payload.get("dictationId").and_then(Value::as_str) {
                let ack_seq = payload.get("ackSeq").and_then(Value::as_i64).unwrap_or(-1);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::DictationAck {
                        dictation_id: dictation_id.to_owned(),
                        ack_seq,
                    },
                );
            }
        }
        "dictation_stream_finish_accepted" => {
            if let Some(dictation_id) = payload.get("dictationId").and_then(Value::as_str) {
                let timeout_ms = payload
                    .get("timeoutMs")
                    .and_then(Value::as_u64)
                    .unwrap_or(10_000);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::DictationFinishAccepted {
                        dictation_id: dictation_id.to_owned(),
                        timeout_ms,
                    },
                );
            }
        }
        "dictation_stream_partial" => {
            if let Some(dictation_id) = payload.get("dictationId").and_then(Value::as_str) {
                let text = payload
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                emit(
                    tx,
                    ctx,
                    DaemonEvent::DictationPartial {
                        dictation_id: dictation_id.to_owned(),
                        text,
                    },
                );
            }
        }
        "dictation_stream_final" => {
            if let Some(dictation_id) = payload.get("dictationId").and_then(Value::as_str) {
                let text = payload
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                emit(
                    tx,
                    ctx,
                    DaemonEvent::DictationFinal {
                        dictation_id: dictation_id.to_owned(),
                        text,
                    },
                );
            }
        }
        "dictation_stream_error" => {
            if let Some(dictation_id) = payload.get("dictationId").and_then(Value::as_str) {
                let error = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Dictation error")
                    .to_owned();
                let retryable = payload
                    .get("retryable")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                emit(
                    tx,
                    ctx,
                    DaemonEvent::DictationError {
                        dictation_id: dictation_id.to_owned(),
                        error,
                        retryable,
                    },
                );
            }
        }
        _ => {}
    }

    None
}

/// Connects to an existing remote daemon, safely ensures its relay is enabled (with auth required
/// if no password is set), and retrieves its Noise_NK relay pairing offer.
fn spawn_add_relay_to_remote(
    host_id: String,
    target_url: String,
    password: Option<String>,
    expected_server_id: Option<String>,
    tx: Sender<DaemonEvent>,
    ctx: egui::Context,
) {
    tokio::spawn(async move {
        let outcome = tokio::time::timeout(
            Duration::from_secs(20),
            run_add_relay_to_remote(&target_url, password.as_deref(), expected_server_id.as_deref()),
        )
        .await;
        match outcome {
            Ok(Ok((relay_url, server_id, key_fingerprint))) => {
                emit(
                    &tx,
                    &ctx,
                    DaemonEvent::RemoteRelayConfigured {
                        host_id,
                        relay_url,
                        server_id,
                        key_fingerprint,
                    },
                );
            }
            Ok(Err(error)) => {
                emit(&tx, &ctx, DaemonEvent::RemoteRelayFailed { host_id, error });
            }
            Err(_) => {
                emit(
                    &tx,
                    &ctx,
                    DaemonEvent::RemoteRelayFailed {
                        host_id,
                        error: "Timed out while configuring relay on the remote daemon".into(),
                    },
                );
            }
        }
    });
}

async fn next_json_message(socket: &mut DaemonSocket) -> Result<Value, String> {
    loop {
        let Some(frame) = socket.next().await else {
            return Err("Remote daemon closed the connection".into());
        };
        match frame.map_err(|err| format!("Connection error: {err}"))? {
            Message::Text(text) => {
                return serde_json::from_str(&text).map_err(|_| "Invalid JSON from remote daemon".into());
            }
            Message::Ping(_) | Message::Pong(_) => {}
            Message::Close(_) => return Err("Remote daemon closed the connection".into()),
            _ => {}
        }
    }
}

async fn run_add_relay_to_remote(
    target_url: &str,
    password: Option<&str>,
    expected_server_id: Option<&str>,
) -> Result<(String, Option<String>, Option<String>), String> {
    let pinned_key = crate::connection::Connection::parse(target_url)
        .ok()
        .and_then(|conn| conn.relay)
        .map(|r| base64::engine::general_purpose::STANDARD.encode(r.key));

    let (mut socket, daemon_password) = DaemonSocket::connect(target_url, password).await?;
    let dev = crate::device_auth::DeviceIdentity::global();
    let client_id = format!("tpui-relay-setup-{}", next_req_id("cid"));
    let hello = build_hello_with_device(
        &client_id,
        daemon_password.as_deref(),
        None,
        None,
        false,
        Some((dev.public_key_b64(), dev.label())),
    );
    socket
        .send(Message::Text(hello.into()))
        .await
        .map_err(|_| "Could not send handshake to remote daemon".to_owned())?;

    // 1. Complete optional hello.challenge and wait for server_info.
    let (server_id, password_configured) = loop {
        let val = next_json_message(&mut socket).await?;
        let top = val.get("type").and_then(Value::as_str).unwrap_or("");
        if top == "hello.challenge" {
            let nonce = val
                .get("nonce")
                .and_then(Value::as_str)
                .ok_or_else(|| "Malformed challenge from remote daemon".to_owned())?;
            let daemon_pub = val
                .get("daemonPublicKeyB64")
                .and_then(Value::as_str)
                .ok_or_else(|| "Malformed challenge key from remote daemon".to_owned())?;
            let sid = val.get("serverId").and_then(Value::as_str).unwrap_or("");
            if let Some(expected) = pinned_key.as_deref()
                && expected != daemon_pub
            {
                return Err("Remote daemon public key did not match pinned key".into());
            }
            let sig = dev.sign_challenge(sid, daemon_pub, nonce);
            socket
                .send(Message::Text(build_hello_proof(&sig).into()))
                .await
                .map_err(|_| "Could not send device proof to remote daemon".to_owned())?;
            continue;
        }
        if top == "hello.rejected" {
            let reason = val
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| val.get("reason").and_then(Value::as_str))
                .unwrap_or("Authentication rejected by remote daemon");
            return Err(reason.to_owned());
        }
        if top == "session"
            && let Some(msg) = val.get("message")
            && msg.get("type").and_then(Value::as_str) == Some("status")
            && let Some(payload) = msg.get("payload")
            && payload.get("status").and_then(Value::as_str) == Some("server_info")
        {
            let sid = payload
                .get("serverId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if let Some(expected) = expected_server_id.filter(|s| !s.is_empty())
                && !sid.is_empty()
                && sid != expected
            {
                return Err("Remote daemon identity did not match saved host".into());
            }
            let pw_cfg = payload
                .get("passwordConfigured")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            break (sid, pw_cfg);
        }
    };

    // 2. Check current relay status.
    let status_req = next_req_id("rstat");
    socket
        .send_json(build_daemon_get_status(&status_req))
        .await
        .map_err(|_| "Could not query remote daemon status".to_owned())?;
    let relay_enabled = loop {
        let val = next_json_message(&mut socket).await?;
        if val.get("type").and_then(Value::as_str) == Some("session")
            && let Some(msg) = val.get("message")
            && let Some(payload) = msg.get("payload")
            && payload.get("requestId").and_then(Value::as_str) == Some(status_req.as_str())
        {
            let mtype = msg.get("type").and_then(Value::as_str).unwrap_or("");
            if mtype == "rpc_error" {
                let err = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Remote daemon refused status request");
                return Err(err.to_owned());
            }
            if mtype == "daemon.get_status.response" {
                break payload
                    .pointer("/relay/enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            }
        }
    };

    // 3. If relay is currently disabled, safely require auth (when passwordless) and enable relay.
    if !relay_enabled {
        if !password_configured {
            let pol_req = next_req_id("rpol");
            socket
                .send_json(build_access_policy_set_relay_auth(&pol_req))
                .await
                .map_err(|_| "Could not protect remote relay access".to_owned())?;
            loop {
                let val = next_json_message(&mut socket).await?;
                if val.get("type").and_then(Value::as_str) == Some("session")
                    && let Some(msg) = val.get("message")
                    && let Some(payload) = msg.get("payload")
                    && payload.get("requestId").and_then(Value::as_str) == Some(pol_req.as_str())
                {
                    let mtype = msg.get("type").and_then(Value::as_str).unwrap_or("");
                    if mtype == "rpc_error" {
                        let err = payload
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("Could not secure relay access on remote daemon");
                        return Err(format!(
                            "Refusing to enable unprotected relay: {err}"
                        ));
                    }
                    break;
                }
            }
        }

        let set_req = next_req_id("rset");
        socket
            .send_json(build_daemon_relay_set(&set_req, true))
            .await
            .map_err(|_| "Could not enable relay on remote daemon".to_owned())?;
        loop {
            let val = next_json_message(&mut socket).await?;
            if val.get("type").and_then(Value::as_str) == Some("session")
                && let Some(msg) = val.get("message")
                && let Some(payload) = msg.get("payload")
                && payload.get("requestId").and_then(Value::as_str) == Some(set_req.as_str())
            {
                let mtype = msg.get("type").and_then(Value::as_str).unwrap_or("");
                if mtype == "rpc_error" {
                    let err = payload
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("Could not enable relay on remote daemon");
                    return Err(err.to_owned());
                }
                break;
            }
        }
    }

    // 4. Fetch Noise_NK relay pairing offer.
    let offer_req = next_req_id("roffer");
    socket
        .send_json(build_daemon_get_pairing_offer(&offer_req))
        .await
        .map_err(|_| "Could not request relay pairing offer".to_owned())?;
    let offer_url = loop {
        let val = next_json_message(&mut socket).await?;
        if val.get("type").and_then(Value::as_str) == Some("session")
            && let Some(msg) = val.get("message")
            && let Some(payload) = msg.get("payload")
            && payload.get("requestId").and_then(Value::as_str) == Some(offer_req.as_str())
        {
            let mtype = msg.get("type").and_then(Value::as_str).unwrap_or("");
            if mtype == "rpc_error" {
                let err = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Remote daemon refused pairing offer request");
                return Err(err.to_owned());
            }
            if mtype == "daemon.get_pairing_offer.response" {
                let url = payload
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if url.is_empty() {
                    return Err("Relay is not enabled on the remote daemon".into());
                }
                break url;
            }
        }
    };

    let parsed = crate::connection::Connection::parse(&offer_url)
        .map_err(|err| format!("Remote daemon returned an invalid relay offer: {err}"))?;
    let relay = parsed
        .relay
        .ok_or_else(|| "Remote daemon offer did not include relay encryption keys".to_owned())?;
    let pub_b64 = base64::engine::general_purpose::STANDARD.encode(relay.key);
    let digest = ring::digest::digest(&ring::digest::SHA256, pub_b64.as_bytes());
    let key_fingerprint: String = digest.as_ref()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let _ = socket.close().await;
    Ok((
        offer_url,
        (!server_id.is_empty()).then_some(server_id),
        Some(key_fingerprint),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_a_pong_more_finely_than_the_wall_clock() {
        let sent_at = now_millis();
        let left = Instant::now().checked_sub(Duration::from_micros(300)).unwrap();
        let mut requests = Requests { ping: Some((sent_at, left)), ..Requests::default() };
        let mut rtt = |client_sent_at: u64| {
            let pong = json!({ "type": "pong", "payload": { "requestId": "ping-1", "clientSentAt": client_sent_at } });
            match receive(&mut requests, &pong).0.as_slice() {
                [DaemonEvent::Rtt(rtt)] => *rtt,
                events => panic!("{events:?}"),
            }
        };
        let newest = rtt(sent_at);
        assert!(newest >= Duration::from_micros(300) && newest.subsec_nanos() % 1_000_000 != 0, "{newest:?}");
        assert!(rtt(sent_at - 5_000) >= Duration::from_secs(5), "an answer to an older ping");
    }

    #[test]
    fn project_icon_color_uses_visible_pixels() {
        let blue = egui::Color32::from_rgb(32, 128, 224);
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="16" height="32" fill="#2080e0"/></svg>"##;
        assert_eq!(project_icon_color(svg, true), Some(blue));
        let transparent = br#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"/>"#;
        assert_eq!(project_icon_color(transparent, true), None);
    }

    fn receive(requests: &mut Requests, message: &Value) -> (Vec<DaemonEvent>, Vec<String>) {
        let (tx, rx) = unbounded();
        let text = json!({ "type": "session", "message": message }).to_string();
        let replies = handle_inbound_text(&text, &tx, &egui::Context::default(), requests);
        (rx.try_iter().collect(), replies.unwrap_or_default())
    }

    #[tokio::test]
    async fn standard_websocket_uses_json_for_bootstrap_and_commands() {
        use futures_util::{SinkExt, StreamExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/ws", listener.local_addr().unwrap());
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, _event_rx) = unbounded();
        let client = tokio::spawn(run_client_loop(url, None, cmd_rx, event_tx, egui::Context::default(), None));
        let test = async {
            // No TP subprotocol confirmation. The second upgrade is plain WebSocket.
            let accept = async || {
                let (stream, _) = listener.accept().await.unwrap();
                tokio_tungstenite::accept_async(stream).await.unwrap()
            };
            drop(accept().await);
            let mut daemon = accept().await;
            let hello = daemon.next().await.unwrap().unwrap();
            assert_eq!(serde_json::from_str::<Value>(hello.to_text().unwrap()).unwrap()["type"], "hello");
            let info = json!({
                "type": "session", "message": { "type": "status", "payload": {
                    "status": "server_info", "serverId": "standard", "features": {}
                }}
            });
            daemon.send(Message::Text(info.to_string().into())).await.unwrap();
            loop {
                let message = daemon.next().await.unwrap().unwrap();
                if message.is_ping() {
                    continue;
                }
                let Message::Text(text) = message else { panic!("expected a JSON frame") };
                let frame: Value = serde_json::from_str(&text).unwrap();
                if frame["message"]["type"] == "plugin.list.request" {
                    cmd_tx.send(UiCommand::CancelAgent { agent_id: "test-agent".into() }).unwrap();
                }
                if frame["message"]["agentId"] == "test-agent" {
                    assert_eq!(frame["message"]["type"], "cancel_agent_request");
                    break;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(30), test).await.expect("a JSON command");
        client.abort();
    }

    #[test]
    fn standard_session_keeps_supported_features_without_extension_requests() {
        let hello: Value = serde_json::from_str(&crate::protocol::build_hello("test", None, None)).unwrap();
        for cap in ["agent_active_turn_behaviors", "provider_subagents", "project_updates", "plugin_timeline_items"] {
            assert_eq!(hello["capabilities"][cap], true, "{cap}");
        }
        let mut requests = Requests { clipboard_sync_wanted: true, ..Default::default() };
        let status = |features| json!({
            "type": "status", "payload": { "status": "server_info", "serverId": "local", "features": features }
        });
        let (events, initial) = receive(&mut requests, &status(json!({
            "providerOptionControls": true, "agentConfigApply": true, "pluginSubscriptions": true,
            "networkTunnel": true, "uploadedImageAttachments": true, "terminal-palette-ownership": true
        })));
        let [DaemonEvent::Connected(info)] = events.as_slice() else { panic!("{events:?}") };
        assert!(!info.is_turbopaseo_daemon());
        assert_eq!(requests.turbopaseo_version, 0);
        let f = info.features;
        assert!(f.provider_option_controls && f.agent_config_apply && f.plugin_subscriptions);
        assert!(f.network_tunnel && f.uploaded_image_attachments && f.terminal_palette_ownership);
        assert!(!f.reverse_network_tunnel && !f.terminal_stream_resume && !f.database_compaction);
        let initial = initial.join("\n");
        assert!(initial.contains("plugin.list.request") && initial.contains("fetch_agents_request"));
        assert!(!initial.contains("plugin.rpc.") && !initial.contains("clipboard.sync") && !initial.contains("lan."));
        let list = |plugins| json!({ "type": "plugin.list.response", "payload": { "plugins": plugins } });
        assert!(receive(&mut requests, &list(json!([]))).1.is_empty());
        let plugins = list(json!([
            { "id": "paseo-alias", "enabled": false, "status": "disabled" },
            { "id": "paseo-subscriptions", "enabled": true, "status": "running" }
        ]));
        let (_, reads) = receive(&mut requests, &plugins);
        assert_eq!(reads.len(), 1);
        assert!(reads[0].contains("subscriptions.state"));
        assert!(receive(&mut requests, &plugins).1.is_empty());

        requests.forget_requests();
        let (_, turbo) = receive(&mut requests, &status(json!({
            "turbopaseo": 3, "clipboardSync": true, "lanPairing": true
        })));
        assert_eq!(requests.turbopaseo_version, 3);
        assert!(turbo.iter().any(|m| m.contains("clipboard.sync.update")));
        assert!(turbo.iter().any(|m| m.contains("lan.discovery.list.request")));
        requests.forget_requests();
        let (_, standard) = receive(&mut requests, &status(json!({})));
        assert_eq!(requests.turbopaseo_version, 0);
        assert!(standard.iter().all(|m| !m.contains("clipboard.sync")));
    }

    #[test]
    fn reconnect_after_incomplete_bootstrap_re_requests_projects_and_icons() {
        let mut requests = Requests::default();
        let server_info = |resumed: bool| {
            json!({
                "type": "status",
                "payload": {
                    "status": "server_info",
                    "serverId": "srv-1",
                    "hostname": "host-1",
                    "version": "0.23.0",
                    "resume": {
                        "epoch": "tp3-epoch-1",
                        "seq": 12,
                        "resumed": resumed
                    }
                }
            })
        };

        // First connection receives status and starts initial bootstrap, then drops before
        // workspaces, agents, or projects finish arriving.
        let (_events, first_replies) = receive(&mut requests, &server_info(false));
        assert!(first_replies.iter().any(|m| m.contains("\"project.list.request\"")));
        assert!(first_replies.iter().any(|m| m.contains("\"fetch_workspaces_request\"")));
        assert!(first_replies.iter().any(|m| m.contains("\"fetch_agents_request\"")));
        assert!(
            !requests.has_directory_bootstrap(),
            "directory bootstrap must not be marked complete before snapshots arrive"
        );

        // Simulate transient disconnect and reconnect where the daemon offers resume=true.
        requests.forget_requests();
        let (_events, retry_replies) = receive(&mut requests, &server_info(true));
        assert!(
            retry_replies.iter().any(|m| m.contains("\"project.list.request\"")),
            "reconnect after dropped bootstrap must re-request project.list"
        );
        assert!(
            retry_replies.iter().any(|m| m.contains("\"fetch_workspaces_request\"")),
            "reconnect after dropped bootstrap must re-request workspaces"
        );
        assert!(
            retry_replies.iter().any(|m| m.contains("\"fetch_agents_request\"")),
            "reconnect after dropped bootstrap must re-request agents"
        );

        // Once project.list arrives, TPUI must request custom icons for projects with icons.
        let (tx, rx) = unbounded();
        let icon_reqs = handle_inbound_tp_message(
            TpInboundMessage::ProjectsList {
                request_id: "projlist-1".into(),
                projects: vec![
                    ProjectDescriptor {
                        project_id: "prj-custom".into(),
                        project_display_name: "TurboPaseo".into(),
                        project_icon_revision: Some("custom:abc123".into()),
                        project_custom_icon_revision: Some("rev-1".into()),
                        project_root_path: "/work/turbopaseo".into(),
                        ..Default::default()
                    },
                    ProjectDescriptor {
                        project_id: "prj-none".into(),
                        project_display_name: "Plain".into(),
                        project_icon_revision: Some("automatic:none:v1".into()),
                        project_root_path: "/work/plain".into(),
                        ..Default::default()
                    },
                ],
            },
            &tx,
            &egui::Context::default(),
            &mut requests,
        )
        .unwrap_or_default();
        assert_eq!(icon_reqs.len(), 1);
        assert!(icon_reqs[0].contains("\"project.icon.get.request\""));
        assert!(icon_reqs[0].contains("\"prj-custom\""));
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [DaemonEvent::ProjectsListed(list)] if list.len() == 2
        ));
    }

    #[test]
    fn delta_resume_fetches_project_list_and_only_missing_or_changed_icons() {
        // Warm startup hydrated agents and workspaces from the local SQLite snapshot cache,
        // so directory bootstrap is present, while project icons have not been fetched yet.
        let mut requests = Requests {
            had_agents_snapshot: true,
            had_workspaces_snapshot: true,
            resume_epoch: Some("tp3-epoch-1".into()),
            resume_seq: 42,
            ..Requests::default()
        };
        let status = json!({
            "type": "status",
            "payload": {
                "status": "server_info",
                "serverId": "srv-1",
                "hostname": "host-1",
                "version": "0.23.0",
                "resume": {
                    "epoch": "tp3-epoch-1",
                    "seq": 42,
                    "resumed": true
                }
            }
        });
        let (_events, resume_replies) = receive(&mut requests, &status);
        assert!(
            !resume_replies.iter().any(|m| m.contains("\"fetch_workspaces_request\"")),
            "delta resume keeps hydrated workspaces"
        );
        assert!(
            !resume_replies.iter().any(|m| m.contains("\"fetch_agents_request\"")),
            "delta resume keeps hydrated agents"
        );
        assert!(
            resume_replies.iter().any(|m| m.contains("\"project.list.request\"")),
            "delta resume must fetch project.list because project icons are not journaled"
        );
        assert!(
            resume_replies.iter().any(|m| m.contains("\"get_providers_snapshot_request\"")),
            "delta resume must fetch missing non-journaled auxiliary snapshots"
        );

        let projects_msg = |rev_a: &str, rev_b: &str| {
            json!({
                "type": "project.list.response",
                "payload": {
                    "requestId": "projlist-1",
                    "projects": [
                        {
                            "projectId": "prj-a",
                            "projectDisplayName": "Alpha",
                            "projectIconRevision": rev_a,
                            "projectRootPath": "/work/alpha"
                        },
                        {
                            "projectId": "prj-b",
                            "projectDisplayName": "Beta",
                            "projectIconRevision": rev_b,
                            "projectRootPath": "/work/beta"
                        }
                    ]
                }
            })
        };

        // First project list requests both icons.
        let (_events, reqs1) = receive(&mut requests, &projects_msg("custom:aaa", "custom:bbb"));
        assert_eq!(reqs1.len(), 2);

        // Only prj-a's icon arrives before a transient disconnect.
        let svg_b64 = base64::engine::general_purpose::STANDARD.encode(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#2080e0"/></svg>"##,
        );
        let (icon_events, _) = receive(
            &mut requests,
            &json!({
                "type": "project.icon.get.response",
                "payload": {
                    "requestId": "picon-1",
                    "projectId": "prj-a",
                    "icon": { "mimeType": "image/svg+xml", "data": svg_b64 },
                    "error": null
                }
            }),
        );
        assert!(matches!(
            icon_events.as_slice(),
            [DaemonEvent::ProjectIconLoaded { project_id, .. }] if project_id == "prj-a"
        ));

        // After disconnect + delta resume, project.list re-requests only prj-b (missing)
        // and does not re-fetch prj-a (already loaded at revision custom:aaa).
        requests.forget_requests();
        let (_events, reqs2) = receive(&mut requests, &projects_msg("custom:aaa", "custom:bbb"));
        assert_eq!(reqs2.len(), 1);
        assert!(reqs2[0].contains("\"prj-b\""));

        // If prj-a's custom icon changes and prj-b's icon is removed, prj-a is re-fetched.
        let (_events, reqs3) =
            receive(&mut requests, &projects_msg("custom:aaa-v2", "automatic:none:v1"));
        assert_eq!(reqs3.len(), 1);
        assert!(reqs3[0].contains("\"prj-a\""));
    }

    #[test]
    fn project_update_fetches_changed_icon_and_clears_removed_icon() {
        let mut requests = Requests::default();
        let (events, replies) = receive(
            &mut requests,
            &json!({
                "type": "project.update",
                "payload": {
                    "kind": "upsert",
                    "project": {
                        "projectId": "prj-live",
                        "projectDisplayName": "Live",
                        "projectIconRevision": "custom:v1",
                        "projectRootPath": "/work/live"
                    }
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ProjectUpsert(p)] if p.project_id == "prj-live"
        ));
        assert_eq!(replies.len(), 1);
        assert!(replies[0].contains("\"project.icon.get.request\""));

        // Mark v1 loaded.
        let svg_b64 = base64::engine::general_purpose::STANDARD.encode(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#10b981"/></svg>"##,
        );
        let _ = receive(
            &mut requests,
            &json!({
                "type": "project.icon.get.response",
                "payload": {
                    "projectId": "prj-live",
                    "icon": { "mimeType": "image/svg+xml", "data": svg_b64 },
                    "error": null
                }
            }),
        );

        // Removing the custom icon clears it without fetching.
        let (events, replies) = receive(
            &mut requests,
            &json!({
                "type": "project.update",
                "payload": {
                    "kind": "upsert",
                    "project": {
                        "projectId": "prj-live",
                        "projectDisplayName": "Live",
                        "projectIconRevision": "automatic:none:v1",
                        "projectRootPath": "/work/live"
                    }
                }
            }),
        );
        assert!(replies.is_empty());
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ProjectUpsert(_), DaemonEvent::ProjectIconCleared(id)] if id == "prj-live"
        ));
    }

    #[test]
    fn mixed_directory_replies_keep_delta_baselines() {
        let mut requests = Requests::default();
        requests.cached_agents.push(CachedAgentRow::from_snapshot(&AgentSnapshot {
            id: "known-agent".into(),
            ..Default::default()
        }));
        requests.cached_workspaces.push(CachedWorkspaceRow::from_descriptor(&WorkspaceDescriptor {
            id: "known-workspace".into(),
            name: "Known Workspace".into(),
            ..Default::default()
        }));
        let (tx, rx) = unbounded();
        let ctx = egui::Context::default();
        handle_inbound_tp_message(
            TpInboundMessage::FetchAgentsResponse {
                request_id: None,
                subscription_id: None,
                error: None,
                entries: vec![
                    AgentSnapshotOrDelta::Full(
                        Box::new(AgentSnapshot {
                            id: "new-agent".into(),
                            ..Default::default()
                        }),
                        None,
                    ),
                    AgentSnapshotOrDelta::Delta(Box::new(crate::turbopaseo::AgentDelta {
                        id: "known-agent".into(),
                        ..Default::default()
                    })),
                ],
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [DaemonEvent::AgentUpsert(agent, None), DaemonEvent::AgentDelta(delta)]
                if agent.id == "new-agent" && delta.id == "known-agent"
        ));
        assert_eq!(
            requests.cached_agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["known-agent"]
        );

        handle_inbound_tp_message(
            TpInboundMessage::FetchWorkspacesResponse {
                request_id: None,
                subscription_id: None,
                error: None,
                workspaces: vec![
                    WorkspaceOrDelta::Full(Box::new(WorkspaceDescriptor {
                        id: "new-workspace".into(),
                        ..Default::default()
                    })),
                    WorkspaceOrDelta::Delta(Box::new(crate::turbopaseo::WorkspaceDelta {
                        id: "known-workspace".into(),
                        ..Default::default()
                    })),
                ],
                empty_projects: vec![ProjectDescriptor {
                    project_id: "proj-empty".into(),
                    project_display_name: "Empty Project".into(),
                    ..Default::default()
                }],
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [
                DaemonEvent::EmptyProjects(empty_projects),
                DaemonEvent::WorkspaceUpsert(workspace),
                DaemonEvent::WorkspaceDelta(delta)
            ] if empty_projects.len() == 1
                && empty_projects[0].project_id == "proj-empty"
                && workspace.id == "new-workspace"
                && delta.id == "known-workspace"
        ));
        assert_eq!(
            requests.cached_workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["known-workspace"]
        );

        // Authoritative empty list on a mixed reply still clears stale empty projects
        // without clearing cached workspace baselines.
        handle_inbound_tp_message(
            TpInboundMessage::FetchWorkspacesResponse {
                request_id: None,
                subscription_id: None,
                error: None,
                workspaces: vec![WorkspaceOrDelta::Delta(Box::new(
                    crate::turbopaseo::WorkspaceDelta {
                        id: "known-workspace".into(),
                        ..Default::default()
                    },
                ))],
                empty_projects: Vec::new(),
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [DaemonEvent::EmptyProjects(empty_projects), DaemonEvent::WorkspaceDelta(delta)]
                if empty_projects.is_empty() && delta.id == "known-workspace"
        ));
        assert_eq!(
            requests.cached_workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["known-workspace"]
        );
    }

    #[test]
    fn full_and_empty_directory_replies_replace_snapshots_and_caches() {
        let mut requests = Requests::default();
        let (tx, rx) = unbounded();
        let ctx = egui::Context::default();

        handle_inbound_tp_message(
            TpInboundMessage::FetchAgentsResponse {
                request_id: None,
                subscription_id: None,
                error: None,
                entries: vec![AgentSnapshotOrDelta::Full(
                    Box::new(AgentSnapshot {
                        id: "only-agent".into(),
                        ..Default::default()
                    }),
                    None,
                )],
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [DaemonEvent::AgentsSnapshot(agents)]
                if agents.len() == 1 && agents[0].0.id == "only-agent"
        ));
        assert_eq!(
            requests.cached_agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["only-agent"]
        );

        handle_inbound_tp_message(
            TpInboundMessage::FetchAgentsResponse {
                request_id: None,
                subscription_id: None,
                error: None,
                entries: Vec::new(),
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [DaemonEvent::AgentsSnapshot(agents)] if agents.is_empty()
        ));
        assert!(requests.cached_agents.is_empty());

        handle_inbound_tp_message(
            TpInboundMessage::FetchWorkspacesResponse {
                request_id: None,
                subscription_id: None,
                error: None,
                workspaces: vec![WorkspaceOrDelta::Full(Box::new(WorkspaceDescriptor {
                    id: "only-workspace".into(),
                    ..Default::default()
                }))],
                empty_projects: vec![ProjectDescriptor {
                    project_id: "proj-a".into(),
                    ..Default::default()
                }],
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [DaemonEvent::WorkspacesSnapshot { workspaces, empty_projects }]
                if workspaces.len() == 1
                    && workspaces[0].id == "only-workspace"
                    && empty_projects.len() == 1
                    && empty_projects[0].project_id == "proj-a"
        ));
        assert_eq!(
            requests.cached_workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["only-workspace"]
        );

        handle_inbound_tp_message(
            TpInboundMessage::FetchWorkspacesResponse {
                request_id: None,
                subscription_id: None,
                error: None,
                workspaces: Vec::new(),
                empty_projects: vec![ProjectDescriptor {
                    project_id: "proj-b".into(),
                    ..Default::default()
                }],
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [DaemonEvent::WorkspacesSnapshot { workspaces, empty_projects }]
                if workspaces.is_empty()
                    && empty_projects.len() == 1
                    && empty_projects[0].project_id == "proj-b"
        ));
        assert!(requests.cached_workspaces.is_empty());
    }

    #[test]
    fn archive_replies_resolve_only_the_matching_request() {
        let mut requests = Requests::default();
        let agent = ArchiveTarget::Agent("child".into());
        let provider = ArchiveTarget::ProviderSubagent {
            parent_agent_id: "parent".into(),
            subagent_id: "provider-child".into(),
        };
        let request_id = |requests: &mut Requests, target| {
            let wire: Value = serde_json::from_str(&requests.archive(target)).unwrap();
            wire["message"]["requestId"].as_str().unwrap().to_owned()
        };
        let agent_request = request_id(&mut requests, agent.clone());
        let provider_request = request_id(&mut requests, provider.clone());

        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "agent.provider_subagents.archive.response",
                "payload": {
                    "requestId": provider_request, "parentAgentId": "parent",
                    "archived": [], "skippedIds": ["provider-child"], "error": null,
                },
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ArchiveAnswered { target, result: Err(error) }]
                if target == &provider && error == "Daemon skipped subagent provider-child"
        ));

        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "agent_archived",
                "payload": { "agentId": "child", "requestId": agent_request },
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ArchiveAnswered { target, result: Ok(()) }] if target == &agent
        ));

        let retry = request_id(&mut requests, provider.clone());
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "agent.provider_subagents.archive.response",
                "payload": {
                    "requestId": retry, "parentAgentId": "parent",
                    "archived": [{ "subagentId": "provider-child", "archivedAt": "2026-12-28T00:00:00Z" }],
                    "skippedIds": [], "error": null,
                },
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [
                DaemonEvent::ProviderSubagentRemove { parent_agent_id, subagent_id },
                DaemonEvent::ArchiveAnswered { target, result: Ok(()) },
            ] if parent_agent_id == "parent" && subagent_id == "provider-child" && target == &provider
        ));

        let failed = request_id(&mut requests, agent.clone());
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "rpc_error",
                "payload": { "requestId": failed, "error": "Permission denied" },
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ArchiveAnswered { target, result: Err(error) }]
                if target == &agent && error == "Permission denied"
        ));
        assert!(requests.archives.is_empty());
    }

    #[test]
    fn the_band_hears_what_the_daemon_sends() {
        let band = Arc::new(Band::default());
        let mut requests = Requests { band: Some(Arc::clone(&band)), ..Requests::default() };
        let agent = |status: &str| {
            json!({ "type": "agent_update", "payload": { "kind": "upsert", "agent": { "id": "a", "status": status } } })
        };
        let call = json!({ "type": "agent_stream", "payload": { "agentId": "a", "timestamp": "", "event": {
            "type": "timeline",
            "item": { "type": "tool_call", "callId": "c", "name": "Read", "status": "running", "detail": { "type": "read" } }
        } } });
        for message in [agent("running"), call, agent("idle")] {
            assert_eq!(receive(&mut requests, &message).0.len(), 1, "the window gets it too");
        }
        let tally = band.tally();
        assert_eq!((tally.looks, tally.finished), (1, 1));
        let gone = json!({ "type": "agent_update", "payload": { "kind": "remove", "agentId": "a" } });
        receive(&mut requests, &gone);
        assert!(band.seats().is_empty());
    }

    #[test]
    fn live_subagent_activity_plays_on_the_parent_groove_without_starting_a_turn() {
        use crate::band::Touch;
        let band = Arc::new(Band::default());
        let mut requests = Requests { band: Some(Arc::clone(&band)), ..Requests::default() };
        let call = json!({"type": "tool_call", "callId": "c", "name": "Read", "status": "running"});
        let history = json!({
            "type": "agent.provider_subagents.timeline.get.response",
            "payload": {"parentAgentId": "a", "subagentId": "one", "rows": [{"item": call}]}
        });
        let (events, _) = receive(&mut requests, &history);
        assert!(matches!(events.as_slice(), [DaemonEvent::ProviderSubagentTimelineLoaded { .. }]));
        assert!(band.seats().is_empty());

        let thought = json!({"type": "reasoning", "text": "…"});
        for (child, item) in [("one", &thought), ("one", &call), ("one", &call), ("two", &call)] {
            let live = json!({
                "type": "agent.provider_subagents.update",
                "payload": {"kind": "timeline", "parentAgentId": "a", "subagentId": child, "item": item}
            });
            let (events, _) = receive(&mut requests, &live);
            assert!(matches!(events.as_slice(), [DaemonEvent::ProviderSubagentTimelineItem { .. }]));
        }
        let score = band.score();
        let touches: Vec<_> = score.notes.iter().map(|note| note.touch).collect();
        assert_eq!(touches, [Touch::Think, Touch::Look, Touch::Look]);
        assert_eq!(score.working, 0);
        assert_eq!(band.tally().looks, 2);
        assert!(matches!(&*band.seats(), [seat] if seat.id == "a"));
    }

    #[test]
    fn the_band_hears_tp_permission_deltas_and_stream_requests() {
        let band = Arc::new(Band::default());
        let mut requests = Requests { band: Some(Arc::clone(&band)), ..Requests::default() };
        let (tx, _rx) = unbounded();
        let ctx = egui::Context::default();
        let perm: AgentPermissionRequest = serde_json::from_value(json!({
            "id": "p1",
            "provider": "claude",
            "name": "Bash",
            "kind": "tool"
        }))
        .unwrap();
        let delta = crate::turbopaseo::AgentDelta {
            id: "a".into(),
            pending_permissions: Some(vec![perm.clone()]),
            ..Default::default()
        };
        handle_inbound_tp_message(TpInboundMessage::AgentDelta(Box::new(delta)), &tx, &ctx, &mut requests);
        assert!(band.seats().iter().any(|s| s.id == "a" && s.status == crate::protocol::AgentStatus::NeedsInput));

        handle_inbound_tp_message(
            TpInboundMessage::AgentStream {
                agent_id: "b".into(),
                timestamp: String::new(),
                cursor: None,
                event: Box::new(TpStreamEvent::PermissionRequested(perm)),
                turn_metrics: Vec::new(),
            },
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(band.seats().iter().any(|s| s.id == "b" && s.status == crate::protocol::AgentStatus::NeedsInput));
    }

    #[test]
    fn a_history_loads_without_the_entries_that_cannot_be_read() {
        let entry = |seq: u64, item: Value| json!({ "seqStart": seq, "seqEnd": seq, "timestamp": "", "item": item });
        let message = json!({ "type": "fetch_agent_timeline_response", "payload": {
            "agentId": "a", "direction": "tail", "reset": true, "hasOlder": true, "error": null,
            "startCursor": { "epoch": "e", "seq": 1 }, "endCursor": { "epoch": "e", "seq": 3 },
            "entries": [
                entry(1, json!({ "type": "tool_call", "callId": "c", "name": "list_agents", "status": "completed",
                    "detail": { "type": "unknown", "input": {}, "output": { "agents": [1] } } })),
                entry(2, json!({ "type": "assistant_message", "text": 7 })),
                entry(3, json!({ "type": "assistant_message", "text": "done" })),
            ],
        } });
        let (events, _) = receive(&mut Requests::default(), &message);
        let [DaemonEvent::TimelineLoaded { page, .. }] = events.as_slice() else {
            panic!("expected a page, got {events:?}");
        };
        assert_eq!(page.entries.iter().map(|e| e.seq_start).collect::<Vec<_>>(), [1, 3]);
        assert!(page.has_older && !page.is_older);
        assert!(matches!(&page.entries[0].item, TimelineItem::ToolCall { detail: Some(d), .. }
            if d.output.as_deref() == Some("agents: [\n  1\n]")));
    }

    #[test]
    fn a_history_that_cannot_load_says_why() {
        let mut requests = Requests::default();
        requests.timelines.insert("tl-1".into(), "a".into());
        for message in [
            json!({ "type": "fetch_agent_timeline_response", "payload": { "agentId": "a", "error": "gone", "entries": [] } }),
            json!({ "type": "rpc_error", "payload": { "requestId": "tl-1", "error": "gone" } }),
        ] {
            let (events, _) = receive(&mut requests, &message);
            assert!(matches!(events.as_slice(),
                [DaemonEvent::TimelineFailed { agent_id, reason }] if agent_id == "a" && reason == "gone"));
        }
    }

    fn receive_frame(requests: &mut Requests, frame: &[u8]) -> (Vec<DaemonEvent>, Option<String>) {
        let (tx, rx) = unbounded();
        let reply = handle_inbound_frame(frame, &tx, &egui::Context::default(), requests);
        (rx.try_iter().collect(), reply)
    }

    /// Asks for the changes in `cwd` and returns the ID of the request.
    fn start_diff(requests: &mut Requests, cwd: &str) -> String {
        assert!(!requests.read_diff(cwd.to_owned(), DiffCompare::uncommitted(), false, false, 1).is_empty());
        requests.diff.as_ref().unwrap().request_id.clone()
    }

    fn diff_response(request_id: &str, subscription_id: &str) -> Value {
        json!({ "type": "diff.subscribe.response", "payload": {
            "requestId": request_id, "subscriptionId": subscription_id, "slot": 7, "error": null } })
    }

    #[test]
    fn two_terminals_stream_side_by_side() {
        let mut requests = Requests::default();
        for (slot, generation) in [
            (TerminalSlot::Main, 4),
            (TerminalSlot::Quick, 5),
            (TerminalSlot::SplitPane(1), 6),
            (TerminalSlot::SplitPane(2), 7),
        ] {
            let request_id = format!("r{generation}");
            requests.observed.push(TerminalObservation {
                slot,
                terminal_id: format!("t{generation}"),
                request_id: request_id.clone(),
                generation,
                subscription: None,
            });
            let answer = json!({ "type": "subscribe_terminal_response", "payload": {
                "requestId": request_id, "subscriptionId": format!("s{generation}"), "slot": generation, "error": null } });
            receive(&mut requests, &answer);
        }
        for slot in [4_u8, 5, 6, 7] {
            let (events, _) = receive_frame(&mut requests, &[0x01, slot, b'x']);
            assert!(matches!(events.as_slice(), [DaemonEvent::TerminalFrame { generation, .. }]
                if *generation == u64::from(slot)));
        }
        assert!(receive_frame(&mut requests, &[0x01, 8, b'x']).0.is_empty());

        let exit = json!({ "type": "terminal_stream_exit", "payload": { "terminalId": "t4", "subscriptionId": "s4" } });
        let (events, _) = receive(&mut requests, &exit);
        assert!(matches!(events.as_slice(), [DaemonEvent::TerminalEnded { generation: 4, error: None }]));
        assert_eq!(requests.terminal_in(5), Some(5));
        assert_eq!(requests.terminal_in(6), Some(6));
        assert_eq!(requests.terminal_in(7), Some(7));
    }

    #[test]
    fn changes_stream_incrementally_and_keep_subscription_warm() {
        use crate::diff_stream::samples;
        let mut requests = Requests::default();
        let request_id = start_diff(&mut requests, "/w");
        assert!(
            requests.read_diff("/w".to_owned(), DiffCompare::uncommitted(), false, false, 1).is_empty(),
            "the folder is being read already"
        );
        let (events, replies) = receive(&mut requests, &diff_response(&request_id, "sub-1"));
        assert!(events.is_empty() && replies.is_empty());

        let (events, reply) = receive_frame(&mut requests, &samples::begin());
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::DiffListed { cwd, files, incremental: false, .. }]
                if cwd == "/w" && files.len() == 4
        ));
        assert!(reply.is_none());

        let (events, reply) = receive_frame(&mut requests, &samples::bodies());
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::DiffBodies { cwd, updates, .. }]
                if cwd == "/w" && updates.len() == 1 && updates[0].0 == "a.rs" && updates[0].1.len() == 1
        ));
        assert!(reply.is_none());

        let (events, reply) = receive_frame(&mut requests, &samples::end());
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::DiffFinished { cwd, omitted, error: None, .. }]
                if cwd == "/w" && omitted == &["big"]
        ));
        // Live subscription stays open so re-opening Changes is instant and edits stream incrementally.
        assert!(reply.is_none());
        assert!(requests.diff.is_some());
        assert!(requests.read_diff("/w".to_owned(), DiffCompare::uncommitted(), false, false, 4).is_empty());

        // Incremental revision reuses committed base without tearing down subscription and carries latest epoch.
        let (events, reply) = receive_frame(&mut requests, &samples::incremental_begin());
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::DiffListed { cwd, epoch: 4, files, incremental: true, .. }]
                if cwd == "/w" && files.len() == 2 && !files[0].is_loading() && files[1].is_loading()
        ));
        assert!(reply.is_none());

        // Switching compare mode drops old subscription and opens a merge-base subscription.
        let messages = requests.read_diff(
            "/w".to_owned(),
            DiffCompare::all("refs/remotes/origin/main".into()),
            false,
            false,
            2,
        );
        assert!(
            messages.len() == 2
                && messages[0].contains("sub-1")
                && messages[1].contains(r#""mergeBase":true"#)
                && messages[1].contains("refs/remotes/origin/main"),
            "{messages:?}"
        );
        let req2 = requests.diff.as_ref().unwrap().request_id.clone();
        receive(&mut requests, &diff_response(&req2, "sub-2"));

        // Force refresh drops old subscription and opens a new one.
        let messages = requests.read_diff(
            "/w".to_owned(),
            DiffCompare::all("refs/remotes/origin/main".into()),
            false,
            true,
            3,
        );
        assert!(messages.len() == 2 && messages[0].contains("sub-2"), "{messages:?}");
    }

    #[test]
    fn asking_for_other_changes_ends_the_subscription_of_the_first() {
        let mut requests = Requests::default();
        let first = start_diff(&mut requests, "/a");
        receive(&mut requests, &diff_response(&first, "sub-a"));
        let messages = requests.read_diff("/b".to_owned(), DiffCompare::uncommitted(), false, false, 2);
        assert!(messages.len() == 2 && messages[0].contains("sub-a"), "{messages:?}");

        // Daemon hadn't replied yet.
        let second = requests.diff.as_ref().unwrap().request_id.clone();
        let messages = requests.read_diff("/b".to_owned(), DiffCompare::uncommitted(), true, false, 3);
        assert!(messages.len() == 1 && messages[0].contains(r#""ignoreWhitespace":true"#), "{messages:?}");
        let (events, replies) = receive(&mut requests, &diff_response(&second, "sub-b"));
        assert!(events.is_empty());
        assert!(replies.len() == 1 && replies[0].contains("sub-b"), "{replies:?}");
        assert!(requests.diff.is_some_and(|read| read.ignore_whitespace));
    }

    #[test]
    fn only_the_latest_diff_can_load_or_fail_after_switching_back() {
        use crate::diff_stream::samples;
        let mut requests = Requests::default();
        let first_a = start_diff(&mut requests, "/a");
        let b = start_diff(&mut requests, "/b");
        let latest_a = start_diff(&mut requests, "/a");
        let failure = |id: &str| {
            json!({ "type": "rpc_error", "payload": { "requestId": id, "error": "old failure" } })
        };

        let (events, replies) = receive(&mut requests, &diff_response(&latest_a, "current-a"));
        assert!(events.is_empty() && replies.is_empty());
        let mut stale_open = diff_response(&first_a, "stale-a");
        stale_open["payload"]["slot"] = json!(8);
        let (events, replies) = receive(&mut requests, &stale_open);
        assert!(events.is_empty());
        assert!(matches!(replies.as_slice(), [release] if release.contains("stale-a")));

        let mut stale_frame = samples::begin();
        stale_frame[1] = 8;
        let (events, reply) = receive_frame(&mut requests, &stale_frame);
        assert!(events.is_empty() && reply.is_none());
        let (events, replies) = receive(&mut requests, &failure(&b));
        assert!(events.is_empty() && replies.is_empty());

        let (events, _) = receive_frame(&mut requests, &samples::begin());
        assert!(matches!(events.as_slice(),
            [DaemonEvent::DiffListed { cwd, incremental: false, .. }] if cwd == "/a"));
        let (events, _) = receive_frame(&mut requests, &samples::bodies());
        assert!(matches!(events.as_slice(),
            [DaemonEvent::DiffBodies { cwd, updates, .. }] if cwd == "/a" && updates.len() == 1));
        let (events, reply) = receive_frame(&mut requests, &samples::end());
        assert!(matches!(events.as_slice(),
            [DaemonEvent::DiffFinished { cwd, error: None, .. }] if cwd == "/a"));
        assert!(reply.is_none());

        let forgotten = requests.read_diff("/a".to_owned(), DiffCompare::uncommitted(), false, true, 2);
        assert_eq!(forgotten.len(), 2);
        let forgotten_id = requests.diff.as_ref().unwrap().request_id.clone();
        requests.forget_requests();
        let reopened = start_diff(&mut requests, "/a");
        let (events, replies) = receive(&mut requests, &failure(&forgotten_id));
        assert!(events.is_empty() && replies.is_empty());
        assert!(requests.is_diff(Some(&reopened)));
    }

    /// Follows the terminals of `cwd` as `WatchTerminals` does, and returns the ID of the request.
    fn watch_terminals(requests: &mut Requests, cwd: &str) -> (String, Option<String>) {
        let end = requests.terminals.take().and_then(|old| old.release());
        let request_id = next_req_id("terms");
        requests.terminals = Some(TerminalsWatch {
            request_id: request_id.clone(),
            cwd: cwd.into(),
            workspace: Some("w".into()),
            answered: false,
            subscription_id: None,
        });
        (request_id, end)
    }

    fn terminals_changed(cwd: &str, request: Option<&str>, id: Option<&str>) -> Value {
        let mut payload = json!({ "cwd": cwd, "terminals": [{ "id": "t", "name": "zsh" }] });
        if let Some(request) = request {
            payload["requestId"] = json!(request);
        }
        if let Some(id) = id {
            payload["subscriptionId"] = json!(id);
        }
        json!({ "type": "terminals_changed", "payload": payload })
    }

    #[test]
    fn a_terminal_of_another_device_shows_up() {
        let mut requests = Requests::default();
        let (first, _) = watch_terminals(&mut requests, "/a");
        let is_list = |events: &[DaemonEvent], folder: &str| {
            matches!(events, [DaemonEvent::TerminalsListed { cwd: Some(cwd), terminals }]
                if cwd == folder && terminals.len() == 1)
        };
        for message in [
            terminals_changed("/a", Some(&first), Some("sub-a")),
            terminals_changed("/a", None, Some("sub-a")),
        ] {
            let (events, replies) = receive(&mut requests, &message);
            assert!(is_list(&events, "/a") && replies.is_empty());
        }

        // Select a second folder before the daemon replies to the first.
        let (second, end) = watch_terminals(&mut requests, "/b");
        assert!(end.is_some_and(|end| end.contains("sub-a")));
        let (third, end) = watch_terminals(&mut requests, "/a");
        assert_eq!(end, None);
        let (events, replies) = receive(&mut requests, &terminals_changed("/a", None, Some("sub-a")));
        assert!(events.is_empty() && replies.is_empty());
        let (events, replies) =
            receive(&mut requests, &terminals_changed("/b", Some(&second), Some("sub-b")));
        assert!(events.is_empty());
        assert!(matches!(replies.as_slice(), [end] if end.contains("sub-b")));
        let (events, _) = receive(&mut requests, &terminals_changed("/a", Some(&third), Some("sub-c")));
        assert!(is_list(&events, "/a"));
    }

    #[test]
    fn an_old_daemon_tells_about_terminals_without_a_subscription_id() {
        let mut requests = Requests::default();
        let (first, _) = watch_terminals(&mut requests, "/a");
        for request in [Some(first.as_str()), None] {
            let (events, replies) = receive(&mut requests, &terminals_changed("/a", request, None));
            assert_eq!((events.len(), replies.len()), (1, 0));
        }
        let (_, end) = watch_terminals(&mut requests, "/b");
        assert!(end.is_some_and(|end| end.contains("unsubscribe_terminals_request")));
        let (events, _) = receive(&mut requests, &terminals_changed("/a", None, None));
        assert!(events.is_empty());
    }

    #[test]
    fn a_refused_list_of_terminals_says_why() {
        let mut requests = Requests::default();
        let (id, _) = watch_terminals(&mut requests, "/a");
        let refused = json!({ "type": "rpc_error", "payload": { "requestId": id, "error": "old worker" } });
        let (events, _) = receive(&mut requests, &refused);
        assert!(matches!(events.as_slice(),
            [DaemonEvent::TerminalsRefused { cwd, error }] if cwd == "/a" && error == "old worker"));
    }

    #[test]
    fn a_refused_diff_says_why() {
        use crate::diff_stream::samples;
        let mut requests = Requests::default();
        let reason = |events: &[DaemonEvent]| match events {
            [DaemonEvent::DiffLoaded { error, complete: true, .. }] => error.clone(),
            [DaemonEvent::DiffFinished { error, .. }] => error.clone(),
            _ => panic!("{} events", events.len()),
        };
        let id = start_diff(&mut requests, "/w");
        let refused = json!({ "type": "diff.subscribe.response", "payload": { "requestId": id, "subscriptionId": "",
            "slot": 0, "error": { "code": "NOT_GIT_REPO", "message": "Not a git repository" } } });
        let (events, replies) = receive(&mut requests, &refused);
        assert_eq!(reason(&events).as_deref(), Some("Not a git repository"));
        assert!(replies.is_empty());

        let id = start_diff(&mut requests, "/w");
        let failed = json!({ "type": "rpc_error", "payload": { "requestId": id, "error": "bad" } });
        assert_eq!(reason(&receive(&mut requests, &failed).0).as_deref(), Some("bad"));

        let id = start_diff(&mut requests, "/w");
        receive(&mut requests, &diff_response(&id, "sub"));
        receive_frame(&mut requests, &samples::begin());
        let (events, reply) = receive_frame(&mut requests, &samples::failed());
        assert_eq!(reason(&events).as_deref(), Some("no"));
        assert!(reply.is_some() && requests.diff.is_none());
    }

    #[test]
    fn a_plugin_hears_when_its_agent_has_reloaded() {
        let mut requests = Requests::default();
        requests.plugin_calls.insert("preload-1".into(), ("p".into(), "agents.reload".into(), 7));
        let reloaded = |id: &str| {
            json!({ "type": "status", "payload": { "status": "agent_refreshed", "agentId": "a", "requestId": id } })
        };
        assert!(receive(&mut requests, &reloaded("other")).0.is_empty());
        let (events, _) = receive(&mut requests, &reloaded("preload-1"));
        assert!(matches!(events.as_slice(), [DaemonEvent::PluginCallAnswered { call: 7, output: Ok(_), .. }]));
        assert!(requests.plugin_calls.is_empty());
    }

    #[test]
    fn the_settings_of_the_daemon_arrive_whoever_changed_them() {
        let config = json!({
            "git": { "maxProcessConcurrency": 8 },
            "tools": { "enabled": true, "groups": { "browser": false } },
            "resumeOnStartup": true,
        });
        for message in [
            json!({ "type": "get_daemon_config_response", "payload": { "config": config } }),
            json!({ "type": "set_daemon_config_response", "payload": { "config": config } }),
            json!({ "type": "status", "payload": { "status": "daemon_config_changed", "config": config } }),
        ] {
            let (events, _) = receive(&mut Requests::default(), &message);
            let [DaemonEvent::DaemonConfigLoaded(loaded)] = events.as_slice() else {
                panic!("expected the settings, got {events:?}");
            };
            assert_eq!(loaded.git.unwrap().use_ugit, None);
            assert_eq!(loaded.tools.unwrap().groups.browser, Some(false));
            assert_eq!((loaded.resume_on_startup, loaded.idle_runtime_cleanup), (Some(true), None));
        }
    }

    #[test]
    fn a_refused_setting_is_read_again() {
        let refused = |id: &str| json!({ "type": "rpc_error", "payload": { "requestId": id, "error": "no" } });
        let (events, replies) = receive(&mut Requests::default(), &refused(&next_req_id("dcfgset")));
        assert!(matches!(events.as_slice(), [DaemonEvent::ErrorBanner(_)]));
        assert!(matches!(
            replies.as_slice(),
            [config, providers]
                if config.contains("get_daemon_config_request") && providers.contains("get_providers_snapshot_request")
        ));
        let (_, replies) = receive(&mut Requests::default(), &refused(&next_req_id("dcfg")));
        assert!(replies.is_empty(), "a failed read is not repeated");
    }

    #[test]
    fn a_refused_message_is_reported_once() {
        let mut requests = Requests::default();
        for n in 1..=3 {
            requests.messages.push(UnansweredMessage {
                request_id: format!("send-{n}"),
                client_message_id: format!("m{n}"),
                payload: String::new(),
                is_switch: false,
                server_id: None,
            });
        }
        for (kind, payload, expected) in [
            ("send_agent_message_response", json!({ "requestId": "send-2", "accepted": false, "error": "no" }), ("m2", Some("no"))),
            ("send_agent_message_response", json!({ "requestId": "send-1", "accepted": true, "error": null }), ("m1", None)),
            ("rpc_error", json!({ "requestId": "send-3", "error": "bad" }), ("m3", Some("bad"))),
        ] {
            let message = json!({ "type": kind, "payload": payload });
            let (events, _) = receive(&mut requests, &message);
            assert!(matches!(
                events.as_slice(),
                [DaemonEvent::MessageAnswered { client_message_id, queued: false, error }]
                    if (client_message_id.as_str(), error.as_deref()) == expected
            ));
        }
        assert!(requests.messages.is_empty());
    }

    #[test]
    fn provider_switch_responses_track_commit_queue_and_errors() {
        let mut requests = Requests::default();
        for n in 1..=4 {
            requests.messages.push(UnansweredMessage {
                request_id: format!("sw-{n}"),
                client_message_id: format!("m{n}"),
                payload: String::new(),
                is_switch: true,
                server_id: None,
            });
        }

        // Accepted immediately with agent snapshot.
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "agent.provider.switch.response",
                "payload": {
                    "requestId": "sw-1",
                    "agentId": "a1",
                    "accepted": true,
                    "agent": { "id": "a1", "provider": "codex" },
                    "error": null
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [
                DaemonEvent::AgentUpsert(snap, None),
                DaemonEvent::ProviderSwitchAnswered { client_message_id, queued: false, committed: true, error: None }
            ] if snap.provider == "codex" && client_message_id == "m1"
        ));

        // Queued while turn runs.
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "agent.provider.switch.response",
                "payload": {
                    "requestId": "sw-2",
                    "agentId": "a1",
                    "accepted": true,
                    "deliveryStatus": "queued",
                    "error": null
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ProviderSwitchAnswered { client_message_id, queued: true, committed: false, error: None }]
                if client_message_id == "m2"
        ));

        // Post-commit failure still updates agent snapshot and marks committed = true.
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "agent.provider.switch.response",
                "payload": {
                    "requestId": "sw-3",
                    "agentId": "a1",
                    "accepted": false,
                    "agent": { "id": "a1", "provider": "codex", "status": "error" },
                    "error": "rate limit"
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [
                DaemonEvent::AgentUpsert(snap, None),
                DaemonEvent::ProviderSwitchAnswered { client_message_id, queued: false, committed: true, error: Some(err) }
            ] if snap.provider == "codex" && client_message_id == "m3" && err == "rate limit"
        ));

        // Pre-commit RPC error marks committed = false.
        let (events, _) = receive(
            &mut requests,
            &json!({ "type": "rpc_error", "payload": { "requestId": "sw-4", "error": "provider unavailable" } }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ProviderSwitchAnswered { client_message_id, queued: false, committed: false, error: Some(err) }]
                if client_message_id == "m4" && err == "provider unavailable"
        ));
        assert!(requests.messages.is_empty());
    }

    #[test]
    fn a_plugin_hears_its_subscription_until_it_ends() {
        let mut requests = Requests::default();
        let ask = |requests: &mut Requests, id: &str, sub: u64| {
            requests.plugin_subs.insert(id.into(), Some(("p".into(), sub)));
        };
        let mut hear = |requests: &mut Requests, kind: &str, payload: Value| {
            let (events, replies) = receive(requests, &json!({ "type": kind, "payload": payload }));
            let news = events.into_iter().map(|event| match event {
                DaemonEvent::PluginSubscription { plugin_id, sub, news } if plugin_id == "p" => (sub, news),
                other => panic!("unexpected {other:?}"),
            });
            (news.collect::<Vec<_>>(), replies)
        };
        let opened = |id: &str, stream: &str| json!({ "requestId": id, "subscriptionId": stream });

        ask(&mut requests, "r1", 1);
        ask(&mut requests, "r2", 2);
        assert_eq!(hear(&mut requests, "plugin.rpc.subscribe.response", opened("r1", "s1")).0, [(1, PluginNews::Live)]);
        assert_eq!(hear(&mut requests, "plugin.rpc.subscribe.response", opened("r2", "s2")).0, [(2, PluginNews::Live)]);
        let event = json!({ "subscriptionId": "s2", "event": { "n": 1 } });
        assert_eq!(hear(&mut requests, "plugin.rpc.event", event).0, [(2, PluginNews::Event(json!({ "n": 1 })))]);
        let lost = json!({ "subscriptionId": "s2", "error": "stopped" });
        assert_eq!(hear(&mut requests, "plugin.rpc.closed", lost).0, [(2, PluginNews::Lost)]);

        assert_eq!(requests.release_plugin_sub("other", 1), None, "the number of another plugin");
        let release = requests.release_plugin_sub("p", 1).expect("a release");
        assert!(release.contains("subscription.release.request") && release.contains("\"s1\""));
        assert!(hear(&mut requests, "plugin.rpc.event", json!({ "subscriptionId": "s1", "event": 1 })).0.is_empty());

        // One that is given up before the answer ends with the answer.
        ask(&mut requests, "r3", 3);
        assert_eq!(requests.release_plugin_sub("p", 3), None);
        let (news, replies) = hear(&mut requests, "plugin.rpc.subscribe.response", opened("r3", "s3"));
        assert!(news.is_empty() && replies.len() == 1 && replies[0].contains("\"s3\""));

        ask(&mut requests, "r4", 4);
        let refusal = json!({ "requestId": "r4", "error": "no" });
        assert_eq!(hear(&mut requests, "rpc_error", refusal).0, [(4, PluginNews::Refused("no".into()))]);
        assert!(requests.plugin_subs.is_empty() && requests.plugin_streams.is_empty());
    }

    #[test]
    fn the_board_and_a_plugin_listen_side_by_side() {
        let mut requests = Requests::default();
        requests.watch_board(Some((7, "w".into())));
        let board = requests.board.as_ref().expect("a board").request_id.clone();
        requests.plugin_subs.insert("r1".into(), Some(("p".into(), 1)));
        let mut hear = |kind: &str, payload: Value| receive(&mut requests, &json!({ "type": kind, "payload": payload })).0;
        let answer = |id: &str, stream: &str| json!({ "requestId": id, "subscriptionId": stream });
        assert!(hear("plugin.rpc.subscribe.response", answer(&board, "b")).is_empty());
        assert!(matches!(
            hear("plugin.rpc.subscribe.response", answer("r1", "s")).as_slice(),
            [DaemonEvent::PluginSubscription { sub: 1, news: PluginNews::Live, .. }]
        ));
        assert!(matches!(
            hear("plugin.rpc.event", json!({ "subscriptionId": "s", "event": 5 })).as_slice(),
            [DaemonEvent::PluginSubscription { sub: 1, news: PluginNews::Event(_), .. }]
        ));
        assert!(matches!(
            hear("plugin.rpc.closed", json!({ "subscriptionId": "b", "error": "stopped" })).as_slice(),
            [DaemonEvent::BoardFeed { watch: 7, result: Err(error) }] if error == "stopped"
        ));
        assert!(matches!(
            hear("plugin.rpc.closed", json!({ "subscriptionId": "s" })).as_slice(),
            [DaemonEvent::PluginSubscription { sub: 1, news: PluginNews::Ended, .. }]
        ));
    }

    #[test]
    fn a_new_subscription_ends_the_one_before() {
        let mut requests = Requests::default();
        for kind in ["agent.timeline.set_subscription.response", "fetch_agents_response"] {
            let mut open = |id: &str| {
                receive(&mut requests, &json!({ "type": kind, "payload": { "subscriptionId": id } })).1
            };
            assert!(open("one").is_empty());
            let replies = open("two");
            assert_eq!(replies.len(), 1);
            assert!(replies[0].contains("subscription.release.request") && replies[0].contains("\"one\""));
        }
    }

    fn switch_without_a_prompt() -> UiCommand {
        UiCommand::SwitchProvider(SwitchProviderParams {
            agent_id: "a".into(),
            provider: "codex".into(),
            model: None,
            mode_id: None,
            thinking_option_id: None,
            provider_options: serde_json::Map::new(),
            text: None,
            client_message_id: "switch".into(),
            images: Vec::new(),
            queue_if_running: false,
        })
    }

    /// The daemon goes away after it got the switch. It does not remember the ID of a switch without
    /// a prompt, so the switch fails and is not sent to the next connection.
    #[tokio::test]
    async fn a_switch_without_a_prompt_fails_when_the_connection_drops() {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
        use tokio_tungstenite::tungstenite::http::HeaderValue;

        const SWITCH: &str = "agent.provider.switch.request";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/ws", listener.local_addr().unwrap());
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = unbounded();
        let client = tokio::spawn(run_client_loop(url, None, cmd_rx, event_tx, egui::Context::default(), None));
        // Without this answer the client connects again, as to an older daemon.
        let answer = |_: &Request, mut response: Response| {
            let headers = response.headers_mut();
            headers.insert("sec-websocket-protocol", HeaderValue::from_static("turbopaseo"));
            headers.insert("x-turbopaseo-protocol", HeaderValue::from_static("1"));
            Ok(response)
        };
        let accept = async || {
            let (stream, _) = listener.accept().await.unwrap();
            tokio_tungstenite::accept_hdr_async(stream, answer).await.unwrap()
        };
        let test = async {
            let mut daemon = accept().await;
            cmd_tx.send(switch_without_a_prompt()).unwrap();
            while !daemon.next().await.unwrap().unwrap().to_string().contains(SWITCH) {}
            drop(daemon);

            let mut daemon = accept().await;
            cmd_tx.send(UiCommand::CancelAgent { agent_id: "last".into() }).unwrap();
            loop {
                let message = daemon.next().await.unwrap().unwrap().to_string();
                assert!(!message.contains(SWITCH), "{message}");
                if message.contains("\"last\"") {
                    break;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(30), test).await.expect("two connections");
        client.abort();
        let answers: Vec<_> = event_rx
            .try_iter()
            .filter(|event| matches!(event, DaemonEvent::ProviderSwitchAnswered { .. }))
            .collect();
        assert!(
            matches!(&answers[..], [
                DaemonEvent::ProviderSwitchAnswered { client_message_id, queued: false, committed: false, error: Some(_) },
            ] if client_message_id == "switch"),
            "{answers:?}",
        );
    }

    /// Nothing listens at the address, so the client is between two attempts to connect.
    #[tokio::test]
    async fn commands_without_a_connection_are_answered() {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = unbounded();
        let url = "ws://127.0.0.1:1/ws".to_owned();
        let client = tokio::spawn(run_client_loop(url, None, cmd_rx, event_tx, egui::Context::default(), None));
        let send = |cmd| cmd_tx.send(cmd).unwrap();
        send(UiCommand::SendMessage {
            agent_id: "a".into(),
            text: "hello".into(),
            client_message_id: "m".into(),
            active_turn_behavior: "queue".into(),
            images: Vec::new(),
        });
        send(UiCommand::ListProviderSubagents { parent_agent_id: "a".into() });
        send(UiCommand::PauseSchedule { schedule_id: "s".into() });
        send(UiCommand::SaveSchedule(json!({})));
        send(UiCommand::CancelAgent { agent_id: "a".into() });
        send(switch_without_a_prompt());

        let mut answers = Vec::new();
        let wait = async {
            while answers.len() < 5 {
                match event_rx.try_recv() {
                    Ok(DaemonEvent::Connecting { .. } | DaemonEvent::Disconnected { .. }) => {}
                    Ok(answer) => answers.push(answer),
                    Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(30), wait).await.expect("an answer to each command");
        client.abort();
        assert!(
            matches!(&answers[..], [
                DaemonEvent::MessageAnswered { client_message_id, queued: false, error: Some(_) },
                DaemonEvent::ScheduleActionFailed { schedule_id, .. },
                DaemonEvent::ScheduleSaved(Err(_)),
                DaemonEvent::CancelAgentFailed { agent_id, .. },
                DaemonEvent::ProviderSwitchAnswered { client_message_id: switch, committed: false, error: Some(_), .. },
            ] if client_message_id == "m" && schedule_id == "s" && agent_id == "a" && switch == "switch"),
            "{answers:?}",
        );
    }

    #[test]
    fn schedule_responses_and_errors_route_by_request_id() {
        let mut requests = Requests::default();
        requests.schedules.insert("sl-1".into(), ScheduleRequest::List);
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "schedule/list/response",
                "payload": {
                    "requestId": "sl-1",
                    "error": null,
                    "schedules": [{
                        "id": "s1",
                        "name": "Watch PR",
                        "prompt": "Check CI",
                        "cadence": { "type": "every", "everyMs": 60000 },
                        "target": { "type": "agent", "agentId": "a1" },
                        "status": "active",
                        "createdAt": "2026-12-28T00:00:00Z",
                        "updatedAt": "2026-12-28T00:00:00Z",
                        "nextRunAt": "2026-12-28T00:01:00Z",
                        "lastRunAt": null,
                        "pausedAt": null,
                        "expiresAt": null,
                        "maxRuns": null
                    }]
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::SchedulesListed(list)] if list.len() == 1 && list[0].id == "s1"
        ));

        requests
            .schedules
            .insert("logs-1".into(), ScheduleRequest::Logs("s1".into()));
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "schedule/logs/response",
                "payload": {
                    "requestId": "logs-1",
                    "error": null,
                    "runs": [{
                        "id": "r1",
                        "scheduledFor": "2026-12-28T00:01:00Z",
                        "startedAt": "2026-12-28T00:01:00Z",
                        "endedAt": "2026-12-28T00:01:05Z",
                        "status": "succeeded",
                        "agentId": "a1",
                        "output": "All green",
                        "error": null
                    }]
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ScheduleLogsLoaded { schedule_id, runs }]
                if schedule_id == "s1" && runs.len() == 1 && runs[0].id == "r1"
        ));

        requests
            .schedules
            .insert("act-1".into(), ScheduleRequest::Action("s1".into()));
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "rpc_error",
                "payload": { "requestId": "act-1", "error": "Schedule s1 is already running" }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ScheduleActionFailed { schedule_id, reason }]
                if schedule_id == "s1" && reason.contains("already running")
        ));
    }

    #[test]
    fn a_history_read_for_the_graph_does_not_open_the_chat() {
        let mut requests = Requests::default();
        for id in ["hist-1", "hist-2"] {
            requests.history_reads.insert(id.into(), "a".into());
        }
        let page = json!({ "type": "fetch_agent_timeline_response", "payload": {
            "requestId": "hist-1", "agentId": "a", "direction": "tail", "hasOlder": false, "error": null,
            "window": { "minSeq": 1, "maxSeq": 42 }, "endCursor": { "epoch": "e", "seq": 42 }, "entries": [],
        } });
        let (events, _) = receive(&mut requests, &page);
        assert!(matches!(events.as_slice(),
            [DaemonEvent::HistoryRead { agent_id, read: Some(read) }] if agent_id == "a" && read.entries == 42));
        let refusal = json!({ "type": "rpc_error", "payload": { "requestId": "hist-2", "error": "no" } });
        let (events, _) = receive(&mut requests, &refusal);
        assert!(matches!(events.as_slice(), [DaemonEvent::HistoryRead { agent_id, read: None }] if agent_id == "a"));
        assert!(requests.history_reads.is_empty());
    }

    #[test]
    fn archived_agents_are_listed_for_a_few_pages() {
        let agent = |id: &str, archived: Value| json!({ "agent": {
            "id": id, "provider": "claude", "cwd": "/w", "status": "idle", "archivedAt": archived,
            "updatedAt": "2026-01-01T00:00:00Z",
        } });
        let page = json!({ "type": "fetch_agent_history_response", "payload": {
            "requestId": "arch-1", "pageInfo": { "nextCursor": "more" },
            "entries": [agent("a", json!("2026-01-01T00:00:00Z")), agent("b", Value::Null)],
        } });
        let updated = parse_iso_secs("2026-01-01T00:00:00Z").unwrap();
        // Continue fetching while pages contain agents active after the cutoff.
        let looks = [(None, 1), (Some(updated + 1), 1), (Some(updated), 3)];
        for (archive_since, more) in looks {
            let mut requests =
                Requests { archive_pages: 1, new_archive_pages: 2, archive_since, ..Default::default() };
            for at in 0..=more {
                let (events, sent) = receive(&mut requests, &page);
                let [DaemonEvent::ArchivedAgentsListed { list, is_last }] = events.as_slice() else {
                    panic!("expected agents, got {events:?}");
                };
                assert_eq!(list.iter().map(|(agent, _)| agent.id.as_str()).collect::<Vec<_>>(), ["a"]);
                assert_eq!(sent.iter().any(|sent| sent.contains("more")), at < more);
                assert_eq!(*is_last, at == more);
            }
        }
    }

    #[test]
    fn a_refused_request_ends_what_waits_for_it() {
        let mut requests = Requests::default();
        requests.dir_queries.insert("dirsug-1".into(), "ap".into());
        requests.branch_queries.insert("branches-1".into(), ("/w".into(), "ma".into()));
        let mut refuse = |id: &str| {
            let message = json!({ "type": "rpc_error", "payload": { "requestId": id, "error": "no" } });
            receive(&mut requests, &message).0.remove(0)
        };
        for prefix in ["create", "wscreate"] {
            assert!(matches!(refuse(&next_req_id(prefix)), DaemonEvent::CreateFailed(reason) if reason == "no"));
        }
        for prefix in ["prjadd", "prjmkdir", "prjclone"] {
            assert!(matches!(refuse(&next_req_id(prefix)), DaemonEvent::ProjectAddFailed(reason) if reason == "no"));
        }
        assert!(matches!(refuse("dirsug-1"),
            DaemonEvent::DirectorySuggestionsLoaded { query, found: Err(_) } if query == "ap"));
        assert!(matches!(refuse("branches-1"),
            DaemonEvent::BranchSuggestionsLoaded { cwd, query, found: Err(_) } if cwd == "/w" && query == "ma"));
        assert!(matches!(refuse("status-1"), DaemonEvent::ErrorBanner(_)));
    }

    #[test]
    fn a_permission_answered_elsewhere_shows_no_error() {
        let mut requests = Requests::default();
        let mut refuse = |error: &str| {
            let payload = json!({ "requestId": "permission-1", "error": error });
            receive(&mut requests, &json!({ "type": "rpc_error", "payload": payload })).0
        };
        for error in [
            "Request failed: No pending permission request with id 'permission-1'",
            "Request failed: No pending Codex app-server permission request with id 'permission-1'",
        ] {
            assert!(refuse(error).is_empty(), "{error}");
        }
        for error in [
            "Request failed: Unknown agent 'a'",
            "Request failed: No pending permission request with id 'permission-2'",
        ] {
            assert!(matches!(refuse(error).as_slice(), [DaemonEvent::ErrorBanner(_)]), "{error}");
        }
    }

    #[test]
    fn request_ids_keep_prefix_and_include_per_process_nonce() {
        let a = next_req_id("create");
        let b = next_req_id("create");
        assert!(a.starts_with("create-"));
        assert!(b.starts_with("create-"));
        assert_ne!(a, b);
        let parts: Vec<&str> = a.split('-').collect();
        assert_eq!(parts.len(), 3, "expected prefix-nonce-seq, got {a}");
        assert_eq!(parts[1].len(), 16, "expected 64-bit hex nonce, got {a}");
    }

    #[test]
    fn dictation_stream_events_parse_from_session_messages() {
        let mut requests = Requests::default();
        let (ack_events, _) = receive(
            &mut requests,
            &json!({
                "type": "dictation_stream_ack",
                "payload": { "dictationId": "d-1", "ackSeq": -1 }
            }),
        );
        assert!(matches!(
            ack_events.as_slice(),
            [DaemonEvent::DictationAck { dictation_id, ack_seq: -1 }] if dictation_id == "d-1"
        ));

        let (partial_events, _) = receive(
            &mut requests,
            &json!({
                "type": "dictation_stream_partial",
                "payload": { "dictationId": "d-1", "text": "hello world" }
            }),
        );
        assert!(matches!(
            partial_events.as_slice(),
            [DaemonEvent::DictationPartial { dictation_id, text }]
                if dictation_id == "d-1" && text == "hello world"
        ));

        let (final_events, _) = receive(
            &mut requests,
            &json!({
                "type": "dictation_stream_final",
                "payload": { "dictationId": "d-1", "text": "hello world!" }
            }),
        );
        assert!(matches!(
            final_events.as_slice(),
            [DaemonEvent::DictationFinal { dictation_id, text }]
                if dictation_id == "d-1" && text == "hello world!"
        ));

        let (err_events, _) = receive(
            &mut requests,
            &json!({
                "type": "dictation_stream_error",
                "payload": { "dictationId": "d-1", "error": "STT unavailable", "retryable": false }
            }),
        );
        assert!(matches!(
            err_events.as_slice(),
            [DaemonEvent::DictationError { dictation_id, error, retryable: false }]
                if dictation_id == "d-1" && error == "STT unavailable"
        ));
    }

    #[test]
    fn board_watch_releases_late_and_replaced_subscriptions() {
        let mut requests = Requests::default();
        let start = |r: &mut Requests, watch, workspace: &str| {
            let message: Value = serde_json::from_str(&r.watch_board(Some((watch, workspace.into())))[0]).unwrap();
            assert_eq!(message["message"]["input"]["workspaceId"], workspace);
            message["message"]["requestId"].as_str().unwrap().to_owned()
        };
        let opened = |request: &str, id: &str| json!({
            "type": "plugin.rpc.subscribe.response",
            "payload": { "requestId": request, "subscriptionId": id }
        });
        let post = |id: &str| json!({
            "type": "plugin.rpc.event",
            "payload": { "subscriptionId": id, "event": { "posts": [{ "id": 1, "text": "Ready" }] } }
        });
        let a = start(&mut requests, 1, "a");
        let b = start(&mut requests, 2, "b");
        let (_, release) = receive(&mut requests, &opened(&a, "old"));
        assert!(release[0].contains("old"));
        assert!(receive(&mut requests, &opened(&b, "current")).1.is_empty());
        assert!(receive(&mut requests, &post("old")).0.is_empty());
        assert!(matches!(receive(&mut requests, &post("current")).0.as_slice(),
            [DaemonEvent::BoardFeed { watch: 2, result: Ok(feed) }] if feed.posts[0].text == "Ready"));
        assert!(requests.watch_board(None)[0].contains("current"));
        assert!(receive(&mut requests, &post("current")).0.is_empty());
        let c = start(&mut requests, 3, "c");
        let denied = json!({"type": "rpc_error", "payload": {"requestId": c, "error": "Denied"}});
        assert!(matches!(receive(&mut requests, &denied).0.as_slice(),
            [DaemonEvent::BoardFeed { watch: 3, result: Err(reason) }] if reason.contains("Denied")));
    }

    #[test]
    fn cua_watch_tracks_latest_subscription_and_surfaces_errors() {
        let mut requests = Requests::default();
        let target = crate::cua::CuaWatchTarget {
            workspace_id: Some("ws-1".into()),
            agent_id: Some("a-1".into()),
        };
        let msg: Value = serde_json::from_str(&requests.watch_cua(Some((1, target.clone())))[0]).unwrap();
        assert_eq!(msg["message"]["pluginId"], crate::cua::PLUGIN);
        assert_eq!(msg["message"]["method"], "watch");
        assert_eq!(msg["message"]["input"]["workspaceId"], "ws-1");
        assert_eq!(msg["message"]["input"]["agentId"], "a-1");
        let req1 = msg["message"]["requestId"].as_str().unwrap().to_owned();

        let msg2: Value = serde_json::from_str(&requests.watch_cua(Some((2, target)))[0]).unwrap();
        let req2 = msg2["message"]["requestId"].as_str().unwrap().to_owned();

        // Stale subscribe response gets released immediately.
        let (_, release) = receive(
            &mut requests,
            &json!({"type": "plugin.rpc.subscribe.response", "payload": {"requestId": req1, "subscriptionId": "old-cua"}}),
        );
        assert!(release[0].contains("old-cua"));

        // Active subscription receives events and closes cleanly.
        assert!(
            receive(
                &mut requests,
                &json!({"type": "plugin.rpc.subscribe.response", "payload": {"requestId": req2, "subscriptionId": "cur-cua"}}),
            )
            .1
            .is_empty()
        );
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "plugin.rpc.event",
                "payload": {
                    "subscriptionId": "cur-cua",
                    "event": {
                        "workspaceId": "ws-1",
                        "agentId": "a-1",
                        "resolution": { "requested": "this-computer", "effective": "this-computer", "ready": true }
                    }
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::CuaStatus { watch: 2, result: Ok(status) }]
                if status.resolution.effective == crate::cua::EffectiveTarget::ThisComputer
        ));

        assert!(requests.watch_cua(None)[0].contains("cur-cua"));

        let req3 = serde_json::from_str::<Value>(
            &requests.watch_cua(Some((3, crate::cua::CuaWatchTarget::default())))[0],
        )
        .unwrap()["message"]["requestId"]
            .as_str()
            .unwrap()
            .to_owned();
        let (err_events, _) = receive(
            &mut requests,
            &json!({"type": "rpc_error", "payload": {"requestId": req3, "error": "CUA disabled"}}),
        );
        assert!(matches!(
            err_events.as_slice(),
            [DaemonEvent::CuaStatus { watch: 3, result: Err(reason) }] if reason.contains("CUA disabled")
        ));
    }

    #[test]
    fn manager_watch_tracks_subscription_events_and_errors() {
        let mut requests = Requests::default();
        let msg: Value = serde_json::from_str(&requests.watch_manager(Some(1))[0]).unwrap();
        assert_eq!(msg["message"]["pluginId"], crate::manager::PLUGIN);
        assert_eq!(msg["message"]["method"], "manager.ui.actions.watch");
        let req1 = msg["message"]["requestId"].as_str().unwrap().to_owned();

        let msg2: Value = serde_json::from_str(&requests.watch_manager(Some(2))[0]).unwrap();
        let req2 = msg2["message"]["requestId"].as_str().unwrap().to_owned();

        let (_, release) = receive(
            &mut requests,
            &json!({"type": "plugin.rpc.subscribe.response", "payload": {"requestId": req1, "subscriptionId": "old-mgr"}}),
        );
        assert!(release[0].contains("old-mgr"));

        assert!(
            receive(
                &mut requests,
                &json!({"type": "plugin.rpc.subscribe.response", "payload": {"requestId": req2, "subscriptionId": "cur-mgr"}}),
            )
            .1
            .is_empty()
        );
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "plugin.rpc.event",
                "payload": {
                    "subscriptionId": "cur-mgr",
                    "event": { "type": "action", "action": { "id": "a1", "kind": "open_settings", "payload": { "section": "plugins" } } }
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::ManagerEvent { watch: 2, result: Ok(val) }]
                if val["type"] == "action" && val["action"]["kind"] == "open_settings"
        ));

        assert!(requests.watch_manager(None)[0].contains("cur-mgr"));

        let req3 = serde_json::from_str::<Value>(&requests.watch_manager(Some(3))[0]).unwrap()
            ["message"]["requestId"]
            .as_str()
            .unwrap()
            .to_owned();
        let (err_events, _) = receive(
            &mut requests,
            &json!({"type": "rpc_error", "payload": {"requestId": req3, "error": "Manager disabled"}}),
        );
        assert!(matches!(
            err_events.as_slice(),
            [DaemonEvent::ManagerEvent { watch: 3, result: Err(reason) }] if reason.contains("Manager disabled")
        ));
    }

    #[test]
    fn plugin_rpc_tracks_usage_refresh_and_failures() {
        let mut requests = Requests::default();
        requests.plugin_rpcs.insert(
            "prpc-bg".into(),
            PluginRpcRequest {
                plugin_id: "paseo-subscriptions".into(),
                method: "subscriptions.state".into(),
                refresh_usage: false,
            },
        );
        requests.plugin_rpcs.insert(
            "prpc-refresh".into(),
            PluginRpcRequest {
                plugin_id: "paseo-subscriptions".into(),
                method: "subscriptions.state".into(),
                refresh_usage: true,
            },
        );
        requests.plugin_rpcs.insert(
            "prpc-fail".into(),
            PluginRpcRequest {
                plugin_id: "paseo-subscriptions".into(),
                method: "subscriptions.state".into(),
                refresh_usage: true,
            },
        );

        let (bg_events, _) = receive(
            &mut requests,
            &json!({
                "type": "plugin.rpc.invoke.response",
                "payload": { "requestId": "prpc-bg", "output": { "accounts": [] } }
            }),
        );
        assert!(matches!(
            bg_events.as_slice(),
            [DaemonEvent::PluginRpcResponse {
                plugin_id,
                method,
                refresh_usage: false,
                ..
            }] if plugin_id == "paseo-subscriptions" && method == "subscriptions.state"
        ));

        let (refresh_events, _) = receive(
            &mut requests,
            &json!({
                "type": "plugin.rpc.invoke.response",
                "payload": { "requestId": "prpc-refresh", "output": { "accounts": [] } }
            }),
        );
        assert!(matches!(
            refresh_events.as_slice(),
            [DaemonEvent::PluginRpcResponse {
                plugin_id,
                method,
                refresh_usage: true,
                ..
            }] if plugin_id == "paseo-subscriptions" && method == "subscriptions.state"
        ));

        let (fail_events, _) = receive(
            &mut requests,
            &json!({
                "type": "rpc_error",
                "payload": { "requestId": "prpc-fail", "error": "upstream timed out" }
            }),
        );
        assert!(matches!(
            fail_events.as_slice(),
            [DaemonEvent::PluginRpcFailed {
                plugin_id,
                method,
                refresh_usage: true,
                reason,
            }] if plugin_id == "paseo-subscriptions"
                && method == "subscriptions.state"
                && reason == "upstream timed out"
        ));
        assert!(requests.plugin_rpcs.is_empty());
    }

    #[test]
    fn hello_challenge_answers_with_valid_ed25519_proof_and_rejects_mismatched_pinned_key() {
        let mut requests = Requests::default();
        requests.pinned_daemon_public_key_b64 = Some("expectedKeyB64==".into());

        // Matching pinned key -> returns hello.proof frame.
        let (tx, rx) = unbounded();
        let ctx = egui::Context::default();
        let replies = handle_inbound_value(
            &json!({
                "type": "hello.challenge",
                "nonce": "nonce-abc",
                "daemonPublicKeyB64": "expectedKeyB64==",
                "serverId": "srv_1",
            }),
            &tx,
            &ctx,
            &mut requests,
        )
        .expect("challenge should produce hello.proof");
        assert_eq!(replies.len(), 1);
        let proof: Value = serde_json::from_str(&replies[0]).unwrap();
        assert_eq!(proof["type"], "hello.proof");
        assert_eq!(proof["alg"], "ed25519");
        assert!(proof["signatureB64"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(rx.try_recv().is_err());

        // Mismatched pinned key -> refuses to sign and emits Disconnected.
        let replies_bad = handle_inbound_value(
            &json!({
                "type": "hello.challenge",
                "nonce": "nonce-abc",
                "daemonPublicKeyB64": "attackerKeyB64==",
                "serverId": "srv_1",
            }),
            &tx,
            &ctx,
            &mut requests,
        );
        assert!(replies_bad.is_none());
        let ev = rx.try_recv().expect("should emit disconnect on key mismatch");
        assert!(matches!(ev, DaemonEvent::Disconnected { .. }));
    }

    #[test]
    fn agent_control_responses_and_offline_refusal_emit_answered_events() {
        let mut requests = Requests::default();
        requests.control_requests.insert("model-ctrl-1".into());
        requests.control_requests.insert("mode-ctrl-2".into());

        let (tx, rx) = unbounded();
        let ctx = egui::Context::default();

        handle_inbound_session_value(
            "set_agent_model_response",
            &json!({
                "requestId": "model-ctrl-1",
                "accepted": false,
                "error": "ACP setSessionConfigOption timed out"
            }),
            &tx,
            &ctx,
            &mut requests,
        );
        let ev = rx.try_recv().expect("should emit AgentControlAnswered");
        assert!(matches!(
            ev,
            DaemonEvent::AgentControlAnswered {
                ref request_id,
                error: Some(ref err),
                notice: None,
            } if request_id == "model-ctrl-1" && err.contains("timed out")
        ));

        handle_inbound_session_value(
            "rpc_error",
            &json!({
                "requestId": "mode-ctrl-2",
                "error": "Agent not found"
            }),
            &tx,
            &ctx,
            &mut requests,
        );
        let ev2 = rx.try_recv().expect("should emit AgentControlAnswered on rpc_error");
        assert!(matches!(
            ev2,
            DaemonEvent::AgentControlAnswered {
                ref request_id,
                error: Some(ref err),
                notice: None,
            } if request_id == "mode-ctrl-2" && err == "Agent not found"
        ));

        let offline = command_error(
            UiCommand::SetModel {
                request_id: "model-ctrl-3".into(),
                agent_id: "a1".into(),
                model_id: Some("m2".into()),
                expected_provider: None,
            },
            NOT_CONNECTED,
        );
        assert!(matches!(
            offline,
            Some(DaemonEvent::AgentControlAnswered {
                ref request_id,
                error: Some(_),
                notice: None,
            }) if request_id == "model-ctrl-3"
        ));
    }

    #[test]
    fn subscribe_terminal_response_emits_terminal_resumed_and_detects_roaming_stalls() {
        let mut requests = Requests::default();
        requests.observed.push(TerminalObservation {
            slot: TerminalSlot::Main,
            terminal_id: "t-roam".into(),
            request_id: "req-roam".into(),
            generation: 42,
            subscription: None,
        });
        let (events, _) = receive(
            &mut requests,
            &json!({
                "type": "subscribe_terminal_response",
                "payload": {
                    "requestId": "req-roam",
                    "terminalId": "t-roam",
                    "slot": 2,
                    "subscriptionId": "sub-2",
                    "error": null,
                    "resumed": true,
                    "streamEpoch": "ep-42",
                    "streamOffset": 1234
                }
            }),
        );
        assert!(matches!(
            events.as_slice(),
            [DaemonEvent::TerminalResumed {
                generation: 42,
                stream_epoch: Some(ep),
                stream_offset: Some(1234),
            }] if ep == "ep-42"
        ));
        assert_eq!(requests.terminal_in(2), Some(42));

        // Sleep/wake detection: wall-clock jump vs monotonic clock and large monotonic tick gap.
        let t0 = Instant::now();
        assert!(!detect_sleep_wake_jump(t0, t0 + Duration::from_secs(1), 10_000, 11_000));
        assert!(detect_sleep_wake_jump(t0, t0 + Duration::from_secs(1), 10_000, 20_000));
        assert!(detect_sleep_wake_jump(t0, t0 + Duration::from_secs(6), 10_000, 16_000));

        // Stall detection: inactive before first pong; triggers after STALE_PEER_TIMEOUT or wake probe expiry.
        assert_eq!(detect_connection_stall(false, t0, None, t0 + Duration::from_secs(20)), None);
        assert_eq!(detect_connection_stall(true, t0, None, t0 + Duration::from_secs(5)), None);
        assert!(detect_connection_stall(true, t0, None, t0 + Duration::from_secs(6)).is_some());

        let wake_at = t0 + Duration::from_secs(2);
        let deadline = wake_at + WAKE_PROBE_TIMEOUT;
        assert_eq!(detect_connection_stall(true, t0, Some((wake_at, deadline)), wake_at + Duration::from_secs(1)), None);
        assert!(detect_connection_stall(true, t0, Some((wake_at, deadline)), deadline).is_some());
        // Fresh inbound frame after wake clears stall.
        assert_eq!(
            detect_connection_stall(true, wake_at + Duration::from_millis(200), Some((wake_at, deadline)), deadline),
            None
        );
    }

    #[test]
    fn host_switch_never_resends_unanswered_messages_and_server_info_verifies_server_id() {
        let mut requests = Requests::default();
        requests.connected_server_id = Some("srv-a".into());
        requests.messages.push(UnansweredMessage {
            request_id: "send-1".into(),
            client_message_id: "msg-1".into(),
            payload: r#"{"type":"send_message"}"#.into(),
            is_switch: false,
            server_id: Some("srv-a".into()),
        });

        // Switching to a different URL must clear pending messages immediately.
        requests.reset_for_host_switch(true);
        assert!(requests.messages.is_empty());
        assert_eq!(requests.connected_server_id, None);

        // Even if URL did not change, connecting to a DIFFERENT server_id must fail the message
        // rather than resending it to the wrong daemon.
        requests.messages.push(UnansweredMessage {
            request_id: "send-2".into(),
            client_message_id: "msg-2".into(),
            payload: r#"{"type":"send_message","id":"2"}"#.into(),
            is_switch: false,
            server_id: Some("srv-a".into()),
        });
        let (events_b, follow_b) = receive(
            &mut requests,
            &json!({
                "type": "status",
                "payload": { "status": "server_info", "serverId": "srv-b", "hostname": "host-b" }
            }),
        );
        assert!(requests.messages.is_empty());
        assert!(
            !follow_b.iter().any(|m| m.contains("send_message")),
            "different server_id must not receive Host A's message"
        );
        assert!(events_b.iter().any(|e| matches!(
            e,
            DaemonEvent::MessageAnswered { client_message_id, error: Some(_), .. }
                if client_message_id == "msg-2"
        )));

        // Reconnecting to the SAME server_id resends AFTER server_info confirms identity.
        requests.messages.push(UnansweredMessage {
            request_id: "send-3".into(),
            client_message_id: "msg-3".into(),
            payload: r#"{"type":"send_message","id":"3"}"#.into(),
            is_switch: false,
            server_id: Some("srv-b".into()),
        });
        let (_events_same, follow_same) = receive(
            &mut requests,
            &json!({
                "type": "status",
                "payload": { "status": "server_info", "serverId": "srv-b", "hostname": "host-b" }
            }),
        );
        assert!(
            follow_same.iter().any(|m| m.contains(r#""id":"3""#)),
            "same server_id must resend deduplicated message after server_info"
        );
    }

    #[test]
    fn delta_resume_emits_session_resumed_and_forced_refresh_fetches_full_lists() {
        let mut requests = Requests::default();
        requests.had_agents_snapshot = true;
        requests.had_workspaces_snapshot = true;

        let (events_resumed, follow_resumed) = receive(
            &mut requests,
            &json!({
                "type": "status",
                "payload": {
                    "status": "server_info",
                    "serverId": "srv-1",
                    "resume": { "resumed": true, "epoch": "e1", "seq": 10 }
                }
            }),
        );
        assert!(
            events_resumed.iter().any(|e| matches!(e, DaemonEvent::SessionResumed)),
            "delta-resume must emit SessionResumed so Spydr and BugReports unblock"
        );
        assert!(!follow_resumed.iter().any(|m| m.contains("fetch_agents_request")));

        // When a tracked mutation dropped on disconnect, reconnect must override delta-resume
        // and fetch full workspaces + agents snapshots.
        requests.needs_full_refresh_on_reconnect = true;
        let (_events_full, follow_full) = receive(
            &mut requests,
            &json!({
                "type": "status",
                "payload": {
                    "status": "server_info",
                    "serverId": "srv-1",
                    "resume": { "resumed": true, "epoch": "e1", "seq": 11 }
                }
            }),
        );
        assert!(!requests.needs_full_refresh_on_reconnect);
        assert!(follow_full.iter().any(|m| m.contains("fetch_workspaces_request")));
        assert!(follow_full.iter().any(|m| m.contains("fetch_agents_request")));
    }

    #[test]
    fn permission_pin_cancel_and_config_errors_emit_dedicated_rollback_events() {
        let mut requests = Requests::default();
        requests.permission_responses.insert("perm-1".into(), "a1".into());
        requests.workspace_pins.insert("pin-1".into(), ("ws-1".into(), true));
        requests.cancels.insert("cancel-1".into(), "a2".into());
        requests.daemon_config_sets.insert("dcfgset-1".into());

        let (ev1, _) = receive(
            &mut requests,
            &json!({ "type": "rpc_error", "payload": { "requestId": "perm-1", "error": "denied" } }),
        );
        assert!(matches!(
            ev1.as_slice(),
            [DaemonEvent::PermissionRespondFailed { agent_id, request_id, .. }]
                if agent_id == "a1" && request_id == "perm-1"
        ));

        let (ev2, _) = receive(
            &mut requests,
            &json!({ "type": "rpc_error", "payload": { "requestId": "pin-1", "error": "boom" } }),
        );
        assert!(matches!(
            ev2.as_slice(),
            [DaemonEvent::WorkspacePinFailed { workspace_id, pinned: true, .. }]
                if workspace_id == "ws-1"
        ));

        let (ev3, _) = receive(
            &mut requests,
            &json!({ "type": "cancel_agent_response", "payload": { "requestId": "cancel-1", "accepted": false, "error": "busy" } }),
        );
        assert!(matches!(
            ev3.as_slice(),
            [DaemonEvent::CancelAgentFailed { agent_id, .. }] if agent_id == "a2"
        ));

        let (ev4, follow4) = receive(
            &mut requests,
            &json!({ "type": "rpc_error", "payload": { "requestId": "dcfgset-1", "error": "invalid" } }),
        );
        assert!(matches!(
            ev4.as_slice(),
            [DaemonEvent::DaemonConfigSaveFailed { .. }]
        ));
        assert!(follow4.iter().any(|m| m.contains("get_daemon_config_request")));
    }
}
