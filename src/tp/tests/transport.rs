use serde_json::{Value, json};
use std::{
    net::{TcpListener, TcpStream},
    process::{Command, Output},
    thread,
    time::Duration,
};
use tempfile::TempDir;
use tungstenite::{Message, WebSocket};
const BIN: &str = env!("CARGO_BIN_EXE_tp");

fn isolated(root: &TempDir) -> Command {
    let mut cmd = Command::new(BIN);
    cmd.env("HOME", root.path())
        .env("XDG_STATE_HOME", root.path().join("state"))
        .env("USERPROFILE", root.path())
        .env("TP_PREFIX", root.path())
        .env("PASEO_HOME", root.path().join("daemon"))
        .env_remove("PASEO_PASSWORD")
        .env_remove("TP_UPDATED")
        .env_remove("PASEO_HOST")
        .env_remove("TP_APPIMAGE_PATH")
        .env_remove("TP_DEBUG");
    cmd
}
fn json_output(out: Output) -> Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}
type Socket = WebSocket<TcpStream>;
fn receive(socket: &mut Socket) -> Value {
    serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap()
}
fn send(socket: &mut Socket, msg: Value) {
    socket
        .send(Message::text(
            json!({"type":"session","message":msg}).to_string(),
        ))
        .unwrap();
}
fn daemon(listener: TcpListener) -> Socket {
    let (stream, _) = listener.accept().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut socket = tungstenite::accept(stream).unwrap();
    let hello = receive(&mut socket);
    assert_eq!(hello["type"], "hello");
    assert_eq!(
        hello["sessionPermissions"],
        json!(["workspace.read", "daemon.read"])
    );
    assert_eq!(hello["protocolVersion"], 1);
    send(
        &mut socket,
        json!({"type":"status","payload":{"status":"server_info","serverId":"test"}}),
    );
    socket
}
fn host(listener: &TcpListener) -> String {
    format!("ws://{}/ws", listener.local_addr().unwrap())
}
#[test]
fn list_terminals_over_websocket() {
    let tmp = tempfile::tempdir().unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = host(&l);
    let server = thread::spawn(move || {
        let mut ws = daemon(l);
        let request = &receive(&mut ws)["message"];
        assert_eq!(request["type"], "list_terminals_request");
        assert_eq!(request["workspaceId"], "w");
        send(
            &mut ws,
            json!({"type":"list_terminals_response","payload":{"requestId":request["requestId"],"terminals":[{"id":"t","workspaceId":"w","exitCode":12}]}}),
        );
    });
    let out = isolated(&tmp)
        .args(["term", "list", "--workspace", "w", "--host", &url])
        .output()
        .unwrap();
    server.join().unwrap();
    let row = &json_output(out)["items"][0];
    assert_eq!(row["id"], "t");
    assert_eq!(row["exit_code"], 12);
    assert_eq!(row["status"], "exited")
}
#[test]
fn failed_requests_are_not_replayed() {
    let tmp = tempfile::tempdir().unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = host(&l);
    let server = thread::spawn(move || {
        let mut ws = daemon(l);
        let _ = receive(&mut ws);
        ws.close(None).unwrap();
    });
    let out = isolated(&tmp)
        .args(["term", "list", "--host", &url])
        .output()
        .unwrap();
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(11));
    assert!(String::from_utf8(out.stderr).unwrap().contains("closed"));
}
fn subscriptions(ws: &mut Socket) {
    for _ in 0..4 {
        let msg = receive(ws);
        let t = msg["message"]["type"].as_str().unwrap();
        assert!(matches!(
            t,
            "session.events.set_subscription.request"
                | "fetch_agents_request"
                | "fetch_workspaces_request"
                | "subscribe_terminals_request"
        ));
    }
}
fn event(id: &str) -> Value {
    json!({"type":"agent_attention_required","payload":{"agentId":id,"workspaceId":"workspace","title":"A\nB"}})
}
#[test]
fn events_are_read_only_filtered_ndjson() {
    let tmp = tempfile::tempdir().unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = host(&l);
    let server = thread::spawn(move || {
        let mut ws = daemon(l);
        subscriptions(&mut ws);
        for id in ["a1", "b2", "a3"] {
            send(&mut ws, event(id))
        }
        ws.close(None).unwrap();
    });
    let out = isolated(&tmp)
        .args([
            "events",
            "--agent",
            "A",
            "--type",
            "agent_*",
            "--workspace",
            "work",
            "--host",
            &url,
        ])
        .output()
        .unwrap();
    server.join().unwrap();
    assert!(out.status.success(), "{out:?}");
    let rows = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["agent_id"], "a1");
    assert_eq!(rows[1]["agent_id"], "a3");
    assert_eq!(rows[0]["payload"]["title"], "A\nB")
}
#[cfg(unix)]
#[test]
fn events_stop_on_interrupt_or_closed_pipe() {
    for interrupt in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = host(&l);
        let mut child = isolated(&tmp)
            .args(["events", "--host", &url])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut socket = daemon(l);
        subscriptions(&mut socket);
        let close = if interrupt {
            assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
            socket.read().unwrap()
        } else {
            drop(child.stdout.take());
            // A process that another thread starts has the pipe for a moment too, so the first event may
            // still find a reader.
            let wait = Some(Duration::from_millis(100));
            socket.get_mut().set_read_timeout(wait).unwrap();
            let mut tries = 0..50;
            let close = tries.find_map(|_| {
                send(&mut socket, event("a"));
                socket.read().ok()
            });
            close.expect("tp ends")
        };
        assert!(close.is_close());
        assert!(child.wait().unwrap().success())
    }
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod releases {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
    };
    const TAG: &str = "tp-v900.1.2-3";
    const SCRIPT: &str = "#!/bin/sh\n[ \"$1\" = schema ] && echo '{\"version\":\"tp-v900.1.2-3\"}' || echo tp-v900.1.2-3\n";
    fn serve(l: TcpListener, count: usize, program: &str, checksum: &str) {
        for _ in 0..count {
            let (mut stream, _) = l.accept().unwrap();
            let mut input = BufReader::new(&stream);
            let mut line = String::new();
            input.read_line(&mut line).unwrap();
            let path = line.split_whitespace().nth(1).unwrap();
            for header in input.lines() {
                if header.unwrap().is_empty() {
                    break;
                }
            }
            let mut status = "200 OK";
            let body = if path.contains("/repos/") {
                json!([{"tag_name":TAG,"assets":[{"name":"tp-linux-x64"}]},
 {"tag_name":"tp-v999.0.0","draft":true,"assets":[{"name":"tp-linux-x64"}]},
 {"tag_name":"v5.1.2-tp-3","assets":[{"name":"paseo-tp-linux-x64"}]},
 {"tag_name":"tpui-v3.0.1","assets":[{"name":"tpui-linux-x64.AppImage"}]}])
                .to_string()
            } else if path.ends_with("/latest") {
                status = "302 Found\r\nLocation: /maci0/turbopaseo/releases/tag/v5.0.0-tp-1";
                String::new()
            } else if path.ends_with("/tpui-v3.0.1/tpui-linux-x64.AppImage.sha256") {
                "f".repeat(64)
            } else if path.ends_with("/tp-v900.1.2-3/tp-linux-x64.sha256") {
                format!("{checksum}  tp-linux-x64\n")
            } else {
                assert!(path.ends_with("/tp-v900.1.2-3/tp-linux-x64"));
                program.to_owned()
            };
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap()
        }
    }
    #[test]
    fn independent_tracks_and_appimage() {
        let tmp = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let server = thread::spawn(move || serve(l, 4, SCRIPT, &"a".repeat(64)));
        let j = json_output(
            isolated(&tmp)
                .env("TP_GITHUB", url)
                .args(["upgrade", "--check", "--appimage", "--json"])
                .output()
                .unwrap(),
        );
        server.join().unwrap();
        assert_eq!(j["tag"], "v5.1.2-tp-3");
        assert_eq!(j["tp_tag"], TAG);
        assert_eq!(j["tpui_tag"], "tpui-v3.0.1");
        assert_eq!(j["update_available"], true);
        assert!(!tmp.path().join("opt").exists())
    }
    #[test]
    fn sha_and_version_gate_atomic_self_replacement() {
        for (program, valid, code) in [
            (SCRIPT, false, 7),
            ("#!/bin/sh\necho wrong\n", true, 9),
            (SCRIPT, true, 0),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let target = tmp.path().join("tp");
            fs::copy(BIN, &target).unwrap();
            let original = fs::metadata(&target).unwrap().len();
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", l.local_addr().unwrap());
            let sum = if valid {
                format!("{:x}", Sha256::digest(program.as_bytes()))
            } else {
                "0".repeat(64)
            };
            let server = thread::spawn(move || serve(l, 3, program, &sum));
            let out = Command::new(&target)
                .env("TP_GITHUB", url)
                .env("TP_PREFIX", tmp.path())
                .env("PASEO_HOME", tmp.path().join("daemon"))
                .env_remove("TP_UPDATED")
                .args(["update", "--only", "tp", "--json"])
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(code), "{out:?}");
            server.join().unwrap();
            assert!(
                fs::read(tmp.path().join("opt/.turbopaseo.lock"))
                    .unwrap()
                    .is_empty()
            );
            if code == 0 {
                assert_eq!(json_output(out)["tp_changed"], true);
                assert_eq!(fs::read_to_string(target).unwrap(), SCRIPT)
            } else {
                assert_eq!(fs::metadata(&target).unwrap().len(), original);
                assert!(
                    Command::new(target)
                        .arg("--version")
                        .output()
                        .unwrap()
                        .status
                        .success()
                )
            }
        }
    }
    #[test]
    fn stalled_release_check_exits_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let out = isolated(&tmp)
            .env("TP_GITHUB", url)
            .args(["update", "--check", "--only-daemon"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(6), "{out:?}");
        let e: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(e["error"]["kind"], "timeout")
    }

    #[test]
    fn stalled_checksum_body_times_out() {
        let tmp = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let server = thread::spawn(move || {
            serve(l.try_clone().unwrap(), 1, SCRIPT, "");
            let (mut stream, _) = l.accept().unwrap();
            let input = BufReader::new(&stream);
            for s in input.lines() {
                if s.unwrap().is_empty() {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 64\r\n\r\na")
                .unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut buf = [0; 1];
            assert_eq!(std::io::Read::read(&mut stream, &mut buf).unwrap(), 0);
        });
        let out = isolated(&tmp)
            .env("TP_GITHUB", url)
            .args(["update", "--check", "--only-tp"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(6), "{out:?}");
        server.join().unwrap();
    }
}
