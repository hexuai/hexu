# Computer Use for Paseo and TurboPaseo

Lets agents see and operate a screen through [Cua Driver](https://cua.ai): the screen of the daemon host, or a Linux desktop of their own in a container. You can watch either screen live and take control of the desktop.

## Install

Use Paseo 0.23.0 or later. Enable plugin loading in **Settings → Plugins**, then install this plugin from the TurboPaseo checkout:

```sh
paseo plugin install "$PWD/plugins/cua-driver"
```

TPUI shows the **Computer Use** tab in the Explorer, a composer pill while an agent uses it, and the palette command **Explorer: Computer Use**. Paseo web and mobile clients get the **Computer Use** workspace panel and sidebar screen.

## Set up the daemon host

The **Setup** list in the panel shows what is ready and what is missing, with a command to copy for each gap. `tp doctor` prints the same list, and `tp doctor --json` has it under `computer_use`; a gap there does not fail the check.

| Place | Needs |
| --- | --- |
| **This computer** | `cua-driver`, a graphical session on Linux, and the Accessibility and Screen Recording permissions on macOS |
| **Its own desktop** | Podman (preferred) or Docker, and the desktop image |

**Pull desktop image** downloads `docker.io/trycua/xfce-cua:latest`. The npm package `@trycua/cua-driver` has no `cua-driver` command, so use the installer that the list names.

## Choose where an agent works

Set the place for one agent or as the default of a workspace:

- **Off**: The agent gets no computer use tools.
- **Let it choose** (`auto`): Uses **Its own desktop** while that runs, otherwise **This computer** if local control is enabled.
- **This computer** (`this-computer`): Uses the `cua-driver` of the daemon host. Needs **Enable local control**, which is off by default. If the driver is unavailable, nothing else takes its place.
- **Its own desktop** (`private-desktop`): Uses `cua-driver` in a container. **Shared** gives each workspace one desktop, **Per-agent** gives each agent one. The workspace folder can be mounted read-only or read-write.

## Watch and take control

The tiles of **This computer** and **Its own desktop** show the live screen while they are in view.

- **Take control** pauses the agent on both screens and gives no new agent computer use until you click **Hand back**.
- On its own desktop, the agent's driver is suspended. A call that the agent makes then waits until you hand back, or fails at the agent's own time limit.
- TPUI also sends your mouse and keyboard to its own desktop while you have control. Paseo web and mobile clients only pause the agent.

## Use another driver or socket

Set `CUA_DRIVER_PATH` or the plugin configuration to use another `cua-driver` binary. Set a socket under **Diagnostics** to use a driver elsewhere, such as one forwarded from a Sortie VM.

## Diagnostics

The plugin runs these read-only checks on demand: `cua-driver manifest --pretty`, `cua-driver doctor --json`, `cua-driver status`, `cua-driver permissions status --json` (macOS), and `podman info` or `docker info`.
