# Start Blender and SolidCraft on demand

Optional Linux user service (independent of Paseo) letting Claude Code/Codex discover Blender+SolidCraft (and SolidCraft for OpenCode) without 1 MCP server/agent.

Init/ping/discovery use saved catalog; first tool/resource/prompt/completion starts stdio backend (1/connection; shared connection shares backend). Use absolute paths (`cwd`:`~/.local/state/mcp-on-demand/work`). Save before closing: session deletion closes backend; idle expiry (no live stream/request) is 1h with backend / 24h without; restart ends all sessions.

## Install

Needs Bun, `/usr/bin/node`, systemd user services, sibling `hexu-paseo` dependencies (`cd ../hexu-paseo && npm ci`), cached `~/.local/bin/uvx --offline blender-mcp`, `/usr/bin/solidcraft-cli mcp`. Repo root (`check.ts`: temp home/loopback/fake backend; `setup.ts`: writes unit/keys/bundle; neither edits client configs):
```sh
bun scripts/mcp-on-demand/check.ts
bun scripts/mcp-on-demand/setup.ts
```
Binds `127.0.0.1:31947`; `/blender` and `/solidcraft` require distinct `X-Local-MCP-Key` headers (keep `~/.config/mcp-on-demand/keys.json`, client configs, backups private). Capture catalogs+start:
```sh
node ~/.local/share/mcp-on-demand/proxy.mjs refresh &&
systemctl --user daemon-reload &&
systemctl --user enable --now mcp-on-demand.service &&
systemctl --user status mcp-on-demand.service
```

## Switch clients

Needs 5 exact stdio entries (refuses custom configs; layouts in [check.ts](check.ts)): `~/.claude.json` (`mcpServers.{blender,solidcraft}`), `~/.codex/config.toml` (`mcp_servers.{blender,solidcraft}`), `~/.config/opencode/opencode.jsonc` (`mcp.solidcraft`).
```sh
bun ~/.local/share/mcp-on-demand/switch.ts install && bun ~/.local/share/mcp-on-demand/switch.ts check
```
Applies on client reload (existing stdio stays until close). Backups: `~/.local/state/mcp-on-demand/backup-<timestamp>`.

## Refresh after a backend upgrade

Reload catalog for new connections without ending active sessions: `node ~/.local/share/mcp-on-demand/proxy.mjs refresh && systemctl --user reload mcp-on-demand.service`.

## Restore direct connections

`bun ~/.local/share/mcp-on-demand/switch.ts restore`, then after proxy sessions close: `systemctl --user disable --now mcp-on-demand.service`.
