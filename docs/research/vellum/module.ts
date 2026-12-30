import { schema, table, t, SenderError } from "spacetimedb/server";

const deferral = table({ name: "deferral" }, {
  key: t.string().primaryKey(),
  owner: t.identity().index("btree"),
  revision: t.u32(),
  until: t.u64(),
});

const db = schema({ deferral });
export default db;

export const mine = db.view({ public: true }, t.array(deferral.rowType),
  ctx => [...ctx.db.deferral.owner.filter(ctx.sender)]);

export const defer = db.reducer({
  host: t.string(), workspace: t.string(), expected: t.u32(), seconds: t.u32(),
}, (ctx, { host, workspace, expected, seconds }) => {
  if (!host || !workspace || !seconds) throw new SenderError("Invalid deferral");
  const owner = ctx.sender;
  const key = JSON.stringify([owner.toHexString(), host, workspace]);
  const rows = ctx.db.deferral;
  const prior = rows.key.find(key);
  if ((prior?.revision ?? 0) !== expected) throw new SenderError("Stale revision");
  const until = ctx.timestamp.microsSinceUnixEpoch / 1_000_000n + BigInt(seconds);
  const next = { key, owner, until, revision: expected + 1 };
  if (prior) rows.key.update(next);
  else rows.insert(next);
});
