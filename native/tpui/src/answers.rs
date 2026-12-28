//! What the app asks the daemon for the agent on screen, and what it does with the answers.

use crate::alerts::Alert;
use crate::ask::Ask;
use crate::client::{Presence, UiCommand};
use crate::config::SendBehavior;
use crate::protocol::{AttentionReason, BackgroundWorkItem};
use crate::plugin_aot::{AotPluginCommand, PluginUiEvent};
use crate::queue::{MessageQueue, Sender};
use crate::state::{ActiveView, AppState, StagedProviderSwitch, TimelineRowKind};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the slash commands of an agent are taken for current.
const COMMANDS_KEPT: Duration = Duration::from_secs(300);
/// How often the daemon hears that the user still does something in this window.
const PRESENCE_INTERVAL: Duration = Duration::from_secs(15);

/// A slash command of an agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlashCommand {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// What the command takes after its name.
    #[serde(default)]
    pub argument_hint: String,
}

pub struct SlashCommands {
    asked: Instant,
    pub items: Arc<[SlashCommand]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FileHit {
    pub path: String,
    kind: String,
}

impl FileHit {
    pub fn is_folder(&self) -> bool {
        self.kind == "directory"
    }
}

/// The files that match what is typed after an `@`.
#[derive(Default)]
pub struct FileHits {
    /// Folder and text of the search that `items` are for.
    found: Option<(String, String)>,
    /// The search that has no answer yet.
    asked: Option<(String, String)>,
    pub items: Arc<[FileHit]>,
}

/// Which parts of the window the user looks at, as the daemon last heard.
#[derive(Default)]
pub struct PresenceReport {
    sent: Option<(Presence, Instant)>,
    /// Whether the daemon was told not to send alerts.
    no_alerts: bool,
}

/// A list in an answer. An entry that cannot be read is left out.
fn list<T: serde::de::DeserializeOwned>(answer: &Value, key: &str) -> Vec<T> {
    let items = answer.get(key).and_then(Value::as_array);
    items.into_iter().flatten().filter_map(|item| T::deserialize(item).ok()).collect()
}

impl AppState {
    pub fn ask(&self, ask: Ask) {
        self.send_cmd(UiCommand::Ask(ask));
    }

    pub(crate) fn take_answer(&mut self, ask: Ask, output: Result<Value, String>) {
        match ask {
            Ask::Queue { agent_id } => {
                if self.selected_agent_id.as_deref() != Some(&agent_id) {
                    return;
                }
                match output {
                    Ok(answer) => {
                        self.queue = MessageQueue::read(&agent_id, &answer).unwrap_or_default();
                    }
                    Err(reason) => log::warn!("the message queue could not be read: {reason}"),
                }
            }
            Ask::WithdrawQueued { message_id, edit, .. } => {
                self.queue.busy.retain(|id| *id != message_id);
                match output {
                    Ok(answer) if answer.get("withdrawn") == Some(&Value::Bool(true)) => {
                        self.queue.items.retain(|item| item.id != message_id);
                        if edit {
                            self.edit_withdrawn(&answer["item"]);
                        }
                    }
                    Ok(_) => self.show_toast("The message is being sent already"),
                    Err(reason) => self.show_toast(format!("The message stays: {reason}")),
                }
            }
            Ask::PromoteQueued { message_id, .. } => {
                self.queue.busy.retain(|id| *id != message_id);
                if let Err(reason) = output {
                    self.show_toast(format!("Message not sent: {reason}"));
                }
            }
            Ask::Commands { agent_id } => match output {
                Ok(answer) => {
                    if let Some(known) = self.slash_commands.get_mut(&agent_id) {
                        known.items = list(&answer, "commands").into();
                    }
                }
                Err(reason) => log::warn!("the slash commands could not be read: {reason}"),
            },
            Ask::Files { cwd, query } => {
                let search = (cwd, query);
                if self.file_hits.asked.as_ref() == Some(&search) {
                    self.file_hits.asked = None;
                }
                let found = output.inspect_err(|reason| log::warn!("no files for {search:?}: {reason}"));
                self.file_hits.items = found.map(|answer| list(&answer, "entries")).unwrap_or_default().into();
                self.file_hits.found = Some(search);
            }
            Ask::FindInHistory { agent_id, query, .. } => match output {
                Ok(answer) => self.find.take_places(&agent_id, &query, &answer),
                Err(reason) => log::warn!("the history could not be searched: {reason}"),
            },
            Ask::UndoArchive { workspace_id } => {
                let accepted = output.as_ref().is_ok_and(|a| a.get("accepted") == Some(&Value::Bool(true)));
                if accepted {
                    self.open_when_back = Some(workspace_id);
                    self.show_toast("Workspace restored");
                } else {
                    let reason = output.err().unwrap_or_else(|| "it is gone".to_owned());
                    self.show_toast(format!("Workspace not restored: {reason}"));
                }
            }
            Ask::BackgroundWork { agent_id } => {
                if let Ok(answer) = output {
                    self.background_work.insert(agent_id, list(&answer, "items"));
                }
            }
            Ask::StopBackgroundWork { item_id, .. } => {
                self.stopping_work.remove(&item_id);
                if let Err(reason) = output {
                    self.show_toast(format!("Not stopped: {reason}"));
                }
            }
        }
    }

    /// The connection dropped, and with it every answer that was due.
    pub(crate) fn forget_requests(&mut self) {
        self.queue = MessageQueue::default();
        self.file_hits = FileHits::default();
        self.slash_commands.clear();
        self.stopping_work.clear();
    }

    /// Follows the messages that wait for the agent on screen.
    pub(crate) fn follow_queue(&mut self) {
        let agent_id = self.selected_agent_id.clone().unwrap_or_default();
        if self.queue.agent_id == agent_id {
            return;
        }
        self.queue = MessageQueue::default();
        self.queue.agent_id.clone_from(&agent_id);
        if !agent_id.is_empty() && self.supports_agent_message_queue() {
            self.ask(Ask::Queue { agent_id });
        }
    }

    pub(crate) fn update_queue(&mut self, update: &Value) {
        if self.queue.is_for(update) && !self.queue.apply(update) {
            self.queue.agent_id.clear();
            self.follow_queue();
        }
    }

    /// Sends a waiting message now.
    pub fn send_queued(&mut self, message_id: &str) {
        self.queue.busy.push(message_id.to_owned());
        self.ask(Ask::PromoteQueued {
            agent_id: self.queue.agent_id.clone(),
            message_id: message_id.to_owned(),
            interrupt: self.config.send_behavior == SendBehavior::Interrupt,
        });
    }

    /// Takes a waiting message back, to edit it in the message box or to drop it.
    pub fn withdraw_queued(&mut self, message_id: &str, edit: bool) {
        self.queue.busy.push(message_id.to_owned());
        self.ask(Ask::WithdrawQueued {
            agent_id: self.queue.agent_id.clone(),
            message_id: message_id.to_owned(),
            edit,
        });
    }

    fn edit_withdrawn(&mut self, item: &Value) {
        let text = item.get("text").and_then(Value::as_str).unwrap_or_default();
        if !self.composer_text.trim().is_empty() {
            self.composer_text.insert_str(0, "\n\n");
        }
        self.composer_text.insert_str(0, text);
        self.focus_composer = true;
        self.cursor_to_end = true;
        let setting = |key: &str| {
            let value = item.pointer("/providerSwitch")?.get(key)?.as_str()?;
            Some(value.to_owned())
        };
        if let (Some(provider), Some(agent_id)) = (setting("provider"), self.selected_agent_id.clone()) {
            self.staged_switches.insert(
                agent_id,
                StagedProviderSwitch {
                    provider,
                    model: setting("model"),
                    mode_id: setting("modeId"),
                    thinking_option_id: setting("thinkingOptionId"),
                },
            );
        }
    }

    /// Drops the row of a message that waits in the queue. It comes back once the agent gets it.
    pub(crate) fn unsend_row(&mut self, agent_id: &str, client_message_id: &str) {
        if let Some(tl) = self.timelines.get_mut(agent_id) {
            tl.rows.retain(|row| {
                !matches!(&row.kind, TimelineRowKind::User { sent: Some(id), .. } if id == client_message_id)
            });
        }
    }

    /// Who a waiting message is from, `None` for the user.
    pub fn queued_sender(&self, sender: &Sender) -> Option<String> {
        let name = |id: &str, title: &Option<String>| {
            let known = self.agents.get(id).map(|a| a.snapshot.display_title().to_owned());
            known.or_else(|| title.clone()).unwrap_or_else(|| "another agent".to_owned())
        };
        match sender {
            Sender::User | Sender::Other => None,
            Sender::AgentMessage { agent_id, title } => Some(format!("From {}", name(agent_id, title))),
            Sender::AgentNotification { agent_id, title, event } => {
                let what = match event.as_str() {
                    "finished" => "finished",
                    "errored" => "failed",
                    "permission-required" => "needs approval",
                    "closed" => "closed",
                    _ => "changed",
                };
                Some(format!("{}: {what}", name(agent_id, title)))
            }
            Sender::ChangeRequestUpdate { .. } => Some("Pull request update".to_owned()),
        }
    }

    /// The slash commands of an agent, asked for when they are first wanted.
    pub fn slash_commands_of(&mut self, agent_id: &str) -> Arc<[SlashCommand]> {
        let known = self.slash_commands.get(agent_id);
        if known.is_none_or(|known| known.asked.elapsed() > COMMANDS_KEPT) {
            let items = known.map(|known| known.items.clone()).unwrap_or_default();
            self.slash_commands.insert(agent_id.to_owned(), SlashCommands { asked: Instant::now(), items });
            self.ask(Ask::Commands { agent_id: agent_id.to_owned() });
        }
        self.slash_commands[agent_id].items.clone()
    }

    /// The slash commands of the compiled plugins.
    pub fn plugin_slash_commands(&self) -> Vec<SlashCommand> {
        self.compiled_slash_commands()
            .map(|(_, command)| SlashCommand {
                name: command.id[1..].to_owned(),
                description: command.title.clone(),
                argument_hint: command.hint.clone(),
            })
            .collect()
    }

    fn compiled_slash_commands(&self) -> impl Iterator<Item = (&str, &AotPluginCommand)> {
        let on = self.config.experimental_aot_plugins;
        let plugins = self.aot_plugins.loaded_outputs().filter(move |(id, _)| on && self.lists_compiled(id));
        plugins.flat_map(|(id, out)| out.commands.iter().filter(|c| c.is_slash()).map(move |c| (id, c)))
    }

    /// The compiled plugin that takes `/name args`, with the command for it.
    pub(crate) fn plugin_command_in(&self, text: &str) -> Option<(String, PluginUiEvent)> {
        let (word, args) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let (plugin_id, command) = self.compiled_slash_commands().find(|(_, c)| c.id == word)?;
        Some((plugin_id.to_owned(), PluginUiEvent::Command { id: command.id.clone(), args: args.trim().to_owned() }))
    }

    /// The files that match `query`, or those of the search before it until the answer is there.
    pub fn files_for(&mut self, cwd: &str, query: &str) -> Arc<[FileHit]> {
        let hits = &self.file_hits;
        let current = hits.found.as_ref().is_some_and(|(at, text)| at == cwd && text == query);
        // One search at a time, so that fast typing does not pile them up.
        if !current && hits.asked.is_none() {
            let search = (cwd.to_owned(), query.to_owned());
            self.ask(Ask::Files { cwd: search.0.clone(), query: search.1.clone() });
            self.file_hits.asked = Some(search);
        }
        let same_place = self.file_hits.found.as_ref().is_some_and(|(at, _)| at == cwd);
        if same_place { self.file_hits.items.clone() } else { Arc::default() }
    }

    /// Brings an archived workspace back.
    pub fn undo_archive(&mut self, workspace_id: String) {
        self.toast = None;
        self.ask(Ask::UndoArchive { workspace_id });
    }

    /// What an agent left running, asked for when its list opens. Updates come by themselves then.
    pub fn list_background_work(&mut self, agent_id: &str) {
        self.background_work.remove(agent_id);
        self.ask(Ask::BackgroundWork { agent_id: agent_id.to_owned() });
    }

    /// Stops a shell or watch that an agent left running.
    pub fn stop_background_work(&mut self, agent_id: &str, item: &BackgroundWorkItem) {
        let Some(stop_token) = item.stop_token.clone() else {
            return;
        };
        self.stopping_work.insert(item.id.clone());
        self.ask(Ask::StopBackgroundWork {
            agent_id: agent_id.to_owned(),
            item_id: item.id.clone(),
            stop_token,
        });
    }

    /// Tells the user on the desktop that an agent wants them.
    pub(crate) fn alert(&mut self, agent_id: String, reason: AttentionReason, body: String) {
        let Some(entry) = self.agents.get(&agent_id).filter(|_| self.config.desktop_alerts) else {
            return;
        };
        // YOLO mode has approved it.
        if self.yolo_mode && reason == AttentionReason::Permission && !entry.snapshot.has_pending_permissions() {
            return;
        }
        let name = entry.snapshot.display_title();
        let (title, fallback) = match reason {
            AttentionReason::Finished => (name.to_owned(), "Finished"),
            AttentionReason::Error => (format!("{name} failed"), "It stopped with an error."),
            AttentionReason::Permission => (format!("{name} needs you"), "It waits for your answer."),
        };
        let body = if body.trim().is_empty() { fallback.to_owned() } else { body };
        self.alerted.insert(agent_id.clone());
        self.send_cmd(UiCommand::ShowAlert(Alert { agent_id, title, body }));
    }

    /// Takes the notification of an agent away once the user has seen what it was about.
    pub(crate) fn dismiss_alert(&mut self, agent_id: &str) {
        if self.alerted.remove(agent_id) {
            self.send_cmd(UiCommand::DismissAlert { agent_id: agent_id.to_owned() });
        }
    }

    /// Opens the agent of a notification that was clicked.
    pub(crate) fn open_alert(&mut self, agent_id: String, token: Option<String>, ctx: &egui::Context) {
        self.alerted.remove(&agent_id);
        match token {
            Some(token) => crate::wayland_dnd::activate_window(token),
            None => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
        }
        if self.agents.contains_key(&agent_id) {
            self.command_center.open = false;
            self.select_agent(agent_id);
        }
    }

    /// Tells the daemon what the user looks at, for it to know when and where to alert them.
    pub fn report_presence(&mut self, focused: bool, has_input: bool) {
        let watches = self.active_view == ActiveView::Conversation && self.viewing_provider_subagent.is_none();
        let agent_id = self.selected_agent_id.as_ref().filter(|_| watches);
        let known = self.presence.sent.as_ref().is_some_and(|(sent, at)| {
            sent.focused == focused
                && sent.agent_id.as_ref() == agent_id
                && !(has_input && at.elapsed() >= PRESENCE_INTERVAL)
        });
        if !known {
            let presence = Presence { agent_id: agent_id.cloned(), focused };
            self.presence.sent = Some((presence.clone(), Instant::now()));
            self.send_cmd(UiCommand::Presence(presence));
        }
        if self.presence.no_alerts == self.config.desktop_alerts {
            self.presence.no_alerts = !self.config.desktop_alerts;
            self.send_cmd(UiCommand::SetAlerts(self.config.desktop_alerts));
        }
    }
}
