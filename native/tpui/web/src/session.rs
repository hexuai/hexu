//! Platform-independent Paseo session state machine for TPUI Web.
//!
//! Processes inbound JSON frames, WebSocket lifecycle transitions, and user commands,
//! returning outbound JSON frames for the browser WebSocket transport to transmit.

use crate::protocol::{
    AgentPermissionRequest, AgentSnapshot, AgentStatus, CreateAgentParams, PermissionAnswer,
    ProviderSnapshotEntry, ServerInfo, TimelineCursor, TimelineEntryPayload, TimelineItem,
    TodoItem, WorkspaceDescriptor, build_cancel_agent, build_clear_attention, build_create_agent,
    build_fetch_agents, build_fetch_timeline, build_fetch_workspaces, build_get_providers_snapshot,
    build_permission_response, build_release_subscription, build_send_message, build_session_ping,
    build_set_event_subscriptions, build_subscribe_timeline, hello_close_message,
    hello_rejection_message,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// Connection lifecycle state shown in the UI header and banners.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

impl ConnectionState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Connecting => "Connecting",
            Self::Connected => "Connected",
            Self::Error(_) => "Error",
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }

    pub fn error_message(&self) -> Option<&str> {
        match self {
            Self::Error(msg) => Some(msg.as_str()),
            _ => None,
        }
    }
}

/// A rendered row in the selected agent's conversation timeline.
#[derive(Clone, Debug, PartialEq)]
pub enum TimelineRow {
    User {
        text: String,
        timestamp: String,
    },
    Assistant {
        text: String,
        message_id: Option<String>,
        timestamp: String,
    },
    Reasoning {
        text: String,
        expanded: bool,
        timestamp: String,
    },
    ToolCall {
        call_id: String,
        name: String,
        status: String,
        summary: Option<String>,
        output: Option<String>,
        error: Option<String>,
        expanded: bool,
        timestamp: String,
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
    Compaction {
        status: String,
        trigger: Option<String>,
        pre_tokens: Option<u64>,
    },
    ProviderSwitch {
        from_provider: String,
        to_provider: String,
    },
}

impl TimelineRow {
    fn from_item(item: TimelineItem, timestamp: String) -> Option<Self> {
        match item {
            TimelineItem::UserMessage { text, .. } => Some(Self::User { text, timestamp }),
            TimelineItem::AssistantMessage { text, message_id } => Some(Self::Assistant {
                text,
                message_id,
                timestamp,
            }),
            TimelineItem::Reasoning { text } => {
                (!text.is_empty()).then_some(Self::Reasoning {
                    text,
                    expanded: false,
                    timestamp,
                })
            }
            TimelineItem::ToolCall {
                call_id,
                name,
                mcp,
                status,
                error,
                detail,
            } => {
                let display_name = mcp.map_or(name, |m| format!("{}.{}", m.server, m.tool));
                let summary = detail.as_ref().and_then(|d| d.summary_text());
                let output = detail.as_ref().and_then(|d| d.output_text());
                let error_text = error.and_then(|val| match val {
                    Value::Null => None,
                    Value::String(s) if !s.trim().is_empty() => Some(s),
                    Value::String(_) => None,
                    other => serde_json::to_string_pretty(&other).ok(),
                });
                Some(Self::ToolCall {
                    call_id,
                    name: display_name,
                    status,
                    summary,
                    output,
                    error: error_text,
                    expanded: false,
                    timestamp,
                })
            }
            TimelineItem::Todo { items } => (!items.is_empty()).then_some(Self::Todo { items }),
            TimelineItem::Error { message } => {
                (!message.trim().is_empty()).then_some(Self::Error { message })
            }
            TimelineItem::Notification { level, message } => {
                (!message.trim().is_empty()).then_some(Self::Notification { level, message })
            }
            TimelineItem::Compaction {
                status,
                trigger,
                pre_tokens,
            } => Some(Self::Compaction {
                status,
                trigger,
                pre_tokens,
            }),
            TimelineItem::ProviderSwitch {
                from_provider,
                to_provider,
            } => Some(Self::ProviderSwitch {
                from_provider,
                to_provider,
            }),
            TimelineItem::Other => None,
        }
    }
}

#[derive(Clone, Debug)]
struct QueuedLiveItem {
    item: TimelineItem,
    timestamp: String,
    cursor: Option<TimelineCursor>,
}

/// Active send request tracked so failures/disconnects restore the user's draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSend {
    pub request_id: String,
    pub agent_id: String,
    pub text: String,
}

/// Active create-agent request tracked so failures preserve the dialog inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingCreate {
    pub request_id: String,
}

/// Full client-side session state for TPUI Web.
#[derive(Default)]
pub struct Session {
    pub connection: ConnectionState,
    pub server_info: Option<ServerInfo>,
    pub workspaces: Vec<WorkspaceDescriptor>,
    pub agents: Vec<AgentSnapshot>,
    pub providers: Vec<ProviderSnapshotEntry>,
    pub selected_agent_id: Option<String>,
    pub timeline_rows: Vec<TimelineRow>,
    pub timeline_loading: bool,
    pub timeline_has_older: bool,
    pub timeline_start_cursor: Option<TimelineCursor>,
    pub timeline_end_cursor: Option<TimelineCursor>,
    pub timeline_error: Option<String>,
    pub permissions_by_agent: BTreeMap<String, Vec<AgentPermissionRequest>>,
    pub composer_draft: String,
    pub pending_send: Option<PendingSend>,
    pub send_error: Option<String>,
    pub pending_cancel_request_id: Option<String>,
    pub pending_create: Option<PendingCreate>,
    pub create_error: Option<String>,
    pub last_notice: Option<String>,
    next_id: u64,
    timeline_request_id: Option<String>,
    timeline_older_request_id: Option<String>,
    timeline_subscription_id: Option<String>,
    workspaces_subscription_id: Option<String>,
    agents_subscription_id: Option<String>,
    queued_live_items: Vec<QueuedLiveItem>,
}

impl Session {
    pub fn next_request_id(&mut self, prefix: &str) -> String {
        self.next_id = self.next_id.wrapping_add(1);
        format!("tpui-web-{prefix}-{}", self.next_id)
    }

    pub fn begin_connecting(&mut self) {
        self.connection = ConnectionState::Connecting;
        self.server_info = None;
        self.send_error = None;
        self.timeline_error = None;
        self.create_error = None;
        self.timeline_request_id = None;
        self.timeline_older_request_id = None;
        self.timeline_subscription_id = None;
        self.workspaces_subscription_id = None;
        self.agents_subscription_id = None;
        self.queued_live_items.clear();
    }

    /// Handles a disconnect or transport error, reverting any in-flight optimistic requests
    /// and restoring an unconfirmed composer draft per `AGENTS.md`.
    pub fn handle_disconnect(&mut self, code: Option<u16>, reason: &str) {
        let was_connected = self.connection.is_connected();
        let message = code
            .and_then(|c| hello_close_message(c, reason))
            .map(ToOwned::to_owned)
            .or_else(|| (!reason.trim().is_empty()).then(|| reason.trim().to_owned()))
            .unwrap_or_else(|| {
                if was_connected {
                    "Disconnected from Paseo server.".into()
                } else {
                    "Could not connect to Paseo server. Verify the URL and that the server is running.".into()
                }
            });

        self.connection = if code == Some(1000) && reason == "manual" {
            ConnectionState::Disconnected
        } else {
            ConnectionState::Error(message.clone())
        };
        self.timeline_loading = false;
        self.timeline_request_id = None;
        self.timeline_older_request_id = None;
        self.pending_cancel_request_id = None;
        self.queued_live_items.clear();

        if let Some(pending) = self.pending_send.take() {
            self.restore_draft(pending.text);
            self.send_error = Some(format!("Message was not confirmed: {message}"));
        }
        if self.pending_create.take().is_some() {
            self.create_error = Some(format!("Agent creation interrupted: {message}"));
        }
    }

    fn restore_draft(&mut self, text: String) {
        if self.composer_draft.trim().is_empty() {
            self.composer_draft = text;
        } else if self.composer_draft != text {
            self.composer_draft = format!("{text}\n{}", self.composer_draft);
        }
    }

    pub fn selected_agent(&self) -> Option<&AgentSnapshot> {
        let id = self.selected_agent_id.as_deref()?;
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn selected_agent_permissions(&self) -> &[AgentPermissionRequest] {
        self.selected_agent_id
            .as_deref()
            .and_then(|id| self.permissions_by_agent.get(id))
            .map_or(&[], Vec::as_slice)
    }

    /// Selects an agent, subscribes to its live timeline, and fetches recent history.
    pub fn select_agent(&mut self, agent_id: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.selected_agent_id = Some(agent_id.to_owned());
        self.timeline_rows.clear();
        self.timeline_loading = true;
        self.timeline_has_older = false;
        self.timeline_start_cursor = None;
        self.timeline_end_cursor = None;
        self.timeline_error = None;
        self.send_error = None;
        self.queued_live_items.clear();

        if !self.connection.is_connected() {
            self.timeline_loading = false;
            return out;
        }

        let sub_req = self.next_request_id("sub");
        out.push(build_subscribe_timeline(&sub_req, &[agent_id.to_owned()]));

        let fetch_req = self.next_request_id("tl");
        self.timeline_request_id = Some(fetch_req.clone());
        out.push(build_fetch_timeline(&fetch_req, agent_id, None, 100));

        if self
            .agents
            .iter()
            .any(|a| a.id == agent_id && a.requires_attention == Some(true))
        {
            out.push(build_clear_attention(agent_id));
        }

        out
    }

    /// Requests an older page of timeline history for the currently selected agent.
    pub fn load_older_timeline(&mut self) -> Vec<String> {
        let Some(agent_id) = self.selected_agent_id.clone() else {
            return Vec::new();
        };
        let Some(before) = self.timeline_start_cursor.clone() else {
            return Vec::new();
        };
        if !self.connection.is_connected()
            || self.timeline_loading
            || self.timeline_older_request_id.is_some()
        {
            return Vec::new();
        }
        let req_id = self.next_request_id("tl-older");
        self.timeline_older_request_id = Some(req_id.clone());
        vec![build_fetch_timeline(&req_id, &agent_id, Some(&before), 100)]
    }

    /// Reloads the current agent's timeline from the tail.
    pub fn reload_selected_timeline(&mut self) -> Vec<String> {
        let Some(agent_id) = self.selected_agent_id.clone() else {
            return Vec::new();
        };
        if !self.connection.is_connected() {
            return Vec::new();
        }
        self.timeline_loading = true;
        self.timeline_error = None;
        self.queued_live_items.clear();
        let req_id = self.next_request_id("tl");
        self.timeline_request_id = Some(req_id.clone());
        vec![build_fetch_timeline(&req_id, &agent_id, None, 100)]
    }

    /// Sends the current composer draft to the selected agent.
    ///
    /// Keeps the text in `pending_send` so any rejection or disconnect restores the draft.
    pub fn send_composer_message(&mut self) -> Vec<String> {
        let text = self.composer_draft.trim().to_owned();
        if text.is_empty() || self.pending_send.is_some() {
            return Vec::new();
        }
        let Some(agent_id) = self.selected_agent_id.clone() else {
            self.send_error = Some("Select an agent before sending a message.".into());
            return Vec::new();
        };
        if !self.connection.is_connected() {
            self.send_error = Some("Not connected to a Paseo server.".into());
            return Vec::new();
        }

        let req_id = self.next_request_id("send");
        let client_msg_id = self.next_request_id("msg");
        let original_draft = std::mem::take(&mut self.composer_draft);
        self.send_error = None;
        self.pending_send = Some(PendingSend {
            request_id: req_id.clone(),
            agent_id: agent_id.clone(),
            text: original_draft,
        });
        vec![build_send_message(
            &req_id,
            &agent_id,
            &text,
            &client_msg_id,
            "queue",
        )]
    }

    /// Cancels the active turn of the currently selected agent.
    pub fn cancel_selected_agent(&mut self) -> Vec<String> {
        let Some(agent_id) = self.selected_agent_id.clone() else {
            return Vec::new();
        };
        if !self.connection.is_connected() {
            return Vec::new();
        }
        let req_id = self.next_request_id("cancel");
        self.pending_cancel_request_id = Some(req_id.clone());
        vec![build_cancel_agent(&req_id, &agent_id)]
    }

    /// Responds to a pending permission request on an agent.
    pub fn respond_permission(
        &mut self,
        agent_id: &str,
        request_id: &str,
        answer: PermissionAnswer,
    ) -> Vec<String> {
        if !self.connection.is_connected() {
            self.last_notice = Some("Cannot answer permission while disconnected.".into());
            return Vec::new();
        }
        if let Some(list) = self.permissions_by_agent.get_mut(agent_id) {
            list.retain(|req| req.id != request_id);
        }
        vec![build_permission_response(agent_id, request_id, &answer)]
    }

    /// Creates a new agent in a workspace or directory.
    pub fn create_agent(&mut self, params: CreateAgentParams) -> Vec<String> {
        if !self.connection.is_connected() {
            self.create_error = Some("Not connected to a Paseo server.".into());
            return Vec::new();
        }
        if params.provider.trim().is_empty() {
            self.create_error = Some("Select a provider.".into());
            return Vec::new();
        }
        if params.cwd.trim().is_empty() {
            self.create_error = Some("Enter a working directory for the new agent.".into());
            return Vec::new();
        }
        let req_id = self.next_request_id("create");
        self.create_error = None;
        self.pending_create = Some(PendingCreate {
            request_id: req_id.clone(),
        });
        vec![build_create_agent(&req_id, &params)]
    }

    /// Builds a periodic session ping frame while connected.
    pub fn build_ping(&mut self, now_ms: u64) -> Option<String> {
        if !self.connection.is_connected() {
            return None;
        }
        let req_id = self.next_request_id("ping");
        Some(build_session_ping(&req_id, now_ms))
    }

    /// Processes a raw JSON text frame from the Paseo daemon and returns any follow-up frames.
    pub fn receive_text(&mut self, raw: &str) -> Vec<String> {
        let Ok(frame) = serde_json::from_str::<Value>(raw) else {
            return Vec::new();
        };
        self.receive_frame(&frame)
    }

    /// Processes a parsed JSON frame from the Paseo daemon and returns any follow-up frames.
    pub fn receive_frame(&mut self, frame: &Value) -> Vec<String> {
        let mut out = Vec::new();
        if frame["type"] == "hello.rejected" {
            let err = hello_rejection_message(frame);
            self.connection = ConnectionState::Error(err);
            return out;
        }

        let msg = &frame["message"];
        let msg_type = msg["type"].as_str().unwrap_or_default();
        let payload = &msg["payload"];

        match msg_type {
            "status" if payload["status"] == "server_info" => {
                let first_connect = !self.connection.is_connected();
                if let Ok(info) = ServerInfo::deserialize(payload) {
                    self.server_info = Some(info);
                }
                self.connection = ConnectionState::Connected;
                if first_connect {
                    let ev_req = self.next_request_id("events");
                    let ws_req = self.next_request_id("workspaces");
                    let ag_req = self.next_request_id("agents");
                    let prov_req = self.next_request_id("providers");
                    out.push(build_set_event_subscriptions(&ev_req));
                    out.push(build_fetch_workspaces(&ws_req));
                    out.push(build_fetch_agents(&ag_req));
                    out.push(build_get_providers_snapshot(&prov_req));
                    if let Some(selected) = self.selected_agent_id.clone() {
                        out.extend(self.select_agent(&selected));
                    }
                }
            }
            "fetch_workspaces_response" => {
                let prev = self.workspaces_subscription_id.clone();
                if let Some(next) = self.track_subscription(prev, payload, &mut out) {
                    self.workspaces_subscription_id = Some(next);
                }
                if let Some(entries) = payload["entries"].as_array() {
                    self.workspaces = entries
                        .iter()
                        .filter_map(|v| WorkspaceDescriptor::deserialize(v).ok())
                        .filter(|w| !w.id.is_empty() && w.archiving_at.is_none())
                        .collect();
                    self.sort_workspaces();
                }
            }
            "workspace_update" => {
                let kind = payload["kind"].as_str().unwrap_or_default();
                if kind == "upsert" {
                    if let Ok(ws) = WorkspaceDescriptor::deserialize(&payload["workspace"])
                        && !ws.id.is_empty()
                    {
                        self.workspaces.retain(|old| old.id != ws.id);
                        if ws.archiving_at.is_none() {
                            self.workspaces.push(ws);
                            self.sort_workspaces();
                        }
                    }
                } else if kind == "remove"
                    && let Some(id) = payload["id"].as_str()
                {
                    self.workspaces.retain(|w| w.id != id);
                }
            }
            "fetch_agents_response" => {
                let prev = self.agents_subscription_id.clone();
                if let Some(next) = self.track_subscription(prev, payload, &mut out) {
                    self.agents_subscription_id = Some(next);
                }
                if let Some(err) = payload["error"].as_str() {
                    self.last_notice = Some(err.to_owned());
                    return out;
                }
                if let Some(entries) = payload["entries"].as_array() {
                    self.agents.clear();
                    self.permissions_by_agent.clear();
                    for entry in entries {
                        let agent_val = entry.get("agent").unwrap_or(entry);
                        if let Ok(agent) = AgentSnapshot::deserialize(agent_val) {
                            self.upsert_agent(agent);
                        }
                    }
                    self.sort_agents();
                }
            }
            "agent_update" => {
                let kind = payload["kind"].as_str().unwrap_or_default();
                if kind == "remove" {
                    if let Some(id) = payload["agentId"].as_str() {
                        self.remove_agent(id);
                    }
                } else if let Ok(agent) = AgentSnapshot::deserialize(&payload["agent"]) {
                    self.upsert_agent(agent);
                    self.sort_agents();
                }
            }
            "agent_status" => {
                if let Ok(agent) = AgentSnapshot::deserialize(&payload["info"]) {
                    self.upsert_agent(agent);
                    self.sort_agents();
                }
            }
            "agent_archived" | "agent_deleted" => {
                if let Some(id) = payload["agentId"].as_str() {
                    self.remove_agent(id);
                }
            }
            "get_providers_snapshot_response" | "providers_snapshot_update" => {
                if let Some(entries) = payload["entries"].as_array() {
                    self.providers = entries
                        .iter()
                        .filter_map(|v| ProviderSnapshotEntry::deserialize(v).ok())
                        .filter(|p| !p.provider.is_empty() && p.enabled != Some(false))
                        .collect();
                }
            }
            "agent.timeline.set_subscription.response" => {
                let prev = self.timeline_subscription_id.clone();
                if let Some(next) = self.track_subscription(prev, payload, &mut out) {
                    self.timeline_subscription_id = Some(next);
                }
                if let Some(err) = payload["error"].as_str() {
                    self.timeline_error = Some(err.to_owned());
                }
            }
            "fetch_agent_timeline_response" => {
                self.handle_timeline_response(payload);
            }
            "agent_stream" => {
                self.handle_agent_stream(payload);
            }
            "agent.timeline.replacement" | "agent.timeline.rewind" => {
                if payload["agentId"].as_str() == self.selected_agent_id.as_deref() {
                    out.extend(self.reload_selected_timeline());
                }
            }
            "send_agent_message_response" => {
                let req_id = payload["requestId"].as_str();
                if self
                    .pending_send
                    .as_ref()
                    .is_some_and(|p| Some(p.request_id.as_str()) == req_id)
                {
                    let pending = self.pending_send.take().unwrap();
                    let accepted = payload["accepted"].as_bool() != Some(false);
                    if !accepted {
                        self.restore_draft(pending.text);
                        self.send_error = Some(
                            payload["error"]
                                .as_str()
                                .unwrap_or("Message was rejected by the daemon.")
                                .to_owned(),
                        );
                    }
                }
            }
            "cancel_agent_response" => {
                let req_id = payload["requestId"].as_str();
                if self
                    .pending_cancel_request_id
                    .as_deref()
                    .is_some_and(|id| Some(id) == req_id)
                {
                    self.pending_cancel_request_id = None;
                }
                let rejected = payload["accepted"].as_bool() == Some(false);
                if let Some(err) = payload["error"].as_str().filter(|s| !s.is_empty()) {
                    self.last_notice = Some(err.to_owned());
                } else if rejected {
                    self.last_notice = Some("The daemon refused to stop the agent.".into());
                }
            }
            "agent_permission_request" => {
                let agent_id = payload["agentId"].as_str().unwrap_or_default();
                if !agent_id.is_empty()
                    && let Ok(req) = AgentPermissionRequest::deserialize(&payload["request"])
                {
                    self.push_permission(agent_id, req);
                }
            }
            "agent_permission_resolved" => {
                if let (Some(agent_id), Some(req_id)) = (
                    payload["agentId"].as_str(),
                    payload["requestId"].as_str(),
                ) {
                    self.resolve_permission(agent_id, req_id);
                }
            }
            "agent.create.response" => {
                let req_id = payload["requestId"].as_str();
                if self
                    .pending_create
                    .as_ref()
                    .is_some_and(|p| Some(p.request_id.as_str()) == req_id)
                {
                    self.pending_create = None;
                }
                if let Ok(agent) = AgentSnapshot::deserialize(&payload["agent"])
                    && !agent.id.is_empty()
                {
                    let new_id = agent.id.clone();
                    self.upsert_agent(agent);
                    self.sort_agents();
                    self.create_error = None;
                    out.extend(self.select_agent(&new_id));
                } else {
                    self.create_error = Some(
                        payload["error"]
                            .as_str()
                            .unwrap_or("Failed to create agent.")
                            .to_owned(),
                    );
                }
            }
            "rpc_error" => {
                let req_id = payload["requestId"].as_str();
                let reason = payload["error"]
                    .as_str()
                    .or_else(|| payload["message"].as_str())
                    .unwrap_or("Daemon request failed.")
                    .to_owned();
                if self
                    .pending_send
                    .as_ref()
                    .is_some_and(|p| Some(p.request_id.as_str()) == req_id)
                {
                    let pending = self.pending_send.take().unwrap();
                    self.restore_draft(pending.text);
                    self.send_error = Some(reason);
                } else if self
                    .pending_create
                    .as_ref()
                    .is_some_and(|p| Some(p.request_id.as_str()) == req_id)
                {
                    self.pending_create = None;
                    self.create_error = Some(reason);
                } else {
                    self.last_notice = Some(reason);
                }
            }
            _ => {}
        }

        out
    }

    fn track_subscription(
        &mut self,
        previous: Option<String>,
        payload: &Value,
        out: &mut Vec<String>,
    ) -> Option<String> {
        let next = payload["subscriptionId"].as_str()?.to_owned();
        if let Some(old) = previous
            && old != next
        {
            let req = self.next_request_id("rel");
            out.push(build_release_subscription(&req, &old));
        }
        Some(next)
    }

    fn upsert_agent(&mut self, agent: AgentSnapshot) {
        if agent.id.is_empty() {
            return;
        }
        let id = agent.id.clone();
        self.agents.retain(|old| old.id != id);
        if agent.archived_at.is_some() {
            self.permissions_by_agent.remove(&id);
            return;
        }
        if let Some(perms) = agent.pending_permissions.as_ref() {
            if perms.is_empty() {
                self.permissions_by_agent.remove(&id);
            } else {
                self.permissions_by_agent.insert(id, perms.clone());
            }
        }
        self.agents.push(agent);
    }

    fn remove_agent(&mut self, id: &str) {
        self.agents.retain(|a| a.id != id);
        self.permissions_by_agent.remove(id);
        if self.selected_agent_id.as_deref() == Some(id) {
            self.selected_agent_id = None;
            self.timeline_rows.clear();
            self.timeline_loading = false;
        }
    }

    fn push_permission(&mut self, agent_id: &str, req: AgentPermissionRequest) {
        if req.id.is_empty() {
            return;
        }
        let list = self
            .permissions_by_agent
            .entry(agent_id.to_owned())
            .or_default();
        list.retain(|existing| existing.id != req.id);
        list.push(req);
    }

    fn resolve_permission(&mut self, agent_id: &str, request_id: &str) {
        if let Some(list) = self.permissions_by_agent.get_mut(agent_id) {
            list.retain(|req| req.id != request_id);
        }
    }

    fn sort_workspaces(&mut self) {
        self.workspaces
            .sort_by(|a, b| b.sort_key().cmp(a.sort_key()).then_with(|| a.id.cmp(&b.id)));
    }

    fn sort_agents(&mut self) {
        self.agents
            .sort_by(|a, b| b.sort_key().cmp(a.sort_key()).then_with(|| a.id.cmp(&b.id)));
    }

    fn handle_timeline_response(&mut self, payload: &Value) {
        let req_id = payload["requestId"].as_str();
        let agent_id = payload["agentId"].as_str().unwrap_or_default();
        if Some(agent_id) != self.selected_agent_id.as_deref() {
            return;
        }

        let is_older = self
            .timeline_older_request_id
            .as_deref()
            .is_some_and(|id| Some(id) == req_id);
        let is_current = self
            .timeline_request_id
            .as_deref()
            .is_some_and(|id| Some(id) == req_id);

        if !is_older && !is_current {
            return;
        }
        if is_older {
            self.timeline_older_request_id = None;
        } else {
            self.timeline_request_id = None;
            self.timeline_loading = false;
        }

        if let Some(err) = payload["error"].as_str() {
            self.timeline_error = Some(err.to_owned());
            return;
        }

        let entries: Vec<TimelineEntryPayload> = payload["entries"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| TimelineEntryPayload::deserialize(v).ok())
                    .collect()
            })
            .unwrap_or_default();

        let start = TimelineCursor::deserialize(&payload["startCursor"]).ok();
        let end = TimelineCursor::deserialize(&payload["endCursor"]).ok();
        let has_older = payload["hasOlder"].as_bool().unwrap_or(false);

        if is_older {
            let mut older_rows = Vec::with_capacity(entries.len());
            for entry in entries {
                if let Some(row) = TimelineRow::from_item(entry.item, entry.timestamp) {
                    older_rows.push(row);
                }
            }
            older_rows.append(&mut self.timeline_rows);
            self.timeline_rows = older_rows;
            if start.is_some() {
                self.timeline_start_cursor = start;
            }
            self.timeline_has_older = has_older;
        } else {
            self.timeline_rows.clear();
            for entry in entries {
                self.apply_timeline_item(entry.item, entry.timestamp, None);
            }
            self.timeline_start_cursor = start;
            self.timeline_end_cursor = end;
            self.timeline_has_older = has_older;

            let buffered = std::mem::take(&mut self.queued_live_items);
            for live in buffered {
                self.apply_timeline_item(live.item, live.timestamp, live.cursor);
            }
        }
    }

    fn handle_agent_stream(&mut self, payload: &Value) {
        let agent_id = payload["agentId"].as_str().unwrap_or_default();
        if agent_id.is_empty() {
            return;
        }
        let timestamp = payload["timestamp"].as_str().unwrap_or_default().to_owned();
        let cursor = TimelineCursor::deserialize(payload).ok();
        let event = &payload["event"];
        let ev_type = event["type"].as_str().unwrap_or_default();

        match ev_type {
            "timeline" => {
                if Some(agent_id) != self.selected_agent_id.as_deref() {
                    return;
                }
                if let Ok(item) = TimelineItem::deserialize(&event["item"]) {
                    if self.timeline_loading {
                        self.queued_live_items.push(QueuedLiveItem {
                            item,
                            timestamp,
                            cursor,
                        });
                    } else {
                        self.apply_timeline_item(item, timestamp, cursor);
                    }
                }
            }
            "permission_requested" => {
                if let Ok(req) = AgentPermissionRequest::deserialize(&event["request"]) {
                    self.push_permission(agent_id, req);
                }
            }
            "permission_resolved" => {
                if let Some(req_id) = event["requestId"].as_str() {
                    self.resolve_permission(agent_id, req_id);
                }
            }
            "turn_completed" | "turn_canceled" => {
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id)
                    && agent.status == "running"
                {
                    agent.status = "idle".into();
                }
            }
            "turn_failed" => {
                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id) {
                    agent.status = "error".into();
                    if let Some(err) = event["error"].as_str() {
                        agent.last_error = Some(err.to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    fn apply_timeline_item(
        &mut self,
        item: TimelineItem,
        timestamp: String,
        cursor: Option<TimelineCursor>,
    ) {
        if let Some(at) = cursor {
            if self
                .timeline_end_cursor
                .as_ref()
                .is_some_and(|end| end.epoch == at.epoch && at.seq <= end.seq)
            {
                return;
            }
            self.timeline_end_cursor = Some(at);
        }

        match item {
            TimelineItem::AssistantMessage { text, message_id } => {
                let merge_idx = match message_id.as_deref() {
                    Some(mid) => self.timeline_rows.iter().rposition(|row| {
                        matches!(
                            row,
                            TimelineRow::Assistant {
                                message_id: Some(existing),
                                ..
                            } if existing == mid
                        )
                    }),
                    None => self
                        .timeline_rows
                        .len()
                        .checked_sub(1)
                        .filter(|&idx| {
                            matches!(
                                self.timeline_rows[idx],
                                TimelineRow::Assistant {
                                    message_id: None,
                                    ..
                                }
                            )
                        }),
                };
                if let Some(idx) = merge_idx
                    && let TimelineRow::Assistant {
                        text: existing,
                        timestamp: ts,
                        ..
                    } = &mut self.timeline_rows[idx]
                {
                    existing.push_str(&text);
                    if !timestamp.is_empty() {
                        *ts = timestamp;
                    }
                    return;
                }
                self.timeline_rows.push(TimelineRow::Assistant {
                    text,
                    message_id,
                    timestamp,
                });
            }
            TimelineItem::Reasoning { text } => {
                if text.is_empty() {
                    return;
                }
                if let Some(TimelineRow::Reasoning {
                    text: existing,
                    timestamp: ts,
                    ..
                }) = self.timeline_rows.last_mut()
                {
                    existing.push_str(&text);
                    if !timestamp.is_empty() {
                        *ts = timestamp;
                    }
                    return;
                }
                self.timeline_rows.push(TimelineRow::Reasoning {
                    text,
                    expanded: false,
                    timestamp,
                });
            }
            TimelineItem::ToolCall {
                call_id,
                name,
                mcp,
                status,
                error,
                detail,
            } => {
                let Some(next_row) = TimelineRow::from_item(
                    TimelineItem::ToolCall {
                        call_id: call_id.clone(),
                        name,
                        mcp,
                        status,
                        error,
                        detail,
                    },
                    timestamp,
                ) else {
                    return;
                };
                if !call_id.is_empty()
                    && let Some(existing) = self.timeline_rows.iter_mut().rev().find(|row| {
                        matches!(row, TimelineRow::ToolCall { call_id: id, .. } if id == &call_id)
                    })
                {
                    let was_expanded = matches!(
                        existing,
                        TimelineRow::ToolCall { expanded: true, .. }
                    );
                    *existing = next_row;
                    if let TimelineRow::ToolCall { expanded, .. } = existing {
                        *expanded = was_expanded;
                    }
                    return;
                }
                self.timeline_rows.push(next_row);
            }
            other => {
                if let Some(row) = TimelineRow::from_item(other, timestamp) {
                    self.timeline_rows.push(row);
                }
            }
        }
    }

    /// Returns effective status for an agent, incorporating tracked pending permissions.
    pub fn agent_status(&self, agent: &AgentSnapshot) -> AgentStatus {
        if self
            .permissions_by_agent
            .get(&agent.id)
            .is_some_and(|list| !list.is_empty())
        {
            return AgentStatus::NeedsInput;
        }
        agent.parsed_status()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session_event(msg_type: &str, payload: Value) -> Value {
        json!({
            "type": "session",
            "message": {
                "type": msg_type,
                "payload": payload,
            }
        })
    }

    #[test]
    fn server_info_bootstraps_directory_and_providers() {
        let mut s = Session::default();
        s.begin_connecting();
        let out = s.receive_frame(&session_event(
            "status",
            json!({
                "status": "server_info",
                "serverId": "srv-1",
                "hostname": "devbox",
                "version": "0.23.2"
            }),
        ));
        assert!(s.connection.is_connected());
        assert_eq!(s.server_info.as_ref().unwrap().hostname, "devbox");
        assert_eq!(out.len(), 4);
        assert!(out[0].contains("session.events.set_subscription.request"));
        assert!(out[1].contains("fetch_workspaces_request"));
        assert!(out[2].contains("fetch_agents_request"));
        assert!(out[3].contains("get_providers_snapshot_request"));
    }

    #[test]
    fn ignores_late_timeline_pages_after_switching_agents() {
        let mut s = Session::default();
        s.connection = ConnectionState::Connected;

        let _ = s.select_agent("ag-1");
        let stale_req = s.timeline_request_id.clone().unwrap();

        let _ = s.select_agent("ag-2");
        let current_req = s.timeline_request_id.clone().unwrap();

        s.receive_frame(&session_event(
            "fetch_agent_timeline_response",
            json!({
                "requestId": stale_req,
                "agentId": "ag-1",
                "entries": [{ "item": { "type": "user_message", "text": "stale" } }]
            }),
        ));
        assert!(s.timeline_loading);
        assert!(s.timeline_rows.is_empty());

        s.receive_frame(&session_event(
            "fetch_agent_timeline_response",
            json!({
                "requestId": current_req,
                "agentId": "ag-2",
                "entries": [{ "item": { "type": "user_message", "text": "fresh" } }],
                "endCursor": { "epoch": "e1", "seq": 5 }
            }),
        ));
        assert!(!s.timeline_loading);
        assert_eq!(s.timeline_rows.len(), 1);
        assert!(matches!(
            &s.timeline_rows[0],
            TimelineRow::User { text, .. } if text == "fresh"
        ));
    }

    #[test]
    fn streams_deltas_and_updates_tool_calls_in_place() {
        let mut s = Session::default();
        s.connection = ConnectionState::Connected;
        let _ = s.select_agent("ag-1");
        let req = s.timeline_request_id.clone().unwrap();

        s.receive_frame(&session_event(
            "fetch_agent_timeline_response",
            json!({
                "requestId": req,
                "agentId": "ag-1",
                "entries": [],
                "endCursor": { "epoch": "e1", "seq": 1 }
            }),
        ));

        s.receive_frame(&session_event(
            "agent_stream",
            json!({
                "agentId": "ag-1",
                "epoch": "e1",
                "seq": 2,
                "event": { "type": "timeline", "item": { "type": "assistant_message", "messageId": "m1", "text": "Hello " } }
            }),
        ));
        s.receive_frame(&session_event(
            "agent_stream",
            json!({
                "agentId": "ag-1",
                "epoch": "e1",
                "seq": 3,
                "event": { "type": "timeline", "item": { "type": "assistant_message", "messageId": "m1", "text": "world!" } }
            }),
        ));
        // Duplicate seq must be ignored
        s.receive_frame(&session_event(
            "agent_stream",
            json!({
                "agentId": "ag-1",
                "epoch": "e1",
                "seq": 3,
                "event": { "type": "timeline", "item": { "type": "assistant_message", "messageId": "m1", "text": "world!" } }
            }),
        ));
        assert_eq!(s.timeline_rows.len(), 1);
        assert!(matches!(
            &s.timeline_rows[0],
            TimelineRow::Assistant { text, .. } if text == "Hello world!"
        ));

        s.receive_frame(&session_event(
            "agent_stream",
            json!({
                "agentId": "ag-1",
                "epoch": "e1",
                "seq": 4,
                "event": { "type": "timeline", "item": { "type": "tool_call", "callId": "c1", "name": "bash", "status": "running" } }
            }),
        ));
        s.receive_frame(&session_event(
            "agent_stream",
            json!({
                "agentId": "ag-1",
                "epoch": "e1",
                "seq": 5,
                "event": { "type": "timeline", "item": { "type": "tool_call", "callId": "c1", "name": "bash", "status": "completed" } }
            }),
        ));
        assert_eq!(s.timeline_rows.len(), 2);
        assert!(matches!(
            &s.timeline_rows[1],
            TimelineRow::ToolCall { status, .. } if status == "completed"
        ));
    }

    #[test]
    fn restores_composer_draft_on_send_rejection_and_disconnect() {
        let mut s = Session::default();
        s.connection = ConnectionState::Connected;
        s.selected_agent_id = Some("ag-1".into());
        s.composer_draft = "Keep this draft".into();

        let sent = s.send_composer_message();
        assert_eq!(sent.len(), 1);
        assert!(s.composer_draft.is_empty());
        let req_id = s.pending_send.as_ref().unwrap().request_id.clone();

        s.receive_frame(&session_event(
            "send_agent_message_response",
            json!({
                "requestId": req_id,
                "accepted": false,
                "error": "agent closed"
            }),
        ));
        assert_eq!(s.composer_draft, "Keep this draft");
        assert_eq!(s.send_error.as_deref(), Some("agent closed"));
        assert!(s.pending_send.is_none());

        // Also test disconnect while pending
        let sent2 = s.send_composer_message();
        assert_eq!(sent2.len(), 1);
        assert!(s.composer_draft.is_empty());
        s.handle_disconnect(Some(1006), "connection dropped");
        assert_eq!(s.composer_draft, "Keep this draft");
        assert!(s.send_error.as_deref().unwrap().contains("connection dropped"));
    }

    #[test]
    fn tracks_permissions_and_create_agent_selection() {
        let mut s = Session::default();
        s.connection = ConnectionState::Connected;

        s.receive_frame(&session_event(
            "fetch_agents_response",
            json!({
                "entries": [{ "agent": { "id": "ag-1", "cwd": "/repo", "status": "running" } }]
            }),
        ));
        s.receive_frame(&session_event(
            "agent_permission_request",
            json!({
                "agentId": "ag-1",
                "request": { "id": "perm-1", "name": "bash", "title": "Run tests" }
            }),
        ));
        assert_eq!(s.agent_status(&s.agents[0]), AgentStatus::NeedsInput);
        let resp = s.respond_permission(
            "ag-1",
            "perm-1",
            PermissionAnswer::Allow { action_id: None },
        );
        assert_eq!(resp.len(), 1);
        assert!(s.permissions_by_agent["ag-1"].is_empty());

        let create = s.create_agent(CreateAgentParams {
            provider: "claude".into(),
            cwd: "/repo".into(),
            workspace_id: Some("wks-1".into()),
            title: None,
            initial_prompt: Some("Hi".into()),
        });
        assert_eq!(create.len(), 1);
        let req_id = s.pending_create.as_ref().unwrap().request_id.clone();

        let follow_up = s.receive_frame(&session_event(
            "agent.create.response",
            json!({
                "requestId": req_id,
                "agent": { "id": "ag-new", "cwd": "/repo", "workspaceId": "wks-1", "status": "running" }
            }),
        ));
        assert_eq!(s.selected_agent_id.as_deref(), Some("ag-new"));
        assert!(follow_up.iter().any(|f| f.contains("fetch_agent_timeline_request")));
    }

    #[test]
    fn reconnect_re_subscribes_selected_agent_and_cancel_handles_rejection() {
        let mut s = Session::default();
        s.connection = ConnectionState::Connected;
        let _ = s.select_agent("ag-9");
        let cancel_frames = s.cancel_selected_agent();
        assert_eq!(cancel_frames.len(), 1);
        let cancel_req = s.pending_cancel_request_id.clone().unwrap();
        s.receive_frame(&session_event(
            "cancel_agent_response",
            json!({ "requestId": cancel_req, "accepted": false, "error": "already idle" }),
        ));
        assert_eq!(s.last_notice.as_deref(), Some("already idle"));
        assert!(s.pending_cancel_request_id.is_none());

        s.handle_disconnect(Some(1006), "network reset");
        assert!(matches!(s.connection, ConnectionState::Error(_)));
        s.begin_connecting();
        let out = s.receive_frame(&session_event(
            "status",
            json!({ "status": "server_info", "hostname": "srv", "version": "0.23.2" }),
        ));
        assert!(s.connection.is_connected());
        assert!(out.iter().any(|f| f.contains("agent.timeline.set_subscription.request")));
        assert!(out.iter().any(|f| f.contains("fetch_agent_timeline_request")));
    }
}
