# Sortie for Paseo

Browse Sortie sessions on the selected daemon host. Search by name, ID, machine state, backend, profile, repository, or branch. Open a session to see its details and load a preview of its saved run log.

## Install

Use Paseo 0.22.4 or later. Install the Sortie CLI on the daemon machine and make sure `sortie -o json ls` works on the daemon’s PATH. Enable plugin loading under **Settings → Plugins**, then run this from the TurboPaseo checkout on that machine:

```sh
paseo plugin install "$PWD/plugins/sortie"
```

Open **Sortie** in the sidebar. TurboPaseo’s native client uses its existing Paseo plugin compiler to load the same TypeScript screen. Connect TurboPaseo to the daemon where the plugin is installed. In TurboPaseo, open **Settings → Plugins → Compiled plugins**, turn on **Run compiled plugins**, and click **Compile all**. Then open **Tools → Sortie** in the sidebar.

## Session data

Running sessions come first. The line under the title shows the age of the list. If a refresh fails, the previous list stays visible and is marked stale.

## Live stats

**Show live stats** graphs the CPU, memory, disk and network use of the running machines on the current page of the list over the last two minutes, and adds CPU and RAM to their rows. A session's details show the same graphs for its machine. The plugin runs one `sortie stats` stream per machine, which connects over SSH and wakes a sleeping machine. The streams end 15 seconds after the last panel stops showing them. The choice is kept until **Stop**, or in the native clients until the app closes.

## Sortie Manager

The globe button starts `sortie manager` on the daemon host and opens it, signed in, in the built-in browser of TurboPaseo or the Paseo desktop app, and otherwise in the system browser. On the Paseo desktop app the built-in browser needs the workspace view. It listens on the loopback address only, so the button works only on the computer that runs the daemon. It has its own free port, and stops when the plugin stops. Sortie Manager needs the Bun version that its release pins; the plugin looks in `~/.bun/bin` before the daemon's PATH.

## Saved logs

Saved log previews are loaded on demand and show up to 200 lines and 16,000 characters. The **Load saved log** button reads the local saved log for the selected session. It never attaches to the machine. Plugin RPCs require daemon-owner access because they read data from the daemon host.

## Workspace view

The **Sortie** pill above the conversation opens the **Sortie** tab alongside **Files** and **Changes** in TPUI. In Paseo clients that support workspace panels, the pill opens the same panel in the Explorer. The workspace view shows sessions for the checkout's GitHub origin and exact branch, and opens their terminals in that workspace. The pill shows the number running at the last refresh, when available. The sidebar's **Sortie** page still lists all sessions on the host.

## Workspace terminals

**Open terminal** attaches to the selected Sortie session from a Paseo workspace. **Follow logs** starts a live tail in a separate terminal. Close that terminal to stop following.

**Launch session** starts a detached run from a Git workspace. Review the repository, branch, backend, and profile before launching. The backend may charge for the machine. Launch progress and errors appear in the workspace terminal.

**Stop workload** preserves the machine. **Resume machine** supports Grok and RunPod. **Release machine** requires the exact session name, or the ID for an unnamed session, and uses Sortie’s removal checks. Refresh the session list after the terminal command finishes.
