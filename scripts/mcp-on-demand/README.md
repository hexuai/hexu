# Start Blender and SolidCraft on demand

Optional Linux user service (independent of Paseo daemon) letting Claude Code/Codex discover Blender and SolidCraft (plus SolidCraft for OpenCode) without spawning one MCP server per agent.

Init/ping/discovery use a saved catalog; first tool/resource/prompt/completion starts the stdio backend (one per connection; shared MCP connection shares backend). Use absolute file paths (`cwd`: `~/.local/state/mcp-on-demand/work`). Save before closing: session deletion closes backend; idle expiry (no live stream/request) is 1 h with backend or 24 h without; restart ends all sessions.

## Install

Requires Bun, `/usr/bin/node`, systemd user services, `paseo/package-lock.json` deps (`make porffor-deps`), cached `~/.local/bin/uvx --offline blender-mcp`, and `/usr/bin/solidcraft-cli mcp`.

Run from repo root (`check.ts` uses temp home, loopback port, and fake backend; `setup.ts` writes the unit, keys, and bundle; neither edits client settings):

```sh
bun scripts/mcp-on-demand/check.ts
bun scripts/mcp-on-demand/setup.ts
```

Binds `127.0.0.1:31947`. `/blender` and `/solidcraft` each require their own `X-Local-MCP-Key` header; keep `~/.config/mcp-on-demand/keys.json`, client settings, and backups private. Capture catalogs and start:

```sh
node ~/.local/share/mcp-on-demand/proxy.mjs refresh &&
systemctl --user daemon-reload &&
systemctl --user enable --now mcp-on-demand.service &&
systemctl --user status mcp-on-demand.service
```

## Switch clients

Requires these five exact stdio entries (refuses custom settings; layouts in [check.ts](check.ts)):

| File | Entries |
| --- | --- |
| `~/.claude.json` | `mcpServers.blender`, `mcpServers.solidcraft` |
| `~/.codex/config.toml` | `mcp_servers.blender`, `mcp_servers.solidcraft` |
| `~/.config/opencode/opencode.jsonc` | `mcp.solidcraft` |

```sh
bun ~/.local/share/mcp-on-demand/switch.ts install &&
bun ~/.local/share/mcp-on-demand/switch.ts check
```

Applies on client reload (existing stdio processes stay until session close). Backups save to `~/.local/state/mcp-on-demand/backup-<timestamp>`.

## Refresh after a backend upgrade

Reload catalog for new connections without ending active sessions:

```sh
node ~/.local/share/mcp-on-demand/proxy.mjs refresh &&
systemctl --user reload mcp-on-demand.service
```

## Restore direct connections

Run `bun ~/.local/share/mcp-on-demand/switch.ts restore`, then after proxy sessions close: `systemctl --user disable --now mcp-on-demand.service`.
