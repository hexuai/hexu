mod bindings;
mod blocks;
mod window;
mod workload;

use bindings::{DbConnection, TurnTableAccess, append};
use spacetimedb_sdk::{Compression, DbContext, Table};
use std::{
    env,
    sync::mpsc,
    time::{Duration, Instant},
};

fn body(id: u32) -> String {
    format!("{id:x<1024}")
}

fn main() {
    let mut args = env::args().skip(1);
    if env::args().nth(1).as_deref() == Some("sqlite") {
        return workload::sqlite::run();
    }
    let mode = args
        .next()
        .expect("fill, pack, all, page, range, scan, unpack, seed or access");
    let first: u32 = args.next().unwrap().parse().unwrap();
    let count: u32 = args.next().unwrap().parse().unwrap();
    let end = first.checked_add(count).unwrap();
    let query = match mode.as_str() {
        "seed" | "access" | "fill" | "pack" | "scan" | "unpack" => None,
        "page" => Some("SELECT * FROM turn WHERE page = 0".to_string()),
        "range" => Some(format!(
            "SELECT * FROM turn WHERE id >= {first} AND id < {end}"
        )),
        "all" => Some("SELECT * FROM turn".to_string()),
        _ => panic!("unknown mode"),
    };
    let (tx, rx) = mpsc::channel();
    let fail = tx.clone();
    let start = Instant::now();
    let db = DbConnection::builder()
        .with_uri(format!(
            "ws://127.0.0.1:{}",
            env::var("PROBE_PORT")
                .unwrap_or_else(|_| "19877".into())
                .parse::<u16>()
                .unwrap()
        ))
        .with_database_name("vellum-probe")
        .with_compression(Compression::None)
        .with_confirmed_reads(true)
        .on_disconnect(move |_, error, _| {
            let _ = fail.send(Err(format!("{error:?}")));
        })
        .on_connect_error(|_, error, _| panic!("{error}"))
        .on_connect(move |conn, _, _| {
            if let Some(query) = query {
                let err = tx.clone();
                conn.subscription_builder()
                    .on_error(move |_, e| {
                        let _ = err.send(Err(e.to_string()));
                    })
                    .on_applied(move |_| {
                        let _ = tx.send(Ok(start.elapsed()));
                    })
                    .subscribe(query);
            } else {
                tx.send(Ok(start.elapsed())).unwrap();
            }
        })
        .build()
        .unwrap();
    let thread = db.run_threaded();
    let applied = rx.recv_timeout(Duration::from_secs(120)).unwrap().unwrap();
    if matches!(mode.as_str(), "seed" | "access") {
        workload::run(&db, mode == "seed", first, count);
    } else if mode == "scan" || mode == "unpack" {
        let width = args.next().unwrap().parse().unwrap();
        window::scan(&db, first, end, width, mode == "unpack", start);
    } else if mode == "fill" || mode == "pack" {
        for offset in (first..end).step_by(100) {
            let (ack, result) = mpsc::channel();
            db.reducers
                .append_then(
                    offset,
                    (offset..offset.saturating_add(100).min(end))
                        .map(if mode == "pack" { blocks::encode } else { body })
                        .collect(),
                    move |_, answer| {
                        let _ = ack.send(answer);
                    },
                )
                .unwrap();
            result
                .recv_timeout(Duration::from_secs(150))
                .unwrap()
                .unwrap()
                .unwrap();
        }
        println!("{mode} {first}..{end} {:?}", start.elapsed());
    } else {
        let peak = std::fs::read_to_string("/proc/self/status").unwrap();
        let table = db.db.turn();
        assert_eq!(table.count(), u64::from(count));
        let mut verified = 0;
        for row in table.iter() {
            assert!((first..end).contains(&row.id));
            assert_eq!(row.page, row.id / 100);
            assert_eq!(row.body, body(row.id));
            verified += 1;
        }
        assert_eq!(verified, count);
        println!(
            "{mode} {first}..{end} applied {applied:?} {} verified {verified}",
            peak.lines().find(|l| l.starts_with("VmHWM:")).unwrap()
        );
    }
    db.disconnect().unwrap();
    thread.join().unwrap();
}
