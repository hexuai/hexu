use crate::client::{DaemonClientHandle, DaemonEvent, LiveItem, TimelinePage, UiCommand};
use crate::compaction;
use crate::config::AppConfig;
use crate::protocol::AgentSnapshot;
use crate::state::test_support::{item, page, texts};
use crate::state::{AppState, OnAgents};
use crate::theme::ThemeKind;
use serde_json::json;

/// The conversations asked for since the last call, and the tabs last subscribed to.
fn requests(sent: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>) -> (Vec<String>, Option<Vec<String>>) {
    let (mut fetched, mut subscribed) = (Vec::new(), None);
    while let Ok(command) = sent.try_recv() {
        match command {
            UiCommand::FetchTimeline { agent_id, .. } => fetched.push(agent_id),
            UiCommand::SubscribeTimelines { agent_ids } => subscribed = Some(agent_ids),
            _ => {}
        }
    }
    (fetched, subscribed)
}

#[test]
fn likely_conversations_load_ahead_one_at_a_time() {
    let (cmd_tx, mut sent) = tokio::sync::mpsc::unbounded_channel();
    let (events, event_rx) = crossbeam_channel::unbounded();
    let ctx = egui::Context::default();
    let mut state = AppState::new(
        String::new(),
        None,
        ThemeKind::PaseoDark,
        fastframe_text::detect(),
        Some(DaemonClientHandle { cmd_tx, event_rx }),
        AppConfig::default(),
    );
    state.on_agents = OnAgents::Nothing;
    let agent = |id: &str, status: &str, updated: &str| {
        let snapshot = AgentSnapshot {
            id: id.into(),
            status: status.into(),
            updated_at: Some(updated.into()),
            ..Default::default()
        };
        (snapshot, None)
    };
    let agents = vec![
        agent("old", "idle", "2026-12-01T10:00:00Z"),
        agent("new", "idle", "2026-12-02T10:00:00Z"),
        agent("busy", "running", "2026-11-01T10:00:00Z"),
    ];
    events.send(DaemonEvent::AgentsSnapshot(agents)).unwrap();
    let mut order = Vec::new();
    for _ in 0..4 {
        state.drain_daemon_events(&ctx);
        let (fetched, _) = requests(&mut sent);
        assert!(fetched.len() <= 1);
        for agent_id in fetched {
            order.push(agent_id.clone());
            events.send(DaemonEvent::TimelineLoaded { agent_id, page: page(1, 2, false) }).unwrap();
        }
    }
    assert_eq!(order, ["busy", "new", "old"]);

    // Opening one shows what is there and asks for what it missed. Returning to it does neither.
    state.select_agent("old".into());
    assert_eq!(texts(&state.timelines["old"]), ["1", "2"]);
    assert_eq!(requests(&mut sent), (vec!["old".into()], Some(vec!["old".into()])));
    events.send(DaemonEvent::TimelineLoaded { agent_id: "old".into(), page: page(1, 3, false) }).unwrap();
    state.drain_daemon_events(&ctx);
    state.select_agent("new".into());
    requests(&mut sent);
    state.select_agent("old".into());
    assert_eq!(requests(&mut sent), (vec![], None));
}

#[test]
fn compactions_mark_the_context_bar_from_live_entries_and_from_the_history() {
    let (cmd_tx, _commands) = tokio::sync::mpsc::unbounded_channel();
    let (events, event_rx) = crossbeam_channel::unbounded();
    let ctx = egui::Context::default();
    let mut state = AppState::new(
        String::new(),
        None,
        ThemeKind::PaseoDark,
        fastframe_text::detect(),
        Some(DaemonClientHandle { cmd_tx, event_rx }),
        AppConfig::default(),
    );
    let agent = |id: &str, provider: &str, used: u64| -> AgentSnapshot {
        serde_json::from_value(json!({
            "id": id, "provider": provider, "model": "m",
            "lastUsage": {"contextWindowUsedTokens": used, "contextWindowMaxTokens": 272_000}
        }))
        .unwrap()
    };
    let codex = agent("a", "codex", 240_000);
    let claude = agent("b", "claude", 1_000);
    let grok = |used| AgentSnapshot {
        status: "running".into(),
        updated_at: Some("2026-12-28T10:00:00Z".into()),
        ..agent("c", "grok", used)
    };
    let agents = vec![(codex.clone(), None), (claude.clone(), None), (grok(100_000), None)];
    events.send(DaemonEvent::AgentsSnapshot(agents)).unwrap();
    for (status, second) in [("loading", 1), ("completed", 2)] {
        let live = LiveItem::new(
            item(json!({"type": "compaction", "status": status})),
            format!("2026-12-28T10:00:0{second}Z"),
            None,
        );
        events.send(DaemonEvent::TimelineStreamItem { agent_id: "a".into(), live }).unwrap();
    }
    let entry = serde_json::from_value(json!({
        "provider": "claude",
        "item": {"type": "compaction", "status": "completed", "trigger": "auto", "preTokens": 167_000},
        "timestamp": "2026-12-28T10:00:00Z", "seqStart": 1, "seqEnd": 1
    }))
    .unwrap();
    let page = TimelinePage {
        entries: vec![entry],
        is_older: false,
        start: None,
        end: None,
        has_older: false,
    };
    events.send(DaemonEvent::TimelineLoaded { agent_id: "b".into(), page }).unwrap();
    state.drain_daemon_events(&ctx);

    // Unopened agent whose provider doesn't report compaction.
    for used in [200_000, 30_000] {
        events.send(DaemonEvent::AgentUpsert(grok(used), None)).unwrap();
    }
    state.drain_daemon_events(&ctx);

    assert_eq!(compaction::point(&codex), Some(compaction::Point::Seen(240_000)));
    assert_eq!(compaction::point(&claude), Some(compaction::Point::Seen(167_000)));
    assert_eq!(compaction::point(&agent("d", "grok", 1)), Some(compaction::Point::Seen(200_000)));
}
