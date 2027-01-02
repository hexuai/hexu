# Hive

Optional read-only Hive daemon plugin exposing workspace-scoped run projections over Manager's existing `spydrList` (`manager.hive.list`) RPC with legacy `spydr` identifier compatibility and zero scheduler authority.

![Hive read-only daemon projection overview](assets/overview.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `hive` (legacy identifier: `spydr`) |
| **Display name** | Hive |
| **Summary** | Optional read-only Hive daemon plugin providing workspace-scoped run projections over Manager `spydrList` without scheduler authority. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.23.2` |
| **Entrypoints** | `index.server.ts` (headless server-only) |
| **Authority** | Read-only projection (`readOnly: true`, `schedulerAuthority: false`) |

## Boundaries and non-goals

This plugin is a strictly read-only observation surface built as the first step of the shared Core Hive migration:

- **No scheduler authority:** It never starts, pauses, resumes, retries, approves, rejects, stops, or deletes runs, and never launches or cancels child agents.
- **No background loops or storage mutations:** It runs zero background timers, holds zero leases, and writes nothing to disk.
- **Caller-scoped fail-closed reads:** Every RPC executes through caller-scoped `context.paseo`, verifies caller-visible workspaces via `context.paseo.workspaces.list`, and omits out-of-scope runs, drafts, active selections, and fallback agents.

## Host compatibility

- **Hexu (`hexu-server` / `hexu-ui` / `hexu-cli`):** Runs headlessly on `hexu-server` (`>=0.23.2`). Queries Manager's `spydrList` (`manager.hive.list`) RPC via `context.paseo.invokePluginRpc`, trying plugin ID `"manager"` first and falling back to legacy `"paseo-manager"`. When **Settings -> Experimental -> Compiled plugins** is enabled in `hexu-ui`, Manager exposes `hive.runs.list` and `hive.runs.get` as read-only actions; `manager.summary` works headlessly without any desktop window.
- **Upstream Paseo (daemon `>=0.23.2`):** Loads via `paseo-plugin.json`. When inter-plugin `invokePluginRpc` or Manager is absent, all RPCs fail closed with `availability: "unavailable"` (and `manager.summary` returns `status: "unavailable"`, `dataAt: null`) without fabricating zero counts or empty healthy snapshots.

## Install and reload

From the `hexu` repository root:

- **Hexu CLI:**
  ```sh
  hexu plugin add "$PWD/plugins/hive" --enable
  # Linked local development checkout:
  hexu plugin add "$PWD/plugins/hive" --link --enable
  # Reload after server edits:
  hexu plugin reload hive
  ```
- **Upstream Paseo CLI:**
  ```sh
  paseo plugin install "$PWD/plugins/hive"
  # Reload after updates:
  paseo plugin reload hive
  ```

## RPC API

All RPCs are read-only and declare explicit least-privilege permissions.

| RPC method | Legacy alias | Permissions | Description |
| --- | --- | --- | --- |
| `hive.runs.list` | `spydr.runs.list` | `["daemon.manage"]` | List workspace-scoped, deduplicated Hive run projections with freshness diagnostics and recomputed `summary`. |
| `hive.runs.get` | `spydr.runs.get` | `["daemon.manage"]` | Inspect a single in-scope Hive run by `runId` (or legacy `spydrRunId`), `query`, or in-scope `activeRunId`. |
| `manager.summary` | None | `["daemon.manage"]` | Headless v1 Manager summary returning allowlisted counts, freshness, scope counters, and bounded run ID previews. |

### `hive.runs.list` / `spydr.runs.list` input

- `status` (`"all" | "active" | "awaiting_approval" | "paused" | "failed" | "closed"`, default `"all"`): Filter returned runs after scoping and deduplication.
- `workspaceId` (`string`, optional): Restrict projection to one caller-visible workspace ID.
- `workspace` (`string`, optional): Fuzzy name, label, branch, or directory match resolved strictly against caller-visible workspaces (ambiguous or missing matches fail closed).
- `hostId` (`string`, optional): Must match `server.host.id` or the call fails closed.
- `query` (`string`, optional): Filter in-scope runs by ID, title, description, workspace name, or task title.
- `includeTasks` (`boolean`, default `true`): Include deduplicated task trees per run.
- `limit` (`integer 1..50`, default `20`): Maximum number of runs returned.
- `staleAfterMs` (`integer 1000..86400000`, default `60000`): Age threshold for timestamp-based staleness detection.
- `allowStale` (`boolean`, default `true`): Set `false` to fail closed (`ok: false`, `runs: []`) when the projection is stale.

### `hive.runs.get` / `spydr.runs.get` input

Accepts `runId`, legacy `spydrRunId` (must match `runId` if both are set), or `query`, plus `workspaceId`, `workspace`, `hostId`, `includeTasks`, `staleAfterMs`, and `allowStale`.

### Projection guarantees

- **Unavailable handling:** Fails closed when `invokePluginRpc` is absent, Manager is missing, unreachable, times out, returns a malformed payload, reports `uiConnected: false`, or disables Hive. `manager.summary` returns `status: "unavailable"` with `dataAt: null` and a redacted static `reason`.
- **Staleness detection:** Marks projections `freshness: "stale"` when upstream flags `stale: true`, when upstream `snapshotAt`/`updatedAt`/`observedAt` age exceeds `staleAfterMs`, when a complete caller-scoped `agents.list` cross-check shows an active non-queued call referencing a closed, archived, or missing agent, or when a run reports inconsistent status and completion/call state.
- **Workspace and host scoping:** Re-filters all Manager responses against the caller's live `workspaces.list` allowlist, drops unscoped (`workspaceId: null`) and foreign-workspace runs, clears out-of-scope `activeRunId`, `selectedTaskId`, and `draft`, and recomputes `summary` strictly from in-scope runs.
- **Deduplication:** Deterministically deduplicates duplicate run IDs, duplicate task IDs, duplicate `childIds`, duplicate active calls, and duplicate or already-attached `fallbackAgents` (recognizing both `"hive "` and legacy `"spydr "` prefixes) before computing counts.
- **Redaction:** `manager.summary` emits only allowlisted IDs, counts, booleans, and statuses, omitting run titles, descriptions, prompts, filesystem paths, and raw error bodies.

## Limitations

- Requires a daemon exposing `invokePluginRpc` and a running `manager` (or legacy `paseo-manager`) plugin for full run trees; without them, projections fail closed as `unavailable` and only scoped fallback agents observed via `agents.list` are reported.
- Upstream Manager `manager.hive.list` caps responses at 50 runs and does not currently emit a snapshot timestamp on older Manager builds; in that case staleness falls back to explicit upstream flags, live agent cross-checks, and run state consistency checks.
- Provides no desktop UI surface or mutation controls; run execution remains owned by the existing Hive runner until later migration phases introduce a fenced daemon scheduler.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
