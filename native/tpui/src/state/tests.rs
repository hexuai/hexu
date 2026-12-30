use super::{AppState, ConnectionState, ScheduleDraft};
use crate::client::{DaemonClientHandle, DaemonEvent, UiCommand};
use crate::config::AppConfig;
use crate::protocol::{
    AgentPermissionRequest, AgentSnapshot, PermissionAnswer, ServerInfo, WorkspaceDescriptor,
};
use crate::theme::ThemeKind;
use std::time::Duration;

fn atomicity_harness() -> (
    AppState,
    tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
    crossbeam_channel::Sender<DaemonEvent>,
) {
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let (event_tx, event_rx) = crossbeam_channel::unbounded();
    let state = AppState::new(
        "ws://127.0.0.1:6767/ws".into(),
        None,
        ThemeKind::PaseoDark,
        fastframe_text::TextRendering::default(),
        Some(DaemonClientHandle { cmd_tx, event_rx }),
        AppConfig::default(),
    );
    (state, cmd_rx, event_tx)
}

fn atomicity_agent(id: &str, ws_id: Option<&str>) -> AgentSnapshot {
    AgentSnapshot {
        id: id.into(),
        workspace_id: ws_id.map(str::to_owned),
        provider: "claude".into(),
        status: "idle".into(),
        ..AgentSnapshot::default()
    }
}

fn atomicity_workspace(id: &str, name: &str) -> WorkspaceDescriptor {
    WorkspaceDescriptor {
        id: id.into(),
        name: name.into(),
        ..WorkspaceDescriptor::default()
    }
}

#[test]
fn atomicity_permission_rollback_double_submit_and_yolo_disconnect_recovery() {
    let ctx = egui::Context::default();
    let (mut state, mut cmd_rx, event_tx) = atomicity_harness();
    state.connection = ConnectionState::Connected(ServerInfo::default());
    let perm: AgentPermissionRequest = serde_json::from_value(serde_json::json!({
        "id": "perm-1",
        "kind": "tool",
        "title": "Run bash",
        "description": "ls"
    }))
    .unwrap();
    let mut agent = atomicity_agent("a1", Some("ws1"));
    agent.pending_permissions = Some(vec![perm.clone()]);
    let entry = state.agent_entry(agent, None);
    state.agents.insert("a1".into(), entry);

    // First click dismisses card and sends one RespondPermission; rapid second click is ignored.
    let allow = PermissionAnswer::Allow { action_id: None, updated_input: None };
    state.respond_permission("a1", "perm-1", allow.clone());
    state.respond_permission("a1", "perm-1", allow);
    assert!(state.agents["a1"].snapshot.pending_permissions.as_ref().unwrap().is_empty());
    let mut sent = 0;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, UiCommand::RespondPermission { .. }) {
            sent += 1;
        }
    }
    assert_eq!(sent, 1, "double-submit must be blocked while in flight");

    // Failure restores the permission card cleanly.
    event_tx
        .send(DaemonEvent::PermissionRespondFailed {
            agent_id: "a1".into(),
            request_id: "perm-1".into(),
            error: "connection dropped".into(),
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert_eq!(
        state.agents["a1"].snapshot.pending_permissions.as_ref().unwrap().len(),
        1,
        "failed permission response must restore the card"
    );

    // YOLO mode: disconnect must clear yolo_approved so reconnect re-approves a still-pending card.
    state.yolo_mode = true;
    state.yolo_approved.insert(("a1".into(), "perm-1".into()));
    event_tx
        .send(DaemonEvent::Disconnected { reason: "drop".into() })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert!(state.yolo_approved.is_empty(), "disconnect must clear yolo_approved");

    state.connection = ConnectionState::Connected(ServerInfo::default());
    let mut snap = atomicity_agent("a1", Some("ws1"));
    snap.pending_permissions = Some(vec![perm]);
    event_tx.send(DaemonEvent::AgentUpsert(snap, None)).unwrap();
    state.drain_daemon_events(&ctx);
    let mut resent = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, UiCommand::RespondPermission { ref request_id, .. } if request_id == "perm-1") {
            resent = true;
        }
    }
    assert!(resent, "YOLO must re-send approval after reconnect rather than hiding the card");
}

#[test]
fn atomicity_workspace_pin_archive_cancel_and_control_double_failure_rollbacks() {
    let ctx = egui::Context::default();
    let (mut state, mut cmd_rx, event_tx) = atomicity_harness();
    state.connection = ConnectionState::Connected(ServerInfo::default());
    state.workspaces.insert("ws1".into(), atomicity_workspace("ws1", "One"));
    let mut agent = atomicity_agent("a1", Some("ws1"));
    agent.provider = "claude".into();
    agent.model = Some("m1".into());
    let entry = state.agent_entry(agent, None);
    state.agents.insert("a1".into(), entry);
    state.open_tabs.push("a1".into());
    state.selected_workspace_id = Some("ws1".into());
    state.selected_agent_id = Some("a1".into());

    // 1. Workspace pin rollback on failure.
    state.toggle_workspace_pin("ws1".into());
    assert!(state.workspace_is_pinned("ws1"));
    event_tx
        .send(DaemonEvent::WorkspacePinFailed {
            workspace_id: "ws1".into(),
            pinned: true,
            error: "disk full".into(),
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert!(!state.workspace_is_pinned("ws1"), "failed pin must revert");

    state.toggle_workspace_pin("ws1".into());
    event_tx
        .send(DaemonEvent::WorkspacePinned {
            workspace_id: "ws1".into(),
            pinned: true,
            pinned_at: Some("2026-01-01T00:00:00Z".into()),
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert!(state.pending_workspace_pins.is_empty());
    state.toggle_workspace_pin("ws1".into());
    event_tx
        .send(DaemonEvent::WorkspacePinFailed {
            workspace_id: "ws1".into(),
            pinned: false,
            error: "disk full".into(),
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert!(state.workspace_is_pinned("ws1"));
    assert_eq!(
        state.workspaces["ws1"].pinned_at.as_deref(),
        Some("2026-01-01T00:00:00Z")
    );

    // 2. Chained control double-failure (m1 -> m2 -> m3) must revert to confirmed m1, not m2,
    //    and must carry expected_provider.
    state.request_set_model("a1", Some("m2".into()));
    state.request_set_model("a1", Some("m3".into()));
    let mut ids = Vec::new();
    while let Ok(cmd) = cmd_rx.try_recv() {
        if let UiCommand::SetModel { request_id, expected_provider, .. } = cmd {
            assert_eq!(expected_provider.as_deref(), Some("claude"));
            ids.push(request_id);
        }
    }
    assert_eq!(ids.len(), 2);
    for req_id in ids {
        event_tx
            .send(DaemonEvent::AgentControlAnswered {
                request_id: req_id,
                error: Some("rejected".into()),
                notice: None,
            })
            .unwrap();
    }
    state.drain_daemon_events(&ctx);
    assert_eq!(
        state.agents["a1"].snapshot.model.as_deref(),
        Some("m1"),
        "double-failure must revert to daemon-confirmed m1, never unconfirmed m2"
    );

    // 3. Failed CancelAgent reopens a closed tab that was in cancelling_closed_tabs.
    state.closed_tabs.insert("a1".into());
    state.open_tabs.retain(|id| id != "a1");
    state.cancelling_closed_tabs.insert("a1".into());
    event_tx
        .send(DaemonEvent::CancelAgentFailed {
            agent_id: "a1".into(),
            error: "cannot stop".into(),
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert!(!state.closed_tabs.contains("a1"));
    assert!(state.open_tabs.contains(&"a1".to_owned()));

    // 4. Failed workspace archive restores workspace, agents, and tabs cleanly.
    state.archive_workspace("ws1".into(), false);
    assert!(!state.workspaces.contains_key("ws1"));
    assert!(!state.agents.contains_key("a1"));
    event_tx
        .send(DaemonEvent::Answered {
            ask: crate::ask::Ask::ArchiveWorkspace {
                workspace_id: "ws1".into(),
                force: false,
            },
            output: Err("uncommitted changes".into()),
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert!(state.workspaces.contains_key("ws1"), "failed archive must restore workspace");
    assert!(state.agents.contains_key("a1"), "failed archive must restore agents");
    assert!(state.open_tabs.contains(&"a1".to_owned()), "failed archive must restore open tabs");
}

#[test]
fn atomicity_edit_withdrawn_targets_named_agent_and_schedule_late_reply_preserves_new_editor() {
    let ctx = egui::Context::default();
    let (mut state, _cmd_rx, event_tx) = atomicity_harness();
    state.connection = ConnectionState::Connected(ServerInfo::default());
    let e1 = state.agent_entry(atomicity_agent("a1", None), None);
    let e2 = state.agent_entry(atomicity_agent("a2", None), None);
    state.agents.insert("a1".into(), e1);
    state.agents.insert("a2".into(), e2);
    state.selected_agent_id = Some("a2".into());
    state.composer_text = "agent 2 draft".into();

    // Withdrawing a queued message belonging to a1 while a2 is selected must land in a1's draft.
    event_tx
        .send(DaemonEvent::Answered {
            ask: crate::ask::Ask::WithdrawQueued {
                agent_id: "a1".into(),
                message_id: "q1".into(),
                edit: true,
                fallback_text: Some("queued for a1".into()),
            },
            output: Ok(serde_json::json!({
                "withdrawn": true,
                "item": { "text": "queued for a1" }
            })),
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    assert_eq!(state.composer_text, "agent 2 draft", "a2 composer must stay untouched");
    assert_eq!(state.drafts["a1"].text, "queued for a1", "a1 draft must receive withdrawn text");

    // Late ScheduleSaved reply must NOT close a newly opened schedule editor.
    state.schedules.saving_seq = Some(1);
    state.schedules.editor = Some(ScheduleDraft {
        name: "New unsaved schedule".into(),
        save_seq: 0,
        ..ScheduleDraft::default()
    });
    let summary: crate::protocol::ScheduleSummary = serde_json::from_value(serde_json::json!({
        "id": "s-old",
        "prompt": "old",
        "cadence": { "type": "every", "everyMs": 3600000 },
        "target": { "type": "new-agent", "config": { "cwd": "/tmp", "provider": "claude" } }
    }))
    .unwrap();
    event_tx.send(DaemonEvent::ScheduleSaved(Ok(summary))).unwrap();
    state.drain_daemon_events(&ctx);
    assert!(
        state.schedules.editor.is_some(),
        "late reply for save_seq 1 must not close newly opened editor (save_seq 0)"
    );
}

#[test]
fn atomicity_send_prompt_to_agent_does_not_broadcast_and_clear_host_state_clears_pending() {
    let (mut state, mut cmd_rx, _event_tx) = atomicity_harness();
    state.connection = ConnectionState::Connected(ServerInfo::default());
    let e1 = state.agent_entry(atomicity_agent("a1", None), None);
    let e2 = state.agent_entry(atomicity_agent("a2", None), None);
    state.agents.insert("a1".into(), e1);
    state.agents.insert("a2".into(), e2);
    state.open_tabs = vec!["a1".into(), "a2".into()];
    state.broadcast.active = true;
    state.broadcast.targets = vec!["a1".into(), "a2".into()];

    state.send_prompt_to_agent("a1".into(), "only for a1".into());
    let mut recipients = Vec::new();
    while let Ok(cmd) = cmd_rx.try_recv() {
        if let UiCommand::SendMessage { agent_id, .. } = cmd {
            recipients.push(agent_id);
        }
    }
    assert_eq!(recipients, vec!["a1"], "single-agent prompt must never fan out to broadcast targets");

    // clear_host_state must clear all host-scoped pending maps.
    state.toast_undo = Some("ws-old".into());
    state.daemon_db_compact.in_flight = true;
    state.clear_host_state();
    assert!(state.unanswered.is_empty());
    assert!(state.toast_undo.is_none());
    assert!(!state.daemon_db_compact.in_flight);
}

#[test]
fn animations_have_one_time_per_frame_that_runs_with_the_frames() {
    let text = fastframe_text::TextRendering::default();
    let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, None, AppConfig::default());
    state.tick_animations(100.0);
    let first = state.anim_time();
    std::thread::sleep(Duration::from_millis(2));
    assert_eq!(state.anim_time(), first);
    state.tick_animations(100.008);
    assert!((state.anim_time() - first - 0.008).abs() < 1e-9);
    // The time of the frames jumped, but not that of the animations.
    state.tick_animations(900.0);
    assert!(state.anim_time() - first < 100.0);
}

#[test]
fn reconnect_keeps_unanswered_messages_only_for_the_same_host() {
    let (mut state, _commands, _events) = atomicity_harness();
    let original = state.daemon_url.clone();
    state.selected_agent_id = Some("a".into());
    state.composer_text = "new text".into();
    for (id, text) in [("ui-msg-9", "first"), ("ui-msg-10", "second")] {
        state.unanswered.insert(
            id.into(),
            super::UnansweredEntry {
                agent_id: "a".into(),
                draft: super::ComposerDraft { text: text.into(), images: vec![] },
                provider_switch: None,
                previous_status: None,
            },
        );
    }

    state.connect_to_inner(original, Some("updated password".into()));
    assert_eq!(state.unanswered.len(), 2);
    assert_eq!(state.composer_text, "new text");

    state.connect_to_inner("ws://127.0.0.1:6768/ws".into(), None);
    assert!(state.unanswered.is_empty());
    assert_eq!(state.drafts["a"].text, "first\n\nsecond\n\nnew text");
}
