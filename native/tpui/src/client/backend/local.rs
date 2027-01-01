//! Read-only local sources. Only fixed addresses can select a process or database.
use super::unsupported::unsupported;
use super::{Address, Backend, Exit, Link, Running};
use crate::client::connection::handle_offline_command;
use crate::client::events::{emit, emit_timeline_result};
use crate::client::requests::Requests;
use crate::client::{DaemonEvent as Event, TimelinePage, UiCommand as Command};
use crate::protocol::{AgentSnapshot, ServerInfo, TimelineEntryPayload, TimelineItem};
use serde_json::Value;
use std::time::Duration;

pub(super) const GHOSTEX: Local = Local::Ghostex;
pub(super) const MAUSBOT: Local = Local::Mausbot;

#[derive(Clone, Copy)]
pub(super) enum Local {
    Ghostex,
    Mausbot,
}

impl Local {
    fn address(self) -> &'static str {
        match self {
            Self::Ghostex => "ghostex://local",
            Self::Mausbot => "mausbot://local",
        }
    }

    async fn sessions(self) -> Result<Vec<AgentSnapshot>, String> {
        match self {
            Self::Ghostex => ghostex_sessions(ghostex(&["sessions", "--json"]).await?),
            Self::Mausbot => read_mausbot(mausbot_sessions).await,
        }
    }

    async fn history(self, id: String, limit: u32) -> Result<TimelinePage, String> {
        let limit = limit.clamp(1, 500);
        match self {
            Self::Ghostex => {
                let selector = id
                    .strip_prefix("ghostex:")
                    .ok_or("Unknown Ghostex session")?;
                let chat = ghostex(&[
                    "read-session-chat",
                    selector,
                    "--last",
                    &limit.to_string(),
                    "--format",
                    "json",
                ])
                .await?;
                ghostex_history(chat)
            }
            Self::Mausbot => {
                let thread = id
                    .strip_prefix("mausbot:")
                    .ok_or("Unknown OpenMausBot thread")?
                    .to_owned();
                read_mausbot(move |db| mausbot_history(db, &thread, limit)).await
            }
        }
    }
}

fn ghostex_history(chat: Value) -> Result<TimelinePage, String> {
    let rows = chat["messages"]
        .as_array()
        .or_else(|| chat["rows"].as_array())
        .or_else(|| chat.as_array())
        .ok_or("Unrecognized Ghostex transcript")?;
    let mut page = TimelinePage::default();
    for row in rows {
        if let (Some(role), Some(text)) = (row["role"].as_str(), row["text"].as_str()) {
            append(&mut page, role, text.to_owned());
        }
    }
    if !rows.is_empty() && page.entries.is_empty() {
        return Err("No supported Ghostex text messages".into());
    }
    Ok(page)
}

async fn read_mausbot<T: Send + 'static>(
    read: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(move || read(&mausbot()?).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

fn mausbot_sessions(db: &rusqlite::Connection) -> rusqlite::Result<Vec<AgentSnapshot>> {
    let mut query = db.prepare(
        "SELECT thread_id FROM messages
        WHERE kind='text' AND role IN ('bot','user') AND text IS NOT NULL
        GROUP BY thread_id ORDER BY max(at) DESC, thread_id",
    )?;
    query
        .query_map([], |row| {
            let id: String = row.get(0)?;
            Ok(agent("mausbot", &id, &format!("Thread {id}"), ""))
        })?
        .collect()
}

fn mausbot_history(
    db: &rusqlite::Connection,
    thread: &str,
    limit: u32,
) -> rusqlite::Result<TimelinePage> {
    let mut query = db.prepare(
        "SELECT role,text FROM (
        SELECT role,text,at,id FROM messages
        WHERE thread_id=? AND kind='text' AND role IN ('bot','user') AND text IS NOT NULL
        ORDER BY at DESC,id DESC LIMIT ?
    ) ORDER BY at,id",
    )?;
    let mut rows = query.query((thread, limit))?;
    let mut page = TimelinePage::default();
    while let Some(row) = rows.next()? {
        append(&mut page, &row.get::<_, String>(0)?, row.get(1)?);
    }
    Ok(page)
}

fn mausbot() -> Result<rusqlite::Connection, String> {
    let path = std::env::home_dir()
        .ok_or("Missing home directory")?
        .join(".openmausbot/messages.db");
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())
}

async fn ghostex(args: &[&str]) -> Result<Value, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(12),
        tokio::process::Command::new("ghostex")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "Ghostex timed out")?
    .map_err(|e| format!("Ghostex: {e}"))?;
    if !output.status.success() {
        return Err(format!("Ghostex failed ({})", output.status));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("Ghostex response: {e}"))
}

fn agent(source: &str, id: &str, title: &str, cwd: &str) -> AgentSnapshot {
    AgentSnapshot {
        id: format!("{source}:{id}"),
        provider: source.into(),
        title: Some(title.into()),
        cwd: cwd.into(),
        status: "idle".into(),
        ..Default::default()
    }
}

fn ghostex_sessions(data: Value) -> Result<Vec<AgentSnapshot>, String> {
    let rows = data["sessions"]
        .as_array()
        .ok_or("Missing Ghostex sessions")?;
    let mut agents = Vec::new();
    for row in rows {
        if row["agentName"].as_str().is_none() {
            continue;
        }
        let id = row["globalRef"]
            .as_str()
            .filter(|id| !id.is_empty() && !id.starts_with('-'))
            .ok_or("Invalid Ghostex session reference")?;
        agents.push(agent(
            "ghostex",
            id,
            row["title"].as_str().unwrap_or(id),
            row["projectPath"].as_str().unwrap_or_default(),
        ));
    }
    Ok(agents)
}

fn append(page: &mut TimelinePage, role: &str, text: String) {
    let item = match role {
        "user" => TimelineItem::UserMessage {
            text,
            message_id: None,
            client_message_id: None,
            images: vec![],
        },
        "assistant" | "bot" => TimelineItem::AssistantMessage {
            text,
            message_id: None,
        },
        _ => return,
    };
    let seq = page.entries.len() as u64 + 1;
    page.entries.push(TimelineEntryPayload {
        item,
        provider: String::new(),
        turn_id: None,
        timestamp: String::new(),
        seq_start: seq,
        seq_end: seq,
        turn_metrics: vec![],
    });
}

impl Backend for Local {
    fn takes(&self, url: &str) -> bool {
        match self {
            Self::Ghostex => url.starts_with("ghostex:"),
            Self::Mausbot => url.starts_with("mausbot:"),
        }
    }
    fn check(&self, url: &str) -> Result<Address, &'static str> {
        if url == self.address() {
            Ok(Address::Plain)
        } else {
            Err("Use ghostex://local or mausbot://local")
        }
    }
    fn shown(&self, _: &str) -> String {
        self.address().into()
    }
    fn run<'a>(&'a self, link: &'a mut Link) -> Running<'a> {
        Box::pin(self.serve(link))
    }
}

impl Local {
    async fn serve(self, link: &mut Link) -> Exit {
        let mut settings = Requests::default();
        let tx = link.event_tx.clone();
        let ctx = link.egui_ctx.clone();
        let send = |event| emit(&tx, &ctx, event);
        'connect: loop {
            send(Event::Connecting {
                url: self.address().into(),
            });
            for event in link.owed.drain(..) {
                send(event);
            }
            for cmd in link.waiting.drain(..) {
                handle_offline_command(cmd, &mut settings, &tx, &ctx);
            }
            let result = match self.check(&link.url) {
                Ok(_) => self.sessions().await,
                Err(error) => Err(error.into()),
            };
            let connected = result.is_ok();
            let mut ids = std::collections::HashSet::new();
            match result {
                Ok(agents) => {
                    ids.extend(agents.iter().map(|a| a.id.clone()));
                    send(Event::Connected(ServerInfo {
                        server_id: self.address().into(),
                        hostname: self.address().into(),
                        ..Default::default()
                    }));
                    send(Event::WorkspacesSnapshot {
                        workspaces: vec![],
                        empty_projects: vec![],
                    });
                    send(Event::AgentsSnapshot(
                        agents.into_iter().map(|a| (a, None)).collect(),
                    ));
                }
                Err(reason) => send(Event::Disconnected { reason }),
            }
            let retry = tokio::time::sleep(Duration::from_secs(10));
            tokio::pin!(retry);
            loop {
                let cmd = tokio::select! {
                    _ = &mut retry, if !connected => continue 'connect,
                    cmd = link.cmd_rx.recv() => match cmd {Some(cmd)=>cmd,None=>return Exit::WindowClosed},
                };
                match cmd {
                    Command::Reconnect { url, password } => {
                        link.url = url;
                        link.password = password;
                        if !link.is_own(&link.url) {
                            link.waiting.extend(settings.window_state());
                            return Exit::HostSwitched;
                        }
                        continue 'connect;
                    }
                    Command::RefreshAll => continue 'connect,
                    Command::FetchTimeline {
                        agent_id,
                        limit,
                        hover,
                        before,
                    } if connected => {
                        let result = if !ids.contains(&agent_id) {
                            Err("Unknown local session".into())
                        } else if before.is_some() {
                            Ok(TimelinePage {
                                is_older: true,
                                ..Default::default()
                            })
                        } else {
                            self.history(agent_id.clone(), limit).await
                        };
                        emit_timeline_result(
                            &tx,
                            &ctx,
                            hover.then_some("tlhover-local"),
                            agent_id,
                            result,
                        );
                    }
                    local @ (Command::SetAlerts(_)
                    | Command::SetClipboardSync(_)
                    | Command::PlayFor(_)
                    | Command::Presence(_)
                    | Command::SetActiveWorkspace(_)
                    | Command::ShowAlert(_)
                    | Command::DismissAlert { .. }
                    | Command::PickFiles
                    | Command::PickBoardAvatar
                    | Command::ReadDroppedLocalImages { .. }) => {
                        handle_offline_command(local, &mut settings, &tx, &ctx)
                    }
                    other => {
                        if let Some(event) = unsupported(
                            other,
                            "This connection supports read-only session history.",
                        ) {
                            send(event);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fixed_addresses_only() {
        for source in [GHOSTEX, MAUSBOT] {
            assert_eq!(
                crate::client::check_address(source.address()),
                Ok(Address::Plain)
            );
            let invalid = format!("{}/other", source.address());
            assert!(crate::client::check_address(&invalid).is_err());
            assert_eq!(crate::client::shown_address(&invalid), source.address());
        }
    }

    #[test]
    fn ghostex_filters_terminals_and_keeps_the_global_reference() {
        let agents = ghostex_sessions(json!({"sessions":[
            {"agentName":null,"globalRef":"terminal"},
            {"agentName":"claude","globalRef":"S1:P2:G3","title":"Review","projectPath":"/w"}
        ]}))
        .unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].id, "ghostex:S1:P2:G3");
        assert_eq!(agents[0].cwd, "/w");
        assert!(
            ghostex_sessions(json!({"sessions":[{"agentName":"a","globalRef":"--help"}]})).is_err()
        );
    }

    #[test]
    fn local_history_is_ordered_and_scoped() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE messages(thread_id TEXT,id INTEGER,at INTEGER,role TEXT,kind TEXT,text TEXT);
            INSERT INTO messages VALUES ('x',3,3,'bot','text','answer'),('y',4,4,'user','text','other'),
            ('x',1,1,'user','text','old'),('x',2,2,'user','text','question'),('x',5,5,'bot','activity','tool');").unwrap();
        assert_eq!(mausbot_sessions(&db).unwrap()[0].id, "mausbot:y");
        let page = mausbot_history(&db, "x", 2).unwrap();
        assert_eq!(page.entries.len(), 2);
        assert!(
            matches!(&page.entries[0].item, TimelineItem::UserMessage{text,..} if text=="question")
        );
        assert!(
            matches!(&page.entries[1].item, TimelineItem::AssistantMessage{text,..} if text=="answer")
        );
        assert!(
            ghostex_history(json!({"messages":[{"role":"assistant","text":"answer"}]})).is_ok()
        );
        assert!(ghostex_history(json!({"error":"busy"})).is_err());
    }

    #[test]
    fn refusals_finish_pending_requests() {
        let answer = unsupported(
            Command::ListFiles {
                cwd: "/w".into(),
                path: None,
            },
            "unsupported",
        );
        assert!(matches!(answer, Some(Event::FileListLoaded{cwd,error:Some(_),..}) if cwd=="/w"));
        assert!(matches!(
            unsupported(Command::ListArchivedAgents { since: None }, "unsupported"),
            Some(Event::ArchivedAgentsListed { is_last: true, .. })
        ));
        assert!(matches!(
            unsupported(
                Command::ListProviderSubagents {
                    parent_agent_id: "a".into()
                },
                "unsupported"
            ),
            Some(Event::ProviderSubagentsListed { error: None, .. })
        ));
    }
}
