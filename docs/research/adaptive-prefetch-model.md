# Adaptive Probabilistic Prefetch Model for `hexu-ui`

## 1. Executive Summary

`hexu-ui` already implements low-level hover-dwell prefetching (50 ms dwell in `src/prefetch.rs`, `src/state/sidebar_prefetch.rs`, `src/state/tab_prefetch.rs`, and `src/state/explorer.rs`) alongside linear startup timeline warmup (`src/state/history.rs`). While hover prefetch hides latency for deliberate pointer clicks, an end-to-end audit of `hexu-ui` surfaces shows four structural blind spots:

1. **Keyboard and event-driven transitions produce zero hover events.** High-frequency workflows such as `Ctrl+Tab`, `Cmd/Ctrl+Shift+I` (NextAttention), `Cmd/Ctrl+E` (Explorer), `Cmd/Ctrl+K` (Command Palette), `Alt+Q` (Workspace Switcher), `Cmd/Ctrl+W` (CloseTab redirect), `` Cmd/Ctrl+` `` (Quick Terminal), and rapid post-turn review clicks bypass hover dwell completely.
2. **Transport tiers are treated uniformly.** `tp3+shm://` (~0.4 ms RTT) and `tp3+unix://` (~1.5 ms RTT) have vastly different marginal cost than `lan_ws` (~8 ms RTT) or Noise_NK encrypted `relay_ws` (~65 ms+ RTT, bandwidth-constrained).
3. **Subsystems lack a unified cost-aware concurrency budgeter.** Sidebar hover, tab hover, Explorer prefetch, Board prefetch, and timeline warmup enforce isolated local limits without a global foreground-preemption and RTT backoff contract.
4. **No attribution or online adaptation exists.** `hexu-ui` currently has no mechanism to measure prefetch precision, recall, latency saved, wasted bytes, or calibration, nor to adapt to individual user habits (e.g., review-heavy sessions vs. multi-agent orchestration vs. terminal/file debugging).

This document specifies:
- An exhaustive audit of all user interactions across `hexu-ui`'s 24 `ActiveView` screens, 10 `ExplorerTab` panels, 23 `SettingsSection` views, and 28 remappable `ShortcutAction` bindings.
- A **36-class symbolic action vocabulary** and **coarse zero-PII context model**.
- A **4-level Hierarchical Dirichlet-Smoothed Backoff transition model** with lazy $O(1)$ exponential temporal decay and Bayesian log-odds hover lift.
- An **expected-value cost-benefit scheduler** with strict anti-storm guardrails and transport-aware budgets.
- A **100% local, privacy-preserving metrics and online learning loop** persisted atomically under a 128 KiB disk cap, surfaced in the Frame Stats HUD, Help diagnostics, and Performance settings.

---

## 2. Exhaustive Interaction & Existing Prefetch Audit

### 2.1 Existing Prefetch Mechanisms in `hexu-ui`

| Module | Trigger | Guardrails Today | Data Warmed | Blind Spots |
| --- | --- | --- | --- | --- |
| `src/prefetch.rs` | 50 ms pointer dwell (`on_hover`) | 64-key dedup LRU, 4-job bounded worker thread | Local CPU/file work via `submit()` | Pointer-only; no attribution or cost model |
| `src/state/sidebar_prefetch.rs` | 50 ms sidebar row hover | 250 ms inter-start cooldown, 32-agent timeline cap | Agent timeline + tail images, Workspace Explorer root/Board/Changes/Subagents/Sortie/Resources/Memory, Tool views (`Tasks`, `AgentGraph`, `Schedules`, `Skills`, `Processes`, `BugReports`) | Ignores keyboard jumps (`Cmd+Shift+I`, `Cmd+1..9`), ignores transport tier |
| `src/state/tab_prefetch.rs` | 50 ms tab or palette highlight | 32-batch LRU, capped tail image count | Agent timeline tail + tail inline/attachment images | Ignores `Ctrl+Tab`, `Alt+1..9`, `Cmd+W` redirect |
| `src/state/history.rs` | Startup & agent list arrival | 128-entry SQLite warmup + 48 sequential daemon RPCs | Local SQLite cache + daemon timeline tails | Static priority order (`status`, `updated_at`), not personalized |
| `src/state/explorer.rs` | 50 ms file/dir row hover | Single `pending_prefetch`, size/entry caps | Directory listing, UTF-8 file text preview, local thumbnail | Does not pre-warm top changed files when entering Changes |
| `src/diff_highlight.rs` | 50 ms diff/tool row hover | Skips binary/minified/oversized bodies | Syntax-highlighted diff spans | Only activates after hovering a specific row |
| `src/ui/timeline/view.rs` | Scroll hits top of viewport | Single `fetching_older` guard | Older 100-row timeline page | Waits until scroll reaches top instead of early upward-scroll prediction |

### 2.2 Complete Interaction Surface Audit (7 Domains)

1. **Sidebar & Workspace Navigation (`ui/sidebar.rs`, `ui/workspace_picker.rs`, `ui/add_project.rs`, `ui/switcher.rs`)**:
   - Hover/dwell on agent row, workspace row, pinned Manager, tool row, or Sortie row.
   - Click unread badge in Inbox / Finished / Working folds; desktop notification click; `Cmd/Ctrl+Shift+I` (`NextAttention`).
   - Switch host in sidebar footer; filter sidebar; toggle focus sets; `Cmd/Ctrl+1..9` jump hints; workspace history (`Alt+Left/Right` or mouse Extra1/Extra2).
2. **Tabs & Split Panes (`ui/tabs.rs`, `ui/tab_rail.rs`, `ui/workspace_tab.rs`, `ui/tab_drag.rs`, `ui/split.rs`)**:
   - Hover tab (50 ms prefetch + 280 ms preview card); click tab; `Ctrl+Tab` / `Ctrl+Shift+Tab` / `Alt+1..9`.
   - Close active tab (`Cmd/Ctrl+W`, middle-click, `X`) -> deterministic `redirect_after_close` (parent agent if subagent, else visual neighbor).
   - Split pane focus (`Cmd/Ctrl+]` / `[`), arrange presets, group expand/collapse.
3. **Agent & Conversation Timeline (`ui/timeline/*`, `ui/execution_timeline.rs`, `ui/turn_rail.rs`, `ui/find.rs`, `ui/overview.rs`)**:
   - Open agent -> timeline hydration (local SQLite -> daemon delta) + provider subagents + provider controls + checkout status / Changes badge.
   - Upward scroll toward top of timeline or search jump -> `LoadOlderTimeline` (`fetch_older`).
   - Tool-call card click -> full tool payload / syntax-highlighted diff (`OpenToolDetail`).
   - Markdown / terminal file-path link click -> file preview modal or Explorer (`OpenLinkedFile`).
   - Agent turn completes (`JustFinished`) -> inspect Overview, Changes, Changed File Diff, Terminal, or jump to next unread agent.
   - Permission/Question arrives (`NeedsInput`) -> inspect command/diff -> Allow/Deny (`Alt+Enter` / `Alt+Shift+Backspace`).
4. **Composer & Completions (`ui/composer/*`, `ui/completions.rs`, `ui/steer_queue.rs`)**:
   - Focus composer (`Cmd/Ctrl+L` or click) -> ensure provider controls, models, thinking options, and account quota state are fresh.
   - Type `/` -> slash command & Alias catalog (`OpenSlashMenu`).
   - Type `@` -> workspace file index (`OpenAtMention`).
   - Attach/paste/drop image or file (`AttachMedia`) -> local read / remote upload staging.
   - Send prompt (`Enter` / `Cmd+Enter` / `Cmd+Alt+Enter`) -> active running turn -> user frequently switches to unread/adjacent agent or Terminal.
5. **Overview & Right Explorer Drawers (`ui/explorer.rs`, `ui/explorer/*`, `ui/disk.rs`, `ui/cua.rs`, `ui/overview.rs`)**:
   - 10 tabs: `Files`, `Changes`, `Tasks`, `Disk`, `Processes`, `Subagents`, `Board`, `Sortie`, `Cua`, `Memory`.
   - `Changes` -> select changed file -> diff hunks & syntax highlighting (`OpenChangedFileDiff`) / full-window Diff Popup (`[` / `]` file stepping).
   - `Files` -> expand directory (`ExpandDirectory`) -> preview file (`PreviewFile`).
   - `Terminal` / Quick Terminal (`` Cmd/Ctrl+` ``) -> PTY attach & scrollback (`OpenTerminal`).
   - `Board` -> thread preview & attachment thumbnails (`OpenBoard`).
   - `Processes` / `Disk` / `Browser` / `Cua` -> host telemetry, worktree disk sizes, CDP tab, VNC/SHM stream.
6. **Global Tools & Overlays (`ui/command_center.rs`, `ui/plugins.rs`, `ui/skills.rs`, `ui/schedules.rs`, `ui/settings.rs`, `ui/bug_reports.rs`, `ui/better_paseo.rs`, `ui/hive.rs`, `ui/arena.rs`, `ui/agent_graph.rs`)**:
   - Command Palette (`Cmd/Ctrl+K`, `/`, inline prefixes `>`, `@`, `/`, `#`, `:`) -> highlighted item prefetch & 250 ms debounced conversation search.
   - Global Tools: Tasks/Kanban, Hive, Schedules, Skills, Subscriptions/Accounts, Aliases, Plugins, MCP, Settings (23 sections), Bug Reports, Statistics, Workspace Map, Sweep.
7. **Session & Window Lifecycle (`src/session.rs`, `src/ui/app_frame.rs`, `src/state/history.rs`)**:
   - `AppLaunch`: restore last active workspace/agent, visible split panes, adjacent open tabs, and unread agents.
   - `WindowRefocus` (after idle >= 15 s): prioritize unread/needs-input agents, stale active view, and dirty git diff status.

### 2.3 Symbolic Action Vocabulary (`ActionId`, 36 Classes)

Every user interaction maps to one of 36 compact `u8` symbolic classes. No entity IDs, file paths, or prompts appear in the action alphabet:

| Group | `ActionId` Variants | Prefetchable | High-Latency Nav |
| --- | --- | --- | --- |
| Agent Selection | `SelectAgentHovered`, `SelectAgentUnread`, `SelectAgentAdjacent`, `SelectAgentRecent` | Yes | Yes |
| Workspace Selection | `SelectWorkspaceHovered`, `SelectWorkspaceRecent` | Yes | Yes |
| Conversation & Timeline | `LoadOlderTimeline`, `OpenToolDetail`, `OpenLinkedFile`, `OpenOverview` | Yes | Yes (except `OpenOverview`) |
| Explorer & Code Review | `OpenChanges`, `OpenChangedFileDiff`, `OpenFiles`, `ExpandDirectory`, `PreviewFile` | Yes | Yes |
| Execution & Monitoring | `OpenTerminal`, `OpenBoard`, `OpenTasks`, `OpenResources`, `OpenBrowser`, `OpenCua` | Yes | Yes (except `OpenBrowser`/`OpenCua` heavy opt-in) |
| Management & Tools | `OpenSchedules`, `OpenSkills`, `OpenPlugins`, `OpenSettings`, `OpenBugReports`, `OpenCommandPalette` | Yes | Yes (except `OpenSettings`/`OpenCommandPalette`) |
| Composer & Input | `FocusComposer`, `OpenSlashMenu`, `OpenAtMention` | Yes | No |
| Terminal / Trigger-Only | `AttachMedia`, `SendPrompt`, `RespondApproval`, `CloseActiveTab`, `WindowRefocus`, `AppLaunch` | No (conditioning triggers) | No |

---

## 3. Conditional Probability Graph & Cold-Start Priors

### 3.1 Primary Workflow Transition Graph

```mermaid
flowchart LR
    Launch["AppLaunch / WindowRefocus"] -->|"46% recent / 40% unread"| Agent["SelectAgent (Recent/Unread/Adjacent)"]
    Agent -->|"26% (dirty diff)"| Changes["OpenChanges"]
    Agent -->|"24%"| Composer["FocusComposer"]
    Agent -->|"12%"| Older["LoadOlderTimeline"]
    Agent -->|"12%"| ToolDetail["OpenToolDetail"]

    Changes -->|"58%"| Diff["OpenChangedFileDiff"]
    Diff -->|"38% next file"| Diff
    Diff -->|"18%"| Composer
    Diff -->|"14%"| Approve["RespondApproval"]

    Composer -->|"42%"| Send["SendPrompt"]
    Composer -->|"16%"| AtMention["OpenAtMention"]
    Composer -->|"14%"| Slash["OpenSlashMenu"]
    AtMention -->|"70%"| Send
    Slash -->|"70%"| Send

    Send -->|"34% (unread)"| Unread["SelectAgentUnread"]
    Send -->|"20%"| Adj["SelectAgentAdjacent"]
    Send -->|"12%"| Term["OpenTerminal"]

    Term -->|"22%"| Files["OpenFiles"]
    Files -->|"36%"| ExpandDir["ExpandDirectory"]
    ExpandDir -->|"46%"| Preview["PreviewFile"]

    CloseTab["CloseActiveTab"] -->|"88% deterministic"| Adj
    NeedsInput["Lifecycle: NeedsInput"] -->|"46%"| Approve
    NeedsInput -->|"22%"| ToolDetail
```

### 3.2 Cold-Start Conditional Prior Matrix ($P_0$)

Cold-start priors provide day-1 predictive lift before any user-specific data is collected. Every row is normalized over all 36 actions with a small floor ($\epsilon = 0.002$ pre-normalization) so unseen transitions remain reachable.

| Context `C` + Prior Action `X` | Top Next Actions `Y` (Day-1 Prior Share) | Rationale & Prefetch Target |
| --- | --- | --- |
| `CloseActiveTab` (any active tab) | `SelectAgentAdjacent` (~72-88%) | `redirect_after_close` deterministically focuses parent or neighbor tab; warm timeline + tail images immediately |
| `Lifecycle=JustFinished`, `dirty_diff=true` | `OpenChanges` (~30%), `OpenChangedFileDiff` (~15%), `FocusComposer` (~14%), `SelectAgentUnread` (~18% if unread) | Users immediately verify code edits after an agent turn completes; warm `FetchCheckoutStatus` + `FetchDiff` |
| `Lifecycle=NeedsInput` | `RespondApproval` (~42%), `OpenToolDetail` (~20%), `OpenChanges` (~11%) | Users inspect the pending command/diff before approving; warm tool detail syntax highlight |
| `OpenChanges` | `OpenChangedFileDiff` (~54%), `FocusComposer` (~12%), `OpenFiles` (~9%) | Selecting Changes almost always precedes inspecting the top modified file; warm diff syntax highlight |
| `OpenChangedFileDiff` | `OpenChangedFileDiff` (~36%), `FocusComposer` (~16%), `RespondApproval` (~12%), `OpenTerminal` (~9%) | Sequential multi-file review (`[` / `]` or clicking next changed file) |
| `OpenFiles` | `ExpandDirectory` (~36%), `PreviewFile` (~31%) | Opening Explorer Files immediately leads to browsing top directories or opening a file |
| `ExpandDirectory` | `PreviewFile` (~44%), `ExpandDirectory` (~24%) | Expanding a folder leads to previewing a child file or drilling one level deeper |
| `FocusComposer` | `SendPrompt` (~40%), `OpenAtMention` (~16%), `OpenSlashMenu` (~13%), `AttachMedia` (~8%) | Focusing composer warms provider controls, slash/alias list, and workspace file index |
| `SendPrompt` (`has_unread=true`) | `SelectAgentUnread` (~35%), `SelectAgentAdjacent` (~19%), `OpenTerminal` (~11%), `OpenTasks` (~10%) | After dispatching a prompt to a running agent, users context-switch to the next waiting agent |
| `RespondApproval` (`has_unread=true`) | `SelectAgentUnread` (~38%), `SelectAgentAdjacent` (~16%), `OpenChanges` (~10%) | Multi-agent triage sweeps rapidly across agents waiting for permission |
| `LoadOlderTimeline` | `LoadOlderTimeline` (~45%), `OpenToolDetail` (~14%) | Users scrolling back in history typically fetch consecutive older pages |
| `OpenCommandPalette` | `SelectAgentHovered` (~30%), `SelectWorkspaceHovered` (~20%), `PreviewFile` (~15%) | Palette queries predominantly jump to agents, workspaces, or files |
| `WindowRefocus` (`has_unread=true`) | `SelectAgentUnread` (~42%), `OpenChanges` (~17% if dirty), `SelectAgentRecent` (~15%) | Returning after idle focuses finished/waiting agents first |
| `AppLaunch` | `SelectAgentRecent` (~45%), `SelectAgentAdjacent` (~20%), `SelectAgentUnread` (~22% if unread) | Session restore immediately prioritizes active conversation and adjacent open tabs |

---

## 4. Probabilistic Model Architecture & Mathematics

### 4.1 Context Feature Representation

Each interaction occurs in a discrete, zero-PII context tuple $s$:

$$s = (\text{view}, \text{lifecycle}, \text{has\_unread}, \text{has\_dirty\_diff}, \text{explorer\_open}, \text{hover\_intent}, \text{transport}, \text{idle})$$

For transition counting, the four core semantic features pack into a single 8-bit / `u16` key:

$$c(s) = \text{view}_{[0..2]} \mid (\text{lifecycle}_{[0..2]} \ll 3) \mid (\text{has\_unread} \ll 6) \mid (\text{has\_dirty\_diff} \ll 7)$$

This keeps the conditioning state space compact ($8 \times 6 \times 2 \times 2 = 192$ possible contexts, typically 10-30 active per user), enabling rapid statistical convergence and tiny memory/disk usage.

### 4.2 Hierarchical Dirichlet-Smoothed Backoff Estimator

Let $h_{t-1}, h_{t-2} \in \text{ActionId}$ be the previous two observed actions, and let $N_k(x, a)$ denote the exponentially decayed count of observing action $a$ given key $x$ at level $k$, with total bucket mass $N_k(x) = \sum_{a'} N_k(x, a')$.

We estimate $P_4(a \mid c, h_{t-2}, h_{t-1})$ via a 4-level Dirichlet-Multinomial hierarchy:

$$
\begin{aligned}
P_0(a \mid h_{t-1}, c) &= \text{ColdStartPrior}(a \mid h_{t-1}, c) \\
P_1(a \mid c) &= \frac{N_1(c, a) + \alpha_1 P_0(a \mid h_{t-1}, c)}{N_1(c) + \alpha_1} \\
P_2(a \mid h_{t-1}, c) &= \frac{N_2(h_{t-1}, a) + \alpha_2 P_1(a \mid c)}{N_2(h_{t-1}) + \alpha_2} \\
P_3(a \mid c, h_{t-1}) &= \frac{N_3((c, h_{t-1}), a) + \alpha_3 P_2(a \mid h_{t-1}, c)}{N_3((c, h_{t-1})) + \alpha_3} \\
P_4(a \mid c, h_{t-2}, h_{t-1}) &= \frac{N_4((c, h_{t-2}, h_{t-1}), a) + \alpha_4 P_3(a \mid c, h_{t-1})}{N_4((c, h_{t-2}, h_{t-1})) + \alpha_4}
\end{aligned}
$$

With concentration parameters $\alpha_1 = 6.0$, $\alpha_2 = 5.0$, $\alpha_3 = 4.0$, $\alpha_4 = 3.0$:
- **Cold-start identity:** When all $N_k = 0$, $P_4 \equiv P_0$ exactly.
- **Exact simplex preservation:** Because $\sum_a P_0(a) = 1$, by induction $\sum_a P_k(a) = 1$ and $P_k(a) \ge 0$ at every level without renormalization artifacts.
- **Graceful backoff:** Novel trigrams fall back smoothly to contextual bigrams -> global bigrams -> context unigrams -> domain priors, while repeated 2-step and 3-step personal habits converge within 5-15 repetitions.

### 4.3 Bayesian Log-Odds Intent Lift (Unifying Hover & Sequence Prediction)

When a pointer dwell signal targets a concrete candidate $a^*$, we combine the sequence posterior $p = P_4(a^* \mid c, h_{t-2}, h_{t-1})$ with pointer intent via a bounded log-odds shift:

$$\text{logit}(P'(a^* \mid s)) = \ln\left(\frac{p}{1 - p}\right) + \beta_{\text{hover}}(\text{hover\_intent})$$

$$P'(a^* \mid s) = \sigma\left(\text{logit}(P'(a^* \mid s))\right)$$

| `HoverIntent` | Dwell Duration | $\beta_{\text{hover}}$ | Effect on $p = 0.20$ |
| --- | --- | --- | --- |
| `None` | No hover (keyboard / proactive) | `0.00` | `0.20` |
| `Brief` | `< 50 ms` sweep | `+0.35` | `0.26` |
| `Dwell` | `50 ms - 180 ms` | `+1.15` | `0.44` |
| `Sustained` | `> 180 ms` | `+2.10` | `0.67` |

This eliminates the binary split between "hover prefetch" and "predictive prefetch": both flow through the exact same probability scale, cost table, and guardrails.

### 4.4 Lazy $O(1)$ Exponential Temporal Forgetting

User workflows are non-stationary (e.g., morning PR reviews vs. afternoon multi-agent builds). Every `CountBucket` stores its `last_step: u64`. Whenever a bucket is read or updated at global step $t$, its counts are lazily scaled by:

$$\gamma^{\Delta t} = 2^{-(t - t_{\text{last}}) / H_{\text{actions}}}, \quad H_{\text{actions}} = 120$$

Across sessions, a wall-clock decay factor $2^{-\Delta t_{\text{wall}} / H_{\text{time}}}$ with $H_{\text{time}} = 7\text{ days}$ is applied on startup. Because $\sum_{k=0}^\infty \gamma^k = \frac{1}{1 - \gamma} \approx 173.6$, effective sample mass is strictly bounded, guaranteeing that a workflow regime shift overtakes stale habits within ~30-50 actions.

---

## 5. Expected-Value Utility & Budgeted Cost-Aware Scheduler

### 5.1 Decision Rule

A candidate prefetch $a$ is approved if and only if all guardrails pass AND its expected net utility exceeds the adaptive threshold $\tau$:

$$E[U(a \mid s)] = P(a \mid s) \cdot L_{\text{saved}}(a, T) \cdot w(a) - C(a, T, \lambda) > \tau$$

where:
- **Estimated Latency Saved ($L_{\text{saved}}$):**
  $$L_{\text{saved}}(a, T) = L_{\text{local}}(a) + \mathbb{I}[\text{needs\_rpc}(a)] \cdot \left(L_{\text{daemon}}(a) + \text{RTT}_{\text{ema}} + \frac{\text{bytes}(a)}{\text{bw}(T)}\right)$$
  Blended 65%/35% with an empirical per-action EMA once real navigation latencies are observed.
- **Load-Adjusted Speculative Cost ($C$):**
  $$C(a, T, \lambda) = \left(c_{\text{rpc}}(a) \cdot m_{\text{rpc}}(T) + \frac{\text{bytes}(a)}{1024} \cdot c_{\text{bw}}(a) \cdot m_{\text{bw}}(T) + c_{\text{cpu}}(a) + c_{\text{io}}(a)\right) \cdot \phi_{\text{load}}(\lambda)$$
  $$\phi_{\text{load}}(\lambda) = 1.0 + 1.5 \cdot \max\left(0, \frac{\text{RTT}_{\text{ema}}}{\text{RTT}_{\text{base}}(T)} - 1.5\right)$$

### 5.2 Per-Operation Cost & Latency Table

| Operation Class | RPC? | Daemon (ms) | Local Work (ms) | Payload (KiB) | RPC / CPU / IO Cost | Salience $w(a)$ | Cache TTL |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `SelectAgent*` | Yes | 28 | 24 | 48 | 6.0 / 3.0 / 2.0 | 1.35 | 25 s |
| `SelectWorkspace*` | Yes | 32 | 28 | 56 | 7.0 / 3.5 / 2.5 | 1.30 | 25 s |
| `LoadOlderTimeline` | Yes | 35 | 20 | 64 | 6.5 / 3.0 / 2.5 | 1.20 | 45 s |
| `OpenChanges` | Yes | 42 | 22 | 40 | 7.5 / 3.0 / 2.0 | 1.30 | 12 s |
| `OpenChangedFileDiff` | No | 0 | 24 | 0 | 0.0 / 3.2 / 0.0 | 1.25 | 20 s |
| `OpenToolDetail` | No | 0 | 18 | 0 | 0.0 / 2.5 / 0.0 | 1.05 | 30 s |
| `PreviewFile` / `OpenLinkedFile` | Yes | 16 | 18 | 32 | 5.0 / 2.5 / 1.5 | 1.15 | 20 s |
| `OpenFiles` / `ExpandDirectory` | Yes | 14 | 8 | 12 | 4.5 / 1.2 / 1.0 | 1.05 | 20 s |
| `OpenTerminal` | Yes | 20 | 10 | 16 | 5.5 / 1.5 / 0.5 | 1.15 | 15 s |
| `FocusComposer` / `Slash` / `AtMention` | Yes | 15 | 12 | 10 | 4.0 / 1.5 / 0.5 | 1.20 | 30 s |
| `OpenBoard` | Yes | 24 | 14 | 28 | 6.0 / 2.0 / 1.0 | 1.05 | 15 s |
| `OpenTasks` | Yes | 36 | 18 | 44 | 7.0 / 2.5 / 1.5 | 1.10 | 20 s |
| `OpenResources` | Yes | 48 | 16 | 36 | 8.5 / 3.5 / 2.0 | 0.95 | 10 s |
| `OpenSchedules` / `Skills` / `Plugins` / `BugReports` | Yes | 26 | 12 | 24 | 6.0 / 2.0 / 1.0 | 0.95 | 30 s |
| `OpenBrowser` / `OpenCua` | Yes | 55 | 20 | 48 | 12.0 / 5.0 / 1.0 | 0.85 | 10 s |

### 5.3 Transport-Tier Budgets

| `TransportTier` | Detection Rule | Base RTT | Throughput | $m_{\text{rpc}}$ / $m_{\text{bw}}$ | Max Inflight RPCs | Min Cooldown | RTT Circuit Break | Target Precision |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `LocalShm` | `tp3+shm://` | 0.4 ms | 256 MB/s | 0.40 / 0.25 | 2 | 150 ms | 80 ms | 35% |
| `LocalUnix` | `tp3+unix://` or local loopback WS | 1.5 ms | 96 MB/s | 0.70 / 0.50 | 2 | 200 ms | 120 ms | 38% |
| `LanWs` | Non-local direct WS / TCP | 8.0 ms | 12 MB/s | 1.50 / 1.40 | 1 | 350 ms | 320 ms | 50% |
| `RelayWs` | `relay://` or remote relay tunnel | 65.0 ms | 1.5 MB/s | 3.50 / 4.00 | 1 | 600 ms | 500 ms | 65% |

### 5.4 Mandatory Anti-Storm Guardrails

1. **Foreground RPC Preemption:** Whenever `foreground_inflight > 0`, zero background daemon-RPC prefetches are permitted. Local CPU-only prefetches (e.g. diff syntax highlighting) remain allowed only when the bounded worker queue has capacity.
2. **Bounded Concurrency:** Maximum inflight speculative RPCs is strictly capped at 2 on `LocalShm`/`LocalUnix` and 1 on `LanWs`/`RelayWs`.
3. **RTT Circuit Breaker:** If smoothed daemon RTT exceeds the tier's circuit-break threshold, speculative RPCs pause immediately (`ThrottleState::RttBackedOff`) until RTT recovers.
4. **Deduplication, TTL, & Negative Caching:** Already-warm `(ActionId, target_hash)` pairs are skipped until TTL expiry; unused expired prefetches trigger a 12 s negative-cache cooldown.
5. **Context-Change Cancellation:** Switching hosts or disconnecting calls `cancel_inflight_on_context_change()`, marking pending prefetches `Cancelled` and freeing concurrency slots.

---

## 6. Local Privacy-Preserving Metrics & Online Learning Loop

### 6.1 Privacy & Storage Guarantees

- **Zero network upload:** Transition counts, outcomes, and thresholds never leave the local machine.
- **Zero PII on disk:** `~/.hexu/ui/prefetch-model.json` stores ONLY numeric enum indices (`u8` `ActionId`, `u16` `ContextKey`, packed `u32` n-gram keys), decayed `f32` counts, scalar counters, and `tau`. No workspace names, file paths, prompts, agent IDs, or hostnames are ever persisted. In-memory target deduplication uses non-reversible ephemeral hashes (`u64`).
- **Strict disk cap:** `PersistedPrefetchModel::serialize_bounded()` enforces a hard **128 KiB** ceiling by progressively pruning lowest-mass higher-order trigram/bigram buckets before writing.
- **Atomic private writes:** Persisted via `crate::session::write_private` (`0o700` dir, `0o600` temp file, atomic `rename`, directory `fsync`), debounced to at most once every 30 s and 20 observed transitions.
- **User control:** Users can toggle Adaptive Prefetch on/off or clear all learned data immediately via **Settings -> Performance -> Reset learned model**.

### 6.2 Attribution & Self-Tuning Loop

Every issued prefetch enters a bounded 32-slot active ledger:
- **`Hit { saved_ms }`**: User triggers matching action within TTL after prefetch finished (`saved_ms = full_latency_ms`).
- **`PartialHit { saved_ms }`**: User triggers matching action while prefetch is still in flight (`saved_ms = min(elapsed_ms, full_latency_ms)`).
- **`Miss`**: Entry expires past TTL or is evicted unused; bytes/RPC count toward waste and apply negative-cache cooldown.
- **`Cancelled`**: Cancelled on host/context switch.

Over a rolling window of $W = 64$ resolved outcomes, the engine tracks:
- **Rolling Precision**: $(\text{hits} + 0.5 \cdot \text{partial\_hits}) / (\text{hits} + \text{partial\_hits} + \text{misses})$
- **Navigation Recall**: fraction of high-latency navigations served by a prefetch
- **Wasted RPC Ratio & Wasted Bytes**
- **Brier Score**: $\frac{1}{N} \sum_i (p_i - y_i)^2$
- **5-Bin Expected Calibration Error (ECE)**

**Self-Tuning Controller:** After $\ge 12$ resolved samples, if rolling precision drops below the active transport tier's target precision, `tau` tightens multiplicatively ($\tau \leftarrow \min(1.15 \cdot \tau, \tau_{\max})$); if rolling precision exceeds $\text{target} + 0.15$, `tau` gently relaxes ($\tau \leftarrow \max(0.96 \cdot \tau, \tau_{\min})$).

### 6.3 Live Observability Surfaces

- **Frame Stats HUD (`ui/frame_stats.rs`)**: Compact `Prefetch` row showing rolling hit rate and cumulative latency saved (e.g. `74% hit, 4.2s saved` or `Warming` / throttle status).
- **Help Diagnostics (`ui/help.rs`)**: Same PII-free `Prefetch` summary included in diagnostics popover and "Copy diagnostics".
- **Settings -> Performance (`ui/settings/performance.rs`)**: Toggle switch, live status line (`Status`, `Throttle`, `Threshold tau`, `Transport`), and "Reset learned model" button.

---

## 7. Simulation Benchmark Results

Deterministic trace-replay benchmarks in `hexu-ui/src/prefetch/simulation.rs` (seeded xorshift64 PRNG, verified via `cargo test --locked --lib prefetch:: -- --nocapture`) compare **Static Hover-Only** (existing 50 ms hover dwell baseline) against **Adaptive Probabilistic Prefetch** across five scenarios:

| Scenario | Transport | Static Hover Recall | Static Hover Saved | Adaptive Precision | Adaptive Recall | Adaptive Saved | Gain / Key Finding |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Review-Heavy Developer** (`JustFinished -> Changes -> Diff -> Composer -> Send`) | `LocalUnix` | 29.1% | 1,866 ms | **96.9%** | **95.6%** | **7,279 ms** | **3.9x** latency saved; Brier `0.186` |
| **Multi-Agent Orchestrator** (`Unread -> ToolDetail -> Approve -> Tasks -> Unread`) | `LocalShm` | 21.5% | 1,625 ms | **98.4%** | **97.4%** | **8,288 ms** | **5.1x** latency saved; Brier `0.168` |
| **Coding & Terminal Debugger** (`Terminal -> Files -> ExpandDir -> Preview -> @ -> Send`) | `LocalUnix` | 15.6% | 772 ms | **98.4%** | **97.2%** | **7,568 ms** | **9.8x** latency saved; Brier `0.029` |
| **Abrupt Regime Shift** (40 rounds Review -> 65 rounds Orchestrator, identical context) | `LocalUnix` | N/A | N/A | **100.0%** final | **55.6% -> 100.0%** | Adapts online | Exponential forgetting recovers full recall automatically |
| **Relay Storm + Foreground Bursts** (650 ms RTT spikes, foreground RPC bursts, brief hover sweeps) | `RelayWs` | 29.1% | 2,400 ms (`2.02 MB` waste) | **98.4%** | **54.4%** | **4,877 ms (`0 B` waste)** | **2.0x** latency saved, **100% waste reduction**, `max_inflight = 1`, **0** foreground violations |

### Key Takeaways from Trace Replay

1. **Keyboard & rapid-click workflows unlock 3.9x to 9.8x more saved latency** than static hover-only prefetch because proactive sequence prediction warms the next view immediately after the prior action completes.
2. **Exponential temporal decay handles non-stationary shifts seamlessly:** even when the UI context tuple stays identical across an abrupt workflow pivot, post-shift recall climbs from 55.6% in the first 12 actions back to 100.0% without any manual model reset.
3. **Relay anti-storm guardrails protect metered/high-RTT links:** under simulated 650 ms RTT spikes, foreground RPC bursts, and noisy pointer sweeps, the adaptive scheduler eliminates over 2 MB of speculative hover waste (`0 B` wasted), keeps background RPC concurrency strictly `<= 1`, records zero foreground preemption violations, and still doubles total latency saved over static hover.

---

## 8. Phased Rollout Roadmap

1. **Phase 1 (Implemented in companion `hexu-ui` PR):**
   - Core probabilistic engine (`src/prefetch/{model,scheduler,metrics,store,engine}.rs`), trace-replay simulation suite (`src/prefetch/simulation.rs`).
   - Wiring into `AppState` (action observation, hover telemetry registration, RTT feed, host-switch cancellation, debounced atomic local persistence).
   - Live diagnostics in Frame Stats HUD, Help popover, and Settings -> Performance (toggle + reset button).
2. **Phase 2 (Proactive Execution Expansion):**
   - Dispatch top-ranked `PrefetchDecision` recommendations on `LocalShm`/`LocalUnix` for deterministic keyboard workflows:
     - `CloseActiveTab` -> immediate warm of `redirect_after_close` target.
     - `JustFinished` + `dirty_diff` -> background `FetchCheckoutStatus` / `FetchDiff` + top changed file syntax highlight.
     - `FocusComposer` -> warm provider controls, slash/alias catalog, and workspace `@` file index.
     - Upward timeline scroll past 40% remaining buffer -> early `fetch_older` page warm.
   - Replace flat status order in `history.rs::timeline_queues` with posterior-weighted warmup ordering on `AppLaunch` and `WindowRefocus`.
3. **Phase 3 (Pointer Intent & Protocol Support):**
   - Add pointer-approach trajectory features (velocity toward sidebar/tab rail/Explorer dock) to upgrade `HoverIntent::Brief` -> `Dwell` earlier for deliberate cursor motion.
   - Add optional daemon-side low-priority hint flag on TP3 RPC frames so the daemon scheduler itself prioritizes foreground queries ahead of speculative prefetches under CPU contention.
