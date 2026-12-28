# turbopaseo

![turbopaseo](docs/logo.png)

A native [Paseo](https://github.com/getpaseo/paseo) v0.22.4 port using Porffor.

The `paseo` submodule tracks `maci0/paseo` (`0.22.4-bun`), carrying the guarded Porffor
runtime paths directly. Builds apply compiler patches in `patches/porffor/` and dependency
patches in `patches/porffor-node-modules/`. Native binaries go to `builds/` (Paseo's to
`builds/porffor/`), candidate archives to `dist/`.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh
```

On Windows, download `tp-windows-x64.exe` from the
[latest release](https://github.com/maci0/turbopaseo/releases/latest), rename it to `tp.exe` and run
`tp install`.

The script installs `tp`, which installs the latest
[release](https://github.com/maci0/turbopaseo/releases). Both verify each file against its
`.sha256` asset. Under `~/.local` (override with `TP_PREFIX`), `tp` places the release in
`opt/turbopaseo/paseo-<version>-porffor-<host>/` and links `bin/paseo`. On Linux x64 the release
includes [tpui](#tpui), which `tp` links as `bin/tpui` and adds to the desktop's menu.

```
tp status        # installed release, link target, daemon and its limits
tp update        # update tp and Paseo to the latest release; also tp upgrade
tp start         # start the daemon within limits; also tp stop, tp restart
tp config        # show the limits; change one with tp config set
tp install dist/paseo-0.22.4-porffor-linux-x64.tar.gz   # a local build
tp remove        # delete the release and its links; ~/.paseo and tp stay
```

`tp` refuses to replace a `bin/paseo` that is not its own symlink, such as an npm-installed Paseo. A running daemon keeps the old binary until `paseo daemon restart`. The native daemon uses `~/.paseo` and port 6767 like Node Paseo, so stop a Node daemon first or pass `--home` to another directory. Tested against a local stand-in for GitHub releases: download through a redirect, checksum mismatch, install, update and remove. A package installed this way runs `daemon config set`, `daemon start`, `status`, `ls`, `provider ls` and `daemon stop` with the repo hidden.

### Memory limit

On Linux, `tp start` limits the daemon together with its agents, terminals and scripts, by
default to 80% of the installed memory. At the limit the kernel kills a process inside it, usually
the largest, and the rest keep running.

```
tp config set memory 16G  # or 50%, or none
tp config set swap 0      # also cpu 8 (cores) and tasks 4096; no limit by default
tp config unset memory    # back to 80%
tp restart                # apply; stops running agents and terminals
```

`tp config set sandbox` picks what sets the limits. `auto`, the default, takes the first that works:

| Sandbox | Needs | Limits |
|---|---|---|
| `systemd` | systemd and cgroup v2 | all, in a transient scope |
| `cgroup` | a writable `/sys/fs/cgroup` (v2), such as root without systemd | all |
| `ulimit` | nothing | memory of each process, not the total |

`none` sets no limits. macOS and Windows have no limits. `paseo daemon start` sets none itself,
while `paseo daemon restart` keeps those of `tp start`. Without
`loginctl enable-linger`, systemd stops the daemon at logout. `tp start` does not start it at boot.

### Scripts and agents

`tp` prints text in a terminal and JSON otherwise; `-o text` or `-o json` chooses. Results go to
stdout, progress, hints and errors to stderr. `tp` never asks questions, and each kind of error has
its own exit code. `tp schema` describes all commands, fields and codes in the format of
[clispec](https://clispec.dev) 0.2, with one difference taken from its 0.3 draft: text output gets
text errors, not JSON ones. `make tp-check` tests a build.

## tpui

`tpui` is a native desktop client for Paseo, in development. It is in the Linux x64 release and
needs OpenGL and Wayland or X11. It connects to the daemon on port 6767, which `tp start` starts.
`make tpui` builds it from [native/tpui](native/tpui) with Rust 1.98 or newer. The screenshots show
demo data.

![A conversation with its tool calls, tasks and background work](docs/tpui-chat.png)

**Resources** shows the CPU, memory and disk use of every process that agents, terminals and
scripts started, grouped by project and agent. Other tabs list disk space per project, leftover
systemd units and scratch files, and what to clean up.

![Processes of each agent with their CPU, memory and disk use](docs/tpui-resources.png)

**Stroll** (Ctrl+Shift+P) takes your agents to the promenade. Running ones walk, idle ones doze on
a bench, and one that finished waits for you with a balloon. Click an agent to open it.

![Agents walking and dozing on a promenade by the sea](docs/tpui-stroll.png)

| Changes beside the conversation | Subscriptions and their limits |
|---|---|
| ![Changed files in a side panel](docs/tpui-changes.png) | ![Usage of each account](docs/tpui-subscriptions.png) |

| Task board | Schedules and heartbeats |
|---|---|
| ![Agents in columns by what they need](docs/tpui-tasks.png) | ![Agents that run on a timer](docs/tpui-schedules.png) |

## Porffor port

Builds need a C/C++ toolchain (clang is faster than gcc), `pkg-config`, Node 24 or
newer, and the libuv and OpenSSL development headers.

```
git submodule sync
git submodule update --init paseo
make porffor-deps     # npm dependencies of the pinned Paseo
make                  # the CLI
make daemon           # supervisor, daemon, terminal and speech workers
make dist             # everything, packed as a candidate archive; UI= leaves out tpui
```

The first build fetches Porffor at the commit in `porffor-revision`, applies
`patches/porffor/` and prepares it under `.scratch/porffor/`. Set `PORF` to use
another compiler. `make porffor-latest` moves the pin to Porffor's latest release and
runs the native smoke checks; a [scheduled workflow](.github/workflows/porffor-latest.yml)
does the same daily.

`PORFFOR_OPT` sets the C optimisation flags and `PORFFOR_JOBS` the number of parallel C
compilers (default 4).

`make dist` packs the binaries with the assets they load from their own directory.
[Release CI](docs/releases.md) verifies the installed archive before publishing.

## Status

The Linux x64 build of v0.22.4 matches Node on the recorded CLI cases, runs the daemon
with its built-in plugins, and keeps terminals across a daemon restart. On one machine it
started the daemon in 0.8 s (Node: 3.2 s) with about half the memory.
[Benchmarks](docs/performance.md)

Claude and OpenCode agents, relay, speech and the browser app work natively. Plugins
run natively without Node.js. An external plugin with server code is compiled on first load,
which needs `clang` and takes about a minute; the result is cached. The release workflow builds and
checks Linux x64 (Ubuntu 24.04), macOS arm64 and x64, and Windows x64.

[Porffor verification and methodology](docs/porffor-port.md) ·
[Research](docs/porffor-research.md) ·
[Experiment roadmap](docs/porffor-roadmap.md) ·
[Fixes to send to Porffor](docs/porffor-upstream.md)

## Docs

- [Performance](docs/performance.md): benchmarks
- [Upstream candidates](docs/upstream.md): fixes worth sending to other projects
