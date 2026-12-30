use super::{CachedAgentRow, CachedWorkspaceRow};
use crate::client::DaemonEvent;
use crate::client::requests::Requests;
use crate::client::tp::handle_inbound_tp_message;
use crate::protocol::{AgentSnapshot, ProjectDescriptor, WorkspaceDescriptor};
use crate::turbopaseo::{AgentSnapshotOrDelta, TpInboundMessage, WorkspaceOrDelta};
use crossbeam_channel::unbounded;

#[test]
fn mixed_directory_replies_keep_delta_baselines() {
    let mut requests = Requests::default();
    requests.cached_agents.push(CachedAgentRow::from_snapshot(&AgentSnapshot {
        id: "known-agent".into(),
        ..Default::default()
    }));
    requests.cached_workspaces.push(CachedWorkspaceRow::from_descriptor(&WorkspaceDescriptor {
        id: "known-workspace".into(),
        name: "Known Workspace".into(),
        ..Default::default()
    }));
    let (tx, rx) = unbounded();
    let ctx = egui::Context::default();
    handle_inbound_tp_message(
        TpInboundMessage::FetchAgentsResponse {
            request_id: None,
            subscription_id: None,
            error: None,
            entries: vec![
                AgentSnapshotOrDelta::Full(
                    Box::new(AgentSnapshot {
                        id: "new-agent".into(),
                        ..Default::default()
                    }),
                    None,
                ),
                AgentSnapshotOrDelta::Delta(Box::new(crate::turbopaseo::AgentDelta {
                    id: "known-agent".into(),
                    ..Default::default()
                })),
            ],
        },
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(matches!(
        rx.try_iter().collect::<Vec<_>>().as_slice(),
        [DaemonEvent::AgentUpsert(agent, None), DaemonEvent::AgentDelta(delta)]
            if agent.id == "new-agent" && delta.id == "known-agent"
    ));
    assert_eq!(
        requests.cached_agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        vec!["known-agent"]
    );

    handle_inbound_tp_message(
        TpInboundMessage::FetchWorkspacesResponse {
            request_id: None,
            subscription_id: None,
            error: None,
            workspaces: vec![
                WorkspaceOrDelta::Full(Box::new(WorkspaceDescriptor {
                    id: "new-workspace".into(),
                    ..Default::default()
                })),
                WorkspaceOrDelta::Delta(Box::new(crate::turbopaseo::WorkspaceDelta {
                    id: "known-workspace".into(),
                    ..Default::default()
                })),
            ],
            empty_projects: vec![ProjectDescriptor {
                project_id: "proj-empty".into(),
                project_display_name: "Empty Project".into(),
                ..Default::default()
            }],
        },
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(matches!(
        rx.try_iter().collect::<Vec<_>>().as_slice(),
        [
            DaemonEvent::EmptyProjects(empty_projects),
            DaemonEvent::WorkspaceUpsert(workspace),
            DaemonEvent::WorkspaceDelta(delta)
        ] if empty_projects.len() == 1
            && empty_projects[0].project_id == "proj-empty"
            && workspace.id == "new-workspace"
            && delta.id == "known-workspace"
    ));
    assert_eq!(
        requests.cached_workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
        vec!["known-workspace"]
    );

    // Authoritative empty list on a mixed reply still clears stale empty projects
    // without clearing cached workspace baselines.
    handle_inbound_tp_message(
        TpInboundMessage::FetchWorkspacesResponse {
            request_id: None,
            subscription_id: None,
            error: None,
            workspaces: vec![WorkspaceOrDelta::Delta(Box::new(
                crate::turbopaseo::WorkspaceDelta {
                    id: "known-workspace".into(),
                    ..Default::default()
                },
            ))],
            empty_projects: Vec::new(),
        },
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(matches!(
        rx.try_iter().collect::<Vec<_>>().as_slice(),
        [DaemonEvent::EmptyProjects(empty_projects), DaemonEvent::WorkspaceDelta(delta)]
            if empty_projects.is_empty() && delta.id == "known-workspace"
    ));
    assert_eq!(
        requests.cached_workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
        vec!["known-workspace"]
    );
}

#[test]
fn full_and_empty_directory_replies_replace_snapshots_and_caches() {
    let mut requests = Requests::default();
    let (tx, rx) = unbounded();
    let ctx = egui::Context::default();

    handle_inbound_tp_message(
        TpInboundMessage::FetchAgentsResponse {
            request_id: None,
            subscription_id: None,
            error: None,
            entries: vec![AgentSnapshotOrDelta::Full(
                Box::new(AgentSnapshot {
                    id: "only-agent".into(),
                    ..Default::default()
                }),
                None,
            )],
        },
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(matches!(
        rx.try_iter().collect::<Vec<_>>().as_slice(),
        [DaemonEvent::AgentsSnapshot(agents)]
            if agents.len() == 1 && agents[0].0.id == "only-agent"
    ));
    assert_eq!(
        requests.cached_agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        vec!["only-agent"]
    );

    handle_inbound_tp_message(
        TpInboundMessage::FetchAgentsResponse {
            request_id: None,
            subscription_id: None,
            error: None,
            entries: Vec::new(),
        },
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(matches!(
        rx.try_iter().collect::<Vec<_>>().as_slice(),
        [DaemonEvent::AgentsSnapshot(agents)] if agents.is_empty()
    ));
    assert!(requests.cached_agents.is_empty());

    handle_inbound_tp_message(
        TpInboundMessage::FetchWorkspacesResponse {
            request_id: None,
            subscription_id: None,
            error: None,
            workspaces: vec![WorkspaceOrDelta::Full(Box::new(WorkspaceDescriptor {
                id: "only-workspace".into(),
                ..Default::default()
            }))],
            empty_projects: vec![ProjectDescriptor {
                project_id: "proj-a".into(),
                ..Default::default()
            }],
        },
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(matches!(
        rx.try_iter().collect::<Vec<_>>().as_slice(),
        [DaemonEvent::WorkspacesSnapshot { workspaces, empty_projects }]
            if workspaces.len() == 1
                && workspaces[0].id == "only-workspace"
                && empty_projects.len() == 1
                && empty_projects[0].project_id == "proj-a"
    ));
    assert_eq!(
        requests.cached_workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
        vec!["only-workspace"]
    );

    handle_inbound_tp_message(
        TpInboundMessage::FetchWorkspacesResponse {
            request_id: None,
            subscription_id: None,
            error: None,
            workspaces: Vec::new(),
            empty_projects: vec![ProjectDescriptor {
                project_id: "proj-b".into(),
                ..Default::default()
            }],
        },
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(matches!(
        rx.try_iter().collect::<Vec<_>>().as_slice(),
        [DaemonEvent::WorkspacesSnapshot { workspaces, empty_projects }]
            if workspaces.is_empty()
                && empty_projects.len() == 1
                && empty_projects[0].project_id == "proj-b"
    ));
    assert!(requests.cached_workspaces.is_empty());
}
