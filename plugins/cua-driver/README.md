# CUA Driver for Paseo and TurboPaseo

Configure computer-use targets for agents using the official `@trycua/cua-driver` binary and MCP server. Each agent or workspace can be set to **Off**, **Let it choose**, **This computer**, or **Its own desktop** (an isolated Linux desktop container).

## Install

Use Paseo 0.23.0 or later. Install `cua-driver` on the daemon host (for example via `@trycua/cua-driver` or `~/.local/bin/cua-driver`) and verify `cua-driver manifest --pretty` works. Enable plugin loading in **Settings -> Plugins**, then install this plugin from the TurboPaseo checkout:

```sh
paseo plugin install "$PWD/plugins/cua-driver"
```

When connected to a daemon with `cua-driver` installed, TPUI automatically shows the **CUA** tab in the Explorer, the **CUA** pill in the composer toolbar, and the **Explorer: CUA computer use** command palette entry. Paseo web and mobile clients also receive the **CUA** workspace panel and sidebar screen.

## Targets

- **Off**: No CUA MCP server is injected into the agent.
- **Let it choose** (`auto`): Uses **Its own desktop** when the container is running, otherwise **This computer** when local control is enabled.
- **This computer** (`this-computer`): Connects agents to the host `cua-driver` embedded daemon (`cua-driver serve --embedded --socket <path>` and `cua-driver mcp --embedded --socket <path>`). Requires turning on **Enable local control** (off by default). Never silently falls back when unavailable.
- **Its own desktop** (`private-desktop`): Connects agents to an isolated Linux desktop container running `cua-driver` over Podman (preferred) or Docker (`podman exec -i <container> cua-driver mcp`). Supports **Shared** (one desktop per workspace) and **Per-agent** isolation plus optional read-only or read-write workspace mounts.

## Safety and control

- **Enable local control** starts off by default so agents cannot touch the local screen until you opt in.
- **Take control** pauses CUA immediately, revokes live `cua-driver` sessions, and blocks new CUA MCP injection until you click **Hand back**.
- Custom binary paths (`CUA_DRIVER_PATH` or plugin config) and custom socket endpoints (for remote hosts or Sortie VMs forwarding `cua-driver`) are supported without replacing the official `cua-driver` MCP protocol.

## Diagnostics

The plugin runs read-only checks on demand using `cua-driver manifest --pretty`, `cua-driver doctor --json`, `cua-driver status`, and `cua-driver permissions status --json` (macOS), plus `podman info` / `docker info` for Private Desktop readiness.
