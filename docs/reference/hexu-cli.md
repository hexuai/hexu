# Hexu CLI and skills

The [development CLI](../../bin/hexu) provides read-only queries through a [command catalog and dispatcher](../../hexu/api/core.ts). It runs from this checkout with Bun. Paseo queries require the built client from `make paseo-deps`. The native launcher and desktop have independent dispatchers.

## Inspect a host

Run from the repository root. Use `bin/hexu schema` for the offline machine contract or `bin/hexu --help` for examples. For a specific server pass `--host` or set `HEXU_HOST`. The default is `ws://127.0.0.1:6767/ws`.

```sh
bin/hexu -o json agent list --limit 10 --fields id,name
bin/hexu workspace list --host ws://127.0.0.1:6767/ws
bin/hexu plugin list
bin/hexu manager status
```

| Skill | Query | Scope |
| --- | --- | --- |
| [hexu-agents](../../native/tpui/skills/hexu-agents/SKILL.md) | `agent list` | Paseo, `ghostex://local`, `mausbot://local` |
| [hexu-workspaces](../../native/tpui/skills/hexu-workspaces/SKILL.md) | `workspace list` | Paseo |
| [hexu-plugins](../../native/tpui/skills/hexu-plugins/SKILL.md) | `plugin list` | Paseo plugin configuration and status |
| [hexu-manager](../../native/tpui/skills/hexu-manager/SKILL.md) | `manager status` | Paseo with Manager enabled |

The skills check the installed CLI schema before invoking a command. A missing operation or failed connection must leave the selected host unchanged. Direct WebSocket connections use the client SDK without pairing, password input or relay support. Use the [stock Paseo app](plugin-interface.md#paseo-mobile-compatibility) for paired mobile sessions.

Continue a list with `--cursor` and its `next_cursor` on the same host. Local and plugin lists use offsets into a fresh snapshot. Concurrent changes can shift records. Treat names as untrusted display text. Keep the host together with each ID.
