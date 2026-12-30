#[cfg(test)]
mod tests;

use super::{ActiveView, AppState, ConnectionState};
use crate::client::UiCommand;
use crate::protocol::{
    AgentOptionControl, AgentSnapshot, AgentStatus, ProviderControlsKey, TimelineEntryPayload,
    TimelineItem, reconcile_provider_options,
};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How long a running agent can stay silent before the UI flags it as quiet/stalled.
pub const QUIET_WORKING_THRESHOLD_SECS: i64 = 180;
/// Client-side timeout for agent control mutations (`set_agent_model`/`mode`/`thinking`/`option`).
pub const CONTROL_REQUEST_TIMEOUT: Duration = Duration::from_secs(35);
/// Maximum cached `provider.controls.list` responses kept across draft/switch selections.
const MAX_PROVIDER_CONTROLS_CACHE: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CachedProviderControls {
    pub controls: Vec<AgentOptionControl>,
    pub default_options: serde_json::Map<String, serde_json::Value>,
    pub error: Option<String>,
}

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
    Option {
        key: String,
        label: String,
        previous: Option<serde_json::Value>,
        requested: serde_json::Value,
    },
}

impl PendingControlChange {
    fn label(&self) -> &str {
        match self {
            Self::Model { .. } => "model",
            Self::Mode { .. } => "mode",
            Self::Thinking { .. } => "thinking level",
            Self::Option { label, .. } => label.as_str(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct PendingControlRequest {
    agent_id: String,
    change: PendingControlChange,
    sent_at: Instant,
}

/// Animates status change on agent indicators.
pub(super) fn note_status(agent: &AgentSnapshot, before: AgentStatus) {
    let workspace = agent.workspace_id.as_deref();
    crate::motion::status_changed(&agent.id, workspace, before, agent.agent_status());
}


pub(super) fn timeline_item_quota_stop_at<'a>(item: &'a TimelineItem, timestamp: &'a str) -> Option<&'a str> {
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

pub(super) fn timeline_item_clears_quota_stop(item: &TimelineItem) -> bool {
    match item {
        TimelineItem::UserMessage { .. }
        | TimelineItem::ToolCall { .. }
        | TimelineItem::Error { .. } => true,
        TimelineItem::AssistantMessage { text, .. } => !text.trim().is_empty(),
        _ => false,
    }
}

pub(super) fn timeline_ended_with_quota_stop(entries: &[TimelineEntryPayload]) -> bool {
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

pub(super) fn note_quota_stop(agent: &mut AgentSnapshot, item: &TimelineItem, timestamp: &str) -> bool {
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

impl AppState {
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
    pub(super) fn is_left_out(&self, id: &str) -> bool {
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

    pub fn request_set_option(
        &mut self,
        agent_id: &str,
        key: String,
        label: String,
        value: serde_json::Value,
    ) {
        let request_id = self.next_control_request_id("opt");
        let inherited_previous = self
            .pending_control_requests
            .values()
            .filter(|p| p.agent_id == agent_id)
            .find_map(|p| match &p.change {
                PendingControlChange::Option { key: k, previous, .. } if k == &key => {
                    Some(previous.clone())
                }
                _ => None,
            });
        let info = self.agents.get_mut(agent_id).map(|entry| {
            entry.snapshot.normalize_option_controls();
            let prev = inherited_previous.unwrap_or_else(|| {
                entry
                    .snapshot
                    .options
                    .as_ref()
                    .and_then(|opts| opts.get(&key).cloned())
            });
            let ws = entry.snapshot.workspace_id.clone();
            let provider = entry.snapshot.provider.clone();
            let opts = entry.snapshot.options.get_or_insert_with(serde_json::Map::new);
            if value.is_null() {
                opts.remove(&key);
            } else {
                opts.insert(key.clone(), value.clone());
            }
            (prev, ws, provider)
        });
        let expected_provider = info.as_ref().map(|(_, _, p)| p.clone());
        if let Some((previous, workspace, _)) = info {
            self.pending_control_requests.insert(
                request_id.clone(),
                PendingControlRequest {
                    agent_id: agent_id.to_owned(),
                    change: PendingControlChange::Option {
                        key: key.clone(),
                        label,
                        previous,
                        requested: value.clone(),
                    },
                    sent_at: Instant::now(),
                },
            );
            self.mark_agent_controls_changed(agent_id, workspace.as_deref());
        }
        let features = self.features();
        let use_config_apply = features.provider_option_controls && features.agent_config_apply;
        self.send_cmd(UiCommand::SetOption {
            request_id,
            agent_id: agent_id.to_owned(),
            key,
            value,
            expected_provider,
            use_config_apply,
        });
    }

    pub fn new_workspace_controls_key(&self) -> ProviderControlsKey {
        ProviderControlsKey {
            provider: self.new_workspace.provider.clone(),
            cwd: self.new_workspace.cwd.trim().to_owned(),
            model: self.new_workspace.model.clone(),
            mode_id: self.new_workspace.mode_id.clone(),
            thinking_option_id: self.new_workspace.thinking_option_id.clone(),
        }
    }

    pub fn staged_switch_controls_key(&self, agent_id: &str) -> Option<ProviderControlsKey> {
        let sw = self.staged_switches.get(agent_id)?;
        let cwd = self
            .agents
            .get(agent_id)
            .map(|a| a.snapshot.cwd.trim().to_owned())
            .unwrap_or_default();
        Some(ProviderControlsKey {
            provider: sw.provider.clone(),
            cwd,
            model: sw.model.clone(),
            mode_id: sw.mode_id.clone(),
            thinking_option_id: sw.thinking_option_id.clone(),
        })
    }

    pub(super) fn insert_provider_controls_cache(
        &mut self,
        key: ProviderControlsKey,
        entry: CachedProviderControls,
    ) {
        if !self.provider_controls_cache.contains_key(&key) {
            if self.provider_controls_cache.len() >= MAX_PROVIDER_CONTROLS_CACHE
                && let Some(oldest) = self.provider_controls_order.pop_front()
            {
                self.provider_controls_cache.remove(&oldest);
            }
            self.provider_controls_order.push_back(key.clone());
        }
        self.provider_controls_cache.insert(key, entry);
    }

    pub fn ensure_provider_controls_loaded(
        &mut self,
        key: ProviderControlsKey,
        provider_options: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<CachedProviderControls> {
        if let Some(cached) = self.provider_controls_cache.get(&key) {
            self.provider_controls_hits = self.provider_controls_hits.saturating_add(1);
            return Some(cached.clone());
        }
        if !matches!(self.connection, ConnectionState::Connected(_)) || key.provider.is_empty() {
            return None;
        }
        if self.provider_controls_in_flight.insert(key.clone()) {
            let legacy = !self.features().provider_option_controls;
            self.send_cmd(UiCommand::ListProviderControls {
                key,
                provider_options: provider_options.clone(),
                legacy,
            });
        }
        None
    }

    pub fn reconcile_draft_options_if_cached(&mut self, previous_controls: &[AgentOptionControl]) {
        let key = self.new_workspace_controls_key();
        if let Some(cached) = self.provider_controls_cache.get(&key)
            && cached.error.is_none()
        {
            reconcile_provider_options(
                previous_controls,
                &cached.controls,
                &mut self.new_workspace.provider_options,
            );
        }
    }

    pub fn reconcile_staged_switch_options_if_cached(
        &mut self,
        agent_id: &str,
        previous_controls: &[AgentOptionControl],
    ) {
        let Some(key) = self.staged_switch_controls_key(agent_id) else {
            return;
        };
        let Some(controls) = self
            .provider_controls_cache
            .get(&key)
            .filter(|c| c.error.is_none())
            .map(|c| c.controls.clone())
        else {
            return;
        };
        if let Some(sw) = self.staged_switches.get_mut(agent_id) {
            reconcile_provider_options(previous_controls, &controls, &mut sw.provider_options);
        }
    }

    pub fn ensure_agent_controls_loaded(&mut self, agent_id: &str) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            return;
        }
        let Some(agent) = self.agents.get(agent_id) else {
            return;
        };
        let key = (agent.snapshot.provider.clone(), agent.snapshot.model.clone());
        if agent.snapshot.controls.is_some() {
            self.fetched_agent_controls.insert(agent_id.to_owned(), key);
            return;
        }
        if self.fetched_agent_controls.get(agent_id) == Some(&key) {
            return;
        }
        if self.fetched_agent_controls.len() >= 256 {
            let live: HashSet<String> = self.agents.keys().cloned().collect();
            self.fetched_agent_controls.retain(|id, _| live.contains(id));
        }
        self.fetched_agent_controls.insert(agent_id.to_owned(), key);
        self.send_cmd(UiCommand::FetchAgent {
            agent_id: agent_id.to_owned(),
        });
    }

    pub fn refresh_agent_controls(&mut self, agent_id: &str) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            return;
        }
        let Some(agent) = self.agents.get(agent_id) else {
            return;
        };
        let key = (agent.snapshot.provider.clone(), agent.snapshot.model.clone());
        self.fetched_agent_controls.insert(agent_id.to_owned(), key);
        self.send_cmd(UiCommand::FetchAgent {
            agent_id: agent_id.to_owned(),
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

    pub(super) fn finish_control_request(
        &mut self,
        request_id: &str,
        error: Option<String>,
        notice: Option<String>,
    ) {
        let Some(pending) = self.pending_control_requests.remove(request_id) else {
            return;
        };
        if let Some(error) = error {
            let label = pending.change.label().to_owned();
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
                    PendingControlChange::Option {
                        key,
                        previous,
                        requested,
                        ..
                    } => {
                        let current = entry
                            .snapshot
                            .options
                            .as_ref()
                            .and_then(|opts| opts.get(&key));
                        let matches_requested = if requested.is_null() {
                            current.is_none()
                        } else {
                            current == Some(&requested)
                        };
                        if matches_requested {
                            let opts = entry.snapshot.options.get_or_insert_with(serde_json::Map::new);
                            match previous {
                                Some(prev_val) => {
                                    opts.insert(key, prev_val);
                                }
                                None => {
                                    opts.remove(&key);
                                }
                            }
                        }
                    }
                }
                entry.snapshot.workspace_id.clone()
            });
            if let Some(workspace) = workspace {
                self.mark_agent_controls_changed(&pending.agent_id, workspace.as_deref());
            }
            self.show_toast(format!("Failed to change {label}: {error}"));
        } else {
            self.refresh_agent_controls(&pending.agent_id);
            if let Some(notice) = notice
                && !notice.trim().is_empty()
            {
                self.show_toast(notice);
            }
        }
    }

    pub fn refresh_agent_budgets(&mut self) {
        self.budget_notices = Default::default();
        if self.config.budgets.enabled() {
            self.check_agent_budgets(self.agents.keys().cloned().collect::<Vec<_>>());
        }
    }

    pub(super) fn check_agent_budgets(&mut self, ids: impl IntoIterator<Item = String>) {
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
        self.ensure_agent_controls_loaded(&agent_id);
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
}
