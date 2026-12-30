#[cfg(test)]
mod tests;

use super::{AppState, reading_key};
use crate::display::plural;
use crate::protocol::AgentStatus;
use crate::session::forget;
use crate::tabs_layout::{PaneContent, TabGroupColor};
use std::collections::HashSet;

/// Above this, a start drops the marks of closed tabs whose agents are not listed.
pub(super) const MAX_CLOSED_TABS: usize = 1000;

impl AppState {
    /// Closes a tab and selects its neighbour cleanly, fetching/subscribing it.
    pub fn close_tab(&mut self, id: &str) {
        let visible_before = self.visual_workspace_tabs();
        let vis_pos = visible_before.iter().position(|t| t == id);
        let parent_for_redirect = self
            .agents
            .get(id)
            .and_then(|a| crate::subagents::parent_id(&a.snapshot))
            .map(ToOwned::to_owned)
            .filter(|p| p != id && self.agents.contains_key(p) && !self.closed_tabs.contains(p));
        let remaining_split_content = self.drop_tab(id);
        if self.selected_agent_id.as_deref() == Some(id) {
            let remaining: Vec<String> = visible_before
                .into_iter()
                .filter(|t| t != id && self.agents.contains_key(t))
                .collect();
            let next = parent_for_redirect.or_else(|| {
                vis_pos.and_then(|idx| {
                    remaining
                        .get(idx)
                        .or_else(|| idx.checked_sub(1).and_then(|i| remaining.get(i)))
                        .cloned()
                })
            });
            if let Some(next_id) = next {
                self.select_agent(next_id);
            } else {
                self.swap_draft(Some(id), None);
                self.selected_agent_id = None;
                if let Some(ws_id) = self.selected_workspace_id.as_deref() {
                    self.active_agent_by_workspace.remove(ws_id);
                }
            }
        }
        if !self.is_split()
            && let Some(content) = remaining_split_content
            && !content.is_agent()
        {
            self.open_single_content(content);
        }
        self.subscribe_timelines();
    }

    /// Takes the tab of a missing agent out of the strip. If the agent returns, so does the tab,
    /// unless the user had closed it.
    pub(super) fn forget_tab(&mut self, id: &str) {
        let closed = self.closed_tabs.contains(id);
        self.close_tab(id);
        if !closed {
            self.closed_tabs.remove(id);
        }
    }

    /// Removes tab from strip (keeps draft for reopening via sidebar).
    /// Returns the surviving split pane content if closing this tab collapsed a split layout.
    fn drop_tab(&mut self, id: &str) -> Option<PaneContent> {
        self.closed_tabs.insert(id.to_owned());
        self.open_tabs.retain(|t| t != id);
        self.tab_groups.remove_tab(id);
        self.tab_groups.unpin(id);
        self.broadcast.remove_target(id);
        self.finish_drop_tab(id)
    }

    /// Filter the shared lists once. Pane removal still follows the original close order.
    fn drop_tabs(&mut self, ids: Vec<String>) {
        match ids.as_slice() {
            [] => return,
            [id] => {
                self.drop_tab(id);
                return;
            }
            _ => {}
        }
        let closing: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let keep = |id: &str| !closing.contains(id);
        self.open_tabs.retain(|id| keep(id));
        self.tab_groups.prune(keep);
        self.broadcast.prune(keep);
        let count = closing.len();
        drop(closing);
        self.closed_tabs.reserve(count);
        for id in &ids {
            self.finish_drop_tab(id);
        }
        self.closed_tabs.extend(ids);
    }

    fn finish_drop_tab(&mut self, id: &str) -> Option<PaneContent> {
        self.closing_tabs.remove(id);
        let mut remaining_single = None;
        if let Some(mut layout) = self.split_layout.take() {
            let mut keep_split = true;
            while let Some(pane_id) = layout.pane_for_agent(id) {
                if let Some(rem) = layout.close_pane_content(pane_id) {
                    keep_split = false;
                    remaining_single = rem;
                    break;
                }
            }
            if keep_split {
                self.split_layout = Some(layout);
            } else {
                self.clear_split_docks();
            }
        }
        forget(&reading_key(id));
        if let Some(tl) = self.timelines.get_mut(id) {
            tl.current = false;
        }
        remaining_single
    }

    /// Brings back the closed tabs of a workspace.
    pub fn reopen_tabs(&mut self, workspace_id: String) {
        for id in self.workspace_agents(&workspace_id) {
            self.closed_tabs.remove(&id);
            self.cancelling_closed_tabs.remove(&id);
        }
        self.select_workspace(workspace_id);
    }

    pub(crate) fn active_provider_subagents(&self, parent_id: &str) -> usize {
        self.provider_subagents_of(parent_id)
            .iter()
            .filter(|desc| !desc.is_archived() && desc.agent_status() == AgentStatus::Running)
            .count()
    }

    pub(crate) fn agent_is_actively_working(&self, agent_id: &str) -> bool {
        let Some(agent) = self.agents.get(agent_id).map(|a| &a.snapshot) else {
            return false;
        };
        agent.is_running()
            || agent.has_pending_permissions()
            || agent.background_tasks() > 0
            || self.active_provider_subagents(agent_id) > 0
    }

    pub(crate) fn tab_has_active_work(&self, agent_id: &str) -> bool {
        self.agent_is_actively_working(agent_id) || self.unfinished_below(agent_id) > 0
    }

    fn is_panel_managed_agent(&self, agent_id: &str) -> bool {
        self.spydr.owns(agent_id) || self.bug_reports.owns(agent_id)
    }

    /// Reopens a closed top-level tab whenever its agent is actively working so running work never
    /// continues unseen. Returns `true` when the tab was reopened.
    pub(crate) fn sync_closed_tab_activity(&mut self, agent_id: &str) -> bool {
        if !self.tab_has_active_work(agent_id) {
            self.cancelling_closed_tabs.remove(agent_id);
            return false;
        }
        if self.cancelling_closed_tabs.contains(agent_id)
            || !self.closed_tabs.contains(agent_id)
            || self.is_panel_managed_agent(agent_id)
            || self.subagents.owner(agent_id).is_some()
        {
            return false;
        }
        self.closed_tabs.remove(agent_id);
        if !self.open_tabs.contains(&agent_id.to_owned()) {
            self.open_tabs.push(agent_id.to_owned());
        }
        self.changes.pane(crate::pane::Pane::Tabs);
        self.changes.pane(crate::pane::Pane::Sidebar);
        true
    }

    pub(super) fn reopen_working_tabs(&mut self) {
        if self.closed_tabs.is_empty() && self.cancelling_closed_tabs.is_empty() {
            return;
        }
        let ids: Vec<String> = self
            .closed_tabs
            .iter()
            .chain(self.cancelling_closed_tabs.iter())
            .cloned()
            .collect();
        let mut reopened = false;
        for id in ids {
            reopened |= self.sync_closed_tab_activity(&id);
        }
        if reopened {
            self.subscribe_timelines();
        }
    }

    /// Closes every idle visible tab in the current strip except `keep_id`. Running tabs stay open.
    pub fn close_other_tabs(&mut self, keep_id: &str) {
        let mut to_close = self.displayed_workspace_tabs();
        let mut skipped = 0usize;
        to_close.retain(|id| {
            if id == keep_id {
                return false;
            }
            if self.tab_has_active_work(id) {
                skipped += 1;
                return false;
            }
            true
        });
        self.drop_tabs(to_close);
        if self.agents.contains_key(keep_id) {
            self.select_agent(keep_id.to_owned());
        }
        if skipped > 0 {
            self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
        }
        self.subscribe_timelines();
    }

    /// Closes every idle visible tab to the right of `anchor_id`. Running tabs stay open.
    pub fn close_tabs_to_right(&mut self, anchor_id: &str) {
        let mut to_close = self.tab_groups.visual_tabs(&self.displayed_workspace_tabs());
        let Some(pos) = to_close.iter().position(|t| t == anchor_id) else {
            return;
        };
        to_close.drain(..=pos);
        let mut skipped = 0usize;
        to_close.retain(|id| {
            if self.tab_has_active_work(id) {
                skipped += 1;
                return false;
            }
            true
        });
        if to_close.is_empty() {
            if skipped > 0 {
                self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
            }
            return;
        }
        let closing_selected = self
            .selected_agent_id
            .as_deref()
            .is_some_and(|sel| to_close.iter().any(|id| id == sel));
        self.drop_tabs(to_close);
        if closing_selected && self.agents.contains_key(anchor_id) {
            self.select_agent(anchor_id.to_owned());
        }
        if skipped > 0 {
            self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
        }
        self.subscribe_timelines();
    }

    pub fn tab_filter_query(&self) -> Option<&str> {
        let query = self.sidebar_filter.trim();
        (self.filter_open_tabs && !query.is_empty()).then_some(query)
    }

    fn tab_matches_query(&self, id: &str, query: &str) -> bool {
        self.agents.get(id).is_some_and(|entry| entry.matches(query))
    }

    pub fn workspace_tab_match_count(&self) -> (usize, usize) {
        let query = self.sidebar_filter.trim().to_ascii_lowercase();
        let tabs = self.workspace_tabs();
        let matching = tabs.iter().filter(|id| self.tab_matches_query(id, &query)).count();
        (matching, tabs.len())
    }

    pub fn displayed_workspace_tabs(&self) -> Vec<String> {
        let query = self.tab_filter_query().map(str::to_ascii_lowercase);
        let mut tabs = self.workspace_tabs();
        tabs.retain(|id| self.tab_matches_query(id, query.as_deref().unwrap_or_default()));
        tabs
    }

    /// Visual tab order for the active workspace after grouping tabs beside their group chips.
    pub fn visual_workspace_tabs(&self) -> Vec<String> {
        self.tab_groups.visual_tabs(&self.workspace_tabs())
    }

    /// Saves a new tab order for the active workspace (or `open_tabs` when no workspace is active).
    pub fn set_workspace_tab_order(&mut self, order: Vec<String>) {
        if let Some(ws_id) = self.selected_workspace_id.clone() {
            let mut deduped = Vec::with_capacity(order.len());
            let mut seen: HashSet<String> = HashSet::with_capacity(order.len());
            for id in order {
                if seen.insert(id.clone()) {
                    deduped.push(id);
                }
            }
            if let Some(prev) = self.tab_order.get(&ws_id) {
                for id in prev {
                    if self.agents.contains_key(id) && seen.insert(id.clone()) {
                        deduped.push(id.clone());
                    }
                }
            }
            self.tab_order.insert(ws_id, deduped);
        } else {
            let mut remaining: HashSet<&str> = self.open_tabs.iter().map(String::as_str).collect();
            let mut next = Vec::with_capacity(remaining.len());
            for id in order {
                if remaining.remove(id.as_str()) {
                    next.push(id);
                }
            }
            for id in &self.open_tabs {
                if remaining.remove(id.as_str()) {
                    next.push(id.clone());
                }
            }
            self.open_tabs = next;
        }
    }

    /// Reorders a pinned tab among pins or updates an unpinned tab’s order and group.
    pub fn reorder_tab(
        &mut self,
        tab_id: &str,
        new_visual_order: Vec<String>,
        target_group: Option<(&str, usize)>,
    ) {
        if self.tab_groups.is_pinned(tab_id) {
            self.tab_groups.reorder_pins(&new_visual_order);
            return;
        }
        match target_group {
            Some((group_id, member_idx)) => {
                self.tab_groups.add_tab_at(tab_id, group_id, member_idx);
            }
            None => {
                self.tab_groups.remove_tab(tab_id);
            }
        }
        self.set_workspace_tab_order(new_visual_order);
    }

    pub fn create_tab_group(
        &mut self,
        initial_tab: Option<String>,
        name: Option<String>,
    ) -> String {
        self.tab_groups.create_group(initial_tab, name)
    }

    pub fn add_tab_to_group(&mut self, tab_id: &str, group_id: &str) {
        self.tab_groups.add_tab(tab_id, group_id);
    }

    pub fn remove_tab_from_group(&mut self, tab_id: &str) {
        self.tab_groups.remove_tab(tab_id);
    }

    pub fn toggle_tab_group_collapsed(&mut self, group_id: &str) {
        self.tab_groups.toggle_collapsed(group_id);
    }

    pub fn rename_tab_group(&mut self, group_id: &str, name: String) {
        self.tab_groups.rename(group_id, name);
    }

    pub fn set_tab_group_color(&mut self, group_id: &str, color: TabGroupColor) {
        self.tab_groups.set_color(group_id, color);
    }

    pub fn ungroup_tabs(&mut self, group_id: &str) {
        self.tab_groups.ungroup(group_id);
    }

    pub fn close_tab_group(&mut self, group_id: &str) {
        let members = self
            .tab_groups
            .get(group_id)
            .map(|g| g.members.clone())
            .unwrap_or_default();
        self.tab_groups.ungroup(group_id);
        let mut skipped = 0usize;
        for id in members {
            if self.tab_has_active_work(&id) {
                skipped += 1;
            } else {
                self.close_tab(&id);
            }
        }
        if skipped > 0 {
            self.show_toast(format!("Kept {} open", plural(skipped, "running tab")));
        }
    }

    pub fn toggle_broadcast_target(&mut self, agent_id: &str) {
        if !self.agents.contains_key(agent_id) {
            return;
        }
        let current = self.selected_agent_id.clone();
        self.broadcast
            .toggle_target(agent_id, current.as_deref());
        self.subscribe_timelines();
    }

    pub fn set_broadcast_targets(&mut self, targets: Vec<String>) {
        let valid: Vec<String> = targets
            .into_iter()
            .filter(|id| self.agents.contains_key(id))
            .collect();
        self.broadcast.set_targets(valid);
        self.subscribe_timelines();
    }

    pub fn broadcast_to_group(&mut self, group_id: &str) {
        let members: Vec<String> = self
            .tab_groups
            .get(group_id)
            .map(|g| g.members.clone())
            .unwrap_or_default();
        self.start_broadcast(members, "tab");
    }

    /// Points the message box at `targets`, which takes at least two of them.
    fn start_broadcast(&mut self, targets: Vec<String>, noun: &str) {
        self.set_broadcast_targets(targets);
        let count = self.broadcast_valid_targets().len();
        if count == 0 {
            self.broadcast.clear();
            self.show_toast("Multi-send needs at least two open tabs");
            return;
        }
        self.focus_composer = true;
        self.show_toast(format!("Messages now go to {}", plural(count, noun)));
    }

    pub fn broadcast_to_split_panes(&mut self) {
        self.start_broadcast(self.split_visible_agents(), "pane");
    }

    pub fn broadcast_to_open_tabs(&mut self) {
        self.start_broadcast(self.visual_workspace_tabs(), "tab");
    }

    pub fn clear_broadcast(&mut self) {
        self.broadcast.clear();
    }

    /// The agents that get the next message besides the usual one. A single pick waits for a
    /// second, or the message would leave for another tab than the one on screen.
    pub fn broadcast_valid_targets(&self) -> Vec<String> {
        if !self.broadcast.active {
            return Vec::new();
        }
        let known = |id: &&String| self.agents.contains_key(*id);
        let targets: Vec<String> = self.broadcast.targets.iter().filter(known).cloned().collect();
        if targets.len() < 2 { Vec::new() } else { targets }
    }
}
