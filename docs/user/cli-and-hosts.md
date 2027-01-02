# CLI and remote hosts

[Install](../guides/daemon.md#installation) the standalone [CLI](https://github.com/hexuai/hexu-cli). Inspect flags and output fields with `hexu help <command>` or `hexu schema <command>`.

See [where your agents run](hosting.md) to distinguish host selection from moving a session.

## Daily lifecycle commands

- [`hexu start` or `hexu restart`](../guides/daemon.md#commands) with saved limits. When the running `hexu-server` supports warm handover (`handover.json`), `hexu restart` and `hexu update --apply` warm the replacement gateway in the background before transferring the listening socket (on Unix via `SCM_RIGHTS`) and rolling back automatically if warm-up fails. On cutover, established WebSocket clients reconnect cleanly to the new gateway. Use `hexu reload` to switch workers without interrupting agents or terminals. `hexu stop` ends both.
- [Check health](../guides/daemon.md#diagnostics) with `hexu status`, diagnose with [`hexu doctor`](https://github.com/hexuai/hexu-cli/blob/main/docs/user/doctor.md), and tail logs with `hexu logs [-n N] [-f]` (100 lines by default).
- Manage the user service (Linux systemd `hexu.service` with `Type=notify` and `ExecReload=... daemon handover`, macOS LaunchAgent `ai.hexu.service`, or Windows Scheduled Task `hexu`) with `hexu service` followed by `install`, `start`, `stop`, `restart`, `enable`, `disable`, `status`, or `remove`.
- [Preview updates](../guides/daemon.md#updates-and-rollback) with `hexu update --check`. Drop `--check` to install. Select one component with `--only-ui`, `--only-daemon`, or `--only-hexu`. See [automatic rollback and recovery](../guides/daemon.md#earlier-versions-and-automatic-rollback).
- Validate plugin manifests locally or in CI with [`hexu plugins validate`](https://github.com/hexuai/hexu-cli/blob/main/docs/user/plugin-validation.md), control the loopback proxy with `hexu proxy status|enable|disable`, and run headless turns from stdin with [`hexu headless`](https://github.com/hexuai/hexu-cli/blob/main/docs/headless.md).

## Remote hosts over SSH (`hexu ssh`)

Use [OpenSSH aliases and authentication](../guides/daemon.md#connect-over-ssh-hexu-ssh) without relay pairing:

```sh
hexu ssh --list
hexu ssh devbox              # check daemon, tunnel over loopback, open hexu-ui
hexu ssh devbox --bootstrap  # install or start remote server if needed
```

## Pairing mobile devices (`hexu pair`)

On the host, run `hexu status`, then run `hexu pair --relay` to enable relay and print the QR code and link. If relay is already enabled, use `hexu pair`. Keep both private. Scan the code or paste the complete link into the client. For a direct connection, enter a WebSocket address the client can reach. See the [mobile guide](mobile.md) for device-specific steps and [pairing options](../guides/daemon.md#pair-another-device) for CLI flags.

## Scriptable terminals and events

[Scripts and agents](../guides/daemon.md#scriptable-terminals-and-events) use the local daemon unless given `--host <url>` or `PASEO_HOST`.

Start an interactive terminal, then attach or read its output:

```sh
hexu term run --label dev
hexu term attach dev             # Ctrl+] detaches without closing the shell
hexu term capture dev --lines 40
```

Run a command on the local daemon and return its exit code to your script:

```sh
hexu term run --label checks -- bun test
hexu term wait checks
```

For a remote terminal, [use a path on the remote host and wait for the live exit event](../guides/daemon.md#scriptable-terminals-and-events). To stream agent and terminal events, run `hexu events --type agent,terminal --json`.

Output defaults to text on TTYs and JSON in pipes (`--output auto|text|json`, `--json`, `--quiet`).

## Resource limits and isolation

Set [host limits](../guides/daemon.md#memory-and-cpu-limits) and [workspace isolation](../guides/daemon.md#per-workspace-containment), then verify. Options include Linux cgroup v2 (`Delegate=yes`), systemd slices, Windows Job Objects, and POSIX process groups:

```sh
hexu config set memory 16G
hexu config set cpu 95%
hexu config set workspace-sandbox auto
hexu restart
hexu status
```

Linux also supports [bind or tmpfs mounts for temporary files and caches](../guides/daemon.md#temporary-filesystem), [per-workspace directory shadows](https://github.com/hexuai/hexu-cli/blob/main/docs/user/directory-shadows.md) (`hexu config set directory-shadows`), and [fixed-size XFS worktrees](../guides/daemon.md#worktrees-on-xfs).
