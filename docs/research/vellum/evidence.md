# What evidence should survive an agent session?

**Save observations behind every status – who reported, when, what followed.** "Failed" alone can’t separate quota exhaustion, denied perm, partial refusal, tool crash. Extends [history capture](history.md#capture-and-storage); availability depends on provider/plugin/perms/policy (unexposed fields can’t replay).

## Evidence to capture first

Keep stable IDs/relationships in [observation record](history.md#what-one-observation-contains); supplement below; separate raw measurements/classification; use scoped opaque IDs where names/paths/accounts unneeded: **Quota stop** account assignment intervals/provider/model pool/window ID/measured value/unit/basis/limit/reset/explicit rejection code/retry deadline *(balances can’t reconstruct past windows/cause)*; **Account switch** routing decision/reason/account ref/prior attempt/failover outcome/next accepted request/timestamps *(sequential sessions≠handoff)*; **Persistent errors** layer/op/stable error code/normalized signature/tool ver/attempt+parent IDs/retry delay/eventual outcome *(text/count conflates repeated reports/independent failures)*; **Refusal/block/cancel/incomplete** actor/stage/scope/reason code/finish reason/partial result/related request/evidence type *(missing answer≠refusal)*; **Approval scope** request ID/action category/target ref/policy ver/decider/time/expiry/execution receipt *(approval≠execution; later policy can’t explain past decision)*; **Time breakdown** queued/dispatched/first token/tool start+end/perm wait/retry/completion/disconnect intervals *(wall time conflates provider delay/human wait)*; **Fix attribution** repo/base tree/patch or content digest/commit/test ID/env/exit status/regression or revert *(commit near green build=candidate only)*; **Repeated work** linked task/file IDs/tool ops/error fingerprint/accepted result/opt. searchable excerpts *(semantic match needs retained text/provenance features)*; **Model inputs** provider+model rev/settings/refs to files+tools+instructions+retrieved context/context size/compaction boundaries if exposed *(transcript can’t prove hidden instructions/private reasoning/exact replay)*; **Cost** token dimensions/cache R+W/cumulative vs incremental/billing route/price ver/currency/reported charge *(list prices can’t reconstruct invoices/subscription burn)*; **Leaked resources** host+boot ID/process start ID/VM or container ID/worktree/ports/artifacts/owner links/release receipts *(PIDs/ports/paths reuse)*; **Plugin impact** plugin ID/ver/event schema/config rev/enabled interval/capability changes/errors/health *(current plugin list can’t explain past behavior)*; **User visibility** opt. delivery/ack, notice ID/device/app ver/view/visibility interval *(server event≠read; no keystrokes/screenshots by default)*; **Completeness** collector ver/source cursor/gaps/redaction/truncation/sampling/offline intervals/schema failures/purge+repair markers *(zero rows=inactivity/broken collector)*.

## Quota history is a time series

`plugins/paseo-subscriptions/docs/usage.md` keeps ≤48 points/window, compresses unchanged readings, clears on reset, lacks agent-level cost – capture pre-reset. Separate per-window series (short, weekly, model pools, credits, overage, spend caps); store used vs remaining; separate provider limits/local ceilings; keep reset timestamp+uncertainty; link attempts to dispatch-time account assignment (UTC): `10:00` Acct A 96% used (5h)/51% weekly→simultaneous, neither proves exhaustion; `10:02` Attempt 7 HTTP 429 no bucket→throttled, window unknown; `10:03` refresh fails switching to B→A stale (never zero); `10:04` Attempt 8 on B completes, linked to 7→recovered post-switch (causality unproven); `11:00` new 5h window on A 2% used→new series (drop≠refunded usage). Enables burn rate, stale samples, blocked time, recoveries; don’t attribute account-wide deltas to 1 agent when other clients could share account.

## Record the actor behind a denial

1 decision record/stage; task outcome independent of single-op outcome: provider safety block (explicit cyber category)→`provider.request_blocked` (category, vocab ver, scope); assistant declines security part, finishes rest→`assistant.response_classified` (partial refusal=interpretation unless provider-labeled; evidence ref+classifier ver); user clicks Deny on tool perm→`permission.decided` (user declined); rule denies tool pre-exec→`policy.action_denied` (enforcing component+rule ref when available); shell access denied→`tool.completed` (OS error+exit status; never infer provider block); user cancel/disconnect/token-limit stop→`turn.interrupted` (known cause, partial-output flag, later completion).

hexu-ui exposes [protocol.rs](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs) perm requests, rate-limit notices, error classification. Text match<explicit provider code. Separate direct facts, rule labels, model classifications, user corrections; record unknown when absent; never reconstruct hidden reasoning/collect confidential policy text. Count distinct requests; disclose unclassifiable responses.

## An extension point for any plugin

`hexu-paseo/packages/server/src/server/plugins/runtime-subscription.ts` carries arbitrary events/closure without durable history; [protocol.rs](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs) desktop notifications are presentation events (replaceable, single-window, opt.). Versioned envelope:

```json
{
  "kind": "plugin.example-usage.window_sampled",
  "schema": 1,
  "producer": { "plugin": "example-usage", "version": "2.1.0" },
  "source": { "instance": "host-7/plugin-3", "generation": 4, "sequence": 815 },
  "observed_at": "2026-12-30T10:00:00Z",
  "subject": { "type": "account", "id": "acct-12" },
  "payload": {
    "window": "five_hour",
    "value": 96,
    "unit": "percent_used",
    "resets_at": "2026-12-30T11:00:00Z"
  }
}
```

Collector authenticates producers/sets security scope (payloads can’t self-grant visibility/impersonate); keep unvalidated fields out of shared indexes until adapter validates: (1) accept declared events/snapshots (what was observed at that moment)/counters/gauges/intervals/relations/artifact refs (label snapshot diffs inferred); (2) validate bounded schema/privacy class/retention, strip creds pre-persistent queue, unknown versions=restricted opaque under explicit policy else diagnostic+coverage gap (never execute archived code); (3) dedup `(instance,gen,source_id|seq)`, log restarts/gaps/late corrections (flag possible dups without stable key), isolate noisy plugins via per-plugin queues+byte limits; (4) promote approved fields into typed facts (VM lifecycle/cost, task reassign, Board replies, CI, tool latency, failover) keeping namespaces so plugins don’t overwrite; (5) backfill adapters via [versioned replay](history.md#adding-a-feature-after-six-months) (never replay into live commands/approvals/alerts). Use authenticated subs/read-only exports/opt-in producers (no historical interface and no collector at the time leaves gaps); uninstall revokes ingestion; archive retention/purge separate.

## What to keep when space is limited

Prioritize hard-to-reconstruct data: transitions, IDs, outcome codes, measurements, source versions, coverage. Compress unchanged gauges→`(first_time,last_time,count)`; keep resets, anomalies, extrema, uncertainty (minute averages hide brief outages). Text/patches/tool payloads/raw plugin output/artifacts=separate opt-ins; digests prove equality only; embeddings can’t reconstruct authoritative quotes. Every historical feature reports coverage/links to authorized supporting records.
