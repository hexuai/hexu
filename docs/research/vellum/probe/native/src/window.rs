use crate::{
    bindings::{DbConnection, TurnTableAccess},
    blocks, body,
};
use spacetimedb_sdk::{DbContext, SubscriptionHandle, Table};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

pub fn scan(db: &DbConnection, first: u32, end: u32, width: u32, packed: bool, start: Instant) {
    let timeout = Duration::from_secs(120);
    let mut bytes = 0u64;
    let mut pages = 0;
    for lo in (first..end).step_by(width as usize) {
        let hi = lo.saturating_add(width).min(end);
        let (ready, wait) = mpsc::channel();
        let failed = ready.clone();
        let sub = db
            .subscription_builder()
            .on_error(move |_, e| {
                let _ = failed.send(Err(e.to_string()));
            })
            .on_applied(move |_| {
                let _ = ready.send(Ok(()));
            })
            .subscribe(format!("SELECT * FROM turn WHERE id >= {lo} AND id < {hi}"));
        wait.recv_timeout(timeout).unwrap().unwrap();
        let table = db.db.turn();
        assert_eq!(table.count(), u64::from(hi - lo));
        for id in lo..hi {
            let row = table.id().find(&id).unwrap();
            assert_eq!((row.id, row.page), (id, id / 100));
            bytes += row.body.len() as u64;
            if packed {
                blocks::verify(id, &row.body);
            } else {
                assert_eq!(row.body, body(id));
            }
        }
        let (done, released) = mpsc::channel();
        sub.unsubscribe_then(Box::new(move |_| done.send(()).unwrap()))
            .unwrap();
        released.recv_timeout(timeout).unwrap();
        assert_eq!(table.count(), 0);
        pages += 1;
        if pages == 1 || pages % 50 == 0 {
            println!("through {hi} {:?}", start.elapsed());
        }
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    println!(
        "pages {pages} verified {} bytes {bytes} elapsed {:?} {}",
        (end - first) as u64 * if packed { blocks::ROWS as u64 } else { 1 },
        start.elapsed(),
        status.lines().find(|l| l.starts_with("VmHWM:")).unwrap()
    );
}
