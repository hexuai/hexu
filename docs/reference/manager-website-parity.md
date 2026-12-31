# Manager website coverage

Use this reference to find Manager controls for features advertised on the
[TurboPaseo website](../../site/index.html) and in its [scenes](../../site/scenes.ts).
Example IDs stand for IDs returned by the corresponding list or inspect action.
Preview sensitive actions with `dryRun: true`. Execute only after the user authorizes
the action, using `confirm: true` with dryRun omitted.

When website copy or scenes change, check the affected coverage decision before
updating its fingerprint. The parity test checks section copy, demo descriptions,
theme choices and the interactive Vibe scene. Keep a real tool call or an explicit
operator or UI reason for each entry.

| Website section or scene | Fingerprint | Manager coverage |
| --- | --- | --- |
| Run your coding agents in one native window | c993cdae11b4 | Use `manager_agents_search`, `manager_layout_action {"action":"split_right"}` and `manager_terminal_action {"action":"list"}`. Installation and native performance claims describe the product and its distribution. |
| Starts in {{first-frame}} | 7bb5d07bbdcf | Excluded. The start times are published measurements. |
| Buttery smooth | ed3eaa0bdbf2 | Excluded. The frame time is a published measurement. See **Signature themes** for theme control. |
| Pinned Manager | aa51e5b0bcc2 | Use `manager_active_ui` for focus and layout, `manager_context_snapshot` for daemon identity and plugin state, and `manager_set_setting {"key":"managerPinned","value":true}` for placement. |
| Tidy your tabs by asking | 0c3e5b056efd | Use `manager_layout_action {"action":"list"}` for the open tabs, then `manager_layout_action {"action":"group","agentIds":["agent-id"],"name":"Docs"}` for each group. TPUI picks the color. Correct a result with rename_group or ungroup. |
| Always in reach | 75e77ff7593d | Use `manager_active_ui`, `manager_system_action {"action":"plugins"}`, `manager_resource_action {"action":"summary"}` and `manager_spydr_list`. |
| Control the workspace | 5bec028f3e1b | Use `manager_set_setting`, `manager_layout_action {"action":"split_right"}`, `manager_sortie_action {"action":"launch","workspaceId":"workspace-id","dryRun":true}`, `manager_views_action {"action":"timeline_open","agentId":"agent-id"}` and `manager_views_action {"action":"auto_optimize"}`. Use `manager_list_settings {"scope":"daemon","query":"ugit"}` for configured and effective Git settings. |
| Edit what it remembers | 9ee9c1ec4249 | Use `manager_memory_list`, `manager_memory_remember`, `manager_set_name`, and `manager_views_action {"action":"memory_compress","dryRun":true}`. |
| Visual Ask | 80953855a867 | Use `manager_ui_action {"kind":"open_view","payload":{"view":"visual_ask"}}` to open the Visual Ask Playground and `manager_system_action {"action":"plugins"}` to inspect `paseo-visual-ask`. Interactive visual prompts stay in the Visual Ask UI. |
| Feature Tour | 97c6703d553d | Excluded. Playback and fullscreen controls belong to the website. |
| Choose your setup | 510fb2a5e880 | Use `manager_context_snapshot` to identify the attached daemon. Installation remains an operator task. |
| TPUI, the desktop app | 3cc3805a64a2 | Use `manager_active_ui` for the current window. Rendering and platform details describe the application. |
| The native daemon | 42185b350ed3 | Use `manager_system_action {"action":"tp_status"}` for runtime status. Selecting and installing the daemon binary is an operator task. |
| TurboPaseo in action | eddb2335c511 | Excluded. The topic buttons filter website demonstrations. |
| Vibe Mode | 51df0cc27e7f | Use `manager_views_action {"action":"vibe","enabled":true}`, `manager_views_action {"action":"vibe_options","musicStyle":"Focus","syncResources":true,"potato":true}`, `manager_views_action {"action":"vibe_next_question"}` and `manager_views_action {"action":"minimize_vibe"}`. |
| Agent Arena | b05df3ad1484 | Use `manager_views_action {"action":"arena_inspect"}`, `manager_views_action {"action":"arena_launch","workspaceId":"workspace-id","prompt":"Compare approaches","dryRun":true}` and `manager_views_action {"action":"arena_options","scene":"pirates","sound":true,"showDuel":true}`. |
| Stroll | 255512e085c6 | Use `manager_views_action {"action":"stroll"}` and `manager_agent_manage {"action":"focus","agentId":"agent-id"}` to open the associated chat. |
| Inside a Spydr run | 4b9b8e97172a | Use `manager_spydr_list` and `manager_views_action {"action":"spydr_timeline"}`. Canvas hover and context menus are visual interactions. |
| Split a task among workers | e516a5824cfa | Use `manager_spydr_action {"action":"new_run"}`, then start, approve or reject with explicit confirmation. |
| Bring your conversations along | 0fe238d1db04 | Use `manager_ui_action {"kind":"open_view","payload":{"view":"import_sessions"}}` to open the import picker. Use `manager_views_action {"action":"profiles"}` to list available profiles and profile_select in the launch form. Batch import and profile creation stay in the UI, which owns source selection, validation and collision handling. |
| Computer Use | aeeca2809b1c | Use `manager_views_action {"action":"explorer","tab":"cua"}` to open the preview. Taking or handing back desktop input requires the interactive Computer Use controls, which own the active desktop session. |
| Agent Graph | bfd3350a3df9 | Use `manager_ui_action {"kind":"open_view","payload":{"view":"agent_graph"}}`, `manager_set_setting {"key":"agentGraphMode","value":"guild"}` for graph styles, or `manager_views_action {"action":"graph_classic","dimension":"2d","replay":true}` for Classic and replay. |
| Find a past chat | 8cc65a20359d | Use `manager_agents_search {"query":"checkout","openBeside":true}`. |
| Local dictation | 3ffec3cca57d | Use `manager_set_setting {"key":"spaceHoldDictationDelayMs","value":50}` and `manager_views_action {"action":"dictation_start","dryRun":true}` or `manager_views_action {"action":"dictation_stop"}` for regular chat recording. The speech model installer and microphone controls for active Vibe or Manager sessions stay in the UI. |
| Let agents talk to each other | c43cf24bf3a0 | Use `manager_views_action {"action":"board_read","workspaceId":"workspace-id"}` and confirmed `manager_views_action {"action":"board_post","workspaceId":"workspace-id","text":"Update","dryRun":true}`. Board pinning and unread navigation stay in the board UI. |
| Subscriptions and their limits | 6bfd72c019c6 | Use `manager_subscriptions_action {"action":"usage"}` and the guarded switch action to route an account. |
| Find work that needs you | 6c1542e64867 | Use `manager_inbox_list`, `manager_inbox_action {"action":"next_attention"}`, `manager_ui_action {"kind":"open_view","payload":{"view":"map"}}`, `manager_views_action {"action":"explorer","tab":"tasks"}`, and `manager_views_action {"action":"focus_set","focusSet":"name"}`. Reorder pinned workspaces with `manager_layout_action {"action":"order_pinned_workspaces","sortBy":"name","dryRun":true}`. |
| Manage plugins and skills | 21cb17e0efc6 | Use `manager_system_action {"action":"plugins"}` and `manager_system_action {"action":"skills"}` for installed inventory. Source review, new installs and bundled skill updates use the existing UI so permissions and backup locations are visible. |
| MicroVM Isolation | cbc8211b2a73 | Use `manager_microvm_action {"action":"inspect"}` for support and settings. Configure limits in that tool and suspend or resume using a workspace ID. |
| Schedules and heartbeats | b163c6317cfd | Use `manager_schedule_action {"action":"list"}` or its create, pause and run_once actions. |
| Sweep idle workspaces | dba8ceed6eb6 | Use `manager_views_action {"action":"sweep_list"}`, keep, snooze or guarded archive. The workspace status filter and local undo stack are in Sweep. |
| Quake-style Quick Terminal | 3d1a9ee87673 | Use `manager_terminal_action {"action":"quick"}`; command execution requires confirmation. |
| Unified split panes | 970be22a90e5 | Use `manager_layout_action {"action":"split_right"}`, focus, swap and maximize. Size the divider with `manager_layout_action {"action":"resize_split","ratio":0.6}`. |
| Vertical tabs and tab groups | 1bc61f5ae5e8 | Use `manager_layout_action {"action":"toggle_tabs"}` and group management actions. Use `manager_layout_action {"action":"order_tabs","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"order_groups","sortBy":"name","dryRun":true}`, `manager_layout_action {"action":"set_group_color","groupId":"group-id","color":"slate"}` or `manager_layout_action {"action":"set_group_collapsed","groupId":"group-id","collapsed":true}`. |
| Remote terminals | 38b9c0a7e3bd | Use `manager_terminal_action {"action":"list_ports"}` and the guarded forward and reverse actions. Reconnect and OSC 133 status indicators are handled by the terminal. |
| Drop a file into a remote shell | a392fa6edf12 | Use `manager_set_setting {"key":"clipboardSync.enabled","value":true}` to opt in. Drag and paste need user-supplied local file handles that Manager does not receive. |
| Roam between networks | 8937d9a2e1bc | Use `manager_system_action {"action":"hosts"}` and the guarded switch action for existing registrations. SSH tunnel creation and byte resume are transport operations. |
| Execution Timeline | 0fac489928c4 | Use `manager_views_action {"action":"timeline_inspect","agentId":"agent-id"}` to find prompt and span row IDs, then timeline_open or timeline_jump. History older than TPUI's loaded rows must first be loaded in the chat. |
| Bug triage | 7e83f0ce920e | Use `manager_views_action {"action":"cases"}`, `manager_views_action {"action":"bug_triage_start","caseId":"case-id","dryRun":true}`, and `manager_views_action {"action":"bug_triage_follow","caseId":"case-id"}`. Issue and pull request publishing remain in the case review UI. |
| Review what agents changed | 68f2b92fd890 | Use `manager_views_action {"action":"review_open","agentId":"agent-id"}`, review_stage and confirmed review_send, plus `manager_inbox_action {"action":"next_attention"}`. Stage against a loaded workspace diff and confirm the exact draft text before sending. |
| Explore the workspace | c432a5a2a8d3 | Use `manager_views_action {"action":"explorer","tab":"files"}`, `manager_views_action {"action":"review_turn","agentId":"agent-id"}`, `manager_views_action {"action":"explorer","tab":"disk"}` and `manager_terminal_action {"action":"list_ports"}`. Turn edits reflect recorded tool edits. |
| Sortie cockpit | 6aa71a4763c4 | Use `manager_sortie_sessions {"branch":"main"}`, `manager_views_action {"action":"sortie_stats","sessionIds":["20261230-123456"],"dryRun":true}` and `manager_views_action {"action":"sortie_open","dryRun":true}`. Stats can wake machines. Rolling charts and saved Libvirt hardware details remain in the cockpit. |
| Auto-optimize | 062fd33c66c9 | Use `manager_views_action {"action":"auto_optimize"}`, `manager_resource_action {"action":"qos_log","outcome":"restored","limit":15}` and `manager_resource_action {"action":"qos_restore","agentId":"agent-id","dryRun":true}`. |
| Frame Timing | b21c544930e6 | Use `manager_set_setting {"key":"maxFps","value":360}`, `manager_set_setting {"key":"animateInterface","value":false}` and `manager_set_setting {"key":"vsync","value":false}`. The timing popup requires the local frame HUD. |
| Check a host before switching | d0ea5d29938e | Use `manager_system_action {"action":"hosts"}` and `manager_system_action {"action":"switch_host","hostId":"saved-host-id","dryRun":true}`. |
| See where disk space goes | 2426ec05de02 | Use `manager_resource_action {"action":"inspect"}` for disks, database and scratch, and its CPU and disk limit actions. Use `manager_list_settings {"scope":"daemon","query":"workspace"}` and `manager_set_setting {"scope":"daemon","key":"workspace-memory","value":"4G","dryRun":true}` for supported containment settings. TPUI has no per-workspace disk cap. |
| Track usage and spending | 2cb73627f137 | Use `manager_statistics {"range":"7d","groupBy":"model"}` for read-only local `statistics.db` breakdowns without an open TPUI window, `manager_ui_action {"kind":"open_view","payload":{"view":"statistics"}}` to open the page, and `manager_views_action {"action":"usage_summary","days":7}` for the live window summary. Set budgets via `manager_set_setting {"key":"budgets.tokens","value":10000}` or budgets.usd. The plotted breakdown stays in Statistics. |
| Reload the daemon | 303bc9384fbe | Excluded. Replacing or stopping a live worker can affect running agents. Service installation and daemon lifecycle commands stay with the operator. See the diagnostics actions below. |
| Signature themes | 7f3fa630904c | Use `manager_set_setting {"key":"theme","value":"auto"}`. The website swatches are demonstrations. |
| Try one before you switch | e058c35f4aed | Use `manager_set_setting {"key":"theme","value":"windows2000"}` to apply a theme. Hover previews are a local visual interaction. |
| Zen Mode | 358f38170875 | Use `manager_views_action {"action":"zen","enabled":true}` and the same action with enabled set to false. |
| Frame time with 500 tabs | 9dc77caf5e2e | Excluded. Benchmark figures are published measurements. |
| Startup and memory | 9bd61f8da4fa | Excluded. Startup and memory comparisons are published measurements. |
| Install | 96f4e1d10f81 | Excluded. Installation modifies the host and belongs to the installer workflow. |
| Install for Linux x64 macOS Windows x64 | 8b740d577240 | Excluded. Native package installation stays with the operator. |
| Direct downloads | d1b3ab8b498d | Excluded. The website provides artifacts for manual installation. |
| TurboPaseo | 7e6dc5698525 | Excluded. Choosing and installing a distribution stays with the operator. |
| tp | 746fd5c09e87 | Use `manager_system_action {"action":"tp_status"}`, `manager_system_action {"action":"tp_doctor"}`, `manager_system_action {"action":"tp_update_check"}`, and `manager_system_action {"action":"tp_migrate_preview"}`. Applying updates or migration changes stays with the operator. |
| paseo-tp | 0a940ff4e259 | Excluded. Installing another daemon runtime stays with the operator. |
| TPUI with the daemon you have | 891ac42c270e | Use `manager_system_action {"action":"hosts"}` for saved connections. Manual registration and pairing require user-provided connection details in TPUI. |
| From source | 128e569860fc | Excluded. Source builds and installation belong to the repository workflow. |
| Documentation | 3c322b3780a6 | Excluded. Documentation links are website navigation. |
| Take your agents for a walk | 3a3b45b903c1 | Excluded. The closing picture links to installation. See **Stroll** for the view it shows. |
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
