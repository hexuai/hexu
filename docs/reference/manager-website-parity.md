# Manager website coverage

Maps [website](../../site/index.html) + [scenes](../../site/scenes.ts) to Manager controls. Example IDs represent list/inspect outputs. Preview sensitive actions with `dryRun: true`; execute after approval with `confirm: true` (omit `dryRun`). On copy/scene changes, review coverage before updating fingerprints (parity test checks section copy, demos, themes, interactive Vibe scene; keep tool call or operator/UI reason per row).

| Website section or scene | Fingerprint | Manager coverage |
| --- | --- | --- |
| Run your coding agents in one native window | c993cdae11b4 | `manager_agents_search`, `manager_layout_action {"action":"split_right"}`, `manager_terminal_action {"action":"list"}`. Install/perf claims: product/distribution. |
| Starts in {{first-frame}} | 7bb5d07bbdcf | Excluded. Published start-time measurements. |
| Buttery smooth | ed3eaa0bdbf2 | Excluded. Published frame-time measurement; see **Signature themes**. |
| Pinned Manager | aa51e5b0bcc2 | `manager_active_ui` (focus/layout), `manager_context_snapshot` (daemon identity/plugin state), `manager_set_setting {"key":"managerPinned","value":true}` (placement). |
| Tidy your tabs by asking | 0c3e5b056efd | `manager_layout_action {"action":"list"}`, `manager_layout_action {"action":"group","agentIds":["agent-id"],"name":"Docs"}` (TPUI picks color; fix via `rename_group`/`ungroup`). |
| Always in reach | 75e77ff7593d | `manager_active_ui`, `manager_system_action {"action":"plugins"}`, `manager_resource_action {"action":"summary"}`, `manager_spydr_list`. |
| Control the workspace | 5bec028f3e1b | `manager_set_setting`, `manager_layout_action {"action":"split_right"}`, `manager_sortie_action {"action":"launch","workspaceId":"workspace-id","dryRun":true}`, `manager_views_action {"action":"timeline_open","agentId":"agent-id"}`, `manager_views_action {"action":"auto_optimize"}`, `manager_list_settings {"scope":"daemon","query":"ugit"}` (configured and effective Git settings). |
| Edit what it remembers | 9ee9c1ec4249 | `manager_memory_list`, `manager_memory_remember`, `manager_set_name`, `manager_views_action {"action":"memory_compress","dryRun":true}`. |
| Visual Ask | 80953855a867 | `manager_ui_action {"kind":"open_view","payload":{"view":"visual_ask"}}`, `manager_system_action {"action":"plugins"}` (`paseo-visual-ask`). Interactive prompts: UI. |
| Feature Tour | 97c6703d553d | Excluded. Website playback/fullscreen controls. |
| Choose your setup | 510fb2a5e880 | `manager_context_snapshot`. Install: operator. |
| TPUI, the desktop app | 3cc3805a64a2 | `manager_active_ui`. Rendering/platform details: app info. |
| The native daemon | 42185b350ed3 | `manager_system_action {"action":"tp_status"}`. Binary selection/install: operator. |
| TurboPaseo in action | eddb2335c511 | Excluded. Website demo filters. |
| Vibe Mode | 51df0cc27e7f | `manager_views_action {"action":"vibe","enabled":true}`, `manager_views_action {"action":"vibe_options","musicStyle":"Focus","syncResources":true,"potato":true}`, `manager_views_action {"action":"vibe_next_question"}`, `manager_views_action {"action":"minimize_vibe"}`. |
| Agent Arena | b05df3ad1484 | `manager_views_action {"action":"arena_inspect"}`, `manager_views_action {"action":"arena_launch","workspaceId":"workspace-id","prompt":"Compare approaches","dryRun":true}`, `manager_views_action {"action":"arena_options","scene":"pirates","sound":true,"showDuel":true}`. |
| Stroll | 255512e085c6 | `manager_views_action {"action":"stroll"}`, `manager_agent_manage {"action":"focus","agentId":"agent-id"}`. |
| Inside a Spydr run | 4b9b8e97172a | `manager_spydr_list`, `manager_views_action {"action":"spydr_timeline"}`. Canvas hover/menus: visual. |
| Split a task among workers | e516a5824cfa | `manager_spydr_action {"action":"new_run"}` (start/approve/reject need confirmation). |
| Bring your conversations along | 0fe238d1db04 | `manager_ui_action {"kind":"open_view","payload":{"view":"import_sessions"}}`, `manager_views_action {"action":"profiles"}` + `profile_select`. Batch import/profile creation: UI (selection/validation/collisions). |
| Computer Use | aeeca2809b1c | `manager_views_action {"action":"explorer","tab":"cua"}`. Take/hand back input: interactive CUA controls. |
| Agent Graph | bfd3350a3df9 | `manager_ui_action {"kind":"open_view","payload":{"view":"agent_graph"}}`, `manager_set_setting {"key":"agentGraphMode","value":"guild"}`, `manager_views_action {"action":"graph_classic","dimension":"2d","replay":true}`. |
| Find a past chat | 8cc65a20359d | `manager_agents_search {"query":"checkout","openBeside":true}`. |
| Local dictation | 3ffec3cca57d | `manager_set_setting {"key":"spaceHoldDictationDelayMs","value":50}`, `manager_views_action {"action":"dictation_start","dryRun":true}`, `manager_views_action {"action":"dictation_stop"}`. Model installer & Vibe/Manager mic: UI. |
| Let agents talk to each other | c43cf24bf3a0 | `manager_views_action {"action":"board_read","workspaceId":"workspace-id"}`, confirmed `manager_views_action {"action":"board_post","workspaceId":"workspace-id","text":"Update","dryRun":true}`. Pinning/unread nav: board UI. |
| Subscriptions and their limits | 6bfd72c019c6 | `manager_subscriptions_action {"action":"usage"}`, guarded switch for routing. |
| Find work that needs you | 6c1542e64867 | `manager_inbox_list`, `manager_inbox_action {"action":"next_attention"}`, `manager_ui_action {"kind":"open_view","payload":{"view":"map"}}`, `manager_views_action {"action":"explorer","tab":"tasks"}`, `manager_views_action {"action":"focus_set","focusSet":"name"}`, `manager_layout_action {"action":"order_pinned_workspaces","sortBy":"name","dryRun":true}`. |
| Manage plugins and skills | 21cb17e0efc6 | `manager_system_action {"action":"plugins"}`, `manager_system_action {"action":"skills"}`. Source review/installs/skill updates: UI (permissions/backups visible). |
| MicroVM Isolation | cbc8211b2a73 | `manager_microvm_action {"action":"inspect"}` (settings/limits; suspend/resume by workspace ID). |
| Schedules and heartbeats | b163c6317cfd | `manager_schedule_action {"action":"list"}` (create/pause/`run_once`). |
| Sweep idle workspaces | dba8ceed6eb6 | `manager_views_action {"action":"sweep_list"}`, keep/snooze/guarded archive. Status filter & undo: Sweep UI. |
| Quake-style Quick Terminal | 3d1a9ee87673 | `manager_terminal_action {"action":"quick"}` (command execution needs confirmation). |
| Unified split panes | 970be22a90e5 | `manager_layout_action {"action":"split_right"}`, focus/swap/maximize, `manager_layout_action {"action":"resize_split","ratio":0.6}`. |
| Vertical tabs and tab groups | 1bc61f5ae5e8 | `manager_layout_action {"action":"toggle_tabs"}`, group actions, `manager_layout_action {"action":"order_tabs","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"order_groups","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"set_group_color","groupId":"group-id","color":"slate"}`, `manager_layout_action {"action":"set_group_collapsed","groupId":"group-id","collapsed":true}`. |
| Remote terminals | 38b9c0a7e3bd | `manager_terminal_action {"action":"list_ports"}`, guarded forward/reverse. Reconnect & OSC 133: terminal. |
| Drop a file into a remote shell | a392fa6edf12 | `manager_set_setting {"key":"clipboardSync.enabled","value":true}`. Drag/paste need user local file handles that Manager does not receive. |
| Roam between networks | 8937d9a2e1bc | `manager_system_action {"action":"hosts"}`, guarded switch. SSH tunnels & byte resume: transport. |
| Execution Timeline | 0fac489928c4 | `manager_views_action {"action":"timeline_inspect","agentId":"agent-id"}` (finds prompt and span row IDs), then `timeline_open`/`timeline_jump` (older history must load in chat first). |
| Bug triage | 7e83f0ce920e | `manager_views_action {"action":"cases"}`, `manager_views_action {"action":"bug_triage_start","caseId":"case-id","dryRun":true}`, `manager_views_action {"action":"bug_triage_follow","caseId":"case-id"}`. Issue/PR publishing: case review UI. |
| Review what agents changed | 68f2b92fd890 | `manager_views_action {"action":"review_open","agentId":"agent-id"}`, `review_stage`, confirmed `review_send`, `manager_inbox_action {"action":"next_attention"}` (stage on loaded diff; confirm exact draft). |
| Explore the workspace | c432a5a2a8d3 | `manager_views_action {"action":"explorer","tab":"files"}`, `manager_views_action {"action":"review_turn","agentId":"agent-id"}` (recorded tool edits), `manager_views_action {"action":"explorer","tab":"disk"}`, `manager_terminal_action {"action":"list_ports"}`. |
| Sortie cockpit | 6aa71a4763c4 | `manager_sortie_sessions {"branch":"main"}`, `manager_views_action {"action":"sortie_stats","sessionIds":["20261230-123456"],"dryRun":true}` (may wake VMs), `manager_views_action {"action":"sortie_open","dryRun":true}`. Charts/Libvirt details: cockpit. |
| Auto-optimize | 062fd33c66c9 | `manager_views_action {"action":"auto_optimize"}`, `manager_resource_action {"action":"qos_log","outcome":"restored","limit":15}`, `manager_resource_action {"action":"qos_restore","agentId":"agent-id","dryRun":true}`. |
| Frame Timing | b21c544930e6 | `manager_set_setting {"key":"maxFps","value":360}`, `manager_set_setting {"key":"animateInterface","value":false}`, `manager_set_setting {"key":"vsync","value":false}`. Timing popup: local frame HUD. |
| Check a host before switching | d0ea5d29938e | `manager_system_action {"action":"hosts"}`, `manager_system_action {"action":"switch_host","hostId":"saved-host-id","dryRun":true}`. |
| See where disk space goes | 2426ec05de02 | `manager_resource_action {"action":"inspect"}` (disks/DB/scratch, CPU/disk limits), `manager_list_settings {"scope":"daemon","query":"workspace"}`, `manager_set_setting {"scope":"daemon","key":"workspace-memory","value":"4G","dryRun":true}`. No per-workspace disk cap. |
| Track usage and spending | 2cb73627f137 | `manager_statistics {"range":"7d","groupBy":"model"}` (read-only local `statistics.db`, no TPUI needed), `manager_ui_action {"kind":"open_view","payload":{"view":"statistics"}}`, `manager_views_action {"action":"usage_summary","days":7}`, `manager_set_setting {"key":"budgets.tokens","value":10000}` / `budgets.usd`. Plotted breakdown: Statistics. |
| Reload the daemon | 303bc9384fbe | Excluded. Live worker reload/stop affects running agents; lifecycle/service commands: operator (see diagnostics below). |
| Signature themes | 7f3fa630904c | `manager_set_setting {"key":"theme","value":"auto"}`. Swatches: demos. |
| Try one before you switch | e058c35f4aed | `manager_set_setting {"key":"theme","value":"windows2000"}`. Hover previews: local UI. |
| Zen Mode | 358f38170875 | `manager_views_action {"action":"zen","enabled":true}` (`false` disables). |
| Frame time with 500 tabs | 9dc77caf5e2e | Excluded. Published benchmarks. |
| Startup and memory | 9bd61f8da4fa | Excluded. Published startup/memory comparisons. |
| Install | 96f4e1d10f81 | Excluded. Modifies host; installer workflow. |
| Install for Linux x64 macOS Windows x64 | 8b740d577240 | Excluded. Native package install: operator. |
| Direct downloads | d1b3ab8b498d | Excluded. Manual download artifacts. |
| TurboPaseo | 7e6dc5698525 | Excluded. Distribution choice/install: operator. |
| tp | 746fd5c09e87 | `manager_system_action {"action":"tp_status"}`, `manager_system_action {"action":"tp_doctor"}`, `manager_system_action {"action":"tp_update_check"}`, `manager_system_action {"action":"tp_migrate_preview"}`. Applying updates/migrations: operator. |
| paseo-tp | 0a940ff4e259 | Excluded. Installing daemon runtime: operator. |
| TPUI with the daemon you have | 891ac42c270e | `manager_system_action {"action":"hosts"}`. Manual registration/pairing: TPUI input. |
| From source | 128e569860fc | Excluded. Source build/install: repo workflow. |
| Documentation | 3c322b3780a6 | Excluded. Website doc links. |
| Take your agents for a walk | 3a3b45b903c1 | Excluded. Closing image links to install; see **Stroll**. |
| Demo manager | b9703c36b5f7 | See **Pinned Manager**. |
| Demo organize-tabs | 5b3caf40996f | See **Tidy your tabs by asking**. |
| Demo dictation | 14e768ca06e3 | See **Local dictation**. |
| Demo hosts | c71e694fdb30 | See **Check a host before switching**. |
| Demo past-chat | cff47fdd684d | See **Find a past chat**. |
| Demo tab-groups | f74a1ce157c2 | See **Vertical tabs and tab groups**. |
| Demo vibe | c74f1b9dd1e1 | See **Vibe Mode**. |
| Demo cua | 4f18e6529a3f | See **Computer Use**. |
| Demo split | 0f268b650a19 | See **Unified split panes**. |
| Demo quick-terminal | 29be3aedf29e | See **Quake-style Quick Terminal**. |
| Demo timeline | 32d0eed87c04 | See **Execution Timeline**. |
| Demo ports | 06bf027f4ab6 | See **Remote terminals**. |
| Demo upload | 54846fa91142 | See **Drop a file into a remote shell**. |
| Demo roam | 6ff4d8a6aa41 | See **Roam between networks**. |
| Demo microvm | 008d524f1059 | See **MicroVM Isolation**. |
| Demo board | ab31d6754e16 | See **Let agents talk to each other**. |
| Demo sweep | aa752dda8b6d | See **Sweep idle workspaces**. |
| Demo schedules | f14c5c1e26b5 | See **Schedules and heartbeats**. |
| Demo explorer | 8b4f1b15ce21 | See **Explore the workspace**. |
| Demo stroll | 171ab1f1f6ad | See **Stroll**. |
| Demo graph | f990c460d151 | See **Agent Graph**. |
| Demo arena | 7f68035ac5ec | See **Agent Arena**. |
| Demo spydr | 2038a12a7240 | See **Split a task among workers**. |
| Demo spydr-timeline | bcb10e4dd42c | See **Inside a Spydr run**. |
| Demo sortie | 81da899f9062 | See **Sortie cockpit**. |
| Demo triage | 48be06aab904 | See **Bug triage**. |
| Demo resources | 944384bdb7a3 | See **Auto-optimize**. |
| Demo reload | 06affe40f15b | See **Reload the daemon**. |
| Demo frame-timing | cefa2ebb91a2 | See **Frame Timing**. |
| Demo themes | 414c104f2188 | See **Try one before you switch**. |
| Demo zen | 5476651341e7 | See **Zen Mode**. |
| Theme macos9 | 8d7661422071 | See **Signature themes**. |
| Theme vista-aero | 10e91415991f | See **Signature themes**. |
| Theme liquid-glass | 4661b846574b | See **Signature themes**. |
| Theme winxp | a1f6dd956060 | See **Signature themes**. |
| Theme win2k | db18eea31bf7 | See **Signature themes**. |
| Theme light | f47240818dac | See **Signature themes**. |
| Theme dark | 0781e39a55ad | See **Signature themes**. |
| Interactive Vibe scene | 433d2874f511 | See **Vibe Mode**. |
