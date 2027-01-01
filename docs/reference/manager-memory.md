# Manager memory backends

This reference defines the pluggable `MemoryBackend` contract used by [Manager](../../plugins/manager/README.md) ([memory.ts](../../plugins/manager/server/memory.ts)).

Manager's RPCs (`manager.memory.{remember,recall,list,forget}`), agent tools (`manager_memory_{remember,recall,list,forget}`), TPUI Memory tab, status metadata (`memoryCount`, `memoryRevision`, `memoryBackend`), and system-prompt summaries all route through the active `MemoryBackend`.

## Manager storage

The shared Hexu home defaults to `~/.hexu` on the daemon host. Set an absolute `HEXU_HOME` to relocate it. [Manager](../../plugins/manager/server/storage.ts) owns only `manager/paseo/<scope>/` below that root. The scope is the lowercase SHA-256 hex digest of the stable Paseo server ID. A different server ID selects a separate store. Keep one writer per ID and home.

- `state.json` holds the Manager binding and preferences. The built-in backend stores `memory.json` beside it. External memory stays with its provider.
- New agents use `workspace/`. Existing agents retain their working directory under `$PASEO_HOME/plugin-data/paseo-manager/manager/`.
- When the scope is absent, startup copies only the two JSON files from the old plugin data directory into a private staging directory, then renames it into place. A failed copy leaves the originals intact. An existing store wins even when empty.
- Legacy files remain a snapshot. Back up the current scope before rollback. An older plugin reads the old snapshot and misses later edits. Deleting the entire scope can reimport that snapshot.

Paseo still owns accounts, agent sessions, schedules, other plugin data and transcripts. Plugin summaries resolve the daemon home independently.

## Selecting a backend

`resolveMemoryBackend` selects the backend in this order:

1. Explicit `memory` instance passed to `contribute(server, { memory })` or `new ManagerStore(dataDir, { memory })`.
2. Explicit `backend` spec passed to `contribute(server, { memoryBackend })` or `resolveMemoryBackend`.
3. `PASEO_MANAGER_MEMORY_BACKEND` environment variable.
4. Default `"json"` (`JsonMemoryBackend`).

`buildManagerAgentTools` also accepts an optional `memory` override.

## Built-in `json` backend

`JsonMemoryBackend` (`id: "json"`) is the default backend:

- **Storage:** `<dataDir>/memory.json`, atomic `0600` writes, schema version `1` (rejects newer versions without overwriting), corruption quarantine for invalid JSON or mixed entries.
- **Capacity:** Up to 200 entries (`MAX_MEMORY_ENTRIES`); evicts the oldest `updatedAt` entries when full.
- **Retrieval:** Exact/substring key match, token match across key/tags/category/value, category filter, and tag filter via `scoreMemoryEntry`.
- **Rationale:** For <=200 curated preferences, workflow notes, and `open-requests`, local JSON with structured keys/tags gives sub-millisecond recall, zero external dependencies, offline operation, and no embedding/vector DB overhead. Use an alternative backend (such as SQLite FTS5, embeddings, or an external memory service) when storing thousands of long-form episodic memories where keyword/tag overlap is insufficient.

## `MemoryBackend` contract

Implement `MemoryBackend` ([memory.ts](../../plugins/manager/server/memory.ts)) for an in-process backend and register a factory with `MemoryBackendRegistry`:

| Member | Required | Behavior |
| --- | --- | --- |
| `id` | Yes | Stable backend identifier (reported in `manager.status` and context snapshots as `memoryBackend`). |
| `label` | Yes | Human-readable backend name. |
| `getRevision()` | Yes | Monotonic integer incremented on writes so TPUI detects updates. |
| `count()` | Yes | Returns total stored entry count. |
| `remember(input, now?)` | Yes | Creates or updates an entry by normalized key; returns `{ entry, totalCount, evictedKeys }`. |
| `recall(input)` | Yes | Searches by optional `query`, `category`, `tags`, `limit`; returns `{ matches: [{ entry, score }], totalCount }`. |
| `list(input?)` | Yes | Lists entries filtered by optional `category` and `limit`; returns `{ entries, totalCount }`. |
| `forget(key)` | Yes | Deletes by key; returns `{ removed, key, totalCount }`. |
| `buildSummary(limit?, options?)` | No | Custom system-prompt summary lines. When omitted, `buildMemorySummaryFromBackend` calls `list()` and formats entries with `formatMemorySummary` (pins `open-requests` up to 4000 chars, caps notes at 500 chars, total <=8000 chars). |
| `dispose()` | No | Cleanup hook invoked when Manager shuts down. |

## External plugin backend (`plugin:<pluginId>`)

Set `PASEO_MANAGER_MEMORY_BACKEND=plugin:<pluginId>` (with a valid plugin ID matching `^[a-z0-9][a-z0-9._-]{0,127}$`) to delegate memory to another Paseo plugin over `invokePluginRpc` via `PluginMemoryBackend`.

| RPC method | Required | Input | Expected output |
| --- | --- | --- | --- |
| `memory.remember` | Yes | `{ key, value, category?, tags?, source? }` | `{ entry, totalCount, evictedKeys?, revision? }` |
| `memory.recall` | Yes | `{ query?, category?, tags?, limit? }` | `{ matches: [{ entry, score }], totalCount }` |
| `memory.list` | Yes | `{ category?, limit? }` | `{ entries, totalCount }` |
| `memory.forget` | Yes | `{ key }` | `{ removed, key, totalCount, revision? }` |
| `memory.count` | No | `{}` | `{ totalCount, revision? }` (falls back to `memory.list({ limit: 1 })`) |
| `memory.summary` | No | `{ limit, maxTotalChars }` | `{ lines: string[] }` (falls back to `formatMemorySummary` over `memory.list`) |

Validation and limits:
- Every response is validated against the `MemoryEntry` Zod schema before returning.
- Each RPC runs with an `AbortController` timeout (`5000 ms` default, clamped to `200`–`30000 ms`).
- `PluginMemoryBackend` increments its local revision on `remember` and successful `forget`, and syncs upward when the plugin returns `revision`.
- Method names can be customized via `PluginMemoryBackendOptions.methods` when constructing `PluginMemoryBackend` directly.
