# Ten times the local history workload

This Rust experiment models how a desktop client switches agents, warms adjacent timelines, loads older turns and opens larger views. It uses the [same server module](../module.ts) as the scale probe. Both the writer and reader use the native Rust SDK in release mode with confirmed reads over loopback.

See the [matched SQLite comparison](sqlite.md) for local query timings on the same fixture.

## Results

**Use exact page lookups for conversation history.** The latest 100 events took 3.20 ms at the median including decoding. Larger views benefited from indexed buckets but remain too slow to place on the input path. Keep a local working set, refresh it on a worker and use incremental summaries for statistics.

### Calibrated local run

A Linux Ryzen 9 9950X workstation ran the standalone 2.19.0 server and release client. A read-only sample of 200 recent events from each of 50 local scopes held 37,264,207 JSON bytes. Zstandard level 1 compressed them in groups of 100 to 11,092,344 bytes (29.8%). Only the aggregate sizes left the calibration process.

The base fixture uses repetitive filler. To avoid benchmarking unrealistically small replies, the driver copied the 150 pages used by the interactive test to separate keys. It lengthened each event by about 22% and randomized part of the data field. Those 12,426 records including page boundaries compressed to 29.2% before Base64. The 10,000 selected warmup events held 37,178,644 bytes, within 0.3% of the local sample. JSON nesting and string escaping still differ.

| Timeline request, 50 samples each | Subscription applied p50 | Ready after JSON decoding p50 | Ready p95 |
| --- | ---: | ---: | ---: |
| Latest 100 | 1.65 ms | 3.20 ms | 8.64 ms |
| Warm 200 | 2.11 ms | 4.22 ms | 7.18 ms |
| Previous 100 | 2.13 ms | 3.63 ms | 11.76 ms |

The larger views compare one ID interval against a set of equality queries on the indexed 100-row bucket. Both consume the same requested IDs. The range ran first, so caching and order effects could influence results. Five samples per case are exploratory.

| View | ID range median | Indexed buckets median | Indexed maximum |
| --- | ---: | ---: | ---: |
| Active catalog | 311.95 ms | 42.26 ms | 50.58 ms |
| Recent graph | 280.35 ms | 23.67 ms | 36.47 ms |
| Usage scan and sum | 474.45 ms | 167.52 ms | 186.33 ms |

The 100 confirmed inserts reached the same client’s callback in 15.66 ms p50 and 32.06 ms p95. Peak RSS across the whole access process was 173.47 MiB. Server peak was 958.05 MiB. The base load took 74.67 seconds including generation. **Do not extrapolate physical storage from this run.** Only the interactive sample was calibrated. The base timeline compressed to 301,798,032 Base64 bytes for 66.95 GB of synthetic JSON. Real text has far more entropy.

### Initial VM run

On a four-vCPU Sortie VM the initial seed took 59.10 seconds. SQL counted 379,550 physical rows before the live test. With repetitive text, median decoded tail, warmup and older-page times were 2.16, 2.80 and 2.29 ms. The VM became unreachable before the calibrated run. The workstation results above use a fresh database and compare both query strategies on the same machine. Do not attribute differences across machines to compression alone.

## Measured source data

The local databases were opened read-only. The only history inputs transferred to the isolated VM were numeric length frequencies and per-event-type size buckets with counts and byte totals. The program generated new IDs and synthetic text. No message contents, paths, account identifiers or credentials were sent to the VM.

| Source | Local count | Simulated at 10× |
| --- | ---: | ---: |
| Paseo timeline scopes, including subagents | 6,318 | 63,180 |
| Active timeline records from scope lengths | 2,269,611 | 22,696,110 |
| Agent catalog records | 9,658 | 96,580 |
| Active catalog subset | 274 | 2,740 |
| TPUI saved graph agents | 1,148 | 11,480 |
| TPUI usage buckets | 107,694 | 1,076,940 |

The longest scope had 54,524 rows. Tool calls accounted for 1,485,646 rows and 6,460,006,532 of 6,695,234,368 JSON bytes in the type histogram. The live database gained a row between reads. The generator used the scope count and omitted the final shuffled event from each copy.

The model uses the size distribution of active `timeline_rows.row`. It excludes separate `timeline_text` fragments, inactive versions, attachments, search indexes and provider-only sessions. The Codex history store contained about 3.23 million items. Adding all of them would risk counting the same conversations twice. No 10× claim is made for every file on the machine.

## Workload design

[The fixture](src/workload.rs) shuffles kind and size pairs deterministically, preserving each power-of-two bucket’s count and byte total before the one-row adjustment. It repeats the scope-length distribution ten times with distinct event IDs. Event order within a session, ancestry, actual JSON structure and user-specific timing are not reproduced.

- Timeline pages contain up to 100 length-prefixed JSON events from one scope. Rust compresses each page with Zstandard level 1 and encodes it as Base64. The base population comprises 260,720 physical timeline pages and 66,952,314,740 logical JSON bytes.
- The catalog and graph use fixed-width synthetic records near their measured mean sizes. The active subset and recent graph slice occupy contiguous key ranges. Usage rows store four synthetic numeric fields each, grouped in 10,770 physical rows. These stand in for the [statistics scan](../../../../../native/tpui/src/statistics/store.rs) and [graph recall](../../../../../native/tpui/src/agent_graph/store.rs).
- The [TPUI cache](../../../../../native/tpui/src/timeline_cache.rs) uses a minimum 100-row tail and up to 200 rows for warmup. The reader selects 50 deterministic scopes with at least 300 events. It requests the last 100, then the last 200, then the previous 100. Each read uses exact page keys on one connection, checks decoded IDs and releases the subscription before the next request.
- For broader reads the driver compares a primary-key range with equality subscriptions on the indexed page column. The latter loads 2,800 catalog records and consumes 2,740 because the last bucket is partial. The graph reads 2,000 recent agents. The usage scan decodes and sums synthetic measurements.
- The live test adds 100 individual 4,348-byte rows sequentially to a subscribed bucket. It measures the writer’s own insert callback, independently of the historical pages. It does not measure cross-device delivery or streaming into a rendered window.

This approximates access patterns from the code. The test does not instrument the user's clicks. It excludes connection establishment, row painting, cache hits, true full-text search and concurrent provider activity.

## Reproduction

The [native setup](README.md#reproduction) supplies the compiled Rust programs and an empty loopback instance. Run the profile queries with the real home directory before switching to a disposable server home. Use a private working directory. Keep the generated profiles local. Do not upload conversations or run the fixture against a live database.

The original run read two histograms at different times. For a new run, take a single read transaction so both counts agree. The schema and baked-in catalog, graph and usage sizes in [workload.rs](src/workload.rs) match this checkout. A different dataset may require adjusting key ranges, counts and the deterministic sampling stride.

```sh
umask 077
sqlite3 -readonly "$HOME/.paseo/paseo.db" <<'SQL'
.bail on
.mode list
BEGIN;
.output scopes.txt
SELECT active_count, count(*) FROM timeline_scopes GROUP BY 1 ORDER BY 1;
.output bins.txt
SELECT item_type, CAST(log2(max(1, octet_length(row))) AS INTEGER),
       count(*), sum(octet_length(row))
FROM timeline_rows NOT INDEXED WHERE retired_by IS NULL
GROUP BY 1, 2 ORDER BY 1, 2;
.output stdout
COMMIT;
SQL
```

The optional [calibration reader](src/bin/calibrate.rs) consumes local hex rows on standard input. Keep the pipe intact so only totals reach the console. The fixture uses fixed calibration parameters from the measured workload. Sampling again does not automatically retune it.

```sh
sqlite3 -readonly "$HOME/.paseo/paseo.db" '
WITH sample AS MATERIALIZED (
  SELECT id FROM timeline_scopes WHERE active_count >= 300
  ORDER BY (id * 3571) % 11117 LIMIT 50
)
SELECT hex(r.row) FROM sample s JOIN timeline_rows r
ON r.rowid IN (
  SELECT rowid FROM timeline_rows
  WHERE scope_id = s.id AND retired_by IS NULL
  ORDER BY seq_start DESC LIMIT 200
) AND r.scope_id = s.id ORDER BY s.id, r.seq_start' |
  native/target/release/calibrate
```

After starting the test server and publishing the synthetic module, run from the directory containing both profiles. Set `PROBE_PORT` to the listener port if it differs from the default 19877.

```sh
probe=./native/target/release/history-probe
"$probe" seed 0 10
"$probe" access 1 500000
```

The first command writes ten copies. The second uses live batch ID 1 and writes calibrated copies of the sampled pages at an offset of 500,000. Offset zero reads the original pages. Use an empty test instance for a repeat because the IDs are fixed. Stop the disposable instance when finished.
