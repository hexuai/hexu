# Vellum history, compaction and the UI

**Capture agent activity once on each host. Keep a durable record of what happened and build replaceable summaries for each screen.** When a provider shortens its working context, a user should still be able to expand the earlier turns that Vellum captured. A new analysis should also be able to revisit those turns without reopening the original session folder.

This is a proposed design. The [speed probe](probe/README.md) measures a narrow part of the data path. The [deferral experiment](README.md) tests shared UI state. Neither implements the archive.

[Capture](#capture-and-storage) · [Correlations](#what-can-be-derived) · [Compaction](#how-compaction-works) · [UI](#how-the-ui-reads-history) · [Backfill](#adding-a-feature-after-six-months)

## Capture and storage

A collector runs independently of the UI. It can index provider-native sessions without Paseo. Connecting to an unmodified Paseo daemon adds workspace membership, agent lifecycle and command outcomes where exposed. The [retention contract](../spacetimedb.md#a-retention-contract-independent-of-the-engine) defines identity, source precedence, replay, purge and default privacy.

```mermaid
flowchart LR
    P[Provider files] --> C[Host collector]
    D[Paseo events] --> C
    G[Optional Git and host observations] --> C
    C --> Q[Private durable queue]
    Q --> B[Compressed content archive]
    Q --> I[Ingestion reducer]
    I --> F[Private fact tables]
    F --> R[Derived tables and views]
    B --> W[Authorized analysis worker]
    F --> W
    W --> R
    R --> U[Client subscriptions]
    U --> T[TPUI local state]
    B -->|Authorized detail fetch| T
    D -->|Live commands and streams| T
```

Start with the [existing provider readers](../../../native/tpui/src/statistics/readers.rs), [session discovery](../../../native/tpui/src/session_import.rs) and [saved graph records](../../../native/tpui/src/agent_graph/store.rs). They cover different subsets. A usage bucket cannot supply a missing conversation. An unobserved session deleted before collection cannot be recovered.

| Layer | Proposed contents | Why separate it |
| --- | --- | --- |
| Content archive | Opt-in original records, prompts, answers, tool inputs and outputs, patches, attachments and provider summaries. Compress and address chunks by digest within an access boundary. | Large content can move to cheaper storage without changing session IDs or loading it into every client. |
| Durable facts | Private SpacetimeDB rows for sessions, source links, turns, events, revisions, relationships, coverage and content references | Keep enough structured evidence to answer common questions and rerun deterministic rules without reading every byte. |
| Derived data | Workspace cards, counts, graph edges, usage buckets, search references, summaries and analysis versions | Rebuild or replace each result independently. Subscribe only to the portion visible to a client. |

Use ordinary persistent tables for facts. [SpacetimeDB event tables](https://spacetimedb.com/docs/tables/event-tables/) deliver transient inserts to current subscribers and cannot supply a historical replay. A deployment could store content chunks in private tables too. Compare that option against external blobs using real size distributions, backup time and recovery cost before choosing.

### What one observation contains

The [evidence catalog](evidence.md) maps future questions to the data worth saving, including quota resets, refusals, errors and arbitrary plugin events.

Group fields by what a later analysis needs. Missing values stay unknown. Include a capture policy and parser version so a later reader can distinguish withheld data from a parser gap.

| Record | Fields or evidence |
| --- | --- |
| Identity | Archive session ID, host, provider, account scope, provider session, daemon agent, project, workspace, repository and worktree IDs where known |
| Ordering | Stable event ID, source generation and position, source revision, observed time, reported time, ingestion sequence, optional superseded event |
| Conversation | Turn ID, speaker, message and parent IDs, tool call/result link, command outcome, retry, permission request/answer, compaction or provider switch |
| Work | Task transitions, agent creation and parent links, file operations, optional paths or scoped file IDs, Git base and resulting commits, branch changes |
| Usage | Provider, model, reasoning effort, input/output/cache counters, cumulative or incremental basis, reported cost, timing and optional resource samples |
| Evidence | Content manifest ID, available fields, source availability, capture gaps and access scope |

A collector should coalesce stream fragments into stable message revisions unless exact streaming playback is explicitly required. Keep the original source position and any incomplete tail in the queue. Preserve distinct branches on a fork or rewind. Wall clocks on two machines do not establish causality.

For retained content, stage the bytes durably before acknowledging their source position. Write and verify each archive chunk before publishing its manifest reference in a bounded ingestion transaction. Keep the queue entry until the database confirms the commit. If a crash leaves an unreferenced chunk, reclaim it only after checking pending uploads and references. If storage fills, report a coverage gap and stop advancing the affected cursor. Never claim complete capture from a saved filename.

## What can be derived

Reducers can update cheap, indexed facts as each batch commits. An authorized worker can parse large content, run full-text indexing, compute embeddings or generate summaries. It submits versioned results with supporting event IDs. Keep inferred links distinguishable from direct evidence and require access to all contributing sources.

| Question or feature | Evidence and rule | Limit |
| --- | --- | --- |
| Who spawned or spoke to whom? | Explicit parent IDs, addressed messages and delivery records form lineage and communication edges. | A shared workspace alone proves neither relationship. |
| Are two agents editing the same thing? | Match repository, worktree, file identity and overlapping edit intervals. Compare patch ranges when retained. | Concurrent edits signal a possible conflict. Separate branches may be intentional. |
| What produced this commit? | Join task and run IDs to observed tool writes and commit metadata. | Temporal proximity alone is a candidate attribution. |
| Which commands keep failing? | Group tool outcomes by normalized operation and error class, then count distinct attempts and recovery. | Do not collapse genuine retries into duplicate deliveries. |
| Which work is unfinished? | Reconstruct task transitions, unresolved review requests, unanswered permissions and handoffs. | A missing completion in a partial history means unknown. |
| Where is time spent? | Measure request-to-answer intervals, tool spans and resource samples. | Avoid summing overlapping durations as wall time. |
| How do models compare? | Group comparable task classes by provider, model, cost, retries and observed outcomes. | Report coverage and sample sizes. Different task mixes do not establish a better model or worker. |
| When will context fill? | Combine model/window settings, observed automatic compactions and recent token growth. | Show an estimate and its evidence, separate from the provider’s actual limit. |
| What left these files behind? | Extend [scratch attribution](../../../native/tpui/src/scratch.rs) with command, path and creation evidence. | Recheck live ownership before cleanup. A path can be reused. |
| Have we solved this before? | Search permitted text and related files, failure signatures, accepted fixes and linked commits. | Similarity proposes a match. Show the original evidence for review. |
| How did a project evolve? | Order milestones, decisions, handovers and linked agents by project. Reuse these for grouping, project memory and replay. | A summary is an interpretation. Metadata-only capture supports a timeline but cannot reproduce answers. |

## How compaction works

Separate four operations in the UI. Each changes a different representation of the same history.

| Operation | What changes | What survives |
| --- | --- | --- |
| Provider context compaction | The provider selects or summarizes what goes into a later model request. | Previously captured turns, recorded token usage and the boundary event |
| UI collapse | The client represents a range with one row. | Every retained record. Expanding the row requests a page. |
| Archive compaction | A worker compresses sealed ranges, moves cold payloads and builds smaller indexes or rollups. | Exact retained content if lossless, plus IDs, ordering and references |
| Database maintenance | The storage engine manages its own recovery and space usage. | Application retention is governed separately. |

### A compacted conversation

Suppose turns 1–80 precede a provider compaction and turn 81 arrives afterward. Store the marker with its source position, status and any reported trigger or pre-compaction token count. [TPUI’s protocol](../../../native/tpui/src/protocol.rs) makes those last two fields optional. The marker alone cannot tell us exactly which turns the model kept. Link a provider summary only if one was actually captured.

The historical view can collapse turns 1–80 under a range label. The live context meter follows the current provider snapshot. Historical cost still includes earlier turns. Preserve [TPUI’s distinction](../../../native/tpui/src/compaction.rs) between automatic observations and manual compactions when learning thresholds. A rewritten source file starts a new source generation. Match surviving IDs before counting new usage.

A handoff to another agent can retrieve a bounded package of approved decisions, open tasks, relevant excerpts and source links. Derive it from the recipient’s access and token budget. Show the package for review before sending. It cannot restore hidden model state or guarantee native resume.

### Compacting archived data safely

1. Choose a closed range by ingestion sequence and record its manifest version. Keep accepting newer events.
2. Build compressed, independently readable chunks with an index from stable turn IDs to chunk locations. Preserve stable IDs in every citation and bookmark.
3. Verify counts, ordering, digests and a round-trip read. Publish the replacement manifest only if the input version and access policy still match.
4. Serve new readers from the replacement. Keep the prior copy until active readers finish and a recovery copy is verified. Reclaim only unreferenced chunks.
5. Store late events and corrections as new revisions. Recompute affected summaries and merge them during a later pass. Never silently discard a correction behind an old cutoff.

**Summarizing and deleting originals is irreversible.** Offer metadata-only, retained content and explicit expiry as separate policies. Display which ranges contain full text, summaries only or gaps. Replacing per-turn usage with daily totals also loses the ability to answer new per-turn questions. Expiry or forgetting must cover search indexes, embeddings, summaries, cached pages and backups under the same policy. Rebuild mixed chunks before removing the old copies.

SpacetimeDB’s [commit log](https://spacetimedb.com/docs/reference/internals/commitlog/) serves recovery. Its [standalone configuration](https://spacetimedb.com/docs/cli-reference/standalone-config/) controls engine behavior. Never trim log files manually or assume row deletion immediately recovers disk space. Measure physical storage after maintenance and restore both the database and referenced archive chunks in recovery tests. TPUI’s existing [SQLite maintenance](../../../native/tpui/src/ui/storage.rs) remains separate.

## How the UI reads history

Keep the normal daemon connection for live streams and commands. A second worker maintains subscriptions and loads archived content. TPUI paints from local state. Follow the [subscription lifetime rules](ui.md#subscription-lifetime-and-recovery) for access changes, generations and invalidation.

| User action | Client behavior | Vellum work |
| --- | --- | --- |
| Open a workspace | Paint the local snapshot immediately. Show last sync time if stale. | Send authorized session cards with last activity, outcome, counts and coverage. |
| Open a conversation | Show the cached tail, then reconcile the current live turn. | Subscribe to the recent range and fetch a bounded first page. |
| Scroll backward | Preserve the top visible turn ID and its pixel offset as earlier rows arrive. | Fetch a page before a stable order key with an ID tie-breaker. Use a fixed history cutoff while paging. |
| Expand a compaction | Show captured detail in place. Label expired, missing and withheld ranges explicitly. | Resolve the authorized manifest and read only the requested chunks. |
| Receive a live answer | Render streaming text directly. Match the committed record to the live row by ID without appending it twice. | Publish a finalized revision, usage delta and updated workspace summary. |
| Search history | Merge authorized historical hits and existing daemon hits by identity. Ignore obsolete queries. | Return bounded references and evidence availability. Resolve text only when permitted. |
| Reconnect | Keep the user’s position and unsent input. Refresh the current scope and reconcile live rows before dropping stale ones. | Supply a fresh snapshot and updated coverage. Reject callbacks from prior connections on the client. |

For the 81-turn example, a possible conversation view is:

```text
Project Atlas / parser investigation                  Live
▸ Turns 1–80 · archived · full text available
  Context compacted automatically · 118,420 tokens before
  Turn 81 · continuing investigation                 Streaming
```

After provider cleanup the header becomes **History only** if the source is no longer resumable. Opening the range still works if the archive has it. A user can start a new session from a reviewed handoff. If the daemon is down, the client must distinguish “availability unknown” from confirmed deletion. If Vellum is down, normal live interaction continues from the existing daemon connection.

## Adding a feature after six months

For example, to find repeated investigations of the same bug, introduce a versioned analysis of error signatures, file identities and linked fixes.

1. Choose a high-water mark in the ingestion sequence. Register the new analysis version for changes after that mark.
2. Read earlier authorized evidence in bounded batches into separate result tables. Save progress with each batch. Key results by rule version and supporting event revisions so retries are safe.
3. Apply subsequent changes, including corrections and purges, in sequence. Prevent older results from replacing newer ones. Do not replay historical facts into live notification, approval, launch or payment handlers.
4. Compare a sample to source turns and known fixes. Report how many sessions lacked the evidence needed to classify them. Publish the new view after it catches up and keep the previous version available for rollback.

This can populate new features retroactively wherever the evidence survived. A metadata-only archive may identify repeated failures by code and repository. It cannot answer what explanation an agent gave six months ago.

## What to prove next

Run the [existing decision tests](ui.md#decision-and-verification-plan) against a collector with synthetic provider histories. Add a forced crash before and after each manifest switch, a late correction, an intentional purge during backfill and a provider rewrite during collection. Require exact recovery of retained turns and totals, no resurrected content, no duplicate effects and a clean indication of every gap.

Compare raw source bytes, compressed content, indexes, database files, recovery logs and peak temporary space during compaction. Measure first visible frame, opening a cold turn and scroll stability during import. The [SDK probe](probe/README.md) establishes none of those end-to-end costs.
