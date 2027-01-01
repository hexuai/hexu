# Manager website coverage

Manager controls for [hexu.ai](https://hexu.ai/) ([source](https://github.com/hexuai/hexu.ai)). Replace example IDs with list or inspect results. Preview sensitive actions with `dryRun: true`. **Only after user authorization**, omit dryRun and set `confirm: true`.

Recheck affected rows after copy or scene changes. Document a tested call or explicit UI/operator exclusion. The coverage test validates tool names and arguments.

| Website section or scene | Manager coverage |
| --- | --- |
| Run your coding agents in one native window | `manager_agents_search`, `manager_layout_action {"action":"split_right"}`, `manager_terminal_action {"action":"list"}`. Inspect model, effort, mode and provider options with `manager_builtin_action {"action":"runtime","agentId":"agent-id"}`. |
| Starts in {{first-frame}} | Excluded. Published startup measurements. |
| Buttery smooth | Excluded. Published frame time. See **Signature themes** for controls. |
| Pinned Manager | `manager_active_ui` (focus/layout), `manager_context_snapshot` (daemon identity/plugin state), `manager_set_setting {"key":"managerPinned","value":true}` (placement). |
| Tidy your tabs by asking | `manager_layout_action {"action":"list"}` lists tabs. Call `manager_layout_action {"action":"group","agentIds":["agent-id"],"name":"Docs"}` per group. `hexu-ui` chooses colors. Correct with rename_group or ungroup. |
| Always in reach | `manager_active_ui`, `manager_system_action {"action":"plugins"}`, `manager_resource_action {"action":"summary"}` and `manager_hive_list`. |
| Control the workspace | `manager_set_setting`, `manager_layout_action {"action":"split_right"}`, `manager_sortie_action {"action":"launch","workspaceId":"workspace-id","dryRun":true}`, `manager_views_action {"action":"timeline_open","agentId":"agent-id"}` and `manager_views_action {"action":"auto_optimize"}`. Call `manager_list_settings {"scope":"daemon","query":"ugit"}` for configured and effective Git settings. |
| Edit what it remembers | `manager_memory_list`, `manager_memory_remember`, `manager_set_name`, and `manager_views_action {"action":"memory_compress","dryRun":true}`. |
| Visual Ask | `manager_ui_action {"kind":"open_view","payload":{"view":"visual_ask"}}` opens the Playground. `manager_system_action {"action":"plugins"}` inspects `visual-ask`. Prompts stay interactive in Visual Ask. |
| Feature Tour | Excluded. Website controls playback and fullscreen. |
| Choose your setup | `manager_context_snapshot` identifies the attached daemon. Operators install it. |
| `hexu-ui`, the desktop app | `manager_active_ui` inspects the window. Rendering and platform details describe the app. |
| The native daemon | `manager_system_action {"action":"hexu_status"}` reports status. Operators choose and install binaries. |
| hexu in action | Excluded. Website topics filter demos. |
| Vibe Mode | `manager_views_action {"action":"vibe","enabled":true}`, `manager_views_action {"action":"vibe_options","musicStyle":"Focus","syncResources":true,"potato":true}`, `manager_views_action {"action":"vibe_next_question"}` and `manager_views_action {"action":"minimize_vibe"}`. |
| Agent Arena | `manager_views_action {"action":"arena_inspect"}`, `manager_views_action {"action":"arena_launch","workspaceId":"workspace-id","prompt":"Compare approaches","dryRun":true}` and `manager_views_action {"action":"arena_options","scene":"pirates","sound":true,"showDuel":true}`. |
| Stroll | `manager_views_action {"action":"stroll"}`, then `manager_agent_manage {"action":"focus","agentId":"agent-id"}` for the associated chat. |
| Inside a Hive run | `manager_hive_list` and `manager_views_action {"action":"hive_timeline"}`. Canvas hover and menus require UI. |
| Split a task among workers | `manager_hive_action {"action":"new_run"}`, then explicitly confirm start, approve or reject. |
| Bring your conversations along | `manager_builtin_action {"action":"import_list","dryRun":true}`, then import_sessions by selected IDs. `manager_builtin_action {"action":"profiles"}`, then create_profile, update_profile or delete_profile by profileId. |
| Computer Use | `manager_views_action {"action":"explorer","tab":"cua"}` opens preview. Use interactive Computer Use controls to take or return desktop input. |
| Agent Graph | `manager_ui_action {"kind":"open_view","payload":{"view":"agent_graph"}}` opens Graph. `manager_set_setting {"key":"agentGraphMode","value":"guild"}` changes style. `manager_views_action {"action":"graph_classic","dimension":"2d","replay":true}` controls Classic and replay. |
| Find a past chat | `manager_agents_search {"query":"checkout","openBeside":true}`. |
| Local dictation | `manager_set_setting {"key":"spaceHoldDictationDelayMs","value":50}`, `manager_views_action {"action":"dictation_start","dryRun":true}` or `manager_views_action {"action":"dictation_stop"}` for chat. `manager_builtin_action {"action":"speech_models"}`, then install_model, select_model or remove_model. Active microphone controls stay local. |
| Let agents talk to each other | `manager_views_action {"action":"board_read","workspaceId":"workspace-id"}`. Preview `manager_views_action {"action":"board_post","workspaceId":"workspace-id","text":"Update","dryRun":true}` before confirming. Use board_reply with parentId, board_pin/board_unpin/board_delete with postId. |
| Subscriptions and their limits | `manager_subscriptions_action {"action":"usage"}` and confirm switch, enable, disable, clear_cooldown, next_agent, clear_next_agent or refresh_usage. |
| Find work that needs you | `manager_inbox_list`, `manager_inbox_action {"action":"next_attention"}`, `manager_ui_action {"kind":"open_view","payload":{"view":"map"}}`, `manager_views_action {"action":"explorer","tab":"tasks"}`, and `manager_views_action {"action":"focus_set","focusSet":"name"}`. Manage membership with `manager_builtin_action {"action":"focus_sets"}` and create_focus_set, update_focus_set or delete_focus_set. Reorder pinned workspaces with `manager_layout_action {"action":"order_pinned_workspaces","sortBy":"name","dryRun":true}`. |
| Manage plugins and skills | `manager_system_action {"action":"plugins"}` and `manager_system_action {"action":"skills"}` for installed inventory. [Discover and install repository plugins](../guides/external-plugins.md#manager) with confirmation. Call `manager_plugin_actions {"action":"list"}` for client and server actions. See [installed plugin controls](../../plugins/manager/README.md#installed-plugins). Call `manager_builtin_action {"action":"reconcile_skills","dryRun":true}` for daemon skills. |
| MicroVM Isolation | `manager_microvm_action {"action":"inspect"}` checks support/settings. Configure limits there. Suspend or resume by workspace ID. |
| Schedules and heartbeats | `manager_schedule_action {"action":"list"}` or create, pause and run_once. |
| Sweep idle workspaces | `manager_views_action {"action":"sweep_list"}`, keep, snooze or guarded archive. Status filters and undo stay in Sweep. |
| Quake-style Quick Terminal | `manager_terminal_action {"action":"quick"}`. Confirm command execution. |
| Unified split panes | `manager_layout_action {"action":"split_right"}`, focus, swap and maximize. Size the divider with `manager_layout_action {"action":"resize_split","ratio":0.6}`. |
| Vertical tabs and tab groups | `manager_layout_action {"action":"toggle_tabs"}` and group management actions. Call `manager_layout_action {"action":"order_tabs","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"order_groups","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"set_group_color","groupId":"group-id","color":"slate"}` or `manager_layout_action {"action":"set_group_collapsed","groupId":"group-id","collapsed":true}`. |
| Remote terminals | `manager_terminal_action {"action":"list_ports"}`, guarded forward/reverse. Terminal handles reconnect and OSC 133 indicators. |
| Drop a file into a remote shell | `manager_set_setting {"key":"clipboardSync.enabled","value":true}` opts in. Drag/paste require local file handles unavailable to Manager. |
| Roam between networks | `manager_system_action {"action":"hosts"}`, guarded switch for registered hosts. Transport handles SSH tunnels and byte resume. |
| Execution Timeline | Load older history in `hexu-ui` chat first. `manager_views_action {"action":"timeline_inspect","agentId":"agent-id"}` returns prompt/span row IDs for timeline_open or timeline_jump. |
| Bug triage | `manager_views_action {"action":"cases"}`, `manager_views_action {"action":"bug_triage_start","caseId":"case-id","dryRun":true}`, `manager_views_action {"action":"bug_triage_follow","caseId":"case-id"}`. Publish issues and PRs in case review. |
| Review what agents changed | `manager_views_action {"action":"review_open","agentId":"agent-id"}`, review_stage on a loaded workspace diff, then confirm exact draft before review_send. `manager_inbox_action {"action":"next_attention"}`. |
| Explore the workspace | `manager_views_action {"action":"explorer","tab":"files"}`, `manager_views_action {"action":"review_turn","agentId":"agent-id"}`, `manager_views_action {"action":"explorer","tab":"disk"}` and `manager_terminal_action {"action":"list_ports"}`. Turn edits reflect recorded tool edits. |
| Sortie cockpit | `manager_sortie_sessions {"branch":"main"}`, `manager_views_action {"action":"sortie_stats","sessionIds":["20261230-123456"],"dryRun":true}`, `manager_views_action {"action":"sortie_open","dryRun":true}`. Stats may wake machines. Cockpit retains rolling charts and saved Libvirt hardware details. |
| Auto-optimize | `manager_views_action {"action":"auto_optimize"}`, `manager_resource_action {"action":"qos_log","outcome":"restored","limit":15}` and `manager_resource_action {"action":"qos_restore","agentId":"agent-id","dryRun":true}`. |
| Frame Timing | `manager_set_setting {"key":"maxFps","value":360}`, `manager_set_setting {"key":"animateInterface","value":false}`, `manager_set_setting {"key":"vsync","value":false}`. Timing popup requires local HUD. |
| Check a host before switching | `manager_system_action {"action":"hosts"}` and `manager_system_action {"action":"switch_host","hostId":"saved-host-id","dryRun":true}`. |
| See where disk space goes | `manager_builtin_action {"action":"cleanup_scan"}` → cleanup_targets → confirmed cleanup_prune. `manager_resource_action {"action":"inspect"}` covers disks, database and scratch. Use resource actions for CPU/disk limits. Supported containment settings use `manager_list_settings {"scope":"daemon","query":"workspace"}` and `manager_set_setting {"scope":"daemon","key":"workspace-memory","value":"4G","dryRun":true}`. No per-workspace disk cap in `hexu-ui`. |
| Track usage and spending | `manager_statistics {"range":"7d","groupBy":"model"}` reads local `statistics.db` without a `hexu-ui` window (read-only). `manager_ui_action {"kind":"open_view","payload":{"view":"statistics"}}` opens Statistics for plots. `manager_views_action {"action":"usage_summary","days":7}` summarizes the live window. Set budgets with `manager_set_setting {"key":"budgets.tokens","value":10000}` or budgets.usd. |
| Reload the daemon | Excluded. Operators install services and manage daemon lifecycle. Stopping or replacing workers risks active agents. See hexu CLI diagnostics below. |
| Signature themes | `manager_set_setting {"key":"theme","value":"auto"}`. Website swatches demonstrate themes. |
| Try one before you switch | `manager_set_setting {"key":"theme","value":"windows2000"}` applies a theme. Hover previews stay local. |
| Zen Mode | `manager_views_action {"action":"zen","enabled":true}`. Set enabled to false to exit. |
| Frame time with 500 tabs | Excluded. Published benchmark. |
| Startup and memory | Excluded. Published startup and memory measurements. |
| Install | Excluded. Installer modifies the host. |
| Install for Linux x64 macOS Windows x64 | Excluded. Operators install native packages. |
| Direct downloads | Excluded. Manual installation artifacts. |
| hexu | Excluded. Operators choose and install distributions. |
| hexu CLI | `manager_system_action {"action":"hexu_status"}`, `manager_system_action {"action":"hexu_doctor"}`, `manager_system_action {"action":"hexu_update_check"}`, and `manager_system_action {"action":"hexu_migrate_preview"}`. Applying updates or migration changes stays with the operator. |
| `hexu-server` | Excluded. Operators install alternative runtimes. |
| `hexu-ui` with the daemon you have | `manager_system_action {"action":"hosts"}` lists saved connections. Registration and pairing require user connection details in `hexu-ui`. |
| From source | Excluded. Repository builds and installs from source. |
| Documentation | Excluded. Website navigation. |
| Take your agents for a walk | Excluded. Closing image links to installation and depicts **Stroll**. |
| Demo manager | See **Pinned Manager**. |
| Demo organize-tabs | See **Tidy your tabs by asking**. |
| Demo dictation | See **Local dictation**. |
| Demo hosts | See **Check a host before switching**. |
| Demo past-chat | See **Find a past chat**. |
| Demo tab-groups | See **Vertical tabs and tab groups**. |
| Demo vibe | See **Vibe Mode**. |
| Demo cua | See **Computer Use**. |
| Demo split | See **Unified split panes**. |
| Demo quick-terminal | See **Quake-style Quick Terminal**. |
| Demo timeline | See **Execution Timeline**. |
| Demo ports | See **Remote terminals**. |
| Demo upload | See **Drop a file into a remote shell**. |
| Demo roam | See **Roam between networks**. |
| Demo microvm | See **MicroVM Isolation**. |
| Demo board | See **Let agents talk to each other**. |
| Demo sweep | See **Sweep idle workspaces**. |
| Demo schedules | See **Schedules and heartbeats**. |
| Demo explorer | See **Explore the workspace**. |
| Demo stroll | See **Stroll**. |
| Demo graph | See **Agent Graph**. |
| Demo arena | See **Agent Arena**. |
| Demo spydr | See **Split a task among workers**. |
| Demo spydr-timeline | See **Inside a Hive run**. |
| Demo sortie | See **Sortie cockpit**. |
| Demo triage | See **Bug triage**. |
| Demo resources | See **Auto-optimize**. |
| Demo reload | See **Reload the daemon**. |
| Demo frame-timing | See **Frame Timing**. |
| Demo themes | See **Try one before you switch**. |
| Demo zen | See **Zen Mode**. |
| Theme macos9 | See **Signature themes**. |
| Theme vista-aero | See **Signature themes**. |
| Theme liquid-glass | See **Signature themes**. |
| Theme winxp | See **Signature themes**. |
| Theme win2k | See **Signature themes**. |
| Theme light | See **Signature themes**. |
| Theme dark | See **Signature themes**. |
| Interactive Vibe scene | See **Vibe Mode**. |
