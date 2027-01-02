# Choosing a host

## Managed host

Use [the setup guide](guides/daemon.md#installation) to install Hexu. Run `hexu status` on the machine hosting your workspace. Check the reported address, daemon home and release before pairing a device or restarting a service.

- **Same computer.** Select the local daemon. Its default TCP address is `127.0.0.1:6767`.
- **Another computer.** Use a reachable configured address or [connect over SSH](guides/daemon.md#connect-over-ssh-hexu-ssh). A phone's loopback address points to the phone.
- **Remote execution.** See [where your agents run](user/hosting.md) before choosing a different host or provider.

## Paseo protocol and pairing in 1.0

[Pair a mobile device](user/mobile.md#pair-through-the-relay) with the server that owns the workspace. If local access works but the phone cannot connect, check relay status on that host and confirm that the saved pairing belongs to it. Keep pairing links private.

## Two backend boundaries

Choose a saved server in the UI to change the connection. Use [the service controls](guides/daemon.md#switch-between-hexu-and-paseo) to change which software runs on the host. Switching connections does not move your data.

## Repositories and release ownership

The desktop app, CLI, server bundle and packages have separate [release tracks](releases/releases.md). Check the installed server version when troubleshooting a session. A newer desktop release alone does not update the service on another machine.
