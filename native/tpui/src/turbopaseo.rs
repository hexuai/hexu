//! Rust client codec for Turbopaseo Binary Wire Protocol v3 (TP3) and v1 (TP1).
//!
//! Bit-exact counterpart to `paseo/packages/protocol/src/turbopaseo.ts`.
//! Decodes typed S2C binary super-frames directly into protocol structs or compact
//! slot-addressed in-place deltas without intermediate `serde_json::Value` DOM trees,
//! and encodes C2S requests into compact interned/batched/compressed binary frames.

#![allow(dead_code)]

use crate::protocol::{
    AgentMetric, AgentMode, AgentPermissionRequest, AgentRuntimeInfo, AgentSnapshot, AgentUsage,
    BackgroundWorkItem, BackgroundWorkSummary, Checkout, FileEntry, ForgeRuntime, McpTool,
    ProjectDescriptor, ProjectPlacement, PullRequest, PullRequestCheck, TimelineCursor,
    TimelineEntryPayload, TimelineItem, TodoItem, ToolCallDetail, ToolInput, WorkspaceDescriptor,
    WorkspaceDiffStat, format_readable_value,
};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use serde::Deserialize;
use serde_json::{Map, Number, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Active wire transport identifier reported to the telemetry HUD.
pub const TP_TRANSPORT_WS: u8 = 0;
pub const TP_TRANSPORT_UNIX: u8 = 1;
pub const TP_TRANSPORT_SHM: u8 = 2;
pub const TP_TRANSPORT_WT: u8 = 3;

/// Lock-free live wire telemetry sampled by the performance HUD.
#[derive(Clone, Copy, Debug, Default)]
pub struct WireTelemetrySnapshot {
    pub tp1_active: bool,
    pub protocol_version: u8,
    pub transport_kind: u8,
    pub rx_wire_bytes: u64,
    pub rx_uncompressed_bytes: u64,
    pub tx_wire_bytes: u64,
    pub rx_frames: u64,
    pub tx_frames: u64,
    pub rx_messages: u64,
    pub rx_decode_ns: u64,
}

static TELEM_TP1: AtomicBool = AtomicBool::new(false);
static TELEM_VERSION: AtomicU8 = AtomicU8::new(0);
static TELEM_TRANSPORT: AtomicU8 = AtomicU8::new(TP_TRANSPORT_WS);
static TELEM_RX_BYTES: AtomicU64 = AtomicU64::new(0);
static TELEM_RX_UNCOMP_BYTES: AtomicU64 = AtomicU64::new(0);
static TELEM_TX_BYTES: AtomicU64 = AtomicU64::new(0);
static TELEM_RX_FRAMES: AtomicU64 = AtomicU64::new(0);
static TELEM_TX_FRAMES: AtomicU64 = AtomicU64::new(0);
static TELEM_RX_MSGS: AtomicU64 = AtomicU64::new(0);
static TELEM_RX_DECODE_NS: AtomicU64 = AtomicU64::new(0);

pub fn wire_telemetry_reset() {
    TELEM_TP1.store(false, Ordering::Relaxed);
    TELEM_VERSION.store(0, Ordering::Relaxed);
    TELEM_TRANSPORT.store(TP_TRANSPORT_WS, Ordering::Relaxed);
    TELEM_RX_BYTES.store(0, Ordering::Relaxed);
    TELEM_RX_UNCOMP_BYTES.store(0, Ordering::Relaxed);
    TELEM_TX_BYTES.store(0, Ordering::Relaxed);
    TELEM_RX_FRAMES.store(0, Ordering::Relaxed);
    TELEM_TX_FRAMES.store(0, Ordering::Relaxed);
    TELEM_RX_MSGS.store(0, Ordering::Relaxed);
    TELEM_RX_DECODE_NS.store(0, Ordering::Relaxed);
}

pub fn wire_telemetry_set_transport(kind: u8) {
    TELEM_TRANSPORT.store(kind, Ordering::Relaxed);
}

#[inline]
pub fn wire_telemetry_record_uncompressed(bytes: usize) {
    TELEM_RX_UNCOMP_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
}

pub fn wire_telemetry_set_tp1(active: bool) {
    TELEM_TP1.store(active, Ordering::Relaxed);
    if active && TELEM_VERSION.load(Ordering::Relaxed) == 0 {
        TELEM_VERSION.store(TURBOPASEO_PROTOCOL_VERSION_V1, Ordering::Relaxed);
    } else if !active {
        TELEM_VERSION.store(0, Ordering::Relaxed);
    }
}

pub fn wire_telemetry_set_version(version: u8) {
    TELEM_VERSION.store(version, Ordering::Relaxed);
    TELEM_TP1.store(version > 0, Ordering::Relaxed);
}

#[inline]
pub fn wire_telemetry_record_tx(bytes: usize) {
    TELEM_TX_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    TELEM_TX_FRAMES.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn wire_telemetry_record_rx(bytes: usize) {
    TELEM_RX_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    TELEM_RX_FRAMES.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn wire_telemetry_record_decode(messages: usize, elapsed_ns: u64) {
    TELEM_RX_MSGS.fetch_add(messages as u64, Ordering::Relaxed);
    TELEM_RX_DECODE_NS.fetch_add(elapsed_ns, Ordering::Relaxed);
}

pub fn wire_telemetry_snapshot() -> WireTelemetrySnapshot {
    let protocol_version = TELEM_VERSION.load(Ordering::Relaxed);
    WireTelemetrySnapshot {
        tp1_active: TELEM_TP1.load(Ordering::Relaxed) || protocol_version > 0,
        protocol_version,
        transport_kind: TELEM_TRANSPORT.load(Ordering::Relaxed),
        rx_wire_bytes: TELEM_RX_BYTES.load(Ordering::Relaxed),
        rx_uncompressed_bytes: TELEM_RX_UNCOMP_BYTES.load(Ordering::Relaxed),
        tx_wire_bytes: TELEM_TX_BYTES.load(Ordering::Relaxed),
        rx_frames: TELEM_RX_FRAMES.load(Ordering::Relaxed),
        tx_frames: TELEM_TX_FRAMES.load(Ordering::Relaxed),
        rx_messages: TELEM_RX_MSGS.load(Ordering::Relaxed),
        rx_decode_ns: TELEM_RX_DECODE_NS.load(Ordering::Relaxed),
    }
}

pub const TURBOPASEO_PROTOCOL_VERSION_V1: u8 = 1;
pub const TURBOPASEO_PROTOCOL_VERSION: u8 = 3;
pub const TP_MAGIC: u8 = 0x54;
const TP_COMP_NONE: u8 = 0x00;
const TP_COMP_DEFLATE_RAW: u8 = 0x01;
const TP_COMP_LZ4: u8 = 0x02;
const TP_COMP_DEFLATE_DICT: u8 = 0x03;
const TP_COMP_MASK: u8 = 0x03;
const TP_FLAG_BATCH: u8 = 0x04;
const TP_FLAG_V3: u8 = 0x08;
const TP_FLAG_STREAM_DICT: u8 = 0x10;
const TP_FLAG_STATELESS_INTERN: u8 = 0x20;
const TP_FLAG_ZSTD: u8 = 0x40;
const TP_MIN_COMPRESS_BYTES: usize = 128;
const TP_LZ4_MAX_BYTES: usize = 65536;
const TP3_MIN_COMPRESS_BYTES: usize = 1536;
const TP3_STREAM_LZ4_MIN_BYTES: usize = 320;
const TP3_STREAM_HIST_MIN_BYTES: usize = 48;
const TP3_LZ4_MAX_BYTES: usize = 262144;
const TP3_STREAM_DICT_WINDOW: usize = 65536;
const TP_MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;
const MAX_ENTITY_SLOTS: usize = 65535;

/// Shared preset dictionary pre-seeded at the start of every TP3 rolling LZ4 history window.
/// Byte-for-byte identical to `TP3_STATIC_DICT_STR` in `turbopaseo.ts`.
const TP3_STATIC_DICT: &[u8] = concat!(
    "https://github.com/pull/main/feature/origin/worktree/workspace/project/session/",
    "claude-opus-4-6claude-sonnet-4-6gpt-5.4codex-miniantigravityopencode",
    "assistant_messageuser_messagereasoningtool_callpermission_requestedpermission_resolved",
    "runningidlewaitingcompletedfailedpendingarchivedcancelledaborted",
    "MERGEABLECONFLICTINGUNKNOWNAPPROVEDCHANGES_REQUESTEDSUCCESSFAILURE",
    "Default permissionsPlan modeFull accesscontextWindowUsedTokenscontextWindowMaxTokens",
    "src/lib.rssrc/main.rssrc/index.tspackage.jsonCargo.tomlCargo.lockREADME.md",
    "pub fn impl struct enum trait match Result Option Vec String Arc Box async await",
    "export function interface const return import from type Record unknown Uint8Array",
    "diff --git a/ b/index --- a/+++ b/@@ -+,+ @@\r\n\x1b[0m\x1b[32m\x1b[31m\x1b[33m\x1b[1m",
    "test result: ok. passed; 0 failed; cargo test bun test tsc --noEmit git status"
)
.as_bytes();

/// Negotiate supported Turbopaseo binary wire protocol version (`0`, `1`, or `3`).
#[inline]
pub const fn negotiate_protocol_version(server_advertised: u8) -> u8 {
    if server_advertised >= TURBOPASEO_PROTOCOL_VERSION {
        TURBOPASEO_PROTOCOL_VERSION
    } else if server_advertised >= TURBOPASEO_PROTOCOL_VERSION_V1 {
        TURBOPASEO_PROTOCOL_VERSION_V1
    } else {
        0
    }
}

const INTERN_DYNAMIC_START: usize = 128;
const INTERN_TABLE_SIZE: usize = 4096;
const INTERN_MIN_BYTES: usize = 2;
const INTERN_MAX_BYTES: usize = 256;
/// Interned bytes that the decoder may hold before it drops those of evicted strings.
const INTERN_ARENA_COMPACT_BYTES: usize = 2 * 1024 * 1024;

const COMPACT_STATUS: [&str; 14] = [
    "idle",
    "running",
    "waiting",
    "done",
    "error",
    "completed",
    "pending",
    "failed",
    "in_progress",
    "active",
    "initializing",
    "closed",
    "needs_input",
    "attention",
];

pub mod s2c {
    pub const PONG: u8 = 0x02;
    pub const AGENT_STREAM_TEXT: u8 = 0x03;
    pub const AGENT_STREAM_ITEM: u8 = 0x04;
    pub const AGENT_UPSERT: u8 = 0x05;
    pub const AGENT_REMOVE: u8 = 0x06;
    pub const WORKSPACE_UPSERT: u8 = 0x07;
    pub const WORKSPACE_REMOVE: u8 = 0x08;
    pub const FETCH_AGENTS_RESP: u8 = 0x09;
    pub const FETCH_WORKSPACES_RESP: u8 = 0x0a;
    pub const FETCH_TIMELINE_RESP: u8 = 0x0b;
    pub const FILE_EXPLORER_RESP: u8 = 0x0c;
    pub const PROJECTS_LIST: u8 = 0x0d;
    pub const SEND_MSG_RESP: u8 = 0x0e;
    pub const SUBSCRIPTION_RESP: u8 = 0x0f;
    pub const TIMELINE_INVALIDATE: u8 = 0x10;
    pub const RPC_ERROR: u8 = 0x11;
    pub const BACKGROUND_WORK: u8 = 0x12;
    pub const GENERIC_SESSION: u8 = 0x1e;
    pub const GENERIC_TOP: u8 = 0x1f;
    // TP3 hot-path opcodes
    pub const AGENT_STREAM_RUN: u8 = 0x20;
    pub const AGENT_FAST_DELTA: u8 = 0x21;
    pub const WORKSPACE_FAST_DELTA: u8 = 0x22;
    pub const TERMINAL_OUTPUT: u8 = 0x23;
    pub const RAW_BINARY: u8 = 0x24;
    pub const TURN_COMPLETED: u8 = 0x25;
    pub const JOURNAL_SYNC: u8 = 0x26;
    pub const DIFF_CHUNK: u8 = 0x27;
    pub const QUEUE_UPDATE: u8 = 0x28;
    pub const FS_FILE_UPDATE: u8 = 0x29;
}

pub mod c2s {
    pub const PING: u8 = 0x02;
    pub const HEARTBEAT: u8 = 0x03;
    pub const SEND_MESSAGE: u8 = 0x04;
    pub const FETCH_TIMELINE: u8 = 0x05;
    pub const SUBSCRIBE_TIMELINE: u8 = 0x06;
    pub const FETCH_AGENTS: u8 = 0x07;
    pub const FETCH_WORKSPACES: u8 = 0x08;
    pub const SIMPLE_REQ: u8 = 0x09;
    pub const RELEASE_SUB: u8 = 0x0a;
    pub const SET_EVENT_SUBS: u8 = 0x0b;
    pub const FILE_EXPLORER: u8 = 0x0c;
    pub const AGENT_ACTION: u8 = 0x0d;
    pub const TERMINAL_INPUT: u8 = 0x0e;
    pub const GENERIC: u8 = 0x1e;
    // TP3 hot-path opcodes
    pub const PING_HEARTBEAT: u8 = 0x20;
    pub const TERMINAL_RESIZE: u8 = 0x21;
    pub const SET_AGENT_OPT: u8 = 0x22;
    pub const WORKSPACE_ACTION: u8 = 0x23;
}

pub mod simple_req {
    pub const PROJECT_LIST: u8 = 0;
    pub const GET_PROVIDERS_SNAPSHOT: u8 = 1;
    pub const DAEMON_GET_STATUS: u8 = 2;
    pub const GET_DAEMON_CONFIG: u8 = 3;
    pub const PLUGIN_LIST: u8 = 4;
    pub const PLUGIN_CATALOG_GET: u8 = 5;
    pub const SCHEDULE_LIST: u8 = 6;
}

pub mod agent_action {
    pub const CLEAR_ATTENTION: u8 = 0;
    pub const CANCEL: u8 = 1;
    pub const ARCHIVE: u8 = 2;
    pub const DELETE: u8 = 3;
    pub const RELOAD: u8 = 4;
}

const STATIC_INTERN: [&str; 96] = [
    // 0..7 providers
    "claude",
    "codex",
    "opencode",
    "cursor",
    "pi",
    "gemini",
    "copilot",
    "unknown",
    // 8..19 statuses
    "idle",
    "running",
    "waiting",
    "done",
    "error",
    "completed",
    "pending",
    "failed",
    "in_progress",
    "active",
    "initializing",
    "closed",
    // 20..29 kinds & directions
    "worktree",
    "local",
    "git",
    "file",
    "directory",
    "upsert",
    "remove",
    "tail",
    "before",
    "after",
    // 30..45 tool names
    "Bash",
    "Read",
    "Edit",
    "Write",
    "Glob",
    "Grep",
    "WebFetch",
    "WebSearch",
    "Task",
    "TodoWrite",
    "Agent",
    "MultiEdit",
    "NotebookEdit",
    "LS",
    "KillShell",
    "BashOutput",
    // 46..57 detail & timeline kinds
    "shell",
    "read",
    "edit",
    "write",
    "search",
    "work",
    "user_message",
    "assistant_message",
    "reasoning",
    "tool_call",
    "notification",
    "compaction",
    // 58..71 protocol & forge terms
    "provider_switch",
    "plugin",
    "todo",
    "timeline",
    "queue",
    "steer",
    "canonical",
    "open",
    "merged",
    "github",
    "gitlab",
    "gitea",
    "SUCCESS",
    "FAILURE",
    // 72..87 checks, permissions, logs, common keys
    "PENDING",
    "APPROVED",
    "CHANGES_REQUESTED",
    "MERGEABLE",
    "CONFLICTING",
    "permission_requested",
    "permission_resolved",
    "allow",
    "deny",
    "allow_once",
    "allow_always",
    "info",
    "warn",
    "type",
    "id",
    "status",
    // 88..95 common keys
    "name",
    "path",
    "cwd",
    "text",
    "error",
    "message",
    "requestId",
    "subscriptionId",
];

fn static_intern_map() -> &'static HashMap<&'static str, u16> {
    static MAP: OnceLock<HashMap<&'static str, u16>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = HashMap::with_capacity(STATIC_INTERN.len());
        for (i, &s) in STATIC_INTERN.iter().enumerate() {
            map.entry(s).or_insert(i as u16);
        }
        map
    })
}

/// Compact timestamp representation that avoids eager calendar formatting and
/// heap allocation on hot streaming and delta paths, while formatting to exact
/// ISO-8601 strings on demand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TpTimestamp {
    Empty,
    EpochMs(i64),
    EpochSec(i64),
    Text(Arc<str>),
}

impl TpTimestamp {
    #[inline]
    pub fn to_iso_string(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::EpochMs(ms) => format_iso_ms(*ms),
            Self::EpochSec(sec) => format_iso_sec(*sec),
            Self::Text(s) => s.as_ref().to_owned(),
        }
    }
}

/// Fast inline delta for the common `agent_update` fields (`status`, `updated_at`,
/// `last_usage`, `waiting_on`, `requires_attention`, `session_metrics`), avoiding heap `Box<AgentDelta>`.
#[derive(Clone, Debug, Default)]
pub struct AgentFastDelta {
    pub id: Arc<str>,
    pub is_status: bool,
    pub updated_at: Option<TpTimestamp>,
    pub status: Option<Arc<str>>,
    pub last_usage: Option<Box<AgentUsage>>,
    pub waiting_on: Option<usize>,
    pub requires_attention: Option<bool>,
    pub session_metrics: Option<Vec<AgentMetric>>,
}

impl AgentFastDelta {
    #[inline]
    pub fn apply_to(self, agent: &mut AgentSnapshot) {
        if let Some(ts) = self.updated_at {
            agent.updated_at = Some(ts.to_iso_string());
        }
        if let Some(st) = self.status {
            agent.status.clear();
            agent.status.push_str(&st);
        }
        if let Some(u) = self.last_usage {
            agent.last_usage = Some(*u);
        }
        if let Some(w) = self.waiting_on {
            agent.waiting_on = Some(w);
        }
        if let Some(att) = self.requires_attention {
            agent.requires_attention = Some(att);
        }
        if let Some(metrics) = self.session_metrics {
            agent.session_metrics = metrics;
        }
    }

    pub fn into_snapshot(self) -> AgentSnapshot {
        let mut snap = AgentSnapshot { id: self.id.as_ref().to_owned(), ..Default::default() };
        self.apply_to(&mut snap);
        snap
    }
}

/// Fast inline delta for the common `workspace_update` fields (`status`, `updated_at`,
/// `activity_at`, `diff_stat`), avoiding heap `Box<WorkspaceDelta>`.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceFastDelta {
    pub id: Arc<str>,
    pub status: Option<Arc<str>>,
    pub activity_at: Option<TpTimestamp>,
    pub updated_at: Option<TpTimestamp>,
    pub diff_stat: Option<WorkspaceDiffStat>,
}

impl WorkspaceFastDelta {
    #[inline]
    pub fn apply_to(self, ws: &mut WorkspaceDescriptor) {
        if let Some(st) = self.status {
            ws.status.clear();
            ws.status.push_str(&st);
        }
        if let Some(ts) = self.activity_at {
            ws.activity_at = Some(ts.to_iso_string());
        }
        if let Some(ts) = self.updated_at {
            ws.updated_at = Some(ts.to_iso_string());
        }
        if let Some(ds) = self.diff_stat {
            ws.diff_stat = Some(ds);
        }
    }

    pub fn into_descriptor(self) -> WorkspaceDescriptor {
        let mut ws = WorkspaceDescriptor { id: self.id.as_ref().to_owned(), ..Default::default() };
        self.apply_to(&mut ws);
        ws
    }
}

/// Bitmasks eligible for the zero-Box inline fast delta paths.
const AGENT_FAST_DELTA_MASK: u64 = (1 << 7) | (1 << 9) | (1 << 11) | (1 << 17) | (1 << 21);
const WORKSPACE_FAST_DELTA_MASK: u64 = (1 << 14) | (1 << 15) | (1 << 17) | (1 << 19);

/// Sparse in-place delta for an existing `AgentSnapshot`.
/// Only fields present in `changed` are populated; fields in `cleared` are reset.
#[derive(Clone, Debug, Default)]
pub struct AgentDelta {
    pub id: String,
    pub changed: u64,
    pub cleared: u64,
    pub is_status: bool,
    pub project: Option<ProjectPlacement>,
    pub provider: Option<String>,
    pub cwd: Option<String>,
    pub workspace_id: Option<String>,
    pub model: Option<String>,
    pub thinking_option_id: Option<String>,
    pub effective_thinking_option_id: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub last_user_message_at: Option<String>,
    pub status: Option<String>,
    pub background_work: Option<BackgroundWorkSummary>,
    pub waiting_on: Option<usize>,
    pub current_mode_id: Option<String>,
    pub available_modes: Option<Vec<AgentMode>>,
    pub pending_permissions: Option<Vec<AgentPermissionRequest>>,
    pub persistence: Option<Value>,
    pub runtime_info: Option<AgentRuntimeInfo>,
    pub last_usage: Option<AgentUsage>,
    pub last_error: Option<String>,
    pub title: Option<String>,
    pub labels: Option<BTreeMap<String, String>>,
    pub requires_attention: Option<bool>,
    pub attention_reason: Option<String>,
    pub archived_at: Option<String>,
    pub background: Option<bool>,
    pub metadata: Option<BTreeMap<String, Value>>,
    pub session_metrics: Option<Vec<AgentMetric>>,
}

impl AgentDelta {
    pub fn apply_to(self, agent: &mut AgentSnapshot) {
        let cleared = self.cleared;
        if cleared != 0 {
            if cleared & (1 << 0) != 0 { agent.provider.clear(); }
            if cleared & (1 << 1) != 0 { agent.cwd.clear(); }
            if cleared & (1 << 2) != 0 { agent.workspace_id = None; }
            if cleared & (1 << 3) != 0 { agent.model = None; }
            if cleared & (1 << 4) != 0 { agent.thinking_option_id = None; }
            if cleared & (1 << 5) != 0 { agent.effective_thinking_option_id = None; }
            if cleared & (1 << 6) != 0 { agent.created_at = None; }
            if cleared & (1 << 7) != 0 { agent.updated_at = None; }
            if cleared & (1 << 8) != 0 { agent.last_user_message_at = None; }
            if cleared & (1 << 9) != 0 { agent.status.clear(); }
            if cleared & (1 << 10) != 0 { agent.background_work = None; }
            if cleared & (1 << 11) != 0 { agent.waiting_on = None; }
            if cleared & (1 << 12) != 0 { agent.current_mode_id = None; }
            if cleared & (1 << 13) != 0 { agent.available_modes = None; }
            if cleared & (1 << 14) != 0 { agent.pending_permissions = None; }
            if cleared & (1 << 15) != 0 { agent.persistence = None; }
            if cleared & (1 << 16) != 0 { agent.runtime_info = None; }
            if cleared & (1 << 17) != 0 { agent.last_usage = None; }
            if cleared & (1 << 18) != 0 { agent.last_error = None; }
            if cleared & (1 << 19) != 0 { agent.title = None; }
            if cleared & (1 << 20) != 0 { agent.labels = None; }
            if cleared & (1 << 21) != 0 { agent.requires_attention = None; }
            if cleared & (1 << 22) != 0 { agent.attention_reason = None; }
            if cleared & (1 << 23) != 0 { agent.archived_at = None; }
            if cleared & (1 << 24) != 0 { agent.background = None; }
            if cleared & (1 << 25) != 0 { agent.metadata.clear(); }
            if cleared & (1 << 26) != 0 { agent.session_metrics.clear(); }
        }
        if let Some(v) = self.provider { agent.provider = v; }
        if let Some(v) = self.cwd { agent.cwd = v; }
        if let Some(v) = self.workspace_id { agent.workspace_id = Some(v); }
        if let Some(v) = self.model { agent.model = Some(v); }
        if let Some(v) = self.thinking_option_id { agent.thinking_option_id = Some(v); }
        if let Some(v) = self.effective_thinking_option_id { agent.effective_thinking_option_id = Some(v); }
        if let Some(v) = self.created_at { agent.created_at = Some(v); }
        if let Some(v) = self.updated_at { agent.updated_at = Some(v); }
        if let Some(v) = self.last_user_message_at { agent.last_user_message_at = Some(v); }
        if let Some(v) = self.status { agent.status = v; }
        if let Some(v) = self.background_work { agent.background_work = Some(v); }
        if let Some(v) = self.waiting_on { agent.waiting_on = Some(v); }
        if let Some(v) = self.current_mode_id { agent.current_mode_id = Some(v); }
        if let Some(v) = self.available_modes { agent.available_modes = Some(v); }
        if let Some(v) = self.pending_permissions { agent.pending_permissions = Some(v); }
        if let Some(v) = self.persistence { agent.persistence = Some(v); }
        if let Some(v) = self.runtime_info { agent.runtime_info = Some(v); }
        if let Some(v) = self.last_usage { agent.last_usage = Some(v); }
        if let Some(v) = self.last_error { agent.last_error = Some(v); }
        if let Some(v) = self.title { agent.title = Some(v); }
        if let Some(v) = self.labels { agent.labels = Some(v); }
        if let Some(v) = self.requires_attention { agent.requires_attention = Some(v); }
        if let Some(v) = self.attention_reason { agent.attention_reason = Some(v); }
        if let Some(v) = self.archived_at { agent.archived_at = Some(v); }
        if let Some(v) = self.background { agent.background = Some(v); }
        if let Some(v) = self.metadata { agent.metadata = v; }
        if let Some(v) = self.session_metrics { agent.session_metrics = v; }
    }

    pub fn into_snapshot(self) -> AgentSnapshot {
        let mut snap = AgentSnapshot { id: self.id.clone(), ..Default::default() };
        self.apply_to(&mut snap);
        snap
    }
}

/// Sparse in-place delta for an existing `WorkspaceDescriptor`.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceDelta {
    pub id: String,
    pub changed: u64,
    pub cleared: u64,
    pub project_id: Option<String>,
    pub project_display_name: Option<String>,
    pub project_custom_name: Option<String>,
    pub project_root_path: Option<String>,
    pub workspace_directory: Option<String>,
    pub worktree_slug: Option<String>,
    pub project_kind: Option<String>,
    pub workspace_kind: Option<String>,
    pub name: Option<String>,
    pub title: Option<String>,
    pub branch: Option<String>,
    pub pinned_at: Option<String>,
    pub background: Option<bool>,
    pub archiving_at: Option<String>,
    pub status: Option<String>,
    pub activity_at: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub last_user_message_at: Option<String>,
    pub diff_stat: Option<WorkspaceDiffStat>,
    pub project: Option<ProjectPlacement>,
    pub git_runtime: Option<Value>,
    pub forge: Option<String>,
    pub github_runtime: Option<ForgeRuntime>,
}

impl WorkspaceDelta {
    pub fn apply_to(self, ws: &mut WorkspaceDescriptor) {
        let cleared = self.cleared;
        if cleared != 0 {
            if cleared & (1 << 0) != 0 { ws.project_id = None; }
            if cleared & (1 << 1) != 0 { ws.project_display_name = None; }
            if cleared & (1 << 2) != 0 { ws.project_custom_name = None; }
            if cleared & (1 << 3) != 0 { ws.project_root_path = None; }
            if cleared & (1 << 4) != 0 { ws.workspace_directory = None; }
            if cleared & (1 << 5) != 0 { ws.worktree_slug = None; }
            if cleared & (1 << 6) != 0 { ws.project_kind = None; }
            if cleared & (1 << 7) != 0 { ws.workspace_kind.clear(); }
            if cleared & (1 << 8) != 0 { ws.name.clear(); }
            if cleared & (1 << 9) != 0 { ws.title = None; }
            if cleared & (1 << 10) != 0 { ws.branch = None; }
            if cleared & (1 << 11) != 0 { ws.pinned_at = None; }
            if cleared & (1 << 12) != 0 { ws.background = None; }
            if cleared & (1 << 13) != 0 { ws.archiving_at = None; }
            if cleared & (1 << 14) != 0 { ws.status.clear(); }
            if cleared & (1 << 15) != 0 { ws.activity_at = None; }
            if cleared & (1 << 16) != 0 { ws.created_at = None; }
            if cleared & (1 << 17) != 0 { ws.updated_at = None; }
            if cleared & (1 << 18) != 0 { ws.last_user_message_at = None; }
            if cleared & (1 << 19) != 0 { ws.diff_stat = None; }
            if cleared & (1 << 20) != 0 { ws.project = None; }
            if cleared & (1 << 21) != 0 { ws.git_runtime = None; }
            if cleared & (1 << 22) != 0 { ws.forge = None; }
            if cleared & (1 << 23) != 0 { ws.github_runtime = None; }
        }
        if let Some(v) = self.project_id { ws.project_id = Some(v); }
        if let Some(v) = self.project_display_name { ws.project_display_name = Some(v); }
        if let Some(v) = self.project_custom_name { ws.project_custom_name = Some(v); }
        if let Some(v) = self.project_root_path { ws.project_root_path = Some(v); }
        if let Some(v) = self.workspace_directory { ws.workspace_directory = Some(v); }
        if let Some(v) = self.worktree_slug { ws.worktree_slug = Some(v); }
        if let Some(v) = self.project_kind { ws.project_kind = Some(v); }
        if let Some(v) = self.workspace_kind { ws.workspace_kind = v; }
        if let Some(v) = self.name { ws.name = v; }
        if let Some(v) = self.title { ws.title = Some(v); }
        if let Some(v) = self.branch { ws.branch = Some(v); }
        if let Some(v) = self.pinned_at { ws.pinned_at = Some(v); }
        if let Some(v) = self.background { ws.background = Some(v); }
        if let Some(v) = self.archiving_at { ws.archiving_at = Some(v); }
        if let Some(v) = self.status { ws.status = v; }
        if let Some(v) = self.activity_at { ws.activity_at = Some(v); }
        if let Some(v) = self.created_at { ws.created_at = Some(v); }
        if let Some(v) = self.updated_at { ws.updated_at = Some(v); }
        if let Some(v) = self.last_user_message_at { ws.last_user_message_at = Some(v); }
        if let Some(v) = self.diff_stat { ws.diff_stat = Some(v); }
        if let Some(v) = self.project { ws.project = Some(v); }
        if let Some(v) = self.git_runtime { ws.git_runtime = Some(v); }
        if let Some(v) = self.forge { ws.forge = Some(v); }
        if let Some(v) = self.github_runtime { ws.github_runtime = Some(v); }
    }

    pub fn into_descriptor(self) -> WorkspaceDescriptor {
        let mut ws = WorkspaceDescriptor { id: self.id.clone(), ..Default::default() };
        self.apply_to(&mut ws);
        ws
    }
}

#[derive(Debug)]
pub enum AgentSnapshotOrDelta {
    Full(Box<AgentSnapshot>, Option<Box<ProjectPlacement>>),
    FastDelta(AgentFastDelta),
    Delta(Box<AgentDelta>),
}

#[derive(Debug)]
pub enum WorkspaceOrDelta {
    Full(Box<WorkspaceDescriptor>),
    FastDelta(WorkspaceFastDelta),
    Delta(Box<WorkspaceDelta>),
}

#[derive(Debug)]
pub enum TpStreamEvent {
    Timeline(TimelineItem),
    PermissionRequested(AgentPermissionRequest),
    PermissionResolved(String),
    Other(Value),
}

#[derive(Debug)]
pub enum TpInboundMessage {
    Pong {
        request_id: Arc<str>,
        client_sent_at: u64,
        server_timestamp: u64,
    },
    /// Live text delta (or TP3 fused stream run) sharing unchanged metadata via `Arc<str>`.
    AgentStreamText {
        agent_id: Arc<str>,
        timestamp: TpTimestamp,
        epoch: Arc<str>,
        seq: Option<u64>,
        kind: u8,
        message_id: Option<Arc<str>>,
        client_message_id: Option<String>,
        text: String,
        turn_metrics: Vec<AgentMetric>,
    },
    AgentStream {
        agent_id: String,
        timestamp: String,
        cursor: Option<TimelineCursor>,
        event: Box<TpStreamEvent>,
        turn_metrics: Vec<AgentMetric>,
    },
    /// TP3 coalesced PTY terminal output embedded in a super-frame.
    TerminalOutput {
        slot: u8,
        data: Vec<u8>,
    },
    /// TP3 embedded Paseo binary frame (terminal control or diff stream).
    RawBinary(Vec<u8>),
    /// TP3 native `agent_stream` `turn_completed` metrics event.
    TurnCompleted {
        agent_id: Arc<str>,
        timestamp: TpTimestamp,
        turn_id: Option<String>,
        turn_metrics: Vec<AgentMetric>,
    },
    /// TP3 daemon journal checkpoint for transient reconnect delta resync.
    JournalSync(u64),
    /// TP3 native binary diff chunk payload.
    DiffChunk {
        path: String,
        hunks: Vec<u8>,
        done: bool,
    },
    /// TP3 native `agent.queue.update` payload.
    QueueUpdate(Value),
    AgentUpsert {
        agent: Box<AgentSnapshot>,
        project: Option<Box<ProjectPlacement>>,
        is_status: bool,
    },
    AgentFastDelta(AgentFastDelta),
    AgentDelta(Box<AgentDelta>),
    AgentRemove(String),
    WorkspaceUpsert(Box<WorkspaceDescriptor>),
    WorkspaceFastDelta(WorkspaceFastDelta),
    WorkspaceDelta(Box<WorkspaceDelta>),
    WorkspaceRemove {
        id: String,
        empty_project: Option<Box<ProjectDescriptor>>,
        removed_project_id: Option<String>,
    },
    FetchAgentsResponse {
        request_id: Option<String>,
        subscription_id: Option<String>,
        error: Option<String>,
        entries: Vec<AgentSnapshotOrDelta>,
    },
    FetchWorkspacesResponse {
        request_id: Option<String>,
        subscription_id: Option<String>,
        error: Option<String>,
        workspaces: Vec<WorkspaceOrDelta>,
        empty_projects: Vec<ProjectDescriptor>,
    },
    FetchTimelineResponse {
        request_id: Option<String>,
        agent_id: String,
        is_before: bool,
        is_after: bool,
        reset: bool,
        has_older: bool,
        has_newer: bool,
        window_max_seq: Option<u64>,
        error: Option<String>,
        start: Option<TimelineCursor>,
        end: Option<TimelineCursor>,
        entries: Vec<TimelineEntryPayload>,
    },
    FileExplorerResponse {
        request_id: Option<String>,
        cwd: String,
        path: String,
        is_file: bool,
        error: Option<String>,
        content: String,
        entries: Vec<FileEntry>,
    },
    ProjectsList {
        request_id: String,
        projects: Vec<ProjectDescriptor>,
    },
    SendMessageResponse {
        request_id: String,
        accepted: bool,
        refused: bool,
        delivery_status: Option<String>,
        error: Option<String>,
    },
    SubscriptionResponse {
        /// 0 = timeline, 1 = events, 2 = browser_host
        kind: u8,
        request_id: Option<String>,
        subscription_id: Option<String>,
        error: Option<String>,
    },
    TimelineInvalidate {
        agent_id: String,
        is_rewind: bool,
    },
    RpcError {
        request_id: Option<String>,
        error: String,
        code: Option<String>,
    },
    BackgroundWork {
        agent_id: String,
        items: Vec<BackgroundWorkItem>,
    },
    GenericSession {
        msg_type: String,
        payload: Value,
    },
    GenericTop(Value),
}

/// Zero-allocation borrowed view for hot streaming/delta messages passed to
/// `TurbopaseoClientSession::decode_frame_ref`. Cold/bulk messages fall back to `Owned`.
#[derive(Debug)]
pub enum TpInboundRef<'a> {
    Pong {
        request_id: &'a str,
        client_sent_at: u64,
        server_timestamp: u64,
    },
    AgentStreamText {
        agent_id: &'a str,
        timestamp: TpTimestampRef<'a>,
        epoch: &'a str,
        seq: Option<u64>,
        kind: u8,
        message_id: Option<&'a str>,
        client_message_id: Option<&'a str>,
        text: &'a str,
    },
    AgentFastDelta {
        id: &'a str,
        is_status: bool,
        updated_at: Option<TpTimestampRef<'a>>,
        status: Option<&'a str>,
        last_usage: Option<AgentUsage>,
        waiting_on: Option<usize>,
        requires_attention: Option<bool>,
    },
    WorkspaceFastDelta {
        id: &'a str,
        status: Option<&'a str>,
        activity_at: Option<TpTimestampRef<'a>>,
        updated_at: Option<TpTimestampRef<'a>>,
        diff_stat: Option<WorkspaceDiffStat>,
    },
    TerminalOutput {
        slot: u8,
        data: &'a [u8],
    },
    RawBinary(&'a [u8]),
    JournalSync(u64),
    DiffChunk {
        path: &'a str,
        hunks: &'a [u8],
        done: bool,
    },
    Owned(TpInboundMessage),
}

/// Typed outbound C2S operation for zero-double-JSON batching on desktop/mobile clients.
#[derive(Clone, Debug)]
pub enum TpC2sOp {
    Ping {
        request_id: String,
        client_sent_at: u64,
    },
    Heartbeat {
        focused_agent_id: Option<String>,
        app_visible: bool,
        last_activity_at: String,
    },
    PingHeartbeat {
        request_id: String,
        client_sent_at: u64,
        focused_agent_id: Option<String>,
        app_visible: bool,
        last_activity_at: Option<String>,
    },
    FetchWorkspaces {
        request_id: String,
    },
    FetchAgents {
        request_id: String,
    },
    FetchArchivedAgents {
        request_id: String,
        cursor: Option<String>,
    },
    SimpleReq {
        kind: u8,
        request_id: String,
    },
    SubscribeTimeline {
        request_id: String,
        agent_ids: Vec<String>,
    },
    FetchTimeline {
        request_id: String,
        agent_id: String,
        direction: u8,
        cursor: Option<TimelineCursor>,
        limit: usize,
        canonical: bool,
    },
    ReleaseSub {
        request_id: String,
        subscription_id: String,
    },
    SetEventSubs {
        request_id: String,
        notifications: bool,
        events: Vec<String>,
    },
    AgentAction {
        action: u8,
        request_id: String,
        agent_id: String,
    },
    TerminalInput {
        terminal_id: String,
        data: String,
    },
    TerminalResize {
        terminal_id: String,
        rows: u16,
        cols: u16,
        claim: bool,
    },
    SetAgentOpt {
        /// 0 = model, 1 = mode, 2 = thinking
        kind: u8,
        request_id: String,
        agent_id: String,
        value: Option<String>,
    },
    WorkspaceAction {
        /// 0 = archive, 1 = pin, 2 = unpin, 3 = force archive
        kind: u8,
        request_id: String,
        workspace_id: String,
    },
    SendMessage {
        request_id: String,
        agent_id: String,
        text: String,
        message_id: String,
        active_turn_behavior: String,
        images: Vec<(String, String)>,
    },
    FileExplorer {
        request_id: String,
        cwd: String,
        path: Option<String>,
        is_file: bool,
    },
    RawJson(String),
}

impl TpC2sOp {
    /// Serialize to legacy Paseo JSON text frame (used only when connected to non-TP daemons).
    pub fn to_legacy_json(&self) -> String {
        match self {
            Self::Ping { request_id, client_sent_at } => {
                crate::protocol::build_session_ping(request_id, *client_sent_at)
            }
            Self::Heartbeat { focused_agent_id, app_visible, last_activity_at } => {
                crate::protocol::build_heartbeat(
                    focused_agent_id.as_deref(),
                    *app_visible,
                    last_activity_at,
                )
            }
            Self::PingHeartbeat { request_id, client_sent_at, .. } => {
                crate::protocol::build_session_ping(request_id, *client_sent_at)
            }
            Self::FetchWorkspaces { request_id } => crate::protocol::build_fetch_workspaces(request_id),
            Self::FetchAgents { request_id } => crate::protocol::build_fetch_agents(request_id),
            Self::FetchArchivedAgents { request_id, cursor } => {
                crate::protocol::build_fetch_archived_agents(request_id, cursor.as_deref())
            }
            Self::SimpleReq { kind, request_id } => match *kind {
                simple_req::PROJECT_LIST => crate::protocol::build_project_list(request_id),
                simple_req::GET_PROVIDERS_SNAPSHOT => crate::protocol::build_get_providers_snapshot(request_id),
                simple_req::DAEMON_GET_STATUS => crate::protocol::build_daemon_get_status(request_id),
                simple_req::GET_DAEMON_CONFIG => crate::protocol::build_get_daemon_config(request_id),
                simple_req::PLUGIN_LIST => crate::protocol::build_plugin_list(request_id),
                simple_req::PLUGIN_CATALOG_GET => crate::protocol::build_plugin_catalog_get(request_id),
                simple_req::SCHEDULE_LIST => crate::protocol::build_schedule_list(request_id),
                _ => crate::protocol::build_daemon_get_status(request_id),
            },
            Self::SubscribeTimeline { request_id, agent_ids } => {
                crate::protocol::build_subscribe_timeline(request_id, agent_ids)
            }
            Self::FetchTimeline { request_id, agent_id, direction, cursor, limit, canonical } => {
                let lim = *limit as u32;
                if *canonical {
                    crate::protocol::build_fetch_timeline(request_id, agent_id, cursor.as_ref(), lim)
                } else if *direction == 2 {
                    crate::protocol::build_read_history(request_id, agent_id, cursor.as_ref(), lim)
                } else {
                    crate::protocol::build_read_history(request_id, agent_id, None, lim)
                }
            }
            Self::ReleaseSub { request_id, subscription_id } => {
                crate::protocol::build_release_subscription(request_id, subscription_id)
            }
            Self::SetEventSubs { request_id, notifications, .. } => {
                crate::protocol::build_set_event_subscriptions(request_id, *notifications)
            }
            Self::AgentAction { action, request_id, agent_id } => match *action {
                agent_action::CLEAR_ATTENTION => crate::protocol::build_clear_attention(agent_id),
                agent_action::CANCEL => crate::protocol::build_cancel_agent(request_id, agent_id),
                agent_action::ARCHIVE => crate::protocol::build_archive_agent(request_id, agent_id),
                agent_action::DELETE => crate::protocol::build_delete_agent(request_id, agent_id),
                _ => crate::protocol::build_reload_agent(request_id, agent_id),
            },
            Self::TerminalInput { terminal_id, data } => {
                crate::protocol::build_terminal_input(terminal_id, data)
            }
            Self::TerminalResize { terminal_id, rows, cols, claim } => {
                crate::protocol::build_terminal_resize(terminal_id, *rows, *cols, *claim)
            }
            Self::SetAgentOpt { kind, request_id, agent_id, value } => match *kind {
                0 => crate::protocol::build_set_model(request_id, agent_id, value.as_deref()),
                1 => crate::protocol::build_set_mode(request_id, agent_id, value.as_deref().unwrap_or("")),
                _ => crate::protocol::build_set_thinking(request_id, agent_id, value.as_deref()),
            },
            Self::WorkspaceAction { kind, request_id, workspace_id } => match *kind {
                0 => crate::protocol::build_archive_workspace(request_id, workspace_id),
                1 => crate::protocol::build_set_workspace_pin(request_id, workspace_id, true),
                2 => crate::protocol::build_set_workspace_pin(request_id, workspace_id, false),
                _ => serde_json::json!({
                    "type": "session",
                    "message": {
                        "type": "archive_workspace_request",
                        "requestId": request_id,
                        "workspaceId": workspace_id,
                        "force": true
                    }
                })
                .to_string(),
            },
            Self::SendMessage {
                request_id,
                agent_id,
                text,
                message_id,
                active_turn_behavior,
                images,
            } => {
                let mut msg = serde_json::json!({
                    "type": "send_agent_message_request",
                    "requestId": request_id,
                    "agentId": agent_id,
                    "text": text,
                    "messageId": message_id,
                    "activeTurnBehavior": active_turn_behavior
                });
                if !images.is_empty() {
                    let arr: Vec<Value> = images
                        .iter()
                        .map(|(mime, data)| serde_json::json!({ "data": data, "mimeType": mime }))
                        .collect();
                    msg["images"] = Value::Array(arr);
                }
                serde_json::json!({ "type": "session", "message": msg }).to_string()
            }
            Self::FileExplorer { request_id, cwd, path, is_file } => {
                if *is_file {
                    serde_json::json!({
                        "type": "session",
                        "message": {
                            "type": "file_explorer_request",
                            "requestId": request_id,
                            "cwd": cwd,
                            "path": path.as_deref().unwrap_or(""),
                            "mode": "file",
                            "maxBytes": 262144
                        }
                    })
                    .to_string()
                } else {
                    let mut msg = serde_json::json!({
                        "type": "file_explorer_request",
                        "requestId": request_id,
                        "cwd": cwd,
                        "mode": "list"
                    });
                    if let Some(p) = path.as_deref()
                        && !p.is_empty()
                    {
                        msg["path"] = serde_json::json!(p);
                    }
                    serde_json::json!({ "type": "session", "message": msg }).to_string()
                }
            }
            Self::RawJson(s) => s.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum TpTimestampRef<'a> {
    Empty,
    EpochMs(i64),
    EpochSec(i64),
    Text(&'a str),
}

impl<'a> TpTimestampRef<'a> {
    #[inline]
    pub fn to_iso_string(self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::EpochMs(ms) => format_iso_ms(ms),
            Self::EpochSec(sec) => format_iso_sec(sec),
            Self::Text(s) => s.to_owned(),
        }
    }

    #[inline]
    pub fn to_owned_tp(self) -> TpTimestamp {
        match self {
            Self::Empty => TpTimestamp::Empty,
            Self::EpochMs(ms) => TpTimestamp::EpochMs(ms),
            Self::EpochSec(sec) => TpTimestamp::EpochSec(sec),
            Self::Text(s) => TpTimestamp::Text(Arc::from(s)),
        }
    }
}

// ---------------------------------------------------------------------------
// LZ4 Block Codec
// ---------------------------------------------------------------------------

fn lz4_decompress_block(
    src: &[u8],
    dst: &mut Vec<u8>,
    expected_len: usize,
) -> Result<(), &'static str> {
    dst.clear();
    dst.reserve(expected_len);
    let src_len = src.len();
    let mut ip = 0usize;
    while ip < src_len {
        let token = src[ip];
        ip += 1;
        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                let b = *src.get(ip).ok_or("truncated lz4 literal len")?;
                ip += 1;
                lit_len = lit_len.checked_add(b as usize).ok_or("lz4 literal overflow")?;
                if b != 255 {
                    break;
                }
            }
        }
        let lit_end = ip.checked_add(lit_len).ok_or("lz4 literal bounds")?;
        if lit_end > src_len || dst.len() + lit_len > expected_len {
            return Err("invalid lz4 literal bounds");
        }
        if lit_len > 0 {
            dst.extend_from_slice(&src[ip..lit_end]);
            ip = lit_end;
        }
        if ip >= src_len {
            break;
        }
        if ip + 2 > src_len {
            return Err("truncated lz4 offset");
        }
        let offset = u16::from_le_bytes([src[ip], src[ip + 1]]) as usize;
        ip += 2;
        if offset == 0 || offset > dst.len() {
            return Err("invalid lz4 offset");
        }
        let mut match_len = (token & 0x0f) as usize + 4;
        if (token & 0x0f) == 15 {
            loop {
                let b = *src.get(ip).ok_or("truncated lz4 match len")?;
                ip += 1;
                match_len = match_len.checked_add(b as usize).ok_or("lz4 match overflow")?;
                if b != 255 {
                    break;
                }
            }
        }
        if dst.len() + match_len > expected_len {
            return Err("lz4 output overflow");
        }
        let match_start = dst.len() - offset;
        lz4_copy_match(dst, match_start, offset, match_len);
    }
    if dst.len() != expected_len {
        return Err("lz4 decompressed length mismatch");
    }
    Ok(())
}

fn lz4_compress_block(src: &[u8], out: &mut Vec<u8>) {
    out.clear();
    let src_len = src.len();
    out.reserve(src_len + (src_len >> 8) + 16);
    let mut hash_table = [-1i32; 4096];
    let mut ip = 0usize;
    let mut anchor = 0usize;
    let mflimit = src_len.saturating_sub(12);
    let matchlimit = src_len.saturating_sub(5);

    while ip < mflimit {
        let v = u32::from_le_bytes([src[ip], src[ip + 1], src[ip + 2], src[ip + 3]]);
        let h = ((v.wrapping_mul(2654435761)) >> 20) as usize & 4095;
        let ref_pos = hash_table[h];
        hash_table[h] = ip as i32;
        if ref_pos >= 0 {
            let r = ref_pos as usize;
            let offset = ip - r;
            if offset < 65535 && src[r..r + 4] == src[ip..ip + 4] {
                let mlen = lz4_match_len(src, r, ip, matchlimit);
                let lit_len = ip - anchor;
                let token_pos = out.len();
                let mut tok = (lit_len.min(15) as u8) << 4;
                out.push(0);
                if lit_len >= 15 {
                    let mut rem = lit_len - 15;
                    while rem >= 255 {
                        out.push(255);
                        rem -= 255;
                    }
                    out.push(rem as u8);
                }
                if lit_len > 0 {
                    out.extend_from_slice(&src[anchor..ip]);
                }
                out.extend_from_slice(&(offset as u16).to_le_bytes());
                let ml = mlen - 4;
                tok |= ml.min(15) as u8;
                out[token_pos] = tok;
                if ml >= 15 {
                    let mut rem = ml - 15;
                    while rem >= 255 {
                        out.push(255);
                        rem -= 255;
                    }
                    out.push(rem as u8);
                }
                ip += mlen;
                anchor = ip;
                continue;
            }
        }
        ip += 1 + ((ip - anchor) >> 6);
    }

    let lit_len = src_len - anchor;
    out.push((lit_len.min(15) as u8) << 4);
    if lit_len >= 15 {
        let mut rem = lit_len - 15;
        while rem >= 255 {
            out.push(255);
            rem -= 255;
        }
        out.push(rem as u8);
    }
    if lit_len > 0 {
        out.extend_from_slice(&src[anchor..src_len]);
    }
}

/// Word-wide 8-byte match length extension for LZ4 compression.
#[inline(always)]
fn lz4_match_len(buf: &[u8], r: usize, ip: usize, matchlimit: usize) -> usize {
    let mut mlen = 4usize;
    while ip + mlen + 8 <= matchlimit {
        let a = u64::from_ne_bytes(buf[r + mlen..r + mlen + 8].try_into().unwrap());
        let b = u64::from_ne_bytes(buf[ip + mlen..ip + mlen + 8].try_into().unwrap());
        let diff = a ^ b;
        if diff != 0 {
            #[cfg(target_endian = "little")]
            let matched = (diff.trailing_zeros() >> 3) as usize;
            #[cfg(target_endian = "big")]
            let matched = (diff.leading_zeros() >> 3) as usize;
            return mlen + matched;
        }
        mlen += 8;
    }
    while ip + mlen < matchlimit && buf[r + mlen] == buf[ip + mlen] {
        mlen += 1;
    }
    mlen
}

/// Fast overlapping/non-overlapping LZ4 match append using slice doubling when offset < match_len.
#[inline(always)]
fn lz4_copy_match(dst: &mut Vec<u8>, match_start: usize, offset: usize, mut match_len: usize) {
    if offset >= match_len {
        dst.extend_from_within(match_start..match_start + match_len);
        return;
    }
    if offset == 1 {
        let b = dst[match_start];
        dst.resize(dst.len() + match_len, b);
        return;
    }
    // Doubling slice copy: O(log(match_len)) memcpy calls instead of byte-by-byte loop
    let mut copied = offset;
    dst.extend_from_within(match_start..match_start + offset);
    match_len -= offset;
    while match_len > 0 {
        let chunk = copied.min(match_len);
        dst.extend_from_within(match_start..match_start + chunk);
        copied += chunk;
        match_len -= chunk;
    }
}

/// Rolling 64 KiB LZ4 stream decoder backed by a 128 KiB double-buffer so compaction
/// runs once per 64 KiB instead of `memmove`ing 64 KiB on every live frame.
struct Lz4StreamDecoder {
    hist: Vec<u8>,
}

const TP3_STREAM_DICT_CAP: usize = TP3_STREAM_DICT_WINDOW * 2;

impl Lz4StreamDecoder {
    fn new() -> Self {
        let mut hist = Vec::with_capacity(TP3_STREAM_DICT_CAP);
        hist.extend_from_slice(TP3_STATIC_DICT);
        Self { hist }
    }

    #[inline]
    fn append_history(&mut self, data: &[u8]) {
        let len = data.len();
        if len == 0 {
            return;
        }
        if len >= TP3_STREAM_DICT_WINDOW {
            self.hist.clear();
            self.hist
                .extend_from_slice(&data[len - TP3_STREAM_DICT_WINDOW..]);
            return;
        }
        if self.hist.len() + len > TP3_STREAM_DICT_CAP {
            let cur = self.hist.len();
            let keep = cur.min(TP3_STREAM_DICT_WINDOW);
            self.hist.copy_within(cur - keep..cur, 0);
            self.hist.truncate(keep);
        }
        self.hist.extend_from_slice(data);
    }

    fn decompress_and_advance(
        &mut self,
        src: &[u8],
        dst: &mut Vec<u8>,
        expected_len: usize,
    ) -> Result<(), &'static str> {
        dst.clear();
        dst.reserve(expected_len);
        let hist = &self.hist;
        let hist_len = hist.len();
        let src_len = src.len();
        let mut ip = 0usize;

        while ip < src_len {
            let token = src[ip];
            ip += 1;
            let mut lit_len = (token >> 4) as usize;
            if lit_len == 15 {
                loop {
                    if ip >= src_len {
                        return Err("truncated lz4 literal length");
                    }
                    let b = src[ip] as usize;
                    ip += 1;
                    lit_len += b;
                    if b != 255 {
                        break;
                    }
                }
            }
            if ip + lit_len > src_len || dst.len() + lit_len > expected_len {
                return Err("lz4 literal out of bounds");
            }
            if lit_len > 0 {
                dst.extend_from_slice(&src[ip..ip + lit_len]);
                ip += lit_len;
            }
            if ip >= src_len {
                break;
            }
            if ip + 2 > src_len {
                return Err("truncated lz4 offset");
            }
            let offset = u16::from_le_bytes([src[ip], src[ip + 1]]) as usize;
            ip += 2;
            if offset == 0 || offset > dst.len() + hist_len {
                return Err("invalid lz4 dict offset");
            }
            let mut match_len = (token & 0x0f) as usize + 4;
            if (token & 0x0f) == 15 {
                loop {
                    if ip >= src_len {
                        return Err("truncated lz4 match length");
                    }
                    let b = src[ip] as usize;
                    ip += 1;
                    match_len += b;
                    if b != 255 {
                        break;
                    }
                }
            }
            if dst.len() + match_len > expected_len {
                return Err("lz4 output overflow");
            }
            let op = dst.len();
            if offset <= op {
                lz4_copy_match(dst, op - offset, offset, match_len);
            } else {
                let from_hist = offset - op;
                let hist_start = hist_len - from_hist;
                let copy_from_hist = match_len.min(from_hist);
                dst.extend_from_slice(&hist[hist_start..hist_start + copy_from_hist]);
                let rem = match_len - copy_from_hist;
                if rem > 0 {
                    lz4_copy_match(dst, 0, dst.len(), rem);
                }
            }
        }
        if dst.len() != expected_len {
            return Err("lz4 dict decompressed length mismatch");
        }
        self.append_history(dst);
        Ok(())
    }
}

/// Rolling 64 KiB LZ4 stream encoder pre-seeded with `TP3_STATIC_DICT`.
struct Lz4StreamEncoder {
    win: Vec<u8>,
    hash: [u32; 4096],
}

impl Lz4StreamEncoder {
    fn new() -> Self {
        let mut enc = Self {
            win: Vec::with_capacity(TP3_STREAM_DICT_WINDOW + 16384),
            hash: [0u32; 4096],
        };
        enc.win.extend_from_slice(TP3_STATIC_DICT);
        enc.seed_range(0, enc.win.len(), 1);
        enc
    }

    fn seed_range(&mut self, from: usize, to: usize, stride: usize) {
        if to < 4 {
            return;
        }
        let limit = to - 4;
        let mut p = from;
        while p <= limit {
            let v = u32::from_le_bytes([
                self.win[p],
                self.win[p + 1],
                self.win[p + 2],
                self.win[p + 3],
            ]);
            let h = ((v.wrapping_mul(2654435761)) >> 20) as usize & 4095;
            self.hash[h] = (p + 1) as u32;
            p += stride;
        }
    }

    fn ensure_space(&mut self, src_len: usize) {
        if self.win.len() + src_len <= TP3_STREAM_DICT_WINDOW + TP3_LZ4_MAX_BYTES {
            return;
        }
        let keep = self.win.len().min(TP3_STREAM_DICT_WINDOW);
        let drop_n = self.win.len() - keep;
        self.win.drain(..drop_n);
        self.hash.fill(0);
        let start = keep.saturating_sub(8192);
        self.seed_range(start, keep, 2);
    }

    fn record_uncompressed(&mut self, src: &[u8]) {
        if src.is_empty() || src.len() > TP3_LZ4_MAX_BYTES {
            return;
        }
        self.ensure_space(src.len());
        let start = self.win.len();
        self.win.extend_from_slice(src);
        let end = self.win.len();
        self.seed_range(start, end, if src.len() <= 256 { 2 } else { 4 });
    }

    fn compress_and_advance(&mut self, src: &[u8], out: &mut Vec<u8>) {
        out.clear();
        self.ensure_space(src.len());
        let start = self.win.len();
        self.win.extend_from_slice(src);
        let end = self.win.len();
        out.reserve(src.len() + (src.len() >> 8) + 16);

        let win = &self.win;
        let mut ip = start;
        let mut anchor = start;
        let mflimit = end.saturating_sub(12);
        let matchlimit = end.saturating_sub(5);

        while ip < mflimit {
            let v = u32::from_le_bytes([win[ip], win[ip + 1], win[ip + 2], win[ip + 3]]);
            let h = ((v.wrapping_mul(2654435761)) >> 20) as usize & 4095;
            let entry = self.hash[h];
            self.hash[h] = (ip + 1) as u32;
            if entry != 0 {
                let r = (entry - 1) as usize;
                if r < ip && ip - r <= 65535 && win[r..r + 4] == win[ip..ip + 4] {
                    let mlen = lz4_match_len(win, r, ip, matchlimit);
                    let lit_len = ip - anchor;
                    let offset = ip - r;
                    let token_pos = out.len();
                    let mut tok = (lit_len.min(15) as u8) << 4;
                    out.push(0);
                    if lit_len >= 15 {
                        let mut rem = lit_len - 15;
                        while rem >= 255 {
                            out.push(255);
                            rem -= 255;
                        }
                        out.push(rem as u8);
                    }
                    if lit_len > 0 {
                        out.extend_from_slice(&win[anchor..ip]);
                    }
                    out.extend_from_slice(&(offset as u16).to_le_bytes());
                    let ml = mlen - 4;
                    tok |= ml.min(15) as u8;
                    out[token_pos] = tok;
                    if ml >= 15 {
                        let mut rem = ml - 15;
                        while rem >= 255 {
                            out.push(255);
                            rem -= 255;
                        }
                        out.push(rem as u8);
                    }
                    ip += mlen;
                    anchor = ip;
                    continue;
                }
            }
            ip += 1 + ((ip - anchor) >> 6);
        }

        let lit_len = end - anchor;
        out.push((lit_len.min(15) as u8) << 4);
        if lit_len >= 15 {
            let mut rem = lit_len - 15;
            while rem >= 255 {
                out.push(255);
                rem -= 255;
            }
            out.push(rem as u8);
        }
        if lit_len > 0 {
            out.extend_from_slice(&win[anchor..end]);
        }
    }
}

// ---------------------------------------------------------------------------
// Low-level ByteReader & ByteWriter
// ---------------------------------------------------------------------------

struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    #[inline(always)]
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline(always)]
    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    #[inline(always)]
    fn u8(&mut self) -> Result<u8, &'static str> {
        let b = *self.buf.get(self.pos).ok_or("truncated u8")?;
        self.pos += 1;
        Ok(b)
    }

    #[inline(always)]
    fn varuint(&mut self) -> Result<u64, &'static str> {
        let b0 = self.u8()?;
        if b0 < 0x80 {
            return Ok(b0 as u64);
        }
        let mut result = (b0 & 0x7f) as u64;
        let mut shift = 7u32;
        while shift < 64 {
            let b = self.u8()?;
            result |= ((b & 0x7f) as u64) << shift;
            if b < 0x80 {
                return Ok(result);
            }
            shift += 7;
        }
        Err("varuint overflow")
    }

    #[inline(always)]
    fn varsint(&mut self) -> Result<i64, &'static str> {
        let zz = self.varuint()?;
        Ok(((zz >> 1) as i64) ^ (-((zz & 1) as i64)))
    }

    #[inline]
    fn f64(&mut self) -> Result<f64, &'static str> {
        let end = self.pos.checked_add(8).ok_or("truncated f64")?;
        let bytes: [u8; 8] = self
            .buf
            .get(self.pos..end)
            .ok_or("truncated f64")?
            .try_into()
            .unwrap();
        self.pos = end;
        Ok(f64::from_le_bytes(bytes))
    }

    #[inline(always)]
    fn slice(&mut self, len: usize) -> Result<&'a [u8], &'static str> {
        let end = self.pos.checked_add(len).ok_or("truncated slice")?;
        let s = self.buf.get(self.pos..end).ok_or("truncated slice")?;
        self.pos = end;
        Ok(s)
    }

    #[inline(always)]
    fn utf8_str(&mut self, len: usize) -> Result<&'a str, &'static str> {
        let bytes = self.slice(len)?;
        std::str::from_utf8(bytes).map_err(|_| "invalid utf-8")
    }

    #[inline(always)]
    fn raw_str(&mut self) -> Result<String, &'static str> {
        let len = self.varuint()? as usize;
        if len == 0 {
            return Ok(String::new());
        }
        Ok(self.utf8_str(len)?.to_owned())
    }
}

#[inline(always)]
fn write_varuint(out: &mut Vec<u8>, mut v: u64) {
    if v < 0x80 {
        out.push(v as u8);
        return;
    }
    while v >= 0x80 {
        out.push(((v as u8) & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

#[inline(always)]
fn write_varsint(out: &mut Vec<u8>, v: i64) {
    let zz = ((v << 1) ^ (v >> 63)) as u64;
    write_varuint(out, zz);
}

#[inline]
fn write_raw_str(out: &mut Vec<u8>, s: &str) {
    write_varuint(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

// ---------------------------------------------------------------------------
// Lazy Zero-Setup Connection-Scoped String Interning Tables
// ---------------------------------------------------------------------------

struct InternDecoder {
    /// Contiguous arena storing dynamic interned string bytes.
    arena: Vec<u8>,
    dyn_ranges: Vec<(u32, u32)>,
    /// Lazily populated `Arc<str>` cache only for slots requested as `Arc<str>` (e.g. hot IDs).
    dyn_arcs: Vec<Option<Arc<str>>>,
    static_arcs: Vec<Option<Arc<str>>>,
    next_slot: usize,
    stateless: bool,
}

fn empty_arc() -> Arc<str> {
    static EMPTY: OnceLock<Arc<str>> = OnceLock::new();
    Arc::clone(EMPTY.get_or_init(|| Arc::from("")))
}

impl InternDecoder {
    #[inline]
    fn new() -> Self {
        Self {
            arena: Vec::new(),
            dyn_ranges: Vec::new(),
            dyn_arcs: Vec::new(),
            static_arcs: Vec::new(),
            next_slot: INTERN_DYNAMIC_START,
            stateless: false,
        }
    }

    /// Drops the bytes of evicted strings once the arena is large. This moves the live strings, so
    /// call it only between frames, when no `InternSlotRef` is held.
    #[inline]
    fn compact_arena(&mut self) {
        if self.arena.len() <= INTERN_ARENA_COMPACT_BYTES {
            return;
        }
        // Slots are filled in ring order, so the live strings are the end of the arena, and the
        // next slot to overwrite holds the first of them.
        let Some(&(live_start, _)) = self.dyn_ranges.get(self.next_slot - INTERN_DYNAMIC_START) else {
            return;
        };
        self.arena.drain(..live_start as usize);
        for (start, end) in &mut self.dyn_ranges {
            *start -= live_start;
            *end -= live_start;
        }
    }

    #[inline(always)]
    fn push_dynamic(&mut self, raw: &str) -> usize {
        let idx = self.next_slot - INTERN_DYNAMIC_START;
        let start = self.arena.len() as u32;
        self.arena.extend_from_slice(raw.as_bytes());
        let end = self.arena.len() as u32;
        if idx < self.dyn_ranges.len() {
            self.dyn_ranges[idx] = (start, end);
            if idx < self.dyn_arcs.len() {
                self.dyn_arcs[idx] = None;
            }
        } else {
            self.dyn_ranges.push((start, end));
        }
        self.next_slot = if self.next_slot == INTERN_TABLE_SIZE - 1 {
            INTERN_DYNAMIC_START
        } else {
            self.next_slot + 1
        };
        idx
    }

    #[inline(always)]
    fn read_arc(&mut self, r: &mut ByteReader<'_>) -> Result<Arc<str>, &'static str> {
        let tag = r.varuint()? as usize;
        if tag == 0 {
            return Ok(empty_arc());
        }
        if (tag & 1) == 1 {
            let id = tag >> 1;
            if id < STATIC_INTERN.len() {
                if self.static_arcs.len() <= id {
                    self.static_arcs.resize(STATIC_INTERN.len(), None);
                }
                return Ok(Arc::clone(
                    self.static_arcs[id].get_or_insert_with(|| Arc::from(STATIC_INTERN[id])),
                ));
            }
            if !self.stateless && id >= INTERN_DYNAMIC_START {
                let idx = id - INTERN_DYNAMIC_START;
                if let Some(&(start, end)) = self.dyn_ranges.get(idx) {
                    if self.dyn_arcs.len() <= idx {
                        self.dyn_arcs.resize(self.dyn_ranges.len(), None);
                    }
                    let arena = &self.arena;
                    return Ok(Arc::clone(self.dyn_arcs[idx].get_or_insert_with(|| {
                        // SAFETY: only valid UTF-8 slices are ever pushed into `arena`.
                        let s = unsafe {
                            std::str::from_utf8_unchecked(&arena[start as usize..end as usize])
                        };
                        Arc::from(s)
                    })));
                }
            }
            return Err("unassigned intern id");
        }
        let byte_len = tag >> 1;
        let raw = r.utf8_str(byte_len)?;
        let arc: Arc<str> = Arc::from(raw);
        if !self.stateless && (INTERN_MIN_BYTES..=INTERN_MAX_BYTES).contains(&byte_len) {
            let idx = self.push_dynamic(raw);
            if self.dyn_arcs.len() <= idx {
                self.dyn_arcs.resize(self.dyn_ranges.len(), None);
            }
            self.dyn_arcs[idx] = Some(Arc::clone(&arc));
        }
        Ok(arc)
    }

    #[inline(always)]
    fn read_str(&mut self, r: &mut ByteReader<'_>) -> Result<String, &'static str> {
        let tag = r.varuint()? as usize;
        if tag == 0 {
            return Ok(String::new());
        }
        if (tag & 1) == 1 {
            let id = tag >> 1;
            if id < STATIC_INTERN.len() {
                return Ok(STATIC_INTERN[id].to_owned());
            }
            if !self.stateless && id >= INTERN_DYNAMIC_START {
                let idx = id - INTERN_DYNAMIC_START;
                if let Some(&(start, end)) = self.dyn_ranges.get(idx) {
                    // SAFETY: only valid UTF-8 slices are ever pushed into `arena`.
                    let s = unsafe {
                        std::str::from_utf8_unchecked(&self.arena[start as usize..end as usize])
                    };
                    return Ok(s.to_owned());
                }
            }
            return Err("unassigned intern id");
        }
        let byte_len = tag >> 1;
        let raw = r.utf8_str(byte_len)?;
        if !self.stateless && (INTERN_MIN_BYTES..=INTERN_MAX_BYTES).contains(&byte_len) {
            self.push_dynamic(raw);
        }
        Ok(raw.to_owned())
    }

    /// Zero-allocation intern lookup returning a slot reference (static, dynamic index, or literal slice).
    #[inline(always)]
    fn read_ref<'a>(&mut self, r: &mut ByteReader<'a>) -> Result<InternSlotRef<'a>, &'static str> {
        let tag = r.varuint()? as usize;
        if tag == 0 {
            return Ok(InternSlotRef::Static(""));
        }
        if (tag & 1) == 1 {
            let id = tag >> 1;
            if id < STATIC_INTERN.len() {
                return Ok(InternSlotRef::Static(STATIC_INTERN[id]));
            }
            if !self.stateless && id >= INTERN_DYNAMIC_START {
                let idx = id - INTERN_DYNAMIC_START;
                if let Some(&(start, end)) = self.dyn_ranges.get(idx) {
                    return Ok(InternSlotRef::Arena(start, end));
                }
            }
            return Err("unassigned intern id");
        }
        let byte_len = tag >> 1;
        let raw = r.utf8_str(byte_len)?;
        if !self.stateless && (INTERN_MIN_BYTES..=INTERN_MAX_BYTES).contains(&byte_len) {
            let idx = self.push_dynamic(raw);
            let (start, end) = self.dyn_ranges[idx];
            return Ok(InternSlotRef::Arena(start, end));
        }
        Ok(InternSlotRef::Slice(raw))
    }

    #[inline(always)]
    fn resolve<'a>(&'a self, slot: InternSlotRef<'a>) -> &'a str {
        match slot {
            InternSlotRef::Static(s) => s,
            InternSlotRef::Slice(s) => s,
            InternSlotRef::Arena(start, end) => unsafe {
                std::str::from_utf8_unchecked(&self.arena[start as usize..end as usize])
            },
        }
    }
}

#[derive(Clone, Copy)]
enum InternSlotRef<'a> {
    Static(&'static str),
    Slice(&'a str),
    Arena(u32, u32),
}

// ---------------------------------------------------------------------------
// Sequential Request-ID Delta Codec (Zero Intern Table Pollution)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ReqIdState {
    last_prefix: String,
    last_num: u64,
    scratch: String,
}

impl ReqIdState {
    #[inline]
    fn write(&mut self, out: &mut Vec<u8>, s: &str) {
        let b = s.as_bytes();
        let len = b.len();
        if len == 0 {
            out.push(0x00);
            return;
        }
        let mut split = len;
        while split > 0 && b[split - 1].is_ascii_digit() {
            split -= 1;
        }
        let digits = len - split;
        if (1..=15).contains(&digits) && (digits == 1 || b[split] != b'0') {
            let mut num = 0u64;
            for &ch in &b[split..] {
                num = num * 10 + (ch - b'0') as u64;
            }
            let prefix = &s[..split];
            if prefix == self.last_prefix {
                if num == self.last_num.wrapping_add(1) {
                    self.last_num = num;
                    out.push(0x01);
                    return;
                }
                self.last_num = num;
                out.push(0x02);
                write_varuint(out, num);
                return;
            }
            self.last_prefix.clear();
            self.last_prefix.push_str(prefix);
            self.last_num = num;
            out.push(0x03);
            write_raw_str(out, prefix);
            write_varuint(out, num);
            return;
        }
        out.push(0x04);
        write_raw_str(out, s);
    }

    #[inline(always)]
    fn format_into_scratch(&mut self) -> &str {
        use std::fmt::Write;
        self.scratch.clear();
        self.scratch.push_str(&self.last_prefix);
        let _ = write!(&mut self.scratch, "{}", self.last_num);
        &self.scratch
    }

    #[inline(always)]
    fn read_str(&mut self, r: &mut ByteReader<'_>) -> Result<String, &'static str> {
        match r.u8()? {
            0x00 => Ok(String::new()),
            0x01 => {
                self.last_num = self.last_num.wrapping_add(1);
                Ok(self.format_into_scratch().to_owned())
            }
            0x02 => {
                self.last_num = r.varuint()?;
                Ok(self.format_into_scratch().to_owned())
            }
            0x03 => {
                let len = r.varuint()? as usize;
                let pref = r.utf8_str(len)?;
                self.last_prefix.clear();
                self.last_prefix.push_str(pref);
                self.last_num = r.varuint()?;
                Ok(self.format_into_scratch().to_owned())
            }
            0x04 => r.raw_str(),
            _ => Err("invalid reqId tag"),
        }
    }

    #[inline(always)]
    fn read_arc(&mut self, r: &mut ByteReader<'_>) -> Result<Arc<str>, &'static str> {
        match r.u8()? {
            0x00 => Ok(empty_arc()),
            0x01 => {
                self.last_num = self.last_num.wrapping_add(1);
                Ok(Arc::from(self.format_into_scratch()))
            }
            0x02 => {
                self.last_num = r.varuint()?;
                Ok(Arc::from(self.format_into_scratch()))
            }
            0x03 => {
                let len = r.varuint()? as usize;
                let pref = r.utf8_str(len)?;
                self.last_prefix.clear();
                self.last_prefix.push_str(pref);
                self.last_num = r.varuint()?;
                Ok(Arc::from(self.format_into_scratch()))
            }
            0x04 => {
                let len = r.varuint()? as usize;
                Ok(Arc::from(r.utf8_str(len)?))
            }
            _ => Err("invalid reqId tag"),
        }
    }

    #[inline(always)]
    fn read_ref<'s, 'b: 's>(&'s mut self, r: &mut ByteReader<'b>) -> Result<&'s str, &'static str> {
        match r.u8()? {
            0x00 => Ok(""),
            0x01 => {
                self.last_num = self.last_num.wrapping_add(1);
                Ok(self.format_into_scratch())
            }
            0x02 => {
                self.last_num = r.varuint()?;
                Ok(self.format_into_scratch())
            }
            0x03 => {
                let len = r.varuint()? as usize;
                let pref = r.utf8_str(len)?;
                self.last_prefix.clear();
                self.last_prefix.push_str(pref);
                self.last_num = r.varuint()?;
                Ok(self.format_into_scratch())
            }
            0x04 => {
                let len = r.varuint()? as usize;
                r.utf8_str(len)
            }
            _ => Err("invalid reqId tag"),
        }
    }
}

struct InternEncoder {
    dyn_map: HashMap<String, u16>,
    dyn_slots: Vec<String>,
    next_slot: usize,
}

impl InternEncoder {
    #[inline]
    fn new() -> Self {
        Self {
            dyn_map: HashMap::new(),
            dyn_slots: Vec::new(),
            next_slot: INTERN_DYNAMIC_START,
        }
    }

    #[inline]
    fn write(&mut self, out: &mut Vec<u8>, s: &str) {
        if s.is_empty() {
            out.push(0);
            return;
        }
        if let Some(&id) = static_intern_map().get(s) {
            write_varuint(out, ((id as u64) << 1) | 1);
            return;
        }
        if let Some(&id) = self.dyn_map.get(s) {
            write_varuint(out, ((id as u64) << 1) | 1);
            return;
        }
        let byte_len = s.len();
        write_varuint(out, (byte_len as u64) << 1);
        out.extend_from_slice(s.as_bytes());
        if (INTERN_MIN_BYTES..=INTERN_MAX_BYTES).contains(&byte_len) {
            let slot = self.next_slot;
            let idx = slot - INTERN_DYNAMIC_START;
            let owned = s.to_owned();
            if idx < self.dyn_slots.len() {
                let evicted = std::mem::replace(&mut self.dyn_slots[idx], owned.clone());
                self.dyn_map.remove(&evicted);
            } else {
                self.dyn_slots.push(owned.clone());
            }
            self.dyn_map.insert(owned, slot as u16);
            self.next_slot = if slot == INTERN_TABLE_SIZE - 1 {
                INTERN_DYNAMIC_START
            } else {
                slot + 1
            };
        }
    }
}

// ---------------------------------------------------------------------------
// Fast Integer UTC Calendar (Howard Hinnant algorithm)
// ---------------------------------------------------------------------------

#[inline]
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let yr = if m <= 2 { y - 1 } else { y };
    let era = yr.div_euclid(400);
    let yoe = yr - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[inline]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

#[inline]
fn format_iso_ms_buf(ms: i64) -> [u8; 24] {
    let secs = ms.div_euclid(1000);
    let sub_ms = ms.rem_euclid(1000) as u32;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400) as u32;
    let (y, mo, d) = civil_from_days(days);
    let h = sod / 3600;
    let mi = (sod % 3600) / 60;
    let s = sod % 60;
    let y = y.clamp(0, 9999) as u32;
    [
        b'0' + (y / 1000) as u8,
        b'0' + ((y / 100) % 10) as u8,
        b'0' + ((y / 10) % 10) as u8,
        b'0' + (y % 10) as u8,
        b'-',
        b'0' + (mo / 10) as u8,
        b'0' + (mo % 10) as u8,
        b'-',
        b'0' + (d / 10) as u8,
        b'0' + (d % 10) as u8,
        b'T',
        b'0' + (h / 10) as u8,
        b'0' + (h % 10) as u8,
        b':',
        b'0' + (mi / 10) as u8,
        b'0' + (mi % 10) as u8,
        b':',
        b'0' + (s / 10) as u8,
        b'0' + (s % 10) as u8,
        b'.',
        b'0' + (sub_ms / 100) as u8,
        b'0' + ((sub_ms / 10) % 10) as u8,
        b'0' + (sub_ms % 10) as u8,
        b'Z',
    ]
}

#[inline]
fn format_iso_sec_buf(secs: i64) -> [u8; 20] {
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400) as u32;
    let (y, mo, d) = civil_from_days(days);
    let h = sod / 3600;
    let mi = (sod % 3600) / 60;
    let s = sod % 60;
    let y = y.clamp(0, 9999) as u32;
    [
        b'0' + (y / 1000) as u8,
        b'0' + ((y / 100) % 10) as u8,
        b'0' + ((y / 10) % 10) as u8,
        b'0' + (y % 10) as u8,
        b'-',
        b'0' + (mo / 10) as u8,
        b'0' + (mo % 10) as u8,
        b'-',
        b'0' + (d / 10) as u8,
        b'0' + (d % 10) as u8,
        b'T',
        b'0' + (h / 10) as u8,
        b'0' + (h % 10) as u8,
        b':',
        b'0' + (mi / 10) as u8,
        b'0' + (mi % 10) as u8,
        b':',
        b'0' + (s / 10) as u8,
        b'0' + (s % 10) as u8,
        b'Z',
    ]
}

#[inline]
pub(crate) fn format_iso_ms(ms: i64) -> String {
    let buf = format_iso_ms_buf(ms);
    // SAFETY: all 24 bytes are ASCII digits and punctuation.
    unsafe { std::str::from_utf8_unchecked(&buf) }.to_owned()
}

#[inline]
fn format_iso_sec(secs: i64) -> String {
    let buf = format_iso_sec_buf(secs);
    // SAFETY: all 20 bytes are ASCII digits and punctuation.
    unsafe { std::str::from_utf8_unchecked(&buf) }.to_owned()
}

fn parse_iso_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 24
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'.'
        || b[23] != b'Z'
    {
        return None;
    }
    let d2 = |i: usize| -> Option<i64> {
        let a = b[i].checked_sub(b'0')?;
        let c = b[i + 1].checked_sub(b'0')?;
        (a <= 9 && c <= 9).then_some((a * 10 + c) as i64)
    };
    let y = d2(0)? * 100 + d2(2)?;
    let mo = d2(5)?;
    let d = d2(8)?;
    let h = d2(11)?;
    let mi = d2(14)?;
    let se = d2(17)?;
    let ms = d2(20)? * 10 + (b[22].checked_sub(b'0').filter(|&x| x <= 9)? as i64);
    if !(1970..=9999).contains(&y)
        || !(1..=12).contains(&mo)
        || !(1..=31).contains(&d)
        || h > 23
        || mi > 59
        || se > 59
    {
        return None;
    }
    Some((days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se) * 1000 + ms)
}

fn parse_iso_sec(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let d2 = |i: usize| -> Option<i64> {
        let a = b[i].checked_sub(b'0')?;
        let c = b[i + 1].checked_sub(b'0')?;
        (a <= 9 && c <= 9).then_some((a * 10 + c) as i64)
    };
    let y = d2(0)? * 100 + d2(2)?;
    let mo = d2(5)?;
    let d = d2(8)?;
    let h = d2(11)?;
    let mi = d2(14)?;
    let se = d2(17)?;
    if !(1970..=9999).contains(&y)
        || !(1..=12).contains(&mo)
        || !(1..=31).contains(&d)
        || h > 23
        || mi > 59
        || se > 59
    {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se)
}

#[derive(Default)]
struct TimestampState {
    last_ms: i64,
    last_ms_buf: [u8; 24],
    last_ms_valid: bool,
    last_sec: i64,
    last_sec_buf: [u8; 20],
    last_sec_valid: bool,
}

impl TimestampState {
    #[inline]
    fn write(&mut self, out: &mut Vec<u8>, intern: &mut InternEncoder, s: &str) {
        if s.is_empty() {
            out.push(0x00);
            return;
        }
        if s.len() == 24 {
            if self.last_ms_valid && s.as_bytes() == &self.last_ms_buf {
                out.push(0x02);
                return;
            }
            if let Some(ms) = parse_iso_ms(s) {
                let delta = ms - self.last_ms;
                self.last_ms = ms;
                self.last_ms_buf.copy_from_slice(s.as_bytes());
                self.last_ms_valid = true;
                out.push(0x01);
                write_varsint(out, delta);
                return;
            }
        } else if s.len() == 20 {
            if self.last_sec_valid && s.as_bytes() == &self.last_sec_buf {
                out.push(0x05);
                return;
            }
            if let Some(sec) = parse_iso_sec(s) {
                let delta = sec - self.last_sec;
                self.last_sec = sec;
                self.last_sec_buf.copy_from_slice(s.as_bytes());
                self.last_sec_valid = true;
                out.push(0x04);
                write_varsint(out, delta);
                return;
            }
        }
        out.push(0x03);
        intern.write(out, s);
    }

    #[inline(always)]
    fn read_tp(
        &mut self,
        r: &mut ByteReader<'_>,
        intern: &mut InternDecoder,
    ) -> Result<TpTimestamp, &'static str> {
        match r.u8()? {
            0x00 => Ok(TpTimestamp::Empty),
            0x01 => {
                let delta = r.varsint()?;
                self.last_ms = self.last_ms.wrapping_add(delta);
                self.last_ms_valid = false;
                Ok(TpTimestamp::EpochMs(self.last_ms))
            }
            0x02 => Ok(TpTimestamp::EpochMs(self.last_ms)),
            0x03 => Ok(TpTimestamp::Text(intern.read_arc(r)?)),
            0x04 => {
                let delta = r.varsint()?;
                self.last_sec = self.last_sec.wrapping_add(delta);
                self.last_sec_valid = false;
                Ok(TpTimestamp::EpochSec(self.last_sec))
            }
            0x05 => Ok(TpTimestamp::EpochSec(self.last_sec)),
            _ => Err("invalid timestamp tag"),
        }
    }

    #[inline(always)]
    fn read_tp_slot<'a>(
        &mut self,
        r: &mut ByteReader<'a>,
        intern: &mut InternDecoder,
    ) -> Result<TpTimestampSlot<'a>, &'static str> {
        match r.u8()? {
            0x00 => Ok(TpTimestampSlot::Empty),
            0x01 => {
                let delta = r.varsint()?;
                self.last_ms = self.last_ms.wrapping_add(delta);
                self.last_ms_valid = false;
                Ok(TpTimestampSlot::EpochMs(self.last_ms))
            }
            0x02 => Ok(TpTimestampSlot::EpochMs(self.last_ms)),
            0x03 => Ok(TpTimestampSlot::Text(intern.read_ref(r)?)),
            0x04 => {
                let delta = r.varsint()?;
                self.last_sec = self.last_sec.wrapping_add(delta);
                self.last_sec_valid = false;
                Ok(TpTimestampSlot::EpochSec(self.last_sec))
            }
            0x05 => Ok(TpTimestampSlot::EpochSec(self.last_sec)),
            _ => Err("invalid timestamp tag"),
        }
    }

    #[inline(always)]
    fn read(
        &mut self,
        r: &mut ByteReader<'_>,
        intern: &mut InternDecoder,
    ) -> Result<String, &'static str> {
        match r.u8()? {
            0x00 => Ok(String::new()),
            0x01 => {
                let delta = r.varsint()?;
                self.last_ms = self.last_ms.wrapping_add(delta);
                self.last_ms_buf = format_iso_ms_buf(self.last_ms);
                self.last_ms_valid = true;
                // SAFETY: all 24 bytes are ASCII digits and punctuation.
                Ok(unsafe { std::str::from_utf8_unchecked(&self.last_ms_buf) }.to_owned())
            }
            0x02 => {
                if !self.last_ms_valid {
                    self.last_ms_buf = format_iso_ms_buf(self.last_ms);
                    self.last_ms_valid = true;
                }
                Ok(unsafe { std::str::from_utf8_unchecked(&self.last_ms_buf) }.to_owned())
            }
            0x03 => intern.read_str(r),
            0x04 => {
                let delta = r.varsint()?;
                self.last_sec = self.last_sec.wrapping_add(delta);
                self.last_sec_buf = format_iso_sec_buf(self.last_sec);
                self.last_sec_valid = true;
                Ok(unsafe { std::str::from_utf8_unchecked(&self.last_sec_buf) }.to_owned())
            }
            0x05 => {
                if !self.last_sec_valid {
                    self.last_sec_buf = format_iso_sec_buf(self.last_sec);
                    self.last_sec_valid = true;
                }
                Ok(unsafe { std::str::from_utf8_unchecked(&self.last_sec_buf) }.to_owned())
            }
            _ => Err("invalid timestamp tag"),
        }
    }
}

#[derive(Clone, Copy)]
enum TpTimestampSlot<'a> {
    Empty,
    EpochMs(i64),
    EpochSec(i64),
    Text(InternSlotRef<'a>),
}

impl<'a> TpTimestampSlot<'a> {
    #[inline(always)]
    fn resolve(self, intern: &'a InternDecoder) -> TpTimestampRef<'a> {
        match self {
            Self::Empty => TpTimestampRef::Empty,
            Self::EpochMs(ms) => TpTimestampRef::EpochMs(ms),
            Self::EpochSec(sec) => TpTimestampRef::EpochSec(sec),
            Self::Text(slot) => TpTimestampRef::Text(intern.resolve(slot)),
        }
    }
}

// ---------------------------------------------------------------------------
// TPV: Turbopaseo Packed Value
// ---------------------------------------------------------------------------

const TPV_NULL: u8 = 0x00;
const TPV_FALSE: u8 = 0x01;
const TPV_TRUE: u8 = 0x02;
const TPV_POS_INT: u8 = 0x03;
const TPV_NEG_INT: u8 = 0x04;
const TPV_F64: u8 = 0x05;
const TPV_RAW_STR: u8 = 0x06;
const TPV_INTERN_STR: u8 = 0x07;
const TPV_ARRAY: u8 = 0x08;
const TPV_OBJECT: u8 = 0x09;
const TPV_BYTES: u8 = 0x0a;
const TPV_SMALL_INT_BASE: u8 = 0x10;
const TPV_SHORT_ARR_BASE: u8 = 0x30;
const TPV_SHORT_OBJ_BASE: u8 = 0x40;

fn write_tpv(out: &mut Vec<u8>, intern: &mut InternEncoder, value: &Value) {
    match value {
        Value::Null => out.push(TPV_NULL),
        Value::Bool(false) => out.push(TPV_FALSE),
        Value::Bool(true) => out.push(TPV_TRUE),
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                if u <= 31 {
                    out.push(TPV_SMALL_INT_BASE + u as u8);
                } else {
                    out.push(TPV_POS_INT);
                    write_varuint(out, u);
                }
            } else if let Some(i) = n.as_i64() {
                if (0..=31).contains(&i) {
                    out.push(TPV_SMALL_INT_BASE + i as u8);
                } else if i >= 0 {
                    out.push(TPV_POS_INT);
                    write_varuint(out, i as u64);
                } else {
                    out.push(TPV_NEG_INT);
                    write_varuint(out, (-1i128 - i as i128) as u64);
                }
            } else if let Some(f) = n.as_f64() {
                out.push(TPV_F64);
                out.extend_from_slice(&f.to_le_bytes());
            } else {
                out.push(TPV_NULL);
            }
        }
        Value::String(s) => {
            if s.len() <= 128 {
                out.push(TPV_INTERN_STR);
                intern.write(out, s);
            } else {
                out.push(TPV_RAW_STR);
                write_raw_str(out, s);
            }
        }
        Value::Array(arr) => {
            if arr.len() < 16 {
                out.push(TPV_SHORT_ARR_BASE + arr.len() as u8);
            } else {
                out.push(TPV_ARRAY);
                write_varuint(out, arr.len() as u64);
            }
            for v in arr {
                write_tpv(out, intern, v);
            }
        }
        Value::Object(map) => {
            if map.len() < 16 {
                out.push(TPV_SHORT_OBJ_BASE + map.len() as u8);
            } else {
                out.push(TPV_OBJECT);
                write_varuint(out, map.len() as u64);
            }
            for (k, v) in map {
                intern.write(out, k);
                write_tpv(out, intern, v);
            }
        }
    }
}

fn read_tpv(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
    depth: u8,
) -> Result<Value, &'static str> {
    if depth > 64 {
        return Err("tpv nesting too deep");
    }
    let tag = r.u8()?;
    if (TPV_SMALL_INT_BASE..=TPV_SMALL_INT_BASE + 31).contains(&tag) {
        return Ok(Value::Number(Number::from((tag - TPV_SMALL_INT_BASE) as u64)));
    }
    if (TPV_SHORT_ARR_BASE..=TPV_SHORT_ARR_BASE + 15).contains(&tag) {
        let len = (tag - TPV_SHORT_ARR_BASE) as usize;
        let mut arr = Vec::with_capacity(len);
        for _ in 0..len {
            arr.push(read_tpv(r, intern, depth + 1)?);
        }
        return Ok(Value::Array(arr));
    }
    if (TPV_SHORT_OBJ_BASE..=TPV_SHORT_OBJ_BASE + 15).contains(&tag) {
        let len = (tag - TPV_SHORT_OBJ_BASE) as usize;
        let mut map = Map::with_capacity(len);
        for _ in 0..len {
            let k = intern.read_str(r)?;
            let v = read_tpv(r, intern, depth + 1)?;
            map.insert(k, v);
        }
        return Ok(Value::Object(map));
    }
    match tag {
        TPV_NULL => Ok(Value::Null),
        TPV_FALSE => Ok(Value::Bool(false)),
        TPV_TRUE => Ok(Value::Bool(true)),
        TPV_POS_INT => Ok(Value::Number(Number::from(r.varuint()?))),
        TPV_NEG_INT => {
            let v = r.varuint()?;
            let signed = -1i64.checked_sub(v as i64).ok_or("neg int overflow")?;
            Ok(Value::Number(Number::from(signed)))
        }
        TPV_F64 => {
            let f = r.f64()?;
            Ok(Number::from_f64(f).map_or(Value::Null, Value::Number))
        }
        TPV_RAW_STR => Ok(Value::String(r.raw_str()?)),
        TPV_INTERN_STR => Ok(Value::String(intern.read_str(r)?)),
        TPV_ARRAY => {
            let len = r.varuint()? as usize;
            if len > 1_000_000 {
                return Err("tpv array too large");
            }
            let mut arr = Vec::with_capacity(len.min(4096));
            for _ in 0..len {
                arr.push(read_tpv(r, intern, depth + 1)?);
            }
            Ok(Value::Array(arr))
        }
        TPV_OBJECT => {
            let len = r.varuint()? as usize;
            if len > 1_000_000 {
                return Err("tpv object too large");
            }
            let mut map = Map::with_capacity(len.min(4096));
            for _ in 0..len {
                let k = intern.read_str(r)?;
                let v = read_tpv(r, intern, depth + 1)?;
                map.insert(k, v);
            }
            Ok(Value::Object(map))
        }
        TPV_BYTES => {
            let len = r.varuint()? as usize;
            let bytes = r.slice(len)?;
            Ok(Value::Array(bytes.iter().map(|&b| Value::from(b)).collect()))
        }
        _ => Err("invalid tpv tag"),
    }
}

// ---------------------------------------------------------------------------
// Typed Struct Decoders
// ---------------------------------------------------------------------------

fn read_project_descriptor(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
) -> Result<ProjectDescriptor, &'static str> {
    let mask = r.u8()?;
    let project_id = intern.read_str(r)?;
    let project_display_name = intern.read_str(r)?;
    let project_root_path = intern.read_str(r)?;
    let project_custom_name = if mask & (1 << 0) != 0 { Some(intern.read_str(r)?) } else { None };
    let project_icon_revision = if mask & (1 << 1) != 0 { Some(intern.read_str(r)?) } else { None };
    let project_custom_icon_revision =
        if mask & (1 << 2) != 0 { Some(intern.read_str(r)?) } else { None };
    let project_kind = if mask & (1 << 3) != 0 { Some(intern.read_str(r)?) } else { None };
    Ok(ProjectDescriptor {
        project_id,
        project_display_name,
        project_custom_name,
        project_icon_revision,
        project_custom_icon_revision,
        project_root_path,
        project_kind,
    })
}

fn read_project_placement(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
) -> Result<ProjectPlacement, &'static str> {
    let mask = r.u8()?;
    let project_key = if mask & (1 << 0) != 0 { Some(intern.read_str(r)?) } else { None };
    let project_name = if mask & (1 << 1) != 0 { Some(intern.read_str(r)?) } else { None };
    let workspace_name = if mask & (1 << 2) != 0 { Some(intern.read_str(r)?) } else { None };
    let id = if mask & (1 << 3) != 0 { Some(intern.read_str(r)?) } else { None };
    let name = if mask & (1 << 4) != 0 { Some(intern.read_str(r)?) } else { None };
    let path = if mask & (1 << 5) != 0 { Some(intern.read_str(r)?) } else { None };
    let cwd = if mask & (1 << 6) != 0 { Some(intern.read_str(r)?) } else { None };
    let checkout = if mask & (1 << 7) != 0 {
        Some(Checkout { main_repo_root: Some(intern.read_str(r)?) })
    } else {
        None
    };
    Ok(ProjectPlacement {
        project_key,
        project_name,
        workspace_name,
        id,
        name,
        path,
        cwd,
        checkout,
    })
}

fn read_forge_runtime(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
) -> Result<ForgeRuntime, &'static str> {
    if r.u8()? == 0 {
        return Ok(ForgeRuntime { pull_request: None });
    }
    let f = r.u8()?;
    let number = if f & (1 << 0) != 0 { Some(r.varuint()?) } else { None };
    let is_merged = f & (1 << 1) != 0;
    let is_draft = if f & (1 << 2) != 0 { Some(f & (1 << 3) != 0) } else { None };
    let url = intern.read_str(r)?;
    let title = r.raw_str()?;
    let state = intern.read_str(r)?;
    let base_ref_name = intern.read_str(r)?;
    let head_ref_name = intern.read_str(r)?;
    let mergeable = if f & (1 << 4) != 0 { Some(intern.read_str(r)?) } else { None };
    let checks = if f & (1 << 5) != 0 {
        let count = r.varuint()? as usize;
        let mut out = Vec::with_capacity(count.min(256));
        for _ in 0..count {
            let cf = r.u8()?;
            let name = intern.read_str(r)?;
            let status = intern.read_str(r)?;
            let curl = if cf & 1 != 0 { Some(intern.read_str(r)?) } else { None };
            let duration = if cf & 2 != 0 { Some(intern.read_str(r)?) } else { None };
            out.push(PullRequestCheck { name, status, url: curl, duration });
        }
        Some(out)
    } else {
        None
    };
    let checks_status = if f & (1 << 6) != 0 { Some(intern.read_str(r)?) } else { None };
    let review_decision = if f & (1 << 7) != 0 { Some(intern.read_str(r)?) } else { None };
    Ok(ForgeRuntime {
        pull_request: Some(Box::new(PullRequest {
            number,
            url,
            title,
            state,
            base_ref_name,
            head_ref_name,
            is_merged,
            is_draft,
            mergeable,
            checks,
            checks_status,
            review_decision,
        })),
    })
}

#[inline]
fn read_usage(r: &mut ByteReader<'_>) -> Result<AgentUsage, &'static str> {
    let mask = r.u8()?;
    Ok(AgentUsage {
        input_tokens: if mask & (1 << 0) != 0 { Some(r.varuint()?) } else { None },
        output_tokens: if mask & (1 << 1) != 0 { Some(r.varuint()?) } else { None },
        cache_read_input_tokens: if mask & (1 << 2) != 0 { Some(r.varuint()?) } else { None },
        total_cost_usd: if mask & (1 << 3) != 0 { Some(r.f64()?) } else { None },
        context_window_used_tokens: if mask & (1 << 4) != 0 { Some(r.varuint()?) } else { None },
        context_window_max_tokens: if mask & (1 << 5) != 0 { Some(r.varuint()?) } else { None },
    })
}

fn read_tool_call_detail(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
) -> Result<ToolCallDetail, &'static str> {
    let kind = intern.read_str(r)?;
    let mask = r.varuint()?;
    let mut d = ToolCallDetail { kind, ..Default::default() };
    if mask & (1 << 0) != 0 { d.command = Some(r.raw_str()?); }
    if mask & (1 << 1) != 0 {
        let mode = r.u8()?;
        d.output = if mode == 0 {
            Some(r.raw_str()?)
        } else {
            let v = read_tpv(r, intern, 0)?;
            if v.is_null() { None } else { Some(format_readable_value(&v)) }
        };
    }
    if mask & (1 << 2) != 0 { d.exit_code = Some(r.varsint()?); }
    if mask & (1 << 3) != 0 { d.file_path = Some(intern.read_str(r)?); }
    if mask & (1 << 4) != 0 { d.path = Some(intern.read_str(r)?); }
    if mask & (1 << 5) != 0 { d.old_string = Some(r.raw_str()?); }
    if mask & (1 << 6) != 0 { d.new_string = Some(r.raw_str()?); }
    if mask & (1 << 7) != 0 { d.unified_diff = Some(r.raw_str()?); }
    if mask & (1 << 8) != 0 { d.content = Some(r.raw_str()?); }
    if mask & (1 << 9) != 0 { d.result = Some(r.raw_str()?); }
    if mask & (1 << 10) != 0 { d.query = Some(r.raw_str()?); }
    if mask & (1 << 11) != 0 { d.pattern = Some(r.raw_str()?); }
    if mask & (1 << 12) != 0 { d.url = Some(intern.read_str(r)?); }
    if mask & (1 << 13) != 0 { d.text = Some(r.raw_str()?); }
    if mask & (1 << 14) != 0 { d.summary = Some(r.raw_str()?); }
    if mask & (1 << 15) != 0 { d.label = Some(intern.read_str(r)?); }
    if mask & (1 << 16) != 0 { d.description = Some(r.raw_str()?); }
    if mask & (1 << 17) != 0 { d.sub_agent_type = Some(intern.read_str(r)?); }
    if mask & (1 << 18) != 0 { d.child_session_id = Some(intern.read_str(r)?); }
    if mask & (1 << 19) != 0 { d.branch_name = Some(intern.read_str(r)?); }
    if mask & (1 << 20) != 0 { d.icon = Some(intern.read_str(r)?); }
    if mask & (1 << 21) != 0 {
        let v = read_tpv(r, intern, 0)?;
        if !v.is_null() {
            d.input = Some(ToolInput::from(v));
        }
    }
    Ok(d)
}

fn read_timeline_item(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
) -> Result<TimelineItem, &'static str> {
    match r.u8()? {
        0 => {
            let flags = r.u8()?;
            let text = r.raw_str()?;
            let message_id = if flags & 1 != 0 { Some(intern.read_str(r)?) } else { None };
            let client_message_id = if flags & 2 != 0 { Some(intern.read_str(r)?) } else { None };
            let images = if flags & 4 != 0 {
                let count = (r.varuint()? as usize).min(256);
                let mut imgs = Vec::with_capacity(count);
                for _ in 0..count {
                    let id = intern.read_str(r)?;
                    let file_name = intern.read_str(r)?;
                    let mime_type = intern.read_str(r)?;
                    let size = r.varuint()?;
                    let path = intern.read_str(r)?;
                    imgs.push(crate::protocol::UploadedImage {
                        id,
                        file_name,
                        mime_type,
                        size,
                        path,
                    });
                }
                imgs
            } else {
                Vec::new()
            };
            Ok(TimelineItem::UserMessage {
                text,
                message_id,
                client_message_id,
                images,
            })
        }
        1 => {
            let flags = r.u8()?;
            let text = r.raw_str()?;
            let message_id = if flags & 1 != 0 { Some(intern.read_str(r)?) } else { None };
            Ok(TimelineItem::AssistantMessage { text, message_id })
        }
        2 => Ok(TimelineItem::Reasoning { text: r.raw_str()? }),
        3 => {
            let flags = r.u8()?;
            let call_id = intern.read_str(r)?;
            let name = intern.read_str(r)?;
            let status = intern.read_str(r)?;
            let mcp = if flags & 1 != 0 {
                Some(McpTool { server: intern.read_str(r)?, tool: intern.read_str(r)? })
            } else {
                None
            };
            let error = if flags & 2 != 0 { Some(read_tpv(r, intern, 0)?) } else { None };
            let detail = if flags & 4 != 0 { Some(read_tool_call_detail(r, intern)?) } else { None };
            let metadata = if flags & 8 != 0 { Some(read_tpv(r, intern, 0)?) } else { None };
            Ok(TimelineItem::ToolCall {
                call_id,
                name,
                mcp,
                status,
                error,
                detail,
                metadata,
            })
        }
        4 => {
            let count = r.varuint()? as usize;
            let mut items = Vec::with_capacity(count.min(1024));
            for _ in 0..count {
                let f = r.u8()?;
                let text = r.raw_str()?;
                let status = if f & 2 != 0 { Some(intern.read_str(r)?) } else { None };
                items.push(TodoItem { text, completed: f & 1 != 0, status });
            }
            Ok(TimelineItem::Todo { items })
        }
        5 => Ok(TimelineItem::Error { message: r.raw_str()? }),
        6 => Ok(TimelineItem::Notification {
            level: intern.read_str(r)?,
            message: r.raw_str()?,
        }),
        7 => Ok(TimelineItem::Compaction { status: intern.read_str(r)?, trigger: None, pre_tokens: None }),
        8 => Ok(TimelineItem::ProviderSwitch {
            from_provider: intern.read_str(r)?,
            to_provider: intern.read_str(r)?,
        }),
        9 => Ok(TimelineItem::Plugin {
            id: intern.read_str(r)?,
            plugin_id: intern.read_str(r)?,
            kind: intern.read_str(r)?,
            data: read_tpv(r, intern, 0)?,
        }),
        10 => {
            let _ = read_tpv(r, intern, 0)?;
            Ok(TimelineItem::Other)
        }
        _ => Err("invalid timeline item kind"),
    }
}

fn read_agent_metrics(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
) -> Result<Vec<AgentMetric>, &'static str> {
    let count = r.varuint()? as usize;
    if count > 256 {
        return Err("too many agent metrics");
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let flags = r.u8()?;
        let label = intern.read_str(r)?;
        let value = r.raw_str()?;
        let tone = if flags & 1 != 0 { Some(intern.read_str(r)?) } else { None };
        out.push(AgentMetric { label, value, tone });
    }
    Ok(out)
}

#[inline(always)]
fn read_compact_status_arc(
    r: &mut ByteReader<'_>,
    intern: &mut InternDecoder,
) -> Result<Arc<str>, &'static str> {
    static STATUS_ARCS: OnceLock<[Arc<str>; 14]> = OnceLock::new();
    let code = r.u8()?;
    if (code as usize) < COMPACT_STATUS.len() {
        let arcs = STATUS_ARCS.get_or_init(|| std::array::from_fn(|i| Arc::from(COMPACT_STATUS[i])));
        return Ok(Arc::clone(&arcs[code as usize]));
    }
    if code == 0xff {
        return intern.read_arc(r);
    }
    Err("invalid compact status code")
}

#[inline(always)]
fn read_compact_status_ref<'a>(
    r: &mut ByteReader<'a>,
    intern: &mut InternDecoder,
) -> Result<InternSlotRef<'a>, &'static str> {
    let code = r.u8()?;
    if (code as usize) < COMPACT_STATUS.len() {
        return Ok(InternSlotRef::Static(COMPACT_STATUS[code as usize]));
    }
    if code == 0xff {
        return intern.read_ref(r);
    }
    Err("invalid compact status code")
}

// ---------------------------------------------------------------------------
// Client-Side TP1/TP3 Session Codec
// ---------------------------------------------------------------------------

/// Optional Zstd frame decompressor hook registered by desktop hosts (avoids pulling `ruzstd` into mobile).
pub type TpZstdDecoder = fn(&[u8], &mut Vec<u8>, usize) -> Result<(), &'static str>;

pub struct TurbopaseoClientSession {
    version: u8,
    rx_intern: InternDecoder,
    tx_intern: InternEncoder,
    rx_ts: TimestampState,
    tx_ts: TimestampState,
    rx_req_id: ReqIdState,
    tx_req_id: ReqIdState,

    // TP3 dense O(1) entity slot tables (lockstep with server agentSlots / wsSlots)
    agent_slots: Vec<Arc<str>>,
    ws_slots: Vec<Arc<str>>,

    // Stream delta state (matches server lastStream*, shared via Arc<str> / TpTimestamp)
    last_stream_agent_id: Arc<str>,
    last_stream_epoch: Arc<str>,
    last_stream_seq: u64,
    last_stream_has_seq: bool,
    last_stream_ts: TpTimestamp,
    last_stream_msg_id: Arc<str>,

    // Lazy zlib engines (only initialized if a deflate frame is ever sent/received)
    inflater: Option<Decompress>,
    deflater: Option<Compress>,
    rx_lz4_stream: Option<Lz4StreamDecoder>,
    tx_lz4_stream: Option<Lz4StreamEncoder>,
    zstd_decoder: Option<TpZstdDecoder>,
    decomp_buf: Vec<u8>,
    tx_buf: Vec<u8>,
    comp_buf: Vec<u8>,
}

impl Default for TurbopaseoClientSession {
    fn default() -> Self {
        Self::new()
    }
}

impl TurbopaseoClientSession {
    pub fn new() -> Self {
        Self::with_version(TURBOPASEO_PROTOCOL_VERSION)
    }

    pub fn with_version(version: u8) -> Self {
        let empty = empty_arc();
        Self {
            version: if version >= TURBOPASEO_PROTOCOL_VERSION {
                TURBOPASEO_PROTOCOL_VERSION
            } else {
                TURBOPASEO_PROTOCOL_VERSION_V1
            },
            rx_intern: InternDecoder::new(),
            tx_intern: InternEncoder::new(),
            rx_ts: TimestampState::default(),
            tx_ts: TimestampState::default(),
            rx_req_id: ReqIdState::default(),
            tx_req_id: ReqIdState::default(),
            agent_slots: Vec::new(),
            ws_slots: Vec::new(),
            last_stream_agent_id: Arc::clone(&empty),
            last_stream_epoch: Arc::clone(&empty),
            last_stream_seq: 0,
            last_stream_has_seq: false,
            last_stream_ts: TpTimestamp::Empty,
            last_stream_msg_id: empty,
            inflater: None,
            deflater: None,
            rx_lz4_stream: None,
            tx_lz4_stream: None,
            zstd_decoder: None,
            decomp_buf: Vec::new(),
            tx_buf: Vec::new(),
            comp_buf: Vec::new(),
        }
    }

    pub fn set_zstd_decoder(&mut self, decoder: TpZstdDecoder) {
        self.zstd_decoder = Some(decoder);
    }

    #[inline(always)]
    pub fn version(&self) -> u8 {
        self.version
    }

    #[inline(always)]
    pub fn is_tp_frame(frame: &[u8]) -> bool {
        frame.len() >= 2 && frame[0] == TP_MAGIC
    }

    /// Decode a TP1/TP3 binary frame into `out`, reusing caller's Vec capacity.
    #[inline]
    pub fn decode_frame(
        &mut self,
        frame: &[u8],
        out: &mut Vec<TpInboundMessage>,
    ) -> Result<(), &'static str> {
        if frame.len() < 3 || frame[0] != TP_MAGIC {
            return Err("invalid TP frame header");
        }
        let flags = frame[1];
        let allowed = if self.version >= 3 { 0x7f } else { 0x07 };
        if (flags & !allowed) != 0 {
            return Err("unknown TP frame flags");
        }
        let comp = flags & TP_COMP_MASK;
        let is_batch = (flags & TP_FLAG_BATCH) != 0;
        let use_dict = (flags & TP_FLAG_STREAM_DICT) != 0;
        let is_stateless = (flags & TP_FLAG_STATELESS_INTERN) != 0;
        let is_zstd = (flags & TP_FLAG_ZSTD) != 0;
        if is_zstd && comp != TP_COMP_DEFLATE_DICT {
            return Err("invalid TP zstd flags");
        }

        let saved_stateless = self.rx_intern.stateless;
        let saved_req = if is_stateless {
            self.rx_intern.stateless = true;
            Some(std::mem::take(&mut self.rx_req_id))
        } else {
            None
        };
        let saved_ts = if is_stateless {
            Some(std::mem::take(&mut self.rx_ts))
        } else {
            None
        };
        let res = match comp {
            TP_COMP_NONE => {
                if use_dict {
                    self.rx_lz4_stream
                        .get_or_insert_with(Lz4StreamDecoder::new)
                        .append_history(&frame[2..]);
                }
                let mut r = ByteReader::new(&frame[2..]);
                self.decode_payload(&mut r, is_batch, out)
            }
            TP_COMP_LZ4 => {
                let mut hdr = ByteReader::new(&frame[2..]);
                let raw_len = hdr.varuint()? as usize;
                if raw_len > TP_MAX_FRAME_BYTES {
                    return Err("TP decompressed frame exceeds limit");
                }
                let compressed = &frame[2 + hdr.pos..];
                let mut buf = std::mem::take(&mut self.decomp_buf);
                let decomp_res = if use_dict {
                    self.rx_lz4_stream
                        .get_or_insert_with(Lz4StreamDecoder::new)
                        .decompress_and_advance(compressed, &mut buf, raw_len)
                } else {
                    lz4_decompress_block(compressed, &mut buf, raw_len)
                };
                let result = decomp_res.and_then(|()| {
                    let mut r = ByteReader::new(&buf[..raw_len]);
                    self.decode_payload(&mut r, is_batch, out)
                });
                self.decomp_buf = buf;
                result
            }
            TP_COMP_DEFLATE_RAW | TP_COMP_DEFLATE_DICT => {
                let mut hdr = ByteReader::new(&frame[2..]);
                let raw_len = hdr.varuint()? as usize;
                if raw_len > TP_MAX_FRAME_BYTES {
                    return Err("TP decompressed frame exceeds limit");
                }
                let compressed = &frame[2 + hdr.pos..];
                if is_zstd {
                    let Some(decode_zstd) = self.zstd_decoder else {
                        return Err("TP zstd decoder unavailable");
                    };
                    decode_zstd(compressed, &mut self.decomp_buf, raw_len)?;
                } else if comp == TP_COMP_DEFLATE_DICT {
                    self.inflate_raw_dict(compressed, raw_len)?;
                } else {
                    self.inflate_raw(compressed, raw_len)?;
                }
                wire_telemetry_record_uncompressed(raw_len);
                let buf = std::mem::take(&mut self.decomp_buf);
                let result = {
                    let mut r = ByteReader::new(&buf[..raw_len]);
                    self.decode_payload(&mut r, is_batch, out)
                };
                self.decomp_buf = buf;
                result
            }
            _ => Err("unsupported TP compression"),
        };
        if let Some(prev) = saved_req {
            self.rx_req_id = prev;
        }
        if let Some(prev) = saved_ts {
            self.rx_ts = prev;
        }
        self.rx_intern.stateless = saved_stateless;
        res
    }

    fn inflate_raw(&mut self, input: &[u8], expected_len: usize) -> Result<(), &'static str> {
        let inflater = self.inflater.get_or_insert_with(|| Decompress::new(false));
        inflater.reset(false);
        self.decomp_buf.clear();
        self.decomp_buf.reserve(expected_len);
        // SAFETY: `decompress_vec` writes into spare capacity and updates `len`.
        let status = inflater
            .decompress_vec(input, &mut self.decomp_buf, FlushDecompress::Finish)
            .map_err(|_| "TP1 raw inflate failed")?;
        if status != Status::StreamEnd || self.decomp_buf.len() != expected_len {
            return Err("TP1 raw inflate size mismatch");
        }
        Ok(())
    }

    fn inflate_raw_dict(&mut self, input: &[u8], expected_len: usize) -> Result<(), &'static str> {
        let inflater = self.inflater.get_or_insert_with(|| Decompress::new(false));
        inflater.reset(false);
        inflater
            .set_dictionary(TP3_STATIC_DICT)
            .map_err(|_| "TP3 dict inflate set_dictionary failed")?;
        self.decomp_buf.clear();
        self.decomp_buf.reserve(expected_len);
        let status = inflater
            .decompress_vec(input, &mut self.decomp_buf, FlushDecompress::Finish)
            .map_err(|_| "TP3 dict inflate failed")?;
        if status != Status::StreamEnd || self.decomp_buf.len() != expected_len {
            return Err("TP3 dict inflate size mismatch");
        }
        Ok(())
    }

    #[inline]
    fn decode_payload(
        &mut self,
        r: &mut ByteReader<'_>,
        is_batch: bool,
        out: &mut Vec<TpInboundMessage>,
    ) -> Result<(), &'static str> {
        self.rx_intern.compact_arena();
        if is_batch {
            let count = r.varuint()? as usize;
            if count > 4096 {
                return Err("TP1 batch too large");
            }
            out.reserve(count);
            for _ in 0..count {
                out.push(self.read_s2c_message(r)?);
            }
        } else {
            out.push(self.read_s2c_message(r)?);
        }
        if r.remaining() != 0 {
            return Err("trailing bytes in TP1 frame");
        }
        Ok(())
    }

    /// Zero-allocation streaming visitor decode for TP1/TP3 frames.
    /// Hot messages (`Pong`, `AgentStreamText`, `AgentFastDelta`, `WorkspaceFastDelta`,
    /// `TerminalOutput`, `RawBinary`) are passed with borrowed `&str`/`&[u8]` slices directly
    /// from the frame buffer / intern arena / slot table.
    #[inline]
    pub fn decode_frame_ref(
        &mut self,
        frame: &[u8],
        mut on_msg: impl FnMut(TpInboundRef<'_>),
    ) -> Result<(), &'static str> {
        if frame.len() < 3 || frame[0] != TP_MAGIC {
            return Err("invalid TP frame header");
        }
        let flags = frame[1];
        let allowed = if self.version >= 3 { 0x7f } else { 0x07 };
        if (flags & !allowed) != 0 {
            return Err("unknown TP frame flags");
        }
        let comp = flags & TP_COMP_MASK;
        let is_batch = (flags & TP_FLAG_BATCH) != 0;
        let use_dict = (flags & TP_FLAG_STREAM_DICT) != 0;
        let is_stateless = (flags & TP_FLAG_STATELESS_INTERN) != 0;
        let is_zstd = (flags & TP_FLAG_ZSTD) != 0;
        if is_zstd && comp != TP_COMP_DEFLATE_DICT {
            return Err("invalid TP zstd flags");
        }

        let saved_stateless = self.rx_intern.stateless;
        let saved_req = if is_stateless {
            self.rx_intern.stateless = true;
            Some(std::mem::take(&mut self.rx_req_id))
        } else {
            None
        };
        let saved_ts = if is_stateless {
            Some(std::mem::take(&mut self.rx_ts))
        } else {
            None
        };
        let res = match comp {
            TP_COMP_NONE => {
                wire_telemetry_record_uncompressed(frame.len().saturating_sub(2));
                if use_dict {
                    self.rx_lz4_stream
                        .get_or_insert_with(Lz4StreamDecoder::new)
                        .append_history(&frame[2..]);
                }
                let mut r = ByteReader::new(&frame[2..]);
                self.decode_payload_ref(&mut r, is_batch, &mut on_msg)
            }
            TP_COMP_LZ4 => {
                let mut hdr = ByteReader::new(&frame[2..]);
                let raw_len = hdr.varuint()? as usize;
                if raw_len > TP_MAX_FRAME_BYTES {
                    return Err("TP decompressed frame exceeds limit");
                }
                let compressed = &frame[2 + hdr.pos..];
                let mut buf = std::mem::take(&mut self.decomp_buf);
                let decomp_res = if use_dict {
                    self.rx_lz4_stream
                        .get_or_insert_with(Lz4StreamDecoder::new)
                        .decompress_and_advance(compressed, &mut buf, raw_len)
                } else {
                    lz4_decompress_block(compressed, &mut buf, raw_len)
                };
                let result = decomp_res.and_then(|()| {
                    wire_telemetry_record_uncompressed(raw_len);
                    let mut r = ByteReader::new(&buf[..raw_len]);
                    self.decode_payload_ref(&mut r, is_batch, &mut on_msg)
                });
                self.decomp_buf = buf;
                result
            }
            TP_COMP_DEFLATE_RAW | TP_COMP_DEFLATE_DICT => {
                let mut hdr = ByteReader::new(&frame[2..]);
                let raw_len = hdr.varuint()? as usize;
                if raw_len > TP_MAX_FRAME_BYTES {
                    return Err("TP decompressed frame exceeds limit");
                }
                let compressed = &frame[2 + hdr.pos..];
                if is_zstd {
                    let Some(decode_zstd) = self.zstd_decoder else {
                        return Err("TP zstd decoder unavailable");
                    };
                    decode_zstd(compressed, &mut self.decomp_buf, raw_len)?;
                } else if comp == TP_COMP_DEFLATE_DICT {
                    self.inflate_raw_dict(compressed, raw_len)?;
                } else {
                    self.inflate_raw(compressed, raw_len)?;
                }
                wire_telemetry_record_uncompressed(raw_len);
                let buf = std::mem::take(&mut self.decomp_buf);
                let result = {
                    let mut r = ByteReader::new(&buf[..raw_len]);
                    self.decode_payload_ref(&mut r, is_batch, &mut on_msg)
                };
                self.decomp_buf = buf;
                result
            }
            _ => Err("unsupported TP compression"),
        };
        if let Some(prev) = saved_req {
            self.rx_req_id = prev;
        }
        if let Some(prev) = saved_ts {
            self.rx_ts = prev;
        }
        self.rx_intern.stateless = saved_stateless;
        res
    }

    #[inline]
    fn decode_payload_ref(
        &mut self,
        r: &mut ByteReader<'_>,
        is_batch: bool,
        on_msg: &mut impl FnMut(TpInboundRef<'_>),
    ) -> Result<(), &'static str> {
        self.rx_intern.compact_arena();
        if is_batch {
            let count = r.varuint()? as usize;
            if count > 4096 {
                return Err("TP1 batch too large");
            }
            for _ in 0..count {
                self.read_s2c_message_ref(r, on_msg)?;
            }
        } else {
            self.read_s2c_message_ref(r, on_msg)?;
        }
        if r.remaining() != 0 {
            return Err("trailing bytes in TP1 frame");
        }
        Ok(())
    }

    #[inline]
    fn read_s2c_message_ref(
        &mut self,
        r: &mut ByteReader<'_>,
        on_msg: &mut impl FnMut(TpInboundRef<'_>),
    ) -> Result<(), &'static str> {
        let op = r.u8()?;
        match op {
            s2c::PONG => {
                let client_sent_at;
                let server_timestamp;
                let req_id = self.rx_req_id.read_ref(r)?;
                client_sent_at = r.varuint()?;
                let delta = r.varsint()?;
                server_timestamp = (client_sent_at as i64).saturating_add(delta).max(0) as u64;
                on_msg(TpInboundRef::Pong {
                    request_id: req_id,
                    client_sent_at,
                    server_timestamp,
                });
                Ok(())
            }
            s2c::AGENT_STREAM_TEXT => {
                let sf = r.u8()?;
                let kind = sf & 3;
                if sf & (1 << 2) != 0 {
                    self.last_stream_agent_id = self.rx_intern.read_arc(r)?;
                }
                if sf & (1 << 3) != 0 {
                    self.last_stream_epoch = self.rx_intern.read_arc(r)?;
                }
                if sf & (1 << 4) != 0 {
                    let seq_plus_one = r.varuint()?;
                    if seq_plus_one == 0 {
                        self.last_stream_has_seq = false;
                        self.last_stream_seq = 0;
                    } else {
                        self.last_stream_has_seq = true;
                        self.last_stream_seq = seq_plus_one - 1;
                    }
                } else if self.last_stream_has_seq {
                    self.last_stream_seq = self.last_stream_seq.saturating_add(1);
                }
                if sf & (1 << 5) != 0 {
                    self.last_stream_ts = self.rx_ts.read_tp(r, &mut self.rx_intern)?;
                }
                if sf & (1 << 6) != 0 {
                    self.last_stream_msg_id = self.rx_intern.read_arc(r)?;
                }
                let cmid_slot = if sf & (1 << 7) != 0 {
                    Some(self.rx_intern.read_ref(r)?)
                } else {
                    None
                };
                let text_len = r.varuint()? as usize;
                let text = if text_len == 0 { "" } else { r.utf8_str(text_len)? };
                let ts_ref = match &self.last_stream_ts {
                    TpTimestamp::Empty => TpTimestampRef::Empty,
                    TpTimestamp::EpochMs(ms) => TpTimestampRef::EpochMs(*ms),
                    TpTimestamp::EpochSec(sec) => TpTimestampRef::EpochSec(*sec),
                    TpTimestamp::Text(s) => TpTimestampRef::Text(s.as_ref()),
                };
                on_msg(TpInboundRef::AgentStreamText {
                    agent_id: self.last_stream_agent_id.as_ref(),
                    timestamp: ts_ref,
                    epoch: self.last_stream_epoch.as_ref(),
                    seq: self.last_stream_has_seq.then_some(self.last_stream_seq),
                    kind,
                    message_id: (!self.last_stream_msg_id.is_empty())
                        .then_some(self.last_stream_msg_id.as_ref()),
                    client_message_id: cmid_slot.map(|s| self.rx_intern.resolve(s)),
                    text,
                });
                Ok(())
            }
            s2c::AGENT_UPSERT => {
                let flags = r.u8()?;
                let is_delta = flags & 1 != 0;
                let has_project = flags & 2 != 0;
                let is_status = flags & 4 != 0;
                let has_cleared = flags & 8 != 0;
                if is_delta && !has_project && !has_cleared {
                    let id_slot = self.rx_intern.read_ref(r)?;
                    let changed = r.varuint()?;
                    if (changed & !AGENT_FAST_DELTA_MASK) == 0 {
                        let updated_at = if changed & (1 << 7) != 0 {
                            Some(self.rx_ts.read_tp_slot(r, &mut self.rx_intern)?)
                        } else {
                            None
                        };
                        let status_slot = if changed & (1 << 9) != 0 {
                            Some(self.rx_intern.read_ref(r)?)
                        } else {
                            None
                        };
                        let waiting_on = if changed & (1 << 11) != 0 {
                            Some(r.varuint()? as usize)
                        } else {
                            None
                        };
                        let last_usage = if changed & (1 << 17) != 0 {
                            Some(read_usage(r)?)
                        } else {
                            None
                        };
                        let requires_attention = if changed & (1 << 21) != 0 {
                            Some(r.u8()? != 0)
                        } else {
                            None
                        };
                        let id = self.rx_intern.resolve(id_slot);
                        let status = status_slot.map(|s| self.rx_intern.resolve(s));
                        let updated_at = updated_at.map(|t| t.resolve(&self.rx_intern));
                        on_msg(TpInboundRef::AgentFastDelta {
                            id,
                            is_status,
                            updated_at,
                            status,
                            last_usage,
                            waiting_on,
                            requires_attention,
                        });
                        return Ok(());
                    }
                    let id = self.rx_intern.resolve(id_slot).to_owned();
                    let (entry, is_status) =
                        self.read_agent_full_delta(r, id, changed, 0, is_status, false)?;
                    let msg = match entry {
                        AgentSnapshotOrDelta::Full(agent, project) => {
                            TpInboundMessage::AgentUpsert { agent, project, is_status }
                        }
                        AgentSnapshotOrDelta::FastDelta(d) => TpInboundMessage::AgentFastDelta(d),
                        AgentSnapshotOrDelta::Delta(d) => TpInboundMessage::AgentDelta(d),
                    };
                    on_msg(TpInboundRef::Owned(msg));
                    return Ok(());
                }
                // Rewind 1 byte (flags) and use general agent entry decoder
                r.pos -= 1;
                let (entry, is_status) = self.read_agent_entry(r)?;
                let msg = match entry {
                    AgentSnapshotOrDelta::Full(agent, project) => {
                        TpInboundMessage::AgentUpsert { agent, project, is_status }
                    }
                    AgentSnapshotOrDelta::FastDelta(d) => TpInboundMessage::AgentFastDelta(d),
                    AgentSnapshotOrDelta::Delta(d) => TpInboundMessage::AgentDelta(d),
                };
                on_msg(TpInboundRef::Owned(msg));
                Ok(())
            }
            s2c::WORKSPACE_UPSERT => {
                let flags = r.u8()?;
                let is_delta = flags & 1 != 0;
                let has_cleared = flags & 2 != 0;
                if is_delta && !has_cleared {
                    let id_slot = self.rx_intern.read_ref(r)?;
                    let changed = r.varuint()?;
                    if (changed & !WORKSPACE_FAST_DELTA_MASK) == 0 {
                        let status_slot = if changed & (1 << 14) != 0 {
                            Some(self.rx_intern.read_ref(r)?)
                        } else {
                            None
                        };
                        let activity_at = if changed & (1 << 15) != 0 {
                            Some(self.rx_ts.read_tp_slot(r, &mut self.rx_intern)?)
                        } else {
                            None
                        };
                        let updated_at = if changed & (1 << 17) != 0 {
                            Some(self.rx_ts.read_tp_slot(r, &mut self.rx_intern)?)
                        } else {
                            None
                        };
                        let diff_stat = if changed & (1 << 19) != 0 {
                            let additions = r.varuint()? as usize;
                            let deletions = r.varuint()? as usize;
                            Some(WorkspaceDiffStat { additions, deletions })
                        } else {
                            None
                        };
                        let id = self.rx_intern.resolve(id_slot);
                        let status = status_slot.map(|s| self.rx_intern.resolve(s));
                        let activity_at = activity_at.map(|t| t.resolve(&self.rx_intern));
                        let updated_at = updated_at.map(|t| t.resolve(&self.rx_intern));
                        on_msg(TpInboundRef::WorkspaceFastDelta {
                            id,
                            status,
                            activity_at,
                            updated_at,
                            diff_stat,
                        });
                        return Ok(());
                    }
                    let id = self.rx_intern.resolve(id_slot).to_owned();
                    let entry = self.read_workspace_full_delta(r, id, changed, 0)?;
                    let msg = match entry {
                        WorkspaceOrDelta::Full(ws) => TpInboundMessage::WorkspaceUpsert(ws),
                        WorkspaceOrDelta::FastDelta(d) => TpInboundMessage::WorkspaceFastDelta(d),
                        WorkspaceOrDelta::Delta(d) => TpInboundMessage::WorkspaceDelta(d),
                    };
                    on_msg(TpInboundRef::Owned(msg));
                    return Ok(());
                }
                r.pos -= 1;
                let msg = match self.read_workspace_entry(r)? {
                    WorkspaceOrDelta::Full(ws) => TpInboundMessage::WorkspaceUpsert(ws),
                    WorkspaceOrDelta::FastDelta(d) => TpInboundMessage::WorkspaceFastDelta(d),
                    WorkspaceOrDelta::Delta(d) => TpInboundMessage::WorkspaceDelta(d),
                };
                on_msg(TpInboundRef::Owned(msg));
                Ok(())
            }
            s2c::AGENT_STREAM_RUN => {
                let sf = r.u8()?;
                let kind = sf & 3;
                if sf & (1 << 2) != 0 {
                    self.last_stream_agent_id = self.read_agent_ref_arc(r)?;
                }
                if sf & (1 << 3) != 0 {
                    self.last_stream_epoch = self.rx_intern.read_arc(r)?;
                }
                let mut seq_start = if sf & (1 << 4) != 0 {
                    let seq_plus_one = r.varuint()?;
                    if seq_plus_one == 0 {
                        self.last_stream_has_seq = false;
                        self.last_stream_seq = 0;
                        0
                    } else {
                        self.last_stream_has_seq = true;
                        seq_plus_one - 1
                    }
                } else if self.last_stream_has_seq {
                    self.last_stream_seq.saturating_add(1)
                } else {
                    0
                };
                if sf & (1 << 5) != 0 {
                    let span = r.varuint()?;
                    seq_start = seq_start.saturating_add(span);
                }
                if self.last_stream_has_seq {
                    self.last_stream_seq = seq_start;
                }
                if sf & (1 << 6) != 0 {
                    self.last_stream_ts = self.rx_ts.read_tp(r, &mut self.rx_intern)?;
                }
                let mut cmid_slot = None;
                let mut has_metrics = false;
                let mut metrics_val = Vec::new();
                if sf & (1 << 7) != 0 {
                    let ext = r.u8()?;
                    if ext & 1 != 0 {
                        self.last_stream_msg_id = self.rx_intern.read_arc(r)?;
                    }
                    if ext & 2 != 0 {
                        cmid_slot = Some(self.rx_intern.read_ref(r)?);
                    }
                    if ext & 4 != 0 {
                        has_metrics = true;
                        metrics_val = read_agent_metrics(r, &mut self.rx_intern)?;
                    }
                }
                let text_len = r.varuint()? as usize;
                let text = if text_len == 0 { "" } else { r.utf8_str(text_len)? };
                if has_metrics {
                    let message_id = if self.last_stream_msg_id.is_empty() {
                        None
                    } else {
                        Some(Arc::clone(&self.last_stream_msg_id))
                    };
                    on_msg(TpInboundRef::Owned(TpInboundMessage::AgentStreamText {
                        agent_id: Arc::clone(&self.last_stream_agent_id),
                        timestamp: self.last_stream_ts.clone(),
                        epoch: Arc::clone(&self.last_stream_epoch),
                        seq: self.last_stream_has_seq.then_some(self.last_stream_seq),
                        kind,
                        message_id,
                        client_message_id: cmid_slot.map(|s| self.rx_intern.resolve(s).to_owned()),
                        text: text.to_owned(),
                        turn_metrics: metrics_val,
                    }));
                    return Ok(());
                }
                let ts_ref = match &self.last_stream_ts {
                    TpTimestamp::Empty => TpTimestampRef::Empty,
                    TpTimestamp::EpochMs(ms) => TpTimestampRef::EpochMs(*ms),
                    TpTimestamp::EpochSec(sec) => TpTimestampRef::EpochSec(*sec),
                    TpTimestamp::Text(s) => TpTimestampRef::Text(s.as_ref()),
                };
                on_msg(TpInboundRef::AgentStreamText {
                    agent_id: self.last_stream_agent_id.as_ref(),
                    timestamp: ts_ref,
                    epoch: self.last_stream_epoch.as_ref(),
                    seq: self.last_stream_has_seq.then_some(self.last_stream_seq),
                    kind,
                    message_id: (!self.last_stream_msg_id.is_empty())
                        .then_some(self.last_stream_msg_id.as_ref()),
                    client_message_id: cmid_slot.map(|s| self.rx_intern.resolve(s)),
                    text,
                });
                Ok(())
            }
            s2c::AGENT_FAST_DELTA => {
                let slot = r.varuint()? as usize;
                let fast_mask = r.u8()?;
                let updated_at = if fast_mask & (1 << 0) != 0 {
                    Some(self.rx_ts.read_tp_slot(r, &mut self.rx_intern)?)
                } else {
                    None
                };
                let status_slot = if fast_mask & (1 << 1) != 0 {
                    Some(read_compact_status_ref(r, &mut self.rx_intern)?)
                } else {
                    None
                };
                let waiting_on = if fast_mask & (1 << 2) != 0 {
                    Some(r.varuint()? as usize)
                } else {
                    None
                };
                let last_usage = if fast_mask & (1 << 3) != 0 {
                    Some(read_usage(r)?)
                } else {
                    None
                };
                let requires_attention = if fast_mask & (1 << 4) != 0 {
                    Some(fast_mask & (1 << 5) != 0)
                } else {
                    None
                };
                let is_status = fast_mask & (1 << 6) != 0;
                if fast_mask & (1 << 7) != 0 {
                    let session_metrics = Some(read_agent_metrics(r, &mut self.rx_intern)?);
                    let id = Arc::clone(self.agent_slots.get(slot).ok_or("unassigned agent slot")?);
                    let updated_at = updated_at.map(|t| match t.resolve(&self.rx_intern) {
                        TpTimestampRef::Empty => TpTimestamp::Empty,
                        TpTimestampRef::EpochMs(ms) => TpTimestamp::EpochMs(ms),
                        TpTimestampRef::EpochSec(sec) => TpTimestamp::EpochSec(sec),
                        TpTimestampRef::Text(s) => TpTimestamp::Text(Arc::from(s)),
                    });
                    let status = status_slot.map(|s| Arc::from(self.rx_intern.resolve(s)));
                    on_msg(TpInboundRef::Owned(TpInboundMessage::AgentFastDelta(AgentFastDelta {
                        id,
                        is_status,
                        updated_at,
                        status,
                        last_usage: last_usage.map(Box::new),
                        waiting_on,
                        requires_attention,
                        session_metrics,
                    })));
                    return Ok(());
                }
                let id = self.agent_slots.get(slot).ok_or("unassigned agent slot")?.as_ref();
                let status = status_slot.map(|s| self.rx_intern.resolve(s));
                let updated_at = updated_at.map(|t| t.resolve(&self.rx_intern));
                on_msg(TpInboundRef::AgentFastDelta {
                    id,
                    is_status,
                    updated_at,
                    status,
                    last_usage,
                    waiting_on,
                    requires_attention,
                });
                Ok(())
            }
            s2c::WORKSPACE_FAST_DELTA => {
                let slot = r.varuint()? as usize;
                let fast_mask = r.u8()?;
                let status_slot = if fast_mask & (1 << 0) != 0 {
                    Some(read_compact_status_ref(r, &mut self.rx_intern)?)
                } else {
                    None
                };
                let activity_at = if fast_mask & (1 << 1) != 0 {
                    Some(self.rx_ts.read_tp_slot(r, &mut self.rx_intern)?)
                } else {
                    None
                };
                let updated_at = if fast_mask & (1 << 2) != 0 {
                    if fast_mask & (1 << 3) != 0 {
                        activity_at
                    } else {
                        Some(self.rx_ts.read_tp_slot(r, &mut self.rx_intern)?)
                    }
                } else {
                    None
                };
                let diff_stat = if fast_mask & (1 << 4) != 0 {
                    let additions = r.varuint()? as usize;
                    let deletions = r.varuint()? as usize;
                    Some(WorkspaceDiffStat { additions, deletions })
                } else {
                    None
                };
                let id = self.ws_slots.get(slot).ok_or("unassigned workspace slot")?.as_ref();
                let status = status_slot.map(|s| self.rx_intern.resolve(s));
                let activity_at = activity_at.map(|t| t.resolve(&self.rx_intern));
                let updated_at = updated_at.map(|t| t.resolve(&self.rx_intern));
                on_msg(TpInboundRef::WorkspaceFastDelta {
                    id,
                    status,
                    activity_at,
                    updated_at,
                    diff_stat,
                });
                Ok(())
            }
            s2c::TERMINAL_OUTPUT => {
                let slot = r.u8()?;
                let len = r.varuint()? as usize;
                let data = r.slice(len)?;
                on_msg(TpInboundRef::TerminalOutput { slot, data });
                Ok(())
            }
            s2c::RAW_BINARY => {
                let len = r.varuint()? as usize;
                let data = r.slice(len)?;
                on_msg(TpInboundRef::RawBinary(data));
                Ok(())
            }
            s2c::JOURNAL_SYNC => {
                let seq = r.varuint()?;
                on_msg(TpInboundRef::JournalSync(seq));
                Ok(())
            }
            s2c::DIFF_CHUNK => {
                let flags = r.u8()?;
                let path_slot = self.rx_intern.read_ref(r)?;
                let len = r.varuint()? as usize;
                let hunks = r.slice(len)?;
                let path = self.rx_intern.resolve(path_slot);
                on_msg(TpInboundRef::DiffChunk {
                    path,
                    hunks,
                    done: (flags & 1) != 0,
                });
                Ok(())
            }
            _ => {
                r.pos -= 1;
                let msg = self.read_s2c_message(r)?;
                on_msg(TpInboundRef::Owned(msg));
                Ok(())
            }
        }
    }

    #[inline(always)]
    fn read_agent_ref_arc(&mut self, r: &mut ByteReader<'_>) -> Result<Arc<str>, &'static str> {
        let tag = r.varuint()?;
        if (tag & 1) == 1 {
            let slot = (tag >> 1) as usize;
            return self
                .agent_slots
                .get(slot)
                .map(Arc::clone)
                .ok_or("unassigned agent slot");
        }
        if tag == 0 {
            return self.rx_intern.read_arc(r);
        }
        Err("invalid agent ref tag")
    }

    #[inline]
    fn read_s2c_message(&mut self, r: &mut ByteReader<'_>) -> Result<TpInboundMessage, &'static str> {
        match r.u8()? {
            s2c::PONG => {
                let request_id = self.rx_req_id.read_arc(r)?;
                let client_sent_at = r.varuint()?;
                let delta = r.varsint()?;
                let server_timestamp = (client_sent_at as i64).saturating_add(delta).max(0) as u64;
                Ok(TpInboundMessage::Pong {
                    request_id,
                    client_sent_at,
                    server_timestamp,
                })
            }
            s2c::AGENT_STREAM_TEXT => self.read_agent_stream_text(r),
            s2c::AGENT_STREAM_ITEM => self.read_agent_stream_item(r),
            s2c::AGENT_UPSERT => {
                let (entry, is_status) = self.read_agent_entry(r)?;
                Ok(match entry {
                    AgentSnapshotOrDelta::Full(agent, project) => {
                        TpInboundMessage::AgentUpsert { agent, project, is_status }
                    }
                    AgentSnapshotOrDelta::FastDelta(delta) => TpInboundMessage::AgentFastDelta(delta),
                    AgentSnapshotOrDelta::Delta(delta) => TpInboundMessage::AgentDelta(delta),
                })
            }
            s2c::AGENT_REMOVE => Ok(TpInboundMessage::AgentRemove(self.rx_intern.read_str(r)?)),
            s2c::WORKSPACE_UPSERT => Ok(match self.read_workspace_entry(r)? {
                WorkspaceOrDelta::Full(ws) => TpInboundMessage::WorkspaceUpsert(ws),
                WorkspaceOrDelta::FastDelta(delta) => TpInboundMessage::WorkspaceFastDelta(delta),
                WorkspaceOrDelta::Delta(delta) => TpInboundMessage::WorkspaceDelta(delta),
            }),
            s2c::WORKSPACE_REMOVE => {
                let id = self.rx_intern.read_str(r)?;
                let flags = r.u8()?;
                let empty_project = if flags & 1 != 0 {
                    Some(Box::new(read_project_descriptor(r, &mut self.rx_intern)?))
                } else {
                    None
                };
                let removed_project_id = if flags & 2 != 0 {
                    Some(self.rx_intern.read_str(r)?)
                } else {
                    None
                };
                Ok(TpInboundMessage::WorkspaceRemove {
                    id,
                    empty_project,
                    removed_project_id,
                })
            }
            s2c::FETCH_AGENTS_RESP => {
                let flags = r.u8()?;
                let request_id = if flags & 2 != 0 { Some(self.rx_req_id.read_str(r)?) } else { None };
                let subscription_id = if flags & 1 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                let error = if flags & 4 != 0 { Some(r.raw_str()?) } else { None };
                let count = r.varuint()? as usize;
                let mut entries = Vec::with_capacity(count.min(4096));
                for _ in 0..count {
                    let (entry, _) = self.read_agent_entry(r)?;
                    entries.push(entry);
                }
                Ok(TpInboundMessage::FetchAgentsResponse {
                    request_id,
                    subscription_id,
                    error,
                    entries,
                })
            }
            s2c::FETCH_WORKSPACES_RESP => {
                let flags = r.u8()?;
                let request_id = if flags & 2 != 0 { Some(self.rx_req_id.read_str(r)?) } else { None };
                let subscription_id = if flags & 1 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                let error = if flags & 4 != 0 { Some(r.raw_str()?) } else { None };
                let ws_count = r.varuint()? as usize;
                let mut workspaces = Vec::with_capacity(ws_count.min(4096));
                for _ in 0..ws_count {
                    workspaces.push(self.read_workspace_entry(r)?);
                }
                let ep_count = r.varuint()? as usize;
                let mut empty_projects = Vec::with_capacity(ep_count.min(1024));
                for _ in 0..ep_count {
                    empty_projects.push(read_project_descriptor(r, &mut self.rx_intern)?);
                }
                Ok(TpInboundMessage::FetchWorkspacesResponse {
                    request_id,
                    subscription_id,
                    error,
                    workspaces,
                    empty_projects,
                })
            }
            s2c::FETCH_TIMELINE_RESP => self.read_fetch_timeline_resp(r),
            s2c::FILE_EXPLORER_RESP => {
                let flags = r.u8()?;
                let is_file = flags & 1 != 0;
                let request_id = if flags & 4 != 0 { Some(self.rx_req_id.read_str(r)?) } else { None };
                let cwd = self.rx_intern.read_str(r)?;
                let path = self.rx_intern.read_str(r)?;
                let error = if flags & 2 != 0 { Some(r.raw_str()?) } else { None };
                if is_file {
                    let content = r.raw_str()?;
                    Ok(TpInboundMessage::FileExplorerResponse {
                        request_id,
                        cwd,
                        path,
                        is_file: true,
                        error,
                        content,
                        entries: Vec::new(),
                    })
                } else {
                    let count = r.varuint()? as usize;
                    let mut entries = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        let name = self.rx_intern.read_str(r)?;
                        let ep = self.rx_intern.read_str(r)?;
                        let kf = r.u8()?;
                        let kind = match kf & 3 {
                            0 => "file".to_owned(),
                            1 => "directory".to_owned(),
                            _ => self.rx_intern.read_str(r)?,
                        };
                        let size = if kf & 4 != 0 { Some(r.varuint()?) } else { None };
                        entries.push(FileEntry { name, path: ep, kind, size });
                    }
                    Ok(TpInboundMessage::FileExplorerResponse {
                        request_id,
                        cwd,
                        path,
                        is_file: false,
                        error,
                        content: String::new(),
                        entries,
                    })
                }
            }
            s2c::PROJECTS_LIST => {
                let request_id = self.rx_req_id.read_str(r)?;
                let count = r.varuint()? as usize;
                let mut projects = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    projects.push(read_project_descriptor(r, &mut self.rx_intern)?);
                }
                Ok(TpInboundMessage::ProjectsList { request_id, projects })
            }
            s2c::SEND_MSG_RESP => {
                let flags = r.u8()?;
                let request_id = self.rx_req_id.read_str(r)?;
                let delivery_status = if flags & 4 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                let error = if flags & 2 != 0 { Some(r.raw_str()?) } else { None };
                Ok(TpInboundMessage::SendMessageResponse {
                    request_id,
                    accepted: flags & 1 != 0,
                    refused: flags & 8 != 0,
                    delivery_status,
                    error,
                })
            }
            s2c::SUBSCRIPTION_RESP => {
                let flags = r.u8()?;
                let kind = flags & 3;
                let request_id = if flags & 16 != 0 { Some(self.rx_req_id.read_str(r)?) } else { None };
                let subscription_id = if flags & 4 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                let error = if flags & 8 != 0 { Some(r.raw_str()?) } else { None };
                Ok(TpInboundMessage::SubscriptionResponse {
                    kind,
                    request_id,
                    subscription_id,
                    error,
                })
            }
            s2c::TIMELINE_INVALIDATE => {
                let is_rewind = r.u8()? != 0;
                let agent_id = self.rx_intern.read_str(r)?;
                Ok(TpInboundMessage::TimelineInvalidate { agent_id, is_rewind })
            }
            s2c::RPC_ERROR => {
                let flags = r.u8()?;
                let request_id = if flags & 1 != 0 { Some(self.rx_req_id.read_str(r)?) } else { None };
                let error = r.raw_str()?;
                let code = if flags & 2 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                Ok(TpInboundMessage::RpcError { request_id, error, code })
            }
            s2c::BACKGROUND_WORK => {
                let agent_id = self.rx_intern.read_str(r)?;
                let count = r.varuint()? as usize;
                let mut items = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    let id = self.rx_intern.read_str(r)?;
                    let kind = self.rx_intern.read_str(r)?;
                    let f = r.u8()?;
                    let started_at = self.rx_ts.read(r, &mut self.rx_intern)?;
                    let description = if f & 1 != 0 { Some(r.raw_str()?) } else { None };
                    let command = if f & 2 != 0 { Some(r.raw_str()?) } else { None };
                    let stop_token = if f & 8 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                    items.push(BackgroundWorkItem {
                        id,
                        kind,
                        description,
                        command,
                        started_at,
                        can_stop: f & 4 != 0,
                        stop_token,
                    });
                }
                Ok(TpInboundMessage::BackgroundWork { agent_id, items })
            }
            s2c::GENERIC_SESSION => {
                let msg_type = self.rx_intern.read_str(r)?;
                let payload = read_tpv(r, &mut self.rx_intern, 0)?;
                Ok(TpInboundMessage::GenericSession { msg_type, payload })
            }
            s2c::GENERIC_TOP => Ok(TpInboundMessage::GenericTop(read_tpv(
                r,
                &mut self.rx_intern,
                0,
            )?)),
            s2c::AGENT_STREAM_RUN => self.read_agent_stream_run(r),
            s2c::AGENT_FAST_DELTA => self.read_tp3_agent_fast_delta(r),
            s2c::WORKSPACE_FAST_DELTA => self.read_tp3_workspace_fast_delta(r),
            s2c::TERMINAL_OUTPUT => {
                let slot = r.u8()?;
                let len = r.varuint()? as usize;
                let data = r.slice(len)?.to_vec();
                Ok(TpInboundMessage::TerminalOutput { slot, data })
            }
            s2c::RAW_BINARY => {
                let len = r.varuint()? as usize;
                let data = r.slice(len)?.to_vec();
                Ok(TpInboundMessage::RawBinary(data))
            }
            s2c::TURN_COMPLETED => {
                let flags = r.u8()?;
                if flags & 1 != 0 {
                    self.last_stream_agent_id = self.read_agent_ref_arc(r)?;
                }
                if flags & 2 != 0 {
                    self.last_stream_ts = self.rx_ts.read_tp(r, &mut self.rx_intern)?;
                }
                let turn_id = if flags & 4 != 0 {
                    Some(self.rx_intern.read_str(r)?)
                } else {
                    None
                };
                let turn_metrics = read_agent_metrics(r, &mut self.rx_intern)?;
                Ok(TpInboundMessage::TurnCompleted {
                    agent_id: Arc::clone(&self.last_stream_agent_id),
                    timestamp: self.last_stream_ts.clone(),
                    turn_id,
                    turn_metrics,
                })
            }
            s2c::JOURNAL_SYNC => Ok(TpInboundMessage::JournalSync(r.varuint()?)),
            s2c::DIFF_CHUNK => {
                let flags = r.u8()?;
                let path = self.rx_intern.read_str(r)?;
                let len = r.varuint()? as usize;
                let hunks = r.slice(len)?.to_vec();
                Ok(TpInboundMessage::DiffChunk {
                    path,
                    hunks,
                    done: (flags & 1) != 0,
                })
            }
            s2c::QUEUE_UPDATE => Ok(TpInboundMessage::QueueUpdate(read_tpv(
                r,
                &mut self.rx_intern,
                0,
            )?)),
            s2c::FS_FILE_UPDATE => {
                let sub_id = self.rx_intern.read_str(r)?;
                let status_tag = r.u8()?;
                let cwd = self.rx_intern.read_str(r)?;
                let path = self.rx_intern.read_str(r)?;
                let mut ver = Map::new();
                ver.insert("cwd".into(), Value::String(cwd));
                ver.insert("path".into(), Value::String(path));
                match status_tag {
                    0 => {
                        let opt = r.u8()?;
                        let size = r.varuint()?;
                        let modified_at = self.rx_ts.read(r, &mut self.rx_intern)?;
                        ver.insert("status".into(), Value::String("ready".into()));
                        ver.insert("size".into(), Value::Number(Number::from(size)));
                        ver.insert("modifiedAt".into(), Value::String(modified_at));
                        if (opt & 1) != 0 {
                            ver.insert("revision".into(), Value::String(self.rx_intern.read_str(r)?));
                        }
                        if (opt & 2) != 0 {
                            let k = match r.u8()? {
                                0 => "text",
                                1 => "image",
                                _ => "binary",
                            };
                            ver.insert("kind".into(), Value::String(k.into()));
                        }
                        if (opt & 4) != 0 {
                            ver.insert("mimeType".into(), Value::String(self.rx_intern.read_str(r)?));
                        }
                    }
                    1 => {
                        ver.insert("status".into(), Value::String("missing".into()));
                    }
                    2 => {
                        let err = r.raw_str()?;
                        ver.insert("status".into(), Value::String("error".into()));
                        ver.insert("error".into(), Value::String(err));
                    }
                    _ => return Err("unknown TP3 fs.file.update status"),
                }
                let mut payload = Map::new();
                payload.insert("subscriptionId".into(), Value::String(sub_id));
                payload.insert("version".into(), Value::Object(ver));
                Ok(TpInboundMessage::GenericSession {
                    msg_type: "fs.file.update".into(),
                    payload: Value::Object(payload),
                })
            }
            _ => Err("unknown TP S2C opcode"),
        }
    }

    #[inline(always)]
    fn read_agent_stream_run(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<TpInboundMessage, &'static str> {
        let sf = r.u8()?;
        let kind = sf & 3;
        if sf & (1 << 2) != 0 {
            self.last_stream_agent_id = self.read_agent_ref_arc(r)?;
        }
        if sf & (1 << 3) != 0 {
            self.last_stream_epoch = self.rx_intern.read_arc(r)?;
        }
        let mut seq_end = if sf & (1 << 4) != 0 {
            let seq_plus_one = r.varuint()?;
            if seq_plus_one == 0 {
                self.last_stream_has_seq = false;
                self.last_stream_seq = 0;
                0
            } else {
                self.last_stream_has_seq = true;
                seq_plus_one - 1
            }
        } else if self.last_stream_has_seq {
            self.last_stream_seq.saturating_add(1)
        } else {
            0
        };
        if sf & (1 << 5) != 0 {
            let span = r.varuint()?;
            seq_end = seq_end.saturating_add(span);
        }
        if self.last_stream_has_seq {
            self.last_stream_seq = seq_end;
        }
        if sf & (1 << 6) != 0 {
            self.last_stream_ts = self.rx_ts.read_tp(r, &mut self.rx_intern)?;
        }
        let mut client_message_id = None;
        let mut turn_metrics = Vec::new();
        if sf & (1 << 7) != 0 {
            let ext = r.u8()?;
            if ext & 1 != 0 {
                self.last_stream_msg_id = self.rx_intern.read_arc(r)?;
            }
            if ext & 2 != 0 {
                client_message_id = Some(self.rx_intern.read_str(r)?);
            }
            if ext & 4 != 0 {
                turn_metrics = read_agent_metrics(r, &mut self.rx_intern)?;
            }
        }
        let text = r.raw_str()?;
        let message_id = if self.last_stream_msg_id.is_empty() {
            None
        } else {
            Some(Arc::clone(&self.last_stream_msg_id))
        };
        Ok(TpInboundMessage::AgentStreamText {
            agent_id: Arc::clone(&self.last_stream_agent_id),
            timestamp: self.last_stream_ts.clone(),
            epoch: Arc::clone(&self.last_stream_epoch),
            seq: self.last_stream_has_seq.then_some(self.last_stream_seq),
            kind,
            message_id,
            client_message_id,
            text,
            turn_metrics,
        })
    }

    #[inline(always)]
    fn read_tp3_agent_fast_delta(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<TpInboundMessage, &'static str> {
        let slot = r.varuint()? as usize;
        let id = Arc::clone(self.agent_slots.get(slot).ok_or("unassigned agent slot")?);
        let fast_mask = r.u8()?;
        let mut d = AgentFastDelta {
            id,
            is_status: fast_mask & (1 << 6) != 0,
            ..Default::default()
        };
        if fast_mask & (1 << 0) != 0 {
            d.updated_at = Some(self.rx_ts.read_tp(r, &mut self.rx_intern)?);
        }
        if fast_mask & (1 << 1) != 0 {
            d.status = Some(read_compact_status_arc(r, &mut self.rx_intern)?);
        }
        if fast_mask & (1 << 2) != 0 {
            d.waiting_on = Some(r.varuint()? as usize);
        }
        if fast_mask & (1 << 3) != 0 {
            d.last_usage = Some(Box::new(read_usage(r)?));
        }
        if fast_mask & (1 << 4) != 0 {
            d.requires_attention = Some(fast_mask & (1 << 5) != 0);
        }
        if fast_mask & (1 << 7) != 0 {
            d.session_metrics = Some(read_agent_metrics(r, &mut self.rx_intern)?);
        }
        Ok(TpInboundMessage::AgentFastDelta(d))
    }

    #[inline(always)]
    fn read_tp3_workspace_fast_delta(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<TpInboundMessage, &'static str> {
        let slot = r.varuint()? as usize;
        let id = Arc::clone(self.ws_slots.get(slot).ok_or("unassigned workspace slot")?);
        let fast_mask = r.u8()?;
        let mut d = WorkspaceFastDelta { id, ..Default::default() };
        if fast_mask & (1 << 0) != 0 {
            d.status = Some(read_compact_status_arc(r, &mut self.rx_intern)?);
        }
        if fast_mask & (1 << 1) != 0 {
            d.activity_at = Some(self.rx_ts.read_tp(r, &mut self.rx_intern)?);
        }
        if fast_mask & (1 << 2) != 0 {
            d.updated_at = if fast_mask & (1 << 3) != 0 {
                d.activity_at.clone()
            } else {
                Some(self.rx_ts.read_tp(r, &mut self.rx_intern)?)
            };
        }
        if fast_mask & (1 << 4) != 0 {
            let additions = r.varuint()? as usize;
            let deletions = r.varuint()? as usize;
            d.diff_stat = Some(WorkspaceDiffStat { additions, deletions });
        }
        Ok(TpInboundMessage::WorkspaceFastDelta(d))
    }

    #[inline(always)]
    fn read_agent_stream_text(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<TpInboundMessage, &'static str> {
        let sf = r.u8()?;
        let kind = sf & 3;
        if sf & (1 << 2) != 0 {
            self.last_stream_agent_id = self.rx_intern.read_arc(r)?;
        }
        if sf & (1 << 3) != 0 {
            self.last_stream_epoch = self.rx_intern.read_arc(r)?;
        }
        if sf & (1 << 4) != 0 {
            let seq_plus_one = r.varuint()?;
            if seq_plus_one == 0 {
                self.last_stream_has_seq = false;
                self.last_stream_seq = 0;
            } else {
                self.last_stream_has_seq = true;
                self.last_stream_seq = seq_plus_one - 1;
            }
        } else if self.last_stream_has_seq {
            self.last_stream_seq = self.last_stream_seq.saturating_add(1);
        }
        if sf & (1 << 5) != 0 {
            self.last_stream_ts = self.rx_ts.read_tp(r, &mut self.rx_intern)?;
        }
        if sf & (1 << 6) != 0 {
            self.last_stream_msg_id = self.rx_intern.read_arc(r)?;
        }
        let client_message_id = if sf & (1 << 7) != 0 {
            Some(self.rx_intern.read_str(r)?)
        } else {
            None
        };
        let text = r.raw_str()?;
        let message_id = if self.last_stream_msg_id.is_empty() {
            None
        } else {
            Some(Arc::clone(&self.last_stream_msg_id))
        };
        Ok(TpInboundMessage::AgentStreamText {
            agent_id: Arc::clone(&self.last_stream_agent_id),
            timestamp: self.last_stream_ts.clone(),
            epoch: Arc::clone(&self.last_stream_epoch),
            seq: self.last_stream_has_seq.then_some(self.last_stream_seq),
            kind,
            message_id,
            client_message_id,
            text,
            turn_metrics: Vec::new(),
        })
    }

    fn read_agent_stream_item(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<TpInboundMessage, &'static str> {
        let flags = r.u8()?;
        let ev_kind = (flags >> 4) & 3;
        if flags & 1 != 0 {
            self.last_stream_agent_id = self.rx_intern.read_arc(r)?;
        }
        if flags & 2 != 0 {
            self.last_stream_epoch = self.rx_intern.read_arc(r)?;
        }
        let cursor = if flags & 4 != 0 {
            let seq = r.varuint()?;
            self.last_stream_seq = seq;
            self.last_stream_has_seq = true;
            Some(TimelineCursor { epoch: self.last_stream_epoch.as_ref().to_owned(), seq })
        } else {
            None
        };
        if flags & 8 != 0 {
            self.last_stream_ts = self.rx_ts.read_tp(r, &mut self.rx_intern)?;
        }
        let mut turn_metrics = Vec::new();
        let event = match ev_kind {
            0 => {
                let item = read_timeline_item(r, &mut self.rx_intern)?;
                if flags & 64 != 0 {
                    turn_metrics = read_agent_metrics(r, &mut self.rx_intern)?;
                }
                TpStreamEvent::Timeline(item)
            }
            1 => {
                let v = read_tpv(r, &mut self.rx_intern, 0)?;
                match AgentPermissionRequest::deserialize(v) {
                    Ok(req) => TpStreamEvent::PermissionRequested(req),
                    Err(_) => TpStreamEvent::Other(Value::Null),
                }
            }
            2 => TpStreamEvent::PermissionResolved(self.rx_intern.read_str(r)?),
            _ => TpStreamEvent::Other(read_tpv(r, &mut self.rx_intern, 0)?),
        };
        Ok(TpInboundMessage::AgentStream {
            agent_id: self.last_stream_agent_id.as_ref().to_owned(),
            timestamp: self.last_stream_ts.to_iso_string(),
            cursor,
            event: Box::new(event),
            turn_metrics,
        })
    }

    fn read_fetch_timeline_resp(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<TpInboundMessage, &'static str> {
        let flags = r.u8()?;
        let flags2 = r.u8()?;
        let agent_id = self.rx_intern.read_str(r)?;
        let request_id = if flags & (1 << 0) != 0 { Some(self.rx_req_id.read_str(r)?) } else { None };
        let error = if flags & (1 << 4) != 0 { Some(r.raw_str()?) } else { None };
        let start = if flags & (1 << 5) != 0 {
            Some(TimelineCursor { epoch: self.rx_intern.read_str(r)?, seq: r.varuint()? })
        } else {
            None
        };
        let end = if flags & (1 << 6) != 0 {
            Some(TimelineCursor { epoch: self.rx_intern.read_str(r)?, seq: r.varuint()? })
        } else {
            None
        };
        let default_provider = if flags & (1 << 7) != 0 {
            self.rx_intern.read_str(r)?
        } else {
            String::new()
        };
        let window_max_seq = if flags2 & 8 != 0 { Some(r.varuint()?) } else { None };
        let count = r.varuint()? as usize;
        let mut entries = Vec::with_capacity(count.min(4096));
        let mut prev_seq_end: u64 = 0;
        for _ in 0..count {
            let ef = r.u8()?;
            let provider = if ef & (1 << 0) != 0 {
                self.rx_intern.read_str(r)?
            } else {
                default_provider.clone()
            };
            let turn_id = if ef & (1 << 1) != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
            let seq_start = if ef & (1 << 2) != 0 {
                prev_seq_end.saturating_add(1)
            } else {
                r.varuint()?
            };
            let seq_end = if ef & (1 << 3) != 0 { seq_start } else { r.varuint()? };
            let timestamp = if ef & (1 << 4) != 0 {
                entries.last().map(|e: &TimelineEntryPayload| e.timestamp.clone()).unwrap_or_default()
            } else {
                self.rx_ts.read(r, &mut self.rx_intern)?
            };
            prev_seq_end = seq_end;
            let item = read_timeline_item(r, &mut self.rx_intern)?;
            let turn_metrics = if ef & (1 << 5) != 0 {
                read_agent_metrics(r, &mut self.rx_intern)?
            } else {
                Vec::new()
            };
            entries.push(TimelineEntryPayload {
                provider,
                item,
                turn_id,
                timestamp,
                seq_start,
                seq_end,
                turn_metrics,
            });
        }
        Ok(TpInboundMessage::FetchTimelineResponse {
            request_id,
            agent_id,
            is_before: (flags2 & 3) == 1 || (flags & (1 << 1) != 0),
            is_after: (flags2 & 3) == 2,
            reset: flags & (1 << 2) != 0,
            has_older: flags & (1 << 3) != 0,
            has_newer: flags2 & 4 != 0,
            window_max_seq,
            error,
            start,
            end,
            entries,
        })
    }

    #[inline]
    fn read_agent_entry(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<(AgentSnapshotOrDelta, bool), &'static str> {
        let flags = r.u8()?;
        let is_delta = flags & 1 != 0;
        let has_project = flags & 2 != 0;
        let is_status = flags & 4 != 0;
        let has_cleared = flags & 8 != 0;

        if is_delta && !has_project && !has_cleared {
            let id = self.rx_intern.read_arc(r)?;
            let changed = r.varuint()?;
            if (changed & !AGENT_FAST_DELTA_MASK) == 0 {
                let mut d = AgentFastDelta { id, is_status, ..Default::default() };
                if changed & (1 << 7) != 0 {
                    d.updated_at = Some(self.rx_ts.read_tp(r, &mut self.rx_intern)?);
                }
                if changed & (1 << 9) != 0 {
                    d.status = Some(self.rx_intern.read_arc(r)?);
                }
                if changed & (1 << 11) != 0 {
                    d.waiting_on = Some(r.varuint()? as usize);
                }
                if changed & (1 << 17) != 0 {
                    d.last_usage = Some(Box::new(read_usage(r)?));
                }
                if changed & (1 << 21) != 0 {
                    d.requires_attention = Some(r.u8()? != 0);
                }
                return Ok((AgentSnapshotOrDelta::FastDelta(d), is_status));
            }
            let id = id.as_ref().to_owned();
            return self.read_agent_full_delta(r, id, changed, 0, is_status, false);
        }

        let id = self.rx_intern.read_str(r)?;
        let changed = r.varuint()?;
        let cleared = if has_cleared { r.varuint()? } else { 0 };

        if is_delta {
            return self.read_agent_full_delta(r, id, changed, cleared, is_status, has_project);
        }

        let mut agent = AgentSnapshot { id, ..Default::default() };
        if changed != 0 {
            if changed & (1 << 0) != 0 { agent.provider = self.rx_intern.read_str(r)?; }
            if changed & (1 << 1) != 0 { agent.cwd = self.rx_intern.read_str(r)?; }
            if changed & (1 << 2) != 0 { agent.workspace_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 3) != 0 { agent.model = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 4) != 0 { agent.thinking_option_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 5) != 0 { agent.effective_thinking_option_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 6) != 0 { agent.created_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 7) != 0 { agent.updated_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 8) != 0 { agent.last_user_message_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 9) != 0 { agent.status = self.rx_intern.read_str(r)?; }
            if changed & (1 << 10) != 0 {
                let count = r.varuint()? as usize;
                let has_running = r.u8()? != 0;
                let running_count = if has_running { Some(r.varuint()? as usize) } else { None };
                agent.background_work = Some(BackgroundWorkSummary { count, running_count });
            }
            if changed & (1 << 11) != 0 { agent.waiting_on = Some(r.varuint()? as usize); }
            if changed & (1 << 12) != 0 { agent.current_mode_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 13) != 0 {
                let count = r.varuint()? as usize;
                let mut modes = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    let mf = r.u8()?;
                    let mid = self.rx_intern.read_str(r)?;
                    let label = if mf & 1 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                    let desc = if mf & 2 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                    modes.push(AgentMode::from_raw(mid, label, desc));
                }
                agent.available_modes = Some(modes);
            }
            if changed & (1 << 14) != 0 {
                let v = read_tpv(r, &mut self.rx_intern, 0)?;
                agent.pending_permissions = Vec::<AgentPermissionRequest>::deserialize(v).ok();
            }
            if changed & (1 << 15) != 0 {
                agent.persistence = Some(read_tpv(r, &mut self.rx_intern, 0)?);
            }
            if changed & (1 << 16) != 0 {
                let has_sid = r.u8()? != 0;
                let session_id = if has_sid { Some(self.rx_intern.read_str(r)?) } else { None };
                agent.runtime_info = Some(AgentRuntimeInfo { session_id });
            }
            if changed & (1 << 17) != 0 { agent.last_usage = Some(read_usage(r)?); }
            if changed & (1 << 18) != 0 { agent.last_error = Some(r.raw_str()?); }
            if changed & (1 << 19) != 0 { agent.title = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 20) != 0 {
                let count = r.varuint()? as usize;
                let mut map = BTreeMap::new();
                for _ in 0..count {
                    let k = self.rx_intern.read_str(r)?;
                    let v = self.rx_intern.read_str(r)?;
                    map.insert(k, v);
                }
                agent.labels = Some(map);
            }
            if changed & (1 << 21) != 0 { agent.requires_attention = Some(r.u8()? != 0); }
            if changed & (1 << 22) != 0 { agent.attention_reason = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 23) != 0 { agent.archived_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 24) != 0 { agent.background = Some(r.u8()? != 0); }
            if changed & (1 << 25) != 0 {
                let v = read_tpv(r, &mut self.rx_intern, 0)?;
                agent.metadata = match v {
                    Value::Object(m) => m.into_iter().collect(),
                    _ => BTreeMap::new(),
                };
            }
            if changed & (1 << 26) != 0 {
                agent.session_metrics = read_agent_metrics(r, &mut self.rx_intern)?;
            }
        }
        let project = if has_project {
            Some(Box::new(read_project_placement(r, &mut self.rx_intern)?))
        } else {
            None
        };
        if self.version >= 3 && !agent.id.is_empty() && self.agent_slots.len() < MAX_ENTITY_SLOTS {
            self.agent_slots.push(Arc::from(agent.id.as_str()));
        }
        Ok((AgentSnapshotOrDelta::Full(Box::new(agent), project), is_status))
    }

    #[cold]
    fn read_agent_full_delta(
        &mut self,
        r: &mut ByteReader<'_>,
        id: String,
        changed: u64,
        cleared: u64,
        is_status: bool,
        has_project: bool,
    ) -> Result<(AgentSnapshotOrDelta, bool), &'static str> {
        let mut d = Box::new(AgentDelta {
            id,
            changed,
            cleared,
            is_status,
            ..Default::default()
        });
        if changed != 0 {
            if changed & (1 << 0) != 0 { d.provider = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 1) != 0 { d.cwd = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 2) != 0 { d.workspace_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 3) != 0 { d.model = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 4) != 0 { d.thinking_option_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 5) != 0 { d.effective_thinking_option_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 6) != 0 { d.created_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 7) != 0 { d.updated_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 8) != 0 { d.last_user_message_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 9) != 0 { d.status = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 10) != 0 {
                let count = r.varuint()? as usize;
                let has_running = r.u8()? != 0;
                let running_count = if has_running { Some(r.varuint()? as usize) } else { None };
                d.background_work = Some(BackgroundWorkSummary { count, running_count });
            }
            if changed & (1 << 11) != 0 { d.waiting_on = Some(r.varuint()? as usize); }
            if changed & (1 << 12) != 0 { d.current_mode_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 13) != 0 {
                let count = r.varuint()? as usize;
                let mut modes = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    let mf = r.u8()?;
                    let mid = self.rx_intern.read_str(r)?;
                    let label = if mf & 1 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                    let desc = if mf & 2 != 0 { Some(self.rx_intern.read_str(r)?) } else { None };
                    modes.push(AgentMode::from_raw(mid, label, desc));
                }
                d.available_modes = Some(modes);
            }
            if changed & (1 << 14) != 0 {
                let v = read_tpv(r, &mut self.rx_intern, 0)?;
                d.pending_permissions = Vec::<AgentPermissionRequest>::deserialize(v).ok();
            }
            if changed & (1 << 15) != 0 {
                d.persistence = Some(read_tpv(r, &mut self.rx_intern, 0)?);
            }
            if changed & (1 << 16) != 0 {
                let has_sid = r.u8()? != 0;
                let session_id = if has_sid { Some(self.rx_intern.read_str(r)?) } else { None };
                d.runtime_info = Some(AgentRuntimeInfo { session_id });
            }
            if changed & (1 << 17) != 0 { d.last_usage = Some(read_usage(r)?); }
            if changed & (1 << 18) != 0 { d.last_error = Some(r.raw_str()?); }
            if changed & (1 << 19) != 0 { d.title = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 20) != 0 {
                let count = r.varuint()? as usize;
                let mut map = BTreeMap::new();
                for _ in 0..count {
                    let k = self.rx_intern.read_str(r)?;
                    let v = self.rx_intern.read_str(r)?;
                    map.insert(k, v);
                }
                d.labels = Some(map);
            }
            if changed & (1 << 21) != 0 { d.requires_attention = Some(r.u8()? != 0); }
            if changed & (1 << 22) != 0 { d.attention_reason = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 23) != 0 { d.archived_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 24) != 0 { d.background = Some(r.u8()? != 0); }
            if changed & (1 << 25) != 0 {
                let v = read_tpv(r, &mut self.rx_intern, 0)?;
                d.metadata = Some(match v {
                    Value::Object(m) => m.into_iter().collect(),
                    _ => BTreeMap::new(),
                });
            }
            if changed & (1 << 26) != 0 {
                d.session_metrics = Some(read_agent_metrics(r, &mut self.rx_intern)?);
            }
        }
        if has_project {
            d.project = Some(read_project_placement(r, &mut self.rx_intern)?);
        }
        Ok((AgentSnapshotOrDelta::Delta(d), is_status))
    }

    #[inline]
    fn read_workspace_entry(
        &mut self,
        r: &mut ByteReader<'_>,
    ) -> Result<WorkspaceOrDelta, &'static str> {
        let flags = r.u8()?;
        let is_delta = flags & 1 != 0;
        let has_cleared = flags & 2 != 0;

        if is_delta && !has_cleared {
            let id = self.rx_intern.read_arc(r)?;
            let changed = r.varuint()?;
            if (changed & !WORKSPACE_FAST_DELTA_MASK) == 0 {
                let mut d = WorkspaceFastDelta { id, ..Default::default() };
                if changed & (1 << 14) != 0 {
                    d.status = Some(self.rx_intern.read_arc(r)?);
                }
                if changed & (1 << 15) != 0 {
                    d.activity_at = Some(self.rx_ts.read_tp(r, &mut self.rx_intern)?);
                }
                if changed & (1 << 17) != 0 {
                    d.updated_at = Some(self.rx_ts.read_tp(r, &mut self.rx_intern)?);
                }
                if changed & (1 << 19) != 0 {
                    let additions = r.varuint()? as usize;
                    let deletions = r.varuint()? as usize;
                    d.diff_stat = Some(WorkspaceDiffStat { additions, deletions });
                }
                return Ok(WorkspaceOrDelta::FastDelta(d));
            }
            return self.read_workspace_full_delta(r, id.as_ref().to_owned(), changed, 0);
        }

        let id = self.rx_intern.read_str(r)?;
        let changed = r.varuint()?;
        let cleared = if has_cleared { r.varuint()? } else { 0 };

        if is_delta {
            return self.read_workspace_full_delta(r, id, changed, cleared);
        }

        let mut ws = WorkspaceDescriptor { id, ..Default::default() };
        if changed != 0 {
            if changed & (1 << 0) != 0 { ws.project_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 1) != 0 { ws.project_display_name = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 2) != 0 { ws.project_custom_name = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 3) != 0 { ws.project_root_path = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 4) != 0 { ws.workspace_directory = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 5) != 0 { ws.worktree_slug = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 6) != 0 { ws.project_kind = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 7) != 0 { ws.workspace_kind = self.rx_intern.read_str(r)?; }
            if changed & (1 << 8) != 0 { ws.name = self.rx_intern.read_str(r)?; }
            if changed & (1 << 9) != 0 { ws.title = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 10) != 0 { ws.branch = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 11) != 0 { ws.pinned_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 12) != 0 { ws.background = Some(r.u8()? != 0); }
            if changed & (1 << 13) != 0 { ws.archiving_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 14) != 0 { ws.status = self.rx_intern.read_str(r)?; }
            if changed & (1 << 15) != 0 { ws.activity_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 16) != 0 { ws.created_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 17) != 0 { ws.updated_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 18) != 0 { ws.last_user_message_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 19) != 0 {
                let additions = r.varuint()? as usize;
                let deletions = r.varuint()? as usize;
                ws.diff_stat = Some(WorkspaceDiffStat { additions, deletions });
            }
            if changed & (1 << 20) != 0 {
                ws.project = Some(read_project_placement(r, &mut self.rx_intern)?);
            }
            if changed & (1 << 21) != 0 {
                ws.git_runtime = Some(read_tpv(r, &mut self.rx_intern, 0)?);
            }
            if changed & (1 << 22) != 0 { ws.forge = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 23) != 0 {
                ws.github_runtime = Some(read_forge_runtime(r, &mut self.rx_intern)?);
            }
        }
        if self.version >= 3 && !ws.id.is_empty() && self.ws_slots.len() < MAX_ENTITY_SLOTS {
            self.ws_slots.push(Arc::from(ws.id.as_str()));
        }
        Ok(WorkspaceOrDelta::Full(Box::new(ws)))
    }

    #[cold]
    fn read_workspace_full_delta(
        &mut self,
        r: &mut ByteReader<'_>,
        id: String,
        changed: u64,
        cleared: u64,
    ) -> Result<WorkspaceOrDelta, &'static str> {
        let mut d = Box::new(WorkspaceDelta {
            id,
            changed,
            cleared,
            ..Default::default()
        });
        if changed != 0 {
            if changed & (1 << 0) != 0 { d.project_id = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 1) != 0 { d.project_display_name = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 2) != 0 { d.project_custom_name = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 3) != 0 { d.project_root_path = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 4) != 0 { d.workspace_directory = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 5) != 0 { d.worktree_slug = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 6) != 0 { d.project_kind = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 7) != 0 { d.workspace_kind = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 8) != 0 { d.name = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 9) != 0 { d.title = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 10) != 0 { d.branch = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 11) != 0 { d.pinned_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 12) != 0 { d.background = Some(r.u8()? != 0); }
            if changed & (1 << 13) != 0 { d.archiving_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 14) != 0 { d.status = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 15) != 0 { d.activity_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 16) != 0 { d.created_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 17) != 0 { d.updated_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 18) != 0 { d.last_user_message_at = Some(self.rx_ts.read(r, &mut self.rx_intern)?); }
            if changed & (1 << 19) != 0 {
                let additions = r.varuint()? as usize;
                let deletions = r.varuint()? as usize;
                d.diff_stat = Some(WorkspaceDiffStat { additions, deletions });
            }
            if changed & (1 << 20) != 0 {
                d.project = Some(read_project_placement(r, &mut self.rx_intern)?);
            }
            if changed & (1 << 21) != 0 {
                d.git_runtime = Some(read_tpv(r, &mut self.rx_intern, 0)?);
            }
            if changed & (1 << 22) != 0 { d.forge = Some(self.rx_intern.read_str(r)?); }
            if changed & (1 << 23) != 0 {
                d.github_runtime = Some(read_forge_runtime(r, &mut self.rx_intern)?);
            }
        }
        Ok(WorkspaceOrDelta::Delta(d))
    }

    // -----------------------------------------------------------------------
    // Outbound C2S Frame Encoders
    // -----------------------------------------------------------------------

    fn finalize_tx_ref(&mut self, is_batch: bool) -> &[u8] {
        let raw_len = self.tx_buf.len() - 2;
        let v3_bit = if self.version >= 3 { TP_FLAG_V3 } else { 0 };
        let batch_bit = if is_batch { TP_FLAG_BATCH } else { 0 };
        let max_lz4 = if self.version >= 3 { TP3_LZ4_MAX_BYTES } else { TP_LZ4_MAX_BYTES };

        // TP3 rolling 64 KiB stream-dictionary LZ4 path (pre-seeded with TP3_STATIC_DICT)
        if self.version >= 3 && raw_len <= max_lz4 {
            if raw_len >= TP3_STREAM_LZ4_MIN_BYTES {
                let enc = self.tx_lz4_stream.get_or_insert_with(Lz4StreamEncoder::new);
                enc.compress_and_advance(&self.tx_buf[2..], &mut self.comp_buf);
                let mut hdr = [0u8; 8];
                let mut hlen = 2usize;
                hdr[0] = TP_MAGIC;
                hdr[1] = TP_COMP_LZ4 | batch_bit | TP_FLAG_V3 | TP_FLAG_STREAM_DICT;
                let mut n = raw_len as u64;
                while n >= 0x80 {
                    hdr[hlen] = ((n & 0x7f) as u8) | 0x80;
                    hlen += 1;
                    n >>= 7;
                }
                hdr[hlen] = n as u8;
                hlen += 1;
                if hlen + self.comp_buf.len() < self.tx_buf.len() {
                    self.tx_buf.clear();
                    self.tx_buf.extend_from_slice(&hdr[..hlen]);
                    self.tx_buf.extend_from_slice(&self.comp_buf);
                    return &self.tx_buf;
                }
                self.tx_buf[1] = TP_COMP_NONE | batch_bit | TP_FLAG_V3 | TP_FLAG_STREAM_DICT;
                return &self.tx_buf;
            }
            if raw_len >= TP3_STREAM_HIST_MIN_BYTES {
                self.tx_lz4_stream
                    .get_or_insert_with(Lz4StreamEncoder::new)
                    .record_uncompressed(&self.tx_buf[2..]);
                self.tx_buf[1] = TP_COMP_NONE | batch_bit | TP_FLAG_V3 | TP_FLAG_STREAM_DICT;
                return &self.tx_buf;
            }
        }

        let min_comp = if self.version >= 3 { TP3_MIN_COMPRESS_BYTES } else { TP_MIN_COMPRESS_BYTES };
        if raw_len >= min_comp {
            if raw_len <= max_lz4 {
                lz4_compress_block(&self.tx_buf[2..], &mut self.comp_buf);
                let mut hdr = [0u8; 8];
                let mut hlen = 2usize;
                hdr[0] = TP_MAGIC;
                hdr[1] = TP_COMP_LZ4 | batch_bit | v3_bit;
                let mut n = raw_len as u64;
                while n >= 0x80 {
                    hdr[hlen] = ((n & 0x7f) as u8) | 0x80;
                    hlen += 1;
                    n >>= 7;
                }
                hdr[hlen] = n as u8;
                hlen += 1;
                if hlen + self.comp_buf.len() < self.tx_buf.len() {
                    self.tx_buf.clear();
                    self.tx_buf.extend_from_slice(&hdr[..hlen]);
                    self.tx_buf.extend_from_slice(&self.comp_buf);
                    return &self.tx_buf;
                }
            } else {
                let deflater = self
                    .deflater
                    .get_or_insert_with(|| Compress::new(Compression::fast(), false));
                deflater.reset();
                self.comp_buf.clear();
                self.comp_buf.reserve(raw_len + 64);
                if let Ok(Status::StreamEnd) = deflater.compress_vec(
                    &self.tx_buf[2..],
                    &mut self.comp_buf,
                    FlushCompress::Finish,
                ) {
                    let mut hdr = [0u8; 8];
                    let mut hlen = 2usize;
                    hdr[0] = TP_MAGIC;
                    hdr[1] = TP_COMP_DEFLATE_RAW | batch_bit | v3_bit;
                    let mut n = raw_len as u64;
                    while n >= 0x80 {
                        hdr[hlen] = ((n & 0x7f) as u8) | 0x80;
                        hlen += 1;
                        n >>= 7;
                    }
                    hdr[hlen] = n as u8;
                    hlen += 1;
                    if hlen + self.comp_buf.len() < self.tx_buf.len() {
                        self.tx_buf.clear();
                        self.tx_buf.extend_from_slice(&hdr[..hlen]);
                        self.tx_buf.extend_from_slice(&self.comp_buf);
                        return &self.tx_buf;
                    }
                }
            }
        }
        &self.tx_buf
    }

    fn finalize_tx(&mut self, is_batch: bool) -> Vec<u8> {
        self.finalize_tx_ref(is_batch).to_vec()
    }

    /// Zero-allocation variant of `encode_ops_batch` returning a slice into `self.tx_buf`.
    pub fn encode_ops_batch_ref(&mut self, ops: &[TpC2sOp]) -> Option<&[u8]> {
        if ops.is_empty() {
            return None;
        }
        // On TP1, a PingHeartbeat expands into 2 ops (Heartbeat + Ping)
        let logical_count: usize = ops
            .iter()
            .map(|op| {
                if self.version < 3 && matches!(op, TpC2sOp::PingHeartbeat { .. }) {
                    2
                } else {
                    1
                }
            })
            .sum();
        let is_batch = logical_count > 1;
        self.tx_buf.clear();
        self.tx_buf.push(TP_MAGIC);
        self.tx_buf.push(
            TP_COMP_NONE
                | if is_batch { TP_FLAG_BATCH } else { 0 }
                | if self.version >= 3 { TP_FLAG_V3 } else { 0 },
        );
        if is_batch {
            write_varuint(&mut self.tx_buf, logical_count as u64);
        }
        for op in ops {
            self.write_c2s_op(op)?;
        }
        Some(self.finalize_tx_ref(is_batch))
    }

    /// Encode a batch of typed `TpC2sOp` commands directly into one TP1/TP3 binary frame,
    /// avoiding intermediate JSON serialization and re-parsing.
    pub fn encode_ops_batch(&mut self, ops: &[TpC2sOp]) -> Option<Vec<u8>> {
        self.encode_ops_batch_ref(ops).map(|b| b.to_vec())
    }

    fn write_c2s_op(&mut self, op: &TpC2sOp) -> Option<()> {
        match op {
            TpC2sOp::Ping { request_id, client_sent_at } => {
                self.tx_buf.push(c2s::PING);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                write_varuint(&mut self.tx_buf, *client_sent_at);
            }
            TpC2sOp::Heartbeat { focused_agent_id, app_visible, last_activity_at } => {
                self.tx_buf.push(c2s::HEARTBEAT);
                self.tx_buf.push(
                    u8::from(*app_visible) | if focused_agent_id.is_some() { 2 } else { 0 },
                );
                if let Some(id) = focused_agent_id {
                    self.tx_intern.write(&mut self.tx_buf, id);
                }
                self.tx_ts
                    .write(&mut self.tx_buf, &mut self.tx_intern, last_activity_at);
            }
            TpC2sOp::PingHeartbeat {
                request_id,
                client_sent_at,
                focused_agent_id,
                app_visible,
                last_activity_at,
            } => {
                if self.version >= 3 {
                    self.tx_buf.push(c2s::PING_HEARTBEAT);
                    let mut flags = u8::from(*app_visible);
                    if focused_agent_id.is_some() {
                        flags |= 2;
                    }
                    if last_activity_at.is_some() {
                        flags |= 4;
                    }
                    self.tx_buf.push(flags);
                    self.tx_req_id.write(&mut self.tx_buf, request_id);
                    write_varuint(&mut self.tx_buf, *client_sent_at);
                    if let Some(id) = focused_agent_id {
                        self.tx_intern.write(&mut self.tx_buf, id);
                    }
                    if let Some(ts) = last_activity_at {
                        self.tx_ts.write(&mut self.tx_buf, &mut self.tx_intern, ts);
                    }
                } else {
                    self.tx_buf.push(c2s::HEARTBEAT);
                    self.tx_buf.push(
                        u8::from(*app_visible) | if focused_agent_id.is_some() { 2 } else { 0 },
                    );
                    if let Some(id) = focused_agent_id {
                        self.tx_intern.write(&mut self.tx_buf, id);
                    }
                    let ts_owned;
                    let ts_str = match last_activity_at.as_deref() {
                        Some(s) => s,
                        None => {
                            ts_owned = format_iso_ms(*client_sent_at as i64);
                            &ts_owned
                        }
                    };
                    self.tx_ts.write(&mut self.tx_buf, &mut self.tx_intern, ts_str);
                    self.tx_buf.push(c2s::PING);
                    self.tx_req_id.write(&mut self.tx_buf, request_id);
                    write_varuint(&mut self.tx_buf, *client_sent_at);
                }
            }
            TpC2sOp::FetchWorkspaces { request_id } => {
                self.tx_buf.push(c2s::FETCH_WORKSPACES);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
            }
            TpC2sOp::FetchAgents { request_id } => {
                self.tx_buf.push(c2s::FETCH_AGENTS);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                self.tx_buf.push(0);
            }
            TpC2sOp::FetchArchivedAgents { request_id, cursor } => {
                self.tx_buf.push(c2s::FETCH_AGENTS);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                let flags = 1 | if cursor.is_some() { 2 } else { 0 };
                self.tx_buf.push(flags);
                if let Some(c) = cursor {
                    self.tx_intern.write(&mut self.tx_buf, c);
                }
            }
            TpC2sOp::SimpleReq { kind, request_id } => {
                self.tx_buf.push(c2s::SIMPLE_REQ);
                self.tx_buf.push(*kind);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
            }
            TpC2sOp::SubscribeTimeline { request_id, agent_ids } => {
                self.tx_buf.push(c2s::SUBSCRIBE_TIMELINE);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                write_varuint(&mut self.tx_buf, agent_ids.len() as u64);
                for id in agent_ids {
                    self.tx_intern.write(&mut self.tx_buf, id);
                }
            }
            TpC2sOp::FetchTimeline {
                request_id,
                agent_id,
                direction,
                cursor,
                limit,
                canonical,
            } => {
                let mut flags = *direction & 3;
                if *canonical {
                    flags |= 4;
                }
                if cursor.is_some() {
                    flags |= 16;
                }
                self.tx_buf.push(c2s::FETCH_TIMELINE);
                self.tx_buf.push(flags);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                self.tx_intern.write(&mut self.tx_buf, agent_id);
                write_varuint(&mut self.tx_buf, *limit as u64);
                if let Some(c) = cursor {
                    self.tx_intern.write(&mut self.tx_buf, &c.epoch);
                    write_varuint(&mut self.tx_buf, c.seq);
                }
            }
            TpC2sOp::ReleaseSub { request_id, subscription_id } => {
                self.tx_buf.push(c2s::RELEASE_SUB);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                self.tx_intern.write(&mut self.tx_buf, subscription_id);
            }
            TpC2sOp::SetEventSubs { request_id, notifications, events } => {
                self.tx_buf.push(c2s::SET_EVENT_SUBS);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                self.tx_buf.push(u8::from(*notifications));
                write_varuint(&mut self.tx_buf, events.len() as u64);
                for ev in events {
                    self.tx_intern.write(&mut self.tx_buf, ev);
                }
            }
            TpC2sOp::AgentAction { action, request_id, agent_id } => {
                self.tx_buf.push(c2s::AGENT_ACTION);
                self.tx_buf.push(*action);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                self.tx_intern.write(&mut self.tx_buf, agent_id);
            }
            TpC2sOp::TerminalInput { terminal_id, data } => {
                self.tx_buf.push(c2s::TERMINAL_INPUT);
                self.tx_intern.write(&mut self.tx_buf, terminal_id);
                write_raw_str(&mut self.tx_buf, data);
            }
            TpC2sOp::TerminalResize { terminal_id, rows, cols, claim } => {
                if self.version >= 3 {
                    self.tx_buf.push(c2s::TERMINAL_RESIZE);
                    self.tx_buf.push(u8::from(*claim));
                    self.tx_intern.write(&mut self.tx_buf, terminal_id);
                    write_varuint(&mut self.tx_buf, *rows as u64);
                    write_varuint(&mut self.tx_buf, *cols as u64);
                } else {
                    let val: Value = serde_json::from_str(&op.to_legacy_json()).ok()?;
                    self.tx_buf.push(c2s::GENERIC);
                    write_tpv(&mut self.tx_buf, &mut self.tx_intern, &val);
                }
            }
            TpC2sOp::SetAgentOpt { kind, request_id, agent_id, value } => {
                if self.version >= 3 {
                    self.tx_buf.push(c2s::SET_AGENT_OPT);
                    self.tx_buf
                        .push((*kind & 0x7f) | if value.is_some() { 0x80 } else { 0 });
                    self.tx_req_id.write(&mut self.tx_buf, request_id);
                    self.tx_intern.write(&mut self.tx_buf, agent_id);
                    if let Some(v) = value {
                        self.tx_intern.write(&mut self.tx_buf, v);
                    }
                } else {
                    let val: Value = serde_json::from_str(&op.to_legacy_json()).ok()?;
                    self.tx_buf.push(c2s::GENERIC);
                    write_tpv(&mut self.tx_buf, &mut self.tx_intern, &val);
                }
            }
            TpC2sOp::WorkspaceAction { kind, request_id, workspace_id } => {
                if self.version >= 3 {
                    self.tx_buf.push(c2s::WORKSPACE_ACTION);
                    self.tx_buf.push(*kind);
                    self.tx_req_id.write(&mut self.tx_buf, request_id);
                    self.tx_intern.write(&mut self.tx_buf, workspace_id);
                } else {
                    let val: Value = serde_json::from_str(&op.to_legacy_json()).ok()?;
                    self.tx_buf.push(c2s::GENERIC);
                    write_tpv(&mut self.tx_buf, &mut self.tx_intern, &val);
                }
            }
            TpC2sOp::SendMessage {
                request_id,
                agent_id,
                text,
                message_id,
                active_turn_behavior,
                images,
            } => {
                self.tx_buf.push(c2s::SEND_MESSAGE);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                self.tx_intern.write(&mut self.tx_buf, agent_id);
                self.tx_intern.write(&mut self.tx_buf, message_id);
                self.tx_intern.write(&mut self.tx_buf, active_turn_behavior);
                write_raw_str(&mut self.tx_buf, text);
                write_varuint(&mut self.tx_buf, images.len() as u64);
                for (mime, data) in images {
                    self.tx_intern.write(&mut self.tx_buf, mime);
                    write_raw_str(&mut self.tx_buf, data);
                }
            }
            TpC2sOp::FileExplorer { request_id, cwd, path, is_file } => {
                let mut flags = u8::from(*is_file);
                if path.as_deref().is_some_and(|p| !p.is_empty()) {
                    flags |= 2;
                }
                self.tx_buf.push(c2s::FILE_EXPLORER);
                self.tx_buf.push(flags);
                self.tx_req_id.write(&mut self.tx_buf, request_id);
                self.tx_intern.write(&mut self.tx_buf, cwd);
                if let Some(p) = path.as_deref().filter(|p| !p.is_empty()) {
                    self.tx_intern.write(&mut self.tx_buf, p);
                }
            }
            TpC2sOp::RawJson(raw) => {
                let val: Value = serde_json::from_str(raw).ok()?;
                self.write_c2s_value(&val);
            }
        }
        Some(())
    }

    fn begin_single(&mut self) {
        self.tx_buf.clear();
        self.tx_buf.push(TP_MAGIC);
        self.tx_buf.push(TP_COMP_NONE | if self.version >= 3 { TP_FLAG_V3 } else { 0 });
    }

    /// TP3 combined keepalive: encodes both `client_heartbeat` and `ping` into one single frame.
    /// Falls back to a 2-message TP1 batch when running on protocol v1.
    pub fn encode_ping_heartbeat(
        &mut self,
        request_id: &str,
        client_sent_at: u64,
        focused_agent_id: Option<&str>,
        app_visible: bool,
        active_at: Option<&str>,
    ) -> Vec<u8> {
        if self.version >= 3 {
            self.begin_single();
            self.tx_buf.push(c2s::PING_HEARTBEAT);
            let mut flags = u8::from(app_visible);
            if focused_agent_id.is_some() {
                flags |= 2;
            }
            if active_at.is_some() {
                flags |= 4;
            }
            self.tx_buf.push(flags);
            self.tx_req_id.write(&mut self.tx_buf, request_id);
            write_varuint(&mut self.tx_buf, client_sent_at);
            if let Some(id) = focused_agent_id {
                self.tx_intern.write(&mut self.tx_buf, id);
            }
            if let Some(ts) = active_at {
                self.tx_ts.write(&mut self.tx_buf, &mut self.tx_intern, ts);
            }
            return self.finalize_tx(false);
        }
        self.tx_buf.clear();
        self.tx_buf.push(TP_MAGIC);
        self.tx_buf.push(TP_COMP_NONE | TP_FLAG_BATCH);
        write_varuint(&mut self.tx_buf, 2);
        self.tx_buf.push(c2s::HEARTBEAT);
        let mut hflags = u8::from(app_visible);
        if focused_agent_id.is_some() {
            hflags |= 2;
        }
        self.tx_buf.push(hflags);
        if let Some(id) = focused_agent_id {
            self.tx_intern.write(&mut self.tx_buf, id);
        }
        let ts_owned;
        let ts_str = match active_at {
            Some(s) => s,
            None => {
                ts_owned = format_iso_ms(client_sent_at as i64);
                &ts_owned
            }
        };
        self.tx_ts.write(&mut self.tx_buf, &mut self.tx_intern, ts_str);
        self.tx_buf.push(c2s::PING);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        write_varuint(&mut self.tx_buf, client_sent_at);
        self.finalize_tx(true)
    }

    pub fn encode_terminal_resize(
        &mut self,
        terminal_id: &str,
        rows: u16,
        cols: u16,
        claim: bool,
    ) -> Vec<u8> {
        if self.version < 3 {
            let val = serde_json::json!({
                "type": "session",
                "message": {
                    "type": "terminal_input",
                    "terminalId": terminal_id,
                    "message": {
                        "type": "resize",
                        "rows": rows,
                        "cols": cols,
                        "intent": if claim { "claim" } else { "update" }
                    }
                }
            });
            self.begin_single();
            self.tx_buf.push(c2s::GENERIC);
            write_tpv(&mut self.tx_buf, &mut self.tx_intern, &val);
            return self.finalize_tx(false);
        }
        self.begin_single();
        self.tx_buf.push(c2s::TERMINAL_RESIZE);
        self.tx_buf.push(u8::from(claim));
        self.tx_intern.write(&mut self.tx_buf, terminal_id);
        write_varuint(&mut self.tx_buf, rows as u64);
        write_varuint(&mut self.tx_buf, cols as u64);
        self.finalize_tx(false)
    }

    pub fn encode_set_agent_opt(
        &mut self,
        kind: u8,
        request_id: &str,
        agent_id: &str,
        value: Option<&str>,
    ) -> Vec<u8> {
        if self.version < 3 {
            let msg = match kind {
                0 => serde_json::json!({
                    "type": "set_agent_model_request",
                    "requestId": request_id,
                    "agentId": agent_id,
                    "modelId": value
                }),
                1 => serde_json::json!({
                    "type": "set_agent_mode_request",
                    "requestId": request_id,
                    "agentId": agent_id,
                    "modeId": value.unwrap_or("")
                }),
                _ => serde_json::json!({
                    "type": "set_agent_thinking_request",
                    "requestId": request_id,
                    "agentId": agent_id,
                    "thinkingOptionId": value
                }),
            };
            let val = serde_json::json!({ "type": "session", "message": msg });
            self.begin_single();
            self.tx_buf.push(c2s::GENERIC);
            write_tpv(&mut self.tx_buf, &mut self.tx_intern, &val);
            return self.finalize_tx(false);
        }
        self.begin_single();
        self.tx_buf.push(c2s::SET_AGENT_OPT);
        self.tx_buf.push((kind & 0x7f) | if value.is_some() { 0x80 } else { 0 });
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_intern.write(&mut self.tx_buf, agent_id);
        if let Some(v) = value {
            self.tx_intern.write(&mut self.tx_buf, v);
        }
        self.finalize_tx(false)
    }

    pub fn encode_workspace_action(
        &mut self,
        kind: u8,
        request_id: &str,
        workspace_id: &str,
    ) -> Vec<u8> {
        if self.version < 3 {
            let msg = match kind {
                0 => serde_json::json!({
                    "type": "archive_workspace_request",
                    "requestId": request_id,
                    "workspaceId": workspace_id
                }),
                3 => serde_json::json!({
                    "type": "archive_workspace_request",
                    "requestId": request_id,
                    "workspaceId": workspace_id,
                    "force": true
                }),
                _ => serde_json::json!({
                    "type": "workspace.pin.set.request",
                    "requestId": request_id,
                    "workspaceId": workspace_id,
                    "pinned": kind == 1
                }),
            };
            let val = serde_json::json!({ "type": "session", "message": msg });
            self.begin_single();
            self.tx_buf.push(c2s::GENERIC);
            write_tpv(&mut self.tx_buf, &mut self.tx_intern, &val);
            return self.finalize_tx(false);
        }
        self.begin_single();
        self.tx_buf.push(c2s::WORKSPACE_ACTION);
        self.tx_buf.push(kind);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_intern.write(&mut self.tx_buf, workspace_id);
        self.finalize_tx(false)
    }

    pub fn encode_ping(&mut self, request_id: &str, client_sent_at: u64) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::PING);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        write_varuint(&mut self.tx_buf, client_sent_at);
        self.finalize_tx(false)
    }

    pub fn encode_heartbeat(&mut self, agent_id: Option<&str>, focused: bool, active_at: &str) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::HEARTBEAT);
        let mut flags = u8::from(focused);
        if agent_id.is_some() { flags |= 2; }
        self.tx_buf.push(flags);
        if let Some(id) = agent_id {
            self.tx_intern.write(&mut self.tx_buf, id);
        }
        self.tx_ts.write(&mut self.tx_buf, &mut self.tx_intern, active_at);
        self.finalize_tx(false)
    }

    pub fn encode_send_message(
        &mut self,
        request_id: &str,
        agent_id: &str,
        text: &str,
        client_message_id: &str,
        active_turn_behavior: &str,
        images: &[(String, String)],
    ) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::SEND_MESSAGE);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_intern.write(&mut self.tx_buf, agent_id);
        self.tx_intern.write(&mut self.tx_buf, client_message_id);
        self.tx_intern.write(&mut self.tx_buf, active_turn_behavior);
        write_raw_str(&mut self.tx_buf, text);
        write_varuint(&mut self.tx_buf, images.len() as u64);
        for (data, mime) in images {
            self.tx_intern.write(&mut self.tx_buf, mime);
            write_raw_str(&mut self.tx_buf, data);
        }
        self.finalize_tx(false)
    }

    pub fn encode_fetch_timeline(
        &mut self,
        request_id: &str,
        agent_id: &str,
        direction: u8,
        cursor: Option<&TimelineCursor>,
        limit: u32,
        whole_turns: bool,
    ) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::FETCH_TIMELINE);
        let mut flags = direction & 3;
        if whole_turns { flags |= 8; }
        if cursor.is_some() { flags |= 16; }
        self.tx_buf.push(flags);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_intern.write(&mut self.tx_buf, agent_id);
        write_varuint(&mut self.tx_buf, limit as u64);
        if let Some(c) = cursor {
            self.tx_intern.write(&mut self.tx_buf, &c.epoch);
            write_varuint(&mut self.tx_buf, c.seq);
        }
        self.finalize_tx(false)
    }

    pub fn encode_subscribe_timeline(&mut self, request_id: &str, agent_ids: &[String]) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::SUBSCRIBE_TIMELINE);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        write_varuint(&mut self.tx_buf, agent_ids.len() as u64);
        for id in agent_ids {
            self.tx_intern.write(&mut self.tx_buf, id);
        }
        self.finalize_tx(false)
    }

    pub fn encode_fetch_agents(&mut self, request_id: &str) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::FETCH_AGENTS);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_buf.push(0);
        self.finalize_tx(false)
    }

    pub fn encode_fetch_archived_agents(&mut self, request_id: &str, cursor: Option<&str>) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::FETCH_AGENTS);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        let flags = 1 | if cursor.is_some() { 2 } else { 0 };
        self.tx_buf.push(flags);
        if let Some(c) = cursor {
            self.tx_intern.write(&mut self.tx_buf, c);
        }
        self.finalize_tx(false)
    }

    pub fn encode_fetch_workspaces(&mut self, request_id: &str) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::FETCH_WORKSPACES);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.finalize_tx(false)
    }

    pub fn encode_simple_req(&mut self, kind: u8, request_id: &str) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::SIMPLE_REQ);
        self.tx_buf.push(kind);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.finalize_tx(false)
    }

    pub fn encode_release_sub(&mut self, request_id: &str, sub_id: &str) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::RELEASE_SUB);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_intern.write(&mut self.tx_buf, sub_id);
        self.finalize_tx(false)
    }

    pub fn encode_file_explorer(
        &mut self,
        request_id: &str,
        cwd: &str,
        path: Option<&str>,
        is_file: bool,
    ) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::FILE_EXPLORER);
        let mut flags = u8::from(is_file);
        if path.is_some_and(|p| !p.is_empty()) { flags |= 2; }
        self.tx_buf.push(flags);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_intern.write(&mut self.tx_buf, cwd);
        if let Some(p) = path.filter(|p| !p.is_empty()) {
            self.tx_intern.write(&mut self.tx_buf, p);
        }
        self.finalize_tx(false)
    }

    pub fn encode_agent_action(&mut self, action: u8, request_id: &str, agent_id: &str) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::AGENT_ACTION);
        self.tx_buf.push(action);
        self.tx_req_id.write(&mut self.tx_buf, request_id);
        self.tx_intern.write(&mut self.tx_buf, agent_id);
        self.finalize_tx(false)
    }

    pub fn encode_terminal_input(&mut self, terminal_id: &str, data: &str) -> Vec<u8> {
        self.begin_single();
        self.tx_buf.push(c2s::TERMINAL_INPUT);
        self.tx_intern.write(&mut self.tx_buf, terminal_id);
        write_raw_str(&mut self.tx_buf, data);
        self.finalize_tx(false)
    }

    pub fn encode_json_request(&mut self, json_str: &str) -> Option<Vec<u8>> {
        let val: Value = serde_json::from_str(json_str).ok()?;
        self.begin_single();
        self.write_c2s_value(&val);
        Some(self.finalize_tx(false))
    }

    pub fn encode_json_batch(&mut self, json_msgs: &[String]) -> Option<Vec<u8>> {
        if json_msgs.is_empty() {
            return None;
        }
        if json_msgs.len() == 1 {
            return self.encode_json_request(&json_msgs[0]);
        }
        self.tx_buf.clear();
        self.tx_buf.push(TP_MAGIC);
        self.tx_buf.push(
            TP_COMP_NONE | TP_FLAG_BATCH | if self.version >= 3 { TP_FLAG_V3 } else { 0 },
        );
        write_varuint(&mut self.tx_buf, json_msgs.len() as u64);
        for s in json_msgs {
            let val: Value = serde_json::from_str(s).ok()?;
            self.write_c2s_value(&val);
        }
        Some(self.finalize_tx(true))
    }

    fn write_c2s_value(&mut self, val: &Value) {
        if val.get("type").and_then(Value::as_str) == Some("session")
            && let Some(msg) = val.get("message")
            && let Some(msg_type) = msg.get("type").and_then(Value::as_str)
        {
            match msg_type {
                "ping" => {
                    if let (Some(req), Some(ts)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("clientSentAt").and_then(Value::as_u64),
                    ) {
                        self.tx_buf.push(c2s::PING);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        write_varuint(&mut self.tx_buf, ts);
                        return;
                    }
                }
                "client_heartbeat" if msg.get("focusedTerminalId").is_none_or(Value::is_null) => {
                    let focused = msg.get("appVisible").and_then(Value::as_bool).unwrap_or(false);
                    let agent_id = msg.get("focusedAgentId").and_then(Value::as_str);
                    let active_at = msg.get("lastActivityAt").and_then(Value::as_str).unwrap_or("");
                    self.tx_buf.push(c2s::HEARTBEAT);
                    self.tx_buf.push(u8::from(focused) | if agent_id.is_some() { 2 } else { 0 });
                    if let Some(id) = agent_id {
                        self.tx_intern.write(&mut self.tx_buf, id);
                    }
                    self.tx_ts.write(&mut self.tx_buf, &mut self.tx_intern, active_at);
                    return;
                }
                "project.list.request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::SIMPLE_REQ);
                        self.tx_buf.push(simple_req::PROJECT_LIST);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "get_providers_snapshot_request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::SIMPLE_REQ);
                        self.tx_buf.push(simple_req::GET_PROVIDERS_SNAPSHOT);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "daemon.get_status.request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::SIMPLE_REQ);
                        self.tx_buf.push(simple_req::DAEMON_GET_STATUS);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "get_daemon_config_request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::SIMPLE_REQ);
                        self.tx_buf.push(simple_req::GET_DAEMON_CONFIG);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "plugin.list.request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::SIMPLE_REQ);
                        self.tx_buf.push(simple_req::PLUGIN_LIST);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "plugin.catalog.get.request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::SIMPLE_REQ);
                        self.tx_buf.push(simple_req::PLUGIN_CATALOG_GET);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "schedule/list" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::SIMPLE_REQ);
                        self.tx_buf.push(simple_req::SCHEDULE_LIST);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "fetch_agents_request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::FETCH_AGENTS);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_buf.push(0);
                        return;
                    }
                }
                "fetch_workspaces_request" => {
                    if let Some(req) = msg.get("requestId").and_then(Value::as_str) {
                        self.tx_buf.push(c2s::FETCH_WORKSPACES);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        return;
                    }
                }
                "subscription.release.request" => {
                    if let (Some(req), Some(sub)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("subscriptionId").and_then(Value::as_str),
                    ) {
                        self.tx_buf.push(c2s::RELEASE_SUB);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, sub);
                        return;
                    }
                }
                "session.events.set_subscription.request" => {
                    if let (Some(req), Some(events)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("events").and_then(Value::as_array),
                    ) {
                        let notifs = msg.get("notifications").and_then(Value::as_bool).unwrap_or(false);
                        self.tx_buf.push(c2s::SET_EVENT_SUBS);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_buf.push(u8::from(notifs));
                        write_varuint(&mut self.tx_buf, events.len() as u64);
                        for ev in events {
                            self.tx_intern.write(&mut self.tx_buf, ev.as_str().unwrap_or(""));
                        }
                        return;
                    }
                }
                "agent.timeline.set_subscription.request" => {
                    if let (Some(req), Some(ids)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("agentIds").and_then(Value::as_array),
                    ) {
                        self.tx_buf.push(c2s::SUBSCRIBE_TIMELINE);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        write_varuint(&mut self.tx_buf, ids.len() as u64);
                        for id in ids {
                            self.tx_intern.write(&mut self.tx_buf, id.as_str().unwrap_or(""));
                        }
                        return;
                    }
                }
                "fetch_agent_timeline_request" => {
                    if let (Some(req), Some(agent_id), Some(limit)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("agentId").and_then(Value::as_str),
                        msg.get("limit").and_then(Value::as_u64),
                    ) {
                        let dir = match msg.get("direction").and_then(Value::as_str) {
                            Some("before") => 1u8,
                            Some("after") => 2u8,
                            _ => 0u8,
                        };
                        let canonical = msg.get("projection").and_then(Value::as_str) == Some("canonical");
                        let whole_turns = msg.get("wholeTurns").and_then(Value::as_bool).unwrap_or(false);
                        let cursor = msg.get("cursor").and_then(|c| {
                            Some((c.get("epoch")?.as_str()?, c.get("seq")?.as_u64()?))
                        });
                        let mut flags = dir;
                        if canonical { flags |= 4; }
                        if whole_turns { flags |= 8; }
                        if cursor.is_some() { flags |= 16; }
                        self.tx_buf.push(c2s::FETCH_TIMELINE);
                        self.tx_buf.push(flags);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, agent_id);
                        write_varuint(&mut self.tx_buf, limit);
                        if let Some((epoch, seq)) = cursor {
                            self.tx_intern.write(&mut self.tx_buf, epoch);
                            write_varuint(&mut self.tx_buf, seq);
                        }
                        return;
                    }
                }
                "send_agent_message_request" => {
                    if let (Some(req), Some(agent_id), Some(text), Some(msg_id), Some(behavior)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("agentId").and_then(Value::as_str),
                        msg.get("text").and_then(Value::as_str),
                        msg.get("messageId").and_then(Value::as_str),
                        msg.get("activeTurnBehavior").and_then(Value::as_str),
                    ) {
                        self.tx_buf.push(c2s::SEND_MESSAGE);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, agent_id);
                        self.tx_intern.write(&mut self.tx_buf, msg_id);
                        self.tx_intern.write(&mut self.tx_buf, behavior);
                        write_raw_str(&mut self.tx_buf, text);
                        let imgs = msg.get("images").and_then(Value::as_array);
                        let count = imgs.map_or(0, Vec::len);
                        write_varuint(&mut self.tx_buf, count as u64);
                        if let Some(imgs) = imgs {
                            for img in imgs {
                                self.tx_intern.write(
                                    &mut self.tx_buf,
                                    img.get("mimeType").and_then(Value::as_str).unwrap_or(""),
                                );
                                write_raw_str(
                                    &mut self.tx_buf,
                                    img.get("data").and_then(Value::as_str).unwrap_or(""),
                                );
                            }
                        }
                        return;
                    }
                }
                "file_explorer_request" => {
                    let custom_limit = msg
                        .get("maxBytes")
                        .and_then(Value::as_u64)
                        .is_some_and(|limit| limit != 262144);
                    if !custom_limit
                        && let (Some(req), Some(cwd), Some(mode)) = (
                            msg.get("requestId").and_then(Value::as_str),
                            msg.get("cwd").and_then(Value::as_str),
                            msg.get("mode").and_then(Value::as_str),
                        )
                    {
                        let is_file = mode == "file";
                        let path = msg.get("path").and_then(Value::as_str).filter(|p| !p.is_empty());
                        let mut flags = u8::from(is_file);
                        if path.is_some() { flags |= 2; }
                        self.tx_buf.push(c2s::FILE_EXPLORER);
                        self.tx_buf.push(flags);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, cwd);
                        if let Some(p) = path {
                            self.tx_intern.write(&mut self.tx_buf, p);
                        }
                        return;
                    }
                }
                "clear_agent_attention"
                | "cancel_agent_request"
                | "archive_agent_request"
                | "delete_agent_request"
                | "refresh_agent_request" => {
                    if let Some(agent_id) = msg.get("agentId").and_then(Value::as_str) {
                        let action = match msg_type {
                            "clear_agent_attention" => agent_action::CLEAR_ATTENTION,
                            "cancel_agent_request" => agent_action::CANCEL,
                            "archive_agent_request" => agent_action::ARCHIVE,
                            "delete_agent_request" => agent_action::DELETE,
                            _ => agent_action::RELOAD,
                        };
                        let req = msg.get("requestId").and_then(Value::as_str).unwrap_or("");
                        self.tx_buf.push(c2s::AGENT_ACTION);
                        self.tx_buf.push(action);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, agent_id);
                        return;
                    }
                }
                "terminal_input" => {
                    if let Some(tid) = msg.get("terminalId").and_then(Value::as_str)
                        && let Some(inner) = msg.get("message")
                    {
                        match inner.get("type").and_then(Value::as_str) {
                            Some("input") => {
                                if let Some(data) = inner.get("data").and_then(Value::as_str) {
                                    self.tx_buf.push(c2s::TERMINAL_INPUT);
                                    self.tx_intern.write(&mut self.tx_buf, tid);
                                    write_raw_str(&mut self.tx_buf, data);
                                    return;
                                }
                            }
                            Some("resize") if self.version >= 3 => {
                                let intent = inner.get("intent").and_then(Value::as_str);
                                if matches!(intent, None | Some("claim") | Some("update"))
                                    && let (Some(rows), Some(cols)) = (
                                        inner.get("rows").and_then(Value::as_u64),
                                        inner.get("cols").and_then(Value::as_u64),
                                    )
                                {
                                    let claim = intent == Some("claim");
                                    self.tx_buf.push(c2s::TERMINAL_RESIZE);
                                    self.tx_buf.push(u8::from(claim));
                                    self.tx_intern.write(&mut self.tx_buf, tid);
                                    write_varuint(&mut self.tx_buf, rows);
                                    write_varuint(&mut self.tx_buf, cols);
                                    return;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "set_agent_model_request" if self.version >= 3 && msg.get("expectedProvider").is_none() => {
                    if let (Some(req), Some(agent_id)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("agentId").and_then(Value::as_str),
                    ) {
                        let model = msg.get("modelId").and_then(Value::as_str);
                        self.tx_buf.push(c2s::SET_AGENT_OPT);
                        self.tx_buf.push(if model.is_some() { 0x80 } else { 0 });
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, agent_id);
                        if let Some(m) = model {
                            self.tx_intern.write(&mut self.tx_buf, m);
                        }
                        return;
                    }
                }
                "set_agent_mode_request" if self.version >= 3 && msg.get("expectedProvider").is_none() => {
                    if let (Some(req), Some(agent_id), Some(mode)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("agentId").and_then(Value::as_str),
                        msg.get("modeId").and_then(Value::as_str),
                    ) {
                        self.tx_buf.push(c2s::SET_AGENT_OPT);
                        self.tx_buf.push(0x81);
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, agent_id);
                        self.tx_intern.write(&mut self.tx_buf, mode);
                        return;
                    }
                }
                "set_agent_thinking_request" if self.version >= 3 && msg.get("expectedProvider").is_none() => {
                    if let (Some(req), Some(agent_id)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("agentId").and_then(Value::as_str),
                    ) {
                        let thinking = msg.get("thinkingOptionId").and_then(Value::as_str);
                        self.tx_buf.push(c2s::SET_AGENT_OPT);
                        self.tx_buf.push(2 | if thinking.is_some() { 0x80 } else { 0 });
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, agent_id);
                        if let Some(t) = thinking {
                            self.tx_intern.write(&mut self.tx_buf, t);
                        }
                        return;
                    }
                }
                "archive_workspace_request" if self.version >= 3 => {
                    if let (Some(req), Some(ws_id)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("workspaceId").and_then(Value::as_str),
                    ) {
                        let force = msg.get("force").and_then(Value::as_bool).unwrap_or(false);
                        self.tx_buf.push(c2s::WORKSPACE_ACTION);
                        self.tx_buf.push(if force { 3 } else { 0 });
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, ws_id);
                        return;
                    }
                }
                "workspace.pin.set.request" if self.version >= 3 => {
                    if let (Some(req), Some(ws_id), Some(pinned)) = (
                        msg.get("requestId").and_then(Value::as_str),
                        msg.get("workspaceId").and_then(Value::as_str),
                        msg.get("pinned").and_then(Value::as_bool),
                    ) {
                        self.tx_buf.push(c2s::WORKSPACE_ACTION);
                        self.tx_buf.push(if pinned { 1 } else { 2 });
                        self.tx_req_id.write(&mut self.tx_buf, req);
                        self.tx_intern.write(&mut self.tx_buf, ws_id);
                        return;
                    }
                }
                _ => {}
            }
        }
        self.tx_buf.push(c2s::GENERIC);
        write_tpv(&mut self.tx_buf, &mut self.tx_intern, val);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        AgentSnapshot, ProjectDescriptor, ProjectPlacement, TimelineCursor, TimelineEntryPayload,
        TimelineItem, WorkspaceDescriptor, build_fetch_agents, build_fetch_timeline,
        build_fetch_workspaces, build_heartbeat, build_send_message, build_session_ping,
        build_subscribe_timeline,
    };
    use serde::Deserialize;
    use std::time::Instant;

    #[test]
    fn iso_calendar_roundtrips_exact_timestamps() {
        for ts in [
            "2026-12-28T21:57:19.123Z",
            "2026-01-01T00:00:00.000Z",
            "2024-02-29T23:59:59.999Z",
            "1970-01-01T00:00:00.000Z",
            "2026-12-28T21:57:19Z",
            "2024-02-29T12:34:56Z",
        ] {
            if ts.len() == 24 {
                let ms = parse_iso_ms(ts).expect("valid ms iso");
                assert_eq!(format_iso_ms(ms), ts);
            } else {
                let sec = parse_iso_sec(ts).expect("valid sec iso");
                assert_eq!(format_iso_sec(sec), ts);
            }
        }
    }

    #[test]
    fn lz4_block_roundtrips_various_inputs() {
        let mut comp = Vec::new();
        let mut decomp = Vec::new();
        for data in [
            b"hello world".as_slice(),
            &b"aaaaaaaaaaaaabbbbbbbbbbbbbcccccccccccccddddddddddddd".repeat(50),
            &b"fn foo(x: usize) -> usize { x * 2 + 1 }\n".repeat(200),
        ] {
            lz4_compress_block(data, &mut comp);
            lz4_decompress_block(&comp, &mut decomp, data.len()).expect("lz4 decompress");
            assert_eq!(decomp.as_slice(), data);
        }
    }

    #[test]
    fn intern_table_wraps_cleanly_past_capacity() {
        let mut enc = InternEncoder::new();
        let mut dec = InternDecoder::new();
        let mut buf = Vec::new();
        for i in 0..5000usize {
            let s = format!("dynamic-string-{i}");
            enc.write(&mut buf, &s);
            enc.write(&mut buf, &s);
        }
        let mut r = ByteReader::new(&buf);
        for i in 0..5000usize {
            let expected = format!("dynamic-string-{i}");
            assert_eq!(dec.read_str(&mut r).unwrap(), expected);
            assert_eq!(dec.read_str(&mut r).unwrap(), expected);
        }
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn timeline_reads_interned_key_after_the_arena_is_full() {
        fn decode(dec: &mut TurbopaseoClientSession, frame: &[u8]) -> TpInboundMessage {
            let mut decoded = None;
            dec.decode_frame_ref(frame, |m| {
                if let TpInboundRef::Owned(msg) = m {
                    decoded = Some(msg);
                }
            })
            .unwrap();
            decoded.expect("an owned message")
        }
        let object = |key: &str| Value::Object(Map::from_iter([(key.to_owned(), Value::Null)]));
        // The third round starts with more than 2 MiB of strings.
        let key = |i: usize| {
            let digits = match i {
                0..=184 => 5,
                185 => 224,
                _ => 255,
            };
            format!("k{i:0digits$}")
        };
        let slots = INTERN_TABLE_SIZE - INTERN_DYNAMIC_START;
        let mut enc = InternEncoder::new();
        let mut dec = TurbopaseoClientSession::with_version(3);
        for key in (0..3 * slots).map(key).chain(["new-key-1".to_owned()]) {
            let mut frame = vec![TP_MAGIC, TP_FLAG_V3, s2c::GENERIC_TOP];
            write_tpv(&mut frame, &mut enc, &object(&key));
            let TpInboundMessage::GenericTop(value) = decode(&mut dec, &frame) else {
                panic!("expected GenericTop");
            };
            assert_eq!(value, object(&key));
        }

        let live = object(&key(2 * slots + 1));
        let mut frame = vec![TP_MAGIC, TP_FLAG_V3, s2c::FETCH_TIMELINE_RESP];
        frame.extend_from_slice(&[0, 0, 0, 1]); // flags, flags2, empty agent id, one entry
        frame.extend_from_slice(&[(1 << 2) | (1 << 3), 0]); // implied seq range, empty timestamp
        frame.extend_from_slice(&[9, 0, 0, 0]); // plugin item with empty ids and kind
        let data_start = frame.len();
        write_tpv(&mut frame, &mut enc, &live);
        assert_eq!(frame.len() - data_start, 4, "the key must be an intern reference");
        let TpInboundMessage::FetchTimelineResponse { entries, .. } = decode(&mut dec, &frame) else {
            panic!("expected FetchTimelineResponse");
        };
        assert!(matches!(&entries[0].item, TimelineItem::Plugin { data, .. } if *data == live));
    }

    #[test]
    fn intern_arena_stays_bounded_and_keeps_every_live_string() {
        let slots = INTERN_TABLE_SIZE - INTERN_DYNAMIC_START;
        let path = |i: usize| format!("é{i:0254}");
        let mut enc = InternEncoder::new();
        let mut dec = TurbopaseoClientSession::with_version(3);
        for i in 0..6 * slots {
            // A new string, then the oldest one that the encoder still references.
            for expected in [path(i), path((i + 1).saturating_sub(slots))] {
                let mut frame = vec![TP_MAGIC, TP_FLAG_V3, s2c::DIFF_CHUNK, 1];
                enc.write(&mut frame, &expected);
                write_varuint(&mut frame, 0);
                let mut matches = false;
                dec.decode_frame_ref(&frame, |m| {
                    matches = matches!(m, TpInboundRef::DiffChunk { path, .. } if path == expected);
                })
                .unwrap();
                assert!(matches, "string {i}");
            }
            assert!(dec.rx_intern.arena.len() <= INTERN_ARENA_COMPACT_BYTES + INTERN_MAX_BYTES);
        }
    }

    #[test]
    fn req_id_codec_roundtrips_and_compacts() {
        let mut enc = ReqIdState::default();
        let mut dec = ReqIdState::default();
        let mut buf = Vec::new();
        let ids: Vec<String> = [
            "ping-1", "ping-2", "ping-3", "ping-10", "req-01", "req-100", "req-101", "plain", "",
            "42", "43",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        for id in &ids {
            enc.write(&mut buf, id);
        }
        let mut r = ByteReader::new(&buf);
        for id in &ids {
            assert_eq!(dec.read_str(&mut r).unwrap(), *id);
        }
        assert_eq!(r.remaining(), 0);

        // Verify C2S fixture export if TP1_C2S_OUT is set
        if let Ok(out_path) = std::env::var("TP1_C2S_OUT") {
            let mut client = TurbopaseoClientSession::new();
            let mut out = Vec::new();
            let mut push = |json: String, tp: Vec<u8>| {
                out.extend_from_slice(&(json.len() as u32).to_le_bytes());
                out.extend_from_slice(json.as_bytes());
                out.extend_from_slice(&(tp.len() as u32).to_le_bytes());
                out.extend_from_slice(&tp);
            };
            for i in 0..50u64 {
                let req = format!("ping-{}", i + 1);
                let ts = 1_798_491_720_000 + i * 1000;
                push(build_session_ping(&req, ts), client.encode_ping(&req, ts));
            }
            for i in 0..40u64 {
                let ts = format!("2026-12-28T21:00:{:02}.000Z", i % 60);
                let ag = format!("agent-{}", i % 5);
                push(
                    build_heartbeat(Some(&ag), true, &ts),
                    client.encode_heartbeat(Some(&ag), true, &ts),
                );
            }
            for i in 0..30u64 {
                let req = format!("tl-{}", i + 1);
                let ag = format!("agent-{}", i % 5);
                let cur = TimelineCursor { epoch: "ep-1".into(), seq: 100 + i * 20 };
                push(
                    build_fetch_timeline(&req, &ag, Some(&cur), 100),
                    client.encode_fetch_timeline(&req, &ag, 1, Some(&cur), 100, true),
                );
            }
            for i in 0..20u64 {
                let req = format!("msg-{}", i + 1);
                let ag = format!("agent-{}", i % 5);
                let cm = format!("cm-{}", i + 1);
                let txt = format!("Please inspect module {i} and run the unit tests.");
                push(
                    build_send_message(&req, &ag, &txt, &cm, "queue", &[]),
                    client.encode_send_message(&req, &ag, &txt, &cm, "queue", &[]),
                );
            }
            std::fs::write(&out_path, &out).expect("write c2s fixture");
        }
    }

    /// The file that `variable` names, or the committed one from `scripts/tp-wire-fixture.ts`.
    fn wire_fixture(variable: &str, committed: &[u8]) -> Vec<u8> {
        match std::env::var(variable) {
            Ok(path) => std::fs::read(&path).unwrap_or_else(|e| panic!("{variable}: {path}: {e}")),
            Err(_) => committed.to_vec(),
        }
    }

    #[test]
    fn cross_language_fixture_roundtrip_and_benchmark() {
        {
            let mut client = TurbopaseoClientSession::new();
            let batch = vec![
                build_fetch_workspaces("ws-1"),
                build_fetch_agents("ag-1"),
                build_subscribe_timeline("sub-1", &["ag-0".into()]),
                build_fetch_timeline("tl-1", "ag-0", Some(&TimelineCursor { epoch: "ep-1".into(), seq: 10 }), 100),
                build_send_message("msg-1", "ag-0", "hello world", "cm-1", "queue", &[]),
                build_heartbeat(Some("ag-0"), true, "2026-12-28T21:57:19.000Z"),
                build_session_ping("p-1", 1_798_466_239_000),
            ];
            let json_bytes: usize = batch.iter().map(String::len).sum();
            let tp_bytes = client.encode_json_batch(&batch).expect("batch encode");
            assert!(TurbopaseoClientSession::is_tp_frame(&tp_bytes));
            assert!(tp_bytes.len() * 4 < json_bytes);
        }

        let raw = wire_fixture("TP1_FIXTURE_IN", include_bytes!("../testdata/tp1.bin"));
        let mut pos = 0usize;
        let mut records: Vec<(String, Vec<u8>)> = Vec::new();
        while pos < raw.len() {
            let jlen = u32::from_le_bytes(raw[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            let json = std::str::from_utf8(&raw[pos..pos + jlen]).unwrap().to_owned();
            pos += jlen;
            let tlen = u32::from_le_bytes(raw[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            let tp = raw[pos..pos + tlen].to_vec();
            pos += tlen;
            records.push((json, tp));
        }

        // 1. Semantic equivalence of every TS-encoded TP1 frame with legacy JSON
        let mut decoder = TurbopaseoClientSession::new();
        let mut decoded = Vec::new();
        let mut state_agents: HashMap<String, AgentSnapshot> = HashMap::new();
        let mut state_ws: HashMap<String, WorkspaceDescriptor> = HashMap::new();
        let mut total_json_bytes = 0usize;
        let mut total_tp_bytes = 0usize;

        for (idx, (json_str, tp_frame)) in records.iter().enumerate() {
            total_json_bytes += json_str.len();
            total_tp_bytes += tp_frame.len();
            decoded.clear();
            decoder
                .decode_frame(tp_frame, &mut decoded)
                .unwrap_or_else(|e| panic!("decode failed at record {idx}: {e}"));
            assert_eq!(decoded.len(), 1);

            let val: Value = serde_json::from_str(json_str).unwrap();
            let msg = &val["message"];
            let mtype = msg["type"].as_str().unwrap();
            let p = &msg["payload"];
            match (decoded.pop().unwrap(), mtype) {
                (TpInboundMessage::FetchWorkspacesResponse { workspaces, .. }, "fetch_workspaces_response") => {
                    let expected: Vec<WorkspaceDescriptor> = serde_json::from_value(p["entries"].clone()).unwrap();
                    assert_eq!(workspaces.len(), expected.len());
                    for (entry, b) in workspaces.into_iter().zip(expected.iter()) {
                        let a = match entry {
                            WorkspaceOrDelta::Full(w) => { state_ws.insert(w.id.clone(), (*w).clone()); *w }
                            WorkspaceOrDelta::FastDelta(d) => {
                                let w = state_ws.get_mut(d.id.as_ref()).unwrap();
                                d.apply_to(w);
                                w.clone()
                            }
                            WorkspaceOrDelta::Delta(d) => {
                                let w = state_ws.get_mut(&d.id).unwrap();
                                d.apply_to(w);
                                w.clone()
                            }
                        };
                        assert_eq!(a.id, b.id);
                        assert_eq!(a.name, b.name);
                        assert_eq!(a.status, b.status);
                        assert_eq!(a.updated_at, b.updated_at);
                        assert_eq!(a.diff_stat, b.diff_stat);
                    }
                }
                (TpInboundMessage::FetchAgentsResponse { entries, .. }, "fetch_agents_response") => {
                    let arr = p["entries"].as_array().unwrap();
                    assert_eq!(entries.len(), arr.len());
                    for (entry, item) in entries.into_iter().zip(arr.iter()) {
                        let ag = match entry {
                            AgentSnapshotOrDelta::Full(a, _) => { state_agents.insert(a.id.clone(), (*a).clone()); *a }
                            AgentSnapshotOrDelta::FastDelta(d) => {
                                let a = state_agents.get_mut(d.id.as_ref()).unwrap();
                                d.apply_to(a);
                                a.clone()
                            }
                            AgentSnapshotOrDelta::Delta(d) => {
                                let a = state_agents.get_mut(&d.id).unwrap();
                                d.apply_to(a);
                                a.clone()
                            }
                        };
                        let exp: AgentSnapshot = serde_json::from_value(item["agent"].clone()).unwrap();
                        assert_eq!(ag.id, exp.id);
                        assert_eq!(ag.status, exp.status);
                        assert_eq!(ag.cwd, exp.cwd);
                        assert_eq!(ag.updated_at, exp.updated_at);
                        assert_eq!(ag.last_usage.as_ref().and_then(|u| u.output_tokens), exp.last_usage.as_ref().and_then(|u| u.output_tokens));
                    }
                }
                (TpInboundMessage::FetchTimelineResponse { agent_id, entries, has_older, .. }, "fetch_agent_timeline_response") => {
                    assert_eq!(agent_id, p["agentId"].as_str().unwrap());
                    assert_eq!(has_older, p["hasOlder"].as_bool().unwrap_or(false));
                    let exp: Vec<TimelineEntryPayload> = serde_json::from_value(p["entries"].clone()).unwrap();
                    assert_eq!(entries.len(), exp.len());
                    for (a, b) in entries.iter().zip(exp.iter()) {
                        assert_eq!(a.seq_start, b.seq_start);
                        assert_eq!(a.seq_end, b.seq_end);
                        assert_eq!(a.timestamp, b.timestamp);
                        assert_eq!(a.provider, b.provider);
                    }
                }
                (TpInboundMessage::AgentStreamText { agent_id, timestamp, seq, text, message_id, .. }, "agent_stream") => {
                    assert_eq!(agent_id.as_ref(), p["agentId"].as_str().unwrap());
                    assert_eq!(timestamp.to_iso_string(), p["timestamp"].as_str().unwrap());
                    assert_eq!(seq, p["seq"].as_u64());
                    assert_eq!(text, p["event"]["item"]["text"].as_str().unwrap());
                    assert_eq!(message_id.as_deref(), p["event"]["item"]["messageId"].as_str());
                }
                (TpInboundMessage::AgentFastDelta(d), "agent_update") => {
                    let ag = state_agents.get_mut(d.id.as_ref()).expect("cached agent");
                    d.apply_to(ag);
                    let exp: AgentSnapshot = serde_json::from_value(p["agent"].clone()).unwrap();
                    assert_eq!(ag.id, exp.id);
                    assert_eq!(ag.status, exp.status);
                    assert_eq!(ag.updated_at, exp.updated_at);
                    assert_eq!(ag.cwd, exp.cwd);
                    assert_eq!(ag.last_usage.as_ref().and_then(|u| u.output_tokens), exp.last_usage.as_ref().and_then(|u| u.output_tokens));
                }
                (TpInboundMessage::AgentDelta(d), "agent_update") => {
                    let ag = state_agents.get_mut(&d.id).expect("cached agent");
                    d.apply_to(ag);
                    let exp: AgentSnapshot = serde_json::from_value(p["agent"].clone()).unwrap();
                    assert_eq!(ag.id, exp.id);
                    assert_eq!(ag.status, exp.status);
                    assert_eq!(ag.updated_at, exp.updated_at);
                    assert_eq!(ag.cwd, exp.cwd);
                    assert_eq!(ag.last_usage.as_ref().and_then(|u| u.output_tokens), exp.last_usage.as_ref().and_then(|u| u.output_tokens));
                }
                (TpInboundMessage::AgentUpsert { agent, .. }, "agent_update") => {
                    let exp: AgentSnapshot = serde_json::from_value(p["agent"].clone()).unwrap();
                    assert_eq!(agent.id, exp.id);
                    state_agents.insert(agent.id.clone(), *agent);
                }
                (TpInboundMessage::WorkspaceFastDelta(d), "workspace_update") => {
                    let ws = state_ws.get_mut(d.id.as_ref()).expect("cached ws");
                    d.apply_to(ws);
                    let exp: WorkspaceDescriptor = serde_json::from_value(p["workspace"].clone()).unwrap();
                    assert_eq!(ws.id, exp.id);
                    assert_eq!(ws.status, exp.status);
                    assert_eq!(ws.updated_at, exp.updated_at);
                    assert_eq!(ws.diff_stat, exp.diff_stat);
                }
                (TpInboundMessage::WorkspaceDelta(d), "workspace_update") => {
                    let ws = state_ws.get_mut(&d.id).expect("cached ws");
                    d.apply_to(ws);
                    let exp: WorkspaceDescriptor = serde_json::from_value(p["workspace"].clone()).unwrap();
                    assert_eq!(ws.id, exp.id);
                    assert_eq!(ws.status, exp.status);
                    assert_eq!(ws.updated_at, exp.updated_at);
                    assert_eq!(ws.diff_stat, exp.diff_stat);
                }
                (TpInboundMessage::WorkspaceUpsert(ws), "workspace_update") => {
                    let exp: WorkspaceDescriptor = serde_json::from_value(p["workspace"].clone()).unwrap();
                    assert_eq!(ws.id, exp.id);
                    state_ws.insert(ws.id.clone(), *ws);
                }
                (TpInboundMessage::Pong { request_id, client_sent_at, .. }, "pong") => {
                    assert_eq!(request_id.as_ref(), p["requestId"].as_str().unwrap());
                    assert_eq!(client_sent_at, p["clientSentAt"].as_u64().unwrap());
                }
                (TpInboundMessage::FileExplorerResponse { cwd, path, content, entries, is_file, .. }, "file_explorer_response") => {
                    assert_eq!(cwd, p["cwd"].as_str().unwrap());
                    assert_eq!(path, p["path"].as_str().unwrap());
                    if is_file {
                        assert_eq!(content, p["file"]["content"].as_str().unwrap());
                    } else {
                        assert_eq!(entries.len(), p["directory"]["entries"].as_array().unwrap().len());
                    }
                }
                (TpInboundMessage::ProjectsList { projects, .. }, "project.list.response") => {
                    let exp: Vec<ProjectDescriptor> = serde_json::from_value(p["projects"].clone()).unwrap();
                    assert_eq!(projects.len(), exp.len());
                }
                (other, mt) => panic!("unexpected mapping at {idx}: {mt} -> {other:?}"),
            }
        }

        // 2. Benchmark (clean outer timing without per-packet Instant::now() distortion)
        let iters = 100usize;
        let t_ctor = Instant::now();
        let mut decoders: Vec<TurbopaseoClientSession> =
            (0..iters).map(|_| TurbopaseoClientSession::new()).collect();
        let ctor_us = t_ctor.elapsed().as_secs_f64() * 1e6 / iters as f64;

        // Full session (startup + timeline + live)
        let mut json_sink = 0usize;
        let t_json = Instant::now();
        for _ in 0..iters {
            for (json_str, _) in &records {
                let val: Value = serde_json::from_str(json_str).unwrap();
                let message = &val["message"];
                let payload = &message["payload"];
                match message["type"].as_str().unwrap() {
                    "fetch_workspaces_response" => {
                        let v: Vec<WorkspaceDescriptor> = payload["entries"]
                            .as_array().unwrap().iter()
                            .filter_map(|x| WorkspaceDescriptor::deserialize(x).ok()).collect();
                        json_sink = json_sink.wrapping_add(v.len());
                    }
                    "fetch_agents_response" => {
                        let v: Vec<(AgentSnapshot, Option<ProjectPlacement>)> = payload["entries"]
                            .as_array().unwrap().iter()
                            .filter_map(|e| Some((
                                AgentSnapshot::deserialize(e.get("agent")?).ok()?,
                                e.get("project").and_then(|p| ProjectPlacement::deserialize(p).ok()),
                            ))).collect();
                        json_sink = json_sink.wrapping_add(v.len());
                    }
                    "fetch_agent_timeline_response" => {
                        let v: Vec<TimelineEntryPayload> = payload["entries"]
                            .as_array().unwrap().iter()
                            .filter_map(|x| TimelineEntryPayload::deserialize(x).ok()).collect();
                        json_sink = json_sink.wrapping_add(v.len());
                    }
                    "agent_stream" => {
                        let _cur = TimelineCursor::deserialize(payload).ok();
                        let item = TimelineItem::deserialize(&payload["event"]["item"]).unwrap();
                        if let TimelineItem::AssistantMessage { text, .. } = item {
                            json_sink = json_sink.wrapping_add(text.len());
                        }
                    }
                    "agent_update" => {
                        let a: AgentSnapshot = serde_json::from_value(payload["agent"].clone()).unwrap();
                        json_sink = json_sink.wrapping_add(a.id.len());
                    }
                    "workspace_update" => {
                        let w: WorkspaceDescriptor = serde_json::from_value(payload["workspace"].clone()).unwrap();
                        json_sink = json_sink.wrapping_add(w.id.len());
                    }
                    "pong" => {
                        json_sink = json_sink.wrapping_add(payload["clientSentAt"].as_u64().unwrap() as usize);
                    }
                    "file_explorer_response" => {
                        if payload["mode"] == "file" {
                            json_sink = json_sink.wrapping_add(payload["file"]["content"].as_str().unwrap().len());
                        } else {
                            let v: Vec<FileEntry> = payload["directory"]["entries"]
                                .as_array().unwrap().iter()
                                .filter_map(|x| FileEntry::deserialize(x).ok()).collect();
                            json_sink = json_sink.wrapping_add(v.len());
                        }
                    }
                    "project.list.response" => {
                        let v: Vec<ProjectDescriptor> = payload["projects"]
                            .as_array().unwrap().iter()
                            .filter_map(|x| ProjectDescriptor::deserialize(x).ok()).collect();
                        json_sink = json_sink.wrapping_add(v.len());
                    }
                    _ => {}
                }
            }
        }
        let json_us = t_json.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(json_sink);

        let mut tp_sink = 0usize;
        let mut out = Vec::with_capacity(4);
        let t_tp = Instant::now();
        for dec in &mut decoders {
            for (_, tp_frame) in &records {
                out.clear();
                dec.decode_frame(tp_frame, &mut out).unwrap();
                for m in out.drain(..) {
                    match m {
                        TpInboundMessage::FetchWorkspacesResponse { workspaces, .. } => tp_sink = tp_sink.wrapping_add(workspaces.len()),
                        TpInboundMessage::FetchAgentsResponse { entries, .. } => tp_sink = tp_sink.wrapping_add(entries.len()),
                        TpInboundMessage::FetchTimelineResponse { entries, .. } => tp_sink = tp_sink.wrapping_add(entries.len()),
                        TpInboundMessage::AgentStreamText { text, .. } => tp_sink = tp_sink.wrapping_add(text.len()),
                        TpInboundMessage::AgentFastDelta(d) => tp_sink = tp_sink.wrapping_add(d.id.len()),
                        TpInboundMessage::AgentDelta(d) => tp_sink = tp_sink.wrapping_add(d.id.len()),
                        TpInboundMessage::AgentUpsert { agent, .. } => tp_sink = tp_sink.wrapping_add(agent.id.len()),
                        TpInboundMessage::WorkspaceFastDelta(d) => tp_sink = tp_sink.wrapping_add(d.id.len()),
                        TpInboundMessage::WorkspaceDelta(d) => tp_sink = tp_sink.wrapping_add(d.id.len()),
                        TpInboundMessage::WorkspaceUpsert(ws) => tp_sink = tp_sink.wrapping_add(ws.id.len()),
                        TpInboundMessage::Pong { client_sent_at, .. } => tp_sink = tp_sink.wrapping_add(client_sent_at as usize),
                        TpInboundMessage::FileExplorerResponse { content, entries, is_file, .. } => tp_sink = tp_sink.wrapping_add(if is_file { content.len() } else { entries.len() }),
                        TpInboundMessage::ProjectsList { projects, .. } => tp_sink = tp_sink.wrapping_add(projects.len()),
                        _ => {}
                    }
                }
            }
        }
        let tp_us = t_tp.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(tp_sink);

        // Also measure steady-state live traffic (records 5..: 200 stream + 100 agent_update + 50 ws_update + 50 pong)
        let live_records = &records[5..];
        let mut live_json_bytes = 0usize;
        let mut live_tp_bytes = 0usize;
        for (j, t) in live_records {
            live_json_bytes += j.len();
            live_tp_bytes += t.len();
        }
        let t_live_json = Instant::now();
        let mut ljs = 0usize;
        for _ in 0..iters {
            for (json_str, _) in live_records {
                let val: Value = serde_json::from_str(json_str).unwrap();
                let message = &val["message"];
                let payload = &message["payload"];
                match message["type"].as_str().unwrap() {
                    "agent_stream" => {
                        let _cur = TimelineCursor::deserialize(payload).ok();
                        let item = TimelineItem::deserialize(&payload["event"]["item"]).unwrap();
                        if let TimelineItem::AssistantMessage { text, .. } = item { ljs = ljs.wrapping_add(text.len()); }
                    }
                    "agent_update" => {
                        let a: AgentSnapshot = serde_json::from_value(payload["agent"].clone()).unwrap();
                        ljs = ljs.wrapping_add(a.id.len());
                    }
                    "workspace_update" => {
                        let w: WorkspaceDescriptor = serde_json::from_value(payload["workspace"].clone()).unwrap();
                        ljs = ljs.wrapping_add(w.id.len());
                    }
                    "pong" => ljs = ljs.wrapping_add(payload["clientSentAt"].as_u64().unwrap() as usize),
                    _ => {}
                }
            }
        }
        let live_json_us = t_live_json.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(ljs);

        // Warm up decoder state with records 0..5, then time live records 5..
        let mut live_decoders: Vec<TurbopaseoClientSession> = (0..iters).map(|_| {
            let mut d = TurbopaseoClientSession::new();
            let mut tmp = Vec::new();
            for (_, f) in &records[..5] {
                tmp.clear();
                d.decode_frame(f, &mut tmp).unwrap();
            }
            d
        }).collect();
        let mut lts = 0usize;
        let t_live_tp = Instant::now();
        for dec in &mut live_decoders {
            for (_, tp_frame) in live_records {
                out.clear();
                dec.decode_frame(tp_frame, &mut out).unwrap();
                for m in out.drain(..) {
                    match m {
                        TpInboundMessage::AgentStreamText { text, .. } => lts = lts.wrapping_add(text.len()),
                        TpInboundMessage::AgentFastDelta(d) => lts = lts.wrapping_add(d.id.len()),
                        TpInboundMessage::AgentDelta(d) => lts = lts.wrapping_add(d.id.len()),
                        TpInboundMessage::WorkspaceFastDelta(d) => lts = lts.wrapping_add(d.id.len()),
                        TpInboundMessage::WorkspaceDelta(d) => lts = lts.wrapping_add(d.id.len()),
                        TpInboundMessage::Pong { client_sent_at, .. } => lts = lts.wrapping_add(client_sent_at as usize),
                        _ => {}
                    }
                }
            }
        }
        let live_tp_us = t_live_tp.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(lts);

        // Also measure zero-copy `decode_frame_ref` on steady-state live traffic
        let mut live_ref_decoders: Vec<TurbopaseoClientSession> = (0..iters).map(|_| {
            let mut d = TurbopaseoClientSession::new();
            let mut tmp = Vec::new();
            for (_, f) in &records[..5] {
                tmp.clear();
                d.decode_frame(f, &mut tmp).unwrap();
            }
            d
        }).collect();
        let mut lr_sink = 0usize;
        let t_live_ref = Instant::now();
        for dec in &mut live_ref_decoders {
            for (_, tp_frame) in live_records {
                dec.decode_frame_ref(tp_frame, |m| match m {
                    TpInboundRef::AgentStreamText { text, .. } => lr_sink = lr_sink.wrapping_add(text.len()),
                    TpInboundRef::AgentFastDelta { id, .. } => lr_sink = lr_sink.wrapping_add(id.len()),
                    TpInboundRef::WorkspaceFastDelta { id, .. } => lr_sink = lr_sink.wrapping_add(id.len()),
                    TpInboundRef::Pong { client_sent_at, .. } => lr_sink = lr_sink.wrapping_add(client_sent_at as usize),
                    TpInboundRef::TerminalOutput { data, .. } => lr_sink = lr_sink.wrapping_add(data.len()),
                    TpInboundRef::RawBinary(data) => lr_sink = lr_sink.wrapping_add(data.len()),
                    TpInboundRef::JournalSync(seq) => lr_sink = lr_sink.wrapping_add(seq as usize),
                    TpInboundRef::DiffChunk { hunks, .. } => lr_sink = lr_sink.wrapping_add(hunks.len()),
                    TpInboundRef::Owned(_) => {}
                }).unwrap();
            }
        }
        let live_ref_us = t_live_ref.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(lr_sink);

        println!(
            "RUST_SIZES TpInboundMessage={} AgentFastDelta={} WorkspaceFastDelta={}",
            std::mem::size_of::<TpInboundMessage>(),
            std::mem::size_of::<AgentFastDelta>(),
            std::mem::size_of::<WorkspaceFastDelta>(),
        );
        // Per-record-group breakdown (0..5 individually, then live 200 stream, 100 agent, 50 ws, 50 pong)
        let mut group_dec: Vec<TurbopaseoClientSession> = (0..iters).map(|_| TurbopaseoClientSession::new()).collect();
        let groups: [(&str, std::ops::Range<usize>); 9] = [
            ("ws_init", 0..1),
            ("ag_init", 1..2),
            ("proj_init", 2..3),
            ("timeline", 3..4),
            ("file_exp", 4..5),
            ("stream200", 5..205),
            ("ag_upd100", 205..305),
            ("ws_upd50", 305..355),
            ("pong50", 355..405),
        ];
        for (name, range) in groups {
            let slice = &records[range.clone()];
            let jb: usize = slice.iter().map(|(j, _)| j.len()).sum();
            let tb: usize = slice.iter().map(|(_, t)| t.len()).sum();
            let t0 = Instant::now();
            let mut s = 0usize;
            for _ in 0..iters {
                for (json_str, _) in slice {
                    let val: Value = serde_json::from_str(json_str).unwrap();
                    let message = &val["message"];
                    let payload = &message["payload"];
                    match message["type"].as_str().unwrap() {
                        "fetch_workspaces_response" => s += payload["entries"].as_array().unwrap().iter().filter_map(|x| WorkspaceDescriptor::deserialize(x).ok()).count(),
                        "fetch_agents_response" => s += payload["entries"].as_array().unwrap().iter().filter_map(|e| Some((AgentSnapshot::deserialize(e.get("agent")?).ok()?, e.get("project").and_then(|p| ProjectPlacement::deserialize(p).ok())))).count(),
                        "fetch_agent_timeline_response" => s += payload["entries"].as_array().unwrap().iter().filter_map(|x| TimelineEntryPayload::deserialize(x).ok()).count(),
                        "agent_stream" => { let _ = TimelineCursor::deserialize(payload).ok(); if let TimelineItem::AssistantMessage { text, .. } = TimelineItem::deserialize(&payload["event"]["item"]).unwrap() { s += text.len(); } }
                        "agent_update" => s += serde_json::from_value::<AgentSnapshot>(payload["agent"].clone()).unwrap().id.len(),
                        "workspace_update" => s += serde_json::from_value::<WorkspaceDescriptor>(payload["workspace"].clone()).unwrap().id.len(),
                        "pong" => s += payload["clientSentAt"].as_u64().unwrap() as usize,
                        "file_explorer_response" => s += if payload["mode"] == "file" { payload["file"]["content"].as_str().unwrap().len() } else { payload["directory"]["entries"].as_array().unwrap().iter().filter_map(|x| FileEntry::deserialize(x).ok()).count() },
                        "project.list.response" => s += payload["projects"].as_array().unwrap().iter().filter_map(|x| ProjectDescriptor::deserialize(x).ok()).count(),
                        _ => {}
                    }
                }
            }
            let ju = t0.elapsed().as_secs_f64() * 1e6 / iters as f64;
            std::hint::black_box(s);
            let t1 = Instant::now();
            let mut s2 = 0usize;
            for dec in &mut group_dec {
                for (_, f) in slice {
                    out.clear();
                    dec.decode_frame(f, &mut out).unwrap();
                    for m in out.drain(..) {
                        match m {
                            TpInboundMessage::FetchWorkspacesResponse { workspaces, .. } => s2 += workspaces.len(),
                            TpInboundMessage::FetchAgentsResponse { entries, .. } => s2 += entries.len(),
                            TpInboundMessage::FetchTimelineResponse { entries, .. } => s2 += entries.len(),
                            TpInboundMessage::AgentStreamText { text, .. } => s2 += text.len(),
                            TpInboundMessage::AgentFastDelta(d) => s2 += d.id.len(),
                            TpInboundMessage::AgentDelta(d) => s2 += d.id.len(),
                            TpInboundMessage::WorkspaceFastDelta(d) => s2 += d.id.len(),
                            TpInboundMessage::WorkspaceDelta(d) => s2 += d.id.len(),
                            TpInboundMessage::Pong { client_sent_at, .. } => s2 += client_sent_at as usize,
                            TpInboundMessage::FileExplorerResponse { content, entries, is_file, .. } => s2 += if is_file { content.len() } else { entries.len() },
                            TpInboundMessage::ProjectsList { projects, .. } => s2 += projects.len(),
                            _ => {}
                        }
                    }
                }
            }
            let tu = t1.elapsed().as_secs_f64() * 1e6 / iters as f64;
            std::hint::black_box(s2);
            println!("  {name:10} wire={jb:6}->{tb:5} ({:5.1}%) cpu={ju:6.1}us->{tu:5.1}us ({:5.2}x, {:5.1}%)",
                (1.0 - tb as f64 / jb as f64) * 100.0, ju / tu, (1.0 - tu / ju) * 100.0);
        }
        println!("RUST_CTOR_US={ctor_us:.2}");
        println!(
            "RUST_FULL  records={} json_bytes={} tp_bytes={} wire_red={:.2}% json_us={:.1} tp_us={:.1} speedup={:.2}x cpu_red={:.2}%",
            records.len(), total_json_bytes, total_tp_bytes,
            (1.0 - total_tp_bytes as f64 / total_json_bytes as f64) * 100.0,
            json_us, tp_us, json_us / tp_us, (1.0 - tp_us / json_us) * 100.0,
        );
        println!(
            "RUST_LIVE  records={} json_bytes={} tp_bytes={} wire_red={:.2}% json_us={:.1} tp_us={:.1} speedup={:.2}x cpu_red={:.2}%",
            live_records.len(), live_json_bytes, live_tp_bytes,
            (1.0 - live_tp_bytes as f64 / live_json_bytes as f64) * 100.0,
            live_json_us, live_tp_us, live_json_us / live_tp_us, (1.0 - live_tp_us / live_json_us) * 100.0,
        );
        println!(
            "RUST_LIVE_REF records={} json_bytes={} tp_bytes={} wire_red={:.2}% json_us={:.1} tp_us={:.1} speedup={:.2}x cpu_red={:.2}%",
            live_records.len(), live_json_bytes, live_tp_bytes,
            (1.0 - live_tp_bytes as f64 / live_json_bytes as f64) * 100.0,
            live_json_us, live_ref_us, live_json_us / live_ref_us, (1.0 - live_ref_us / live_json_us) * 100.0,
        );
    }

    #[test]
    fn tp3_protocol_version_negotiation_and_c2s_encoders() {
        assert_eq!(negotiate_protocol_version(0), 0);
        assert_eq!(negotiate_protocol_version(1), 1);
        assert_eq!(negotiate_protocol_version(2), 1);
        assert_eq!(negotiate_protocol_version(3), 3);
        assert_eq!(negotiate_protocol_version(9), 3);

        let mut tp3 = TurbopaseoClientSession::with_version(3);
        assert_eq!(tp3.version(), 3);
        let ph = tp3.encode_ping_heartbeat("ping-1", 1_798_491_600_000, Some("agent-0"), true, None);
        assert_eq!(ph[0], TP_MAGIC);
        assert_ne!(ph[1] & TP_FLAG_V3, 0);
        assert_eq!(ph[2], c2s::PING_HEARTBEAT);

        let rs = tp3.encode_terminal_resize("term-1", 40, 120, true);
        assert_eq!(rs[0], TP_MAGIC);
        assert_ne!(rs[1] & TP_FLAG_V3, 0);
        assert_eq!(rs[2], c2s::TERMINAL_RESIZE);

        let opt = tp3.encode_set_agent_opt(0, "model-1", "agent-0", Some("claude-opus-4-6"));
        assert_eq!(opt[2], c2s::SET_AGENT_OPT);

        let wsa = tp3.encode_workspace_action(1, "pin-1", "ws-0");
        assert_eq!(wsa[2], c2s::WORKSPACE_ACTION);

        // Hello advertises v1 in `turbopaseo` for old TP1 daemons + v3 in `turbopaseo_version`
        let hello: Value = serde_json::from_str(&crate::protocol::build_hello("c1", None, None)).unwrap();
        assert_eq!(hello["capabilities"]["turbopaseo"], 1);
        assert_eq!(hello["capabilities"]["turbopaseo_version"], 3);

        // TP1 session never emits TP_FLAG_V3 or TP3 opcodes (falls back to TP1 batch / GENERIC)
        let mut tp1 = TurbopaseoClientSession::with_version(1);
        assert_eq!(tp1.version(), 1);
        let ph1 = tp1.encode_ping_heartbeat("ping-1", 1_798_491_600_000, Some("agent-0"), true, None);
        assert_eq!(ph1[1] & TP_FLAG_V3, 0);
        assert_ne!(ph1[1] & TP_FLAG_BATCH, 0);
        let rs1 = tp1.encode_terminal_resize("term-1", 40, 120, true);
        assert_eq!(rs1[1] & TP_FLAG_V3, 0);
        assert_eq!(rs1[2], c2s::GENERIC);
        let opt1 = tp1.encode_set_agent_opt(0, "m-1", "agent-0", Some("claude-opus-4-6"));
        assert_eq!(opt1[1] & TP_FLAG_V3, 0);
        assert_eq!(opt1[2], c2s::GENERIC);
        let wsa1 = tp1.encode_workspace_action(0, "a-1", "ws-0");
        assert_eq!(wsa1[1] & TP_FLAG_V3, 0);
        assert_eq!(wsa1[2], c2s::GENERIC);

        // Optional fields not covered by TP3 compact ops fall back cleanly to GENERIC
        let with_prov = serde_json::json!({
            "type": "session",
            "message": {
                "type": "set_agent_model_request",
                "requestId": "m-2",
                "agentId": "agent-0",
                "modelId": "claude-opus-4-6",
                "expectedProvider": "claude"
            }
        })
        .to_string();
        let enc_prov = tp3.encode_json_request(&with_prov).unwrap();
        assert_eq!(enc_prov[2], c2s::GENERIC);

        // TP1 decoder rejects TP3-marked frames
        let mut out = Vec::new();
        assert!(tp1.decode_frame(&[TP_MAGIC, TP_FLAG_V3, s2c::PONG, 0, 0, 0], &mut out).is_err());

        // Rolling 64 KiB stream-dict LZ4 roundtrips across consecutive frames
        let mut enc = Lz4StreamEncoder::new();
        let mut dec = Lz4StreamDecoder::new();
        let mut comp = Vec::new();
        let mut decomp = Vec::new();
        let f1 = b"https://github.com/acme/project/pull/42 assistant_message running claude-opus-4-6 src/lib.rs ".repeat(6);
        let f2 = b"https://github.com/acme/project/pull/43 assistant_message running claude-opus-4-6 src/main.rs ".repeat(6);
        enc.compress_and_advance(&f1, &mut comp);
        assert!(comp.len() < f1.len());
        dec.decompress_and_advance(&comp, &mut decomp, f1.len()).unwrap();
        assert_eq!(decomp, f1);
        enc.compress_and_advance(&f2, &mut comp);
        assert!(comp.len() < f2.len() / 3);
        dec.decompress_and_advance(&comp, &mut decomp, f2.len()).unwrap();
        assert_eq!(decomp, f2);

        // Typed TpC2sOp batch encodes directly without intermediate JSON on TP3 and TP1
        let ops = vec![
            TpC2sOp::PingHeartbeat {
                request_id: "p-1".into(),
                client_sent_at: 1_798_491_600_000,
                focused_agent_id: Some("ag-1".into()),
                app_visible: true,
                last_activity_at: None,
            },
            TpC2sOp::TerminalInput {
                terminal_id: "t-1".into(),
                data: "cargo test\r".into(),
            },
            TpC2sOp::SetAgentOpt {
                kind: 0,
                request_id: "m-1".into(),
                agent_id: "ag-1".into(),
                value: Some("claude-opus-4-6".into()),
            },
            TpC2sOp::WorkspaceAction {
                kind: 3,
                request_id: "w-1".into(),
                workspace_id: "ws-1".into(),
            },
        ];
        let b3 = tp3.encode_ops_batch(&ops).unwrap();
        assert_eq!(b3[0], TP_MAGIC);
        assert_ne!(b3[1] & TP_FLAG_V3, 0);
        let b1 = tp1.encode_ops_batch(&ops).unwrap();
        assert_eq!(b1[0], TP_MAGIC);
        assert_eq!(b1[1] & TP_FLAG_V3, 0);
        assert_ne!(b1[1] & TP_FLAG_BATCH, 0);

        // JournalSync decodes cleanly in both decode_frame and decode_frame_ref
        let js_frame = [TP_MAGIC, TP_FLAG_V3, s2c::JOURNAL_SYNC, 77];
        out.clear();
        tp3.decode_frame(&js_frame, &mut out).unwrap();
        assert!(matches!(out.as_slice(), [TpInboundMessage::JournalSync(77)]));
        let mut seen_seq = 0u64;
        tp3.decode_frame_ref(&js_frame, |m| {
            if let TpInboundRef::JournalSync(s) = m {
                seen_seq = s;
            }
        })
        .unwrap();
        assert_eq!(seen_seq, 77);

        // build_hello_with_resume embeds resume cursor cleanly
        let rh: Value = serde_json::from_str(&crate::protocol::build_hello_with_resume(
            "c1",
            None,
            None,
            Some(("ep-9", 42)),
        ))
        .unwrap();
        assert_eq!(rh["resume"]["epoch"], "ep-9");
        assert_eq!(rh["resume"]["seq"], 42);
    }

    #[test]
    fn tp3_cross_language_fixture_roundtrip_and_benchmark() {
        // Export TP3 C2S batch fixture when TP3_C2S_OUT is set
        if let Ok(c2s_out) = std::env::var("TP3_C2S_OUT") {
            let mut client = TurbopaseoClientSession::with_version(3);
            let mut json_msgs: Vec<String> = Vec::new();
            let mut tp3_frames: Vec<Vec<u8>> = Vec::new();
            // 1. Startup batch (10 messages -> 1 super-frame)
            let startup = vec![
                build_fetch_workspaces("ws-1"),
                build_fetch_agents("ag-1"),
                build_subscribe_timeline("sub-1", &["agent-0".into(), "agent-1".into()]),
                build_fetch_timeline("tl-1", "agent-0", Some(&TimelineCursor { epoch: "ep-1".into(), seq: 100 }), 100),
                crate::protocol::build_project_list("proj-1"),
                crate::protocol::build_get_providers_snapshot("prov-1"),
                crate::protocol::build_daemon_get_status("stat-1"),
                crate::protocol::build_get_daemon_config("cfg-1"),
                crate::protocol::build_plugin_list("pl-1"),
                crate::protocol::build_schedule_list("sch-1"),
            ];
            tp3_frames.push(client.encode_json_batch(&startup).unwrap());
            json_msgs.extend(startup);

            // 2. Realistic 2-second interactive C2S burst matching client.rs coalescing:
            // - 10 startup requests -> 1 TP3 batch frame (above)
            // - 1 keepalive (heartbeat + ping = 2 legacy msgs) -> 1 TP3 PING_HEARTBEAT frame
            // - 60 terminal keystrokes -> 1 coalesced TP3 TERMINAL_INPUT frame
            // - 8 terminal drag-resizes -> 1 deduplicated TP3 TERMINAL_RESIZE frame
            // - 20 agent/workspace commands -> 1 TP3 batch frame
            // Total: 100 legacy JSON packets -> 5 TP3 frames
            let ts0 = 1_798_491_600_000u64;
            let iso0 = format_iso_ms(ts0 as i64);
            json_msgs.push(build_heartbeat(Some("agent-0"), true, &iso0));
            json_msgs.push(build_session_ping("ping-1", ts0));
            tp3_frames.push(client.encode_ping_heartbeat("ping-1", ts0, Some("agent-0"), true, None));

            let mut typed = String::new();
            for i in 0..60 {
                let ch = ["c", "a", "r", "g", "o", " ", "t", "e", "s", "t", "\r"][i % 11];
                json_msgs.push(crate::protocol::build_terminal_input("term-1", ch));
                typed.push_str(ch);
            }
            tp3_frames.push(client.encode_terminal_input("term-1", &typed));

            for i in 0..8u16 {
                json_msgs.push(crate::protocol::build_terminal_resize("term-1", 30 + i, 100 + i * 2, true));
            }
            tp3_frames.push(client.encode_terminal_resize("term-1", 37, 114, true));

            let mut cmd_batch = Vec::new();
            for i in 0..10u64 {
                cmd_batch.push(crate::protocol::build_set_model(&format!("m-{}", i + 1), "agent-0", Some("claude-opus-4-6")));
                cmd_batch.push(crate::protocol::build_set_workspace_pin(&format!("pin-{}", i + 1), "ws-0", i % 2 == 0));
            }
            tp3_frames.push(client.encode_json_batch(&cmd_batch).unwrap());
            json_msgs.extend(cmd_batch);

            // Benchmark Rust C2S encode (JSON vs TP3 direct)
            let iters = 300usize;
            let t_j = Instant::now();
            let mut js = 0usize;
            for _ in 0..iters {
                let iso = format_iso_ms(ts0 as i64);
                js = js.wrapping_add(build_heartbeat(Some("agent-0"), true, &iso).len());
                js = js.wrapping_add(build_session_ping("ping-1", ts0).len());
                for i in 0..60 {
                    let ch = ["c", "a", "r", "g", "o", " ", "t", "e", "s", "t", "\r"][i % 11];
                    js = js.wrapping_add(crate::protocol::build_terminal_input("term-1", ch).len());
                }
                for i in 0..8u16 {
                    js = js.wrapping_add(crate::protocol::build_terminal_resize("term-1", 30 + i, 100 + i * 2, true).len());
                }
                for i in 0..10u64 {
                    js = js.wrapping_add(crate::protocol::build_set_model(&format!("m-{}", i + 1), "agent-0", Some("claude-opus-4-6")).len());
                    js = js.wrapping_add(crate::protocol::build_set_workspace_pin(&format!("pin-{}", i + 1), "ws-0", i % 2 == 0).len());
                }
            }
            let c2s_json_us = t_j.elapsed().as_secs_f64() * 1e6 / iters as f64;
            std::hint::black_box(js);

            let t_t = Instant::now();
            let mut tsink = 0usize;
            let mut c = TurbopaseoClientSession::with_version(3);
            for _ in 0..iters {
                tsink = tsink.wrapping_add(c.encode_ping_heartbeat("ping-1", ts0, Some("agent-0"), true, None).len());
                tsink = tsink.wrapping_add(c.encode_terminal_input("term-1", &typed).len());
                tsink = tsink.wrapping_add(c.encode_terminal_resize("term-1", 37, 114, true).len());
                for i in 0..10u64 {
                    tsink = tsink.wrapping_add(c.encode_set_agent_opt(0, &format!("m-{}", i + 1), "agent-0", Some("claude-opus-4-6")).len());
                    tsink = tsink.wrapping_add(c.encode_workspace_action(if i % 2 == 0 { 1 } else { 2 }, &format!("pin-{}", i + 1), "ws-0").len());
                }
            }
            let c2s_tp3_us = t_t.elapsed().as_secs_f64() * 1e6 / iters as f64;
            std::hint::black_box(tsink);
            println!(
                "RUST_C2S_ENCODE json_msgs={} tp3_frames={} json_us={:.1} tp3_us={:.1} cpu_red={:.2}%",
                json_msgs.len(),
                tp3_frames.len(),
                c2s_json_us,
                c2s_tp3_us,
                (1.0 - c2s_tp3_us / c2s_json_us) * 100.0,
            );

            // Serialize C2S fixture: [u32 json_count][len+json...][u32 tp3_count][len+tp3...]
            let mut blob = Vec::new();
            blob.extend_from_slice(&(json_msgs.len() as u32).to_le_bytes());
            for j in &json_msgs {
                blob.extend_from_slice(&(j.len() as u32).to_le_bytes());
                blob.extend_from_slice(j.as_bytes());
            }
            blob.extend_from_slice(&(tp3_frames.len() as u32).to_le_bytes());
            for f in &tp3_frames {
                blob.extend_from_slice(&(f.len() as u32).to_le_bytes());
                blob.extend_from_slice(f);
            }
            std::fs::write(&c2s_out, &blob).expect("write TP3_C2S_OUT");
        }

        let raw = wire_fixture("TP3_FIXTURE_IN", include_bytes!("../testdata/tp3.bin"));
        let mut pos = 0usize;
        let read_u32 = |raw: &[u8], p: &mut usize| -> usize {
            let v = u32::from_le_bytes(raw[*p..*p + 4].try_into().unwrap()) as usize;
            *p += 4;
            v
        };
        // Format: [u32 legacy_count] ([u8 kind: 0=json, 1=bin][u32 len][bytes])...
        //         [u32 tp3_count] ([u32 len][bytes])...
        let legacy_count = read_u32(&raw, &mut pos);
        let mut legacy_events: Vec<(u8, Vec<u8>)> = Vec::with_capacity(legacy_count);
        for _ in 0..legacy_count {
            let kind = raw[pos];
            pos += 1;
            let len = read_u32(&raw, &mut pos);
            legacy_events.push((kind, raw[pos..pos + len].to_vec()));
            pos += len;
        }
        let tp3_count = read_u32(&raw, &mut pos);
        let mut tp3_frames: Vec<Vec<u8>> = Vec::with_capacity(tp3_count);
        for _ in 0..tp3_count {
            let len = read_u32(&raw, &mut pos);
            tp3_frames.push(raw[pos..pos + len].to_vec());
            pos += len;
        }

        // 1. Compute final ground-truth state from legacy JSON + raw binary events
        let mut leg_agents: HashMap<String, AgentSnapshot> = HashMap::new();
        let mut leg_ws: HashMap<String, WorkspaceDescriptor> = HashMap::new();
        let mut leg_stream_text: HashMap<String, String> = HashMap::new();
        let mut leg_stream_seq: HashMap<String, u64> = HashMap::new();
        let mut leg_term_out: HashMap<u8, Vec<u8>> = HashMap::new();
        let mut leg_pongs: Vec<(String, u64)> = Vec::new();
        let mut leg_tl_len = 0usize;
        let mut leg_file_content = String::new();
        let mut leg_bytes = 0usize;

        for (kind, bytes) in &legacy_events {
            leg_bytes += bytes.len();
            if *kind == 1 {
                if let Some((slot, crate::protocol::TerminalFrame::Output(d))) =
                    crate::protocol::decode_terminal_frame(bytes)
                {
                    leg_term_out.entry(slot).or_default().extend_from_slice(&d);
                }
                continue;
            }
            let val: Value = serde_json::from_slice(bytes).unwrap();
            let message = &val["message"];
            let payload = &message["payload"];
            match message["type"].as_str().unwrap() {
                "fetch_workspaces_response" => {
                    for x in payload["entries"].as_array().unwrap() {
                        let w: WorkspaceDescriptor = WorkspaceDescriptor::deserialize(x).unwrap();
                        leg_ws.insert(w.id.clone(), w);
                    }
                }
                "fetch_agents_response" => {
                    for e in payload["entries"].as_array().unwrap() {
                        let a: AgentSnapshot = AgentSnapshot::deserialize(&e["agent"]).unwrap();
                        leg_agents.insert(a.id.clone(), a);
                    }
                }
                "fetch_agent_timeline_response" => {
                    leg_tl_len = payload["entries"].as_array().unwrap().len();
                }
                "file_explorer_response" => {
                    leg_file_content = payload["file"]["content"].as_str().unwrap().to_owned();
                }
                "agent_stream" => {
                    let aid = payload["agentId"].as_str().unwrap().to_owned();
                    if let Some(seq) = payload["seq"].as_u64() {
                        leg_stream_seq.insert(aid.clone(), seq);
                    }
                    if let Some(txt) = payload["event"]["item"]["text"].as_str() {
                        leg_stream_text.entry(aid).or_default().push_str(txt);
                    }
                }
                "agent_update" => {
                    let a: AgentSnapshot = AgentSnapshot::deserialize(&payload["agent"]).unwrap();
                    leg_agents.insert(a.id.clone(), a);
                }
                "workspace_update" => {
                    let w: WorkspaceDescriptor = WorkspaceDescriptor::deserialize(&payload["workspace"]).unwrap();
                    leg_ws.insert(w.id.clone(), w);
                }
                "pong" => {
                    leg_pongs.push((
                        payload["requestId"].as_str().unwrap().to_owned(),
                        payload["clientSentAt"].as_u64().unwrap(),
                    ));
                }
                _ => {}
            }
        }

        // 2. Compute final state from TP3 super-frames and assert exact equivalence
        let mut tp_agents: HashMap<String, AgentSnapshot> = HashMap::new();
        let mut tp_ws: HashMap<String, WorkspaceDescriptor> = HashMap::new();
        let mut tp_stream_text: HashMap<String, String> = HashMap::new();
        let mut tp_stream_seq: HashMap<String, u64> = HashMap::new();
        let mut tp_term_out: HashMap<u8, Vec<u8>> = HashMap::new();
        let mut tp_pongs: Vec<(String, u64)> = Vec::new();
        let mut tp_tl_len = 0usize;
        let mut tp_file_content = String::new();
        let mut tp3_bytes = 0usize;

        let mut dec = TurbopaseoClientSession::with_version(3);
        let mut decoded = Vec::new();
        for (idx, frame) in tp3_frames.iter().enumerate() {
            tp3_bytes += frame.len();
            decoded.clear();
            dec.decode_frame(frame, &mut decoded)
                .unwrap_or_else(|e| panic!("TP3 decode failed at frame {idx}: {e}"));
            for msg in decoded.drain(..) {
                match msg {
                    TpInboundMessage::FetchWorkspacesResponse { workspaces, .. } => {
                        for entry in workspaces {
                            match entry {
                                WorkspaceOrDelta::Full(w) => { tp_ws.insert(w.id.clone(), *w); }
                                WorkspaceOrDelta::FastDelta(d) => {
                                    let w = tp_ws.get_mut(d.id.as_ref()).unwrap();
                                    d.apply_to(w);
                                }
                                WorkspaceOrDelta::Delta(d) => {
                                    let w = tp_ws.get_mut(&d.id).unwrap();
                                    d.apply_to(w);
                                }
                            }
                        }
                    }
                    TpInboundMessage::FetchAgentsResponse { entries, .. } => {
                        for entry in entries {
                            match entry {
                                AgentSnapshotOrDelta::Full(a, _) => { tp_agents.insert(a.id.clone(), *a); }
                                AgentSnapshotOrDelta::FastDelta(d) => {
                                    let a = tp_agents.get_mut(d.id.as_ref()).unwrap();
                                    d.apply_to(a);
                                }
                                AgentSnapshotOrDelta::Delta(d) => {
                                    let a = tp_agents.get_mut(&d.id).unwrap();
                                    d.apply_to(a);
                                }
                            }
                        }
                    }
                    TpInboundMessage::FetchTimelineResponse { entries, .. } => {
                        tp_tl_len = entries.len();
                    }
                    TpInboundMessage::FileExplorerResponse { content, .. } => {
                        tp_file_content = content;
                    }
                    TpInboundMessage::AgentStreamText { agent_id, seq, text, .. } => {
                        if let Some(s) = seq {
                            tp_stream_seq.insert(agent_id.as_ref().to_owned(), s);
                        }
                        tp_stream_text.entry(agent_id.as_ref().to_owned()).or_default().push_str(&text);
                    }
                    TpInboundMessage::AgentFastDelta(d) => {
                        let a = tp_agents.get_mut(d.id.as_ref()).unwrap();
                        d.apply_to(a);
                    }
                    TpInboundMessage::AgentDelta(d) => {
                        let a = tp_agents.get_mut(&d.id).unwrap();
                        d.apply_to(a);
                    }
                    TpInboundMessage::AgentUpsert { agent, .. } => {
                        tp_agents.insert(agent.id.clone(), *agent);
                    }
                    TpInboundMessage::WorkspaceFastDelta(d) => {
                        let w = tp_ws.get_mut(d.id.as_ref()).unwrap();
                        d.apply_to(w);
                    }
                    TpInboundMessage::WorkspaceDelta(d) => {
                        let w = tp_ws.get_mut(&d.id).unwrap();
                        d.apply_to(w);
                    }
                    TpInboundMessage::WorkspaceUpsert(w) => {
                        tp_ws.insert(w.id.clone(), *w);
                    }
                    TpInboundMessage::TerminalOutput { slot, data } => {
                        tp_term_out.entry(slot).or_default().extend_from_slice(&data);
                    }
                    TpInboundMessage::Pong { request_id, client_sent_at, .. } => {
                        tp_pongs.push((request_id.as_ref().to_owned(), client_sent_at));
                    }
                    _ => {}
                }
            }
        }

        assert_eq!(tp_tl_len, leg_tl_len, "timeline count mismatch");
        assert_eq!(tp_file_content, leg_file_content, "file content mismatch");
        assert_eq!(tp_stream_text, leg_stream_text, "fused stream text mismatch");
        assert_eq!(tp_stream_seq, leg_stream_seq, "fused stream final seq mismatch");
        assert_eq!(tp_term_out, leg_term_out, "coalesced terminal output mismatch");
        assert_eq!(tp_pongs, leg_pongs, "pongs mismatch");
        assert_eq!(tp_agents.len(), leg_agents.len(), "agent count mismatch");
        for (id, expected) in &leg_agents {
            let actual = tp_agents.get(id).expect("missing agent");
            assert_eq!(actual.status, expected.status, "agent {id} status");
            assert_eq!(actual.updated_at, expected.updated_at, "agent {id} updated_at");
            assert_eq!(actual.cwd, expected.cwd, "agent {id} cwd");
            assert_eq!(
                actual.last_usage.as_ref().and_then(|u| u.output_tokens),
                expected.last_usage.as_ref().and_then(|u| u.output_tokens),
                "agent {id} output_tokens",
            );
        }
        assert_eq!(tp_ws.len(), leg_ws.len(), "workspace count mismatch");
        for (id, expected) in &leg_ws {
            let actual = tp_ws.get(id).expect("missing ws");
            assert_eq!(actual.status, expected.status, "ws {id} status");
            assert_eq!(actual.updated_at, expected.updated_at, "ws {id} updated_at");
            assert_eq!(actual.activity_at, expected.activity_at, "ws {id} activity_at");
            assert_eq!(actual.diff_stat, expected.diff_stat, "ws {id} diff_stat");
        }

        // 3. Benchmark Rust S2C Decode (Legacy JSON vs TP3 owned vs TP3 zero-copy ref)
        let iters = 100usize;
        let t_leg = Instant::now();
        let mut lsink = 0usize;
        for _ in 0..iters {
            for (kind, bytes) in &legacy_events {
                if *kind == 1 {
                    if let Some((_, crate::protocol::TerminalFrame::Output(d))) =
                        crate::protocol::decode_terminal_frame(bytes)
                    {
                        lsink = lsink.wrapping_add(d.len());
                    }
                    continue;
                }
                let val: Value = serde_json::from_slice(bytes).unwrap();
                let message = &val["message"];
                let payload = &message["payload"];
                match message["type"].as_str().unwrap() {
                    "fetch_workspaces_response" => {
                        let v: Vec<WorkspaceDescriptor> = payload["entries"]
                            .as_array().unwrap().iter()
                            .filter_map(|x| WorkspaceDescriptor::deserialize(x).ok()).collect();
                        lsink = lsink.wrapping_add(v.len());
                    }
                    "fetch_agents_response" => {
                        let v: Vec<AgentSnapshot> = payload["entries"]
                            .as_array().unwrap().iter()
                            .filter_map(|e| AgentSnapshot::deserialize(&e["agent"]).ok()).collect();
                        lsink = lsink.wrapping_add(v.len());
                    }
                    "fetch_agent_timeline_response" => {
                        let v: Vec<TimelineEntryPayload> = payload["entries"]
                            .as_array().unwrap().iter()
                            .filter_map(|x| TimelineEntryPayload::deserialize(x).ok()).collect();
                        lsink = lsink.wrapping_add(v.len());
                    }
                    "file_explorer_response" => {
                        lsink = lsink.wrapping_add(payload["file"]["content"].as_str().unwrap().len());
                    }
                    "agent_stream" => {
                        let _cur = TimelineCursor::deserialize(payload).ok();
                        let item = TimelineItem::deserialize(&payload["event"]["item"]).unwrap();
                        if let TimelineItem::AssistantMessage { text, .. } = item {
                            lsink = lsink.wrapping_add(text.len());
                        }
                    }
                    "agent_update" => {
                        let a: AgentSnapshot = AgentSnapshot::deserialize(&payload["agent"]).unwrap();
                        lsink = lsink.wrapping_add(a.id.len());
                    }
                    "workspace_update" => {
                        let w: WorkspaceDescriptor = WorkspaceDescriptor::deserialize(&payload["workspace"]).unwrap();
                        lsink = lsink.wrapping_add(w.id.len());
                    }
                    "pong" => {
                        lsink = lsink.wrapping_add(payload["clientSentAt"].as_u64().unwrap() as usize);
                    }
                    _ => {}
                }
            }
        }
        let leg_us = t_leg.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(lsink);

        let mut tp_decs: Vec<TurbopaseoClientSession> =
            (0..iters).map(|_| TurbopaseoClientSession::with_version(3)).collect();
        let t_tp3 = Instant::now();
        let mut tsink = 0usize;
        let mut out = Vec::with_capacity(16);
        for d in &mut tp_decs {
            for f in &tp3_frames {
                out.clear();
                d.decode_frame(f, &mut out).unwrap();
                for m in out.drain(..) {
                    match m {
                        TpInboundMessage::FetchWorkspacesResponse { workspaces, .. } => tsink = tsink.wrapping_add(workspaces.len()),
                        TpInboundMessage::FetchAgentsResponse { entries, .. } => tsink = tsink.wrapping_add(entries.len()),
                        TpInboundMessage::FetchTimelineResponse { entries, .. } => tsink = tsink.wrapping_add(entries.len()),
                        TpInboundMessage::FileExplorerResponse { content, .. } => tsink = tsink.wrapping_add(content.len()),
                        TpInboundMessage::AgentStreamText { text, .. } => tsink = tsink.wrapping_add(text.len()),
                        TpInboundMessage::AgentFastDelta(d) => tsink = tsink.wrapping_add(d.id.len()),
                        TpInboundMessage::WorkspaceFastDelta(d) => tsink = tsink.wrapping_add(d.id.len()),
                        TpInboundMessage::TerminalOutput { data, .. } => tsink = tsink.wrapping_add(data.len()),
                        TpInboundMessage::Pong { client_sent_at, .. } => tsink = tsink.wrapping_add(client_sent_at as usize),
                        _ => {}
                    }
                }
            }
        }
        let tp3_us = t_tp3.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(tsink);

        let mut tp_ref_decs: Vec<TurbopaseoClientSession> =
            (0..iters).map(|_| TurbopaseoClientSession::with_version(3)).collect();
        let t_ref = Instant::now();
        let mut rsink = 0usize;
        for d in &mut tp_ref_decs {
            for f in &tp3_frames {
                d.decode_frame_ref(f, |m| match m {
                    TpInboundRef::AgentStreamText { text, .. } => rsink = rsink.wrapping_add(text.len()),
                    TpInboundRef::AgentFastDelta { id, .. } => rsink = rsink.wrapping_add(id.len()),
                    TpInboundRef::WorkspaceFastDelta { id, .. } => rsink = rsink.wrapping_add(id.len()),
                    TpInboundRef::TerminalOutput { data, .. } => rsink = rsink.wrapping_add(data.len()),
                    TpInboundRef::RawBinary(data) => rsink = rsink.wrapping_add(data.len()),
                    TpInboundRef::JournalSync(seq) => rsink = rsink.wrapping_add(seq as usize),
                    TpInboundRef::DiffChunk { hunks, .. } => rsink = rsink.wrapping_add(hunks.len()),
                    TpInboundRef::Pong { client_sent_at, .. } => rsink = rsink.wrapping_add(client_sent_at as usize),
                    TpInboundRef::Owned(o) => match o {
                        TpInboundMessage::FetchWorkspacesResponse { workspaces, .. } => rsink = rsink.wrapping_add(workspaces.len()),
                        TpInboundMessage::FetchAgentsResponse { entries, .. } => rsink = rsink.wrapping_add(entries.len()),
                        TpInboundMessage::FetchTimelineResponse { entries, .. } => rsink = rsink.wrapping_add(entries.len()),
                        TpInboundMessage::FileExplorerResponse { content, .. } => rsink = rsink.wrapping_add(content.len()),
                        _ => {}
                    },
                }).unwrap();
            }
        }
        let tp3_ref_us = t_ref.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(rsink);

        println!(
            "RUST_TP3_FULL packets={}->{} ({:.2}% cut) bytes={}->{} ({:.2}% cut) json_us={:.1} tp3_us={:.1} ({:.2}x, {:.2}% cut) tp3_ref_us={:.1} ({:.2}x, {:.2}% cut)",
            legacy_events.len(),
            tp3_frames.len(),
            (1.0 - tp3_frames.len() as f64 / legacy_events.len() as f64) * 100.0,
            leg_bytes,
            tp3_bytes,
            (1.0 - tp3_bytes as f64 / leg_bytes as f64) * 100.0,
            leg_us,
            tp3_us,
            leg_us / tp3_us,
            (1.0 - tp3_us / leg_us) * 100.0,
            tp3_ref_us,
            leg_us / tp3_ref_us,
            (1.0 - tp3_ref_us / leg_us) * 100.0,
        );

        // 4. Steady-state live S2C decode (excluding initial 5 startup bootstrap events / first super-frame)
        let live_leg = &legacy_events[5..];
        let live_tp3 = &tp3_frames[1..];
        let t_ll = Instant::now();
        let mut llsink = 0usize;
        for _ in 0..iters {
            for (kind, bytes) in live_leg {
                if *kind == 1 {
                    if let Some((_, crate::protocol::TerminalFrame::Output(d))) =
                        crate::protocol::decode_terminal_frame(bytes)
                    {
                        llsink = llsink.wrapping_add(d.len());
                    }
                    continue;
                }
                let val: Value = serde_json::from_slice(bytes).unwrap();
                let message = &val["message"];
                let payload = &message["payload"];
                match message["type"].as_str().unwrap() {
                    "agent_stream" => {
                        let _cur = TimelineCursor::deserialize(payload).ok();
                        let item = TimelineItem::deserialize(&payload["event"]["item"]).unwrap();
                        if let TimelineItem::AssistantMessage { text, .. } = item {
                            llsink = llsink.wrapping_add(text.len());
                        }
                    }
                    "agent_update" => {
                        let a: AgentSnapshot = AgentSnapshot::deserialize(&payload["agent"]).unwrap();
                        llsink = llsink.wrapping_add(a.id.len());
                    }
                    "workspace_update" => {
                        let w: WorkspaceDescriptor = WorkspaceDescriptor::deserialize(&payload["workspace"]).unwrap();
                        llsink = llsink.wrapping_add(w.id.len());
                    }
                    "pong" => {
                        llsink = llsink.wrapping_add(payload["clientSentAt"].as_u64().unwrap() as usize);
                    }
                    _ => {}
                }
            }
        }
        let live_leg_us = t_ll.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(llsink);

        let mut live_decs: Vec<TurbopaseoClientSession> = (0..iters)
            .map(|_| {
                let mut d = TurbopaseoClientSession::with_version(3);
                d.decode_frame_ref(&tp3_frames[0], |_| {}).unwrap();
                d
            })
            .collect();
        let t_lt = Instant::now();
        let mut ltsink = 0usize;
        for d in &mut live_decs {
            for f in live_tp3 {
                d.decode_frame_ref(f, |m| match m {
                    TpInboundRef::AgentStreamText { text, .. } => ltsink = ltsink.wrapping_add(text.len()),
                    TpInboundRef::AgentFastDelta { id, .. } => ltsink = ltsink.wrapping_add(id.len()),
                    TpInboundRef::WorkspaceFastDelta { id, .. } => ltsink = ltsink.wrapping_add(id.len()),
                    TpInboundRef::TerminalOutput { data, .. } => ltsink = ltsink.wrapping_add(data.len()),
                    TpInboundRef::Pong { client_sent_at, .. } => ltsink = ltsink.wrapping_add(client_sent_at as usize),
                    _ => {}
                }).unwrap();
            }
        }
        let live_tp3_ref_us = t_lt.elapsed().as_secs_f64() * 1e6 / iters as f64;
        std::hint::black_box(ltsink);
        println!(
            "RUST_TP3_LIVE packets={}->{} ({:.2}% cut) json_us={:.1} tp3_ref_us={:.1} ({:.2}x, {:.2}% cut)",
            live_leg.len(),
            live_tp3.len(),
            (1.0 - live_tp3.len() as f64 / live_leg.len() as f64) * 100.0,
            live_leg_us,
            live_tp3_ref_us,
            live_leg_us / live_tp3_ref_us,
            (1.0 - live_tp3_ref_us / live_leg_us) * 100.0,
        );
    }

    #[test]
    fn tp3_dict_deflate_roundtrips_with_static_dict() {
        let mut payload = Vec::new();
        payload.push(s2c::DIFF_CHUNK);
        payload.push(1); // done = true
        let mut enc_intern = InternEncoder::new();
        enc_intern.write(&mut payload, "src/lib.rs");
        let hunks = b"https://github.com/pull/main/feature/ diff --git a/src/lib.rs b/src/lib.rs\n+pub fn ok() {}\n".repeat(80);
        write_varuint(&mut payload, hunks.len() as u64);
        payload.extend_from_slice(&hunks);

        let mut comp = Compress::new(Compression::new(5), false);
        comp.set_dictionary(TP3_STATIC_DICT).unwrap();
        let mut compressed = Vec::with_capacity(payload.len());
        let status = comp
            .compress_vec(&payload, &mut compressed, FlushCompress::Finish)
            .unwrap();
        assert_eq!(status, Status::StreamEnd);
        assert!(compressed.len() < payload.len() / 5);

        let mut frame = Vec::new();
        frame.push(TP_MAGIC);
        frame.push(TP_COMP_DEFLATE_DICT | TP_FLAG_V3);
        write_varuint(&mut frame, payload.len() as u64);
        frame.extend_from_slice(&compressed);

        let mut dec = TurbopaseoClientSession::with_version(3);
        let mut decoded_path = String::new();
        let mut decoded_len = 0usize;
        let mut decoded_done = false;
        dec.decode_frame_ref(&frame, |msg| {
            if let TpInboundRef::DiffChunk { path, hunks, done } = msg {
                decoded_path = path.to_owned();
                decoded_len = hunks.len();
                decoded_done = done;
            }
        })
        .unwrap();
        assert_eq!(decoded_path, "src/lib.rs");
        assert_eq!(decoded_len, hunks.len());
        assert!(decoded_done);
    }

    #[test]
    fn tp3_stateless_broadcast_preserves_stateful_intern_and_cursors() {
        let mut dec = TurbopaseoClientSession::with_version(3);
        // Frame 1: stateful DIFF_CHUNK interns "src/alpha.rs" into dynamic slot 128
        let mut f1 = vec![TP_MAGIC, TP_FLAG_V3, s2c::DIFF_CHUNK, 0];
        let mut enc = InternEncoder::new();
        enc.write(&mut f1, "src/alpha.rs");
        write_varuint(&mut f1, 2);
        f1.extend_from_slice(b"hi");
        dec.decode_frame_ref(&f1, |_| {}).unwrap();

        // Frame 2: stateless broadcast carries inline string "src/broadcast.rs" without mutating slot 129
        let mut f2 = vec![TP_MAGIC, TP_FLAG_V3 | TP_FLAG_STATELESS_INTERN, s2c::DIFF_CHUNK, 1];
        let raw_b = b"src/broadcast.rs";
        write_varuint(&mut f2, (raw_b.len() as u64) << 1);
        f2.extend_from_slice(raw_b);
        write_varuint(&mut f2, 2);
        f2.extend_from_slice(b"ok");
        let mut bcast_path = String::new();
        dec.decode_frame_ref(&f2, |m| {
            if let TpInboundRef::DiffChunk { path, .. } = m {
                bcast_path = path.to_owned();
            }
        })
        .unwrap();
        assert_eq!(bcast_path, "src/broadcast.rs");

        // Frame 3: stateful frame referencing slot 128 must still resolve to "src/alpha.rs"
        let mut f3 = vec![TP_MAGIC, TP_FLAG_V3, s2c::DIFF_CHUNK, 1];
        enc.write(&mut f3, "src/alpha.rs");
        write_varuint(&mut f3, 2);
        f3.extend_from_slice(b"ok");
        let mut resolved = String::new();
        dec.decode_frame_ref(&f3, |m| {
            if let TpInboundRef::DiffChunk { path, .. } = m {
                resolved = path.to_owned();
            }
        })
        .unwrap();
        assert_eq!(resolved, "src/alpha.rs");
    }

    #[test]
    fn read_timeline_item_decodes_user_message_images_and_stays_backwards_compatible() {
        let mut enc = InternEncoder::new();
        let mut dec = InternDecoder::new();

        // With images (flags bit 2 set)
        let mut buf = Vec::new();
        buf.push(0); // user_message
        buf.push(1 | 4); // messageId + images
        write_raw_str(&mut buf, "Look at this");
        enc.write(&mut buf, "msg-1");
        write_varuint(&mut buf, 1);
        enc.write(&mut buf, "upload_abc");
        enc.write(&mut buf, "image.png");
        enc.write(&mut buf, "image/png");
        write_varuint(&mut buf, 4096);
        enc.write(&mut buf, "/home/user/.paseo/uploads/upload_abc/image.png");

        let mut reader = ByteReader::new(&buf);
        let item = read_timeline_item(&mut reader, &mut dec).expect("decode user_message with images");
        match item {
            TimelineItem::UserMessage {
                text,
                message_id,
                client_message_id,
                images,
            } => {
                assert_eq!(text, "Look at this");
                assert_eq!(message_id.as_deref(), Some("msg-1"));
                assert_eq!(client_message_id, None);
                assert_eq!(images.len(), 1);
                assert_eq!(images[0].id, "upload_abc");
                assert_eq!(images[0].file_name, "image.png");
                assert_eq!(images[0].mime_type, "image/png");
                assert_eq!(images[0].size, 4096);
                assert_eq!(images[0].path, "/home/user/.paseo/uploads/upload_abc/image.png");
            }
            other => panic!("expected UserMessage, got {other:?}"),
        }

        // Legacy frame without images (flags bit 2 unset)
        let mut legacy = Vec::new();
        legacy.push(0);
        legacy.push(0);
        write_raw_str(&mut legacy, "Plain");
        let mut reader = ByteReader::new(&legacy);
        let item = read_timeline_item(&mut reader, &mut dec).expect("decode legacy user_message");
        assert!(matches!(
            item,
            TimelineItem::UserMessage { text, images, .. } if text == "Plain" && images.is_empty()
        ));
    }
}
