# Parquet recorder

Records what a Paseo daemon reports in local Parquet files, which DuckDB, Polars, pandas and Spark can read. It is not bundled with TurboPaseo and records nothing until you install it.

> [!WARNING]
> The files hold whole conversations: prompts, answers, tool calls and their output, file paths and any secret that appears in them. They are not encrypted and never deleted. Only the user that runs the daemon can read them.

## Install

Needs Paseo 0.23.2 or later, Linux or macOS, and Rust. Run on the daemon host from the TurboPaseo checkout:

```sh
cargo install --locked --path plugins-optional/paseo-parquet/writer --root ~/.local
paseo plugin install "$PWD/plugins-optional/paseo-parquet"
```

The plugin starts `~/.local/bin/paseo-parquet`. Set `PASEO_PARQUET_WRITER` in the environment of the daemon to use another path.

Disable or remove the plugin to stop recording. The files stay.

## Read the files

Files are in `$PASEO_HOME/plugin-data/paseo-parquet` (`~/.paseo` by default) and named `events-v2-<time>-<id>.parquet`. A new one appears a minute after the first event that is not in a file yet, or earlier at 50,000 events or 64 MiB.

```sql
-- Events by kind
SELECT source, kind, count(*) FROM '~/.paseo/plugin-data/paseo-parquet/*.parquet' GROUP BY ALL ORDER BY 3 DESC;

-- What was said to and by each agent. Answers come in pieces, as they were streamed.
SELECT observed_at, agent_id, payload->>'$.event.item.type' AS type, payload->>'$.event.item.text' AS text
FROM '~/.paseo/plugin-data/paseo-parquet/*.parquet'
WHERE source = 'timeline' AND kind = 'timeline' ORDER BY observed_at;
```

| Column | Content |
| --- | --- |
| `event_id` | UUID of the row |
| `observed_at` | When the recorder got the event, in UTC with milliseconds |
| `host_id` | Daemon |
| `source` | Where the event came from, see below |
| `kind` | Type of the event |
| `agent_id`, `workspace_id`, `turn_id` | IDs named by the event, empty if it names none |
| `payload` | The whole event as JSON |

## What is recorded

| `source` | Events |
| --- | --- |
| `hook` | Workspaces, worktrees and agents created, archived or closed; turns; permission answers; access changes |
| `session` | Permission requests, attention, checkout, script and setup status, subagents, background work, provider lists, plugin notifications, usage and activity |
| `agents`, `workspaces` | Each change of an agent or workspace |
| `timeline` | Live messages, reasoning, tool calls and turns of each agent |
| `history` | The latest page of messages of an agent that appears while recording, since its first ones can come before the live subscription. Some can repeat `timeline` rows. |
| `recorder` | `gap`: a subscription failed. `dropped`: number of events lost because the writer was down or too slow. |

The lists are in [index.server.ts](index.server.ts). A new event type of Paseo has to be added there.

Not recorded:

- Clipboard sync, because a clipboard often holds passwords.
- The values of changed daemon and plugin settings, because they can hold keys. The row says only that they changed.
- Terminal output and the contents of files, which Paseo does not send as events.
- Hooks that can hold up or change an action, such as `agent.create.before`. The recorder never delays an agent.
- Anything from before the installation or while the plugin or daemon is off.

## Failures

The writer keeps events in `queue-v2.sqlite` until they are in a finished file, so a crash loses at most what arrived in the last half second or was still waiting for the writer. After a crash, the next start writes the rest. If the writer stops, the plugin starts it again after 5 seconds and holds up to 64 Mi characters meanwhile.

## Record another backend

The writer does not depend on Paseo. Start it in the folder for the files and give it one JSON object per line on standard input:

```json
{"eventId":"7efe3510-2059-47ef-adf4-5c76343fd45b","observedAt":1798683032392,"hostId":"my-host","source":"timeline","kind":"message","agentId":"a1","workspaceId":"","turnId":"","payload":"{\"text\":\"hello\"}"}
```

`payload` is a string that contains JSON. `agentId`, `workspaceId` and `turnId` are optional. Other fields are refused. An invalid line is skipped and reported on standard error without its content. Each folder takes one writer. Close standard input to finish the last file.

## Test

```sh
cargo test --locked --manifest-path plugins-optional/paseo-parquet/writer/Cargo.toml
```

[tests/daemon.mts](tests/daemon.mts) records a private daemon with fake agents and checks the files with DuckDB. Its first lines show how to run it. CI runs neither test.
