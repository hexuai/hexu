# What evidence should survive an agent session?

**Save the observations behind a status, including who reported them, when, and what happened next.** A final status of “failed” cannot tell a future investigator whether an account ran out of quota, a user denied permission, an agent declined one part of a request, or a tool crashed.

This proposed catalog extends the [history design](history.md#capture-and-storage). It describes the questions a collector could support. Availability varies by provider, plugin, permissions and capture policy. A field that was never exposed cannot be recovered by replay.

## Evidence to capture first

Keep stable IDs and relationships in the [common observation record](history.md#what-one-observation-contains). The following fields supplement that record. Preserve source measurements separately from any later classification. Use scoped opaque identifiers wherever names, paths or account details are unnecessary.

| Future question | Evidence to retain while available | What would otherwise be lost |
| --- | --- | --- |
| Which quota actually stopped a run? | Account assignment intervals, provider, model pool, quota window ID, measured value, unit, basis, limit, reset, explicit rejection code and retry deadline | Current balances cannot reconstruct earlier windows or prove the reason for a stop. |
| Did switching accounts help? | Routing decision, reason, selected account reference, prior attempt, failover outcome, next accepted request and timestamps | Two sequential sessions alone cannot establish a handoff. |
| Which errors are persistent? | Layer, operation, stable error code, normalized signature, tool version, attempt ID, parent attempt, retry delay and eventual outcome | Text or a count alone conflates repeated reports with independent failures. |
| Was a response refused, blocked, cancelled or incomplete? | Actor, stage, scope, reason code if supplied, finish reason, partial result, related request and evidence type | A missing answer does not imply a refusal. |
| What did an approval authorize? | Request ID, action category, target reference, policy version, decision maker, time, expiry and execution receipt | Approval does not prove execution. A later policy cannot explain a historical decision. |
| Where did the time go? | Queued, dispatched, first token, tool start/end, permission wait, retry, completion and disconnect intervals | Wall time cannot distinguish provider delay from waiting for a person. |
| Which change fixed a failure? | Repository, base tree, patch or content digest, resulting commit, test identity, environment, exit status and later regression or revert | A commit near a green build is only a possible explanation. |
| Did an agent repeat prior work? | Linked task, file identities, tool operations, error fingerprint, accepted result and optional searchable excerpts | Semantic similarity requires retained text or derived features with provenance. |
| What did the model see? | Provider and model revision, settings, references to supplied files, tools, instructions, retrieved context, context size and compaction boundaries when exposed | A transcript cannot establish hidden provider instructions, private reasoning or an exact model replay. |
| How much did it cost? | Token dimensions, cache reads/writes, cumulative versus incremental basis, billing route, price version, currency and reported charge | List-price estimates cannot reconstruct actual invoices or subscription consumption. |
| Which resources outlived their work? | Host and boot ID, process start identity, VM or container ID, worktree, allocated ports, artifacts, owner links and release receipts | A PID, port or path can be reused. |
| Which plugin changed behavior? | Plugin ID, version, event schema, configuration revision, enabled interval, capability changes, errors and health | A current plugin list cannot explain past behavior. |
| What did the user actually see? | Optional delivery/acknowledgment, notice ID, device, app version, view and visibility interval | A server event alone cannot establish that a user read it. Avoid recording keystrokes or screenshots by default. |
| Was the record complete? | Collector version, source cursor, gaps, redaction, truncation, sampling, offline intervals, schema failures, purge and repair markers | Zero observations could mean no activity or a broken collector. |

## Quota history is a time series

The existing subscription plugin (`plugins/paseo-subscriptions/docs/usage.md`) retains at most 48 points per window, compresses unchanged readings and clears history on reset. Its account ledger does not provide agent-level cost. A collector that first reads the plugin after a reset may already be too late.

Record observations before the reset. Keep per-window series separate for short and weekly limits, model pools, credits, overage and spend caps. Store used versus remaining explicitly. Distinguish provider limits from configured local ceilings. Preserve the source’s reset timestamp and uncertainty. Link each attempt to the account assignment in effect at dispatch.

| Time, UTC | Example observation | Supported conclusion |
| --- | --- | --- |
| 10:00 | Account A reports 96% used over five hours and 51% weekly | Two simultaneous readings. Neither proves exhaustion. |
| 10:02 | Attempt 7 receives HTTP 429 without a specific bucket | Throttling was reported. Which window caused it is unknown. |
| 10:03 | Refresh fails while the plugin switches to B | A’s last reading becomes stale. Never replace it with zero. |
| 10:04 | Attempt 8 on B completes and explicitly links to 7 | This retry recovered after a switch. The switch alone is not proven causal. |
| 11:00 | A new five-hour window on A reports 2% used | Start a new series. Do not count the percentage drop as refunded usage. |

A future view can show burn rate, stale samples, time blocked and successful recoveries. Avoid allocating an account-wide delta to one agent when other clients could use the same account.

## Record the actor behind a denial

Use a separate decision record for each stage. Keep the outcome of the overall task independent of the outcome of a single operation.

| Observation | Suggested event | Interpretation |
| --- | --- | --- |
| Provider returns a structured safety block with an explicit cyber category | `provider.request_blocked` | Preserve the provider’s category, vocabulary version and scope. |
| Assistant declines a security-related part of a request but completes another part | `assistant.response_classified` | Mark partial refusal as an interpretation unless the provider explicitly labels it. Keep the evidence reference and classifier version. |
| A user clicks Deny on a tool permission | `permission.decided` | The user declined that action. |
| A configured rule denies a tool call before execution | `policy.action_denied` | Record the enforcing component and rule reference when available. |
| A shell command returns access denied | `tool.completed` | Record OS error and exit status. Do not infer a provider policy block. |
| A user cancels, the connection drops or output ends at a token limit | `turn.interrupted` | Preserve the known cause, partial-output flag and any later completion. |

TPUI already exposes [permission requests, rate-limit notices and error classification](../../../native/tpui/src/protocol.rs). A text match is weaker evidence than an explicit provider code. Keep direct facts, rule-derived labels, model classifications and user corrections distinguishable. If a reason is unavailable, record unknown. Never reconstruct hidden reasoning or collect confidential policy text. A refusal report should count distinct requests and disclose unclassifiable responses.

## An extension point for any plugin

The daemon’s plugin subscription interface (`paseo/packages/server/src/server/plugins/runtime-subscription.ts`) can carry arbitrary events and signal closure. It does not establish a durable history for every plugin. A [desktop notification](../../../native/tpui/src/protocol.rs) is also a presentation event. A plugin may replace it, deliver it to one window or never emit one.

Support a versioned envelope around source-specific payloads. A proposed quota observation might look like this:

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

The collector authenticates the producer and supplies the security scope. Payloads cannot grant themselves visibility or impersonate another plugin. Keep arbitrary plugin fields outside shared indexes until a registered adapter validates them.

1. Accept declared events, snapshots, counters, gauges, intervals, relationships or references to artifacts. A snapshot states what was observed at that moment. Label a difference between snapshots as inferred.
2. Validate a bounded schema, privacy class and retention policy. Strip credentials before persistent queuing. Accept unknown versions as restricted opaque content only under an explicit policy, otherwise retain a diagnostic and coverage gap. Never run code embedded in archived events.
3. Deduplicate by producer instance, generation and stable source ID or sequence. Record restarts, gaps and late corrections. Without a stable key, report possible duplicates. Isolate high-volume producers with per-plugin queues and byte limits.
4. Promote approved fields into typed facts. Examples include VM lifecycle and cost, task reassignment, Board replies, CI results, tool latency and account failover. Keep the original namespace so two plugins can disagree without overwriting each other.
5. Backfill a new adapter from retained input using the [versioned replay procedure](history.md#adding-a-feature-after-six-months). Never turn replayed notifications into live commands, approvals or new desktop alerts.

A compatible collector can use supported authenticated subscriptions, read-only exports or an opt-in producer integration. A plugin with no historical interface and no collector at the time has a coverage gap. Uninstalling a plugin must revoke ingestion access. Apply the archive’s separate retention and purge policy to its historical records.

## What to keep when space is limited

Prioritize evidence by how hard it is to reconstruct. Start with transitions, IDs, outcome codes, measurements, source versions and coverage. Compress unchanged gauges with first/last sample times and sample count. Preserve resets, anomalies, extrema and uncertainty. A minute average cannot recover a brief outage.

Make text, patches, tool payloads, raw plugin output and artifacts separate opt-ins. Retaining a digest supports equality checks but cannot recover the content. Embeddings cannot reconstruct authoritative quotes. Every historical feature should report its evidence coverage and link back to authorized supporting records.
