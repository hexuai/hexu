# CLI and remote hosts

Use the standalone [`hexu` CLI](https://github.com/maci0/hexu-cli) to install, supervise, diagnose, and script local and remote daemons. Run `hexu help <command>` or `hexu schema <command>` for machine-readable flags and output fields. For full reference details, see the [daemon guide](../guides/daemon.md).

## Daily lifecycle commands

| Command | Action |
| --- | --- |
| `hexu start` / `hexu stop` | Start (with saved resource limits) or stop the local daemon. |
| `hexu reload` | Hot-reload the daemon worker into the active release while keeping agents and terminals running. |
| `hexu restart` | Restart supervisor and worker with saved limits. |
| `hexu status` / `hexu doctor` | Inspect release, uptime, health, limits, providers, relay, skills, and Computer Use readiness. |
| `hexu logs [-n N] [-f]` | Tail daemon logs (default 100 lines). |
| `hexu service install \| status \| remove` | Register, inspect, or remove the OS user service (`hexu.service`, LaunchAgent, Scheduled Task). |
| `hexu update [--check] [--only ui\|daemon\|hexu]` | Check or apply updates across independent tracks; automatic rollback restores the prior working version on failed startup. |
| `hexu rollback [tag]` / `hexu releases` / `hexu prune` | Inspect retained versions or roll back a component. |

## Remote hosts over SSH (`hexu ssh`)

Connect to a remote daemon over OpenSSH (`~/.ssh/config` aliases, `User`, `Port`, `IdentityFile`, `ProxyJump`, and SSH agent) without relay pairing:

```sh
hexu ssh --list              # list concrete Host aliases from ~/.ssh/config
hexu ssh devbox              # check remote daemon, open persistent loopback tunnel, launch hexu-ui
hexu ssh devbox --bootstrap  # install or start remote hexu-server if missing/stopped
```

`hexu ssh` allocates a stable local port (`16767..17766`), registers the endpoint in `<home>/hosts.json`, and supports `--no-open`, `--port`, `--remote-port`, and `--json`. See [SSH details](../guides/daemon.md#connect-over-ssh-hexu-ssh).

## Pairing mobile devices (`hexu pair`)

Run `hexu pair` (pass `--relay` to enable relay pairing) to display a QR code and pairing link for hexu mobile or compatible Paseo clients. Anyone holding the link can access the daemon; keep it private.

## Scriptable terminals and events

Drive persistent daemon terminals and subscribe to live events from shell scripts or agents (target local daemon, `--host <url>`, or `PASEO_HOST`):

```sh
hexu term run --label checks -- bun test
hexu term wait checks
hexu term capture checks --lines 40
hexu term attach checks          # Ctrl+] detaches while keeping the shell running
hexu events --type agent,terminal --json
```

See [scriptable terminals and events](../guides/daemon.md#scriptable-terminals-and-events).

## Resource limits and isolation

Configure host limits and Linux mounts with `hexu config set` and verify with `hexu status`:

```sh
hexu config set memory 16G
hexu config set cpu 95%
hexu config set workspace-sandbox auto
hexu restart
```

- **Global and per-workspace containment:** Supports Linux cgroup v2 (`Delegate=yes`), systemd slices, Windows Job Objects, and POSIX process groups. See [memory/CPU limits](../guides/daemon.md#memory-and-cpu-limits) and [per-workspace containment](../guides/daemon.md#per-workspace-containment).
- **Linux mount namespaces and XFS worktrees:** Bind-mount or `tmpfs`-mount `/tmp`, `~/.scratch`, and `~/.cache`, or place Git worktrees on a fixed-size XFS mount. See [temporary filesystem](../guides/daemon.md#temporary-filesystem) and [worktrees on XFS](../guides/daemon.md#worktrees-on-xfs).
- **Scripting output:** Defaults to text in a TTY and JSON in pipes (`--output auto|text|json`, `--json`, `--quiet`).
