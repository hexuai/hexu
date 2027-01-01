# Next-Wave Feature Roadmap and Parallel Workstream Design

Canonical ownership, seam placement, dependencies, acceptance criteria, and explicit skips for the 20 post-1.0 implementation workstreams across `hexuai/hexu`, `hexuai/hexu-ui`, `hexuai/hexu-cli`, `hexuai/hexu-server`, and `hexuai/hexu-paseo`.

## Architectural Placement Rules

- **Core UI (`hexuai/hexu-ui`):** Direct user interaction, search pickers, conversation navigation, inspector panels, secret masking, and versioned plugin UI slots. Zero UI-thread file/socket/process I/O, `Palette` colors only, `widget_info` on custom controls.
- **Core CLI (`hexuai/hexu-cli`):** Headless NDJSON streaming/resume and release-channel selection.
- **Core Gateway (`hexuai/hexu-server`):** v1.1+ capability scoping, listener/reverse-proxy config, and session snapshot + live event projection seam.
- **Backend #1 (`hexuai/hexu-paseo`, base `0.23.2-tp`):** Indexed transcript search, ack-safe steer queue, async questions, PTY takeover/hand-back, MCP discovery/lazy tool hydration, plugin repair, and chunked binary file RPCs. Keep additions cleanly isolated so daily upstream syncs stay conflict-free.
- **Plugins (`hexuai/hexu/plugins/`):** Optional workflow extensions (`forge`, `approval-advisor`, `cua-driver`, `daybreak`).

## Concurrent Active Work (Do Not Collide)

The following files and features are owned by active concurrent branches and MUST NOT be edited by W01 through W20:

- `hexuai/hexu-ui`: `src/spydr*`, `src/ui/spydr*` (Hive overhaul), `src/ui/agent_graph/*` (living worlds), `src/plugin_aot.rs`, `src/releases.rs`, `file://` click handler, Mac OS 9 theme font cache, composer spellcheck, Session Import (`src/session_import*`), directory shadowing settings UI, `skills/*/SKILL.md`, `AGENTS.md`.
- `hexuai/hexu-cli`: `src/daemon/linux.rs`, `src/settings.json`, `installer/`.
- `hexuai/hexu-server`: `.github/workflows/release.yml`, `src/gateway.rs`, `src/backend/*`.
- `hexuai/hexu`: `installer/`, `skills/`, `AGENTS.md`, `docs/architecture.md`, `plugins/manager/server/statistics.ts`.

## 20 Non-Overlapping Implementation Workstreams

| ID | Workstream | Priority | Repo(s) | Exclusive Paths / Seam | Dependencies & Interfaces | Acceptance Criteria |
| --- | --- | --- | --- | --- | --- | --- |
| W01 | Full-transcript search backend & RPC | P1 | `hexu-paseo` (`0.23.2-tp`) | `packages/server/src/search/*`, `packages/protocol/src/search*` | Exposes optional `search.transcripts` capability + paginated hit RPC (titles, messages, reasoning, tool calls, turn anchors) | Unit + integration tests over SQLite FTS/index; zero regression on stock clients; capability-gated |
| W02 | Transcript search & fuzzy multilingual picker UI | P1 | `hexu-ui` (`main`) | `src/ui/transcript_search.rs`, minimal hook in `src/ui/command_center.rs` | Consumes W01 RPC when advertised, falls back to local loaded sessions; exact/partial ID + Unicode/CJK-safe fuzzy picker | Zero UI-thread I/O; click hit jumps to target agent & turn; unit tests for ID/fuzzy/multilingual matching |
| W03 | Ack-safe editable/deletable steer queue | P1 | `hexu-paseo`, `hexu-ui` | `packages/server/src/agent/message-queue*`, `hexu-ui/src/ui/steer_queue.rs` | Queue CRUD RPCs (`queue.list/edit/delete`) persisted across Stop/restart; UI bar above composer without touching spellcheck | Edit/delete/reorder queued steers survives daemon restart; Stop preserves unacked queue; unit + UI tests |
| W04 | Async non-blocking questions queue | P1 | `hexu-paseo`, `hexu-ui` | `packages/server/src/agent/async-questions*`, `hexu-ui/src/ui/question_queue.rs` | Non-blocking question record + answer RPC so independent turns/subagents keep running; multiline card + history | Answering out-of-order works cleanly; independent work continues unblocked; unit + UI tests |
| W05 | 1-click turn fork, lazy turn jump & compaction inspector | P1 | `hexu-ui` | `src/ui/turn_navigation.rs`, narrow turn-header hook | Calls existing/optional backend fork RPC; lazy page fetch with stable scroll anchor; expandable compaction checkpoints | Scroll position does not jump on backfill; fork opens new child thread cleanly; unit + UI tests |
| W06 | Agent terminal takeover/hand-back & background job promotion | P1 | `hexu-paseo`, `hexu-ui` | `packages/server/src/terminal/handoff*`, `hexu-ui/src/ui/terminal_handoff.rs` | PTY control-owner toggle RPC (`agent` vs `user`) + promote running command to background job with completion wake event | Live takeover accepts keystrokes, hand-back resumes agent reads, promoted job wakes session on exit |
| W07 | MCP setup, client config import, test & OAuth lifecycle | P1 | `hexu-paseo`, `hexu-ui` | `packages/server/src/mcp/{import,diagnostics}*`, `hexu-ui/src/ui/mcp_settings.rs` | Reads Claude/Codex/Cursor MCP configs safely, supports resources/URI templates/pagination, connection probe + OAuth status | Dry-run import preview, zero secret leaks in logs, live connection test & OAuth state tests |
| W08 | Lazy MCP tool loading (on-demand schema hydration) | P1 | `hexu-paseo` | `packages/server/src/mcp/lazy-tools*` | Registers compact tool stubs first and hydrates full JSON schemas on demand; complies with minimal LLM prompt rule | Measurable prompt-token reduction with zero tool-call failure; deterministic Vitest coverage |
| W09 | Masked pasted secrets & per-capability scope controls | P1 | `hexu-ui`, `hexu-server` | `hexu-ui/src/secret_mask.rs`, `hexu-server/src/capability_scope.rs` | Detects API keys/tokens on paste in composer (masked display + reveal toggle); server capability-scope config loader | Common key patterns masked without corrupting pasted payload on send; capability allow/deny tests |
| W10 | Unified live session activity summary & runtime inspector | P1 | `hexu-ui` | `src/ui/activity_inspector.rs` | Aggregates env/PR/subagents/jobs with stop actions + optional Inspector tab (raw logs, raw tool results, turn/step metrics) | Collapsible summary + bounded ring buffer for raw logs; zero frame drops; dark/light `Palette` tests |
| W11 | Per-turn file-change cards & commit-picker worktrees | P1 | `hexu-ui` | `src/ui/turn_changes.rs`, `src/ui/worktree_commit_picker.rs` | Renders per-turn modified file chips linking to Diff view; extends new-workspace flow to branch/commit selector | Inline/side-by-side jump works per turn; commit SHA validation + worktree creation tests |
| W12 | Versioned plugin UI contribution slots & upgrade repair | P1 | `hexu-ui`, `hexu-paseo` | `hexu-ui/src/plugin_slots.rs`, `packages/server/src/plugins/repair*` | Versioned slot contract (`message`, `new_session`, `model_selector`), schema export, automatic stale-install repair | Unknown slot versions ignored gracefully; corrupted plugin metadata self-repairs on startup |
| W13 | Gateway v1.1 foundation: projection seam & device revoke UI | P1 | `hexu-server`, `hexu-ui` | `hexu-server/src/projection/*`, `hexu-server/src/listener_config.rs`, `hexu-ui/src/ui/remote_devices.rs` | Snapshot + live event projection interface + reverse-proxy public URL/listener config + paired device list/revoke panel | Projection replay tests; reverse-proxy URL validation; device revoke flow verified cleanly |
| W14 | Markdown transcript export, prompt recall & quote-reply | P2 | `hexu-ui` | `src/transcript_export.rs`, `src/prompt_recall.rs` | Exports clean Markdown transcripts atomically; sent-prompt recall ring buffer; selection quote-reply into composer | Zero UI-thread blocking export; deterministic Markdown formatting & recall navigation tests |
| W15 | File delivery cards & chunked binary file transfers | P2 | `hexu-paseo`, `hexu-ui` | `packages/server/src/files/binary-transfer*`, `hexu-ui/src/ui/file_delivery_card.rs` | Bounded chunked binary transfer RPC with SHA-256 check + structured artifact delivery card in conversation | Transfer integrity verified on binary fixtures; path traversal rejected; no conflict with `file://` links |
| W16 | Bulk archive impact preview, archive undo & path disambiguation | P2 | `hexu-ui` | `src/ui/bulk_archive.rs`, narrow Sweep/sidebar hook | Computes affected agents/workspaces before bulk archive; timed undo toast; distinct suffix for same-name workspace paths | Dry-run preview counts accurate; undo restores state cleanly; same-name path disambiguation tests |
| W17 | First-party `forge` plugin (PR/MR inbox & inline review) | P2 | `hexu` (`plugins/forge/`) | `plugins/forge/*` (new self-contained plugin) | GitHub/GitLab PR/MR inbox with filters, viewed-file progress, inline line comments, review submit, linked session | Standalone `bun test` suite with mocked forge API; zero secrets persisted in plaintext |
| W18 | CLI headless NDJSON mode, stdin resume & update channels | P2 | `hexu-cli` | `src/headless.rs`, `src/channel.rs` | Stdin/NDJSON headless execution/resume + `stable`/`nightly` update channel preference in settings | `cargo test --locked` covering NDJSON framing, resume exit codes, and channel selection |
| W19 | CUA per-preset enablement, approval auto-pause & mic level meter | P2 | `hexu` (`plugins/cua-driver/`), `hexu-ui` | `plugins/cua-driver/server/approval-pause*`, `hexu-ui/src/ui/mic_picker.rs` | Auto-pauses CUA input while approval/question is pending; per-preset toggle; dictation mic picker + live level meter | Unit tests for pause/resume state machine and mic-device selection/level smoothing |
| W20 | Advisory approval review plugin & Daybreak schedule templates | P2 | `hexu` (`plugins/approval-advisor/`, `plugins/daybreak/`) | `plugins/approval-advisor/*`, `plugins/daybreak/templates/*` | Advisory-only risk annotations on pending approvals (never replaces core permission engine) + weekly review schedule templates | Advisory risk classifier tests + Daybreak template serialization tests |

## Explicit Skips (Out of Scope)

- Cloning third-party agent harness runtimes, orchestration shells, or proprietary mod-API compatibility shims.
- Bundling an Office/spreadsheet authoring runtime in core (third-party plugin territory only).
- Provider telemetry or log-upload pipelines (strictly excluded for privacy).
- Duplicate general-purpose permission engines (approvals remain single-owner in `hexu-server`/`hexu-paseo`).
- Replacing native `tp3+unix`/`tp3+shm` and Tokio transport with browser-only web-transport rewrites.
- Unrequested third-party chat/SaaS connectors (Telegram, QQ, Feishu/Lark, Linear, Notion) in core; build only as external opt-in plugins.
