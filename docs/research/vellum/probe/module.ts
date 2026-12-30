import { schema, table, t, SenderError } from "spacetimedb/server";

// Public synthetic rows for an isolated loopback test only.
const turn = table({ name: "turn", public: true }, {
  id: t.u32().primaryKey(),
  page: t.u32().index("btree"),
  body: t.string(),
});
const db = schema({ turn });
export default db;

export const append = db.reducer({ first: t.u32(), bodies: t.array(t.string()) },
  (ctx, { first, bodies }) => {
    if (bodies.length > 100) throw new SenderError("Batch too large");
    bodies.forEach((body, offset) => {
      const id = first + offset;
      ctx.db.turn.insert({ id, page: Math.floor(id / 100), body });
    });
  });
