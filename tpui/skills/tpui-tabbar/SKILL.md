---
name: tpui-tabbar
description: Organize open agent tabs in the TurboPaseo desktop tab bar: list tabs, create/rename/recolor/collapse/expand/dissolve groups, and move or remove tabs.
---

Run in a local shell while the TurboPaseo desktop client is running:

1. Run `tpui tabbar '{"action":"list"}'` to get the active workspace, open tabs, and group/tab IDs. With multiple instances, pass `tpui tabbar --instance PID '…'` using the reported PID.
2. Run a matching JSON request below with actual IDs (JSON-encode variable input and pass as one shell argument).
3. Verify the change from the returned layout (every successful command returns the same fields as `list`).

| Action | JSON request |
| --- | --- |
| Create group | `{"action":"create","name":"Review","color":"purple","tabs":["TAB_ID"]}` |
| Rename / recolor / collapse | `{"action":"update","group":"GROUP_ID","name":"Ready","color":"green","collapsed":true}` |
| Move tabs into group | `{"action":"add","group":"GROUP_ID","tabs":["TAB_ID"]}` |
| Remove tabs from groups | `{"action":"remove","tabs":["TAB_ID"]}` |
| Dissolve group, keep tabs open | `{"action":"ungroup","group":"GROUP_ID"}` |

Colors: `blue`, `green`, `amber`, `purple`, `rose`, `cyan`, `orange`, `slate`. `create` requires >=1 unpinned tab (`name`/`color` optional). `update` takes any subset of `name`, `color`, `collapsed`. `add` expands the destination group; moving/removing the last member deletes the old group. `list` includes open tabs hidden by the sidebar filter. Group edits apply wherever members appear.
