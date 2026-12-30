import assert from "node:assert/strict";
import { DbConnection } from "./bindings";

const clients: DbConnection[] = [];
function connect(token?: string) {
  return new Promise<{ db: DbConnection; token: string }>((resolve, reject) => {
    DbConnection.builder().withUri("ws://127.0.0.1:19876")
      .withDatabaseName("vellum-lab").withCompression("none").withToken(token)
      .onConnectError((_, error) => reject(error))
      .onConnect((db, _, issued) => {
        clients.push(db);
        db.subscriptionBuilder().onError(() => reject(new Error("Subscription failed")))
          .onApplied(() => resolve({ db, token: issued }))
          .subscribe("SELECT * FROM mine");
      }).build();
  });
}

const rows = (db: DbConnection) => [...db.db.mine.iter()];
async function waitFor(db: DbConnection, revision: number) {
  for (let i = 0; i < 200; i++) {
    if (rows(db)[0]?.revision === revision) return;
    await Bun.sleep(10);
  }
  assert.fail("Missing subscription update " + revision);
}

try {
  const a = await connect();
  const b = await connect(a.token);
  const other = await connect();
  const args = { host: "lab", workspace: "demo", expected: 0, seconds: 3600 };
  await a.db.reducers.defer(args);
  await waitFor(b.db, 1);
  const first = rows(b.db)[0];
  assert(first.until > BigInt(Math.floor(Date.now() / 1000)));
  await assert.rejects(b.db.reducers.defer(args), /Stale revision/);
  await b.db.reducers.defer({ ...args, expected: 1, seconds: 7200 });
  await waitFor(a.db, 2);
  assert(rows(a.db)[0].until > first.until);
  await other.db.reducers.defer(args);
  await waitFor(other.db, 1);
  assert.equal(rows(other.db).length, 1);
  const fresh = await connect(a.token);
  assert.deepEqual(rows(fresh.db).map(r => r.revision), [2]);
  console.log("PASS live insert, stale rejection, update, identity isolation, fresh snapshot");
} finally {
  for (const db of clients) db.disconnect();
}
