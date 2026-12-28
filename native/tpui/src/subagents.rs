//! Which agents were started by other agents. Paseo keeps such subagents with the agent that
//! started them, so the lists leave them out unless the settings ask for them.

use crate::protocol::{AgentSnapshot, AgentStatus};
use crate::state::AgentEntry;
use std::collections::{HashMap, HashSet};

pub const PARENT_LABEL: &str = "paseo.parent-agent-id";

pub fn parent_id(agent: &AgentSnapshot) -> Option<&str> {
    let id = agent.labels.as_ref()?.get(PARENT_LABEL)?.trim();
    (!id.is_empty()).then_some(id)
}

/// How the agents known to the app are related.
#[derive(Clone, Debug, Default)]
pub struct Subagents {
    /// The agents each agent started, oldest first.
    children: HashMap<String, Vec<String>>,
    /// The agent at the top of the chain that started a subagent.
    owners: HashMap<String, String>,
    /// What the subagents of an agent add to its status.
    below: HashMap<String, AgentStatus>,
    /// Subagents whose agent is gone or on another daemon.
    orphans: HashSet<String>,
}

impl Subagents {
    pub fn new(agents: &HashMap<String, AgentEntry>) -> Self {
        let mut links = Self::default();
        for (id, entry) in agents {
            let Some(first_parent) = parent_id(&entry.snapshot) else {
                continue;
            };
            if agents.contains_key(first_parent) {
                links
                    .children
                    .entry(first_parent.to_owned())
                    .or_default()
                    .push(id.clone());
            } else {
                links.orphans.insert(id.clone());
                continue;
            }
            let mut chain = Vec::new();
            let mut at = id.as_str();
            let parent_of = |id: &str| {
                let parent = parent_id(&agents.get(id)?.snapshot)?;
                agents.get_key_value(parent).map(|(id, _)| id.as_str())
            };
            while let Some(parent) = parent_of(at) {
                if parent == id || chain.contains(&parent) {
                    chain.clear();
                    break;
                }
                chain.push(parent);
                at = parent;
            }
            let Some(owner) = chain.last() else {
                continue;
            };
            links.owners.insert(id.clone(), (*owner).to_owned());
            let status = entry.snapshot.agent_status();
            if matches!(status, AgentStatus::NeedsInput | AgentStatus::Running) {
                for above in chain {
                    let below = links.below.entry(above.to_owned()).or_insert(status);
                    *below = status.min(*below);
                }
            }
        }
        for children in links.children.values_mut() {
            children.sort_by(|a, b| {
                let created = |id: &String| agents[id].snapshot.created_at.as_deref();
                created(a).cmp(&created(b)).then_with(|| a.cmp(b))
            });
        }
        links
    }

    pub fn is_empty(&self) -> bool {
        self.owners.is_empty() && self.orphans.is_empty() && self.below.is_empty()
    }

    /// The agents that `id` started, oldest first.
    pub fn of(&self, id: &str) -> &[String] {
        if self.children.is_empty() {
            return &[];
        }
        self.children.get(id).map_or(&[], Vec::as_slice)
    }

    /// The agent a subagent is kept with. `None` for an agent that stands on its own.
    pub fn owner(&self, id: &str) -> Option<&str> {
        if self.owners.is_empty() {
            return None;
        }
        self.owners.get(id).map(String::as_str)
    }

    /// Whether `id` is a subagent that no agent here leads to.
    pub fn is_orphan(&self, id: &str) -> bool {
        !self.orphans.is_empty() && self.orphans.contains(id)
    }

    /// `own`, the status of agent `id`, with what its subagents do.
    pub fn status(&self, id: &str, own: AgentStatus) -> AgentStatus {
        if self.below.is_empty() {
            return own;
        }
        match (own, self.below.get(id)) {
            (_, Some(AgentStatus::NeedsInput)) => AgentStatus::NeedsInput,
            (AgentStatus::Unread | AgentStatus::Idle, Some(below)) => *below,
            _ => own,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agents(list: &[(&str, Option<&str>, &str, &str)]) -> HashMap<String, AgentEntry> {
        list.iter()
            .enumerate()
            .map(|(at, (id, parent, workspace, status))| {
                let snapshot = AgentSnapshot {
                    id: (*id).into(),
                    status: (*status).into(),
                    workspace_id: Some((*workspace).into()),
                    created_at: Some(format!("2026-01-01T00:00:{at:02}Z")),
                    labels: parent.map(|p| [(PARENT_LABEL.to_owned(), p.to_owned())].into()),
                    ..Default::default()
                };
                ((*id).to_owned(), AgentEntry::from_snapshot(snapshot, None))
            })
            .collect()
    }

    fn links(list: &[(&str, Option<&str>, &str, &str)]) -> Subagents {
        Subagents::new(&agents(list))
    }

    #[test]
    fn subagents_belong_to_the_top_of_their_chain() {
        let links = links(&[
            ("main", None, "w1", "idle"),
            ("child", Some("main"), "w1", "idle"),
            ("grandchild", Some("child"), "w1", "running"),
            ("sibling", Some("main"), "w1", "idle"),
        ]);
        assert_eq!(links.owner("main"), None);
        assert_eq!(links.owner("child"), Some("main"));
        assert_eq!(links.owner("grandchild"), Some("main"));
        assert_eq!(links.of("main"), ["child", "sibling"]);
        assert_eq!(links.of("child"), ["grandchild"]);
        for id in ["main", "child"] {
            assert_eq!(links.status(id, AgentStatus::Idle), AgentStatus::Running);
        }
        assert_eq!(links.status("sibling", AgentStatus::Idle), AgentStatus::Idle);
        assert_eq!(links.status("main", AgentStatus::Failed), AgentStatus::Failed);
    }

    #[test]
    fn a_subagent_in_another_workspace_stays_with_its_agent() {
        let links = links(&[
            ("main", None, "w1", "idle"),
            ("elsewhere", Some("main"), "w2", "running"),
        ]);
        assert_eq!(links.owner("elsewhere"), Some("main"));
        assert_eq!(links.of("main"), ["elsewhere"]);
        assert_eq!(links.status("main", AgentStatus::Idle), AgentStatus::Running);
    }

    #[test]
    fn subagents_without_a_reachable_parent_have_no_owner() {
        let links = links(&[
            ("orphan", Some("archived"), "w1", "idle"),
            ("loop-a", Some("loop-b"), "w1", "idle"),
            ("loop-b", Some("loop-a"), "w1", "idle"),
        ]);
        for id in ["orphan", "loop-a", "loop-b"] {
            assert_eq!(links.owner(id), None, "{id}");
            assert_eq!(links.is_orphan(id), id == "orphan", "{id}");
        }
    }
}
