//! Paseo daemon WebSocket JSON protocol types and request builders.
//!
//! Wire shapes match `native/tpui/src/protocol.rs` and `paseo/packages/protocol/src/`.
//! All reply fields default cleanly and tagged enums include `#[serde(other)]` so older
//! and newer daemons stay compatible.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const DAEMON_PASSWORD_REQUIRED: &str =
    "This daemon requires a password. Open Connection settings and enter it.";
const DAEMON_INCORRECT_PASSWORD: &str =
    "The daemon rejected the password. Check it in Connection settings.";
const DAEMON_INCOMPATIBLE_PROTOCOL: &str =
    "TPUI Web and the daemon could not agree on a protocol version.";

/// Maps a `hello.rejected` frame to a user-facing recovery message.
pub fn hello_rejection_message(reply: &Value) -> String {
    let reason = reply["reason"].as_str().unwrap_or_default();
    let detail = reply["message"]
        .as_str()
        .filter(|text| !text.trim().is_empty());
    let password_accepted = reply["accepts"]
        .as_array()
        .is_some_and(|accepts| accepts.iter().any(|method| method == "password"));
    match reason {
        "password_required" => DAEMON_PASSWORD_REQUIRED.into(),
        "incorrect_password" => DAEMON_INCORRECT_PASSWORD.into(),
        "incompatible_protocol" => DAEMON_INCOMPATIBLE_PROTOCOL.into(),
        "auth_required" | "invalid_credential" => {
            let detail = detail.unwrap_or("The daemon did not accept these credentials.");
            let action = if password_accepted {
                "Enter the daemon password in Connection settings."
            } else {
                "Authorize this client on the Paseo host and try again."
            };
            format!("{}. {action}", detail.trim_end_matches('.'))
        }
        "credential_revoked" | "account_revoked" => {
            "The daemon revoked access. Ask the host owner to restore access.".into()
        }
        _ => detail
            .or_else(|| (!reason.is_empty()).then_some(reason))
            .map_or_else(
                || "The daemon refused the connection. Check the URL and daemon logs.".into(),
                |detail| format!("The daemon refused the connection: {detail}"),
            ),
    }
}

/// Maps Paseo WebSocket close codes/reasons during handshake to a clear message.
pub fn hello_close_message(code: u16, reason: &str) -> Option<&'static str> {
    Some(match (code, reason) {
        (_, "Password required") => DAEMON_PASSWORD_REQUIRED,
        (_, "Incorrect password") => DAEMON_INCORRECT_PASSWORD,
        (4003, _) => DAEMON_INCOMPATIBLE_PROTOCOL,
        (4002, _) => {
            "The daemon rejected the handshake. Confirm the URL points to a Paseo server."
        }
        (4001, _) => "The daemon timed out during sign-in. Check that the server is reachable.",
        _ => return None,
    })
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerFeatures {
    pub agent_message_queue: bool,
    pub workspace_board: bool,
    pub provider_switching: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerInfo {
    pub server_id: String,
    pub hostname: String,
    pub version: String,
    #[serde(alias = "releaseTag", alias = "buildTag")]
    pub turbopaseo_tag: Option<String>,
    pub password_configured: bool,
    pub features: ServerFeatures,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkspaceDescriptor {
    pub id: String,
    pub project_id: Option<String>,
    pub project_display_name: Option<String>,
    pub project_custom_name: Option<String>,
    pub project_root_path: Option<String>,
    pub workspace_directory: Option<String>,
    pub workspace_kind: String,
    pub name: String,
    pub title: Option<String>,
    pub branch: Option<String>,
    pub status: String,
    pub activity_at: Option<String>,
    pub updated_at: Option<String>,
    pub created_at: Option<String>,
    pub archiving_at: Option<String>,
    pub background: Option<bool>,
}

impl WorkspaceDescriptor {
    pub fn directory(&self) -> &str {
        self.workspace_directory
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.project_root_path.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or("")
    }

    pub fn display_name(&self) -> &str {
        if let Some(title) = self
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return title;
        }
        let name = self.name.trim();
        if !name.is_empty() {
            return name;
        }
        if let Some(branch) = self
            .branch
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return branch;
        }
        self.directory()
            .rsplit('/')
            .find(|s| !s.is_empty())
            .unwrap_or(&self.id)
    }

    pub fn project_label(&self) -> Option<&str> {
        self.project_custom_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.project_display_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
    }

    pub fn sort_key(&self) -> &str {
        self.activity_at
            .as_deref()
            .or(self.updated_at.as_deref())
            .or(self.created_at.as_deref())
            .unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentStatus {
    Initializing,
    Running,
    NeedsInput,
    Error,
    #[default]
    Idle,
    Closed,
}

impl AgentStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Initializing => "Starting",
            Self::Running => "Running",
            Self::NeedsInput => "Needs input",
            Self::Error => "Error",
            Self::Idle => "Idle",
            Self::Closed => "Closed",
        }
    }

    pub const fn is_active(self) -> bool {
        matches!(self, Self::Initializing | Self::Running)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PermissionAction {
    pub id: String,
    pub label: String,
    pub behavior: String,
    pub variant: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentPermissionRequest {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub kind: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub input: Option<Value>,
    pub detail: Option<ToolCallDetail>,
    pub actions: Option<Vec<PermissionAction>>,
}

impl AgentPermissionRequest {
    pub fn heading(&self) -> &str {
        self.title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| (!self.name.trim().is_empty()).then_some(self.name.as_str()))
            .unwrap_or("Permission requested")
    }

    pub fn summary(&self) -> Option<String> {
        if let Some(desc) = self
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(desc.to_owned());
        }
        if let Some(detail) = self.detail.as_ref().and_then(ToolCallDetail::summary_text) {
            return Some(detail);
        }
        self.input
            .as_ref()
            .and_then(|v| serde_json::to_string_pretty(v).ok())
            .filter(|s| !s.is_empty() && s != "null" && s != "{}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionAnswer {
    Allow { action_id: Option<String> },
    Deny { action_id: Option<String> },
}

impl PermissionAnswer {
    pub fn from_behavior(behavior: &str, action_id: Option<String>) -> Self {
        if behavior == "allow" {
            Self::Allow { action_id }
        } else {
            Self::Deny { action_id }
        }
    }

    pub fn to_json(&self) -> Value {
        let (behavior, action_id) = match self {
            Self::Allow { action_id } => ("allow", action_id),
            Self::Deny { action_id } => ("deny", action_id),
        };
        let mut response = json!({ "behavior": behavior });
        if let Some(action_id) = action_id {
            response["selectedActionId"] = json!(action_id);
        }
        response
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentSnapshot {
    pub id: String,
    pub provider: String,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub model: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub last_user_message_at: Option<String>,
    pub status: String,
    pub current_mode_id: Option<String>,
    pub pending_permissions: Option<Vec<AgentPermissionRequest>>,
    pub last_error: Option<String>,
    pub title: Option<String>,
    pub requires_attention: Option<bool>,
    pub attention_reason: Option<String>,
    pub archived_at: Option<String>,
    pub background: Option<bool>,
    pub metadata: BTreeMap<String, Value>,
}

impl AgentSnapshot {
    pub fn display_title(&self) -> &str {
        if let Some(title) = self
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return title;
        }
        let dir = self.cwd.trim_end_matches('/');
        dir.rsplit('/')
            .find(|s| !s.is_empty())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.id)
    }

    pub fn parsed_status(&self) -> AgentStatus {
        let has_perm = self
            .pending_permissions
            .as_ref()
            .is_some_and(|list| !list.is_empty())
            || self.attention_reason.as_deref() == Some("permission");
        if has_perm {
            return AgentStatus::NeedsInput;
        }
        match self.status.as_str() {
            "initializing" => AgentStatus::Initializing,
            "running" => AgentStatus::Running,
            "error" | "failed" => AgentStatus::Error,
            "closed" => AgentStatus::Closed,
            _ => AgentStatus::Idle,
        }
    }

    pub fn sort_key(&self) -> &str {
        self.updated_at
            .as_deref()
            .or(self.last_user_message_at.as_deref())
            .or(self.created_at.as_deref())
            .unwrap_or("")
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProviderSnapshotEntry {
    pub provider: String,
    pub status: Option<String>,
    pub enabled: Option<bool>,
    pub label: Option<String>,
}

impl ProviderSnapshotEntry {
    pub fn display_label(&self) -> &str {
        self.label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.provider)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ToolCallDetail {
    pub kind: String,
    pub command: Option<String>,
    pub file_path: Option<String>,
    pub path: Option<String>,
    pub pattern: Option<String>,
    pub query: Option<String>,
    pub url: Option<String>,
    pub summary: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    pub text: Option<String>,
    pub output: Option<Value>,
    pub input: Option<Value>,
}

impl ToolCallDetail {
    pub fn summary_text(&self) -> Option<String> {
        self.command
            .as_deref()
            .or(self.file_path.as_deref())
            .or(self.path.as_deref())
            .or(self.pattern.as_deref())
            .or(self.query.as_deref())
            .or(self.url.as_deref())
            .or(self.summary.as_deref())
            .or(self.label.as_deref())
            .or(self.description.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    }

    pub fn output_text(&self) -> Option<String> {
        let value = self.output.as_ref()?;
        match value {
            Value::Null => None,
            Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
            Value::String(_) => None,
            other => serde_json::to_string_pretty(other).ok(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct McpTool {
    pub server: String,
    pub tool: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TodoItem {
    pub text: String,
    pub completed: bool,
    pub status: Option<String>,
}

impl TodoItem {
    pub fn is_done(&self) -> bool {
        self.completed || self.status.as_deref() == Some("completed")
    }

    pub fn is_active(&self) -> bool {
        !self.is_done() && self.status.as_deref() == Some("in_progress")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineCursor {
    pub epoch: String,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TimelineItem {
    UserMessage {
        #[serde(default)]
        text: String,
        #[serde(rename = "messageId", default)]
        message_id: Option<String>,
        #[serde(rename = "clientMessageId", default)]
        client_message_id: Option<String>,
    },
    AssistantMessage {
        #[serde(default)]
        text: String,
        #[serde(rename = "messageId", default)]
        message_id: Option<String>,
    },
    Reasoning {
        #[serde(default)]
        text: String,
    },
    ToolCall {
        #[serde(rename = "callId", default)]
        call_id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        mcp: Option<McpTool>,
        #[serde(default)]
        status: String,
        #[serde(default)]
        error: Option<Value>,
        #[serde(default)]
        detail: Option<ToolCallDetail>,
    },
    Todo {
        #[serde(default)]
        items: Vec<TodoItem>,
    },
    Error {
        #[serde(default)]
        message: String,
    },
    Notification {
        #[serde(default)]
        level: String,
        #[serde(default)]
        message: String,
    },
    Compaction {
        #[serde(default)]
        status: String,
        #[serde(default)]
        trigger: Option<String>,
        #[serde(rename = "preTokens", default)]
        pre_tokens: Option<u64>,
    },
    ProviderSwitch {
        #[serde(rename = "fromProvider", default)]
        from_provider: String,
        #[serde(rename = "toProvider", default)]
        to_provider: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEntryPayload {
    pub item: TimelineItem,
    #[serde(default)]
    pub timestamp: String,
}

#[derive(Clone, Debug, Default)]
pub struct CreateAgentParams {
    pub provider: String,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub title: Option<String>,
    pub initial_prompt: Option<String>,
}

pub fn wrap_session(message: Value) -> String {
    json!({
        "type": "session",
        "message": message,
    })
    .to_string()
}

/// Builds the Paseo daemon `hello` handshake frame for a browser client.
pub fn build_hello(client_id: &str, password: Option<&str>) -> String {
    let mut msg = json!({
        "type": "hello",
        "clientId": client_id,
        "clientType": "browser",
        "protocolVersion": 1,
        "appVersion": env!("CARGO_PKG_VERSION"),
        "clientInfo": {
            "name": "tpui-web",
            "platform": "web"
        },
        "capabilities": {
            "hello_rejection": true,
            "evolvable_hello_rejection": true,
            "explicit_event_subscriptions": true,
            "selective_agent_timeline": true,
            "agent_active_turn_behaviors": true,
            "projectless_workspaces": true,
            "workspace_waiting_status": true,
            "timeline_notifications": true,
            "timeline_replacement_invalidation": true,
            "timeline_rewind_operations": true,
            "timeline_provider_switches": true
        }
    });
    if let Some(pw) = password
        && !pw.is_empty()
    {
        msg["auth"] = json!({
            "kind": "password",
            "password": pw,
        });
    }
    msg.to_string()
}

pub fn build_set_event_subscriptions(request_id: &str) -> String {
    wrap_session(json!({
        "type": "session.events.set_subscription.request",
        "requestId": request_id,
        "notifications": false,
        "events": [
            "providers_snapshot_update",
            "agent_attention_required",
            "agent_permission_request",
            "agent_permission_resolved",
            "status.server_info",
        ],
    }))
}

pub fn build_fetch_workspaces(request_id: &str) -> String {
    wrap_session(json!({
        "type": "fetch_workspaces_request",
        "requestId": request_id,
        "includeBackground": false,
        "page": { "limit": 200 },
        "subscribe": {}
    }))
}

pub fn build_fetch_agents(request_id: &str) -> String {
    wrap_session(json!({
        "type": "fetch_agents_request",
        "requestId": request_id,
        "scope": "active",
        "includeBackground": false,
        "page": { "limit": 200 },
        "subscribe": {}
    }))
}

pub fn build_get_providers_snapshot(request_id: &str) -> String {
    wrap_session(json!({
        "type": "get_providers_snapshot_request",
        "requestId": request_id,
    }))
}

pub fn build_subscribe_timeline(request_id: &str, agent_ids: &[String]) -> String {
    wrap_session(json!({
        "type": "agent.timeline.set_subscription.request",
        "requestId": request_id,
        "agentIds": agent_ids,
    }))
}

pub fn build_release_subscription(request_id: &str, subscription_id: &str) -> String {
    wrap_session(json!({
        "type": "subscription.release.request",
        "requestId": request_id,
        "subscriptionId": subscription_id,
    }))
}

pub fn build_fetch_timeline(
    request_id: &str,
    agent_id: &str,
    before: Option<&TimelineCursor>,
    limit: u32,
) -> String {
    let mut msg = json!({
        "type": "fetch_agent_timeline_request",
        "requestId": request_id,
        "agentId": agent_id,
        "direction": "tail",
        "limit": limit,
        "projection": "projected",
        "wholeTurns": true
    });
    if let Some(before) = before {
        msg["direction"] = json!("before");
        msg["cursor"] = json!(before);
    }
    wrap_session(msg)
}

pub fn build_send_message(
    request_id: &str,
    agent_id: &str,
    text: &str,
    client_message_id: &str,
    active_turn_behavior: &str,
) -> String {
    wrap_session(json!({
        "type": "send_agent_message_request",
        "requestId": request_id,
        "agentId": agent_id,
        "text": text,
        "messageId": client_message_id,
        "activeTurnBehavior": active_turn_behavior,
    }))
}

pub fn build_cancel_agent(request_id: &str, agent_id: &str) -> String {
    wrap_session(json!({
        "type": "cancel_agent_request",
        "requestId": request_id,
        "agentId": agent_id,
    }))
}

pub fn build_permission_response(
    agent_id: &str,
    request_id: &str,
    answer: &PermissionAnswer,
) -> String {
    wrap_session(json!({
        "type": "agent_permission_response",
        "agentId": agent_id,
        "requestId": request_id,
        "response": answer.to_json(),
    }))
}

pub fn build_create_agent(request_id: &str, params: &CreateAgentParams) -> String {
    let mut config = json!({
        "provider": params.provider,
        "cwd": params.cwd,
    });
    if let Some(title) = params
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        config["title"] = json!(title);
    }
    let mut msg = json!({
        "type": "agent.create.request",
        "requestId": request_id,
        "config": config,
        "subscribe": true,
    });
    if let Some(ws_id) = params
        .workspace_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        msg["workspaceId"] = json!(ws_id);
    }
    if let Some(prompt) = params
        .initial_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        msg["initialPrompt"] = json!(prompt);
    }
    wrap_session(msg)
}

pub fn build_clear_attention(agent_id: &str) -> String {
    wrap_session(json!({
        "type": "clear_agent_attention",
        "agentId": agent_id,
    }))
}

pub fn build_session_ping(request_id: &str, client_sent_at_ms: u64) -> String {
    wrap_session(json!({
        "type": "session.ping",
        "requestId": request_id,
        "clientSentAt": client_sent_at_ms,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_browser_hello_with_and_without_password() {
        let plain: Value = serde_json::from_str(&build_hello("cid-1", None)).unwrap();
        assert_eq!(plain["type"], "hello");
        assert_eq!(plain["clientId"], "cid-1");
        assert_eq!(plain["clientType"], "browser");
        assert_eq!(plain["protocolVersion"], 1);
        assert_eq!(plain["clientInfo"]["platform"], "web");
        assert!(plain.get("auth").is_none());

        let authed: Value = serde_json::from_str(&build_hello("cid-2", Some("s3cr3t"))).unwrap();
        assert_eq!(authed["auth"]["kind"], "password");
        assert_eq!(authed["auth"]["password"], "s3cr3t");
    }

    #[test]
    fn decodes_unknown_timeline_items_without_dropping_payload() {
        let payload = json!([
            { "item": { "type": "user_message", "text": "hello" } },
            { "item": { "type": "future_quantum_event", "extra": 42 } },
            { "item": { "type": "assistant_message", "text": "world" } }
        ]);
        let entries: Vec<TimelineEntryPayload> = serde_json::from_value(payload).unwrap();
        assert_eq!(entries.len(), 3);
        assert!(matches!(entries[0].item, TimelineItem::UserMessage { .. }));
        assert!(matches!(entries[1].item, TimelineItem::Other));
        assert!(matches!(
            entries[2].item,
            TimelineItem::AssistantMessage { .. }
        ));
    }

    #[test]
    fn builds_permission_and_create_agent_wire_frames() {
        let perm: Value = serde_json::from_str(&build_permission_response(
            "ag-1",
            "perm-9",
            &PermissionAnswer::Allow {
                action_id: Some("allow_once".into()),
            },
        ))
        .unwrap();
        assert_eq!(perm["type"], "session");
        assert_eq!(perm["message"]["type"], "agent_permission_response");
        assert_eq!(perm["message"]["agentId"], "ag-1");
        assert_eq!(perm["message"]["requestId"], "perm-9");
        assert_eq!(perm["message"]["response"]["behavior"], "allow");
        assert_eq!(
            perm["message"]["response"]["selectedActionId"],
            "allow_once"
        );

        let create: Value = serde_json::from_str(&build_create_agent(
            "req-1",
            &CreateAgentParams {
                provider: "claude".into(),
                cwd: "/srv/repo".into(),
                workspace_id: Some("wks-1".into()),
                title: Some("Investigate".into()),
                initial_prompt: Some("Check status".into()),
            },
        ))
        .unwrap();
        assert_eq!(create["message"]["type"], "agent.create.request");
        assert_eq!(create["message"]["config"]["provider"], "claude");
        assert_eq!(create["message"]["config"]["cwd"], "/srv/repo");
        assert_eq!(create["message"]["workspaceId"], "wks-1");
        assert_eq!(create["message"]["initialPrompt"], "Check status");
    }

    #[test]
    fn maps_hello_rejection_and_close_codes() {
        let rejected = hello_rejection_message(&json!({
            "type": "hello.rejected",
            "reason": "incorrect_password"
        }));
        assert!(rejected.contains("rejected the password"));
        assert!(hello_close_message(4003, "").unwrap().contains("protocol"));
        assert!(hello_close_message(1000, "normal").is_none());
    }
}
