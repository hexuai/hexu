# Containment of workspaces and folders of the daemon

The [README](../README.md#memory-and-cpu-limits) describes `tp` and the limits of the daemon as a whole.

## Per-workspace containment

Off by default (`workspace-sandbox=none`). When enabled, agents, MCP stdio servers, terminals, and workspace scripts run inside per-workspace containment stored under `daemon.workspaceSandbox` in `<PASEO_HOME>/config.json` (changes reload live):

```sh
tp config set workspace-sandbox auto   # none, auto, cgroup, systemd, job, or process-group
tp config set workspace-memory 4G      # or 25%, or none (at least 16M)
tp config set workspace-cpu 50%        # or 2, 0.5, or none
tp config set workspace-swap 0         # or size, or none
tp config set workspace-tasks 512      # at least 16, or none
tp config unset workspace-sandbox      # disable
```

| Mode | Platform | Behavior |
| --- | --- | --- |
| `cgroup` | Linux (cgroup v2) | Child cgroups (`workspaces/ws_*`) under `tp`'s delegated parent cgroup (`daemon/` + `workspaces/`), enforcing global + per-workspace caps, fair CPU sharing (`cpu.weight`), workspace-scoped OOM kills, and atomic `cgroup.kill` on archive. |
| `systemd` | Linux (systemd) | Per-workspace transient user slices (`paseo-<home>-ws_*.slice`) with runtime limits and `systemctl stop` teardown. |
| `job` | Windows (8+) | Per-workspace named Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, no breakaway) with memory/CPU/process caps and `TerminateJobObject` on archive. |
| `process-group` | macOS / POSIX | Best-effort process-group and env-marker (`PASEO_WORKSPACE_SANDBOX_ID`) tracking and orphan cleanup; does **not** enforce aggregate RAM, CPU, or task caps. |
| `auto` | All | Linux: `cgroup` → `systemd` → `process-group`; Windows: `job`; macOS: `process-group`. |

- On Linux, `tp start` delegates the daemon scope (`Delegate=yes`) into `daemon/` and `workspaces/` before launching Bubblewrap (`*-mount`), so per-workspace cgroups stay bounded by the global `memory`/`swap`/`cpu`/`tasks` ceiling and compose with plugin `launchWrap` hooks and `bwrap` mounts.
- Active workspace cgroups/slices/jobs/PID files are tracked in `<PASEO_HOME>/workspace-sandboxes.json` (mode `0600`), so archiving a workspace after `tp restart` still terminates pre-restart terminals and double-forked/`setsid()` orphans without harming sibling workspaces.
- `tp status` shows active workspace cgroup count and memory under `limits`; `tp doctor` flags `workspace-sandbox=cgroup` when the running daemon lacks a delegated `workspaces/` subtree.

## Automatic disk I/O limits on Linux

In **Resources → Auto I/O**, choose **Auto** to limit disk activity when Btrfs commits stall, metadata space runs low, or the kernel reports I/O pressure, writeback or busy disks. Pressure raises the limit's severity immediately. Three consecutive calmer samples lower it one step.

| Setting | Read cap per disk | Write cap per disk |
| --- | --- | --- |
| Gentle | Unlimited | 150 MiB/s, 2,000 IOPS |
| Heavy | 150 MiB/s, 2,000 IOPS | 40 MiB/s, 500 IOPS |
| Strict | 50 MiB/s, 500 IOPS | 10 MiB/s, 150 IOPS |

The control requires a local daemon with a dedicated systemd unit and a writable cgroup v2 `io.max`. It targets the populated `workspaces/` subtree when available, otherwise the daemon and its children. The menu shows the target and disks. Existing disk caps prevent activation. **Off** or a normal TPUI exit removes this session's limits.

## Temporary, scratch, and cache filesystems

On Linux (especially Btrfs hosts), Paseo and its agents can use separate RAM-backed `tmpfs` or dedicated disk mounts (e.g. ext4/XFS loopback) for high-churn temp, scratch, and cache directories:

| Folder | `tp config` key | Env vars set | Typical agent writes |
| --- | --- | --- | --- |
| `/tmp` | `tmp-mount` | `TMPDIR`, `TMP`, `TEMP` | temp files, sockets, build scratch |
| `/var/tmp` | `var-tmp-mount` | — | persistent temp files |
| `~/.scratch` | `scratch-mount` | — | user-home agent scratch folders |
| `~/.cache` | `cache-mount` | `XDG_CACHE_HOME` | `uv`, `pip`, `go-build`, `zig`, `ccache`, `sccache`, `pnpm`, `yarn`, Playwright, HuggingFace, clones |
| `~/.npm` | `npm-mount` | `npm_config_cache` | `npm` / `npx` package cache and logs |

Keep `PASEO_HOME` and project repositories outside replaced folders. For `~/.cache` and `~/.npm`, prefer a persistent disk mount over `tmpfs` (a `tmpfs` starts empty on every daemon start and holds caches in RAM); copy any needed existing host caches into the mount directory first. Programs outside the daemon keep using the host directories.

### Daemon started by `tp`

```sh
# RAM-backed tmpfs for disposable temp/scratch folders:
tp config set tmp-mount tmpfs
tp config set var-tmp-mount tmpfs
tp config set scratch-mount tmpfs

# Disk-backed mount for large reusable caches (or tmpfs if desired):
tp config set cache-mount /mnt/paseo-xfs/cache
tp config set npm-mount /mnt/paseo-xfs/npm

tp stop && tp start
```

Requires Bubblewrap (`bwrap`), unprivileged user namespaces, and a short writable `XDG_RUNTIME_DIR` outside the replaced folders for IPC. `tmpfs` counts against the daemon cgroup memory budget. A full `tp stop` / `tp start` is required so terminal workers inherit the mounts (closes running terminals). Unset with `tp config unset <key>`.
