use super::{WAKE_PROBE_TIMEOUT, detect_connection_stall, detect_sleep_wake_jump, run_client_loop};
use crate::client::inbound::handle_inbound_value;
use crate::client::requests::{Requests, TerminalObservation, UnansweredMessage};
use crate::client::{DaemonEvent, TerminalSlot, UiCommand, now_millis, receive};
use crate::protocol::SwitchProviderParams;
use crossbeam_channel::unbounded;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

#[test]
fn times_a_pong_more_finely_than_the_wall_clock() {
    let sent_at = now_millis();
    let left = Instant::now().checked_sub(Duration::from_micros(300)).unwrap();
    let mut requests = Requests { ping: Some((sent_at, left)), ..Requests::default() };
    let mut rtt = |client_sent_at: u64| {
        let pong = json!({ "type": "pong", "payload": { "requestId": "ping-1", "clientSentAt": client_sent_at } });
        match receive(&mut requests, &pong).0.as_slice() {
            [DaemonEvent::Rtt(rtt)] => *rtt,
            events => panic!("{events:?}"),
        }
    };
    let newest = rtt(sent_at);
    assert!(newest >= Duration::from_micros(300) && newest.subsec_nanos() % 1_000_000 != 0, "{newest:?}");
    assert!(rtt(sent_at - 5_000) >= Duration::from_secs(5), "an answer to an older ping");
}

fn switch_without_a_prompt() -> UiCommand {
    UiCommand::SwitchProvider(SwitchProviderParams {
        agent_id: "a".into(),
        provider: "codex".into(),
        model: None,
        mode_id: None,
        thinking_option_id: None,
        provider_options: serde_json::Map::new(),
        text: None,
        client_message_id: "switch".into(),
        images: Vec::new(),
        queue_if_running: false,
    })
}

/// The daemon goes away after it got the switch. It does not remember the ID of a switch without
/// a prompt, so the switch fails and is not sent to the next connection.
#[tokio::test]
async fn a_switch_without_a_prompt_fails_when_the_connection_drops() {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    use tokio_tungstenite::tungstenite::http::HeaderValue;

    const SWITCH: &str = "agent.provider.switch.request";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = unbounded();
    let client = tokio::spawn(run_client_loop(url, None, cmd_rx, event_tx, egui::Context::default(), None));
    // Without this answer the client connects again, as to an older daemon.
    let answer = |_: &Request, mut response: Response| {
        let headers = response.headers_mut();
        headers.insert("sec-websocket-protocol", HeaderValue::from_static("turbopaseo"));
        headers.insert("x-turbopaseo-protocol", HeaderValue::from_static("1"));
        Ok(response)
    };
    let accept = async || {
        let (stream, _) = listener.accept().await.unwrap();
        tokio_tungstenite::accept_hdr_async(stream, answer).await.unwrap()
    };
    let test = async {
        let mut daemon = accept().await;
        cmd_tx.send(switch_without_a_prompt()).unwrap();
        while !daemon.next().await.unwrap().unwrap().to_string().contains(SWITCH) {}
        drop(daemon);

        let mut daemon = accept().await;
        cmd_tx.send(UiCommand::CancelAgent { agent_id: "last".into() }).unwrap();
        loop {
            let message = daemon.next().await.unwrap().unwrap().to_string();
            assert!(!message.contains(SWITCH), "{message}");
            if message.contains("\"last\"") {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(30), test).await.expect("two connections");
    client.abort();
    let answers: Vec<_> = event_rx
        .try_iter()
        .filter(|event| matches!(event, DaemonEvent::ProviderSwitchAnswered { .. }))
        .collect();
    assert!(
        matches!(&answers[..], [
            DaemonEvent::ProviderSwitchAnswered { client_message_id, queued: false, committed: false, error: Some(_) },
        ] if client_message_id == "switch"),
        "{answers:?}",
    );
}

/// Nothing listens at the address, so the client is between two attempts to connect.
#[tokio::test]
async fn commands_without_a_connection_are_answered() {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = unbounded();
    let url = "ws://127.0.0.1:1/ws".to_owned();
    let client = tokio::spawn(run_client_loop(url, None, cmd_rx, event_tx, egui::Context::default(), None));
    let send = |cmd| cmd_tx.send(cmd).unwrap();
    send(UiCommand::SendMessage {
        agent_id: "a".into(),
        text: "hello".into(),
        client_message_id: "m".into(),
        active_turn_behavior: "queue".into(),
        images: Vec::new(),
    });
    send(UiCommand::ListProviderSubagents { parent_agent_id: "a".into() });
    send(UiCommand::PauseSchedule { schedule_id: "s".into() });
    send(UiCommand::SaveSchedule(json!({})));
    send(UiCommand::CancelAgent { agent_id: "a".into() });
    send(switch_without_a_prompt());

    let mut answers = Vec::new();
    let wait = async {
        while answers.len() < 5 {
            match event_rx.try_recv() {
                Ok(DaemonEvent::Connecting { .. } | DaemonEvent::Disconnected { .. }) => {}
                Ok(answer) => answers.push(answer),
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(30), wait).await.expect("an answer to each command");
    client.abort();
    assert!(
        matches!(&answers[..], [
            DaemonEvent::MessageAnswered { client_message_id, queued: false, error: Some(_) },
            DaemonEvent::ScheduleActionFailed { schedule_id, .. },
            DaemonEvent::ScheduleSaved(Err(_)),
            DaemonEvent::CancelAgentFailed { agent_id, .. },
            DaemonEvent::ProviderSwitchAnswered { client_message_id: switch, committed: false, error: Some(_), .. },
        ] if client_message_id == "m" && schedule_id == "s" && agent_id == "a" && switch == "switch"),
        "{answers:?}",
    );
}

#[test]
fn hello_challenge_answers_with_valid_ed25519_proof_and_rejects_mismatched_pinned_key() {
    let mut requests = Requests::default();
    requests.pinned_daemon_public_key_b64 = Some("expectedKeyB64==".into());

    // Matching pinned key -> returns hello.proof frame.
    let (tx, rx) = unbounded();
    let ctx = egui::Context::default();
    let replies = handle_inbound_value(
        &json!({
            "type": "hello.challenge",
            "nonce": "nonce-abc",
            "daemonPublicKeyB64": "expectedKeyB64==",
            "serverId": "srv_1",
        }),
        &tx,
        &ctx,
        &mut requests,
    )
    .expect("challenge should produce hello.proof");
    assert_eq!(replies.len(), 1);
    let proof: Value = serde_json::from_str(&replies[0]).unwrap();
    assert_eq!(proof["type"], "hello.proof");
    assert_eq!(proof["alg"], "ed25519");
    assert!(proof["signatureB64"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(rx.try_recv().is_err());

    // Mismatched pinned key -> refuses to sign and emits Disconnected.
    let replies_bad = handle_inbound_value(
        &json!({
            "type": "hello.challenge",
            "nonce": "nonce-abc",
            "daemonPublicKeyB64": "attackerKeyB64==",
            "serverId": "srv_1",
        }),
        &tx,
        &ctx,
        &mut requests,
    );
    assert!(replies_bad.is_none());
    let ev = rx.try_recv().expect("should emit disconnect on key mismatch");
    assert!(matches!(ev, DaemonEvent::Disconnected { .. }));
}

#[test]
fn subscribe_terminal_response_emits_terminal_resumed_and_detects_roaming_stalls() {
    let mut requests = Requests::default();
    requests.observed.push(TerminalObservation {
        slot: TerminalSlot::Main,
        terminal_id: "t-roam".into(),
        request_id: "req-roam".into(),
        generation: 42,
        subscription: None,
    });
    let (events, _) = receive(
        &mut requests,
        &json!({
            "type": "subscribe_terminal_response",
            "payload": {
                "requestId": "req-roam",
                "terminalId": "t-roam",
                "slot": 2,
                "subscriptionId": "sub-2",
                "error": null,
                "resumed": true,
                "streamEpoch": "ep-42",
                "streamOffset": 1234
            }
        }),
    );
    assert!(matches!(
        events.as_slice(),
        [DaemonEvent::TerminalResumed {
            generation: 42,
            stream_epoch: Some(ep),
            stream_offset: Some(1234),
        }] if ep == "ep-42"
    ));
    assert_eq!(requests.terminal_in(2), Some(42));

    // Sleep/wake detection: wall-clock jump vs monotonic clock and large monotonic tick gap.
    let t0 = Instant::now();
    assert!(!detect_sleep_wake_jump(t0, t0 + Duration::from_secs(1), 10_000, 11_000));
    assert!(detect_sleep_wake_jump(t0, t0 + Duration::from_secs(1), 10_000, 20_000));
    assert!(detect_sleep_wake_jump(t0, t0 + Duration::from_secs(6), 10_000, 16_000));

    // Stall detection: inactive before first pong; triggers after STALE_PEER_TIMEOUT or wake probe expiry.
    assert_eq!(detect_connection_stall(false, t0, None, t0 + Duration::from_secs(20)), None);
    assert_eq!(detect_connection_stall(true, t0, None, t0 + Duration::from_secs(5)), None);
    assert!(detect_connection_stall(true, t0, None, t0 + Duration::from_secs(6)).is_some());

    let wake_at = t0 + Duration::from_secs(2);
    let deadline = wake_at + WAKE_PROBE_TIMEOUT;
    assert_eq!(detect_connection_stall(true, t0, Some((wake_at, deadline)), wake_at + Duration::from_secs(1)), None);
    assert!(detect_connection_stall(true, t0, Some((wake_at, deadline)), deadline).is_some());
    // Fresh inbound frame after wake clears stall.
    assert_eq!(
        detect_connection_stall(true, wake_at + Duration::from_millis(200), Some((wake_at, deadline)), deadline),
        None
    );
}

#[test]
fn host_switch_never_resends_unanswered_messages_and_server_info_verifies_server_id() {
    let mut requests = Requests::default();
    requests.connected_server_id = Some("srv-a".into());
    requests.messages.push(UnansweredMessage {
        request_id: "send-1".into(),
        client_message_id: "msg-1".into(),
        payload: r#"{"type":"send_message"}"#.into(),
        is_switch: false,
        server_id: Some("srv-a".into()),
    });

    // Switching to a different URL must clear pending messages immediately.
    requests.reset_for_host_switch(true);
    assert!(requests.messages.is_empty());
    assert_eq!(requests.connected_server_id, None);

    // Even if URL did not change, connecting to a DIFFERENT server_id must fail the message
    // rather than resending it to the wrong daemon.
    requests.messages.push(UnansweredMessage {
        request_id: "send-2".into(),
        client_message_id: "msg-2".into(),
        payload: r#"{"type":"send_message","id":"2"}"#.into(),
        is_switch: false,
        server_id: Some("srv-a".into()),
    });
    let (events_b, follow_b) = receive(
        &mut requests,
        &json!({
            "type": "status",
            "payload": { "status": "server_info", "serverId": "srv-b", "hostname": "host-b" }
        }),
    );
    assert!(requests.messages.is_empty());
    assert!(
        !follow_b.iter().any(|m| m.contains("send_message")),
        "different server_id must not receive Host A's message"
    );
    assert!(events_b.iter().any(|e| matches!(
        e,
        DaemonEvent::MessageAnswered { client_message_id, error: Some(_), .. }
            if client_message_id == "msg-2"
    )));

    // Reconnecting to the SAME server_id resends AFTER server_info confirms identity.
    requests.messages.push(UnansweredMessage {
        request_id: "send-3".into(),
        client_message_id: "msg-3".into(),
        payload: r#"{"type":"send_message","id":"3"}"#.into(),
        is_switch: false,
        server_id: Some("srv-b".into()),
    });
    let (_events_same, follow_same) = receive(
        &mut requests,
        &json!({
            "type": "status",
            "payload": { "status": "server_info", "serverId": "srv-b", "hostname": "host-b" }
        }),
    );
    assert!(
        follow_same.iter().any(|m| m.contains(r#""id":"3""#)),
        "same server_id must resend deduplicated message after server_info"
    );
}
