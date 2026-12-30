//! The connection loop sends UI commands and routes inbound frames to the session, TP and
//! stream handlers. They share pending requests and deliver daemon events to the UI.

mod bootstrap;
mod commands;
mod connection;
mod events;
mod inbound;
mod relay;
mod requests;
mod session;
mod snapshot;
mod streams;
mod tp;
mod uploads;

pub use commands::{ArchiveTarget, Presence, TerminalSlot, UiCommand};
pub(crate) use commands::{CONNECTION_DROPPED, NOT_CONNECTED};
pub(crate) use events::ExplorerPrefetchResult;
pub use events::{DaemonEvent, LiveItem, PluginNews, TimelinePage, TurnOutcome, deliver};
pub use uploads::{UploadSource, UploadTarget};

use crate::perf;
use connection::run_client_loop;
#[cfg(feature = "bench")]
use crossbeam_channel::Sender;
use crossbeam_channel::{Receiver, unbounded};
#[cfg(any(feature = "bench", test))]
use inbound::handle_inbound_text;
#[cfg(any(feature = "bench", test))]
use requests::Requests;
#[cfg(test)]
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

/// Maximum size of a single local file uploaded to a remote Paseo host (50 MiB).
pub const MAX_REMOTE_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;

const LOG_TARGET: &str = module_path!();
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

#[cfg(test)]
fn receive(requests: &mut Requests, message: &Value) -> (Vec<DaemonEvent>, Vec<String>) {
    let (tx, rx) = unbounded();
    let text = json!({ "type": "session", "message": message }).to_string();
    let replies = handle_inbound_text(&text, &tx, &egui::Context::default(), requests);
    (rx.try_iter().collect(), replies.unwrap_or_default())
}
