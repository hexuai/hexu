use crate::client::UiCommand;
use crate::state::{AppState, ConnectionState, ExplorerTab};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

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
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PreviewReply {
    ok: bool,
    target: Option<String>,
    mime: Option<String>,
    base64: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    captured_at: Option<String>,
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

#[derive(Default)]
pub struct CuaPreview {
    pub loading: bool,
    pub target: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub captured_at: Option<String>,
    pub error: Option<String>,
    pub pending_image: Option<(u64, egui::ColorImage)>,
    pub texture: Option<(u64, egui::TextureHandle)>,
    revision: u64,
}

impl CuaPreview {
    pub fn ensure_texture(&mut self, ctx: &egui::Context) -> Option<&egui::TextureHandle> {
        if let Some((rev, image)) = self.pending_image.take() {
            let handle = ctx.load_texture(
                format!("cua-preview-{rev}"),
                image,
                egui::TextureOptions::LINEAR,
            );
            self.texture = Some((rev, handle));
        }
        self.texture.as_ref().map(|(_, handle)| handle)
    }

    fn set_image(&mut self, image: egui::ColorImage) {
        self.revision = self.revision.wrapping_add(1);
        self.pending_image = Some((self.revision, image));
    }

    fn clear(&mut self) {
        self.loading = false;
        self.target = None;
        self.width = None;
        self.height = None;
        self.captured_at = None;
        self.error = None;
        self.pending_image = None;
        self.texture = None;
    }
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
    pub preview: CuaPreview,
    watch: u64,
    call: u64,
}

impl CuaState {
    #[cfg(test)]
    pub const fn watch(&self) -> u64 {
        self.watch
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
        self.refresh = false;
        if self.watched != next {
            self.watched = next.clone();
            self.status = None;
            self.action_error = None;
            self.notice = None;
            self.confirm_stop_local = false;
            self.confirm_stop_private = false;
            self.confirm_reset_private = false;
            self.preview.clear();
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
            self.action_error = Some("Connection lost before the CUA request finished.".into());
        }
        self.preview.loading = false;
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
        self.status = Some(status);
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

    pub fn capture_preview(&mut self) -> UiCommand {
        self.call += 1;
        self.preview.loading = true;
        self.preview.error = None;
        let mut input = self.scope_payload();
        if let Value::Object(map) = &mut input {
            map.insert("target".into(), json!("auto"));
            map.insert("maxDimension".into(), json!(1280));
        }
        UiCommand::PluginCall {
            plugin_id: PLUGIN.into(),
            method: "capture_preview".into(),
            input,
            call: self.call,
        }
    }

    pub fn answered(&mut self, method: &str, call: u64, result: Result<Value, String>) {
        if method == "capture_preview" {
            self.preview.loading = false;
            match result {
                Err(reason) => self.preview.error = Some(reason),
                Ok(value) => match serde_json::from_value::<PreviewReply>(value) {
                    Err(err) => self.preview.error = Some(format!("Invalid preview reply: {err}")),
                    Ok(reply) if !reply.ok => {
                        self.preview.error =
                            Some(reply.error.unwrap_or_else(|| "Preview capture failed.".into()));
                    }
                    Ok(reply) => {
                        self.preview.target = reply.target;
                        self.preview.width = reply.width;
                        self.preview.height = reply.height;
                        self.preview.captured_at = reply.captured_at;
                        if let Some(b64) = reply.base64 {
                            match decode_preview_image(&b64) {
                                Ok(image) => {
                                    self.preview.error = None;
                                    self.preview.set_image(image);
                                }
                                Err(err) => self.preview.error = Some(err),
                            }
                        } else {
                            self.preview.error = Some("Preview response had no image data.".into());
                        }
                    }
                },
            }
            return;
        }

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
                                    Some(reply.message.unwrap_or_else(|| "CUA action failed.".into()));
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
                            self.action_error = Some(format!("Invalid CUA status reply: {err}"));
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

    pub fn sync_cua(&mut self, explorer_visible: bool) {
        let in_explorer = explorer_visible && self.explorer.active_tab == ExplorerTab::Cua;
        let in_split = self.active_view == crate::state::ActiveView::Conversation
            && self.is_split_showing_cua();
        let next = if (in_explorer || in_split) && self.cua_available() {
            let split_ws = in_split
                .then(|| self.split_cua_workspace_id().map(str::to_owned))
                .flatten();
            Some(CuaWatchTarget {
                workspace_id: split_ws.or_else(|| self.explorer_workspace_id().map(str::to_owned)),
                agent_id: self.selected_agent_id.clone(),
            })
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
}
