# Computer Use for hexu

Agent screen control via [Cua Driver](https://cua.ai) (host screen or container Linux desktop) with live view+user takeover.

## Install

Bundled with hexu. To install from a checkout on a compatible daemon (0.23.0+), enable **Settings → Plugins** and run from the repo root: `hexu plugin add "$PWD/plugins/cua-driver" --enable` (or `paseo plugin install "$PWD/plugins/cua-driver"` on upstream Paseo). In hexu: **Computer Use** Explorer tab, active composer pill, **Explorer: Computer Use** command. Web/mobile: workspace panel+sidebar screen.

## Set up the daemon host

**Setup** panel (and non-failing `computer_use` in `hexu doctor`/`hexu doctor --json`) shows readiness+install commands:
- **This computer:** `cua-driver`, Linux graphical session, macOS Accessibility+Screen Recording permissions.
- **Its own desktop:** Podman (preferred) or Docker, desktop image (**Pull desktop image** pulls `docker.io/trycua/xfce-cua:latest`).
`@trycua/cua-driver` lacks `cua-driver` binary; use shown installer.

## Choose where an agent works

Per agent or workspace default:
- **Off:** no computer use tools.
- **Let it choose** (`auto`): **Its own desktop** if running, else **This computer** if local control enabled.
- **This computer** (`this-computer`): host `cua-driver` (needs **Enable local control**, default off; no fallback).
- **Its own desktop** (`private-desktop`): container `cua-driver` (**Shared**/workspace or **Per-agent**; workspace RO/RW).

## Watch and take control

Tiles stream while visible. **Take control** pauses the agent in both modes and grants no new agent Computer Use until **Hand back**; on its own desktop, driver suspends (calls wait/time out) and hexu forwards mouse/keyboard (web/mobile pause only).

## Use another driver or socket

Override binary via `CUA_DRIVER_PATH`/plugin config; set forwarded/remote socket under **Diagnostics**.

## Optional TailRemote host

If [TailRemote](https://github.com/LewisOrton/tailremote/releases) (AGPL-3.0, installed externally) is present on a supported host (macOS arm64, Windows x64, or Linux Wayland), `cua-driver` probes `tailremote status` and exposes `tailremote_refresh`, `tailremote_start`, and `tailremote_stop` control actions. When TailRemote is absent or unsupported (such as Linux X11), clients fall back to the built-in daemon VNC stream.

## Diagnostics

Read-only checks: `cua-driver manifest --pretty`, `cua-driver doctor --json`, `cua-driver status`, `cua-driver permissions status --json` (macOS), `podman info`/`docker info`, and `tailremote status` (when installed externally).
