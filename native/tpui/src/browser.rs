//! Embedded Chromium/CDP browser engine, Paseo MCP browser automation host, and cross-platform
//! external URL/file opener for tpui.

use base64::Engine as _;
use crossbeam_channel::{Receiver, Sender, unbounded};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command as TokioCommand};
use tokio::sync::{mpsc as tokio_mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

const DEFAULT_VIEWPORT_WIDTH: u32 = 1280;
const DEFAULT_VIEWPORT_HEIGHT: u32 = 860;
/// Queued by the engine itself, among the events of Chromium.
const NAVIGATION_FAILED: &str = "tpui.navigationFailed";
const MAX_CONSOLE_LOGS: usize = 200;
const MAX_DIALOG_EVENTS: usize = 32;
const MAX_RENDERED_SNAPSHOT_LEN: usize = 80_000;
const MAX_EVALUATE_RESULT_LEN: usize = 16_000;
const MAX_EVALUATE_PREVIEW_LEN: usize = 4_000;
const TRUNCATION_MARKER: &str = "- text: \"Snapshot truncated.\"";
const ARIA_SNAPSHOT_SCRIPT_MARKER: &str = "__PASEO_ARIA_SNAPSHOT__";

/// Stable identity advertised to the Paseo daemon for this tpui window.
#[derive(Clone, Debug)]
pub struct BrowserHostIdentity {
    pub instance_id: String,
    pub label: String,
}

impl BrowserHostIdentity {
    pub fn generate() -> Self {
        let instance_id = new_uuid_v4();
        let code = &instance_id[..6].to_ascii_uppercase();
        let host = local_hostname();
        Self {
            instance_id,
            label: format!("{host} · tpui ({code})"),
        }
    }
}

/// Summary of an open embedded browser tab rendered in the tpui UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserTabSummary {
    pub browser_id: String,
    pub workspace_id: String,
    pub url: String,
    pub title: String,
    pub is_loading: bool,
    /// Why the last navigation failed, until a page loads.
    pub error: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub width: u32,
    pub height: u32,
}

/// Decoded RGBA viewport frame ready for `egui::TextureHandle` upload.
#[derive(Clone, Debug)]
pub struct BrowserFrame {
    pub browser_id: String,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Events emitted by the background browser engine toward the UI thread.
#[derive(Clone, Debug)]
pub enum BrowserEvent {
    TabsChanged(Vec<BrowserTabSummary>),
    TabActivated(String),
    Frame(BrowserFrame),
    Status {
        binary: Option<String>,
        error: Option<String>,
        running: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserMouseKind {
    Moved,
    Pressed,
    Released,
    Wheel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserMouseButton {
    None,
    Left,
    Right,
    Middle,
}

impl BrowserMouseButton {
    fn as_cdp(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Left => "left",
            Self::Right => "right",
            Self::Middle => "middle",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserKeyKind {
    Down,
    Up,
}

/// Commands from the UI thread or daemon automation bridge into the browser engine.
#[derive(Debug)]
pub enum BrowserCommand {
    EnsureStarted,
    OpenTab {
        workspace_id: String,
        url: String,
        activate: bool,
    },
    CloseTab {
        browser_id: String,
    },
    SelectTab {
        browser_id: String,
    },
    Navigate {
        browser_id: String,
        url: String,
    },
    Back {
        browser_id: String,
    },
    Forward {
        browser_id: String,
    },
    Reload {
        browser_id: String,
    },
    Resize {
        browser_id: String,
        width: u32,
        height: u32,
        dpr: f32,
    },
    SetScreencast {
        browser_id: Option<String>,
    },
    Mouse {
        browser_id: String,
        kind: BrowserMouseKind,
        x: f64,
        y: f64,
        button: BrowserMouseButton,
        clicks: u32,
        modifiers: u32,
        delta_x: f64,
        delta_y: f64,
    },
    Key {
        browser_id: String,
        kind: BrowserKeyKind,
        key: String,
        code: String,
        key_code: i32,
        text: Option<String>,
        modifiers: u32,
    },
    InsertText {
        browser_id: String,
        text: String,
    },
    Automation {
        request: Value,
        fallback_workspace_id: Option<String>,
        reply: oneshot::Sender<Value>,
    },
    Shutdown,
}

/// Cloneable sender handle to the background browser engine.
#[derive(Clone)]
pub struct BrowserHandle {
    cmd_tx: tokio_mpsc::UnboundedSender<BrowserCommand>,
    /// Tabs that the user closed and the engine has yet to. It gives up its work in them.
    closing: watch::Sender<HashSet<String>>,
    pub identity: BrowserHostIdentity,
}

impl BrowserHandle {
    pub fn send(&self, cmd: BrowserCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Closes a tab without waiting for what the engine still does in it.
    pub fn close_tab(&self, browser_id: String) {
        self.closing.send_modify(|ids| {
            ids.insert(browser_id.clone());
        });
        self.send(BrowserCommand::CloseTab { browser_id });
    }

    pub fn execute_automation(
        &self,
        request: Value,
        fallback_workspace_id: Option<String>,
    ) -> oneshot::Receiver<Value> {
        let (reply, rx) = oneshot::channel();
        if self
            .cmd_tx
            .send(BrowserCommand::Automation {
                request: request.clone(),
                fallback_workspace_id,
                reply,
            })
            .is_err()
        {
            let request_id = request
                .get("requestId")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let (fallback_tx, fallback_rx) = oneshot::channel();
            let _ = fallback_tx.send(error_payload(
                request_id,
                "browser_no_host",
                "The tpui browser host is not running.",
                true,
                Vec::new(),
            ));
            return fallback_rx;
        }
        rx
    }
}

/// Spawns the background browser engine thread (Chromium launches lazily on first tab/use).
pub fn spawn_browser_engine(egui_ctx: egui::Context) -> (BrowserHandle, Receiver<BrowserEvent>) {
    spawn_browser_engine_with_profile(egui_ctx, None)
}

fn spawn_browser_engine_with_profile(
    egui_ctx: egui::Context,
    profile_override: Option<PathBuf>,
) -> (BrowserHandle, Receiver<BrowserEvent>) {
    let (cmd_tx, cmd_rx) = tokio_mpsc::unbounded_channel();
    let (event_tx, event_rx) = unbounded();
    let identity = BrowserHostIdentity::generate();
    let closing = watch::Sender::new(HashSet::new());
    let engine_closing = closing.clone();

    std::thread::Builder::new()
        .name("tpui-browser-engine".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tpui browser tokio runtime");
            rt.block_on(browser_engine_loop(
                cmd_rx,
                engine_closing,
                event_tx,
                egui_ctx,
                profile_override,
            ));
        })
        .expect("spawn tpui-browser-engine");

    (BrowserHandle { cmd_tx, closing, identity }, event_rx)
}

// ---------------------------------------------------------------------------
// Cross-platform external URL / file opener + in-app browser handoff
// ---------------------------------------------------------------------------

const PENDING_OPEN_IN_BROWSER_KEY: &str = "tpui_pending_open_in_paseo_browser";

/// Queues a URL or `file://` URI to be opened inside tpui's embedded Browser tab on the next pass.
pub fn request_open_in_paseo_browser(ctx: &egui::Context, url: String) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique(PENDING_OPEN_IN_BROWSER_KEY), url);
    });
    ctx.request_repaint();
}

/// Consumes any URL queued via [`request_open_in_paseo_browser`].
pub fn take_pending_open_in_paseo_browser(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| {
        let id = egui::Id::unique(PENDING_OPEN_IN_BROWSER_KEY);
        let url = d.get_temp::<String>(id);
        if url.is_some() {
            d.remove::<String>(id);
        }
        url
    })
}

/// Normalizes a user-typed address bar URL for HTTP/HTTPS navigation.
pub fn normalize_browser_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(trimmed.to_owned());
    }
    if lower.starts_with("file://") || lower == "about:blank" {
        return Some(trimmed.to_owned());
    }
    if lower.contains("://")
        || lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("vbscript:")
    {
        return None;
    }
    let host_part = trimmed
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    let host_no_port = if host_part.starts_with('[') {
        host_part
            .split(']')
            .next()
            .unwrap_or(&host_part)
            .trim_start_matches('[')
    } else {
        host_part.split(':').next().unwrap_or(&host_part)
    };
    let is_local = host_no_port == "localhost"
        || host_no_port.ends_with(".localhost")
        || host_no_port == "::1"
        || host_no_port == "0.0.0.0"
        || host_no_port.starts_with("127.");
    if is_local {
        Some(format!("http://{trimmed}"))
    } else {
        Some(format!("https://{trimmed}"))
    }
}

/// Validates that `url` uses a safe external scheme (`http`, `https`, `mailto`, `file`).
pub fn is_safe_external_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("file://")
}

/// Converts a local filesystem path into a `file://` URL.
pub fn path_to_file_url(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = canonical.to_string_lossy();
    let mut encoded = String::with_capacity(raw.len() + 16);
    #[cfg(windows)]
    {
        let normalized = raw.trim_start_matches(r"\\?\").replace('\\', "/");
        encoded.push_str("file:///");
        for b in normalized.bytes() {
            encode_file_url_byte(b, &mut encoded);
        }
    }
    #[cfg(not(windows))]
    {
        encoded.push_str("file://");
        for b in raw.bytes() {
            encode_file_url_byte(b, &mut encoded);
        }
    }
    encoded
}

fn encode_file_url_byte(b: u8, out: &mut String) {
    if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
        out.push(b as char);
    } else {
        out.push_str(&format!("%{b:02X}"));
    }
}

/// Opens an HTTP/HTTPS/mailto/file URL in the user's system browser with detached stdio and
/// cross-platform fallbacks.
pub fn open_external_url(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    let target = if is_safe_external_url(trimmed) {
        trimmed.to_owned()
    } else if let Some(normalized) = normalize_browser_url(trimmed)
        && is_safe_external_url(&normalized)
    {
        normalized
    } else {
        return Err(format!("Unsupported URL scheme: {trimmed}"));
    };
    spawn_system_opener(&target)
}

/// Opens a web link or a file resolved against `cwd`. Markdown files preview in the app
/// unless the click requests an external browser.
pub fn open_link(
    ctx: &egui::Context,
    link: &str,
    cwd: Option<&str>,
    external: bool,
) -> Result<(), String> {
    match linked_file(link, cwd) {
        Some(path) if external => {
            let url = path_to_file_url(&path);
            if let Some(browser) = find_browser_binary() {
                crate::host::command(browser, &[])
                    .arg(&url)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map(|_| ())
                    .or_else(|_| open_external_url(&url))
            } else {
                open_external_url(&url)
            }
        }
        Some(path)
            if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
                ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
            }) =>
        {
            crate::markdown::request_file_preview(ctx, path);
            Ok(())
        }
        Some(path) => open_external_file(&path),
        None => open_external_url(link),
    }
}

/// The file `link` names, or `None` for a web address. The file may be missing. A name can be
/// percent-encoded and can end in a position such as `#L12` or `:12:3`.
fn linked_file(link: &str, cwd: Option<&str>) -> Option<PathBuf> {
    let link = link.trim();
    if link
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
    {
        return url::Url::parse(link).ok()?.to_file_path().ok();
    }
    if link.is_empty() || link.starts_with('#') || is_safe_external_url(link) {
        return None;
    }
    let resolve = |name: &str| match name.strip_prefix("~/") {
        Some(rest) => Some(PathBuf::from(std::env::var_os("HOME")?).join(rest)),
        None if Path::new(name).is_absolute() => Some(PathBuf::from(name)),
        None => Some(Path::new(cwd.filter(|cwd| !cwd.trim().is_empty())?).join(name)),
    };
    let decoded = crate::wayland_dnd::percent_decode(link);
    let name = decoded.split('#').next().unwrap_or_default();
    let is_position = |c: char| c.is_ascii_digit() || c == ':';
    let without_position = name.trim_end_matches(is_position);
    let without_position = match name[without_position.len()..].find(':') {
        Some(at) => &name[..without_position.len() + at],
        None => name,
    };
    let found = [link, &decoded, name, without_position]
        .into_iter()
        .filter(|name| !name.is_empty())
        .filter_map(resolve)
        .find(|path| path.exists());
    // Without a file, "example.com/docs" and "localhost:3000" are web addresses.
    let host = link.split(['/', '?', '#']).next().unwrap_or_default();
    let is_path = host.is_empty()
        || matches!(host, "." | ".." | "~")
        || Path::new(link).is_absolute()
        || (link.contains('/') && !host.contains(['.', ':']) && host != "localhost");
    found.or_else(|| is_path.then(|| resolve(without_position)).flatten())
}

/// Opens a local file (such as an HTML preview) in the user's system browser/handler.
pub fn open_external_file(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("File does not exist: {}", path.display()));
    }
    let arg = path.to_string_lossy();
    spawn_system_opener(&arg)
}

fn spawn_system_opener(target: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let mut candidates: Vec<(&str, Vec<&str>)> = vec![
            ("xdg-open", vec![target]),
            ("gio", vec!["open", target]),
        ];
        let browser_owned = find_browser_binary().map(|p| p.to_string_lossy().into_owned());
        if let Some(ref bin) = browser_owned {
            candidates.push((bin.as_str(), vec![target]));
        }
        let mut last_err = String::from("No system URL opener found");
        for (program, args) in candidates {
            // The sandbox of a Flatpak has the first two, which ask the desktop, but no browser.
            let mut cmd = if browser_owned.as_deref() == Some(program) {
                crate::host::command(program, &[])
            } else {
                std::process::Command::new(program)
            };
            cmd.args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            match cmd.spawn() {
                Ok(_) => return Ok(()),
                Err(err) => last_err = format!("{program}: {err}"),
            }
        }
        Err(last_err)
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("open: {err}"))
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("rundll32: {err}"))
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = target;
        Err("External browser opening is not supported on this platform".into())
    }
}

// ---------------------------------------------------------------------------
// Chromium binary discovery & persistent profile directory
// ---------------------------------------------------------------------------

/// Locates an installed Chromium-family browser supporting headless CDP.
pub fn find_browser_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("PASEO_BROWSER_BIN") {
        let p = PathBuf::from(explicit.trim());
        if !explicit.trim().is_empty() && crate::host::has(&p) {
            return Some(p);
        }
    }

    static CACHED_BROWSER: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    CACHED_BROWSER
        .get_or_init(discover_browser_binary)
        .clone()
}

fn discover_browser_binary() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let names: &[&str] = &[
        "chromium",
        "google-chrome-stable",
        "google-chrome",
        "chromium-browser",
        "brave-browser",
        "brave",
        "microsoft-edge-stable",
        "microsoft-edge",
        "vivaldi",
    ];
    #[cfg(target_os = "macos")]
    let names: &[&str] = &[
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "chromium",
        "google-chrome",
    ];
    #[cfg(target_os = "windows")]
    let names: &[&str] = &[
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
        "chrome.exe",
        "msedge.exe",
    ];
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let names: &[&str] = &[];

    names.iter().find_map(|name| crate::host::find(name))
}

fn browser_profile_dir() -> PathBuf {
    if let Ok(paseo_home) = std::env::var("PASEO_HOME")
        && !paseo_home.trim().is_empty()
    {
        return PathBuf::from(paseo_home).join("tpui-browser-profile");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home).join(".paseo").join("tpui-browser-profile");
    }
    #[cfg(windows)]
    if let Ok(profile) = std::env::var("USERPROFILE")
        && !profile.trim().is_empty()
    {
        return PathBuf::from(profile).join(".paseo").join("tpui-browser-profile");
    }
    std::env::temp_dir().join("tpui-browser-profile")
}

fn local_hostname() -> String {
    if let Ok(host) = std::env::var("HOSTNAME")
        && !host.trim().is_empty()
    {
        return host.trim().to_owned();
    }
    #[cfg(unix)]
    // A Flatpak does not have the second one.
    for file in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
        if let Ok(host) = std::fs::read_to_string(file)
            && !host.trim().is_empty()
        {
            return host.trim().to_owned();
        }
    }
    if let Ok(host) = std::env::var("COMPUTERNAME")
        && !host.trim().is_empty()
    {
        return host.trim().to_owned();
    }
    "desktop".to_owned()
}

/// Generates a random RFC 4122 UUIDv4 string.
pub fn new_uuid_v4() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let mut bytes = [0u8; 16];
    let mut filled = false;
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom")
            && f.read_exact(&mut bytes).is_ok()
        {
            filled = true;
        }
    }
    if !filled {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let c = COUNTER.fetch_add(1, Ordering::Relaxed) as u128;
        let pid = std::process::id() as u128;
        let mut x = now ^ (c << 64) ^ (pid << 32) ^ 0x9e37_79b9_7f4a_7c15_u128;
        for chunk in bytes.chunks_mut(8) {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let v = (x >> 64) as u64;
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

fn now_millis_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// CDP transport & tab state
// ---------------------------------------------------------------------------

/// Request ID of dialog answers, whose replies nobody waits for (`next_id` starts at 1).
const DIALOG_ANSWER_ID: u64 = 0;

/// Whether a JavaScript dialog of this type is accepted. No person can answer it in a headless page.
fn accepts_dialog(dialog_type: &str) -> bool {
    matches!(dialog_type, "alert" | "beforeunload")
}

struct CdpOutbound {
    id: u64,
    payload: String,
    reply: oneshot::Sender<Result<Value, String>>,
}

struct CdpIncomingEvent {
    session_id: Option<String>,
    method: String,
    params: Value,
}

struct CdpClient {
    _child: Child,
    binary: PathBuf,
    next_id: AtomicU64,
    out_tx: tokio_mpsc::UnboundedSender<CdpOutbound>,
}

fn prepare_profile_dir(override_dir: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(dir) = override_dir {
        std::fs::create_dir_all(dir)
            .map_err(|err| format!("Cannot create browser profile {}: {err}", dir.display()))?;
        return Ok(dir.to_path_buf());
    }
    let primary = browser_profile_dir();
    std::fs::create_dir_all(&primary)
        .map_err(|err| format!("Cannot create browser profile {}: {err}", primary.display()))?;
    #[cfg(unix)]
    {
        let lock_path = primary.join("SingletonLock");
        if lock_path.symlink_metadata().is_ok() {
            if is_singleton_lock_live(&lock_path) {
                let fallback = primary
                    .parent()
                    .unwrap_or(&primary)
                    .join("tpui-browser-profiles")
                    .join(new_uuid_v4());
                std::fs::create_dir_all(&fallback).map_err(|err| {
                    format!("Cannot create fallback browser profile {}: {err}", fallback.display())
                })?;
                return Ok(fallback);
            }
            for stale in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
                let _ = std::fs::remove_file(primary.join(stale));
            }
        }
    }
    Ok(primary)
}

#[cfg(unix)]
fn is_singleton_lock_live(lock_path: &Path) -> bool {
    let Ok(target) = std::fs::read_link(lock_path) else {
        return false;
    };
    let text = target.to_string_lossy();
    let Some((_, pid_str)) = text.rsplit_once('-') else {
        return false;
    };
    let Ok(pid) = pid_str.parse::<libc::pid_t>() else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    if crate::host::is_flatpak() {
        // The browser runs outside, where this process cannot see it.
        let mut check = crate::host::command("kill", &[]);
        return check.args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    }
    // SAFETY: kill(pid, 0) checks process existence without delivering a signal.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

impl CdpClient {
    async fn launch(
        cdp_event_tx: tokio_mpsc::UnboundedSender<CdpIncomingEvent>,
        profile_override: Option<&Path>,
    ) -> Result<Self, String> {
        let binary = find_browser_binary().ok_or_else(|| {
            "No Chromium/Chrome binary found. Install chromium or google-chrome, or set PASEO_BROWSER_BIN."
                .to_owned()
        })?;
        let profile = prepare_profile_dir(profile_override)?;

        let mut cmd = TokioCommand::from(crate::host::command(&binary, &[]));
        cmd.args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--remote-debugging-address=127.0.0.1",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-timer-throttling",
            "--disable-backgrounding-occluded-windows",
            "--disable-renderer-backgrounding",
            "--disable-popup-blocking",
            "--window-size=1280,860",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        let mut child = cmd
            .spawn()
            .map_err(|err| format!("Failed to start {}: {err}", binary.display()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "Browser process missing stderr pipe".to_owned())?;

        let ws_url = tokio::time::timeout(Duration::from_secs(12), read_devtools_ws_url(stderr))
            .await
            .map_err(|_| "Timed out waiting for Chromium DevTools endpoint".to_owned())??;

        let mut ws_config = WebSocketConfig::default();
        ws_config.max_message_size = Some(64 * 1024 * 1024);
        ws_config.max_frame_size = Some(64 * 1024 * 1024);

        let (ws_stream, _) =
            tokio_tungstenite::connect_async_with_config(&ws_url, Some(ws_config), true)
                .await
                .map_err(|err| format!("Failed to connect to Chromium DevTools: {err}"))?;

        let (mut ws_sink, mut ws_read) = ws_stream.split();
        let (out_tx, mut out_rx) = tokio_mpsc::unbounded_channel::<CdpOutbound>();

        tokio::spawn(async move {
            let mut pending: HashMap<u64, oneshot::Sender<Result<Value, String>>> = HashMap::new();
            loop {
                tokio::select! {
                    maybe_out = out_rx.recv() => {
                        let Some(out) = maybe_out else { break; };
                        pending.insert(out.id, out.reply);
                        if ws_sink.send(Message::Text(out.payload.into())).await.is_err() {
                            break;
                        }
                    }
                    maybe_msg = ws_read.next() => {
                        let Some(Ok(msg)) = maybe_msg else { break; };
                        let Message::Text(text) = msg else { continue; };
                        let Ok(val) = serde_json::from_str::<Value>(&text) else { continue; };
                        if let Some(id) = val.get("id").and_then(Value::as_u64) {
                            if let Some(tx) = pending.remove(&id) {
                                if let Some(err) = val.get("error") {
                                    let message = err
                                        .get("message")
                                        .and_then(Value::as_str)
                                        .unwrap_or("CDP command failed")
                                        .to_owned();
                                    let _ = tx.send(Err(message));
                                } else {
                                    let result = val.get("result").cloned().unwrap_or(Value::Null);
                                    let _ = tx.send(Ok(result));
                                }
                            }
                        } else if let Some(method) = val.get("method").and_then(Value::as_str) {
                            let session_id = val
                                .get("sessionId")
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned);
                            let params = val.get("params").cloned().unwrap_or(Value::Null);
                            // Answered here, not in the engine: an open dialog holds up the reply to
                            // the click that opened it, and the engine is waiting for that reply.
                            if method == "Page.javascriptDialogOpening" {
                                let dialog_type =
                                    params.get("type").and_then(Value::as_str).unwrap_or("alert");
                                let mut answer = json!({
                                    "id": DIALOG_ANSWER_ID,
                                    "method": "Page.handleJavaScriptDialog",
                                    "params": { "accept": accepts_dialog(dialog_type) },
                                });
                                if let Some(ref sid) = session_id {
                                    answer["sessionId"] = json!(sid);
                                }
                                if ws_sink.send(Message::Text(answer.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                            let _ = cdp_event_tx.send(CdpIncomingEvent {
                                session_id,
                                method: method.to_owned(),
                                params,
                            });
                        }
                    }
                }
            }
            for (_, tx) in pending {
                let _ = tx.send(Err("Browser DevTools connection closed".to_owned()));
            }
        });

        Ok(Self {
            _child: child,
            binary,
            next_id: AtomicU64::new(1),
            out_tx,
        })
    }

    async fn call(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut msg = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        if let Some(sid) = session_id {
            msg["sessionId"] = json!(sid);
        }
        let (tx, rx) = oneshot::channel();
        self.out_tx
            .send(CdpOutbound {
                id,
                payload: msg.to_string(),
                reply: tx,
            })
            .map_err(|_| "Browser DevTools channel closed".to_owned())?;
        tokio::time::timeout(Duration::from_secs(20), rx)
            .await
            .map_err(|_| format!("CDP command {method} timed out"))?
            .map_err(|_| format!("CDP command {method} canceled"))?
    }
}

async fn read_devtools_ws_url(stderr: tokio::process::ChildStderr) -> Result<String, String> {
    let mut reader = BufReader::new(stderr).lines();
    let mut tail = Vec::new();
    while let Some(line) = reader
        .next_line()
        .await
        .map_err(|err| format!("Failed reading Chromium stderr: {err}"))?
    {
        if let Some(pos) = line.find("DevTools listening on ") {
            let url = line[pos + "DevTools listening on ".len()..].trim();
            if url.starts_with("ws://") || url.starts_with("wss://") {
                // Keep draining stderr in background so Chromium never blocks on a full pipe.
                tokio::spawn(async move {
                    while let Ok(Some(_)) = reader.next_line().await {}
                });
                return Ok(url.to_owned());
            }
        }
        if tail.len() < 8 {
            tail.push(line);
        }
    }
    Err(format!(
        "Chromium exited before opening DevTools ({})",
        tail.join(" | ")
    ))
}

#[derive(Clone, Debug)]
struct ConsoleEntry {
    level: String,
    message: String,
    source: Option<String>,
    line: Option<i64>,
    timestamp: f64,
}

#[derive(Clone, Debug)]
struct DialogEvent {
    dialog_type: String,
    message: String,
    default_value: Option<String>,
    action: String,
    timestamp: f64,
}

impl DialogEvent {
    fn to_json(&self) -> Value {
        let mut v = json!({
            "type": self.dialog_type,
            "message": self.message,
            "action": self.action,
            "timestamp": self.timestamp,
        });
        if let Some(ref dv) = self.default_value {
            v["defaultValue"] = json!(dv);
        }
        v
    }
}

struct BrowserTab {
    browser_id: String,
    workspace_id: String,
    target_id: String,
    session_id: String,
    url: String,
    title: String,
    is_loading: bool,
    error: Option<String>,
    can_go_back: bool,
    can_go_forward: bool,
    width: u32,
    height: u32,
    dpr: f32,
    screencast_active: bool,
    /// An agent acted here last, so pages opened from here stay in the background.
    agent_driven: bool,
    refs: HashMap<String, Value>,
    console: VecDeque<ConsoleEntry>,
    dialogs: VecDeque<DialogEvent>,
}

impl BrowserTab {
    fn summary(&self) -> BrowserTabSummary {
        BrowserTabSummary {
            browser_id: self.browser_id.clone(),
            workspace_id: self.workspace_id.clone(),
            url: self.url.clone(),
            title: self.title.clone(),
            is_loading: self.is_loading,
            error: self.error.clone(),
            can_go_back: self.can_go_back,
            can_go_forward: self.can_go_forward,
            width: self.width,
            height: self.height,
        }
    }

    fn take_dialogs(&mut self) -> Vec<Value> {
        self.dialogs.drain(..).map(|d| d.to_json()).collect()
    }
}

struct Engine {
    cdp: Option<CdpClient>,
    profile_override: Option<PathBuf>,
    cdp_event_tx: tokio_mpsc::UnboundedSender<CdpIncomingEvent>,
    cdp_event_rx: tokio_mpsc::UnboundedReceiver<CdpIncomingEvent>,
    tabs: HashMap<String, BrowserTab>,
    tab_order: Vec<String>,
    session_to_browser: HashMap<String, String>,
    closing: watch::Sender<HashSet<String>>,
    active_browser_id: Option<String>,
    screencast_browser_id: Option<String>,
    last_error: Option<String>,
    event_tx: Sender<BrowserEvent>,
    egui_ctx: egui::Context,
}

impl Engine {
    fn emit(&self, event: BrowserEvent) {
        let _ = self.event_tx.send(event);
        self.egui_ctx.request_repaint();
    }

    fn emit_tabs(&self) {
        let list = self
            .tab_order
            .iter()
            .filter_map(|id| self.tabs.get(id).map(BrowserTab::summary))
            .collect();
        self.emit(BrowserEvent::TabsChanged(list));
    }

    fn emit_status(&self) {
        self.emit(BrowserEvent::Status {
            binary: self
                .cdp
                .as_ref()
                .map(|c| c.binary.to_string_lossy().into_owned())
                .or_else(|| find_browser_binary().map(|p| p.to_string_lossy().into_owned())),
            error: self.last_error.clone(),
            running: self.cdp.is_some(),
        });
    }

    async fn ensure_cdp(&mut self) -> Result<(), String> {
        if self.cdp.is_some() {
            return Ok(());
        }
        match CdpClient::launch(self.cdp_event_tx.clone(), self.profile_override.as_deref()).await {
            Ok(client) => {
                // Reports pages that links and scripts open, and pages that close themselves.
                let _ = client
                    .call(None, "Target.setDiscoverTargets", json!({ "discover": true }))
                    .await;
                self.cdp = Some(client);
                self.last_error = None;
                self.emit_status();
                Ok(())
            }
            Err(err) => {
                self.last_error = Some(err.clone());
                self.emit_status();
                Err(err)
            }
        }
    }

    async fn cdp_call(
        &mut self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        self.ensure_cdp().await?;
        let tab = session_id.and_then(|sid| self.session_to_browser.get(sid)).cloned();
        let mut closing = self.closing.subscribe();
        let closed = async {
            match tab {
                Some(id) => drop(closing.wait_for(|ids| ids.contains(&id)).await),
                None => std::future::pending().await,
            }
        };
        let res = tokio::select! {
            biased;
            () = closed => Err("Browser tab closed".to_owned()),
            res = self.cdp.as_ref().unwrap().call(session_id, method, params) => res,
        };
        if let Err(ref e) = res
            && (e.contains("DevTools connection closed") || e.contains("DevTools channel closed"))
        {
            self.cdp = None;
            self.tabs.clear();
            self.tab_order.clear();
            self.session_to_browser.clear();
            self.active_browser_id = None;
            self.screencast_browser_id = None;
            self.last_error = Some(e.clone());
            self.emit_tabs();
            self.emit_status();
        }
        res
    }

    async fn open_tab(
        &mut self,
        workspace_id: String,
        url: String,
        activate: bool,
    ) -> Result<String, String> {
        self.ensure_cdp().await?;
        let target_url = if url.trim().is_empty() {
            "about:blank".to_owned()
        } else {
            url
        };
        let created = self
            .cdp_call(
                None,
                "Target.createTarget",
                json!({
                    "url": "about:blank",
                }),
            )
            .await?;
        let target_id = created
            .get("targetId")
            .and_then(Value::as_str)
            .ok_or_else(|| "Chromium did not return targetId".to_owned())?
            .to_owned();
        let browser_id = self
            .attach_tab(workspace_id, target_id, target_url.clone(), activate)
            .await?;
        if target_url != "about:blank" {
            let _ = self.navigate_tab(&browser_id, &target_url).await;
        }
        self.show_attached_tab(&browser_id, activate).await;
        Ok(browser_id)
    }

    /// Makes a tab of a page that another tab opened with `target="_blank"` or `window.open`.
    async fn adopt_opened_page(&mut self, params: &Value) {
        let field = |name: &str| params.pointer(&format!("/targetInfo/{name}")).and_then(Value::as_str);
        let (Some("page"), Some(target_id), Some(opener_id)) =
            (field("type"), field("targetId"), field("openerId"))
        else {
            return;
        };
        let Some(opener) = self.tabs.values().find(|t| t.target_id == opener_id) else {
            return;
        };
        let activate = !opener.agent_driven
            && self.active_browser_id.as_deref() == Some(opener.browser_id.as_str());
        let workspace_id = opener.workspace_id.clone();
        let url = field("url").unwrap_or("").to_owned();
        let Ok(browser_id) = self
            .attach_tab(workspace_id, target_id.to_owned(), url, activate)
            .await
        else {
            return;
        };
        // The page may have loaded before it was attached, and then no event tells.
        if let Some(sid) = self.tabs.get(&browser_id).map(|t| t.session_id.clone()) {
            let loading = self
                .cdp_call(
                    Some(&sid),
                    "Runtime.evaluate",
                    json!({ "expression": "document.readyState !== 'complete'", "returnByValue": true }),
                )
                .await
                .is_ok_and(|v| v.pointer("/result/value") == Some(&Value::Bool(true)));
            if let Some(tab) = self.tabs.get_mut(&browser_id) {
                tab.is_loading = loading;
            }
        }
        self.show_attached_tab(&browser_id, activate).await;
    }

    /// Attaches to a page of Chromium and lists it as a tab.
    async fn attach_tab(
        &mut self,
        workspace_id: String,
        target_id: String,
        target_url: String,
        activate: bool,
    ) -> Result<String, String> {
        let attached = self
            .cdp_call(
                None,
                "Target.attachToTarget",
                json!({ "targetId": target_id, "flatten": true }),
            )
            .await?;
        let session_id = attached
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| "Chromium did not return sessionId".to_owned())?
            .to_owned();

        let _ = self.cdp_call(Some(&session_id), "Page.enable", json!({})).await;
        let _ = self
            .cdp_call(Some(&session_id), "Runtime.enable", json!({}))
            .await;
        let _ = self.cdp_call(Some(&session_id), "DOM.enable", json!({})).await;
        let _ = self.cdp_call(Some(&session_id), "Log.enable", json!({})).await;
        let _ = self
            .cdp_call(
                Some(&session_id),
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width": DEFAULT_VIEWPORT_WIDTH,
                    "height": DEFAULT_VIEWPORT_HEIGHT,
                    "deviceScaleFactor": 1,
                    "mobile": false,
                }),
            )
            .await;

        let browser_id = new_uuid_v4();
        let tab = BrowserTab {
            browser_id: browser_id.clone(),
            workspace_id,
            target_id,
            session_id: session_id.clone(),
            url: target_url.clone(),
            title: String::new(),
            is_loading: target_url != "about:blank",
            error: None,
            can_go_back: false,
            can_go_forward: false,
            width: DEFAULT_VIEWPORT_WIDTH,
            height: DEFAULT_VIEWPORT_HEIGHT,
            dpr: 1.0,
            screencast_active: false,
            agent_driven: !activate,
            refs: HashMap::new(),
            console: VecDeque::new(),
            dialogs: VecDeque::new(),
        };
        self.session_to_browser
            .insert(session_id.clone(), browser_id.clone());
        self.tabs.insert(browser_id.clone(), tab);
        self.tab_order.push(browser_id.clone());
        if activate || self.active_browser_id.is_none() {
            self.active_browser_id = Some(browser_id.clone());
        }
        Ok(browser_id)
    }

    /// Reports a newly attached tab to the interface, and brings it to the front if `activate`.
    async fn show_attached_tab(&mut self, browser_id: &str, activate: bool) {
        self.refresh_tab_metadata(browser_id).await;
        if activate {
            self.set_screencast(Some(browser_id.to_owned())).await;
        }
        self.emit_tabs();
        if activate {
            self.emit(BrowserEvent::TabActivated(browser_id.to_owned()));
        }
    }

    fn is_closing(&self, browser_id: &str) -> bool {
        self.closing.borrow().contains(browser_id)
    }

    async fn close_tab(&mut self, browser_id: &str) -> Result<(), String> {
        self.closing.send_modify(|ids| {
            ids.remove(browser_id);
        });
        let Some(tab) = self.forget_tab(browser_id) else {
            return Err("Browser tab not found".to_owned());
        };
        let _ = self
            .cdp_call(
                None,
                "Target.closeTarget",
                json!({ "targetId": tab.target_id }),
            )
            .await;
        Ok(())
    }

    /// Takes a tab off the list without closing its page.
    fn forget_tab(&mut self, browser_id: &str) -> Option<BrowserTab> {
        let tab = self.tabs.remove(browser_id)?;
        self.tab_order.retain(|id| id != browser_id);
        self.session_to_browser.remove(&tab.session_id);
        if self.active_browser_id.as_deref() == Some(browser_id) {
            self.active_browser_id = self.tab_order.last().cloned();
        }
        if self.screencast_browser_id.as_deref() == Some(browser_id) {
            self.screencast_browser_id = None;
        }
        self.emit_tabs();
        Some(tab)
    }

    async fn set_screencast(&mut self, target_browser_id: Option<String>) {
        if self.screencast_browser_id == target_browser_id {
            if let Some(ref bid) = target_browser_id
                && self.tabs.get(bid).is_some_and(|t| t.screencast_active)
            {
                return;
            }
        }
        if let Some(prev_id) = self.screencast_browser_id.take()
            && let Some(prev) = self.tabs.get_mut(&prev_id)
            && prev.screencast_active
        {
            let sid = prev.session_id.clone();
            prev.screencast_active = false;
            let _ = self
                .cdp_call(Some(&sid), "Page.stopScreencast", json!({}))
                .await;
        }
        let Some(next_id) = target_browser_id else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(&next_id) else {
            return;
        };
        let sid = tab.session_id.clone();
        let w = (tab.width as f32 * tab.dpr).ceil() as u32;
        let h = (tab.height as f32 * tab.dpr).ceil() as u32;
        tab.screencast_active = true;
        self.screencast_browser_id = Some(next_id);
        let _ = self
            .cdp_call(
                Some(&sid),
                "Page.startScreencast",
                json!({
                    "format": "png",
                    "maxWidth": w,
                    "maxHeight": h,
                    "everyNthFrame": 1,
                }),
            )
            .await;
    }

    async fn refresh_tab_metadata(&mut self, browser_id: &str) {
        let Some(sid) = self.tabs.get(browser_id).map(|t| t.session_id.clone()) else {
            return;
        };
        if let Ok(hist) = self
            .cdp_call(Some(&sid), "Page.getNavigationHistory", json!({}))
            .await
        {
            let current_idx = hist.get("currentIndex").and_then(Value::as_i64).unwrap_or(0);
            let entries = hist.get("entries").and_then(Value::as_array);
            if let Some(tab) = self.tabs.get_mut(browser_id) {
                if let Some(entries) = entries {
                    tab.can_go_back = current_idx > 0;
                    tab.can_go_forward = (current_idx as usize) + 1 < entries.len();
                    if let Some(cur) = entries.get(current_idx as usize) {
                        if let Some(u) = cur.get("url").and_then(Value::as_str)
                            && !u.is_empty()
                        {
                            tab.url = u.to_owned();
                        }
                        if let Some(title) = cur.get("title").and_then(Value::as_str)
                            && !title.is_empty()
                        {
                            tab.title = title.to_owned();
                        }
                    }
                }
            }
        }
        if let Ok(eval) = self
            .cdp_call(
                Some(&sid),
                "Runtime.evaluate",
                json!({
                    "expression": "JSON.stringify({ url: location.href, title: document.title })",
                    "returnByValue": true,
                }),
            )
            .await
            && let Some(raw) = eval.pointer("/result/value").and_then(Value::as_str)
            && let Ok(meta) = serde_json::from_str::<Value>(raw)
            && let Some(tab) = self.tabs.get_mut(browser_id)
        {
            if let Some(u) = meta.get("url").and_then(Value::as_str)
                && !u.is_empty()
            {
                tab.url = u.to_owned();
            }
            if let Some(title) = meta.get("title").and_then(Value::as_str) {
                tab.title = title.to_owned();
            }
        }
    }

    async fn wait_for_navigation_settle(
        &mut self,
        browser_id: &str,
        expect_non_blank: bool,
        max_wait: Duration,
    ) {
        let Some(sid) = self.tabs.get(browser_id).map(|t| t.session_id.clone()) else {
            return;
        };
        let deadline = tokio::time::Instant::now() + max_wait;
        loop {
            if let Ok(eval) = self
                .cdp_call(
                    Some(&sid),
                    "Runtime.evaluate",
                    json!({
                        "expression": "JSON.stringify({ href: location.href, state: document.readyState })",
                        "returnByValue": true,
                    }),
                )
                .await
                && let Some(raw) = eval.pointer("/result/value").and_then(Value::as_str)
                && let Ok(meta) = serde_json::from_str::<Value>(raw)
            {
                let href = meta.get("href").and_then(Value::as_str).unwrap_or("");
                let state = meta.get("state").and_then(Value::as_str).unwrap_or("");
                let committed = !expect_non_blank || (!href.is_empty() && href != "about:blank");
                if committed && (state == "complete" || state == "interactive") {
                    if let Some(tab) = self.tabs.get_mut(browser_id) {
                        tab.is_loading = state != "complete";
                    }
                    if state == "complete" {
                        break;
                    }
                }
            }
            if self.is_closing(browser_id) || tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    }

    async fn navigate_tab(&mut self, browser_id: &str, url: &str) -> Result<String, String> {
        let sid = self
            .tabs
            .get(browser_id)
            .map(|t| t.session_id.clone())
            .ok_or_else(|| "Browser tab not found".to_owned())?;
        if let Some(tab) = self.tabs.get_mut(browser_id) {
            tab.refs.clear();
            tab.is_loading = true;
            tab.error = None;
            tab.url = url.to_owned();
        }
        self.emit_tabs();
        let failure = match self
            .cdp_call(Some(&sid), "Page.navigate", json!({ "url": url }))
            .await
        {
            Ok(res) => res
                .get("errorText")
                .and_then(Value::as_str)
                .filter(|err| !err.is_empty())
                .map(|err| format!("Navigation failed: {err}")),
            Err(err) => Some(err),
        };
        if let Some(err) = failure {
            if let Some(tab) = self.tabs.get_mut(browser_id) {
                tab.is_loading = false;
            }
            self.emit_tabs();
            // Events of the page before may still wait, and a loaded page clears the error.
            let _ = self.cdp_event_tx.send(CdpIncomingEvent {
                session_id: Some(sid),
                method: NAVIGATION_FAILED.to_owned(),
                params: json!(err),
            });
            return Err(err);
        }
        self.wait_for_navigation_settle(browser_id, url != "about:blank", Duration::from_secs(8))
            .await;
        self.refresh_tab_metadata(browser_id).await;
        self.emit_tabs();
        Ok(self
            .tabs
            .get(browser_id)
            .map(|t| t.url.clone())
            .unwrap_or_else(|| url.to_owned()))
    }

    async fn navigate_history(&mut self, browser_id: &str, delta: i64) -> Result<(), String> {
        let sid = self
            .tabs
            .get(browser_id)
            .map(|t| t.session_id.clone())
            .ok_or_else(|| "Browser tab not found".to_owned())?;
        let hist = self
            .cdp_call(Some(&sid), "Page.getNavigationHistory", json!({}))
            .await?;
        let current = hist.get("currentIndex").and_then(Value::as_i64).unwrap_or(0);
        let entries = hist
            .get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| "No navigation history".to_owned())?;
        let next_idx = current + delta;
        if next_idx < 0 || (next_idx as usize) >= entries.len() {
            return Ok(());
        }
        if let Some(entry_id) = entries[next_idx as usize].get("id").and_then(Value::as_i64) {
            if let Some(tab) = self.tabs.get_mut(browser_id) {
                tab.refs.clear();
                tab.is_loading = true;
            }
            let _ = self
                .cdp_call(
                    Some(&sid),
                    "Page.navigateToHistoryEntry",
                    json!({ "entryId": entry_id }),
                )
                .await?;
            self.wait_for_navigation_settle(browser_id, false, Duration::from_secs(5))
                .await;
            self.refresh_tab_metadata(browser_id).await;
            self.emit_tabs();
        }
        Ok(())
    }

    async fn reload_tab(&mut self, browser_id: &str) -> Result<(), String> {
        let sid = self
            .tabs
            .get(browser_id)
            .map(|t| t.session_id.clone())
            .ok_or_else(|| "Browser tab not found".to_owned())?;
        if let Some(tab) = self.tabs.get_mut(browser_id) {
            tab.refs.clear();
            tab.is_loading = true;
        }
        self.emit_tabs();
        self.cdp_call(Some(&sid), "Page.reload", json!({})).await?;
        self.wait_for_navigation_settle(browser_id, false, Duration::from_secs(6))
            .await;
        self.refresh_tab_metadata(browser_id).await;
        self.emit_tabs();
        Ok(())
    }

    async fn resize_tab(
        &mut self,
        browser_id: &str,
        width: u32,
        height: u32,
        dpr: f32,
    ) -> Result<(), String> {
        let width = width.clamp(240, 3840);
        let height = height.clamp(180, 2160);
        let dpr = dpr.clamp(1.0, 2.0);
        let tab = self
            .tabs
            .get(browser_id)
            .ok_or_else(|| "Browser tab not found".to_owned())?;
        if tab.width == width && tab.height == height && tab.dpr == dpr {
            return Ok(());
        }
        let sid = tab.session_id.clone();
        // Scale the captured viewport while keeping page layout and input in CSS pixels.
        self.cdp_call(
            Some(&sid),
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": width,
                "height": height,
                "deviceScaleFactor": dpr,
                "mobile": false,
                "viewport": {
                    "x": 0,
                    "y": 0,
                    "width": width,
                    "height": height,
                    "scale": dpr,
                },
            }),
        )
        .await?;
        if let Some(tab) = self.tabs.get_mut(browser_id) {
            tab.width = width;
            tab.height = height;
            tab.dpr = dpr;
        }
        if self.screencast_browser_id.as_deref() == Some(browser_id) {
            self.set_screencast(None).await;
            self.set_screencast(Some(browser_id.to_owned())).await;
        }
        self.emit_tabs();
        Ok(())
    }

    /// Handles the events that have arrived so far.
    async fn handle_queued_events(&mut self) {
        for _ in 0..self.cdp_event_rx.len() {
            if let Ok(event) = self.cdp_event_rx.try_recv() {
                self.handle_cdp_event(event).await;
            }
        }
    }

    async fn handle_cdp_event(&mut self, event: CdpIncomingEvent) {
        match event.method.as_str() {
            "Target.targetCreated" => return self.adopt_opened_page(&event.params).await,
            "Target.targetDestroyed" => {
                let target = event.params.get("targetId").and_then(Value::as_str);
                let closed = self.tabs.values().find(|t| Some(t.target_id.as_str()) == target);
                if let Some(id) = closed.map(|t| t.browser_id.clone()) {
                    self.forget_tab(&id);
                }
                return;
            }
            _ => {}
        }
        let Some(sid) = event.session_id.as_deref() else {
            return;
        };
        let Some(browser_id) = self.session_to_browser.get(sid).cloned() else {
            return;
        };
        match event.method.as_str() {
            "Page.screencastFrame" => {
                let frame_session_id = event.params.get("sessionId").and_then(Value::as_i64);
                if let Some(ack_id) = frame_session_id {
                    let sid_owned = sid.to_owned();
                    let _ = self
                        .cdp_call(
                            Some(&sid_owned),
                            "Page.screencastFrameAck",
                            json!({ "sessionId": ack_id }),
                        )
                        .await;
                }
                if let Some(b64) = event.params.get("data").and_then(Value::as_str)
                    && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64)
                    && let Ok(img) = image::load_from_memory(&bytes)
                {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    self.emit(BrowserEvent::Frame(BrowserFrame {
                        browser_id,
                        width: w as usize,
                        height: h as usize,
                        rgba: rgba.into_raw(),
                    }));
                }
            }
            "Page.frameNavigated" => {
                if event.params.pointer("/frame/parentId").is_none()
                    && let Some(url) = event.params.pointer("/frame/url").and_then(Value::as_str)
                    && let Some(tab) = self.tabs.get_mut(&browser_id)
                {
                    // The refs stay: this may come after a snapshot of the new page, and the
                    // page itself refuses refs of the one before.
                    tab.url = url.to_owned();
                    // Chromium's own page about a failure names the address it could not reach.
                    if event.params.pointer("/frame/unreachableUrl").is_none() {
                        tab.error = None;
                    }
                    self.emit_tabs();
                }
            }
            NAVIGATION_FAILED => {
                if let Some(tab) = self.tabs.get_mut(&browser_id) {
                    tab.error = event.params.as_str().map(ToOwned::to_owned);
                    self.emit_tabs();
                }
            }
            "Page.frameStartedLoading" => {
                if let Some(tab) = self.tabs.get_mut(&browser_id) {
                    tab.is_loading = true;
                    self.emit_tabs();
                }
            }
            "Page.loadEventFired" | "Page.frameStoppedLoading" => {
                if let Some(tab) = self.tabs.get_mut(&browser_id) {
                    tab.is_loading = false;
                }
                self.refresh_tab_metadata(&browser_id).await;
                self.emit_tabs();
            }
            "Page.javascriptDialogOpening" => {
                let dtype = event
                    .params
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("alert")
                    .to_owned();
                let message = event
                    .params
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let default_value = event
                    .params
                    .get("defaultPrompt")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let accept = accepts_dialog(&dtype);
                if let Some(tab) = self.tabs.get_mut(&browser_id) {
                    if tab.dialogs.len() >= MAX_DIALOG_EVENTS {
                        tab.dialogs.pop_front();
                    }
                    tab.dialogs.push_back(DialogEvent {
                        dialog_type: dtype,
                        message,
                        default_value,
                        action: if accept { "accepted" } else { "dismissed" }.to_owned(),
                        timestamp: now_millis_f64(),
                    });
                }
            }
            "Runtime.consoleAPICalled" => {
                let level = event
                    .params
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("log")
                    .to_owned();
                let message = event
                    .params
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|args| {
                        args.iter()
                            .map(|arg| {
                                if let Some(s) = arg.get("value").and_then(Value::as_str) {
                                    s.to_owned()
                                } else if let Some(v) = arg.get("value") {
                                    v.to_string()
                                } else if let Some(d) =
                                    arg.get("description").and_then(Value::as_str)
                                {
                                    d.to_owned()
                                } else {
                                    arg.get("type")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let source = event
                    .params
                    .pointer("/stackTrace/callFrames/0/url")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let line = event
                    .params
                    .pointer("/stackTrace/callFrames/0/lineNumber")
                    .and_then(Value::as_i64);
                if let Some(tab) = self.tabs.get_mut(&browser_id) {
                    if tab.console.len() >= MAX_CONSOLE_LOGS {
                        tab.console.pop_front();
                    }
                    tab.console.push_back(ConsoleEntry {
                        level,
                        message,
                        source,
                        line,
                        timestamp: now_millis_f64(),
                    });
                }
            }
            "Log.entryAdded" => {
                if let Some(entry) = event.params.get("entry")
                    && let Some(tab) = self.tabs.get_mut(&browser_id)
                {
                    if tab.console.len() >= MAX_CONSOLE_LOGS {
                        tab.console.pop_front();
                    }
                    tab.console.push_back(ConsoleEntry {
                        level: entry
                            .get("level")
                            .and_then(Value::as_str)
                            .unwrap_or("info")
                            .to_owned(),
                        message: entry
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        source: entry
                            .get("url")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        line: entry.get("lineNumber").and_then(Value::as_i64),
                        timestamp: now_millis_f64(),
                    });
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Paseo MCP Browser Automation execution (all 22 commands)
    // -----------------------------------------------------------------------

    async fn execute_automation(
        &mut self,
        request: Value,
        fallback_workspace_id: Option<String>,
    ) -> Value {
        let request_id = request
            .get("requestId")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let workspace_id = request
            .get("workspaceId")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let cwd = request
            .get("cwd")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let Some(cmd_obj) = request.get("command") else {
            return error_payload(
                &request_id,
                "browser_unknown_error",
                "Missing browser command",
                false,
                Vec::new(),
            );
        };
        let command_name = cmd_obj
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("");
        let args = cmd_obj.get("args").cloned().unwrap_or_else(|| json!({}));

        match command_name {
            "list_tabs" => {
                let tabs: Vec<Value> = self
                    .tab_order
                    .iter()
                    .filter_map(|id| self.tabs.get(id))
                    .filter(|tab| {
                        workspace_id
                            .as_deref()
                            .is_none_or(|ws| tab.workspace_id == ws || tab.workspace_id.is_empty())
                    })
                    .map(|tab| {
                        let mut item = json!({
                            "browserId": tab.browser_id,
                            "url": tab.url,
                            "title": tab.title,
                            "isActive": self.active_browser_id.as_deref() == Some(tab.browser_id.as_str()),
                            "isLoading": tab.is_loading,
                            "canGoBack": tab.can_go_back,
                            "canGoForward": tab.can_go_forward,
                        });
                        if !tab.workspace_id.is_empty() {
                            item["workspaceId"] = json!(tab.workspace_id);
                        }
                        item
                    })
                    .collect();
                ok_payload(
                    &request_id,
                    json!({ "command": "list_tabs", "tabs": tabs }),
                    Vec::new(),
                )
            }
            "new_tab" => {
                let ws = workspace_id
                    .or(fallback_workspace_id)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "default".to_owned());
                let url = args
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("about:blank")
                    .to_owned();
                match self.open_tab(ws.clone(), url.clone(), false).await {
                    Ok(browser_id) => {
                        self.handle_queued_events().await;
                        let actual_url = self
                            .tabs
                            .get(&browser_id)
                            .map(|t| t.url.clone())
                            .filter(|u| !u.is_empty())
                            .unwrap_or(url);
                        let dialogs = self
                            .tabs
                            .get_mut(&browser_id)
                            .map(BrowserTab::take_dialogs)
                            .unwrap_or_default();
                        ok_payload(
                            &request_id,
                            json!({
                                "command": "new_tab",
                                "browserId": browser_id,
                                "workspaceId": ws,
                                "url": actual_url,
                            }),
                            dialogs,
                        )
                    }
                    Err(err) => error_payload(
                        &request_id,
                        "browser_unknown_error",
                        &err,
                        false,
                        Vec::new(),
                    ),
                }
            }
            _ => {
                let Some(browser_id) = args
                    .get("browserId")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                else {
                    return error_payload(
                        &request_id,
                        "browser_tab_not_found",
                        "Missing browserId",
                        false,
                        Vec::new(),
                    );
                };
                if !self.tabs.contains_key(&browser_id) {
                    return error_payload(
                        &request_id,
                        "browser_tab_not_found",
                        "Browser tab not found in tpui.",
                        false,
                        Vec::new(),
                    );
                }
                if let Some(tab) = self.tabs.get_mut(&browser_id) {
                    tab.agent_driven = true;
                }
                let result = self
                    .execute_tab_command(command_name, &browser_id, &args, cwd.as_deref())
                    .await;
                // Dialogs the command opened belong in its own answer.
                self.handle_queued_events().await;
                let dialogs = self
                    .tabs
                    .get_mut(&browser_id)
                    .map(BrowserTab::take_dialogs)
                    .unwrap_or_default();
                match result {
                    Ok(val) => ok_payload(&request_id, val, dialogs),
                    Err((code, msg, retryable)) => {
                        error_payload(&request_id, code, &msg, retryable, dialogs)
                    }
                }
            }
        }
    }

    async fn execute_tab_command(
        &mut self,
        command: &str,
        browser_id: &str,
        args: &Value,
        cwd: Option<&str>,
    ) -> Result<Value, (&'static str, String, bool)> {
        let sid = self
            .tabs
            .get(browser_id)
            .map(|t| t.session_id.clone())
            .ok_or(("browser_tab_not_found", "Browser tab not found".into(), false))?;

        match command {
            "snapshot" => {
                self.refresh_tab_metadata(browser_id).await;
                let eval = self
                    .cdp_call(
                        Some(&sid),
                        "Runtime.evaluate",
                        json!({ "expression": ARIA_SNAPSHOT_SCRIPT, "returnByValue": true }),
                    )
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                let raw = eval
                    .pointer("/result/value")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                let parsed: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
                let (rendered, truncated, stats, refs_map) = format_aria_snapshot(&parsed);
                let (url, title, ws_id) = {
                    let tab = self
                        .tabs
                        .get_mut(browser_id)
                        .ok_or(("browser_tab_closed", "Browser tab closed".into(), false))?;
                    tab.refs = refs_map;
                    (tab.url.clone(), tab.title.clone(), tab.workspace_id.clone())
                };
                let mut res = json!({
                    "command": "snapshot",
                    "browserId": browser_id,
                    "url": url,
                    "title": title,
                    "format": "aria-yaml",
                    "snapshot": rendered,
                    "truncated": truncated,
                    "stats": stats,
                });
                if !ws_id.is_empty() {
                    res["workspaceId"] = json!(ws_id);
                }
                Ok(res)
            }
            "click" => {
                let ref_id = args.get("ref").and_then(Value::as_str).unwrap_or("");
                let button = args.get("button").and_then(Value::as_str).unwrap_or("left");
                let double_click = args
                    .get("doubleClick")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let modifiers = parse_modifier_mask(args.get("modifiers"));
                let (x, y) = self.resolve_ref_center(browser_id, ref_id).await?;
                self.dispatch_cdp_mouse(
                    &sid, "mouseMoved", x, y, "none", 0, modifiers, 0.0, 0.0,
                )
                .await?;
                self.dispatch_cdp_mouse(
                    &sid, "mousePressed", x, y, button, 1, modifiers, 0.0, 0.0,
                )
                .await?;
                self.dispatch_cdp_mouse(
                    &sid, "mouseReleased", x, y, button, 1, modifiers, 0.0, 0.0,
                )
                .await?;
                if double_click {
                    self.dispatch_cdp_mouse(
                        &sid, "mousePressed", x, y, button, 2, modifiers, 0.0, 0.0,
                    )
                    .await?;
                    self.dispatch_cdp_mouse(
                        &sid, "mouseReleased", x, y, button, 2, modifiers, 0.0, 0.0,
                    )
                    .await?;
                }
                Ok(json!({
                    "command": "click",
                    "browserId": browser_id,
                    "ref": ref_id,
                    "x": x,
                    "y": y,
                }))
            }
            "hover" => {
                let ref_id = args.get("ref").and_then(Value::as_str).unwrap_or("");
                let (x, y) = self.resolve_ref_center(browser_id, ref_id).await?;
                self.dispatch_cdp_mouse(&sid, "mouseMoved", x, y, "none", 0, 0, 0.0, 0.0)
                    .await?;
                Ok(json!({
                    "command": "hover",
                    "browserId": browser_id,
                    "ref": ref_id,
                    "x": x,
                    "y": y,
                }))
            }
            "drag" => {
                let src_ref = args.get("sourceRef").and_then(Value::as_str).unwrap_or("");
                let dst_ref = args.get("targetRef").and_then(Value::as_str).unwrap_or("");
                let (sx, sy) = self.resolve_ref_center(browser_id, src_ref).await?;
                let (tx, ty) = self.resolve_ref_center(browser_id, dst_ref).await?;
                self.dispatch_cdp_mouse(&sid, "mouseMoved", sx, sy, "none", 0, 0, 0.0, 0.0)
                    .await?;
                self.dispatch_cdp_mouse(&sid, "mousePressed", sx, sy, "left", 1, 0, 0.0, 0.0)
                    .await?;
                for step in 1..=5 {
                    let frac = f64::from(step) / 5.0;
                    let mx = sx + (tx - sx) * frac;
                    let my = sy + (ty - sy) * frac;
                    self.dispatch_cdp_mouse(&sid, "mouseMoved", mx, my, "left", 0, 0, 0.0, 0.0)
                        .await?;
                }
                self.dispatch_cdp_mouse(&sid, "mouseReleased", tx, ty, "left", 1, 0, 0.0, 0.0)
                    .await?;
                Ok(json!({
                    "command": "drag",
                    "browserId": browser_id,
                    "sourceRef": src_ref,
                    "targetRef": dst_ref,
                    "sourceX": sx,
                    "sourceY": sy,
                    "targetX": tx,
                    "targetY": ty,
                }))
            }
            "fill" => {
                let ref_id = args.get("ref").and_then(Value::as_str).unwrap_or("");
                let value = args.get("value").and_then(Value::as_str).unwrap_or("");
                let fp = self.lookup_ref_fingerprint(browser_id, ref_id)?;
                let script = build_fill_script(ref_id, &fp, value);
                self.eval_ref_action(&sid, &script).await?;
                Ok(json!({
                    "command": "fill",
                    "browserId": browser_id,
                    "ref": ref_id,
                }))
            }
            "select" => {
                let ref_id = args.get("ref").and_then(Value::as_str).unwrap_or("");
                let value = args.get("value").and_then(Value::as_str).unwrap_or("");
                let fp = self.lookup_ref_fingerprint(browser_id, ref_id)?;
                let script = build_select_script(ref_id, &fp, value);
                self.eval_ref_action(&sid, &script).await?;
                Ok(json!({
                    "command": "select",
                    "browserId": browser_id,
                    "ref": ref_id,
                    "value": value,
                }))
            }
            "type" => {
                let ref_id = args.get("ref").and_then(Value::as_str);
                let text = args.get("text").and_then(Value::as_str).unwrap_or("");
                let mut coords = None;
                if let Some(r) = ref_id {
                    let (x, y) = self.resolve_ref_center(browser_id, r).await?;
                    self.dispatch_cdp_mouse(&sid, "mousePressed", x, y, "left", 1, 0, 0.0, 0.0)
                        .await?;
                    self.dispatch_cdp_mouse(&sid, "mouseReleased", x, y, "left", 1, 0, 0.0, 0.0)
                        .await?;
                    coords = Some((x, y));
                }
                self.cdp_call(Some(&sid), "Input.insertText", json!({ "text": text }))
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                let mut res = json!({ "command": "type", "browserId": browser_id });
                if let Some(r) = ref_id {
                    res["ref"] = json!(r);
                }
                if let Some((x, y)) = coords {
                    res["x"] = json!(x);
                    res["y"] = json!(y);
                }
                Ok(res)
            }
            "keypress" => {
                let ref_id = args.get("ref").and_then(Value::as_str);
                let key_spec = args.get("key").and_then(Value::as_str).unwrap_or("");
                let mut coords = None;
                if let Some(r) = ref_id {
                    let (x, y) = self.resolve_ref_center(browser_id, r).await?;
                    self.dispatch_cdp_mouse(&sid, "mousePressed", x, y, "left", 1, 0, 0.0, 0.0)
                        .await?;
                    self.dispatch_cdp_mouse(&sid, "mouseReleased", x, y, "left", 1, 0, 0.0, 0.0)
                        .await?;
                    coords = Some((x, y));
                }
                let parsed = parse_key_spec(key_spec);
                self.dispatch_cdp_key(
                    &sid,
                    "rawKeyDown",
                    &parsed.key,
                    &parsed.code,
                    parsed.key_code,
                    parsed.text.as_deref(),
                    parsed.modifiers,
                )
                .await?;
                if let Some(ref txt) = parsed.text
                    && (parsed.modifiers & (2 | 4)) == 0
                {
                    self.dispatch_cdp_key(
                        &sid,
                        "char",
                        &parsed.key,
                        &parsed.code,
                        parsed.key_code,
                        Some(txt.as_str()),
                        parsed.modifiers,
                    )
                    .await?;
                }
                self.dispatch_cdp_key(
                    &sid,
                    "keyUp",
                    &parsed.key,
                    &parsed.code,
                    parsed.key_code,
                    None,
                    parsed.modifiers,
                )
                .await?;
                let mut res = json!({
                    "command": "keypress",
                    "browserId": browser_id,
                    "key": key_spec,
                });
                if let Some(r) = ref_id {
                    res["ref"] = json!(r);
                }
                if let Some((x, y)) = coords {
                    res["x"] = json!(x);
                    res["y"] = json!(y);
                }
                Ok(res)
            }
            "wait" => {
                let text = args.get("text").and_then(Value::as_str);
                let url_pattern = args.get("url").and_then(Value::as_str);
                let timeout_ms = args
                    .get("timeoutMs")
                    .and_then(Value::as_u64)
                    .unwrap_or(10_000)
                    .clamp(100, 30_000);
                let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
                loop {
                    if let Some(needle) = text {
                        let expr = format!(
                            "(document.body?.innerText || document.documentElement?.textContent || '').includes({})",
                            serde_json::to_string(needle).unwrap_or_else(|_| "\"\"".into())
                        );
                        if let Ok(eval) = self
                            .cdp_call(
                                Some(&sid),
                                "Runtime.evaluate",
                                json!({ "expression": expr, "returnByValue": true }),
                            )
                            .await
                            && eval.pointer("/result/value") == Some(&Value::Bool(true))
                        {
                            return Ok(json!({
                                "command": "wait",
                                "browserId": browser_id,
                                "matched": "text",
                            }));
                        }
                    } else if let Some(needle) = url_pattern {
                        let expr = format!(
                            "window.location.href.includes({})",
                            serde_json::to_string(needle).unwrap_or_else(|_| "\"\"".into())
                        );
                        if let Ok(eval) = self
                            .cdp_call(
                                Some(&sid),
                                "Runtime.evaluate",
                                json!({ "expression": expr, "returnByValue": true }),
                            )
                            .await
                            && eval.pointer("/result/value") == Some(&Value::Bool(true))
                        {
                            return Ok(json!({
                                "command": "wait",
                                "browserId": browser_id,
                                "matched": "url",
                            }));
                        }
                    } else {
                        return Err((
                            "browser_unknown_error",
                            "browser_wait requires text or url".into(),
                            false,
                        ));
                    }
                    if self.is_closing(browser_id) {
                        return Err(("browser_tab_closed", "Browser tab closed".into(), false));
                    }
                    if tokio::time::Instant::now() >= deadline {
                        return Err((
                            "browser_timeout",
                            format!("Timed out after {timeout_ms}ms waiting for condition."),
                            true,
                        ));
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            "navigate" => {
                let url = args.get("url").and_then(Value::as_str).unwrap_or("");
                let final_url = self
                    .navigate_tab(browser_id, url)
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                Ok(json!({
                    "command": "navigate",
                    "browserId": browser_id,
                    "url": final_url,
                }))
            }
            "back" => {
                self.navigate_history(browser_id, -1)
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                Ok(json!({ "command": "back", "browserId": browser_id }))
            }
            "forward" => {
                self.navigate_history(browser_id, 1)
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                Ok(json!({ "command": "forward", "browserId": browser_id }))
            }
            "reload" => {
                self.reload_tab(browser_id)
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                Ok(json!({ "command": "reload", "browserId": browser_id }))
            }
            "screenshot" => {
                let full_page = args
                    .get("fullPage")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let res = self
                    .cdp_call(
                        Some(&sid),
                        "Page.captureScreenshot",
                        json!({
                            "format": "png",
                            "captureBeyondViewport": full_page,
                            "fromSurface": true,
                        }),
                    )
                    .await
                    .map_err(|e| ("screenshot_no_frame", e, true))?;
                let data_b64 = res
                    .get("data")
                    .and_then(Value::as_str)
                    .ok_or(("screenshot_no_frame", "Screenshot returned no image".into(), true))?;
                let (width, height) = png_dimensions_from_b64(data_b64).unwrap_or_else(|| {
                    self.tabs
                        .get(browser_id)
                        .map(|t| (t.width, t.height))
                        .unwrap_or((DEFAULT_VIEWPORT_WIDTH, DEFAULT_VIEWPORT_HEIGHT))
                });
                Ok(json!({
                    "command": "screenshot",
                    "browserId": browser_id,
                    "mimeType": "image/png",
                    "dataBase64": data_b64,
                    "width": width,
                    "height": height,
                }))
            }
            "upload" => {
                let ref_id = args.get("ref").and_then(Value::as_str).unwrap_or("");
                let raw_paths: Vec<String> = args
                    .get("filePaths")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let resolved_paths = resolve_upload_paths(&raw_paths, cwd)
                    .map_err(|e| ("browser_denied", e, false))?;
                let fp = self.lookup_ref_fingerprint(browser_id, ref_id)?;
                let expr = format!(
                    "(() => {{ const r = window.__PASEO_BROWSER_AUTOMATION__?.resolve({}, {}); return r?.ok ? r.element : null; }})()",
                    serde_json::to_string(ref_id).unwrap_or_else(|_| "\"\"".into()),
                    fp,
                );
                let eval = self
                    .cdp_call(
                        Some(&sid),
                        "Runtime.evaluate",
                        json!({ "expression": expr, "returnByValue": false }),
                    )
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                let object_id = eval
                    .pointer("/result/objectId")
                    .and_then(Value::as_str)
                    .ok_or((
                        "browser_stale_ref",
                        format!("Upload ref {ref_id} is stale; call browser_snapshot again."),
                        false,
                    ))?;
                let described = self
                    .cdp_call(
                        Some(&sid),
                        "DOM.describeNode",
                        json!({ "objectId": object_id }),
                    )
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                let backend_node_id = described
                    .pointer("/node/backendNodeId")
                    .and_then(Value::as_i64)
                    .ok_or(("browser_unknown_error", "Could not describe upload node".into(), false))?;
                self.cdp_call(
                    Some(&sid),
                    "DOM.setFileInputFiles",
                    json!({ "backendNodeId": backend_node_id, "files": resolved_paths }),
                )
                .await
                .map_err(|e| ("browser_unknown_error", e, false))?;
                Ok(json!({
                    "command": "upload",
                    "browserId": browser_id,
                    "ref": ref_id,
                    "filePaths": resolved_paths,
                }))
            }
            "logs" => {
                let max_entries = args
                    .get("maxEntries")
                    .and_then(Value::as_u64)
                    .unwrap_or(50)
                    .clamp(1, 200) as usize;
                let console: Vec<Value> = self
                    .tabs
                    .get(browser_id)
                    .map(|tab| {
                        let start = tab.console.len().saturating_sub(max_entries);
                        tab.console
                            .iter()
                            .skip(start)
                            .map(|entry| {
                                let mut v = json!({
                                    "level": entry.level,
                                    "message": entry.message,
                                    "timestamp": entry.timestamp,
                                });
                                if let Some(ref src) = entry.source {
                                    v["source"] = json!(src);
                                }
                                if let Some(line) = entry.line {
                                    v["line"] = json!(line);
                                }
                                v
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let net_script = format!(
                    "JSON.stringify(performance.getEntriesByType('resource').slice(-{max_entries}).map(e => ({{ url: e.name, type: e.initiatorType || undefined, startTime: e.startTime, duration: e.duration, transferSize: typeof e.transferSize === 'number' ? e.transferSize : undefined }})))"
                );
                let network: Vec<Value> = self
                    .cdp_call(
                        Some(&sid),
                        "Runtime.evaluate",
                        json!({ "expression": net_script, "returnByValue": true }),
                    )
                    .await
                    .ok()
                    .and_then(|v| v.pointer("/result/value").and_then(Value::as_str).map(ToOwned::to_owned))
                    .and_then(|raw| serde_json::from_str::<Vec<Value>>(&raw).ok())
                    .unwrap_or_default();
                Ok(json!({
                    "command": "logs",
                    "browserId": browser_id,
                    "console": console,
                    "network": network,
                }))
            }
            "evaluate" => {
                let function_src = args.get("function").and_then(Value::as_str).unwrap_or("");
                let ref_id = args.get("ref").and_then(Value::as_str);
                let script = if let Some(r) = ref_id {
                    let fp = self.lookup_ref_fingerprint(browser_id, r)?;
                    format!(
                        "(async () => {{ try {{ const res = window.__PASEO_BROWSER_AUTOMATION__?.resolve({}, {}); if (!res || !res.ok) return JSON.stringify({{ staleRef: true }}); const fn = ({}); const out = await fn(res.element); const json = JSON.stringify(out === undefined ? null : out); return JSON.stringify({{ ok: true, resultJson: json ?? 'null' }}); }} catch (e) {{ return JSON.stringify({{ error: String(e && e.message ? e.message : e) }}); }} }})()",
                        serde_json::to_string(r).unwrap_or_else(|_| "\"\"".into()),
                        fp,
                        function_src,
                    )
                } else {
                    format!(
                        "(async () => {{ try {{ const fn = ({}); const out = typeof fn === 'function' ? await fn() : await fn; const json = JSON.stringify(out === undefined ? null : out); return JSON.stringify({{ ok: true, resultJson: json ?? 'null' }}); }} catch (e) {{ return JSON.stringify({{ error: String(e && e.message ? e.message : e) }}); }} }})()",
                        function_src,
                    )
                };
                let eval = self
                    .cdp_call(
                        Some(&sid),
                        "Runtime.evaluate",
                        json!({
                            "expression": script,
                            "returnByValue": true,
                            "awaitPromise": true,
                        }),
                    )
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                if let Some(exc) = eval.get("exceptionDetails") {
                    let msg = exc
                        .pointer("/exception/description")
                        .or_else(|| exc.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or("Evaluation threw an exception")
                        .to_owned();
                    return Err(("browser_unknown_error", msg, false));
                }
                let raw = eval
                    .pointer("/result/value")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                let parsed: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
                if parsed.get("staleRef") == Some(&Value::Bool(true)) {
                    return Err((
                        "browser_stale_ref",
                        "Element ref is stale; call browser_snapshot again.".into(),
                        false,
                    ));
                }
                if let Some(err) = parsed.get("error").and_then(Value::as_str) {
                    return Err(("browser_unknown_error", err.to_owned(), false));
                }
                let raw_json = parsed
                    .get("resultJson")
                    .and_then(Value::as_str)
                    .unwrap_or("null");
                let (result_json, truncated) = if raw_json.len() > MAX_EVALUATE_RESULT_LEN {
                    let preview: String = raw_json.chars().take(MAX_EVALUATE_PREVIEW_LEN).collect();
                    (serde_json::to_string(&preview).unwrap_or_else(|_| "\"\"".into()), true)
                } else {
                    (raw_json.to_owned(), false)
                };
                Ok(json!({
                    "command": "evaluate",
                    "browserId": browser_id,
                    "resultJson": result_json,
                    "truncated": truncated,
                }))
            }
            "scroll" => {
                let ref_id = args.get("ref").and_then(Value::as_str);
                let delta_x = args.get("deltaX").and_then(Value::as_f64).unwrap_or(0.0);
                let delta_y = args.get("deltaY").and_then(Value::as_f64).unwrap_or(0.0);
                let (x, y) = if let Some(r) = ref_id {
                    self.resolve_ref_center(browser_id, r).await?
                } else {
                    let tab = self.tabs.get(browser_id).unwrap();
                    (f64::from(tab.width) * 0.5, f64::from(tab.height) * 0.5)
                };
                self.dispatch_cdp_mouse(&sid, "mouseWheel", x, y, "none", 0, 0, delta_x, delta_y)
                    .await?;
                let mut res = json!({
                    "command": "scroll",
                    "browserId": browser_id,
                    "deltaX": delta_x,
                    "deltaY": delta_y,
                    "x": x,
                    "y": y,
                });
                if let Some(r) = ref_id {
                    res["ref"] = json!(r);
                }
                Ok(res)
            }
            "resize" => {
                let width = args
                    .get("width")
                    .and_then(Value::as_u64)
                    .unwrap_or(u64::from(DEFAULT_VIEWPORT_WIDTH)) as u32;
                let height = args
                    .get("height")
                    .and_then(Value::as_u64)
                    .unwrap_or(u64::from(DEFAULT_VIEWPORT_HEIGHT)) as u32;
                self.resize_tab(browser_id, width, height, 1.0)
                    .await
                    .map_err(|e| ("browser_unknown_error", e, false))?;
                Ok(json!({
                    "command": "resize",
                    "browserId": browser_id,
                    "width": width,
                    "height": height,
                }))
            }
            "close_tab" => {
                self.close_tab(browser_id)
                    .await
                    .map_err(|e| ("browser_tab_not_found", e, false))?;
                Ok(json!({ "command": "close_tab", "browserId": browser_id }))
            }
            other => Err((
                "browser_unsupported",
                format!("Unsupported browser command: {other}"),
                false,
            )),
        }
    }

    fn lookup_ref_fingerprint(
        &self,
        browser_id: &str,
        ref_id: &str,
    ) -> Result<Value, (&'static str, String, bool)> {
        self.tabs
            .get(browser_id)
            .and_then(|t| t.refs.get(ref_id))
            .cloned()
            .ok_or((
                "browser_stale_ref",
                format!("Unknown or stale element ref {ref_id}; call browser_snapshot first."),
                false,
            ))
    }

    async fn resolve_ref_center(
        &mut self,
        browser_id: &str,
        ref_id: &str,
    ) -> Result<(f64, f64), (&'static str, String, bool)> {
        let fp = self.lookup_ref_fingerprint(browser_id, ref_id)?;
        let sid = self
            .tabs
            .get(browser_id)
            .map(|t| t.session_id.clone())
            .ok_or(("browser_tab_not_found", "Browser tab not found".into(), false))?;
        let script = format!(
            "(() => {{ const r = window.__PASEO_BROWSER_AUTOMATION__?.resolve({}, {}); if (!r || !r.ok) return JSON.stringify({{ ok: false }}); const el = r.element; el.scrollIntoView?.({{ block: 'center', inline: 'center' }}); const rect = el.getBoundingClientRect(); if (rect.width <= 0 || rect.height <= 0) return JSON.stringify({{ ok: false }}); return JSON.stringify({{ ok: true, x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }}); }})()",
            serde_json::to_string(ref_id).unwrap_or_else(|_| "\"\"".into()),
            fp,
        );
        let eval = self
            .cdp_call(
                Some(&sid),
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true }),
            )
            .await
            .map_err(|e| ("browser_unknown_error", e, false))?;
        let raw = eval
            .pointer("/result/value")
            .and_then(Value::as_str)
            .unwrap_or("{}");
        let parsed: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
        if parsed.get("ok") != Some(&Value::Bool(true)) {
            return Err((
                "browser_stale_ref",
                format!("Element ref {ref_id} is stale or not visible; call browser_snapshot again."),
                false,
            ));
        }
        let x = parsed.get("x").and_then(Value::as_f64).unwrap_or(0.0);
        let y = parsed.get("y").and_then(Value::as_f64).unwrap_or(0.0);
        Ok((x, y))
    }

    async fn eval_ref_action(
        &mut self,
        sid: &str,
        script: &str,
    ) -> Result<(), (&'static str, String, bool)> {
        let eval = self
            .cdp_call(
                Some(sid),
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true }),
            )
            .await
            .map_err(|e| ("browser_unknown_error", e, false))?;
        let val = eval.pointer("/result/value");
        if val.and_then(|v| v.get("ok")) == Some(&Value::Bool(true)) {
            Ok(())
        } else {
            Err((
                "browser_stale_ref",
                "Element ref is stale; call browser_snapshot again.".into(),
                false,
            ))
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn dispatch_cdp_mouse(
        &mut self,
        sid: &str,
        event_type: &str,
        x: f64,
        y: f64,
        button: &str,
        click_count: u32,
        modifiers: u32,
        delta_x: f64,
        delta_y: f64,
    ) -> Result<(), (&'static str, String, bool)> {
        let mut params = json!({
            "type": event_type,
            "x": x,
            "y": y,
            "button": button,
            "clickCount": click_count,
            "modifiers": modifiers,
        });
        if event_type == "mouseWheel" {
            params["deltaX"] = json!(delta_x);
            params["deltaY"] = json!(delta_y);
        }
        self.cdp_call(Some(sid), "Input.dispatchMouseEvent", params)
            .await
            .map(|_| ())
            .map_err(|e| ("browser_unknown_error", e, false))
    }

    #[allow(clippy::too_many_arguments)]
    async fn dispatch_cdp_key(
        &mut self,
        sid: &str,
        event_type: &str,
        key: &str,
        code: &str,
        key_code: i32,
        text: Option<&str>,
        modifiers: u32,
    ) -> Result<(), (&'static str, String, bool)> {
        let mut params = json!({
            "type": event_type,
            "key": key,
            "code": code,
            "windowsVirtualKeyCode": key_code,
            "nativeVirtualKeyCode": key_code,
            "modifiers": modifiers,
        });
        if let Some(txt) = text {
            params["text"] = json!(txt);
            params["unmodifiedText"] = json!(txt);
        }
        self.cdp_call(Some(sid), "Input.dispatchKeyEvent", params)
            .await
            .map(|_| ())
            .map_err(|e| ("browser_unknown_error", e, false))
    }
}

async fn browser_engine_loop(
    mut cmd_rx: tokio_mpsc::UnboundedReceiver<BrowserCommand>,
    closing: watch::Sender<HashSet<String>>,
    event_tx: Sender<BrowserEvent>,
    egui_ctx: egui::Context,
    profile_override: Option<PathBuf>,
) {
    let (cdp_event_tx, cdp_event_rx) = tokio_mpsc::unbounded_channel();
    let mut engine = Engine {
        cdp: None,
        profile_override,
        cdp_event_tx,
        cdp_event_rx,
        tabs: HashMap::new(),
        tab_order: Vec::new(),
        session_to_browser: HashMap::new(),
        closing,
        active_browser_id: None,
        screencast_browser_id: None,
        last_error: None,
        event_tx,
        egui_ctx,
    };
    engine.emit_status();

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break; };
                match cmd {
                    BrowserCommand::Shutdown => break,
                    BrowserCommand::EnsureStarted => {
                        let _ = engine.ensure_cdp().await;
                    }
                    BrowserCommand::OpenTab { workspace_id, url, activate } => {
                        let failure = engine.open_tab(workspace_id, url, activate).await.err();
                        if engine.last_error != failure {
                            engine.last_error = failure;
                            engine.emit_status();
                        }
                    }
                    BrowserCommand::CloseTab { browser_id } => {
                        let _ = engine.close_tab(&browser_id).await;
                    }
                    BrowserCommand::SelectTab { browser_id } => {
                        if engine.tabs.contains_key(&browser_id) {
                            engine.active_browser_id = Some(browser_id.clone());
                            engine.set_screencast(Some(browser_id)).await;
                            engine.emit_tabs();
                        }
                    }
                    BrowserCommand::Navigate { browser_id, url } => {
                        let _ = engine.navigate_tab(&browser_id, &url).await;
                    }
                    BrowserCommand::Back { browser_id } => {
                        let _ = engine.navigate_history(&browser_id, -1).await;
                    }
                    BrowserCommand::Forward { browser_id } => {
                        let _ = engine.navigate_history(&browser_id, 1).await;
                    }
                    BrowserCommand::Reload { browser_id } => {
                        let _ = engine.reload_tab(&browser_id).await;
                    }
                    BrowserCommand::Resize { browser_id, width, height, dpr } => {
                        let _ = engine.resize_tab(&browser_id, width, height, dpr).await;
                    }
                    BrowserCommand::SetScreencast { browser_id } => {
                        engine.set_screencast(browser_id).await;
                    }
                    BrowserCommand::Mouse { browser_id, kind, x, y, button, clicks, modifiers, delta_x, delta_y } => {
                        if let Some(tab) = engine.tabs.get_mut(&browser_id) {
                            if kind == BrowserMouseKind::Pressed {
                                tab.agent_driven = false;
                            }
                            let sid = tab.session_id.clone();
                            let event_type = match kind {
                                BrowserMouseKind::Moved => "mouseMoved",
                                BrowserMouseKind::Pressed => "mousePressed",
                                BrowserMouseKind::Released => "mouseReleased",
                                BrowserMouseKind::Wheel => "mouseWheel",
                            };
                            let _ = engine
                                .dispatch_cdp_mouse(&sid, event_type, x, y, button.as_cdp(), clicks, modifiers, delta_x, delta_y)
                                .await;
                        }
                    }
                    BrowserCommand::Key { browser_id, kind, key, code, key_code, text, modifiers } => {
                        if let Some(tab) = engine.tabs.get_mut(&browser_id) {
                            tab.agent_driven = false;
                            let sid = tab.session_id.clone();
                            let event_type = match kind {
                                BrowserKeyKind::Down => "rawKeyDown",
                                BrowserKeyKind::Up => "keyUp",
                            };
                            let _ = engine
                                .dispatch_cdp_key(&sid, event_type, &key, &code, key_code, text.as_deref(), modifiers)
                                .await;
                            if kind == BrowserKeyKind::Down
                                && let Some(ref txt) = text
                                && (modifiers & (2 | 4)) == 0
                            {
                                let _ = engine
                                    .dispatch_cdp_key(&sid, "char", &key, &code, key_code, Some(txt.as_str()), modifiers)
                                    .await;
                            }
                        }
                    }
                    BrowserCommand::InsertText { browser_id, text } => {
                        if let Some(sid) = engine.tabs.get(&browser_id).map(|t| t.session_id.clone()) {
                            let _ = engine.cdp_call(Some(&sid), "Input.insertText", json!({ "text": text })).await;
                        }
                    }
                    BrowserCommand::Automation { request, fallback_workspace_id, reply } => {
                        // What a page sent before the request, such as console messages, belongs in the answer.
                        engine.handle_queued_events().await;
                        let response = engine.execute_automation(request, fallback_workspace_id).await;
                        let _ = reply.send(response);
                    }
                }
            }
            maybe_cdp = engine.cdp_event_rx.recv() => {
                let Some(ev) = maybe_cdp else { continue; };
                engine.handle_cdp_event(ev).await;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Response builders, ARIA YAML renderer, scripts, and key mapping
// ---------------------------------------------------------------------------

fn ok_payload(request_id: &str, result: Value, dialogs: Vec<Value>) -> Value {
    let mut payload = json!({
        "requestId": request_id,
        "ok": true,
        "result": result,
    });
    if !dialogs.is_empty() {
        payload["dialogs"] = Value::Array(dialogs);
    }
    payload
}

fn error_payload(
    request_id: &str,
    code: &str,
    message: &str,
    retryable: bool,
    dialogs: Vec<Value>,
) -> Value {
    let mut payload = json!({
        "requestId": request_id,
        "ok": false,
        "error": {
            "code": code,
            "message": message,
            "retryable": retryable,
        },
    });
    if !dialogs.is_empty() {
        payload["dialogs"] = Value::Array(dialogs);
    }
    payload
}

fn parse_modifier_mask(modifiers: Option<&Value>) -> u32 {
    let mut mask = 0u32;
    if let Some(arr) = modifiers.and_then(Value::as_array) {
        for item in arr.iter().filter_map(Value::as_str) {
            match item {
                "Alt" => mask |= 1,
                "Control" => mask |= 2,
                "Meta" => mask |= 4,
                "Shift" => mask |= 8,
                _ => {}
            }
        }
    }
    mask
}

struct ParsedKey {
    key: String,
    code: String,
    key_code: i32,
    text: Option<String>,
    modifiers: u32,
}

fn parse_key_spec(spec: &str) -> ParsedKey {
    let mut modifiers = 0u32;
    let parts: Vec<&str> = spec.split('+').collect();
    let main = parts.last().copied().unwrap_or(spec);
    for part in &parts[..parts.len().saturating_sub(1)] {
        match part.to_ascii_lowercase().as_str() {
            "alt" => modifiers |= 1,
            "control" | "ctrl" => modifiers |= 2,
            "meta" | "cmd" | "command" => modifiers |= 4,
            "shift" => modifiers |= 8,
            _ => {}
        }
    }
    let (key, code, key_code, text) = match main {
        "Enter" | "Return" => ("Enter", "Enter", 13, Some("\r")),
        "Escape" | "Esc" => ("Escape", "Escape", 27, None),
        "Tab" => ("Tab", "Tab", 9, None),
        "Backspace" => ("Backspace", "Backspace", 8, None),
        "Delete" => ("Delete", "Delete", 46, None),
        "ArrowUp" => ("ArrowUp", "ArrowUp", 38, None),
        "ArrowDown" => ("ArrowDown", "ArrowDown", 40, None),
        "ArrowLeft" => ("ArrowLeft", "ArrowLeft", 37, None),
        "ArrowRight" => ("ArrowRight", "ArrowRight", 39, None),
        "Home" => ("Home", "Home", 36, None),
        "End" => ("End", "End", 35, None),
        "PageUp" => ("PageUp", "PageUp", 33, None),
        "PageDown" => ("PageDown", "PageDown", 34, None),
        "Space" | " " => (" ", "Space", 32, Some(" ")),
        other if other.chars().count() == 1 => {
            let ch = other.chars().next().unwrap();
            let kc = ch.to_ascii_uppercase() as i32;
            return ParsedKey {
                key: other.to_owned(),
                code: if ch.is_ascii_alphabetic() {
                    format!("Key{}", ch.to_ascii_uppercase())
                } else if ch.is_ascii_digit() {
                    format!("Digit{ch}")
                } else {
                    other.to_owned()
                },
                key_code: kc,
                text: Some(other.to_owned()),
                modifiers,
            };
        }
        other => {
            return ParsedKey {
                key: other.to_owned(),
                code: other.to_owned(),
                key_code: 0,
                text: None,
                modifiers,
            };
        }
    };
    ParsedKey {
        key: key.to_owned(),
        code: code.to_owned(),
        key_code,
        text: text.map(ToOwned::to_owned),
        modifiers,
    }
}

fn png_dimensions_from_b64(b64: &str) -> Option<(u32, u32)> {
    // Only the 24-byte PNG signature + IHDR width/height header is needed (32 base64 chars).
    let mut prefix = [0u8; 32];
    let mut len = 0usize;
    for &b in b64.as_bytes() {
        if !b.is_ascii_whitespace() {
            prefix[len] = b;
            len += 1;
            if len == 32 {
                break;
            }
        }
    }
    if len < 32 {
        return None;
    }
    let mut header = [0u8; 32];
    let decoded = base64::engine::general_purpose::STANDARD
        .decode_slice(prefix, &mut header)
        .ok()?;
    if decoded >= 24 && &header[0..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
        let h = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
        return Some((w, h));
    }
    None
}

fn resolve_upload_paths(file_paths: &[String], cwd: Option<&str>) -> Result<Vec<String>, String> {
    if file_paths.is_empty() {
        return Err("No filePaths provided".into());
    }
    let root = cwd
        .filter(|s| !s.trim().is_empty())
        .map(|s| std::fs::canonicalize(s).map_err(|e| format!("Invalid workspace directory: {e}")))
        .transpose()?;
    let mut resolved = Vec::with_capacity(file_paths.len());
    for raw in file_paths {
        let candidate = Path::new(raw);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else if let Some(ref base) = root {
            base.join(candidate)
        } else {
            return Err(format!("Relative upload path requires workspace cwd: {raw}"));
        };
        let canonical = std::fs::canonicalize(&joined)
            .map_err(|_| format!("Upload file not found: {raw}"))?;
        if !canonical.is_file() {
            return Err(format!("Upload path is not a file: {raw}"));
        }
        if let Some(ref base) = root
            && !canonical.starts_with(base)
        {
            return Err(format!("Upload path outside workspace: {raw}"));
        }
        resolved.push(canonical.to_string_lossy().into_owned());
    }
    Ok(resolved)
}

/// Renders the JSON output of `ARIA_SNAPSHOT_SCRIPT` into Paseo's `aria-yaml` format.
pub fn format_aria_snapshot(raw: &Value) -> (String, bool, Value, HashMap<String, Value>) {
    let mut refs = HashMap::new();
    if let Some(arr) = raw.get("refs").and_then(Value::as_array) {
        for item in arr {
            if let (Some(r), Some(fp)) = (
                item.get("ref").and_then(Value::as_str),
                item.get("fingerprint"),
            ) {
                refs.insert(r.to_owned(), fp.clone());
            }
        }
    }
    let marker_ok = raw.get("marker").and_then(Value::as_str) == Some(ARIA_SNAPSHOT_SCRIPT_MARKER);
    let mut lines = Vec::new();
    if marker_ok && let Some(root) = raw.get("root") {
        render_snapshot_node(root, 0, &mut lines);
    }
    let rendered = if lines.is_empty() {
        "- document".to_owned()
    } else {
        lines.join("\n")
    };
    let already_truncated = raw.get("truncated").and_then(Value::as_bool).unwrap_or(false);
    let (snapshot, truncated) = cap_rendered_snapshot(&rendered, already_truncated);
    let raw_stats = raw.get("stats");
    let node_count = raw_stats
        .and_then(|s| s.get("nodeCount"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let iframe_count = raw_stats
        .and_then(|s| s.get("iframeCount"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let max_depth = raw_stats
        .and_then(|s| s.get("maxDepth"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let stats = json!({
        "nodeCount": node_count,
        "refCount": refs.len(),
        "textLength": snapshot.len(),
        "iframeCount": iframe_count,
        "maxDepth": max_depth,
    });
    (snapshot, truncated, stats, refs)
}

fn render_snapshot_node(node: &Value, depth: usize, out: &mut Vec<String>) {
    let kind = node.get("kind").and_then(Value::as_str).unwrap_or("");
    let children = node.get("children").and_then(Value::as_array);
    if kind == "group" {
        if let Some(children) = children {
            for child in children {
                render_snapshot_node(child, depth, out);
            }
        }
        return;
    }
    let indent = "  ".repeat(depth);
    if kind == "text" {
        let text = node.get("text").and_then(Value::as_str).unwrap_or("");
        let quoted = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
        out.push(format!("{indent}- text: {quoted}"));
        return;
    }
    if kind != "role" {
        return;
    }
    let role = node.get("role").and_then(Value::as_str).unwrap_or("generic");
    let name = node.get("name").and_then(Value::as_str).unwrap_or("");
    let ref_id = node.get("ref").and_then(Value::as_str);
    let mut attrs: Vec<&str> = node
        .get("attributes")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let ref_attr = ref_id.map(|r| format!("ref={r}"));
    if let Some(ref ra) = ref_attr {
        attrs.push(ra.as_str());
    }
    let mut line = format!("{indent}- {role}");
    if !name.is_empty() {
        let quoted = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into());
        line.push(' ');
        line.push_str(&quoted);
    }
    if !attrs.is_empty() {
        line.push_str(" [");
        line.push_str(&attrs.join(" "));
        line.push(']');
    }
    out.push(line);
    if let Some(children) = children {
        for child in children {
            render_snapshot_node(child, depth + 1, out);
        }
    }
}

fn cap_rendered_snapshot(snapshot: &str, already_truncated: bool) -> (String, bool) {
    if snapshot.len() <= MAX_RENDERED_SNAPSHOT_LEN && !already_truncated {
        return (snapshot.to_owned(), false);
    }
    if snapshot.len() + 1 + TRUNCATION_MARKER.len() <= MAX_RENDERED_SNAPSHOT_LEN {
        return (format!("{snapshot}\n{TRUNCATION_MARKER}"), true);
    }
    let budget = MAX_RENDERED_SNAPSHOT_LEN.saturating_sub(TRUNCATION_MARKER.len() + 1);
    let mut end = budget.min(snapshot.len());
    while end > 0 && !snapshot.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &snapshot[..end];
    let trimmed = slice.rfind('\n').map_or(slice, |nl| &slice[..nl]);
    (format!("{trimmed}\n{TRUNCATION_MARKER}"), true)
}

fn build_fill_script(ref_id: &str, fingerprint: &Value, value: &str) -> String {
    let ref_json = serde_json::to_string(ref_id).unwrap_or_else(|_| "\"\"".into());
    let val_json = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(() => {{
  const resolved = window.__PASEO_BROWSER_AUTOMATION__?.resolve({ref_json}, {fingerprint}) ?? {{ ok: false, reason: 'stale_ref' }};
  if (!resolved.ok) return resolved;
  const element = resolved.element;
  element.scrollIntoView?.({{ block: 'center', inline: 'center' }});
  element.focus?.();
  const nextValue = {val_json};
  if ('value' in element) {{
    const view = element.ownerDocument.defaultView;
    let prototype = null;
    if (element.tagName === 'INPUT') prototype = view.HTMLInputElement.prototype;
    else if (element.tagName === 'TEXTAREA') prototype = view.HTMLTextAreaElement.prototype;
    if (prototype) Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, nextValue);
    else element.value = nextValue;
    element.dispatchEvent(new Event('input', {{ bubbles: true }}));
    element.dispatchEvent(new Event('change', {{ bubbles: true }}));
    return {{ ok: true }};
  }}
  element.textContent = nextValue;
  element.dispatchEvent(new InputEvent('input', {{ bubbles: true, inputType: 'insertText', data: nextValue }}));
  return {{ ok: true }};
}})()"#
    )
}

fn build_select_script(ref_id: &str, fingerprint: &Value, value: &str) -> String {
    let ref_json = serde_json::to_string(ref_id).unwrap_or_else(|_| "\"\"".into());
    let val_json = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(() => {{
  const resolved = window.__PASEO_BROWSER_AUTOMATION__?.resolve({ref_json}, {fingerprint}) ?? {{ ok: false, reason: 'stale_ref' }};
  if (!resolved.ok) return resolved;
  const element = resolved.element;
  element.scrollIntoView?.({{ block: 'center', inline: 'center' }});
  element.focus?.();
  const nextValue = {val_json};
  if ('value' in element) {{
    element.value = nextValue;
    element.dispatchEvent(new Event('input', {{ bubbles: true }}));
    element.dispatchEvent(new Event('change', {{ bubbles: true }}));
    return {{ ok: true }};
  }}
  return {{ ok: false, reason: 'stale_ref' }};
}})()"#
    )
}

const ARIA_SNAPSHOT_SCRIPT: &str = r#"(() => {
  const MARKER = "__PASEO_ARIA_SNAPSHOT__";
  const MAX_NODES = 1500;
  const MAX_REFS = 500;
  const MAX_TEXT_LENGTH = 80000;
  const ACTIONABLE_ROLES = new Set([
    'button','checkbox','combobox','link','menuitem','option','radio',
    'searchbox','slider','spinbutton','switch','tab','textbox','treeitem'
  ]);
  function normalizeText(v) {
    return String(v || '').replace(/[\u200b\u00ad]/g, '').replace(/[\r\n\s\t]+/g, ' ').trim();
  }
  function visibilityFor(el) {
    if (!(el instanceof Element)) return false;
    const s = window.getComputedStyle(el);
    if (s.display === 'none' || s.visibility === 'hidden' || Number(s.opacity) === 0) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0 ? 'box' : 'boxless';
  }
  function explicitRole(el) {
    const role = el.getAttribute('role');
    if (!role || role === 'presentation' || role === 'none') return null;
    return role.split(/\s+/)[0].toLowerCase();
  }
  function implicitRole(el) {
    const tag = el.tagName.toLowerCase();
    if (/^h[1-6]$/.test(tag)) return 'heading';
    if (tag === 'a' && el.hasAttribute('href')) return 'link';
    if (tag === 'button' || tag === 'summary') return 'button';
    if (tag === 'select') return 'combobox';
    if (tag === 'textarea' || (el instanceof HTMLElement && el.isContentEditable)) return 'textbox';
    if (tag === 'main') return 'main';
    if (tag === 'nav') return 'navigation';
    if (tag === 'header') return 'banner';
    if (tag === 'footer') return 'contentinfo';
    if (tag === 'section') return el.getAttribute('aria-label') ? 'region' : null;
    if (tag === 'ul' || tag === 'ol') return 'list';
    if (tag === 'li') return 'listitem';
    if (tag === 'table') return 'table';
    if (tag === 'tr') return 'row';
    if (tag === 'th') return 'columnheader';
    if (tag === 'td') return 'cell';
    if (tag === 'iframe') return 'iframe';
    if (tag === 'input') {
      const t = (el.getAttribute('type') || 'text').toLowerCase();
      if (t === 'checkbox') return 'checkbox';
      if (t === 'radio') return 'radio';
      if (t === 'button' || t === 'submit' || t === 'reset') return 'button';
      if (t === 'range') return 'slider';
      if (t === 'number') return 'spinbutton';
      if (t === 'search') return 'searchbox';
      if (t === 'hidden') return null;
      return 'textbox';
    }
    return null;
  }
  function roleFor(el) { return explicitRole(el) || implicitRole(el); }
  function labelText(el) {
    if (!(el instanceof HTMLElement)) return '';
    if (el.id) {
      const esc = window.CSS && typeof window.CSS.escape === 'function'
        ? window.CSS.escape(el.id) : String(el.id).replace(/"/g, '\\"');
      const lbl = document.querySelector('label[for="' + esc + '"]');
      if (lbl) return normalizeText(lbl.textContent);
    }
    const c = el.closest('label');
    return c ? normalizeText(c.textContent) : '';
  }
  function nameFor(el, role) {
    const tag = el.tagName.toLowerCase();
    const lb = el.getAttribute('aria-labelledby');
    if (lb) {
      const parts = lb.split(/\s+/).map(id => document.getElementById(id)?.textContent || '');
      const n = normalizeText(parts.join(' '));
      if (n) return n;
    }
    for (const v of [
      normalizeText(el.getAttribute('aria-label')),
      labelText(el),
      normalizeText(el.getAttribute('alt')),
      normalizeText(el.getAttribute('title')),
    ]) { if (v) return v; }
    if (tag === 'input' || tag === 'textarea') {
      const ph = normalizeText(el.getAttribute('placeholder'));
      if (ph) return ph;
      const val = normalizeText(el.value);
      if (val) return val;
    }
    if (role === 'button' || role === 'link' || role === 'heading' || ACTIONABLE_ROLES.has(role)) {
      const c = normalizeText(el.textContent);
      if (c) return c;
    }
    return '';
  }
  function fpName(el, name) {
    const tag = el.tagName.toLowerCase();
    if (tag !== 'input' && tag !== 'textarea') return name;
    const mv = normalizeText(el.value);
    return (!mv || name !== mv) ? name : '';
  }
  function inheritedDisabled(el) {
    if (!(el instanceof Element)) return false;
    return el.hasAttribute('disabled') || el.getAttribute('aria-disabled') === 'true'
      || !!el.closest('fieldset[disabled]') || el.closest('[aria-disabled="true"]') !== null;
  }
  function fingerprintFor(el, role, name) {
    return {
      role,
      name: fpName(el, name),
      tagName: el.tagName.toLowerCase(),
      type: el.getAttribute('type') || '',
      ariaLabel: el.getAttribute('aria-label') || ''
    };
  }
  function fpMatches(el, fp) {
    const role = roleFor(el) || 'generic';
    const cur = fingerprintFor(el, role, nameFor(el, role));
    return cur.role === fp.role && cur.name === fp.name && cur.tagName === fp.tagName
      && cur.type === fp.type && cur.ariaLabel === fp.ariaLabel;
  }
  const runtime = {
    refs: new Map(),
    resolve(ref, fp) {
      const el = this.refs.get(ref);
      if (!el || !el.isConnected || !fpMatches(el, fp)) return { ok: false, reason: 'stale_ref' };
      return { ok: true, element: el };
    }
  };
  Object.defineProperty(window, '__PASEO_BROWSER_AUTOMATION__', { configurable: true, enumerable: false, value: runtime });
  function stateAttrs(el, role) {
    const a = [];
    if (el.matches('input[type=file]')) a.push('type=file');
    if (role === 'heading') {
      const tag = el.tagName.toLowerCase();
      const lvl = /^h[1-6]$/.test(tag) ? Number(tag.slice(1)) : Number(el.getAttribute('aria-level') || 0);
      if (lvl) a.push('level=' + lvl);
    }
    if (el.matches?.('input[type="checkbox"], input[type="radio"]')) a.push('checked=' + (el.checked ? 'true' : 'false'));
    for (const k of ['aria-checked', 'aria-expanded', 'aria-pressed', 'aria-selected']) {
      if (el.getAttribute(k)) a.push(k.slice(5) + '=' + el.getAttribute(k));
    }
    return a;
  }
  let nodeCount = 0, refCount = 0, iframeCount = 0, maxDepth = 0, truncated = false, textBudget = MAX_TEXT_LENGTH;
  function countNode(d) {
    if (nodeCount >= MAX_NODES) { truncated = true; return false; }
    nodeCount += 1; maxDepth = Math.max(maxDepth, d); return true;
  }
  function capText(t) {
    if (t.length <= textBudget) { textBudget -= t.length; return t; }
    truncated = true;
    const out = t.slice(0, Math.max(0, textBudget)); textBudget = 0; return out;
  }
  function assignRef(el, node) {
    if (refCount >= MAX_REFS) { truncated = true; return; }
    const ref = '@e' + (++refCount);
    runtime.refs.set(ref, el);
    node.ref = ref;
    node.fingerprint = fingerprintFor(el, node.role, node.name);
  }
  const fileInputs = new Set(document.querySelectorAll('input[type=file]:enabled'));
  function visit(dom, depth, parentDisabled) {
    if (!countNode(depth)) return null;
    if (dom.nodeType === Node.TEXT_NODE) {
      const t = capText(normalizeText(dom.textContent));
      return t ? { kind: 'text', text: t } : null;
    }
    if (!(dom instanceof Element)) return null;
    const vis = visibilityFor(dom);
    if (!vis || dom.getAttribute('aria-hidden') === 'true') return null;
    const dis = parentDisabled || dom.hasAttribute('disabled') || dom.getAttribute('aria-disabled') === 'true';
    const role = roleFor(dom);
    const name = role ? nameFor(dom, role) : '';
    const children = [];
    for (let i = 0; i < dom.childNodes.length; i++) {
      const c = visit(dom.childNodes[i], depth + 1, dis);
      if (c) children.push(c);
      if (truncated) break;
    }
    if (dom.tagName.toLowerCase() === 'iframe') iframeCount += 1;
    if (vis === 'boxless') return children.length > 0 ? { kind: 'group', children } : null;
    if (!role && children.length === 0) return null;
    const node = role
      ? { kind: 'role', role, name, tagName: dom.tagName.toLowerCase(), attributes: stateAttrs(dom, role), children }
      : { kind: 'group', children };
    fileInputs.delete(dom);
    if (role && ACTIONABLE_ROLES.has(role) && vis === 'box' && !dis) assignRef(dom, node);
    return node;
  }
  const root = { kind: 'role', role: 'document', name: normalizeText(document.title), tagName: 'document', attributes: [], children: [] };
  const container = document.body || document.documentElement;
  const rootDis = container ? inheritedDisabled(container) : false;
  if (container) {
    for (let i = 0; i < container.childNodes.length; i++) {
      const c = visit(container.childNodes[i], 1, rootDis);
      if (c) root.children.push(c);
      if (truncated) break;
    }
  }
  for (const input of fileInputs) {
    if (truncated || !countNode(1)) break;
    if (inheritedDisabled(input)) continue;
    const role = roleFor(input);
    const node = { kind: 'role', role: role || 'textbox', name: nameFor(input, role), tagName: 'input', attributes: [...stateAttrs(input, role), 'hidden'], children: [] };
    assignRef(input, node);
    root.children.push(node);
  }
  return JSON.stringify({
    marker: MARKER,
    root,
    refs: Array.from(runtime.refs.entries()).map(([ref, el]) => {
      const role = roleFor(el) || 'generic';
      return { ref, fingerprint: fingerprintFor(el, role, nameFor(el, role)) };
    }),
    truncated,
    stats: { nodeCount, refCount, textLength: 0, iframeCount, maxDepth }
  });
})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_rejects_unsafe_schemes() {
        assert_eq!(
            normalize_browser_url("localhost:3000/app"),
            Some("http://localhost:3000/app".into())
        );
        assert_eq!(
            normalize_browser_url("127.0.0.1:6767"),
            Some("http://127.0.0.1:6767".into())
        );
        assert_eq!(
            normalize_browser_url("example.com/docs"),
            Some("https://example.com/docs".into())
        );
        assert_eq!(
            normalize_browser_url("https://paseo.sh"),
            Some("https://paseo.sh".into())
        );
        assert_eq!(normalize_browser_url("javascript:alert(1)"), None);
        assert_eq!(normalize_browser_url("data:text/html,hi"), None);
        assert_eq!(normalize_browser_url("not a url"), None);
        assert!(!is_safe_external_url("javascript:alert(1)"));
        assert!(is_safe_external_url("https://paseo.sh"));
        assert!(is_safe_external_url("file:///tmp/test.html"));
    }

    #[test]
    fn links_to_files_are_relative_to_the_workspace() {
        let root = std::env::temp_dir().join(format!("tpui-links-{}", new_uuid_v4()));
        std::fs::create_dir_all(root.join("dist/Vibe")).unwrap();
        for name in ["dist/Vibe/reggae.m4a", "dist/my song.m4a", "README.md"] {
            std::fs::write(root.join(name), "").unwrap();
        }
        let cwd = root.to_str().unwrap();
        let file = |link: &str| linked_file(link, Some(cwd));
        let song = root.join("dist/Vibe/reggae.m4a");
        assert_eq!(file("dist/Vibe/reggae.m4a"), Some(song.clone()));
        assert_eq!(file(song.to_str().unwrap()), Some(song.clone()));
        assert_eq!(file("dist/my%20song.m4a"), Some(root.join("dist/my song.m4a")));
        for link in ["README.md", "README.md#L12", "README.md:12", "README.md:12:3"] {
            assert_eq!(file(link), Some(root.join("README.md")), "{link}");
        }
        assert_eq!(file("dist/gone.m4a"), Some(root.join("dist/gone.m4a")));
        assert!(open_link(&egui::Context::default(), "dist/gone.m4a", Some(cwd), false).is_err());
        assert_eq!(
            file(&path_to_file_url(&song)).and_then(|path| path.canonicalize().ok()),
            Some(song.canonicalize().unwrap()),
        );
        for link in [
            "https://paseo.sh/docs",
            "mailto:a@example.com",
            "example.com/docs",
            "localhost:3000/a",
            "#usage",
            "javascript:alert(1)",
        ] {
            assert_eq!(file(link), None, "{link}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn generates_valid_uuid_v4() {
        let id = new_uuid_v4();
        assert_eq!(id.len(), 36);
        let bytes = id.as_bytes();
        assert_eq!(bytes[8], b'-');
        assert_eq!(bytes[13], b'-');
        assert_eq!(bytes[14], b'4');
        assert_eq!(bytes[18], b'-');
        assert!(matches!(bytes[19], b'8' | b'9' | b'a' | b'b'));
        assert_eq!(bytes[23], b'-');
    }

    #[test]
    fn renders_aria_yaml_snapshot_and_collects_refs() {
        let raw = json!({
            "marker": ARIA_SNAPSHOT_SCRIPT_MARKER,
            "root": {
                "kind": "role",
                "role": "document",
                "name": "Example",
                "children": [
                    {
                        "kind": "role",
                        "role": "heading",
                        "name": "Hello",
                        "attributes": ["level=1"],
                        "children": []
                    },
                    {
                        "kind": "role",
                        "role": "button",
                        "name": "Sign in",
                        "ref": "@e1",
                        "attributes": [],
                        "children": []
                    }
                ]
            },
            "refs": [
                {
                    "ref": "@e1",
                    "fingerprint": { "role": "button", "name": "Sign in", "tagName": "button", "type": "", "ariaLabel": "" }
                }
            ],
            "truncated": false,
            "stats": { "nodeCount": 3, "refCount": 1, "textLength": 0, "iframeCount": 0, "maxDepth": 1 }
        });
        let (yaml, truncated, stats, refs) = format_aria_snapshot(&raw);
        assert!(!truncated);
        assert_eq!(
            yaml,
            "- document \"Example\"\n  - heading \"Hello\" [level=1]\n  - button \"Sign in\" [ref=@e1]"
        );
        assert_eq!(stats["refCount"], 1);
        assert!(refs.contains_key("@e1"));
    }

    #[test]
    fn parses_key_chords() {
        let ctrl_a = parse_key_spec("Control+a");
        assert_eq!(ctrl_a.modifiers, 2);
        assert_eq!(ctrl_a.key, "a");
        assert_eq!(ctrl_a.code, "KeyA");
        let enter = parse_key_spec("Enter");
        assert_eq!(enter.key_code, 13);
        assert_eq!(enter.text.as_deref(), Some("\r"));
    }

    /// Stops the browser of a test, also when the test fails.
    struct StopsBrowser {
        handle: BrowserHandle,
        profile: PathBuf,
    }

    impl Drop for StopsBrowser {
        fn drop(&mut self) {
            self.handle.send(BrowserCommand::Shutdown);
            std::thread::sleep(Duration::from_millis(100));
            let _ = std::fs::remove_dir_all(&self.profile);
        }
    }

    #[test]
    fn cdp_automation_end_to_end_when_chromium_is_installed() {
        if find_browser_binary().is_none() {
            return;
        }
        // Serve a tiny local HTTP page so we exercise the real HTTP/CDP path without network access.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let addr = listener.local_addr().unwrap();
        let html = "<!doctype html><html><head><title>TPUI Test</title></head><body><h1>Hello TPUI</h1><input aria-label=\"Name\" id=\"n\"/><button id=\"go\" onclick=\"document.querySelector('h1').textContent='Hi '+document.getElementById('n').value; console.log('clicked-ok');\">Submit</button></body></html>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for stream in listener.incoming().take(6).flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });

        let test_profile = std::env::temp_dir().join(format!("tpui-cdp-test-{}", new_uuid_v4()));
        let (handle, _rx) =
            spawn_browser_engine_with_profile(egui::Context::default(), Some(test_profile.clone()));
        let _stopped = StopsBrowser { handle: handle.clone(), profile: test_profile };
        let url = format!("http://{addr}/");

        let new_tab = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-1",
                    "workspaceId": "ws-test",
                    "command": { "command": "new_tab", "args": { "url": url } }
                }),
                None,
            )
            .blocking_recv()
            .expect("new_tab reply");
        assert_eq!(new_tab["ok"], true, "new_tab failed: {new_tab}");
        let browser_id = new_tab["result"]["browserId"]
            .as_str()
            .expect("browserId")
            .to_owned();

        let listed = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-2",
                    "workspaceId": "ws-test",
                    "command": { "command": "list_tabs", "args": {} }
                }),
                None,
            )
            .blocking_recv()
            .expect("list_tabs reply");
        assert_eq!(listed["ok"], true);
        assert_eq!(listed["result"]["tabs"].as_array().unwrap().len(), 1);

        let snap = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-3",
                    "workspaceId": "ws-test",
                    "command": { "command": "snapshot", "args": { "browserId": browser_id } }
                }),
                None,
            )
            .blocking_recv()
            .expect("snapshot reply");
        assert_eq!(snap["ok"], true, "snapshot failed: {snap}");
        let yaml = snap["result"]["snapshot"].as_str().unwrap();
        assert!(yaml.contains("Hello TPUI"), "unexpected snapshot: {yaml}");
        assert!(yaml.contains("ref=@e1") && yaml.contains("ref=@e2"), "missing refs: {yaml}");

        let filled = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-4",
                    "command": { "command": "fill", "args": { "browserId": browser_id, "ref": "@e1", "value": "Paseo" } }
                }),
                None,
            )
            .blocking_recv()
            .expect("fill reply");
        assert_eq!(filled["ok"], true, "fill failed: {filled}");

        let clicked = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-5",
                    "command": { "command": "click", "args": { "browserId": browser_id, "ref": "@e2", "button": "left", "doubleClick": false, "modifiers": [] } }
                }),
                None,
            )
            .blocking_recv()
            .expect("click reply");
        assert_eq!(clicked["ok"], true, "click failed: {clicked}");

        let eval = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-6",
                    "command": { "command": "evaluate", "args": { "browserId": browser_id, "function": "() => document.querySelector('h1').textContent" } }
                }),
                None,
            )
            .blocking_recv()
            .expect("eval reply");
        assert_eq!(eval["ok"], true, "eval failed: {eval}");
        assert_eq!(eval["result"]["resultJson"], "\"Hi Paseo\"");

        let shot = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-7",
                    "command": { "command": "screenshot", "args": { "browserId": browser_id, "fullPage": false } }
                }),
                None,
            )
            .blocking_recv()
            .expect("screenshot reply");
        assert_eq!(shot["ok"], true, "screenshot failed: {shot}");
        assert_eq!(shot["result"]["mimeType"], "image/png");
        assert!(shot["result"]["width"].as_u64().unwrap_or(0) > 0);

        let logs = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-8",
                    "command": { "command": "logs", "args": { "browserId": browser_id, "maxEntries": 20 } }
                }),
                None,
            )
            .blocking_recv()
            .expect("logs reply");
        assert_eq!(logs["ok"], true);
        let console_msgs: String = logs["result"]["console"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e.get("message").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(console_msgs.contains("clicked-ok"), "missing console log: {console_msgs}");

        // Both requests wait in line, so the message has arrived when the engine turns to the second.
        for i in 0..20 {
            let ask = |command: Value| {
                let request = json!({
                    "type": "browser.automation.execute.request",
                    "requestId": format!("req-said-{i}"),
                    "command": command,
                });
                handle.execute_automation(request, None)
            };
            let said = ask(json!({
                "command": "evaluate",
                "args": { "browserId": browser_id, "function": format!("() => console.log('said-{i}')") },
            }));
            let logs = ask(json!({ "command": "logs", "args": { "browserId": browser_id, "maxEntries": 1 } }));
            assert_eq!(said.blocking_recv().expect("evaluate reply")["ok"], true);
            let logs = logs.blocking_recv().expect("logs reply");
            assert_eq!(logs["result"]["console"][0]["message"], format!("said-{i}"), "{logs}");
        }

        let closed = handle
            .execute_automation(
                json!({
                    "type": "browser.automation.execute.request",
                    "requestId": "req-9",
                    "command": { "command": "close_tab", "args": { "browserId": browser_id } }
                }),
                None,
            )
            .blocking_recv()
            .expect("close_tab reply");
        assert_eq!(closed["ok"], true);
    }

    #[test]
    fn a_page_that_never_answers_does_not_hold_up_closing_its_tab() {
        if find_browser_binary().is_none() {
            return;
        }
        // Takes connections and keeps them open without an answer.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", silent.local_addr().unwrap());
        let again = url.clone();

        let profile = std::env::temp_dir().join(format!("tpui-cdp-test-{}", new_uuid_v4()));
        let (handle, events) =
            spawn_browser_engine_with_profile(egui::Context::default(), Some(profile.clone()));
        let _stopped = StopsBrowser { handle: handle.clone(), profile };
        handle.send(BrowserCommand::OpenTab { workspace_id: "ws".into(), url, activate: true });
        let next_tabs = || loop {
            match events.recv_timeout(Duration::from_secs(60)).expect("the tabs") {
                BrowserEvent::TabsChanged(tabs) => return tabs,
                BrowserEvent::Status { error, .. } => assert_eq!(error, None),
                _ => continue,
            }
        };
        let browser_id = next_tabs()[0].browser_id.clone();
        handle.send(BrowserCommand::Navigate { browser_id: browser_id.clone(), url: again });
        // What the pointer did over the page before is still queued.
        for x in 0..200 {
            handle.send(BrowserCommand::Mouse {
                browser_id: browser_id.clone(),
                kind: BrowserMouseKind::Moved,
                x: f64::from(x),
                y: 10.0,
                button: BrowserMouseButton::None,
                clicks: 0,
                modifiers: 0,
                delta_x: 0.0,
                delta_y: 0.0,
            });
        }
        let closed_at = std::time::Instant::now();
        handle.close_tab(browser_id);
        while !next_tabs().is_empty() {}
        let took = closed_at.elapsed();
        assert!(took < Duration::from_secs(1), "{took:?}");
    }

    #[test]
    fn a_failed_navigation_is_forgotten_once_a_page_loads() {
        if find_browser_binary().is_none() {
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let good = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let page = "<title>Works</title>";
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close";
            let response = format!("{head}\r\nContent-Length: {}\r\n\r\n{page}", page.len());
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0u8; 512]);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let refused = format!("http://{}/", closed.local_addr().unwrap());
        drop(closed);

        let profile = std::env::temp_dir().join(format!("tpui-cdp-test-{}", new_uuid_v4()));
        let (handle, events) =
            spawn_browser_engine_with_profile(egui::Context::default(), Some(profile.clone()));
        let _stopped = StopsBrowser { handle: handle.clone(), profile };
        let wait = |what: &str, done: &dyn Fn(&BrowserTabSummary) -> bool| {
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            let mut last = None;
            loop {
                match events.recv_deadline(deadline) {
                    Ok(BrowserEvent::TabsChanged(tabs)) => last = tabs.into_iter().next(),
                    Ok(BrowserEvent::Status { error, .. }) => assert_eq!(error, None, "{what}"),
                    Ok(_) => {}
                    Err(err) => panic!("{what}: {err}, last {last:?}"),
                }
                if let Some(tab) = last.as_ref().filter(|tab| done(tab)) {
                    return tab.clone();
                }
            }
        };
        let works = |tab: &BrowserTabSummary| tab.title == "Works" && !tab.is_loading && tab.error.is_none();
        // The title changes once Chromium shows its own page about the failure.
        let failed = |tab: &BrowserTabSummary| tab.title != "Works" && !tab.is_loading && tab.error.is_some();

        handle.send(BrowserCommand::OpenTab { workspace_id: "ws".into(), url: good.clone(), activate: false });
        let browser_id = wait("first page", &works).browser_id;
        let navigate = |url: &str| {
            handle.send(BrowserCommand::Navigate { browser_id: browser_id.clone(), url: url.to_owned() });
        };

        navigate(&refused);
        let error = wait("refused", &failed).error;
        assert_eq!(error.as_deref(), Some("Navigation failed: net::ERR_CONNECTION_REFUSED"));
        handle.send(BrowserCommand::Back { browser_id: browser_id.clone() });
        wait("back", &works);

        navigate(&refused);
        wait("refused again", &failed);
        navigate(&good);
        wait("another address", &works);
    }

    /// Starts an engine and a server whose first page opens dialogs and other pages.
    fn engine_with_pages() -> Option<(StopsBrowser, Receiver<BrowserEvent>, String)> {
        if find_browser_binary().is_none() {
            eprintln!("not run: Chromium is missing");
            return None;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for mut stream in listener.incoming().flatten() {
                let mut request = [0u8; 512];
                let read = stream.read(&mut request).unwrap_or(0);
                let page = if request[..read].starts_with(b"GET /second") {
                    "<title>Second</title><button onclick='window.close()'>Close me</button>"
                } else {
                    "<title>First</title><h1>-</h1>\
                     <button onclick=\"document.querySelector('h1').textContent = 'got ' + confirm('Sure?')\">Ask</button>\
                     <a href=/second target=_blank>Link</a>"
                };
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close";
                let response = format!("{head}\r\nContent-Length: {}\r\n\r\n{page}", page.len());
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let profile = std::env::temp_dir().join(format!("tpui-cdp-test-{}", new_uuid_v4()));
        let (handle, events) =
            spawn_browser_engine_with_profile(egui::Context::default(), Some(profile.clone()));
        Some((StopsBrowser { handle, profile }, events, url))
    }

    /// The answer an agent gets for a browser command.
    fn agent_command(handle: &BrowserHandle, command: &str, args: Value) -> Value {
        let request = json!({
            "type": "browser.automation.execute.request",
            "requestId": command,
            "workspaceId": "ws-test",
            "command": { "command": command, "args": args },
        });
        let answer = handle.execute_automation(request, None).blocking_recv().expect(command);
        println!("{answer}");
        assert_eq!(answer["ok"], true, "{command}: {answer}");
        answer
    }

    /// The IDs of the tabs an agent sees, once there are `count`.
    fn agent_tabs(handle: &BrowserHandle, count: usize) -> Vec<Value> {
        for _ in 0..300 {
            let listed = agent_command(handle, "list_tabs", json!({}));
            let tabs = listed["result"]["tabs"].as_array().unwrap();
            if tabs.len() == count {
                return tabs.clone();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("never {count} tabs");
    }

    #[test]
    fn a_click_that_opens_a_dialog_is_answered_with_the_dialog() {
        let Some((browser, _events, url)) = engine_with_pages() else { return };
        let opened = agent_command(&browser.handle, "new_tab", json!({ "url": url }));
        let id = &opened["result"]["browserId"];
        agent_command(&browser.handle, "snapshot", json!({ "browserId": id }));
        let clicked = agent_command(&browser.handle, "click", json!({ "browserId": id, "ref": "@e1" }));
        assert_eq!(clicked["dialogs"].as_array().map(Vec::len), Some(1), "{clicked}");
        assert_eq!(clicked["dialogs"][0]["type"], "confirm");
        assert_eq!(clicked["dialogs"][0]["message"], "Sure?");
        assert_eq!(clicked["dialogs"][0]["action"], "dismissed");
        agent_command(&browser.handle, "wait", json!({ "browserId": id, "text": "got false" }));
    }

    #[test]
    fn pages_opened_by_a_page_are_tabs_until_they_close() {
        let Some((browser, events, url)) = engine_with_pages() else { return };
        let handle = &browser.handle;
        handle.send(BrowserCommand::OpenTab { workspace_id: "ws-test".into(), url, activate: true });
        let first = agent_tabs(handle, 1)[0]["browserId"].clone();
        agent_command(handle, "snapshot", json!({ "browserId": first }));
        let clicked = agent_command(handle, "click", json!({ "browserId": first, "ref": "@e2" }));

        // An agent's click leaves the tab in front that the user looks at.
        let tabs = agent_tabs(handle, 2);
        let second = tabs[1]["browserId"].clone();
        assert_eq!(tabs[1]["workspaceId"], "ws-test");
        assert_eq!(tabs[0]["isActive"], true);
        assert_eq!(tabs[1]["isActive"], false);
        agent_command(handle, "wait", json!({ "browserId": second, "text": "Close me" }));
        agent_command(handle, "snapshot", json!({ "browserId": second }));
        agent_command(handle, "click", json!({ "browserId": second, "ref": "@e1" }));
        assert_eq!(agent_tabs(handle, 1)[0]["browserId"], first);

        // The user's click brings the page to the front.
        for kind in [BrowserMouseKind::Moved, BrowserMouseKind::Pressed, BrowserMouseKind::Released] {
            handle.send(BrowserCommand::Mouse {
                browser_id: first.as_str().unwrap().into(),
                kind,
                x: clicked["result"]["x"].as_f64().unwrap(),
                y: clicked["result"]["y"].as_f64().unwrap(),
                button: BrowserMouseButton::Left,
                clicks: 1,
                modifiers: 0,
                delta_x: 0.0,
                delta_y: 0.0,
            });
        }
        let tabs = agent_tabs(handle, 2);
        assert_eq!(tabs[1]["isActive"], true);
        let activated: Vec<String> = events
            .try_iter()
            .filter_map(|event| match event {
                BrowserEvent::TabActivated(id) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(activated, [first.as_str().unwrap(), tabs[1]["browserId"].as_str().unwrap()]);
    }
}
