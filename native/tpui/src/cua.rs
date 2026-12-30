use crate::client::UiCommand;
use crate::state::{AppState, ConnectionState, ExplorerTab};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const PLUGIN: &str = "cua-driver";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CuaTarget {
    #[default]
    Off,
    Auto,
    ThisComputer,
    PrivateDesktop,
    #[serde(other)]
    Unknown,
}

impl CuaTarget {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::ThisComputer => "this-computer",
            Self::PrivateDesktop => "private-desktop",
            Self::Unknown => "off",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Auto => "Let it choose",
            Self::ThisComputer => "This computer",
            Self::PrivateDesktop => "Its own desktop",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EffectiveTarget {
    #[default]
    Off,
    ThisComputer,
    PrivateDesktop,
    Unavailable,
    #[serde(other)]
    Unknown,
}

impl EffectiveTarget {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::ThisComputer => "This computer",
            Self::PrivateDesktop => "Its own desktop",
            Self::Unavailable => "Unavailable",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetScope {
    Agent,
    #[default]
    Workspace,
    Global,
    #[serde(other)]
    Unknown,
}

impl TargetScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Workspace => "workspace",
            Self::Global => "global",
            Self::Unknown => "global",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    #[default]
    Standard,
    Bounded,
    Unrestricted,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CursorReducedMotion {
    #[default]
    Auto,
    On,
    Off,
    #[serde(other)]
    Unknown,
}

impl CursorReducedMotion {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
            Self::Unknown => "auto",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrivateDesktopIsolation {
    #[default]
    Shared,
    PerAgent,
    #[serde(other)]
    Unknown,
}

impl PrivateDesktopIsolation {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::PerAgent => "per-agent",
            Self::Unknown => "shared",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceShareMode {
    #[default]
    Off,
    Ro,
    Rw,
    #[serde(other)]
    Unknown,
}

impl WorkspaceShareMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Ro => "ro",
            Self::Rw => "rw",
            Self::Unknown => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrivateDesktopState {
    #[default]
    NotInstalled,
    RuntimeStopped,
    ImageMissing,
    Stopped,
    Running,
    Error,
    #[serde(other)]
    Unknown,
}

impl PrivateDesktopState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotInstalled => "Not installed",
            Self::RuntimeStopped => "Runtime stopped",
            Self::ImageMissing => "Image missing",
            Self::Stopped => "Stopped",
            Self::Running => "Running",
            Self::Error => "Error",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CuaConfig {
    pub default_target: CuaTarget,
    pub local_control_enabled: bool,
    pub permission_mode: PermissionMode,
    pub cursor_overlay: bool,
    pub cursor_theme: Option<String>,
    pub cursor_reduced_motion: CursorReducedMotion,
    pub private_desktop_isolation: PrivateDesktopIsolation,
    pub private_desktop_share_workspace: WorkspaceShareMode,
    pub private_desktop_runtime: String,
    pub private_desktop_image: String,
    pub custom_binary_path: Option<String>,
    pub custom_socket_path: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DoctorProbe {
    pub label: String,
    pub status: String,
    pub message: String,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PermissionStatus {
    pub platform: String,
    pub accessibility: String,
    pub screen_recording: String,
    pub display_server: Option<String>,
    pub summary: String,
    pub action_hint: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LocalDriverStatus {
    pub available: bool,
    pub binary_path: Option<String>,
    pub binary_source: Option<String>,
    pub version: Option<String>,
    pub features: BTreeMap<String, bool>,
    pub socket_path: String,
    pub using_custom_socket: bool,
    pub running: bool,
    pub managed_pid: Option<u32>,
    pub doctor_ok: Option<bool>,
    pub probes: Vec<DoctorProbe>,
    pub permissions: PermissionStatus,
    pub last_checked_at: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PrivateDesktopStatus {
    pub runtime: Option<String>,
    pub runtime_available: bool,
    pub runtime_ready: bool,
    pub image: String,
    pub image_ready: bool,
    pub container_name: String,
    pub state: PrivateDesktopState,
    pub isolation: PrivateDesktopIsolation,
    pub workspace_share: WorkspaceShareMode,
    pub error: Option<String>,
    pub setup_hint: Option<String>,
    pub pull: Option<ImagePull>,
}

/// Download of the desktop image. It stays after a failure.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ImagePull {
    pub active: bool,
    pub done: u32,
    pub total: u32,
    pub line: String,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrerequisiteState {
    Ok,
    Warning,
    Missing,
    /// Waits for an earlier prerequisite.
    Blocked,
    #[default]
    #[serde(other)]
    Unknown,
}

/// Something that computer use needs on the host of the daemon.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prerequisite {
    pub id: String,
    pub target: EffectiveTarget,
    pub label: String,
    pub state: PrerequisiteState,
    pub detail: String,
    /// Shell command that supplies it.
    pub command: Option<String>,
    /// Control action of the plugin that supplies it.
    pub action: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TakeoverState {
    pub paused: bool,
    pub paused_at: Option<String>,
    pub paused_by: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TargetResolution {
    pub requested: CuaTarget,
    pub source: TargetScope,
    pub agent_override: Option<CuaTarget>,
    pub workspace_default: Option<CuaTarget>,
    pub global_default: CuaTarget,
    pub effective: EffectiveTarget,
    pub ready: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CuaStatus {
    pub agent_id: Option<String>,
    pub workspace_id: Option<String>,
    pub config: CuaConfig,
    pub resolution: TargetResolution,
    pub local: LocalDriverStatus,
    pub private_desktop: PrivateDesktopStatus,
    pub takeover: TakeoverState,
    pub hints: Vec<String>,
    /// Empty with plugins that do not check them.
    pub prerequisites: Vec<Prerequisite>,
    pub updated_at: String,
}

impl CuaStatus {
    /// Whether CUA has an active target, running driver/desktop, or paused takeover.
    pub fn is_active(&self) -> bool {
        self.takeover.paused
            || matches!(
                self.resolution.effective,
                EffectiveTarget::ThisComputer | EffectiveTarget::PrivateDesktop
            )
            || self.local.running
            || self.private_desktop.state == PrivateDesktopState::Running
    }

    /// Whether the user has the agent's own desktop to click and type in.
    pub fn controls_desktop(&self) -> bool {
        self.takeover.paused
            && self.private_desktop.state == PrivateDesktopState::Running
            && matches!(self.resolution.requested, CuaTarget::PrivateDesktop | CuaTarget::Auto)
    }

    /// Whether there is a picture of `screen` to show.
    pub fn has_picture(&self, screen: Screen) -> bool {
        match screen {
            Screen::ThisComputer => self.config.local_control_enabled && self.local.running,
            Screen::OwnDesktop => self.private_desktop.state == PrivateDesktopState::Running,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PreviewReply {
    ok: bool,
    base64: Option<String>,
    error: Option<String>,
    hash: Option<String>,
    unchanged: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct InputReply {
    ok: bool,
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ControlReply {
    ok: bool,
    message: Option<String>,
    status: Option<CuaStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CuaWatchTarget {
    pub workspace_id: Option<String>,
    pub agent_id: Option<String>,
}

/// A screen that an agent may work on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    ThisComputer,
    OwnDesktop,
}

impl Screen {
    const fn target(self) -> CuaTarget {
        match self {
            Self::ThisComputer => CuaTarget::ThisComputer,
            Self::OwnDesktop => CuaTarget::PrivateDesktop,
        }
    }
}

/// An answer to `capture_preview`, decoded away from the thread of the interface.
#[derive(Clone, Debug)]
pub struct Picture {
    /// Missing with plugins that answer at once instead of waiting for a change.
    hash: Option<String>,
    /// Missing while the screen looks as before.
    image: Option<egui::ColorImage>,
}

pub fn read_picture(output: Value) -> Result<Picture, String> {
    let reply: PreviewReply =
        serde_json::from_value(output).map_err(|err| format!("Invalid picture: {err}"))?;
    if !reply.ok {
        return Err(reply.error.unwrap_or_else(|| "No picture of the screen.".into()));
    }
    let image = match reply.base64 {
        Some(data) => Some(decode_preview_image(&data)?),
        None if reply.unchanged => None,
        None => return Err("The answer has no picture.".into()),
    };
    Ok(Picture { hash: reply.hash, image })
}

/// What [`CuaState::poll`] wants next.
pub enum Poll {
    Ask(UiCommand),
    Later(Duration),
    /// The daemon still waits for the screen to change.
    Waiting,
}

/// The live picture of one [`Screen`].
#[derive(Default)]
pub struct CuaPreview {
    pub error: Option<String>,
    call: Option<u64>,
    ask_at: Option<Instant>,
    /// In full size and without a pause, for the user to work in.
    control: bool,
    hash: Option<String>,
    pending: Option<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
}

impl CuaPreview {
    pub fn texture(&mut self, ctx: &egui::Context) -> Option<&egui::TextureHandle> {
        if let Some(image) = self.pending.take() {
            match &mut self.texture {
                Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.texture =
                        Some(ctx.load_texture("computer-use-screen", image, egui::TextureOptions::LINEAR));
                }
            }
        }
        self.texture.as_ref()
    }
}

/// Mouse or keyboard input for the agent's own desktop, as the VNC protocol has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum InputEvent {
    Pointer {
        x: u16,
        y: u16,
        buttons: u8,
        /// Only the place changed, so a later place may replace it.
        #[serde(skip)]
        moved: bool,
    },
    Key { keysym: u32, down: bool },
}

/// Input on its way to the desktop. One request is out at a time, which keeps the events in order.
#[derive(Default)]
pub struct DesktopControl {
    queue: Vec<InputEvent>,
    call: Option<u64>,
    pub error: Option<String>,
    /// Mouse buttons that are down.
    pub buttons: u8,
    pub wheel: egui::Vec2,
    /// The widget that shows the desktop.
    pub focus: Option<egui::Id>,
}

impl DesktopControl {
    /// Most that the plugin takes in one request.
    const BATCH: usize = 512;

    pub fn push(&mut self, event: InputEvent) {
        if let InputEvent::Pointer { moved: true, .. } = event
            && let Some(last @ InputEvent::Pointer { moved: true, .. }) = self.queue.last_mut()
        {
            *last = event;
        } else {
            self.queue.push(event);
        }
    }

    pub fn tap(&mut self, keysym: u32) {
        self.push(InputEvent::Key { keysym, down: true });
        self.push(InputEvent::Key { keysym, down: false });
    }

    pub fn type_text(&mut self, text: &str) {
        for c in text.chars().filter(|c| *c != '\r') {
            self.tap(char_keysym(c));
        }
    }

    /// Presses `keysym` while the modifiers are down.
    pub fn chord(&mut self, modifiers: egui::Modifiers, keysym: u32) {
        let held = [
            (modifiers.ctrl || modifiers.mac_cmd, 0xffe3),
            (modifiers.shift, 0xffe1),
            (modifiers.alt, 0xffe9),
        ];
        for (_, key) in held.iter().filter(|(on, _)| *on) {
            self.push(InputEvent::Key { keysym: *key, down: true });
        }
        self.tap(keysym);
        for (_, key) in held.iter().rev().filter(|(on, _)| *on) {
            self.push(InputEvent::Key { keysym: *key, down: false });
        }
    }
}

/// The X11 number of the key for a character.
fn char_keysym(c: char) -> u32 {
    match c {
        '\n' => 0xff0d,
        '\t' => 0xff09,
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32,
        _ => 0x0100_0000 | c as u32,
    }
}

/// The X11 number of a key that writes no character.
pub fn key_keysym(key: egui::Key) -> Option<u32> {
    use egui::Key;
    Some(match key {
        Key::Backspace => 0xff08,
        Key::Tab => 0xff09,
        Key::Enter => 0xff0d,
        Key::Escape => 0xff1b,
        Key::Home => 0xff50,
        Key::ArrowLeft => 0xff51,
        Key::ArrowUp => 0xff52,
        Key::ArrowRight => 0xff53,
        Key::ArrowDown => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::End => 0xff57,
        Key::Insert => 0xff63,
        Key::Delete => 0xffff,
        Key::F1 => 0xffbe,
        Key::F2 => 0xffbf,
        Key::F3 => 0xffc0,
        Key::F4 => 0xffc1,
        Key::F5 => 0xffc2,
        Key::F6 => 0xffc3,
        Key::F7 => 0xffc4,
        Key::F8 => 0xffc5,
        Key::F9 => 0xffc6,
        Key::F10 => 0xffc7,
        Key::F11 => 0xffc8,
        Key::F12 => 0xffc9,
        _ => return None,
    })
}

pub fn decode_preview_image(base64_str: &str) -> Result<egui::ColorImage, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64_str.trim())
        .map_err(|e| format!("Invalid preview base64: {e}"))?;
    let image = image::load_from_memory(&bytes)
        .map_err(|e| format!("Could not decode preview image: {e}"))?;
    let rgba = image.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

#[derive(Default)]
pub struct CuaState {
    pub watched: Option<CuaWatchTarget>,
    pub edit_scope: TargetScope,
    pub status: Option<CuaStatus>,
    pub error: Option<String>,
    pub action_error: Option<String>,
    pub notice: Option<String>,
    pub refresh: bool,
    pub pending_call: Option<u64>,
    pub confirm_stop_local: bool,
    pub confirm_stop_private: bool,
    pub confirm_reset_private: bool,
    pub diagnostics_open: bool,
    pub custom_socket_draft: String,
    pub custom_socket_dirty: bool,
    /// Whether the list of what is needed is open. Until the user decides, it is while something is missing.
    pub setup_open: Option<bool>,
    pub control: DesktopControl,
    previews: [CuaPreview; 2],
    watch: u64,
    asked_at: Option<Instant>,
    call: u64,
}

/// Set in the number of each request for a picture of this app. The compiled page of the plugin asks for
/// pictures as well, and gets its answers as they are.
pub const PICTURE: u64 = 1 << 63;

/// How long the first status may take before the page offers to ask again.
const PATIENCE: Duration = Duration::from_secs(20);

impl CuaState {
    /// How long to go on waiting for the first status. Zero: too long already.
    pub fn patience(&self, now: Instant) -> Duration {
        self.asked_at.map_or(PATIENCE, |at| PATIENCE.saturating_sub(now.saturating_duration_since(at)))
    }

    #[cfg(test)]
    pub fn asked_earlier(&mut self, by: Duration) {
        self.asked_at = self.asked_at.and_then(|at| at.checked_sub(by));
    }

    #[cfg(test)]
    pub const fn watch(&self) -> u64 {
        self.watch
    }

    /// Whether CUA is actively in use (in-flight control or active status).
    pub fn is_active(&self) -> bool {
        self.pending_call.is_some()
            || self.status.as_ref().is_some_and(CuaStatus::is_active)
    }

    fn scope_payload(&self) -> Value {
        let mut obj = serde_json::Map::new();
        if let Some(ws) = self.watched.as_ref().and_then(|w| w.workspace_id.as_deref()) {
            obj.insert("workspaceId".into(), Value::String(ws.to_owned()));
        }
        if let Some(agent) = self.watched.as_ref().and_then(|w| w.agent_id.as_deref()) {
            obj.insert("agentId".into(), Value::String(agent.to_owned()));
        }
        Value::Object(obj)
    }

    pub fn select(&mut self, next: Option<CuaWatchTarget>) -> UiCommand {
        self.watch += 1;
        self.asked_at = Some(Instant::now());
        self.refresh = false;
        if self.watched != next {
            self.watched = next.clone();
            self.status = None;
            self.action_error = None;
            self.notice = None;
            self.confirm_stop_local = false;
            self.confirm_stop_private = false;
            self.confirm_reset_private = false;
            self.previews = Default::default();
            self.control = Default::default();
            if next.as_ref().and_then(|w| w.agent_id.as_ref()).is_some() {
                self.edit_scope = TargetScope::Agent;
            } else if next.as_ref().and_then(|w| w.workspace_id.as_ref()).is_some() {
                self.edit_scope = TargetScope::Workspace;
            } else {
                self.edit_scope = TargetScope::Global;
            }
        }
        self.error = None;
        UiCommand::WatchCua(next.map(|target| (self.watch, target)))
    }

    pub fn disconnect(&mut self) {
        self.select(None);
        if self.pending_call.take().is_some() {
            self.action_error = Some("The connection was lost before the request finished.".into());
        }
        self.previews = Default::default();
        self.control = Default::default();
    }

    pub fn receive(&mut self, watch: u64, result: Result<CuaStatus, String>) {
        if watch != self.watch || self.watched.is_none() {
            return;
        }
        match result {
            Err(reason) => self.error = Some(reason),
            Ok(status) => {
                self.error = None;
                self.apply_status(status);
            }
        }
    }

    fn apply_status(&mut self, status: CuaStatus) {
        if !self.custom_socket_dirty {
            self.custom_socket_draft = status.config.custom_socket_path.clone().unwrap_or_default();
        }
        for screen in [Screen::ThisComputer, Screen::OwnDesktop] {
            if !status.has_picture(screen) {
                *self.preview(screen) = CuaPreview::default();
            }
        }
        if !status.controls_desktop() {
            self.control = Default::default();
        }
        self.status = Some(status);
    }

    pub const fn preview(&mut self, screen: Screen) -> &mut CuaPreview {
        &mut self.previews[screen as usize]
    }

    /// Keeps the picture of `screen` current while it is in view. The daemon answers when the screen
    /// has changed. `control` asks for full size and no pause.
    pub fn poll(&mut self, screen: Screen, control: bool, now: Instant) -> Poll {
        let mut input = self.scope_payload();
        let next = self.call + 1;
        let call = PICTURE | next;
        let preview = self.preview(screen);
        if preview.control != control {
            // The other size. An answer that is still out no longer counts.
            preview.control = control;
            preview.call = None;
            preview.hash = None;
            preview.ask_at = None;
        }
        if preview.call.is_some() {
            return Poll::Waiting;
        }
        if let Some(wait) = preview.ask_at.map(|at| at.saturating_duration_since(now))
            && !wait.is_zero()
        {
            return Poll::Later(wait);
        }
        preview.call = Some(call);
        if let Value::Object(map) = &mut input {
            map.insert("target".into(), json!(screen.target().as_str()));
            map.insert("waitMs".into(), json!(8_000));
            map.insert("intervalMs".into(), json!(if control { 30 } else { 1_000 }));
            if !control {
                map.insert("maxDimension".into(), json!(960));
            }
            if let Some(hash) = &preview.hash {
                map.insert("knownHash".into(), json!(hash));
            }
        }
        self.call = next;
        Poll::Ask(UiCommand::PluginCall {
            plugin_id: PLUGIN.into(),
            method: "capture_preview".into(),
            input,
            call,
        })
    }

    /// Whether the answer belongs to a picture that is still wanted.
    pub fn picture_answered(&mut self, call: u64, result: Result<Picture, String>, now: Instant) -> bool {
        let Some(preview) = self.previews.iter_mut().find(|preview| preview.call == Some(call)) else {
            return false;
        };
        preview.call = None;
        let pause = match result {
            Err(reason) => {
                preview.error = Some(reason);
                Duration::from_secs(3)
            }
            Ok(picture) => {
                preview.error = None;
                preview.pending = picture.image.or(preview.pending.take());
                let waits = picture.hash.is_some();
                preview.hash = picture.hash;
                match (waits, preview.control) {
                    (true, true) => Duration::ZERO,
                    (true, false) => Duration::from_millis(500),
                    (false, _) => Duration::from_secs(2),
                }
            }
        };
        preview.ask_at = Some(now + pause);
        true
    }

    /// Sends waiting input, unless a request is out.
    pub fn send_input(&mut self) -> Option<UiCommand> {
        if self.control.call.is_some() || self.control.queue.is_empty() {
            return None;
        }
        let count = self.control.queue.len().min(DesktopControl::BATCH);
        let events: Vec<_> = self.control.queue.drain(..count).collect();
        self.call += 1;
        self.control.call = Some(self.call);
        let mut input = self.scope_payload();
        if let Value::Object(map) = &mut input {
            map.insert("events".into(), json!(events));
        }
        Some(UiCommand::PluginCall {
            plugin_id: PLUGIN.into(),
            method: "send_input".into(),
            input,
            call: self.call,
        })
    }

    /// Returns the next request. After an error the rest is dropped: it was meant for a state of the
    /// desktop that it never reached.
    pub fn input_answered(&mut self, call: u64, result: Result<Value, String>) -> Option<UiCommand> {
        if self.control.call != Some(call) {
            return None;
        }
        self.control.call = None;
        let error = match result.map(serde_json::from_value::<InputReply>) {
            Ok(Ok(InputReply { ok: true, .. })) => None,
            Ok(Ok(reply)) => Some(reply.error.unwrap_or_else(|| "The desktop took no input.".into())),
            Ok(Err(err)) => Some(format!("Invalid answer: {err}")),
            Err(reason) => Some(reason),
        };
        if error.is_some() {
            self.control.queue.clear();
            self.control.buttons = 0;
        }
        self.control.error = error;
        self.send_input()
    }

    pub fn set_target(&mut self, scope: TargetScope, target: Option<CuaTarget>) -> UiCommand {
        self.call += 1;
        self.pending_call = Some(self.call);
        self.action_error = None;
        self.notice = None;
        let mut input = self.scope_payload();
        if let Value::Object(map) = &mut input {
            map.insert("scope".into(), Value::String(scope.as_str().to_owned()));
            map.insert(
                "target".into(),
                target.map_or(Value::Null, |t| Value::String(t.as_str().to_owned())),
            );
        }
        UiCommand::PluginCall {
            plugin_id: PLUGIN.into(),
            method: "set_target".into(),
            input,
            call: self.call,
        }
    }

    pub fn set_config(&mut self, patch: Value) -> UiCommand {
        self.call += 1;
        self.pending_call = Some(self.call);
        self.action_error = None;
        self.notice = None;
        let mut input = self.scope_payload();
        if let Value::Object(map) = &mut input {
            map.insert("patch".into(), patch);
        }
        UiCommand::PluginCall {
            plugin_id: PLUGIN.into(),
            method: "set_config".into(),
            input,
            call: self.call,
        }
    }

    pub fn control(&mut self, action: &str) -> UiCommand {
        self.call += 1;
        self.pending_call = Some(self.call);
        self.action_error = None;
        self.notice = None;
        let mut input = self.scope_payload();
        if let Value::Object(map) = &mut input {
            map.insert("action".into(), Value::String(action.to_owned()));
        }
        UiCommand::PluginCall {
            plugin_id: PLUGIN.into(),
            method: "control".into(),
            input,
            call: self.call,
        }
    }

    pub fn answered(&mut self, method: &str, call: u64, result: Result<Value, String>) {
        if self.pending_call == Some(call) {
            self.pending_call = None;
        }
        match result {
            Err(reason) => {
                self.action_error = Some(reason);
                self.custom_socket_dirty = false;
            }
            Ok(value) => {
                if method == "control" {
                    match serde_json::from_value::<ControlReply>(value) {
                        Ok(reply) => {
                            if let Some(status) = reply.status {
                                self.apply_status(status);
                            }
                            if reply.ok {
                                self.action_error = None;
                                self.notice = reply.message;
                            } else {
                                self.action_error =
                                    Some(reply.message.unwrap_or_else(|| "The action failed.".into()));
                            }
                        }
                        Err(err) => {
                            self.action_error = Some(format!("Invalid control reply: {err}"));
                        }
                    }
                } else {
                    match serde_json::from_value::<CuaStatus>(value) {
                        Ok(status) => {
                            self.action_error = None;
                            self.custom_socket_dirty = false;
                            self.apply_status(status);
                        }
                        Err(err) => {
                            self.action_error = Some(format!("Invalid status: {err}"));
                        }
                    }
                }
            }
        }
    }
}

impl AppState {
    pub(crate) fn cua_available(&self) -> bool {
        matches!(self.connection, ConnectionState::Connected(_)) && self.has_plugin(PLUGIN)
    }

    pub(crate) fn cua_explorer_open(&self) -> bool {
        self.show_right_explorer
            && !self.focus_mode
            && self.explorer.active_tab == ExplorerTab::Cua
    }

    pub(crate) fn cua_split_pane(&self) -> Option<u64> {
        self.split_layout
            .as_ref()
            .and_then(|layout| layout.pane_for_cua())
    }

    fn cua_status_matches_selection(&self, status: &CuaStatus) -> bool {
        if let Some(ws) = status.workspace_id.as_deref()
            && let Some(sel_ws) = self.explorer_workspace_id()
            && ws != sel_ws
        {
            return false;
        }
        if let Some(agent) = status.agent_id.as_deref()
            && let Some(sel_agent) = self.selected_agent_id.as_deref()
            && agent != sel_agent
        {
            return false;
        }
        true
    }

    pub(crate) fn cua_in_use(&self) -> bool {
        self.cua.pending_call.is_some()
            || self
                .cua
                .status
                .as_ref()
                .is_some_and(|status| self.cua_status_matches_selection(status) && status.is_active())
    }

    pub(crate) fn show_cua_composer_pill(&self) -> bool {
        self.cua_available()
            && (self.cua_explorer_open() || self.cua_split_pane().is_some() || self.cua_in_use())
    }

    pub(crate) fn open_cua_explorer(&mut self) {
        if !self.cua_available() {
            return;
        }
        self.focus_mode = false;
        self.show_right_explorer = true;
        self.sync_explorer_for_selected();
        self.explorer.active_tab = ExplorerTab::Cua;
        self.changes.pane(crate::pane::Pane::Explorer);
        self.changes.pane(crate::pane::Pane::Composer);
    }

    pub(crate) fn receive_cua_picture(&mut self, call: u64, result: Result<Picture, String>) {
        if self.cua.picture_answered(call, result, Instant::now()) {
            self.changes.pane(crate::pane::Pane::Explorer);
            if self.is_split_showing_cua() || self.cua_page_open() {
                self.changes.pane(crate::pane::Pane::Conversation);
            }
        }
    }

    /// Whether the main area shows the page of this app for the plugin.
    pub(crate) fn cua_page_open(&self) -> bool {
        self.active_view == crate::state::ActiveView::AotPlugin
            && self.selected_aot_screen.as_ref().is_some_and(|(plugin_id, _)| plugin_id == PLUGIN)
    }

    pub fn sync_cua(&mut self, explorer_visible: bool) {
        let in_explorer = explorer_visible && self.explorer.active_tab == ExplorerTab::Cua;
        let in_split = self.active_view == crate::state::ActiveView::Conversation
            && self.is_split_showing_cua();
        let target = || {
            let split_ws = in_split
                .then(|| self.split_cua_workspace_id().map(str::to_owned))
                .flatten();
            CuaWatchTarget {
                workspace_id: split_ws.or_else(|| self.explorer_workspace_id().map(str::to_owned)),
                agent_id: self.selected_agent_id.clone(),
            }
        };
        let next = if self.cua_available() {
            if in_explorer || in_split || self.cua_page_open() {
                Some(target())
            } else if self.active_view == crate::state::ActiveView::Conversation
                && self.cua.is_active()
            {
                let current = target();
                (self.cua.watched.as_ref() == Some(&current)).then_some(current)
            } else {
                None
            }
        } else {
            None
        };
        if !self.cua.refresh && self.cua.watched == next {
            return;
        }
        let cmd = self.cua.select(next);
        self.send_cmd(cmd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_payload_and_handles_unknown_enum_values_safely() {
        let payload = json!({
            "agentId": "a1",
            "workspaceId": "w1",
            "config": {
                "defaultTarget": "auto",
                "localControlEnabled": true,
                "permissionMode": "future-mode",
                "cursorOverlay": true,
                "cursorReducedMotion": "on",
                "privateDesktopIsolation": "per-agent",
                "privateDesktopShareWorkspace": "ro",
                "privateDesktopImage": "ghcr.io/trycua/cua-ubuntu:latest"
            },
            "resolution": {
                "requested": "this-computer",
                "source": "agent",
                "agentOverride": "this-computer",
                "globalDefault": "off",
                "effective": "this-computer",
                "ready": true
            },
            "local": {
                "available": true,
                "binaryPath": "/usr/local/bin/cua-driver",
                "version": "0.73.0",
                "running": true,
                "doctorOk": true,
                "permissions": {
                    "platform": "linux",
                    "summary": "Display: Xorg"
                }
            },
            "privateDesktop": {
                "runtime": "podman",
                "state": "stopped",
                "isolation": "per-agent",
                "workspaceShare": "ro"
            },
            "takeover": { "paused": false }
        });

        let status: CuaStatus = serde_json::from_value(payload).unwrap();
        assert_eq!(status.resolution.requested, CuaTarget::ThisComputer);
        assert_eq!(status.resolution.effective, EffectiveTarget::ThisComputer);
        assert_eq!(status.config.permission_mode, PermissionMode::Unknown);
        assert_eq!(status.config.cursor_reduced_motion, CursorReducedMotion::On);
        assert_eq!(status.private_desktop.state, PrivateDesktopState::Stopped);
        assert_eq!(status.local.version.as_deref(), Some("0.73.0"));
    }

    #[test]
    fn builds_target_config_and_control_rpc_payloads_and_ignores_stale_watches() {
        let mut cua = CuaState::default();
        let target = CuaWatchTarget {
            workspace_id: Some("ws-1".into()),
            agent_id: Some("agent-1".into()),
        };
        let _ = cua.select(Some(target));
        let w1 = cua.watch();

        let cmd = cua.set_target(TargetScope::Agent, Some(CuaTarget::PrivateDesktop));
        let UiCommand::PluginCall { plugin_id, method, input, call } = cmd else {
            panic!("expected PluginCall");
        };
        assert_eq!(plugin_id, PLUGIN);
        assert_eq!(method, "set_target");
        assert_eq!(
            input,
            json!({
                "workspaceId": "ws-1",
                "agentId": "agent-1",
                "scope": "agent",
                "target": "private-desktop"
            })
        );
        cua.answered(&method, call, Err("Permission denied".into()));
        assert_eq!(cua.action_error.as_deref(), Some("Permission denied"));
        assert!(cua.pending_call.is_none());

        let cfg_cmd = cua.set_config(json!({ "localControlEnabled": true }));
        let UiCommand::PluginCall { method, input, .. } = cfg_cmd else {
            panic!("expected PluginCall");
        };
        assert_eq!(method, "set_config");
        assert_eq!(input["patch"]["localControlEnabled"], json!(true));

        let ctrl_cmd = cua.control("take_control");
        let UiCommand::PluginCall { method, input, .. } = ctrl_cmd else {
            panic!("expected PluginCall");
        };
        assert_eq!(method, "control");
        assert_eq!(input["action"], json!("take_control"));

        // Switch watch target: stale watch event must be dropped.
        let _ = cua.select(Some(CuaWatchTarget {
            workspace_id: Some("ws-2".into()),
            agent_id: None,
        }));
        cua.receive(w1, Ok(CuaStatus::default()));
        assert!(cua.status.is_none());
        cua.receive(cua.watch(), Ok(CuaStatus::default()));
        assert!(cua.status.is_some());
    }

    #[test]
    fn sync_cua_retains_watch_while_active_and_unsubscribes_when_idle() {
        let mut state = AppState::new(
            String::new(),
            None,
            crate::theme::ThemeKind::PaseoDark,
            fastframe_text::detect(),
            None,
            Default::default(),
        );
        state.connection = ConnectionState::Connected(Default::default());
        state.selected_workspace_id = Some("ws-1".into());
        state.selected_agent_id = Some("agent-0".into());
        state.plugins.push(crate::plugins::PluginListItem {
            id: PLUGIN.into(),
            enabled: true,
            status: "running".into(),
            ..Default::default()
        });

        // Idle and closed: does not watch and hides the composer pill.
        state.show_right_explorer = false;
        state.explorer.active_tab = ExplorerTab::Files;
        state.sync_cua(false);
        assert!(state.cua.watched.is_none());
        assert!(!state.show_cua_composer_pill());

        // Open CUA tab: starts watching.
        state.show_right_explorer = true;
        state.explorer.active_tab = ExplorerTab::Cua;
        state.sync_cua(true);
        assert!(state.cua.watched.is_some());

        // Receive active status, then close Explorer: watch and status stay alive.
        let mut active = CuaStatus::default();
        active.workspace_id = Some("ws-1".into());
        active.agent_id = Some("agent-0".into());
        active.resolution.effective = EffectiveTarget::ThisComputer;
        active.local.running = true;
        state.cua.receive(state.cua.watch(), Ok(active));
        state.show_right_explorer = false;
        state.sync_cua(false);
        assert!(state.cua.watched.is_some());
        assert!(state.cua.status.is_some());
        assert!(state.show_cua_composer_pill());

        // Transition back to idle: sync_cua unsubscribes and hides the pill.
        let mut idle = CuaStatus::default();
        idle.workspace_id = Some("ws-1".into());
        idle.agent_id = Some("agent-0".into());
        idle.resolution.effective = EffectiveTarget::Off;
        state.cua.receive(state.cua.watch(), Ok(idle));
        state.sync_cua(false);
        assert!(state.cua.watched.is_none());
        assert!(state.cua.status.is_none());
        assert!(!state.show_cua_composer_pill());
    }

    fn watching() -> CuaState {
        let mut cua = CuaState::default();
        let target = CuaWatchTarget { workspace_id: Some("ws-1".into()), agent_id: None };
        let _ = cua.select(Some(target));
        cua
    }

    fn call_of(command: UiCommand) -> (u64, Value) {
        let UiCommand::PluginCall { call, input, .. } = command else { panic!("expected PluginCall") };
        (call, input)
    }

    fn png(color: [u8; 3]) -> String {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 2, image::Rgb(color))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
    }

    #[test]
    fn a_picture_is_asked_for_once_at_a_time_and_names_the_one_that_is_shown() {
        let mut cua = watching();
        let now = Instant::now();
        let Poll::Ask(command) = cua.poll(Screen::OwnDesktop, false, now) else { panic!("asks") };
        let (call, input) = call_of(command);
        assert_eq!((input["target"].as_str(), input.get("knownHash")), (Some("private-desktop"), None));
        assert!(matches!(cua.poll(Screen::OwnDesktop, false, now), Poll::Waiting));
        // The other screen has its own request.
        assert!(matches!(cua.poll(Screen::ThisComputer, false, now), Poll::Ask(_)));

        let picture = read_picture(json!({ "ok": true, "base64": png([9, 8, 7]), "hash": "h1" }));
        assert!(cua.picture_answered(call, picture, now));
        let Poll::Later(wait) = cua.poll(Screen::OwnDesktop, false, now) else { panic!("pauses") };
        let Poll::Ask(command) = cua.poll(Screen::OwnDesktop, false, now + wait) else { panic!("asks") };
        let (call, input) = call_of(command);
        assert_eq!(input["knownHash"], "h1");

        let ctx = egui::Context::default();
        let texture = cua.preview(Screen::OwnDesktop).texture(&ctx).unwrap().clone();
        assert_eq!(texture.resolution(), [4, 2]);
        // An unchanged screen keeps its picture.
        let same = read_picture(json!({ "ok": true, "base64": null, "hash": "h1", "unchanged": true }));
        assert!(cua.picture_answered(call, same, now));
        assert_eq!(cua.preview(Screen::OwnDesktop).texture(&ctx).unwrap().id(), texture.id());
    }

    #[test]
    fn a_late_picture_of_another_size_or_workspace_does_not_count() {
        let mut cua = watching();
        let now = Instant::now();
        let picture = || read_picture(json!({ "ok": true, "base64": png([1, 1, 1]), "hash": "old" }));
        let Poll::Ask(command) = cua.poll(Screen::OwnDesktop, false, now) else { panic!("asks") };
        let (small, _) = call_of(command);
        let Poll::Ask(command) = cua.poll(Screen::OwnDesktop, true, now) else { panic!("asks again") };
        let (full, input) = call_of(command);
        assert!(input.get("maxDimension").is_none());
        assert!(!cua.picture_answered(small, picture(), now));
        let _ = cua.select(Some(CuaWatchTarget { workspace_id: Some("ws-2".into()), agent_id: None }));
        assert!(!cua.picture_answered(full, picture(), now));
        assert!(cua.preview(Screen::OwnDesktop).texture(&egui::Context::default()).is_none());
    }

    #[test]
    fn a_failed_picture_keeps_the_reason_and_waits() {
        let mut cua = watching();
        let now = Instant::now();
        let Poll::Ask(command) = cua.poll(Screen::ThisComputer, false, now) else { panic!("asks") };
        let failed = read_picture(json!({ "ok": false, "error": "No display" }));
        assert!(cua.picture_answered(call_of(command).0, failed, now));
        assert_eq!(cua.preview(Screen::ThisComputer).error.as_deref(), Some("No display"));
        assert!(matches!(cua.poll(Screen::ThisComputer, false, now), Poll::Later(wait) if wait.as_secs() >= 2));
        assert!(read_picture(json!({ "ok": true, "base64": "bm90IGEgcGljdHVyZQ==" })).is_err());
    }

    #[test]
    fn input_goes_out_in_order_with_one_request_at_a_time() {
        let mut cua = watching();
        let at = |x, buttons, moved| InputEvent::Pointer { x, y: 5, buttons, moved };
        cua.control.push(at(1, 0, true));
        cua.control.push(at(2, 0, true));
        cua.control.push(at(2, 1, false));
        let (call, input) = call_of(cua.send_input().unwrap());
        // The first place gave way to the second. The press did not.
        assert_eq!(
            input["events"],
            json!([
                { "type": "pointer", "x": 2, "y": 5, "buttons": 0 },
                { "type": "pointer", "x": 2, "y": 5, "buttons": 1 }
            ])
        );
        cua.control.push(at(9, 1, true));
        cua.control.push(at(9, 0, false));
        assert!(cua.send_input().is_none(), "a request is out");
        let (call, input) = call_of(cua.input_answered(call, Ok(json!({ "ok": true, "error": null }))).unwrap());
        assert_eq!(input["events"].as_array().unwrap().len(), 2);

        cua.control.tap(0x61);
        assert!(cua.input_answered(call, Ok(json!({ "ok": false, "error": "gone" }))).is_none());
        assert_eq!(cua.control.error.as_deref(), Some("gone"));
        assert!(cua.send_input().is_none(), "what was typed for a lost desktop is dropped");
    }

    #[test]
    fn long_text_is_split_and_keys_have_their_x11_numbers() {
        let mut cua = watching();
        cua.control.type_text(&"a".repeat(300));
        let (call, input) = call_of(cua.send_input().unwrap());
        assert_eq!(input["events"].as_array().unwrap().len(), 512);
        let (_, input) = call_of(cua.input_answered(call, Ok(json!({ "ok": true }))).unwrap());
        assert_eq!(input["events"].as_array().unwrap().len(), 88);

        assert_eq!(['A', 'é', '€', '\n'].map(char_keysym), [0x41, 0xe9, 0x0100_20ac, 0xff0d]);
        let mut control = DesktopControl::default();
        control.chord(egui::Modifiers { ctrl: true, shift: true, ..Default::default() }, 0x74);
        let keys: Vec<_> = control
            .queue
            .iter()
            .map(|event| match event {
                InputEvent::Key { keysym, down } => (*keysym, *down),
                InputEvent::Pointer { .. } => panic!("no pointer"),
            })
            .collect();
        assert_eq!(
            keys,
            [(0xffe3, true), (0xffe1, true), (0x74, true), (0x74, false), (0xffe1, false), (0xffe3, false)]
        );
    }
}
