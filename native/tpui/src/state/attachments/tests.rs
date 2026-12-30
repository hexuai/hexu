use crate::client::{DaemonClientHandle, DaemonEvent, TimelinePage};
use crate::config::AppConfig;
use crate::protocol::{TimelineCursor, TimelineItem, UploadedImage};
use crate::state::{ActiveView, AgentEntry, AppState, ConnectionState, TimelineRowKind};
use crate::theme::ThemeKind;
use std::sync::Arc;

#[test]
fn new_chat_pasted_image_stays_previewable_through_creation_and_reload() {
    let ctx = egui::Context::default();
    let (cmd_tx, _cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let (event_tx, event_rx) = crossbeam_channel::unbounded();
    let mut state = AppState::new(
        String::new(),
        None,
        ThemeKind::PaseoDark,
        fastframe_text::detect(),
        Some(DaemonClientHandle { cmd_tx, event_rx }),
        AppConfig::default(),
    );
    state.connection = ConnectionState::Connected(crate::protocol::ServerInfo::default());
    state.active_view = ActiveView::NewWorkspace;
    state.new_workspace.cwd = "/work/demo".into();
    state.new_workspace.prompt = "Check this screenshot".into();

    let color_img = egui::ColorImage::new([4, 3], vec![egui::Color32::from_rgb(10, 20, 30); 12]);
    let pasted = crate::clipboard::pasted_image_from_color_image(1, &color_img).unwrap();
    let expected_bytes = Arc::clone(&pasted.png_bytes);
    state.paste_images([pasted]);
    assert_eq!(state.new_workspace_images.len(), 1);

    state.create_new_agent(&ctx);
    assert!(state.creating);

    let snap = crate::protocol::AgentSnapshot {
        id: "agent-new".into(),
        cwd: "/work/demo".into(),
        ..Default::default()
    };
    event_tx
        .send(DaemonEvent::AgentCreated {
            agent: snap,
            error: None,
        })
        .unwrap();
    state.drain_daemon_events(&ctx);

    // Optimistic initial row has full in-memory image bytes immediately.
    let tl = state.timelines.get("agent-new").expect("seeded timeline");
    assert_eq!(tl.rows.len(), 1);
    match &tl.rows[0].kind {
        TimelineRowKind::User { text, images, .. } => {
            assert_eq!(text, "Check this screenshot");
            assert_eq!(images.len(), 1);
            assert_eq!(images[0].width, 4);
            assert_eq!(images[0].height, 3);
            assert!(Arc::ptr_eq(images[0].bytes.as_ref().unwrap(), &expected_bytes));
        }
        other => panic!("expected user row, got {other:?}"),
    }

    // Daemon page without images (e.g. older TP3 daemon) must not wipe out the preview bytes.
    let legacy_page = TimelinePage {
        entries: vec![crate::protocol::TimelineEntryPayload {
            provider: "claude".into(),
            item: TimelineItem::UserMessage {
                text: "Check this screenshot".into(),
                message_id: Some("m-1".into()),
                client_message_id: None,
                images: Vec::new(),
            },
            turn_id: Some("t-1".into()),
            timestamp: "2026-12-29T04:00:00Z".into(),
            seq_start: 1,
            seq_end: 1,
            turn_metrics: Vec::new(),
        }],
        is_older: false,
        start: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
        end: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
        has_older: false,
    };
    event_tx
        .send(DaemonEvent::TimelineLoaded {
            agent_id: "agent-new".into(),
            page: legacy_page,
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    match &state.timelines["agent-new"].rows[0].kind {
        TimelineRowKind::User { images, sent, .. } => {
            assert!(sent.is_none());
            assert_eq!(images.len(), 1);
            assert!(images[0].bytes.is_some());
        }
        other => panic!("expected user row, got {other:?}"),
    }

    // Daemon page with canonical UploadedImage metadata preserves bytes and records the path.
    let canonical_page = TimelinePage {
        entries: vec![crate::protocol::TimelineEntryPayload {
            provider: "claude".into(),
            item: TimelineItem::UserMessage {
                text: "Check this screenshot".into(),
                message_id: Some("m-1".into()),
                client_message_id: None,
                images: vec![UploadedImage {
                    id: "upload_123".into(),
                    file_name: "image.png".into(),
                    mime_type: "image/png".into(),
                    size: expected_bytes.len() as u64,
                    path: "/home/user/.paseo/uploads/upload_123/image.png".into(),
                }],
            },
            turn_id: Some("t-1".into()),
            timestamp: "2026-12-29T04:00:00Z".into(),
            seq_start: 1,
            seq_end: 1,
            turn_metrics: Vec::new(),
        }],
        is_older: false,
        start: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
        end: Some(TimelineCursor { epoch: "ep".into(), seq: 1 }),
        has_older: false,
    };
    event_tx
        .send(DaemonEvent::TimelineLoaded {
            agent_id: "agent-new".into(),
            page: canonical_page,
        })
        .unwrap();
    state.drain_daemon_events(&ctx);
    match &state.timelines["agent-new"].rows[0].kind {
        TimelineRowKind::User { images, .. } => {
            assert_eq!(images.len(), 1);
            assert_eq!(images[0].id, "upload_123");
            assert_eq!(images[0].path, "/home/user/.paseo/uploads/upload_123/image.png");
            assert!(images[0].bytes.is_some());
        }
        other => panic!("expected user row, got {other:?}"),
    }
}

#[test]
fn dropping_files_in_new_chat_attaches_to_new_workspace() {
    let dir = std::env::temp_dir().join(format!(
        "tpui-drop-new-chat-{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let note_path = dir.join("notes.txt");
    std::fs::write(&note_path, "hello").unwrap();

    let img_path = dir.join("pic.png");
    let color_img = egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]);
    let pasted = crate::clipboard::pasted_image_from_color_image(1, &color_img).unwrap();
    std::fs::write(&img_path, &pasted.png_bytes).unwrap();

    let mut state = AppState::new(
        String::new(),
        None,
        ThemeKind::PaseoDark,
        fastframe_text::detect(),
        None,
        AppConfig::default(),
    );
    state.active_view = ActiveView::NewWorkspace;
    state.handle_dropped_paths(&[img_path.clone(), note_path.clone()]);

    assert_eq!(state.active_view, ActiveView::NewWorkspace);
    assert_eq!(state.new_workspace_images.len(), 1);
    assert!(state.pasted_images.is_empty());
    assert!(state.new_workspace.prompt.contains(&format!("@{}", note_path.display())));
    assert!(state.composer_text.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_of_the_agents_folder_is_mentioned_by_its_path_there() {
    let text = fastframe_text::detect();
    let mut state = AppState::new(String::new(), None, ThemeKind::PaseoDark, text, None, AppConfig::default());
    let agent = serde_json::json!({ "id": "a", "title": "a", "status": "idle", "cwd": "/repo" });
    let agent = AgentEntry::from_snapshot(serde_json::from_value(agent).expect("agent"), None);
    state.agents.insert("a".into(), agent);
    state.selected_agent_id = Some("a".into());
    state.handle_dropped_paths(&["/repo/docs/plan.md".into(), "/elsewhere/plan.md".into()]);
    assert_eq!(state.composer_text, "@docs/plan.md @/elsewhere/plan.md ");
}
