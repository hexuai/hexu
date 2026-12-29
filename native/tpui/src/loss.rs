//! The questions before an action that stops work or deletes files.

use crate::ask::Ask;
use crate::client::UiCommand;
use crate::icons::Icon;
use crate::processes::terminal_is_idle;
use crate::state::{AppState, ConnectionState, plural};
use crossbeam_channel::{Receiver, TryRecvError};
use serde_json::Value;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removal {
    Agent(String),
    Workspace(String),
    Project(String),
    Terminal(String),
}

impl Removal {
    pub const fn verb(&self) -> &'static str {
        match self {
            Self::Agent(_) | Self::Workspace(_) => "Archive",
            Self::Project(_) => "Remove",
            Self::Terminal(_) => "Close",
        }
    }
}

/// What a removal takes away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub icon: Icon,
    pub text: String,
    /// The workspace that loses it, if the question is about several.
    pub workspace: Option<String>,
}

impl Loss {
    const fn new(icon: Icon, text: String) -> Self {
        Self { icon, text, workspace: None }
    }

    const fn work(text: String) -> Self {
        Self::new(Icon::CircleStop, text)
    }

    const fn files(text: String) -> Self {
        Self::new(Icon::Trash, text)
    }

    fn terminal() -> Self {
        Self::work("What runs in this terminal will be stopped".to_owned())
    }

    const fn other(text: String) -> Self {
        Self::new(Icon::TriangleAlert, text)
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
            if text("/plugin/id") == Some("previews")
                && let Some((host, _)) = message.strip_prefix("The preview at ").and_then(|s| s.split_once(" is still up"))
            {
                return Self::other(format!("The preview at {host} will go offline"));
            }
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
    losses.sort_by_key(|loss| loss.icon != Icon::Trash);
    losses.extend(result.get("error").and_then(Value::as_str).map(Loss::unchecked));
    losses
}

/// A question that waits for the user, or for a check of whether it has to be asked.
pub struct LossQuestion {
    pub removal: Removal,
    pub name: String,
    pub losses: Vec<Loss>,
    /// What the user may fear to lose, but keeps.
    pub kept: Option<&'static str>,
    /// When the check of what would be lost began, until it ends.
    pub checking: Option<Instant>,
    /// Gets whether nothing runs in the terminal in question.
    idle: Option<Receiver<bool>>,
}

/// Looks on a thread for processes in a terminal of this computer. Sends whether there are none.
fn check_terminal(terminal_id: String, ctx: egui::Context) -> Option<Receiver<bool>> {
    let (tx, idle) = crossbeam_channel::bounded(1);
    let spawned = std::thread::Builder::new().name("paseo-terminal-check".into()).spawn(move || {
        let _ = tx.send(terminal_is_idle(Path::new("/proc"), &terminal_id));
        ctx.request_repaint();
    });
    match spawned {
        Ok(_) => Some(idle),
        Err(error) => {
            log::warn!("cannot check the terminal: {error}");
            None
        }
    }
}

impl LossQuestion {
    pub fn confirm_label(&self) -> &'static str {
        match self.removal {
            Removal::Agent(_) | Removal::Workspace(_)
                if self.losses.iter().any(|loss| loss.icon == Icon::Trash) =>
            {
                "Archive and delete files"
            }
            _ => self.removal.verb(),
        }
    }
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
            kept: None,
            checking: None,
            idle: None,
        });
    }

    /// Archives a workspace, after a question if that stops work or deletes files.
    pub fn ask_to_archive_workspace(&mut self, workspace_id: String) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.show_toast("Workspace not archived: the daemon is not connected");
            return;
        }
        let Some(workspace) = self.workspaces.get(&workspace_id) else {
            return;
        };
        let name = workspace.title_across_projects().to_owned();
        let removal = Removal::Workspace(workspace_id.clone());
        if self.features().workspace_archive_warnings {
            let checking = Some(Instant::now());
            let ask = Ask::InspectArchive { removal: removal.clone(), workspace_ids: vec![workspace_id] };
            self.loss_question = Some(LossQuestion { removal, name, losses: Vec::new(), kept: None, checking, idle: None });
            self.ask(ask);
            return;
        }
        let losses = self.seen_losses(&workspace_id);
        if losses.is_empty() {
            self.archive_workspace(workspace_id, false);
        } else {
            self.loss_question = Some(LossQuestion { removal, name, losses, kept: None, checking: None, idle: None });
        }
    }

    /// Takes a project off the list after a question, as its workspaces go with it.
    pub fn ask_to_remove_project(&mut self, project_id: String, name: String) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            self.show_toast("Project not removed: the daemon is not connected");
            return;
        }
        let of_project = self.workspaces.values().filter(|w| w.project_id.as_deref() == Some(&project_id));
        let mut workspace_ids: Vec<_> = of_project.map(|w| w.id.clone()).collect();
        workspace_ids.sort_unstable();
        let mut losses = Vec::new();
        if !workspace_ids.is_empty() {
            let text = format!("{} will be archived", plural(workspace_ids.len(), "workspace"));
            losses.push(Loss::new(Icon::Archive, text));
        }
        let checks = self.features().workspace_archive_warnings && !workspace_ids.is_empty();
        if !checks {
            let working = workspace_ids.iter().map(|id| self.unfinished_in(id)).sum();
            losses.extend((working > 0).then(|| Loss::work(running_agents(working))));
        }
        let removal = Removal::Project(project_id);
        self.loss_question = Some(LossQuestion {
            removal: removal.clone(),
            name,
            losses,
            kept: Some("The project folder stays on disk."),
            checking: checks.then(Instant::now),
            idle: None,
        });
        if checks {
            self.ask(Ask::InspectArchive { removal, workspace_ids });
        }
    }

    /// Closes a terminal, after a question unless nothing runs in it. The daemon does not say, so
    /// this is known only for terminals on this computer, and only on Linux.
    pub fn ask_to_close_terminal(&mut self, terminal_id: String, name: String, ctx: &egui::Context) {
        let here = cfg!(target_os = "linux") && self.sees_processes();
        let idle = here.then(|| check_terminal(terminal_id.clone(), ctx.clone())).flatten();
        self.loss_question = Some(LossQuestion {
            removal: Removal::Terminal(terminal_id),
            name,
            losses: if idle.is_some() { Vec::new() } else { vec![Loss::terminal()] },
            kept: None,
            checking: idle.is_some().then(Instant::now),
            idle,
        });
    }

    /// Takes the result of the check of a terminal, and closes the terminal if nothing runs in it.
    pub fn poll_terminal_check(&mut self) {
        let Some(question) = &mut self.loss_question else {
            return;
        };
        let idle = match question.idle.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(idle)) => idle,
            Some(Err(TryRecvError::Disconnected)) => false,
        };
        question.idle = None;
        question.checking = None;
        if idle {
            self.answer_loss_question(true);
        } else {
            question.losses.push(Loss::terminal());
        }
    }

    pub(crate) fn take_inspection(
        &mut self,
        removal: &Removal,
        workspace_ids: &[String],
        output: Result<Value, String>,
    ) {
        let waits = |question: &&mut LossQuestion| question.checking.is_some() && question.removal == *removal;
        let Some(question) = self.loss_question.as_mut().filter(waits) else {
            return;
        };
        question.checking = None;
        match output {
            Ok(answer) => {
                for id in workspace_ids {
                    let mut losses = read_losses(&answer, id);
                    if let (Removal::Project(_), Some(workspace)) = (removal, self.workspaces.get(id)) {
                        for loss in &mut losses {
                            loss.workspace = Some(workspace.display_name().to_owned());
                        }
                    }
                    question.losses.append(&mut losses);
                }
            }
            Err(reason) => question.losses.push(Loss::unchecked(&reason)),
        }
        if let Removal::Workspace(workspace_id) = removal
            && question.losses.is_empty()
        {
            self.loss_question = None;
            self.archive_workspace(workspace_id.clone(), false);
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
            Removal::Project(project_id) => {
                self.show_toast(format!("Removing {}", question.name));
                self.ask(Ask::RemoveProject { project_id });
            }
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

    fn unfinished_in(&self, workspace_id: &str) -> usize {
        let here = self.agents.values().filter(|a| a.snapshot.workspace_id.as_deref() == Some(workspace_id));
        here.filter(|a| !a.snapshot.is_finished()).count()
    }

    /// What this window knows would be lost with a workspace. An older daemon does not say.
    fn seen_losses(&self, workspace_id: &str) -> Vec<Loss> {
        let working = self.unfinished_in(workspace_id);
        let mut losses = Vec::new();
        let workspace = self.workspaces.get(workspace_id);
        let changes = workspace
            .filter(|workspace| workspace.workspace_kind == "worktree")
            .and_then(|workspace| workspace.diff_stat.as_ref())
            .map(|stat| line_changes(stat.additions, stat.deletions))
            .filter(|changes| !changes.is_empty());
        if let Some(changes) = changes {
            losses.push(Loss::files(format!("Changes that are not committed will be deleted{changes}")));
        }
        if working > 0 {
            losses.push(Loss::work(running_agents(working)));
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

    fn inspect_ws() -> Ask {
        Ask::InspectArchive { removal: Removal::Workspace("ws".into()), workspace_ids: vec!["ws".into()] }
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
        assert_eq!(state.loss_question.as_ref().unwrap().confirm_label(), "Archive");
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
        let ask = inspect_ws();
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
            "3 uncommitted files will be deleted (+12 −4)",
            "2 items in its folder will be deleted",
            "1 running agent will be stopped",
            "Something else",
            "CI: still builds",
        ];
        assert_eq!(texts(&state), expected);
        assert_eq!(state.loss_question.as_ref().unwrap().confirm_label(), "Archive and delete files");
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
        state.take_answer(inspect_ws(), inspected(json!([])));
        assert!(state.loss_question.is_none() && !state.workspaces.contains_key("ws"));
    }

    #[test]
    fn a_project_goes_after_a_yes_with_what_its_workspaces_lose() {
        let (mut state, mut sent) = state(true);
        state.ask_to_remove_project("p".into(), "acme".into());
        let ask = Ask::InspectArchive { removal: Removal::Project("p".into()), workspace_ids: vec!["ws".into()] };
        assert!(matches!(&all(&mut sent)[..], [UiCommand::Ask(sent)] if *sent == ask));
        let warnings = json!([{ "code": "agents.running", "message": "x", "params": { "count": 1 } }]);
        state.take_answer(ask, inspected(warnings));
        assert_eq!(texts(&state), ["1 workspace will be archived", "1 running agent will be stopped"]);
        let losses = &state.loss_question.as_ref().expect("a question").losses;
        let workspaces: Vec<_> = losses.iter().map(|loss| loss.workspace.as_deref()).collect();
        assert_eq!(workspaces, [None, Some("tokens")]);
        state.answer_loss_question(true);
        let remove = Ask::RemoveProject { project_id: "p".into() };
        assert!(matches!(&all(&mut sent)[..], [UiCommand::Ask(sent)] if *sent == remove));
    }

    #[test]
    fn a_project_is_asked_about_even_if_nothing_is_lost() {
        let (mut state, mut sent) = state(true);
        state.workspaces.clear();
        state.ask_to_remove_project("p".into(), "acme".into());
        assert!(texts(&state).is_empty() && all(&mut sent).is_empty());
        assert!(state.loss_question.as_ref().is_some_and(|q| q.checking.is_none() && q.kept.is_some()));
    }

    #[test]
    fn a_terminal_closes_after_a_yes() {
        let (mut state, mut sent) = state(true);
        for (yes, closed) in [(false, 0), (true, 1)] {
            state.ask_to_close_terminal("t1".into(), "zsh".into(), &egui::Context::default());
            assert_eq!(texts(&state), ["What runs in this terminal will be stopped"], "on another computer");
            state.answer_loss_question(yes);
            assert_eq!(all(&mut sent).len(), closed);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_terminal_on_this_computer_is_asked_about_only_if_something_runs_in_it() {
        use std::io::Write;
        use std::time::Duration;
        fn wait_for(mut done: impl FnMut() -> bool) {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < deadline, "it takes too long");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let (mut state, mut sent) = state(true);
        let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname").expect("a name");
        let info = ServerInfo { hostname: hostname.trim().to_owned(), ..Default::default() };
        state.connection = ConnectionState::Connected(info);
        let id = format!("tpui-test-{}", std::process::id());
        let mut shell = std::process::Command::new("sh")
            .env("PASEO_TERMINAL_ID", &id)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("sh starts");
        let check = |state: &mut AppState| {
            state.ask_to_close_terminal(id.clone(), "sh".into(), &egui::Context::default());
            assert!(texts(state).is_empty(), "nothing is known yet");
            state.answer_loss_question(true);
            wait_for(|| {
                state.poll_terminal_check();
                state.loss_question.as_ref().is_none_or(|question| question.checking.is_none())
            });
        };
        let proc = Path::new("/proc");
        // The child is a copy of this test until it has become the shell.
        wait_for(|| terminal_is_idle(proc, &id));
        check(&mut state);
        assert!(state.loss_question.is_none());
        assert!(matches!(&all(&mut sent)[..], [UiCommand::CloseTerminal { terminal_id }] if *terminal_id == id));

        let mut input = shell.stdin.take().expect("its input");
        // `read` ends with the input, and `sleep` with it.
        input.write_all(b"sleep 60 & read _; kill $!\n").expect("a command");
        wait_for(|| !terminal_is_idle(proc, &id));
        check(&mut state);
        assert_eq!(texts(&state), ["What runs in this terminal will be stopped"]);
        assert!(all(&mut sent).is_empty());
        drop(input);
        shell.wait().expect("the shell ends");
    }

    #[test]
    fn an_answer_after_a_no_archives_nothing() {
        let (mut state, _sent) = state(true);
        state.ask_to_archive_workspace("ws".into());
        state.answer_loss_question(false);
        state.take_answer(inspect_ws(), inspected(json!([])));
        assert!(state.workspaces.contains_key("ws"));
    }

    #[test]
    fn a_workspace_that_cannot_be_checked_is_asked_about() {
        let (mut state, _sent) = state(true);
        state.ask_to_archive_workspace("ws".into());
        state.take_answer(inspect_ws(), Err("git is missing".into()));
        assert_eq!(texts(&state), ["The workspace could not be checked: git is missing"]);
    }

    #[test]
    fn an_older_daemon_leaves_the_check_to_the_window() {
        let (mut state, _sent) = state(false);
        state.ask_to_archive_workspace("ws".into());
        let expected = ["Changes that are not committed will be deleted (+12)", "1 running agent will be stopped"];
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
