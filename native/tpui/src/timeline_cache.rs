//! Multi-tier background conversation cache for zero-lag agent switching under system load.
//!
//! Combines two local storage tiers off the UI thread:
//! 1. Direct read-only SQLite reads from the local daemon's `paseo.db` (`timeline_scopes`,
//!    `timeline_rows`, `timeline_text`), bypassing the daemon's event loop completely when the
//!    system is thrashing.
//! 2. A private compressed SQLite LRU cache (`$XDG_STATE_HOME/tpui/timeline-cache.db`) that keeps
//!    recently viewed conversations hot across restarts and for remote daemons.
//!
//! All SQLite I/O, JSON decoding, markdown parsing, diff-stat calculation, and row indexing run on
//! the cache worker thread so the UI thread installs pre-built `AgentTimeline`s without parsing.

use crate::client::TimelinePage;
use crate::local_diff::is_local_daemon;
use crate::perf;
use crate::places;
use crate::protocol::{
    AgentMetric, McpTool, TimelineCursor, TimelineEntryPayload, TimelineItem, TodoItem,
    ToolCallDetail, ToolInput, UploadedImage,
};
use crate::session::state_dir;
use crate::state::AgentTimeline;
use crossbeam_channel::{Receiver, Sender, unbounded};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension as _, TransactionBehavior, params,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Highest `schema_versions.min_reader_version` for the `timeline` module that this reader handles.
const KNOWN_TIMELINE_LAYOUT: i64 = 8;
/// Short SQLite busy timeout so a busy WAL checkpoint never stalls interactive agent switching.
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_millis(50);
/// Maximum conversations kept in `tpui`'s own persistent LRU cache.
pub(crate) const MAX_CACHED_TIMELINES: i64 = 256;
/// Prune the LRU table after every N writes.
const PRUNE_EVERY_WRITES: usize = 16;
/// Max queued persist requests flushed in a single SQLite transaction.
const PERSIST_BATCH_MAX: usize = 32;
/// Larger SQLite page size to cut overflow-page churn for compressed timeline BLOBs.
const CACHE_PAGE_SIZE: i64 = 16_384;
/// High WAL auto-checkpoint threshold so BLOB bursts don't stall inline on checkpoints.
const CACHE_WAL_AUTOCHECKPOINT: i64 = 4_000;
/// Minimum interval before touching `updated_ms` for an unchanged payload across restarts.
const CACHE_TOUCH_INTERVAL_MS: i64 = 86_400_000;
/// Compressed payload format version prefix byte.
const CACHE_FORMAT_VERSION: u8 = 2;
/// Minimum tail rows loaded per agent when reading from the local cache.
const MIN_CACHE_TAIL_ROWS: u32 = 100;

/// Ready-to-install cached conversation built off the UI thread.
pub struct CachedTimelineHit {
    pub server_key: String,
    pub agent_id: String,
    pub timeline: AgentTimeline,
}

#[derive(Clone, Debug)]
struct LoadRequest {
    server_key: String,
    agent_id: String,
    limit: u32,
}

#[derive(Clone, Debug)]
struct PersistRequest {
    server_key: String,
    agent_id: String,
    page: TimelinePage,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReadStats {
    pub hits: u64,
    pub misses: u64,
    pub errors: u64,
    pub unavailable: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CacheStats {
    pub daemon: ReadStats,
    pub disk: ReadStats,
    pub writes: u64,
    pub write_errors: u64,
    pub removed: u64,
    pub removal_errors: u64,
}

pub(crate) type QueryStats = HashMap<(&'static str, String), QueryTiming>;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct QueryTiming {
    pub calls: u64,
    pub total: Duration,
    pub longest: Duration,
}

impl QueryTiming {
    fn add(&mut self, elapsed: Duration) {
        self.calls += 1;
        self.total += elapsed;
        self.longest = self.longest.max(elapsed);
    }
}

#[derive(Default)]
struct Mailbox {
    stats: CacheStats,
    /// Current daemon URL / cache namespace key.
    server_key: String,
    /// Verified `server_id` from `ServerInfo` (when connected).
    server_id: Option<String>,
    /// Whether `server_key` points to a local daemon on this host.
    is_local: bool,
    /// User-triggered loads (click / hover / session restore). Served LIFO before warmup/writes.
    urgent: VecDeque<LoadRequest>,
    urgent_set: HashSet<(String, String)>,
    /// Background pre-warm queue. Served FIFO when no urgent request is waiting.
    warmup: VecDeque<LoadRequest>,
    warmup_set: HashSet<(String, String)>,
    /// Coalesced persistence writes, keyed by `(server_key, agent_id)`.
    persist: HashMap<(String, String), PersistRequest>,
    persist_order: VecDeque<(String, String)>,
    /// Removals to drop from `timeline-cache.db`.
    evictions: VecDeque<(String, String)>,
    ctx: Option<egui::Context>,
    closed: bool,
}

enum WorkItem {
    Urgent(LoadRequest),
    Evict(String, String),
    Warmup(LoadRequest),
    Persist(Vec<PersistRequest>),
}

#[derive(Clone, Debug)]
struct CachePaths {
    /// Path to `tpui`'s own persistent cache DB (`timeline-cache.db`).
    cache_db: Option<PathBuf>,
    /// Optional explicit override for the local daemon's `paseo.db` (used in tests).
    daemon_db_override: Option<PathBuf>,
    /// Optional explicit override for the local daemon's `server-id` file (used in tests).
    daemon_server_id_override: Option<PathBuf>,
}

impl CachePaths {
    #[cfg_attr(test, allow(dead_code))]
    fn default_paths() -> Self {
        Self {
            cache_db: state_dir().map(|d| d.join("timeline-cache.db")),
            daemon_db_override: None,
            daemon_server_id_override: None,
        }
    }

    fn resolve_daemon_db(&self, server_id: Option<&str>, is_local: bool) -> Option<PathBuf> {
        if let Some(path) = &self.daemon_db_override {
            if let Some(id_path) = &self.daemon_server_id_override
                && let Some(expected) = server_id
            {
                let actual = std::fs::read_to_string(id_path).ok()?;
                if actual.trim() != expected {
                    return None;
                }
            }
            return path.exists().then(|| path.clone());
        }
        if !is_local && server_id.is_none() {
            return None;
        }
        let home = places::paseo_home()?;
        if let Some(expected) = server_id {
            let actual = std::fs::read_to_string(home.join("server-id")).ok()?;
            if actual.trim() != expected {
                return None;
            }
        } else if !is_local {
            return None;
        }
        let db = home.join("paseo.db");
        db.exists().then_some(db)
    }
}

/// Background worker that pre-warms and caches agent conversations off the UI thread.
pub struct TimelineCacheWorker {
    mailbox: Arc<(Mutex<Mailbox>, Condvar)>,
    rx: Receiver<CachedTimelineHit>,
    has_ctx: AtomicBool,
    queries: Arc<Mutex<QueryStats>>,
    #[cfg(test)]
    handle: Option<std::thread::JoinHandle<()>>,
}

impl TimelineCacheWorker {
    #[cfg_attr(test, allow(dead_code))]
    pub fn spawn(daemon_url: String) -> Self {
        Self::spawn_with_paths(daemon_url, CachePaths::default_paths())
    }

    fn spawn_with_paths(daemon_url: String, paths: CachePaths) -> Self {
        let is_local = is_local_daemon(&daemon_url);
        let mailbox = Arc::new((
            Mutex::new(Mailbox {
                server_key: daemon_url,
                is_local,
                ..Mailbox::default()
            }),
            Condvar::new(),
        ));
        let (tx, rx) = unbounded();
        let worker_box = Arc::clone(&mailbox);
        let queries = Arc::new(Mutex::new(QueryStats::new()));
        let worker_queries = Arc::clone(&queries);
        let handle = std::thread::Builder::new()
            .name("tpui-timeline-cache".into())
            .spawn(move || worker_loop(worker_box, tx, paths, worker_queries))
            .ok();
        Self {
            mailbox,
            rx,
            has_ctx: AtomicBool::new(false),
            queries,
            #[cfg(test)]
            handle,
        }
    }

    #[cfg(test)]
    fn flush_and_stop(mut self) {
        let (lock, cvar) = &*self.mailbox;
        if let Ok(mut guard) = lock.lock() {
            guard.closed = true;
            cvar.notify_one();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    pub fn bind_ctx(&self, ctx: &egui::Context) {
        if self.has_ctx.load(Ordering::Relaxed) {
            return;
        }
        let (lock, _) = &*self.mailbox;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.ctx = Some(ctx.clone());
        self.has_ctx.store(true, Ordering::Relaxed);
    }

    /// Updates the active daemon identity (called on reconnect and after `Connected`).
    pub fn set_daemon(&self, daemon_url: String, server_id: Option<String>) {
        let (lock, cvar) = &*self.mailbox;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let key_changed = guard.server_key != daemon_url;
        guard.server_key = daemon_url.clone();
        guard.is_local = is_local_daemon(&daemon_url);
        guard.server_id = server_id;
        if key_changed {
            guard.urgent.clear();
            guard.urgent_set.clear();
            guard.warmup.clear();
            guard.warmup_set.clear();
        }
        cvar.notify_one();
    }

    /// Requests an immediate high-priority cache lookup for `agent_id` (select / hover / restore).
    pub fn request_urgent(&self, server_key: String, agent_id: String, limit: u32) {
        let (lock, cvar) = &*self.mailbox;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let key = (server_key.clone(), agent_id.clone());
        // If already queued, move to the front (most recent click wins).
        if guard.urgent_set.contains(&key) {
            guard
                .urgent
                .retain(|r| r.server_key != server_key || r.agent_id != agent_id);
        } else {
            guard.urgent_set.insert(key.clone());
        }
        if guard.warmup_set.remove(&key) {
            guard
                .warmup
                .retain(|r| r.server_key != server_key || r.agent_id != agent_id);
        }
        guard.urgent.push_front(LoadRequest {
            server_key,
            agent_id,
            limit: limit.max(MIN_CACHE_TAIL_ROWS),
        });
        cvar.notify_one();
    }

    /// Enqueues agents for background pre-warming in priority order.
    pub fn enqueue_warmup(&self, server_key: &str, agent_ids: impl IntoIterator<Item = (String, u32)>) {
        let (lock, cvar) = &*self.mailbox;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut added = false;
        for (agent_id, limit) in agent_ids {
            let key = (server_key.to_owned(), agent_id.clone());
            if guard.urgent_set.contains(&key) || guard.warmup_set.contains(&key) {
                continue;
            }
            guard.warmup_set.insert(key);
            guard.warmup.push_back(LoadRequest {
                server_key: server_key.to_owned(),
                agent_id,
                limit: limit.max(MIN_CACHE_TAIL_ROWS),
            });
            added = true;
        }
        if added {
            cvar.notify_one();
        }
    }

    /// Asynchronously persists a fresh tail timeline page into `timeline-cache.db`.
    pub fn persist_page(&self, server_key: String, agent_id: String, page: TimelinePage) {
        if page.is_older || page.entries.is_empty() {
            return;
        }
        let (lock, cvar) = &*self.mailbox;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let key = (server_key.clone(), agent_id.clone());
        if !guard.persist.contains_key(&key) {
            guard.persist_order.push_back(key.clone());
        }
        guard.persist.insert(
            key,
            PersistRequest {
                server_key,
                agent_id,
                page,
            },
        );
        cvar.notify_one();
    }

    /// Drops an archived or deleted agent from `timeline-cache.db`.
    pub fn evict(&self, server_key: String, agent_id: String) {
        let (lock, cvar) = &*self.mailbox;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let key = (server_key.clone(), agent_id.clone());
        guard.persist.remove(&key);
        guard.evictions.push_back(key);
        cvar.notify_one();
    }

    pub(crate) fn stats(&self) -> (CacheStats, [usize; 4]) {
        let guard = self.mailbox.0.lock().unwrap_or_else(|e| e.into_inner());
        (
            guard.stats,
            [
                guard.urgent.len(),
                guard.warmup.len(),
                guard.persist.len(),
                guard.evictions.len(),
            ],
        )
    }

    pub(crate) fn query_stats(&self) -> QueryStats {
        self.queries.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn try_recv(&self) -> Option<CachedTimelineHit> {
        self.rx.try_recv().ok()
    }
}

impl Drop for TimelineCacheWorker {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.mailbox;
        if let Ok(mut guard) = lock.lock() {
            guard.closed = true;
            cvar.notify_one();
        }
    }
}

// ---------------------------------------------------------------------------
// Worker loop
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlobFingerprint {
    len: usize,
    hash1: u64,
    hash2: u64,
}

fn blob_fingerprint(bytes: &[u8]) -> BlobFingerprint {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes(chunk.try_into().unwrap());
        h1 ^= word;
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_mul(0x9e37_79b1_85eb_ca87).rotate_left(13) ^ word;
    }
    for &b in chunks.remainder() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_mul(0x9e37_79b1_85eb_ca87) ^ u64::from(b);
    }
    BlobFingerprint {
        len: bytes.len(),
        hash1: h1,
        hash2: h2,
    }
}

fn is_sqlite_corrupt(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

fn remove_cache_db_files(path: &Path) {
    let _ = std::fs::remove_file(path);
    for suffix in ["-wal", "-shm"] {
        let mut s = path.as_os_str().to_os_string();
        s.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(s));
    }
}

struct WorkerState {
    queries: Arc<Mutex<QueryStats>>,
    stats: CacheStats,
    paths: CachePaths,
    /// Persistent `tpui` cache DB connection.
    cache_db: Option<Connection>,
    cache_db_failed: bool,
    writes_since_prune: usize,
    dirty_wal: bool,
    /// Fingerprints of payloads known to be present in `timeline-cache.db`.
    persisted_fingerprints: HashMap<(String, String), BlobFingerprint>,
    /// Read-only connection to the local daemon's `paseo.db`.
    daemon_db: Option<(PathBuf, Connection)>,
    daemon_db_incompatible: bool,
}

impl WorkerState {
    fn new(paths: CachePaths, queries: Arc<Mutex<QueryStats>>) -> Self {
        Self {
            paths,
            queries,
            stats: CacheStats::default(),
            cache_db: None,
            cache_db_failed: false,
            writes_since_prune: 0,
            dirty_wal: false,
            persisted_fingerprints: HashMap::new(),
            daemon_db: None,
            daemon_db_incompatible: false,
        }
    }

    fn ensure_cache_db(&mut self) -> Option<&mut Connection> {
        if self.cache_db.is_none() && !self.cache_db_failed {
            if let Some(path) = self.paths.cache_db.clone() {
                let opened = match open_cache_db(&path) {
                    Ok(conn) => Ok(conn),
                    Err(err) if is_sqlite_corrupt(&err) => {
                        log::warn!(
                            "recreating corrupt timeline cache DB ({}): {err}",
                            path.display()
                        );
                        remove_cache_db_files(&path);
                        self.persisted_fingerprints.clear();
                        open_cache_db(&path)
                    }
                    Err(err) => Err(err),
                };
                match opened {
                    Ok(mut conn) => {
                        self.profile(&mut conn, "Timeline cache");
                        self.cache_db = Some(conn);
                    }
                    Err(err) => {
                        log::warn!("timeline cache DB unavailable ({}): {err}", path.display());
                        self.cache_db_failed = true;
                    }
                }
            } else {
                self.cache_db_failed = true;
            }
        }
        self.cache_db.as_mut()
    }

    fn handle_cache_db_error(&mut self, err: &rusqlite::Error) {
        if is_sqlite_corrupt(err) {
            self.cache_db = None;
            self.persisted_fingerprints.clear();
            self.dirty_wal = false;
            if let Some(path) = &self.paths.cache_db {
                log::warn!(
                    "dropping corrupt timeline cache DB ({}): {err}",
                    path.display()
                );
                remove_cache_db_files(path);
            }
        }
    }

    fn shutdown(&mut self) {
        if self.dirty_wal
            && let Some(conn) = self.cache_db.as_ref()
        {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
            self.dirty_wal = false;
        }
    }

    fn ensure_daemon_db(&mut self, server_id: Option<&str>, is_local: bool) -> Option<&Connection> {
        if self.daemon_db_incompatible {
            return None;
        }
        let target = self.paths.resolve_daemon_db(server_id, is_local)?;
        let reuse = self
            .daemon_db
            .as_ref()
            .is_some_and(|(opened, _)| *opened == target);
        if !reuse {
            self.daemon_db = None;
            match open_daemon_db(&target) {
                Ok(mut conn) => {
                    self.profile(&mut conn, "Paseo SQLite");
                    self.daemon_db = Some((target, conn));
                }
                Err(DaemonDbError::IncompatibleSchema) => {
                    self.daemon_db_incompatible = true;
                    return None;
                }
                Err(DaemonDbError::Sqlite(err)) => {
                    log::debug!("local paseo.db read skipped ({}): {err}", target.display());
                    return None;
                }
            }
        }
        self.daemon_db.as_ref().map(|(_, conn)| conn)
    }

    fn profile(&self, conn: &mut Connection, source: &'static str) {
        let queries = Arc::clone(&self.queries);
        if let Err(err) = conn.trace_v2(
            TraceEventCodes::SQLITE_TRACE_PROFILE,
            Some(move |event: TraceEvent<'_>| {
                if let TraceEvent::Profile(statement, elapsed) = event {
                    let key = (source, statement.sql().into_owned());
                    queries
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .entry(key)
                        .or_default()
                        .add(elapsed);
                }
            }),
        ) {
            log::debug!("Could not profile {source} statements: {err}");
        }
    }

    fn load_page(
        &mut self,
        req: &LoadRequest,
        server_id: Option<&str>,
        is_local: bool,
    ) -> Option<TimelinePage> {
        // Tier 1: Direct read-only local daemon SQLite fast-path (always freshest for local daemons).
        if let Some(conn) = self.ensure_daemon_db(server_id, is_local) {
            match read_daemon_timeline(conn, &req.agent_id, None, req.limit) {
                Ok(Some(page)) if !page.entries.is_empty() => {
                    self.stats.daemon.hits += 1;
                    return Some(page);
                }
                Ok(_) => self.stats.daemon.misses += 1,
                Err(err) => {
                    log::debug!("local paseo.db timeline read failed for {}: {err}", req.agent_id);
                    // Drop handle so a recreated/rotated DB will be reopened cleanly next time.
                    self.daemon_db = None;
                    self.stats.daemon.errors += 1;
                }
            }
        } else {
            self.stats.daemon.unavailable += 1;
        }
        // Tier 2: Persistent `tpui` compressed LRU cache (remote daemons & cold startup fallback).
        let Some(conn) = self.ensure_cache_db() else {
            self.stats.disk.unavailable += 1;
            return None;
        };
        match read_cached_page(conn, &req.server_key, &req.agent_id) {
            Ok(Some((page, fp))) => {
                self.persisted_fingerprints
                    .insert((req.server_key.clone(), req.agent_id.clone()), fp);
                self.stats.disk.hits += 1;
                Some(page)
            }
            Ok(None) => {
                self.stats.disk.misses += 1;
                None
            }
            Err(err) => {
                self.stats.disk.errors += 1;
                log::debug!("timeline-cache.db read failed for {}: {err}", req.agent_id);
                self.handle_cache_db_error(&err);
                None
            }
        }
    }

    fn persist_batch(&mut self, batch: Vec<PersistRequest>) {
        // Encode and deduplicate before opening the SQLite write transaction.
        let mut encoded = Vec::with_capacity(batch.len());
        for req in batch {
            let Some(blob) = encode_cached_page(&req.page) else {
                self.stats.write_errors += 1;
                continue;
            };
            let fp = blob_fingerprint(&blob);
            let key = (req.server_key, req.agent_id);
            if self.persisted_fingerprints.get(&key) == Some(&fp) {
                continue;
            }
            encoded.push((key, blob, fp));
        }
        if encoded.is_empty() {
            return;
        }
        let encoded_len = encoded.len();
        let writes_before = self.writes_since_prune;
        let Some(conn) = self.ensure_cache_db() else {
            self.stats.write_errors += encoded_len as u64;
            return;
        };
        let now_ms = now_millis_i64();
        let tx_res: rusqlite::Result<(usize, bool, Vec<(String, String)>)> = (|| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut written = 0usize;
            {
                let mut upsert = tx.prepare_cached(
                    "INSERT INTO cached_timelines (server_key, agent_id, updated_ms, payload)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(server_key, agent_id)
                     DO UPDATE SET updated_ms = excluded.updated_ms, payload = excluded.payload
                     WHERE cached_timelines.payload IS NOT excluded.payload
                        OR excluded.updated_ms - cached_timelines.updated_ms >= ?5",
                )?;
                for ((server_key, agent_id), blob, _) in &encoded {
                    written += upsert.execute(params![
                        server_key,
                        agent_id,
                        now_ms,
                        blob,
                        CACHE_TOUCH_INTERVAL_MS,
                    ])?;
                }
            }
            let prune = written > 0 && writes_before + written >= PRUNE_EVERY_WRITES;
            let mut pruned = Vec::new();
            if prune {
                let mut del = tx.prepare_cached(
                    "DELETE FROM cached_timelines
                     WHERE rowid IN (
                         SELECT rowid FROM cached_timelines
                         ORDER BY updated_ms DESC
                         LIMIT -1 OFFSET ?1
                     )
                     RETURNING server_key, agent_id",
                )?;
                let rows = del.query_map(params![MAX_CACHED_TIMELINES], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                for row in rows {
                    pruned.push(row?);
                }
            }
            tx.commit()?;
            Ok((written, prune, pruned))
        })();

        match tx_res {
            Ok((written, prune, pruned)) => {
                for (key, _, fp) in encoded {
                    self.persisted_fingerprints.insert(key, fp);
                }
                for key in &pruned {
                    self.persisted_fingerprints.remove(key);
                }
                self.stats.writes += written as u64;
                self.stats.removed += pruned.len() as u64;
                self.writes_since_prune = if prune { 0 } else { writes_before + written };
                self.dirty_wal |= written > 0 || !pruned.is_empty();
            }
            Err(err) => {
                self.stats.write_errors += encoded_len as u64;
                log::debug!("timeline-cache.db batch write failed: {err}");
                self.handle_cache_db_error(&err);
            }
        }
    }

    fn evict(&mut self, server_key: &str, agent_id: &str) {
        self.persisted_fingerprints
            .remove(&(server_key.to_owned(), agent_id.to_owned()));
        let Some(conn) = self.ensure_cache_db() else {
            self.stats.removal_errors += 1;
            return;
        };
        let removed = (|| {
            let mut stmt = conn.prepare_cached(
                "DELETE FROM cached_timelines WHERE server_key = ?1 AND agent_id = ?2",
            )?;
            stmt.execute(params![server_key, agent_id])
        })();
        match removed {
            Ok(count) => {
                self.stats.removed += count as u64;
                self.dirty_wal |= count > 0;
            }
            Err(err) => {
                self.stats.removal_errors += 1;
                self.handle_cache_db_error(&err);
            }
        }
    }
}

fn worker_loop(
    mailbox: Arc<(Mutex<Mailbox>, Condvar)>,
    tx: Sender<CachedTimelineHit>,
    paths: CachePaths,
    queries: Arc<Mutex<QueryStats>>,
) {
    perf::boost_io_thread_priority();
    let mut state = WorkerState::new(paths, queries);

    loop {
        let (work, server_id, is_local, ctx) = {
            let (lock, cvar) = &*mailbox;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(req) = guard.urgent.pop_front() {
                    guard
                        .urgent_set
                        .remove(&(req.server_key.clone(), req.agent_id.clone()));
                    break (
                        WorkItem::Urgent(req),
                        guard.server_id.clone(),
                        guard.is_local,
                        guard.ctx.clone(),
                    );
                }
                if let Some((sk, aid)) = guard.evictions.pop_front() {
                    break (
                        WorkItem::Evict(sk, aid),
                        guard.server_id.clone(),
                        guard.is_local,
                        guard.ctx.clone(),
                    );
                }
                if let Some(req) = guard.warmup.pop_front() {
                    guard
                        .warmup_set
                        .remove(&(req.server_key.clone(), req.agent_id.clone()));
                    break (
                        WorkItem::Warmup(req),
                        guard.server_id.clone(),
                        guard.is_local,
                        guard.ctx.clone(),
                    );
                }
                if !guard.persist_order.is_empty() {
                    let mut batch = Vec::new();
                    while batch.len() < PERSIST_BATCH_MAX {
                        let Some(key) = guard.persist_order.pop_front() else {
                            break;
                        };
                        if let Some(req) = guard.persist.remove(&key) {
                            batch.push(req);
                        }
                    }
                    if !batch.is_empty() {
                        break (
                            WorkItem::Persist(batch),
                            guard.server_id.clone(),
                            guard.is_local,
                            guard.ctx.clone(),
                        );
                    }
                    continue;
                }
                if guard.closed {
                    drop(guard);
                    state.shutdown();
                    return;
                }
                guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
        };

        match work {
            WorkItem::Urgent(req) | WorkItem::Warmup(req) => {
                if let Some(page) = state.load_page(&req, server_id.as_deref(), is_local) {
                    let timeline = AgentTimeline::build_prepared(&req.agent_id, page);
                    let _ = tx.send(CachedTimelineHit {
                        server_key: req.server_key,
                        agent_id: req.agent_id,
                        timeline,
                    });
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                }
            }
            WorkItem::Persist(batch) => {
                state.persist_batch(batch);
            }
            WorkItem::Evict(server_key, agent_id) => {
                state.evict(&server_key, &agent_id);
            }
        }
        mailbox.0.lock().unwrap_or_else(|e| e.into_inner()).stats = state.stats;
    }
}

// ---------------------------------------------------------------------------
// Tier 1: Direct read-only local daemon `paseo.db` reader
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum DaemonDbError {
    IncompatibleSchema,
    Sqlite(rusqlite::Error),
}

impl From<rusqlite::Error> for DaemonDbError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err)
    }
}

fn open_daemon_db(path: &Path) -> Result<Connection, DaemonDbError> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(SQLITE_BUSY_TIMEOUT)?;
    let needed: i64 = conn.query_row(
        "SELECT min_reader_version FROM schema_versions WHERE module = 'timeline'",
        [],
        |row| row.get(0),
    )?;
    if needed > KNOWN_TIMELINE_LAYOUT {
        return Err(DaemonDbError::IncompatibleSchema);
    }
    Ok(conn)
}

/// Reads the newest `limit` active rows of an agent (or provider subagent) directly from `paseo.db`.
pub(crate) fn read_daemon_timeline(
    conn: &Connection,
    agent_id: &str,
    subagent_id: Option<&str>,
    limit: u32,
) -> rusqlite::Result<Option<TimelinePage>> {
    let scope: Option<(i64, String)> = match subagent_id {
        Some(sub_id) => {
            let mut stmt = conn.prepare_cached(
                "SELECT id, epoch FROM timeline_scopes WHERE agent_id = ?1 AND subagent_id = ?2",
            )?;
            stmt.query_row(params![agent_id, sub_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?
        }
        None => {
            let mut stmt = conn.prepare_cached(
                "SELECT id, epoch FROM timeline_scopes WHERE agent_id = ?1 AND subagent_id IS NULL",
            )?;
            stmt.query_row(params![agent_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?
        }
    };
    let Some((scope_id, epoch)) = scope else {
        return Ok(None);
    };

    let fetch_limit = i64::from(limit.max(1)).saturating_add(1);
    let mut row_stmt = conn.prepare_cached(
        "SELECT seq_start, item_type, row FROM timeline_rows
         WHERE scope_id = ?1 AND retired_by IS NULL
         ORDER BY seq_start DESC
         LIMIT ?2",
    )?;
    let mut raw_rows: Vec<(i64, String, String)> = row_stmt
        .query_map(params![scope_id, fetch_limit], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let has_older = raw_rows.len() > limit.max(1) as usize;
    if has_older {
        raw_rows.pop();
    }
    if raw_rows.is_empty() {
        return Ok(Some(TimelinePage {
            entries: Vec::new(),
            is_older: false,
            start: None,
            end: None,
            has_older: false,
        }));
    }
    raw_rows.reverse();

    let first_seq = raw_rows.first().map_or(0, |r| r.0);
    let last_seq = raw_rows.last().map_or(0, |r| r.0);
    let needs_text = raw_rows
        .iter()
        .any(|(_, item_type, _)| item_type == "assistant_message" || item_type == "reasoning");

    let mut hydrated_texts: HashMap<i64, String> = HashMap::new();
    if needs_text {
        let mut text_stmt = conn.prepare_cached(
            "SELECT seq_start, text_json FROM timeline_text
             WHERE scope_id = ?1 AND seq_start >= ?2 AND seq_start <= ?3
             ORDER BY seq_start, seq",
        )?;
        let mut chunks = text_stmt.query(params![scope_id, first_seq, last_seq])?;
        let mut cur_seq: Option<i64> = None;
        let mut raw_json_chunks: Vec<String> = Vec::new();
        while let Some(chunk) = chunks.next()? {
            let seq_start: i64 = chunk.get(0)?;
            let text_json: String = chunk.get(1)?;
            if cur_seq != Some(seq_start) {
                if let Some(prev) = cur_seq.replace(seq_start) {
                    hydrated_texts.insert(prev, decode_text_chunks(&raw_json_chunks));
                    raw_json_chunks.clear();
                }
            }
            raw_json_chunks.push(text_json);
        }
        if let Some(prev) = cur_seq {
            hydrated_texts.insert(prev, decode_text_chunks(&raw_json_chunks));
        }
    }

    let mut entries = Vec::with_capacity(raw_rows.len());
    for (seq_start, _, row_json) in raw_rows {
        let Ok(mut entry) = serde_json::from_str::<TimelineEntryPayload>(&row_json) else {
            continue;
        };
        if let Some(full_text) = hydrated_texts.remove(&seq_start) {
            match &mut entry.item {
                TimelineItem::AssistantMessage { text, .. }
                | TimelineItem::Reasoning { text } => {
                    *text = full_text;
                }
                _ => {}
            }
        }
        entries.push(entry);
    }

    let start = entries.first().map(|e| TimelineCursor {
        epoch: epoch.clone(),
        seq: e.seq_start,
    });
    let end = entries.last().map(|e| TimelineCursor {
        epoch,
        seq: e.seq_end,
    });

    Ok(Some(TimelinePage {
        entries,
        is_older: false,
        start,
        end,
        has_older,
    }))
}

/// Decodes a sequence of `timeline_text.text_json` chunks into one UTF-8 string.
/// Handles JSON string chunks that split a UTF-16 surrogate pair across chunk boundaries.
fn decode_text_chunks(chunks: &[String]) -> String {
    let mut out = String::new();
    let mut pending_raw = String::new();
    for chunk in chunks {
        if pending_raw.is_empty()
            && let Ok(piece) = serde_json::from_str::<String>(chunk)
        {
            out.push_str(&piece);
            continue;
        }
        // Fallback: concatenate raw inner JSON string bodies so split surrogate pairs join cleanly.
        let inner = chunk
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(chunk.as_str());
        pending_raw.push_str(inner);
        let wrapped = format!("\"{pending_raw}\"");
        if let Ok(piece) = serde_json::from_str::<String>(&wrapped) {
            out.push_str(&piece);
            pending_raw.clear();
        }
    }
    if !pending_raw.is_empty() {
        // Best-effort decode if a lone surrogate remains at the very end.
        out.push_str(&pending_raw);
    }
    out
}

// ---------------------------------------------------------------------------
// Tier 2: Persistent `tpui` compressed SQLite LRU cache (`timeline-cache.db`)
// ---------------------------------------------------------------------------

fn open_cache_db(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    conn.busy_timeout(SQLITE_BUSY_TIMEOUT)?;
    conn.execute_batch(&format!(
        "PRAGMA page_size = {CACHE_PAGE_SIZE};
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = OFF;
         PRAGMA wal_autocheckpoint = {CACHE_WAL_AUTOCHECKPOINT};
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -16000;
         CREATE TABLE IF NOT EXISTS cached_timelines (
             server_key TEXT NOT NULL,
             agent_id TEXT NOT NULL,
             updated_ms INTEGER NOT NULL,
             payload BLOB NOT NULL,
             PRIMARY KEY (server_key, agent_id)
         );
         CREATE INDEX IF NOT EXISTS cached_timelines_lru ON cached_timelines (updated_ms);"
    ))?;
    Ok(conn)
}

fn read_cached_page(
    conn: &Connection,
    server_key: &str,
    agent_id: &str,
) -> rusqlite::Result<Option<(TimelinePage, BlobFingerprint)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT payload FROM cached_timelines WHERE server_key = ?1 AND agent_id = ?2",
    )?;
    let blob: Option<Vec<u8>> = stmt
        .query_row(params![server_key, agent_id], |r| r.get(0))
        .optional()?;
    Ok(blob.and_then(|bytes| {
        let fp = blob_fingerprint(&bytes);
        decode_cached_page(&bytes).map(|page| (page, fp))
    }))
}

fn now_millis_i64() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

// ---------------------------------------------------------------------------
// Compact lossless cache serialization (flate2 raw deflate + serde_json)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct CachedPage {
    entries: Vec<CachedEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<TimelineCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<TimelineCursor>,
    #[serde(default)]
    has_older: bool,
}

#[derive(Serialize, Deserialize)]
struct CachedEntry {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    provider: String,
    item: CachedItem,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    timestamp: String,
    #[serde(default)]
    seq_start: u64,
    #[serde(default)]
    seq_end: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    turn_metrics: Vec<CachedMetric>,
}

#[derive(Serialize, Deserialize)]
struct CachedMetric {
    label: String,
    value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tone: Option<String>,
}

#[derive(Serialize, Deserialize)]
enum CachedItem {
    User {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_message_id: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<UploadedImage>,
    },
    Assistant {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    Reasoning {
        text: String,
    },
    ToolCall {
        call_id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mcp: Option<(String, String)>,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<Box<CachedToolDetail>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<Value>,
    },
    Todo {
        items: Vec<CachedTodo>,
    },
    Error {
        message: String,
    },
    Notification {
        level: String,
        message: String,
    },
    Compaction {
        status: String,
    },
    ProviderSwitch {
        from_provider: String,
        to_provider: String,
    },
    Plugin {
        id: String,
        plugin_id: String,
        kind: String,
        data: Value,
    },
    Other,
}

#[derive(Serialize, Deserialize)]
struct CachedTodo {
    text: String,
    completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct CachedToolDetail {
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    old_string: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new_string: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unified_diff: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sub_agent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    child_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input: Option<(String, String)>,
}

impl From<&ToolCallDetail> for CachedToolDetail {
    fn from(d: &ToolCallDetail) -> Self {
        Self {
            kind: d.kind.clone(),
            command: d.command.clone(),
            output: d.output.clone(),
            exit_code: d.exit_code,
            file_path: d.file_path.clone(),
            path: d.path.clone(),
            old_string: d.old_string.clone(),
            new_string: d.new_string.clone(),
            unified_diff: d.unified_diff.clone(),
            content: d.content.clone(),
            result: d.result.clone(),
            query: d.query.clone(),
            pattern: d.pattern.clone(),
            url: d.url.clone(),
            text: d.text.clone(),
            summary: d.summary.clone(),
            label: d.label.clone(),
            description: d.description.clone(),
            sub_agent_type: d.sub_agent_type.clone(),
            child_session_id: d.child_session_id.clone(),
            branch_name: d.branch_name.clone(),
            icon: d.icon.clone(),
            input: d.input.as_ref().map(|i| (i.text.clone(), i.brief.clone())),
        }
    }
}

impl From<CachedToolDetail> for ToolCallDetail {
    fn from(d: CachedToolDetail) -> Self {
        Self {
            kind: d.kind,
            command: d.command,
            output: d.output,
            exit_code: d.exit_code,
            file_path: d.file_path,
            path: d.path,
            old_string: d.old_string,
            new_string: d.new_string,
            unified_diff: d.unified_diff,
            content: d.content,
            result: d.result,
            query: d.query,
            pattern: d.pattern,
            url: d.url,
            text: d.text,
            summary: d.summary,
            label: d.label,
            description: d.description,
            sub_agent_type: d.sub_agent_type,
            child_session_id: d.child_session_id,
            branch_name: d.branch_name,
            icon: d.icon,
            input: d.input.map(|(text, brief)| ToolInput { text, brief }),
        }
    }
}

fn encode_cached_page(page: &TimelinePage) -> Option<Vec<u8>> {
    let entries = page
        .entries
        .iter()
        .map(|e| CachedEntry {
            provider: e.provider.clone(),
            item: match &e.item {
                TimelineItem::UserMessage {
                    text,
                    message_id,
                    client_message_id,
                    images,
                } => CachedItem::User {
                    text: text.clone(),
                    message_id: message_id.clone(),
                    client_message_id: client_message_id.clone(),
                    images: images.clone(),
                },
                TimelineItem::AssistantMessage { text, message_id } => CachedItem::Assistant {
                    text: text.clone(),
                    message_id: message_id.clone(),
                },
                TimelineItem::Reasoning { text } => CachedItem::Reasoning { text: text.clone() },
                TimelineItem::ToolCall {
                    call_id,
                    name,
                    mcp,
                    status,
                    error,
                    detail,
                    metadata,
                } => CachedItem::ToolCall {
                    call_id: call_id.clone(),
                    name: name.clone(),
                    mcp: mcp.as_ref().map(|m| (m.server.clone(), m.tool.clone())),
                    status: status.clone(),
                    error: error.clone(),
                    detail: detail.as_ref().map(|d| Box::new(CachedToolDetail::from(d))),
                    metadata: metadata.clone(),
                },
                TimelineItem::Todo { items } => CachedItem::Todo {
                    items: items
                        .iter()
                        .map(|i| CachedTodo {
                            text: i.text.clone(),
                            completed: i.completed,
                            status: i.status.clone(),
                        })
                        .collect(),
                },
                TimelineItem::Error { message } => CachedItem::Error {
                    message: message.clone(),
                },
                TimelineItem::Notification { level, message } => CachedItem::Notification {
                    level: level.clone(),
                    message: message.clone(),
                },
                TimelineItem::Compaction { status, .. } => CachedItem::Compaction {
                    status: status.clone(),
                },
                TimelineItem::ProviderSwitch {
                    from_provider,
                    to_provider,
                } => CachedItem::ProviderSwitch {
                    from_provider: from_provider.clone(),
                    to_provider: to_provider.clone(),
                },
                TimelineItem::Plugin {
                    id,
                    plugin_id,
                    kind,
                    data,
                } => CachedItem::Plugin {
                    id: id.clone(),
                    plugin_id: plugin_id.clone(),
                    kind: kind.clone(),
                    data: data.clone(),
                },
                TimelineItem::Other => CachedItem::Other,
            },
            turn_id: e.turn_id.clone(),
            timestamp: e.timestamp.clone(),
            seq_start: e.seq_start,
            seq_end: e.seq_end,
            turn_metrics: e
                .turn_metrics
                .iter()
                .map(|m| CachedMetric {
                    label: m.label.clone(),
                    value: m.value.clone(),
                    tone: m.tone.clone(),
                })
                .collect(),
        })
        .collect();
    let cached = CachedPage {
        entries,
        start: page.start.clone(),
        end: page.end.clone(),
        has_older: page.has_older,
    };
    let json = serde_json::to_vec(&cached).ok()?;
    let mut out = Vec::with_capacity(1 + json.len() / 3);
    out.push(CACHE_FORMAT_VERSION);
    let mut enc = DeflateEncoder::new(out, Compression::fast());
    enc.write_all(&json).ok()?;
    enc.finish().ok()
}

fn decode_cached_page(bytes: &[u8]) -> Option<TimelinePage> {
    if bytes.first().copied() != Some(CACHE_FORMAT_VERSION) {
        return None;
    }
    let mut dec = DeflateDecoder::new(&bytes[1..]);
    let mut json = Vec::new();
    dec.read_to_end(&mut json).ok()?;
    let cached: CachedPage = serde_json::from_slice(&json).ok()?;
    let entries = cached
        .entries
        .into_iter()
        .map(|e| TimelineEntryPayload {
            provider: e.provider,
            item: match e.item {
                CachedItem::User {
                    text,
                    message_id,
                    client_message_id,
                    images,
                } => TimelineItem::UserMessage {
                    text,
                    message_id,
                    client_message_id,
                    images,
                },
                CachedItem::Assistant { text, message_id } => {
                    TimelineItem::AssistantMessage { text, message_id }
                }
                CachedItem::Reasoning { text } => TimelineItem::Reasoning { text },
                CachedItem::ToolCall {
                    call_id,
                    name,
                    mcp,
                    status,
                    error,
                    detail,
                    metadata,
                } => TimelineItem::ToolCall {
                    call_id,
                    name,
                    mcp: mcp.map(|(server, tool)| McpTool { server, tool }),
                    status,
                    error,
                    detail: detail.map(|d| ToolCallDetail::from(*d)),
                    metadata,
                },
                CachedItem::Todo { items } => TimelineItem::Todo {
                    items: items
                        .into_iter()
                        .map(|i| TodoItem {
                            text: i.text,
                            completed: i.completed,
                            status: i.status,
                        })
                        .collect(),
                },
                CachedItem::Error { message } => TimelineItem::Error { message },
                CachedItem::Notification { level, message } => {
                    TimelineItem::Notification { level, message }
                }
                CachedItem::Compaction { status } => {
                    TimelineItem::Compaction { status, trigger: None, pre_tokens: None }
                }
                CachedItem::ProviderSwitch {
                    from_provider,
                    to_provider,
                } => TimelineItem::ProviderSwitch {
                    from_provider,
                    to_provider,
                },
                CachedItem::Plugin {
                    id,
                    plugin_id,
                    kind,
                    data,
                } => TimelineItem::Plugin {
                    id,
                    plugin_id,
                    kind,
                    data,
                },
                CachedItem::Other => TimelineItem::Other,
            },
            turn_id: e.turn_id,
            timestamp: e.timestamp,
            seq_start: e.seq_start,
            seq_end: e.seq_end,
            turn_metrics: e
                .turn_metrics
                .into_iter()
                .map(|m| AgentMetric {
                    label: m.label,
                    value: m.value,
                    tone: m.tone,
                })
                .collect(),
        })
        .collect();
    Some(TimelinePage {
        entries,
        is_older: false,
        start: cached.start,
        end: cached.end,
        has_older: cached.has_older,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::TimelineRowKind;
    use serde_json::json;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "tpui-tlcache-{name}-{}-{}",
                std::process::id(),
                now_millis_i64()
            ));
            std::fs::create_dir_all(&dir).expect("mkdir");
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn create_mock_daemon_db(path: &Path) {
        let conn = Connection::open(path).expect("open daemon db");
        conn.execute_batch(
            "CREATE TABLE schema_versions (module TEXT PRIMARY KEY, min_reader_version INTEGER NOT NULL);
             INSERT INTO schema_versions VALUES ('timeline', 8);
             CREATE TABLE timeline_scopes (
                 id INTEGER PRIMARY KEY,
                 agent_id TEXT NOT NULL,
                 subagent_id TEXT,
                 epoch TEXT NOT NULL
             );
             CREATE TABLE timeline_rows (
                 scope_id INTEGER NOT NULL,
                 seq_start INTEGER NOT NULL,
                 seq_end INTEGER NOT NULL,
                 retired_by INTEGER,
                 item_type TEXT NOT NULL,
                 row TEXT NOT NULL,
                 PRIMARY KEY (scope_id, seq_start)
             );
             CREATE TABLE timeline_text (
                 scope_id INTEGER NOT NULL,
                 seq_start INTEGER NOT NULL,
                 seq INTEGER NOT NULL,
                 text_json TEXT NOT NULL,
                 PRIMARY KEY (scope_id, seq_start, seq)
             );",
        )
        .expect("schema");
        conn.execute(
            "INSERT INTO timeline_scopes VALUES (1, 'agent-a', NULL, 'ep-1')",
            [],
        )
        .unwrap();
        let user_row = json!({
            "provider": "claude",
            "item": {"type": "user_message", "text": "hello world"},
            "timestamp": "2026-12-28T10:00:00Z",
            "seqStart": 1,
            "seqEnd": 1
        });
        let retired_row = json!({
            "provider": "claude",
            "item": {"type": "assistant_message", "text": ""},
            "timestamp": "2026-12-28T10:00:01Z",
            "seqStart": 2,
            "seqEnd": 2
        });
        let assistant_row = json!({
            "provider": "claude",
            "item": {"type": "assistant_message", "text": ""},
            "timestamp": "2026-12-28T10:00:02Z",
            "seqStart": 3,
            "seqEnd": 5
        });
        conn.execute(
            "INSERT INTO timeline_rows VALUES (1, 1, 1, NULL, 'user_message', ?1)",
            [user_row.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO timeline_rows VALUES (1, 2, 2, 99, 'assistant_message', ?1)",
            [retired_row.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO timeline_rows VALUES (1, 3, 5, NULL, 'assistant_message', ?1)",
            [assistant_row.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO timeline_text VALUES (1, 3, 3, '\"Hello \"'), (1, 3, 4, '\"from \"'), (1, 3, 5, '\"SQLite!\"')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn reads_local_daemon_sqlite_and_hydrates_streamed_text() {
        let dir = TempDir::new("daemon-read");
        let db_path = dir.0.join("paseo.db");
        create_mock_daemon_db(&db_path);

        let conn = open_daemon_db(&db_path).expect("open");
        let page = read_daemon_timeline(&conn, "agent-a", None, 10)
            .expect("query")
            .expect("scope exists");
        assert!(!page.has_older);
        assert_eq!(page.entries.len(), 2);
        assert_eq!(
            page.start,
            Some(TimelineCursor {
                epoch: "ep-1".into(),
                seq: 1
            })
        );
        assert_eq!(
            page.end,
            Some(TimelineCursor {
                epoch: "ep-1".into(),
                seq: 5
            })
        );
        match &page.entries[1].item {
            TimelineItem::AssistantMessage { text, .. } => assert_eq!(text, "Hello from SQLite!"),
            other => panic!("expected assistant message, got {other:?}"),
        }

        // Respects limit and sets has_older.
        let small = read_daemon_timeline(&conn, "agent-a", None, 1)
            .expect("query")
            .expect("scope exists");
        assert!(small.has_older);
        assert_eq!(small.entries.len(), 1);
        assert_eq!(small.entries[0].seq_start, 3);
    }

    #[test]
    fn decodes_split_utf16_surrogate_pair_across_chunks() {
        // U+1F680 (🚀) encoded as UTF-16 surrogate pair \uD83D + \uDE80 split across two chunks.
        let chunks = vec![
            r#""rocket \uD83D""#.to_owned(),
            r#""\uDE80 launch""#.to_owned(),
        ];
        assert_eq!(decode_text_chunks(&chunks), "rocket 🚀 launch");
    }

    #[test]
    fn compressed_disk_cache_round_trips_and_worker_prioritizes_urgent_requests() {
        let dir = TempDir::new("worker-roundtrip");
        let cache_db = dir.0.join("timeline-cache.db");
        let daemon_db = dir.0.join("paseo.db");
        create_mock_daemon_db(&daemon_db);

        let worker = TimelineCacheWorker::spawn_with_paths(
            "ws://127.0.0.1:6767/ws".into(),
            CachePaths {
                cache_db: Some(cache_db.clone()),
                daemon_db_override: Some(daemon_db),
                daemon_server_id_override: None,
            },
        );
        // 1. Local daemon SQLite fast-path hits immediately for an agent never persisted in cache_db.
        worker.request_urgent("ws://127.0.0.1:6767/ws".into(), "agent-a".into(), 100);
        let hit = worker
            .rx
            .recv_timeout(Duration::from_secs(5))
            .expect("local fast-path hit");
        assert_eq!(hit.agent_id, "agent-a");
        assert_eq!(hit.timeline.rows.len(), 2);
        assert!(worker.query_stats().iter().any(|((source, sql), timing)| {
            *source == "Paseo SQLite" && sql.contains("FROM timeline_rows") && timing.calls == 1
        }));
        assert!(matches!(
            &hit.timeline.rows[1].kind,
            TimelineRowKind::Assistant { md, .. } if md.source == "Hello from SQLite!"
        ));

        // 2. Remote daemon persists to timeline-cache.db and reloads on cold restart.
        let remote_url = "wss://remote.example/ws".to_owned();
        let remote_page = TimelinePage {
            entries: vec![
                TimelineEntryPayload {
                    provider: "codex".into(),
                    item: TimelineItem::UserMessage {
                        text: "ping".into(),
                        message_id: Some("m1".into()),
                        client_message_id: None,
                        images: vec![
                            UploadedImage {
                                id: "up-1".into(),
                                file_name: "a.png".into(),
                                mime_type: "image/png".into(),
                                size: 128,
                                path: "/tmp/a.png".into(),
                            },
                            UploadedImage {
                                id: "up-2".into(),
                                file_name: "b.png".into(),
                                mime_type: "image/png".into(),
                                size: 256,
                                path: "/tmp/b.png".into(),
                            },
                        ],
                    },
                    turn_id: Some("t1".into()),
                    timestamp: "2026-12-28T10:00:00Z".into(),
                    seq_start: 10,
                    seq_end: 10,
                    turn_metrics: vec![AgentMetric {
                        label: "Cost".into(),
                        value: "$0.01".into(),
                        tone: None,
                    }],
                },
                TimelineEntryPayload {
                    provider: "codex".into(),
                    item: TimelineItem::ToolCall {
                        call_id: "c1".into(),
                        name: "custom".into(),
                        mcp: None,
                        status: "completed".into(),
                        error: None,
                        detail: Some(ToolCallDetail {
                            kind: "other".into(),
                            input: Some(ToolInput {
                                text: "full input".into(),
                                brief: "short brief".into(),
                            }),
                            ..Default::default()
                        }),
                        metadata: None,
                    },
                    turn_id: Some("t1".into()),
                    timestamp: "2026-12-28T10:00:01Z".into(),
                    seq_start: 11,
                    seq_end: 12,
                    turn_metrics: Vec::new(),
                },
            ],
            is_older: false,
            start: Some(TimelineCursor {
                epoch: "ep-r".into(),
                seq: 10,
            }),
            end: Some(TimelineCursor {
                epoch: "ep-r".into(),
                seq: 12,
            }),
            has_older: true,
        };
        worker.set_daemon(remote_url.clone(), None);
        worker.persist_page(remote_url.clone(), "remote-1".into(), remote_page);
        worker.flush_and_stop();

        // Cold restart: open fresh worker with only cache_db.
        let worker2 = TimelineCacheWorker::spawn_with_paths(
            remote_url.clone(),
            CachePaths {
                cache_db: Some(cache_db),
                daemon_db_override: None,
                daemon_server_id_override: None,
            },
        );
        worker2.request_urgent(remote_url, "remote-1".into(), 100);
        let hit2 = worker2
            .rx
            .recv_timeout(Duration::from_secs(5))
            .expect("disk cache hit after restart");
        assert_eq!(hit2.agent_id, "remote-1");
        assert_eq!(hit2.timeline.rows.len(), 2);
        assert!(matches!(
            &hit2.timeline.rows[0].kind,
            TimelineRowKind::User { text, images, .. }
                if text == "ping"
                    && images.len() == 2
                    && images[0].path == "/tmp/a.png"
                    && images[1].file_name == "b.png"
        ));
        assert!(matches!(
            &hit2.timeline.rows[1].kind,
            TimelineRowKind::ToolCall { summary, .. } if summary == "short brief"
        ));
        assert_eq!(hit2.timeline.older_than(), Some(10));
    }

    fn sample_page(text: &str, seq: u64) -> TimelinePage {
        TimelinePage {
            entries: vec![TimelineEntryPayload {
                provider: "codex".into(),
                item: TimelineItem::UserMessage {
                    text: text.into(),
                    message_id: None,
                    client_message_id: None,
                    images: Vec::new(),
                },
                turn_id: None,
                timestamp: "2026-12-28T10:00:00Z".into(),
                seq_start: seq,
                seq_end: seq,
                turn_metrics: Vec::new(),
            }],
            is_older: false,
            start: Some(TimelineCursor {
                epoch: "ep-1".into(),
                seq,
            }),
            end: Some(TimelineCursor {
                epoch: "ep-1".into(),
                seq,
            }),
            has_older: false,
        }
    }

    #[test]
    fn cache_db_uses_tuned_pragmas_and_recovers_from_corruption() {
        let dir = TempDir::new("pragmas-corrupt");
        let cache_db = dir.0.join("timeline-cache.db");
        std::fs::write(&cache_db, b"not a valid sqlite file").unwrap();

        let queries = Arc::new(Mutex::new(QueryStats::new()));
        let mut state = WorkerState::new(
            CachePaths {
                cache_db: Some(cache_db.clone()),
                daemon_db_override: None,
                daemon_server_id_override: None,
            },
            queries,
        );
        state.persist_batch(vec![PersistRequest {
            server_key: "wss://host".into(),
            agent_id: "a1".into(),
            page: sample_page("hello", 1),
        }]);
        assert_eq!(state.stats.writes, 1);
        assert_eq!(state.stats.write_errors, 0);

        let conn = state.ensure_cache_db().expect("recreated cache db");
        let page_size: i64 = conn
            .pragma_query_value(None, "page_size", |r| r.get(0))
            .unwrap();
        let sync_mode: i64 = conn
            .pragma_query_value(None, "synchronous", |r| r.get(0))
            .unwrap();
        let wal_ckpt: i64 = conn
            .pragma_query_value(None, "wal_autocheckpoint", |r| r.get(0))
            .unwrap();
        assert_eq!(page_size, CACHE_PAGE_SIZE);
        assert_eq!(sync_mode, 0);
        assert_eq!(wal_ckpt, CACHE_WAL_AUTOCHECKPOINT);
    }

    #[test]
    fn persist_batch_dedupes_in_memory_and_across_restarts_and_batches_transactions() {
        let dir = TempDir::new("batch-dedupe");
        let cache_db = dir.0.join("timeline-cache.db");
        let server = "wss://host".to_owned();
        let paths = CachePaths {
            cache_db: Some(cache_db.clone()),
            daemon_db_override: None,
            daemon_server_id_override: None,
        };

        let queries = Arc::new(Mutex::new(QueryStats::new()));
        let mut state = WorkerState::new(paths.clone(), Arc::clone(&queries));
        let p1 = sample_page("first", 1);
        let p2 = sample_page("second", 2);

        // Batch of 2 writes executes in one transaction.
        state.persist_batch(vec![
            PersistRequest {
                server_key: server.clone(),
                agent_id: "a1".into(),
                page: p1.clone(),
            },
            PersistRequest {
                server_key: server.clone(),
                agent_id: "a2".into(),
                page: p2.clone(),
            },
        ]);
        assert_eq!(state.stats.writes, 2);

        let upsert_calls = |q: &Arc<Mutex<QueryStats>>| -> u64 {
            q.lock()
                .unwrap()
                .iter()
                .filter(|((src, sql), _)| {
                    *src == "Timeline cache" && sql.contains("INSERT INTO cached_timelines")
                })
                .map(|(_, t)| t.calls)
                .sum()
        };
        assert_eq!(upsert_calls(&queries), 2);

        // Identical pages are skipped in memory before touching SQLite.
        state.persist_batch(vec![
            PersistRequest {
                server_key: server.clone(),
                agent_id: "a1".into(),
                page: p1.clone(),
            },
            PersistRequest {
                server_key: server.clone(),
                agent_id: "a2".into(),
                page: p2.clone(),
            },
        ]);
        assert_eq!(state.stats.writes, 2);
        assert_eq!(upsert_calls(&queries), 2);

        // Evicting clears the in-memory fingerprint so re-persisting writes again.
        state.evict(&server, "a2");
        assert_eq!(state.stats.removed, 1);
        state.persist_batch(vec![PersistRequest {
            server_key: server.clone(),
            agent_id: "a2".into(),
            page: p2.clone(),
        }]);
        assert_eq!(state.stats.writes, 3);
        state.shutdown();
        drop(state);

        // Cold restart: SQL WHERE guard avoids rewriting unchanged payload within 24h.
        let queries2 = Arc::new(Mutex::new(QueryStats::new()));
        let mut state2 = WorkerState::new(paths, Arc::clone(&queries2));
        state2.persist_batch(vec![PersistRequest {
            server_key: server.clone(),
            agent_id: "a1".into(),
            page: p1.clone(),
        }]);
        assert_eq!(state2.stats.writes, 0);
        assert_eq!(upsert_calls(&queries2), 1);

        // Second identical persist on restarted worker is now skipped in memory too.
        state2.persist_batch(vec![PersistRequest {
            server_key: server.clone(),
            agent_id: "a1".into(),
            page: p1,
        }]);
        assert_eq!(upsert_calls(&queries2), 1);

        // Changed content updates the row.
        state2.persist_batch(vec![PersistRequest {
            server_key: server.clone(),
            agent_id: "a1".into(),
            page: sample_page("updated", 2),
        }]);
        assert_eq!(state2.stats.writes, 1);
        assert_eq!(upsert_calls(&queries2), 2);
    }
}
