#[path = "../bindings/mod.rs"]
mod bindings;
use bindings::{DbConnection, TurnTableAccess, append};
use spacetimedb_sdk::{Compression, DbContext, Table};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::OpenOptionsExt,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
type Cache = BTreeMap<u32, String>;
type Signal = mpsc::Sender<(u32, Instant)>;
fn body(id: u32) -> String {
    format!("{id:0>1024}")
}
fn check(c: Cache, base: u32, n: u32) {
    assert_eq!(c, (base..base + n).map(|i| (i, body(i))).collect());
}
fn connect() -> (DbConnection, thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let db = DbConnection::builder()
        .with_uri("ws://127.0.0.1:19880")
        .with_database_name("vellum-probe")
        .with_confirmed_reads(true)
        .with_compression(Compression::None)
        .on_connect(move |_, _, _| tx.send(()).unwrap())
        .build()
        .unwrap();
    let t = db.run_threaded();
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    (db, t)
}
fn sockets() -> (TcpStream, TcpStream) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let b = l.accept().unwrap().0;
    for s in [&a, &b] {
        s.set_nodelay(true).unwrap();
    }
    (a, b)
}
fn send(s: &mut TcpStream, i: u32, b: &str) {
    let mut buf = [0; 1028];
    buf[..4].copy_from_slice(&i.to_le_bytes());
    buf[4..].copy_from_slice(b.as_bytes());
    s.write_all(&buf).unwrap();
}
fn read(s: &mut TcpStream) -> (u32, String) {
    let mut buf = [0; 1028];
    s.read_exact(&mut buf).unwrap();
    (
        u32::from_le_bytes(buf[..4].try_into().unwrap()),
        String::from_utf8(buf[4..].to_vec()).unwrap(),
    )
}
type Close = Box<dyn FnOnce() -> Cache>;
fn view(
    sql: Option<&rusqlite::Connection>,
    peers: &mut Vec<TcpStream>,
    base: u32,
    n: u32,
    tx: Signal,
) -> Close {
    let start = Instant::now();
    let close: Close = if let Some(db) = sql {
        let (mut client, mut server) = sockets();
        client.write_all(&(base / 100).to_le_bytes()).unwrap();
        let mut p = [0; 4];
        server.read_exact(&mut p).unwrap();
        let mut stmt = db.prepare("SELECT id,body FROM turn WHERE page=?").unwrap();
        let mut c = Cache::new();
        for row in stmt
            .query_map([u32::from_le_bytes(p)], |r| {
                Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?))
            })
            .unwrap()
        {
            let (i, b) = row.unwrap();
            send(&mut server, i, &b);
        }
        send(&mut server, u32::MAX, &body(0));
        loop {
            let (i, b) = read(&mut client);
            if i == u32::MAX {
                break;
            }
            c.insert(i, b);
        }
        peers.push(server);
        let t = thread::spawn(move || {
            while client.peek(&mut [0]).unwrap() > 0 {
                let (i, b) = read(&mut client);
                c.insert(i, b);
                tx.send((i, Instant::now())).unwrap();
            }
            c
        });
        Box::new(move || t.join().unwrap())
    } else {
        let (db, t) = connect();
        let (ready, wait) = mpsc::channel();
        db.subscription_builder()
            .on_applied(move |_| ready.send(()).unwrap())
            .subscribe(format!("SELECT * FROM turn WHERE page = {}", base / 100));
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
        db.db
            .turn()
            .on_insert(move |_, row| tx.send((row.id, Instant::now())).unwrap());
        Box::new(move || {
            let c = db.db.turn().iter().map(|r| (r.id, r.body)).collect();
            db.disconnect().unwrap();
            t.join().unwrap();
            c
        })
    };
    println!("snapshot {n} {}us", start.elapsed().as_micros());
    close
}
fn main() {
    let mode = std::env::args()
        .nth(1)
        .expect("sqlite, memory or spacetime");
    assert!(matches!(mode.as_str(), "sqlite" | "memory" | "spacetime"));
    let local = mode != "spacetime";
    let sql = local.then(|| {
        let db = if mode == "memory" {
            rusqlite::Connection::open_in_memory().unwrap()
        } else {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open("relay.db")
                .unwrap();
            rusqlite::Connection::open("relay.db").unwrap()
        };
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE turn(id INTEGER PRIMARY KEY,page INTEGER,body TEXT);
            CREATE INDEX by_page ON turn(page)",
        )
        .unwrap();
        db
    });
    let writer = (!local).then(connect);
    let (mut a, mut b) = sockets();
    for count in [1, 4] {
        let base = count * 100;
        let (tx, rx) = mpsc::channel();
        let mut peers = vec![];
        let mut views = vec![];
        let mut samples = vec![];
        for i in base..base + 100 {
            if i == base + 20 {
                for _ in 0..count {
                    views.push(view(sql.as_ref(), &mut peers, base, 20, tx.clone()));
                }
            }
            if i == base + 90 {
                peers.clear();
                for close in views.drain(..) {
                    check(close(), base, 90);
                }
            }
            let payload = body(i);
            let start = Instant::now();
            if let Some(db) = &sql {
                send(&mut a, i, &payload);
                let (id, data) = read(&mut b);
                db.execute(
                    "INSERT INTO turn VALUES(?,?,?)",
                    rusqlite::params![id, id / 100, data],
                )
                .unwrap();
                for p in &mut peers {
                    send(p, id, &data);
                }
                b.write_all(&[1]).unwrap();
                a.read_exact(&mut [0]).unwrap();
            } else {
                let (ack, result) = mpsc::channel();
                writer
                    .as_ref()
                    .unwrap()
                    .0
                    .reducers
                    .append_then(i, vec![payload], move |_, r| ack.send(r).unwrap())
                    .unwrap();
                result
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap()
                    .unwrap()
                    .unwrap();
            }
            if !views.is_empty() {
                let last = views
                    .iter()
                    .map(|_| {
                        let (id, time) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
                        assert_eq!(id, i);
                        time
                    })
                    .max()
                    .unwrap();
                samples.push((last - start).as_micros());
            }
        }
        let close = view(sql.as_ref(), &mut peers, base, 100, tx.clone());
        peers.clear();
        check(close(), base, 100);
        samples.sort();
        println!(
            "{count} viewers p50={} p95={} max={} us",
            samples[34], samples[66], samples[69]
        );
    }
    if let Some((db, t)) = writer {
        db.disconnect().unwrap();
        t.join().unwrap();
    }
}
