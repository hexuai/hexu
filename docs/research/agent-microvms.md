# Agent isolation with microVMs

Checked 2026-12-30. Use **Firecracker** (Linux) and **Tart** (Apple silicon) when TurboPaseo must own guest, disks, and resumable session. Start with **Docker Sandboxes** on Windows; keep WSL2+Firecracker where nested KVM passes.

For **one CLI and RAM resume across all three OSes**, evaluate [smolvm](https://github.com/smol-machines/smolvm) first (Linux guest on Windows). [Docker Sandboxes](https://docs.docker.com/sandboxes-cli/) packages more tooling/auth; only cloud preserves processes across stop. Remote Linux hides host differences when off-machine checkouts are acceptable.

[All documentation](../README.md) · [Try a job](#shipped-in-tpui) · [Comparison](#cross-os-abstraction-and-suspend-support) · [Lifecycle design](#proposed-lifecycle) · [Roadmap](#roadmap-and-acceptance-tests)

## Shipped in TPUI

TPUI uses smolvm directly on Linux, macOS, and Windows, running a non-interactive guest command per prompt in a local workspace: one-shot or [persistent smolvm](#keep-a-smolvm-machine).

1. Select a disposable, secret-free workspace for the first run.
2. Open **Settings → Experimental** at the Experimental level. Enable **Run agents in microVMs** and follow [the setup checks](#set-up-smolvm).
3. Set **Workspace** to **Protect host** (read-only share) or **Read-write** (guest can edit host files). Both mount at `/workspace` and expose hidden files, Git metadata, and project config.
4. Set **Network** to **Offline** or **Allow**. With **Allow**, private addresses are blocked, but agents can still read hidden workspace files such as `.env` and send their contents over the network. Host image pulls and diagnostics can still use the network.
5. Use the [default OpenCode image](#choose-an-image) or set a trusted custom image and its guest command. TPUI accepts a JSON array containing the executable, its arguments, and any end-of-options marker. TPUI appends the prompt as one argument.
6. Select **Test run** in Settings to check the default image in an empty temporary project. TPUI runs `opencode --version` with **Protect host** and guest networking off.
7. [Log in inside a persistent machine](#log-in-inside-the-machine) to use a provider. In **New agent → New microVM agent**, select **Run in microVM** to send a task.

Text-only panel with a separate draft (ordinary chat uses the daemon). Shows output tail on exit and keeps the draft on failure; closing clears the in-memory result. 30-min job limit. Keep TPUI open and check for leftover VMs after an interruption or timeout.

The composer control shows the workspace machine's state when MicroVM agents are enabled or a persistent machine is running or suspended. Click, right-click, or press Shift+F10 while focused to manage the machine or open its page. Network, workspace access, and resource choices set defaults for new machines.

The launcher inherits only OS profile, search path, runtime-dir, and temp-dir variables; review the runtime's own profile and integrations before running a guest.

### Set up smolvm

**System checks** reports the binary, runtime health, hardware virtualization, and hypervisor access separately. **Missing** means the check found an absent component. **Failed** means the check found a problem. **Unknown** means the available evidence did not establish the result. The runtime check requires smolvm 1.39.0 or later, a successful `smolvm machine ls`, and support for resource limits. A passing setup check verifies its prerequisite only.

1. Review the displayed command. TPUI uses [Arch or CachyOS `extra`](https://archlinux.org/packages/extra/x86_64/smolvm/) with `sudo pacman -S smolvm` and [Homebrew](https://github.com/smol-machines/homebrew-tap) with `brew install smol-machines/tap/smolvm` on Apple silicon. On other supported Linux hosts and x64 Windows it uses a [pinned release](https://github.com/smol-machines/smolvm/releases/tag/v1.46.5) and verifies SHA-256 before extraction.
2. Select **Install** and confirm to run the command in a local TPUI terminal, or select **Copy** to run it yourself. Enter any sudo password directly in the terminal.
3. TPUI rechecks setup when the install command exits and returns to the checks after a successful install if you are still viewing its terminal. On failure, review **View install terminal** and select **Retry**. Use **Recheck** after changing firmware, hypervisor settings, or permissions yourself.

On Linux, check KVM availability and read/write access to `/dev/kvm`. If group membership changed, start a new login session before rechecking. On macOS, the check reads the host’s Hypervisor.framework capability and the runtime binary’s hypervisor entitlement. On Windows, check that Windows Hypervisor Platform is enabled and that the Windows hypervisor is running.

Manager’s `manager_microvm_action` inspect returns the displayed checks in `data.setup.checks`. It returns the same suggested shell and command in `data.setup.install` when guided installation is available.

### Choose an image

**Default image** is the official OpenCode 2.7.0 image (OpenCode is [MIT licensed](https://github.com/anomalyco/opencode/blob/v2.7.0/LICENSE)). Settings and the agent panel show its full source before launch.

```text
ghcr.io/anomalyco/opencode:2.7.0@sha256:eec89022e4457f0d8039f279ac30a12724c705a78f5d24ed57cbca2db0d7739c
```

The OCI index has Linux amd64 and arm64 images. Their compressed layers total 141,498,962 bytes and 140,180,886 bytes, respectively. Use **Check for newer OpenCode** to find the current stable release. To switch, verify the matching tag and digest in the [OpenCode registry package](https://github.com/anomalyco/opencode/pkgs/container/opencode) and enter the pinned reference in **Image**. **Reset to default** restores the bundled reference.

smolvm uses the full explicit command for both one-shot runs and persistent exec. TPUI passes `opencode run -- <prompt>` as separate arguments. The OCI entrypoint is used when no explicit workload is supplied. A new persistent machine using the default image runs an idle process so it can accept exec and interactive login commands.

The default image is Alpine 3.25.1 with musl. **glibc-only programs won't run on Alpine.** Use a trusted glibc-based guest image if your project needs them. The stock image lacks Git, curl, and system ripgrep. Shell commands and hooks that call these tools fail. Without Git, the agent cannot use Git commands to inspect diffs, clone, or commit, and OpenCode's Git worktree mode requires Git.

### Build an image with tools

The [optional Dockerfile](../../native/tpui/microvm/Dockerfile) adds Git, curl, ripgrep, CA certificates, and Bash to the pinned image. Build on a machine that can reach GHCR and Alpine's package repository. If smolvm cannot download the registry image, transfer the resulting archive from that machine.

Run these commands from the repository root.

```sh
docker build -t tpui-opencode:2.7.0-tools - < native/tpui/microvm/Dockerfile
docker save -o tpui-opencode-tools.tar tpui-opencode:2.7.0-tools
```

Use an archive built for the smolvm host architecture. Enter its absolute path in **Image** and keep the OpenCode guest command. The build installs packages and keeps credentials out of the image. If a persistent machine already exists, follow [the machine controls](#keep-a-smolvm-machine) before adopting the new image.

### Log in inside the machine

Use a persistent machine with **Allow** network access so the guest can reach your provider.

1. Select **New microVM agent → Persistent → Create and start**. After **Running** appears, copy the machine name from its status.
2. In a local terminal, replace `MACHINE` with that name and run `smolvm machine exec --name MACHINE -it -- opencode auth login`.
3. Follow the provider prompts in the guest. Enter credentials only in the provider flow. Keep host logins and API keys out of the image, shared workspace, and guest command arguments.
4. Run tasks in that persistent machine. One-shot machines have fresh guest storage and cannot use its login. Destroying the persistent machine deletes its guest credentials.

### Set smolvm limits

In **Settings → Experimental**, set **Default session** to **One-shot** or **Persistent**. Sliders and reset buttons also appear under **Size of new machines** on the page. TPUI shows binary units (1 GB = 1024 MiB).

| Setting | Default | TPUI range | Flag |
| --- | --- | --- | --- |
| CPUs | 2 | 1–16 vCPUs | `--cpus` |
| Memory | 2 GB | 0.5–32 GB | `--mem` |
| Disk | 10 GB | 1–128 GB | `--storage` |

Passed to `machine run` and `machine create`. **Disk** covers image layers and guest data (not shared host writes or RAM snapshots). The status of a persistent machine shows its limits; changing defaults leaves existing machines unchanged.

### Keep a smolvm machine

Open **New microVM agent** → **Persistent** (requires `machine create --label` and `machine ls --json`). One machine per canonical folder; survives panel/TPUI close.

1. Select **Create and start**. For a custom image, verify that its default workload is safe to start. TPUI verifies existing folder records via `smolvm machine ls --json` and attaches them.
2. When **Running**, click **Run in microVM** to run `machine exec` in `/workspace`. Guest files and processes persist; the harness owns its history.
3. Click **Suspend** and wait for **Suspended**. **Resume** restores RAM; **Stopped** offers **Start** (disk boot, no RAM).
4. Click **Destroy** → **Destroy machine** to delete guest disks and RAM while keeping host edits.

Probes [RAM pause/resume](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md), starts compatible machines `--branchable`; **Suspend** = `machine pause`. Host-backed layers (unpacked root dirs) block capture; use an archive. Saved RAM holds secrets; shared folder can drift while suspended.

After interruptions/external edits: **Check again** beside the status. Checks label, mount, net policy pre-op (plus limits on interrupted-create adopt). Gone machine clears record. Changed image/access requires restore or destroy; never revokes running access. Failed resume never boots fresh.

### Control MicroVMs from Manager

Use the [Manager MicroVM action](../../plugins/paseo-manager/README.md#microvms) when operating through a Manager chat. It uses the same local diagnostics, installer, settings, and persistent workspace records as TPUI. Follow the action reference for preview, confirmation, inventory, and guest task monitoring.

## Cross-OS abstraction and suspend support

**Live pause**: execution halted, RAM in host. **Saved machine**: restores processes from RAM + devices + matching disks. **Disk persistence**: fresh boot. Guest RAM snapshots cannot roll back shared host dirs, external services, or expired creds. Host upgrades: [agent suspension](agent-suspend-research.md).

Boot figures = upstream claims (differing endpoints/caches, not TPUI benchmarks). “Measure” = no comparable guarantee. Cold launch includes pull, provisioning, transfer, readiness, sign-in.

| Option | Isolation boundary | Suspend, resume & snapshots | Boot evidence / main cost |
| --- | --- | --- | --- |
| [Firecracker](https://firecracker-microvm.github.io/) | Linux KVM, kernel/VMM (WSL2 nested KVM). Low abstraction. | [Pause, full/diff RAM](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md); disks separate. | <125 ms minimal; copies/agent add time. |
| [Tart](https://tart.run/quick-start/) | Apple VZ/clone (macOS/Linux); Apple silicon only. | [Suspendable](https://github.com/cirruslabs/tart/blob/main/Sources/tart/Commands/Run.swift); [2.42](https://github.com/cirruslabs/tart/releases/tag/2.42.0) Linux stable ID. | Measure clone/boot/handshake; multi-GiB bases. |
| [smolvm](https://github.com/smol-machines/smolvm) | CLI/API (KVM, HVF, Win x64 WHP); kernel/machine. | [Branchable](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md) RAM/disk; [Windows](https://github.com/smol-machines/smolvm/blob/main/docs/limitations.md) pause/resume. Live branching requires freezing the source; active virtiofs DAX mappings can block capture. | Subsecond; measure unpack/mount. |
| [Docker Sandboxes](https://docs.docker.com/sandboxes/architecture/) | Desktop CLI; microVM/sandbox (Linux kernel+Engine). | [Local stop](https://docs.docker.com/sandboxes/lifecycle/): files; templates: images. [Cloud stop](https://docs.docker.com/reference/cli/sbx/stop/): RAM/disk under the same ID, subject to lifetime and host failure. | Measure kit pull vs restart; attach skips boot. |
| [Edera Protect](https://docs.edera.dev/technical-overview/architecture/overview/) | Cluster API; Xen-derived type-1 (Linux); kernel/zone. | [1.13](https://docs.edera.dev/reference/cli/v1.13.0/): suspend/resume, gated export/import (RAM/vCPUs/devices). | Measure zone vs node/pull. |
| [Cloud Hypervisor](https://www.cloudhypervisor.org/) | Linux VMM (KVM/MSHV); not native Windows. | [Pause/snapshot/restore](https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md) (RAM+devices); validate ext devices. | <100 ms userspace (direct kernel). |
| [libkrun](https://github.com/libkrun/libkrun), [krun](https://github.com/containers/crun/blob/main/krun.1.md), [krunvm](https://github.com/libkrun/krunvm) | KVM/HVF (WHP evolving); krun=OCI, krunvm=Buildah. | No uniform resume; [upstream issue](https://github.com/libkrun/libkrun/issues/748). | Measure init/image prep. |
| [muvm](https://github.com/AsahiLinux/muvm) | Linux desktop via libkrun; shared guest. | Live reuse only. | Measure boot vs dispatch. |
| [Podman Machine](https://docs.podman.io/en/latest/markdown/podman-machine.1.html) | QEMU/VZ/WSL2/Hyper-V; shared kernel. | Disk only; no portable RAM save. | Measure provision vs warm container. |
| [Kata Containers](https://github.com/kata-containers/kata-containers/blob/main/docs/hypervisors.md) | OCI/K8s Linux; VM/pod (QEMU/CH/Firecracker). | Snapshot misses pod/volumes/net; [issue](https://github.com/kata-containers/kata-containers/issues/13754). | Measure shim, agent, volumes, CNI. |
| [Virtualization.framework](https://developer.apple.com/videos/play/wwdc2023/10007/) / [apple/container](https://github.com/apple/container) | Mac framework or Linux VM/container (Apple silicon). | VZ: device-dependent; container: no RAM API. | [Containerization](https://github.com/apple/containerization): subsecond (tuned kernel). |
| [Lima](https://lima-vm.io/docs/config/vmtype/) | QEMU (Linux), VZ/QEMU (Mac), WSL2 (Win); dedicated instance. | [Snapshots](https://lima-vm.io/docs/config/snapshots/): RAM only on running mountless QEMU. | Measure setup, cloud-init, SSH. |
| [OrbStack](https://docs.orbstack.dev/machines/isolated) | Mac only; shared kernel in outer VM ([arch](https://docs.orbstack.dev/architecture)). | Disk/idle mgmt; no RAM guarantee. | Measure outer VM vs dispatch. |
| [Hyper-V](https://learn.microsoft.com/en-us/virtualization/hyper-v-on-windows/user-guide/checkpoints) | Windows-only; full VM/agent. | Standard/save: RAM; production: fresh boot. | Measure boot/restore+reconnect. |
| [WSL2](https://learn.microsoft.com/en-us/windows/wsl/wsl2-faq) | Shared utility VM; add nested Firecracker. | Export/import: files; nested VMM: RAM. | WSL cold start + inner VM. |
| [Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/) | Disposable Windows guest; no Linux parity. | Close discards; restart ≠ RAM. | Measure launch+bootstrap. |
| [QEMU](https://www.qemu.org/docs/master/system/images.html) | KVM/HVF/[WHPX](https://www.qemu.org/docs/master/system/whpx.html); devices/accel vary. | `savevm`/`loadvm` if matching; verify WHPX. | Measure firmware, boot, service. |
| [Sortie](../../plugins/sortie/README.md) | Remote controls; VM/container/SSH per provider. | `pause`/`resume` may target turn/pod. | Measure queue, provision, SSH, transfer. |

## Operational tradeoffs

VMs shield host kernels from guest syscalls; mounts, bridges, forwarded sockets, and host helpers widen reach. Licenses cover runtimes only (guest OS, firmware, images, services separate).

### Linux and cluster runtimes

Small VMM when owning the guest; orchestrator when scheduling, image policy, and pod storage exist.

| Runtime | Workspace, net & creds | Prereqs, tradeoffs & license |
| --- | --- | --- |
| [Firecracker](https://github.com/firecracker-microvm/firecracker) | Block, guest checkout, or bounded [vsock](https://github.com/firecracker-microvm/firecracker/blob/main/docs/vsock.md) (no stock virtiofs). No NIC or TAP+routing+token proxy. | Linux x86-64/arm64+KVM. Tiny surface, explicit snapshots; own kernel/rootfs/jailer/net/supervisor. Apache-2.0. |
| [Cloud Hypervisor](https://github.com/cloud-hypervisor/cloud-hypervisor) | Block/virtiofsd, TAP, vsock, scoped broker. Check ext fs daemon before live-share restore. | More devices/hotplug; pick when virtiofs > minimal surface. [Apache/BSD](https://github.com/cloud-hypervisor/cloud-hypervisor/tree/main/LICENSES). |
| [Edera](https://docs.edera.dev/support/faq/) | Pod volumes/net policy; restrict SA, block metadata, filter egress. [Zone](https://docs.edera.dev/technical-overview/security/security-model/) trusts creating spec. | Supported Linux+hypervisor control plane. PV works w/o HW virt; fleet mgmt + vendor/snapshot licensing vs Xen. |
| [Kata](https://github.com/kata-containers/kata-containers) | containerd/CRI-O runtime class; CSI block/virtiofs, CNI, short-lived IDs. Shared sandbox = shared kernel. | KVM Linux workers, shim, guest image/agent; fail scheduling if class missing. Check storage/net per VMM. Apache-2.0+VMM. |
| [libkrun](https://github.com/libkrun/libkrun) / krun | Virtiofs for OCI roots/mounts. [TSI](https://github.com/containers/crun/blob/main/krun.1.md) proxies sockets NIC-less; constrain netns or passt/TAP + guest ID. | Small embed API; own ABI/firmware/images. KVM or entitled Apple silicon. Apache-2.0; krun [GPL](https://github.com/containers/crun/blob/main/COPYING). |
| [muvm](https://github.com/AsahiLinux/muvm) | Host binaries/fs/desktop, passt, port/env forwarding; user files exposed. | Linux compat (Asahi); poor default for hostile code. MIT. |

### Portable and Mac options

Verify each provider creates the same boundary and enforces requested file/network policies.

| Runtime | Workspace, net & creds | Prereqs, tradeoffs & license |
| --- | --- | --- |
| Docker Sandboxes | Mount, private clone, or none. [Net rules](https://docs.docker.com/ai-governance/local/network-rules/), [cred injection](https://docs.docker.com/sandboxes/security/); audit SSH signing/skills/MCP/kits. | [Hosts](https://docs.docker.com/sandboxes-cli/install/): Ubuntu 24.04+ KVM, macOS 14+ Apple silicon, Win 11 x64 WHP. Desktop optional ([plugin retired](https://docs.docker.com/desktop/release-notes/)). Use `sbx`/`docker sbx`, not `docker sandbox`. Account + [plan terms](https://docs.docker.com/subscription-billing/plans/docker-sandboxes/). |
| smolvm | Direct, `:ro`, or [staged dirs](https://github.com/smol-machines/smolvm/blob/main/docs/volumes.md). Opt-in filtered net; [cred substitution](https://github.com/smol-machines/smolvm/blob/main/docs/credential-substitution.md) outside VM. | Apache-2.0; bundled VMM/kernel across 3 OSes. Test signed Mac, Win extraction, mount semantics; pin versions. |
| [Podman Machine](https://docs.podman.io/en/latest/markdown/podman-machine-init.1.html) | Limit shares before container binds (default home exposes creds); audit user-mode net, ports, SSH ID. | Apache-2.0; mature OCI. Heavier than container; flags vary by host. |
| Apple VZ / [container](https://github.com/apple/container) | VZ: virtiofs, disks, NAT, sockets. CLI: [volumes](https://github.com/apple/container/blob/main/docs/volumes.md) + net. Separate guest auth from registry login. | VZ owns high-level devices (HVF leaves to VMM); signed/entitled. container (Apache-2.0): Apple silicon, macOS 26+; limited lifecycle. |
| Tart | Named share (opt. `ro`) or disk copy. NAT/Softnet; host-only reaches host. No clipboard/embedded logins; guest agent on local socket. | Apple silicon, VZ, image. macOS toolchains/clones justify size. Check [FSL-1.1-ALv2](https://github.com/cirruslabs/tart/blob/main/LICENSE) + Apple terms. |
| [Lima](https://lima-vm.io/docs/config/) | Project mount only or SSH copy. Audit home mounts, auto/host-agent forwarding. Dedicated SSH key + egress filter. | Apache-2.0; readable templates. Driver differences prevent equivalence. |
| [OrbStack](https://docs.orbstack.dev/machines/isolated) | Drops Mac fs, keeps internet/host mgmt. Copy checkout explicitly; no shared host IDs. | Good local Linux; shared kernel ≠ hardware isolation. [Commercial license](https://docs.orbstack.dev/licensing). |

### Windows and remote execution

Prefer Windows-native WHP (API); full Hyper-V VMs and WSL2 Linux have separate prerequisites.

| Option | Workspace, net & creds | Prereqs, tradeoffs & license |
| --- | --- | --- |
| [Hyper-V](https://learn.microsoft.com/en-us/virtualization/hyper-v-on-windows/quick-start/enable-hyper-v) | Diff VHDX + guest checkout; SSH/guest-services; private switch or firewalled NAT; guest ID. | Supported Windows, SLAT, virt, admin setup. Strong save controls; heavy. Windows/guest licensing. |
| [WSL2 + nested KVM](https://learn.microsoft.com/en-us/windows/wsl/wsl-config) | Disks/sockets on Linux fs; copy checkout in. Isolate interop, drive mounts, localhost, outer NAT; broker auth outside. | Verify nested virt, CPU flags, KVM, perms, live guest ([regressions](https://github.com/microsoft/WSL/issues/41947)). Two kernels, update-sensitive. Win+Linux/VMM licenses. |
| [Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/threat-protection/windows-sandbox/windows-sandbox-configure-using-wsb-file) | Ro mapped folder + copy; disable clipboard/net in `.wsb`; no logon creds. | Pro/Enterprise/Education feature. Weak for durable headless Linux. Windows terms. |
| QEMU + WHPX | qcow2 overlay, SSH, restricted user net/no NIC, guest keys. | QEMU+WHP. Broad compat, heavier emulation, per-host testing. [GPL components](https://www.qemu.org/docs/master/about/license.html). |
| Remote VMs | Clone revision, stage diffs, return patch/artifacts. Restrict egress, selected ports, expiring repo creds (no agent sockets). | Uniform client; budget transfer, residency, billing, teardown, terms. [Cloud Sandboxes](https://docs.docker.com/sandboxes-cli/cloud/) lack local mounts. |

Reuse [Sortie](../../plugins/sortie/README.md) (checkouts, launch, logs, terminals, release) for remote compute. Distinguish attach, restart, wake, and RAM restore; show boundary/cost upfront. Never silently redirect local jobs to remote.

## Proposed lifecycle

An execution-host supervisor should own the session; the client should display runtime, workspace access, network access, running state, and available resume mode.

### Contract

Execution host is capability authority (remote daemons can't trust desktop checks). Current [create-agent path](../../native/tpui/src/state/composer.rs) passes [provider config/env](../../native/tpui/src/protocol.rs) (cannot require VMs). Negotiate daemon feature before future VM requests; refuse unsupported ones, including on reconnect.

| Operation | Required result | Firecracker (Linux/WSL2) | Tart (Apple silicon) |
| --- | --- | --- | --- |
| `create(spec)` | Handle: owner, backend, guest ID, digest, rev, policy | Jail, kernel, writable raw disk, opt. TAP, control/vsock sockets. | `tart clone BASE NAME` (stopped signed-off base); new ID pre-creds. |
| `start(handle)` | Running guest + versioned handshake | Jailed `--api-sock`; boot, machine, drives, vsock, opt. NIC; `InstanceStart`. | `tart run --no-graphics --no-clipboard --suspendable NAME`; verify agent/workspace ID. |
| `exec(handle, argv, cwd, grants)` | Exec ID, bounded streams, exit status | vsock Unix listener; frame+auth (no VMM API). | [`tart exec`](https://github.com/cirruslabs/tart/blob/main/Sources/tart/Commands/Exec.swift) or vsock bridge; preserve argv. |
| `suspend(handle)` | Durable generation manifest | Quiesce, pause, snapshot + immutable drives; release VMM post-commit. | `tart suspend NAME`; await state; keep VM dir as generation. |
| `resume(handle, generation)` | Same process/tree + fresh grants | Recreate, load, resume, reconnect, verify exec ID. | `tart run` same name/devices; reconnect `tart exec`, verify runner. |
| `destroy(handle)` | Revoked creds; owned resources removed | Stop/reap, free TAP/sockets, delete unreferenced disks. | `tart stop NAME` + `tart delete NAME` (clone only; keep base). |

Serialize per handle. Keep durable state in a private versioned manifest written atomically after artifacts are durable, with an operation ID for recovery. Never replay lost acks; return an error and query the execution ID. Keep drafts recoverable; confirm before discard.

### Firecracker snapshot protocol

Match [API definition](https://github.com/firecracker-microvm/firecracker/blob/main/src/firecracker/swagger/firecracker.yaml) to binary. HTTP over owner's Unix socket; paths inside jail.

1. Stop work. Runner flushes, syncs, retires creds. Drain → `PATCH /vm` `{"state":"Paused"}`.
2. `PUT /snapshot/create` (`CreateSnapshot`): `{"snapshot_type":"Full","snapshot_path":"state","mem_file_path":"ram"}`. Copy/reflink drives at pause (excluded from RAM). Keep prior generation on failure.
3. Record CPU template/features, host kernel, VMM build, arch, drive paths/lengths/checksums, device IDs, ext services. RAM private/immutable. Diff saves add dirty-page tracking + ordered base chain.
4. `LoadSnapshot`: start an unbooted VMM, recreate paths, TAP, and vsock, and send `PUT /snapshot/load` `{"snapshot_path":"state","mem_backend":{"backend_type":"File","backend_path":"ram"},"resume_vm":false}`. If it succeeds, send `PATCH /vm` `{"state":"Resumed"}`.
5. Reconnect vsock/net, fix clock, rotate grants, verify exec ID. Keep RAM file until exit. Demand paging shifts latency to first command.

[Hardening](https://github.com/firecracker-microvm/firecracker/blob/main/docs/prod-host-setup.md): separate users, jailer, seccomp, cgroups, pinned kernel/rootfs, ro golden image. Seed writable block (revision + reviewed changes or vsock archive); return patch. Virtiofs needs another VMM/external fs.

Windows: supervisor/sockets/images/snapshots in dedicated WSL2 distro via `wsl.exe --distribution DISTRO --exec ...` (no shell interpolation/arbitrary Windows paths). Recheck nested KVM post-update. Pin suspended guests to compatible hosts; never swap to Docker on failed restore.

### Tart images and saved state

Separate macOS and arm64 Linux bases recording digest, OS build, CPU/RAM, EFI/aux, machine ID, devices. Minimal runner/tools/agent, no logins. APFS clones share unchanged blocks (downloads + unpacked disks still use space).

VirtioFS shares suit disposable jobs; use guest disk for durable suspend (host mounts drift; RAM ignores them). Run `validateSaveRestoreSupport()` + real round trip per pair; disable incompatible devices or offer disk restart only.

Tart [persists Linux machine ID](https://github.com/cirruslabs/tart/pull/1297) (older configs may lack it). Clone stopped base; never run duplicate saved IDs concurrently. Keep state/config/disk together (restore consumes state); hold backup generation until handshake succeeds. Suspended guests can retain deleted tokens.

### Credentials, network and rollback

Short-lived guest ID → narrow host broker (validates exec ID, dest, methods; injects creds outside guest). Never forward shell, SSH agent, Docker socket, cred dir, or unrestricted daemon. Injection still grants allowed permissions.

Offline: isolate all egress (proxies/tools). Connected: external allowlist; test DNS, IPv6, metadata, loopback, private ranges. Review diffs before host builds (repo hooks/scripts). Encrypt snapshots at rest, owner-only, expire old generations, revoke grants pre-reuse.

### Latency and disk budget

Driven by working set + storage bandwidth (no universal agent resume time). Estimates at **1 GiB/s** sustained (excl. compression, zero-page elision, cache, fsync, init, page faults, reconnect).

| Example | Footprint/generation | Illustrative transfer |
| --- | --- | --- |
| Firecracker (2 GiB RAM, 8 GiB disk) | 2 GiB RAM + device state + ≤8 GiB disk copy (sparse/reflink cuts alloc). | ~2 s RAM, ~10 s w/ full disk. File-backed restore can reach resume before all pages are read. |
| Tart (8 GiB RAM, 40 GiB disk) | ~RAM saved state + metadata + changed blocks (full copy adds disk). | ~8 s / 8 GiB; 40 GiB copy adds ~40 s. Measure APFS alloc. |

Measure pause→commit, resume→handshake, first tool call: cold/warm p50/p95, peak host RAM, logical vs allocated bytes, cleanup, retained generations. Fast pause ≠ durable save.

## Roadmap and acceptance tests

Keep local execution optional; promote each capability only after its host/guest passes the same checks.

| Host | First integration | Durable sessions | Fallback |
| --- | --- | --- | --- |
| Linux | Firecracker cold boots, protected copies, TAP, guest output; add jailer + limits. | Unix API supervisor + full snapshots before diff; same-kernel first. | Docker Sandboxes/smolvm (CH if shared fs). |
| macOS | Tart clone, agent, share, cleanup (Apple silicon); Apple container for Linux. | Suspendable macOS/Linux bases mountless; stable VZ config/ID. | Docker Sandboxes/smolvm. |
| Windows | Native Docker Sandboxes (WHP) + paths; smolvm private disks for RAM resume. | WSL2 bridge after proving KVM create/restore; Hyper-V for Win tools. | Explicit remote Linux (Sortie). |
| All hosts | Compare smolvm vs native adapters (same repo, task, policy). | Host supervisor + TPUI capability negotiation; resume tested combos only. | Ordinary chat (user choice). |

Test each backend: disposable checkout (untracked marker, symlink, spaces, non-ASCII). Verify protected writes blocked, authorized writes scoped, synthetic creds/outside listeners denied. Test launch failure, timeout, disconnect, full disk, interrupted snapshot, incompatible restore; zero orphans/leaked mounts.

RAM resume: counter + random nonce in guest process only + flushed disk marker. Release VMM post-save; restore and check boot ID, process, nonce, advancing counter, disk marker, reconnect, expired-cred denial. Negative control: restart. Re-test post-reboot and kernel update.
