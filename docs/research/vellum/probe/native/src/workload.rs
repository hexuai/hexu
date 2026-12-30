use crate::bindings::{DbConnection, TurnTableAccess, append};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use spacetimedb_sdk::{DbContext, SubscriptionHandle, Table};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

pub mod sqlite;

const WAIT: Duration = Duration::from_secs(180);
const CATALOG: u32 = 1_000_000;
const GRAPH: u32 = 2_000_000;
const USAGE: u32 = 3_000_000;
const LIVE: u32 = 4_000_000;
trait Fixture {
    fn insert_batch(&self, first: u32, bodies: Vec<String>);
    fn source_page(&self, key: u32) -> String;
}

impl Fixture for DbConnection {
    fn source_page(&self, key: u32) -> String {
        let h = subscribe(self, vec![format!("SELECT * FROM turn WHERE id = {key}")]);
        let row = self.db.turn().id().find(&key).unwrap();
        release(h);
        row.body
    }
    fn insert_batch(&self, first: u32, bodies: Vec<String>) {
        let (tx, rx) = mpsc::channel();
        self.reducers
            .append_then(first, bodies, move |_, r| tx.send(r).unwrap())
            .unwrap();
        rx.recv_timeout(WAIT).unwrap().unwrap().unwrap();
    }
}
fn reserve_pages(n: usize) -> usize {
    n.div_ceil(100)
}
fn scopes() -> Vec<usize> {
    let mut sizes = Vec::new();
    for line in std::fs::read_to_string("scopes.txt").unwrap().lines() {
        let (a, b) = line.split_once('|').unwrap();
        sizes.extend(std::iter::repeat_n(
            a.parse::<usize>().unwrap(),
            b.parse().unwrap(),
        ));
    }
    sizes
}
fn shape() -> Vec<(u8, usize)> {
    let mut rows = Vec::new();
    let mut kinds = Vec::new();
    let bins = std::fs::read_to_string("bins.txt").unwrap();
    for line in bins.lines() {
        let mut f = line.split('|');
        let kind = f.next().unwrap();
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
        let k = kinds.iter().position(|&v| v == kind).unwrap() as u8;
        let bin: u32 = f.next().unwrap().parse().unwrap();
        let n: usize = f.next().unwrap().parse().unwrap();
        let bytes: usize = f.next().unwrap().parse().unwrap();
        assert_eq!((bytes / n).ilog2(), bin);
        rows.extend((0..n).map(|i| (k, bytes / n + usize::from(i < bytes % n))));
    }
    let mut state = 587123u64;
    for i in (1..rows.len()).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        rows.swap(i, (state >> 16) as usize % (i + 1));
    }
    rows
}
fn batch(db: &impl Fixture, base: u32, n: usize, mut make: impl FnMut(usize) -> String) {
    for i in (0..n).step_by(100) {
        db.insert_batch(
            base + i as u32,
            (i..(i + 100).min(n)).map(&mut make).collect(),
        );
    }
}
fn seed(db: &impl Fixture, sizes: &[usize], first: u32, copies: u32) {
    let started = Instant::now();
    let rows = shape();
    let per = sizes.iter().sum::<usize>();
    assert!(rows.len() >= per);
    let mut lengths = Vec::new();
    for &n in sizes {
        for i in (0..n).step_by(100) {
            lengths.push((n - i).min(100));
        }
    }
    let mut codec = zstd::bulk::Compressor::new(1).unwrap();
    let mut raw = Vec::new();
    let mut encoded = 0;
    let mut bytes = 0u64;
    for copy in first..first + copies {
        let mut pos = 0;
        batch(db, copy * lengths.len() as u32, lengths.len(), |page| {
            raw.clear();
            for _ in 0..lengths[page] {
                let (kind, len) = rows[pos];
                let id = copy * per as u32 + pos as u32;
                pos += 1;
                raw.extend_from_slice(&(len as u32).to_le_bytes());
                let begin = raw.len();
                raw.extend_from_slice(format!(r#"{{"id":{id},"kind":{kind},"data":""#).as_bytes());
                raw.resize(begin + len - 2, b'a' + kind);
                raw.extend_from_slice(b"\"}");
                bytes += len as u64;
            }
            let data = STANDARD.encode(codec.compress(&raw).unwrap());
            encoded += data.len();
            data
        });
        assert_eq!(pos, per);
        println!(
            "copy {} pages {} logical bytes {} encoded {} {:?}",
            copy + 1,
            lengths.len(),
            bytes,
            encoded,
            started.elapsed()
        );
    }
    if first + copies == 10 {
        batch(db, CATALOG, 96580, |id| format!("{id:c<1716}"));
        batch(db, GRAPH, 11480, |id| format!("{id:g<1782}"));
        batch(db, USAGE, 10770, |page| {
            let mut data = Vec::new();
            for id in page * 100..((page + 1) * 100).min(1076940) {
                data.extend_from_slice(&(id as u32).to_le_bytes());
                data.extend_from_slice(&((id % 109930) as u32).to_le_bytes());
                data.extend_from_slice(&((id % 5496) as u32).to_le_bytes());
                data.extend_from_slice(&((id % 127) as u32).to_le_bytes());
            }
            STANDARD.encode(data)
        });
        println!("seed complete {:?}", started.elapsed());
    }
}
pub fn run(db: &DbConnection, is_seed: bool, first: u32, count: u32) {
    let sizes = scopes();
    if is_seed {
        seed(db, &sizes, first, count)
    } else {
        access(db, &sizes, first, count)
    }
}

fn subscribe(db: &DbConnection, queries: Vec<String>) -> crate::bindings::SubscriptionHandle {
    let (tx, rx) = mpsc::channel();
    let fail = tx.clone();
    let handle = db
        .subscription_builder()
        .on_error(move |_, e| {
            let _ = fail.send(Err(e.to_string()));
        })
        .on_applied(move |_| {
            let _ = tx.send(Ok(()));
        })
        .subscribe(queries);
    rx.recv_timeout(WAIT).unwrap().unwrap();
    handle
}
fn release(h: crate::bindings::SubscriptionHandle) {
    let (tx, rx) = mpsc::channel();
    h.unsubscribe_then(Box::new(move |_| tx.send(()).unwrap()))
        .unwrap();
    rx.recv_timeout(WAIT).unwrap();
}
fn stats(name: &str, mut t: Vec<f64>) {
    t.sort_by(f64::total_cmp);
    let q = |pct: usize| t[(t.len() * pct).div_ceil(100) - 1];
    println!(
        "{name} n={} p50={:.3} p95={:.3} max={:.3} ms",
        t.len(),
        q(50),
        q(95),
        q(100)
    );
}
fn ms(s: Instant) -> f64 {
    s.elapsed().as_secs_f64() * 1000.0
}

fn access(db: &DbConnection, sizes: &[usize], run: u32, offset: u32) {
    let loc = locations(sizes);
    if offset > 0 {
        enrich(db, &loc, offset as usize);
    }
    let table = db.db.turn();
    let mut decoder = zstd::bulk::Decompressor::new().unwrap();
    for (name, limit, skip) in [
        ("tail100", 100, 0),
        ("warm200", 200, 0),
        ("older100", 100, 100),
    ] {
        let mut times = vec![];
        let mut lat = vec![];
        let mut bytes = 0usize;
        for i in 0..50 {
            let (base, first, n) = loc[(i * 3571 + 179) % loc.len()];
            let base = base + offset as usize;
            let hi = n - skip;
            let lo = hi - limit;
            let keys = (lo / 100..=(hi - 1) / 100).map(|p| base + p);
            let queries = keys
                .clone()
                .map(|k| format!("SELECT * FROM turn WHERE id = {k}"))
                .collect();
            let start = Instant::now();
            let handle = subscribe(db, queries);
            lat.push(ms(start));
            let mut count = 0;
            for key in keys {
                let row = table.id().find(&(key as u32)).unwrap();
                let (read, size) =
                    decode_page(&mut decoder, &row.body, (key - base) * 100, first, lo..hi);
                count += read;
                bytes += size;
            }
            assert_eq!(count, limit);
            times.push(ms(start));
            release(handle);
            assert_eq!(table.count(), 0);
        }
        println!("{name} parsed={bytes}");
        stats("applied", lat);
        stats("decoded", times);
    }
    for (name, base, n) in [
        ("active", CATALOG, 2740u32),
        ("graph", GRAPH, 2000),
        ("usage", USAGE, 10770),
    ] {
        for indexed in [false, true] {
            let mut times = vec![];
            for _ in 0..5 {
                let start = Instant::now();
                let h = if indexed {
                    subscribe(
                        db,
                        (base / 100..(base + n).div_ceil(100))
                            .map(|p| format!("SELECT * FROM turn WHERE page = {p}"))
                            .collect(),
                    )
                } else {
                    subscribe(
                        db,
                        vec![format!(
                            "SELECT * FROM turn WHERE id >= {base} AND id < {}",
                            base + n
                        )],
                    )
                };
                assert_eq!(
                    table.count(),
                    if indexed && base == CATALOG {
                        2800
                    } else {
                        n as u64
                    }
                );
                let mut sum = 0u64;
                for key in base..base + n {
                    let item = table.id().find(&key).unwrap();
                    if base == USAGE {
                        let data = STANDARD.decode(item.body).unwrap();
                        let (rows, rest) = data.as_chunks::<16>();
                        assert!(rest.is_empty());
                        for r in rows {
                            sum += u32::from_le_bytes(r[12..16].try_into().unwrap()) as u64;
                        }
                    } else {
                        sum += item.body.len() as u64;
                    }
                }
                assert!(sum > 0);
                times.push(ms(start));
                release(h);
            }
            println!("bucket index {indexed}");
            stats(name, times);
        }
    }
    let (tx, rx) = mpsc::channel();
    table.on_insert(move |_, row| {
        let _ = tx.send((row.id, Instant::now()));
    });
    let key = LIVE + run * 100;
    let live = subscribe(
        db,
        vec![format!("SELECT * FROM turn WHERE page = {}", key / 100)],
    );
    assert_eq!(table.count(), 0);
    let mut times = vec![];
    for i in 0..100 {
        let payload = vec![format!("{i:t<4348}")];
        let start = Instant::now();
        db.insert_batch(key + i, payload);
        let (seen, at) = rx.recv_timeout(WAIT).unwrap();
        assert_eq!(seen, key + i);
        times.push((at - start).as_secs_f64() * 1000.);
    }
    stats("own confirmed append to callback", times);
    release(live);
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("{}", s.lines().find(|l| l.starts_with("VmHWM:")).unwrap());
}
// Copy the sampled tails into a separate key space with less compressible text.
fn enrich(db: &impl Fixture, loc: &[(usize, usize, usize)], offset: usize) {
    let mut state = 123456789u64;
    let mut seen = std::collections::BTreeSet::new();
    let mut total = 0;
    let mut compressed = 0;
    let mut plain = 0;
    for i in 0..50 {
        let (base, _, n) = loc[(i * 3571 + 179) % loc.len()];
        for k in base + (n - 200) / 100..=base + (n - 1) / 100 {
            if !seen.insert(k) {
                continue;
            }
            let raw = zstd::bulk::decompress(
                &STANDARD.decode(db.source_page(k as u32)).unwrap(),
                40_000_000,
            )
            .unwrap();
            let mut buf = Vec::new();
            let mut b = raw.as_slice();
            while !b.is_empty() {
                let len = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
                let mut v: serde_json::Value = serde_json::from_slice(&b[4..4 + len]).unwrap();
                let new_len = len * 122 / 100;
                let mut text = v["data"].as_str().unwrap().as_bytes().to_vec();
                text.resize(text.len() + new_len - len, b' ');
                for c in &mut text[..new_len * 38 / 100] {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                    *c = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
                        [(state >> 58) as usize];
                }
                v["data"] = String::from_utf8(text).unwrap().into();
                let json = serde_json::to_vec(&v).unwrap();
                assert_eq!(json.len(), new_len);
                buf.extend_from_slice(&(json.len() as u32).to_le_bytes());
                buf.extend_from_slice(&json);
                total += 1;
                plain += new_len;
                b = &b[4 + len..];
            }
            let data = zstd::bulk::compress(&buf, 1).unwrap();
            compressed += data.len();
            db.insert_batch((k + offset) as u32, vec![STANDARD.encode(data)]);
        }
    }
    println!(
        "calibrated pages {} rows {total} bytes {plain} compressed {compressed}",
        seen.len()
    );
}

fn locations(sizes: &[usize]) -> Vec<(usize, usize, usize)> {
    let mut loc = Vec::new();
    let (mut page, mut id) = (0, 0);
    for _ in 0..10 {
        for &n in sizes {
            if n >= 300 {
                loc.push((page, id, n));
            }
            page += reserve_pages(n);
            id += n;
        }
    }
    loc
}

fn decode_page(
    decoder: &mut zstd::bulk::Decompressor,
    body: &str,
    page_offset: usize,
    first: usize,
    range: std::ops::Range<usize>,
) -> (usize, usize) {
    let (mut count, mut bytes) = (0, 0);
    let compressed = STANDARD.decode(body).unwrap();
    let raw = decoder.decompress(&compressed, 40_000_000).unwrap();
    let mut b = raw.as_slice();
    let mut seq = page_offset;
    while !b.is_empty() {
        let len = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        if range.contains(&seq) {
            let v: serde_json::Value = serde_json::from_slice(&b[4..4 + len]).unwrap();
            assert_eq!(v["id"], first + seq);
            bytes += len;
            count += 1;
        }
        seq += 1;
        b = &b[4 + len..];
    }
    (count, bytes)
}
