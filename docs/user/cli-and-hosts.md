# CLI and remote hosts

[Install](../guides/daemon.md#installation) the standalone [CLI](https://github.com/hexuai/hexu-cli). Inspect flags and output fields with `hexu help <command>` or `hexu schema <command>`.

## Daily lifecycle commands

- [`hexu start` or `hexu restart`](../guides/daemon.md#commands) with saved limits. Use `hexu reload` to switch workers without interrupting agents or terminals. `hexu stop` ends both.
- [Check health](../guides/daemon.md#diagnostics) with `hexu status`, diagnose with `hexu doctor`, tail with `hexu logs [-n N] [-f]` (100 lines by default).
- Manage the user service (systemd `hexu.service`, LaunchAgent or Scheduled Task) with `hexu service` followed by `install`, `status` or `remove`.
- [Preview updates](../guides/daemon.md#updates-and-rollback) with `hexu update --check`. Drop `--check` to install. Use `hexu reload` or `hexu restart` to switch a running daemon. Select one track with `--only ui|daemon|hexu`. See [automatic rollback and recovery](../guides/daemon.md#earlier-versions-and-automatic-rollback).

## Remote hosts over SSH (`hexu ssh`)

Use [OpenSSH aliases and authentication](../guides/daemon.md#connect-over-ssh-hexu-ssh) without relay pairing.

```sh
hexu ssh --list
hexu ssh devbox              # check daemon, tunnel over loopback, open hexu-ui
hexu ssh devbox --bootstrap  # install or start remote server if needed
```

## Pairing mobile devices (`hexu pair`)

Run `hexu status` on the host to check the daemon. To connect through the relay,
run [`hexu pair --relay`](../guides/daemon.md#pair-another-device). This enables
relay without changing the host's listener. If relay is already enabled, run
`hexu pair`. Scan the QR code or paste the complete pairing link in the mobile
app. Keep both private.

For a direct connection, enter an existing WebSocket address the phone can
reach, such as `wss://hexu.example.com/ws`. The default `127.0.0.1:6767` listener is
local to the host. On a physical phone, `127.0.0.1` points to the phone.

## Scriptable terminals and events

[Scripts and agents](../guides/daemon.md#scriptable-terminals-and-events) use the local daemon unless given `--host <url>` or `PASEO_HOST`.

Start an interactive terminal, then attach or read its output.

```sh
hexu term run --label dev
hexu term attach dev             # Ctrl+] detaches without closing the shell
hexu term capture dev --lines 40
```

Run a command on the local daemon and return its exit code to your script.

```sh
hexu term run --label checks -- bun test
hexu term wait checks
```

For a remote terminal, [use a path on the remote host and wait for the live exit event](../guides/daemon.md#scriptable-terminals-and-events). To stream agent and terminal events, run `hexu events --type agent,terminal --json`.

Output defaults to text on TTYs and JSON in pipes (`--output auto|text|json`, `--json`, `--quiet`).

## Resource limits and isolation

Set [host limits](../guides/daemon.md#memory-and-cpu-limits) and [workspace isolation](../guides/daemon.md#per-workspace-containment), then verify. Options include Linux cgroup v2 (`Delegate=yes`), systemd slices, Windows Job Objects and POSIX process groups.

```sh
hexu config set memory 16G
hexu config set cpu 95%
hexu config set workspace-sandbox auto
hexu restart
hexu status
```

Linux also supports [bind or tmpfs mounts for temporary files and caches](../guides/daemon.md#temporary-filesystem) and [fixed-size XFS worktrees](../guides/daemon.md#worktrees-on-xfs).
