# Vellum research · shared agent history and UI state

**Keep SQLite on desktop read path.** Evaluate opt. SpacetimeDB service for cross-device decisions/workflows surviving hexu-ui close. Pre-cleanup history capture requires independent host collector with either DB.

## Experiments and measurements

Live delivery/shared-service threshold: [sync.md](sync.md); local SQLite vs new sub: [sqlite.md](probe/native/sqlite.md); 10× calibrated workload: [workload.md](probe/native/workload.md); single large snapshot: [1M-row Rust](probe/native/README.md)/[TS probe](probe/README.md); bounded reads/1B packed: [bounded.md](probe/native/bounded.md); cross-client UI decision: [deferral prototype](#workspace-deferral-prototype).

## Proposed architecture

Isolated servers, synthetic records; need integration/recovery tests: [spacetimedb.md](../spacetimedb.md) (companion vs SQLite-only); [history.md](history.md) (ingestion, correlations, backfill, recovery, UI); [evidence.md](evidence.md) (quotas, errors, refusals, plugins); [ui.md](ui.md) (views, Explorer, Spydr); [naming.md](naming.md) (candidates, collisions; Vellum=working dir).

## Workspace deferral prototype

Deferring workspace cleanup on 1 device hides it on another; both decide quiet/open/pinned locally. [module.ts](module.ts)+[check.ts](check.ts) passed twice on standalone [SpacetimeDB 2.19.0](https://github.com/clockworklabs/SpacetimeDB/releases/tag/v2.19.0) (Linux, Bun 1.4.5), synthetic IDs, no daemon changes/provider files/prod creds: A defers 1h→B (same identity) gets rev 1 via sub; B submits rev 0→reducer rejects stale; B retries rev 1 for 2h→A sees rev 2 (later deadline); other identity writes same host+workspace→sees own rev 1 only; fresh conn (A’s identity)→initial sub has rev 2 only. Server owns clock, write precondition, caller-filtered view over private table; clients sub `SELECT * FROM mine` (no custom broadcast/initial REST). Test polls SDK cache; prod UI should use callbacks.

## Connecting a native client

[Rust SDK](https://spacetimedb.com/docs/clients/rust/) bindings generated/inspected; proposed integration (not compiled into hexu-ui): (1) on opt-in, separate connection worker registers `mine()` insert/update/delete callbacks pre-sub, initial apply sends full replacement snapshot (drops stale local rows), tags messages with conn gen so old hosts can’t overwrite current state; (2) per-host confirmed rev/deadline map→UI event queue→update [navigate.rs](https://github.com/hexuai/hexu-ui/blob/main/src/navigate.rs) `sweep_later`/`sweep_version` for active host, invalidate pane, schedule repaint at nearest visible expiry (never query SDK in render loop); (3) click keeps confirmed row, updates list immediately, enqueues `defer_then(host,workspace,expected,seconds,callback)` – generated callback separates transport failure vs reducer rejection; client rolls back rejected pending edit only if current, reconciles snapshot after ambiguous disconnect pre-retry; (4) keep [session.rs](https://github.com/hexuai/hexu-ui/blob/main/src/session.rs) for offline boot, store sync revs separately (expired deadline stops hiding, server keeps rev – discarding both breaks next edit), never propagate deferral as archive command. [history.md](history.md#how-the-ui-reads-history) applies this to a host collector (not implemented/validated here).

## Reproduce locally

Empty temp dir, Linux x86-64 release binaries, from this dir. CLI creates disposable server-local login under temp `HOME` (losing token loses admin access).

```sh
lab=$(mktemp -d)
cp module.ts check.ts "$lab/"
cd "$lab"
export HOME="$lab"
curl -fsSL https://github.com/clockworklabs/SpacetimeDB/releases/download/v2.19.0/spacetime-x86_64-unknown-linux-gnu.tar.gz -o server.tgz
echo '11d3974a5c95ba54788fb905a82df3d3a210a55c9e5c7f6c6444c757007fcb77  server.tgz' | sha256sum -c - && tar xzf server.tgz
bun add --exact spacetimedb@2.19.0
bun build module.ts --target=browser --external 'spacetime:*' --outfile module.js
./spacetimedb-cli generate -j module.js -l typescript -o bindings -y
./spacetimedb-cli generate -j module.js -l rust -o rust -y
./spacetimedb-standalone start -l 127.0.0.1:19876 --data-dir "$PWD/data" \
  --jwt-pub-key-path "$PWD/pub.pem" --jwt-priv-key-path "$PWD/key.pem" \
  --non-interactive >log 2>&1 &
server=$!
```

Confirm `log` shows server listening on 19876 before publishing (stop if occupied):

```sh
./spacetimedb-cli publish -j module.js -s http://127.0.0.1:19876 -y vellum-lab
timeout 15 bun check.ts
kill -TERM "$server"
```

Expect `PASS live insert, stale rejection, update, identity isolation, fresh snapshot`. Generated bindings, credentials, and DB files stay in temp dir.

## Limits before deployment

Reuses 1 token in 1 process for 2 conns; prod needs per-device sign-ins→1 user, verified host access, revocation. Trusts client workspace IDs/retains all deferrals – bound view, prevent expiry cleanup revalidating stale writes, dedup pre-auto-retry. Next: native client vs unmodified upstream daemon with Vellum disconnected mid-edit (measure UI responsiveness+reconnect cost). Proves subscription behavior only (not crash durability, upstream interop, perf).
