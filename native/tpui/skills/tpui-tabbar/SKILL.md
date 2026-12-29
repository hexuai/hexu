---
name: tpui-tabbar
description: Organize open agent tabs in the TurboPaseo desktop tab bar. Use to list tabs, create or rename groups, change their colors, move tabs between groups, collapse or expand groups, and ungroup tabs.
---

Run these commands in a local shell while the TurboPaseo desktop client is running.

1. Run `tpui tabbar '{"action":"list"}'` to see the active workspace, open tabs, and groups. Use the returned IDs to identify tabs and groups. If multiple desktop instances are running, use `tpui tabbar --instance PID '…'` with the PID reported by the command.
2. Use the matching command below. Substitute the actual IDs. When generating a request from names or other variable input, JSON-encode it and pass it as one shell argument.
3. Check the returned layout to verify the change. Each successful command returns the same layout fields as `list`.

| Action | JSON request |
| --- | --- |
| Create a group | `{"action":"create","name":"Review","color":"purple","tabs":["TAB_ID"]}` |
| Rename, recolor, or set collapsed state | `{"action":"update","group":"GROUP_ID","name":"Ready","color":"green","collapsed":true}` |
| Move tabs into a group | `{"action":"add","group":"GROUP_ID","tabs":["TAB_ID"]}` |
| Remove tabs from their groups | `{"action":"remove","tabs":["TAB_ID"]}` |
| Dissolve a group and keep its tabs open | `{"action":"ungroup","group":"GROUP_ID"}` |

Colors are `blue`, `green`, `amber`, `purple`, `rose`, `cyan`, `orange`, and `slate`. Create requires at least one unpinned tab. Its name and color are optional. Update accepts any combination of name, color, and collapsed state. Adding tabs expands the destination group. Moving or removing the last member removes the old group. The list includes open tabs hidden by the sidebar filter. Group changes apply to that group wherever its members appear.
