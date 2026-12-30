use super::*;
use rusqlite::{Connection, params};
use std::os::unix::fs::OpenOptionsExt;

impl Fixture for Connection {
    fn insert_batch(&self, first: u32, bodies: Vec<String>) {
        let tx = self.unchecked_transaction().unwrap();
        {
            let mut insert = tx
                .prepare_cached("INSERT INTO turn VALUES (?1,?2,?3)")
                .unwrap();
            for (i, body) in bodies.into_iter().enumerate() {
                let id = first + i as u32;
                insert.execute(params![id, id / 100, body]).unwrap();
            }
        }
        tx.commit().unwrap();
    }
    fn source_page(&self, key: u32) -> String {
        self.prepare_cached("SELECT body FROM turn WHERE id=?1")
            .unwrap()
            .query_row([key], |r| r.get(0))
            .unwrap()
    }
}

pub fn run() {
    let path = "history-probe.db";
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
        CREATE TABLE turn(id INTEGER PRIMARY KEY,page INTEGER NOT NULL,body TEXT NOT NULL);
        CREATE INDEX by_page ON turn(page);",
    )
    .unwrap();
    println!("SQLite {}", rusqlite::version());
    let sizes = scopes();
    seed(&db, &sizes, 0, 10);
    let loc = locations(&sizes);
    enrich(&db, &loc, 500000);
    println!(
        "rows {}",
        db.query_row("SELECT count(*) FROM turn", [], |r| r.get::<_, i64>(0))
            .unwrap()
    );
    let mut decoder = zstd::bulk::Decompressor::new().unwrap();
    for (name, limit, skip) in [
        ("tail100", 100, 0),
        ("warm200", 200, 0),
        ("older100", 100, 100),
    ] {
        let mut times = vec![];
        let mut lat = vec![];
        let mut bytes = 0;
        for i in 0..50 {
            let (base, first, n) = loc[(i * 3571 + 179) % loc.len()];
            let hi = n - skip;
            let lo = hi - limit;
            let start = Instant::now();
            let tx = db.unchecked_transaction().unwrap();
            let pages: Vec<_> = (lo / 100..=(hi - 1) / 100)
                .map(|p| (p, db.source_page((500000 + base + p) as u32)))
                .collect();
            lat.push(ms(start));
            let mut count = 0;
            for (p, body) in pages {
                let (read, size) = decode_page(&mut decoder, &body, p * 100, first, lo..hi);
                count += read;
                bytes += size;
            }
            assert_eq!(count, limit);
            times.push(ms(start));
            tx.commit().unwrap();
        }
        println!("{name} parsed={bytes}");
        stats("read", lat);
        stats(name, times);
    }
    for (name, base, n) in [
        ("active", CATALOG, 2740),
        ("graph", GRAPH, 2000),
        ("usage", USAGE, 10770),
    ] {
        let mut times = vec![];
        for _ in 0..5 {
            let start = Instant::now();
            let mut stmt = db
                .prepare_cached("SELECT id,body FROM turn WHERE id>=?1 AND id<?2 ORDER BY id")
                .unwrap();
            let mut rows = stmt.query(params![base, base + n]).unwrap();
            let mut sum = 0u64;
            for key in base..base + n {
                let row = rows.next().unwrap().unwrap();
                assert_eq!(row.get::<_, u32>(0).unwrap(), key);
                let body: String = row.get(1).unwrap();
                if base == USAGE {
                    let data = STANDARD.decode(body).unwrap();
                    let (records, rest) = data.as_chunks::<16>();
                    assert!(rest.is_empty());
                    for r in records {
                        sum += u32::from_le_bytes(r[12..16].try_into().unwrap()) as u64;
                    }
                } else {
                    sum += body.len() as u64;
                }
            }
            assert!(rows.next().unwrap().is_none() && sum > 0);
            times.push(ms(start));
        }
        stats(name, times);
    }
    let mut times = vec![];
    for i in 0..100 {
        let payload = vec![format!("{i:t<4348}")];
        let start = Instant::now();
        db.insert_batch(LIVE + 100 + i, payload);
        times.push(ms(start));
    }
    stats("commit", times);
    println!(
        "{}",
        std::fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find(|l| l.starts_with("VmHWM:"))
            .unwrap()
    );
}
