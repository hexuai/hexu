//! Writes events to Parquet. Reads one JSON object per line from standard input and keeps the rows
//! in an SQLite queue in the current folder until they are in a finished file.

use parquet::{
    basic::Compression,
    data_type::{ByteArray, ByteArrayType, Int64Type},
    file::{properties::WriterProperties, writer::SerializedFileWriter},
    schema::parser::parse_message_type,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead},
    sync::mpsc::{RecvTimeoutError, sync_channel},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const QUEUE: &str = "queue-v2.sqlite";
const TEMPORARY: &str = "pending.parquet.tmp";
/// Rows are safe on disk after this long.
const COMMIT_EVERY: Duration = Duration::from_millis(500);
const FILE_EVERY: Duration = Duration::from_secs(60);
/// A file ends at the first of these limits.
const FILE_ROWS: i64 = 50_000;
const FILE_BYTES: i64 = 64 * 1024 * 1024;

const SCHEMA: &str = "message events {
  REQUIRED BYTE_ARRAY event_id (UTF8);
  REQUIRED INT64 observed_at (TIMESTAMP(MILLIS, true));
  REQUIRED BYTE_ARRAY host_id (UTF8);
  REQUIRED BYTE_ARRAY source (UTF8);
  REQUIRED BYTE_ARRAY kind (UTF8);
  REQUIRED BYTE_ARRAY agent_id (UTF8);
  REQUIRED BYTE_ARRAY workspace_id (UTF8);
  REQUIRED BYTE_ARRAY turn_id (UTF8);
  REQUIRED BYTE_ARRAY payload (UTF8);
}";

/// `payload` is the whole event as JSON. The other fields are there to filter by.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Event {
    event_id: String,
    /// Milliseconds since 1970.
    observed_at: i64,
    host_id: String,
    source: String,
    kind: String,
    #[serde(default)]
    agent_id: String,
    #[serde(default)]
    workspace_id: String,
    #[serde(default)]
    turn_id: String,
    payload: String,
}

/// Only the user can read the file. On Windows the access rules of the folder decide that.
fn create_private(path: &str) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn open_queue() -> Result<Connection> {
    match create_private(QUEUE) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let db = Connection::open_with_flags(QUEUE, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // One writer per folder. A second one fails here and not in the middle of a file.
    db.execute_batch(
        "PRAGMA locking_mode=EXCLUSIVE; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
         CREATE TABLE IF NOT EXISTS pending(seq INTEGER PRIMARY KEY, event TEXT NOT NULL);",
    )?;
    Ok(db)
}

fn commit(db: &mut Connection, lines: &mut Vec<String>) -> Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let tx = db.transaction()?;
    {
        let mut insert = tx.prepare_cached("INSERT INTO pending(event) VALUES(?)")?;
        for line in lines.iter() {
            insert.execute(params![line])?;
        }
    }
    tx.commit()?;
    lines.clear();
    Ok(())
}

/// Moves the oldest rows to a file. Gives back whether there were any.
fn write_file(db: &mut Connection) -> Result<bool> {
    let mut last = 0;
    let mut events: Vec<Event> = Vec::new();
    {
        let mut bytes = 0;
        let mut select = db.prepare_cached("SELECT seq, event FROM pending ORDER BY seq LIMIT ?")?;
        let mut rows = select.query(params![FILE_ROWS])?;
        while bytes < FILE_BYTES && let Some(row) = rows.next()? {
            let text: String = row.get(1)?;
            bytes += text.len() as i64;
            last = row.get(0)?;
            events.push(serde_json::from_str(&text)?);
        }
    }
    let Some(first) = events.first() else { return Ok(false) };
    // After a crash between the rename and the delete, the same first event names the file again and
    // replaces it.
    let name = format!("events-v2-{}-{}.parquet", first.observed_at, first.event_id);
    match std::fs::remove_file(TEMPORARY) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let file = create_private(TEMPORARY)?;
    let props = WriterProperties::builder().set_compression(Compression::ZSTD(Default::default())).build();
    let mut writer = SerializedFileWriter::new(&file, parse_message_type(SCHEMA)?.into(), props.into())?;
    let mut group = writer.next_row_group()?;
    let texts: [fn(&Event) -> &str; 8] = [
        |event| &event.event_id,
        |event| &event.host_id,
        |event| &event.source,
        |event| &event.kind,
        |event| &event.agent_id,
        |event| &event.workspace_id,
        |event| &event.turn_id,
        |event| &event.payload,
    ];
    for (at, text) in texts.into_iter().enumerate() {
        let mut column = group.next_column()?.ok_or("the schema has too few columns")?;
        let values: Vec<ByteArray> = events.iter().map(|event| ByteArray::from(text(event))).collect();
        column.typed::<ByteArrayType>().write_batch(&values, None, None)?;
        column.close()?;
        if at == 0 {
            let mut column = group.next_column()?.ok_or("the schema has too few columns")?;
            let times: Vec<i64> = events.iter().map(|event| event.observed_at).collect();
            column.typed::<Int64Type>().write_batch(&times, None, None)?;
            column.close()?;
        }
    }
    group.close()?;
    writer.close()?;
    file.sync_all()?;
    std::fs::rename(TEMPORARY, name)?;
    // Windows cannot open a folder as a file.
    #[cfg(unix)]
    File::open(".")?.sync_all()?;
    db.execute("DELETE FROM pending WHERE seq <= ?", params![last])?;
    Ok(true)
}

/// Checks a line, so that a broken one cannot stop a later file.
fn check(line: &str) -> Result<()> {
    let event: Event = serde_json::from_str(line)?;
    if event.event_id.len() != 36 || !event.event_id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') {
        return Err("eventId is not a UUID".into());
    }
    serde_json::from_str::<serde::de::IgnoredAny>(&event.payload)?;
    Ok(())
}

fn main() -> Result<()> {
    let mut db = open_queue()?;
    // What an earlier run left.
    while write_file(&mut db)? {}
    // A full channel makes the sender wait.
    let (tx, rx) = sync_channel::<io::Result<String>>(1024);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut lines = Vec::new();
    let mut queued = 0;
    let mut commit_at: Option<Instant> = None;
    let mut file_at: Option<Instant> = None;
    loop {
        let next = match commit_at.into_iter().chain(file_at).min() {
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let ended = match next {
            Ok(line) => {
                let line = line?;
                match check(&line) {
                    Ok(()) => {
                        queued += 1;
                        lines.push(line);
                        let now = Instant::now();
                        commit_at.get_or_insert(now + COMMIT_EVERY);
                        file_at.get_or_insert(now + FILE_EVERY);
                    }
                    // The event may hold private text, so only its size is named.
                    Err(error) => eprintln!("skipped an invalid event of {} bytes: {error}", line.len()),
                }
                false
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => true,
        };
        let now = Instant::now();
        if ended || commit_at.is_some_and(|at| at <= now) {
            commit(&mut db, &mut lines)?;
            commit_at = None;
        }
        if ended || queued >= FILE_ROWS || file_at.is_some_and(|at| at <= now) {
            commit(&mut db, &mut lines)?;
            commit_at = None;
            while write_file(&mut db)? {}
            queued = 0;
            file_at = None;
        }
        if ended {
            return Ok(());
        }
    }
}
