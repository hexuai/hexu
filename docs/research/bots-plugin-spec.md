# Unified `plugins/bots` Specification

A first-party, backend-neutral Hexu plugin for always-on bots that unifies two workflows under one configurable architecture:

1. **Event-driven automation bots** (GitHub/GitLab/Linear/Jira/webhooks/schedules -> isolated runs -> PRs, comments, actions).
2. **Persistent persona team bots** (contact roster, direct chats, multi-bot group channels, per-bot memory, external chat/email replies, interactive approvals).

Every capability is opt-in and configurable per bot and per deployment. A user can run a single local personal assistant with only DMs and memory, or a fleet of webhook-driven engineering bots across remote hosts and sandbox plugins, without enabling unused subsystems.

---

## 1. Core Design Principles

- **Backend-neutral state:** Store bot definitions, memory namespaces, trigger queues, connector state, and run audit logs under `~/.hexu/bots/` (or `hexu-core` storage), never coupled to `paseo.db` or a single server backend.
- **Zero-compile core:** The `plugins/bots` runtime ships precompiled with `hexu-server` (no local compiler or `node_modules` install required). External integrations (Gmail, Slack, Linear, GitHub, Discord, custom APIs) run as isolated MCP servers or connector adapters over standard protocols.
- **Pluggable execution targets:** Never hardcode a specific VM or container tool into core contracts. Execution targets (`local`, `worktree`, `remote-host`, or any plugin-provided sandbox adapter such as Docker, Firecracker, cloud VMs, or optional plugins) implement one generic `WorkerTarget` interface.
- **Least privilege and prompt-injection defense:** Inbound messages, issues, and emails are untrusted data. Every bot operates inside an explicit grant envelope (tools, MCP servers, secrets, repos/workspaces, approval policy, concurrency, and budgets).
- **Reuse existing Hexu primitives:** Build on a standalone **`plugins/memory`** store plugin (extracted from Manager's pluggable `MemoryBackend`, serving `global`, `workspace:<id>`, `team:<id>`, and `bot:<id>` namespaces with ACLs), native schedules/heartbeats, Manager inbox, `approval-advisor`, `yolo`, `agent-freeze`, `forge`, `shared-board` consent/access rules, MCP settings, async question cards, steer queues, and `hexu-ui` plugin UI slots.

---

## 2. Configurable Architecture Overview

Every bot is declared by a `BotProfile` (editable via JSON/YAML config or the Bots UI). Each subsystem below can be toggled independently at deployment level or overridden per bot.

| Layer | Configurable Options | Default |
| --- | --- | --- |
| **Identity & Runtime** | `id`, name, avatar, system prompt, provider/model/thinking/mode, idle freeze timeout | Single local persona, default user model |
| **Interaction Modes** | `dm` (direct chat), `channels` (multi-bot group rooms), `headless` (background only) | `dm: true`, `channels: false` |
| **Memory** | `enabled`, backend (`json` or `plugin:<id>`), scopes (`bot:<id>`, optional `team:<id>` read/write), auto-checkpoint on run finish, prompt char budget | Scoped `bot:<id>` on `json`, auto-checkpoint on |
| **Triggers** | `manual`, `schedule` (cron/heartbeat), `webhook` (signed HTTP/relay), `connector` (GitHub, GitLab, Linear, Jira, Slack, Discord, Telegram, Matrix, Email) | `manual` only |
| **Execution Target** | `local`, `worktree` (branch template + setup hook), `remote-host` (`serverId`), or `sandbox:<plugin>` (generic adapter) | `worktree` for repo bots, `local` for assistant bots |
| **Outbound Tools & Secrets** | Per-bot MCP server allowlist, tool allow/deny patterns, scoped secret refs (never daemon-global env) | Empty allowlist (read-only until granted) |
| **Approvals & Guardrails** | `policy` (`ask`, `approval-advisor`, `pr-only`, `auto`), risky-action rules (email send, push/merge, shell, spend), approver allowlist, `maxConcurrency`, token/cost/rate caps | `ask` for external writes, `maxConcurrency: 1` |
| **Replies & Routing** | Reply target (`hexu-ui`, originating chat/PR/email thread, or both), handoff allowlist (`canMention` / `canDelegateTo` other bots) | Originating thread + Hexu inbox |

---

## 3. Core Contracts

### 3.1 `BotProfile`

```ts
export interface BotProfile {
  id: string;
  name: string;
  enabled: boolean;
  avatar?: string;
  role: string;
  instructions: string;

  runtime: {
    provider: string;
    model?: string;
    mode?: string;
    thinking?: string;
    idleFreezeSeconds?: number;
  };

  modes: {
    dm: boolean;
    channels: string[];
    headless: boolean;
  };

  worker:
    | { kind: "local"; cwd: string }
    | { kind: "worktree"; repo: string; baseBranch?: string; branchPrefix?: string }
    | { kind: "remote-host"; serverId: string; cwd?: string }
    | { kind: "sandbox"; plugin: string; config: Record<string, unknown> };

  memory: {
    enabled: boolean;
    backend?: string; // "json" | "plugin:<id>"
    namespaces: Array<{ scope: string; access: "read" | "read-write" }>;
    autoCheckpoint: boolean;
    summaryBudgetChars?: number;
  };

  triggers: TriggerRule[];

  grants: {
    mcpServers: string[];
    allowedTools?: string[];
    deniedTools?: string[];
    secrets: Record<string, string>; // env/binding name -> secret store ref
    workspaces?: string[];
    delegateToBots?: string[];
  };

  approvals: {
    policy: "ask" | "approval-advisor" | "pr-only" | "auto";
    alwaysRequireApprovalFor: string[]; // e.g. ["email.send", "git.push", "pr.merge"]
    approvers: string[]; // Hexu user IDs or verified channel user IDs
    replyApprovalsInChannel: boolean;
  };

  limits: {
    maxConcurrency: number;
    dedupStrategy: "steer" | "queue" | "drop";
    maxRunsPerHour?: number;
    dailyCostUsd?: number;
  };
}
```

### 3.2 Standalone `plugins/memory` Store (Global + Namespaced)

Extract memory out of `plugins/manager` into a dedicated **`plugins/memory`** plugin backed by backend-neutral storage under `~/.hexu/memory/` (with pluggable storage engines: built-in JSON/SQLite or external semantic/vector plugins). Both `plugins/manager`, `plugins/bots`, and ordinary agents consume the same contract with namespace-level ACLs:

- **Namespaces:** `global` (shared across Manager/agents), `workspace:<id>`, `team:<id>`, and `bot:<botId>`.
- **Operations:** `remember(namespace, input)`, `recall(namespace, input)`, `list(namespace, input)`, `forget(namespace, key)`, and `summarize(namespaces, options)` (merges granted namespaces within `summaryBudgetChars`).
- **Bot configuration:** Each bot opts into the namespaces it can read or write (for example, read `global` + `team:eng`, read-write `bot:triage`) and optionally enables post-run memory checkpointing to distill decisions into `bot:<id>` without replaying unbounded transcripts.

### 3.3 `TriggerEvent` & Durable Queue

All inbound events normalize into one durable envelope stored before execution:

```ts
export interface TriggerEvent {
  id: string;
  botId: string;
  source: string; // "schedule" | "webhook" | "github" | "slack" | "gmail" | ...
  dedupKey: string; // e.g. "github:hexuai/hexu#123" or "slack:C123:170000.12"
  replyTo?: ChannelThreadRef;
  sender?: { id: string; displayName?: string; verified: boolean };
  payload: unknown; // passed strictly as untrusted data block
  receivedAt: string;
}
```

Queue semantics (all configurable via `limits`):
- **Deduplication by `dedupKey`:** If a run is already active for that thread/PR, steer the active run (`steer`), queue behind it (`queue`), or drop duplicates (`drop`).
- **Concurrency & durability:** Enforce `maxConcurrency` per bot, persist pending/running/dead-letter entries across daemon restarts, and retry transient connector failures with exponential backoff.

### 3.4 `ChannelAdapter` & Approval Bridge

Chat, email, and issue-tracker integrations implement one bidirectional contract:

- **Inbound:** Verify webhook signature (HMAC/Ed25519) or poll/socket stream, normalize into `TriggerEvent`, and map sender identity for approver checks.
- **Outbound:** Post threaded status updates, final replies, and interactive approval requests (`Approve` / `Deny` buttons or signed reply commands).
- **Unified approvals:** Approving or denying a pending action in either Hexu Desktop/Mobile OR the originating channel resolves the exact same approval token once.

---

## 4. Required Core Hooks vs Plugin Scope

Keep `hexu-core` minimal; put bot orchestration, UI, and connectors inside `plugins/bots` and companion MCP/connector adapters:

| Core Hook (minimal) | Owned by `plugins/bots` |
| --- | --- |
| Plugin-mounted signed HTTP/relay webhook ingress | `BotProfile` registry, validation, and config UI |
| Per-agent MCP server & scoped secret binding at spawn time | Durable trigger queue, deduplication, and concurrency scheduler |
| Generic `WorkerTarget` / sandbox adapter interface | Scoped `MemoryBackend` wrapper and post-run checkpointing |
| Unified approval token resolution (UI + external callback) | Bot Roster, DM chat, multi-bot group channels, run/audit viewer |

---

## 5. Phased Implementation Plan

1. **Phase 1: Core Contracts & Local Persona Bots**
   - `BotProfile` schema, `~/.hexu/bots/` store, scoped `MemoryBackend` reuse, manual/schedule triggers, `local` + `worktree` worker targets, per-bot MCP/secret grants, and Bots Roster + DM view in `hexu-ui` via plugin slots.
2. **Phase 2: Durable Event Ingress & Dev Bots**
   - Signed webhook/relay ingress, durable `TriggerEvent` queue with `steer`/`queue` dedup and `maxConcurrency`, GitHub/GitLab/Linear/generic webhook adapters, `remote-host` and pluggable `sandbox` worker adapters.
3. **Phase 3: Bidirectional Chat Channels, Approvals & Multi-Bot Teams**
   - `ChannelAdapter` implementations (Slack, Discord, Telegram, Matrix, Gmail/Email), cross-channel interactive approval bridge, and multi-bot group channels with explicit `delegateToBots` handoff rules and consent controls.
