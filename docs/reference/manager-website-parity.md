# Manager website coverage

Use this reference to find Manager controls for features advertised on
[hexu.ai](https://hexu.ai/). Its source is in [maci0/hexu.ai](https://github.com/maci0/hexu.ai).
Example IDs stand for IDs returned by the corresponding list or inspect action.
Preview sensitive actions with `dryRun: true`. Execute only after the user authorizes
the action, using `confirm: true` with dryRun omitted.

When website copy or scenes change, check the affected coverage decision. Keep a real
tool call or an explicit operator or UI reason for each entry. The coverage test checks
each tool name and its arguments against the Manager.

| Website section or scene | Manager coverage |
| --- | --- |
| Run your coding agents in one native window | Use `manager_agents_search`, `manager_layout_action {"action":"split_right"}` and `manager_terminal_action {"action":"list"}`. Inspect model, effort, mode and provider options with `manager_builtin_action {"action":"runtime","agentId":"agent-id"}`. |
| Starts in {{first-frame}} | Excluded. The start times are published measurements. |
| Buttery smooth | Excluded. The frame time is a published measurement. See **Signature themes** for theme control. |
| Pinned Manager | Use `manager_active_ui` for focus and layout, `manager_context_snapshot` for daemon identity and plugin state, and `manager_set_setting {"key":"managerPinned","value":true}` for placement. |
| Tidy your tabs by asking | Use `manager_layout_action {"action":"list"}` for the open tabs, then `manager_layout_action {"action":"group","agentIds":["agent-id"],"name":"Docs"}` for each group. `hexu-ui` picks the color. Correct a result with rename_group or ungroup. |
| Always in reach | Use `manager_active_ui`, `manager_system_action {"action":"plugins"}`, `manager_resource_action {"action":"summary"}` and `manager_hive_list`. |
| Control the workspace | Use `manager_set_setting`, `manager_layout_action {"action":"split_right"}`, `manager_sortie_action {"action":"launch","workspaceId":"workspace-id","dryRun":true}`, `manager_views_action {"action":"timeline_open","agentId":"agent-id"}` and `manager_views_action {"action":"auto_optimize"}`. Use `manager_list_settings {"scope":"daemon","query":"ugit"}` for configured and effective Git settings. |
| Edit what it remembers | Use `manager_memory_list`, `manager_memory_remember`, `manager_set_name`, and `manager_views_action {"action":"memory_compress","dryRun":true}`. |
| Visual Ask | Use `manager_ui_action {"kind":"open_view","payload":{"view":"visual_ask"}}` to open the Visual Ask Playground and `manager_system_action {"action":"plugins"}` to inspect `paseo-visual-ask`. Interactive visual prompts stay in the Visual Ask UI. |
| Feature Tour | Excluded. Playback and fullscreen controls belong to the website. |
| Choose your setup | Use `manager_context_snapshot` to identify the attached daemon. Installation remains an operator task. |
| `hexu-ui`, the desktop app | Use `manager_active_ui` for the current window. Rendering and platform details describe the application. |
| The native daemon | Use `manager_system_action {"action":"hexu_status"}` for runtime status. Selecting and installing the daemon binary is an operator task. |
| hexu in action | Excluded. The topic buttons filter website demonstrations. |
| Vibe Mode | Use `manager_views_action {"action":"vibe","enabled":true}`, `manager_views_action {"action":"vibe_options","musicStyle":"Focus","syncResources":true,"potato":true}`, `manager_views_action {"action":"vibe_next_question"}` and `manager_views_action {"action":"minimize_vibe"}`. |
| Agent Arena | Use `manager_views_action {"action":"arena_inspect"}`, `manager_views_action {"action":"arena_launch","workspaceId":"workspace-id","prompt":"Compare approaches","dryRun":true}` and `manager_views_action {"action":"arena_options","scene":"pirates","sound":true,"showDuel":true}`. |
| Stroll | Use `manager_views_action {"action":"stroll"}` and `manager_agent_manage {"action":"focus","agentId":"agent-id"}` to open the associated chat. |
| Inside a Hive run | Use `manager_hive_list` and `manager_views_action {"action":"hive_timeline"}`. Canvas hover and context menus are visual interactions. |
| Split a task among workers | Use `manager_hive_action {"action":"new_run"}`, then start, approve or reject with explicit confirmation. |
| Bring your conversations along | Use `manager_builtin_action {"action":"import_list","dryRun":true}` then import_sessions with selected IDs. List `manager_builtin_action {"action":"profiles"}` and use create_profile, update_profile or delete_profile by profileId. |
| Computer Use | Use `manager_views_action {"action":"explorer","tab":"cua"}` to open the preview. Taking or handing back desktop input requires the interactive Computer Use controls, which own the active desktop session. |
| Agent Graph | Use `manager_ui_action {"kind":"open_view","payload":{"view":"agent_graph"}}`, `manager_set_setting {"key":"agentGraphMode","value":"guild"}` for graph styles, or `manager_views_action {"action":"graph_classic","dimension":"2d","replay":true}` for Classic and replay. |
| Find a past chat | Use `manager_agents_search {"query":"checkout","openBeside":true}`. |
| Local dictation | Use `manager_set_setting {"key":"spaceHoldDictationDelayMs","value":50}` and `manager_views_action {"action":"dictation_start","dryRun":true}` or `manager_views_action {"action":"dictation_stop"}` for regular chat recording. Use `manager_builtin_action {"action":"speech_models"}` then install_model, select_model or remove_model. Active session microphone controls stay local. |
| Let agents talk to each other | Use `manager_views_action {"action":"board_read","workspaceId":"workspace-id"}` and confirmed `manager_views_action {"action":"board_post","workspaceId":"workspace-id","text":"Update","dryRun":true}`. Use board_reply with parentId or board_pin, board_unpin and board_delete with postId. |
| Subscriptions and their limits | Use `manager_subscriptions_action {"action":"usage"}` and confirm switch, enable, disable, clear_cooldown, next_agent, clear_next_agent or refresh_usage. |
| Find work that needs you | Use `manager_inbox_list`, `manager_inbox_action {"action":"next_attention"}`, `manager_ui_action {"kind":"open_view","payload":{"view":"map"}}`, `manager_views_action {"action":"explorer","tab":"tasks"}`, and `manager_views_action {"action":"focus_set","focusSet":"name"}`. Manage membership with `manager_builtin_action {"action":"focus_sets"}` and create_focus_set, update_focus_set or delete_focus_set. Reorder pinned workspaces with `manager_layout_action {"action":"order_pinned_workspaces","sortBy":"name","dryRun":true}`. |
| Manage plugins and skills | Use `manager_system_action {"action":"plugins"}` and `manager_system_action {"action":"skills"}` for installed inventory. [Discover and install repository plugins](../guides/external-plugins.md#manager) with confirmation. Use `manager_plugin_actions {"action":"list"}` for client and server actions. See [installed plugin controls](../../plugins/paseo-manager/README.md#installed-plugins). Use `manager_builtin_action {"action":"reconcile_skills","dryRun":true}` for daemon skills. |
| MicroVM Isolation | Use `manager_microvm_action {"action":"inspect"}` for support and settings. Configure limits in that tool and suspend or resume using a workspace ID. |
| Schedules and heartbeats | Use `manager_schedule_action {"action":"list"}` or its create, pause and run_once actions. |
| Sweep idle workspaces | Use `manager_views_action {"action":"sweep_list"}`, keep, snooze or guarded archive. The workspace status filter and local undo stack are in Sweep. |
| Quake-style Quick Terminal | Use `manager_terminal_action {"action":"quick"}`; command execution requires confirmation. |
| Unified split panes | Use `manager_layout_action {"action":"split_right"}`, focus, swap and maximize. Size the divider with `manager_layout_action {"action":"resize_split","ratio":0.6}`. |
| Vertical tabs and tab groups | Use `manager_layout_action {"action":"toggle_tabs"}` and group management actions. Use `manager_layout_action {"action":"order_tabs","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"order_groups","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"set_group_color","groupId":"group-id","color":"slate"}` or `manager_layout_action {"action":"set_group_collapsed","groupId":"group-id","collapsed":true}`. |
| Remote terminals | Use `manager_terminal_action {"action":"list_ports"}` and the guarded forward and reverse actions. Reconnect and OSC 133 status indicators are handled by the terminal. |
| Drop a file into a remote shell | Use `manager_set_setting {"key":"clipboardSync.enabled","value":true}` to opt in. Drag and paste need user-supplied local file handles that Manager does not receive. |
| Roam between networks | Use `manager_system_action {"action":"hosts"}` and the guarded switch action for existing registrations. SSH tunnel creation and byte resume are transport operations. |
| Execution Timeline | Use `manager_views_action {"action":"timeline_inspect","agentId":"agent-id"}` to find prompt and span row IDs, then timeline_open or timeline_jump. History older than `hexu-ui`'s loaded rows must first be loaded in the chat. |
| Bug triage | Use `manager_views_action {"action":"cases"}`, `manager_views_action {"action":"bug_triage_start","caseId":"case-id","dryRun":true}`, and `manager_views_action {"action":"bug_triage_follow","caseId":"case-id"}`. Issue and pull request publishing remain in the case review UI. |
| Review what agents changed | Use `manager_views_action {"action":"review_open","agentId":"agent-id"}`, review_stage and confirmed review_send, plus `manager_inbox_action {"action":"next_attention"}`. Stage against a loaded workspace diff and confirm the exact draft text before sending. |
| Explore the workspace | Use `manager_views_action {"action":"explorer","tab":"files"}`, `manager_views_action {"action":"review_turn","agentId":"agent-id"}`, `manager_views_action {"action":"explorer","tab":"disk"}` and `manager_terminal_action {"action":"list_ports"}`. Turn edits reflect recorded tool edits. |
| Sortie cockpit | Use `manager_sortie_sessions {"branch":"main"}`, `manager_views_action {"action":"sortie_stats","sessionIds":["20261230-123456"],"dryRun":true}` and `manager_views_action {"action":"sortie_open","dryRun":true}`. Stats can wake machines. Rolling charts and saved Libvirt hardware details remain in the cockpit. |
| Auto-optimize | Use `manager_views_action {"action":"auto_optimize"}`, `manager_resource_action {"action":"qos_log","outcome":"restored","limit":15}` and `manager_resource_action {"action":"qos_restore","agentId":"agent-id","dryRun":true}`. |
| Frame Timing | Use `manager_set_setting {"key":"maxFps","value":360}`, `manager_set_setting {"key":"animateInterface","value":false}` and `manager_set_setting {"key":"vsync","value":false}`. The timing popup requires the local frame HUD. |
| Check a host before switching | Use `manager_system_action {"action":"hosts"}` and `manager_system_action {"action":"switch_host","hostId":"saved-host-id","dryRun":true}`. |
| See where disk space goes | Use `manager_builtin_action {"action":"cleanup_scan"}` then cleanup_targets and confirmed cleanup_prune. Use `manager_resource_action {"action":"inspect"}` for disks, database and scratch, and its CPU and disk limit actions. Use `manager_list_settings {"scope":"daemon","query":"workspace"}` and `manager_set_setting {"scope":"daemon","key":"workspace-memory","value":"4G","dryRun":true}` for supported containment settings. `hexu-ui` has no per-workspace disk cap. |
| Track usage and spending | Use `manager_statistics {"range":"7d","groupBy":"model"}` for read-only local `statistics.db` breakdowns without an open `hexu-ui` window, `manager_ui_action {"kind":"open_view","payload":{"view":"statistics"}}` to open the page, and `manager_views_action {"action":"usage_summary","days":7}` for the live window summary. Set budgets via `manager_set_setting {"key":"budgets.tokens","value":10000}` or budgets.usd. The plotted breakdown stays in Statistics. |
| Reload the daemon | Excluded. Replacing or stopping a live worker can affect running agents. Service installation and daemon lifecycle commands stay with the operator. See the diagnostics actions below. |
| Signature themes | Use `manager_set_setting {"key":"theme","value":"auto"}`. The website swatches are demonstrations. |
| Try one before you switch | Use `manager_set_setting {"key":"theme","value":"windows2000"}` to apply a theme. Hover previews are a local visual interaction. |
| Zen Mode | Use `manager_views_action {"action":"zen","enabled":true}` and the same action with enabled set to false. |
| Frame time with 500 tabs | Excluded. Benchmark figures are published measurements. |
| Startup and memory | Excluded. Startup and memory comparisons are published measurements. |
| Install | Excluded. Installation modifies the host and belongs to the installer workflow. |
| Install for Linux x64 macOS Windows x64 | Excluded. Native package installation stays with the operator. |
| Direct downloads | Excluded. The website provides artifacts for manual installation. |
| hexu | Excluded. Choosing and installing a distribution stays with the operator. |
| hexu CLI | Use `manager_system_action {"action":"hexu_status"}`, `manager_system_action {"action":"hexu_doctor"}`, `manager_system_action {"action":"hexu_update_check"}`, and `manager_system_action {"action":"hexu_migrate_preview"}`. Applying updates or migration changes stays with the operator. |
| hexud | Excluded. Installing another daemon runtime stays with the operator. |
| `hexu-ui` with the daemon you have | Use `manager_system_action {"action":"hosts"}` for saved connections. Manual registration and pairing require user-provided connection details in `hexu-ui`. |
| From source | Excluded. Source builds and installation belong to the repository workflow. |
| Documentation | Excluded. Documentation links are website navigation. |
| Take your agents for a walk | Excluded. The closing picture links to installation. See **Stroll** for the view it shows. |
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
