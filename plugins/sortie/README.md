# Sortie for Paseo

Browse Sortie sessions on the selected daemon host. Search by name, ID, machine state, backend, profile, repository, or branch. Open a session to see its details and load a preview of its saved run log.

## Install

Use Paseo 0.22.4 or later. Install the Sortie CLI on the daemon machine and make sure `sortie -o json ls` works on the daemon’s PATH. Enable plugin loading under **Settings → Plugins**, then run this from the TurboPaseo checkout on that machine:

```sh
paseo plugin install "$PWD/plugins/sortie"
```

Open **Sortie** in the sidebar. TurboPaseo’s native client uses its existing Paseo plugin compiler to load the same TypeScript screen. Connect TurboPaseo to the daemon where the plugin is installed. In TurboPaseo, open **Settings → Plugins → Compiled plugins**, turn on **Run compiled plugins**, and click **Compile all**. Then open **Tools → Sortie** in the sidebar.

## Session data

Refresh updates the list and its UTC timestamp. If a refresh fails, the previous snapshot stays visible and is marked stale. The dashboard is read-only.

Saved log previews are loaded on demand and show up to 200 lines and 16,000 characters. The **Load saved log** button reads the local saved log for the selected session. It never attaches to the machine. Both RPCs require daemon-owner access because they read data from the daemon host.
