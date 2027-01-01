---
name: hexu-manager
description: Diagnose the Manager binding, pinned state or memory count through Hexu without opening private state files.
---

Use `hexu schema` to check for `manager status`. In a trusted TurboPaseo checkout, `bin/hexu` supplies the development CLI. If the command is unavailable, report the missing capability.

Run `hexu -o json manager status --host "$HEXU_HOST"` for the selected endpoint. Omit the host option only for the default local daemon.

Report the configured name, pinned flag, agent ID and memory count. An empty binding can precede the first Manager session. A count of zero does not imply a failed import. Keep private memory and state files closed. If the RPC is unavailable, check the same host with hexu plugin list.
