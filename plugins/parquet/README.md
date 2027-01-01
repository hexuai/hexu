# Parquet recorder

Records Paseo daemon events to local Parquet (DuckDB/Polars/pandas/Spark). TurboPaseo ships the plugin disabled. Install its writer separately.

> [!WARNING]
> Stores full conversations (prompts/answers/tool calls/outputs/paths/secrets) unencrypted indefinitely, readable only by daemon user.

## Enable recording

Use Paseo 0.23.2+ on Linux or macOS with Rust. From the repository root on the daemon host, install the writer and enable the [bundled plugin](../../docs/guides/daemon.md#bundled-plugins).

```sh
cargo install --locked --path plugins/parquet/writer --root ~/.local
paseo plugin enable paseo-parquet
paseo plugin ls paseo-parquet
```

For a standalone Paseo install, replace the enable command with `paseo plugin install "$PWD/plugins/parquet"`. Verify the plugin is running. The daemon uses `~/.local/bin/paseo-parquet` unless you set `PASEO_PARQUET_WRITER` to another executable. A missing absolute path stops startup before the plugin subscribes.

Run `paseo plugin disable paseo-parquet` to stop recording. Disabling or removing the plugin leaves existing files on disk.

## Read the files

`$PASEO_HOME/plugin-data/paseo-parquet/events-v2-<time>-<id>.parquet` (`~/.paseo` default). Rotates 1 min after first unflushed event, or at 50,000 events/64 MiB.
```sql
SELECT source,kind,count(*) FROM '~/.paseo/plugin-data/paseo-parquet/*.parquet' GROUP BY ALL ORDER BY 3 DESC;
-- Streamed messages (chunked answers):
SELECT observed_at,agent_id,payload->>'$.event.item.type' AS type,payload->>'$.event.item.text' AS text FROM '~/.paseo/plugin-data/paseo-parquet/*.parquet' WHERE source='timeline' AND kind='timeline' ORDER BY observed_at;
```
Columns: `event_id`(UUID), `observed_at`(recorder receipt time, UTC ms), `host_id`(daemon), `source`, `kind`, `agent_id`/`workspace_id`/`turn_id`(empty if none), `payload`(event JSON).

## What is recorded

- `hook`: workspace/worktree/agent create/archive/close, turns, permission answers, access changes.
- `session`: permission requests, attention, checkout/script/setup status, subagents, background work, provider lists, plugin notifications, usage, activity.
- `agents`/`workspaces`: every change. `timeline`: live messages/reasoning/tool calls/turns. `history`: latest message page for agents appearing mid-recording (may overlap `timeline`). `recorder`: `gap`(subscription failed)/`dropped`(count of lost events when writer is down/slow).

Defined in [index.server.ts](index.server.ts) (add new Paseo events there). Excluded: clipboard sync (passwords), changed daemon/plugin setting values (keys; only change logged), terminal output/file contents (not events), blocking/mutating hooks like `agent.create.before` (never delays agents), anything before install or while off.

## Failures

`queue-v2.sqlite` buffers until flushed (crash loses at most the last 0.5s plus anything still waiting for the writer; next start flushes). On writer exit, plugin restarts after 5s, buffering <=64 Mi chars.

## Record another backend

Run writer in target dir; pipe NDJSON on stdin: `{"eventId":"7efe3510-2059-47ef-adf4-5c76343fd45b","observedAt":1798683032392,"hostId":"my-host","source":"timeline","kind":"message","agentId":"a1","workspaceId":"","turnId":"","payload":"{\"text\":\"hello\"}"}`
`payload`=JSON string; `agentId`/`workspaceId`/`turnId` optional; unknown fields rejected; invalid lines skipped+logged to stderr without content. 1 writer/dir; close stdin to flush.

## Test

`cargo test --locked --manifest-path plugins/parquet/writer/Cargo.toml`; [tests/daemon.mts](tests/daemon.mts) (private daemon+fake agents+DuckDB; run cmd at top). Neither runs in CI.
