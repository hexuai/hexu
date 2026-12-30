//! Requests whose answers go back as the daemon sent them, together with what was asked.

use crate::loss::Removal;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum CommandTarget {
    Agent(String),
    Draft {
        provider: String,
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        mode_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        thinking_option_id: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RenameTarget {
    Agent(String),
    Workspace(String),
    /// Gives a terminal a name that its programs cannot change.
    Terminal(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseCompactMode {
    Checkpoint,
    Vacuum,
}

impl DatabaseCompactMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checkpoint => "checkpoint",
            Self::Vacuum => "vacuum",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    PairingOffer(u64),
    PluginRegistry,
    CheckPluginUpdates,
    UpdatePlugin { id: String, proposal: Value },
    InstallPlugin(String),
    EnablePluginsForManager(String),
    InstallManager(String),
    /// Keep a typed command locally until the plugin answers.
    Daybreak { agent_id: String, value: bool, command: Option<String>, seq: u64 },
    /// The messages waiting for an agent, and every change of them from now on.
    Queue { agent_id: String },
    /// Takes a waiting message back, into the message box if it is to be edited.
    WithdrawQueued { agent_id: String, message_id: String, edit: bool, fallback_text: Option<String> },
    /// Sends a waiting message now.
    PromoteQueued { agent_id: String, message_id: String, interrupt: bool },
    Commands(CommandTarget),
    /// Files and folders in `cwd` that match `query`.
    Files { cwd: String, query: String },
    /// Where the history of an agent has `query`, from `cursor` on.
    FindInHistory { agent_id: String, query: String, cursor: Option<u64> },
    SearchConversation { agent_id: String, query: String, generation: u64 },
    /// What an archive of the workspaces would stop or delete, for a removal that waits for it.
    InspectArchive { removal: Removal, workspace_ids: Vec<String> },
    /// Archives a workspace. The warnings of the daemon stop it unless it is forced.
    ArchiveWorkspace { workspace_id: String, force: bool },
    UndoArchive { workspace_id: String },
    /// Takes a project off the list and archives its workspaces. Lost work stops it unless it is forced.
    RemoveProject { project_id: String, force: bool },
    /// The shells and watches an agent left running.
    BackgroundWork { agent_id: String },
    StopBackgroundWork { agent_id: String, item_id: String, stop_token: String },
    Rename { target: RenameTarget, name: String },
    /// Sessions of a provider that Paseo does not list, for the search that `generation` counts.
    ImportableSessions { provider: String, cwd: Option<String>, query: String, limit: u32, generation: u64 },
    /// Makes an agent of a session, in the workspace of its folder unless one is given. `key` is how
    /// the page knows it.
    ImportSession { key: String, provider: String, handle: String, cwd: String, workspace_id: Option<String> },
    /// Runs safe SQLite maintenance on the daemon's `paseo.db`.
    CompactDaemonDatabase { mode: DatabaseCompactMode },
    SpydrWorktree { cwd: String, project_id: Option<String>, branch: String },
    /// Adds or looks up the directory project used to group Bug Reports workspaces.
    BugTriageAddProject { cwd: String },
    /// Sets the custom name of the Bug Reports project (e.g. `"TurboPaseo Bug Triage"`).
    BugTriageRenameProject { project_id: String, name: String },
    /// Creates a dedicated workspace for a single bug case inside the Bug Reports project.
    BugTriageCreateWorkspace { case_id: String, project_id: String, path: String, title: String },
    /// Updates the title of an existing Bug Reports workspace when triage or issue filing refines it.
    BugTriageRenameWorkspace { workspace_id: String, title: String },
    /// Requests a short-lived ticket to open a multiplexed TCP network tunnel to the daemon.
    NetworkTunnelTicket,
}

impl Ask {
    pub fn message(&self, request_id: &str) -> String {
        let mut message = match self {
            Self::PairingOffer(_) => return crate::protocol::build_daemon_get_pairing_offer(request_id),
            Self::CheckPluginUpdates => json!({"type":"plugin.source.update.preview.request"}),
            Self::UpdatePlugin { proposal, .. } => json!({"type":"plugin.source.update.apply.request", "proposals":[proposal]}),
            Self::PluginRegistry => json!({"type": "plugin.registry.list.request"}),
            Self::InstallPlugin(source) => json!({"type": "plugin.source.install.request", "source": source}),
            Self::EnablePluginsForManager(_) => {
                return crate::protocol::build_set_daemon_config(request_id, &json!({"pluginsEnabled": true}));
            }
            Self::InstallManager(path) => json!({"type": "plugin.directory.install.request", "path": path}),
            Self::Daybreak { agent_id, value, .. } => {
                return crate::protocol::build_plugin_rpc_invoke(
                    request_id, "paseo-daybreak", "daybreak.toggle", json!({ "agentId": agent_id, "value": value }),
                );
            }
            Self::Queue { agent_id } => json!({
                "type": "agent.queue.sync.request",
                "args": { "agentId": agent_id },
                "subscribe": {},
            }),
            Self::WithdrawQueued { agent_id, message_id, .. } => json!({
                "type": "agent.queue.withdraw.request",
                "agentId": agent_id,
                "messageId": message_id,
            }),
            Self::PromoteQueued { agent_id, message_id, interrupt } => json!({
                "type": "agent.queue.promote.request",
                "agentId": agent_id,
                "messageId": message_id,
                "activeTurnBehavior": if *interrupt { "interrupt" } else { "steer" },
            }),
            Self::Commands(CommandTarget::Agent(agent_id)) => json!({
                "type": "list_commands_request",
                "agentId": agent_id,
            }),
            Self::Commands(draft @ CommandTarget::Draft { .. }) => json!({
                "type": "list_commands_request",
                "agentId": "",
                "draftConfig": draft,
            }),
            Self::Files { cwd, query } => json!({
                "type": "directory_suggestions_request",
                "cwd": cwd,
                "query": query,
                "includeFiles": true,
                "includeDirectories": true,
                "limit": 30,
            }),
            Self::FindInHistory { agent_id, query, cursor } => json!({
                "type": "agent.timeline.search.request",
                "agentId": agent_id,
                "query": query,
                "cursor": cursor,
            }),
            Self::SearchConversation { agent_id, query, .. } => json!({
                "type": "agent.timeline.search.request",
                "agentId": agent_id,
                "query": query,
                "pageSize": 1,
            }),
            Self::InspectArchive { workspace_ids, .. } => json!({
                "type": "workspace.archive.inspect.request",
                "workspaceIds": workspace_ids,
            }),
            Self::ArchiveWorkspace { workspace_id, force } => json!({
                "type": "archive_workspace_request",
                "workspaceId": workspace_id,
                "force": force.then_some(true),
            }),
            Self::UndoArchive { workspace_id } => json!({
                "type": "workspace.archive.undo.request",
                "workspaceId": workspace_id,
            }),
            Self::RemoveProject { project_id, force } => json!({
                "type": "project.remove.request",
                "projectId": project_id,
                "force": force.then_some(true),
            }),
            Self::BackgroundWork { agent_id } => json!({
                "type": "agent.background_work.list.request",
                "agentId": agent_id,
            }),
            Self::StopBackgroundWork { agent_id, item_id, stop_token } => json!({
                "type": "agent.background_work.stop.request",
                "agentId": agent_id,
                "itemId": item_id,
                "stopToken": stop_token,
            }),
            Self::Rename { target: RenameTarget::Agent(id), name } => json!({
                "type": "update_agent_request",
                "agentId": id,
                "name": name,
            }),
            Self::Rename { target: RenameTarget::Workspace(id), name } => json!({
                "type": "workspace.title.set.request",
                "workspaceId": id,
                "title": name,
            }),
            Self::Rename { target: RenameTarget::Terminal(id), name } => json!({
                "type": "terminal.rename.request",
                "terminalId": id,
                "title": name,
            }),
            Self::ImportableSessions { provider, cwd, query, limit, .. } => json!({
                "type": "fetch_recent_provider_sessions_request",
                "providers": [provider],
                "cwd": cwd,
                "query": Some(query).filter(|query| !query.is_empty()),
                "limit": limit,
            }),
            Self::ImportSession { provider, handle, cwd, workspace_id, .. } => json!({
                "type": "import_agent_request",
                "providerId": provider,
                "providerHandleId": handle,
                "cwd": cwd,
                "workspaceId": workspace_id,
            }),
            Self::CompactDaemonDatabase { mode } => json!({
                "type": "daemon.database.compact.request",
                "mode": mode.as_str(),
            }),
            Self::SpydrWorktree { cwd, project_id, branch } => {
                use crate::protocol::{CreateWorkspaceParams, WorkspaceSource, WorktreeAction, build_workspace_create};
                return build_workspace_create(request_id, &CreateWorkspaceParams {
                    source: WorkspaceSource::Worktree {
                        cwd: cwd.clone(),
                        project_id: project_id.clone(),
                        action: WorktreeAction::BranchOff,
                        ref_name: None,
                        branch_name: Some(branch.clone()),
                    },
                    title: None,
                    agent: None,
                    idempotency_key: None,
                });
            }
            Self::BugTriageAddProject { cwd } => json!({
                "type": "project.add.request",
                "cwd": cwd,
            }),
            Self::BugTriageRenameProject { project_id, name } => json!({
                "type": "project.rename.request",
                "projectId": project_id,
                "customName": name,
            }),
            Self::BugTriageCreateWorkspace { project_id, path, title, .. } => json!({
                "type": "workspace.create.request",
                "source": {
                    "kind": "directory",
                    "path": path,
                    "projectId": project_id,
                },
                "title": Some(title.trim()).filter(|title| !title.is_empty()),
            }),
            Self::BugTriageRenameWorkspace { workspace_id, title } => json!({
                "type": "workspace.title.set.request",
                "workspaceId": workspace_id,
                "title": title,
            }),
            Self::NetworkTunnelTicket => json!({
                "type": "network.tunnel.create_ticket.request",
            }),
        };
        message["requestId"] = json!(request_id);
        // The daemon takes an absent field for "not given", and refuses null.
        if let Some(fields) = message.as_object_mut() {
            fields.retain(|_, value| !value.is_null());
        }
        crate::protocol::wrap_session(message)
    }
}

/// The payload of an answer, or the reason it gives for having none.
pub fn outcome(payload: &Value) -> Result<Value, String> {
    match reply_error(payload) {
        Some(reason) => Err(reason.to_owned()),
        None => Ok(payload.clone()),
    }
}

pub(crate) fn reply_error(payload: &Value) -> Option<&str> {
    payload["error"]
        .as_str()
        .or_else(|| payload.pointer("/error/message").and_then(Value::as_str))
        .filter(|reason| !reason.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(ask: &Ask) -> Value {
        let text = ask.message("r1");
        serde_json::from_str::<Value>(&text).unwrap()["message"].clone()
    }

    #[test]
    fn plugin_updates_round_trip_the_reviewed_target() {
        let proposal = json!({"id":"tool","expected":{"revision":"1.0.0"},"target":{"version":"1.1.0"}});
        assert_eq!(sent(&Ask::CheckPluginUpdates),
            json!({"type":"plugin.source.update.preview.request","requestId":"r1"}));
        assert_eq!(sent(&Ask::UpdatePlugin {id:"tool".into(), proposal:proposal.clone()}),
            json!({"type":"plugin.source.update.apply.request","requestId":"r1","proposals":[proposal]}));
    }

    #[test]
    fn plugin_registry_requests() {
        assert_eq!(sent(&Ask::PluginRegistry), json!({"type":"plugin.registry.list.request","requestId":"r1"}));
        assert_eq!(sent(&Ask::InstallPlugin("org/tool".into())),
            json!({"type":"plugin.source.install.request","requestId":"r1","source":"org/tool"}));
    }

    #[test]
    fn a_request_leaves_out_what_it_does_not_have() {
        let find = |cursor| Ask::FindInHistory { agent_id: "a".into(), query: "fix".into(), cursor };
        assert_eq!(
            sent(&find(None)),
            json!({ "type": "agent.timeline.search.request", "requestId": "r1", "agentId": "a", "query": "fix" })
        );
        assert_eq!(sent(&find(Some(7)))["cursor"], 7);
    }

    #[test]
    fn rename_only_changes_the_target_title() {
        let rename = |target| sent(&Ask::Rename { target, name: "Plan".into() });
        assert_eq!(
            rename(RenameTarget::Agent("a".into())),
            json!({"type":"update_agent_request", "requestId":"r1", "agentId":"a", "name":"Plan"})
        );
        assert_eq!(
            rename(RenameTarget::Workspace("w".into())),
            json!({"type":"workspace.title.set.request", "requestId":"r1", "workspaceId":"w", "title":"Plan"})
        );
    }

    #[test]
    fn a_terminal_is_renamed_by_its_id() {
        let ask = Ask::Rename { target: RenameTarget::Terminal("t".into()), name: "Build".into() };
        assert_eq!(
            sent(&ask),
            json!({ "type": "terminal.rename.request", "requestId": "r1", "terminalId": "t", "title": "Build" })
        );
    }

    #[test]
    fn sessions_are_listed_and_imported_as_the_daemon_expects() {
        let list = |query: &str| Ask::ImportableSessions {
            provider: "codex".into(), cwd: None, query: query.into(), limit: 25, generation: 3,
        };
        assert_eq!(
            sent(&list("")),
            json!({ "type": "fetch_recent_provider_sessions_request", "requestId": "r1", "providers": ["codex"], "limit": 25 })
        );
        assert_eq!(sent(&list("fix"))["query"], "fix");
        let import = |workspace_id| Ask::ImportSession {
            key: "k".into(), provider: "codex".into(), handle: "h".into(), cwd: "/w".into(), workspace_id,
        };
        assert_eq!(
            sent(&import(None)),
            json!({ "type": "import_agent_request", "requestId": "r1", "providerId": "codex", "providerHandleId": "h", "cwd": "/w" })
        );
        assert_eq!(sent(&import(Some("ws".into())))["workspaceId"], "ws");
    }

    #[test]
    fn an_archive_is_forced_only_when_asked_to() {
        let archive = |force| sent(&Ask::ArchiveWorkspace { workspace_id: "w".into(), force });
        assert_eq!(archive(true)["force"], true);
        assert_eq!(archive(false).get("force"), None);
        let remove = |force| sent(&Ask::RemoveProject { project_id: "p".into(), force });
        assert_eq!(remove(true)["force"], true);
        assert_eq!(remove(false).get("force"), None);
    }

    #[test]
    fn a_waiting_message_goes_out_the_way_the_user_chose() {
        for (interrupt, expected) in [(true, "interrupt"), (false, "steer")] {
            let ask = Ask::PromoteQueued { agent_id: "a".into(), message_id: "m".into(), interrupt };
            assert_eq!(sent(&ask)["activeTurnBehavior"], expected);
        }
    }

    #[test]
    fn an_answer_with_a_reason_is_a_refusal() {
        assert_eq!(outcome(&json!({ "error": "gone" })), Err("gone".into()));
        assert_eq!(outcome(&json!({ "error": null, "commands": [] })), Ok(json!({ "error": null, "commands": [] })));
    }

    #[test]
    fn daemon_database_compact_request_serializes_mode() {
        assert_eq!(
            sent(&Ask::CompactDaemonDatabase { mode: DatabaseCompactMode::Checkpoint }),
            json!({ "type": "daemon.database.compact.request", "requestId": "r1", "mode": "checkpoint" })
        );
        assert_eq!(
            sent(&Ask::CompactDaemonDatabase { mode: DatabaseCompactMode::Vacuum }),
            json!({ "type": "daemon.database.compact.request", "requestId": "r1", "mode": "vacuum" })
        );
    }

    #[test]
    fn bug_triage_project_and_workspace_requests_serialize_wire_fields() {
        assert_eq!(
            sent(&Ask::BugTriageAddProject { cwd: "/home/user/turbopaseo-bugs".into() }),
            json!({
                "type": "project.add.request",
                "requestId": "r1",
                "cwd": "/home/user/turbopaseo-bugs",
            })
        );
        assert_eq!(
            sent(&Ask::BugTriageRenameProject {
                project_id: "prj_1".into(),
                name: "TurboPaseo Bug Triage".into(),
            }),
            json!({
                "type": "project.rename.request",
                "requestId": "r1",
                "projectId": "prj_1",
                "customName": "TurboPaseo Bug Triage",
            })
        );
        assert_eq!(
            sent(&Ask::BugTriageCreateWorkspace {
                case_id: "tpui-1".into(),
                project_id: "prj_1".into(),
                path: "/home/user/turbopaseo-bugs/tpui-1".into(),
                title: "Tab strip jumps".into(),
            }),
            json!({
                "type": "workspace.create.request",
                "requestId": "r1",
                "source": {
                    "kind": "directory",
                    "path": "/home/user/turbopaseo-bugs/tpui-1",
                    "projectId": "prj_1",
                },
                "title": "Tab strip jumps",
            })
        );
        assert_eq!(
            sent(&Ask::BugTriageCreateWorkspace {
                case_id: "tpui-1".into(),
                project_id: "prj_1".into(),
                path: "/home/user/turbopaseo-bugs/tpui-1".into(),
                title: "   ".into(),
            })
            .get("title"),
            None
        );
        assert_eq!(
            sent(&Ask::BugTriageRenameWorkspace {
                workspace_id: "wks_1".into(),
                title: "#42 Tab strip jumps".into(),
            }),
            json!({
                "type": "workspace.title.set.request",
                "requestId": "r1",
                "workspaceId": "wks_1",
                "title": "#42 Tab strip jumps",
            })
        );
    }

    #[test]
    fn network_tunnel_ticket_request_serializes_wire_type() {
        assert_eq!(
            sent(&Ask::NetworkTunnelTicket),
            json!({
                "type": "network.tunnel.create_ticket.request",
                "requestId": "r1",
            })
        );
    }
}
