//! Sessions that agent CLIs kept on the daemon's host and Paseo does not list, and bringing them in.

use crate::ask::Ask;
use crate::protocol::{AgentSnapshot, ProviderSnapshotEntry};
use crate::state::{ActiveView, AppState, ConnectionState, home_relative, parse_iso_secs, plural};
use crate::ui::widgets::single_line_summary;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many sessions of each provider are asked for. The daemon ranks all of them for every request,
/// so a longer list replaces the shorter one. It refuses more than the last.
const LIMITS: [u32; 3] = [25, 75, 200];
/// How long typing has to pause before the daemon searches.
const TYPING: Duration = Duration::from_millis(200);
/// After this long without an answer, the next session gets its turn.
const PATIENCE: Duration = Duration::from_secs(120);
/// The longest title and message shown, in bytes.
const SHOWN: usize = 240;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Session {
    /// The provider and the id it gave the session.
    pub key: String,
    pub provider: String,
    pub handle: String,
    pub cwd: String,
    /// `cwd` as it is shown.
    pub folder: String,
    pub title: String,
    /// The last message, unless it is the title.
    pub preview: String,
    pub at: Option<i64>,
    /// It ran in a folder for temporary files, as the runs of scripts and tests do.
    is_temporary: bool,
    /// What a search looks through, in lower case.
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    provider_id: String,
    provider_handle_id: String,
    cwd: String,
    title: Option<String>,
    first_prompt_preview: Option<String>,
    last_prompt_preview: Option<String>,
    #[serde(default)]
    last_activity_at: String,
}

impl From<Entry> for Session {
    fn from(entry: Entry) -> Self {
        let shown = |text: &Option<String>| single_line_summary(text.as_deref().unwrap_or_default(), SHOWN);
        let [title, first, last] = [&entry.title, &entry.first_prompt_preview, &entry.last_prompt_preview].map(shown);
        let raw = [&entry.title, &entry.first_prompt_preview, &entry.last_prompt_preview];
        let mut text = raw.into_iter().flatten().map(|text| text.to_lowercase()).collect::<Vec<_>>().join("\n");
        text.push('\n');
        text.push_str(&entry.cwd.to_lowercase());
        let title = [title, first.clone()].into_iter().find(|text| !text.is_empty());
        let title = title.unwrap_or_else(|| "Untitled session".to_owned());
        let preview = [last, first].into_iter().find(|text| !text.is_empty() && *text != title).unwrap_or_default();
        Self {
            key: format!("{}\0{}", entry.provider_id, entry.provider_handle_id),
            folder: home_relative(Path::new(&entry.cwd)),
            at: parse_iso_secs(&entry.last_activity_at),
            is_temporary: is_temporary(&entry.cwd),
            provider: entry.provider_id,
            handle: entry.provider_handle_id,
            cwd: entry.cwd,
            title,
            preview,
            text,
        }
    }
}

/// Whether a folder of the daemon's host, which may run another system, is for temporary files.
fn is_temporary(folder: &str) -> bool {
    const FOLDERS: [&str; 7] =
        ["/tmp", "/var/tmp", "/dev/shm", "/var/folders", "/private/tmp", "/private/var/tmp", "/private/var/folders"];
    const ON_A_DRIVE: [&str; 3] = ["/temp", "/tmp", "/windows/temp"];
    let is_in = |path: &str, folder: &&str| {
        path.strip_prefix(*folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    if folder.as_bytes().get(1) != Some(&b':') {
        return FOLDERS.iter().any(|temporary| is_in(folder, temporary));
    }
    let path = folder[2..].replace('\\', "/").to_lowercase();
    ON_A_DRIVE.iter().any(|temporary| is_in(&path, temporary)) || format!("{path}/").contains("/appdata/local/temp/")
}

/// What the lists were asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Search {
    cwd: Option<String>,
    query: String,
    limit: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum Progress {
    Loading,
    Loaded,
    Failed(String),
}

/// The sessions of one provider. The last ones stay until new ones arrive.
struct Listing {
    provider: String,
    sessions: Vec<Arc<Session>>,
    /// How many the daemon left out because Paseo has them.
    in_paseo: usize,
    progress: Progress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Waiting,
    Running,
    /// `asked` is the search that was current then. A later one that finds the session again says
    /// that its agent is gone.
    Done { agent_id: String, asked: u64 },
    Failed(String),
}

/// How far the sessions are that were chosen together, or while others were coming in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    /// Its only session is opened once it is in.
    opens: bool,
}

impl Batch {
    pub fn summary(self) -> String {
        match (self.done, self.failed) {
            (done, 0) => format!("{} imported", plural(done, "session")),
            (0, failed) => format!("{} not imported", plural(failed, "session")),
            (done, failed) => format!("{} imported, {failed} failed", plural(done, "session")),
        }
    }
}

#[derive(Default)]
pub struct SessionImport {
    pub query: String,
    /// Only sessions of the open workspace's folder.
    pub only_here: bool,
    /// Also sessions that ran in folders for temporary files.
    pub with_temporary: bool,
    /// The only provider whose sessions are listed.
    pub provider: Option<String>,
    /// The place in `rows` that the arrow keys move.
    pub cursor: Option<usize>,
    /// Ticked sessions, which stay so while the list shows others.
    pub ticked: Vec<Arc<Session>>,
    pub batch: Batch,
    pub search_field: Option<egui::Id>,
    /// Which of [`LIMITS`] applies.
    pages: usize,
    asked: Option<Search>,
    /// Counts the searches. An answer to an earlier one is dropped.
    pub generation: u64,
    typed_at: Option<Instant>,
    listings: Vec<Listing>,
    jobs: HashMap<String, Job>,
    waiting: VecDeque<Arc<Session>>,
    running: Option<(Arc<Session>, Instant)>,
    /// What `rows` and the counts were made for: the provider, the text, and whether temporary folders
    /// are left out. `None` if a list changed.
    arranged: Option<(Option<String>, String, bool)>,
    rows: Vec<Arc<Session>>,
    counts: Vec<(String, usize)>,
    temporary: usize,
}

impl SessionImport {
    /// The sessions to show, latest first.
    pub fn rows(&self) -> &[Arc<Session>] {
        &self.rows
    }

    /// How many sessions of each provider the search finds, most first.
    pub fn counts(&self) -> &[(String, usize)] {
        &self.counts
    }

    /// How many sessions the search finds in folders for temporary files, listed or not.
    pub fn temporary(&self) -> usize {
        self.temporary
    }

    /// Whether sessions in folders for temporary files are left out. Someone who works in one and
    /// asks for its sessions gets them.
    pub fn hides_temporary(&self) -> bool {
        !self.with_temporary && !self.only_here
    }

    /// Asks for more if so many sessions are left out that little is listed.
    fn fill_up(&mut self) {
        let sessions = || self.listings.iter().flat_map(|listing| &listing.sessions);
        let listed = sessions().filter(|session| !session.is_temporary).count();
        if self.hides_temporary()
            && listed < LIMITS[0] as usize
            && sessions().any(|session| session.is_temporary)
            && self.has_more()
            && !self.is_loading()
        {
            self.show_more();
        }
    }

    pub fn job(&self, session: &Session) -> Option<&Job> {
        self.jobs.get(&session.key)
    }

    pub fn is_ticked(&self, session: &Session) -> bool {
        self.ticked.iter().any(|ticked| ticked.key == session.key)
    }

    /// Ticks a session or takes the tick away. One that is in already, or on its way, has none.
    pub fn toggle(&mut self, session: &Arc<Session>) {
        if self.is_ticked(session) {
            self.ticked.retain(|ticked| ticked.key != session.key);
        } else if matches!(self.job(session), None | Some(Job::Failed(_))) {
            self.ticked.push(session.clone());
        }
    }

    pub fn is_loading(&self) -> bool {
        self.asked.is_none() || self.listings.iter().any(|listing| listing.progress == Progress::Loading)
    }

    pub fn is_importing(&self) -> bool {
        self.running.is_some() || !self.waiting.is_empty()
    }

    pub fn has_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The providers whose sessions could not be read, and why.
    pub fn failures(&self) -> impl Iterator<Item = (&str, &str)> {
        self.listings.iter().filter_map(|listing| match &listing.progress {
            Progress::Failed(reason) => Some((listing.provider.as_str(), reason.as_str())),
            _ => None,
        })
    }

    pub fn in_paseo(&self) -> usize {
        self.listings.iter().map(|listing| listing.in_paseo).sum()
    }

    /// Whether a provider filled its page, so that it may have more.
    pub fn has_more(&self) -> bool {
        let limit = LIMITS[self.pages] as usize;
        self.pages + 1 < LIMITS.len() && self.listings.iter().any(|listing| listing.sessions.len() >= limit)
    }

    pub fn show_more(&mut self) {
        self.pages = (self.pages + 1).min(LIMITS.len() - 1);
    }

    /// Call it when the text of the search changed.
    pub fn typed(&mut self) {
        self.typed_at = Some(Instant::now());
        self.cursor = None;
    }

    /// Reads the lists again. They stay on screen until the new ones are there.
    pub fn refresh(&mut self) {
        self.asked = None;
        self.typed_at = None;
    }

    /// Forgets everything of a daemon. Its late answers must not match a search of the next one.
    pub fn reset(&mut self) {
        *self = Self { generation: self.generation + 1, ..Self::default() };
    }

    /// Takes the sessions that wait off the queue and ticks them again.
    pub fn stop(&mut self) {
        for session in std::mem::take(&mut self.waiting) {
            self.jobs.remove(&session.key);
            self.batch.total -= 1;
            self.ticked.push(session);
        }
    }

    /// The connection dropped, and with it every answer that was due.
    pub fn disconnected(&mut self) {
        self.stop();
        if let Some((session, _)) = self.running.take() {
            self.fail(&session.key, "The connection dropped before the daemon answered".to_owned());
        }
        self.generation += 1;
        self.refresh();
    }

    fn fail(&mut self, key: &str, reason: String) {
        self.jobs.insert(key.to_owned(), Job::Failed(reason));
        self.batch.failed += 1;
    }

    /// Makes `rows` and `counts` again if anything they show changed.
    pub fn arrange(&mut self) {
        let query = self.query.trim();
        let hides = self.hides_temporary();
        let is_same = |(provider, text, hid): &(Option<String>, String, bool)| {
            *provider == self.provider && text == query && *hid == hides
        };
        if self.arranged.as_ref().is_some_and(is_same) {
            return;
        }
        // The daemon searches the same texts, so this never hides what it found.
        let text = query.to_lowercase();
        let finds = |session: &&Arc<Session>| text.is_empty() || session.text.contains(&text);
        self.counts.clear();
        self.rows.clear();
        self.temporary = 0;
        for listing in &self.listings {
            let before = self.rows.len();
            for session in listing.sessions.iter().filter(finds) {
                self.temporary += usize::from(session.is_temporary);
                if !(hides && session.is_temporary) {
                    self.rows.push(session.clone());
                }
            }
            let count = self.rows.len() - before;
            if count > 0 {
                self.counts.push((listing.provider.clone(), count));
            }
            if self.provider.as_ref().is_some_and(|only| *only != listing.provider) {
                self.rows.truncate(before);
            }
        }
        self.counts.sort_by(|(a, more), (b, less)| less.cmp(more).then_with(|| a.cmp(b)));
        self.rows.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.key.cmp(&b.key)));
        self.cursor = self.cursor.filter(|at| *at < self.rows.len());
        self.arranged = Some((self.provider.clone(), query.to_owned(), hides));
    }
}

fn is_enabled(provider: &&ProviderSnapshotEntry) -> bool {
    provider.enabled != Some(false)
}

impl AppState {
    /// Gives up on an import that takes too long, for the ones after it. Call it whatever page is open.
    pub fn watch_import(&mut self, ctx: &egui::Context) {
        let Some((session, since)) = &self.session_import.running else {
            return;
        };
        let left = PATIENCE.saturating_sub(since.elapsed());
        if left.is_zero() {
            let key = session.key.clone();
            self.take_import(&key, Err("The daemon did not answer in two minutes".to_owned()));
            self.changes.everything();
        }
        if self.session_import.running.is_some() {
            ctx.request_repaint_after(if left.is_zero() { PATIENCE } else { left });
        }
    }

    /// Asks for the sessions that the page is set to.
    pub fn follow_session_import(&mut self, ctx: &egui::Context) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            return;
        }
        let searches = self.features().import_session_search;
        let here = self.selected_directory().filter(|_| self.session_import.only_here).map(str::to_owned);
        let import = &mut self.session_import;
        import.fill_up();
        let wanted = Search {
            cwd: here,
            query: if searches { import.query.trim().to_owned() } else { String::new() },
            limit: LIMITS[import.pages],
        };
        let providers = self.providers.iter().filter(is_enabled);
        let same_providers = providers.clone().map(|entry| &entry.provider).eq(import.listings.iter().map(|l| &l.provider));
        if same_providers && import.asked.as_ref() == Some(&wanted) {
            return;
        }
        if let Some(left) = import.typed_at.map(|at| TYPING.saturating_sub(at.elapsed()))
            && !left.is_zero()
        {
            ctx.request_repaint_after(left);
            return;
        }
        let moved = import.asked.as_ref().is_some_and(|asked| asked.cwd != wanted.cwd);
        let mut before = std::mem::take(&mut import.listings);
        import.generation += 1;
        import.listings = providers
            .map(|entry| {
                let old = before.iter().position(|listing| listing.provider == entry.provider).filter(|_| !moved);
                let old = old.map(|at| before.swap_remove(at));
                let (sessions, in_paseo) = old.map_or_else(Default::default, |old| (old.sessions, old.in_paseo));
                Listing { provider: entry.provider.clone(), sessions, in_paseo, progress: Progress::Loading }
            })
            .collect();
        import.arranged = None;
        import.asked = Some(wanted.clone());
        // One request each, so that a slow provider does not keep the others back.
        let asks: Vec<_> = import.listings.iter().map(|listing| Ask::ImportableSessions {
            provider: listing.provider.clone(),
            cwd: wanted.cwd.clone(),
            query: wanted.query.clone(),
            limit: wanted.limit,
            generation: import.generation,
        }).collect();
        for ask in asks {
            self.ask(ask);
        }
    }

    pub(crate) fn take_importable(&mut self, provider: &str, generation: u64, output: Result<Value, String>) {
        let import = &mut self.session_import;
        if generation != import.generation {
            return;
        }
        let Some(listing) = import.listings.iter_mut().find(|listing| listing.provider == provider) else {
            return;
        };
        import.arranged = None;
        let answer = match output {
            Ok(answer) => answer,
            Err(reason) => {
                listing.progress = Progress::Failed(reason);
                return;
            }
        };
        let errors = answer.get("providerErrors").and_then(Value::as_array);
        if let Some(error) = errors.and_then(|errors| errors.first()) {
            let reason = error.get("message").and_then(Value::as_str).unwrap_or("no reason given");
            listing.progress = Progress::Failed(reason.to_owned());
            return;
        }
        let entries: Vec<Entry> = crate::answers::list(&answer, "entries");
        listing.sessions = entries.into_iter().map(|entry| Arc::new(Session::from(entry))).collect();
        listing.in_paseo = answer.get("filteredAlreadyImportedCount").and_then(Value::as_u64).unwrap_or(0) as usize;
        listing.progress = Progress::Loaded;
        for session in &listing.sessions {
            if matches!(import.jobs.get(&session.key), Some(Job::Done { asked, .. }) if *asked < generation) {
                import.jobs.remove(&session.key);
            }
        }
    }

    /// Imports sessions one after the other, since the daemon starts the agent of each.
    pub fn import_sessions(&mut self, sessions: Vec<Arc<Session>>) {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            return self.show_toast("Not imported: the daemon is not connected");
        }
        let import = &mut self.session_import;
        if !import.is_importing() {
            import.batch = Batch::default();
        }
        for session in sessions {
            import.ticked.retain(|ticked| ticked.key != session.key);
            if matches!(import.jobs.get(&session.key), None | Some(Job::Failed(_))) {
                import.jobs.insert(session.key.clone(), Job::Waiting);
                import.batch.total += 1;
                import.batch.opens = import.batch.total == 1;
                import.waiting.push_back(session);
            }
        }
        self.import_next();
    }

    fn import_next(&mut self) {
        // Several workspaces can share a folder. The daemon refuses one of another folder.
        let open = self.selected_workspace_id.clone().zip(self.selected_directory().map(str::to_owned));
        let import = &mut self.session_import;
        if import.running.is_some() {
            return;
        }
        if let Some(session) = import.waiting.pop_front() {
            import.jobs.insert(session.key.clone(), Job::Running);
            import.running = Some((session.clone(), Instant::now()));
            self.ask(Ask::ImportSession {
                key: session.key.clone(),
                provider: session.provider.clone(),
                handle: session.handle.clone(),
                cwd: session.cwd.clone(),
                workspace_id: open.filter(|(_, folder)| *folder == session.cwd).map(|(id, _)| id),
            });
        }
    }

    pub(crate) fn take_import(&mut self, key: &str, output: Result<Value, String>) {
        let import = &mut self.session_import;
        let was_running = import.running.take_if(|(session, _)| session.key == key).is_some();
        let imported = output.and_then(|answer| {
            let agent = answer.get("agent").and_then(|agent| AgentSnapshot::deserialize(agent).ok());
            let id = answer.get("agentId").and_then(Value::as_str).map(str::to_owned);
            let id = id.or_else(|| agent.as_ref().map(|agent| agent.id.clone()));
            Ok((id.ok_or("The daemon did not say which agent it made")?, agent))
        });
        let agent_id = match imported {
            Ok((id, agent)) => {
                // It was given up on, and came in after all.
                if !was_running && matches!(import.jobs.get(key), Some(Job::Failed(_))) {
                    import.batch.failed = import.batch.failed.saturating_sub(1);
                }
                import.batch.done += 1;
                import.jobs.insert(key.to_owned(), Job::Done { agent_id: id.clone(), asked: import.generation });
                import.ticked.retain(|ticked| ticked.key != key);
                if let Some(agent) = agent.filter(|_| !self.agents.contains_key(&id)) {
                    let entry = self.agent_entry(agent, None);
                    self.agents.insert(id.clone(), entry);
                    self.rebuild_sorted_agents();
                    self.sidebar_tree.mark_dirty();
                }
                Some(id)
            }
            Err(reason) => {
                if was_running {
                    import.fail(key, reason);
                }
                None
            }
        };
        if !was_running {
            return;
        }
        self.import_next();
        let import = &self.session_import;
        if import.is_importing() {
            return;
        }
        let (batch, on_page) = (import.batch, self.active_view == ActiveView::ImportSessions);
        match agent_id {
            // Whoever imports a single session wants to go on with it.
            Some(id) if batch.opens && on_page => self.select_agent(id),
            _ if !on_page => self.show_toast(batch.summary()),
            _ => {}
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::client::{DaemonClientHandle, UiCommand};
    use crate::config::AppConfig;
    use crate::protocol::WorkspaceDescriptor;
    use crate::theme::ThemeKind;
    use serde_json::json;
    use tokio::sync::mpsc::UnboundedReceiver;

    pub fn connected(providers: &[&str]) -> (AppState, UnboundedReceiver<UiCommand>) {
        let (cmd_tx, sent) = tokio::sync::mpsc::unbounded_channel();
        let (_, event_rx) = crossbeam_channel::unbounded();
        let client = Some(DaemonClientHandle { cmd_tx, event_rx });
        let text = fastframe_text::detect();
        let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, client, AppConfig::default());
        let info = json!({ "features": { "importSessionSearch": true } });
        state.connection = ConnectionState::Connected(serde_json::from_value(info).unwrap());
        state.providers = providers
            .iter()
            .map(|id| ProviderSnapshotEntry { provider: (*id).into(), ..Default::default() })
            .collect();
        state.open_view(ActiveView::ImportSessions);
        (state, sent)
    }

    pub fn asks(sent: &mut UnboundedReceiver<UiCommand>) -> Vec<Ask> {
        std::iter::from_fn(|| sent.try_recv().ok())
            .filter_map(|command| match command {
                UiCommand::Ask(ask @ (Ask::ImportableSessions { .. } | Ask::ImportSession { .. })) => Some(ask),
                _ => None,
            })
            .collect()
    }

    pub fn entry(provider: &str, id: &str, minute: u32) -> Value {
        json!({
            "providerId": provider,
            "providerLabel": provider,
            "providerHandleId": id,
            "cwd": "/work/app",
            "title": format!("Session {id}"),
            "firstPromptPreview": "first",
            "lastPromptPreview": format!("last\nof {id}"),
            "lastActivityAt": format!("2026-12-28T10:{minute:02}:00.000Z"),
        })
    }

    pub fn follow(state: &mut AppState) {
        state.follow_session_import(&egui::Context::default());
    }

    /// Answers the current search of `provider`.
    pub fn answer(state: &mut AppState, provider: &str, entries: &[Value]) {
        let generation = state.session_import.generation;
        state.take_importable(provider, generation, Ok(json!({ "entries": entries })));
        state.session_import.arrange();
    }

    fn titles(state: &mut AppState) -> Vec<String> {
        state.session_import.arrange();
        state.session_import.rows().iter().map(|session| session.title.clone()).collect()
    }

    fn made(id: &str) -> Result<Value, String> {
        Ok(json!({ "status": "agent_resumed", "agentId": id, "agent": { "id": id, "cwd": "/work/app" } }))
    }

    fn row(state: &AppState, at: usize) -> Arc<Session> {
        state.session_import.rows()[at].clone()
    }

    #[test]
    fn a_session_is_shown_by_its_title_or_else_its_first_message() {
        let session = |title: Value, first: Value, last: Value| {
            let entry = json!({
                "providerId": "codex", "providerHandleId": "x", "cwd": "/w", "lastActivityAt": "",
                "title": title, "firstPromptPreview": first, "lastPromptPreview": last,
            });
            let session = Session::from(serde_json::from_value::<Entry>(entry).unwrap());
            (session.title, session.preview)
        };
        let is = |title: &str, preview: &str| (title.to_owned(), preview.to_owned());
        assert_eq!(session(json!("Fix"), json!("a\nb"), json!("c")), is("Fix", "c"));
        assert_eq!(session(json!(" "), json!("a\nb"), json!("a\nb")), is("a b", ""));
        assert_eq!(session(json!("Fix"), json!("a"), Value::Null), is("Fix", "a"));
        assert_eq!(session(Value::Null, Value::Null, Value::Null), is("Untitled session", ""));
    }

    #[test]
    fn each_enabled_provider_is_asked_once_and_the_answers_are_merged_by_time() {
        let (mut state, mut sent) = connected(&["claude", "codex", "off"]);
        state.providers[2].enabled = Some(false);
        follow(&mut state);
        follow(&mut state);
        let asked = asks(&mut sent);
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(matches!(&asked[0], Ask::ImportableSessions { provider, limit: 25, cwd: None, .. } if provider == "claude"));
        answer(&mut state, "claude", &[entry("claude", "a", 1), entry("claude", "c", 3)]);
        assert!(state.session_import.is_loading(), "codex has not answered");
        answer(&mut state, "codex", &[entry("codex", "b", 2)]);
        assert!(!state.session_import.is_loading());
        assert_eq!(titles(&mut state), ["Session c", "Session b", "Session a"]);
        assert_eq!(state.session_import.counts(), [("claude".to_owned(), 2), ("codex".to_owned(), 1)]);
        state.session_import.provider = Some("codex".into());
        assert_eq!(titles(&mut state), ["Session b"]);
        assert_eq!(state.session_import.counts().len(), 2, "the other provider can still be chosen");
    }

    #[test]
    fn typing_filters_at_once_and_asks_the_daemon_after_a_pause() {
        let (mut state, mut sent) = connected(&["claude"]);
        follow(&mut state);
        let late = state.session_import.generation;
        answer(&mut state, "claude", &[entry("claude", "a", 1), entry("claude", "b", 2)]);
        asks(&mut sent);
        state.session_import.query = "SESSION B".into();
        state.session_import.typed();
        assert_eq!(titles(&mut state), ["Session b"]);
        follow(&mut state);
        assert!(asks(&mut sent).is_empty(), "the user still types");
        state.session_import.typed_at = Instant::now().checked_sub(TYPING);
        follow(&mut state);
        assert!(matches!(&asks(&mut sent)[..], [Ask::ImportableSessions { query, .. }] if query == "SESSION B"));
        // The answer to the search before this one.
        state.take_importable("claude", late, Ok(json!({ "entries": [] })));
        assert_eq!(titles(&mut state), ["Session b"]);
        assert!(state.session_import.is_loading());
    }

    #[test]
    fn a_daemon_that_cannot_search_is_not_asked_to() {
        let (mut state, mut sent) = connected(&["claude"]);
        state.connection = ConnectionState::Connected(serde_json::from_str("{}").unwrap());
        follow(&mut state);
        assert_eq!(asks(&mut sent).len(), 1);
        state.session_import.query = "b".into();
        follow(&mut state);
        assert!(asks(&mut sent).is_empty());
    }

    #[test]
    fn older_sessions_are_offered_until_the_daemon_has_no_more() {
        let (mut state, mut sent) = connected(&["claude"]);
        follow(&mut state);
        let many = |count: u32| (0..count).map(|n| entry("claude", &n.to_string(), n % 60)).collect::<Vec<_>>();
        answer(&mut state, "claude", &many(25));
        assert!(state.session_import.has_more());
        state.session_import.show_more();
        asks(&mut sent);
        follow(&mut state);
        assert!(matches!(asks(&mut sent)[..], [Ask::ImportableSessions { limit: 75, .. }]));
        assert_eq!(titles(&mut state).len(), 25, "the first page stays while the next one loads");
        answer(&mut state, "claude", &many(30));
        assert!(!state.session_import.has_more());
    }

    #[test]
    fn folders_for_temporary_files_are_known_on_every_system() {
        for folder in [
            "/tmp", "/tmp/run-1", "/var/tmp/x", "/dev/shm/x", "/private/tmp/x", "/var/folders/ab/cd/T/x",
            "C:\\Users\\dev\\AppData\\Local\\Temp\\x", "c:/users/dev/appdata/local/temp", "D:\\Temp\\x", "C:\\Windows\\Temp",
        ] {
            assert!(is_temporary(folder), "{folder}");
        }
        for folder in ["", "/", "/tmpfiles", "/home/dev/tmp", "/work/app", "C:\\work\\temp", "C:\\Templates", "C:", "é:"] {
            assert!(!is_temporary(folder), "{folder}");
        }
    }

    #[test]
    fn temporary_folders_are_listed_on_request_only() {
        let (mut state, _sent) = connected(&["claude", "codex"]);
        follow(&mut state);
        let mut script = entry("claude", "script", 5);
        script["cwd"] = "/tmp/run-1".into();
        answer(&mut state, "claude", &[entry("claude", "work", 1), script.clone()]);
        script["providerId"] = "codex".into();
        answer(&mut state, "codex", &[script]);
        assert_eq!(titles(&mut state), ["Session work"]);
        assert_eq!(state.session_import.counts(), [("claude".to_owned(), 1)]);
        assert_eq!(state.session_import.temporary(), 2);
        state.session_import.with_temporary = true;
        assert_eq!(titles(&mut state).len(), 3);
        assert_eq!(state.session_import.temporary(), 2);
        // In the workspace of such a folder they are what the user asked for.
        state.session_import.with_temporary = false;
        assert_eq!(titles(&mut state).len(), 1);
        state.session_import.only_here = true;
        assert_eq!(titles(&mut state).len(), 3);
    }

    #[test]
    fn older_sessions_fill_the_place_of_the_ones_left_out() {
        let (mut state, mut sent) = connected(&["claude"]);
        let limits = |sent: &mut UnboundedReceiver<UiCommand>| -> Vec<u32> {
            let limit = |ask| match ask {
                Ask::ImportableSessions { limit, .. } => limit,
                _ => 0,
            };
            asks(sent).into_iter().map(limit).collect()
        };
        let page = |count: u32, folder: &str| -> Vec<Value> {
            let one = |n: u32| {
                let mut entry = entry("claude", &n.to_string(), 59 - n % 60);
                entry["cwd"] = folder.into();
                entry
            };
            (0..count).map(one).collect()
        };
        follow(&mut state);
        assert_eq!(limits(&mut sent), [25]);
        answer(&mut state, "claude", &page(25, "/tmp/x"));
        follow(&mut state);
        assert_eq!(limits(&mut sent), [75]);
        follow(&mut state);
        assert!(limits(&mut sent).is_empty(), "it waits for the answer");
        let mut mixed = page(75, "/tmp/x");
        mixed[..30].clone_from_slice(&page(30, "/work/app"));
        answer(&mut state, "claude", &mixed);
        follow(&mut state);
        assert!(limits(&mut sent).is_empty(), "enough is listed");
        assert_eq!(titles(&mut state).len(), 30);
    }

    #[test]
    fn a_provider_that_fails_keeps_the_others_and_its_last_list() {
        let (mut state, _sent) = connected(&["claude", "codex"]);
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        answer(&mut state, "codex", &[entry("codex", "b", 2)]);
        state.session_import.refresh();
        follow(&mut state);
        let generation = state.session_import.generation;
        let errors = json!({ "entries": [], "providerErrors": [{ "provider": "codex", "message": "timed out" }] });
        state.take_importable("codex", generation, Ok(errors));
        state.take_importable("claude", generation, Err("refused".into()));
        let failures: Vec<_> = state.session_import.failures().collect();
        assert_eq!(failures, [("claude", "refused"), ("codex", "timed out")]);
        assert_eq!(titles(&mut state), ["Session b", "Session a"]);
    }

    #[test]
    fn a_single_session_opens_and_leaves_the_draft_of_a_new_workspace_alone() {
        let (mut state, mut sent) = connected(&["claude"]);
        state.new_workspace.prompt = "half a thought".into();
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        asks(&mut sent);
        let session = row(&state, 0);
        state.import_sessions(vec![session.clone()]);
        state.import_sessions(vec![session.clone()]);
        assert_eq!(asks(&mut sent).len(), 1, "a second click does not import it again");
        state.take_import(&session.key, made("agent-a"));
        assert_eq!(state.active_view, ActiveView::Conversation);
        assert_eq!(state.selected_agent_id.as_deref(), Some("agent-a"));
        assert_eq!(state.new_workspace.prompt, "half a thought");
        assert!(state.timelines.get("agent-a").is_none_or(|timeline| timeline.rows.is_empty()));
    }

    #[test]
    fn someone_who_went_elsewhere_stays_there() {
        let (mut state, _sent) = connected(&["claude"]);
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        let session = row(&state, 0);
        state.import_sessions(vec![session.clone()]);
        state.open_view(ActiveView::Settings);
        state.take_import(&session.key, made("agent-a"));
        assert_eq!(state.active_view, ActiveView::Settings);
        assert_eq!(state.toast.as_ref().unwrap().0, "1 session imported");
    }

    #[test]
    fn several_sessions_come_in_one_after_the_other_and_a_failure_does_not_stop_them() {
        let (mut state, mut sent) = connected(&["claude"]);
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 3), entry("claude", "b", 2), entry("claude", "c", 1)]);
        asks(&mut sent);
        let all = state.session_import.rows().to_vec();
        state.import_sessions(all.clone());
        for (at, output) in [made("agent-a"), Err("no such folder".into()), made("agent-c")].into_iter().enumerate() {
            let asked = asks(&mut sent);
            assert!(matches!(&asked[..], [Ask::ImportSession { key, .. }] if *key == all[at].key), "{at}: {asked:?}");
            state.take_import(&all[at].key, output);
        }
        assert_eq!(state.active_view, ActiveView::ImportSessions, "several sessions leave the page open");
        assert!(!state.session_import.is_importing());
        assert_eq!(state.session_import.batch.summary(), "2 sessions imported, 1 failed");
        assert_eq!(state.session_import.job(&all[1]), Some(&Job::Failed("no such folder".into())));
        assert!(state.agents.contains_key("agent-a") && state.agents.contains_key("agent-c"));
    }

    #[test]
    fn stopping_keeps_what_waits_ticked() {
        let (mut state, mut sent) = connected(&["claude"]);
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 2), entry("claude", "b", 1)]);
        asks(&mut sent);
        let all = state.session_import.rows().to_vec();
        state.import_sessions(all.clone());
        state.session_import.stop();
        assert!(state.session_import.is_ticked(&all[1]) && !state.session_import.is_ticked(&all[0]));
        state.take_import(&all[0].key, made("agent-a"));
        assert_eq!(asks(&mut sent).len(), 1);
        assert_eq!(state.active_view, ActiveView::ImportSessions);
    }

    #[test]
    fn a_dropped_connection_fails_what_runs_and_reads_the_list_again() {
        let (mut state, mut sent) = connected(&["claude"]);
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 2), entry("claude", "b", 1)]);
        let all = state.session_import.rows().to_vec();
        state.import_sessions(all.clone());
        asks(&mut sent);
        state.forget_requests();
        assert!(matches!(state.session_import.job(&all[0]), Some(Job::Failed(_))));
        assert!(state.session_import.is_ticked(&all[1]));
        assert!(!state.session_import.is_importing());
        assert!(state.toast.is_some());
        follow(&mut state);
        assert!(matches!(asks(&mut sent)[..], [Ask::ImportableSessions { .. }]));
    }

    #[test]
    fn a_daemon_that_does_not_answer_holds_up_the_others_for_two_minutes_at_most_on_any_page() {
        let (mut state, mut sent) = connected(&["claude"]);
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 2), entry("claude", "b", 1)]);
        let all = state.session_import.rows().to_vec();
        state.import_sessions(all.clone());
        asks(&mut sent);
        state.open_view(ActiveView::Conversation);
        let ctx = egui::Context::default();
        state.work_while_hidden(&ctx);
        assert!(asks(&mut sent).is_empty());
        state.session_import.running.as_mut().unwrap().1 = Instant::now().checked_sub(PATIENCE).unwrap();
        state.work_while_hidden(&ctx);
        assert!(matches!(state.session_import.job(&all[0]), Some(Job::Failed(_))));
        assert!(matches!(&asks(&mut sent)[..], [Ask::ImportSession { key, .. }] if *key == all[1].key));
        // It came in after all.
        state.take_import(&all[0].key, made("agent-a"));
        assert!(matches!(state.session_import.job(&all[0]), Some(Job::Done { .. })));
        state.take_import(&all[1].key, made("agent-b"));
        assert_eq!(state.session_import.batch.summary(), "2 sessions imported");
    }

    #[test]
    fn an_imported_session_can_be_imported_again_once_the_daemon_lists_it_again() {
        let (mut state, _sent) = connected(&["claude"]);
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        let session = row(&state, 0);
        state.import_sessions(vec![session.clone()]);
        state.take_import(&session.key, made("agent-a"));
        // An answer that was on its way does not know about the import.
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        assert!(matches!(state.session_import.job(&session), Some(Job::Done { .. })));
        state.session_import.refresh();
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        assert_eq!(state.session_import.job(&session), None);
    }

    #[test]
    fn another_daemon_starts_empty_and_takes_no_late_answer() {
        let (mut state, _sent) = connected(&["claude"]);
        follow(&mut state);
        let old = state.session_import.generation;
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        state.clear_host_state();
        assert!(state.session_import.rows().is_empty());
        state.providers = vec![ProviderSnapshotEntry { provider: "claude".into(), ..Default::default() }];
        follow(&mut state);
        state.take_importable("claude", old, Ok(json!({ "entries": [entry("claude", "a", 1)] })));
        assert!(titles(&mut state).is_empty());
    }

    #[test]
    fn this_workspace_asks_for_its_folder_only() {
        let (mut state, mut sent) = connected(&["claude"]);
        let workspace = WorkspaceDescriptor {
            id: "w".into(),
            workspace_directory: Some("/work/app".into()),
            ..Default::default()
        };
        state.workspaces.insert("w".into(), workspace);
        state.selected_workspace_id = Some("w".into());
        follow(&mut state);
        answer(&mut state, "claude", &[entry("claude", "a", 1)]);
        asks(&mut sent);
        state.session_import.only_here = true;
        follow(&mut state);
        assert!(matches!(&asks(&mut sent)[..], [Ask::ImportableSessions { cwd: Some(cwd), .. }] if cwd == "/work/app"));
        assert!(titles(&mut state).is_empty(), "sessions of other folders do not stay");
        let mut elsewhere = entry("claude", "b", 1);
        elsewhere["cwd"] = json!("/work/other");
        answer(&mut state, "claude", &[entry("claude", "a", 2), elsewhere]);
        state.import_sessions(state.session_import.rows().to_vec());
        for expected in [Some("w".to_owned()), None] {
            let asked = asks(&mut sent);
            let [Ask::ImportSession { key, workspace_id, .. }] = &asked[..] else { panic!("{asked:?}") };
            assert_eq!(*workspace_id, expected);
            state.take_import(key, made(key));
        }
    }
}
