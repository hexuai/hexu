import assert from "node:assert/strict";
import { DbConnection } from "./bindings";

const clients: DbConnection[] = [];
const now = () => performance.now();
function connect(query?: string) {
  return new Promise<DbConnection>((resolve, reject) => {
    DbConnection.builder().withUri("ws://127.0.0.1:19877")
      .withDatabaseName("vellum-probe").withCompression("none").withConfirmedReads(true)
      .onConnectError((_, error) => reject(error))
      .onConnect(db => {
        clients.push(db);
        if (!query) return resolve(db);
        db.subscriptionBuilder().onError(() => reject(new Error("Subscription failed")))
          .onApplied(() => resolve(db)).subscribe(query);
      }).build();
  });
}

try {
  const writer = await connect();
  const page = "SELECT * FROM turn WHERE page = 0";
  const viewer = await connect(page);
  const body = (id: number) => String(id).padEnd(1024, "x");
  let notify: (id: number) => void;
  viewer.db.turn.onInsert((_, row) => notify(row.id));
  const times: number[] = [];
  for (let first = 0; first < 100; first++) {
    const bodies = [body(first)];
    const delivered = new Promise<number>(resolve => {
      notify = id => { assert.equal(id, first); resolve(now()); };
    });
    const start = now();
    const [, end] = await Promise.all([writer.reducers.append({ first, bodies }), delivered]);
    if (first >= 10) times.push(end - start);
  }
  times.sort((a, b) => a - b);
  console.log("delivery ms p50/p95/p99", [0.5, 0.95, 0.99].map(p => times[Math.ceil(times.length * p) - 1]));
  const start = now();
  for (let first = 100; first < 10000; first += 100) {
    const bodies = Array.from({ length: 100 }, (_, i) => body(first + i));
    await writer.reducers.append({ first, bodies });
  }
  console.log("9900 rows ms", now() - start);
  assert.equal(viewer.db.turn.count(), 100n);
  viewer.disconnect();
  for (const expected of [100, 10000]) {
    const before = now();
    const db = await connect(expected === 100 ? page : "SELECT * FROM turn");
    console.log("connect through snapshot ms", expected, now() - before);
    assert.equal(db.db.turn.count(), BigInt(expected));
    for (const row of db.db.turn.iter()) assert.equal(row.body, body(row.id));
  }
} finally {
  for (const db of clients) if (db.isActive) db.disconnect();
}
