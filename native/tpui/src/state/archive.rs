use super::{ActiveView, AppState, ConnectionState};
use crate::client::{ArchiveTarget, UiCommand};
use crate::display::plural;
use crate::protocol::ProviderSubagentDescriptor;
use std::time::{Duration, Instant};

impl AppState {
    /// Archives an agent. The daemon does the same to its subagents in that workspace, and the ones
    /// in other workspaces stand on their own from then on.
    pub fn archive_agent(&mut self, agent_id: String) {
        let label = if self.subagents.owner(&agent_id).is_some() { "subagent" } else { "agent" };
        self.request_archives(vec![ArchiveTarget::Agent(agent_id)], label);
    }

    pub(super) fn remove_archived_agent(&mut self, agent_id: &str) {
        let page = self.active_view;
        let had_selection = self.selected_agent_id.is_some();
        let parent_for_redirect = self
            .agents
            .get(agent_id)
            .and_then(|a| crate::subagents::parent_id(&a.snapshot))
            .map(ToOwned::to_owned);
        let ws_for_redirect = self
            .agents
            .get(agent_id)
            .and_then(|a| a.snapshot.workspace_id.clone());
        let mut gone = vec![agent_id.to_owned()];
        while let Some(id) = gone.pop() {
            let workspace = |id: &String| self.agents.get(id)?.snapshot.workspace_id.as_deref();
            let goes_too = |child: &&String| {
                let (own, its) = (workspace(&id), workspace(child));
                self.subagents.owner(child).is_some() && (own.is_none() || its.is_none() || own == its)
            };
            gone.extend(self.subagents.of(&id).iter().filter(goes_too).cloned());
            if let Some(mut entry) = self.agents.remove(&id) {
                entry
                    .snapshot
                    .archived_at
                    .get_or_insert_with(|| jiff::Timestamp::now().to_string());
                self.graph.add_archived([entry]);
            }
            self.staged_switches.remove(&id);
            self.cancelling_closed_tabs.remove(&id);
            self.yolo_approved.retain(|(aid, _)| aid != &id);
            self.close_tab(&id);
            self.closed_tabs.remove(&id);
            self.timelines.remove(&id);
            self.evict_cached_timeline(&id);
        }
        self.rebuild_sorted_agents();
        self.rebuild_sorted_workspaces();
        if had_selection && self.selected_agent_id.is_none() {
            let is_open = |id: &String| self.agents.contains_key(id) && !self.closed_tabs.contains(id);
            if let Some(parent) = parent_for_redirect.filter(is_open) {
                self.select_agent(parent);
            } else if let Some(ws_id) = ws_for_redirect
                && let Some(next) = self.agents_in(&ws_id).iter().find(|id| !self.closed_tabs.contains(*id)).cloned()
            {
                self.select_agent(next);
            }
        }
        self.stay_on(page);
    }

    /// Says that something was archived, and counts what was archived right before it. Returns the number.
    pub(super) fn tell_archived(&mut self, what: &'static str) -> usize {
        const TOGETHER: Duration = Duration::from_secs(1);
        let before = self.last_archived.take().filter(|last| last.0 == what && last.1.elapsed() < TOGETHER);
        let count = before.map_or(0, |last| last.2) + 1;
        self.last_archived = Some((what, Instant::now(), count));
        self.show_toast(match count {
            1 => format!("{what} archived"),
            _ => format!("{count} {}s archived", what.to_lowercase()),
        });
        count
    }

    /// Returns to the page on which something was archived, once what was selected gave way to another.
    pub(super) fn stay_on(&mut self, page: ActiveView) {
        if page != ActiveView::Conversation {
            self.active_view = page;
        }
    }

    /// Whether subagent `id` and all that it started are done, so that archiving it stops no work.
    fn is_finished_subagent(&self, id: &str) -> bool {
        if self
            .pending_archives
            .contains(&ArchiveTarget::Agent(id.to_owned()))
        {
            return false;
        }
        // Mutual-parent cycles have no owner, preventing infinite loops.
        let mut below = self
            .subagents
            .of(id)
            .iter()
            .filter(|c| self.subagents.owner(c).is_some());
        self.agents
            .get(id)
            .is_some_and(|a| a.snapshot.is_finished())
            && below.all(|child| self.is_finished_subagent(child))
    }

    fn finished_provider_subagents<'a>(
        &'a self,
        parent_id: &'a str,
    ) -> impl Iterator<Item = &'a ProviderSubagentDescriptor> {
        self.provider_subagents_of(parent_id)
            .iter()
            .filter(move |subagent| {
                subagent.is_finished()
                    && !self
                        .pending_archives
                        .contains(&ArchiveTarget::ProviderSubagent {
                            parent_agent_id: parent_id.to_owned(),
                            subagent_id: subagent.id.clone(),
                        })
            })
    }

    pub fn is_archiving_subagent(&self, id: &str, provider_parent: Option<&str>) -> bool {
        self.pending_archives.iter().any(|target| match target {
            ArchiveTarget::Agent(agent_id) => provider_parent.is_none() && agent_id == id,
            ArchiveTarget::ProviderSubagent { parent_agent_id, subagent_id } => {
                provider_parent == Some(parent_agent_id.as_str()) && subagent_id == id
            }
        })
    }

    /// Whether there are finished subagents eligible for a new archive request.
    pub fn has_finished_subagents(&self, parent_id: &str) -> bool {
        self.subagents
            .of(parent_id)
            .iter()
            .any(|id| self.is_finished_subagent(id))
            || self.finished_provider_subagents(parent_id).next().is_some()
    }

    pub fn archive_finished_subagents(&mut self, parent_id: &str) {
        let agents = self
            .subagents
            .of(parent_id)
            .iter()
            .filter(|id| self.is_finished_subagent(id))
            .cloned()
            .map(ArchiveTarget::Agent);
        let provider = self.finished_provider_subagents(parent_id).map(|subagent| {
            ArchiveTarget::ProviderSubagent {
                parent_agent_id: parent_id.to_owned(),
                subagent_id: subagent.id.clone(),
            }
        });
        self.request_archives(agents.chain(provider).collect(), "subagent");
    }

    pub(super) fn request_archives(&mut self, mut targets: Vec<ArchiveTarget>, label: &'static str) {
        targets.retain(|target| !self.pending_archives.contains(target));
        if targets.is_empty() {
            return;
        }
        let Some(client) = self
            .client
            .as_ref()
            .filter(|_| matches!(self.connection, ConnectionState::Connected(_)))
        else {
            self.show_toast("Not archived: the daemon is not connected");
            return;
        };
        self.archive_label = Some(match self.archive_label {
            Some(previous) if previous != label => "item",
            _ => label,
        });
        let mut sent = 0;
        for target in targets {
            if client
                .cmd_tx
                .send(UiCommand::Archive(target.clone()))
                .is_ok()
            {
                self.pending_archives.insert(target);
                sent += 1;
            } else {
                self.archive_failed += 1;
                self.archive_error
                    .get_or_insert_with(|| "The daemon is not connected".into());
            }
        }
        if self.pending_archives.is_empty() {
            self.show_archive_outcome();
        } else if sent > 0 {
            self.show_toast(format!("Archiving {}", plural(sent, label)));
        }
    }

    pub(super) fn finish_archive(&mut self, target: ArchiveTarget, result: Result<(), String>) {
        if !self.pending_archives.remove(&target) {
            return;
        }
        match result {
            Ok(()) => {
                if let ArchiveTarget::Agent(id) = target
                    && self.agents.contains_key(&id)
                {
                    self.remove_archived_agent(&id);
                }
                self.archive_confirmed += 1;
            }
            Err(error) => {
                self.archive_failed += 1;
                self.archive_error.get_or_insert(error);
            }
        }
        if self.pending_archives.is_empty() {
            self.show_archive_outcome();
        }
    }

    fn show_archive_outcome(&mut self) {
        let confirmed = std::mem::take(&mut self.archive_confirmed);
        let failed = std::mem::take(&mut self.archive_failed);
        let label = self.archive_label.take().unwrap_or("item");
        let message = if let Some(error) = self.archive_error.take() {
            if confirmed == 0 {
                format!("Archive failed for {}: {error}", plural(failed, label))
            } else {
                format!(
                    "{} archived, {failed} failed: {error}",
                    plural(confirmed, label)
                )
            }
        } else {
            format!("{} archived", plural(confirmed, label))
        };
        self.show_toast(message);
    }
}
