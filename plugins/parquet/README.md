# Parquet recorder

Records all agent, workspace and session events, conversations included, in local Parquet files (readable by DuckDB, Polars, pandas, Spark, and other Parquet tools). Bundled with Hexu and disabled by default.

> [!WARNING]
> Stores full conversations (prompts, answers, tool calls, outputs, paths, and secrets) unencrypted indefinitely, readable only by the daemon OS user.

![A DuckDB query in chat showing 344 recorded events grouped by source](assets/screenshot-events.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `parquet` |
| **Display name** | Parquet recorder |
| **Summary** | Records all agent, workspace and session events, conversations included, in local Parquet files. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.23.2` |
| **Entrypoints** | `index.server.ts` (headless server-only), Rust writer `writer/` |

## Host compatibility

- **Hexu (`hexu-server` / `hexu-cli` / `hexu-ui`):** Bundled with Hexu, disabled by default. `hexu-server` 1.0.4+ ships the native `hexu-parquet` writer automatically (`HEXU_PARQUET_WRITER`); older `hexu-server` releases need Rust on the daemon host to build `writer/`. No client UI compilation is needed.
- **Upstream Paseo (desktop / mobile / web / daemon `>=0.23.2`):** Compatible with stock Paseo daemons via `paseo-plugin.json` once the Rust writer binary is built and installed on the daemon host (`cargo install --locked --path plugins/parquet/writer --root ~/.local`, or point `PASEO_PARQUET_WRITER` / `HEXU_PARQUET_WRITER` at the built binary). No Paseo desktop/mobile/web UI screen is shipped.

## Install and reload

- **Hexu (`hexu-server` 1.0.4+):** Enable the bundled plugin:
  ```sh
  hexud plugin enable parquet
  ```
  From a `hexu` repository checkout (or to reload after server edits):
  ```sh
  hexu plugin add "$PWD/plugins/parquet" --enable
  hexu plugin reload parquet
  ```
- **Upstream Paseo (`>=0.23.2`) and older `hexu-server` releases:** Build the Rust writer on the daemon host from the `hexu` repository root, then install and enable:
  ```sh
  cargo install --locked --path plugins/parquet/writer --root ~/.local
  paseo plugin install "$PWD/plugins/parquet"
  # Reload after updates:
  paseo plugin reload parquet
  ```

Writer lookup order: daemon environment variable `HEXU_PARQUET_WRITER` (set by `hexu-server` unless you set it or `PASEO_PARQUET_WRITER`), then `PASEO_PARQUET_WRITER`, `~/.local/bin/hexu-parquet`, `~/.local/bin/paseo-parquet`. Disabling or removing the plugin stops recording; existing Parquet files stay on disk.

## Manager integration

- **`managerSummary` (`parquet`):** Registered via the read-only `manager.summary` RPC and available headlessly through `manager_plugin_summaries`. Reports Parquet recorder writer availability, buffer/queue stats, active subscriptions, and local Parquet file counts.
- **`managerActions`:** None declared in `paseo-plugin.json`. Recording is controlled by enabling or disabling the plugin.

## Read the files

Files are written to `$PASEO_HOME/plugin-data/parquet/events-v2-<time>-<id>.parquet` (`~/.paseo` by default). Files rotate 1 minute after the first unflushed event, or at 50,000 events / 64 MiB.

```sql
SELECT source,kind,count(*) FROM '~/.paseo/plugin-data/parquet/*.parquet' GROUP BY ALL ORDER BY 3 DESC;
-- Streamed messages (chunked answers):
SELECT observed_at,agent_id,payload->>'$.event.item.type' AS type,payload->>'$.event.item.text' AS text FROM '~/.paseo/plugin-data/parquet/*.parquet' WHERE source='timeline' AND kind='timeline' ORDER BY observed_at;
```

Columns: `event_id` (UUID), `observed_at` (recorder receipt time, UTC ms), `host_id` (daemon), `source`, `kind`, `agent_id` / `workspace_id` / `turn_id` (empty if none), `payload` (event JSON).

## What is recorded

- `hook`: workspace/worktree/agent create/archive/close, turns, permission answers, access changes.
- `session`: permission requests, attention, checkout/script/setup status, subagents, background work, provider lists, plugin notifications, usage, activity.
- `agents` / `workspaces`: every change. `timeline`: live messages/reasoning/tool calls/turns. `history`: latest message page for agents appearing mid-recording (may overlap `timeline`). `recorder`: `gap` (subscription failed) / `dropped` (count of lost events when writer is down/slow).

Defined in [index.server.ts](index.server.ts) (add new backend events there).

## Permissions and safety

- **Permissions:** `manager.summary` requires `["daemon.manage"]`.
- **Sensitive data retention:** Recorded Parquet files contain full conversation contents unencrypted under `$PASEO_HOME/plugin-data/parquet/`. Protect host disk permissions and backups accordingly, and delete old files manually if retention limits apply.
- **Explicit exclusions:** Excludes clipboard sync (passwords), changed daemon/plugin setting values (keys; only the fact of the change is logged), terminal output and file contents (not events), blocking/mutating hooks like `agent.create.before` (never delays agents), and anything before install or while disabled.

## Failures

`queue-v2.sqlite` buffers until flushed (a crash loses at most the last 0.5 s plus anything still waiting for the writer; the next start flushes). On writer exit, the plugin restarts it after 5 s, buffering up to 64 Mi chars.

## Record another backend

Run the writer in a target directory and pipe NDJSON on stdin:

```json
{"eventId":"7efe3510-2059-47ef-adf4-5c76343fd45b","observedAt":1798683032392,"hostId":"my-host","source":"timeline","kind":"message","agentId":"a1","workspaceId":"","turnId":"","payload":"{\"text\":\"hello\"}"}
```

`payload` is a JSON string; `agentId`/`workspaceId`/`turnId` are optional; unknown fields are rejected; invalid lines are skipped and logged to stderr without content. Run one writer per directory and close stdin to flush.

## Test

`cargo test --locked --manifest-path plugins/parquet/writer/Cargo.toml`; [tests/daemon.mts](tests/daemon.mts) (private daemon + fake agents + DuckDB; run command at top). Neither runs in CI.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
