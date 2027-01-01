# Ten times the local history workload

Rust benchmark: agent switching, timeline warmup, backward paging, larger views ([module.ts](../module.ts)+Rust SDK, release, confirmed reads, loopback). See [sqlite.md](sqlite.md).

## Results

**Use exact page lookups for conversation history.** Latest 100: 3.20 ms p50 incl. decode. Indexed buckets sped larger views, still too slow for input path – keep local working set, worker refresh, incremental stats.

### Calibrated local run

Linux Ryzen 9 9950X, standalone 2.19.0+release client. Read-only sample (200 recent events×50 local scopes)=37,264,207 JSON B; Zstd level 1 (100-row groups)→11,092,344 B (29.8%); only totals left calibration. To avoid repetitive-filler skew, driver copied 150 interactive pages to separate keys, lengthening events ~22% and randomizing part of the data field: 12,426 records (incl. boundaries)→29.2% pre-Base64; 10,000 warmup events=37,178,644 B (within 0.3% of local sample; JSON nesting/escaping differ).

|Timeline request (50 samples each)|Sub p50|Decoded p50|Decoded p95|
|---|---:|---:|---:|
|Latest 100|1.65 ms|3.20 ms|8.64 ms|
|Warm 200|2.11 ms|4.22 ms|7.18 ms|
|Previous 100|2.13 ms|3.63 ms|11.76 ms|

Larger views: 1 ID range vs indexed 100-row bucket equality subs (same IDs; range ran first – order/cache effects possible; 5 samples, exploratory):

|View|Range p50|Buckets p50|Buckets max|
|---|---:|---:|---:|
|Active catalog|311.95 ms|42.26 ms|50.58 ms|
|Recent graph|280.35 ms|23.67 ms|36.47 ms|
|Usage scan/sum|474.45 ms|167.52 ms|186.33 ms|

100 confirmed inserts→writer callback: 15.66/32.06 ms (p50/p95). Peak RSS: 173.47 MiB (access), 958.05 MiB (server). Base load: 74.67 s incl. gen. **Don’t extrapolate disk size:** only interactive sample calibrated; base compressed 66.95 GB synthetic JSON→301,798,032 Base64 B (real text has higher entropy).

### Initial VM run

4-vCPU Sortie VM: seed 59.10 s, SQL counted 379,550 physical rows pre-live; repetitive-text decoded p50s: 2.16/2.80/2.29 ms (tail/warm/older). VM unreachable pre-calibration; workstation run uses fresh DB comparing both strategies on 1 machine (don’t attribute cross-machine diffs to compression alone).

## Measured source data

Read-only local DBs; only numeric length frequencies/per-type size buckets (counts+bytes) sent to VM (no text/paths/accounts/creds).

|Source|Local|10×|
|---|---:|---:|
|Paseo timeline scopes (incl. subagents)|6,318|63,180|
|Active timeline records (scope lengths)|2,269,611|22,696,110|
|Agent catalog|9,658|96,580|
|Active catalog subset|274|2,740|
|hexu-ui saved graph agents|1,148|11,480|
|hexu-ui usage buckets|107,694|1,076,940|

Max scope: 54,524 rows; tool calls: 1,485,646 rows, 6,460,006,532/6,695,234,368 JSON B in type histogram. Live DB gained 1 row between reads; generator used scope count, dropped last shuffled event/copy. Models active `timeline_rows.row` only (excl. `timeline_text`, inactive versions, attachments, search indexes, provider-only sessions; Codex ~3.23M items excluded to avoid double-counting; no 10× claim for all files).

## Workload design

[workload.rs](src/workload.rs) deterministically shuffles `(kind,size)` (preserving power-of-two counts/bytes pre-1-row trim), repeats scope lengths 10× with distinct IDs (omits session order, ancestry, real JSON structure, user timing): **Timeline** pages hold ≤100 length-prefixed JSON events from 1 scope, Zstd level 1+Base64 (base=260,720 pages, 66,952,314,740 logical JSON B); **Catalog/graph/usage** fixed-width rows near measured means (contiguous keys for active catalog/recent graph), 4 numeric fields/usage row across 10,770 physical rows modeling [store.rs](https://github.com/hexuai/hexu-ui/blob/main/src/statistics/store.rs)/[store.rs](https://github.com/hexuai/hexu-ui/blob/main/src/agent_graph/store.rs); **Interactive** mirrors [timeline_cache.rs](https://github.com/hexuai/hexu-ui/blob/main/src/timeline_cache.rs) (100-row min tail, ≤200 warmup) – 50 deterministic scopes (≥300 events), last 100/last 200/prev 100 via exact page keys (1 conn, verify IDs, unsub between); **Broader** PK range vs indexed-page equality subs (catalog loads 2,800/consumes 2,740 – partial last bucket; graph 2,000 recent; usage decodes/sums); **Live** 100 seq 4,348 B rows to subscribed bucket, writer’s own insert callback (not cross-device/UI streaming). Approximates code patterns (uninstrumented clicks); excludes connect, paint, cache hits, FTS, concurrent providers.

## Reproduction

Binaries+empty server from [setup](README.md#reproduction). Run profile queries against real `HOME` in private dir pre-switch to disposable `HOME` (keep local; never upload conversations/target live DB); use 1 read tx so counts agree (original read the two histograms at different times). Schema/baked sizes in [workload.rs](src/workload.rs) match checkout; other datasets may need range/count/stride edits.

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

Opt. [calibrate.rs](src/bin/calibrate.rs) reads hex rows on stdin (keep pipe intact so only totals print; fixed params – resamples don’t auto-retune):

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

Start server, publish module, run from profiles dir (`PROBE_PORT` default 19877):

```sh
probe=./native/target/release/history-probe
"$probe" seed 0 10
"$probe" access 1 500000
```

`seed 0 10` writes 10 copies; `access 1 500000` uses live batch 1, writes calibrated pages at offset 500,000 (0=original). Empty instance/repeat (fixed IDs); stop server afterward.
