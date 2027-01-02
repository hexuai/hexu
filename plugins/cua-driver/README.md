# Computer Use

Let agents use this computer or a desktop of their own, watch their screen and take control, via [Cua Driver](https://cua.ai) (host screen or container Linux desktop).

![Computer Use showing both desktop previews with the private desktop selected and a Take control button](assets/screenshot-desktops.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `cua-driver` |
| **Display name** | Computer Use |
| **Summary** | Let agents use this computer or a desktop of their own, watch their screen and take control. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.23.0` |
| **Entrypoints** | `index.server.ts`, `index.client.tsx` (Paseo React Native client) |

## Host compatibility

- **Hexu (`hexu-ui` / `hexu-server` / `hexu-cli`):** Bundled with Hexu. `hexu-ui` compiles `index.client.tsx` via the Paseo client adapter (requires **Settings → Experimental → Compiled plugins** for compiled surfaces and Manager actions), providing the **Computer Use** Explorer tab, active composer pill, **Explorer: Computer Use** command, live previews, and interactive mouse/keyboard forwarding during takeover on private desktops.
- **Upstream Paseo (desktop / mobile / web / daemon `>=0.23.0`):** Compatible directly via `paseo-plugin.json` and `index.client.tsx`. Upstream Paseo renders the **Computer Use** sidebar screen, plus the Explorer workspace panel and composer pill on hosts that support `workspaceLayout` and `addComposerPillItem`. On web and mobile clients, **Take control** pauses the agent without forwarding native mouse/keyboard input.
- **Daemon host prerequisites:** Host screen mode requires the `cua-driver` binary plus a Linux graphical session or macOS Accessibility and Screen Recording permissions. Private desktop mode requires Podman (preferred) or Docker and the `docker.io/trycua/xfce-cua:latest` image.

## Install and reload

Bundled with Hexu. To install from a `hexu` repository checkout on a compatible daemon (`>=0.23.0`):

- **Hexu CLI:**
  ```sh
  hexu plugin add "$PWD/plugins/cua-driver" --enable
  # For a linked development checkout:
  hexu plugin add "$PWD/plugins/cua-driver" --link --enable
  # Reload after server edits:
  hexu plugin reload cua-driver
  ```
  Enable **Settings → Plugins** (and **Settings → Experimental → Compiled plugins** in `hexu-ui`).
- **Upstream Paseo CLI:**
  ```sh
  paseo plugin install "$PWD/plugins/cua-driver"
  # Reload after updates:
  paseo plugin reload cua-driver
  ```

## Manager integration

- **`managerSummary` (`cua-driver`):** Registered via the read-only `manager.summary` RPC and available headlessly through `manager_plugin_summaries`. Reports Computer Use target, driver, private desktop, and takeover status.
- **`managerActions`:**

  | Action ID | Effect | Description |
  | --- | --- | --- |
  | `get_status` | `read` | Read target, driver, private desktop and takeover status. |
  | `set_target` | `change` | Choose the computer agents use, globally, per workspace or per agent. |
  | `set_config` | `change` | Change Computer Use settings. |
  | `control` | `change` | Start or stop the driver, private desktop or optional TailRemote host; take or return control. |

  `change` actions require explicit confirmation (`confirm: true`) in Manager. Internal high-bandwidth/raw-control RPCs (`capture_preview` and `send_input`) are marked `"hidden": true` in `paseo-plugin.json` so they stay hidden from Manager while remaining available to the plugin UI.

## Set up the daemon host

The **Setup** panel (and non-failing `computer_use` in `hexu doctor` / `hexu doctor --json`) shows readiness and install commands:

- **This computer:** `cua-driver`, Linux graphical session, macOS Accessibility + Screen Recording permissions.
- **Its own desktop:** Podman (preferred) or Docker, desktop image (**Pull desktop image** pulls `docker.io/trycua/xfce-cua:latest`).

`@trycua/cua-driver` lacks the `cua-driver` binary; use the installer shown in the Setup panel.

## Choose where an agent works

Per agent or workspace default:

- **Off:** No computer use tools.
- **Let it choose (`auto`):** **Its own desktop** if running, else **This computer** if local control is enabled.
- **This computer (`this-computer`):** Host `cua-driver` (needs **Enable local control**, default off; no fallback).
- **Its own desktop (`private-desktop`):** Container `cua-driver` (**Shared**/workspace or **Per-agent**; workspace RO/RW).

## Watch and take control

Tiles stream while visible. **Take control** pauses the agent in both modes and grants no new agent Computer Use until **Hand back**; on its own desktop, the driver suspends (calls wait/time out) and `hexu-ui` forwards mouse/keyboard (web/mobile pause only).

## Use another driver or socket

Override the binary via `CUA_DRIVER_PATH` or plugin config; set a forwarded or remote socket under **Diagnostics**.

## Optional TailRemote host

If [TailRemote](https://github.com/LewisOrton/tailremote/releases) (AGPL-3.0, installed externally) is present on a supported host (macOS arm64, Windows x64, or Linux Wayland), `cua-driver` probes `tailremote status` and exposes `tailremote_refresh`, `tailremote_start`, and `tailremote_stop` control actions. When TailRemote is absent or unsupported (such as Linux X11), clients fall back to the built-in daemon VNC stream.

## Diagnostics

Read-only checks: `cua-driver manifest --pretty`, `cua-driver doctor --json`, `cua-driver status`, `cua-driver permissions status --json` (macOS), `podman info` / `docker info`, and `tailremote status` (when installed externally).

## Presets, pending requests, and safety

- **Permissions:** All plugin RPCs and `manager.summary` require daemon-owner `daemon.manage` access.
- **Local control opt-in:** Control of the host desktop (`this-computer`) defaults to off (`localControlEnabled: false`) and never silently falls back between host and container targets.
- **Profiles:** Turn off **Computer Use** in an agent profile to omit the plugin's tools from new sessions started with that profile. With the toggle on, new sessions inherit their configured target; the selection is saved on the new session and applies when it reopens.
- **Pending requests pause input:** Pending approvals and blocking questions pause plugin desktop input and suspend the driver in private desktops. The driver resumes after all pending requests resolve, unless you still have manual control. The pause applies to all private desktops because multiple sessions can share a desktop. Existing MCP connections to the local driver and independent question queues are outside this pause.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
