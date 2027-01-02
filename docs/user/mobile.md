# Connect the mobile apps

Use an installed build of Hexu for Android or iOS to open agents and workspaces
from an existing Hexu host. The apps have separate source checkouts and build
against shared code in [`hexu-ui`](https://github.com/hexuai/hexu-ui). Use the
build and signing instructions in the corresponding app checkout.

## Pair through the relay

1. On the host, [generate a pairing QR code or link](cli-and-hosts.md#pairing-mobile-devices-hexu-pair).
2. In the mobile app, scan the QR code, choose its saved image, or paste the
   complete pairing link into **Daemon URL or pairing link**. Keep the code and
   link private.
3. [Open a client view](#open-a-client-view), then open a known agent to confirm
   you reached the right host.

See [pairing options](../guides/daemon.md#pair-another-device) to select a
specific daemon home or endpoint from the CLI.

If the local client works but the phone is offline, check relay status with `hexu status` on the host. Verify the saved pairing identifies that host before replacing it.

## Connect directly

Enter a WebSocket address the device can reach, such as
`wss://hexu.example.com/ws`. Enter the daemon password if prompted, then
[open a client view](#open-a-client-view). The default `127.0.0.1:6767` listener
is local to the host. On a physical phone, `127.0.0.1` refers to the phone itself.

The apps remember a direct address without a query after a successful
connection. Pairing links and query-bearing addresses stay in the current
app session. Editing the address field changes the next attempt. A failed or
cancelled attempt leaves your saved address available for the next launch.
If **Open workspace** cannot connect on Android, the address stays in the
form for another attempt. Re-enter the password if the host requires one.

An iOS Simulator on the daemon’s Mac can use `ws://127.0.0.1:6767/ws`. An
Android emulator can use a loopback URL when its app checkout’s test guide
sets up an ADB port forward. Use the URL and port from that guide.

## Open a client view

- On iOS, tap **Connect** to open the workspace.
- On Android, tap **Open workspace** for workspaces, conversations and tools.
  Tap **Connect** for the compact agent list and text conversations.

In the workspace, tap **Tools** to open Files, Terminal or Settings. Use
**Switch tabs** to return to an open tab. Tap the message box to open your
phone’s keyboard.

For plugins, open **Tools → Management → Settings** and search for **Plugins**.
See [Reinstall a plugin](../guides/external-plugins.md#reinstall-a-plugin) for
saved settings and the removal safeguard on older daemons.

## Troubleshoot a connection

- **No camera in the simulator or emulator.** Choose a saved QR image or paste
  the pairing link.
- **A QR code contains an incomplete link.** Scan a new code or paste the
  complete pairing link from `hexu pair`.
- **Local Network access is denied.** Allow local network access for Hexu in
  your device settings and retry the direct connection.
- **The connection opens an empty workspace list.** Confirm the address is the
  intended host and that it has an active workspace for your account.

For daemon setup, see [Getting started](getting-started.md).
