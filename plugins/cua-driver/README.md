# Computer Use for Paseo and TurboPaseo

Gives agents screen control via [Cua Driver](https://cua.ai): daemon host screen or container Linux desktop, with live view and user takeover.

## Install

Requires Paseo 0.23.0+. Enable **Settings → Plugins**, then run from the TurboPaseo checkout:

```sh
paseo plugin install "$PWD/plugins/cua-driver"
```

TPUI: **Computer Use** Explorer tab, active composer pill, **Explorer: Computer Use** command. Web/mobile: workspace panel and sidebar screen.

## Set up the daemon host

Panel **Setup** (and `tp doctor` / `tp doctor --json` under `computer_use`, non-failing) lists readiness and copyable install commands.

| Place | Needs |
| --- | --- |
| **This computer** | `cua-driver`, graphical session (Linux), Accessibility + Screen Recording permissions (macOS) |
| **Its own desktop** | Podman (preferred) or Docker, desktop image |

**Pull desktop image** fetches `docker.io/trycua/xfce-cua:latest`. `@trycua/cua-driver` lacks the `cua-driver` binary; use the installer shown.

## Choose where an agent works

Set per agent or workspace default:
- **Off:** no computer use tools.
- **Let it choose** (`auto`): **Its own desktop** while running, else **This computer** if local control enabled.
- **This computer** (`this-computer`): host `cua-driver` (needs **Enable local control**, off by default; no fallback).
- **Its own desktop** (`private-desktop`): container `cua-driver` (**Shared** per workspace or **Per-agent**; workspace RO/RW).

## Watch and take control

Tiles stream live while visible. **Take control** pauses the agent on both screens and gives no new agent computer use until **Hand back**. On its own desktop, the driver is suspended (calls wait or time out); TPUI forwards mouse/keyboard (web/mobile pause only).

## Use another driver or socket

Override binary with `CUA_DRIVER_PATH` or plugin config; set a forwarded/remote socket under **Diagnostics**.

## Diagnostics

On-demand read-only checks: `cua-driver manifest --pretty`, `cua-driver doctor --json`, `cua-driver status`, `cua-driver permissions status --json` (macOS), `podman info` / `docker info`.
