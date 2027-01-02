# Agent Freeze (Experimental)

Experimental. Freeze in memory or suspend to disk. Live connections can time out, a session checkpoint ends running commands, and process images may contain secrets—try a disposable agent first.

![Freeze in memory and Suspend to disk in the chat composer](assets/screenshot-freeze.png)

[Active and suspended agents](assets/screenshot-status.png) · [Resume from disk](assets/screenshot-resume.png)

## Plugin metadata

| Field | Value |
| --- | --- |
| **Plugin ID** | `agent-freeze` |
| **Display name** | Agent Freeze (Experimental) |
| **Summary** | Experimental. Freeze in memory or suspend to disk. |
| **Minimum daemon (`requirements.paseo`)** | `>=0.23.0` |
| **Experimental** | Yes (`"experimental": true`) |
| **Entrypoints** | `index.server.ts`, `index.hexu.tsx` (native Hexu UI), Rust helper `server/` |
| **Native build** | `cargo install --locked --path server` |

## Host compatibility

- **Hexu (`hexu-ui` / `hexu-server` / `hexu-cli`):** Full support. `hexu-server` 1.0.4 and later bundle the native `hexu-agent-freeze` helper automatically; older releases need Rust on the daemon host to run `cargo install --locked --path server`. Enable **Settings → Experimental → Compiled plugins** in `hexu-ui` to render the native **Agent Freeze (Experimental)** page and `/freeze` slash command.
- **Upstream Paseo (desktop / mobile / web / daemon `>=0.23.0`):** The daemon server (`index.server.ts`), RPCs, and the five interactive agent tools load via `paseo-plugin.json`. Stock Paseo requires Rust on the daemon host so managed installation can run the manifest build command (`cargo install --locked --path server`). No Paseo React Native client (`index.client.tsx`) is shipped, so upstream Paseo desktop, mobile, and web do not render a built-in UI screen.

## Install and reload

From the `hexu` repository root:

- **Hexu CLI:**
  ```sh
  hexu plugin add "$PWD/plugins/agent-freeze" --enable
  # For a linked development checkout (build the helper first if not on hexu-server 1.0.4+):
  (cd plugins/agent-freeze && cargo install --locked --path server)
  hexu plugin add "$PWD/plugins/agent-freeze" --link --enable
  # Reload after server edits:
  hexu plugin reload agent-freeze
  ```
- **Upstream Paseo CLI:**
  ```sh
  paseo plugin install "$PWD/plugins/agent-freeze"
  # Reload after updates:
  paseo plugin reload agent-freeze
  ```

## Manager integration

- **`managerSummary` (`agent-freeze`):** Registered via the read-only `manager.summary` RPC and available headlessly through `manager_plugin_summaries`. Reports Agent Freeze backend capabilities, watcher count, and saved freeze/checkpoint counts and storage totals.
- **`managerActions`:** None declared in `paseo-plugin.json`. In `hexu-ui` (with compiled plugins enabled), the native client registers `agent-freeze.open` (`/freeze`) via `ui.action`, and interactive agents (including Manager) receive the five session tools (`agent_freeze_capabilities`, `agent_freeze`, `agent_freeze_list`, `agent_resume`, `agent_checkpoint_delete`) at session open.

## Setup and use

1. `hexu-server` 1.0.4 and later ship the native helper `hexu-agent-freeze`. Older releases and stock Paseo need Rust on the daemon host: managed installation then builds the helper. For a linked checkout run `cargo install --locked --path server` in this directory.
2. Enable the plugin. In `hexu-ui`, enable **Settings → Experimental → Compiled plugins**, then open **Agent Freeze (Experimental)** or run `/freeze`. Refresh to probe the host. Only uniquely tagged trees and dedicated machines qualify.
3. Choose **Freeze** for memory or **Suspend to disk** for the displayed checkpoint kind. Use **Resume** on the same host. Delete discards the local checkpoint; it does not delete the conversation.
4. If a restore fails, keep the private checkpoint directory. Check the reported cause and restore the same executable, files, mounts, account and provider configuration before retrying.

Helper lookup order: daemon environment variable `HEXU_FREEZE_HELPER` (set by `hexu-server` unless you set it), then `hexu-agent-freeze` on `PATH`, then `$CARGO_HOME/bin` (`~/.cargo/bin` by default). If none exists, the plugin reports the missing helper and freezes nothing.

## Engines

| Driver | Behavior |
| --- | --- |
| `linux-cgroup` | Freeze an exclusive writable cgroup v2 leaf. Confirm through `cgroup.events`. Otherwise stop individual processes using pidfds. |
| `windows-win32` | Suspend owned descendants through process handles. Optional `trim` requests working set eviction. |
| `macos-posix` | Stop owned processes individually. Check creation times before signaling. |
| `linux-criu` | Save an isolated Linux process image. Restore into a fresh PID namespace. |
| `microvm` | Pause a dedicated machine or restore a stopped machine from a portable snapshot. |

**Memory** keeps RAM on the host for native agents. The driver stops parents first, repeats discovery until stable and resumes children first. PID reuse, changed membership or reboot can make a memory record stale. A VM pause uses the runtime's own recovery storage.

**Durable session** requires a provider persistence handle. The plugin saves the agent identity, provider handle, workspace, working directory, model, effort, safe identity variables and child executable names. It cancels an active turn, stops remaining owned processes and uses the daemon's session reload API on resume. Provider history must still exist. Heap, terminal state, child commands and in-flight requests are lost. A Windows working set trim cannot guarantee a specific amount of reclaimed RAM.

**CRIU image** requires Linux user and PID namespaces, ptrace access, CRIU, `unshare`, `nsenter` and `setsid`. Launch a file-backed, independently reconnectable worker with `hexu-agent-freeze launch PROGRAM ARGS...` in its tagged agent environment. Redirect output and errors to persistent files. The launcher disconnects stdin. This path uses namespace capabilities, never host root. The feature probe cannot guarantee that CRIU supports every descriptor. The dump uses `--unprivileged --shell-job --tcp-close --ghost-limit 16M`. The application must reconnect TCP. External daemon pipes, PTYs, shared Unix sockets and arbitrary provider IPC cannot be reattached by this plugin. Use session recovery for ordinary interactive agents.

Internal pipes work when the tree holds both ends. After restore the helper can report different host PIDs. The plugin checks the process names and parent-child relationships before removing the image.

**Dedicated machines** require a trusted agent-to-machine association. The agent's `agent-freeze.machine` metadata supplies `name`, `owner`, `branchable` and optional `socket` and `overlay`. The runtime listing must independently match the namespaced `hexu-` name, `hexu-ui` owner label and `hexu-agent-id` label. Workspace sharing alone never authorizes suspension. Start the machine with `--branchable` for snapshots. Memory and older pause-based disk records need the original runtime storage and overlay.

**Disk resume replaces the stopped machine and its disks.** Suspend writes `machine.checkpoint`, stops the source and labels it with the image digest. Resume verifies the image and binding, removes the matching stopped source if present, then recreates the named machine with its saved identity and labels. Keep the machine under exclusive control until resume completes. If creation fails, keep the checkpoint and retry after correcting the cause.

Quiesce external writes before suspension. The source can run while the runtime packages the checkpoint. Restoring can replay those writes. Host folders stay outside the image. Keep them at the same paths with the same access modes. Only direct read-only and read-write directory mounts are supported.

## Linux guests

For WSL2 or an always-running dedicated Linux guest, install the same helper and CRIU on the guest `PATH`. The command must run as an ordinary guest user. Mount only that agent's checkpoint directory at the corresponding path under a persistent guest directory. The plugin verifies a private mount token before dumping or restoring.

Place an owner-controlled `guests.json` alongside `checkpoints/`. Map each agent ID to `{"distro":"Ubuntu","directory":"/images"}` for WSL2, or to `{"machine":{"name":"hexu-test","owner":"OWNER","branchable":false},"directory":"/images"}` for a dedicated machine. The latter uses guest processes instead of pausing the entire machine. Use the guest account's numeric `uid` (default `1000`) beside `machine`. Keep the VM running for inspection and restore. Guest images retain Linux constraints.

## Contract, permissions, and safety

- **Permissions:** All plugin RPCs (`agent_freeze.dashboard`, `agent_freeze.watch`, `manager.summary`, and the five `agent_freeze*` RPCs) default to daemon-owner `daemon.manage` access.
- **Session tools:** The five interactive tools register at session open, including Manager (Manager's bundle and prompt stay unchanged): `agent_freeze_capabilities`, `agent_freeze`, `agent_freeze_list`, `agent_resume`, and `agent_checkpoint_delete` (requires `confirm: true`). Auto selects memory; supply `kind` to require a particular disk engine. No tool accepts a PID, executable, or image path.
- **Storage and trust boundaries:** The daemon owns `plugin-data/agent-freeze/checkpoints/<agentId>/` under its data home. Use a private persistent volume and keep backups encrypted because memory/disk images can hold secrets. The plugin checks ownership, ancestry, and exact `HEXU_AGENT_ID` or `PASEO_AGENT_ID` tags, but same-user environment tags are not a security boundary against malicious local programs.

## Verification

In a disposable, non-root environment run `cargo test --locked --manifest-path server/Cargo.toml`, `cargo build --locked --manifest-path server/Cargo.toml`, and `bun test tests`. Set `TEST_CGROUP` to an empty writable delegated leaf to require freezer coverage. For isolated Linux image checks, compile `cc tests/fixture.c -o server/target/debug/tree` and run `TEST_CRIU=1 bun test tests`. The fixture checks seven processes across three levels with bidirectional pipes, open append files, and in-memory counters.

## Further reading

- [Write and ship a plugin](../../docs/guides/writing-plugins.md)
- [`hexu-ui` plugin interface](../../docs/reference/plugin-interface.md)
- [Plugin summaries contract](../../docs/reference/plugin-summaries.md)
