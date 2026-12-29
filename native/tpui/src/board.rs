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
    /// Unix seconds and the local calendar day of `time`, once received.
    #[serde(skip)]
    pub at: Option<(i64, jiff::civil::Date)>,
    /// The local hour and minute of `time`.
    #[serde(skip)]
    pub clock: String,
}

impl Post {
    fn read_time(&mut self) {
        let time = self.time.parse::<jiff::Timestamp>().ok();
        let Some(time) = time else { return };
        let local = time.to_zoned_datetime(jiff::tz::TimeZone::system());
        self.at = Some((time.as_second(), local.date()));
        self.clock = local.strftime("%H:%M").to_string();
    }

    /// Whether the post goes below `before` without a heading of its own.
    pub fn continues(&self, before: &Self) -> bool {
        const PAUSE: i64 = 5 * 60;
        let (Some((at, day)), Some((before_at, before_day))) = (self.at, before.at) else { return false };
        self.author == before.author
            && self.agent_id == before.agent_id
            && self.recipients == before.recipients
            && day == before_day
            && at - before_at < PAUSE
    }

    /// The bytes of the address list at the start, such as `@parser @tests`. Only it notifies agents.
    pub fn address(&self) -> std::ops::Range<usize> {
        let mut end = 0;
        for word in self.text.split_whitespace() {
            let name = word.strip_prefix('@').map(|name| name.trim_end_matches([',', ':']));
            let is_name = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "-_".contains(c));
            if self.recipients.is_empty() || !name.is_some_and(is_name) {
                break;
            }
            end = word.as_ptr() as usize - self.text.as_ptr() as usize + word.len();
        }
        0..end
    }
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
    pub members_open: bool,
    pub detail: Option<u64>,
    /// Whether the list stays at the newest post.
    pub follow: bool,
    /// The last post that was read when the board was opened, or all of them on the first visit.
    /// Later ones are new.
    pub read: Option<u64>,
    /// The newest post that was on screen since then.
    pub seen: u64,
    /// The heights of the texts in the list, for their width, text size and pixel density.
    pub heights: ([u32; 3], HashMap<u64, f32>),
    /// The next frame goes to the newest post.
    pub jump: bool,
    /// The next answer replaces the feed, as it has all posts.
    replaces: bool,
    watch: u64,
    call: u64,
}

/// The posts that the plugin keeps for each workspace. It deletes older ones.
pub const KEPT_POSTS: usize = 250;

fn read_key(workspace: &str) -> String {
    format!("board/read/{workspace}")
}

impl Board {
    /// Remembers that every post was on screen.
    pub fn mark_read(&mut self) {
        let latest = self.feed.as_ref().and_then(|feed| feed.posts.last()).map_or(0, |post| post.id);
        if let Some(id) = self.workspace.as_ref().filter(|_| latest > self.seen) {
            crate::session::remember(&read_key(id), latest);
            self.seen = latest;
        }
    }

    #[cfg(test)]
    pub const fn watch(&self) -> u64 {
        self.watch
    }

    /// The number of the oldest post that is still kept, if older ones were deleted.
    pub fn oldest_kept(&self) -> Option<u64> {
        let oldest = self.feed.as_ref()?.posts.first()?.id;
        (oldest > 1).then_some(oldest)
    }

    fn select(&mut self, workspace: Option<String>) -> UiCommand {
        self.watch += 1;
        self.refresh = false;
        if self.workspace != workspace {
            self.workspace = workspace;
            self.query.clear();
            self.detail = None;
            self.members_open = false;
            self.follow = true;
            self.matches.clear();
            self.feed = None;
            self.heights.1.clear();
            self.read = self.workspace.as_deref().and_then(|id| crate::session::recall(&read_key(id)));
            self.seen = self.read.unwrap_or_default();
        }
        self.replaces = true;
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
            Ok(mut update) => {
                update.posts.iter_mut().for_each(Post::read_time);
                let replaces = std::mem::take(&mut self.replaces);
                if let Some(feed) = self.feed.as_mut().filter(|_| !replaces) {
                    feed.posts.extend(update.posts);
                    feed.posts.drain(..feed.posts.len().saturating_sub(KEPT_POSTS));
                } else {
                    self.feed = Some(update);
                }
                if let Some(oldest) = self.feed.as_ref().and_then(|f| f.posts.first())
                    && self.detail.is_some_and(|id| id < oldest.id)
                {
                    self.detail = None;
                }
                if self.read.is_none() {
                    self.read = self.feed.as_ref().map(|feed| feed.posts.last().map_or(0, |post| post.id));
                }
                self.filter();
            }
        }
    }

    pub fn filter(&mut self) {
        self.matches.clear();
        let Some(feed) = &self.feed else { return };
        let query = self.query.trim().to_lowercase();
        if query.is_empty() {
            self.matches.extend(0..feed.posts.len());
            return;
        }
        for (index, post) in feed.posts.iter().enumerate() {
            let notified = |member: &Member| post.recipients.contains(&member.id) && member.name.to_lowercase().contains(&query);
            if post.author.to_lowercase().contains(&query)
                || post.text.to_lowercase().contains(&query)
                || feed.members.iter().any(notified)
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
        let Some((workspace, draft)) = self.drafts.iter_mut().find(|(_, d)| d.pending == Some(call)) else {
            return;
        };
        draft.pending = None;
        match result {
            Err(reason) => draft.error = Some(reason),
            Ok(value) => {
                draft.text.clear();
                // Who posts has read the board up to there.
                if self.workspace.as_ref() == Some(workspace)
                    && let Some(id) = value.pointer("/post/id").and_then(Value::as_u64)
                {
                    self.read = self.read.max(Some(id));
                }
                if let Some(failed) = value.get("failed").and_then(Value::as_array)
                    && !failed.is_empty()
                {
                    let members = self.feed.as_ref().map(|feed| feed.members.as_slice()).unwrap_or_default();
                    let name = |id: &str| members.iter().find(|m| m.id == id).map_or_else(|| id.to_owned(), |m| m.name.clone());
                    let names: Vec<_> = failed.iter().filter_map(Value::as_str).map(name).collect();
                    draft.error = Some(format!("Posted, but could not notify: {}", names.join(", ")));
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

    #[test]
    fn only_the_leading_names_of_a_post_that_notified_someone_are_its_address() {
        let address = |text: &str, recipients: &[&str]| {
            let recipients = recipients.iter().map(|id| (*id).to_owned()).collect();
            let post = Post { text: text.into(), recipients, ..Default::default() };
            text[post.address()].to_owned()
        };
        assert_eq!(address("@a, @b-1: look at @c", &["x"]), "@a, @b-1:");
        assert_eq!(address("@a look", &[]), "", "it reached nobody");
        assert_eq!(address("ask @a", &["x"]), "");
        assert_eq!(address("@all", &["x"]), "@all");
    }

    #[test]
    fn posts_are_grouped_by_author_time_and_day() {
        let post = |author: &str, time: &str| {
            let mut post = Post { author: author.into(), time: time.into(), ..Default::default() };
            post.read_time();
            post
        };
        let first = post("Parser", "2026-12-29T10:00:00Z");
        assert!(post("Parser", "2026-12-29T10:04:59Z").continues(&first));
        assert!(!post("Parser", "2026-12-29T10:05:00Z").continues(&first));
        assert!(!post("Tests", "2026-12-29T10:01:00Z").continues(&first));
        assert!(!post("Parser", "soon").continues(&first));
    }

    #[test]
    fn a_refresh_replaces_the_posts_without_an_empty_board_between() {
        let mut board = Board::default();
        let feed = |ids: &[u64]| Feed { posts: ids.iter().map(|id| Post { id: *id, ..Default::default() }).collect(), members: Vec::new() };
        board.select(Some("a".into()));
        board.receive(board.watch, Ok(feed(&[1, 2])));
        board.receive(board.watch, Ok(feed(&[3])));
        assert_eq!(board.feed.as_ref().unwrap().posts.len(), 3);
        board.select(Some("a".into()));
        assert_eq!(board.feed.as_ref().unwrap().posts.len(), 3);
        board.receive(board.watch, Ok(feed(&[1, 2, 3, 4])));
        assert_eq!(board.matches, [0, 1, 2, 3]);
        assert_eq!(board.feed.as_ref().unwrap().posts.len(), 4);
    }
}
