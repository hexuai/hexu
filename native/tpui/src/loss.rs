//! The questions before an action that stops work or deletes files.

use crate::ask::Ask;
use crate::client::UiCommand;
use crate::icons::Icon;
use crate::state::{AppState, ConnectionState, plural};
use serde_json::Value;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removal {
    Agent(String),
    Workspace(String),
    Terminal(String),
}

impl Removal {
    pub const fn verb(&self) -> &'static str {
        match self {
            Self::Agent(_) | Self::Workspace(_) => "Archive",
            Self::Terminal(_) => "Close",
        }
    }
}

/// What a removal takes away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub icon: Icon,
    pub text: String,
}

impl Loss {
    fn work(text: String) -> Self {
        Self { icon: Icon::CircleStop, text }
    }

    fn files(text: String) -> Self {
        Self { icon: Icon::Trash, text }
    }

    fn other(text: String) -> Self {
        Self { icon: Icon::TriangleAlert, text }
    }

    fn unchecked(reason: &str) -> Self {
        Self::other(format!("The workspace could not be checked: {reason}"))
    }

    /// Reads a warning of the daemon. Plugins add their own, and so may a newer daemon.
    fn read(warning: &Value) -> Self {
        let text = |at: &str| warning.pointer(at).and_then(Value::as_str);
        let count = |at: &str| warning.pointer(at).and_then(Value::as_u64).map(|n| n as usize);
        let message = text("/message").unwrap_or("The daemon has a warning without a text");
        if let Some(plugin) = text("/plugin/name") {
            return Self::other(format!("{plugin}: {message}"));
        }
        match text("/code") {
            Some("agents.running") => {
                let agents = count("/params/count").map(running_agents);
                Self::work(agents.unwrap_or_else(|| message.to_owned()))
            }
            Some("worktree.uncommitted_changes") => {
                let lines = |at| count(at).unwrap_or(0);
                let changed = line_changes(lines("/params/additions"), lines("/params/deletions"));
                let files = count("/params/files").map(|n| format!("{} will be deleted{changed}", plural(n, "uncommitted file")));
                Self::files(files.unwrap_or_else(|| message.to_owned()))
            }
            Some("directory.not_empty") => {
                let entries = count("/params/entries").map(|n| format!("{} in its folder will be deleted", plural(n, "item")));
                Self::files(entries.unwrap_or_else(|| message.to_owned()))
            }
            Some("check_failed") => Self::unchecked(message),
            _ => Self::other(message.to_owned()),
        }
    }
}

fn running_agents(count: usize) -> String {
    format!("{} will be stopped", plural(count, "running agent"))
}

fn line_changes(additions: usize, deletions: usize) -> String {
    match (additions, deletions) {
        (0, 0) => String::new(),
        (added, 0) => format!(" (+{added})"),
        (0, removed) => format!(" (−{removed})"),
        (added, removed) => format!(" (+{added} −{removed})"),
    }
}

/// What the answer to [`Ask::InspectArchive`] says about `workspace_id`.
fn read_losses(answer: &Value, workspace_id: &str) -> Vec<Loss> {
    let results = answer.get("results").and_then(Value::as_array);
    let is_it = |result: &&Value| result.get("workspaceId").and_then(Value::as_str) == Some(workspace_id);
    let Some(result) = results.and_then(|results| results.iter().find(is_it)) else {
        return vec![Loss::unchecked("the daemon does not know it")];
    };
    let warnings = result.get("warnings").and_then(Value::as_array);
    let mut losses: Vec<_> = warnings.into_iter().flatten().map(Loss::read).collect();
    losses.extend(result.get("error").and_then(Value::as_str).map(Loss::unchecked));
    losses
}

/// A question that waits for the user, or for the daemon to say whether it has to be asked.
pub struct LossQuestion {
    pub removal: Removal,
    pub name: String,
    pub losses: Vec<Loss>,
    /// When the daemon was asked what would be lost, until it answers.
    pub checking: Option<Instant>,
}

impl AppState {
    /// Archives an agent, after a question if that stops work.
    pub fn ask_to_archive_agent(&mut self, agent_id: String) {
        let losses = self.work_lost_with(&agent_id);
        if losses.is_empty() {
            self.archive_agent(agent_id);
            return;
        }
        let name = self.agents.get(&agent_id).map(|a| a.snapshot.display_title().to_owned());
        self.loss_question = Some(LossQuestion {
            removal: Removal::Agent(agent_id),
            name: name.unwrap_or_default(),
            losses,
            checking: None,
        });
    }

    /// Archives a workspace, after a question if that stops work or deletes files.
    pub fn ask_to_archive_workspace(&mut self, workspace_id: String) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.show_toast("Archive unavailable: daemon is disconnected");
            return;
        }
        let Some(workspace) = self.workspaces.get(&workspace_id) else {
            return;
        };
        let name = workspace.title_across_projects().to_owned();
        let removal = Removal::Workspace(workspace_id.clone());
        if self.features().workspace_archive_warnings {
            let checking = Some(Instant::now());
            self.loss_question = Some(LossQuestion { removal, name, losses: Vec::new(), checking });
            self.ask(Ask::InspectArchive { workspace_id });
            return;
        }
        let losses = self.seen_losses(&workspace_id);
        if losses.is_empty() {
            self.archive_workspace(workspace_id, false);
        } else {
            self.loss_question = Some(LossQuestion { removal, name, losses, checking: None });
        }
    }

    /// Closes a terminal after a question. The daemon does not say whether anything runs in it.
    pub fn ask_to_close_terminal(&mut self, terminal_id: String, name: String) {
        self.loss_question = Some(LossQuestion {
            removal: Removal::Terminal(terminal_id),
            name,
            losses: vec![Loss::work("What runs in this terminal will be stopped".to_owned())],
            checking: None,
        });
    }

    pub(crate) fn take_inspection(&mut self, workspace_id: String, output: Result<Value, String>) {
        let waits = |question: &&mut LossQuestion| {
            question.checking.is_some() && question.removal == Removal::Workspace(workspace_id.clone())
        };
        let Some(question) = self.loss_question.as_mut().filter(waits) else {
            return;
        };
        question.checking = None;
        question.losses = match output {
            Ok(answer) => read_losses(&answer, &workspace_id),
            Err(reason) => vec![Loss::unchecked(&reason)],
        };
        if question.losses.is_empty() {
            self.loss_question = None;
            self.archive_workspace(workspace_id, false);
        }
    }

    pub fn answer_loss_question(&mut self, yes: bool) {
        // Until the daemon has said what would be lost, there is nothing to agree to.
        let undecided = |question: &mut LossQuestion| !yes || question.checking.is_none();
        let Some(question) = self.loss_question.take_if(undecided).filter(|_| yes) else {
            return;
        };
        match question.removal {
            Removal::Agent(agent_id) => self.archive_agent(agent_id),
            Removal::Workspace(workspace_id) => self.archive_workspace(workspace_id, true),
            Removal::Terminal(terminal_id) => self.send_cmd(UiCommand::CloseTerminal { terminal_id }),
        }
        self.sidebar_tree.mark_dirty();
    }

    /// The work that archiving an agent stops, with that of the subagents that go with it.
    fn work_lost_with(&self, agent_id: &str) -> Vec<Loss> {
        let Some(agent) = self.agents.get(agent_id).map(|a| &a.snapshot) else {
            return Vec::new();
        };
        let what = if self.subagents.owner(agent_id).is_some() { "subagent" } else { "agent" };
        let mut losses = Vec::new();
        if agent.has_pending_permissions() {
            losses.push(Loss::work(format!("The {what} waits for your answer and will be stopped")));
        } else if agent.is_running() {
            losses.push(Loss::work(format!("The {what} still works and will be stopped")));
        }
        let background = agent.background_work.map_or(0, |work| work.count);
        if background > 0 {
            losses.push(Loss::work(format!("{} will be stopped", plural(background, "background task"))));
        }
        match self.unfinished_below(agent_id) {
            0 => {}
            1 => losses.push(Loss::work("Its working subagent will be stopped".to_owned())),
            below => losses.push(Loss::work(format!("Its {below} working subagents will be stopped"))),
        }
        losses
    }

    fn unfinished_below(&self, agent_id: &str) -> usize {
        // Agents that started each other have no owner, which keeps this from going in circles.
        let owned = self.subagents.of(agent_id).iter().filter(|id| self.subagents.owner(id).is_some());
        owned
            .map(|id| {
                let works = self.agents.get(id).is_some_and(|a| !a.snapshot.is_finished());
                usize::from(works) + self.unfinished_below(id)
            })
            .sum()
    }

    /// What this window knows would be lost with a workspace. An older daemon does not say.
    fn seen_losses(&self, workspace_id: &str) -> Vec<Loss> {
        let here = self.agents.values().filter(|a| a.snapshot.workspace_id.as_deref() == Some(workspace_id));
        let working = here.filter(|a| !a.snapshot.is_finished()).count();
        let mut losses = Vec::new();
        if working > 0 {
            losses.push(Loss::work(running_agents(working)));
        }
        let workspace = self.workspaces.get(workspace_id);
        let changes = workspace
            .filter(|workspace| workspace.workspace_kind == "worktree")
            .and_then(|workspace| workspace.diff_stat.as_ref())
            .map(|stat| line_changes(stat.additions, stat.deletions))
            .filter(|changes| !changes.is_empty());
        if let Some(changes) = changes {
            losses.push(Loss::files(format!("Changes that are not committed will be deleted{changes}")));
        }
        losses
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{ArchiveTarget, DaemonClientHandle};
    use crate::protocol::{ServerFeatures, ServerInfo};
    use crate::state::AgentEntry;
    use serde_json::json;
    use tokio::sync::mpsc::UnboundedReceiver;

    fn state(warns: bool) -> (AppState, UnboundedReceiver<UiCommand>) {
        let (cmd_tx, sent) = tokio::sync::mpsc::unbounded_channel();
        let (_events, event_rx) = crossbeam_channel::unbounded();
        let mut state = AppState::new(
            "ws://127.0.0.1:6767/ws".into(),
            None,
            crate::theme::ThemeKind::PaseoDark,
            fastframe_text::detect(),
            Some(DaemonClientHandle { cmd_tx, event_rx }),
            crate::config::AppConfig::default(),
        );
        let features = ServerFeatures { workspace_archive_warnings: warns, ..Default::default() };
        state.connection = ConnectionState::Connected(ServerInfo { features, ..Default::default() });
        let workspace = json!({
            "id": "ws", "name": "tokens", "projectId": "p", "workspaceKind": "worktree",
            "diffStat": { "additions": 12, "deletions": 0 },
        });
        state.workspaces.insert("ws".into(), serde_json::from_value(workspace).expect("workspace"));
        for (id, status) in [("busy", "running"), ("idle", "idle")] {
            let agent = json!({ "id": id, "title": id, "status": status, "workspaceId": "ws", "cwd": "/repo" });
            state.agents.insert(id.into(), AgentEntry::from_snapshot(serde_json::from_value(agent).expect("agent"), None));
        }
        (state, sent)
    }

    fn all(sent: &mut UnboundedReceiver<UiCommand>) -> Vec<UiCommand> {
        std::iter::from_fn(|| sent.try_recv().ok()).collect()
    }

    fn texts(state: &AppState) -> Vec<&str> {
        let question = state.loss_question.as_ref().expect("a question");
        question.losses.iter().map(|loss| loss.text.as_str()).collect()
    }

    fn inspected(warnings: Value) -> Result<Value, String> {
        Ok(json!({ "results": [{ "workspaceId": "ws", "warnings": warnings, "error": null }], "error": null }))
    }

    #[test]
    fn only_an_agent_that_works_is_asked_about() {
        let (mut state, mut sent) = state(true);
        state.ask_to_archive_agent("idle".into());
        assert!(state.loss_question.is_none());
        assert!(matches!(sent.try_recv(), Ok(UiCommand::Archive(ArchiveTarget::Agent(id))) if id == "idle"));

        state.ask_to_archive_agent("busy".into());
        assert_eq!(texts(&state), ["The agent still works and will be stopped"]);
        state.answer_loss_question(false);
        assert!(state.loss_question.is_none() && sent.try_recv().is_err());

        state.ask_to_archive_agent("busy".into());
        state.answer_loss_question(true);
        assert!(matches!(sent.try_recv(), Ok(UiCommand::Archive(ArchiveTarget::Agent(id))) if id == "busy"));
    }

    #[test]
    fn a_workspace_stays_until_what_it_loses_is_agreed_to() {
        let (mut state, mut sent) = state(true);
        state.ask_to_archive_workspace("ws".into());
        let ask = Ask::InspectArchive { workspace_id: "ws".into() };
        assert!(matches!(sent.try_recv(), Ok(UiCommand::Ask(sent)) if sent == ask));
        state.answer_loss_question(true);
        assert!(state.loss_question.is_some(), "nothing is known yet");

        let warnings = json!([
            { "code": "agents.running", "message": "x", "params": { "count": 1 } },
            { "code": "worktree.uncommitted_changes", "message": "x", "params": { "files": 3, "additions": 12, "deletions": 4 } },
            { "code": "directory.not_empty", "message": "x", "params": { "entries": 2 } },
            { "code": "newer", "message": "Something else" },
            { "message": "still builds", "plugin": { "id": "ci", "name": "CI" } },
        ]);
        state.take_answer(ask, inspected(warnings));
        let expected = [
            "1 running agent will be stopped",
            "3 uncommitted files will be deleted (+12 −4)",
            "2 items in its folder will be deleted",
            "Something else",
            "CI: still builds",
        ];
        assert_eq!(texts(&state), expected);
        assert!(state.workspaces.contains_key("ws") && sent.try_recv().is_err());

        state.answer_loss_question(true);
        assert!(!state.workspaces.contains_key("ws"));
        let forced = Ask::ArchiveWorkspace { workspace_id: "ws".into(), force: true };
        assert!(all(&mut sent).iter().any(|command| matches!(command, UiCommand::Ask(ask) if *ask == forced)));
    }

    #[test]
    fn a_workspace_that_loses_nothing_goes_at_once() {
        let (mut state, _sent) = state(true);
        state.ask_to_archive_workspace("ws".into());
        state.take_answer(Ask::InspectArchive { workspace_id: "ws".into() }, inspected(json!([])));
        assert!(state.loss_question.is_none() && !state.workspaces.contains_key("ws"));
    }

    #[test]
    fn a_terminal_closes_after_a_yes() {
        let (mut state, mut sent) = state(true);
        for (yes, closed) in [(false, 0), (true, 1)] {
            state.ask_to_close_terminal("t1".into(), "zsh".into());
            state.answer_loss_question(yes);
            assert_eq!(all(&mut sent).len(), closed);
        }
    }

    #[test]
    fn an_answer_after_a_no_archives_nothing() {
        let (mut state, _sent) = state(true);
        state.ask_to_archive_workspace("ws".into());
        state.answer_loss_question(false);
        state.take_answer(Ask::InspectArchive { workspace_id: "ws".into() }, inspected(json!([])));
        assert!(state.workspaces.contains_key("ws"));
    }

    #[test]
    fn a_workspace_that_cannot_be_checked_is_asked_about() {
        let (mut state, _sent) = state(true);
        state.ask_to_archive_workspace("ws".into());
        state.take_answer(Ask::InspectArchive { workspace_id: "ws".into() }, Err("git is missing".into()));
        assert_eq!(texts(&state), ["The workspace could not be checked: git is missing"]);
    }

    #[test]
    fn an_older_daemon_leaves_the_check_to_the_window() {
        let (mut state, _sent) = state(false);
        state.ask_to_archive_workspace("ws".into());
        let expected = ["1 running agent will be stopped", "Changes that are not committed will be deleted (+12)"];
        assert_eq!(texts(&state), expected);
    }

    #[test]
    fn a_refused_archive_brings_the_workspace_back() {
        let (mut state, mut sent) = state(true);
        state.archive_workspace("ws".into(), false);
        all(&mut sent);
        let ask = Ask::ArchiveWorkspace { workspace_id: "ws".into(), force: false };
        state.take_answer(ask, Err("a plugin says no".into()));
        assert!(matches!(all(&mut sent)[..], [UiCommand::RefreshAll]));
        let toast = state.toast.as_ref().map(|toast| toast.0.as_str());
        assert_eq!(toast, Some("Workspace not archived: a plugin says no"));
    }
}
