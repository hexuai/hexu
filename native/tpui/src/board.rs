use crate::client::UiCommand;
use crate::state::{AppState, ExplorerTab};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

pub const PLUGIN: &str = "workspace-board";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Post {
    pub id: u64,
    pub time: String,
    pub author: String,
    pub agent_id: Option<String>,
    pub recipients: Vec<String>,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub handle: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Feed {
    pub posts: Vec<Post>,
    pub members: Vec<Member>,
}

#[derive(Default)]
pub struct Draft {
    pub text: String,
    pub pending: Option<u64>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Board {
    pub workspace: Option<String>,
    pub feed: Option<Feed>,
    pub error: Option<String>,
    pub refresh: bool,
    pub drafts: HashMap<String, Draft>,
    pub query: String,
    pub matches: Vec<usize>,
    /// Where the row of each match ends, for this width, text size and pixel density.
    pub row_ends: (Option<[u32; 3]>, Vec<f32>),
    pub members_open: bool,
    pub detail: Option<u64>,
    pub follow: bool,
    watch: u64,
    call: u64,
}

impl Board {
    fn select(&mut self, workspace: Option<String>) -> UiCommand {
        self.watch += 1;
        self.refresh = false;
        if self.workspace != workspace {
            self.workspace = workspace;
            self.query.clear();
            self.detail = None;
            self.members_open = false;
            self.follow = true;
        }
        self.matches.clear();
        self.row_ends.0 = None;
        self.feed = None;
        self.error = None;
        UiCommand::WatchBoard(self.workspace.clone().map(|id| (self.watch, id)))
    }

    pub fn disconnect(&mut self) {
        self.select(None);
        for draft in self.drafts.values_mut() {
            if draft.pending.take().is_some() {
                draft.error = Some("Connection lost. Check the board before posting again.".into());
            }
        }
    }

    pub fn receive(&mut self, watch: u64, result: Result<Feed, String>) {
        if watch != self.watch || self.workspace.is_none() {
            return;
        }
        match result {
            Err(reason) => self.error = Some(reason),
            Ok(update) => {
                if let Some(feed) = &mut self.feed {
                    feed.posts.extend(update.posts);
                    feed.posts.drain(..feed.posts.len().saturating_sub(250));
                } else {
                    self.feed = Some(update);
                }
                if let Some(oldest) = self.feed.as_ref().and_then(|f| f.posts.first())
                    && self.detail.is_some_and(|id| id < oldest.id)
                {
                    self.detail = None;
                }
                self.filter();
            }
        }
    }

    pub fn filter(&mut self) {
        self.matches.clear();
        self.row_ends.0 = None;
        let Some(feed) = &self.feed else { return };
        let query = self.query.trim().to_lowercase();
        if query.is_empty() {
            self.matches.extend(0..feed.posts.len());
            return;
        }
        for (index, post) in feed.posts.iter().enumerate() {
            if post.author.to_lowercase().contains(&query)
                || post.text.to_lowercase().contains(&query)
            {
                self.matches.push(index);
            }
        }
    }

    pub fn submit(&mut self) -> Option<UiCommand> {
        let workspace = self.workspace.as_ref()?;
        let draft = self.drafts.get_mut(workspace)?;
        let text = draft.text.trim();
        if draft.pending.is_some() || text.is_empty() || self.error.is_some() || self.feed.is_none()
        {
            return None;
        }
        self.call += 1;
        draft.pending = Some(self.call);
        draft.error = None;
        Some(UiCommand::PluginCall {
            plugin_id: PLUGIN.into(),
            method: "post".into(),
            input: json!({ "workspaceId": workspace, "text": text }),
            call: self.call,
        })
    }

    pub fn answered(&mut self, call: u64, result: Result<Value, String>) {
        let Some(draft) = self.drafts.values_mut().find(|d| d.pending == Some(call)) else {
            return;
        };
        draft.pending = None;
        match result {
            Err(reason) => draft.error = Some(reason),
            Ok(value) => {
                draft.text.clear();
                if let Some(failed) = value.get("failed").and_then(Value::as_array)
                    && !failed.is_empty()
                {
                    draft.error = Some(format!(
                        "Posted, but could not notify: {}",
                        failed
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
        }
    }
}

impl AppState {
    pub fn sync_board(&mut self, visible: bool) {
        let workspace = if visible
            && self.explorer.active_tab == ExplorerTab::Board
            && self.features().workspace_board
        {
            self.explorer_workspace_id()
        } else {
            None
        };
        if !self.board.refresh && self.board.workspace.as_deref() == workspace {
            return;
        }
        let command = self.board.select(workspace.map(str::to_owned));
        self.send_cmd(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_boards_ignores_stale_posts_and_preserves_unsent_drafts() {
        let mut board = Board::default();
        board.select(Some("a".into()));
        let first = board.watch;
        board.receive(first, Ok(Feed::default()));
        board.drafts.entry("a".into()).or_default().text = "hello".into();
        let Some(UiCommand::PluginCall { call, input, .. }) = board.submit() else {
            panic!()
        };
        assert_eq!(input, json!({"workspaceId": "a", "text": "hello"}));
        assert!(board.submit().is_none());
        board.select(Some("b".into()));
        board.receive(first, Ok(Feed::default()));
        assert!(board.feed.is_none());
        board.receive(board.watch, Ok(Feed::default()));
        board.drafts.entry("b".into()).or_default().text = "next".into();
        board.answered(call, Err("Denied".into()));
        assert_eq!(board.drafts["a"].error.as_deref(), Some("Denied"));
        assert_eq!(board.drafts["a"].text, "hello");
        assert_eq!(board.drafts["b"].text, "next");
        let Some(UiCommand::PluginCall { call, .. }) = board.submit() else {
            panic!()
        };
        board.disconnect();
        board.answered(call, Ok(json!({})));
        assert_eq!(board.drafts["b"].text, "next");
        assert!(board.drafts["b"].pending.is_none());
        assert!(board.drafts["b"].error.is_some());
    }
}
