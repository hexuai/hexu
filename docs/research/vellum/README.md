# Vellum research · shared agent history and UI state

**Keep SQLite on the desktop read path.** Evaluate an optional SpacetimeDB service for decisions shared across devices and workflows that should continue when TPUI closes. Capturing history before provider cleanup requires an independent host collector with either database.

## Experiments and measurements

| Question | Evidence |
| --- | --- |
| What does live delivery cost, and when is a shared service worth it? | [Rust relay, reconnects and workflow ownership](sync.md) |
| What does a local SQLite read cost compared with a new subscription? | [Matched Rust comparison](probe/native/sqlite.md) |
| What happens at 10× the local workload? | [Calibrated timelines, catalog, graph, statistics and writes](probe/native/workload.md) |
| How expensive is a single large snapshot? | [Native Rust snapshots up to one million rows](probe/native/README.md) and the [initial TypeScript probe](probe/README.md) |
| How can a client limit memory? | [Bounded reads and the billion-record packed fixture](probe/native/bounded.md) |
| Can two clients share one UI decision? | [Workspace deferral prototype](#workspace-deferral-prototype) |

## Proposed architecture

The experiments use isolated servers and synthetic records. The following designs still need integration and recovery tests.

- [Server responsibilities and upstream compatibility](../spacetimedb.md) describes the optional companion and the SQLite-only alternative.
- [History and compaction](history.md) covers ingestion, correlations, retroactive analysis, archive recovery and UI loading.
- [Evidence catalog](evidence.md) identifies what to retain for quotas, errors, refusal attribution and plugin events.
- [UI feature map](ui.md) maps all desktop views and Explorer tabs to their owners and describes the Spydr coordinator.
- [Naming research](naming.md) records the independent brand candidates and collision checks. Vellum is the working directory name.

## Workspace deferral prototype

When a user puts off cleaning up a workspace on one device, another device can hide the same suggestion. Both clients still decide which workspaces are quiet, open or pinned.

The [module](module.ts) and [client check](check.ts) ran against a standalone [2.19.0 server](https://github.com/clockworklabs/SpacetimeDB/releases/tag/v2.19.0) on Linux with Bun 1.4.5. The check passed twice using synthetic IDs. No daemon changes, provider files or production credentials were involved.

| Operation | Observed result |
| --- | --- |
| A defers a workspace for one hour | B, connected with the same identity, receives revision 1 via subscription |
| B submits an edit based on revision 0 | The reducer rejects it as stale |
| B retries against revision 1 for two hours | A sees revision 2 with a later deadline |
| Another identity writes the same host and workspace | Its view contains only its own revision 1 |
| A fresh connection uses A’s identity | The initial subscription contains only revision 2 |

The server owns the clock, the write precondition and the caller-filtered view over a private table. Clients subscribe to `SELECT * FROM mine`. No custom broadcast handler or initial REST fetch is needed. The test polls the SDK’s in-memory cache for assertions. Production UI updates should use callbacks.

## Connecting a native client

The [Rust SDK](https://spacetimedb.com/docs/clients/rust/) supports generated bindings and a background connection. Rust bindings were generated and inspected. The following integration is proposed and has not been compiled into TPUI.

1. On opt-in, start a separate connection worker. Register `mine()` insert, update and delete callbacks before subscribing. On initial application, send a full replacement snapshot to remove stale local rows. Tag messages with the connection generation so callbacks from an old host cannot overwrite current state.
2. Keep a per-host map of confirmed revisions and deadlines. Feed changes through the existing UI event queue. Update [sweep_later and sweep_version](../../../native/tpui/src/navigate.rs) for the active host and invalidate the affected pane. Schedule a repaint at the nearest visible expiry. Never query the SDK from the rendering loop.
3. On a click, preserve the confirmed row, update the visible list immediately and enqueue `defer_then(host, workspace, expected, seconds, callback)`. The generated callback distinguishes transport failure from reducer rejection. Roll back a rejected pending edit only if it is still current. After an ambiguous disconnect, reconcile the snapshot before offering a retry.
4. Keep the existing [session state](../../../native/tpui/src/session.rs) for offline startup. Store sync revisions separately. An expired deadline stops hiding the workspace, but the server still remembers its revision. Discarding both together would cause the next edit to fail. Never propagate a deferral as an archive command.

The [history design](history.md#how-the-ui-reads-history) applies this subscription pattern to a separate host collector. This experiment does not implement or validate that retention path.

## Reproduce locally

Use an empty temporary directory and the Linux x86-64 release binaries. Run from this guide’s directory. The CLI creates a disposable server-local login under the temporary home. Losing its token loses administrative access to this test database.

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

Confirm that `log` shows the server listening on port 19876 before publishing. Stop if another process owns the port.

```sh
./spacetimedb-cli publish -j module.js -s http://127.0.0.1:19876 -y vellum-lab
timeout 15 bun check.ts
kill -TERM "$server"
```

Expect `PASS live insert, stale rejection, update, identity isolation, fresh snapshot`. Generated bindings, credentials and database files stay in the temporary directory.

## Limits before deployment

The lab reuses a token in one process to model two connections. A real deployment needs separate device sign-ins mapped to the same user, verified host access and revocation. The test trusts client-supplied workspace IDs and retains every deferral. Bound the view and design expiry cleanup that cannot make stale writes valid again. Add request deduplication before automatic retries.

The next useful test is a native client against an unmodified upstream daemon with Vellum disconnected mid-edit. Measure UI responsiveness and reconnect cost. This run establishes subscription behavior only. It does not establish crash durability, upstream interoperability or performance.
