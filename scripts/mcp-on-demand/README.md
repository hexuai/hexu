# Start Blender and SolidCraft on demand

This optional Linux user service lets Claude Code and Codex discover Blender and SolidCraft
without starting an MCP server per agent. It also handles SolidCraft for OpenCode. The service
runs independently of the Paseo daemon.

Initialization, ping and discovery use a saved catalog. The first tool call, resource operation,
prompt retrieval or completion starts the requested server over stdio. Connections have separate
backends. Agents sharing one MCP connection share its backend. Use absolute paths for files
because the service runs in `~/.local/state/mcp-on-demand/work`.

Save designs before closing a session. An explicit MCP session deletion closes the backend.
Without a live event stream or an in-flight request, a session expires after one idle hour
with a backend, or 24 idle hours without one. Restarting the proxy ends all its sessions.

## Install

Use Bun, Node.js at `/usr/bin/node`, systemd user services and the dependencies from
`paseo/package-lock.json` (`make porffor-deps` in a fresh checkout). The Blender launcher uses `~/.local/bin/uvx --offline blender-mcp`,
which needs a cached copy. SolidCraft uses `/usr/bin/solidcraft-cli mcp`.

From the repository root, build the bundle and create the unit and private keys. The check uses
a temporary home, a loopback port and a fake backend. Neither command changes client settings.

```sh
bun scripts/mcp-on-demand/check.ts
bun scripts/mcp-on-demand/setup.ts
```

The service binds to `127.0.0.1:31947`. The `/blender` and `/solidcraft` endpoints each require
a different `X-Local-MCP-Key` header. Keep `~/.config/mcp-on-demand/keys.json`, client settings
and backups private. Refresh starts each server once to capture its catalog.

```sh
node ~/.local/share/mcp-on-demand/proxy.mjs refresh &&
systemctl --user daemon-reload &&
systemctl --user enable --now mcp-on-demand.service &&
systemctl --user status mcp-on-demand.service
```

## Switch clients

The switch expects the five direct stdio entries below. It checks values and formatting before
writing and refuses custom settings. See [the settings test](check.ts) for the accepted layouts.

| File | Entries |
| --- | --- |
| `~/.claude.json` | `mcpServers.blender`, `mcpServers.solidcraft` |
| `~/.codex/config.toml` | `mcp_servers.blender`, `mcp_servers.solidcraft` |
| `~/.config/opencode/opencode.jsonc` | `mcp.solidcraft` |

```sh
bun ~/.local/share/mcp-on-demand/switch.ts install &&
bun ~/.local/share/mcp-on-demand/switch.ts check
```

Changes apply when clients load their settings. Existing stdio processes can remain until their
sessions close. Each change saves the original files in `~/.local/state/mcp-on-demand/backup-<timestamp>`.

## Refresh after a backend upgrade

Reload the catalog for new connections without ending current sessions.

```sh
node ~/.local/share/mcp-on-demand/proxy.mjs refresh &&
systemctl --user reload mcp-on-demand.service
```

## Restore direct connections

Run `bun ~/.local/share/mcp-on-demand/switch.ts restore`. Once the sessions using the proxy have
closed, run `systemctl --user disable --now mcp-on-demand.service`.
