use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::RowAccessor;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("hexu-parquet-{name}-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn start(dir: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_hexu-parquet"))
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn line(n: u32, payload: &str) -> String {
    let event = serde_json::json!({
        "eventId": format!("00000000-0000-4000-8000-{n:012}"), "observedAt": 1_798_675_200_000_i64 + i64::from(n),
        "hostId": "host", "source": "timeline", "kind": "agent_stream", "agentId": "a", "payload": payload,
    });
    format!("{event}\n")
}

/// Time and payload of every row, in the order of the files.
fn rows(dir: &Path) -> Vec<(i64, String)> {
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();
    files.retain(|path| path.extension().is_some_and(|kind| kind == "parquet"));
    files.sort();
    let mut rows = Vec::new();
    for path in files {
        let reader = SerializedFileReader::new(std::fs::File::open(path).unwrap()).unwrap();
        for row in reader.get_row_iter(None).unwrap() {
            let row = row.unwrap();
            assert_eq!(row.get_string(5).unwrap(), "a");
            rows.push((row.get_timestamp_millis(1).unwrap(), row.get_string(8).unwrap().clone()));
        }
    }
    rows
}

#[test]
fn every_line_becomes_a_row_and_a_broken_one_stops_nothing() {
    let dir = Folder::new("rows");
    let mut writer = start(&dir.0);
    let mut stdin = writer.stdin.take().unwrap();
    let text = r#"{"text":"Grüße \"x\"\nline"}"#;
    stdin.write_all(line(1, text).as_bytes()).unwrap();
    stdin.write_all(b"{\"SECRET\": 1}\n").unwrap();
    stdin.write_all(line(2, "not JSON").as_bytes()).unwrap();
    let large = format!("\"{}\"", "x".repeat(3 << 20));
    stdin.write_all(line(3, &large).as_bytes()).unwrap();
    drop(stdin);
    let output = writer.wait_with_output().unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    assert_eq!(errors.lines().count(), 2, "{errors}");
    assert_eq!(rows(&dir.0), [(1_798_675_200_001, text.to_owned()), (1_798_675_200_003, large)]);
    #[cfg(unix)]
    for entry in std::fs::read_dir(&dir.0).unwrap() {
        use std::os::unix::fs::PermissionsExt;
        let entry = entry.unwrap();
        assert_eq!(entry.metadata().unwrap().permissions().mode() & 0o777, 0o600, "{:?}", entry.path());
    }
}

#[test]
fn a_killed_writer_loses_no_committed_row() {
    let dir = Folder::new("kill");
    let mut writer = start(&dir.0);
    let mut stdin = writer.stdin.take().unwrap();
    for n in 0..200 {
        stdin.write_all(line(n, "1").as_bytes()).unwrap();
    }
    stdin.flush().unwrap();
    // The rows are in the write-ahead log once it has grown past its header.
    let log = dir.0.join("queue-v2.sqlite-wal");
    let deadline = Instant::now() + Duration::from_secs(20);
    let has_rows = || std::fs::read(&log).is_ok_and(|log| log.windows(12).any(|part| part == b"000000000199"));
    while !has_rows() {
        assert!(Instant::now() < deadline, "the rows were not committed");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));
    writer.kill().unwrap();
    writer.wait().unwrap();
    assert!(rows(&dir.0).is_empty(), "no file is due yet");

    let mut again = start(&dir.0);
    drop(again.stdin.take());
    assert!(again.wait().unwrap().success());
    assert_eq!(rows(&dir.0).len(), 200);
}
